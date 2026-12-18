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
    let out = Command::new(env!("CARGO_BIN_EXE_turnraft"))
        .args(["migrate", &key, "--to", "claude", "--dry-run", "--json"])
        .env("CODEX_HOME", &s.codex)
        .env("CLAUDE_CONFIG_DIR", &s.claude)
        .env("HOME", s.root.path())
        .env("XDG_DATA_HOME", s.root.path())
        .output()
        .unwrap();
    assert!(out.status.success());
    let p: Value = serde_json::from_slice(&out.stdout).unwrap();
    assert_eq!(p["chat"]["messages"].as_array().unwrap().len(), 4);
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
            .arg("migrate-project")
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
    assert_eq!(after["ready"], 2);
}
