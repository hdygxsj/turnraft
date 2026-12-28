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

const OPEN_CODE: &str = include_str!("fixtures/opencode.sql");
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
        c.env_clear().env("HOME", self.dir.path());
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
    let support = if cfg!(target_os = "linux") {
        ".config"
    } else {
        "Library/Application Support"
    };
    let meta = base
        .join(support)
        .join("Cursor/User/workspaceStorage/example");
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

#[test]
fn paired_tools_round_trip_through_all_five_destinations() {
    let f = Fixture::new();
    let id = Uuid::new_v4();
    let dir = f.dir.path().join("codex/sessions/2026/12/19");
    fs::create_dir_all(&dir).unwrap();
    let rows = [
        json!({"type":"session_meta","payload":{"cwd":f.project}}),
        json!({"type":"response_item","payload":{"type":"message","role":"user","content":"go"}}),
        json!({"type":"response_item","payload":{"type":"function_call","call_id":"call_01","name":"Read","arguments":"{\"path\":\"foo\"}"}}),
        json!({"type":"response_item","payload":{"type":"function_call_output","call_id":"call_01","output":"ok: 中文"}}),
        json!({"type":"response_item","payload":{"type":"function_call","call_id":"call_02","name":"Write","arguments":"{}"}}),
        json!({"type":"response_item","payload":{"type":"function_call_output","call_id":"call_02","output":"failed","is_error":true}}),
        json!({"type":"response_item","payload":{"type":"message","role":"assistant","content":"done"}}),
    ];
    fs::write(
        dir.join(format!("rollout-demo-{id}.jsonl")),
        rows.iter()
            .map(Value::to_string)
            .collect::<Vec<_>>()
            .join("\n"),
    )
    .unwrap();
    let mut key = format!("codex:{id}");
    for target in ["opencode", "new-qoder", "qoder-cli", "claude", "codex"] {
        let receipt = f.run(&["migrate", &key, "--to", target]);
        assert_eq!(receipt["preservation"]["native_pairs"], 2);
        key = format!("{target}:{}", receipt["id"].as_str().unwrap());
        let check = f.run(&["copy-check", &key, "--require-intact"]);
        assert_eq!(check[0]["status"], "match");
        assert_eq!(check[0]["saved"]["calls"], 2);
        assert_eq!(check[0]["saved"]["results"], 2);
        let preview = f.run(&["preview", &key]);
        let msgs = preview["chat"]["messages"].as_array().unwrap();
        assert_eq!(msgs.len(), 6);
        assert_eq!(msgs[1]["detail"]["name"], "Read");
        assert_eq!(msgs[2]["detail"]["id"], "call_01");
        assert_eq!(msgs[2]["text"], "ok: 中文");
        assert_eq!(msgs[3]["detail"]["id"], "call_02");
        assert_eq!(msgs[4]["detail"]["error"], true);
        assert_eq!(msgs[4]["text"], "failed");
        assert_eq!(msgs[5]["text"], "done");
        assert_eq!(preview["chat"]["skipped"]["tools"], 0);
    }
}

#[test]
fn cursor_activity_uses_turn_date_and_camel_case_tool() {
    let f = Fixture::new();
    let id = Uuid::new_v4().to_string();
    let folder = f
        .dir
        .path()
        .join("cursor/.cursor/projects/demo/agent-transcripts")
        .join(&id);
    fs::create_dir_all(&folder).unwrap();
    let user = json!({"role":"user","message":{"content":[{"type":"text","text":"<timestamp>Tuesday, Jun 2, 2026, 2:46 PM (UTC+8)</timestamp>\n<user_query>test</user_query>"}]}});
    let tool = json!({"role":"assistant","message":{"content":[{"type":"tool_use","name":"CallMcpTool","id":"a","input":{"server":"docs","toolName":"search"}}]}});
    fs::write(
        folder.join(format!("{id}.jsonl")),
        format!("{user}\n{tool}"),
    )
    .unwrap();
    let data = f.run(&["activity"]);
    let hit = &data["sessions"][0]["hits"][0];
    assert_eq!(hit["name"], "docs");
    assert_eq!(hit["tool"], "search");
    assert_eq!(hit["turn_time"], true);
    assert_eq!(
        hit["ts"],
        chrono::DateTime::parse_from_rfc3339("2026-06-02T06:46:00Z")
            .unwrap()
            .timestamp_millis()
    );
}

#[test]
fn scoped_search_and_preflight_read_trae_without_destination_probes() {
    let f = Fixture::new();
    let project = f.project.to_str().unwrap();
    let file = f.dir.path().join("open.db");
    fs::write(&file, b"incompatible database").unwrap();
    assert_eq!(f.run(&["list", "--agent", "trae"])["unreadable"], 0);
    assert_eq!(f.run(&["list", "--agent", "opencode"])["unreadable"], 1);
    let result = f.run(&["search", "FIRST", "--agent", "trae", "--project", project]);
    assert_eq!(result["unreadable"], 0);
    assert_eq!(result["items"].as_array().unwrap().len(), 1);
    assert_eq!(result["items"][0]["matched"], "first");
    assert_eq!(result["items"][0]["kind"], "user");
    let batch = f.run(&[
        "copy-project",
        project,
        "--from",
        "trae",
        "--to",
        "codex",
        "--dry-run",
    ]);
    assert_eq!(batch["ready"], 1);
    assert_eq!(
        batch["items"][0]["version"],
        f.run(&["preview", "trae:demo"])["version"]
    );
    assert_eq!(fs::read(&file).unwrap(), b"incompatible database");
}

#[cfg(target_os = "linux")]
#[test]
fn linux_reads_workspace_metadata_from_xdg_and_isolates_alternate_cursor_homes() {
    let f = Fixture::new();
    let root = f.dir.path().canonicalize().unwrap();
    let home = root.join("home");
    let config = root.join("Desktop config");
    let project = f.project.canonicalize().unwrap();
    let slug = project
        .to_str()
        .unwrap()
        .trim_start_matches('/')
        .replace('/', "-");
    let uid = Uuid::new_v4().to_string();
    let transcript = home
        .join(".cursor/projects")
        .join(slug)
        .join("agent-transcripts")
        .join(&uid);
    fs::create_dir_all(&transcript).unwrap();
    let record =
        json!({"role":"user","message":{"content":[{"type":"text","text":"Synthetic example"}]}});
    fs::write(transcript.join(format!("{uid}.jsonl")), record.to_string()).unwrap();
    let metadata = config.join("Cursor/User/workspaceStorage/demo");
    fs::create_dir_all(&metadata).unwrap();
    let folder = Url::from_directory_path(&project).unwrap().to_string();
    fs::write(
        metadata.join("workspace.json"),
        json!({"folder":folder}).to_string(),
    )
    .unwrap();
    let trae = config.join("Trae/User/workspaceStorage");
    fs::create_dir_all(trae.parent().unwrap()).unwrap();
    fs::rename(root.join("trae"), &trae).unwrap();
    let list = |custom: bool, setting: &std::path::Path| {
        let mut cli = Command::new(env!("CARGO_BIN_EXE_turnraft"));
        cli.env_clear()
            .current_dir(&root)
            .env("HOME", &home)
            .env("XDG_CONFIG_HOME", setting);
        if custom {
            cli.env("TURNRAFT_CURSOR_HOME", &home);
        }
        let out = cli.args(["list", "--json"]).output().unwrap();
        assert!(
            out.status.success(),
            "{}",
            String::from_utf8_lossy(&out.stderr)
        );
        serde_json::from_slice::<Value>(&out.stdout).unwrap()["sessions"]
            .as_array()
            .unwrap()
            .clone()
    };
    let rows = list(false, &config);
    assert_eq!(rows.len(), 2);
    let cursor = rows.iter().find(|row| row["app"] == "cursor").unwrap();
    assert_eq!(cursor["project"], json!(project));
    assert!(rows.iter().any(|r| r["app"] == "trae"));
    assert!(list(true, &config)
        .iter()
        .any(|r| r["app"] == "cursor" && r["project"] == ""));
    let relative = list(false, std::path::Path::new("Desktop config"));
    assert_eq!(relative.len(), 1);
    assert_eq!(relative[0]["project"], "");
    fs::rename(config, home.join(".config")).unwrap();
    assert_eq!(list(false, std::path::Path::new("")).len(), 2);
}

#[test]
fn single_copy_is_remembered_by_batches_across_all_destination_formats() {
    let f = Fixture::new();
    for target in ["new-qoder", "opencode", "claude", "codex", "qoder-cli"] {
        let receipt = f.run(&["copy", "trae:demo", "--to", target]);
        let skip = f.run(&["copy", "trae:demo", "--to", target, "--if-new"]);
        assert_eq!(skip["created"], false);
        assert_eq!(skip["review"]["previous"]["id"], receipt["id"]);
        assert_eq!(
            skip["review"]["previous"]["status"], "unchanged",
            "{target}"
        );
        let command = [
            "copy-project",
            f.project.to_str().unwrap(),
            "--from",
            "trae",
            "--to",
            target,
        ];
        let preview = f.run(&[command.as_slice(), &["--dry-run"]].concat());
        assert_eq!(preview["items"][0]["listed"][target], true, "{target}");
        let repeat = f.run(&command);
        assert_eq!(repeat["results"], json!([]));
        assert_eq!(repeat["previous"]["trae:demo"], receipt["id"]);
        let forced = f.run(&[command.as_slice(), &["--copy-again"]].concat());
        assert_ne!(forced["results"][0]["receipt"]["id"], receipt["id"]);
        assert_eq!(
            f.run(&command)["previous"]["trae:demo"],
            forced["results"][0]["receipt"]["id"]
        );
    }
}

