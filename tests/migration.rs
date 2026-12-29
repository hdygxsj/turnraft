use serde_json::{json, Value};
use std::{fs, path::PathBuf, process::Command};
use tempfile::{tempdir, TempDir};
use turnraft::{Library, Role};
use uuid::Uuid;

struct Store {
    root: TempDir,
    claude: PathBuf,
    codex: PathBuf,
    lib: Library,
}

impl Store {
    fn new() -> Self {
        let root = tempdir().unwrap();
        let claude = root.path().join("claude");
        let codex = root.path().join("codex");
        for path in [&claude, &codex] {
            fs::create_dir(path).unwrap();
        }
        let lib = Library::new(claude.clone(), codex.clone());
        Self {
            root,
            claude,
            codex,
            lib,
        }
    }

    fn add(&self, app: &str, rows: Vec<Value>) -> (String, PathBuf) {
        let id = Uuid::new_v4();
        let path = match app {
            "claude" => self.claude.join(format!("projects/project/{id}.jsonl")),
            "codex" => self.codex.join(format!(
                "sessions/2026/12/18/rollout-2026-12-18T10-00-00-{id}.jsonl"
            )),
            _ => unreachable!(),
        };
        fs::create_dir_all(path.parent().unwrap()).unwrap();
        let body = rows
            .iter()
            .map(Value::to_string)
            .collect::<Vec<_>>()
            .join("\n");
        fs::write(&path, body).unwrap();
        (format!("{app}:{id}"), path)
    }

    fn meta(&self) -> Value {
        json!({"type":"session_meta","payload":{"cwd":self.root.path(),"source":"cli"}})
    }
    fn sample(&self) -> (String, PathBuf) {
        self.add("codex",vec![
            self.meta(),
            item("user","<environment_context>private</environment_context>"),
            item("developer","internal"),
            item("user","请求\n<demo>"),
            event("user_message","请求\n<demo>"),
            json!({"type":"response_item","payload":{"type":"function_call","arguments":"internal"}}),
            json!({"type":"response_item","payload":{"type":"reasoning","text":"internal"}}),
            item("assistant","第一段"),
            event("agent_message","第一段"),
            item("user","继续"),
            item("assistant","  second  "),
        ])
    }
}

fn item(role: &str, text: &str) -> Value {
    json!({"type":"response_item","payload":{"role":role,"type":"message","content":[{"type":if role=="assistant" {"output_text"} else {"input_text"},"text":text}]}})
}
fn event(kind: &str, text: &str) -> Value {
    json!({"type":"event_msg","payload":{"type":kind,"message":text}})
}

#[test]
fn roundtrip_preserves_visible_history_and_never_overwrites() {
    let s = Store::new();
    let (key, src) = s.sample();
    let original = fs::read(&src).unwrap();
    assert_eq!(s.lib.list().sessions[0].title, "请求 <demo>");
    let p = s.lib.preview(&key).unwrap();
    assert_eq!(p.targets, ["claude"]);
    assert_eq!(
        (
            p.chat.skipped.tools,
            p.chat.skipped.reasoning,
            p.chat.skipped.other
        ),
        (1, 1, 2)
    );
    let first = s.lib.migrate(&key, "claude", &p.version).unwrap();
    let before = fs::read_to_string(&first.path).unwrap();
    assert!(!before.contains("internal") && !before.contains("private"));
    let again = s.lib.migrate(&key, "claude", &p.version).unwrap();
    assert_ne!(first.id, again.id);
    assert_eq!(fs::read_to_string(&first.path).unwrap(), before);
    let c = s.lib.preview(&format!("claude:{}", first.id)).unwrap();
    let copy = s.lib.migrate(&c.key, "codex", &c.version).unwrap();
    let restored = s.lib.preview(&format!("codex:{}", copy.id)).unwrap();
    assert_eq!(restored.chat.project, s.root.path());
    use Role::*;
    assert_eq!(
        restored
            .chat
            .messages
            .iter()
            .map(|m| (m.role, m.text.as_str()))
            .collect::<Vec<_>>(),
        [
            (User, "请求\n<demo>"),
            (Assistant, "第一段"),
            (User, "继续"),
            (Assistant, "  second  ")
        ]
    );
    assert_eq!(fs::read(src).unwrap(), original);
}

#[test]
fn claude_branch_discards_old_answers_and_nontext_blocks() {
    let s = Store::new();
    let (key,_)=s.add("claude",vec![
        json!({"uuid":"u","cwd":s.root.path(),"type":"user","message":{"content":"hello"}}),
        json!({"uuid":"a","parentUuid":"u","type":"assistant","message":{"content":"old answer"}}),
        json!({"uuid":"b","parentUuid":"u","type":"assistant","message":{"content":[{"type":"text","text":"new answer"},{"type":"thinking"},{"type":"tool_use"}]}}),
        json!({"uuid":"c","parentUuid":"b","type":"user","message":{"content":[{"type":"tool_result","content":"hidden"}]}}),
    ]);
    let p = s.lib.preview(&key).unwrap();
    assert_eq!(p.chat.messages.len(), 2);
    assert_eq!(p.chat.messages[1].text, "new answer");
    assert_eq!(
        (
            p.chat.skipped.tools,
            p.chat.skipped.reasoning,
            p.chat.skipped.other
        ),
        (2, 1, 1)
    );
}
#[test]
fn stale_or_invalid_requests_never_publish() {
    let s = Store::new();
    let (key, path) = s.sample();
    let p = s.lib.preview(&key).unwrap();
    for to in ["codex", "../outside", "unknown"] {
        assert!(s.lib.migrate(&key, to, &p.version).is_err());
    }
    fs::write(&path, format!("{}\n{}", s.meta(), item("user", "new"))).unwrap();
    assert!(s
        .lib
        .migrate(&key, "claude", &p.version)
        .err()
        .unwrap()
        .to_string()
        .contains("changed"));
    fs::write(path, "{}\n{").unwrap();
    assert!(s.lib.preview(&key).is_err());
    assert!(!s.claude.join("projects").exists());
}

#[test]
fn non_migratable_sources_never_offer_destinations() {
    let s = Store::new();
    for (rows, code) in [
        (vec![s.meta(), item("assistant", "no user")], "no_text"),
        (vec![item("user", "no project")], "missing_project"),
    ] {
        let (key, _) = s.add("codex", rows);
        let p = s.lib.preview(&key).unwrap();
        assert_eq!(p.blocked, Some(code));
        assert!(p.targets.is_empty());
    }
    let (key, _) = s.sample();
    fs::remove_dir(&s.claude).unwrap();
    assert_eq!(s.lib.preview(&key).unwrap().blocked, Some("missing_target"));
    assert!(!s.claude.exists());
}

#[test]
fn event_only_fallback_and_rollback_guard() {
    let s = Store::new();
    let (key, _) = s.add(
        "codex",
        vec![
            s.meta(),
            event("user_message", "Hello"),
            event("agent_message", "World"),
        ],
    );
    assert_eq!(s.lib.preview(&key).unwrap().chat.messages.len(), 2);
    let (key, _) = s.add(
        "codex",
        vec![
            s.meta(),
            item("user", "discarded"),
            event("thread_rolled_back", ""),
        ],
    );
    assert!(s.lib.preview(&key).is_err());
}

#[test]
fn cli_dry_run_is_read_only() {
    let s = Store::new();
    let (key, _) = s.sample();
    for command in ["copy", "migrate"] {
        let out = Command::new(env!("CARGO_BIN_EXE_turnraft"))
            .env_clear()
            .args([command, &key, "--to", "claude", "--dry-run", "--json"])
            .env("CODEX_HOME", &s.codex)
            .env("CLAUDE_CONFIG_DIR", &s.claude)
            .env("HOME", s.root.path())
            .env("XDG_DATA_HOME", s.root.path())
            .output()
            .unwrap();
        assert!(out.status.success());
        let p: Value = serde_json::from_slice(&out.stdout).unwrap();
        assert_eq!(p["count"], 4);
        assert!(p.get("chat").is_none());
        assert!(!s.root.path().join(".turnraft").exists());
    }
    assert!(!s.claude.join("projects").exists());
}

#[cfg(unix)]
#[test]
fn symlink_inserted_after_preview_blocks_copy() {
    let s = Store::new();
    let (key, _) = s.sample();
    let p = s.lib.preview(&key).unwrap();
    std::os::unix::fs::symlink(&s.codex, s.claude.join("projects")).unwrap();
    assert!(s.lib.migrate(&key, "claude", &p.version).is_err());
    assert_eq!(s.lib.list().sessions.len(), 1);
}

#[test]
fn client_context_does_not_hide_adjacent_user_blocks() {
    let s = Store::new();
    let (key, _) = s.add("codex", vec![s.meta(), json!({
        "type":"response_item","payload":{"type":"message","role":"user","content":[
            {"type":"input_text","text":"<environment_context>internal</environment_context>"},
            {"type":"input_text","text":"保留这句"},
            {"type":"input_image","image_url":"data:image/..."}
        ]}
    })]);
    let p = s.lib.preview(&key).unwrap();
    assert_eq!(p.chat.messages[0].text, "保留这句");
    assert_eq!(p.chat.skipped.other, 2);
    assert_eq!(s.lib.list().sessions[0].title, "保留这句");
    assert_eq!(s.lib.migrate(&key, "claude", &p.version).unwrap().count, 1);
}

#[test]
fn batch_rechecks_scope_and_stale_sources_and_keeps_successful_copies() {
    let s = Store::new();
    let project = s.root.path();
    let (ok, original) = s.sample();
    let (stale, changed) = s.sample();
    let (other, _) = s.add(
        "codex",
        vec![
            json!({"type":"session_meta","payload":{"cwd":s.codex,"source":"cli"}}),
            item("user", "another project"),
        ],
    );
    let before = fs::read(&original).unwrap();
    let keys = vec![ok.clone(), stale, other.clone()];
    let plan = s.lib.preview_project(project, &keys).unwrap();
    assert_eq!(plan[0].count, 4);
    assert!(plan[2].issue.is_some() && plan[2].targets.is_empty());
    assert!(s.lib.preview_project(project, &[ok.clone(), ok]).is_err());
    let mut selection = plan
        .iter()
        .map(|p| turnraft::Selection {
            key: p.key.clone(),
            version: p.version.clone(),
        })
        .collect::<Vec<_>>();
    selection[2].version = s.lib.preview(&other).unwrap().version;
    fs::write(
        changed,
        format!("{}\n{}", s.meta(), item("user", "modified")),
    )
    .unwrap();
    let results = s
        .lib
        .migrate_project(project, "claude", &selection)
        .unwrap();
    assert_eq!(results[0].receipt.as_ref().unwrap().count, 4);
    assert!(results[1].error.as_ref().unwrap().contains("changed"));
    assert!(results[2]
        .error
        .as_ref()
        .unwrap()
        .contains("another project"));
    assert_eq!(fs::read(&original).unwrap(), before);
    assert_eq!(
        s.lib
            .list()
            .sessions
            .iter()
            .filter(|r| r.app == "claude")
            .count(),
        1
    );
}

#[test]
fn preview_reports_every_source_and_discards_partial_and_late_cancellations() {
    let s = Store::new();
    let project = s.root.path();
    let (first, original) = s.sample();
    let (second, _) = s.sample();
    let keys = vec![first, "codex:missing".to_string(), second];
    let before = fs::read(&original).unwrap();
    for boundary in 0..=keys.len() {
        let mut events = vec![];
        let result = s
            .lib
            .preview_project_controlled(project, &keys, None, |done, total| {
                events.push((done, total));
                done != boundary
            })
            .unwrap();
        assert!(result.is_none());
        assert_eq!(
            events,
            (0..=boundary)
                .map(|done| (done, keys.len()))
                .collect::<Vec<_>>()
        );
    }
    let mut events = vec![];
    let complete = s
        .lib
        .preview_project_controlled(project, &keys, None, |done, total| {
            events.push((done, total));
            true
        })
        .unwrap()
        .unwrap();
    assert_eq!(events, [(0, 3), (1, 3), (2, 3), (3, 3)]);
    assert!(complete[1].issue.is_some());
    assert_eq!(
        serde_json::to_value(complete).unwrap(),
        serde_json::to_value(s.lib.preview_project(project, &keys).unwrap()).unwrap()
    );
    assert!(s
        .lib
        .preview_project_controlled(project, &[], None, |_, _| panic!("invalid scope"))
        .is_err());
    assert_eq!(before, fs::read(&original).unwrap());
    assert_eq!(fs::read_dir(&s.claude).unwrap().count(), 0);
}

#[test]
fn stopping_a_batch_keeps_finished_receipts_and_skips_unstarted_sources() {
    use turnraft::{ProjectCopy, Selection};
    let s = Store::new();
    let project = s.root.path();
    let rows = (0..5).map(|_| s.sample()).collect::<Vec<_>>();
    let keys = rows.iter().map(|(key, _)| key.clone()).collect::<Vec<_>>();
    let selection = s
        .lib
        .preview_project(project, &keys)
        .unwrap()
        .into_iter()
        .map(|p| Selection {
            key: p.key,
            version: p.version,
        })
        .collect::<Vec<_>>();
    let options = ProjectCopy {
        project,
        to: "claude",
        items: &selection,
        repeats: &Default::default(),
        excluded: &Default::default(),
        hidden: &Default::default(),
    };
    let untouched = fs::read(&rows[3].1).unwrap();
    let old = s
        .lib
        .migrate_project(project, "claude", &selection[..1])
        .unwrap();
    fs::write(
        &rows[1].1,
        format!("{}\n{}", s.meta(), item("user", "modified")),
    )
    .unwrap();
    // Even a missing source is unattempted if it follows the stop boundary.
    let removed = fs::read(&rows[4].1).unwrap();
    fs::remove_file(&rows[4].1).unwrap();
    let mut steps = vec![];
    let outcomes = s
        .lib
        .copy_project_controlled(options, |p| {
            assert_eq!(p.total, 5);
            steps.push((p.created, p.previous, p.failed));
            p.processed() < 3
        })
        .unwrap();
    assert_eq!(steps, [(0, 0, 0), (0, 1, 0), (0, 1, 1), (1, 1, 1)]);
    assert_eq!(
        outcomes[0].previous.as_ref(),
        Some(&old[0].receipt.as_ref().unwrap().id)
    );
    assert!(outcomes[1].error.is_some());
    let created = outcomes[2].receipt.as_ref().unwrap();
    assert!(created.path.exists());
    assert_eq!(outcomes.len(), 5);
    for (i, row) in outcomes.iter().enumerate() {
        assert_eq!(row.key, keys[i]);
        assert_eq!(row.not_started, i >= 3);
        if row.not_started {
            assert!(row.receipt.is_none() && row.previous.is_none() && row.error.is_none());
        }
    }
    assert_eq!(fs::read(&rows[3].1).unwrap(), untouched);
    fs::write(&rows[4].1, removed).unwrap();
    let reviewed = s.lib.preview_project(project, &keys).unwrap();
    assert_eq!(reviewed[2].copies["claude"], created.id);
    assert!(reviewed[3..].iter().all(|p| p.copies.is_empty()));
    let retry = s
        .lib
        .migrate_project(project, "claude", &selection[3..])
        .unwrap();
    assert!(retry.iter().all(|r| r.receipt.is_some() && !r.not_started));
    assert_eq!(
        s.lib
            .list()
            .sessions
            .iter()
            .filter(|r| r.app == "claude")
            .count(),
        4
    );
}

#[test]
fn batch_stop_before_first_write_and_late_stop_do_not_misreport_success() {
    use turnraft::{ProjectCopy, Selection};
    let s = Store::new();
    let (key, _) = s.sample();
    let version = s.lib.preview(&key).unwrap().version;
    let items = [Selection { key, version }];
    let repeats = Default::default();
    let excluded = Default::default();
    let hidden = Default::default();
    let options = || ProjectCopy {
        project: s.root.path(),
        to: "claude",
        items: &items,
        repeats: &repeats,
        excluded: &excluded,
        hidden: &hidden,
    };
    let stopped = s.lib.copy_project_controlled(options(), |_| false).unwrap();
    assert!(stopped[0].not_started);
    assert_eq!(s.lib.list().sessions.len(), 1);
    let completed = s
        .lib
        .copy_project_controlled(options(), |p| p.processed() < p.total)
        .unwrap();
    assert!(completed[0].receipt.is_some() && !completed[0].not_started);
    assert!(serde_json::to_value(&completed[0])
        .unwrap()
        .get("not_started")
        .is_none());
}

#[test]
fn project_cli_preview_and_write_create_separate_conversations() {
    let s = Store::new();
    s.sample();
    s.sample();
    let run = |dry_run: bool| {
        let mut c = Command::new(env!("CARGO_BIN_EXE_turnraft"));
        c.env_clear()
            .env("HOME", s.root.path())
            .env("CODEX_HOME", &s.codex)
            .env("CLAUDE_CONFIG_DIR", &s.claude)
            .arg(if dry_run {
                "migrate-project"
            } else {
                "copy-project"
            })
            .arg(s.root.path())
            .args(["--to", "claude", "--json"]);
        if dry_run {
            c.arg("--dry-run");
        }
        let o = c.output().unwrap();
        assert!(o.status.success(), "{}", String::from_utf8_lossy(&o.stderr));
        serde_json::from_slice::<Value>(&o.stdout).unwrap()
    };
    assert_eq!(run(true)["ready"], 2);
    assert_eq!(s.lib.list().sessions.len(), 2);
    let results = run(false);
    let rows = results["results"].as_array().unwrap();
    assert_eq!(rows.len(), 2);
    assert_ne!(rows[0]["receipt"]["id"], rows[1]["receipt"]["id"]);
    assert_eq!(s.lib.list().sessions.len(), 4);
    let after = run(true);
    assert_eq!(after["skipped"].as_array().unwrap().len(), 2);
    assert_eq!(after["ready"], 0);
    assert_eq!(after["previous"].as_object().unwrap().len(), 2);
    assert_eq!(run(false)["results"], json!([]));
    assert_eq!(s.lib.list().sessions.len(), 4);
}

