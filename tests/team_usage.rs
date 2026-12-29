//! Usage reads recorded native links, without needing a live team or any client.
#![cfg(unix)]

use serde_json::{json, Value};
use std::{
    fs,
    io::Write,
    path::{Path, PathBuf},
    process::Command,
};

fn id(n: usize) -> String {
    format!("00000000-0000-4000-8000-{n:012}")
}

fn rollout(n: usize) -> String {
    format!("sessions/2026/05/01/rollout-demo-{}.jsonl", id(n))
}

fn recorded(home: &Path) -> Value {
    let workspace = home.join("private-workspace");
    fs::create_dir(&workspace).unwrap();
    let mut events = vec![json!({"type":"user","text":"private-request"})];
    for (index, agent) in ["codex:2", "codex:sub1", "claude", "opencode"]
        .iter()
        .enumerate()
    {
        let call = index + 1;
        events.push(json!({"type":"delegate","call":call,"to":agent,"task":"private-assignment"}));
        events.push(json!({"type":"report","call":call,"from":agent,"text":"private-report"}));
    }
    events.push(json!({"type":"reply","text":"private-answer"}));
    json!({
        "id":id(8),"task":"private-request","created":1,"state":"done","current":"codex",
        "summary":"private-answer","error":"","assignments":[],"results":[],
        "team":{"id":id(9),"name":"private-team","workspace":workspace,"lead":"codex",
            "members":["codex:2","claude","opencode"],"writers":[]},
        "codex":{"id":id(0),"hash":"","events":0,"native":rollout(0)},
        "chat":{"auto":false,"events":events,
            "guests":{"codex:sub1":{"role":"private-role","write":false}},
            "invites":{"2":{"agent":"codex","role":"private-role"}},
            "codex_threads":{"1":id(1),"2":id(2)},
            "claude_threads":{"3":{"id":id(3),"write":false}}
        }
    })
}

fn query(home: &Path, job: &Value, success: bool) -> Value {
    let dir = home.join(".turnraft/teams");
    fs::create_dir_all(&dir).unwrap();
    let run = job["id"].as_str().unwrap();
    let path = dir.join(format!("{run}.run"));
    let original = serde_json::to_vec(job).unwrap();
    fs::write(&path, &original).unwrap();
    let out = Command::new(env!("CARGO_BIN_EXE_turnraft"))
        .env_clear()
        .env("HOME", home)
        .env("PATH", home.join("no-clients"))
        .env("TURNRAFT_OPENCODE_DB", home.join("open.db"))
        .env("TURNRAFT_NEW_QODER_DB", home.join("new.db"))
        .args(["teams", "usage", run])
        .output()
        .unwrap();
    let error = String::from_utf8_lossy(&out.stderr);
    assert!(!error.contains("private-"));
    assert!(!String::from_utf8_lossy(&out.stdout).contains("private-"));
    assert_eq!(out.status.success(), success, "{error}");
    assert_eq!(fs::read(path).unwrap(), original);
    assert_eq!(fs::read_dir(dir).unwrap().count(), 1);
    if success {
        serde_json::from_slice(&out.stdout).unwrap()
    } else {
        assert!(out.stdout.is_empty());
        Value::Null
    }
}

fn counters(input: u64, cached: u64, output: u64) -> Value {
    json!({
        "type":"event_msg","timestamp":"2026-05-01T00:00:00Z",
        "payload":{"type":"token_count","info":{"total_token_usage":{
            "input_tokens":input,"cached_input_tokens":cached,"output_tokens":output
        }}}
    })
}

fn codex(home: &Path, n: usize, cwd: &Path, model: &str) -> PathBuf {
    let path = home.join(".codex").join(rollout(n));
    fs::create_dir_all(path.parent().unwrap()).unwrap();
    let meta = json!({"type":"session_meta","payload":{"id":id(n),"cwd":cwd}});
    let turn = json!({"type":"turn_context","payload":{"turn_id":id(n),"model":model}});
    let body =
        json!({"type":"event_msg","payload":{"type":"user_message","message":"private-body"}});
    let usage = counters(100, 40, 10);
    // Identical cumulative snapshots within one thread count once.
    fs::write(&path, format!("{meta}\n{turn}\n{body}\n{usage}\n{usage}\n")).unwrap();
    path
}

