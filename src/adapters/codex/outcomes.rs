//! Codex stores command and MCP outcomes separately from model-visible
//! output. Join only unambiguous matches. Never import event bodies.
use crate::{Chat, Detail};
use serde_json::Value;
use std::collections::HashMap;

#[derive(Default)]
pub(super) struct Outcomes {
    pending: HashMap<String, Pending>,
    turn: Option<String>,
}

#[derive(Default)]
struct Pending {
    call: Option<usize>,
    result: Option<usize>,
    turn: Option<String>,
    failed: Option<bool>,
    ambiguous: bool,
}

impl Pending {
    fn check_turn(&mut self, p: &Value) {
        for turn in [
            &p["turn_id"],
            &p["internal_chat_message_metadata_passthrough"]["turn_id"],
        ] {
            if let Some(turn) = turn.as_str().filter(|s| !s.is_empty()) {
                if self.turn.get_or_insert_with(|| turn.to_owned()) != turn {
                    self.ambiguous = true;
                }
            }
        }
    }
}

impl Outcomes {
    pub(super) fn context(&mut self, p: &Value, chat: &mut Chat) {
        let turn = p["turn_id"].as_str().filter(|s| !s.is_empty());
        if p["type"] == "task_started" || turn.is_some() && turn != self.turn.as_deref() {
            self.flush(chat);
            self.turn = turn.map(str::to_owned);
        }
    }

    pub(super) fn call(&mut self, id: &Value, p: &Value, index: usize) {
        let Some(id) = id.as_str().filter(|s| !s.is_empty()) else {
            return;
        };
        let entry = self.pending.entry(id.into()).or_default();
        if entry.call.replace(index).is_some() {
            entry.ambiguous = true;
        }
        entry.turn.clone_from(&self.turn);
        entry.check_turn(p);
    }

    pub(super) fn result(&mut self, p: &Value, index: usize, explicit: bool) {
        let Some(id) = p["call_id"].as_str().filter(|s| !s.is_empty()) else {
            return;
        };
        let entry = self.pending.entry(id.into()).or_default();
        if entry.result.replace(index).is_some() || entry.call.is_none() || explicit {
            entry.ambiguous = true;
        }
        entry.check_turn(p);
    }

    pub(super) fn event(&mut self, p: &Value, chat: &Chat) {
        let item = if p["type"] == "item_completed" {
            &p["item"]
        } else {
            p
        };
        let Some(id) = item["id"].as_str().or_else(|| p["call_id"].as_str()) else {
            return;
        };
        let Some(entry) = self.pending.get_mut(id) else {
            return;
        };
        let Some(Detail::Call { name, .. }) = entry
            .call
            .and_then(|i| chat.messages.get(i))
            .and_then(|m| m.detail.as_ref())
        else {
            return;
        };
        let status = match item["status"].as_str() {
            Some("failed" | "declined" | "cancelled" | "canceled") => Some(true),
            Some("completed") => Some(false),
            _ => None,
        };
        let failed = match item["type"].as_str() {
            Some("CommandExecution" | "exec_command_end") => {
                if !matches!(
                    name.as_str(),
                    "exec_command" | "shell_command" | "shell" | "local_shell" | "write_stdin"
                ) {
                    return;
                }
                let exit = item["exit_code"]
                    .as_i64()
                    .or_else(|| item["exitCode"].as_i64());
                exit.map(|n| n != 0).or(status)
            }
            Some("McpToolCall" | "mcp_tool_call_end") => {
                let call = item.get("invocation").unwrap_or(item);
                let (Some(server), Some(tool)) = (call["server"].as_str(), call["tool"].as_str())
                else {
                    return;
                };
                if server.is_empty() || tool.is_empty() || name != &format!("mcp__{server}__{tool}")
                {
                    return;
                }
                let result = &item["result"];
                let data = result.get("Ok").unwrap_or(result);
                if !result["Err"].is_null() || data["isError"] == true || data["is_error"] == true {
                    Some(true)
                } else {
                    status.or_else(|| {
                        (data["isError"] == false || data["is_error"] == false).then_some(false)
                    })
                }
            }
            _ => return,
        };
        let Some(failed) = failed else { return };
        entry.check_turn(p);
        if p["type"] == "item_completed" {
            entry.check_turn(item);
        }
        if entry
            .failed
            .replace(failed)
            .is_some_and(|previous| previous != failed)
        {
            entry.ambiguous = true;
        }
    }

    pub(super) fn flush(&mut self, chat: &mut Chat) {
        // Wait until the turn ends. A later duplicate ID or conflicting
        // completion makes even an apparently valid early match ambiguous.
        for (_, entry) in self.pending.drain() {
            if !entry.ambiguous && entry.failed == Some(true) {
                if let Some(Detail::Result { error, .. }) = entry
                    .result
                    .and_then(|i| chat.messages.get_mut(i))
                    .and_then(|m| m.detail.as_mut())
                {
                    *error = true;
                }
            }
        }
    }
}
