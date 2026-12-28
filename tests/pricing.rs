//! CLI totals must use request-level tiers and distinguish missing rates from zero.
use serde_json::{json, Value};
use std::{fs, process::Command};

#[test]
fn daily_totals_keep_request_rates_and_unknown_coverage() {
    let root = tempfile::tempdir().unwrap();
    let folder = root.path().join(".claude/projects/demo");
    fs::create_dir_all(&folder).unwrap();
    let file = folder.join("00000000-0000-4000-8000-000000000001.jsonl");
    let mut lines = String::new();
    let mut emit = |id: &str, model: &str, usage: Value| {
        let record = json!({"type":"assistant","cwd":"/example","timestamp":"2026-06-10T12:00:00Z",
            "message":{"id":id,"model":model,"usage":usage}});
        lines.push_str(&record.to_string());
        lines.push('\n');
    };
    // Neither request crosses the tier even though the combined day does.
    for id in ["a", "b", "b"] {
        emit(
            id,
            "claude-haiku-5-5",
            json!({"input_tokens":90000,"output_tokens":1000}),
        );
    }
    emit(
        "c",
        "claude-sonnet-4-6",
        json!({"cache_creation_input_tokens":300,"cache_creation":{"ephemeral_5m_input_tokens":200,"ephemeral_1h_input_tokens":100}}),
    );
    emit("d", "local-only", json!({"input_tokens":3000}));
    fs::write(file, lines).unwrap();
    let output = Command::new(env!("CARGO_BIN_EXE_turnraft"))
        .env_clear()
        .env("HOME", root.path())
        .env("CLAUDE_CONFIG_DIR", root.path().join(".claude"))
        .env("CODEX_HOME", root.path().join(".codex"))
        .env("TURNRAFT_QODER_HOME", root.path().join(".qoder"))
        .env("TURNRAFT_NEW_QODER_DB", root.path().join("new.sqlite"))
        .env("TURNRAFT_OPENCODE_DB", root.path().join("open.sqlite"))
        .args(["usage", "--json"])
        .output()
        .unwrap();
    assert!(output.status.success());
    let usage: Value = serde_json::from_slice(&output.stdout).unwrap();
    assert_eq!(usage["total"], 185300);
    assert_eq!(usage["unpriced_tokens"], 3000);
    assert_eq!(usage["cost_usd"], 0.02035);
    let rows = usage["rows"].as_array().unwrap();
    assert_eq!(rows.len(), 3);
    assert_eq!(
        rows.iter().find(|r| r["model"] == "local-only").unwrap()["cost_usd"],
        Value::Null
    );
}

fn usage(home: &std::path::Path, detail: bool) -> Value {
    let mut command = Command::new(env!("CARGO_BIN_EXE_turnraft"));
    command
        .env_clear()
        .env("HOME", home)
        .env("TZ", "UTC")
        .env("TURNRAFT_NEW_QODER_DB", home.join("qoder.db"))
        .env("TURNRAFT_OPENCODE_DB", home.join("open.db"))
        .args(["usage", "--json"]);
    if detail {
        command.arg("--by-session");
    }
    let out = command.output().unwrap();
    assert!(
        out.status.success(),
        "{}",
        String::from_utf8_lossy(&out.stderr)
    );
    serde_json::from_slice(&out.stdout).unwrap()
}

#[test]
fn independent_requests_streaming_and_session_breakdowns_reconcile() {
    let home = tempfile::tempdir().unwrap();
    let project = home.path().join(".claude/projects/bookstore");
    fs::create_dir_all(&project).unwrap();
    let first = "00000000-0000-4000-8000-000000000001";
    let second = "00000000-0000-4000-8000-000000000002";
    for (id, req) in [(first, "one"), (second, "two")] {
        let mut data = String::new();
        for n in [2, 10, 10] {
            let event = json!({"type":"assistant","timestamp":format!("2026-05-22T00:00:{n:02}Z"),
                "cwd":"/books","requestId":req,"message":{"id":"same","model":"claude-sonnet-4-6",
                "usage":{"input_tokens":100,"output_tokens":n},"content":"private-content"}});
            data.push_str(&format!("{event}\n"));
        }
        fs::write(project.join(format!("{id}.jsonl")), data).unwrap();
    }
    let summary = usage(home.path(), false);
    assert_eq!(summary["total"], 220);
    assert_eq!(summary["rows"].as_array().unwrap().len(), 1);
    assert!(!summary.to_string().contains(first));
    let detail = usage(home.path(), true);
    assert_eq!(summary["cost_usd"], detail["cost_usd"]);
    assert_eq!(summary["total"], detail["total"]);
    let rows = detail["rows"].as_array().unwrap();
    assert_eq!(rows.len(), 2);
    for (row, id) in rows.iter().zip([first, second]) {
        assert_eq!(row["session"], format!("claude:{id}"));
        assert_eq!(row["total"], 110);
        assert_eq!(row["cost_usd"], 0.00045);
    }
    assert!(!detail.to_string().contains("private-content"));
}

