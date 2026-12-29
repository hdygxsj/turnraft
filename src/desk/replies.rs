//! Read terminal events only. No titles, paths, or message bodies cross the bridge.
use super::*;
use std::collections::BTreeSet;
use std::io::{Seek, SeekFrom};

#[derive(Clone, Copy)]
pub(crate) struct Window {
    pub since: u64,
    pub until: u64,
}
impl Window {
    pub fn contains(self, ts: Option<i64>) -> bool {
        ts.and_then(|t| u64::try_from(t).ok())
            .is_some_and(|t| t > self.since && t <= self.until)
    }

    pub fn tail(self, path: &Path, app: &str) -> Result<bool> {
        let (mut file, meta) = open_transcript(path)?;
        let modified = meta
            .modified()?
            .duration_since(UNIX_EPOCH)
            .unwrap_or_default()
            .as_millis();
        if modified <= self.since as u128 {
            return Ok(false);
        }
        const LIMIT: u64 = 256 * 1024;
        file.seek(SeekFrom::Start(meta.len().saturating_sub(LIMIT)))?;
        let mut bytes = Vec::new();
        file.take(LIMIT).read_to_end(&mut bytes)?;
        for line in bytes.rsplit(|b| *b == b'\n') {
            let Ok(v) = serde_json::from_slice::<Value>(line) else {
                continue;
            };
            let message = &v["message"];
            let done = match app {
                "codex" => v["type"] == "event_msg" && v["payload"]["type"] == "task_complete",
                "claude" | "qoder-cli" => {
                    v["type"] == "assistant"
                        && v["isSidechain"] != true
                        && v["isApiErrorMessage"] != true
                        && message["model"] != "<synthetic>"
                        && message["stop_reason"] == "end_turn"
                }
                // Cursor does not guarantee a terminal marker. Only signal explicitly
                // timestamped text as new, never infer a reply from the file's mtime.
                "cursor" => {
                    v["role"] == "assistant"
                        && message["content"].as_array().is_some_and(|parts| {
                            parts.iter().any(|part| {
                                part["type"] == "text"
                                    && part["text"].as_str().is_some_and(|s| !s.trim().is_empty())
                            })
                        })
                }
                _ => false,
            };
            if done && self.contains(adapters::timestamp(&v)) {
                return Ok(true);
            }
        }
        Ok(false)
    }
}