#[test]
fn project_round_trips_do_not_multiply_unchanged_branches() {
    let f = Fixture::new();
    let project = f.project.to_str().unwrap();
    let id = Uuid::new_v4();
    let home = f.dir.path().join("codex/sessions/2026/01/01");
    fs::create_dir_all(&home).unwrap();
    let source = home.join(format!("rollout-initial-{id}.jsonl"));
    let records = format!(
        "{}\n{}\n",
        json!({"type":"session_meta","payload":{"id":id,"cwd":project}}),
        json!({"type":"event_msg","payload":{"type":"user_message","message":"independent question"}})
    );
    fs::write(&source, &records).unwrap();
    let root = format!("codex:{id}");
    let batch = |to: &str| f.run(&["copy-project", project, "--to", to]);
    // The fixture also includes a separate, read-only TRAE source.
    let first = f.run(&["copy-project", project, "--from", "codex", "--to", "claude"]);
    let child = format!(
        "claude:{}",
        first["results"][0]["receipt"]["id"].as_str().unwrap()
    );
    let reverse = f.run(&["copy-project", project, "--from", "claude", "--to", "codex"]);
    assert_eq!(reverse["results"], json!([]));
    assert_eq!(reverse["originals"][&child], id.to_string());
    let preview = f.run(&["copy-project", project, "--to", "qoder-cli", "--dry-run"]);
    assert_eq!(preview["ready"], 2);
    assert_eq!(preview["duplicates"][&child], root);
    for agent in ["qoder-cli", "new-qoder", "opencode", "codex", "claude"] {
        let next = batch(agent);
        assert_eq!(
            next["results"].as_array().unwrap().len(),
            if matches!(agent, "codex" | "claude") {
                1
            } else {
                2
            },
            "{agent}"
        );
    }
    for agent in ["claude", "codex", "new-qoder", "opencode", "qoder-cli"] {
        assert_eq!(batch(agent)["results"], json!([]), "{agent}");
    }
    assert_eq!(f.run(&["list"])["sessions"].as_array().unwrap().len(), 11);
    assert_eq!(fs::read_to_string(&source).unwrap(), records);
    let journal = fs::read(f.dir.path().join(".turnraft/copies.sqlite")).unwrap();
    assert!(!String::from_utf8_lossy(&journal).contains(&id.to_string()));
}

#[test]
fn multi_hop_copy_tracks_verified_database_versions_and_preserves_edits() {
    let f = Fixture::new();
    let project = f.project.to_str().unwrap();
    let receipt = f.run(&["copy", "trae:demo", "--to", "opencode"]);
    let id = receipt["id"].as_str().unwrap();
    let open = format!("opencode:{id}");
    let batch = |key: &str, to: &str| f.run(&["copy-project", project, "--only", key, "--to", to]);
    let change = |value: &str| {
        let db = Connection::open(f.dir.path().join("open.db")).unwrap();
        let count=db.execute("UPDATE part SET data=json_set(data,'$.text',?1) WHERE session_id=?2 AND id=(SELECT id FROM part WHERE session_id=?2 ORDER BY id DESC LIMIT 1)",[value,id]).unwrap();
        assert_eq!(count, 1);
    };
    change("edited in OpenCode");
    let mut current = open.clone();
    for agent in ["new-qoder", "codex", "claude", "qoder-cli"] {
        let r = batch(&current, agent);
        let copy = &r["results"][0]["receipt"];
        assert_eq!(copy["count"], 4);
        current = format!("{}:{}", agent, copy["id"].as_str().unwrap());
        let back = batch(&current, "opencode");
        assert_eq!(back["originals"][&current], id);
        assert_eq!(back["results"], json!([]));
    }
    let sibling = batch(&current, "new-qoder");
    assert!(sibling["previous"][&current].is_string());
    assert_eq!(sibling["results"], json!([]));
    change("separate follow-up");
    let changed = batch(&open, "new-qoder");
    let next = changed["results"][0]["receipt"]["id"].as_str().unwrap();
    let updated = f.run(&["preview", &format!("new-qoder:{next}")]);
    assert_eq!(updated["chat"]["messages"][3]["text"], "separate follow-up");
    assert_ne!(next, sibling["previous"][&current]);
}

const GIF: &str = "R0lGODlhAQABAIAAAAAAAP///ywAAAAAAQABAAACAUwAOw==";

fn parallel_source(f: &Fixture) -> String {
    parallel_with_note(f, false)
}

fn parallel_with_note(f: &Fixture, interrupted: bool) -> String {
    let id = Uuid::new_v4();
    let dir = f.dir.path().join("codex/sessions/2026/12/19");
    fs::create_dir_all(&dir).unwrap();
    let image = json!({"type":"input_image","image_url":format!("data:image/gif;base64,{GIF}")});
    let call = |id| json!({"type":"function_call","call_id":id,"name":"Read","arguments":"{}"});
    let mut rows = vec![json!({"type":"session_meta","payload":{"cwd":f.project}}).to_string()];
    for payload in [
        json!({"type":"message","role":"user","content":"go"}),
        call("first"),
        call("second"),
        call("err"),
        json!({"type":"function_call_output","call_id":"err","is_error":true,
            "output":[{"type":"input_text","text":"failed"},image]}),
        json!({"type":"function_call_output","call_id":"second","output":[image]}),
        json!({"type":"function_call_output","call_id":"first","output":[
            {"type":"input_text","text":"中文\n"},image,
            {"type":"input_text","text":""},image,{"type":"input_text","text":"end"}]}),
        json!({"type":"message","role":"assistant","content":"done"}),
    ] {
        if interrupted && payload["type"] == "function_call_output" && payload["call_id"] == "first"
        {
            rows.push(json!({"type":"response_item","payload":{"type":"message","role":"assistant","content":"waiting for first"}}).to_string());
        }
        rows.push(json!({"type":"response_item","payload":payload}).to_string());
    }
    fs::write(
        dir.join(format!("rollout-demo-{id}.jsonl")),
        rows.join("\n"),
    )
    .unwrap();
    format!("codex:{id}")
}

#[test]
fn interrupted_batch_preserves_exact_inner_pairs_across_all_writers() {
    let f = Fixture::new();
    let key = parallel_with_note(&f, true);
    for target in ["opencode", "new-qoder", "qoder-cli", "claude"] {
        let dry = f.run(&["copy", &key, "--to", target, "--dry-run"]);
        let plan = &dry["review"]["preservation"];
        assert_eq!(plan["native_pairs"], 2, "{target}");
        assert_eq!(
            plan["tool_text_reasons"],
            json!({"interrupted":{"count":2,"first_index":1}})
        );
        let expected_images = match target {
            "opencode" => 1,
            "claude" => 2,
            _ => 0,
        };
        assert_eq!(plan["images"], expected_images);
        let receipt = f.run(&[
            "copy",
            &key,
            "--to",
            target,
            "--review",
            dry["review"]["token"].as_str().unwrap(),
        ]);
        assert_eq!(&receipt["preservation"], plan);
        let dest = format!("{target}:{}", receipt["id"].as_str().unwrap());
        let back = f.run(&["copy", &dest, "--to", "codex"]);
        assert_eq!(back["preservation"]["native_pairs"], 2, "{target}");
        assert_eq!(back["preservation"]["images"], expected_images);
        let preview = f.run(&[
            "preview",
            &format!("codex:{}", back["id"].as_str().unwrap()),
        ]);
        let records = preview["chat"]["messages"].as_array().unwrap();
        let ids: Vec<_> = records
            .iter()
            .filter_map(|m| m["detail"]["id"].as_str())
            .collect();
        assert_eq!(ids, ["second", "err", "err", "second"], "{target}");
        let text = records
            .iter()
            .filter_map(|m| m["text"].as_str())
            .collect::<String>();
        let (before, after) = text.split_once("waiting for first").unwrap();
        assert_eq!(before.matches("Turnraft history").count(), 1);
        assert_eq!(after.matches("Turnraft history").count(), 1);
    }
}

#[test]
fn opencode_keeps_parallel_parts_and_restores_the_original_blocks() {
    let f = Fixture::new();
    let key = parallel_source(&f);
    let preview = f.run(&["preview", &key]);
    let plan = &preview["preservation"]["opencode"];
    assert_eq!(plan["native_pairs"], 3);
    assert_eq!(plan["tool_text"], 0);
    assert_eq!(plan["images"], 3);
    assert_eq!(plan["tool_attachments"], 3);
    assert_eq!(plan["omitted_images"], 1);
    let receipt = f.run(&["copy", &key, "--to", "opencode"]);
    assert_eq!(&receipt["preservation"], plan);
    let session = receipt["id"].as_str().unwrap();
    let db = Connection::open(f.dir.path().join("open.db")).unwrap();
    let mut stmt = db.prepare("SELECT message_id,data FROM part WHERE session_id=?1 AND json_extract(data,'$.type')='tool' ORDER BY id").unwrap();
    let parts: Vec<(String, Value)> = stmt
        .query_map([session], |r| {
            Ok((
                r.get(0)?,
                serde_json::from_str(&r.get::<_, String>(1)?).unwrap(),
            ))
        })
        .unwrap()
        .map(Result::unwrap)
        .collect();
    assert_eq!(parts.len(), 3);
    assert!(parts.iter().all(|p| p.0 == parts[0].0));
    let first = &parts[0].1["state"];
    assert_eq!(first["output"], "中文\n\n\nend");
    assert_eq!(
        first["metadata"]["turnraftLayout"],
        json!([7, null, 0, null, 3])
    );
    assert_eq!(first["attachments"][0]["sessionID"], session);
    assert_eq!(first["attachments"][0]["messageID"], parts[0].0);
    assert_ne!(first["attachments"][0]["id"], first["attachments"][1]["id"]);
    assert_eq!(parts[1].1["state"]["output"], "");
    assert_eq!(
        parts[2].1["state"]["error"],
        "failed\n[Image omitted · image/gif]"
    );
    assert!(parts[2].1["state"]["attachments"].is_null());
    let source = format!("opencode:{session}");
    let read = f.run(&["preview", &source]);
    assert!(!read.to_string().contains(GIF));
    for i in [1, 2, 3, 5, 6] {
        for field in ["detail", "text"] {
            assert_eq!(
                read["chat"]["messages"][i][field],
                preview["chat"]["messages"][i][field]
            );
        }
    }
    let back = f.run(&["copy", &source, "--to", "claude"]);
    let raw = fs::read_to_string(back["path"].as_str().unwrap()).unwrap();
    assert_eq!(raw.matches(GIF).count(), 3);
    let results = raw
        .lines()
        .map(|s| serde_json::from_str::<Value>(s).unwrap())
        .find(|r| r["message"]["content"][0]["type"] == "tool_result")
        .unwrap();
    let blocks = &results["message"]["content"];
    assert_eq!(blocks[0]["tool_use_id"], "err");
    assert_eq!(blocks[0]["is_error"], true);
    assert_eq!(blocks[1]["content"][0]["type"], "image");
    assert_eq!(blocks[2]["content"][2]["text"], "");
    assert_eq!(blocks[2]["content"][4]["text"], "end");
    let inspect = [
        "inspect-image",
        &source,
        "1",
        "--source-version",
        read["version"].as_str().unwrap(),
        "--to",
        "claude",
        "--include-preview",
    ];
    let image = f.run(&inspect);
    assert_eq!(image["status"], "embedded");
    assert_eq!(image["record"], 6);
    assert!(image["preview"]
        .as_str()
        .unwrap()
        .starts_with("data:image/png;base64,"));
    db.execute(
        "UPDATE part SET data = replace(data,?1,?2) WHERE json_extract(data,'$.callID')='second'",
        [GIF, &GIF.replace("AAAAAAP///y", "AAAAAAD///y")],
    )
    .unwrap();
    let stale = f.command(&inspect);
    assert!(!stale.status.success());
    assert!(stale.stdout.is_empty());
    assert!(String::from_utf8_lossy(&stale.stderr).contains("stale_image"));
}