#[test]
fn parallel_tools_summaries_and_images_survive_a_cross_agent_round_trip() {
    let s = Store::new();
    let response = |p: Value| json!({"type":"response_item","payload":p});
    let png="iVBORw0KGgoAAAANSUhEUgAAAAEAAAABCAQAAAC1HAwCAAAAC0lEQVR42mNk+A8AAQUBAScY42YAAAAASUVORK5CYII=";
    let (key,source)=s.add("codex",vec![
        s.meta(), item("user","run"),
        response(json!({"type":"message","role":"user","content":[{"type":"input_image","image_url":format!("data:image/png;base64,{png}")}]})),
        response(json!({"type":"reasoning","summary":[{"type":"summary_text","text":"Inspecting tests"}],"encrypted_content":"SECRET-CIPHERTEXT","content":[{"type":"reasoning_text","text":"RAW-PRIVATE"}]})),
        response(json!({"type":"function_call","call_id":"a","name":"Read","arguments":"{\"path\":\"src/lib.rs\"}"})),
        response(json!({"type":"custom_tool_call","call_id":"b","name":"apply_patch","input":"some patch"})),
        response(json!({"type":"custom_tool_call_output","call_id":"b","output":"patched"})),
        response(json!({"type":"function_call_output","call_id":"a","output":[{"type":"input_text","text":"first"},{"type":"input_text","text":"second"}]})),
        item("assistant","done"),
    ]);
    let old = fs::read(&source).unwrap();
    let plan = s.lib.preview(&key).unwrap();
    let report = &plan.preservation["claude"];
    assert_eq!(
        (
            report.native_pairs,
            report.tool_text,
            report.summaries,
            report.images
        ),
        (2, 0, 1, 1)
    );
    assert_eq!(plan.chat.text_count(), 2);
    assert_eq!(plan.chat.skipped.tools, 0);
    let preview_json = serde_json::to_string(&plan).unwrap();
    for private in [png, "SECRET-CIPHERTEXT", "RAW-PRIVATE"] {
        assert!(!preview_json.contains(private));
    }
    let c = s.lib.migrate(&key, "claude", &plan.version).unwrap();
    let files = fs::read_to_string(&c.path).unwrap();
    let records: Vec<Value> = files
        .lines()
        .map(|s| serde_json::from_str(s).unwrap())
        .collect();
    assert!(
        files.contains(png)
            && files.contains("Inspecting tests")
            && !files.contains("SECRET-CIPHERTEXT")
            && !files.contains("RAW-PRIVATE")
    );
    let tools = &records[3]["message"]["content"];
    assert_eq!(tools[0]["name"], "Read");
    assert_eq!(tools[1]["input"]["input"], "some patch");
    assert_eq!(records[4]["message"]["content"][0]["tool_use_id"], "b");
    assert_eq!(
        records[4]["message"]["content"][1]["content"],
        "first\nsecond"
    );
    let back = s.lib.preview(&format!("claude:{}", c.id)).unwrap();
    let c = s.lib.migrate(&back.key, "codex", &back.version).unwrap();
    let output = fs::read_to_string(c.path).unwrap();
    assert_eq!(output.matches("\"type\":\"function_call\"").count(), 2);
    assert_eq!(
        output.matches("\"type\":\"function_call_output\"").count(),
        2
    );
    assert!(output.contains(png));
    assert_eq!(fs::read(source).unwrap(), old);
}

#[test]
fn dangling_duplicate_and_cross_turn_tools_are_history_never_live_calls() {
    let s = Store::new();
    let call = |id: &str| json!({"type":"response_item","payload":{"type":"function_call","call_id":id,"name":"Read","arguments":"{}"}});
    let result = |id: &str| json!({"type":"response_item","payload":{"type":"function_call_output","call_id":id,"output":"kept output"}});
    let (key,_)=s.add("codex",vec![
        s.meta(),item("user","first"),call("one"),item("user","second"),result("one"),
        call("two"),call("two"),result("two"),call("pending"),
        json!({"type":"response_item","payload":{"type":"function_call_output","output":"no link"}}),
        item("assistant","last"),
    ]);
    let p = s.lib.preview(&key).unwrap();
    assert_eq!(p.preservation["claude"].tool_text, 7);
    assert_eq!(
        serde_json::to_value(&p.preservation["claude"].tool_text_reasons).unwrap(),
        json!({
            "different_turns": {"count": 2, "first_index": 1},
            "duplicate_id": {"count": 3, "first_index": 4},
            "missing_result": {"count": 1, "first_index": 7},
            "missing_id": {"count": 1, "first_index": 8}
        })
    );
    assert_eq!(p.preservation["claude"].native_pairs, 0);
    let plan = s
        .lib
        .preview_project(s.root.path(), std::slice::from_ref(&key))
        .unwrap();
    assert_eq!(plan[0].preservation, p.preservation);
    let receipt = s.lib.migrate(&key, "claude", &p.version).unwrap();
    let text = fs::read_to_string(receipt.path).unwrap();
    assert_eq!(text.matches("Turnraft history").count(), 7);
    assert!(text.contains("kept output") && text.contains("no link"));
    assert!(!text.contains("tool_use") && !text.contains("tool_result"));
}

#[test]
fn selected_claude_branch_preserves_mixed_blocks_and_errors() {
    let s = Store::new();
    let (key,_)=s.add("claude",vec![
        json!({"uuid":"a","cwd":s.root.path(),"type":"user","message":{"content":"test"}}),
        json!({"uuid":"b","parentUuid":"a","type":"assistant","message":{"content":[{"type":"tool_use","id":"dead","name":"Other","input":{"key":"discarded"}}]}}),
        json!({"uuid":"c","parentUuid":"a","type":"assistant","message":{"content":[{"type":"text","text":"before"},{"type":"thinking","thinking":"PRIVATE"},{"type":"tool_use","id":"x","name":"Read","input":{"file_path":"foo"}}]}}),
        json!({"uuid":"d","parentUuid":"c","type":"user","message":{"content":[{"type":"tool_result","tool_use_id":"x","is_error":true,"content":"missing file"},{"type":"text","text":"retry"}]}}),
    ]);
    let p = s.lib.preview(&key).unwrap();
    assert_eq!(p.preservation["codex"].native_pairs, 1);
    assert_eq!(p.chat.skipped.reasoning, 1);
    let receipt = s.lib.migrate(&key, "codex", &p.version).unwrap();
    let text = fs::read_to_string(receipt.path).unwrap();
    assert!(
        text.contains("[Tool error]") && !text.contains("discarded") && !text.contains("PRIVATE")
    );
    let indexes =
        ["before", "function_call", "missing file", "retry"].map(|s| text.find(s).unwrap());
    assert!(indexes.windows(2).all(|w| w[0] < w[1]));
}

#[test]
fn event_only_text_keeps_record_order_and_an_unlinked_output_cannot_break_a_pair() {
    let s = Store::new();
    let (key,_)=s.add("codex",vec![
        s.meta(),event("user_message","question"),
        json!({"type":"response_item","payload":{"type":"function_call","namespace":"fs","name":"read","arguments":"{}","call_id":"call_1"}}),
        json!({"type":"response_item","payload":{"type":"function_call_output","call_id":"call_1","output":"answer"}}),
        json!({"type":"response_item","payload":{"type":"function_call_output","output":"orphan"}}),
        event("agent_message","final"),
    ]);
    let p = s.lib.preview(&key).unwrap();
    assert_eq!(p.preservation["claude"].native_pairs, 1);
    assert_eq!(p.preservation["claude"].tool_text, 1);
    let r = s.lib.migrate(&key, "claude", &p.version).unwrap();
    let text = fs::read_to_string(r.path).unwrap();
    let positions =
        ["question", "fs__read", "answer", "orphan", "final"].map(|s| text.find(s).unwrap());
    assert!(positions.windows(2).all(|w| w[0] < w[1]));
}

#[test]
fn codex_search_tracks_preview_indices_when_history_arrives_late() {
    use turnraft::desk::SearchPage;
    for has_history in [false, true] {
        let s = Store::new();
        let mut rows = vec![
            s.meta(),
            json!({"type":"response_item","payload":{"type":"function_call_output","output":"hit before"}}),
            event("user_message", "hit display"),
            json!({"type":"response_item","payload":{"type":"function_call","name":"read","arguments":"{}","call_id":"x"}}),
            json!({"type":"response_item","payload":{"type":"function_call_output","call_id":"x","output":"hit result"}}),
            event("agent_message", "hit shown"),
        ];
        if has_history {
            rows.extend([
                item("user", "hit history"),
                item("assistant", "hit final"),
                event("agent_message", "hit duplicate"),
            ]);
        }
        let (key, _) = s.add("codex", rows);
        let preview = s.lib.preview(&key).unwrap();
        let mut snapshot = None;
        for page in 1..=2 {
            let hits = s
                .lib
                .search_page(
                    "hit",
                    None,
                    None,
                    SearchPage {
                        page,
                        page_size: 2,
                        snapshot,
                        kind: None,
                    },
                )
                .unwrap();
            assert_eq!(hits["counts"], json!({"user":1,"assistant":1,"result":2}));
            assert_eq!(hits["total"], 4);
            assert_eq!(hits["items"].as_array().unwrap().len(), 2);
            snapshot = Some(hits["snapshot"].as_str().unwrap().to_owned());
            for (n, hit) in hits["items"].as_array().unwrap().iter().enumerate() {
                let positions = if has_history {
                    [0, 2, 3, 4]
                } else {
                    [0, 1, 3, 4]
                };
                let index = positions[(page - 1) * 2 + n];
                assert_eq!(hit["index"], index);
                assert_eq!(hit["snippet"], preview.chat.messages[index].text);
            }
        }
    }
}

#[test]
fn codex_search_discards_provisional_hits_and_snapshot_on_late_failure() {
    let s = Store::new();
    s.add("codex", vec![s.meta(), item("user", "hit valid")]);
    let (_, path) = s.add("codex", vec![s.meta(), item("user", "hit invalid")]);
    let mut baseline = None;
    for tail in [
        event("thread_rolled_back", "").to_string(),
        event("agent_message", "hit missing role").to_string(),
        "{broken".into(),
    ] {
        let body = format!(
            "{}\n{}\n{}",
            s.meta(),
            item("user", &format!("hit {tail}")),
            tail
        );
        fs::write(&path, body).unwrap();
        let hits = s.lib.search("hit", None, None).unwrap();
        assert_eq!(hits["unreadable"], 1);
        assert_eq!(hits["counts"], json!({"user":1}));
        assert_eq!(hits["chats"], 1);
        assert_eq!(hits["items"][0]["snippet"], "hit valid");
        assert_eq!(&hits, baseline.get_or_insert_with(|| hits.clone()));
    }
}

#[test]
fn scoped_search_matches_literal_text_and_preserves_unicode_offsets() {
    let store = Store::new();
    let text = format!("{} 🌱 列表 [a.*B] {}", "İ".repeat(250), "x".repeat(300));
    let (key, _) = store.add("codex", vec![store.meta(), item("user", &text)]);
    store.add(
        "codex",
        vec![
            json!({"type":"session_meta","payload":{"cwd":store.codex}}),
            item("user", "[A.*B]"),
        ],
    );
    store.add("claude",vec![json!({"type":"user","uuid":"a","cwd":store.root.path(),"message":{"content":"[a.*b]"}})]);
    let search = |agent, project| store.lib.search("[A.*B]", agent, project).unwrap();
    let all = search(None, None);
    assert_eq!(all["items"].as_array().unwrap().len(), 3);
    assert_eq!(
        search(Some("codex"), None)["items"]
            .as_array()
            .unwrap()
            .len(),
        2
    );
    let scoped = search(Some("codex"), Some(store.root.path()));
    assert_eq!(scoped["items"].as_array().unwrap().len(), 1);
    let hit = &scoped["items"][0];
    assert_eq!(hit["row"]["key"], key);
    assert_eq!(hit["matched"], "[a.*B]");
    assert_eq!(hit["offset_utf16"], 257);
    assert_eq!(hit["has_more"], true);
    assert_eq!(hit["in_id"], false);
    assert!(hit["snippet"].as_str().unwrap().contains("🌱 列表 [a.*B]"));
    assert!(store
        .lib
        .search("text", Some("not-an-agent"), None)
        .is_err());
    assert!(store
        .lib
        .search("text", None, Some(std::path::Path::new("relative")))
        .is_err());
}

#[test]
fn hidden_or_unreadable_duplicate_cannot_leave_an_unopenable_list_entry() {
    let s = Store::new();
    let (key, path) = s.sample();
    let dup = path.with_file_name(format!("rollout-extra-{}.jsonl", &key[6..]));
    for data in [
        br#"{"type":"session_meta","payload":{"source":{"subagent":"review"}}}"#.as_slice(),
        &[0xff],
    ] {
        fs::write(&dup, data).unwrap();
        let list = s.lib.list();
        assert!(list.sessions.is_empty());
        assert_eq!(list.unreadable, 2);
        assert_eq!(json!(list.issues), json!({"codex":{"duplicate_id":2}}));
        assert!(s.lib.preview(&key).is_err());
        assert_eq!(s.lib.explore(None).unwrap()["unreadable"], 2);
    }
    fs::remove_file(dup).unwrap();
    let restored = s.lib.list();
    assert_eq!(restored.sessions[0].key, key);
    assert_eq!(json!(restored.issues), json!({}));
}

#[test]
fn header_byte_limit_inside_a_unicode_character_is_not_a_read_error() {
    let s = Store::new();
    let (key, path) = s.add("codex", vec![]);
    let header = format!("{}\n{{\"type\":\"meta\",\"text\":\"", s.meta());
    let fill = "x".repeat(512 * 1024 - header.len() - 1);
    fs::write(
        path,
        format!("{header}{fill}中\"}}\n{}", item("user", "继续")),
    )
    .unwrap();
    let list = s.lib.list();
    assert_eq!(list.unreadable, 0);
    assert_eq!(list.sessions[0].key, key);
    assert_eq!(s.lib.preview(&key).unwrap().chat.messages[0].text, "继续");
}

#[test]
fn duplicated_id_does_not_mix_titles_and_messages_or_write_a_copy() {
    let store = Store::new();
    let (key, path) = store.sample();
    let version = store.lib.preview(&key).unwrap().version;
    let duplicate = path.with_file_name(format!("rollout-other-{}.jsonl", &key[6..]));
    fs::write(
        &duplicate,
        format!("{}\n{}", store.meta(), item("user", "different transcript")),
    )
    .unwrap();
    let list = store.lib.list();
    assert!(list.sessions.is_empty());
    assert_eq!(list.unreadable, 2);
    assert_eq!(store.lib.list_for(Some("claude")).unreadable, 0);
    assert_eq!(store.lib.list_for(Some("codex")).unreadable, 2);
    for query in [Some("different"), None] {
        let result = store.lib.explore(query).unwrap();
        assert_eq!(result["unreadable"], 2);
        assert_eq!(result["items"], json!([]));
    }
    let plan = store
        .lib
        .preview_project(store.root.path(), std::slice::from_ref(&key))
        .unwrap();
    assert!(plan[0].issue.as_deref().unwrap().contains("Duplicate"));
    let result = store
        .lib
        .migrate_project(
            store.root.path(),
            "claude",
            &[turnraft::Selection { key, version }],
        )
        .unwrap();
    assert!(result[0].receipt.is_none());
    assert!(!store.claude.join("projects").exists());
}

#[test]
fn search_caps_matching_messages_after_filtering_and_keeps_tool_metadata() {
    let s = Store::new();
    let mut messages = vec![s.meta(), item("user", "start")];
    messages.extend((0..501).map(|_| item("assistant", "example")));
    s.add("codex", messages);
    let all = s.lib.search("example", None, None).unwrap();
    assert_eq!(all["items"].as_array().unwrap().len(), 500);
    assert_eq!(all["truncated"], true);
    assert_eq!(all["total"], 501);
    let last = s
        .lib
        .search_page(
            "example",
            None,
            None,
            turnraft::desk::SearchPage {
                page: 2,
                snapshot: Some(all["snapshot"].as_str().unwrap().into()),
                ..Default::default()
            },
        )
        .unwrap();
    assert_eq!(last["items"].as_array().unwrap().len(), 1);
    assert_eq!(last["items"][0]["index"], 501);
    assert_eq!(last["truncated"], false);
    s.add("codex",vec![
        json!({"type":"session_meta","payload":{"cwd":s.codex}}),
        item("user","start"),
        json!({"type":"response_item","payload":{"type":"function_call","name":"ExampleTool","call_id":"tool-id","arguments":"{}"}}),
        json!({"type":"response_item","payload":{"type":"function_call_output","call_id":"tool-id","output":"example"}})
    ]);
    let matches = s
        .lib
        .search("example", Some("codex"), Some(&s.codex))
        .unwrap();
    assert_eq!(matches["truncated"], false);
    assert_eq!(matches["items"].as_array().unwrap().len(), 2);
    assert_eq!(matches["items"][0]["kind"], "call");
    assert_eq!(matches["items"][0]["matched"], "Example");
    assert_eq!(matches["items"][1]["kind"], "result");

    let linked = s
        .lib
        .search("TOOL-id", Some("codex"), Some(&s.codex))
        .unwrap();
    assert_eq!(linked["items"].as_array().unwrap().len(), 2);
    for (i, kind) in ["call", "result"].iter().enumerate() {
        let hit = &linked["items"][i];
        assert_eq!(hit["kind"], *kind);
        assert_eq!(hit["in_id"], true);
        assert_eq!(hit["has_more"], false);
        assert_eq!(hit["offset_utf16"], 0);
        assert_eq!(hit["snippet"], "tool-id");
        assert_eq!(hit["matched"], "tool-id");
    }
}

