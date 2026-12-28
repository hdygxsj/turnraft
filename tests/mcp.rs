#![cfg(unix)]
use serde_json::{json, Value};
use std::{
    fs,
    os::unix::fs::{symlink, PermissionsExt},
    path::Path,
    process::Command,
};

fn check(home: &Path) -> Command {
    let mut cmd = Command::new(env!("CARGO_BIN_EXE_turnraft"));
    cmd.current_dir(home)
        .env_clear()
        .env("HOME", home)
        .env("PATH", ":.:relative:/usr/bin:/bin")
        .arg("mcp-check");
    cmd
}

fn install(path: &Path) {
    fs::create_dir_all(path.parent().unwrap()).unwrap();
    fs::write(path, "#!/bin/sh\n/usr/bin/touch launched\n").unwrap();
    fs::set_permissions(path, fs::Permissions::from_mode(0o700)).unwrap();
}

#[test]
fn command_checks_never_run_binaries_or_print_arguments_urls_paths_or_env() {
    let tmp = tempfile::tempdir().unwrap();
    let home = tmp.path().canonicalize().unwrap();
    let cmd = "private-cli";
    for path in [
        "private-current",
        "relative/private-relative",
        ".local/bin/private-cli",
        ".nvm/versions/node/v9.0.0/bin/private-cli",
        ".nvm/versions/node/garbage/bin/private-other",
    ] {
        install(&home.join(path));
    }
    let blocked = home.join(".local/bin/private-cli");
    fs::set_permissions(&blocked, fs::Permissions::from_mode(0o600)).unwrap();
    let link = home.join("private-symlink");
    symlink(home.join("private-current"), &link).unwrap();
    let body = json!({"mcpServers":{
        "good":{"command":cmd,"args":["private-argument"],"env":{"PRIVATE_KEY":"private-value"}},
        "system":{"command":"sh"},
        "linked":{"command":link},
        "permission":{"command":blocked},
        "directory":{"command":home},
        "relative":{"command":"./private-current"},
        "here":{"command":"private-current"},
        "other":{"command":"private-relative"},
        "bad-node":{"command":"private-other"},
        "invalid":{"command":"  "},
        "remote":{"url":"http://127.0.0.1:1/private-endpoint"},
        "mixed":{"command":"sh","url":"https://private.example"},
        "off":{"command":"private-disabled","enabled":false}
    }})
    .to_string();
    let file = home.join(".claude.json");
    fs::write(&file, &body).unwrap();
    for strict in [false, true] {
        let mut cmd = check(&home);
        cmd.args(["claude", "--json"]);
        if strict {
            cmd.arg("--strict");
        }
        let out = cmd.output().unwrap();
        assert_eq!(out.status.success(), !strict);
        let text = String::from_utf8(out.stdout).unwrap();
        assert!(
            !text.contains("private")
                && !text.contains("PRIVATE")
                && !text.contains(home.to_str().unwrap())
        );
        let report: Value = serde_json::from_str(&text).unwrap();
        let item = |name: &str| {
            report["items"]
                .as_array()
                .unwrap()
                .iter()
                .find(|s| s["name"] == name)
                .unwrap()
        };
        assert_eq!(report["issues"], 8);
        for (name, status) in [
            ("permission", "not_executable"),
            ("directory", "not_executable"),
            ("off", "disabled"),
            ("invalid", "invalid"),
            ("mixed", "invalid"),
            ("relative", "relative"),
            ("remote", "remote"),
            ("here", "missing"),
            ("other", "missing"),
            ("bad-node", "missing"),
        ] {
            assert_eq!(item(name)["status"], status, "{name}");
        }
        assert_eq!(item("good")["source"], "nvm");
        assert_eq!(item("system")["source"], "path");
        assert_eq!(item("linked")["source"], "absolute");
    }
    let output = check(&home).arg("claude").output().unwrap();
    assert!(output.status.success());
    assert!(!String::from_utf8(output.stdout)
        .unwrap()
        .contains("private"));
    assert!(!home.join("launched").exists() && !home.join(".turnraft").exists());
    assert_eq!(fs::read_to_string(file).unwrap(), body);
}

