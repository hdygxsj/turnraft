//! Search only the local Turnraft transcript, including runs whose team is gone.
#![cfg(unix)]

use serde_json::{json, Value};
use std::{
    fs,
    os::unix::fs::{symlink, PermissionsExt},
    path::{Path, PathBuf},
    process::Command,
};

fn id(n: usize) -> String {
    format!("00000000-0000-4000-8000-{n:012}")
}

struct Fixture {
    _dir: tempfile::TempDir,
    home: PathBuf,
}

impl Fixture {
    fn new() -> Self {
        let dir = tempfile::tempdir().unwrap();
        let home = dir.path().canonicalize().unwrap();
        fs::create_dir(home.join("workspace")).unwrap();
        fs::create_dir(home.join("bin")).unwrap();
        for client in ["codex", "claude", "qodercli", "opencode"] {
            let path = home.join("bin").join(client);
            fs::write(
                &path,
                "#!/bin/sh\necho invoked >> \"$HOME/calls\"\nexit 1\n",
            )
            .unwrap();
            fs::set_permissions(path, fs::Permissions::from_mode(0o700)).unwrap();
        }
        Self { _dir: dir, home }
    }

    fn job(&self, n: usize, team: usize, lead: &str) -> Value {
        json!({
            "id":id(n),"team":{"id":id(team),"workspace":self.home.join("workspace"),
                "name":"书店","lead":lead,"members":["opencode","qoder-cli:3"],"writers":[]},
            "state":"done","current":lead,"task":"退款 Retry","created":100,
            "summary":"Retry done","assignments":[],"results":[],"error":"",
            "chat":{"auto":false,"events":[
                {"type":"user","text":"退款 Retry"},
                {"type":"reply","text":"Retry done"}
            ]}
        })
    }

    fn dir(&self) -> PathBuf {
        self.home.join(".turnraft/teams")
    }

    fn save(&self, job: &Value) {
        fs::create_dir_all(self.dir()).unwrap();
        let path = self
            .dir()
            .join(format!("{}.run", job["id"].as_str().unwrap()));
        fs::write(path, serde_json::to_vec(job).unwrap()).unwrap();
    }

    fn isolated(&self, path: impl AsRef<Path>) -> Command {
        let mut cmd = Command::new(path.as_ref());
        cmd.env_clear()
            .env("HOME", &self.home)
            .env("PATH", self.home.join("bin"))
            .current_dir(&self.home);
        cmd
    }

    fn query(&self, args: &[&str]) -> Value {
        let out = self
            .isolated(env!("CARGO_BIN_EXE_turnraft"))
            .args(["teams", "search"])
            .args(args)
            .output()
            .unwrap();
        assert!(out.status.success(), "{args:?} {out:?}");
        assert!(!self.home.join("calls").exists());
        assert!(!String::from_utf8_lossy(&out.stderr).contains("private-"));
        serde_json::from_slice(&out.stdout).unwrap()
    }
}

fn fields(result: &Value) -> Vec<&str> {
    result["hits"]
        .as_array()
        .unwrap()
        .iter()
        .map(|hit| hit["field"].as_str().unwrap())
        .collect()
}