#[test]
fn search_paging_is_stable_filters_before_slicing_and_rejects_stale_snapshots() {
    use turnraft::desk::{SearchKind, SearchPage};
    let s = Store::new();
    let mut files = Vec::new();
    let time = std::time::SystemTime::now();
    for i in 0..3 {
        let (key,path)=s.add("codex",vec![
            s.meta(),item("user",&format!("📘 match {i}")),item("assistant","match reply"),
            json!({"type":"response_item","payload":{"type":"function_call","name":"read","call_id":"match-id","arguments":"{}"}}),
            json!({"type":"response_item","payload":{"type":"function_call_output","call_id":"match-id","output":"done"}})
        ]);
        fs::File::options()
            .write(true)
            .open(&path)
            .unwrap()
            .set_modified(time)
            .unwrap();
        files.push((key, path));
    }
    files.sort();
    let query = |page, kind, snapshot| {
        s.lib.search_page(
            "match",
            Some("codex"),
            Some(s.root.path()),
            SearchPage {
                page,
                page_size: 2,
                kind,
                snapshot,
            },
        )
    };
    let first = query(1, None, None).unwrap();
    assert_eq!(
        first["counts"],
        json!({"user":3,"assistant":3,"call":3,"result":3})
    );
    assert_eq!(first["total"], 12);
    assert_eq!(first["chats"], 3);
    assert_eq!(first["pages"], 6);
    assert_eq!(first["items"][0]["offset_utf16"], 3);
    let snapshot = || Some(first["snapshot"].as_str().unwrap().to_owned());
    let mut actual = vec![];
    for page in 1..=6 {
        let result = query(page, None, snapshot()).unwrap();
        for hit in result["items"].as_array().unwrap() {
            actual.push((
                hit["row"]["key"].as_str().unwrap().to_owned(),
                hit["index"].as_u64().unwrap(),
            ));
        }
    }
    let expected = files
        .iter()
        .flat_map(|(key, _)| (0..4).map(|i| (key.clone(), i)))
        .collect::<Vec<_>>();
    assert_eq!(actual, expected);
    assert!(query(7, None, snapshot()).is_err());
    assert!(query(usize::MAX, None, None).is_err());
    assert!(query(1, Some(SearchKind::Result), snapshot()).is_err());
    let results = query(2, Some(SearchKind::Result), None).unwrap();
    assert_eq!(results["counts"], first["counts"]);
    assert_eq!(results["total"], 3);
    assert_eq!(results["items"].as_array().unwrap().len(), 1);
    assert_eq!(results["items"][0]["row"]["key"], files[2].0);
    assert_eq!(results["items"][0]["in_id"], true);
    // Even when the timestamp, title, match counts and current page are unchanged.
    let path = &files[2].1;
    let changed = fs::read_to_string(path)
        .unwrap()
        .replace("match reply", "match later");
    fs::write(path, changed).unwrap();
    fs::File::options()
        .write(true)
        .open(path)
        .unwrap()
        .set_modified(time)
        .unwrap();
    assert_eq!(query(1, None, None).unwrap()["items"], first["items"]);
    assert!(query(2, None, snapshot())
        .unwrap_err()
        .to_string()
        .contains("results changed"));
}

#[test]
fn cli_copy_explains_omissions_without_debug_output() {
    let s = Store::new();
    let (key, _) = s.sample();
    let run = |args: &[&str]| {
        let out = Command::new(env!("CARGO_BIN_EXE_turnraft"))
            .env_clear()
            .env("HOME", s.root.path())
            .env("CODEX_HOME", &s.codex)
            .env("CLAUDE_CONFIG_DIR", &s.claude)
            .args(args)
            .output()
            .unwrap();
        assert!(out.status.success(), "{:?}", out.stderr);
        assert!(out.stderr.is_empty());
        String::from_utf8(out.stdout).unwrap()
    };
    for text in [
        run(&["preview", &key]),
        run(&["copy", &key, "--to", "claude", "--dry-run"]),
        run(&[
            "copy-project",
            s.root.path().to_str().unwrap(),
            "--to",
            "claude",
            "--dry-run",
        ]),
    ] {
        assert!(
            text.contains("Skipped: 1 tool record, 1 reasoning record, 2 other records"),
            "{text}"
        );
        assert!(!text.contains("Skipped {") && !text.contains("0 native"));
    }
    let (plain, _) = s.add(
        "codex",
        vec![s.meta(), item("user", "a"), item("assistant", "b")],
    );
    let dry = run(&["copy", &plain, "--to", "claude", "--dry-run"]);
    assert!(dry.starts_with("Dry run: 2 messages to claude. No copy created.\n"));
    let token = dry.trim().split_once("--review ").unwrap().1;
    assert_eq!(token.len(), 64);
    assert_eq!(
        token,
        batch_result(single_cli(&s, &plain, "claude").arg("--dry-run"))["review"]["token"]
    );
    assert!(!s.claude.join("projects").exists());
    assert!(run(&["copy", &plain, "--to", "claude", "--review", token])
        .starts_with("Copied 2 messages"));
    let skipped = run(&["copy", &plain, "--to", "claude", "--if-new", "--dry-run"]);
    assert!(skipped.contains("would skip") && skipped.contains("--if-new"));
    assert!(!skipped.contains("--review"));
}

fn batch_command(s: &Store) -> Command {
    let mut c = Command::new(env!("CARGO_BIN_EXE_turnraft"));
    c.env_clear()
        .env("HOME", s.root.path())
        .env("CODEX_HOME", &s.codex)
        .env("CLAUDE_CONFIG_DIR", &s.claude)
        .arg("copy-project")
        .arg(s.root.path())
        .args(["--from", "codex", "--to", "claude", "--json"]);
    c
}
fn batch_result(c: &mut Command) -> Value {
    let o = c.output().unwrap();
    assert!(o.status.success(), "{}", String::from_utf8_lossy(&o.stderr));
    serde_json::from_slice(&o.stdout).unwrap()
}

#[cfg(unix)]
fn interrupt_batch_at(
    command: &mut Command,
    db: &rusqlite::Connection,
    wait_for: &'static str,
) -> (std::process::Output, Vec<String>) {
    use std::{
        io::{BufRead, BufReader},
        process::Stdio,
        time::Duration,
    };
    let mut child = command
        .stdout(Stdio::piped())
        .stderr(Stdio::piped())
        .spawn()
        .unwrap();
    let stderr = child.stderr.take().unwrap();
    let (tx, rx) = std::sync::mpsc::channel();
    let lines = std::thread::spawn(move || {
        let mut log = vec![];
        for line in BufReader::new(stderr).lines() {
            let line = line.unwrap();
            if line == wait_for {
                let _ = tx.send(line.clone());
            }
            log.push(line);
        }
        log
    });
    let progress = rx.recv_timeout(Duration::from_secs(15)).ok();
    let pid = libc::pid_t::try_from(child.id()).unwrap();
    assert!(pid > 0);
    // SAFETY: signal only our own live, unreaped CLI subprocess.
    if child.try_wait().unwrap().is_none() {
        assert_eq!(unsafe { libc::kill(pid, libc::SIGINT) }, 0);
    }
    db.execute_batch("ROLLBACK").unwrap();
    let out = child.wait_with_output().unwrap();
    let log = lines.join().unwrap();
    assert_eq!(progress.as_deref(), Some(wait_for), "{log:?}");
    (out, log)
}

#[test]
fn progress_during_dry_run_only_reports_counts_without_changing_approval() {
    let s = Store::new();
    s.sample();
    s.sample();
    let quiet = batch_result(batch_command(&s).arg("--dry-run"));
    let out = batch_command(&s)
        .args(["--dry-run", "--progress"])
        .output()
        .unwrap();
    assert!(out.status.success());
    assert_eq!(
        String::from_utf8(out.stderr).unwrap(),
        "0/2 checked\n1/2 checked\n2/2 checked\n"
    );
    assert_eq!(serde_json::from_slice::<Value>(&out.stdout).unwrap(), quiet);
    assert!(!s.root.path().join(".turnraft/copies.sqlite").exists());
    assert_eq!(fs::read_dir(&s.claude).unwrap().count(), 0);
}

#[cfg(unix)]
#[test]
fn interrupt_preview_does_not_return_a_partial_token_or_start_copying() {
    let s = Store::new();
    s.sample();
    batch_result(&mut batch_command(&s));
    s.sample();
    s.sample();
    let reviewed = batch_result(batch_command(&s).arg("--dry-run"));
    assert_eq!(reviewed["ready"], 2);
    let db = rusqlite::Connection::open(s.root.path().join(".turnraft/copies.sqlite")).unwrap();
    for dry_run in [true, false] {
        // Hold the read-only preview at its first journal read until SIGINT.
        db.execute_batch("BEGIN EXCLUSIVE").unwrap();
        let mut command = batch_command(&s);
        if dry_run {
            command.arg("--dry-run");
        }
        let (out, log) = interrupt_batch_at(command.arg("--progress"), &db, "0/3 checked");
        assert!(!out.status.success());
        assert!(out.stdout.is_empty());
        assert!(log.last().unwrap().contains("Preview cancelled"), "{log:?}");
        assert!(log.iter().all(|line| !line.contains("processed")));
        assert_eq!(batch_result(batch_command(&s).arg("--dry-run")), reviewed);
        assert_eq!(
            s.lib
                .list()
                .sessions
                .iter()
                .filter(|r| r.app == "claude")
                .count(),
            1
        );
    }
}

#[cfg(unix)]
#[test]
fn interrupt_project_cli_prints_unstarted_keys_and_retry_only_writes_the_rest() {
    let s = Store::new();
    s.sample();
    batch_result(&mut batch_command(&s));
    for _ in 0..6 {
        s.sample();
    }
    let reviewed = batch_result(batch_command(&s).arg("--dry-run"));
    assert_eq!(reviewed["ready"], 6);
    // A write lock allows preflight reads but prevents publication until
    // we have received the first write progress line and signalled the child.
    let db = rusqlite::Connection::open(s.root.path().join(".turnraft/copies.sqlite")).unwrap();
    db.execute_batch("BEGIN IMMEDIATE").unwrap();
    let (out, log) = interrupt_batch_at(
        batch_command(&s).args([
            "--progress",
            "--review",
            reviewed["review"]["token"].as_str().unwrap(),
        ]),
        &db,
        "0/6 processed, 0 created, 0 previous, 0 failed",
    );
    assert_eq!(log.first().unwrap(), "0/7 checked");
    assert_eq!(log[7], "7/7 checked");
    assert!(!out.status.success());
    assert!(log.last().unwrap().contains("Copy stopped"));
    let report: Value = serde_json::from_slice(&out.stdout).unwrap();
    let completed = report["results"].as_array().unwrap();
    assert!(completed.len() <= 1 && completed.iter().all(|r| r["receipt"].is_object()));
    let remaining = report["not_started"].as_array().unwrap();
    assert_eq!(remaining.len() + completed.len(), 6);
    let mut expected = remaining.clone();
    let mut actual = batch_result(batch_command(&s).arg("--dry-run"))["selected"]
        .as_array()
        .unwrap()
        .clone();
    for v in [&mut expected, &mut actual] {
        v.sort_by_key(|k| k.as_str().unwrap().to_string());
    }
    assert_eq!(expected, actual);
    let retry = batch_result(batch_command(&s).arg("--progress"));
    assert_eq!(retry["results"].as_array().unwrap().len(), remaining.len());
    assert!(retry.get("not_started").is_none());
    assert_eq!(
        batch_result(batch_command(&s).arg("--dry-run"))["previous"]
            .as_object()
            .unwrap()
            .len(),
        7
    );
}

#[test]
fn retries_survive_restarts_and_preserve_independent_continuations() {
    use std::io::Write;
    let s = Store::new();
    let (key, src) = s.sample();
    let dry = batch_result(batch_command(&s).arg("--dry-run"));
    assert_eq!(dry["ready"], 1);
    assert!(!s.root.path().join(".turnraft").exists());
    let first = batch_result(&mut batch_command(&s));
    let dest = PathBuf::from(first["results"][0]["receipt"]["path"].as_str().unwrap());
    let id = first["results"][0]["receipt"]["id"].as_str().unwrap();
    let raw = fs::read_to_string(&dest).unwrap();
    let parent: Value = serde_json::from_str(raw.lines().last().unwrap()).unwrap();
    let extra = json!({"type":"user","uuid":Uuid::new_v4(),"parentUuid":parent["uuid"],"cwd":s.root.path(),"sessionId":id,"message":{"role":"user","content":"continued only in target"}});
    writeln!(
        fs::OpenOptions::new().append(true).open(&dest).unwrap(),
        "{extra}"
    )
    .unwrap();
    let continued = fs::read(&dest).unwrap();
    assert_eq!(
        s.lib
            .preview(&format!("claude:{id}"))
            .unwrap()
            .chat
            .messages
            .last()
            .unwrap()
            .text,
        "continued only in target"
    );
    let repeated = batch_result(&mut batch_command(&s));
    assert_eq!(repeated["previous"][&key], id);
    assert_eq!(repeated["results"], json!([]));
    let another = s.root.path().join("other-claude");
    fs::create_dir(&another).unwrap();
    assert_eq!(
        batch_result(
            batch_command(&s)
                .env("CLAUDE_CONFIG_DIR", &another)
                .arg("--dry-run")
        )["ready"],
        1
    );
    let forced = batch_result(batch_command(&s).arg("--copy-again"));
    let second = &forced["results"][0]["receipt"]["id"];
    assert!(second.is_string() && second != id);
    assert_eq!(
        batch_result(batch_command(&s).arg("--dry-run"))["previous"][&key],
        *second
    );
    let before = fs::read(&src).unwrap();
    writeln!(
        fs::OpenOptions::new().append(true).open(&src).unwrap(),
        "\n{}",
        item("user", "new source turn")
    )
    .unwrap();
    assert!(fs::read(&src).unwrap().starts_with(&before));
    let changed = batch_result(&mut batch_command(&s));
    assert_eq!(changed["results"][0]["receipt"]["count"], 5);
    assert_eq!(fs::read(dest).unwrap(), continued);
    let log = fs::read(s.root.path().join(".turnraft/copies.sqlite")).unwrap();
    let raw = String::from_utf8_lossy(&log);
    for value in [
        &key[..],
        s.root.path().to_str().unwrap(),
        "new source turn",
        "<environment_context>",
        "continued only in target",
    ] {
        assert!(!raw.contains(value));
    }
}

#[test]
fn concurrent_project_copies_publish_each_source_once() {
    use std::process::Stdio;
    let s = Store::new();
    let n = 8;
    for _ in 0..n {
        s.sample();
    }
    let children = (0..4)
        .map(|_| {
            batch_command(&s)
                .stdout(Stdio::piped())
                .stderr(Stdio::piped())
                .spawn()
                .unwrap()
        })
        .collect::<Vec<_>>();
    let mut published = 0;
    for c in children {
        let out = c.wait_with_output().unwrap();
        assert!(
            out.status.success(),
            "{}",
            String::from_utf8_lossy(&out.stderr)
        );
        let data: Value = serde_json::from_slice(&out.stdout).unwrap();
        let added = data["results"].as_array().unwrap().len();
        assert_eq!(added + data["previous"].as_object().unwrap().len(), n);
        published += added;
    }
    assert_eq!(published, n);
    assert_eq!(
        s.lib
            .list()
            .sessions
            .iter()
            .filter(|r| r.app == "claude")
            .count(),
        n
    );
}

#[cfg(unix)]
#[test]
fn redirected_copy_history_cannot_write_to_an_unrelated_file() {
    let s = Store::new();
    s.sample();
    let other = s.root.path().join("unrelated");
    fs::write(&other, "intact").unwrap();
    let dir = s.root.path().join(".turnraft");
    fs::create_dir(&dir).unwrap();
    std::os::unix::fs::symlink(&other, dir.join("copies.sqlite")).unwrap();
    assert!(!batch_command(&s).output().unwrap().status.success());
    assert_eq!(fs::read_to_string(other).unwrap(), "intact");
    assert!(!s.claude.join("projects").exists());
}

