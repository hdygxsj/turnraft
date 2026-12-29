//! Native storage adapters only see the common conversation format.
mod claude;
mod codex;
pub(crate) use codex::{fold_codex, header as codex_header};
mod hosted;
mod project_folder;
mod qoder;

use crate::{Chat, Detail, Format, Message, Role, Skipped, Tools};
use anyhow::{bail, Result};
use chrono::{DateTime, Utc};
use serde_json::Value;
use std::{
    io::Write,
    path::{Path, PathBuf},
};
use uuid::Uuid;

pub(crate) trait Adapter: Sync {
    fn format(&self) -> Format;
    fn name(&self) -> &'static str;
    fn resume(&self, id: Uuid) -> String;
    fn root(&self) -> &'static str;
    fn matches(&self, relative: &Path) -> bool;
    fn reader(&self) -> Box<dyn Reader>;
    fn project_folder(&self, home: &Path, project: &Path) -> Option<PathBuf> {
        project_folder::resolve(self.name(), home, project)
    }
    fn relative_path(&self, folder: &Path, id: Uuid, _: DateTime<Utc>) -> PathBuf {
        folder.join(format!("{id}.jsonl"))
    }
    fn encode(
        &self,
        output: &mut dyn Write,
        provider: Option<&str>,
        id: Uuid,
        chat: &Chat,
        now: DateTime<Utc>,
    ) -> Result<()>;
}
pub(crate) trait Reader {
    // Only Codex has native activity events outside the portable history.
    fn activity_turn(&self) -> usize {
        0
    }
    fn accept(&mut self, record: Value) -> Result<()>;
    fn finish(self: Box<Self>) -> Result<Chat>;
}
pub(crate) static ADAPTERS: &[&dyn Adapter] = &[&claude::Claude, &codex::Codex, &qoder::QoderCli];

pub(crate) fn adapter(name: &str) -> Result<&'static dyn Adapter> {
    match ADAPTERS.iter().copied().find(|a| a.name() == name) {
        Some(a) => Ok(a),
        None => bail!("Unsupported source or destination"),
    }
}

pub(super) fn timestamp(v: &Value) -> Option<i64> {
    DateTime::parse_from_rfc3339(v["timestamp"].as_str()?)
        .ok()
        .map(|t| t.timestamp_millis())
}

// Project only explicit, visible text. Never stringify arbitrary JSON blocks.
pub(super) fn visible(
    role: Role,
    value: &Value,
    ts: Option<i64>,
    skipped: &mut Skipped,
) -> Option<Message> {
    let mut parts = Vec::new();
    if let Some(s) = value.as_str() {
        parts.push(s);
    }
    if let Some(blocks) = value.as_array() {
        for b in blocks {
            match b["type"].as_str() {
                Some("text" | "input_text" | "output_text") => {
                    if let Some(s) = b["text"].as_str() {
                        parts.push(s);
                    }
                }
                Some("tool_use" | "tool_result" | "server_tool_use") => skipped.tools += 1,
                Some("thinking" | "redacted_thinking" | "reasoning") => skipped.reasoning += 1,
                _ => skipped.other += 1,
            }
        }
    }
    if role == Role::User {
        let count = parts.len();
        parts.retain(|part| !is_client_context(part));
        skipped.other += count - parts.len();
    }
    let text = parts.join("\n");
    if text.trim().is_empty() {
        return None;
    }
    Some(Message::plain(role, text, ts))
}

fn is_client_context(text: &str) -> bool {
    [
        "<environment_context>",
        "# AGENTS.md instructions",
        "<permissions instructions>",
        "<system-reminder>",
        "<local-command-",
        "<command-name>",
        "<ide_opened_file>",
        "<turn_aborted>",
        "<app-context>",
        "<developer_instructions>",
        "<skill>",
        "<subagent_notification>",
    ]
    .iter()
    .any(|prefix| text.trim_start().starts_with(prefix))
}

fn role(v: &Value) -> Option<Role> {
    match v.as_str()? {
        "user" => Some(Role::User),
        "assistant" => Some(Role::Assistant),
        _ => None,
    }
}

// Split mixed content only at a record boundary, retaining text on both sides.
pub(crate) fn blocks(chat: &mut Chat, r: Role, value: &Value, ts: Option<i64>) {
    let Some(items) = value.as_array() else {
        if let Some(m) = visible(r, value, ts, &mut chat.skipped) {
            chat.messages.push(m);
        }
        return;
    };
    let mut pending = Vec::new();
    for b in items {
        if let Some(text) = crate::history::text_block(b) {
            if r == Role::User && is_client_context(text) {
                chat.skipped.other += 1;
            } else {
                pending.push(text);
            }
            continue;
        }
        flush(chat, r, &mut pending, ts);
        match b["type"].as_str() {
            Some("tool_use" | "server_tool_use") if r == Role::Assistant => {
                let mut call = Message::call(&b["name"], &b["id"], &b["input"], ts);
                if b["type"] == "server_tool_use" {
                    if let Some(m) = &mut call {
                        m.origin = crate::history::ToolOrigin::HostedCall;
                    }
                }
                chat.push_tool(call)
            }
            Some("mcp_tool_use") if r == Role::Assistant => chat.push_tool(hosted::mcp_call(b, ts)),
            Some(kind) if r == Role::Assistant && kind.ends_with("_tool_result") => {
                let result = hosted::result(kind, b, ts, &mut chat.skipped);
                chat.push_tool(result);
            }
            Some("tool_result") => {
                let m = Message::result(
                    &b["tool_use_id"],
                    &b["content"],
                    b["is_error"] == true,
                    ts,
                    &mut chat.skipped,
                );
                chat.push_tool(m);
            }
            Some("thinking" | "reasoning") => chat.push_summary(b, ts),
            Some("redacted_thinking") => chat.skipped.reasoning += 1,
            Some("image" | "input_image" | "file" | "document" | "input_file") => {
                chat.push_attachment(b, r, ts)
            }
            _ => chat.skipped.other += 1,
        }
    }
    flush(chat, r, &mut pending, ts);
}
fn flush(chat: &mut Chat, r: Role, parts: &mut Vec<&str>, ts: Option<i64>) {
    let text = parts.join("\n");
    parts.clear();
    if !text.trim().is_empty() {
        chat.messages.push(Message::plain(r, text, ts));
    }
}
