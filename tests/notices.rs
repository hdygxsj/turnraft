#![cfg(unix)]
use serde_json::{json, Value};
use std::{
    fs,
    io::Write,
    os::unix::fs::{symlink, PermissionsExt},
    path::Path,
    process::{Command, Stdio},
};
use turnraft::desk::{post_notice, run, NoticeLevel};

// Run the desk API in its own process. No changes to HOME in parallel tests.
fn isolated(name: &str) -> bool {
    if std::env::var_os("TURNRAFT_NOTICE_TEST").is_some() {
        let path = std::env::current_dir().unwrap();
        assert_eq!(dirs::home_dir().unwrap(), path);
        assert!(path
            .file_name()
            .unwrap()
            .to_str()
            .unwrap()
            .starts_with("turnraft-notices-"));
        return true;
    }
    let tmp = tempfile::Builder::new()
        .prefix("turnraft-notices-")
        .tempdir()
        .unwrap();
    let path = tmp.path().canonicalize().unwrap();
    let result = Command::new(std::env::current_exe().unwrap())
        .args(["--exact", name, "--nocapture"])
        .env_clear()
        .env("HOME", &path)
        .env("TURNRAFT_NOTICE_TEST", "1")
        .current_dir(path)
        .output()
        .unwrap();
    assert!(
        result.status.success(),
        "{}",
        String::from_utf8_lossy(&result.stderr)
    );
    assert!(String::from_utf8_lossy(&result.stdout).contains("1 passed"));
    false
}
fn cli() -> Command {
    let mut cmd = Command::new(env!("CARGO_BIN_EXE_turnraft"));
    cmd.env_clear()
        .env("HOME", std::env::current_dir().unwrap())
        .args(["notify", "--json"]);
    cmd
}
fn list() -> Value {
    run(json!({"op":"app_notices","action":"list"})).unwrap()["items"].take()
}
fn ack(ids: Value) -> anyhow::Result<Value> {
    run(json!({"op":"app_notices","action":"ack","ids":ids}))
}
const FILE: &str = ".turnraft/inbox/pending.json";

#[test]
fn cli_pipe_masking_and_ack_are_private_and_replay_safe() {
    if !isolated("cli_pipe_masking_and_ack_are_private_and_replay_safe") {
        return;
    }
    assert_eq!(list(), json!([]));
    assert!(!Path::new(".turnraft").exists());
    let mut proc = cli()
        .args(["--app", "本地构建", "--level", "warning"])
        .stdin(Stdio::piped())
        .stdout(Stdio::piped())
        .spawn()
        .unwrap();
    proc.stdin
        .take()
        .unwrap()
        .write_all(b"Action required: token=secret-value\r\n")
        .unwrap();
    let result = proc.wait_with_output().unwrap();
    assert!(result.status.success());
    let receipt: Value = serde_json::from_slice(&result.stdout).unwrap();
    assert_eq!(receipt["masked"], true);
    assert!(receipt.get("title").is_none());
    let queue = list();
    assert_eq!(
        queue,
        json!([{"id":receipt["id"],"time":receipt["time"],"app":"本地构建","title":"Action required: [REDACTED]","level":"warning"}])
    );
    assert!(!fs::read_to_string(FILE).unwrap().contains("secret-value"));
    for path in [FILE, ".turnraft/inbox", ".turnraft/inbox/pending.lock"] {
        assert_eq!(fs::metadata(path).unwrap().permissions().mode() & 0o077, 0);
    }
    assert_eq!(queue, list());
    let mut later = cli();
    let result = later
        .args(["--app", "Tests", "--title", "42 passed"])
        .output()
        .unwrap();
    assert!(result.status.success());
    let id = receipt["id"].clone();
    assert!(ack(json!([id, "bad-id"])).is_err());
    assert_eq!(list().as_array().unwrap().len(), 2);
    assert_eq!(ack(json!([id, id])).unwrap()["removed"], 1);
    assert_eq!(ack(json!([id])).unwrap()["removed"], 0);
    assert_eq!(list()[0]["title"], "42 passed");
    assert_eq!(list()[0]["level"], "info");
    assert!(run(json!({"op":"app_notices","action":"post","title":"no"})).is_err());
}

