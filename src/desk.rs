//! Search and export the same normalized messages as the reader. No persistent index.
use super::*;
use regex::Regex;
use serde_json::json;
use std::sync::LazyLock;

pub fn project(path: &Path) -> Result<()> {
    ensure!(
        path.is_absolute()
            && path.parent().is_some()
            && path.is_dir()
            && !path.is_symlink()
            && !path.components().any(|p| matches!(p, Component::ParentDir))
            && Library::local()?
                .list()
                .sessions
                .iter()
                .any(|s| s.project == path),
        "Choose an existing session project"
    );
    Ok(())
}

mod export;
pub use export::{export, ExportReview};

static KEYS: LazyLock<Regex> = LazyLock::new(|| {
    Regex::new(r#"(?i)(?:[a-z0-9_-]*(?:api[_-]?key|password|passwd|token|secret|authorization|cookie|private_key)[a-z0-9_-]*["']?\s*[:=]\s*|bearer\s+)[^\r\n]*|(?:sk-|gh[pousr]_|github_pat_|xox[baprs]-)[\w-]{8,}|-----BEGIN [^-]*PRIVATE KEY-----[\s\S]*?-----END [^-]*PRIVATE KEY-----|https?://[^/\s]+:[^/\s]+@"#).unwrap()
});
pub fn redact(input: &str) -> String {
    let masked = KEYS.replace_all(input, "[REDACTED]");
    if let Some(home) = dirs::home_dir() {
        masked.replace(home.to_string_lossy().as_ref(), "~")
    } else {
        masked.into_owned()
    }
}
impl Library {
    pub fn explore(&self, query: Option<&str>) -> Result<Value> {
        self.explore_scoped(query, None, None)
    }

    pub fn search(
        &self,
        query: &str,
        agent: Option<&str>,
        project: Option<&Path>,
    ) -> Result<Value> {
        ensure!(
            agent.is_none_or(|name| self.homes.contains_key(name)),
            "Unknown agent"
        );
        ensure!(
            project.is_none_or(Path::is_absolute),
            "Choose an absolute project folder"
        );
        self.explore_scoped(Some(query), agent, project)
    }

    fn explore_scoped(
        &self,
        query: Option<&str>,
        agent: Option<&str>,
        project: Option<&Path>,
    ) -> Result<Value> {
        // Match against the original text. Lowercasing the whole string can
        // change offsets and hide the actual hit in the excerpt.
        let pattern = if let Some(q) = query.map(str::trim) {
            ensure!(
                !q.is_empty() && q.len() <= 512,
                "Enter a search term (up to 512 bytes)"
            );
            Some(
                regex::RegexBuilder::new(&regex::escape(q))
                    .case_insensitive(true)
                    .build()?,
            )
        } else {
            None
        };
        let mut unseen = 0;
        let mut hits = vec![];
        let mut seen = HashMap::new();
        let mut scan = Scan::new(self);
        let catalog = scan.catalog(agent);
        let mut truncated = false;
        for row in catalog.sessions {
            if project.is_some_and(|path| path != row.project) {
                continue;
            }
            let Ok((chat, physical)) = scan.inspect(&row.key, |_| {}) else {
                unseen += 1;
                continue;
            };
            if project.is_some_and(|path| path != chat.project) {
                unseen += 1;
                continue;
            }
            if let Some(pattern) = &pattern {
                for (index, m) in chat.messages.iter().enumerate() {
                    let call;
                    let text = if let Some(Detail::Call { name, .. }) = &m.detail {
                        call = format!("{name} {}", m.text);
                        call.as_str()
                    } else {
                        m.text.as_str()
                    };
                    // Keep one hit per record. Prefer the visible body or tool
                    // name, then look up a call and its result by their shared ID.
                    let hit = pattern.find(text).map(|m| (text, m, false)).or_else(|| {
                        let id = match &m.detail {
                            Some(Detail::Call { id, .. } | Detail::Result { id, .. }) => {
                                id.as_str()
                            }
                            _ => return None,
                        };
                        pattern.find(id).map(|m| (id, m, true))
                    });
                    if let Some((text, found, in_id)) = hit {
                        if hits.len() >= 500 {
                            truncated = true;
                            break;
                        }
                        let start = text[..found.start()]
                            .char_indices()
                            .rev()
                            .nth(39)
                            .map_or(0, |(i, _)| i);
                        let end = text[found.end()..]
                            .char_indices()
                            .nth(120)
                            .map_or(text.len(), |(i, _)| found.end() + i);
                        let kind = match &m.detail {
                            Some(Detail::Call { .. }) => "call",
                            Some(Detail::Result { .. }) => "result",
                            Some(Detail::Summary) => "summary",
                            Some(Detail::Attachment | Detail::Image { .. }) => "attachment",
                            None if m.role == Role::User => "user",
                            None => "assistant",
                        };
                        hits.push(json!({
                            "row":row,"index":index,"kind":kind,"snippet":&text[start..end],
                            "matched":found.as_str(),"tool":m.detail.is_some(),
                            "in_id":in_id, "offset_utf16":text[..found.start()].encode_utf16().count(),
                            "has_more":end < text.len()
                        }));
                    }
                }
                if truncated {
                    break;
                }
            } else {
                let mut hash = Sha256::new();
                let mut bytes = 0;
                for m in &chat.messages {
                    bytes += m.text.len();
                    hash.update([m.role as u8]);
                    hash.update(m.text.len().to_le_bytes());
                    hash.update(m.text.as_bytes());
                    hash.update(serde_json::to_vec(&m.detail)?);
                }
                let duplicate = if bytes == 0 || chat.messages.iter().any(|m| m.image_count() > 0) {
                    None
                } else {
                    let id = hash.finalize();
                    let old = seen.get(&id).cloned();
                    seen.entry(id).or_insert_with(|| row.key.clone());
                    old
                };
                hits.push(
                    json!({"row":row,"bytes":bytes,"physical":physical,"duplicate":duplicate}),
                );
            }
        }
        Ok(json!({"items":hits,"unreadable":unseen+catalog.unreadable,"truncated":truncated}))
    }
    pub fn completed(&self, since: u64) -> Result<Value> {
        use std::io::{Seek, SeekFrom};
        let mut done = vec![];
        let until = Utc::now().timestamp_millis() as u64;
        for source in self.sources().0 {
            let Ok(mut file) = File::open(&source.path) else {
                continue;
            };
            let meta = file.metadata()?;
            let time = meta
                .modified()?
                .duration_since(UNIX_EPOCH)
                .unwrap_or_default()
                .as_millis() as u64;
            if time <= since || time > until {
                continue;
            }
            file.seek(SeekFrom::Start(meta.len().saturating_sub(262144)))?;
            let mut bytes = Vec::new();
            file.take(262144).read_to_end(&mut bytes)?;
            for line in bytes.rsplit(|b| *b == b'\n') {
                let Ok(v) = serde_json::from_slice::<Value>(line) else {
                    continue;
                };
                let finished = (v["type"] == "event_msg"
                    && v["payload"]["type"] == "task_complete")
                    || (v["type"] == "assistant" && v["message"]["stop_reason"] == "end_turn");
                if finished
                    && adapters::timestamp(&v)
                        .is_some_and(|t| t > since as i64 && t <= until as i64)
                {
                    done.push(source.key.clone());
                    break;
                }
            }
        }
        Ok(json!({"until":until,"keys":done}))
    }
}

pub fn run(req: Value) -> Result<Value> {
    let s = |key: &str| req[key].as_str().context("Required parameter missing");
    match s("op")? {
        "search" => {
            let optional = |key| {
                if req[key].is_null() {
                    Ok(None)
                } else {
                    s(key).map(Some)
                }
            };
            Library::local()?.search(
                s("query")?,
                optional("agent")?,
                optional("project")?.map(Path::new),
            )
        }
        "activity" => Library::local()?.activity(),
        "storage" => Library::local()?.explore(None),
        "completed" => Library::local()?.completed(req["since"].as_u64().context("Missing time")?),
        "codex_check_many" => {
            let keys: Vec<String> = serde_json::from_value(req["keys"].clone())?;
            Ok(serde_json::to_value(Library::local()?.check_codex_many(
                &keys,
                Some(Path::new(s("project")?)),
                req["refresh"] == true,
            )?)?)
        }
        "codex_check" => {
            let project = req["project"].as_str().map(Path::new);
            ensure!(
                req["project"].is_null() || project.is_some(),
                "Invalid project"
            );
            Ok(serde_json::to_value(Library::local()?.check_codex_at(
                s("key")?,
                project,
                req["refresh"] == true,
            )?)?)
        }
        #[cfg(target_os = "macos")]
        "codex_open" => {
            let key = s("key")?;
            let report =
                Library::local()?.check_codex_at(key, Some(Path::new(s("project")?)), false)?;
            let sent = report.dispatch(key, crate::teams::open_thread)?;
            Ok(json!({"report":report,"sent":sent}))
        }
        "teams" => crate::teams::run(&req),
        "plugins" => crate::skills::plugins::run(&req),
        "install" => crate::skills::install(&req),
        _ => crate::config::vault::run(&req),
    }
}
