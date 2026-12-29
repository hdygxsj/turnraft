//! Read the local workspace snapshot. This cache cannot safely serve as a
//! destination or tell us whether the remote history has additional turns.
use super::*;
use walkdir::WalkDir;

pub(super) struct Trae;

fn messages(sess: &Value, project: &Path) -> Chat {
    let mut chat = Chat {
        project: project.to_owned(),
        ..Default::default()
    };
    for message in sess["messages"].as_array().into_iter().flatten() {
        let Some(r) = message["role"].as_str().and_then(role) else {
            chat.skipped.other += 1;
            continue;
        };
        if message["status"]
            .as_str()
            .is_some_and(|s| s != "success" && s != "completed")
        {
            chat.skipped.other += 1;
            continue;
        }
        if let Some(media) = message["multiMedia"].as_array() {
            for item in media {
                chat.push_attachment(item, r, message["timestamp"].as_i64());
            }
        }
        if let Some(text) = message["content"].as_str() {
            plain(&mut chat, r, text.into(), message["timestamp"].as_i64());
        } else if message["content"].is_array() {
            crate::adapters::blocks(
                &mut chat,
                r,
                &message["content"],
                message["timestamp"].as_i64(),
            );
        } else {
            chat.skipped.other += 1;
        }
    }

    chat
}

// Defer publishing entries until the database cursor finishes. A bad cache
// value affects only that value, a failed SQL query invalidates this workspace.
fn workspace<T>(
    db_path: &Path,
    project: &Path,
    wanted: Option<&str>,
    issues: &mut ScanIssues,
    convert: &impl Fn(&str, &Value, &Path) -> Entry<T>,
) -> Result<Vec<(String, Entry<T>)>> {
    let db = open(db_path, false)?;
    let mut stmt = db.prepare(
        "SELECT value FROM ItemTable WHERE key GLOB 'memento/icube-ai-ng-chat-storage-*'",
    )?;
    let mut rows = stmt.query([])?;
    let mut out = Vec::new();
    while let Some(row) = rows.next()? {
        let cache = row
            .get_ref(0)?
            .as_bytes()
            .ok()
            .and_then(|data| serde_json::from_slice::<Value>(data).ok());
        let Some(sessions) = cache.as_ref().and_then(|v| v["list"].as_array()) else {
            issues.record("trae", "cache");
            continue;
        };
        for sess in sessions {
            let Some(id) = sess["sessionId"]
                .as_str()
                .filter(|id| !id.trim().is_empty())
            else {
                issues.record("trae", "session_meta");
                continue;
            };
            if wanted.is_some_and(|w| w != id) {
                continue;
            }
            // Keep the ID even when there is no completed message. An
            // interrupted or malformed namesake must not select a different chat.
            let item = if sess["messages"].is_array() {
                convert(id, sess, project)
            } else {
                Entry::Invalid("session_meta")
            };
            out.push((id.to_owned(), item));
        }
    }
    Ok(out)
}

fn scan<T>(
    root: &Path,
    wanted: Option<&str>,
    issues: &mut ScanIssues,
    convert: impl Fn(&str, &Value, Chat) -> T,
) -> BTreeMap<String, T> {
    scan_entries(root, wanted, issues, |id, sess, project| {
        let chat = messages(sess, project);
        if chat.messages.is_empty() {
            Entry::Empty
        } else {
            Entry::Ready(convert(id, sess, chat))
        }
    })
}

fn scan_entries<T>(
    root: &Path,
    wanted: Option<&str>,
    issues: &mut ScanIssues,
    convert: impl Fn(&str, &Value, &Path) -> Entry<T>,
) -> BTreeMap<String, T> {
    if root.is_symlink() || !root.is_dir() {
        return BTreeMap::new();
    }
    let mut out = Vec::new();
    for entry in WalkDir::new(root).min_depth(1).max_depth(1) {
        let Ok(entry) = entry else {
            issues.record("trae", "inaccessible");
            continue;
        };
        if !entry.file_type().is_dir() {
            continue;
        }
        let map = entry.path().join("workspace.json");
        let db = entry.path().join("state.vscdb");
        if !issues.available("trae", &db, false) || !issues.available("trae", &map, false) {
            continue;
        }
        let info = crate::open_transcript(&map).ok().and_then(|(file, _)| {
            serde_json::from_reader::<_, Value>(std::io::BufReader::new(file)).ok()
        });
        let Some(info) = info.filter(Value::is_object) else {
            issues.record("trae", "workspace");
            continue;
        };
        // Remote and multi-root workspaces may not have a local folder.
        let Some(project) = info["folder"].as_str().and_then(folder_from_url) else {
            continue;
        };
        let Ok(entries) = workspace(&db, &project, wanted, issues, &convert) else {
            issues.record("trae", "store");
            continue;
        };
        out.extend(entries);
    }
    unique("trae", out, issues)
}

impl Store for Trae {
    fn session_directory(&self, home: &Path) -> Option<std::path::PathBuf> {
        Some(home.to_owned())
    }
    fn name(&self) -> &'static str {
        "trae"
    }
    fn replies(
        &self,
        path: &Path,
        window: crate::desk::Window,
        issues: &mut ScanIssues,
    ) -> Result<ReplyTimes> {
        // The cache has no per-message index. Do not decode idle workspaces
        // on every poll. Recheck all IDs on changes to reject ambiguous keys.
        let mut dirty = false;
        for entry in std::fs::read_dir(path)? {
            match entry.and_then(|e| Ok((e.file_type()?, e.path()))) {
                Ok((kind, folder))
                    if kind.is_dir()
                        && changed(&folder.join("state.vscdb"), window.since, "trae", issues) =>
                {
                    dirty = true;
                    break;
                }
                Err(_) => issues.record("trae", "inaccessible"),
                _ => {}
            }
        }
        if !dirty {
            return Ok(ReplyTimes::new());
        }
        // Check timestamps before projecting the message content. Repeated
        // overlap queries should not decode every stored image and tool log.
        Ok(scan_entries(path, None, issues, |_, sess, project| {
            let time = sess["messages"]
                .as_array()
                .into_iter()
                .flatten()
                .filter(|m| {
                    m["role"] == "assistant"
                        && matches!(m["status"].as_str(), Some("success" | "completed"))
                })
                .filter_map(|m| window.event_time(m["timestamp"].as_i64()))
                .max();
            match time {
                Some(t) if !messages(sess, project).messages.is_empty() => Entry::Ready(t),
                _ => Entry::Empty,
            }
        }))
    }
    fn list(&self, path: &Path, issues: &mut ScanIssues) -> Result<Vec<Summary>> {
        let rows = scan(path, None, issues, |id, sess, chat| Summary {
            key: key(self.name(), id),
            app: self.name(),
            title: title(&chat),
            project: chat.project,
            updated: sess["updatedAt"].as_u64().unwrap_or(0),
        });
        Ok(rows.into_values().collect())
    }
    fn batch_reader(&'static self, path: &Path) -> Result<BatchReader> {
        let mut entries = scan(path, None, &mut ScanIssues::default(), |_, _, chat| chat);
        Ok(Box::new(move |id| {
            entries
                .remove(id)
                .context("Missing or ambiguous TRAE workspace session")
        }))
    }
    fn read(&self, path: &Path, id: &str) -> Result<Chat> {
        scan(path, Some(id), &mut ScanIssues::default(), |_, _, chat| {
            chat
        })
        .remove(id)
        .context("Missing or ambiguous TRAE workspace session")
    }
}