#[test]
fn concurrent_writers_keep_each_id_and_expire_old_items() {
    if !isolated("concurrent_writers_keep_each_id_and_expire_old_items") {
        return;
    }
    let workers = (0..10)
        .map(|i| {
            cli()
                .args([
                    "--app",
                    "CI",
                    "--level",
                    "success",
                    "--title",
                    &format!("Build {i}"),
                ])
                .stdout(Stdio::piped())
                .spawn()
                .unwrap()
        })
        .collect::<Vec<_>>();
    for worker in workers {
        let receipt = worker.wait_with_output().unwrap();
        assert!(receipt.status.success());
        let id = serde_json::from_slice::<Value>(&receipt.stdout).unwrap()["id"].clone();
        assert!(list().as_array().unwrap().iter().any(|v| v["id"] == id));
    }
    assert_eq!(list().as_array().unwrap().len(), 10);
    for i in 0..101 {
        post_notice("CI", &format!("Check {i}"), NoticeLevel::Info).unwrap();
    }
    let mut queue = list();
    let items = queue.as_array_mut().unwrap();
    assert_eq!(items.len(), 100);
    assert_eq!(items[0]["title"], "Check 1");
    assert_eq!(items[99]["title"], "Check 100");
    assert!(items
        .windows(2)
        .all(|w| w[0]["time"].as_i64() <= w[1]["time"].as_i64()));
    // Rows already on disk may have timestamps ahead of the corrected clock.
    for item in items.iter_mut() {
        item["time"] = json!(4_102_444_800_000i64);
    }
    fs::write(FILE, serde_json::to_vec(&queue).unwrap()).unwrap();
    let latest = post_notice("CI", "Retained after clock change", NoticeLevel::Warning).unwrap();
    let mut queue = list();
    let items = queue.as_array_mut().unwrap();
    assert_eq!(items[0]["id"], json!(latest.id));
    assert_eq!(items[1]["title"], "Check 2");
    items[0]["time"] = json!(1);
    fs::write(FILE, serde_json::to_vec(&queue).unwrap()).unwrap();
    assert_eq!(list().as_array().unwrap().len(), 99);
    assert_eq!(
        serde_json::from_slice::<Value>(&fs::read(FILE).unwrap()).unwrap(),
        list()
    );
}

#[test]
fn reject_oversized_or_multiline_notices_and_unsafe_paths() {
    if !isolated("reject_oversized_or_multiline_notices_and_unsafe_paths") {
        return;
    }
    let post = || post_notice("CI", "Ready", NoticeLevel::Info);
    for (app, title) in [
        (" ", "Ready"),
        ("token=secret-value", "Ready"),
        ("Tests", ""),
        ("CI", "one\ntwo"),
        ("CI", "a\u{202e}b"),
        ("CI", &"a".repeat(161)),
        (&"b".repeat(49), "Done"),
    ] {
        let output = cli()
            .args(["--app", app, "--title", title])
            .output()
            .unwrap();
        assert!(!output.status.success());
        assert!(!String::from_utf8_lossy(&output.stderr).contains("secret-value"));
    }
    assert!(!Path::new(".turnraft").exists());
    fs::create_dir("outside").unwrap();
    symlink("outside", ".turnraft").unwrap();
    assert!(post().is_err());
    assert!(fs::read_dir("outside").unwrap().next().is_none());
    fs::remove_file(".turnraft").unwrap();
    fs::create_dir(".turnraft").unwrap();
    fs::set_permissions(".turnraft", fs::Permissions::from_mode(0o700)).unwrap();
    symlink("../outside", ".turnraft/inbox").unwrap();
    assert!(post().is_err());
    fs::remove_file(".turnraft/inbox").unwrap();
    post().unwrap();
    fs::rename(FILE, "saved").unwrap();
    symlink("../../saved", FILE).unwrap();
    assert!(post().is_err());
    assert!(run(json!({"op":"app_notices","action":"list"})).is_err());
    fs::remove_file(FILE).unwrap();
    fs::hard_link("saved", FILE).unwrap();
    assert!(post().is_err());
    fs::remove_file(FILE).unwrap();
    fs::rename("saved", FILE).unwrap();
    fs::set_permissions(FILE, fs::Permissions::from_mode(0o644)).unwrap();
    assert!(post().is_err());
    fs::set_permissions(FILE, fs::Permissions::from_mode(0o600)).unwrap();
    fs::write(FILE, b"[broken").unwrap();
    assert!(post().is_err());
    assert_eq!(fs::read(FILE).unwrap(), b"[broken");
}
