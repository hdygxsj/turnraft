//! Exercise team:RUN_ID through the regular preview, copy, search and export CLIs.
//! Only the group record is synthesized. Destination files and receipts are real.
#![cfg(unix)]

use serde_json::{json, Value};
use std::{
    fs,
    os::unix::fs::{symlink, PermissionsExt},
    path::{Path, PathBuf},
    process::{Command, Output},
};

const RUN: &str = "89001234-0000-4000-8000-0000000000ab";
const KEY: &str = "team:89001234-0000-4000-8000-0000000000ab";
const REQUEST: &str = "核对退款重试 🧪";
const REPORT: &str = "Coupon restored exactly once";
const SECRET: &str = "fake-marker-887766";

struct Fixture {
    _dir: tempfile::TempDir,
    home: PathBuf,
    path: PathBuf,
    job: Value,
}

impl Fixture {
    fn new() -> Self {
        let dir = tempfile::tempdir().unwrap();
        let home = dir.path().canonicalize().unwrap();
        for sub in [".codex", ".claude", ".turnraft/teams", "共享 项目", "bin"] {
            fs::create_dir_all(home.join(sub)).unwrap();
        }
        for name in ["codex", "claude", "opencode", "qodercli"] {
            let path = home.join("bin").join(name);
            fs::write(
                &path,
                "#!/bin/sh\necho invoked >> \"$HOME/calls\"\nexit 1\n",
            )
            .unwrap();
            fs::set_permissions(path, fs::Permissions::from_mode(0o700)).unwrap();
        }
        // No .team is required. The guest was dismissed and the saved group deleted.
        let job = json!({
            "id":RUN,"team":{"id":"10000000-0000-4000-8000-000000000001",
                "workspace":home.join("共享 项目"),"name":"书店","lead":"codex",
                "members":["codex:2"],"writers":["codex:2"]},
            "task":REQUEST,"created":1700000000000i64,"updated":1700000020000i64,
            "state":"done","current":"codex","assignments":[],"results":[],"error":"",
            "summary":"已复核。","chat":{
                "auto":false,"dismissed":["claude:sub1"],
                "invites":{"1":{"agent":"claude","role":"review"}},
                "assignment_scopes":{"1":{"role":"review","write":false},
                    "2":{"role":"testing","write":true}},
                "original_tasks":{"1":"private-original-proposal"},
                "help_requests":{"1":{"role":"Test specialist","task":"Check duplicate callbacks"}},
                "help_for":{"2":1},
                "events":[
                    {"type":"user","text":REQUEST},
                    {"type":"delegate","to":"claude:sub1","call":1,"task":"Audit refunds"},
                    {"type":"report","from":"claude:sub1","call":1,"text":REPORT},
                    {"type":"delegate","to":"codex:2","call":2,"task":"Run regression tests"},
                    {"type":"report","from":"codex:2","call":2,"text":"All checks passed"},
                    {"type":"reply","text":"已复核。"}
                ]
            }
        });
        let path = home.join(".turnraft/teams").join(format!("{RUN}.run"));
        let f = Self {
            _dir: dir,
            home,
            path,
            job,
        };
        f.save();
        f
    }

    fn save(&self) {
        fs::write(&self.path, serde_json::to_vec(&self.job).unwrap()).unwrap();
    }

    fn invoke(&self, args: &[&str]) -> Output {
        let out = Command::new(env!("CARGO_BIN_EXE_turnraft"))
            .env_clear()
            .env("HOME", &self.home)
            .env("PATH", self.home.join("bin"))
            .current_dir(&self.home)
            .args(args)
            .arg("--json")
            .output()
            .unwrap();
        assert!(
            !self.home.join("calls").exists(),
            "client was launched by {args:?}"
        );
        let err = String::from_utf8_lossy(&out.stderr);
        assert!(!err.contains("private-") && !err.contains(SECRET));
        out
    }

    fn run(&self, args: &[&str]) -> String {
        let out = self.invoke(args);
        assert!(out.status.success(), "{args:?} {out:?}");
        String::from_utf8(out.stdout).unwrap()
    }

    fn json(&self, args: &[&str]) -> Value {
        serde_json::from_str(&self.run(args)).unwrap()
    }

    fn deny(&self, args: &[&str]) {
        let out = self.invoke(args);
        assert!(
            !out.status.success() && out.stdout.is_empty(),
            "{args:?} {out:?}"
        );
    }

