#![cfg(unix)]
use rusqlite::Connection;
use serde_json::{json, Value};
use std::{
    fs,
    os::unix::fs::PermissionsExt,
    path::{Path, PathBuf},
    process::{Command, Output},
};

struct Fixture {
    _tmp: tempfile::TempDir,
    home: PathBuf,
    project: PathBuf,
    bin: PathBuf,
    file: PathBuf,
    key: String,
}
impl Fixture {
    fn new() -> Self {
        let tmp = tempfile::tempdir().unwrap();
        let home = tmp.path().canonicalize().unwrap();
        let bin = home.join("bin's 目录");
        let project = home.join("项目 $(echo wrong)");
        let logs = home.join("custom codex/sessions/2026/06/01");
        for path in [
            &bin,
            &project,
            &logs,
            &home.join("custom claude"),
            &home.join("custom qoder"),
            &home.join("custom data/opencode"),
        ] {
            fs::create_dir_all(path).unwrap();
        }
        for name in ["codex", "claude", "qodercli", "opencode"] {
            let script = bin.join(name);
            fs::write(
                &script,
                r#"#!/bin/sh
set -eu
case "${0##*/}" in
 codex) root=$CODEX_HOME ;;
 claude) root=$CLAUDE_CONFIG_DIR ;;
 qodercli) root=$QODER_CONFIG_DIR ;;
 opencode) root=$XDG_DATA_HOME ;;
esac
printf "%s\n" "$PWD" "$root" "$0" "$@" > "$HOME/called"
"#,
            )
            .unwrap();
            fs::set_permissions(&script, fs::Permissions::from_mode(0o700)).unwrap();
        }
        let db = Connection::open(home.join("custom data/opencode/opencode.db")).unwrap();
        db.execute_batch(include_str!("fixtures/opencode.sql"))
            .unwrap();
        let id = uuid::Uuid::new_v4();
        let key = format!("codex:{id}");
        let file = logs.join(format!("rollout-example-{id}.jsonl"));
        let meta = json!({"type":"session_meta","payload":{"id":id,"cwd":project}});
        let user = json!({"type":"event_msg","payload":{"type":"user_message","message":"private sample text"}});
        let reply = json!({"type":"event_msg","payload":{"type":"agent_message","message":"private reply"}});
        fs::write(&file, format!("{meta}\n{user}\n{reply}\n")).unwrap();
        Self {
            _tmp: tmp,
            home,
            project,
            bin,
            file,
            key,
        }
    }
    fn command(&self) -> Command {
        let mut cmd = Command::new(env!("CARGO_BIN_EXE_turnraft"));
        cmd.current_dir(&self.home)
            .env_clear()
            .env("HOME", &self.home)
            .env("PATH", &self.bin)
            .env("CODEX_HOME", self.home.join("custom codex"))
            .env("CLAUDE_CONFIG_DIR", self.home.join("custom claude"))
            .env("QODER_CONFIG_DIR", self.home.join("wrong"))
            .env("TURNRAFT_QODER_HOME", self.home.join("custom qoder"))
            .env("XDG_DATA_HOME", self.home.join("custom data"));
        cmd
    }
    fn json(&self, args: &[&str]) -> Value {
        let out = self.command().args(args).arg("--json").output().unwrap();
        assert!(
            out.status.success(),
            "{}",
            String::from_utf8_lossy(&out.stderr)
        );
        serde_json::from_slice(&out.stdout).unwrap()
    }
    fn denied(&self, out: Output, hint: &str) {
        assert!(!out.status.success());
        let msg = String::from_utf8_lossy(&out.stderr);
        assert!(msg.contains(hint), "{msg}");
        assert!(!self.home.join("called").exists());
    }
}

#[test]
fn reviewed_clients_receive_the_exact_workspace_storage_and_id() {
    let f = Fixture::new();
    let original = fs::read(&f.file).unwrap();
    for (agent, program, root, flag) in [
        ("codex", "codex", "custom codex", "resume"),
        ("claude", "claude", "custom claude", "--resume"),
        ("qoder-cli", "qodercli", "custom qoder", "--resume"),
        ("opencode", "opencode", "custom data", "--session"),
    ] {
        let key = if agent == "codex" {
            f.key.clone()
        } else {
            let receipt = f.json(&["copy", &f.key, "--to", agent]);
            format!("{}:{}", agent, receipt["id"].as_str().unwrap())
        };
        let plan = f.json(&["resume", &key]);
        assert!(
            !plan.to_string().contains("private sample")
                && !plan.to_string().contains("private reply")
        );
        assert_eq!(plan["project"], json!(f.project));
        let program = f.bin.join(program);
        assert_eq!(plan["program"], json!(program));
        let root = f.home.join(root);
        let storage = if agent == "opencode" {
            root.join("opencode/opencode.db")
        } else {
            root.clone()
        };
        assert_eq!(plan["storage"], json!(storage));
        let token = plan["token"].as_str().unwrap();
        let args = ["resume", &key, "--review", token];
        assert!(!f.home.join("called").exists());
        let out = f.command().args(args).output().unwrap();
        assert!(
            out.status.success(),
            "{}",
            String::from_utf8_lossy(&out.stderr)
        );
        assert_eq!(
            fs::read_to_string(f.home.join("called")).unwrap(),
            format!(
                "{}\n{}\n{}\n{}\n{}\n",
                f.project.display(),
                root.display(),
                program.display(),
                flag,
                key.split_once(':').unwrap().1
            )
        );
        fs::remove_file(f.home.join("called")).unwrap();
    }
    assert_eq!(fs::read(f.file).unwrap(), original);
}

