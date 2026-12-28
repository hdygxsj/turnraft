#![cfg(unix)]
use serde_json::Value;
use std::{
    fs,
    os::unix::fs::{symlink, PermissionsExt},
    path::Path,
    process::Command,
};

fn doctor(home: &Path) -> Command {
    let mut cmd = Command::new(env!("CARGO_BIN_EXE_turnraft"));
    cmd.env_clear()
        .env("HOME", home)
        .env("PATH", home)
        .arg("doctor");
    cmd
}

#[test]
fn diagnostics_do_not_launch_clients_or_disclose_paths_or_contents() {
    let root = tempfile::tempdir().unwrap();
    let home = root.path().canonicalize().unwrap();
    let secret = "private-project-name";
    let codex = home.join(secret);
    fs::create_dir_all(codex.join("sessions")).unwrap();
    fs::write(codex.join("sessions/private.jsonl"), "private-text").unwrap();
    fs::write(
        home.join("codex"),
        "#!/bin/sh\n/usr/bin/touch \"$HOME/launched\"\n",
    )
    .unwrap();
    fs::set_permissions(home.join("codex"), fs::Permissions::from_mode(0o700)).unwrap();
    fs::create_dir_all(home.join(".claude")).unwrap();
    symlink(&codex, home.join(".claude/projects")).unwrap();
    fs::create_dir_all(home.join(".cursor/projects")).unwrap();
    let db = home.join("private.sqlite");
    fs::write(&db, "private-data").unwrap();
    let output = doctor(&home)
        .env("CODEX_HOME", &codex)
        .env("TURNRAFT_CODEX_CHAT", "exec")
        .env("TURNRAFT_OPENCODE_DB", &db)
        .env("TURNRAFT_NEW_QODER_DB", &home)
        .arg("--json")
        .output()
        .unwrap();
    assert!(output.status.success());
    assert!(output.stderr.is_empty());
    let text = String::from_utf8(output.stdout).unwrap();
    assert!(!text.contains(home.to_str().unwrap()));
    assert!(!text.contains("private"));
    let report: Value = serde_json::from_str(&text).unwrap();
    assert_eq!(report["version"], env!("CARGO_PKG_VERSION"));
    assert_eq!(report["codex_chat"], "exec");
    assert_eq!(report["custom_codex_home"], true);
    let agents = report["agents"].as_array().unwrap();
    assert_eq!(agents.len(), 7);
    let agent = |name: &str| agents.iter().find(|a| a["agent"] == name).unwrap();
    assert_eq!(agent("codex")["cli"], true);
    assert_eq!(agent("codex")["storage"], "present");
    assert_eq!(agent("claude")["storage"], "symlink");
    assert_eq!(agent("cursor")["storage"], "present");
    assert!(agent("trae")["cli"].is_null());
    assert_eq!(agent("opencode")["storage"], "present");
    assert_eq!(agent("new-qoder")["storage"], "wrong_type");
    assert_eq!(agent("qoder-cli")["storage"], "missing");
    assert!(!home.join("launched").exists());
    assert!(!home.join(".turnraft").exists());
    assert_eq!(fs::read_to_string(db).unwrap(), "private-data");
}

#[test]
fn fresh_install_is_a_valid_environment() {
    let home = tempfile::tempdir().unwrap();
    let output = doctor(home.path()).output().unwrap();
    assert!(output.status.success());
    let text = String::from_utf8(output.stdout).unwrap();
    assert!(text.contains("app-server"));
    assert!(text.contains("CODEX_HOME: default"));
    assert!(!text.contains(home.path().to_str().unwrap()));
    assert_eq!(fs::read_dir(home.path()).unwrap().count(), 0);
}

#[test]
fn data_home_never_uses_a_relative_workspace_subdirectory() {
    let home = tempfile::tempdir().unwrap();
    let work = tempfile::tempdir().unwrap();
    fs::create_dir_all(work.path().join("data/opencode")).unwrap();
    fs::write(work.path().join("data/opencode/opencode.db"), "not a db").unwrap();
    for (value, expected) in [
        (Path::new("data"), "missing"),
        (&work.path().join("data"), "present"),
    ] {
        let output = doctor(home.path())
            .current_dir(work.path())
            .env("XDG_DATA_HOME", value)
            .arg("--json")
            .output()
            .unwrap();
        assert!(output.status.success());
        let report: Value = serde_json::from_slice(&output.stdout).unwrap();
        let row = report["agents"]
            .as_array()
            .unwrap()
            .iter()
            .find(|row| row["agent"] == "opencode")
            .unwrap();
        assert_eq!(row["storage"], expected);
    }
    assert_eq!(fs::read_dir(home.path()).unwrap().count(), 0);
}

