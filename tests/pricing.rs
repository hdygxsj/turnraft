//! CLI totals must use request-level tiers and distinguish missing rates from zero.
use serde_json::{json, Value};
use std::{fs, process::Command};

#[test]
fn daily_totals_keep_request_rates_and_unknown_coverage() {
    let root = tempfile::tempdir().unwrap();
    let folder = root.path().join(".claude/projects/demo");
    fs::create_dir_all(&folder).unwrap();
    let file = folder.join("00000000-0000-4000-8000-000000000001.jsonl");
    let mut lines = String::new();
    let mut emit = |id: &str, model: &str, usage: Value| {
        let record = json!({"type":"assistant","cwd":"/example","timestamp":"2026-06-10T12:00:00Z",
            "message":{"id":id,"model":model,"usage":usage}});
        lines.push_str(&record.to_string());
        lines.push('\n');
    };
    // Neither request crosses the tier even though the combined day does.
    for id in ["a", "b", "b"] {
        emit(
            id,
            "claude-haiku-5-5",
            json!({"input_tokens":90000,"output_tokens":1000}),
        );
    }
    emit(
        "c",
        "claude-sonnet-4-6",
        json!({"cache_creation_input_tokens":300,"cache_creation":{"ephemeral_5m_input_tokens":200,"ephemeral_1h_input_tokens":100}}),
    );
    emit("d", "local-only", json!({"input_tokens":3000}));
    fs::write(file, lines).unwrap();
    let output = Command::new(env!("CARGO_BIN_EXE_turnraft"))
        .env_clear()
        .env("HOME", root.path())
        .env("CLAUDE_CONFIG_DIR", root.path().join(".claude"))
        .env("CODEX_HOME", root.path().join(".codex"))
        .env("TURNRAFT_QODER_HOME", root.path().join(".qoder"))
        .env("TURNRAFT_NEW_QODER_DB", root.path().join("new.sqlite"))
        .env("TURNRAFT_OPENCODE_DB", root.path().join("open.sqlite"))
        .args(["usage", "--json"])
        .output()
        .unwrap();
    assert!(output.status.success());
    let usage: Value = serde_json::from_slice(&output.stdout).unwrap();
    assert_eq!(usage["total"], 185300);
    assert_eq!(usage["unpriced_tokens"], 3000);
    assert_eq!(usage["cost_usd"], 0.02035);
    let rows = usage["rows"].as_array().unwrap();
    assert_eq!(rows.len(), 3);
    assert_eq!(
        rows.iter().find(|r| r["model"] == "local-only").unwrap()["cost_usd"],
        Value::Null
    );
}
