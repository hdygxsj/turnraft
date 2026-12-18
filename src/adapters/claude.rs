use super::*;
use anyhow::{ensure, Context};
use chrono::SecondsFormat;
use serde_json::json;
use std::collections::{HashMap, HashSet};

pub(super) struct Claude;
impl Adapter for Claude {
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
        _: &Path,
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
    for m in &chat.messages {
        // Claude may select an earlier leaf on tied timestamps.
        last =
            m.ts.unwrap_or(now.timestamp_millis())
                .max(last.saturating_add(1));
        let dt =
            DateTime::<Utc>::from_timestamp_millis(last).context("Invalid message timestamp")?;
        let uuid = Uuid::new_v4();
        let payload = match m.role {
            Role::User if block_user => {
                json!({"role":"user","content":[{"type":"text","text":m.text}]})
            }
            Role::User => json!({"role":"user", "content":m.text}),
            Role::Assistant => json!({"id":format!("msg_{}",uuid.simple()),"role":"assistant",
                    "type":"message","model":"<synthetic>","stop_reason":"end_turn","stop_sequence":null,
                    "content":[{"type":"text","text":m.text}]}),
        };
        writeln!(
            out,
            "{}",
            json!({"type":m.role,"sessionId":id.to_string(),"uuid":uuid.to_string(),
                "parentUuid":parent,"isSidechain":false,"cwd":chat.project,"message":payload,
                "timestamp":dt.to_rfc3339_opts(SecondsFormat::Millis,true),"userType":"external"})
        )?;
        parent = Some(uuid.to_string());
    }
    Ok(())
}

struct Entry {
    id: String,
    parent: Option<String>,
    message: Option<Message>,
}
#[derive(Default)]
struct ClaudeReader {
    chat: Chat,
    entries: Vec<Entry>,
}
impl Reader for ClaudeReader {
    fn accept(&mut self, v: Value) -> Result<()> {
        if v["isSidechain"] == true {
            self.chat.skipped.other += 1;
            return Ok(());
        }
        let Some(id) = v["uuid"].as_str() else {
            return Ok(());
        };
        if let Some(cwd) = v["cwd"].as_str() {
            self.chat.project = PathBuf::from(cwd);
        }
        let mut message = None;
        if let Some(r) = role(&v["type"]) {
            if v["isMeta"] == true
                || v["isCompactSummary"] == true
                || v["isApiErrorMessage"] == true
            {
                self.chat.skipped.other += 1;
            } else {
                message = visible(
                    r,
                    &v["message"]["content"],
                    timestamp(&v),
                    &mut self.chat.skipped,
                );
            }
        }
        self.entries.push(Entry {
            id: id.to_owned(),
            parent: v["parentUuid"].as_str().map(str::to_owned),
            message,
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
            let mut next = self.entries.iter().rposition(|e| e.message.is_some());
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
            if let Some(m) = e.message {
                if keep.is_empty() || keep.contains(&i) {
                    self.chat.messages.push(m);
                } else {
                    self.chat.skipped.other += 1;
                }
            }
        }
        Ok(self.chat)
    }
}
