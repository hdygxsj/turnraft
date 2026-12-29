#![cfg(unix)]
use serde_json::{json, Value};
use std::{fs, process::Command};

#[test]
fn isolated_copy_reads_native_blocks_in_both_directions_and_cleans_up() {
    let tmp = tempfile::tempdir().unwrap();
    let scratch = tmp.path().join("scratch");
    let home = tmp.path().join("home");
    let private = home.join("private");
    fs::create_dir(&scratch).unwrap();
    fs::create_dir_all(&private).unwrap();
    // An invalid active client configuration must not affect the demo.
    let config = private.join("config.toml");
    fs::write(&config, "private-canary=[").unwrap();
    for (from, to, language) in [("codex", "claude", "zh"), ("claude", "codex", "en")] {
        let run = |preview: bool| {
            let mut cmd = Command::new(env!("CARGO_BIN_EXE_turnraft"));
            cmd.env_clear()
                .current_dir(&home)
                .env("HOME", &home)
                .env("TMPDIR", &scratch)
                .env("CODEX_HOME", &private)
                .env("CLAUDE_CONFIG_DIR", &private)
                .env("PATH", "")
                .args(["demo", "--from", from, "--language", language, "--json"]);
            if preview {
                cmd.arg("--dry-run");
            }
            let output = cmd.output().unwrap();
            assert!(
                output.status.success(),
                "{}",
                String::from_utf8_lossy(&output.stderr)
            );
            assert!(output.stderr.is_empty());
            let text = String::from_utf8(output.stdout).unwrap();
            assert!(
                !text.contains("private-canary") && !text.contains(tmp.path().to_str().unwrap())
            );
            assert_eq!(fs::read_dir(&scratch).unwrap().count(), 0);
            assert_eq!(fs::read_dir(&home).unwrap().count(), 1);
            assert_eq!(fs::read_dir(&private).unwrap().count(), 1);
            assert_eq!(fs::read_to_string(&config).unwrap(), "private-canary=[");
            serde_json::from_str::<Value>(&text).unwrap()
        };
        let preview = run(true);
        assert!(preview["verification"].is_null());
        assert_eq!(preview["copied_tools"], json!([]));
        let actual = run(false);
        assert_eq!(actual["from"], from);
        assert_eq!(actual["to"], to);
        assert_eq!(actual["messages"], preview["messages"]);
        assert_eq!(actual["source_tools"], preview["source_tools"]);
        assert_eq!(actual["text_count"], 4);
        assert_eq!(actual["native_pairs"], 1);
        assert!(actual["messages"][5]["text"]
            .as_str()
            .unwrap()
            .contains(if language == "zh" { "15 元" } else { "¥15" }));
        let check = &actual["verification"];
        assert_eq!(check["status"], "match");
        assert_eq!(check["current"], check["saved"]);
        assert_eq!(
            check["current"],
            json!({"records":6,"calls":1,"results":1,"messages":4,"images":0})
        );
        let (codex, claude) = if from == "codex" {
            (&actual["source_tools"], &actual["copied_tools"])
        } else {
            (&actual["copied_tools"], &actual["source_tools"])
        };
        assert_eq!(codex[0]["type"], "function_call");
        assert_eq!(codex[1]["type"], "function_call_output");
        assert_eq!(claude[0]["type"], "tool_use");
        assert_eq!(claude[1]["type"], "tool_result");
        assert_eq!(codex[0]["call_id"], codex[1]["call_id"]);
        assert_eq!(claude[0]["id"], claude[1]["tool_use_id"]);
        assert_eq!(codex[0]["call_id"], claude[0]["id"]);
        assert_eq!(
            serde_json::from_str::<Value>(codex[0]["arguments"].as_str().unwrap()).unwrap(),
            claude[0]["input"]
        );
        assert_eq!(codex[1]["output"], claude[1]["content"]);
    }
}

#[test]
fn demo_rejects_real_session_ids_and_caller_supplied_paths() {
    assert!(turnraft::demo("codex:real", false, false).is_err());
    assert!(turnraft::demo("../claude", false, false).is_err());
}