#[test]
fn issue_report_is_scoped_and_contains_no_session_identifiers_or_paths() {
    let temp = tempfile::tempdir().unwrap();
    let home = temp.path().canonicalize().unwrap();
    let sessions = home.join(".codex/sessions/2026/01/18");
    fs::create_dir_all(&sessions).unwrap();
    fs::create_dir_all(home.join(".claude")).unwrap();
    symlink(&sessions, home.join(".claude/projects")).unwrap();
    fs::write(home.join("unreadable-store"), "private").unwrap();
    fs::write(home.join("wrong-kind"), "private").unwrap();
    let template = "019d23a1-420b-70ea-8105-c4778365fe7";
    for n in 1..=2 {
        fs::write(
            sessions.join(format!("rollout-private-{template}{n}.jsonl")),
            br#"{"type":"event_msg","payload":{"type":"user_message","message":"private title"}}"#,
        )
        .unwrap();
    }
    fs::write(
        sessions.join(format!("rollout-bad-{template}1.jsonl")),
        [0xff],
    )
    .unwrap();
    fs::write(
        sessions.join(format!("rollout-bad-{template}3.jsonl")),
        [0xff],
    )
    .unwrap();
    let run = |args: &[&str]| {
        Command::new(env!("CARGO_BIN_EXE_turnraft"))
            .env_clear()
            .env("HOME", &home)
            .env("TURNRAFT_OPENCODE_DB", home.join("unreadable-store"))
            .env("TURNRAFT_TRAE_STORAGE", home.join("wrong-kind"))
            .args(["list", "--issues-only"])
            .args(args)
            .output()
            .unwrap()
    };
    let report = |args: &[&str]| {
        let output = run(args);
        assert!(output.status.success() && output.stderr.is_empty());
        let text = String::from_utf8(output.stdout).unwrap();
        assert!(
            !text.contains("private")
                && !text.contains(template)
                && !text.contains(home.to_str().unwrap())
        );
        text
    };
    let data = |args: &[&str]| serde_json::from_str::<Value>(&report(args)).unwrap();
    let expected = serde_json::json!({"codex":{"duplicate_id":2,"transcript":1},"claude":{"symlink":1},
        "opencode":{"store":1},"trae":{"wrong_type":1}});
    assert_eq!(
        data(&["--json"]),
        serde_json::json!({"unreadable":6,"issues":expected})
    );
    assert_eq!(
        data(&["--json", "--agent", "codex"]),
        serde_json::json!({"unreadable":3,"issues":{"codex":expected["codex"]}})
    );
    assert_eq!(
        data(&["--agent", "cursor", "--json"]),
        serde_json::json!({"unreadable":0,"issues":{}})
    );
    assert!(report(&[]).contains("duplicate session IDs"));
    assert!(!run(&["--agent", "typo"]).status.success());
    for scope in ["--workspace", "--project"] {
        assert!(!run(&[scope, "/unused"]).status.success());
    }
}