#[test]
fn filters_respect_the_original_speaker_and_map_reports_and_help_to_the_assignment() {
    let f = Fixture::new();
    let mut first = f.job(1, 11, "codex:2");
    first["updated"] = json!(500);
    first["chat"] = json!({
        "auto":false,
        "events":[
            {"type":"user","text":"退款 Retry"},
            {"type":"delegate","call":1,"to":"claude:sub1","task":"retry tests"},
            {"type":"report","call":1,"from":"claude:sub1","text":"RETRY twice, then retry again"},
            {"type":"delegate","call":2,"to":"opencode","task":"simulate retry"},
            {"type":"report","call":2,"from":"opencode","text":"retry covered"},
            {"type":"reply","text":"Retry done"}
        ],
        "help_requests":{"1":{"role":"Retry analyst","task":"Check retry limits"}},
        "help_for":{"2":1},"invites":{"1":{"agent":"claude","role":"Retry analyst"}},
        "dismissed":["claude:sub1"]
    });
    let mut other = f.job(2, 12, "claude");
    other["chat"]["events"].as_array_mut().unwrap().splice(
        1..1,
        [
            json!({"type":"delegate","call":1,"to":"qoder-cli:3","task":"retry tests"}),
            json!({"type":"report","call":1,"from":"qoder-cli:3","text":"retry covered"}),
        ],
    );
    f.save(&first);
    f.save(&other);
    // Only the second team remains in the current roster. Both used the same name and directory.
    fs::write(
        f.dir().join(format!("{}.team", id(12))),
        other["team"].to_string(),
    )
    .unwrap();
    let all = f.query(&["  rEtRy  "]);
    assert_eq!(all["total"], 12);
    assert_eq!(all["unreadable"], 0);
    let team = f.query(&["retry", "--team", &id(11)]);
    assert_eq!(team["total"], 8);
    // The report contains two matches. Its excerpt starts at the original first one.
    assert_eq!(team["hits"][3]["matched"], "RETRY");
    assert_eq!(team["hits"][3]["start"], 0);
    assert_eq!(
        fields(&team),
        ["reply", "report", "task", "report", "task", "helpRole", "helpTask", "user"]
    );
    assert_eq!(
        team["hits"].as_array().unwrap(),
        &all["hits"].as_array().unwrap()[..8]
    );
    // Pagination is over matching fields, even halfway through a single
    // assignment. Filter first so unrelated members cannot shift this page.
    let slice = f.query(&[
        "retry",
        "--team",
        &id(11),
        "--client",
        "claude",
        "--limit",
        "2",
        "--offset",
        "1",
    ]);
    assert_eq!(slice["total"], 4);
    assert_eq!(fields(&slice), ["task", "helpRole"]);
    assert_eq!(
        slice["hits"].as_array().unwrap(),
        &team["hits"].as_array().unwrap()[4..6]
    );
    for (row, event) in team["hits"]
        .as_array()
        .unwrap()
        .iter()
        .zip([5, 3, 3, 1, 1, 1, 1, 0])
    {
        assert_eq!(row["event"], event);
        assert_eq!(row["id"], id(1));
        assert_eq!(row["team"], id(11));
        assert_eq!(row["name"], "书店");
        assert_eq!(row["lead"], "codex:2");
        assert_eq!(row["updated"], 500);
        if event == 1 || event == 3 {
            assert_eq!(
                row["member"],
                if event == 1 {
                    "claude:sub1"
                } else {
                    "opencode"
                }
            );
            assert_eq!(row["call"], if event == 1 { 1 } else { 2 });
        } else {
            assert!(row.get("member").is_none() && row.get("call").is_none());
        }
    }
    assert_eq!(fields(&f.query(&["retry", "--client", "codex"])), ["reply"]);
    assert_eq!(
        fields(&f.query(&["retry", "--client", "claude"])),
        ["report", "task", "helpRole", "helpTask", "reply"]
    );
    assert_eq!(
        fields(&f.query(&["retry", "--client", "qoder-cli", "--kind", "tasks"])),
        ["task"]
    );
    assert!(fields(&f.query(&["retry", "--client", "opencode", "--kind", "help"])).is_empty());
    assert_eq!(
        fields(&f.query(&["retry", "--kind", "messages"])),
        ["reply", "user", "reply", "user"]
    );
    assert_eq!(
        fields(&f.query(&["retry", "--kind", "reports"])),
        ["report"; 3]
    );
    assert_eq!(
        fields(&f.query(&["retry", "--kind", "help"])),
        ["helpRole", "helpTask"]
    );
}

#[test]
fn literal_matches_preserve_unicode_context_and_use_utf16_offsets() {
    let f = Fixture::new();
    let mut job = f.job(1, 11, "codex");
    let before = "🧪".repeat(48);
    let after = "退".repeat(48);
    let prefix = format!("长前缀\r\n{before}");
    let body = format!("{prefix}返券[A].*{after}private-tail");
    job["task"] = json!("中文🧪".repeat(40));
    job["chat"]["events"][0]["text"] = job["task"].clone();
    job["chat"]["events"][1]["text"] = json!(body);
    f.save(&job);
    let result = f.query(&["  返券[a].*  "]);
    assert_eq!(result["total"], 1);
    let row = &result["hits"][0];
    assert_eq!(row["title"], format!("{}中", "中文🧪".repeat(33)));
    assert_eq!(row["before"], before);
    assert_eq!(row["matched"], "返券[A].*");
    assert_eq!(row["after"], after);
    assert_eq!(row["has_more"], true);
    assert_eq!(row["start"], prefix.encode_utf16().count());
    assert!(!result.to_string().contains("private-tail"));
    assert_eq!(f.query(&["返券A"])["total"], 0);
    let query = "🧪".repeat(128);
    job["chat"]["events"][1]["text"] = json!(query);
    f.save(&job);
    assert_eq!(f.query(&[&query])["hits"][0]["matched"], query);
}