#[test]
fn repeat_only_the_unlisted_copy_even_when_a_new_session_is_eligible() {
    let s = Store::new();
    let (a, _) = s.sample();
    let (b, _) = s.sample();
    let initial = batch_result(&mut batch_command(&s));
    let copy = |key: &str| {
        initial["results"]
            .as_array()
            .unwrap()
            .iter()
            .find(|r| r["key"] == key)
            .unwrap()["receipt"]
            .clone()
    };
    let missing = copy(&a);
    let existing = copy(&b);
    fs::remove_file(missing["path"].as_str().unwrap()).unwrap();
    let (new, _) = s.sample();
    let dry = batch_result(batch_command(&s).arg("--dry-run"));
    assert_eq!(dry["ready"], 1);
    for item in dry["items"].as_array().unwrap() {
        let status = &item["listed"]["claude"];
        if item["key"] == a {
            assert_eq!(status, false);
        }
        if item["key"] == b {
            assert_eq!(status, true);
        }
        if item["key"] == new {
            assert!(status.is_null());
        }
    }
    let result = batch_result(batch_command(&s).args(["--only", &a, "--copy-again"]));
    assert_eq!(result["results"].as_array().unwrap().len(), 1);
    assert_eq!(result["results"][0]["key"], a);
    assert_ne!(result["results"][0]["receipt"]["id"], missing["id"]);
    let dry = batch_result(batch_command(&s).arg("--dry-run"));
    assert_eq!(dry["ready"], 1);
    assert_eq!(dry["previous"][&b], existing["id"]);
    let invalid = batch_command(&s)
        .args(["--only", &new, "--only", "codex:missing", "--copy-again"])
        .output()
        .unwrap();
    assert!(!invalid.status.success());
    assert_eq!(batch_result(batch_command(&s).arg("--dry-run"))["ready"], 1);
}

#[test]
fn reviewed_batch_never_repeats_a_different_receipt() {
    let s = Store::new();
    let (a, _) = s.sample();
    let (b, _) = s.sample();
    let (c, _) = s.sample();
    let project = s.root.path();
    let single = |key: &String| {
        let p = s.lib.preview(key).unwrap();
        s.lib.migrate(key, "claude", &p.version).unwrap()
    };
    let first = single(&a);
    let other = single(&b);
    let items = s
        .lib
        .preview_project(project, &[a.clone(), b.clone(), c.clone()])
        .unwrap()
        .into_iter()
        .map(|p| turnraft::Selection {
            key: p.key,
            version: p.version,
        })
        .collect::<Vec<_>>();
    let repeats =
        std::collections::HashMap::from([(a.clone(), first.id.clone()), (b.clone(), other.id)]);
    assert!(s
        .lib
        .copy_reviewed_project(project, "claude", &items[..1], &repeats)
        .is_err());
    let concurrent_repeat = single(&b);
    let concurrent_new = single(&c);
    let results = s
        .lib
        .copy_reviewed_project(project, "claude", &items, &repeats)
        .unwrap();
    assert_ne!(results[0].receipt.as_ref().unwrap().id, first.id);
    assert_eq!(results[1].previous.as_ref(), Some(&concurrent_repeat.id));
    assert_eq!(results[2].previous.as_ref(), Some(&concurrent_new.id));
    assert_eq!(
        s.lib
            .list()
            .sessions
            .iter()
            .filter(|r| r.app == "claude")
            .count(),
        5
    );
}

#[test]
fn original_return_requires_confirmation_but_a_continuation_is_independent() {
    let s = Store::new();
    let (root, source) = s.sample();
    let first = batch_result(&mut batch_command(&s));
    let copy = &first["results"][0]["receipt"];
    let child = format!("claude:{}", copy["id"].as_str().unwrap());
    let dest = PathBuf::from(copy["path"].as_str().unwrap());
    let before = fs::read(&source).unwrap();
    let reverse = || {
        let mut command = Command::new(env!("CARGO_BIN_EXE_turnraft"));
        command
            .env_clear()
            .env("HOME", s.root.path())
            .env("CODEX_HOME", &s.codex)
            .env("CLAUDE_CONFIG_DIR", &s.claude)
            .arg("copy-project")
            .arg(s.root.path())
            .args(["--from", "claude", "--to", "codex", "--json"]);
        command
    };
    let dry = batch_result(reverse().arg("--dry-run"));
    assert_eq!(dry["ready"], 0);
    assert_eq!(
        dry["originals"][&child],
        root.strip_prefix("codex:").unwrap()
    );
    let elsewhere = s.root.path().join("other-codex");
    fs::create_dir(&elsewhere).unwrap();
    assert_eq!(
        batch_result(reverse().env("CODEX_HOME", elsewhere).arg("--dry-run"))["ready"],
        1
    );

    let hidden = s.root.path().join("outside");
    fs::rename(&source, &hidden).unwrap();
    let absent = batch_result(&mut reverse());
    assert_eq!(absent["results"], json!([]));
    assert_eq!(absent["originals"], json!({child.clone():null}));
    fs::rename(&hidden, &source).unwrap();
    let explicit = batch_result(reverse().arg("--copy-again"));
    let id = &explicit["results"][0]["receipt"]["id"];
    assert!(id.is_string());
    assert_ne!(*id, dry["originals"][&child]);
    assert_eq!(batch_result(&mut reverse())["previous"][&child], *id);

    let raw = fs::read_to_string(&dest).unwrap();
    let parent: Value = serde_json::from_str(raw.lines().last().unwrap()).unwrap();
    let extra = json!({"type":"user","uuid":Uuid::new_v4(),"parentUuid":parent["uuid"],"cwd":s.root.path(),"sessionId":copy["id"],"message":{"role":"user","content":"follow up in the converted session"}});
    fs::write(&dest, format!("{raw}\n{extra}\n")).unwrap();
    let follow = batch_result(&mut reverse());
    assert_eq!(follow["results"][0]["receipt"]["count"], 5);
    let returned = format!(
        "codex:{}",
        follow["results"][0]["receipt"]["id"].as_str().unwrap()
    );
    let last = s
        .lib
        .preview(&returned)
        .unwrap()
        .chat
        .messages
        .pop()
        .unwrap();
    assert_eq!(last.text, "follow up in the converted session");
    assert_eq!(batch_result(&mut reverse())["results"], json!([]));
    assert_eq!(batch_result(&mut batch_command(&s))["results"], json!([]));
    assert_eq!(fs::read(source).unwrap(), before);
}

#[test]
fn legacy_receipts_are_read_without_migration_or_guessing_lineage() {
    use sha2::{Digest, Sha256};
    let s = Store::new();
    let (key, _) = s.sample();
    let plan = s.lib.preview(&key).unwrap();
    let slot = Sha256::digest(
        serde_json::to_vec(&(
            "v1",
            s.codex.canonicalize().unwrap(),
            &key,
            plan.version,
            s.root.path(),
            "claude",
            s.claude.canonicalize().unwrap(),
        ))
        .unwrap(),
    );
    let home = s.root.path().join(".turnraft");
    fs::create_dir(&home).unwrap();
    let path = home.join("copies.sqlite");
    let db = rusqlite::Connection::open(&path).unwrap();
    db.execute_batch(
        "CREATE TABLE copies(scope BLOB PRIMARY KEY,destination TEXT NOT NULL) WITHOUT ROWID;",
    )
    .unwrap();
    db.execute(
        "INSERT INTO copies VALUES(?1,'legacy-copy')",
        [slot.as_slice()],
    )
    .unwrap();
    drop(db);
    let bytes = fs::read(&path).unwrap();
    let preview = batch_result(batch_command(&s).arg("--dry-run"));
    assert_eq!(preview["previous"][&key], "legacy-copy");
    let single = batch_result(single_cli(&s, &key, "claude").arg("--if-new"));
    assert_eq!(single["created"], false);
    assert_eq!(single["review"]["previous"]["status"], "not_listed");
    assert_eq!(fs::read(&path).unwrap(), bytes);
    assert_eq!(batch_result(&mut batch_command(&s))["results"], json!([]));
    let new = batch_result(batch_command(&s).arg("--copy-again"));
    let now = batch_result(batch_command(&s).arg("--dry-run"));
    assert_eq!(now["previous"][&key], new["results"][0]["receipt"]["id"]);
}

#[test]
fn racing_sibling_copies_to_a_third_agent_only_publish_once() {
    use std::process::Stdio;
    let s = Store::new();
    let (key, _) = s.sample();
    let child = batch_result(&mut batch_command(&s));
    let child_key = format!(
        "claude:{}",
        child["results"][0]["receipt"]["id"].as_str().unwrap()
    );
    let qoder = s.root.path().join(".qoder");
    fs::create_dir(&qoder).unwrap();
    let run = |k: &str| {
        Command::new(env!("CARGO_BIN_EXE_turnraft"))
            .env_clear()
            .env("HOME", s.root.path())
            .env("CODEX_HOME", &s.codex)
            .env("CLAUDE_CONFIG_DIR", &s.claude)
            .arg("copy-project")
            .arg(s.root.path())
            .args(["--to", "qoder-cli", "--only", k, "--json"])
            .stdout(Stdio::piped())
            .stderr(Stdio::piped())
            .spawn()
            .unwrap()
    };
    let mut copies = 0;
    let mut ids = std::collections::HashSet::new();
    for c in [run(&key), run(&child_key), run(&child_key), run(&key)] {
        let result = c.wait_with_output().unwrap();
        assert!(
            result.status.success(),
            "{}",
            String::from_utf8_lossy(&result.stderr)
        );
        let r: Value = serde_json::from_slice(&result.stdout).unwrap();
        copies += r["results"].as_array().unwrap().len();
        for id in r["previous"].as_object().unwrap().values().chain(
            r["results"]
                .as_array()
                .unwrap()
                .iter()
                .map(|v| &v["receipt"]["id"]),
        ) {
            ids.insert(id.as_str().unwrap().to_owned());
        }
    }
    assert_eq!(copies, 1);
    assert_eq!(ids.len(), 1);
}

#[test]
fn client_settings_keep_lineage_but_tool_outputs_create_a_new_version() {
    let s = Store::new();
    let call = json!({"type":"response_item","payload":{"type":"function_call","call_id":"f","name":"Read","arguments":"{}"}});
    let result = json!({"type":"response_item","payload":{"type":"function_call_output","call_id":"f","output":"original output"}});
    let (key, path) = s.add(
        "codex",
        vec![
            s.meta(),
            item("user", "read"),
            call,
            result,
            item("assistant", "done"),
        ],
    );
    let original = fs::read_to_string(&path).unwrap();
    let preview = s.lib.preview(&key).unwrap();
    let first = s.lib.migrate(&key, "claude", &preview.version).unwrap();
    let settings =
        json!({"type":"event_msg","payload":{"type":"thread_settings_applied","model":"fixture"}});
    let updated = format!("{original}\n{settings}\n");
    fs::write(&path, &updated).unwrap();
    assert!(s.lib.migrate(&key, "claude", &preview.version).is_err());
    let plan = || {
        s.lib
            .preview_project(s.root.path(), std::slice::from_ref(&key))
            .unwrap()
            .remove(0)
    };
    assert_ne!(plan().version, preview.version);
    assert_eq!(plan().copies["claude"], first.id);
    fs::write(&path, updated.replace("original output", "changed output")).unwrap();
    assert!(!plan().copies.contains_key("claude"));
}

fn single_cli(s: &Store, key: &str, to: &str) -> Command {
    let mut c = Command::new(env!("CARGO_BIN_EXE_turnraft"));
    c.env_clear()
        .env("HOME", s.root.path())
        .env("CODEX_HOME", &s.codex)
        .env("CLAUDE_CONFIG_DIR", &s.claude)
        .args(["copy", key, "--to", to, "--json"]);
    c
}

#[test]
fn single_approval_cannot_turn_a_skip_into_a_write() {
    let s = Store::new();
    let (key, src) = s.add(
        "codex",
        vec![
            s.meta(),
            item("user", "API_KEY=private-marker-87"),
            item("assistant", "reply"),
        ],
    );
    let source = fs::read(&src).unwrap();
    let cmd = || single_cli(&s, &key, "claude");
    let check = |flag: &str, reason: &str| {
        let plan = batch_result(cmd().args([flag, "--dry-run"]));
        assert_eq!(plan["would_create"], false);
        assert_eq!(plan["reason"], reason);
        assert_eq!(plan["review"]["to"], "claude");
        assert!(!plan.to_string().contains("private-marker"));
        let token = plan["review"]["token"].as_str().unwrap();
        let denied = cmd().args(["--review", token]).output().unwrap();
        assert!(!denied.status.success() && denied.stdout.is_empty());
        assert!(String::from_utf8_lossy(&denied.stderr).contains("preview expired"));
        let same = batch_result(cmd().args([flag, "--review", token]));
        assert_eq!(same["created"], false);
        assert_eq!(same["reason"], reason);
        assert_eq!(same["review"]["token"], token);
        assert_eq!(fs::read(&src).unwrap(), source);
    };
    check("--skip-sensitive", "sensitive");
    assert!(!s.claude.join("projects").exists());
    assert!(!s.root.path().join(".turnraft").exists());
    batch_result(&mut cmd());
    check("--if-new", "existing");
    assert_eq!(s.lib.list().sessions.len(), 2);
}

#[test]
fn single_approval_includes_inactive_filters_and_ignores_display_options() {
    let s = Store::new();
    let (key, _) = s.sample();
    let cmd = || single_cli(&s, &key, "claude");
    let raw = batch_result(cmd().args(["--dry-run", "--include-messages"]));
    let token = raw["review"]["token"].as_str().unwrap();
    for option in [
        "--skip-sensitive",
        "--if-new",
        "--hide-sensitive",
        "--exclude-all-images",
    ] {
        let filtered = batch_result(cmd().args(["--dry-run", option]));
        let check = filtered["review"]["token"].as_str().unwrap();
        assert_eq!(filtered["would_create"], true);
        assert_eq!(
            filtered["review"]["options"][option[2..].replace('-', "_")],
            true
        );
        assert_ne!(check, token);
        for args in [vec!["--review", check], vec![option, "--review", token]] {
            assert!(!cmd().args(args).output().unwrap().status.success());
        }
    }
    assert!(!s.claude.join("projects").exists());
    assert!(batch_result(cmd().args(["--review", token]))["id"].is_string());
}

#[test]
fn single_review_distinguishes_repeat_return_continuation_and_stale_writes() {
    let s = Store::new();
    let (key, source) = s.sample();
    let review =
        |k: &str, to: &str| batch_result(single_cli(&s, k, to).arg("--dry-run"))["review"].clone();
    let preview = review(&key, "claude");
    assert!(preview["token"].is_string());
    assert!(!s.root.path().join(".turnraft").exists());
    let first = batch_result(single_cli(&s, &key, "claude").arg("--if-new"));
    assert_eq!(first["created"], true);
    let id = first["id"].as_str().unwrap();
    let copy = format!("claude:{id}");
    let path = PathBuf::from(first["path"].as_str().unwrap());
    let again = batch_result(single_cli(&s, &key, "claude").arg("--if-new"));
    assert_eq!(again["created"], false);
    assert_eq!(again["review"]["previous"]["id"], id);
    assert_eq!(again["review"]["previous"]["status"], "unchanged");
    let stale = single_cli(&s, &key, "claude")
        .args(["--review", preview["token"].as_str().unwrap()])
        .output()
        .unwrap();
    assert!(!stale.status.success());
    let back = batch_result(single_cli(&s, &copy, "codex").arg("--if-new"));
    assert_eq!(back["created"], false);
    assert_eq!(
        back["review"]["original"]["id"],
        key.split_once(':').unwrap().1
    );
    assert_eq!(back["review"]["original"]["status"], "unchanged");
    let temp = s.root.path().join("hidden");
    fs::rename(&source, &temp).unwrap();
    let missing = review(&copy, "codex");
    assert_eq!(missing["original"]["status"], "not_listed");
    assert!(missing["original"]["id"].is_null());
    fs::rename(&temp, &source).unwrap();
    let raw = fs::read_to_string(&path).unwrap();
    let parent: Value = serde_json::from_str(raw.lines().last().unwrap()).unwrap();
    let extra = json!({"type":"user","uuid":Uuid::new_v4(),"parentUuid":parent["uuid"],"cwd":s.root.path(),"sessionId":id,"message":{"role":"user","content":"private follow-up"}});
    fs::write(&path, format!("{raw}\n{extra}\n")).unwrap();
    let changed = review(&key, "claude");
    assert_eq!(changed["previous"]["status"], "changed");
    assert!(!changed.to_string().contains("private follow-up"));
    assert!(!single_cli(&s, &key, "claude")
        .args(["--review", again["review"]["token"].as_str().unwrap()])
        .output()
        .unwrap()
        .status
        .success());
    assert_eq!(s.lib.list().sessions.len(), 2);
    let new = batch_result(
        single_cli(&s, &key, "claude").args(["--review", changed["token"].as_str().unwrap()]),
    );
    assert_ne!(new["id"], id);
    let continued = batch_result(single_cli(&s, &copy, "codex").arg("--if-new"));
    assert_eq!(continued["count"], 5);
    assert!(fs::read_to_string(path)
        .unwrap()
        .contains("private follow-up"));
}

