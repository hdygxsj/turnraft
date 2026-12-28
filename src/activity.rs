//! Session-local evidence only. Never run a tool, open a referenced file, or export its arguments.
use super::*;
use regex::Regex;
use serde_json::json;
use std::{collections::HashSet, sync::LazyLock};

#[derive(Serialize)]
struct Hit {
    kind: &'static str,
    name: String,
    evidence: &'static str,
    tool: Option<String>,
    ts: Option<i64>,
    index: Option<usize>,
    #[serde(skip_serializing_if = "std::ops::Not::not")]
    turn_time: bool,
}

fn label(s: &str) -> Option<&str> {
    let s = s.trim();
    (!s.is_empty()
        && s.len() <= 200
        && s.chars()
            .all(|c| c.is_alphanumeric() || "-_.:@/+".contains(c)))
    .then_some(s)
}

fn skill_path(path: &str) -> Option<&str> {
    let mut parts = path.rsplit(['/', '\\']);
    if !parts.next()?.eq_ignore_ascii_case("SKILL.md") {
        return None;
    }
    label(parts.next()?).filter(|v| !matches!(*v, "." | ".."))
}

// Only read commands with a concrete file operand. A listing, search, script that writes
// SKILL.md or a mention embedded in a quoted prompt is not an invocation.
fn reads(command: &str) -> Vec<&str> {
    static READ: LazyLock<Regex> = LazyLock::new(|| {
        Regex::new(r#"(?i)^\s*(?:/[^\s]*/)?(?:cat|head|tail|sed|bat|less|more)\s+(.+)$"#).unwrap()
    });
    static FILE: LazyLock<Regex> =
        LazyLock::new(|| Regex::new(r#""([^"]+)"|'([^']+)'|([^\s"']+)"#).unwrap());
    let mut names = vec![];
    for part in command.split([';', '&', '|', '\n']) {
        if part.contains("<<") {
            break;
        }
        let Some(args) = READ.captures(part).and_then(|c| c.get(1)) else {
            continue;
        };
        let args = args.as_str().split('>').next().unwrap_or_default();
        for cap in FILE.captures_iter(args) {
            if let Some(name) = cap
                .iter()
                .skip(1)
                .flatten()
                .next()
                .and_then(|m| skill_path(m.as_str()))
            {
                names.push(name);
            }
        }
    }
    names
}

#[derive(Default)]
struct Activity {
    hits: Vec<Hit>,
    seen: HashSet<(String, String)>,
    // Native Codex events can be nested inside a single exec call.
    active: HashSet<String>,
    anchors: Vec<(usize, String)>,
}

impl Activity {
    fn add(&mut self, id: &str, mut hit: Hit) {
        let Some(name) = label(&hit.name) else { return };
        if hit.tool.as_ref().is_some_and(|t| label(t).is_none()) {
            return;
        }
        hit.name = name.to_owned();
        let key = if hit.kind == "skill" {
            format!("skill:{}", hit.name)
        } else {
            "mcp".into()
        };
        if !id.is_empty() && !self.seen.insert((id.to_string(), key)) {
            return;
        }
        self.hits.push(hit);
    }
    fn skill(
        &mut self,
        id: &str,
        name: &str,
        evidence: &'static str,
        ts: Option<i64>,
        index: Option<usize>,
    ) {
        self.add(
            id,
            Hit {
                kind: "skill",
                name: name.to_string(),
                evidence,
                tool: None,
                ts,
                index,
                turn_time: false,
            },
        )
    }
    fn mcp(&mut self, id: &str, server: &str, tool: &str, ts: Option<i64>, index: Option<usize>) {
        self.add(
            id,
            Hit {
                kind: "mcp",
                name: server.to_string(),
                evidence: "call",
                tool: Some(tool.to_string()),
                ts,
                index,
                turn_time: false,
            },
        )
    }
    fn command(&mut self, id: &str, cmd: &Value, ts: Option<i64>, index: Option<usize>) {
        let args;
        let command = if let Some(v) = cmd.as_array() {
            if v.iter().any(|a| matches!(a.as_str(), Some("-c" | "-lc"))) {
                v.last().and_then(Value::as_str).unwrap_or_default()
            } else {
                args = v
                    .iter()
                    .filter_map(Value::as_str)
                    .collect::<Vec<_>>()
                    .join(" ");
                &args
            }
        } else {
            cmd.as_str().unwrap_or_default()
        };
        if !command.to_ascii_lowercase().contains("skill.md") {
            return;
        }
        let mut unique = HashSet::new();
        for name in reads(command) {
            if unique.insert(name) {
                self.skill(id, name, "read", ts, index)
            }
        }
    }
    fn codex(&mut self, v: &Value) {
        let p = &v["payload"];
        let ts = || adapters::timestamp(v);
        let id = p["call_id"].as_str().unwrap_or_default();
        match (v["type"].as_str(), p["type"].as_str()) {
            (Some("response_item"), Some("function_call" | "custom_tool_call"))
                if p["name"] == "exec" && !id.is_empty() =>
            {
                self.active.insert(id.to_string());
            }
            (Some("response_item"), Some("function_call_output" | "custom_tool_call_output")) => {
                self.active.remove(id);
            }
            (Some("response_item"), Some("message")) if p["role"] == "user" => {
                for block in p["content"].as_array().into_iter().flatten() {
                    let Some(s) = history::text_block(block).map(str::trim) else {
                        continue;
                    };
                    if let Some(body) = s
                        .strip_prefix("<skill>")
                        .and_then(|s| s.strip_suffix("</skill>"))
                    {
                        if let Some((name, _)) = body
                            .trim_start()
                            .strip_prefix("<name>")
                            .and_then(|s| s.split_once("</name>"))
                        {
                            self.skill("", name, "load", ts(), None);
                        }
                    }
                }
            }
            (
                Some("event_msg"),
                Some("item_completed" | "mcp_tool_call_end" | "exec_command_end"),
            ) => {
                let i = if p["type"] == "item_completed" {
                    &p["item"]
                } else {
                    p
                };
                let id = i["id"].as_str().unwrap_or(id);
                let before = self.hits.len();
                match i["type"].as_str() {
                    Some("McpToolCall" | "mcp_tool_call_end") => {
                        let call = i.get("invocation").unwrap_or(i);
                        if let (Some(server), Some(tool)) =
                            (call["server"].as_str(), call["tool"].as_str())
                        {
                            self.mcp(id, server, tool, ts(), None);
                        }
                    }
                    Some("CommandExecution" | "exec_command_end")
                        if i["status"] != "failed" && i["exit_code"].as_i64().unwrap_or(0) == 0 =>
                    {
                        self.command(id, &i["command"], ts(), None);
                    }
                    _ => {}
                }
                if self.hits.len() > before {
                    let parent = if self.active.len() == 1 && id.starts_with("exec-") {
                        self.active.iter().next().unwrap()
                    } else {
                        id
                    };
                    for n in before..self.hits.len() {
                        self.anchors.push((n, parent.to_string()));
                    }
                }
            }
            _ => {}
        }
    }
    fn finish(mut self, chat: &Chat, cursor: bool) -> Vec<Hit> {
        let mut calls = HashMap::new();
        let mut failed = HashSet::new();
        for (n, m) in chat.messages.iter().enumerate() {
            match &m.detail {
                Some(Detail::Call { id, .. }) if !id.is_empty() => {
                    calls.entry(id.as_str()).or_insert(n);
                }
                Some(Detail::Result {
                    id, error: true, ..
                }) if !id.is_empty() => {
                    failed.insert(id.as_str());
                }
                _ => {}
            }
        }
        for (i, id) in self.anchors.drain(..) {
            self.hits[i].index = calls.get(id.as_str()).copied();
        }
        for (n, m) in chat.messages.iter().enumerate() {
            let Some(Detail::Call { id, name }) = &m.detail else {
                continue;
            };
            let ts = m.ts;
            if let Some((server, tool)) =
                name.strip_prefix("mcp__").and_then(|s| s.split_once("__"))
            {
                self.mcp(id, server, tool, ts, Some(n));
                continue;
            }
            let kind = name.to_ascii_lowercase();
            if !matches!(
                kind.as_str(),
                "skill"
                    | "use_skill"
                    | "load_skill"
                    | "read"
                    | "read_file"
                    | "readfile"
                    | "bash"
                    | "shell"
                    | "exec_command"
                    | "local_shell"
                    | "callmcptool"
                    | "call_mcp_tool"
                    | "use_mcp_tool"
            ) {
                continue;
            }
            let Ok(args) = serde_json::from_str::<Value>(&m.text) else {
                continue;
            };
            let field = |keys: &[&str]| keys.iter().find_map(|k| args[k].as_str());
            match kind.as_str() {
                "skill" | "use_skill" | "load_skill" => {
                    if let Some(skill) = field(&["skill", "name", "skill_name"]) {
                        self.skill(id, skill, "call", ts, Some(n))
                    }
                }
                "callmcptool" | "call_mcp_tool" | "use_mcp_tool" => {
                    if let (Some(server), Some(tool)) = (
                        field(&["server", "server_name"]),
                        field(&["tool", "tool_name", "toolName", "name"]),
                    ) {
                        self.mcp(id, server, tool, ts, Some(n))
                    }
                }
                _ if failed.contains(id.as_str()) => {}
                "read" | "read_file" | "readfile" => {
                    if let Some(skill) =
                        field(&["file_path", "path", "filePath"]).and_then(skill_path)
                    {
                        self.skill(id, skill, "read", ts, Some(n))
                    }
                }
                _ => self.command(id, args.get("cmd").unwrap_or(&args["command"]), ts, Some(n)),
            }
        }
        if cursor {
            let mut turn = None;
            let turns: Vec<_> = chat
                .messages
                .iter()
                .map(|m| {
                    if m.user_text() {
                        turn = m.ts;
                    }
                    turn
                })
                .collect();
            for h in &mut self.hits {
                if h.ts.is_none() {
                    h.ts = h.index.and_then(|n| turns[n]);
                    h.turn_time = h.ts.is_some();
                }
            }
        }
        self.hits.sort_by_key(|h| std::cmp::Reverse(h.ts));
        self.hits
    }
}

impl Library {
    pub fn activity(&self) -> Result<Value> {
        let mut scan = Scan::new(self);
        let catalog = scan.catalog(None);
        let mut unreadable = catalog.unreadable;
        let mut sessions = vec![];
        for row in catalog.sessions {
            let mut activity = Activity::default();
            let Ok((chat, _)) = scan.inspect(&row.key, |v| {
                if row.app == "codex" {
                    activity.codex(v)
                }
            }) else {
                unreadable += 1;
                continue;
            };
            let hits = activity.finish(&chat, row.app == "cursor");
            if !hits.is_empty() {
                sessions.push(json!({"row":row,"hits":hits}));
            }
        }
        Ok(json!({"sessions":sessions,"unreadable":unreadable}))
    }
}