#[test]
fn stable_pagination_uses_last_activity_then_run_id_then_newest_event() {
    let f = Fixture::new();
    for n in (1..=22).rev() {
        let mut job = f.job(n, 11, "codex");
        if n == 22 {
            job["updated"] = json!(200);
        }
        f.save(&job);
    }
    let page = f.query(&["retry"]);
    assert_eq!(page["total"], 44);
    assert_eq!(page["hits"].as_array().unwrap().len(), 40);
    let all = f.query(&["retry", "--kind", "all", "--limit", "100"]);
    let hits = all["hits"].as_array().unwrap();
    assert_eq!(hits.len(), 44);
    let (pairs, remainder) = hits.as_chunks::<2>();
    assert!(remainder.is_empty());
    for (chunk, n) in pairs.iter().zip(std::iter::once(22).chain(1..22)) {
        assert_eq!(chunk[0]["id"], id(n));
        assert_eq!(chunk[1]["id"], id(n));
        assert_eq!(chunk[0]["updated"], if n == 22 { 200 } else { 100 });
        assert_eq!(chunk[0]["event"], 1);
        assert_eq!(chunk[1]["event"], 0);
    }
    assert_eq!(page["hits"].as_array().unwrap(), &hits[..40]);
    for offset in [0usize, 1, 39, 40, 43, 44, 500] {
        let part = f.query(&["retry", "--offset", &offset.to_string(), "--limit", "3"]);
        assert_eq!(part["total"], 44);
        assert_eq!(
            part["hits"].as_array().unwrap(),
            &hits[offset.min(44)..(offset + 3).min(44)]
        );
    }
}