impl Library {
    pub fn completed(&self, since: u64) -> Result<Value> {
        self.reply_events(since, None)
    }
    pub(super) fn reply_events(&self, since: u64, agents: Option<Vec<String>>) -> Result<Value> {
        let until = Utc::now().timestamp_millis() as u64;
        let window = Window { since, until };
        let enabled = |name: &str| {
            agents
                .as_ref()
                .is_none_or(|apps| apps.iter().any(|a| a == name))
        };
        let mut keys = BTreeSet::new();
        let mut unavailable = BTreeSet::new();
        for app in ADAPTERS
            .iter()
            .map(|app| app.name())
            .filter(|name| enabled(name))
        {
            let (files, issues) = self.sources_for(Some(app));
            if issues > 0 {
                unavailable.insert(app);
            }
            let mut index = HashMap::new();
            for source in files {
                index
                    .entry(source.key)
                    .and_modify(|p| *p = None)
                    .or_insert(Some(source.path));
            }
            for (key, path) in index {
                match path.map(|p| window.tail(&p, app)) {
                    Some(Ok(true)) => {
                        keys.insert(key);
                    }
                    Some(Ok(false)) => {}
                    _ => {
                        unavailable.insert(app);
                    }
                }
            }
        }
        for &store in STORES {
            let app = store.name();
            if !enabled(app) {
                continue;
            }
            let Some(path) = self.homes.get(app) else {
                if self.relative_root(app) {
                    unavailable.insert(app);
                }
                continue;
            };
            let dir = store.session_directory(path);
            let mut issues = ScanIssues::default();
            if !issues.available(app, dir.as_deref().unwrap_or(path), dir.is_some()) {
                if issues.total() > 0 {
                    unavailable.insert(app);
                }
                continue;
            }
            if dir.is_none() && !stores::changed(path, since) {
                continue;
            }
            match store.replies(path, window) {
                Ok(ids) => keys.extend(ids.into_iter().map(|id| format!("{app}:{id}"))),
                Err(_) => {
                    unavailable.insert(app);
                }
            }
        }
        Ok(json!({"until":until,"keys":keys,"unavailable":unavailable}))
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use rusqlite::Connection;

    fn replies(app: &str, path: &Path) -> Vec<String> {
        STORES
            .iter()
            .find(|s| s.name() == app)
            .unwrap()
            .replies(
                path,
                Window {
                    since: 100,
                    until: 200,
                },
            )
            .unwrap()
    }

    #[test]
    fn both_opencode_generations_ignore_tool_steps_copies_and_superseded_rows() {
        let tmp = tempfile::tempdir().unwrap();
        let path = tmp.path().join("oc.db");
        let db = Connection::open(&path).unwrap();
        db.execute_batch(r#"
        CREATE TABLE session(id TEXT,parent_id TEXT,time_archived INTEGER,revert TEXT);
        INSERT INTO session(id) VALUES('old'),('moved'),('busy'),('copy'),('error');
        CREATE TABLE message(session_id TEXT,time_updated INTEGER,data TEXT);
        INSERT INTO message VALUES
          ('old',120,'{"role":"assistant","finish":"stop","time":{"completed":120}}'),
          ('moved',120,'{"role":"assistant","finish":"stop","time":{"completed":120}}'),
          ('busy',120,'{"role":"assistant","finish":"tool-calls","time":{"completed":120}}'),
          ('copy',120,'{"role":"assistant","providerID":"turnraft","finish":"stop","time":{"completed":120}}'),
          ('error',120,'{"role":"assistant","finish":"stop","error":{},"time":{"completed":120}}');
        "#).unwrap();
        assert_eq!(replies("opencode", &path), ["old", "moved"]);
        db.execute_batch(r#"
        CREATE TABLE session_v2 AS SELECT * FROM session WHERE id='moved';
        UPDATE session_v2 SET time_archived=140;
        INSERT INTO session_v2(id) VALUES('new'),('copy2');
        CREATE TABLE session_message(session_id TEXT,type TEXT,time_updated INTEGER,data TEXT);
        INSERT INTO session_message VALUES
          ('new','assistant',200,'{"finish":"stop","time":{"completed":200}}'),
          ('copy2','assistant',200,'{"model":{"providerID":"turnraft"},"finish":"stop","time":{"completed":200}}');
        "#).unwrap();
        let mut ids = replies("opencode", &path);
        ids.sort();
        assert_eq!(ids, ["new", "old"]);
    }

    #[test]
    fn new_qoder_requires_visible_terminal_text_from_a_live_local_session() {
        let tmp = tempfile::tempdir().unwrap();
        let path = tmp.path().join("q.db");
        let db = Connection::open(&path).unwrap();
        db.execute_batch(r#"
        CREATE TABLE chat_sessions(session_id TEXT,title TEXT,cwd TEXT,updated_at INTEGER,deleted_at INTEGER,archived INTEGER,session_kind TEXT,execution_kind TEXT);
        CREATE TABLE chat_session_messages(session_id TEXT,role TEXT,source TEXT,updated_at INTEGER,status TEXT,has_visible_content INTEGER,payload_json TEXT);
        INSERT INTO chat_sessions(session_id,execution_kind) VALUES('ok','local'),('busy','local'),('import','local'),('remote','remote');
        INSERT INTO chat_session_messages SELECT session_id,'assistant','native',150,'completed',1,'{"completedAt":"1970-01-01T00:00:00.150Z","parts":[{"type":"text","text":"private"}]}' FROM chat_sessions;
        UPDATE chat_session_messages SET status='streaming' WHERE session_id='busy';
        UPDATE chat_session_messages SET source='cli-import' WHERE session_id='import';
        "#).unwrap();
        assert_eq!(replies("new-qoder", &path), ["ok"]);
    }

    #[test]
    fn tail_requires_timestamp_and_native_marker_in_window() {
        let file = tempfile::NamedTempFile::new().unwrap();
        let w = Window {
            since: 100,
            until: 200,
        };
        for (app, line, expected) in [
            (
                "claude",
                json!({"type":"assistant","message":{"model":"<synthetic>","stop_reason":"end_turn"}}),
                false,
            ),
            (
                "qoder-cli",
                json!({"type":"assistant","message":{"stop_reason":"end_turn"}}),
                true,
            ),
            (
                "cursor",
                json!({"role":"assistant","message":{"content":[{"type":"text","text":"done"}]}}),
                true,
            ),
            (
                "cursor",
                json!({"role":"assistant","message":{"content":[{"type":"tool_use"}]}}),
                false,
            ),
            (
                "codex",
                json!({"type":"event_msg","payload":{"type":"task_complete"}}),
                true,
            ),
        ] {
            for (ms, in_range) in [(100, false), (101, true), (200, true), (201, false)] {
                let mut record = line.clone();
                record["timestamp"] = json!(format!("1970-01-01T00:00:00.{ms}Z"));
                fs::write(file.path(), format!("{record}\n{record}\n{{")).unwrap();
                assert_eq!(w.tail(file.path(), app).unwrap(), expected && in_range);
            }
        }
    }

    #[test]
    fn trae_reports_only_success_in_the_local_workspace_cache() {
        let tmp = tempfile::tempdir().unwrap();
        let dir = tmp.path().join("folder");
        fs::create_dir(&dir).unwrap();
        fs::write(
            dir.join("workspace.json"),
            r#"{"folder":"file:///tmp/sample"}"#,
        )
        .unwrap();
        let db = Connection::open(dir.join("state.vscdb")).unwrap();
        db.execute_batch(r#"
        CREATE TABLE ItemTable(key TEXT,value TEXT);
        INSERT INTO ItemTable VALUES('memento/icube-ai-ng-chat-storage-x','{"list":[
          {"sessionId":"yes","messages":[{"role":"assistant","status":"success","timestamp":151,"content":"private"}]},
          {"sessionId":"no","messages":[{"role":"assistant","status":"pending","timestamp":155,"content":"private"}]}]}');
        "#).unwrap();
        assert_eq!(replies("trae", tmp.path()), ["yes"]);
    }
}