#[test]
fn opencode_invalid_layout_cannot_hide_text_or_invent_images() {
    let f = Fixture::new();
    let key = parallel_source(&f);
    let receipt = f.run(&["copy", &key, "--to", "opencode"]);
    let source = format!("opencode:{}", receipt["id"].as_str().unwrap());
    let db = Connection::open(f.dir.path().join("open.db")).unwrap();
    // Duplicate permutation entries and a split inside a UTF-8 character.
    db.execute_batch(
        "UPDATE part SET data=json_set(data,'$.state.metadata.turnraftResultIndex',0)
        WHERE json_extract(data,'$.type')='tool';
        UPDATE part SET data=json_set(data,'$.state.metadata.turnraftLayout',json('[1,null,null]'))
        WHERE json_extract(data,'$.callID')='first';",
    )
    .unwrap();
    let files = json!([
        {"type":"file","mime":"image/png","url":format!("data:image/gif;base64,{GIF}")},
        {"type":"file","mime":"image/gif","url":format!("data:image/gif;base64,{GIF}"),"ignored":true},
        {"type":"file","mime":"image/gif","url":"https://example.invalid/no-fetch","filename":"keep.gif"},
        {"type":"file","mime":"image/gif","url":"data:image/gif;base64,INVALID!"},
    ]);
    db.execute("UPDATE part SET data=json_set(data,'$.state.attachments',json(?1)) WHERE json_extract(data,'$.callID')='second'",[files.to_string()]).unwrap();
    let read = f.run(&["preview", &source]);
    let msgs = &read["chat"]["messages"];
    assert_eq!(msgs[4]["detail"]["id"], "first");
    assert_eq!(
        msgs[4]["text"],
        "中文\n\n\nend\n[Image · image/gif]\n[Image · image/gif]"
    );
    assert_eq!(msgs[5]["text"], "");
    assert_eq!(msgs[7]["text"], "keep.gif");
    assert_eq!(read["chat"]["skipped"]["other"], 3);
    assert_eq!(read["preservation"]["claude"]["images"], 2);
    for hidden in [GIF, "INVALID!", "example.invalid"] {
        assert!(!read.to_string().contains(hidden));
    }
}

#[test]
fn opencode_rolls_back_when_a_stored_attachment_is_missing() {
    let f = Fixture::new();
    let key = parallel_source(&f);
    let db = Connection::open(f.dir.path().join("open.db")).unwrap();
    db.execute_batch(
        "CREATE TRIGGER drop_files AFTER INSERT ON part
        WHEN json_extract(new.data,'$.type')='tool'
        BEGIN UPDATE part SET data=json_remove(data,'$.state.attachments') WHERE id=new.id; END;",
    )
    .unwrap();
    let attempt = f.command(&["copy", &key, "--to", "opencode"]);
    assert!(!attempt.status.success());
    assert!(String::from_utf8_lossy(&attempt.stderr).contains("did not preserve"));
    for table in ["project", "session", "message", "part"] {
        let count: i64 = db
            .query_row(&format!("SELECT count(*) FROM {table}"), [], |r| r.get(0))
            .unwrap();
        assert_eq!(count, 0);
    }
    db.execute_batch("DROP TRIGGER drop_files").unwrap();
    let retry = f.run(&["copy", &key, "--to", "opencode", "--if-new"]);
    assert_eq!(retry["preservation"]["tool_attachments"], 3);
}

#[test]
fn image_selection_preserves_parallel_calls_and_opencode_attachments() {
    let f = Fixture::new();
    let key = parallel_source(&f);
    let args = ["copy", &key, "--to", "opencode", "--exclude-image", "2,3"];
    let plan = f.run(&[&args[..], &["--dry-run"]].concat());
    let token = plan["review"]["token"].as_str().unwrap();
    let receipt = f.run(&[&args[..], &["--review", token]].concat());
    let p = &receipt["preservation"];
    assert_eq!(p["native_pairs"], 3);
    assert_eq!(p["images"], 1);
    assert_eq!(p["tool_attachments"], 1);
    assert_eq!(p["excluded_images"], 2);
    assert_eq!(p["omitted_images"], 1);
    let session = receipt["id"].as_str().unwrap();
    let db = Connection::open(f.dir.path().join("open.db")).unwrap();
    let values:String=db.query_row("SELECT group_concat(data) FROM part WHERE session_id=?1 AND json_extract(data,'$.type')='tool'",[session], |r|r.get(0)).unwrap();
    assert_eq!(values.matches("[Image excluded]").count(), 2);
    assert_eq!(values.matches(GIF).count(), 1);
}

#[test]
fn image_selection_rechecks_initial_user_record_for_structured_targets() {
    let f = Fixture::new();
    let id = Uuid::new_v4();
    let dir = f.dir.path().join("codex/sessions/2026/12/19");
    fs::create_dir_all(&dir).unwrap();
    let mut rows = vec![json!({"type":"session_meta","payload":{"cwd":f.project}}).to_string()];
    for payload in [
        json!({"type":"message","role":"user","content":[{"type":"input_image","image_url":format!("data:image/gif;base64,{GIF}")}]}),
        json!({"type":"message","role":"assistant","content":"Image description"}),
        json!({"type":"message","role":"user","content":"continue"}),
    ] {
        rows.push(json!({"type":"response_item","payload":payload}).to_string());
    }
    fs::write(
        dir.join(format!("rollout-demo-{id}.jsonl")),
        rows.join("\n"),
    )
    .unwrap();
    let key = format!("codex:{id}");
    let args = ["copy", &key, "--to", "opencode", "--dry-run"];
    assert_eq!(f.run(&args)["review"]["preservation"]["images"], 1);
    let result = f.command(&[&args[..], &["--exclude-all-images"]].concat());
    assert!(!result.status.success());
    assert!(String::from_utf8_lossy(&result.stderr).contains("Destination unavailable"));
}

#[test]
fn new_qoder_stores_parallel_tools_and_restores_result_order() {
    let f = Fixture::new();
    let source = parallel_source(&f);
    let p = f.run(&["preview", &source]);
    let report = &p["preservation"]["new-qoder"];
    assert_eq!(report["native_pairs"], 3);
    assert_eq!(report["tool_text"], 0);
    assert_eq!(report["omitted_images"], 4);
    assert_eq!(report["images"], 0);
    let receipt = f.run(&["copy", &source, "--to", "new-qoder"]);
    assert_eq!(&receipt["preservation"], report);
    let id = receipt["id"].as_str().unwrap();
    let key = format!("new-qoder:{id}");
    let db = Connection::open(f.dir.path().join("qoder.db")).unwrap();
    let (raw, bytes, digest): (String, usize, String) = db.query_row(
        "SELECT payload_json,payload_bytes,payload_hash FROM chat_session_messages WHERE session_id=?1 AND sequence=2",
        [id], |r| Ok((r.get(0)?,r.get(1)?,r.get(2)?))).unwrap();
    use sha2::{Digest, Sha256};
    assert_eq!(raw.len(), bytes);
    assert_eq!(format!("{:x}", Sha256::digest(raw.as_bytes())), digest);
    assert!(!raw.contains(GIF));
    let payload: Value = serde_json::from_str(&raw).unwrap();
    let parts = payload["parts"].as_array().unwrap();
    assert_eq!(parts.len(), 3);
    assert_eq!(payload["turnraftResultOrder"], json!([2, 1, 0]));
    let mut segments = db.prepare("SELECT position,segment_id,text FROM chat_session_search_segments WHERE session_id=?1 AND sequence=2 ORDER BY position").unwrap();
    let mut segments = segments.query([id]).unwrap();
    for (i, part) in parts.iter().enumerate() {
        let segment = segments.next().unwrap().unwrap();
        assert_eq!(segment.get::<_, usize>(0).unwrap(), i);
        assert_eq!(segment.get::<_, String>(1).unwrap(), part["id"]);
        assert_eq!(segment.get::<_, String>(2).unwrap(), part["tool"]["name"]);
        assert_eq!(part["type"], "tool");
        assert_eq!(part["tool"]["id"], ["first", "second", "err"][i]);
        assert_eq!(part["tool"]["input"], json!({}));
        assert_eq!(
            part["tool"]["status"],
            if i == 2 { "failed" } else { "completed" }
        );
    }
    assert!(segments.next().unwrap().is_none());
    assert_eq!(
        parts[0]["tool"]["response"],
        "中文\n\n[Image omitted · image/gif]\n\n[Image omitted · image/gif]\nend"
    );
    assert_eq!(parts[1]["tool"]["response"], "[Image omitted · image/gif]");
    assert_eq!(
        parts[2]["tool"]["response"],
        "failed\n[Image omitted · image/gif]"
    );
    let preview = f.run(&["preview", &key]);
    let messages = preview["chat"]["messages"].as_array().unwrap();
    assert_eq!(messages.len(), 8);
    for (i, expected) in ["first", "second", "err", "err", "second", "first"]
        .iter()
        .enumerate()
    {
        assert_eq!(messages[i + 1]["detail"]["id"], *expected);
    }
    assert_eq!(messages[4]["detail"]["error"], true);
    let back = f.run(&["copy", &key, "--to", "claude"]);
    let copy = f.run(&[
        "preview",
        &format!("claude:{}", back["id"].as_str().unwrap()),
    ]);
    for (i, m) in messages.iter().enumerate() {
        for field in ["role", "text", "detail"] {
            assert_eq!(copy["chat"]["messages"][i][field], m[field]);
        }
    }
    assert_eq!(f.run(&["preview", &source]), p);
}

