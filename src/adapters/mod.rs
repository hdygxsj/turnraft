//! Native storage adapters only see the common conversation format.
mod claude;
mod codex;
mod qoder;

use crate::{Chat, Message, Role, Skipped};
use anyhow::{bail, Result};
use chrono::{DateTime, Utc};
use serde_json::Value;
use std::{
    io::Write,
    path::{Path, PathBuf},
};
use uuid::Uuid;

pub(crate) trait Adapter: Sync {
    fn name(&self) -> &'static str;
    fn resume(&self, id: Uuid) -> String;
    fn root(&self) -> &'static str;
    fn matches(&self, relative: &Path) -> bool;
    fn reader(&self) -> Box<dyn Reader>;
    fn relative_path(&self, project: &Path, id: Uuid, now: DateTime<Utc>) -> PathBuf;
    fn encode(
        &self,
        output: &mut dyn Write,
        home: &Path,
        id: Uuid,
        chat: &Chat,
        now: DateTime<Utc>,
    ) -> Result<()>;
}
pub(crate) trait Reader {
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
    Some(Message { role, text, ts })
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