#[test]
fn desktop_dispatch_uses_the_same_read_only_scope_as_the_cli() {
    // Isolate HOME without mutating the environment of other test threads.
    let run = id(8);
    if std::env::var_os("TURNRAFT_TEST_DESK_USAGE").is_some() {
        let req = json!({"op":"teams","action":"usage","id":run});
        let response = turnraft::desk::run(req.clone()).unwrap();
        assert_eq!(response["total"], 110);
        assert_eq!(response["threads"][0]["status"], "ok");
        assert_eq!(response["threads"][1]["status"], "missing");
        let mut outside = req;
        outside["thread_id"] = json!(id(7));
        assert!(turnraft::desk::run(outside).is_err());
        return;
    }
    let root = tempfile::tempdir().unwrap();
    let home = root.path().canonicalize().unwrap();
    let job = recorded(&home);
    let cwd = Path::new(job["team"]["workspace"].as_str().unwrap());
    for n in [0, 7] {
        codex(&home, n, cwd, "gpt-5.4");
    }
    assert_eq!(query(&home, &job, true)["total"], 110);
    let result = Command::new(std::env::current_exe().unwrap())
        .env_clear()
        .env("HOME", home)
        .env("TURNRAFT_TEST_DESK_USAGE", "1")
        .args([
            "--exact",
            "desktop_dispatch_uses_the_same_read_only_scope_as_the_cli",
        ])
        .output()
        .unwrap();
    let report = String::from_utf8_lossy(&result.stdout);
    assert!(
        result.status.success() && report.contains("1 passed"),
        "{report}"
    );
}

#[test]
fn each_native_thread_counts_once_and_unknown_prices_stay_visible() {
    let root = tempfile::tempdir().unwrap();
    let home = root.path().canonicalize().unwrap();
    let job = recorded(&home);
    let cwd = Path::new(job["team"]["workspace"].as_str().unwrap());
    // #7 is an unrelated session in the same workspace.
    for n in [0, 1, 7] {
        codex(&home, n, cwd, "gpt-5.4");
    }
    codex(&home, 2, cwd, "private-unknown-model");
    let dir = home.join(".claude/projects/demo");
    fs::create_dir_all(&dir).unwrap();
    let message = json!({
        "type":"assistant","sessionId":id(3),"cwd":cwd,"timestamp":"2026-05-01T00:00:00Z",
        "message":{"id":"private-message","model":"claude-sonnet-4-6",
            "content":"private-response","usage":{
                "input_tokens":100,"output_tokens":10,"cache_read_input_tokens":50,
                "cache_creation_input_tokens":20
            }}
    });
    fs::write(
        dir.join(format!("{}.jsonl", id(3))),
        format!("{message}\n{message}\n"),
    )
    .unwrap();

    let usage = query(&home, &job, true);
    assert_eq!(usage["total"], 510);
    assert_eq!(usage["cost_usd"], 0.00116);
    assert_eq!(usage["unpriced_tokens"], 110);
    let threads = usage["threads"].as_array().unwrap();
    assert_eq!(threads.len(), 5);
    for (i, agent) in ["codex", "codex:2", "codex:sub1", "claude", "opencode"]
        .iter()
        .enumerate()
    {
        assert_eq!(threads[i]["agent"], *agent);
        assert_eq!(threads[i].get("call"), Some(&json!((i > 0).then_some(i))));
    }
    for thread in &threads[..3] {
        assert_eq!(thread["status"], "ok");
        assert_eq!(thread["total"], 110);
        assert_eq!(thread["input"], 60);
        assert_eq!(thread["read"], 40);
        assert_eq!(thread["output"], 10);
    }
    assert_eq!(threads[0]["cost_usd"], 0.00031);
    assert_eq!(threads[2]["cost_usd"], Value::Null);
    assert_eq!(threads[2]["unpriced_tokens"], 110);
    assert_eq!(threads[3]["total"], 180);
    assert_eq!(threads[3]["write"], 20);
    assert_eq!(threads[3]["cost_usd"], 0.00054);
    assert_eq!(threads[4]["status"], "unlinked");

    // A native follow-up updates the same member's cumulative counters.
    let mut log = fs::OpenOptions::new()
        .append(true)
        .open(home.join(".codex").join(rollout(1)))
        .unwrap();
    let turn = json!({"type":"turn_context","payload":{"model":"private-model","turn_id":"later"}});
    writeln!(log, "{turn}\n{}", counters(103, 41, 11)).unwrap();
    let updated = query(&home, &job, true);
    assert_eq!(updated["total"], 514);
    assert_eq!(updated["cost_usd"], usage["cost_usd"]);
    assert_eq!(updated["threads"][1]["total"], 114);
    assert_eq!(updated["threads"][1]["unpriced_tokens"], 4);
}