#[test]
fn check_scope_is_explicit_and_invalid_settings_fail_closed() {
    let tmp = tempfile::tempdir().unwrap();
    let home = tmp.path().canonicalize().unwrap();
    let project = home.join("test project");
    let sessions = home.join(".codex/sessions/2026/01/01");
    fs::create_dir_all(&sessions).unwrap();
    fs::create_dir_all(project.join(".cursor")).unwrap();
    fs::create_dir_all(home.join(".cursor")).unwrap();
    install(&home.join(".local/bin/turnraft-demo"));
    fs::write(
        sessions.join("rollout-test-87aaa56b-a142-4796-9999-010203040506.jsonl"),
        format!(
            "{}\n{}\n",
            json!({"type":"session_meta","payload":{"cwd":project}}),
            json!({"type":"event_msg","payload":{"type":"user_message","message":"demo"}})
        ),
    )
    .unwrap();
    fs::write(home.join(".cursor/mcp.json"), "invalid private settings").unwrap();
    fs::write(
        project.join(".cursor/mcp.json"),
        r#"{"mcpServers":{"local":{"command":"turnraft-demo"}}}"#,
    )
    .unwrap();
    let out = check(&home)
        .args(["cursor", "--strict", "--project"])
        .arg(&project)
        .arg("--json")
        .output()
        .unwrap();
    assert!(out.status.success(), "{:?}", out.stderr);
    assert_eq!(
        serde_json::from_slice::<Value>(&out.stdout).unwrap(),
        json!({"issues":0,"items":[{"name":"local","status":"found","source":"user"}]})
    );
    let out = check(&home).arg("cursor").output().unwrap();
    assert!(!out.status.success() && !String::from_utf8(out.stderr).unwrap().contains("private"));
    assert!(!check(&home)
        .args(["cursor", "--project"])
        .arg(&home)
        .output()
        .unwrap()
        .status
        .success());
    fs::write(
        home.join(".codex/config.toml"),
        "[mcp_servers.ok]\ncommand = '/bin/sh'",
    )
    .unwrap();
    assert!(check(&home)
        .args(["codex", "--strict"])
        .output()
        .unwrap()
        .status
        .success());
    assert!(!home.join("launched").exists());
}

#[test]
fn opencode_custom_file_checks_both_layouts_without_exposing_nested_values() {
    let tmp = tempfile::tempdir().unwrap();
    let home = tmp.path().canonicalize().unwrap();
    let path = home.join("private.jsonc");
    for (table, switch) in [("", "enabled"), ("servers", "disabled")] {
        let items = json!({
            "web":{"type":"remote","url":"https://example.com/private","headers":{"KEY":"hidden"}},
            "tool":{"type":"local","command":["sh","hidden"],"environment":{"TOKEN":"hidden"}},
            "paused":{"type":"local","command":["missing"],(switch):switch=="disabled"}
        });
        let data = if table.is_empty() {
            items
        } else {
            json!({"servers":items})
        };
        let text = format!("{{ // sample\n \"mcp\": {data},\n}}");
        fs::write(&path, &text).unwrap();
        let out = check(&home)
            .env("OPENCODE_CONFIG", &path)
            .args(["opencode", "--strict", "--json"])
            .output()
            .unwrap();
        assert!(out.status.success(), "{:?}", out.stderr);
        let got: Value = serde_json::from_slice(&out.stdout).unwrap();
        assert_eq!(
            got,
            json!({"items":[
            {"name":"paused","status":"disabled"},
            {"name":"tool","status":"found","source":"path"},
            {"name":"web","status":"remote"}
        ],"issues":0})
        );
        assert_eq!(fs::read_to_string(&path).unwrap(), text);
    }
    assert!(!home.join(".turnraft").exists());
}

#[test]
fn opencode_catalog_and_file_selection_are_scoped_and_redacted() {
    let tmp = tempfile::tempdir().unwrap();
    let home = tmp.path().canonicalize().unwrap();
    let dir = home.join(".config/opencode");
    fs::create_dir_all(&dir).unwrap();
    let explicit = home.join("private-location.jsonc");
    fs::write(&explicit, "{}").unwrap();
    fs::write(dir.join("opencode.jsonc"), "{malformed").unwrap();
    fs::write(dir.join("opencode.json"), r#"{"mcp":{"servers":{"secret-name":{"type":"local","command":["sh","private-argument"]}}}}"#).unwrap();
    let cli = |args: &[&str]| {
        check(&home)
            .env("OPENCODE_CONFIG", &explicit)
            .arg("opencode")
            .arg("--json")
            .args(args)
            .output()
            .unwrap()
    };
    let out = cli(&["--files"]);
    assert!(out.status.success(), "{:?}", out.stderr);
    let catalog: Value = serde_json::from_slice(&out.stdout).unwrap();
    assert_eq!(
        catalog,
        json!({"selected":"OPENCODE_CONFIG","files":[
            {"file":"OPENCODE_CONFIG","exists":true,"layout":null,"count":0},
            {"file":"opencode.jsonc","exists":true,"invalid":true},
            {"file":"opencode.json","exists":true,"layout":"servers","count":1}
        ]})
    );
    let out = cli(&["--file", "opencode.json", "--strict"]);
    assert!(out.status.success());
    let result: Value = serde_json::from_slice(&out.stdout).unwrap();
    assert_eq!(result["items"][0]["name"], "secret-name");
    assert!(!result.to_string().contains("private-argument"));
    for bad in [
        "../opencode.json",
        "config.json",
        "opencode.jsonc",
        explicit.to_str().unwrap(),
    ] {
        assert!(!cli(&["--file", bad]).status.success());
    }
    assert!(!check(&home)
        .args(["codex", "--files"])
        .output()
        .unwrap()
        .status
        .success());
    assert!(!home.join(".turnraft").exists());
}