    fn deny_source(&self, key: &str) {
        self.deny(&["preview", key]);
        self.deny(&["export", key, "--unmasked"]);
        self.deny(&["copy", key, "--to", "claude"]);
    }
}

fn transcript(preview: &Value) -> Vec<(&str, &str)> {
    preview["chat"]["messages"]
        .as_array()
        .unwrap()
        .iter()
        .map(|message| {
            assert!(message.get("detail").is_none());
            (
                message["role"].as_str().unwrap(),
                message["text"].as_str().unwrap(),
            )
        })
        .collect()
}

#[test]
fn only_explicit_group_keys_copy_to_searchable_native_sessions() {
    let f = Fixture::new();
    let original = fs::read(&f.path).unwrap();
    assert_eq!(f.json(&["list"])["sessions"], json!([]));
    assert_eq!(f.json(&["search", REPORT])["total"], 0);
    let shown = f.json(&["teams", "show", RUN]);
    let preview = f.json(&["preview", KEY]);
    assert_eq!(preview["key"], KEY);
    assert_eq!(preview["team_name"], "书店");
    assert_eq!(preview["team_version"], shown["version"]);
    assert_eq!(
        preview["team_records"],
        json!([
            {"kind":"user"},
            {"kind":"task","agent":"claude:sub1","call":1},
            {"kind":"report","agent":"claude:sub1","call":1},
            {"kind":"task","agent":"codex:2","call":2},
            {"kind":"report","agent":"codex:2","call":2},
            {"kind":"lead","agent":"codex"}
        ])
    );
    assert_eq!(preview["chat"]["project"], f.job["team"]["workspace"]);
    assert!(!preview.to_string().contains("private-"));
    let messages = transcript(&preview);
    assert_eq!(messages.len(), 6);
    assert_eq!(messages[0], ("user", REQUEST));
    assert!(messages[1..].iter().all(|(role, _)| *role == "assistant"));
    for (i, parts) in [
        (
            1,
            &["Task #1", "claude:sub1", "review", "Audit refunds"][..],
        ),
        (
            2,
            &[
                "Report #1",
                "claude:sub1",
                REPORT,
                "Test specialist",
                "Check duplicate callbacks",
            ],
        ),
        (
            3,
            &["Task #2", "codex:2", "testing", "Run regression tests"],
        ),
        (4, &["Report #2", "codex:2", "All checks passed"]),
        (5, &["Lead codex", "已复核。"]),
    ] {
        for part in parts {
            assert!(messages[i].1.contains(part), "{part}: {messages:?}");
        }
    }
    for target in ["claude", "codex"] {
        assert!(preview["targets"]
            .as_array()
            .unwrap()
            .contains(&json!(target)));
        let args = ["copy", KEY, "--to", target, "--if-new"];
        let plan = f.json(&[args.as_slice(), &["--dry-run"]].concat());
        assert_eq!(plan["would_create"], true);
        assert_eq!(plan["version"], preview["version"]);
        assert_eq!(plan["count"], messages.len());
        assert!(plan.get("chat").is_none() && !plan.to_string().contains(REPORT));
        let token = plan["review"]["token"].as_str().unwrap();
        let review = [args.as_slice(), &["--review", token]].concat();
        let result = f.json(&review);
        assert_eq!(result["created"], true);
        assert_eq!(result["app"], target);
        assert_eq!(result["project"], preview["chat"]["project"]);
        let key = format!("{target}:{}", result["id"].as_str().unwrap());
        let path = Path::new(result["path"].as_str().unwrap());
        assert!(path.starts_with(f.home.join(format!(".{target}"))));
        let raw = fs::read_to_string(path).unwrap();
        assert!(!raw.contains("private-"));
        let native = f.json(&["preview", &key]);
        assert_eq!(transcript(&native), messages);
        let hits = f.json(&["search", REPORT, "--agent", target]);
        assert_eq!(hits["total"], 1);
        assert_eq!(hits["items"][0]["row"]["key"], key);
        assert_eq!(hits["items"][0]["index"], 2);
        assert_eq!(
            f.json(&["copy-check", &key, "--require-intact"])[0]["status"],
            "match"
        );
        f.deny(&review);
        let repeated = f.json(&args);
        assert_eq!(repeated["created"], false);
        assert_eq!(repeated["reason"], "existing");
        assert_eq!(repeated["review"]["previous"]["id"], result["id"]);
        assert_eq!(fs::read_to_string(path).unwrap(), raw);
    }
    let rows = f.json(&["list"]);
    let sessions = rows["sessions"].as_array().unwrap();
    assert_eq!(sessions.len(), 2);
    assert!(sessions.iter().all(|row| row["app"] != "team"));
    assert_eq!(fs::read(f.path).unwrap(), original);
}