#[test]
fn single_review_keeps_both_links_and_rechecks_source_and_destination() {
    let s = Store::new();
    let (key, source) = s.sample();
    let plan = s.lib.preview(&key).unwrap();
    let first = s
        .lib
        .review_selection(&key, "claude", &plan.version)
        .unwrap();
    let copy = s.lib.copy_reviewed(&key, "claude", &first.token).unwrap();
    assert!(s.lib.copy_reviewed(&key, "claude", &first.token).is_err());
    let child = format!("claude:{}", copy.id);
    let review = || {
        s.lib
            .review_copy(&s.lib.preview(&child).unwrap(), "codex")
            .unwrap()
    };
    let back = s
        .lib
        .copy_reviewed(&child, "codex", &review().token)
        .unwrap();
    let both = review();
    assert_eq!(
        both.original.unwrap().id.unwrap(),
        key.split_once(':').unwrap().1
    );
    assert_eq!(both.previous.unwrap().id.unwrap(), back.id);
    fs::remove_file(&back.path).unwrap();
    assert!(s.lib.copy_reviewed(&child, "codex", &both.token).is_err());
    assert_eq!(review().previous.unwrap().status, "not_listed");
    let body = fs::read_to_string(&source).unwrap();
    fs::write(&source, format!("{body}\n{}\n", item("user", "next"))).unwrap();
    let changed = review();
    assert_eq!(changed.original.unwrap().status, "changed");
    fs::write(&source, format!("{body}\n{}\n", item("user", "another"))).unwrap();
    assert!(s
        .lib
        .copy_reviewed(&child, "codex", &changed.token)
        .is_err());
    assert!(s
        .lib
        .review_selection(&key, "claude", &plan.version)
        .is_err());
    assert_eq!(s.lib.list().sessions.len(), 2);
}

#[test]
fn credential_review_keeps_values_out_of_plans_and_supports_skipping_whole_sessions() {
    let s = Store::new();
    let (key,src)=s.add("codex",vec![
        s.meta(), item("user","private question with no credentials"),
        json!({"type":"response_item","payload":{"type":"function_call","call_id":"fixture","name":"Run","arguments":"{\"args\":\"API_KEY=private-marker-87\"}"}}),
        json!({"type":"response_item","payload":{"type":"function_call_output","call_id":"fixture","output":"Authorization: Bearer fake-output-73"}}),
        item("assistant","private answer"),
    ]);
    let before = fs::read(&src).unwrap();
    let plan = batch_result(single_cli(&s, &key, "claude").arg("--dry-run"));
    assert!(
        plan.get("chat").is_none(),
        "default dry run included the transcript"
    );
    assert_eq!(plan["count"], 2);
    assert_eq!(plan["privacy"]["records"], 2);
    assert_eq!(plan["privacy"]["hits"][0], json!({"index":1,"kind":"call"}));
    assert_eq!(
        plan["privacy"]["hits"][1],
        json!({"index":2,"kind":"result"})
    );
    let project = batch_result(batch_command(&s).args(["--dry-run", "--skip-sensitive"]));
    assert_eq!(project["ready"], 0);
    assert_eq!(project["items"][0]["privacy"], plan["privacy"]);
    let skip = batch_result(single_cli(&s, &key, "claude").arg("--skip-sensitive"));
    assert_eq!(skip["created"], false);
    assert_eq!(skip["reason"], "sensitive");
    let batch = batch_result(batch_command(&s).arg("--skip-sensitive"));
    assert_eq!(batch["results"], json!([]));
    assert_eq!(batch["sensitive"], json!([key]));
    for data in [&plan, &skip, &batch, &project] {
        for marker in [
            "private question",
            "private answer",
            "private-marker-87",
            "fake-output-73",
        ] {
            assert!(!data.to_string().contains(marker));
        }
    }
    assert!(!s.root.path().join(".turnraft").exists());
    assert!(!s.claude.join("projects").exists());
    let explicit =
        batch_result(single_cli(&s, &key, "claude").args(["--dry-run", "--include-messages"]));
    assert_eq!(explicit["chat"]["messages"].as_array().unwrap().len(), 4);
    assert!(explicit.to_string().contains("private-marker-87"));
    let (plain, _) = s.sample();
    let copied = batch_result(batch_command(&s).arg("--skip-sensitive"));
    assert_eq!(copied["results"].as_array().unwrap().len(), 1);
    assert_eq!(copied["results"][0]["key"], plain);
    assert_eq!(fs::read(&src).unwrap(), before);
    let receipt = batch_result(
        single_cli(&s, &key, "claude")
            .args(["--review", plan["review"]["token"].as_str().unwrap()]),
    );
    let copy = fs::read_to_string(receipt["path"].as_str().unwrap()).unwrap();
    assert!(copy.contains("private-marker-87") && copy.contains("fake-output-73"));
}

#[test]
fn hidden_copy_binds_review_and_keeps_unrelated_tools_without_images() {
    let s = Store::new();
    let gif = "R0lGODlhAQABAIAAAAAAAP///ywAAAAAAQABAAACAUwAOw==";
    let image = json!({"type":"input_image","image_url":format!("data:image/gif;base64,{gif}")});
    let response = |payload: Value| json!({"type":"response_item","payload":payload});
    let (key,src)=s.add("codex",vec![
        s.meta(), item("user","keep this request"),
        response(json!({"type":"message","role":"user","content":[image]})),
        response(json!({"type":"function_call","name":"private-command","call_id":"private-id","arguments":"{\"args\":\"API_KEY=private-marker-87\"}"})),
        response(json!({"type":"function_call_output","call_id":"private-id","output":[{"type":"input_text","text":"linked-output"},image]})),
        response(json!({"type":"function_call","name":"Read","call_id":"safe","arguments":"{}"})),
        response(json!({"type":"function_call_output","call_id":"safe","output":[{"type":"input_text","text":"safe-output"},image]})),
        item("assistant","keep this reply"),
    ]);
    let before = fs::read(&src).unwrap();
    let raw = batch_result(single_cli(&s, &key, "claude").arg("--dry-run"));
    let dry = batch_result(single_cli(&s, &key, "claude").args(["--dry-run", "--hide-sensitive"]));
    let review = &dry["review"];
    assert_eq!(dry["privacy"]["records"], 1);
    assert_eq!(review["preservation"]["hidden_records"], 2);
    assert_eq!(review["preservation"]["excluded_images"], 3);
    assert_eq!(review["preservation"]["native_pairs"], 1);
    assert_eq!(review["count"], 4);
    assert!(!dry.to_string().contains("private-"));
    let token = review["token"].as_str().unwrap();
    let old = raw["review"]["token"].as_str().unwrap();
    for args in [
        vec!["--review", token],
        vec!["--review", token, "--exclude-all-images"],
        vec!["--review", old, "--hide-sensitive"],
        vec!["--hide-sensitive", "--skip-sensitive"],
        vec!["--hide-sensitive", "--exclude-all-images"],
        vec!["--hide-sensitive", "--include-messages", "--dry-run"],
    ] {
        assert!(!single_cli(&s, &key, "claude")
            .args(args)
            .output()
            .unwrap()
            .status
            .success());
    }
    assert!(!s.claude.join("projects").exists());
    let receipt =
        batch_result(single_cli(&s, &key, "claude").args(["--hide-sensitive", "--review", token]));
    assert_eq!(receipt["preservation"], review["preservation"]);
    let text = fs::read_to_string(receipt["path"].as_str().unwrap()).unwrap();
    for absent in ["private-", "linked-output", gif] {
        assert!(!text.contains(absent));
    }
    for present in [
        "keep this request",
        "safe-output",
        "keep this reply",
        "record withheld",
    ] {
        assert!(text.contains(present));
    }
    let retry = batch_result(single_cli(&s, &key, "claude").args(["--hide-sensitive", "--if-new"]));
    assert_eq!(retry["created"], false);
    let unchanged = batch_result(single_cli(&s, &key, "claude").arg("--dry-run"));
    assert_eq!(unchanged["review"]["token"], old);
    assert_eq!(fs::read(src).unwrap(), before);
}

#[test]
fn hidden_project_filters_only_flagged_rows_and_requires_their_specific_review() {
    let s = Store::new();
    let (key, src) = s.add(
        "codex",
        vec![
            s.meta(),
            item("user", "password=private-marker"),
            item("assistant", "public reply"),
        ],
    );
    let (plain, _) = s.sample();
    let before = fs::read(&src).unwrap();
    let plan = s
        .lib
        .preview_project_hiding_sensitive(s.root.path(), std::slice::from_ref(&key), "claude")
        .unwrap();
    let items = [turnraft::Selection {
        key: key.clone(),
        version: plan[0].filter_token.clone().unwrap(),
    }];
    let dropped = s
        .lib
        .copy_reviewed_project(s.root.path(), "claude", &items, &Default::default())
        .unwrap();
    assert!(dropped[0].error.is_some());
    assert!(!s.claude.join("projects").exists());
    let batch = batch_result(batch_command(&s).arg("--hide-sensitive"));
    let rows = batch["results"].as_array().unwrap();
    assert_eq!(rows.len(), 2);
    for row in rows {
        let filtered = row["key"] == key;
        let receipt = &row["receipt"];
        assert_eq!(
            receipt["preservation"]["hidden_records"],
            usize::from(filtered)
        );
        let body = fs::read_to_string(receipt["path"].as_str().unwrap()).unwrap();
        assert!(!body.contains("private-marker"));
        assert_eq!(body.contains("record withheld"), filtered);
    }
    let retry = batch_result(batch_command(&s).arg("--hide-sensitive"));
    assert_eq!(retry["results"], json!([]));
    let raw = batch_result(batch_command(&s).arg("--dry-run"));
    assert_eq!(raw["ready"], 1);
    assert!(raw["previous"].get(&plain).is_some());
    assert_eq!(fs::read(src).unwrap(), before);
}

#[test]
fn parallel_tool_images_keep_their_id_order_and_private_bytes() {
    let s = Store::new();
    let png = "iVBORw0KGgoAAAANSUhEUgAAAAEAAAABCAQAAAC1HAwCAAAAC0lEQVR42mNk+A8AAQUBAScY42YAAAAASUVORK5CYII=";
    let gif = "R0lGODlhAQABAIAAAAAAAP///ywAAAAAAQABAAACAUwAOw==";
    let response = |payload: Value| json!({"type":"response_item","payload":payload});
    let call = |id: &str| {
        response(json!({"type":"function_call","name":"Read","call_id":id,"arguments":"{}"}))
    };
    let only = json!([{"type":"input_image","image_url":format!("data:image/gif;base64,{gif}")}]);
    let mixed = json!([
        {"type":"input_text","text":"原文 [Image · image/png]\n"},
        {"type":"input_image","image_url":format!("data:image/png;base64,{png}")},
        {"type":"input_image","image_url":format!("data:image/gif;base64,{gif}")},
        {"type":"input_text","text":"已完成 ✅"},
    ]);
    let (key, path) = s.add(
        "codex",
        vec![
            s.meta(),
            item("user", "截图"),
            call("a"),
            call("b"),
            response(json!({"type":"function_call_output","call_id":"b","output":only})),
            response(json!({"type":"function_call_output","call_id":"a","output":mixed})),
            item("assistant", "done"),
        ],
    );
    let plan = s.lib.preview(&key).unwrap();
    let report = &plan.preservation["claude"];
    assert_eq!(
        (report.native_pairs, report.images, report.omitted_images),
        (2, 3, 0)
    );
    assert_eq!((plan.chat.skipped.tools, plan.chat.skipped.other), (0, 0));
    for view in [
        serde_json::to_string(&plan).unwrap(),
        turnraft::desk::export(&plan.chat, "json", false).unwrap(),
        turnraft::desk::export(&plan.chat, "md", true).unwrap(),
        turnraft::desk::export(&plan.chat, "html", false).unwrap(),
    ] {
        assert!(!view.contains(png) && !view.contains(gif));
    }
    let receipt = s.lib.migrate(&key, "claude", &plan.version).unwrap();
    assert_eq!(receipt.preservation, *report);
    let back = s.lib.preview(&format!("claude:{}", receipt.id)).unwrap();
    let codex = s.lib.migrate(&back.key, "codex", &back.version).unwrap();
    let results: Vec<_> = fs::read_to_string(codex.path)
        .unwrap()
        .lines()
        .map(|l| serde_json::from_str::<Value>(l).unwrap()["payload"].take())
        .filter(|p| p["type"] == "function_call_output")
        .collect();
    assert_eq!(
        Value::Array(results),
        json!([
            {"type":"function_call_output","call_id":"b","output":only},
            {"type":"function_call_output","call_id":"a","output":mixed}
        ])
    );

    fs::create_dir(s.root.path().join(".qoder")).unwrap();
    let qoder = batch_result(&mut single_cli(&s, &key, "qoder-cli"));
    assert_eq!(qoder["preservation"]["native_pairs"], 2);
    assert_eq!(qoder["preservation"]["omitted_images"], 3);
    assert_eq!(qoder["preservation"]["images"], 0);
    let content = fs::read_to_string(qoder["path"].as_str().unwrap()).unwrap();
    assert!(!content.contains(png) && !content.contains(gif));
    assert_eq!(content.matches("[Image omitted").count(), 3);
    assert!(content.contains("原文 [Image · image/png]") && content.contains("已完成 ✅"));

    // An image-only change with identical rendered text still changes lineage.
    let previous = || {
        s.lib
            .preview_project(s.root.path(), std::slice::from_ref(&key))
            .unwrap()[0]
            .copies
            .contains_key("claude")
    };
    assert!(previous());
    let raw = fs::read_to_string(&path).unwrap();
    fs::write(&path, raw.replace("AAAAAAP///y", "AAAAAAD///y")).unwrap();
    assert!(!previous());
}

#[test]
fn error_images_keep_text_order_and_orphans_never_become_prompts() {
    let s = Store::new();
    let data = "R0lGODlhAQABAIAAAAAAAP///ywAAAAAAQABAAACAUwAOw==";
    let image =
        json!({"type":"image","source":{"type":"base64","media_type":"image/gif","data":data}});
    let (key,_)=s.add("claude",vec![
        json!({"uuid":"a","cwd":s.root.path(),"type":"user","message":{"content":"test"}}),
        json!({"uuid":"b","parentUuid":"a","type":"assistant","message":{"content":[{"type":"tool_use","id":"x","name":"Read","input":{}}]}}),
        json!({"uuid":"c","parentUuid":"b","type":"user","message":{"content":[
            {"type":"tool_result","tool_use_id":"x","is_error":true,"content":[image,{"type":"text","text":"失败"}]},
            {"type":"tool_result","tool_use_id":"orphan","content":[image,
                {"type":"image","url":"https://example.invalid/NEVER"},
                {"type":"image","source":{"type":"base64","media_type":"image/png","data":"NEVER!"}},
                {"type":"thinking","text":"NEVER"}]}
        ]}}),
    ]);
    let p = s.lib.preview(&key).unwrap();
    let report = &p.preservation["codex"];
    assert_eq!(
        (
            report.native_pairs,
            report.images,
            report.omitted_images,
            report.tool_text
        ),
        (1, 1, 1, 1)
    );
    assert_eq!(p.chat.skipped.other, 3);
    let r = s.lib.migrate(&key, "codex", &p.version).unwrap();
    let content = fs::read_to_string(r.path).unwrap();
    assert_eq!(content.matches(data).count(), 1);
    assert_eq!(content.matches("user_message").count(), 1);
    assert!(content.contains("[Image omitted · image/gif]") && !content.contains("NEVER"));
    let result = content
        .lines()
        .map(|l| serde_json::from_str::<Value>(l).unwrap())
        .find(|v| v["payload"]["type"] == "function_call_output")
        .unwrap();
    assert_eq!(
        result["payload"]["output"],
        json!([
            {"type":"input_text","text":"[Tool error]"},
            {"type":"input_image","image_url":format!("data:image/gif;base64,{data}")},
            {"type":"input_text","text":"失败"}
        ])
    );
}

#[test]
fn image_inspection_uses_the_reviewed_version_and_the_exact_tool_pair() {
    use base64::{engine::general_purpose::STANDARD, Engine};
    use turnraft::ImageStatus::*;
    let s = Store::new();
    let mut original = include_bytes!("../src-tauri/icons/32x32.png").to_vec();
    original.extend_from_slice(b"PRIVATE-TRAILER");
    let payload = STANDARD.encode(&original);
    let block =
        json!({"type":"input_image","image_url":format!("data:image/png;base64,{payload}")});
    let item = |p: Value| json!({"type":"response_item","payload":p});
    let (key,path) = s.add("codex",vec![
        s.meta(),
        item(json!({"type":"message","role":"user","content":[
            {"type":"input_text","text":"Check"},
            {"type":"input_image","image_url":"https://example.invalid/no-fetch"},block]})),
        item(json!({"type":"function_call","call_id":"a","name":"read","arguments":"{}"})),
        item(json!({"type":"function_call_output","call_id":"a","output":[block,{"type":"input_text","text":"Tag"},block]})),
        item(json!({"type":"function_call_output","call_id":"orphan","output":[block]})),
    ]);
    let before = fs::read(&path).unwrap();
    let p = s.lib.preview(&key).unwrap();
    let inspect = |number, to| s.lib.inspect_image(&key, &p.version, number, to, false);
    assert!(!serde_json::to_string(&p).unwrap().contains(&payload));
    let user = inspect(1, None).unwrap();
    assert!(!user.tool && user.preview.is_none());
    assert_eq!(user.status, Original);
    assert_eq!(user.record, 2);
    assert_eq!(inspect(1, Some("opencode")).unwrap().status, Embedded);
    assert_eq!(inspect(2, Some("opencode")).unwrap().status, Attached);
    assert_eq!(inspect(2, Some("qoder-cli")).unwrap().status, Omitted);
    assert_eq!(inspect(3, Some("claude")).unwrap().status, Embedded);
    assert_eq!(inspect(4, Some("claude")).unwrap().status, Omitted);
    for n in [0, 5, usize::MAX] {
        assert!(inspect(n, None).is_err());
    }
    assert!(inspect(1, Some("unknown")).is_err());
    assert!(s
        .lib
        .inspect_image(path.to_str().unwrap(), &p.version, 1, None, true)
        .is_err());
    let reviewed = s
        .lib
        .inspect_image(&key, &p.version, 3, Some("claude"), true)
        .unwrap();
    assert_eq!(
        (reviewed.width, reviewed.height, reviewed.record),
        (32, 32, 4)
    );
    assert!(reviewed.tool);
    let shown = STANDARD
        .decode(
            reviewed
                .preview
                .unwrap()
                .strip_prefix("data:image/png;base64,")
                .unwrap(),
        )
        .unwrap();
    assert!(!shown.windows(15).any(|s| s == b"PRIVATE-TRAILER"));
    assert_eq!(
        image::load_from_memory(&original).unwrap().to_rgba8(),
        image::load_from_memory(&shown).unwrap().to_rgba8()
    );
    assert_eq!(before, fs::read(&path).unwrap());
    let receipt = s.lib.migrate(&key, "claude", &p.version).unwrap();
    assert_eq!(
        fs::read_to_string(receipt.path)
            .unwrap()
            .matches(&payload)
            .count(),
        3
    );
    fs::write(&path, [before, b"\n".to_vec()].concat()).unwrap();
    assert_eq!(inspect(1, None).err().unwrap().to_string(), "stale_image");
}