#[test]
fn only_group_events_are_searchable_and_search_never_updates_the_store() {
    let f = Fixture::new();
    let snapshot = || {
        walkdir::WalkDir::new(&f.home)
            .into_iter()
            .map(|entry| {
                let entry = entry.unwrap();
                let data = entry
                    .file_type()
                    .is_file()
                    .then(|| fs::read(entry.path()).unwrap());
                (
                    entry.path().to_owned(),
                    (entry.metadata().unwrap().modified().unwrap(), data),
                )
            })
            .collect::<std::collections::BTreeMap<_, _>>()
    };
    let clean = snapshot();
    assert_eq!(
        f.query(&["private"]),
        json!({"hits":[],"total":0,"unreadable":0})
    );
    assert_eq!(snapshot(), clean);

    let mut job = f.job(1, 11, "codex");
    job["team"]["members"] = json!(["codex:2"]);
    job["chat"] = json!({
        "auto":false,"original_tasks":{"1":"private-rejected-proposal"},
        "assignment_scopes":{"1":{"role":"private-role","write":false}},
        "codex_threads":{"1":id(32)},
        "events":[
            {"type":"user","text":"退款 Retry"},
            {"type":"delegate","call":1,"to":"codex:2","task":"Approved instruction"},
            {"type":"report","call":1,"from":"codex:2","text":"Checked"},
            {"type":"reply","text":"Retry done"}
        ]
    });
    for (n, text) in [(31, "private-external"), (32, "private-member-follow-up")] {
        let rel = format!("sessions/2026/04/01/rollout-test-{}.jsonl", id(n));
        let path = f.home.join(".codex").join(&rel);
        fs::create_dir_all(path.parent().unwrap()).unwrap();
        let meta =
            json!({"type":"session_meta","payload":{"id":id(n),"cwd":job["team"]["workspace"]}});
        let mut body = format!("{meta}\n");
        for payload in [
            json!({"type":"task_started","turn_id":"later"}),
            json!({"type":"user_message","message":text}),
            json!({"type":"task_complete","turn_id":"later"}),
        ] {
            body.push_str(&format!(
                "{}\n",
                json!({"type":"event_msg","payload":payload})
            ));
        }
        fs::write(path, body).unwrap();
        if n == 31 {
            job["codex"] = json!({"id":id(n),"hash":"","events":0,"native":rel});
        }
    }
    f.save(&job);
    // Confirm the lead's external message really is available to the chat viewer.
    let view = f
        .isolated(env!("CARGO_BIN_EXE_turnraft"))
        .args(["teams", "show", &id(1)])
        .output()
        .unwrap();
    assert!(view.status.success(), "{view:?}");
    let shown: Value = serde_json::from_slice(&view.stdout).unwrap();
    assert_eq!(shown["desktop"]["messages"][0]["text"], "private-external");
    let mut plan = f.job(2, 11, "codex");
    plan.as_object_mut().unwrap().remove("chat");
    plan["task"] = json!("private-plan");
    f.save(&plan);
    // An in-progress task is visible. Orphaned help metadata without a matching
    // report is not. Reading a live record must not create its active lock.
    let mut live = f.job(6, 12, "claude");
    live["state"] = json!("working");
    live["current"] = json!("opencode");
    live["task"] = json!("Please check");
    live["summary"] = json!("private-summary");
    live["chat"] = json!({"auto":false,"events":[
        {"type":"user","text":"Please check"},
        {"type":"delegate","call":1,"to":"opencode","task":"Unfinished task"}
    ],"help_requests":{"1":{"role":"private-role","task":"private-help"}}});
    f.save(&live);
    fs::write(f.home.join("workspace/file.txt"), "private-file").unwrap();
    fs::write(f.dir().join("private-note.txt"), "private-note").unwrap();
    let drafts = f.dir().join("drafts");
    fs::create_dir(&drafts).unwrap();
    fs::write(drafts.join("draft.json"), r#"{"text":"private-draft"}"#).unwrap();

    // Invalid JSON, a mismatched run ID and a symlink must all stay out of results.
    fs::write(f.dir().join(format!("{}.run", id(3))), "{private-damage").unwrap();
    let bytes = serde_json::to_vec(&f.job(45, 12, "codex")).unwrap();
    fs::write(f.dir().join(format!("{}.run", id(4))), bytes).unwrap();
    let outside = f.home.join("outside");
    fs::write(&outside, f.job(5, 12, "codex").to_string()).unwrap();
    symlink(outside, f.dir().join(format!("{}.run", id(5)))).unwrap();

    let before = snapshot();
    let none = f.query(&["private-"]);
    assert_eq!(none, json!({"hits":[],"total":0,"unreadable":3}));
    let visible = f.query(&["approved"]);
    assert_eq!(visible["unreadable"], 3);
    assert_eq!(fields(&visible), ["task"]);
    assert_eq!(visible["hits"][0]["matched"], "Approved");
    assert!(!visible.to_string().contains("private-"));
    assert_eq!(fields(&f.query(&["unfinished"])), ["task"]);
    assert_eq!(f.query(&["retry"])["total"], 2);
    assert_eq!(snapshot(), before);
}

#[test]
fn desktop_and_cli_validate_the_same_query_and_filters() {
    if std::env::var_os("TURNRAFT_SEARCH_CHILD").is_some() {
        use turnraft::desk::run;
        let req = json!({"op":"teams","action":"search","query":"  retry ","team":id(11),
            "kind":"messages","client":"codex","limit":1,"offset":0});
        let expected: Value =
            serde_json::from_str(&fs::read_to_string("cli-result").unwrap()).unwrap();
        assert_eq!(run(req.clone()).unwrap(), expected);
        for (key, value) in [
            ("query", json!(" \t ")),
            ("query", json!("🧪".repeat(129))),
            ("client", json!("codex:2")),
            ("kind", json!("private")),
            ("team", json!("../bad")),
            ("limit", json!(0)),
            ("limit", json!(101)),
            ("offset", json!(-1)),
            ("offset", json!(0.5)),
            ("include_private", json!(true)),
        ] {
            let mut invalid = req.clone();
            invalid[key] = value;
            assert!(run(invalid.clone()).is_err(), "{invalid}");
        }
        return;
    }
    let f = Fixture::new();
    f.save(&f.job(1, 11, "codex:2"));
    for args in [
        &[" "][..],
        &[&"🧪".repeat(129)],
        &["retry", "--team", "../bad"],
        &["retry", "--kind", "private"],
        &["retry", "--client", "codex:2"],
        &["retry", "--limit", "0"],
        &["retry", "--limit", "101"],
        &["retry", "--offset", "-1"],
    ] {
        let out = f
            .isolated(env!("CARGO_BIN_EXE_turnraft"))
            .args(["teams", "search"])
            .args(args)
            .output()
            .unwrap();
        assert!(
            !out.status.success() && out.stdout.is_empty(),
            "{args:?} {out:?}"
        );
    }
    let expected = f.query(&[
        "retry",
        "--team",
        &id(11),
        "--kind",
        "messages",
        "--client",
        "codex",
        "--limit",
        "1",
    ]);
    assert_eq!(fields(&expected), ["reply"]);
    fs::write(f.home.join("cli-result"), expected.to_string()).unwrap();
    // Dispatch IPC with this test's temporary HOME without touching sibling tests.
    let out = f
        .isolated(std::env::current_exe().unwrap())
        .env("TURNRAFT_SEARCH_CHILD", "1")
        .args([
            "--exact",
            "desktop_and_cli_validate_the_same_query_and_filters",
        ])
        .output()
        .unwrap();
    assert!(
        out.status.success() && String::from_utf8_lossy(&out.stdout).contains("1 passed"),
        "{out:?}"
    );
    assert!(!f.home.join("calls").exists());
}