#[test]
fn credentials_and_original_proposals_stay_out_of_reviewed_exports_and_filtered_copies() {
    let mut f = Fixture::new();
    f.job["chat"]["events"][4]["text"] = json!(format!("API_KEY={SECRET}"));
    f.save();
    let raw = f.json(&["export", KEY, "--format", "json", "--unmasked"]);
    assert!(raw.to_string().contains(SECRET));
    assert!(!raw.to_string().contains("private-"));
    let review = f.json(&["export", KEY, "--format", "json", "--dry-run"]);
    assert_eq!(review["hidden_records"], 1);
    assert_eq!(review["records"], 6);
    assert!(!review.to_string().contains(SECRET));
    let version = review["source_version"].as_str().unwrap();
    let plan = f.json(&["copy", KEY, "--to", "claude", "--dry-run"]);
    assert_eq!(plan["privacy"]["records"], 1);
    assert_eq!(plan["version"], version);
    assert!(!plan.to_string().contains(SECRET));
    let token = review["token"].as_str().unwrap();
    let save = [
        "export",
        KEY,
        "--format",
        "json",
        "--output",
        "report.json",
        "--review",
        token,
    ];
    assert_eq!(f.json(&save), review);
    let file = f.home.join("report.json");
    let exported = fs::read_to_string(&file).unwrap();
    assert_eq!(exported, f.run(&["export", KEY, "--format", "json"]));
    assert_eq!(fs::metadata(&file).unwrap().permissions().mode() & 0o077, 0);
    f.deny(&save);
    for fmt in ["md", "html", "json"] {
        let text = f.run(&["export", KEY, "--format", fmt]);
        assert!(text.contains("[REDACTED]") && text.contains(REPORT));
        assert!(!text.contains(SECRET) && !text.contains("private-"));
    }
    let selected = f.run(&[
        "export",
        KEY,
        "--source-version",
        version,
        "--hide-record",
        "3",
    ]);
    assert!(!selected.contains(REPORT));
    assert_eq!(
        f.json(&["copy", KEY, "--to", "claude", "--skip-sensitive"])["reason"],
        "sensitive"
    );
    assert_eq!(f.json(&["list"])["sessions"], json!([]));
    let safe = f.json(&[
        "copy",
        KEY,
        "--to",
        "claude",
        "--hide-sensitive",
        "--dry-run",
    ]);
    assert_eq!(safe["review"]["preservation"]["hidden_records"], 1);
    let safe_token = safe["review"]["token"].as_str().unwrap();
    f.deny(&["copy", KEY, "--to", "claude", "--review", safe_token]);
    let copied = f.json(&[
        "copy",
        KEY,
        "--to",
        "claude",
        "--review",
        safe_token,
        "--hide-sensitive",
    ]);
    let body = fs::read_to_string(copied["path"].as_str().unwrap()).unwrap();
    assert!(!body.contains(SECRET) && !body.contains("private-"));
    assert!(body.contains(REPORT) && body.contains("record withheld"));
}