#[test]
fn new_qoder_bad_order_keeps_every_native_pair_in_part_order() {
    let f = Fixture::new();
    let source = parallel_source(&f);
    let copy = f.run(&["copy", &source, "--to", "new-qoder"]);
    let id = copy["id"].as_str().unwrap();
    let key = format!("new-qoder:{id}");
    let db = Connection::open(f.dir.path().join("qoder.db")).unwrap();
    let raw: String = db
        .query_row(
            "SELECT payload_json FROM chat_session_messages WHERE session_id=?1 AND sequence=2",
            [id],
            |row| row.get(0),
        )
        .unwrap();
    let mut body: Value = serde_json::from_str(&raw).unwrap();
    for layout in [
        Value::Null,
        json!([]),
        json!([0, 0, 1]),
        json!([-1, 0, 1]),
        json!([2, 0, "1"]),
        json!([1, 0]),
        json!([3, 0, 1]),
        json!([0, 1, 2, 3]),
        json!([u64::MAX, 0, 1]),
    ] {
        body["turnraftResultOrder"] = layout;
        db.execute(
            "UPDATE chat_session_messages SET payload_json=?1 WHERE session_id=?2 AND sequence=2",
            rusqlite::params![body.to_string(), id],
        )
        .unwrap();
        let preview = f.run(&["preview", &key]);
        let messages = preview["chat"]["messages"].as_array().unwrap();
        assert_eq!(messages.len(), 8);
        for (i, part) in body["parts"].as_array().unwrap().iter().enumerate() {
            let call = &messages[1 + 2 * i];
            let result = &messages[2 + 2 * i];
            assert_eq!(call["detail"]["id"], part["tool"]["id"]);
            assert_eq!(result["detail"]["id"], part["tool"]["id"]);
            assert_eq!(result["text"], part["tool"]["response"]);
            assert_eq!(result["detail"]["error"], i == 2);
        }
    }
    // A valid-looking order is ignored when the client adds a text block.
    body["turnraftResultOrder"] = json!([2, 1, 0, 3]);
    body["parts"]
        .as_array_mut()
        .unwrap()
        .insert(1, json!({"type":"text","text":"keep me"}));
    db.execute(
        "UPDATE chat_session_messages SET payload_json=?1 WHERE session_id=?2 AND sequence=2",
        rusqlite::params![body.to_string(), id],
    )
    .unwrap();
    let preview = f.run(&["preview", &key]);
    assert_eq!(preview["chat"]["messages"][3]["text"], "keep me");
    assert_eq!(preview["chat"]["messages"][2]["detail"]["id"], "first");
}

#[test]
fn new_qoder_incomplete_batch_rolls_back_and_can_be_retried() {
    let f = Fixture::new();
    let source = parallel_source(&f);
    let db = Connection::open(f.dir.path().join("qoder.db")).unwrap();
    for trigger in [
        "BEFORE INSERT ON chat_session_search_segments WHEN NEW.position=1 BEGIN SELECT RAISE(IGNORE); END",
        "AFTER INSERT ON chat_session_messages WHEN NEW.sequence=2 BEGIN UPDATE chat_session_messages SET payload_json=json_remove(payload_json,'$.parts[1]') WHERE message_id=NEW.message_id; END",
        "AFTER INSERT ON chat_session_messages WHEN NEW.sequence=2 BEGIN UPDATE chat_session_messages SET payload_json=json_remove(payload_json,'$.turnraftResultOrder') WHERE message_id=NEW.message_id; END",
    ] {
        db.execute_batch(&format!("CREATE TRIGGER damage {trigger};")).unwrap();
        let out = f.command(&["copy",&source,"--to","new-qoder","--if-new"]);
        assert!(!out.status.success(), "incomplete batch published");
        db.execute_batch("DROP TRIGGER damage").unwrap();
        for table in ["workspaces","chat_sessions","chat_session_messages","chat_session_search_segments"] {
            let n: i64 = db.query_row(&format!("SELECT count(*) FROM {table}"),[],|row| row.get(0)).unwrap();
            assert_eq!(n,0,"partial write to {table}");
        }
    }
    let receipt = f.run(&["copy", &source, "--to", "new-qoder", "--if-new"]);
    assert_eq!(receipt["preservation"]["native_pairs"], 3);
}

#[test]
fn project_review_checks_each_chats_first_role_and_keeps_database_receipts_compatible() {
    let f = Fixture::new();
    let project = f.project.to_str().unwrap();
    let key = parallel_source(&f);
    let id = Uuid::new_v4();
    let path = f
        .dir
        .path()
        .join(format!("codex/sessions/2026/12/19/rollout-demo-{id}.jsonl"));
    let rows = [
        json!({"type":"session_meta","payload":{"cwd":f.project}}),
        json!({"type":"response_item","payload":{"type":"message","role":"assistant","content":"prior reply"}}),
        json!({"type":"response_item","payload":{"type":"message","role":"user","content":"question"}}),
    ];
    fs::write(path, rows.map(|v| v.to_string()).join("\n")).unwrap();

    for to in ["opencode", "new-qoder"] {
        let batch = ["copy-project", project, "--from", "codex", "--to", to];
        let plan = f.run(&[&batch[..], &["--dry-run"]].concat());
        assert_eq!(plan["selected"], json!([key]));
        assert_eq!(plan["skipped"], json!([format!("codex:{id}")]));
        let r = f.run(&batch);
        let copy = &r["results"][0]["receipt"];
        assert_eq!(copy["preservation"]["native_pairs"], 3);
        let again = f.run(&[&batch[..], &["--improved-only", "--dry-run"]].concat());
        assert_eq!(again["previous"][&key], copy["id"]);
        assert_eq!(again["selected"], json!([]));
    }
    let journal = Connection::open(f.dir.path().join(".turnraft/copies.sqlite")).unwrap();
    let count: i64 = journal
        .query_row(
            "SELECT COUNT(*) FROM coverage WHERE length(fingerprint)=32",
            [],
            |r| r.get(0),
        )
        .unwrap();
    assert_eq!(count, 2);
}

#[test]
fn portable_call_ids_do_not_collide_or_mix_results_across_writers() {
    let f = Fixture::new();
    let id = Uuid::new_v4();
    let dir = f.dir.path().join("codex/sessions/2026/12/19");
    fs::create_dir_all(&dir).unwrap();
    let call = |id: &str, name: &str| json!({"type":"function_call","name":name,"arguments":"{}","call_id":id});
    let result =
        |id: &str, text: &str| json!({"type":"function_call_output","call_id":id,"output":text});
    let mut rows = vec![json!({"type":"session_meta","payload":{"cwd":f.project}}).to_string()];
    let long = "x".repeat(65);
    for payload in [
        json!({"type":"message","role":"user","content":"one"}),
        call("shared", "First"),
        result("shared", "1"),
        json!({"type":"message","role":"user","content":"two"}),
        call("shared", "Second"),
        call("mcp:foo/bar.v1", "Remote"),
        call(&long, "Long"),
        result(&long, "3"),
        result("shared", "2"),
        result("mcp:foo/bar.v1", "4"),
        call("turnraft_call_1", "Reserved"),
        result("turnraft_call_1", "5"),
        json!({"type":"message","role":"assistant","content":"done"}),
    ] {
        rows.push(json!({"type":"response_item","payload":payload}).to_string());
    }
    let path = dir.join(format!("rollout-demo-{id}.jsonl"));
    let src = rows.join("\n");
    fs::write(&path, &src).unwrap();
    let key = format!("codex:{id}");
    let mut expected = None;
    for dest in ["new-qoder", "opencode", "qoder-cli", "claude"] {
        let dry = f.run(&["copy", &key, "--to", dest, "--dry-run"]);
        let plan = &dry["review"]["preservation"];
        assert_eq!(plan["native_pairs"], 5);
        assert_eq!(plan["tool_text"], 0);
        assert_eq!(
            plan["tool_id_changes"],
            json!({
                "reused":{"count":1,"first_index":4},
                "non_portable":{"count":2,"first_index":5}
            })
        );
        assert!(!dry.to_string().contains("mcp:foo"));
        let receipt = f.run(&[
            "copy",
            &key,
            "--to",
            dest,
            "--review",
            dry["review"]["token"].as_str().unwrap(),
        ]);
        assert_eq!(&receipt["preservation"], plan);
        let back = f.run(&[
            "copy",
            &format!("{dest}:{}", receipt["id"].as_str().unwrap()),
            "--to",
            "codex",
        ]);
        assert!(back["preservation"].get("tool_id_changes").is_none());
        assert_eq!(back["preservation"]["native_pairs"], 5);
        let preview = f.run(&[
            "preview",
            &format!("codex:{}", back["id"].as_str().unwrap()),
        ]);
        let messages = preview["chat"]["messages"].as_array().unwrap();
        let tools: Vec<_> = messages
            .iter()
            .filter(|m| m["detail"]["id"].is_string())
            .collect();
        let ids: Vec<_> = tools
            .iter()
            .map(|m| m["detail"]["id"].as_str().unwrap().to_string())
            .collect();
        assert_eq!(ids.len(), 10);
        assert_eq!(ids[0], "shared");
        assert_eq!(ids[8], "turnraft_call_1");
        assert_eq!(
            ids.iter().collect::<std::collections::HashSet<_>>().len(),
            5
        );
        for (i, j, name, text) in [
            (0, 1, "First", "1"),
            (2, 6, "Second", "2"),
            (3, 7, "Remote", "4"),
            (4, 5, "Long", "3"),
            (8, 9, "Reserved", "5"),
        ] {
            assert_eq!(ids[i], ids[j], "{dest}");
            assert_eq!(tools[i]["detail"]["name"], name);
            assert_eq!(tools[j]["text"], text);
        }
        assert_eq!(&ids, expected.get_or_insert_with(|| ids.clone()));
    }
    assert_eq!(fs::read_to_string(&path).unwrap(), src);
}

#[test]
fn trae_workspace_isolation_preserves_search_copy_and_review_safety() {
    let f = Fixture::new();
    let root = f.dir.path().join("trae");
    let project = f.project.to_str().unwrap();
    let bad = root.join("bad");
    fs::create_dir(&bad).unwrap();
    fs::copy(root.join("abc/workspace.json"), bad.join("workspace.json")).unwrap();
    let db = bad.join("state.vscdb");
    fs::write(&db, b"private bad database").unwrap();
    let list = f.run(&["list", "--agent", "trae"]);
    assert_eq!(list["sessions"][0]["key"], "trae:demo");
    assert_eq!(list["issues"], json!({"trae":{"store":1}}));
    let preview = f.run(&["preview", "trae:demo"]);
    let hits = f.run(&["search", "first", "--agent", "trae"]);
    assert_eq!(hits["unreadable"], 1);
    assert_eq!(hits["items"][0]["matched"], "first");
    let batch = ["copy-project", project, "--from", "trae", "--to", "codex"];
    let dry = f.run(&[batch.as_slice(), &["--dry-run"]].concat());
    assert_eq!(dry["ready"], 1);
    assert_eq!(dry["issues"], list["issues"]);
    let review = dry["review"]["token"].as_str().unwrap();
    let apply = [batch.as_slice(), &["--review", review]].concat();
    assert_eq!(fs::read(&db).unwrap(), b"private bad database");
    // A repaired workspace now contains the same ID. Never bind the previous
    // selection to an arbitrary copy, even when its content is identical.
    fs::copy(root.join("abc/state.vscdb"), &db).unwrap();
    assert_eq!(
        f.run(&["list", "--issues-only", "--agent", "trae"]),
        json!({"unreadable":2,"issues":{"trae":{"duplicate_id":2}}})
    );
    assert!(!f.command(&["preview", "trae:demo"]).status.success());
    assert!(!f.command(&apply).status.success());
    assert!(!f.dir.path().join("codex/sessions").exists());
    fs::write(&db, b"private bad database").unwrap();
    let result = f.run(&apply);
    assert_eq!(result["issues"], list["issues"]);
    let id = result["results"][0]["receipt"]["id"].as_str().unwrap();
    assert_eq!(
        f.run(&["preview", &format!("codex:{id}")])["chat"]["messages"],
        preview["chat"]["messages"]
    );
}

