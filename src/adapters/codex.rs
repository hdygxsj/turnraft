mod outcomes;
use super::*;
use crate::history::{ToolOrigin, CODEX_ERROR_PREFIX};
use anyhow::{ensure, Context};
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
    fn project_folder(&self, _: &Path, _: &Path) -> Option<PathBuf> {
        Some(PathBuf::new())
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
        provider: Option<&str>,
        id: Uuid,
        chat: &Chat,
        now: DateTime<Utc>,
    ) -> Result<()> {
        let provider = provider.context("Missing Codex provider")?;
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
                    Detail::Result { id, error, .. } => {
                        let mut output = m.result_content(Tools::Responses)?;
                        if *error {
                            match &mut output {
                                Value::String(text) => text.insert_str(0,CODEX_ERROR_PREFIX),
                                Value::Array(blocks) => blocks.insert(0,json!({"type":"input_text","text":CODEX_ERROR_PREFIX.trim_end()})),
                                _ => bail!("Invalid Codex tool output"),
                            }
                        }
                        json!({"type":"function_call_output","call_id":id,"output":output})
                    }
                    Detail::Image { mime, data } => {
                        json!({"type":"message","role":"user","content":[{"type":"input_image","image_url":format!("data:{mime};base64,{data}")}]})
                    }
                    _ => bail!("Unsupported history record"),
                };
                let mut row = json!({"timestamp":time,"type":"response_item","payload":payload});
                // The label is visible to Codex. The boolean belongs to the
                // local rollout envelope only, never the model input.
                if let Detail::Result { error, .. } = detail {
                    if *error || m.text.starts_with(CODEX_ERROR_PREFIX) {
                        row["turnraft_tool_error"] = json!(error);
                    }
                }
                writeln!(out, "{row}")?;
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
    outcomes: outcomes::Outcomes,
    search_only: bool,
    history_roles: TextRoles,
    display_roles: TextRoles,
    turnraft: bool,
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
    fn accept(&mut self, mut v: Value) -> Result<()> {
        let ts = timestamp(&v);
        let mut payload = v.get_mut("payload").map(Value::take).unwrap_or_default();
        let p = &mut payload;
        match (v["type"].as_str(), p["type"].as_str()) {
            (Some("session_meta"), _) => {
                self.turnraft = p["originator"] == "turnraft";
                if p["source"].get("subagent").is_some() {
                    bail!("Subagent sessions are not supported");
                }
                if let Some(s) = p["cwd"].as_str() {
                    self.chat.project = s.into();
                }
            }
            (Some("turn_context"), _) | (Some("event_msg"), Some("task_started")) => {
                self.outcomes.context(p, &mut self.chat);
            }
            (
                Some("event_msg"),
                Some("item_completed" | "exec_command_end" | "mcp_tool_call_end"),
            ) => self.outcomes.event(p, &self.chat),
            (Some("event_msg"), Some("thread_rolled_back")) => {
                bail!(
                    "This thread was rolled back. Copy stopped to avoid restoring discarded turns."
                )
            }
            (Some("event_msg"), Some(kind @ ("user_message" | "agent_message"))) => {
                let r = if kind == "user_message" {
                    self.outcomes.flush(&mut self.chat);
                    Role::User
                } else {
                    Role::Assistant
                };
                if let Some(m) = visible(r, &p["message"], ts, &mut Skipped::default()) {
                    self.display_roles.record(&m);
                    self.display_turn += usize::from(m.user_text());
                    self.events.push((self.chat.messages.len(), m));
                }
            }
            (Some("response_item"), Some("message")) => {
                if let Some(r) = role(&p["role"]) {
                    let start = self.chat.messages.len();
                    blocks(&mut self.chat, r, &p["content"], ts);
                    let mut turns = 0;
                    for m in &self.chat.messages[start..] {
                        self.history_roles.record(m);
                        turns += usize::from(m.user_text());
                    }
                    if turns > 0 {
                        self.outcomes.flush(&mut self.chat);
                        self.history_turn += turns;
                    }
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
                let call = Message::call(&name, id, &input, ts);
                if call.is_some() && !self.search_only {
                    self.outcomes.call(id, p, self.chat.messages.len());
                }
                self.chat.push_tool(call);
            }
            (Some("response_item"), Some("function_call_output" | "custom_tool_call_output")) => {
                // Some imported outputs only carry a record ID. Never use it to
                // invent a link to a call, retain the output as history instead.
                let missing = json!("");
                let marker = v["turnraft_tool_error"].as_bool().filter(|_| self.turnraft);
                let labelled = marker == Some(true) && strip_error_label(&mut p["output"]);
                // Move large text outputs directly out of the parsed row.
                let output = p["output"].take();
                let id = p
                    .get("call_id")
                    .filter(|v| v.is_string())
                    .unwrap_or(&missing);
                let error = p["is_error"] == true || labelled;
                let mut m = match output {
                    Value::String(text) => Some(Message::result_text(
                        id.as_str().unwrap_or_default(),
                        text,
                        error,
                        ts,
                    )),
                    _ => Message::result(id, &output, error, ts, &mut self.chat.skipped),
                };
                if let Some(result) = &mut m {
                    if marker == Some(false) {
                        result.origin = ToolOrigin::CodexLiteral;
                    }
                    if !self.search_only {
                        self.outcomes.result(
                            p,
                            self.chat.messages.len(),
                            marker.is_some() || p["is_error"].is_boolean(),
                        );
                    }
                }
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
        self.outcomes.flush(&mut self.chat);
        if self.use_display()? {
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
        }
        Ok(self.chat)
    }
}

#[derive(Default)]
struct TextRoles {
    user: bool,
    assistant: bool,
}

impl TextRoles {
    fn record(&mut self, m: &Message) {
        if m.detail.is_none() {
            match m.role {
                Role::User => self.user = true,
                Role::Assistant => self.assistant = true,
            }
        }
    }

    fn any(&self) -> bool {
        self.user || self.assistant
    }
}

impl CodexReader {
    fn use_display(&self) -> Result<bool> {
        if !self.history_roles.any() {
            return Ok(true);
        }
        // A partial display stream is normal, but a missing history role
        // must not silently truncate an older event-only conversation.
        ensure!(
            (!self.display_roles.user || self.history_roles.user)
                && (!self.display_roles.assistant || self.history_roles.assistant),
            "Incomplete Codex history. Review the original session before copying."
        );
        Ok(false)
    }
}

// The first history text, even near EOF, supersedes all display events.
// Keep two bounded search states only while that choice remains ambiguous.
// Outcome joins affect error flags, never searchable text, and require old indices.
pub(crate) fn fold_codex<T: Clone>(
    path: &Path,
    mut history: T,
    mut visit: impl FnMut(&mut T, &Message) -> Result<()>,
) -> Result<(PathBuf, T)> {
    let mut reader = CodexReader {
        search_only: true,
        ..Default::default()
    };
    let mut display = None;
    crate::transcript_rows(path, None, |v| {
        reader.accept(v)?;
        if reader.history_roles.any() {
            display = None;
            reader.events.clear();
        } else {
            for (_, m) in reader.events.drain(..) {
                visit(display.get_or_insert_with(|| history.clone()), &m)?;
            }
        }
        for m in reader.chat.messages.drain(..) {
            visit(&mut history, &m)?;
            if let Some(state) = &mut display {
                visit(state, &m)?;
            }
        }
        Ok(())
    })?;
    reader.use_display()?;
    Ok((reader.chat.project, display.unwrap_or(history)))
}

// Only undo one label emitted by this writer. A successful tool can print
// the same literal text, including at the start of an image-bearing result.
fn strip_error_label(output: &mut Value) -> bool {
    match output {
        Value::String(s) if s.starts_with(CODEX_ERROR_PREFIX) => {
            s.drain(..CODEX_ERROR_PREFIX.len());
        }
        Value::Array(blocks)
            if blocks.len() > 1
                && blocks[0]["type"] == "input_text"
                && blocks[0]["text"] == CODEX_ERROR_PREFIX.trim_end() =>
        {
            blocks.remove(0);
        }
        _ => return false,
    }
    true
}