#[test]
fn linked_native_threads_and_unsent_drafts_are_never_merged_into_group_history() {
    let mut f = Fixture::new();
    for (n, marker) in [(1, "private-external"), (2, "private-member-chat")] {
        let id = format!("12000000-0000-4000-8000-{n:012}");
        let relative = format!("sessions/2026/04/04/rollout-test-{id}.jsonl");
        let path = f.home.join(".codex").join(&relative);
        fs::create_dir_all(path.parent().unwrap()).unwrap();
        let meta =
            json!({"type":"session_meta","payload":{"id":id,"cwd":f.job["team"]["workspace"]}});
        let mut text = format!("{meta}\n");
        for payload in [
            json!({"type":"task_started","turn_id":"later"}),
            json!({"type":"user_message","message":marker}),
            json!({"type":"task_complete","turn_id":"later"}),
        ] {
            text.push_str(&format!(
                "{}\n",
                json!({"type":"event_msg","payload":payload})
            ));
        }
        fs::write(path, text).unwrap();
        if n == 1 {
            f.job["codex"] = json!({"id":id,"hash":"","events":0,"native":relative});
        } else {
            f.job["chat"]["codex_threads"] = json!({"2":id});
        }
    }
    f.job["codex_error"] = json!("private-error");
    f.save();
    let dir = f.home.join(".turnraft/teams/drafts");
    fs::create_dir_all(&dir).unwrap();
    fs::write(dir.join("test.json"), r#"{"text":"private-draft"}"#).unwrap();
    let shown = f.json(&["teams", "show", RUN]);
    assert_eq!(shown["desktop"]["messages"][0]["text"], "private-external");
    let preview = f.json(&["preview", KEY]);
    assert_eq!(
        preview["team_version"],
        shown["version"]
            .as_str()
            .unwrap()
            .split('.')
            .next()
            .unwrap()
    );
    let exported = f.run(&["export", KEY, "--unmasked"]);
    let receipt = f.json(&["copy", KEY, "--to", "claude"]);
    let native = fs::read_to_string(receipt["path"].as_str().unwrap()).unwrap();
    for data in [preview.to_string(), exported, native] {
        assert!(!data.contains("private-"));
        assert!(data.contains(REPORT));
    }
}

#[test]
fn fresh_reviews_are_required_for_changed_metadata_or_history() {
    let mut f = Fixture::new();
    for edit in ["/team/name", "/chat/events/2/text"] {
        let plan = f.json(&["copy", KEY, "--to", "codex", "--dry-run"]);
        let report = f.json(&["export", KEY, "--dry-run"]);
        let old = report["source_version"].as_str().unwrap();
        let token = report["token"].as_str().unwrap();
        *f.job.pointer_mut(edit).unwrap() = json!("changed");
        f.save();
        assert_ne!(f.json(&["preview", KEY])["version"], old);
        f.deny(&[
            "copy",
            KEY,
            "--to",
            "codex",
            "--review",
            plan["review"]["token"].as_str().unwrap(),
        ]);
        f.deny(&["export", KEY, "--source-version", old, "--hide-record", "1"]);
        f.deny(&["export", KEY, "--output", "stale.md", "--review", token]);
        assert!(!f.home.join("stale.md").exists());
        assert_eq!(f.json(&["list"])["sessions"], json!([]));
    }
}

#[test]
fn stopped_and_replaced_decisions_only_include_tasks_that_actually_ran() {
    let mut f = Fixture::new();
    let events = f.job["chat"]["events"].as_array_mut().unwrap();
    events.pop();
    events.extend([
        json!({"type":"delegate","call":3,"to":"codex:2","task":"private-declined"}),
        json!({"type":"stopped","reason":"cancelled"}),
        json!({"type":"reply","text":"Partial summary","skipped_call":3}),
        json!({"type":"user","text":"Start another check"}),
        json!({"type":"delegate","call":4,"to":"codex:2","task":"private-replaced"}),
        json!({"type":"stopped","reason":"user replaced pending instructions"}),
        json!({"type":"user","text":"Investigate the failure"}),
        json!({"type":"delegate","call":5,"to":"codex:2","task":"Diagnose incident"}),
        json!({"type":"stopped","reason":"failed"}),
        json!({"type":"delegate","call":6,"to":"opencode","task":"Diagnose incident","retry_of":5}),
        json!({"type":"report","call":6,"from":"opencode","text":"Recovered"}),
        json!({"type":"reply","text":"Recovered summary"}),
    ]);
    f.job["team"]["members"] = json!(["codex:2", "opencode"]);
    f.job["summary"] = json!("Recovered summary");
    f.save();
    let body = f.run(&["export", KEY, "--unmasked"]);
    assert!(!body.contains("private-"));
    assert_eq!(body.matches("Diagnose incident").count(), 2);
    for marker in [
        "Partial summary",
        "retry of #5",
        "Recovered summary",
        "Start another check",
    ] {
        assert!(body.contains(marker), "{marker}: {body}");
    }
    let first = f.json(&["copy", KEY, "--to", "claude", "--if-new"]);
    let path = first["path"].as_str().unwrap();
    let data = fs::read_to_string(path).unwrap();
    assert!(!data.contains("private-"));
    // A new turn is a new source version. It must not overwrite the first target.
    f.job["chat"]["events"].as_array_mut().unwrap().extend([
        json!({"type":"user","text":"Follow up"}),
        json!({"type":"reply","text":"More results"}),
    ]);
    f.job["summary"] = json!("More results");
    f.save();
    let second = f.json(&["copy", KEY, "--to", "claude", "--if-new"]);
    assert_eq!(second["created"], true);
    assert_ne!(second["id"], first["id"]);
    assert_eq!(fs::read_to_string(path).unwrap(), data);
}

#[test]
fn cancelled_assignment_needs_evidence_that_the_member_started() {
    let mut f = Fixture::new();
    f.job["state"] = json!("cancelled");
    f.job["summary"] = json!("");
    let events = f.job["chat"]["events"].as_array_mut().unwrap();
    events.truncate(4);
    events.push(json!({"type":"stopped","reason":"cancelled"}));
    for (current, ran) in [("codex", false), ("codex:2", true)] {
        f.job["current"] = json!(current);
        f.save();
        let preview = f.json(&["preview", KEY]);
        let records = preview["team_records"].as_array().unwrap();
        assert_eq!(records.len(), transcript(&preview).len());
        assert_eq!(records.len(), if ran { 5 } else { 4 });
        assert_eq!(records.last().unwrap(), &json!({"kind":"stopped"}));
        let body = f.run(&["export", KEY, "--unmasked"]);
        assert!(body.contains("Stopped · cancelled"));
        assert_eq!(body.contains("Run regression tests"), ran);
        assert_eq!(body.contains("Task #2"), ran);
        assert!(body.contains(REPORT));
    }
}

#[test]
fn reject_live_pending_unrelated_or_inconsistent_records_before_any_output() {
    let mut f = Fixture::new();
    let original = f.job.clone();
    let lock = fs::File::create(f.path.with_extension("active")).unwrap();
    lock.lock().unwrap();
    f.deny_source(KEY);
    drop(lock);
    fs::remove_file(f.path.with_extension("active")).unwrap();
    for state in ["review", "planning", "working", "summarizing"] {
        f.job["state"] = json!(state);
        f.save();
        f.deny_source(KEY);
    }
    f.job = original.clone();
    f.job.as_object_mut().unwrap().remove("chat");
    f.save();
    f.deny_source(KEY);
    for (field, wrong) in [
        ("/id", json!("12345678-0000-4000-8000-0000000000ab")),
        ("/chat/events/2/from", json!("codex:2")),
        ("/chat/events/2/call", json!(99)),
        ("/chat/events/3/to", json!("not-a-client")),
    ] {
        f.job = original.clone();
        *f.job.pointer_mut(field).unwrap() = wrong;
        f.save();
        f.deny_source(KEY);
    }
    assert!(!f.home.join(".turnraft/copies.sqlite").exists());
    assert_eq!(f.json(&["list"])["sessions"], json!([]));
}

#[test]
fn malformed_keys_or_redirected_sources_cannot_reach_another_record() {
    let f = Fixture::new();
    for key in [
        "team:../other",
        "team:",
        "team:00000000-0000-0000-0000-000000000000",
        &format!("team:{}", RUN.to_uppercase()),
    ] {
        f.deny_source(key);
    }
    let outside = f.home.join("outside");
    fs::rename(&f.path, &outside).unwrap();
    symlink(&outside, &f.path).unwrap();
    f.deny_source(KEY);
    assert_eq!(f.json(&["list"])["unreadable"], 0);
    fs::remove_file(&f.path).unwrap();
    fs::rename(&outside, &f.path).unwrap();
    let dir = f.path.parent().unwrap();
    let moved = f.home.join("moved");
    fs::rename(dir, &moved).unwrap();
    symlink(&moved, dir).unwrap();
    f.deny_source(KEY);
    assert!(!f.home.join(".turnraft/copies.sqlite").exists());
}

#[test]
fn an_unavailable_workspace_blocks_native_copies_but_allows_reading_and_export() {
    let f = Fixture::new();
    let workspace = f.job["team"]["workspace"].as_str().unwrap();
    fs::remove_dir(workspace).unwrap();
    let plan = f.json(&["preview", KEY]);
    assert_eq!(plan["targets"], json!([]));
    assert_eq!(plan["blocked"], "missing_project");
    assert!(f.run(&["export", KEY]).contains(REPORT));
    f.deny(&["copy", KEY, "--to", "claude"]);
    symlink(&f.home, workspace).unwrap();
    assert_eq!(f.json(&["preview", KEY])["targets"], json!([]));
    f.deny(&["copy", KEY, "--to", "codex"]);
}
