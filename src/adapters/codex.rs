use super::*;
use anyhow::ensure;
use chrono::SecondsFormat;
use serde_json::json;

/// Bound metadata-only checks to the header. Never return the JSON to the UI.
pub(crate) fn header(path: &Path, home: &Path, id: Uuid) -> Result<Value> {
    use crate::{open_transcript, scan::check_directories};
    use std::io::{BufRead, BufReader, Read};
    check_directories(path, home)?;
    let (file, _) = open_transcript(path)?;
    let mut first = String::new();
    BufReader::new(file.take(4 * 1024 * 1024)).read_line(&mut first)?;
    let meta: Value = serde_json::from_str(&first)?;
    ensure!(
        meta["type"] == "session_meta" && meta["payload"]["id"] == id.to_string(),
        "Unexpected Codex metadata"
    );

    Ok(meta)
}

pub(super) struct Codex;
impl Adapter for Codex {
    fn format(&self) -> Format {
        Format {
            tools: Tools::Responses,
            images: true,
        }
    }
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
            if let Some(detail) = &m.detail {
                let payload = match detail {
                    Detail::Call { id, name } => {
                        json!({"type":"function_call","name":name,"arguments":m.text,"call_id":id})
                    }
                    Detail::Result { id, .. } => {
                        json!({"type":"function_call_output","call_id":id,"output":m.result_content(Tools::Responses)?})
                    }
                    Detail::Image { mime, data } => {
                        json!({"type":"message","role":"user","content":[{"type":"input_image","image_url":format!("data:{mime};base64,{data}")}]})
                    }
                    _ => bail!("Unsupported history record"),
                };
                writeln!(
                    out,
                    "{}",
                    json!({"timestamp":time,"type":"response_item","payload":payload})
                )?;
                continue;
            }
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
    events: Vec<(usize, Message)>,
    history_turn: usize,
    display_turn: usize,
}
impl Reader for CodexReader {
    fn activity_turn(&self) -> usize {
        if self.history_turn == 0 {
            self.display_turn
        } else {
            self.history_turn
        }
    }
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
                bail!(
                    "This thread was rolled back. Copy stopped to avoid restoring discarded turns."
                )
            }
            (Some("event_msg"), Some(kind @ ("user_message" | "agent_message"))) => {
                let r = if kind == "user_message" {
                    Role::User
                } else {
                    Role::Assistant
                };
                if let Some(m) = visible(r, &p["message"], ts, &mut Skipped::default()) {
                    self.display_turn += usize::from(m.user_text());
                    self.events.push((self.chat.messages.len(), m));
                }
            }
            (Some("response_item"), Some("message")) => {
                if let Some(r) = role(&p["role"]) {
                    let start = self.chat.messages.len();
                    blocks(&mut self.chat, r, &p["content"], ts);
                    self.history_turn += self.chat.messages[start..]
                        .iter()
                        .filter(|m| m.user_text())
                        .count();
                } else {
                    self.chat.skipped.other += 1;
                }
            }
            (Some("response_item"), Some("reasoning")) => self.chat.push_summary(p, ts),
            (
                Some("response_item"),
                Some("function_call" | "custom_tool_call" | "local_shell_call"),
            ) => {
                let (name, input) = match p["type"].as_str() {
                    Some("custom_tool_call") => (p["name"].clone(), json!({"input":p["input"]})),
                    Some("local_shell_call") => (json!("local_shell"), p["action"].clone()),
                    _ => (p["name"].clone(), p["arguments"].clone()),
                };
                // Flatten a named tool namespace into a portable tool name.
                let name = match (p["namespace"].as_str(), name.as_str()) {
                    (Some(ns), Some(n)) if !ns.is_empty() => json!(format!("{ns}__{n}")),
                    _ => name,
                };
                let id = p.get("call_id").unwrap_or(&p["id"]);
                self.chat.push_tool(Message::call(&name, id, &input, ts));
            }
            (Some("response_item"), Some("function_call_output" | "custom_tool_call_output")) => {
                // Some imported outputs only carry a record ID. Never use it to
                // invent a link to a call, retain the output as history instead.
                let missing = json!("");
                let m = Message::result(
                    p.get("call_id")
                        .filter(|v| v.is_string())
                        .unwrap_or(&missing),
                    &p["output"],
                    p["is_error"] == true,
                    ts,
                    &mut self.chat.skipped,
                );
                self.chat.push_tool(m);
            }
            (Some("response_item"), Some("web_search_call")) if p["action"].is_object() => {
                self.chat.push_tool(Message::call(
                    &json!("web_search"),
                    &p["id"],
                    &p["action"],
                    ts,
                ));
            }
            (Some("response_item"), Some(t)) if t.contains("call") => self.chat.skipped.tools += 1,
            (Some("response_item" | "compacted"), _) => self.chat.skipped.other += 1,
            _ => {}
        }
        Ok(())
    }
    fn finish(mut self: Box<Self>) -> Result<Chat> {
        if !self.chat.messages.iter().any(|m| m.detail.is_none()) {
            // Event-only transcripts may have tied or missing timestamps. Insert
            // displayed text at its original position among response records.
            let mut ordered = Vec::with_capacity(self.events.len() + self.chat.messages.len());
            let mut events = self.events.into_iter().peekable();
            for (i, record) in self.chat.messages.into_iter().enumerate() {
                while let Some((_, m)) = events.next_if(|(at, _)| *at == i) {
                    ordered.push(m);
                }
                ordered.push(record);
            }
            ordered.extend(events.map(|(_, m)| m));
            self.chat.messages = ordered;
        } else {
            // A partial display stream is normal, but a missing history role
            // must not silently truncate an older event-only conversation.
            for role in [Role::User, Role::Assistant] {
                if self.events.iter().any(|(_, m)| m.role == role)
                    && !self
                        .chat
                        .messages
                        .iter()
                        .any(|m| m.role == role && m.detail.is_none())
                {
                    bail!("Incomplete Codex history. Review the original session before copying.");
                }
            }
        }
        Ok(self.chat)
    }
}