#[test]
fn simultaneous_codex_turns_and_forked_snapshots() {
    let home = tempfile::tempdir().unwrap();
    let dir = home.path().join(".codex/sessions/2026/05/01");
    fs::create_dir_all(&dir).unwrap();
    for (index, turn) in ["turn-1", "turn-2", "turn-1"].iter().enumerate() {
        let id = format!("00000000-0000-4000-8000-{index:012}");
        let mut data = String::new();
        for record in [
            json!({"type":"session_meta","payload":{"id":id,"cwd":"/books","model_provider":"openai"}}),
            json!({"type":"turn_context","payload":{"model":"gpt-5.4","turn_id":turn}}),
            json!({"type":"event_msg","timestamp":"2026-05-01T00:00:00Z","payload":{"type":"token_count",
                "info":{"total_token_usage":{"input_tokens":100,"cached_input_tokens":40,"output_tokens":10}}}}),
        ] {
            data.push_str(&format!("{record}\n"));
        }
        fs::write(dir.join(format!("rollout-test-{id}.jsonl")), data).unwrap();
    }
    let summary = usage(home.path(), false);
    assert_eq!(summary["total"], 220);
    assert_eq!(summary["rows"][0]["read"], 80);
    let detail = usage(home.path(), true);
    assert_eq!(detail["rows"].as_array().unwrap().len(), 2);
    assert_eq!(summary["cost_usd"], detail["cost_usd"]);
    assert_eq!(
        detail["rows"][0]["session"],
        "codex:00000000-0000-4000-8000-000000000000"
    );
}

#[test]
fn damaged_database_records_do_not_hide_other_sessions() {
    let home = tempfile::tempdir().unwrap();
    let db = rusqlite::Connection::open(home.path().join("open.db")).unwrap();
    db.execute_batch(
        r#"CREATE TABLE session(id,directory);
        INSERT INTO session VALUES('a','/books'),('b','/books');
        CREATE TABLE message(session_id,time_created,data);
        INSERT INTO message VALUES
        ('a',1781000000000,'{"role":"assistant","modelID":"gpt-5.4","tokens":{"input":100}}'),
        ('a','bad-time','{"role":"assistant","tokens":{"input":500}}'),
        ('b',1781000000000,'invalid-json'),
        ('b',1781000000000,'{"role":"assistant","modelID":"gpt-5.4","tokens":{"output":50}}');"#,
    )
    .unwrap();
    let db = rusqlite::Connection::open(home.path().join("qoder.db")).unwrap();
    db.execute_batch(r#"CREATE TABLE chat_sessions(session_id,cwd,model);
        INSERT INTO chat_sessions VALUES('test','/books','unknown');
        CREATE TABLE chat_session_messages(session_id,message_id,turn_id,turn_total_tokens,created_at,source);
        INSERT INTO chat_session_messages VALUES
        ('test','a','1','broken',1781000000000,'local'),('test','b','2',10,1781000000000,'local'),
        ('test','c','2',10,1781000000001,'local'),('test','z','2','broken',1781000000003,'local'),('test','d','3',500,1781000000002,'cli-import');"#).unwrap();
    let summary = usage(home.path(), false);
    assert_eq!(summary["total"], 160);
    assert_eq!(summary["unreadable"], 2);
    let detail = usage(home.path(), true);
    assert_eq!(detail["rows"].as_array().unwrap().len(), 3);
    assert_eq!(detail["total"], 160);
    assert_eq!(detail["unpriced_tokens"], 10);
    assert_eq!(detail["cost_usd"], summary["cost_usd"]);
    for id in ["opencode:a", "opencode:b", "new-qoder:test"] {
        assert!(detail["rows"]
            .as_array()
            .unwrap()
            .iter()
            .any(|row| row["session"] == id));
    }
}

#[test]
fn streaming_metadata_can_arrive_after_the_first_usage_update() {
    let home = tempfile::tempdir().unwrap();
    let folder = home.path().join(".qoder/projects/test");
    fs::create_dir_all(&folder).unwrap();
    let file = folder.join("00000000-0000-4000-8000-000000000001.jsonl");
    let lines = [
        json!({"type":"assistant","timestamp":"2026-05-22T10:00:00Z","message":{"id":"same","usage":{"input_tokens":100,"output_tokens":1}}}),
        json!({"type":"assistant","timestamp":"2026-05-22T10:00:01Z","requestId":"req","cwd":"/books","customProviderId":"provider","message":{"id":"same","model":"provider/gpt-5.4","usage":{"input_tokens":100,"output_tokens":3}}}),
    ];
    fs::write(file, format!("{}\n{}\n", lines[0], lines[1])).unwrap();
    let detail = usage(home.path(), true);
    assert_eq!(detail["total"], 103);
    assert_eq!(detail["unpriced_tokens"], 0);
    assert_eq!(detail["rows"][0]["model"], "gpt-5.4");
    assert_eq!(detail["rows"][0]["project"], "/books");
    assert_eq!(
        detail["rows"][0]["session"],
        "qoder-cli:00000000-0000-4000-8000-000000000001"
    );
}
