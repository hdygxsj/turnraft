use super::*;
use chrono::SecondsFormat;
use serde_json::json;

pub(super) struct Codex;
impl Adapter for Codex {
    fn name(&self) -> &'static str {
        "codex"
    }
    fn resume(&self, id: Uuid) -> String {
        format!("codex resume {id}")
    }
    fn root(&self) -> &'static str {
        "sessions"
    }
    fn matches(&self, relative: &Path) -> bool {
        relative.components().count() == 4
            && relative
                .file_name()
                .is_some_and(|f| f.to_string_lossy().starts_with("rollout-"))
    }
    fn reader(&self) -> Box<dyn Reader> {
        Box::<CodexReader>::default()
    }
    fn relative_path(&self, _: &Path, id: Uuid, now: DateTime<Utc>) -> PathBuf {
        PathBuf::from(now.format("%Y/%m/%d").to_string()).join(format!(
            "rollout-{}-{id}.jsonl",
            now.format("%Y-%m-%dT%H-%M-%S")
        ))
    }
    fn encode(
        &self,
        out: &mut dyn Write,
        home: &Path,
        id: Uuid,
        chat: &Chat,
        now: DateTime<Utc>,
    ) -> Result<()> {
        let provider = std::fs::read_to_string(home.join("config.toml"))
            .ok()
            .and_then(|s| s.parse::<toml::Table>().ok())
            .and_then(|t| t.get("model_provider")?.as_str().map(str::to_owned))
            .unwrap_or_else(|| "openai".to_owned());
        let created = now.to_rfc3339_opts(SecondsFormat::Millis, true);
        writeln!(
            out,
            "{}",
            json!({"type":"session_meta","timestamp":created,"payload":{
            "id":id.to_string(),"cwd":chat.project,"timestamp":created,"originator":"turnraft",
            "cli_version":"0.0.0","source":"cli","thread_source":"user","model_provider":provider}})
        )?;
        for m in &chat.messages {
            let time =
                m.ts.and_then(DateTime::<Utc>::from_timestamp_millis)
                    .unwrap_or(now)
                    .to_rfc3339_opts(SecondsFormat::Millis, true);
            let (block, event) = match m.role {
                Role::User => ("input_text", "user_message"),
                Role::Assistant => ("output_text", "agent_message"),
            };
            // response_item is the model history. event_msg is the display stream.
            writeln!(
                out,
                "{}",
                json!({"timestamp":time,"type":"response_item","payload":{"type":"message",
                "role":m.role,"content":[{"type":block,"text":m.text}]}})
            )?;
            writeln!(
                out,
                "{}",
                json!({"timestamp":time,"type":"event_msg","payload":{"type":event,"message":m.text}})
            )?;
        }
        Ok(())
    }
}

#[derive(Default)]
struct CodexReader {
    chat: Chat,
    events: Vec<Message>,
}
impl Reader for CodexReader {
    fn accept(&mut self, v: Value) -> Result<()> {
        let p = &v["payload"];
        let ts = timestamp(&v);
        match (v["type"].as_str(), p["type"].as_str()) {
            (Some("session_meta"), _) => {
                if p["source"].get("subagent").is_some() {
                    bail!("Subagent sessions are not supported");
                }
                if let Some(s) = p["cwd"].as_str() {
                    self.chat.project = s.into();
                }
            }
            (Some("event_msg"), Some("thread_rolled_back")) => {
                bail!("This thread was rolled back. Migration stopped to avoid restoring discarded turns.")
            }
            (Some("event_msg"), Some(kind @ ("user_message" | "agent_message"))) => {
                let r = if kind == "user_message" {
                    Role::User
                } else {
                    Role::Assistant
                };
                if let Some(m) = visible(r, &p["message"], ts, &mut Skipped::default()) {
                    self.events.push(m);
                }
            }
            (Some("response_item"), Some("message")) => {
                if let Some(r) = role(&p["role"]) {
                    if let Some(m) = visible(r, &p["content"], ts, &mut self.chat.skipped) {
                        self.chat.messages.push(m);
                    }
                } else {
                    self.chat.skipped.other += 1;
                }
            }
            (Some("response_item"), Some("reasoning")) => self.chat.skipped.reasoning += 1,
            (Some("response_item"), Some(t)) if t.contains("call") => self.chat.skipped.tools += 1,
            (Some("response_item" | "compacted"), _) => self.chat.skipped.other += 1,
            _ => {}
        }
        Ok(())
    }
    fn finish(mut self: Box<Self>) -> Result<Chat> {
        if self.chat.messages.is_empty() {
            self.chat.messages = self.events;
        } else {
            // A partial display stream is normal, but a missing history role
            // must not silently truncate an older event-only conversation.
            for role in [Role::User, Role::Assistant] {
                if self.events.iter().any(|m| m.role == role)
                    && !self.chat.messages.iter().any(|m| m.role == role)
                {
                    bail!(
                        "Incomplete Codex history. Review the original session before migrating."
                    );
                }
            }
        }
        Ok(self.chat)
    }
}
