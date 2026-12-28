use super::*;
use anyhow::{ensure, Context};
use chrono::SecondsFormat;
use serde_json::json;
use std::collections::{HashMap, HashSet};

// Claude Code 2.1.86 drops images from failed tool results when resuming.
// Keep the bytes in their original block. Supply a non-empty text fallback
// only if filtering the images would otherwise leave no readable content.
const IMAGE_NOTE: &str = "[Turnraft · Failed tool result contains locally stored images]";

fn image_only(parts: &[Value]) -> bool {
    parts.iter().any(|p| p["type"] == "image")
        && parts.iter().all(|p| {
            p["type"] == "image"
                || (p["type"] == "text" && p["text"].as_str().is_some_and(|s| s.trim().is_empty()))
        })
}

fn restore_image_results(record: &mut Value) {
    let Some(indices) = record
        .get_mut("turnraft_image_notes")
        .and_then(Value::as_array_mut)
        .map(std::mem::take)
    else {
        return;
    };
    let Some(results) = record
        .get_mut("message")
        .and_then(|m| m.get_mut("content"))
        .and_then(Value::as_array_mut)
    else {
        return;
    };
    for index in indices {
        let Some(block) = index
            .as_u64()
            .and_then(|n| usize::try_from(n).ok())
            .and_then(|i| results.get_mut(i))
        else {
            continue;
        };
        if block["type"] != "tool_result" || block["is_error"] != true {
            continue;
        }
        if let Some(parts) = block.get_mut("content").and_then(Value::as_array_mut) {
            if parts.len() >= 2
                && parts[0]["type"] == "text"
                && parts[0]["text"] == IMAGE_NOTE
                && image_only(&parts[1..])
            {
                parts.remove(0);
            }
        }
    }
}

pub(super) struct Claude;
impl Adapter for Claude {
    fn format(&self) -> Format {
        Format {
            tools: Tools::Blocks,
            images: true,
        }
    }
    fn name(&self) -> &'static str {
        "claude"
    }
    fn resume(&self, id: Uuid) -> String {
        format!("claude --resume {id}")
    }
    fn root(&self) -> &'static str {
        "projects"
    }
    fn matches(&self, relative: &Path) -> bool {
        relative.components().count() == 2
    }
    fn reader(&self) -> Box<dyn Reader> {
        Box::<ClaudeReader>::default()
    }
    fn relative_path(&self, cwd: &Path, id: Uuid, _: DateTime<Utc>) -> PathBuf {
        let project: String = cwd
            .to_string_lossy()
            .chars()
            .map(|ch| if ch.is_ascii_alphanumeric() { ch } else { '-' })
            .collect();
        PathBuf::from(project).join(format!("{id}.jsonl"))
    }
    fn encode(
        &self,
        out: &mut dyn Write,
        _: Option<&str>,
        id: Uuid,
        chat: &Chat,
        now: DateTime<Utc>,
    ) -> Result<()> {
        encode_chain(out, id, chat, now, false)
    }
}
pub(super) fn encode_chain(
    out: &mut dyn Write,
    id: Uuid,
    chat: &Chat,
    now: DateTime<Utc>,
    block_user: bool,
) -> Result<()> {
    let mut parent = None::<String>;
    let mut last = i64::MIN;
    let mut records = chat.messages.iter().peekable();
    while let Some(m) = records.next() {
        // Claude may select an earlier leaf on tied timestamps.
        last =
            m.ts.unwrap_or(now.timestamp_millis())
                .max(last.saturating_add(1));
        let dt =
            DateTime::<Utc>::from_timestamp_millis(last).context("Invalid message timestamp")?;
        let uuid = Uuid::new_v4();
        let mut content = Vec::new();
        let mut image_notes = Vec::new();
        let mut role = m.role;
        let mut stop = "end_turn";
        match &m.detail {
            Some(Detail::Call { .. }) => {
                stop = "tool_use";
                let mut call = m;
                loop {
                    let Some(Detail::Call { id, name }) = &call.detail else {
                        unreachable!()
                    };
                    let input: Value = serde_json::from_str(&call.text)?;
                    content.push(json!({"type":"tool_use","id":id,"name":name,"input":input}));
                    match records.next_if(|n| matches!(n.detail, Some(Detail::Call { .. }))) {
                        Some(n) => call = n,
                        None => break,
                    }
                }
            }
            Some(Detail::Result { .. }) => {
                role = Role::User;
                let mut result = m;
                loop {
                    let Some(Detail::Result { id, error, .. }) = &result.detail else {
                        unreachable!()
                    };
                    let mut output = result.result_content(Tools::Blocks)?;
                    if *error {
                        if let Some(parts) = output.as_array_mut().filter(|parts| image_only(parts))
                        {
                            image_notes.push(content.len());
                            parts.insert(0, json!({"type":"text","text":IMAGE_NOTE}));
                        }
                    }
                    content.push(json!({"type":"tool_result","tool_use_id":id,"content":output,"is_error":error}));
                    match records.next_if(|n| matches!(n.detail, Some(Detail::Result { .. }))) {
                        Some(n) => result = n,
                        None => break,
                    }
                }
            }
            Some(Detail::Image { mime, data }) => content.push(
                json!({"type":"image","source":{"type":"base64","media_type":mime,"data":data}}),
            ),
            None => content.push(json!({"type":"text","text":m.text})),
            _ => bail!("Unsupported history record"),
        }
        let payload = match role {
            Role::User if !block_user && m.detail.is_none() => {
                json!({"role":"user","content":m.text})
            }
            Role::User => json!({"role":"user","content":content}),
            Role::Assistant => json!({"id":format!("msg_{}",uuid.simple()),"role":"assistant",
                    "type":"message","model":"<synthetic>","stop_reason":stop,"stop_sequence":null,
                    "content":content}),
        };
        let mut record = json!({"type":role,"sessionId":id.to_string(),"uuid":uuid.to_string(),
                "parentUuid":parent,"isSidechain":false,"cwd":chat.project,"message":payload,
                "timestamp":dt.to_rfc3339_opts(SecondsFormat::Millis,true),"userType":"external"});
        if !image_notes.is_empty() {
            record["turnraft_image_notes"] = json!(image_notes);
        }
        writeln!(out, "{record}")?;
        parent = Some(uuid.to_string());
    }
    Ok(())
}

