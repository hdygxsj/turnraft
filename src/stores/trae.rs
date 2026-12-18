//! Read the local workspace snapshot. This cache cannot safely serve as a
//! destination or tell us whether the remote history has additional turns.
use super::*;
use std::fs;
use walkdir::WalkDir;

pub(super) struct Trae;
impl Trae {
    fn scan(&self, root: &Path, wanted: Option<&str>) -> Result<Vec<(Summary, Chat)>> {
        let mut out = vec![];
        if !root.is_dir() || root.is_symlink() {
            return Ok(out);
        }
        for e in WalkDir::new(root).min_depth(1).max_depth(1) {
            let e = e?;
            if !e.file_type().is_dir() {
                continue;
            }
            let map = e.path().join("workspace.json");
            let path = e.path().join("state.vscdb");
            if !path.is_file() || !map.is_file() || map.is_symlink() || path.is_symlink() {
                continue;
            }
            let Ok(info) = serde_json::from_slice::<Value>(&fs::read(map)?) else {
                continue;
            };
            let Some(dir) = info["folder"].as_str().and_then(folder_from_url) else {
                continue;
            };
            let db = open(&path, false)?;
            let mut stmt = db.prepare(
                "SELECT value FROM ItemTable WHERE key GLOB 'memento/icube-ai-ng-chat-storage-*'",
            )?;
            let mut rows = stmt.query([])?;
            while let Some(row) = rows.next()? {
                let Ok(cache) = serde_json::from_slice::<Value>(row.get_ref(0)?.as_bytes()?) else {
                    continue;
                };
                for sess in cache["list"].as_array().into_iter().flatten() {
                    let Some(id) = sess["sessionId"].as_str() else {
                        continue;
                    };
                    if wanted.is_some_and(|w| w != id) {
                        continue;
                    }
                    let mut chat = Chat {
                        project: dir.clone(),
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
                            chat.skipped.other += media.len();
                        }
                        if let Some(text) = message["content"].as_str() {
                            plain(&mut chat, r, text.into(), message["timestamp"].as_i64());
                        } else {
                            chat.skipped.other += 1;
                        }
                    }
                    if chat.messages.is_empty() {
                        continue;
                    }
                    let summary = Summary {
                        key: key(self.name(), id),
                        app: self.name(),
                        title: title(&chat),
                        project: dir.clone(),
                        updated: sess["updatedAt"].as_u64().unwrap_or(0),
                    };
                    out.push((summary, chat));
                }
            }
        }
        Ok(out)
    }
}
impl Store for Trae {
    fn name(&self) -> &'static str {
        "trae"
    }
    fn list(&self, path: &Path) -> Result<Vec<Summary>> {
        Ok(self.scan(path, None)?.into_iter().map(|(s, _)| s).collect())
    }
    fn read(&self, path: &Path, id: &str) -> Result<Chat> {
        let mut rows = self.scan(path, Some(id))?;
        ensure!(
            rows.len() == 1,
            "Missing or ambiguous TRAE workspace session"
        );
        Ok(rows.pop().unwrap().1)
    }
}
