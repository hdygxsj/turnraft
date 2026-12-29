//! Read terminal events only. No titles, paths, or message bodies cross the bridge.
use super::*;
use std::collections::{BTreeMap, BTreeSet};
use std::io::{Seek, SeekFrom};

#[derive(Clone, Copy)]
pub(crate) struct Window {
    pub since: u64,
    pub until: u64,
}
impl Window {
    pub fn event_time(self, ts: Option<i64>) -> Option<u64> {
        ts.and_then(|t| u64::try_from(t).ok())
            .filter(|&t| t > self.since && t <= self.until)
    }

    pub fn tail(
        self,
        path: &Path,
        app: &'static str,
        issues: &mut ScanIssues,
    ) -> Result<Option<u64>> {
        let (mut file, meta) = open_transcript(path)?;
        let modified = meta
            .modified()?
            .duration_since(UNIX_EPOCH)
            .unwrap_or_default()
            .as_millis();
        if modified < self.since as u128 {
            return Ok(None);
        }
        const LIMIT: u64 = 256 * 1024;
        // Read one extra byte to distinguish a cut first line from a broken
        // record. A partial last line can be retried on the next overlapping poll.
        let start = meta.len().saturating_sub(LIMIT);
        file.seek(SeekFrom::Start(start.saturating_sub(1)))?;
        let mut bytes = Vec::new();
        file.take(meta.len().min(LIMIT + 1))
            .read_to_end(&mut bytes)?;
        let mut latest = None;
        for (i, line) in bytes.split(|b| *b == b'\n').enumerate() {
            if (i == 0 && start > 0) || line.trim_ascii().is_empty() {
                continue;
            }
            let Ok(v) = serde_json::from_slice::<Value>(line) else {
                issues.record(app, "transcript");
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
            if done {
                latest = latest.max(self.event_time(adapters::timestamp(&v)));
            }
        }
        Ok(latest)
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
        let mut times = BTreeMap::new();
        let mut unavailable = BTreeSet::new();
        for app in ADAPTERS
            .iter()
            .map(|app| app.name())
            .filter(|name| enabled(name))
        {
            let (files, mut issues) = self.discover(Some(app));
            let mut index = HashMap::new();
            for source in files {
                index
                    .entry(source.key)
                    .and_modify(|p| *p = None)
                    .or_insert(Some(source.path));
            }
            for (key, path) in index {
                match path.map(|p| window.tail(&p, app, &mut issues)) {
                    Some(Ok(Some(time))) => {
                        times.insert(key, time);
                    }
                    Some(Ok(None)) => {}
                    _ => issues.record(app, "transcript"),
                }
            }
            if issues.total() > 0 {
                unavailable.insert(app);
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
            if dir.is_some() || stores::changed(path, since, app, &mut issues) {
                match store.replies(path, window, &mut issues) {
                    Ok(entries) => times.extend(
                        entries
                            .into_iter()
                            .map(|(id, t)| (format!("{app}:{id}"), t)),
                    ),
                    Err(_) => issues.record(app, "store"),
                }
            }
            if issues.total() > 0 {
                unavailable.insert(app);
            }
        }
        let keys = times.keys().collect::<Vec<_>>();
        Ok(json!({"until":until,"keys":keys,"times":times,"unavailable":unavailable}))
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use rusqlite::Connection;

    fn replies(app: &'static str, path: &Path) -> Value {
        let mut lib = Library::new(PathBuf::new(), PathBuf::new());
        lib.homes.insert(app, path.to_owned());
        lib.reply_events(100, Some(vec![app.to_owned()])).unwrap()
    }

    #[test]
    fn cursor_retries_a_partial_session_without_changing_an_earlier_reply_time() {
        let tmp = tempfile::tempdir().unwrap();
        let file = |id: Uuid| {
            let folder = tmp
                .path()
                .join(".cursor/projects/demo/agent-transcripts")
                .join(id.to_string());
            fs::create_dir_all(&folder).unwrap();
            folder.join(format!("{id}.jsonl"))
        };
        let ready = file(Uuid::new_v4());
        let late = file(Uuid::new_v4());
        let text = |ms| {
            json!({"role":"assistant","timestamp":format!("1970-01-01T00:00:00.{ms}Z"),"message":{"content":[{"type":"text","text":"private"}]}}).to_string()
        };
        fs::write(&ready, format!("{}\n{}", text(190), text(160))).unwrap();
        fs::write(&late, "{").unwrap();
        let first = replies("cursor", tmp.path());
        assert_eq!(first["unavailable"], json!(["cursor"]));
        assert_eq!(first["keys"].as_array().unwrap().len(), 1);
        let key = first["keys"][0].as_str().unwrap();
        assert_eq!(first["times"][key], 190);
        // The second event is older than the first poll's cutoff, but the
        // caller has retained its original lower bound for this source.
        fs::write(late, text(140)).unwrap();
        let second = replies("cursor", tmp.path());
        assert_eq!(second["unavailable"], json!([]));
        assert_eq!(second["times"][key], 190);
        assert_eq!(second["keys"].as_array().unwrap().len(), 2);
        assert!(second["times"]
            .as_object()
            .unwrap()
            .values()
            .any(|t| *t == 140));
        assert!(!second.to_string().contains("private"));
    }

    #[test]
    fn truncated_tail_skips_the_cut_prefix_but_flags_broken_records() {
        let tmp = tempfile::tempdir().unwrap();
        let dir = tmp.path().join("sessions/2026/01/01");
        fs::create_dir_all(&dir).unwrap();
        let id = Uuid::new_v4();
        let path = dir.join(format!("rollout-{id}.jsonl"));
        let event = |ms| json!({"type":"event_msg","timestamp":format!("1970-01-01T00:00:00.{ms}Z"),"payload":{"type":"task_complete"}});
        let text = format!("{}\n{}\n{}\n", "x".repeat(300000), event(180), event(155));
        fs::write(&path, &text).unwrap();
        let first = replies("codex", tmp.path());
        let key = format!("codex:{id}");
        assert_eq!(first["times"][&key], 180);
        assert_eq!(first["keys"], json!([key]));
        assert_eq!(first["unavailable"], json!([]));
        fs::write(path, text + "bad\n").unwrap();
        let second = replies("codex", tmp.path());
        assert_eq!(second["times"][&key], 180);
        assert_eq!(second["unavailable"], json!(["codex"]));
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
        assert_eq!(
            replies("opencode", &path)["times"],
            json!({"opencode:moved":120,"opencode:old":120})
        );
        db.execute_batch(r#"
        CREATE TABLE session_v2 AS SELECT * FROM session WHERE id='moved';
        UPDATE session_v2 SET time_archived=140;
        INSERT INTO session_v2(id) VALUES('new'),('copy2');
        CREATE TABLE session_message(session_id TEXT,type TEXT,time_updated INTEGER,data TEXT);
        INSERT INTO session_message VALUES
          ('new','assistant',200,'{"finish":"stop","time":{"completed":200}}'),
          ('copy2','assistant',200,'{"model":{"providerID":"turnraft"},"finish":"stop","time":{"completed":200}}');
        "#).unwrap();
        db.execute_batch(r#"
        INSERT INTO message VALUES ('old',150,'{"role":"assistant","finish":"stop","time":{"completed":150}}'),
           ('old',140,'{"role":"assistant","finish":"stop","time":{"completed":140}}'),
           ('error',190,'malformed');
        "#).unwrap();
        let result = replies("opencode", &path);
        assert_eq!(
            result["times"],
            json!({"opencode:new":200,"opencode:old":150})
        );
        assert_eq!(result["unavailable"], json!(["opencode"]));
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
        let result = replies("new-qoder", &path);
        assert_eq!(result["times"], json!({"new-qoder:ok":150}));
        assert_eq!(result["unavailable"], json!([]));
        db.execute_batch("INSERT INTO chat_session_messages VALUES('busy','assistant','native',160,'completed',1,'broken')").unwrap();
        let partial = replies("new-qoder", &path);
        assert_eq!(partial["times"], result["times"]);
        assert_eq!(partial["unavailable"], json!(["new-qoder"]));
        assert!(!partial.to_string().contains("private"));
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
                assert_eq!(
                    w.tail(file.path(), app, &mut ScanIssues::default())
                        .unwrap(),
                    (expected && in_range).then_some(ms)
                );
            }
        }
    }

    #[test]
    fn trae_marks_an_inaccessible_store_even_without_other_changes() {
        let tmp = tempfile::tempdir().unwrap();
        fs::create_dir_all(tmp.path().join("folder/state.vscdb")).unwrap();
        let result = replies("trae", tmp.path());
        assert_eq!(result["times"], json!({}));
        assert_eq!(result["unavailable"], json!(["trae"]));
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
        db.execute_batch(
            "INSERT INTO ItemTable VALUES('memento/icube-ai-ng-chat-storage-other','broken')",
        )
        .unwrap();
        let result = replies("trae", tmp.path());
        assert_eq!(result["times"], json!({"trae:yes":151}));
        assert_eq!(result["unavailable"], json!(["trae"]));
        assert!(!result.to_string().contains("private"));
    }
}