struct Entry {
    id: String,
    parent: Option<String>,
    messages: Vec<Message>,
}
#[derive(Default)]
struct ClaudeReader {
    chat: Chat,
    entries: Vec<Entry>,
}
impl Reader for ClaudeReader {
    fn accept(&mut self, mut v: Value) -> Result<()> {
        if v["isSidechain"] == true {
            self.chat.skipped.other += 1;
            return Ok(());
        }
        if v["type"] == "user" && v.get("turnraft_image_notes").is_some() {
            restore_image_results(&mut v);
        }
        let Some(id) = v["uuid"].as_str() else {
            return Ok(());
        };
        if let Some(cwd) = v["cwd"].as_str() {
            self.chat.project = PathBuf::from(cwd);
        }
        let mut messages = Chat::default();
        if let Some(r) = role(&v["type"]) {
            if v["isMeta"] == true
                || v["isCompactSummary"] == true
                || v["isApiErrorMessage"] == true
            {
                self.chat.skipped.other += 1;
            } else {
                blocks(&mut messages, r, &v["message"]["content"], timestamp(&v));
                self.chat.skipped.tools += messages.skipped.tools;
                self.chat.skipped.reasoning += messages.skipped.reasoning;
                self.chat.skipped.other += messages.skipped.other;
            }
        }
        self.entries.push(Entry {
            id: id.to_owned(),
            parent: v["parentUuid"].as_str().map(str::to_owned),
            messages: messages.messages,
        });
        Ok(())
    }

    fn finish(mut self: Box<Self>) -> Result<Chat> {
        // Follow the selected leaf back to the root. Old unlinked logs are linear.
        let mut keep = HashSet::new();
        if self.entries.iter().any(|e| e.parent.is_some()) {
            let by_id: HashMap<_, _> = self
                .entries
                .iter()
                .enumerate()
                .map(|(i, e)| (e.id.as_str(), i))
                .collect();
            ensure!(
                by_id.len() == self.entries.len(),
                "Duplicate Claude message IDs"
            );
            let mut next = self.entries.iter().rposition(|e| !e.messages.is_empty());
            while let Some(i) = next {
                ensure!(keep.insert(i), "Cycle in Claude conversation");
                next = match self.entries[i].parent.as_deref() {
                    Some(p) => {
                        let parent = by_id
                            .get(p)
                            .context("Incomplete Claude parent chain. No copy was made.")?;
                        ensure!(*parent < i, "Out-of-order Claude parent chain");
                        Some(*parent)
                    }
                    None => None,
                };
            }
        }
        for (i, e) in self.entries.into_iter().enumerate() {
            if !e.messages.is_empty() {
                if keep.is_empty() || keep.contains(&i) {
                    self.chat.messages.extend(e.messages);
                } else {
                    self.chat.skipped.other += 1;
                }
            }
        }
        Ok(self.chat)
    }
}