#[test]
fn trae_cache_isolation_counts_bad_rows_without_exposing_contents() {
    let f = Fixture::new();
    let root = f.dir.path().join("trae");
    let conn = Connection::open(root.join("abc/state.vscdb")).unwrap();
    for (key, value) in [("bad", "private broken blob"), ("shape", r#"{"list":{}}"#)] {
        conn.execute(
            "INSERT INTO ItemTable VALUES(?1,?2)",
            [
                format!("memento/icube-ai-ng-chat-storage-{key}"),
                value.into(),
            ],
        )
        .unwrap();
    }
    conn.execute(
        "INSERT INTO ItemTable VALUES('memento/other','unrelated')",
        [],
    )
    .unwrap();
    let bad = root.join("broken-map");
    fs::create_dir(&bad).unwrap();
    fs::write(bad.join("workspace.json"), "private invalid JSON").unwrap();
    fs::copy(root.join("abc/state.vscdb"), bad.join("state.vscdb")).unwrap();
    assert_eq!(
        f.run(&["list", "--issues-only", "--agent", "trae"]),
        json!({"unreadable":3,"issues":{"trae":{"workspace":1,"cache":2}}})
    );
    assert_eq!(
        f.run(&["preview", "trae:demo"])["chat"]["messages"]
            .as_array()
            .unwrap()
            .len(),
        4
    );
    assert_eq!(f.run(&["search", "first", "--agent", "trae"])["total"], 1);
}

#[test]
fn sql_row_isolation_keeps_readable_open_code_and_new_qoder_sessions() {
    let f = Fixture::new();
    for (agent,db,sql) in [
        ("opencode","open.db","INSERT INTO session(id,title,directory,time_updated) VALUES('bad','private',NULL,1000)"),
        ("new-qoder","qoder.db","INSERT INTO chat_sessions(session_id,title,cwd,updated_at,execution_kind) VALUES('bad','private',NULL,1000,'local')")
    ] {
        let copy = f.run(&["copy","trae:demo","--to",agent]);
        let id = copy["id"].as_str().unwrap();
        let conn = Connection::open(f.dir.path().join(db)).unwrap();
        conn.execute(sql, []).unwrap();
        let list = f.run(&["list","--agent",agent]);
        assert_eq!(list["sessions"].as_array().unwrap().len(),1);
        assert_eq!(list["sessions"][0]["key"], format!("{agent}:{id}"));
        assert_eq!(list["issues"],json!({agent:{"session_meta":1}}));
        assert_eq!(f.run(&["search","first","--agent",agent])["total"],1);
    }
}

#[test]
fn cursor_header_isolation_omits_bad_rows_without_hiding_valid_chats() {
    let f = Fixture::new();
    for data in [
        r#"{"role":"user","message":{"content":[{"type":"text","text":"readable"}]}}"#,
        "private invalid JSON",
    ] {
        let id = Uuid::new_v4().to_string();
        let dir = f
            .dir
            .path()
            .join("cursor/.cursor/projects/p/agent-transcripts")
            .join(&id);
        fs::create_dir_all(&dir).unwrap();
        fs::write(dir.join(format!("{id}.jsonl")), data).unwrap();
    }
    let list = f.run(&["list", "--agent", "cursor"]);
    assert_eq!(list["sessions"].as_array().unwrap().len(), 1);
    assert_eq!(list["issues"], json!({"cursor":{"transcript":1}}));
    let result = f.run(&["search", "readable", "--agent", "cursor"]);
    assert_eq!(result["unreadable"], 1);
    assert_eq!(result["total"], 1);
}

#[test]
fn isolation_reserves_ids_of_invalid_incomplete_and_duplicate_trae_entries() {
    let f = Fixture::new();
    let db = Connection::open(f.dir.path().join("trae/abc/state.vscdb")).unwrap();
    let cache = json!({"list":[
        {"sessionId":"demo","messages":[]},
        {"sessionId":"demo"},
        {"sessionId":"valid","messages":[{"role":"user","content":"independent"}]},
        {"sessionId":"busy","messages":[{"role":"user","status":"pending","content":"pending"}]},
        {"sessionId":"broken","messages":"invalid"},
        {"messages":[]}
    ]});
    db.execute(
        "INSERT INTO ItemTable VALUES('memento/icube-ai-ng-chat-storage-second',?1)",
        [cache.to_string()],
    )
    .unwrap();
    let list = f.run(&["list", "--agent", "trae"]);
    assert_eq!(
        list["issues"],
        json!({"trae":{"duplicate_id":3,"session_meta":2}})
    );
    assert_eq!(list["unreadable"], 5);
    assert_eq!(list["sessions"].as_array().unwrap().len(), 1);
    assert_eq!(list["sessions"][0]["key"], "trae:valid");
    assert!(!f.command(&["preview", "trae:demo"]).status.success());
    assert_eq!(
        f.run(&["search", "independent", "--agent", "trae"])["total"],
        1
    );
    assert_eq!(f.run(&["search", "first", "--agent", "trae"])["total"], 0);
    let dry = f.run(&[
        "copy-project",
        f.project.to_str().unwrap(),
        "--from",
        "trae",
        "--to",
        "claude",
        "--dry-run",
    ]);
    assert_eq!(dry["selected"], json!(["trae:valid"]));
    assert_eq!(dry["unreadable"], 5);
}

#[test]
fn sql_isolation_refuses_ambiguous_lookups_and_accepts_untitled_sessions() {
    let f = Fixture::new();
    for (agent, filename, table, id_col, title, timestamp, project_col) in [
        (
            "opencode",
            "open.db",
            "session",
            "id",
            "title",
            "time_updated",
            "directory",
        ),
        (
            "new-qoder",
            "qoder.db",
            "chat_sessions",
            "session_id",
            "title",
            "updated_at",
            "cwd",
        ),
    ] {
        let copy = f.run(&["copy", "trae:demo", "--to", agent]);
        let key = format!("{agent}:{}", copy["id"].as_str().unwrap());
        let db = Connection::open(f.dir.path().join(filename)).unwrap();
        db.execute_batch(&format!("UPDATE {table} SET {title}=NULL,{timestamp}=NULL"))
            .unwrap();
        let listed = f.run(&["list", "--agent", agent]);
        assert_eq!(listed["sessions"][0]["key"], key);
        assert_eq!(listed["sessions"][0]["updated"], 0);
        assert_eq!(listed["sessions"][0]["title"], "");
        assert_eq!(listed["unreadable"], 0);
        assert_eq!(
            f.run(&["preview", &key])["chat"]["messages"]
                .as_array()
                .unwrap()
                .len(),
            4
        );
        // Unsupported schema without the primary key. The second row cannot be
        // decoded as a summary but must still block direct access by ID.
        db.execute_batch(&format!(
            "ALTER TABLE {table} RENAME TO previous;
            CREATE TABLE {table} AS SELECT * FROM previous;
            UPDATE previous SET {project_col}=NULL;
            INSERT INTO {table} SELECT * FROM previous;"
        ))
        .unwrap();
        let listed = f.run(&["list", "--agent", agent]);
        assert_eq!(listed["sessions"], json!([]));
        assert_eq!(listed["issues"], json!({agent:{"duplicate_id":2}}));
        let preview = f.command(&["preview", &key]);
        assert!(!preview.status.success());
        assert!(String::from_utf8_lossy(&preview.stderr).contains("Ambiguous session ID"));
        assert!(!f
            .command(&["copy", &key, "--to", "claude"])
            .status
            .success());
        assert_eq!(
            db.query_row(
                &format!("SELECT count(distinct {id_col}) FROM {table}"),
                [],
                |r| r.get::<_, i64>(0)
            )
            .unwrap(),
            1
        );
    }
}

fn structured_claude(f: &Fixture, rows: &[(&str, Value)]) -> (String, PathBuf) {
    let id = Uuid::new_v4();
    let dir = f.dir.path().join("claude/projects/tool-fixture");
    fs::create_dir_all(&dir).unwrap();
    let path = dir.join(format!("{id}.jsonl"));
    let body = rows
        .iter()
        .enumerate()
        .map(|(i, (role, content))| {
            json!({"type":role,"uuid":format!("msg-{i}"),"cwd":f.project,
            "parentUuid":i.checked_sub(1).map(|j|format!("msg-{j}")),
            "message":{"role":role,"content":content}})
            .to_string()
        })
        .collect::<Vec<_>>()
        .join("\n");
    fs::write(&path, body).unwrap();
    (format!("claude:{id}"), path)
}

#[test]
fn structured_claude_results_survive_all_writers_without_opaque_fields() {
    let f = Fixture::new();
    let call =
        |id, name| json!({"type":"server_tool_use","id":id,"name":name,"input":{"query":"sample"}});
    let (mut key, source) = structured_claude(
        &f,
        &[
            ("user", json!("Check the manual")),
            (
                "assistant",
                json!([
                    call("search", "web_search"),
                    call("tools", "tool_search_tool_regex")
                ]),
            ),
            (
                "assistant",
                json!([
                    {"type":"tool_search_tool_result","tool_use_id":"tools","content":{
                        "type":"tool_search_tool_search_result","tool_references":[{"type":"tool_reference","tool_name":"FindNotes","extra":"opaque-marker"}]}},
                    {"type":"web_search_tool_result","tool_use_id":"search","content":[
                        {"type":"web_search_result","url":"https://example.test/guide","title":"使用指南","encrypted_content":"opaque-marker"},
                        {"type":"web_search_result","url":"https://example.test/about","title":"About","signature":"opaque-marker"}]}
                ]),
            ),
            (
                "assistant",
                json!([call("page","web_fetch"),{"type":"web_fetch_tool_result","tool_use_id":"page","content":{
            "type":"web_fetch_result","url":"https://example.test/guide","content":{"type":"document","title":"Details","source":{
                "type":"text","media_type":"text/plain","data":"No installation required.\n这是正文。"},"private":"opaque-marker"}}}]),
            ),
            (
                "assistant",
                json!([call("job","bash_code_execution"),{"type":"bash_code_execution_tool_result","tool_use_id":"job","content":{
            "type":"bash_code_execution_result","return_code":0,"stdout":"completed ✓","stderr":"info message","content":[],"encrypted_stdout":"opaque-marker"}}]),
            ),
            (
                "assistant",
                json!([{"type":"tool_use","name":"ToolSearch","id":"local","input":{"query":"stats"}}]),
            ),
            (
                "user",
                json!([{"type":"tool_result","tool_use_id":"local","content":[
            {"type":"tool_reference","tool_name":"Stats","settings":"opaque-marker"}]}]),
            ),
            ("assistant", json!("Done.")),
        ],
    );
    let original = fs::read(&source).unwrap();
    let preview = f.run(&["preview", &key]);
    assert_eq!(preview["preservation"]["codex"]["native_pairs"], 5);
    assert_eq!(
        preview["preservation"]["codex"]["structured_results"],
        json!({
            "tool_search":{"count":1,"first_index":3},
            "web_search":{"count":1,"first_index":4},
            "web_fetch":{"count":1,"first_index":6},
            "code_execution":{"count":1,"first_index":8},
            "tool_reference":{"count":1,"first_index":10}
        })
    );
    assert_eq!(preview["chat"]["skipped"]["other"], 0);
    let expected = &preview["chat"]["messages"];
    assert_eq!(expected.as_array().unwrap().len(), 12);
    assert_eq!(expected[3]["detail"]["id"], "tools");
    assert_eq!(expected[4]["detail"]["id"], "search");
    for (index, marker) in [
        (3, "FindNotes"),
        (4, "使用指南"),
        (4, "https://example.test/about"),
        (6, "Details"),
        (6, "这是正文"),
        (8, "completed ✓"),
        (8, "info message"),
        (10, "Stats"),
    ] {
        assert!(
            expected[index]["text"].as_str().unwrap().contains(marker),
            "{marker}"
        );
    }
    assert!(!preview.to_string().contains("opaque-marker"));
    assert_eq!(
        f.run(&["search", "FindNotes"])["items"]
            .as_array()
            .unwrap()
            .len(),
        1
    );
    for dest in ["codex", "opencode", "new-qoder", "qoder-cli", "claude"] {
        let receipt = f.run(&["copy", &key, "--to", dest]);
        assert_eq!(receipt["preservation"]["native_pairs"], 5, "{dest}");
        key = format!("{dest}:{}", receipt["id"].as_str().unwrap());
        let back = f.run(&["preview", &key]);
        let rows = back["chat"]["messages"].as_array().unwrap();
        assert_eq!(rows.len(), 12);
        for (index, m) in rows.iter().enumerate() {
            assert_eq!(m["text"], expected[index]["text"], "{dest} #{index}");
            assert_eq!(m["detail"], expected[index]["detail"], "{dest} #{index}");
        }
        assert_eq!(
            f.run(&["copy-check", &key, "--require-intact"])[0]["status"],
            "match"
        );
    }
    assert_eq!(fs::read(&source).unwrap(), original);
}

#[test]
fn structured_claude_never_pairs_unrelated_results_or_reads_opaque_files() {
    let f = Fixture::new();
    let (key, _) = structured_claude(
        &f,
        &[
            ("user", json!("Verify")),
            (
                "assistant",
                json!([
                    {"type":"tool_use","name":"web_fetch","id":"local","input":{}},
                    {"type":"web_fetch_tool_result","tool_use_id":"local","content":{"type":"web_fetch_tool_result_error","error_code":"unavailable","note":"opaque-marker"}},
                    {"type":"server_tool_use","name":"web_fetch","id":"wrong","input":{}},
                    {"type":"web_search_tool_result","tool_use_id":"wrong","content":[]},
                    {"type":"server_tool_use","name":"web_fetch","id":"pdf","input":{}},
                    {"type":"web_fetch_tool_result","tool_use_id":"pdf","content":{"type":"web_fetch_result","url":"https://example.test/book.pdf","content":{
                        "type":"document","source":{"type":"base64","media_type":"application/pdf","data":"opaque-marker"}}}},
                    {"type":"server_tool_use","name":"web_fetch","id":"failed","input":{}},
                    {"type":"web_fetch_tool_result","tool_use_id":"failed","content":{"type":"web_fetch_tool_result_error","error_code":"url_not_accessible"}},
                    {"type":"server_tool_use","name":"web_search","id":"missing","input":{}},
                    {"type":"web_search_tool_result","tool_use_id":"missing","content":[{"type":"unknown","text":"opaque-marker"}]},
                    {"type":"web_search_tool_result","tool_use_id":"foo","content":[{"type":"web_search_result","url":"data:text/plain,opaque-marker","title":"unsafe"}]},
                    {"type":"code_execution_tool_result","tool_use_id":"hidden","content":{"type":"encrypted_code_execution_result","encrypted_stdout":"opaque-marker"}},
                    {"type":"text","text":"Complete"}
                ]),
            ),
        ],
    );
    let plan = f.run(&["preview", &key]);
    let report = &plan["preservation"]["codex"];
    assert_eq!(report["native_pairs"], 2);
    assert_eq!(report["tool_text_reasons"]["mismatched_type"]["count"], 4);
    assert_eq!(report["tool_text_reasons"]["missing_result"]["count"], 1);
    assert!(plan["chat"]["skipped"]["tools"].as_u64().unwrap() >= 3);
    assert!(plan["chat"]["skipped"]["other"].as_u64().unwrap() >= 1);
    assert!(!plan.to_string().contains("opaque-marker"));
    let receipt = f.run(&["copy", &key, "--to", "codex"]);
    let raw = fs::read_to_string(receipt["path"].as_str().unwrap()).unwrap();
    assert!(
        raw.contains("book.pdf")
            && raw.contains("[Tool error]")
            && raw.contains("url_not_accessible")
    );
    assert!(!raw.contains("opaque-marker"));
}

#[test]
fn structured_claude_tool_references_keep_image_order_and_protect_sensitive_outputs() {
    let f = Fixture::new();
    let (key, _) = structured_claude(
        &f,
        &[
            ("user", json!("Check")),
            (
                "assistant",
                json!([{"type":"tool_use","name":"ToolSearch","id":"find","input":{}}]),
            ),
            (
                "user",
                json!([{"type":"tool_result","tool_use_id":"find","content":[
            {"type":"text","text":"前"},{"type":"tool_reference","tool_name":"Lookup"},
            {"type":"image","source":{"type":"base64","media_type":"image/gif","data":GIF}},
            {"type":"tool_reference","tool_name":"Save"},{"type":"text","text":"后"}]}]),
            ),
            (
                "assistant",
                json!([
                    {"type":"server_tool_use","name":"code_execution","id":"exec","input":{"code":"read_config()"}},
                    {"type":"code_execution_tool_result","tool_use_id":"exec","content":{"type":"code_execution_result",
                      "return_code":1,"stdout":"","stderr":"API_KEY=fictional-marker","content":[]}},
                    {"type":"text","text":"Done"}
                ]),
            ),
        ],
    );
    let plan = f.run(&["preview", &key]);
    assert_eq!(plan["privacy"]["records"], 1);
    assert_eq!(plan["preservation"]["codex"]["native_pairs"], 2);
    let copy = f.run(&["copy", &key, "--to", "codex"]);
    let raw = fs::read_to_string(copy["path"].as_str().unwrap()).unwrap();
    let items = raw
        .lines()
        .map(|s| serde_json::from_str::<Value>(s).unwrap())
        .find(|v| {
            v["payload"]["call_id"] == "find" && v["payload"]["type"] == "function_call_output"
        })
        .unwrap();
    let blocks = &items["payload"]["output"];
    assert_eq!(blocks[0]["text"], "前");
    assert!(blocks[1]["text"].as_str().unwrap().contains("Lookup"));
    assert!(blocks[2]["image_url"].as_str().unwrap().ends_with(GIF));
    assert!(blocks[3]["text"].as_str().unwrap().contains("Save"));
    assert_eq!(blocks[4]["text"], "后");
    let safe = f.run(&["export", &key, "--format", "json"]);
    assert!(
        !safe.to_string().contains("fictional-marker") && !safe.to_string().contains("read_config")
    );
    let hidden = f.run(&["copy", &key, "--to", "codex", "--hide-sensitive"]);
    let raw = fs::read_to_string(hidden["path"].as_str().unwrap()).unwrap();
    for marker in ["read_config", "fictional-marker", GIF] {
        assert!(!raw.contains(marker));
    }
    assert!(raw.contains("Lookup") && raw.contains("Save"));
}

#[test]
fn structured_claude_mcp_results_retain_service_images_and_activity() {
    let f = Fixture::new();
    let (key, source) = structured_claude(
        &f,
        &[
            ("user", json!("Inspect the book")),
            (
                "assistant",
                json!([
                    {"type":"mcp_tool_use","id":"remote","server_name":"books","name":"read","input":{"title":"sample-input"}},
                    {"type":"mcp_tool_use","id":"detail","server_name":"docs__v2","name":"lookup","input":{"k":3}},
                    {"type":"mcp_tool_result","tool_use_id":"detail","is_error":true,"content":[{"type":"text","text":"missing section"}]},
                    {"type":"mcp_tool_result","tool_use_id":"remote","is_error":false,"content":[
                        {"type":"text","text":"first-page"},{"type":"image","source":{"type":"base64","media_type":"image/gif","data":GIF}},
                        {"type":"opaque","text":"hidden-marker"},{"type":"text","text":"last-page"}]},
                    {"type":"text","text":"Finished"}
                ]),
            ),
        ],
    );
    let before = fs::read(&source).unwrap();
    let p = f.run(&["preview", &key]);
    assert_eq!(p["preservation"]["codex"]["native_pairs"], 2);
    assert_eq!(p["preservation"]["codex"]["images"], 1);
    assert_eq!(p["preservation"]["qoder-cli"]["omitted_images"], 1);
    assert_eq!(p["chat"]["skipped"]["other"], 1);
    let messages = &p["chat"]["messages"];
    assert_eq!(messages[1]["detail"]["name"], "mcp__books__read");
    assert_eq!(messages[2]["detail"]["name"], "call_mcp_tool");
    assert_eq!(messages[3]["detail"]["error"], true);
    assert_eq!(
        messages[4]["text"],
        "first-page\n[Image · image/gif]\nlast-page"
    );
    let mut keys = vec![key.clone()];
    for target in ["codex", "opencode", "new-qoder", "qoder-cli"] {
        let receipt = f.run(&["copy", &key, "--to", target]);
        let new = format!("{target}:{}", receipt["id"].as_str().unwrap());
        let result = f.run(&["preview", &new]);
        assert_eq!(
            result["chat"]["messages"][1]["detail"]["name"],
            "mcp__books__read"
        );
        assert!(result["chat"]["messages"][3]["text"]
            .as_str()
            .unwrap()
            .contains("missing section"));
        assert!(!result.to_string().contains("hidden-marker"));
        assert!(result["chat"]["messages"][4]["text"]
            .as_str()
            .unwrap()
            .contains("last-page"));
        assert_eq!(
            f.run(&["copy-check", &new, "--require-intact"])[0]["status"],
            "match"
        );
        keys.push(new);
    }
    let stats = f.run(&["activity"]);
    let filtered = f.run(&["activity", "--history", "exclude-copied"]);
    let copied = f.run(&["activity", "--history", "only-copied"]);
    assert_eq!(filtered["sessions"].as_array().unwrap().len(), 1);
    assert_eq!(filtered["sessions"][0]["row"]["key"], key);
    assert_eq!(copied["sessions"].as_array().unwrap().len(), 4);
    assert_eq!(stats["unverified_copies"], 0);
    assert_eq!(stats["history_unavailable"], false);
    for key in keys {
        let hits = stats["sessions"]
            .as_array()
            .unwrap()
            .iter()
            .find(|s| s["row"]["key"] == key)
            .unwrap()["hits"]
            .as_array()
            .unwrap();
        assert_eq!(hits.len(), 2);
        assert!(hits
            .iter()
            .any(|h| h["name"] == "books" && h["tool"] == "read" && h["index"] == 1));
        assert!(hits
            .iter()
            .any(|h| h["name"] == "docs__v2" && h["tool"] == "lookup" && h["index"] == 2));
    }
    assert!(!stats.to_string().contains("sample-input"));
    let journal = f.dir.path().join(".turnraft/copies.sqlite");
    fs::write(&journal, "broken receipt store").unwrap();
    let degraded = f.run(&["activity", "--history", "exclude-copied"]);
    assert_eq!(degraded["history_unavailable"], true);
    assert_eq!(degraded["sessions"].as_array().unwrap().len(), 5);
    assert_eq!(fs::read_to_string(journal).unwrap(), "broken receipt store");
    assert_eq!(fs::read(&source).unwrap(), before);
}

#[test]
fn structured_claude_mcp_never_upgrades_a_mixed_pair_or_untyped_content() {
    let f = Fixture::new();
    let (key, _) = structured_claude(
        &f,
        &[
            ("user", json!("Inspect")),
            (
                "assistant",
                json!([
                        {"type":"tool_use","id":"fake","name":"mcp__books__read","input":{}},
                        {"type":"mcp_tool_result","tool_use_id":"fake","content":[{"type":"text","text":"fake report"}]},
                        {"type":"mcp_tool_use","id":"broken","server_name":"books","name":"read","input":{}},
                        {"type":"mcp_tool_result","tool_use_id":"broken","content":{"secret":"hidden-marker"}},
                {"type":"mcp_tool_result","content":[{"type":"text","text":"unlinked"}]},
                        {"type":"text","text":"Done"}
                    ]),
            ),
        ],
    );
    let plan = f.run(&["preview", &key]);
    assert_eq!(plan["preservation"]["codex"]["native_pairs"], 0);
    assert_eq!(
        plan["preservation"]["codex"]["tool_text_reasons"]["mismatched_type"]["count"],
        2
    );
    assert_eq!(plan["chat"]["skipped"]["tools"], 1);
    assert_eq!(
        plan["preservation"]["codex"]["tool_text_reasons"]["missing_id"]["count"],
        1
    );
    assert!(plan.to_string().contains("unlinked"));
    assert!(!plan.to_string().contains("hidden-marker"));
}

#[test]
fn copy_chain_keeps_usage_at_its_origin_and_counts_new_work_once() {
    let f = Fixture::new();
    Connection::open(f.dir.path().join("qoder.db"))
        .unwrap()
        .execute_batch(
            "ALTER TABLE chat_session_messages ADD COLUMN turn_total_tokens INTEGER DEFAULT 500",
        )
        .unwrap();
    let first = f.run(&["copy", "trae:demo", "--to", "claude"]);
    let mut source = format!("claude:{}", first["id"].as_str().unwrap());
    let path = PathBuf::from(first["path"].as_str().unwrap());
    let text = fs::read_to_string(&path).unwrap();
    let mut records = text
        .lines()
        .map(|line| serde_json::from_str::<Value>(line).unwrap())
        .collect::<Vec<_>>();
    let record = records
        .iter_mut()
        .rev()
        .find(|r| r["type"] == "assistant")
        .unwrap();
    record["message"]["model"] = json!("claude-sonnet-4-6");
    record["message"]["usage"] = json!({"input_tokens":200,"output_tokens":10});
    let original = records.iter().map(|v| format!("{v}\n")).collect::<String>();
    fs::write(&path, &original).unwrap();
    let before = f.run(&["usage", "--by-session"]);
    assert_eq!(before["total"], 210);
    assert_eq!(before["unreadable"], 0);
    let mut open_id = String::new();
    for target in ["codex", "qoder-cli", "new-qoder", "opencode", "claude"] {
        let copy = f.run(&["copy", &source, "--to", target]);
        let id = copy["id"].as_str().unwrap();
        if target == "opencode" {
            open_id = id.to_owned();
        }
        source = format!("{target}:{id}");
        assert_eq!(before, f.run(&["usage", "--by-session"]), "{target}");
    }
    let db = Connection::open(f.dir.path().join("open.db")).unwrap();
    db.execute(
        "INSERT INTO message VALUES('next',?1,1781000000000,1781000000000,?2)",
        [
            open_id.clone(),
            json!({"role":"assistant","modelID":"gpt-5.4","tokens":{"input":100,"output":20}})
                .to_string(),
        ],
    )
    .unwrap();
    let after = f.run(&["usage", "--by-session"]);
    assert_eq!(after["total"], 330);
    assert_eq!(after["rows"].as_array().unwrap().len(), 2);
    assert!(after["rows"]
        .as_array()
        .unwrap()
        .iter()
        .any(|r| r["session"] == format!("opencode:{open_id}") && r["total"] == 120));
    assert_eq!(fs::read_to_string(path).unwrap(), original);
}

fn upgraded(f: &Fixture) -> Connection {
    let db = Connection::open(f.dir.path().join("open.db")).unwrap();
    db.execute_batch(include_str!("fixtures/opencode-v2.sql"))
        .unwrap();
    db
}

#[test]
fn opencode_v1_only_uses_local_active_history_without_a_default() {
    let f = Fixture::new();
    let db = Connection::open(f.dir.path().join("open.db")).unwrap();
    let copy = || {
        let receipt = f.run(&["copy", "trae:demo", "--to", "opencode"]);
        let mut query = db
            .prepare("SELECT data FROM message WHERE session_id=?1 ORDER BY time_created")
            .unwrap();
        let rows = query
            .query_map([receipt["id"].as_str().unwrap()], |r| r.get::<_, String>(0))
            .unwrap()
            .map(|s| serde_json::from_str::<Value>(&s.unwrap()).unwrap())
            .collect::<Vec<_>>();
        assert_eq!(rows.len(), 4);
        assert_eq!(rows[0]["model"], rows[2]["model"]);
        assert_eq!(rows[1]["providerID"], "turnraft");
        assert_eq!(rows[3]["modelID"], "imported");
        rows[0]["model"].clone()
    };
    let unknown = json!({"providerID":"turnraft","modelID":"imported"});
    let file = f.project.join("opencode.jsonc");
    fs::write(
        &file,
        r#"{/*local*/"model":"turnraft/vendor/chat","enabled_providers":["turnraft"]}"#,
    )
    .unwrap();
    assert_eq!(
        copy(),
        json!({"providerID":"turnraft","modelID":"vendor/chat"})
    );
    fs::remove_file(&file).unwrap();
    // A prior copy must not become the default after removing a profile.
    assert_eq!(copy(), unknown);
    db.execute_batch("ALTER TABLE session ADD COLUMN workspace_id TEXT")
        .unwrap();
    db.execute("INSERT INTO session(id,project_id,directory,version,time_updated) VALUES('s','global',?1,'1.3.3',1)",
        [f.project.to_str().unwrap()]).unwrap();
    db.execute(
        "INSERT INTO message(id,session_id,time_created,data) VALUES('m','s',5,?1)",
        [json!({"role":"user","model":{"providerID":"local","modelID":"recent"}}).to_string()],
    )
    .unwrap();
    let recent = json!({"providerID":"local","modelID":"recent"});
    assert_eq!(copy(), recent);
    for field in ["workspace_id", "parent_id", "time_archived", "revert"] {
        db.execute(&format!("UPDATE session SET {field}=1 WHERE id='s'"), [])
            .unwrap();
        assert_eq!(copy(), unknown, "{field}");
        db.execute(&format!("UPDATE session SET {field}=NULL WHERE id='s'"), [])
            .unwrap();
    }
    fs::write(&file, r#"{"model":"next/new"}"#).unwrap();
    assert_eq!(copy(), json!({"providerID":"next","modelID":"new"}));
    let other = f.project.join("opencode.json");
    fs::write(&other, r#"{"model":"next/another"}"#).unwrap();
    assert_eq!(copy(), unknown);
    fs::remove_file(&other).unwrap();
    for config in [
        r#"{"model":"local/{env:KEY}"}"#,
        r#"{"model":"https://example.com"}"#,
        r#"{"model":"local/sk-secret"}"#,
        r#"{"model":null}"#,
        r#"{"disabled_providers":["local"]}"#,
        r#"{"enabled_providers":["another"]}"#,
        r#"{"model":"local/chat","model":"local/other"}"#,
        "{",
    ] {
        fs::write(&file, config).unwrap();
        assert_eq!(copy(), unknown, "{config}");
    }
    fs::remove_file(file).unwrap();
    db.execute(
        "UPDATE session SET directory=directory||'/sibling' WHERE id='s'",
        [],
    )
    .unwrap();
    assert_eq!(copy(), unknown);
}

#[test]
fn opencode_v2_does_not_pin_a_previous_provider_on_a_new_copy() {
    let f = Fixture::new();
    let db = upgraded(&f);
    let dir = f.project.to_str().unwrap();
    db.execute("INSERT INTO project(id,worktree) VALUES('p',?1)", [dir])
        .unwrap();
    db.execute("INSERT INTO session_v2(id,project_id,directory,model,time_updated) VALUES('old','p',?1,?2,20)",
        [dir,r#"{"providerID":"old","id":"previous"}"#]).unwrap();
    let receipt = f.run(&["copy", "trae:demo", "--to", "opencode"]);
    let pinned: bool = db
        .query_row(
            "SELECT model IS NOT NULL FROM session_v2 WHERE id=?1",
            [receipt["id"].as_str().unwrap()],
            |r| r.get(0),
        )
        .unwrap();
    assert!(!pinned);
}

#[test]
fn opencode_v2_requires_a_unique_local_project_and_rolls_back_every_table() {
    let f = Fixture::new();
    let db = upgraded(&f);
    let project = f.project.to_str().unwrap();
    db.execute(
        "INSERT INTO project(id,worktree) VALUES('parent',?1)",
        [f.project.parent().unwrap().to_str().unwrap()],
    )
    .unwrap();
    let missing = || {
        let p = f.run(&["preview", "trae:demo"]);
        assert_eq!(p["opencode_project_required"], true);
        assert!(!p["targets"]
            .as_array()
            .unwrap()
            .contains(&json!("opencode")));
        let result = f.command(&["copy", "trae:demo", "--to", "opencode"]);
        assert!(!result.status.success());
        assert!(String::from_utf8_lossy(&result.stderr).contains("No unique OpenCode project"));
    };
    missing();
    db.execute(
        "INSERT INTO project(id,worktree) VALUES ('a',?1),('b',?1)",
        [project],
    )
    .unwrap();
    missing();
    db.execute_batch("UPDATE project SET time_archived=1 WHERE id='b';
        CREATE TRIGGER interrupt BEFORE INSERT ON event_sequence BEGIN SELECT RAISE(ABORT,'fail'); END;").unwrap();
    let args = ["copy", "trae:demo", "--to", "opencode"];
    let failure = f.command(&args);
    assert!(!failure.status.success());
    assert!(String::from_utf8_lossy(&failure.stderr).contains("fail"));
    for table in [
        "session",
        "session_v2",
        "session_message",
        "session_part",
        "event_sequence",
    ] {
        assert_eq!(
            db.query_row(&format!("SELECT count(*) FROM {table}"), [], |r| r
                .get::<_, i64>(0))
                .unwrap(),
            0
        );
    }
    db.execute_batch("DROP TRIGGER interrupt").unwrap();
    let receipt = f.run(&args);
    let id = receipt["id"].as_str().unwrap();
    let key = format!("opencode:{id}");
    assert_eq!(
        db.query_row("SELECT project_id FROM session_v2 WHERE id=?1", [id], |r| r
            .get::<_, String>(0))
            .unwrap(),
        "a"
    );
    assert_eq!(
        db.query_row(
            "SELECT seq FROM event_sequence WHERE aggregate_id=?1",
            [id],
            |r| r.get::<_, i64>(0)
        )
        .unwrap(),
        5
    );
    assert_eq!(f.run(&["copy-check", &key])[0]["status"], "match");
    assert_eq!(f.run(&["usage"])["total"], 0);
}

#[test]
fn opencode_v2_reads_mixed_upgrade_stores_without_replaying_or_billing_legacy_rows() {
    let f = Fixture::new();
    let db = upgraded(&f);
    db.execute(
        "INSERT INTO project(id,worktree) VALUES('a',?1)",
        [f.project.to_str().unwrap()],
    )
    .unwrap();
    db.execute_batch(r#"
      INSERT INTO session(id,title,directory,time_updated) SELECT 'old','Legacy',worktree,11 FROM project;
      INSERT INTO session(id,title,directory,time_updated) SELECT 'same','Duplicate',worktree,11 FROM project;
      INSERT INTO session(id,title,directory,time_updated) SELECT 'archived','Hidden',worktree,11 FROM project;
      INSERT INTO message(id,session_id,time_created,data) VALUES
      ('old1','old',1700000000000,'{"role":"assistant","tokens":{"output":7}}'),
      ('dupe','same',1700000000000,'{"role":"assistant","tokens":{"output":999}}');
      INSERT INTO part(id,session_id,message_id,data) VALUES('x','old','old1','{"type":"text","text":"Old text"}');
      INSERT INTO session_v2(id,project_id,directory,title,time_updated) SELECT 'same',id,worktree,'Current',22 FROM project;
      INSERT INTO session_v2(id,project_id,directory,title,time_archived) SELECT 'archived',id,worktree,'Archived',33 FROM project;
      INSERT INTO session_v2(id,project_id,directory,fork_session_id) SELECT 'fork',id,worktree,'same' FROM project;
      INSERT INTO session_message(id,session_id,type,seq,time_created,data) VALUES
      ('u','same','user',1,1700000000000,'{"text":"Read","files":[{"source":{"type":"inline"},"mime":"image/png","data":"AQID"}]}'),
      ('a','same','assistant',2,1700000000001,'{"model":{"providerID":"local","id":"fixture"},"tokens":{"input":10,"output":4,"reasoning":2,"cache":{"read":1,"write":3}}}'),
      ('idle','same','idle',3,1700000000002,'{}'),
      ('inherited','fork','assistant',2,1700000000001,'{"tokens":{"input":20}}'),
      ('msg_fork_notice_fork','fork','synthetic',3,1700000000003,'{"text":"internal"}'),
      ('follow','fork','assistant',4,1700000000004,'{"tokens":{"input":3}}');
      INSERT INTO session_part(message_id,session_id,ordinal,type,data) VALUES
      ('a','same',4,'text','{"type":"text","text":"End"}'),
      ('a','same',0,'reasoning','{"type":"reasoning","text":"hidden trace"}'),
      ('a','same',1,'tool','{"type":"tool","id":"one","name":"read","state":{"input":{"path":"image"},"status":"completed","content":[{"type":"file","mime":"image/png","uri":"data:image/png;base64,AQID"},{"type":"text","text":"visible"}]}}'),
      ('a','same',2,'tool','{"type":"tool","id":"two","name":"read","state":{"input":{},"status":"error","error":{"type":"tool.execution","message":"File missing"}}}'),
      ('a','same',3,'reasoning','{"type":"reasoning","summary":"Public summary"}');
    "#).unwrap();
    let list = f.run(&["list", "--agent", "opencode"]);
    assert_eq!(list["sessions"].as_array().unwrap().len(), 3);
    assert_eq!(list["unreadable"], 0);
    assert!(!f
        .command(&["preview", "opencode:archived"])
        .status
        .success());
    assert_eq!(
        f.run(&["preview", "opencode:old"])["chat"]["messages"][0]["text"],
        "Old text"
    );
    let preview = f.run(&["preview", "opencode:same"]);
    let rows = &preview["chat"]["messages"];
    assert_eq!(rows[0]["text"], "Read");
    assert_eq!(rows[2]["detail"]["id"], "one");
    assert_eq!(rows[3]["detail"]["id"], "two");
    assert_eq!(rows[4]["text"], "[Image · image/png]\nvisible");
    assert_eq!(rows[5]["detail"]["error"], true);
    assert_eq!(rows[5]["text"], "File missing");
    assert_eq!(rows[6]["text"], "Public summary");
    assert_eq!(rows[7]["text"], "End");
    assert_eq!(preview["preservation"]["codex"]["images"], 2);
    assert!(!preview.to_string().contains("hidden trace"));
    assert!(!preview.to_string().contains("AQID"));
    let usage = f.run(&["usage", "--by-session"]);
    assert_eq!(usage["total"], 30);
    let current = usage["rows"]
        .as_array()
        .unwrap()
        .iter()
        .find(|row| row["session"] == "opencode:same")
        .unwrap();
    assert_eq!(current["total"], 20);
    assert_eq!(current["provider"], "local");
    assert_eq!(current["model"], "fixture");
    let copy = f.run(&["copy", "opencode:same", "--to", "codex"]);
    let back = f.run(&[
        "copy",
        &format!("codex:{}", copy["id"].as_str().unwrap()),
        "--to",
        "opencode",
    ]);
    let returned = f.run(&[
        "preview",
        &format!("opencode:{}", back["id"].as_str().unwrap()),
    ]);
    assert_eq!(returned["chat"]["messages"][5]["detail"]["error"], true);
    assert_eq!(returned["chat"]["messages"][4]["detail"], rows[4]["detail"]);
    assert_eq!(f.run(&["usage"])["total"], 30);
}

#[test]
fn opencode_v2_upgrade_reads_inline_parts_preserving_image_positions() {
    let f = Fixture::new();
    let db = upgraded(&f);
    db.execute(
        "INSERT INTO project(id,worktree) VALUES('a',?1)",
        [f.project.to_str().unwrap()],
    )
    .unwrap();
    db.execute_batch(r#"
      INSERT INTO session_v2(id,project_id,directory,title,time_updated,version)
          SELECT 'converted',id,worktree,'Example',22,'1.3.3' FROM project;
      INSERT INTO session_message(id,session_id,type,seq,time_created,data) VALUES
        ('u','converted','user',0,1700000000000,'{"text":"Review this image"}'),
        ('tools','converted','assistant',1,1700000000001,'{"content":[
          {"type":"tool","name":"read","id":"first","state":{"status":"completed","input":{},"content":[{"type":"text","text":"OK"}],"metadata":{"turnraftResultIndex":1}}},
          {"type":"tool","name":"read","id":"second","state":{"status":"completed","input":{},"content":[
             {"type":"text","text":"before\nafter"},{"type":"file","mime":"image/png","uri":"data:image/png;base64,AQID"}],
             "metadata":{"turnraftResultIndex":0,"turnraftLayout":[6,null,5]}}}]}'),
        ('a','converted','assistant',2,1700000000002,'{"content":[{"type":"text","text":"Read the screenshot"}]}'),
        ('more','converted','assistant',3,1700000000003,'{"content":[{"type":"text","text":"Duplicate"}]}');
      INSERT INTO session_part(message_id,session_id,ordinal,type,data) VALUES
        ('more','converted',0,'text','{"type":"text","text":"Follow-up"}');
    "#).unwrap();
    let preview = f.run(&["preview", "opencode:converted"]);
    let messages = preview["chat"]["messages"].as_array().unwrap();
    assert_eq!(messages.len(), 7);
    assert_eq!(messages[3]["detail"]["id"], "second");
    assert_eq!(messages[3]["text"], "before\n[Image · image/png]\nafter");
    assert_eq!(messages[4]["text"], "OK");
    assert_eq!(messages[5]["text"], "Read the screenshot");
    assert_eq!(messages[6]["text"], "Follow-up");
    assert_eq!(preview["preservation"]["codex"]["native_pairs"], 2);
    let r = f.run(&["copy", "opencode:converted", "--to", "codex"]);
    assert_eq!(r["preservation"]["images"], 1);
    db.execute_batch(
        "UPDATE session_message SET data=replace(data,'[6,null,5]','[2,null,1]') WHERE id='tools'",
    )
    .unwrap();
    let fallback = f.run(&["preview", "opencode:converted"]);
    assert_eq!(
        fallback["chat"]["messages"][3]["text"],
        "before\nafter\n[Image · image/png]"
    );
}
