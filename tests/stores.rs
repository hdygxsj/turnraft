//! Minimal, synthetic stores. Never use the developer's application databases.
use rusqlite::Connection;
use serde_json::{json, Value};
use std::{
    fs,
    path::PathBuf,
    process::{Command, Output},
};
use tempfile::TempDir;
use url::Url;
use uuid::Uuid;

const OPEN_CODE:&str="
CREATE TABLE project(id TEXT PRIMARY KEY,worktree,time_created,time_updated,sandboxes);
CREATE TABLE session(id TEXT PRIMARY KEY,project_id,slug,title,directory,version,time_created,time_updated,parent_id,time_archived,revert);
CREATE TABLE message(id TEXT PRIMARY KEY,session_id,time_created,time_updated,data);
CREATE TABLE part(id TEXT PRIMARY KEY,session_id,message_id,time_created,time_updated,data);";
const NEW_QODER:&str="
CREATE TABLE workspaces(workspace_id PRIMARY KEY,name,workspace_source,root_paths_json,product_mode,created_at,updated_at,archived,deleted_at);
CREATE TABLE chat_sessions(session_id PRIMARY KEY,title,cwd,workspace_id,product_mode,execution_kind,model,permission_mode,extra_json,created_at,updated_at,execution_target_json,message_envelope_version,deleted_at,archived,session_kind);
CREATE TABLE chat_session_messages(session_id,message_id,turn_id,sequence,payload_json,source,created_at,updated_at,role,turn_started_at,has_visible_content,payload_bytes,payload_hash,payload_schema_version,status DEFAULT 'completed',PRIMARY KEY(session_id,message_id));
CREATE TABLE chat_session_search_segments(session_id,message_id,turn_id,sequence,position,segment_id,text,normalized_text);";

struct Fixture {
    dir: TempDir,
    project: PathBuf,
}
impl Fixture {
    fn new() -> Self {
        let dir = tempfile::tempdir().unwrap();
        let base = dir.path();
        let project = base.join("studio/示例 app");
        fs::create_dir_all(&project).unwrap();
        for sub in ["codex", "claude", "qoder", "trae/abc"] {
            fs::create_dir_all(base.join(sub)).unwrap();
        }
        fs::write(
            base.join("trae/abc/workspace.json"),
            json!({"folder":Url::from_directory_path(&project).unwrap().to_string()}).to_string(),
        )
        .unwrap();
        let trae = Connection::open(base.join("trae/abc/state.vscdb")).unwrap();
        trae.execute_batch("CREATE TABLE ItemTable(key TEXT PRIMARY KEY,value BLOB);")
            .unwrap();
        let rows = json!({"list":[{"sessionId":"demo","updatedAt":1234,"messages":[
           {"role":"user","content":"中文\nfirst","status":"success","timestamp":1000},
           {"role":"assistant","content":"response","status":"success","timestamp":1001},
           {"role":"user","content":"next","status":"success","timestamp":1002},
           {"role":"assistant","content":"done","status":"success","timestamp":1003}
        ]}]});
        trae.execute(
            "INSERT INTO ItemTable VALUES('memento/icube-ai-ng-chat-storage-fixture',?1)",
            [rows.to_string().as_bytes()],
        )
        .unwrap();
        for (name, schema) in [("open.db", OPEN_CODE), ("qoder.db", NEW_QODER)] {
            Connection::open(base.join(name))
                .unwrap()
                .execute_batch(schema)
                .unwrap();
        }
        Self { dir, project }
    }
    fn command(&self, args: &[&str]) -> Output {
        let mut c = Command::new(env!("CARGO_BIN_EXE_turnraft"));
        for (name, sub) in [
            ("CLAUDE_CONFIG_DIR", "claude"),
            ("CODEX_HOME", "codex"),
            ("TURNRAFT_QODER_HOME", "qoder"),
            ("TURNRAFT_NEW_QODER_DB", "qoder.db"),
            ("TURNRAFT_OPENCODE_DB", "open.db"),
            ("TURNRAFT_TRAE_STORAGE", "trae"),
            ("TURNRAFT_CURSOR_HOME", "cursor"),
        ] {
            c.env(name, self.dir.path().join(sub));
        }
        c.args(args).arg("--json").output().unwrap()
    }
    fn run(&self, args: &[&str]) -> Value {
        let out = self.command(args);
        assert!(
            out.status.success(),
            "{}",
            String::from_utf8_lossy(&out.stderr)
        );
        serde_json::from_slice(&out.stdout).unwrap()
    }
}

