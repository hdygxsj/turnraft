//! Data emitted by the published 0.6.0 CLI and Config::change (ec7c78e).
//! Only the temporary home and workspace were replaced with relative paths.
//! Do not regenerate with current encoders: they are what this test checks.
use serde_json::Value;
use std::{fs, path::Path, process::Command};

fn fixture() -> Value {
    serde_json::from_str(include_str!("fixtures/turnraft-0.6.json")).unwrap()
}

fn run(home: &Path, args: &[&str]) -> Value {
    let out = Command::new(env!("CARGO_BIN_EXE_turnraft"))
        .env_clear()
        .env("HOME", home)
        .env("PATH", "/usr/bin:/bin")
        .current_dir(home)
        .args(args)
        .arg("--json")
        .output()
        .unwrap();
    for data in [&out.stdout, &out.stderr] {
        assert!(!String::from_utf8_lossy(data).contains("turnraft-synthetic-only"));
    }
    assert!(
        out.status.success(),
        "{args:?}: {}",
        String::from_utf8_lossy(&out.stderr)
    );
    serde_json::from_slice(&out.stdout).unwrap()
}

#[test]
fn restores_original_settings_from_each_published_profile_format() {
    let tmp = tempfile::tempdir().unwrap();
    let home = tmp.path().canonicalize().unwrap();
    let dir = home.join(".turnraft");
    fs::create_dir(&dir).unwrap();
    for (agent, entry) in fixture()["profiles"].as_object().unwrap() {
        let state_file = dir.join(format!("{agent}.json"));
        let mut state = entry["state"].clone();
        let path = home.join(state["backup"]["path"].as_str().unwrap());
        state["backup"]["path"] = serde_json::json!(path);
        let original = state["backup"]["original"].as_str().unwrap().as_bytes();
        fs::create_dir_all(path.parent().unwrap()).unwrap();
        let active = entry["native"].as_str().unwrap().as_bytes();
        fs::write(&path, active).unwrap();
        let before = serde_json::to_vec(&state).unwrap();
        fs::write(&state_file, &before).unwrap();

        let status = run(&home, &["api", "status", agent]);
        assert_eq!(status["active"], state["backup"]["active"], "{agent}");
        assert_eq!(status["conflict"], false, "{agent}");
        assert_eq!(status["modified"], false, "{agent}");
        let plan = run(&home, &["api", "restore", agent]);
        assert_eq!(plan["applied"], false);
        assert_eq!(fs::read(&path).unwrap(), active);
        assert_eq!(fs::read(&state_file).unwrap(), before);
        let applied = run(
            &home,
            &[
                "api",
                "restore",
                agent,
                "--version",
                plan["version"].as_str().unwrap(),
            ],
        );
        assert_eq!(applied["applied"], true);
        assert_eq!(fs::read(&path).unwrap(), original, "{agent}");
        let restored: Value = serde_json::from_slice(&fs::read(&state_file).unwrap()).unwrap();
        assert!(restored["backup"].is_null() && restored["pending"].is_null());
        assert_eq!(restored["profiles"], state["profiles"]);
    }
}

#[test]
fn published_claude_copy_survives_upgrade_and_legacy_cli_aliases() {
    let tmp = tempfile::tempdir().unwrap();
    let home = tmp.path().canonicalize().unwrap();
    let project = home.join("bookstore");
    fs::create_dir(&project).unwrap();
    fs::create_dir(home.join(".codex")).unwrap();
    let folder = project
        .to_string_lossy()
        .replace(|c: char| !c.is_ascii_alphanumeric(), "-");
    let dir = home.join(".claude/projects").join(folder);
    fs::create_dir_all(&dir).unwrap();
    let mut rows = fixture()["conversation"].take();
    let id = rows[0]["sessionId"].as_str().unwrap().to_owned();
    let path = dir.join(format!("{id}.jsonl"));
    let mut bytes = Vec::new();
    for row in rows.as_array_mut().unwrap() {
        row["cwd"] = serde_json::json!(project);
        serde_json::to_writer(&mut bytes, row).unwrap();
        bytes.push(b'\n');
    }
    fs::write(&path, &bytes).unwrap();
    let key = format!("claude:{id}");
    let listing = run(&home, &["list", "--project", project.to_str().unwrap()]);
    assert_eq!(listing["sessions"][0]["key"], key);
    let preview = run(&home, &["preview", &key]);
    let messages = &preview["chat"]["messages"];
    assert_eq!(messages[0]["text"], "Check the total");
    assert_eq!(messages[1]["text"], "The total is 42");
    let batch = run(
        &home,
        &[
            "migrate-project",
            project.to_str().unwrap(),
            "--from",
            "claude",
            "--to",
            "codex",
            "--dry-run",
        ],
    );
    assert_eq!(batch["ready"], 1);
    let plan = run(&home, &["migrate", &key, "--to", "codex", "--dry-run"]);
    assert_eq!(plan["count"], 2);
    assert!(plan.get("chat").is_none());
    assert!(!home.join(".codex/sessions").exists());
    let receipt = run(&home, &["migrate", &key, "--to", "codex"]);
    let copied = format!("codex:{}", receipt["id"].as_str().unwrap());
    let check = run(&home, &["preview", &copied]);
    for i in 0..2 {
        assert_eq!(check["chat"]["messages"][i]["text"], messages[i]["text"]);
        assert_eq!(check["chat"]["messages"][i]["role"], messages[i]["role"]);
    }
    assert_eq!(fs::read(&path).unwrap(), bytes);
}