#[test]
fn inspect_image_cli_only_emits_pixels_with_explicit_json_opt_in() {
    let s = Store::new();
    let (key,_) = s.add("codex",vec![
        s.meta(),item("user","review"),
        json!({"type":"response_item","payload":{"type":"message","role":"user","content":[
            {"type":"input_image","image_url":"data:image/gif;base64,R0lGODlhAQABAIAAAAAAAP///ywAAAAAAQABAAACAUwAOw=="}
        ]}}),
    ]);
    let version = s.lib.preview(&key).unwrap().version;
    let run = |extra: &[&str]| {
        Command::new(env!("CARGO_BIN_EXE_turnraft"))
            .env_clear()
            .env("HOME", s.root.path())
            .env("CODEX_HOME", &s.codex)
            .args(["inspect-image", &key, "1", "--source-version", &version])
            .args(extra)
            .output()
            .unwrap()
    };
    let info = run(&["--json"]);
    assert!(info.status.success());
    let meta: Value = serde_json::from_slice(&info.stdout).unwrap();
    assert_eq!(meta["mime"], "image/gif");
    assert!(meta.get("preview").is_none());
    assert!(!run(&["--include-preview"]).status.success());
    let shown = run(&["--include-preview", "--json"]);
    assert!(shown.status.success());
    let preview: Value = serde_json::from_slice(&shown.stdout).unwrap();
    assert!(preview["preview"]
        .as_str()
        .unwrap()
        .starts_with("data:image/png;base64,iVBOR"));
}

const PRIVATE_PNG: &str =
    "iVBORw0KGgoAAAANSUhEUgAAAAEAAAABCAQAAAC1HAwCAAAAC0lEQVR42mNk+A8AAQUBAScY42YAAAAASUVORK5CYII=";
const PUBLIC_GIF: &str = "R0lGODlhAQABAIAAAAAAAP///ywAAAAAAQABAAACAUwAOw==";

fn screenshots(s: &Store) -> (String, PathBuf) {
    let png =
        json!({"type":"input_image","image_url":format!("data:image/png;base64,{PRIVATE_PNG}")});
    let gif =
        json!({"type":"input_image","image_url":format!("data:image/gif;base64,{PUBLIC_GIF}")});
    s.add("codex", vec![
        s.meta(), item("user","show"),
        json!({"type":"response_item","payload":{"type":"message","role":"user","content":[png]}}),
        json!({"type":"response_item","payload":{"type":"function_call","name":"read","call_id":"read1","arguments":"{}"}}),
        json!({"type":"response_item","payload":{"type":"function_call_output","call_id":"read1","output":[
            {"type":"input_text","text":"前"},gif,png,{"type":"input_text","text":"后"}]}}),
        item("assistant","done")
    ])
}

#[test]
fn image_selection_is_bound_to_review_and_separate_from_full_receipts() {
    let s = Store::new();
    let (key, path) = screenshots(&s);
    let bytes = fs::read(&path).unwrap();
    let cmd = || single_cli(&s, &key, "claude");
    let plan = batch_result(cmd().args(["--dry-run", "--exclude-image", "3,1"]));
    assert_eq!(plan["review"]["options"]["exclude_image"], json!([1, 3]));
    let all = batch_result(cmd().args(["--dry-run", "--exclude-all-images"]));
    let numbered = batch_result(cmd().args(["--dry-run", "--exclude-image", "1,2,3"]));
    assert_ne!(all["review"]["token"], numbered["review"]["token"]);
    let token = plan["review"]["token"].as_str().unwrap();
    let report = &plan["review"]["preservation"];
    assert_eq!(report["images"], 1);
    assert_eq!(report["excluded_images"], 2);
    assert_eq!(report["omitted_images"], 0);
    assert_eq!(report["native_pairs"], 1);
    for bad in ["0", "4", "1,1"] {
        assert!(!cmd()
            .args(["--dry-run", "--exclude-image", bad])
            .output()
            .unwrap()
            .status
            .success());
    }
    for args in [
        vec!["--exclude-image", "1,3"],
        vec!["--review", token],
        vec!["--review", token, "--exclude-image", "1,2"],
        vec!["--review", token, "--exclude-all-images"],
    ] {
        assert!(!cmd().args(args).output().unwrap().status.success());
    }
    assert!(!s.claude.join("projects").exists());
    let written = batch_result(cmd().args(["--review", token, "--exclude-image", "1,3"]));
    assert_eq!(&written["preservation"], report);
    let body = fs::read_to_string(written["path"].as_str().unwrap()).unwrap();
    assert!(!body.contains(PRIVATE_PNG));
    for expected in [PUBLIC_GIF, "[Image excluded]", "前", "后", "read1"] {
        assert!(body.contains(expected), "{expected}");
    }
    let check = || batch_result(cmd().args(["--dry-run", "--exclude-image", "1,3"]));
    let id = &written["id"];
    assert_eq!(&check()["review"]["previous"]["id"], id);
    let reverse = format!("claude:{}", id.as_str().unwrap());
    assert_eq!(
        batch_result(single_cli(&s, &reverse, "codex").arg("--if-new"))["created"],
        false
    );
    let full = batch_result(cmd().arg("--if-new"));
    assert_eq!(full["created"], true);
    assert_eq!(full["preservation"]["images"], 3);
    assert_eq!(&check()["review"]["previous"]["id"], id);
    assert_eq!(fs::read(path).unwrap(), bytes);
}

#[test]
fn image_selection_rejects_mismatched_batch_rows_and_stale_source() {
    use std::collections::HashMap;
    let s = Store::new();
    let (key, path) = screenshots(&s);
    let (other, _) = s.sample();
    let version = s.lib.preview(&key).unwrap().version;
    let review = s
        .lib
        .review_excluding(&key, "claude", &version, &[2])
        .unwrap();
    let items = [turnraft::Selection {
        key: key.clone(),
        version: review.token,
    }];
    let copy = |map| {
        s.lib
            .copy_project_excluding(s.root.path(), "claude", &items, &HashMap::new(), &map)
    };
    assert!(copy(HashMap::from([(other, vec![2])])).is_err());
    assert!(copy(HashMap::new()).unwrap()[0].error.is_some());
    assert!(copy(HashMap::from([(key.clone(), vec![1])])).unwrap()[0]
        .error
        .is_some());
    assert!(!s.claude.join("projects").exists());
    let valid = HashMap::from([(key, vec![2])]);
    let bytes = fs::read_to_string(&path).unwrap();
    fs::write(&path, bytes.replace("done", "later")).unwrap();
    assert!(copy(valid.clone()).unwrap()[0].error.is_some());
    fs::write(&path, bytes).unwrap();
    let out = copy(valid).unwrap();
    let receipt = out[0].receipt.as_ref().unwrap();
    let body = fs::read_to_string(&receipt.path).unwrap();
    assert_eq!(body.matches(PRIVATE_PNG).count(), 2);
    assert!(!body.contains(PUBLIC_GIF));
}

#[test]
fn image_free_project_deduplicates_per_selection_and_keeps_plain_chats() {
    let s = Store::new();
    let (key, _) = screenshots(&s);
    s.sample();
    let batch = || batch_result(batch_command(&s).arg("--exclude-all-images"));
    let first = batch();
    let rows = first["results"].as_array().unwrap();
    assert_eq!(rows.len(), 2);
    let r = &rows.iter().find(|r| r["key"] == key).unwrap()["receipt"];
    assert_eq!(r["preservation"]["excluded_images"], 3);
    assert_eq!(r["preservation"]["images"], 0);
    let content = fs::read_to_string(r["path"].as_str().unwrap()).unwrap();
    assert!(!content.contains("base64"));
    assert_eq!(content.matches("[Image excluded]").count(), 2);
    assert_eq!(batch()["results"], json!([]));
    assert_eq!(
        batch_result(single_cli(&s, &key, "claude").args(["--if-new", "--exclude-all-images"]))
            ["created"],
        false
    );
    assert_eq!(batch_result(batch_command(&s).arg("--dry-run"))["ready"], 1);
}

#[test]
fn direct_copy_can_keep_images_lost_on_an_indirect_route() {
    let s = Store::new();
    let (key, _) = screenshots(&s);
    fs::create_dir(s.root.path().join(".qoder")).unwrap();
    let hop = batch_result(&mut single_cli(&s, &key, "qoder-cli"));
    let via = format!("qoder-cli:{}", hop["id"].as_str().unwrap());
    let old = batch_result(&mut single_cli(&s, &via, "claude"));
    assert_eq!(old["preservation"]["images"], 0);
    let check = batch_result(single_cli(&s, &key, "claude").arg("--dry-run"));
    assert_eq!(
        check["review"]["gain"],
        json!({"native_pairs":0,"images":3})
    );
    let filtered =
        batch_result(single_cli(&s, &key, "claude").args(["--dry-run", "--exclude-image", "1"]));
    assert!(filtered["review"].get("gain").is_none());
    // Simulate an existing 0.63 journal. Reading it must neither add the
    // acceleration table nor lose the difference discovered by full review.
    let journal = s.root.path().join(".turnraft/copies.sqlite");
    rusqlite::Connection::open(&journal)
        .unwrap()
        .execute_batch("DROP TABLE coverage")
        .unwrap();
    let old_journal = fs::read(&journal).unwrap();
    let batch = batch_result(batch_command(&s).arg("--dry-run"));
    assert_eq!(fs::read(&journal).unwrap(), old_journal);
    assert_eq!(batch["ready"], 0);
    let improvement = &batch["items"][0]["improvements"]["claude"];
    assert_eq!(
        batch_result(single_cli(&s, &key, "claude").arg("--dry-run")),
        check
    );
    // The CLI adds the exact write policy to the shared review. A project
    // row's source token alone must not authorize a separate CLI write.
    let mut common = check["review"].clone();
    let fields = common.as_object_mut().unwrap();
    fields.remove("options");
    fields.remove("to");
    assert_ne!(common["token"], improvement["token"]);
    common["token"] = improvement["token"].clone();
    assert_eq!(&common, improvement);
    assert!(!single_cli(&s, &key, "claude")
        .args(["--review", improvement["token"].as_str().unwrap()])
        .output()
        .unwrap()
        .status
        .success());
    assert_eq!(fs::read(&journal).unwrap(), old_journal);
    assert!(!batch.to_string().contains(PRIVATE_PNG));
    assert_eq!(batch_result(&mut batch_command(&s))["results"], json!([]));
    let repeat = batch_result(batch_command(&s).arg("--copy-again"));
    assert_eq!(repeat["results"][0]["receipt"]["preservation"]["images"], 3);
    assert!(batch_result(batch_command(&s).arg("--dry-run"))["items"][0]
        .get("improvements")
        .is_none());
}

#[test]
fn improved_only_selects_verified_gains_once_without_copying_fresh_or_flagged_chats() {
    let s = Store::new();
    fs::create_dir(s.root.path().join(".qoder")).unwrap();
    let indirect = |flagged| {
        let (key, path) = screenshots(&s);
        if flagged {
            let raw = fs::read_to_string(&path).unwrap();
            fs::write(path, raw.replace("show", "API_KEY=private-marker-87")).unwrap();
        }
        let hop = batch_result(&mut single_cli(&s, &key, "qoder-cli"));
        let via = format!("qoder-cli:{}", hop["id"].as_str().unwrap());
        let old = batch_result(&mut single_cli(&s, &via, "claude"));
        (key, PathBuf::from(old["path"].as_str().unwrap()))
    };
    let (eligible, original) = indirect(false);
    let (flagged, _) = indirect(true);
    let (continued, changed) = indirect(false);
    let (gone, missing) = indirect(false);
    let (fresh, _) = screenshots(&s);
    let (complete, _) = screenshots(&s);
    batch_result(&mut single_cli(&s, &complete, "claude"));
    let before = fs::read(&original).unwrap();
    let edited = fs::read_to_string(&changed)
        .unwrap()
        .replace("show", "edited in Claude");
    fs::write(&changed, &edited).unwrap();
    fs::remove_file(&missing).unwrap();

    let run = |args: &[&str]| batch_result(batch_command(&s).arg("--improved-only").args(args));
    let preview = run(&["--dry-run"]);
    assert_eq!(preview["ready"], 1);
    assert_eq!(preview["selected"], json!([eligible]));
    assert_eq!(preview["sensitive"], json!([flagged]));
    assert_eq!(preview["skipped"], json!([fresh]));
    for key in [&continued, &gone, &complete] {
        assert!(preview["previous"][key].is_string());
    }
    assert!(!preview.to_string().contains("private-marker-87"));
    assert_eq!(run(&["--only", &fresh])["results"], json!([]));
    for flag in ["--copy-again", "--hide-sensitive", "--exclude-all-images"] {
        let conflict = batch_command(&s)
            .args(["--improved-only", flag])
            .output()
            .unwrap();
        assert_eq!(conflict.status.code(), Some(2));
    }

    let written = run(&["--review", preview["review"]["token"].as_str().unwrap()]);
    let rows = written["results"].as_array().unwrap();
    assert_eq!(rows.len(), 1);
    assert_eq!(rows[0]["key"], eligible);
    assert_eq!(rows[0]["receipt"]["preservation"]["images"], 3);
    assert_eq!(run(&[])["results"], json!([]));
    assert_eq!(run(&["--dry-run"])["selected"], json!([]));
    assert_eq!(fs::read(original).unwrap(), before);
    assert_eq!(fs::read_to_string(changed).unwrap(), edited);
    assert!(!missing.exists());
    assert_eq!(
        batch_result(batch_command(&s).arg("--dry-run"))["selected"],
        json!([fresh])
    );
}

fn project_token(s: &Store, flags: &[&str]) -> String {
    let plan = batch_result(batch_command(s).args(flags).arg("--dry-run"));
    plan["review"]["token"].as_str().unwrap().to_string()
}

fn reject_project(s: &Store, flags: &[&str], token: &str) {
    let result = batch_command(s)
        .args(flags)
        .args(["--review", token])
        .output()
        .unwrap();
    assert!(!result.status.success());
    assert!(String::from_utf8_lossy(&result.stderr).contains("Project preview expired"));
    assert!(result.stdout.is_empty());
}

#[test]
fn project_review_binds_membership_scope_options_and_versions_before_any_writes() {
    let s = Store::new();
    let (a, path) = s.sample();
    let one = project_token(&s, &[]);
    let (b, _) = s.sample();
    reject_project(&s, &[], &one);
    let two = project_token(&s, &[]);
    for option in [
        "--hide-sensitive",
        "--exclude-all-images",
        "--skip-sensitive",
        "--copy-again",
        "--improved-only",
    ] {
        reject_project(&s, &[option], &two);
    }
    let scoped = ["--only", &a, "--only", &b];
    reject_project(&s, &scoped, &two);
    let token = project_token(&s, &scoped);
    assert_eq!(token, project_token(&s, &["--only", &b, "--only", &a]));
    let before = fs::read(&path).unwrap();
    fs::write(&path, [before.clone(), b"\n".to_vec()].concat()).unwrap();
    reject_project(&s, &scoped, &token);
    fs::write(&path, before).unwrap();
    let other = s.root.path().join("other");
    fs::create_dir(&other).unwrap();
    let redirected = batch_command(&s)
        .env("CLAUDE_CONFIG_DIR", &other)
        .args(["--review", &two])
        .output()
        .unwrap();
    assert!(!redirected.status.success());
    assert!(!other.join("projects").exists());
    assert!(!s.root.path().join(".turnraft").exists());
    assert!(!s.claude.join("projects").exists());
    let (c, _) = s.sample();
    let result = batch_result(batch_command(&s).args(scoped).args(["--review", &token]));
    assert_eq!(result["results"].as_array().unwrap().len(), 2);
    assert_eq!(
        batch_result(batch_command(&s).arg("--dry-run"))["selected"],
        json!([c])
    );
    reject_project(&s, &scoped, &token);
    assert_eq!(s.lib.list_for(Some("claude")).sessions.len(), 2);
}