#[test]
fn changed_source_directory_executable_or_profile_requires_a_new_review() {
    let f = Fixture::new();
    let plan = f.json(&["resume", &f.key]);
    let token = plan["token"].as_str().unwrap();
    let args = ["resume", &f.key, "--review", token];
    let expired = "Resume review expired";
    let relative = f.file.strip_prefix(f.home.join("custom codex")).unwrap();
    let other = f.home.join("another profile");
    fs::create_dir_all(other.join(relative).parent().unwrap()).unwrap();
    fs::copy(&f.file, other.join(relative)).unwrap();
    f.denied(
        f.command()
            .env("CODEX_HOME", &other)
            .args(args)
            .output()
            .unwrap(),
        expired,
    );
    let original = fs::read_to_string(&f.file).unwrap();
    fs::write(&f.file, original.replace("private reply", "new reply")).unwrap();
    f.denied(f.command().args(args).output().unwrap(), expired);
    fs::write(
        &f.file,
        original.replace(&f.key[6..], &uuid::Uuid::new_v4().to_string()),
    )
    .unwrap();
    f.denied(
        f.command().args(args).output().unwrap(),
        "Session ID does not match",
    );
    fs::write(&f.file, original).unwrap();
    swap(&f.project, || {
        fs::create_dir(&f.project).unwrap();
    });
    f.denied(f.command().args(args).output().unwrap(), expired);
    let updated = f.json(&["resume", &f.key]);
    let program = f.bin.join("codex");
    swap(&program, || {
        fs::copy(program.with_extension("old"), &program).unwrap();
    });
    f.denied(
        f.command()
            .args([
                "resume",
                &f.key,
                "--review",
                updated["token"].as_str().unwrap(),
            ])
            .output()
            .unwrap(),
        expired,
    );
}

fn swap(path: &Path, replace: impl FnOnce()) {
    fs::rename(path, path.with_extension("old")).unwrap();
    replace()
}

#[test]
fn unrelated_database_or_remote_opencode_is_never_launched() {
    let f = Fixture::new();
    let receipt = f.json(&["copy", &f.key, "--to", "opencode"]);
    let key = format!("opencode:{}", receipt["id"].as_str().unwrap());
    let plan = f.json(&["resume", &key]);
    for var in [
        "TURNRAFT_OPENCODE_DB",
        "OPENCODE_DB",
        "OPENCODE_DATABASE",
        "OPENCODE_SERVER_URL",
    ] {
        let output = f
            .command()
            .env(var, f.home.join("elsewhere"))
            .args(["resume", &key, "--review", plan["token"].as_str().unwrap()])
            .output()
            .unwrap();
        f.denied(output, "OpenCode storage");
    }
    f.denied(
        f.command()
            .args(["resume", "opencode:--help"])
            .output()
            .unwrap(),
        "Invalid session ID",
    );
    f.denied(
        f.command().args(["resume", "cursor:1"]).output().unwrap(),
        "No supported launcher",
    );
}

#[test]
fn fork_ancestry_is_allowed_but_another_active_session_is_not() {
    let f = Fixture::new();
    for agent in ["claude", "qoder-cli"] {
        let receipt = f.json(&["copy", &f.key, "--to", agent]);
        let id = receipt["id"].as_str().unwrap();
        let key = format!("{agent}:{id}");
        let path = Path::new(receipt["path"].as_str().unwrap());
        let old = fs::read_to_string(path).unwrap();
        let other = uuid::Uuid::new_v4().to_string();
        fs::write(path, old.replacen(id, &other, 1)).unwrap();
        assert!(f.json(&["resume", &key])["token"].is_string());
        fs::write(path, old.replace(id, &other)).unwrap();
        f.denied(
            f.command().args(["resume", &key]).output().unwrap(),
            "Session ID does not match",
        );
    }
}