#[test]
fn relative_overrides_skip_every_store_without_using_the_workspace_or_default_profile() {
    let tmp = tempfile::tempdir().unwrap();
    let home = tmp.path().canonicalize().unwrap();
    let work = home.join("project");
    let relative = "private-profile";
    let id = "019d23a1-420b-70ea-8105-c4778365fe72";
    for profile in [work.join(relative), home.join(".codex")] {
        let logs = profile.join("sessions/2026/06/15");
        fs::create_dir_all(&logs).unwrap();
        let meta = serde_json::json!({"type":"session_meta","payload":{"id":id,"cwd":work}});
        let message = serde_json::json!({
            "type":"event_msg","payload":{"type":"user_message","message":"private example"}
        });
        fs::write(
            logs.join(format!("rollout-example-{id}.jsonl")),
            format!("{meta}\n{message}\n"),
        )
        .unwrap();
        let skill = profile.join("skills/sample");
        fs::create_dir_all(&skill).unwrap();
        fs::write(
            skill.join("SKILL.md"),
            "---\nname: sample\ndescription: private example\n---\n",
        )
        .unwrap();
        fs::create_dir_all(profile.join("pets/sample")).unwrap();
    }
    let vars = [
        ("codex", "CODEX_HOME"),
        ("claude", "CLAUDE_CONFIG_DIR"),
        ("qoder-cli", "TURNRAFT_QODER_HOME"),
        ("trae", "TURNRAFT_TRAE_STORAGE"),
        ("cursor", "TURNRAFT_CURSOR_HOME"),
        ("opencode", "TURNRAFT_OPENCODE_DB"),
        ("new-qoder", "TURNRAFT_NEW_QODER_DB"),
    ];
    let command = || {
        let mut cmd = Command::new(env!("CARGO_BIN_EXE_turnraft"));
        cmd.current_dir(&work)
            .env_clear()
            .env("HOME", &home)
            .env("PATH", "/usr/bin:/bin")
            .envs(vars.map(|(_, name)| (name, relative)))
            .env("QODER_CONFIG_DIR", &home)
            .env("OPENCODE_CONFIG_DIR", relative);
        cmd
    };
    let read = |args: &[&str]| {
        let out = command().args(args).arg("--json").output().unwrap();
        assert!(out.status.success(), "{args:?} {:?}", out.stderr);
        let text = String::from_utf8(out.stdout).unwrap();
        assert!(
            !text.contains("private-profile") && !text.contains("private example"),
            "{args:?}"
        );
        serde_json::from_str::<Value>(&text).unwrap()
    };
    let report = read(&["doctor"]);
    let list = read(&["list"]);
    assert_eq!(list["unreadable"], 7);
    assert_eq!(list["sessions"], serde_json::json!([]));
    for (agent, name) in vars {
        let row = report["agents"]
            .as_array()
            .unwrap()
            .iter()
            .find(|r| r["agent"] == agent)
            .unwrap();
        assert_eq!(row["storage"], "relative");
        assert_eq!(row["storage_env"], name);
        assert_eq!(list["issues"][agent]["relative"], 1);
    }
    let scoped = read(&["list", "--agent", "codex", "--issues-only"]);
    assert_eq!(scoped["unreadable"], 1);
    assert_eq!(
        scoped["issues"],
        serde_json::json!({"codex":{"relative":1}})
    );
    let skills = read(&["skills", "list"]);
    assert_eq!(skills["items"], serde_json::json!([]));
    assert_eq!(skills["warnings"].as_array().unwrap().len(), 4);
    assert_eq!(
        read(&["pets", "list"])["warnings"]
            .as_array()
            .unwrap()
            .len(),
        1
    );
    let key = format!("codex:{id}");
    for args in [
        vec!["codex-check", &key, "--refresh"],
        vec!["preview", &key],
    ] {
        let result = command().args(args).output().unwrap();
        assert!(!result.status.success());
        let message = String::from_utf8(result.stderr).unwrap();
        assert!(!message.contains("private") && !message.contains("panicked"));
    }
    // The same files are available when the profile is explicitly absolute.
    let out = command()
        .env("CODEX_HOME", work.join(relative))
        .args(["list", "--agent", "codex", "--json"])
        .output()
        .unwrap();
    assert!(out.status.success());
    let ok: Value = serde_json::from_slice(&out.stdout).unwrap();
    assert_eq!(ok["sessions"][0]["key"], key);
    assert_eq!(ok["unreadable"], 0);
    let out = command()
        .env("CODEX_HOME", "")
        .args(["preview", &key, "--json"])
        .output()
        .unwrap();
    assert!(out.status.success());
    let ok: Value = serde_json::from_slice(&out.stdout).unwrap();
    assert_eq!(ok["targets"], serde_json::json!([]));
    assert!(!work.join(relative).join("projects").exists());
}

#[test]
fn storage_overrides_distinguish_empty_relative_and_absolute_values() {
    let temp = tempfile::tempdir().unwrap();
    let home = temp.path().canonicalize().unwrap();
    let output = doctor(&home)
        .env("QODER_CONFIG_DIR", "private-relative")
        .env("TURNRAFT_QODER_HOME", "")
        .env("CODEX_HOME", "")
        .env("XDG_DATA_HOME", &home)
        .env("XDG_CONFIG_HOME", "private-relative")
        .arg("--json")
        .output()
        .unwrap();
    let value: Value = serde_json::from_slice(&output.stdout).unwrap();
    let row = |name: &str| {
        value["agents"]
            .as_array()
            .unwrap()
            .iter()
            .find(|a| a["agent"] == name)
            .unwrap()
    };
    assert_eq!(row("qoder-cli")["storage_env"], "QODER_CONFIG_DIR");
    assert_eq!(row("qoder-cli")["storage"], "relative");
    assert_eq!(row("opencode")["storage_env"], "XDG_DATA_HOME");
    assert!(row("codex").get("storage_env").is_none());
    assert!(row("trae").get("storage_env").is_none());
    assert!(!value.to_string().contains("private"));
}