#[test]
fn reviewed_repeats_track_destination_edits_before_and_after_selection() {
    let s = Store::new();
    let (key, _) = s.sample();
    let old = batch_result(&mut batch_command(&s));
    let file = PathBuf::from(old["results"][0]["receipt"]["path"].as_str().unwrap());
    let original = fs::read_to_string(&file).unwrap();
    let (fresh, _) = s.sample();
    let flags = ["--copy-again"];
    let token = project_token(&s, &flags);
    let first = original.replace("second", "first edit");
    assert_ne!(first, original);
    fs::write(&file, &first).unwrap();
    reject_project(&s, &flags, &token);
    let changed = project_token(&s, &flags);
    let later = first.replace("first edit", "later edit");
    fs::write(&file, &later).unwrap();
    reject_project(&s, &flags, &changed);
    assert_eq!(
        batch_result(batch_command(&s).arg("--dry-run"))["selected"],
        json!([fresh])
    );
    let reviewed = project_token(&s, &flags);
    let written = batch_result(batch_command(&s).args(flags).args(["--review", &reviewed]));
    assert_eq!(written["results"].as_array().unwrap().len(), 2);
    assert!(written["results"]
        .as_array()
        .unwrap()
        .iter()
        .any(|r| r["key"] == key));
    assert_eq!(fs::read_to_string(file).unwrap(), later);
}

#[test]
fn desktop_repeat_review_rechecks_the_exact_older_copy() {
    let s = Store::new();
    let (key, _) = s.sample();
    let plan = s.lib.preview(&key).unwrap();
    let old = s.lib.migrate(&key, "claude", &plan.version).unwrap();
    let mut items = [turnraft::Selection {
        key: key.clone(),
        version: plan.version,
    }];
    let project = s.root.path();
    let reviews = s
        .lib
        .review_project_repeats(project, "claude", &items)
        .unwrap();
    assert_eq!(reviews[&key].previous.as_ref().unwrap().status, "unchanged");
    let repeats = std::collections::HashMap::from([(key.clone(), old.id)]);
    let text = fs::read_to_string(&old.path)
        .unwrap()
        .replace("second", "new private reply");
    fs::write(&old.path, &text).unwrap();
    let updated = s
        .lib
        .review_project_repeats(project, "claude", &items)
        .unwrap();
    assert_eq!(updated[&key].previous.as_ref().unwrap().status, "changed");
    assert!(!serde_json::to_string(&updated)
        .unwrap()
        .contains("new private reply"));
    items[0].version = format!("review:{}", reviews[&key].token);
    let stale = s
        .lib
        .copy_reviewed_project(project, "claude", &items, &repeats)
        .unwrap();
    assert!(stale[0].error.as_deref().unwrap().contains("expired"));
    items[0].version = format!("review:{}", updated[&key].token);
    let result = s
        .lib
        .copy_reviewed_project(project, "claude", &items, &repeats)
        .unwrap();
    assert!(result[0].receipt.is_some());
    assert_eq!(fs::read_to_string(old.path).unwrap(), text);
}

#[test]
fn project_review_preserves_filters_and_ignores_changes_outside_the_write_set() {
    for flag in [
        "--hide-sensitive",
        "--skip-sensitive",
        "--exclude-all-images",
    ] {
        let s = Store::new();
        screenshots(&s);
        let (risky, path) = s.add(
            "codex",
            vec![
                s.meta(),
                item("user", "API_KEY=private-marker-87"),
                item("assistant", "public reply"),
            ],
        );
        let token = project_token(&s, &[flag]);
        reject_project(&s, &[], &token);
        if flag == "--skip-sensitive" {
            let updated = fs::read_to_string(&path)
                .unwrap()
                .replace("public reply", "another reply");
            fs::write(path, updated).unwrap();
        }
        let written = batch_result(batch_command(&s).args([flag, "--review", &token]));
        let rows = written["results"].as_array().unwrap();
        assert_eq!(rows.len(), if flag == "--skip-sensitive" { 1 } else { 2 });
        for row in rows {
            let receipt = &row["receipt"];
            let text = fs::read_to_string(receipt["path"].as_str().unwrap()).unwrap();
            if flag == "--exclude-all-images" {
                assert!(!text.contains("base64"));
            } else {
                assert!(!text.contains("private-marker-87"));
            }
            if row["key"] == risky && flag == "--hide-sensitive" {
                assert_eq!(receipt["preservation"]["hidden_records"], 1);
            }
        }
    }
}

#[test]
fn complete_inner_batch_keeps_parallel_images_without_moving_interrupted_records() {
    let s = Store::new();
    let png = "iVBORw0KGgoAAAANSUhEUgAAAAEAAAABCAQAAAC1HAwCAAAAC0lEQVR42mNk+A8AAQUBAScY42YAAAAASUVORK5CYII=";
    let call = |id: &str| json!({"type":"response_item","payload":{"type":"function_call","call_id":id,"name":"Read","arguments":"{}"}});
    let result = |id: &str| json!({"type":"response_item","payload":{"type":"function_call_output","call_id":id,"output":[{"type":"input_text","text":id},{"type":"input_image","image_url":format!("data:image/png;base64,{png}")}]}});
    let (key, path) = s.add(
        "codex",
        vec![
            s.meta(),
            item("user", "start"),
            call("private_a"),
            call("b"),
            call("c"),
            result("c"),
            result("b"),
            item("assistant", "progress"),
            result("private_a"),
            item("assistant", "done"),
        ],
    );
    let source = fs::read(&path).unwrap();
    let p = s.lib.preview(&key).unwrap();
    let report = &p.preservation["claude"];
    assert_eq!(
        (
            report.native_pairs,
            report.tool_text,
            report.images,
            report.omitted_images
        ),
        (2, 2, 2, 1)
    );
    assert_eq!(
        serde_json::to_value(&report.tool_text_reasons).unwrap(),
        json!({"interrupted":{"count":2,"first_index":1}})
    );
    let out = Command::new(env!("CARGO_BIN_EXE_turnraft"))
        .env_clear()
        .env("HOME", s.root.path())
        .env("CODEX_HOME", &s.codex)
        .env("CLAUDE_CONFIG_DIR", &s.claude)
        .args(["copy", &key, "--to", "claude", "--dry-run"])
        .output()
        .unwrap();
    assert!(out.status.success());
    let summary = String::from_utf8(out.stdout).unwrap();
    assert!(
        summary.contains("interrupted tool batch (2, first record #2)"),
        "{summary}"
    );
    assert!(!summary.contains("private_a") && !summary.contains(png));
    let receipt = s.lib.migrate(&key, "claude", &p.version).unwrap();
    assert_eq!(receipt.preservation, *report);
    let back = s.lib.preview(&format!("claude:{}", receipt.id)).unwrap();
    assert_eq!(back.preservation["codex"].native_pairs, 2);
    assert_eq!(back.preservation["codex"].images, 2);
    assert!(back.preservation["codex"].tool_text_reasons.is_empty());
    let dest = s.lib.migrate(&back.key, "codex", &back.version).unwrap();
    let output = fs::read_to_string(dest.path).unwrap();
    let ids: Vec<_> = output
        .lines()
        .map(|line| serde_json::from_str::<Value>(line).unwrap()["payload"]["call_id"].take())
        .filter(|v| !v.is_null())
        .collect();
    assert_eq!(ids, ["b", "c", "c", "b"]);
    assert_eq!(output.matches(png).count(), 2);
    // Codex also mirrors messages as UI events. Check logical records once.
    let roundtrip = s.lib.preview(&format!("codex:{}", dest.id)).unwrap();
    let output = serde_json::to_string(&roundtrip.chat.messages).unwrap();
    assert_eq!(output.matches("Turnraft history").count(), 2);
    let progress = output.find("progress").unwrap();
    assert!(
        output.find("Turnraft history").unwrap() < progress
            && output.rfind("Turnraft history").unwrap() > progress
    );
    assert_eq!(source, fs::read(&path).unwrap());
}