#[test]
fn legacy_opencode_restores_only_verified_fields_after_an_external_edit() {
    let tmp = tempfile::tempdir().unwrap();
    let home = tmp.path().canonicalize().unwrap();
    let entry = &fixture()["profiles"]["opencode"];
    let mut state = entry["state"].clone();
    let path = home.join(state["backup"]["path"].as_str().unwrap());
    state["backup"]["path"] = serde_json::json!(path);
    fs::create_dir_all(path.parent().unwrap()).unwrap();
    let store = home.join(".turnraft/opencode.json");
    fs::create_dir(store.parent().unwrap()).unwrap();
    let saved = serde_json::to_vec(&state).unwrap();
    fs::write(&store, &saved).unwrap();
    let edited = entry["native"]
        .as_str()
        .unwrap()
        .replace("\"light\"", "\"dark\"");
    fs::write(&path, &edited).unwrap();
    let status = || run(&home, &["api", "status", "opencode"]);
    let first = status();
    assert_eq!(first["modified"], false);
    assert_eq!(first["recovery"], "available");
    let preview = run(&home, &["api", "restore", "opencode", "--keep-edits"]);
    assert_eq!(fs::read_to_string(&path).unwrap(), edited);
    assert_eq!(fs::read(&store).unwrap(), saved);

    // A different profile cannot prove what was previously written.
    state["profiles"][0]["secret"] = "changed-after-switch".into();
    fs::write(&store, serde_json::to_vec(&state).unwrap()).unwrap();
    assert_eq!(status()["recovery"], "unverified");
    assert_eq!(status()["modified"], true);
    fs::write(&store, &saved).unwrap();
    fs::write(
        &path,
        edited.replace("provider.example", "elsewhere.example"),
    )
    .unwrap();
    assert_eq!(status()["recovery"], "managed_changed");
    fs::write(&path, &edited).unwrap();
    let done = run(
        &home,
        &[
            "api",
            "restore",
            "opencode",
            "--keep-edits",
            "--version",
            preview["version"].as_str().unwrap(),
        ],
    );
    assert_eq!(done["applied"], true);
    let actual: Value = serde_json::from_slice(&fs::read(&path).unwrap()).unwrap();
    assert_eq!(actual, serde_json::json!({"theme":"dark","keep":true}));
}

#[test]
fn old_profile_can_target_opencode_two_without_overwriting_implicit_config_json() {
    let tmp = tempfile::tempdir().unwrap();
    let home = tmp.path().canonicalize().unwrap();
    let dir = home.join(".config/opencode");
    fs::create_dir_all(&dir).unwrap();
    fs::create_dir(home.join(".turnraft")).unwrap();
    let legacy = dir.join("config.json");
    let modern = dir.join("opencode.json");
    let old = r#"{"provider":{"other":{}}}"#;
    fs::write(&legacy, old).unwrap();
    let mut state = fixture()["profiles"]["opencode"]["state"].clone();
    state["backup"] = Value::Null;
    fs::write(home.join(".turnraft/opencode.json"), state.to_string()).unwrap();
    let id = state["profiles"][0]["profile"]["id"].as_str().unwrap();
    let attempt = |args: &[&str], explicit: bool| {
        let mut cmd = Command::new(env!("CARGO_BIN_EXE_turnraft"));
        cmd.env_clear().env("HOME", &home).current_dir(&home);
        if explicit {
            cmd.env("OPENCODE_CONFIG", &legacy);
        }
        let result = cmd.args(args).arg("--json").output().unwrap();
        for data in [&result.stdout, &result.stderr] {
            assert!(!String::from_utf8_lossy(data).contains("turnraft-synthetic-only"));
        }
        result
    };
    let ambiguous = attempt(&["api", "switch", "opencode", id], false);
    assert!(!ambiguous.status.success());
    assert!(String::from_utf8_lossy(&ambiguous.stderr).contains("--format"));
    let args = ["api", "switch", "opencode", id, "--format", "v2"];
    let preview = run(&home, &args);
    assert_eq!(preview["path"], modern.to_str().unwrap());
    assert!(!modern.exists());
    let mut confirm = args.to_vec();
    confirm.extend(["--version", preview["version"].as_str().unwrap()]);
    assert_eq!(run(&home, &confirm)["applied"], true);
    assert_eq!(
        run(&home, &["api", "status", "opencode"])["opencode_format"],
        "v2"
    );
    assert_eq!(fs::read_to_string(&legacy).unwrap(), old);
    let restore = run(&home, &["api", "restore", "opencode"]);
    run(
        &home,
        &[
            "api",
            "restore",
            "opencode",
            "--version",
            restore["version"].as_str().unwrap(),
        ],
    );
    assert!(!modern.exists());
    assert_eq!(fs::read_to_string(&legacy).unwrap(), old);

    // An explicit override with the same basename must stay the target.
    assert!(!attempt(&args, true).status.success());
    fs::write(&legacy, "{}").unwrap();
    let output = attempt(&args, true);
    assert!(output.status.success());
    let explicit: Value = serde_json::from_slice(&output.stdout).unwrap();
    assert_eq!(explicit["path"], legacy.to_str().unwrap());
    assert!(!modern.exists());
}