#[test]
fn structured_stores_round_trip_through_each_other() {
    let f = Fixture::new();
    let original = f.run(&["preview", "trae:demo"]);
    assert_eq!(original["targets"].as_array().unwrap().len(), 5);
    let mut source = "trae:demo".to_string();
    for target in [
        "opencode",
        "new-qoder",
        "qoder-cli",
        "claude",
        "codex",
        "new-qoder",
    ] {
        let r = f.run(&["migrate", &source, "--to", target]);
        assert_eq!(r["count"], 4);
        source = format!("{}:{}", target, r["id"].as_str().unwrap());
        let p = f.run(&["preview", &source]);
        let choices = p["targets"].as_array().unwrap();
        assert!(
            !choices.contains(&json!(target))
                && !choices.contains(&json!("trae"))
                && !choices.contains(&json!("cursor"))
        );
        assert_eq!(p["chat"]["messages"], original["chat"]["messages"]);
    }
    let db = Connection::open(f.dir.path().join("qoder.db")).unwrap();
    let count: i64 = db
        .query_row("SELECT count(*) FROM workspaces", [], |r| r.get(0))
        .unwrap();
    assert_eq!(count, 1);
    assert_eq!(
        f.run(&[
            "list",
            "--agent",
            "new-qoder",
            "--project",
            f.project.to_str().unwrap()
        ])["sessions"]
            .as_array()
            .unwrap()
            .len(),
        2
    );
    assert_eq!(
        f.run(&[
            "list",
            "--workspace",
            f.project.parent().unwrap().to_str().unwrap()
        ])["sessions"]
            .as_array()
            .unwrap()
            .len(),
        7
    );
    assert_eq!(
        f.run(&["list", "--project", "/other/studio/示例 app"])["sessions"],
        json!([])
    );
}
#[test]
fn interrupted_insert_rolls_back_all_destination_rows() {
    let f = Fixture::new();
    let db = Connection::open(f.dir.path().join("qoder.db")).unwrap();
    db.execute_batch("CREATE TRIGGER fail BEFORE INSERT ON chat_session_messages WHEN NEW.sequence=3 BEGIN SELECT RAISE(ABORT,'test interrupted'); END;").unwrap();
    let r = f.command(&["migrate", "trae:demo", "--to", "new-qoder"]);
    assert!(!r.status.success() && String::from_utf8_lossy(&r.stderr).contains("test interrupted"));
    for table in [
        "chat_sessions",
        "chat_session_messages",
        "chat_session_search_segments",
        "workspaces",
    ] {
        let count: i64 = db
            .query_row(&format!("SELECT count(*) FROM {table}"), [], |r| r.get(0))
            .unwrap();
        assert_eq!(count, 0);
    }
}
#[test]
fn unsupported_database_is_not_a_target() {
    let f = Fixture::new();
    Connection::open(f.dir.path().join("open.db"))
        .unwrap()
        .execute_batch("DROP TABLE part")
        .unwrap();
    let p = f.run(&["preview", "trae:demo"]);
    assert!(!p["targets"]
        .as_array()
        .unwrap()
        .contains(&json!("opencode")));
    assert!(!f
        .command(&["migrate", "trae:demo", "--to", "trae"])
        .status
        .success());
}
#[test]
fn cursor_resolves_only_known_projects_and_excludes_subagents() {
    let f = Fixture::new();
    let base = f.dir.path().join("cursor");
    let meta = base.join("Library/Application Support/Cursor/User/workspaceStorage/example");
    fs::create_dir_all(&meta).unwrap();
    fs::write(
        meta.join("workspace.json"),
        json!({"folder":Url::from_directory_path(&f.project).unwrap().to_string()}).to_string(),
    )
    .unwrap();
    let id = Uuid::new_v4();
    let slug = f
        .project
        .to_str()
        .unwrap()
        .trim_start_matches('/')
        .replace('/', "-");
    let dir = base
        .join(".cursor/projects")
        .join(slug)
        .join("agent-transcripts")
        .join(id.to_string());
    fs::create_dir_all(dir.join("subagents")).unwrap();
    let record = json!({"role":"user","message":{"content":[{"type":"text","text":"<timestamp>0</timestamp>\n<user_query>hello</user_query>"}]}});
    fs::write(dir.join(format!("{id}.jsonl")), record.to_string()).unwrap();
    fs::write(dir.join("subagents/child.jsonl"), record.to_string()).unwrap();
    let list = f.run(&["list", "--agent", "cursor"]);
    assert_eq!(list["sessions"].as_array().unwrap().len(), 1);
    let key = list["sessions"][0]["key"].as_str().unwrap();
    assert_eq!(list["sessions"][0]["title"], "hello");
    assert_eq!(
        f.run(&["preview", key])["chat"]["project"],
        json!(f.project)
    );
    fs::remove_file(meta.join("workspace.json")).unwrap();
    assert_eq!(f.run(&["preview", key])["targets"], json!([]));
}