#[test]
fn remapped_tools_respect_review_image_selection_and_credential_boundaries() {
    let s = Store::new();
    let call = |id: &str, args: &str| json!({"type":"response_item","payload":{"type":"function_call","name":"Read","call_id":id,"arguments":args}});
    let result = |id: &str, output: Value| json!({"type":"response_item","payload":{"type":"function_call_output","call_id":id,"output":output}});
    let png = "iVBORw0KGgoAAAANSUhEUgAAAAEAAAABCAQAAAC1HAwCAAAAC0lEQVR42mNk+A8AAQUBAScY42YAAAAASUVORK5CYII=";
    let image = json!({"type":"input_image","image_url":format!("data:image/png;base64,{png}")});
    let (key, source) = s.add(
        "codex",
        vec![
            s.meta(),
            item("user", "one"),
            call("same", "{}"),
            result("same", json!("prior-marker")),
            item("user", "two"),
            call("same", r#"{"api_key":"secret-marker"}"#),
            result(
                "same",
                json!([image,{"type":"input_text","text":"linked-marker"}]),
            ),
            call("local:example", "{}"),
            result("local:example", json!("independent")),
            item("assistant", "done"),
        ],
    );
    let original = fs::read(&source).unwrap();
    let p = s.lib.preview(&key).unwrap();
    let report = &p.preservation["claude"];
    assert_eq!(
        (
            report.native_pairs,
            report.images,
            report.tool_id_changes.len()
        ),
        (3, 1, 2)
    );
    assert_eq!(
        s.lib
            .inspect_image(&key, &p.version, 1, Some("claude"), false)
            .unwrap()
            .status,
        turnraft::ImageStatus::Embedded
    );
    let full = s.lib.review_copy(&p, "claude").unwrap();
    let excluded = s
        .lib
        .review_excluding(&key, "claude", &p.version, &[1])
        .unwrap();
    assert_eq!(
        excluded.preservation.tool_id_changes,
        report.tool_id_changes
    );
    assert_eq!(excluded.preservation.excluded_images, 1);
    assert!(s
        .lib
        .copy_excluding(&key, "claude", &full.token, &[1])
        .is_err());
    let hidden = s
        .lib
        .review_filtered(&key, "claude", &p.version, &[], true)
        .unwrap();
    assert_eq!(hidden.preservation.hidden_records, 4);
    assert_eq!(hidden.preservation.native_pairs, 1);
    assert_eq!(
        serde_json::to_value(&hidden.preservation.tool_id_changes).unwrap(),
        json!({"non_portable":{"count":1,"first_index":6}})
    );
    let receipt = s
        .lib
        .copy_filtered(&key, "claude", &hidden.token, &[], true)
        .unwrap();
    assert_eq!(receipt.preservation, hidden.preservation);
    let written = fs::read_to_string(receipt.path).unwrap();
    assert!(written.contains("independent"));
    for marker in [
        "prior-marker",
        "secret-marker",
        "linked-marker",
        png,
        "local:example",
    ] {
        assert!(!written.contains(marker));
    }
    let cli = Command::new(env!("CARGO_BIN_EXE_turnraft"))
        .env_clear()
        .env("HOME", s.root.path())
        .env("CODEX_HOME", &s.codex)
        .env("CLAUDE_CONFIG_DIR", &s.claude)
        .args(["copy", &key, "--to", "claude", "--dry-run"])
        .output()
        .unwrap();
    assert!(cli.status.success());
    let summary = String::from_utf8(cli.stdout).unwrap();
    assert!(summary.contains("ID reused across turns (1, first record #5)"));
    assert!(summary.contains("non-portable ID (1, first record #7)"));
    assert!(!summary.contains("secret-marker") && !summary.contains("local:example"));
    assert_eq!(fs::read(source).unwrap(), original);
}

#[test]
fn destination_check_separates_extension_changed_output_and_changed_image_without_source() {
    use turnraft::CopyStatus::*;
    let s = Store::new();
    let png = "iVBORw0KGgoAAAANSUhEUgAAAAEAAAABCAQAAAC1HAwCAAAAC0lEQVR42mNk+A8AAQUBAScY42YAAAAASUVORK5CYII=";
    let (key,source)=s.add("codex",vec![
        s.meta(),item("user","sample-private"),
        json!({"type":"response_item","payload":{"type":"function_call","call_id":"id-1","arguments":"{}","name":"Read"}}),
        json!({"type":"response_item","payload":{"type":"function_call_output","call_id":"id-1","output":[
            {"type":"input_text","text":"output-private"},
            {"type":"input_image","image_url":format!("data:image/png;base64,{png}")}]}}),
        item("assistant","answer-private")
    ]);
    let excluded = s.lib.preview_excluding(&key, &[1]).unwrap();
    let review = s.lib.review_copy(&excluded, "claude").unwrap();
    let filtered = s
        .lib
        .copy_excluding(&key, "claude", &review.token, &[1])
        .unwrap();
    let receipt = s.lib.migrate(&key, "claude", &excluded.version).unwrap();
    let dest = format!("claude:{}", receipt.id);
    let check = || {
        s.lib
            .check_copies(std::slice::from_ref(&dest))
            .unwrap()
            .pop()
            .unwrap()
    };
    let reports = s
        .lib
        .check_copies(&[
            dest.clone(),
            key,
            format!("claude:{}", filtered.id),
            "codex:unknown".into(),
        ])
        .unwrap();
    assert_eq!(
        reports.iter().map(|c| c.status).collect::<Vec<_>>(),
        [Match, NoReceipt, Match, Unavailable]
    );
    assert_eq!(reports[2].saved.unwrap().images, 0);
    let summary = serde_json::to_string(&reports).unwrap();
    for sensitive in [
        "sample-private",
        "output-private",
        "answer-private",
        png,
        "id-1",
        &receipt.id,
        "sha",
        "hash",
    ] {
        assert!(!summary.contains(sensitive), "{sensitive}");
    }
    let saved = reports[0].saved.unwrap();
    assert_eq!(
        (
            saved.records,
            saved.messages,
            saved.calls,
            saved.results,
            saved.images
        ),
        (4, 2, 1, 1, 1)
    );
    fs::remove_file(source).unwrap();
    let original = fs::read_to_string(&receipt.path).unwrap();
    let mut rows: Vec<Value> = original
        .lines()
        .map(|line| serde_json::from_str(line).unwrap())
        .collect();
    rows[0]["timestamp"] = json!("2025-12-12T12:12:12.000Z");
    let write = |rows: &[Value]| {
        fs::write(
            &receipt.path,
            rows.iter()
                .map(Value::to_string)
                .collect::<Vec<_>>()
                .join("\n"),
        )
        .unwrap()
    };
    write(&rows);
    assert_eq!(check().status, Match);
    let parent = rows.last().unwrap()["uuid"].clone();
    rows.push(json!({"type":"user","cwd":s.root.path(),"parentUuid":parent,"uuid":"next","message":{"content":"new prompt"}}));
    write(&rows);
    let extended = check();
    assert_eq!(extended.status, Extended);
    assert_eq!(extended.added.unwrap().messages, 1);
    assert_eq!(extended.current.unwrap().records, 5);
    let before = fs::read_to_string(&receipt.path).unwrap();
    for (from, to, group) in [
        ("answer-private", "edited", "messages"),
        ("Read", "Write", "calls"),
        ("output-private", "new output", "results"),
        (png, "iVBORw0KGgo=", "images"),
    ] {
        let edited = before.replace(from, to);
        fs::write(&receipt.path, &edited).unwrap();
        let report = check();
        assert_eq!(report.status, Changed, "{group}");
        assert_eq!(report.differences, [group]);
        assert!(report.added.is_none());
        assert_eq!(fs::read_to_string(&receipt.path).unwrap(), edited);
    }
    write(&rows[..3]);
    assert_eq!(check().status, Shorter);
    fs::remove_file(&receipt.path).unwrap();
    assert_eq!(check().status, Unavailable);
}

#[test]
fn copy_check_cli_is_private_read_only_and_compatible_with_old_journals() {
    let s = Store::new();
    let (key, _) = s.sample();
    let journal = s.root.path().join(".turnraft/copies.sqlite");
    let run = |keys: &[&str], args: &[&str]| {
        Command::new(env!("CARGO_BIN_EXE_turnraft"))
            .env_clear()
            .env("HOME", s.root.path())
            .env("CODEX_HOME", &s.codex)
            .env("CLAUDE_CONFIG_DIR", &s.claude)
            .arg("copy-check")
            .args(keys)
            .args(args)
            .output()
            .unwrap()
    };
    let unknown = run(&[&key], &["--json", "--require-intact"]);
    assert!(!unknown.status.success());
    assert_eq!(
        serde_json::from_slice::<Value>(&unknown.stdout).unwrap()[0]["status"],
        "no_receipt"
    );
    assert!(!journal.exists());
    let receipt = batch_result(&mut single_cli(&s, &key, "claude"));
    let dest = format!("claude:{}", receipt["id"].as_str().unwrap());
    let path = PathBuf::from(receipt["path"].as_str().unwrap());
    let copy = fs::read(&path).unwrap();
    let db = fs::read(&journal).unwrap();
    let result = run(&[&dest], &["--json", "--require-intact"]);
    assert!(result.status.success());
    let check = serde_json::from_slice::<Value>(&result.stdout).unwrap();
    assert_eq!(check[0]["status"], "match");
    assert_eq!(check[0]["legacy"], false);
    assert!(!String::from_utf8(result.stdout).unwrap().contains(&dest));
    assert_eq!(fs::read(&journal).unwrap(), db);
    assert_eq!(fs::read(&path).unwrap(), copy);
    let sql = rusqlite::Connection::open(&journal).unwrap();
    sql.execute_batch("UPDATE copy_checks SET snapshot=x'ff'")
        .unwrap();
    let corrupt = run(&[&dest], &["--json", "--require-intact"]);
    assert!(!corrupt.status.success());
    assert_eq!(
        serde_json::from_slice::<Value>(&corrupt.stdout).unwrap()[0]["status"],
        "unavailable"
    );
    sql.execute_batch("DROP TABLE copy_checks").unwrap();
    drop(sql);
    let db = fs::read(&journal).unwrap();
    let legacy = run(&[&dest, &key], &["--json"]);
    let report = serde_json::from_slice::<Value>(&legacy.stdout).unwrap();
    assert_eq!(report[0]["status"], "match");
    assert_eq!(report[0]["legacy"], true);
    assert_eq!(report[1]["status"], "no_receipt");
    let edited = String::from_utf8(copy)
        .unwrap()
        .replace("第一段", "altered");
    fs::write(path, edited).unwrap();
    let legacy = run(&[&dest], &["--json"]);
    assert_eq!(
        serde_json::from_slice::<Value>(&legacy.stdout).unwrap()[0]["status"],
        "no_receipt"
    );
    assert_eq!(fs::read(journal).unwrap(), db);
}

#[test]
fn codex_completion_errors_follow_the_exact_call_and_survive_returning_with_images() {
    let s = Store::new();
    let gif = "R0lGODlhAQABAIAAAAAAAP///ywAAAAAAQABAAACAUwAOw==";
    let call = |id, name| json!({"type":"response_item","payload":{"type":"function_call","name":name,"call_id":id,"arguments":"{}","internal_chat_message_metadata_passthrough":{"turn_id":"one"}}});
    let result = |id, output: Value| json!({"type":"response_item","payload":{"type":"function_call_output","call_id":id,"output":output,"internal_chat_message_metadata_passthrough":{"turn_id":"one"}}});
    let finished = |item: Value| json!({"type":"event_msg","payload":{"type":"item_completed","turn_id":"one","item":item}});
    let (key,path)=s.add("codex",vec![
        s.meta(), item("user","Check"),
        call("cmd","exec_command"),call("mcp","mcp__books__inspect"),call("ok","exec_command"),
        finished(json!({"type":"McpToolCall","id":"mcp","server":"books","tool":"inspect","status":"failed","result":{"isError":true,"_meta":{"private":"opaque-marker"}}})),
        finished(json!({"type":"CommandExecution","id":"ok","status":"completed","exit_code":0})),
        result("ok",json!("[Tool error]\nthis is literal output")),
        result("mcp",json!([{"type":"input_text","text":"before"},{"type":"input_image","image_url":format!("data:image/gif;base64,{gif}")},{"type":"input_text","text":"after"}])),
        result("cmd",json!("exit 7")),
        finished(json!({"type":"CommandExecution","id":"cmd","exit_code":7,"aggregated_output":"opaque-marker"})),
        item("assistant","Done")
    ]);
    let before = fs::read(&path).unwrap();
    let preview = s.lib.preview(&key).unwrap();
    let check = |p: &turnraft::Preview| {
        let msgs = &p.chat.messages;
        assert_eq!(msgs.len(), 8);
        for (i, error) in [(4, false), (5, true), (6, true)] {
            assert_eq!(
                serde_json::to_value(&msgs[i]).unwrap()["detail"]["error"],
                error,
                "record {i}"
            );
        }
        assert_eq!(msgs[4].text, "[Tool error]\nthis is literal output");
        assert_eq!(msgs[5].text, "before\n[Image · image/gif]\nafter");
        assert_eq!(msgs[6].text, "exit 7");
        assert!(!serde_json::to_string(p).unwrap().contains("opaque-marker"));
    };
    check(&preview);
    let mut source = key;
    for target in ["claude", "codex", "claude", "codex"] {
        let plan = s.lib.preview(&source).unwrap();
        let report = serde_json::to_value(&plan.preservation[target]).unwrap();
        let category = if target == "codex" {
            "codex_marker"
        } else {
            "flag"
        };
        assert_eq!(
            report["tool_failures"][category],
            json!({"count":2,"first_index":5})
        );
        let receipt = s.lib.migrate(&source, target, &plan.version).unwrap();
        let raw = fs::read_to_string(receipt.path).unwrap();
        assert!(!raw.contains("opaque-marker"));
        assert_eq!(raw.matches(gif).count(), 1);
        if target == "codex" {
            assert_eq!(raw.matches("[Tool error]").count(), 3);
        }
        source = format!("{target}:{}", receipt.id);
        check(&s.lib.preview(&source).unwrap());
    }
    assert_eq!(fs::read(path).unwrap(), before);
}

#[test]
fn codex_completion_status_never_crosses_turns_or_overrides_explicit_success() {
    let s = Store::new();
    let call = |id, name| json!({"type":"response_item","payload":{"type":"function_call","call_id":id,"name":name,"arguments":"{}","turn_id":"A"}});
    let output = |id| json!({"type":"response_item","payload":{"type":"function_call_output","call_id":id,"output":"Process exited with code 8"}});
    let failure = |id, turn| json!({"type":"event_msg","payload":{"type":"exec_command_end","turn_id":turn,"call_id":id,"exit_code":1}});
    let mut ok = output("ok");
    ok["payload"]["is_error"] = json!(false);
    let (key,_)=s.add("codex",vec![
        s.meta(),item("user","first"),call("run","exec_command"),failure("run","A"),output("run"),
        item("user","second"),call("run","exec_command"),output("run"),
        call("other","exec_command"),failure("other","B"),output("other"),
        call("ok","exec_command"),failure("ok","A"),ok,
        call("mismatch","Read"),failure("mismatch","A"),output("mismatch"),
        call("double","exec_command"),failure("double","A"),output("double"),output("double"),
        call("lookup","mcp__books__lookup"),json!({"type":"event_msg","payload":{"type":"mcp_tool_call_end","call_id":"lookup","invocation":{"server":"other","tool":"lookup"},"result":{"Err":"opaque-marker"}}}),output("lookup"),
        call("legacy","mcp__books__lookup"),json!({"type":"event_msg","payload":{"type":"mcp_tool_call_end","call_id":"legacy","invocation":{"server":"books","tool":"lookup"},"result":{"Ok":{"isError":true}}}}),output("legacy"),
        item("assistant","Done")
    ]);
    let plan = s.lib.preview(&key).unwrap();
    let errors = plan
        .chat
        .messages
        .iter()
        .filter_map(|m| match &m.detail {
            Some(turnraft::Detail::Result { error, .. }) => Some(*error),
            _ => None,
        })
        .collect::<Vec<_>>();
    assert_eq!(
        errors,
        [true, false, false, false, false, false, false, false, true]
    );
}

#[test]
fn claude_failed_image_only_results_stay_visible_without_duplicating_notes() {
    let s = Store::new();
    let gif = "R0lGODlhAQABAIAAAAAAAP///ywAAAAAAQABAAACAUwAOw==";
    let image = json!({"type":"input_image","image_url":format!("data:image/gif;base64,{gif}")});
    let note = "[Turnraft · Failed tool result contains locally stored images]";
    let call = |id| json!({"type":"response_item","payload":{"type":"function_call","call_id":id,"name":"inspect","arguments":"{}"}});
    let result = |id, failed, output: Value| json!({"type":"response_item","payload":{"type":"function_call_output","call_id":id,"is_error":failed,"output":output}});
    let (key, path) = s.add(
        "codex",
        vec![
            s.meta(),
            item("user", "inspect images"),
            call("a"),
            call("b"),
            call("c"),
            result("c", true, json!([image, image])),
            result("a", false, json!([image])),
            result("b", true, json!([{"type":"input_text","text":note},image])),
            item("assistant", "Done"),
        ],
    );
    let original = fs::read(&path).unwrap();
    let p = s.lib.preview(&key).unwrap();
    let report = &p.preservation["claude"];
    assert_eq!((report.images, report.resume_limited_images), (4, 3));
    for (i, limited) in [(1, true), (2, true), (3, false), (4, true)] {
        let review = s
            .lib
            .inspect_image(&key, &p.version, i, Some("claude"), false)
            .unwrap();
        assert_eq!(review.status, turnraft::ImageStatus::Embedded);
        assert_eq!(review.resume_limited, limited);
    }
    let excluded = s.lib.preview_excluding(&key, &[1, 2, 4]).unwrap();
    let report = &excluded.preservation["claude"];
    assert_eq!((report.images, report.resume_limited_images), (1, 0));
    let mut source = key;
    for to in ["claude", "codex", "claude"] {
        let plan = s.lib.preview(&source).unwrap();
        let receipt = s.lib.migrate(&source, to, &plan.version).unwrap();
        let raw = fs::read_to_string(&receipt.path).unwrap();
        assert_eq!(raw.matches(gif).count(), 4);
        assert_eq!(
            raw.matches(note).count(),
            if to == "claude" { 2 } else { 1 }
        );
        source = format!("{to}:{}", receipt.id);
        let back = s.lib.preview(&source).unwrap();
        for (i, msg) in back.chat.messages.iter().enumerate() {
            assert_eq!(msg.text, p.chat.messages[i].text);
            assert_eq!(msg.detail, p.chat.messages[i].detail);
        }
    }
    assert_eq!(fs::read(path).unwrap(), original);
}

#[cfg(unix)]
#[test]
fn native_project_folder_resolves_alias_and_counts_utf16_units() {
    let s = Store::new();
    let root = s.root.path().canonicalize().unwrap();
    fs::create_dir(root.join(".qoder")).unwrap();
    let physical = root.join("书 🚤.test_abc");
    let alias = root.join("alias");
    fs::create_dir(&physical).unwrap();
    std::os::unix::fs::symlink(&physical, &alias).unwrap();
    let (key, _) = s.add(
        "codex",
        vec![
            json!({"type":"session_meta","payload":{"cwd":alias}}),
            item("user", "Sample"),
        ],
    );
    for agent in ["claude", "qoder-cli"] {
        let copy = batch_result(&mut single_cli(&s, &key, agent));
        assert_eq!(copy["project"], json!(alias));
        let path = PathBuf::from(copy["path"].as_str().unwrap());
        assert!(
            path.parent()
                .unwrap()
                .to_str()
                .unwrap()
                .ends_with("------test-abc"),
            "{path:?}"
        );
    }
}

#[cfg(unix)]
#[test]
fn long_qoder_folder_requires_unique_evidence_and_fresh_review() {
    let s = Store::new();
    let root = s.root.path().canonicalize().unwrap();
    let home = root.join(".qoder");
    fs::create_dir(&home).unwrap();
    let project = root.join("shelf".repeat(24)).join("room".repeat(30));
    fs::create_dir_all(&project).unwrap();
    let (key, source) = s.add(
        "codex",
        vec![
            json!({"type":"session_meta","payload":{"cwd":project}}),
            item("user", "Sample"),
        ],
    );
    let original = fs::read(&source).unwrap();
    let cmd = || single_cli(&s, &key, "qoder-cli");
    let blocked = || {
        let result = cmd().arg("--dry-run").output().unwrap();
        assert!(!result.status.success());
        assert!(String::from_utf8_lossy(&result.stderr).contains("--list-sessions"));
        assert!(!home.join("projects").exists());
    };
    blocked();
    let prefix: String = project
        .to_str()
        .unwrap()
        .encode_utf16()
        .take(200)
        .map(|u| {
            char::from_u32(u.into())
                .filter(char::is_ascii_alphanumeric)
                .unwrap_or('-')
        })
        .collect();
    let logs = home.join("logs/sessions");
    let header = |suffix: &str| logs.join(format!("{prefix}-{suffix}/id/segments/first.jsonl"));
    let first = header("one");
    let second = header("two");
    let evidence =
        json!({"type":"session.config.loaded","data":{"project_root":project}}).to_string();
    fs::create_dir_all(first.parent().unwrap()).unwrap();
    fs::create_dir_all(second.parent().unwrap()).unwrap();
    fs::write(
        &first,
        evidence.replace("session.config.loaded", "unrelated"),
    )
    .unwrap();
    fs::write(&second, evidence.replace("room", "hall")).unwrap();
    blocked();
    let outside = root.join("outside");
    fs::write(&outside, &evidence).unwrap();
    std::os::unix::fs::symlink(&outside, first.with_file_name("link.jsonl")).unwrap();
    blocked();
    fs::write(&first, &evidence).unwrap();
    let plan = batch_result(cmd().arg("--dry-run"));
    let token = plan["review"]["token"].as_str().unwrap();
    fs::write(&second, &evidence).unwrap();
    blocked();
    fs::remove_file(first).unwrap();
    let stale = cmd().args(["--review", token]).output().unwrap();
    assert!(!stale.status.success());
    assert!(String::from_utf8_lossy(&stale.stderr).contains("preview expired"));
    assert!(!home.join("projects").exists());
    let fresh = batch_result(cmd().arg("--dry-run"));
    let copy = batch_result(cmd().args(["--review", fresh["review"]["token"].as_str().unwrap()]));
    let expected = home.join(format!("projects/{prefix}-two"));
    assert_eq!(
        PathBuf::from(copy["path"].as_str().unwrap()).parent(),
        Some(expected.as_path())
    );
    fs::remove_dir_all(logs).unwrap();
    assert_eq!(batch_result(cmd().arg("--dry-run"))["would_create"], true);
    assert_eq!(fs::read(&source).unwrap(), original);
}

#[test]
fn misplaced_selection_requires_fresh_approval_and_preserves_old_files() {
    let s = Store::new();
    let (key, source) = s.sample();
    let original = fs::read(&source).unwrap();
    let old_dir = s.claude.join("projects/old");
    fs::create_dir_all(&old_dir).unwrap();
    let move_copy = |k: &str| {
        let copy = batch_result(&mut single_cli(&s, k, "claude"));
        let path = PathBuf::from(copy["path"].as_str().unwrap());
        let old = old_dir.join(path.file_name().unwrap());
        fs::rename(&path, &old).unwrap();
        (
            path,
            old,
            format!("claude:{}", copy["id"].as_str().unwrap()),
        )
    };
    let (path, old, dest) = move_copy(&key);
    let bytes = fs::read(&old).unwrap();
    let (changed, _) = s.sample();
    let (_, edited, _) = move_copy(&changed);
    let content = fs::read_to_string(&edited)
        .unwrap()
        .replace("第一段", "private-change");
    fs::write(&edited, &content).unwrap();
    let (secret, _) = s.add(
        "codex",
        vec![s.meta(), item("user", "API_KEY=private-marker-87")],
    );
    move_copy(&secret);
    let (correct, _) = s.sample();
    batch_result(&mut single_cli(&s, &correct, "claude"));
    let (missing, _) = s.sample();
    let (_, deleted, _) = move_copy(&missing);
    fs::remove_file(deleted).unwrap();
    let (fresh, _) = s.sample();
    let batch = |args: &[&str]| batch_result(batch_command(&s).arg("--misplaced-only").args(args));
    let plan = batch(&["--dry-run"]);
    assert_eq!(plan["selected"], json!([key]));
    assert!(!plan.to_string().contains("private-"));
    let row = |key: &str| {
        plan["items"]
            .as_array()
            .unwrap()
            .iter()
            .find(|r| r["key"] == key)
            .unwrap()
    };
    assert_eq!(row(&key)["misplaced"]["claude"], "recreate");
    assert_eq!(row(&changed)["misplaced"]["claude"], "changed");
    assert_eq!(row(&secret)["misplaced"]["claude"], "review");
    for other in [&correct, &missing, &fresh] {
        assert!(row(other)["misplaced"].is_null());
    }
    let token = plan["review"]["token"].as_str().unwrap();
    let single = batch_result(single_cli(&s, &key, "claude").arg("--dry-run"));
    assert_eq!(single["review"]["previous"]["folder_issue"], "recreate");
    for flag in [
        "--copy-again",
        "--improved-only",
        "--exclude-all-images",
        "--hide-sensitive",
    ] {
        assert!(!batch_command(&s)
            .args(["--misplaced-only", "--dry-run", flag])
            .output()
            .unwrap()
            .status
            .success());
    }
    assert!(!batch_command(&s)
        .arg("--misplaced-only")
        .output()
        .unwrap()
        .status
        .success());
    fs::rename(&old, &path).unwrap();
    let stale = batch_command(&s)
        .args(["--misplaced-only", "--review", token])
        .output()
        .unwrap();
    assert!(!stale.status.success());
    assert!(String::from_utf8_lossy(&stale.stderr).contains("preview expired"));
    assert!(!single_cli(&s, &key, "claude")
        .args(["--review", single["review"]["token"].as_str().unwrap()])
        .output()
        .unwrap()
        .status
        .success());
    fs::rename(&path, &old).unwrap();
    let confirmed = batch(&["--review", token]);
    let new = &confirmed["results"][0]["receipt"];
    assert_ne!(format!("claude:{}", new["id"].as_str().unwrap()), dest);
    assert_eq!(
        PathBuf::from(new["path"].as_str().unwrap()).parent(),
        path.parent()
    );
    assert_eq!(batch(&["--dry-run"])["ready"], 0);
    assert_eq!(fs::read(old).unwrap(), bytes);
    assert_eq!(fs::read(source).unwrap(), original);
    assert_eq!(fs::read_to_string(edited).unwrap(), content);
}