#[test]
fn copies_wrong_workspaces_and_missing_logs_never_supply_estimated_usage() {
    let root = tempfile::tempdir().unwrap();
    let home = root.path().canonicalize().unwrap();
    let mut job = recorded(&home);
    let cwd = home.join("private-workspace");
    codex(&home, 0, &cwd, "gpt-5.4");
    codex(&home, 1, &home, "gpt-5.4");
    let path = codex(&home, 2, &cwd, "gpt-5.4");
    let original = fs::read_to_string(&path).unwrap();
    fs::write(&path, original.replace(&id(2), &id(7))).unwrap();
    // An adopted transcript can have a native path and a nonzero mirror prefix.
    job["codex"]["events"] = json!(5);
    for copied in [false, true] {
        if copied {
            job["codex"].as_object_mut().unwrap().remove("native");
        }
        let usage = query(&home, &job, true);
        assert_eq!(usage["total"], 0);
        assert_eq!(usage["cost_usd"], Value::Null);
        let rows = &usage["threads"];
        assert_eq!(rows[0]["status"], "unlinked");
        for i in 1..=3 {
            assert_eq!(rows[i]["status"], "missing");
        }
    }

    let meta = original.lines().next().unwrap();
    fs::write(&path, format!("{meta}\n")).unwrap();
    let empty = query(&home, &job, true);
    assert_eq!(empty["threads"][2]["status"], "empty");
    let damaged = original.replacen('\n', "\n{broken token_count\n", 1);
    fs::write(&path, damaged).unwrap();
    let partial = query(&home, &job, true);
    assert_eq!(partial["threads"][2]["status"], "partial");
    assert_eq!(partial["total"], 110);
}

#[test]
fn opencode_counts_only_assistant_messages_from_the_bound_session_and_workspace() {
    let root = tempfile::tempdir().unwrap();
    let home = root.path().canonicalize().unwrap();
    let mut job = recorded(&home);
    let linked = "ses_0123456789ABCDEF";
    job["chat"]["opencode_threads"] = json!({"4":{"id":linked,"write":false}});
    let db = rusqlite::Connection::open(home.join("open.db")).unwrap();
    db.execute_batch(
        "CREATE TABLE session(id,directory);
         CREATE TABLE message(session_id,time_created,data);",
    )
    .unwrap();
    for session in [linked, "ses_unrelated123456"] {
        db.execute(
            "INSERT INTO session VALUES(?,?)",
            [session, job["team"]["workspace"].as_str().unwrap()],
        )
        .unwrap();
        for role in ["user", "assistant"] {
            let data = json!({"role":role,"modelID":"private-model","text":"private-text",
                "tokens":{"input":30,"output":10,"reasoning":5,"cache":{"read":2,"write":3},"total":60}});
            db.execute(
                "INSERT INTO message VALUES(?,1781000000000,?)",
                [session, &data.to_string()],
            )
            .unwrap();
        }
    }
    let usage = query(&home, &job, true);
    assert_eq!(usage["total"], 60);
    assert_eq!(usage["unpriced_tokens"], 60);
    assert_eq!(usage["cost_usd"], Value::Null);
    let row = &usage["threads"][4];
    assert_eq!(row["status"], "ok");
    assert_eq!(row["output"], 15);
    assert_eq!(row["other"], 10);

    db.execute(
        "UPDATE session SET directory=? WHERE id=?",
        [home.to_str().unwrap(), linked],
    )
    .unwrap();
    let moved = query(&home, &job, true);
    assert_eq!(moved["threads"][4]["status"], "missing");
    assert_eq!(moved["total"], 0);
}

#[test]
fn pending_and_declined_tasks_are_excluded_but_failed_workers_stay_visible() {
    let root = tempfile::tempdir().unwrap();
    let home = root.path().canonicalize().unwrap();
    let mut job = recorded(&home);
    job["summary"] = json!("");
    job["chat"]["events"].as_array_mut().unwrap().truncate(8);
    for (state, current, count) in [
        ("review", "codex", 4),
        ("cancelled", "codex", 4),
        ("failed", "opencode", 5),
    ] {
        job["state"] = json!(state);
        job["current"] = json!(current);
        let events = job["chat"]["events"].as_array_mut().unwrap();
        if state != "review" {
            events.truncate(8);
            events.push(json!({"type":"stopped","reason":state}));
        }
        let usage = query(&home, &job, true);
        assert_eq!(usage["threads"].as_array().unwrap().len(), count, "{state}");
    }
}

#[test]
fn conflicting_or_orphaned_links_are_rejected_instead_of_double_counted() {
    let root = tempfile::tempdir().unwrap();
    let home = root.path().canonicalize().unwrap();
    let job = recorded(&home);
    for (kind, call, link) in [
        ("codex_threads", "1", json!(id(0))),
        ("codex_threads", "2", json!(id(1))),
        ("codex_threads", "5", json!(id(5))),
        ("claude_threads", "1", json!({"id":id(6),"write":false})),
    ] {
        let mut invalid = job.clone();
        invalid["chat"][kind][call] = link;
        query(&home, &invalid, false);
    }
}
