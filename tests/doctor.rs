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
