//! Exercise the public CLI without reading or modifying the user's skill folders.
#![cfg(unix)]

use std::{fs, process::Command};

#[test]
fn skill_commands_share_a_single_qoder_folder_and_respect_dry_run() {
    let tmp = tempfile::tempdir().unwrap();
    let home = tmp.path();
    let source = home.join(".codex/skills/example");
    fs::create_dir_all(&source).unwrap();
    fs::write(source.join("SKILL.md"), "# Demo").unwrap();

    let run = |args: &[&str]| {
        let output = Command::new(env!("CARGO_BIN_EXE_turnraft"))
            .env_clear()
            .env("HOME", home)
            .args(["skills", "--json"])
            .args(args)
            .output()
            .unwrap();
        assert!(
            output.status.success(),
            "{}",
            String::from_utf8_lossy(&output.stderr)
        );
        serde_json::from_slice::<serde_json::Value>(&output.stdout).unwrap()
    };
    let dest = home.join(".qoder/skills/example");
    assert_eq!(
        run(&["copy", "codex:example", "--to", "new-qoder", "--dry-run"])["dry_run"],
        true
    );
    assert!(!dest.exists());
    run(&["copy", "codex:example", "--to", "new-qoder"]);
    assert_eq!(run(&["list"])["items"].as_array().unwrap().len(), 2);
    assert_eq!(run(&["show", "qoder-cli:example"])["markdown"], "# Demo");
    run(&["disable", "new-qoder:example"]);
    assert!(!dest.exists());
    assert_eq!(
        run(&["show", "qoder-cli:example", "--disabled"])["skill"]["key"]["disabled"],
        true
    );
    run(&["enable", "qoder-cli:example"]);
    for folder in [dest, source] {
        assert_eq!(
            fs::read_to_string(folder.join("SKILL.md")).unwrap(),
            "# Demo"
        );
    }
}
