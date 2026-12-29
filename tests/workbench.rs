#![cfg(unix)]
use serde_json::{json, Value};
use std::{
    fs,
    io::{Read, Write},
    path::Path,
    process::Command,
};
use turnraft::desk::{export, run};

// Run each test body in its own process so even parallel tests only see mock agent homes.
fn sandbox(name: &str) -> bool {
    if std::env::var_os("TURNRAFT_TEST_SANDBOX").is_some() {
        assert_eq!(std::env::current_dir().unwrap(), dirs::home_dir().unwrap());
        assert!(std::env::current_dir()
            .unwrap()
            .file_name()
            .unwrap()
            .to_string_lossy()
            .starts_with("turnraft-qa-"));
        return true;
    }
    let tmp = tempfile::Builder::new()
        .prefix("turnraft-qa-")
        .tempdir()
        .unwrap();
    let dir = tmp.path().canonicalize().unwrap();
    let mut command = Command::new(std::env::current_exe().unwrap());
    command.args(["--exact", name, "--nocapture"]).env_clear();
    if matches!(name, "native_opencode_mcp" | "native_opencode_v2_mcp") {
        command
            .arg("--ignored")
            .env("PATH", std::env::var_os("PATH").unwrap())
            .env("HTTP_PROXY", "http://127.0.0.1:1")
            .env("HTTPS_PROXY", "http://127.0.0.1:1")
            .env("OPENCODE_DISABLE_AUTOUPDATE", "1")
            .env("OPENCODE_DISABLE_MODELS_FETCH", "1")
            .env("OPENCODE_DISABLE_DEFAULT_PLUGINS", "1")
            .env("OPENCODE_DISABLE_LSP_DOWNLOAD", "1");
    }
    let child = command
        .env("HOME", &dir)
        .env("TURNRAFT_TEST_SANDBOX", "yes")
        .current_dir(&dir)
        .output()
        .unwrap();
    assert!(
        child.status.success(),
        "{}",
        String::from_utf8_lossy(&child.stderr)
    );
    assert!(String::from_utf8_lossy(&child.stdout).contains("1 passed"));
    false
}
fn put(path: &str, text: &str) {
    fs::create_dir_all(Path::new(path).parent().unwrap()).unwrap();
    fs::write(path, text).unwrap();
}
fn commit(mut req: Value) -> Value {
    let p = run(req.clone()).unwrap();
    req["version"] = p["version"].clone();
    run(req).unwrap()
}
#[test]
fn mcp_batch_and_snapshots() {
    if !sandbox("mcp_batch_and_snapshots") {
        return;
    }
    put(".codex/config.toml","[mcp_servers.docs]\nurl='https://example.org/mcp'\n[mcp_servers.tools]\ncommand='git'\nargs=['status']\n[mcp_servers.tools.env]\nTOP_SECRET='never-render'\n");
    let file = ".claude.json";
    let native = r#"{"keep":42,"secret":"never-render"}"#;
    put(file, native);
    let batch = json!({"kind":"mcp","op":"copy_set","app":"claude","from":"codex","names":["docs","tools"]});
    let plan = run(batch.clone()).unwrap();
    assert!(!plan.to_string().contains("never-render"));
    assert_eq!(fs::read_to_string(file).unwrap(), native);
    commit(batch);
    let loaded = || serde_json::from_str::<Value>(&fs::read_to_string(file).unwrap()).unwrap();
    assert_eq!(loaded()["keep"], 42);
    assert_eq!(loaded()["mcpServers"]["docs"]["type"], "http");
    assert!(loaded()["mcpServers"]["tools"]["env"].is_null());
    let h = run(json!({"kind":"mcp","op":"history","app":"claude"})).unwrap();
    let restore = json!({"kind":"mcp","op":"restore","app":"claude","id":h[0]["id"]});
    let mut stale = restore.clone();
    stale["version"] = run(restore.clone()).unwrap()["version"].clone();
    let env = json!({"kind":"mcp","op":"env","app":"claude","name":"tools","variable":"SECRET","value":"other-hidden"});
    assert!(!commit(env).to_string().contains("other-hidden"));
    assert!(run(stale).is_err());
    commit(json!({"kind":"mcp","op":"toggle","app":"claude","name":"tools","enable":false}));
    let catalog = run(json!({"kind":"mcp","op":"get","app":"claude"})).unwrap();
    let off = catalog["items"]
        .as_array()
        .unwrap()
        .iter()
        .find(|x| x["name"] == "tools")
        .unwrap();
    assert_eq!(off["enabled"], false);
    commit(
        json!({"kind":"mcp","op":"toggle","app":"claude","name":"tools","enable":true,"id":off["id"]}),
    );
    assert_eq!(
        loaded()["mcpServers"]["tools"]["env"]["SECRET"],
        "other-hidden"
    );
    commit(restore);
    assert_eq!(fs::read_to_string(file).unwrap(), native);
}
#[test]
fn skill_sync_preserves_previous_files() {
    if !sandbox("skill_sync_preserves_previous_files") {
        return;
    }
    put(".codex/skills/paint/SKILL.md", "New");
    put(".claude/skills/paint/SKILL.md", "Original");
    let req = json!({"op":"install","key":{"app":"codex","dir":"paint"},"to":"claude"});
    let mut stale = req.clone();
    stale["version"] = run(req.clone()).unwrap()["version"].clone();
    put(".claude/skills/paint/file", "Changed");
    assert!(run(stale).is_err());
    let result = commit(req.clone());
    let backup = Path::new(result["backup"].as_str().unwrap());
    assert_eq!(fs::read_to_string(backup.join("file")).unwrap(), "Changed");
    assert_eq!(
        fs::read_to_string(backup.join("SKILL.md")).unwrap(),
        "Original"
    );
    assert_eq!(run(req).unwrap()["same"], true);
    assert!(run(json!({"op":"install","location":std::env::current_dir().unwrap(),"subdir":"../","to":"claude"})).is_err());
}
#[test]
fn mcp_handshake_only() {
    if !sandbox("mcp_handshake_only") {
        return;
    }
    let listener = std::net::TcpListener::bind("127.0.0.1:0").unwrap();
    let url = format!("http://{}/mcp", listener.local_addr().unwrap());
    let server = std::thread::spawn(move || {
        let (mut stream, _) = listener.accept().unwrap();
        let mut buf = [0u8; 4096];
        let mut body = String::new();
        while !body.contains("initialize") {
            let n = stream.read(&mut buf).unwrap();
            assert!(n > 0);
            body.push_str(&String::from_utf8_lossy(&buf[..n]));
        }
        assert!(body.starts_with("POST /mcp ") && !body.contains("tools/call"));
        let reply = r#"{"jsonrpc":"2.0","id":1,"result":{"protocolVersion":"2025-06-18"}}"#;
        write!(stream,"HTTP/1.1 200 OK\r\nContent-Type: application/json\r\nContent-Length: {}\r\nConnection: close\r\n\r\n{}",reply.len(),reply).unwrap()
    });
    commit(json!({"kind":"mcp","op":"add","app":"codex","name":"local","server":{"url":url}}));
    let v = run(json!({"kind":"mcp","op":"probe","app":"codex","name":"local"})).unwrap();
    assert_eq!(v["protocol"], "2025-06-18");
    server.join().unwrap();
}
#[test]
fn indexed_messages_exports_and_project_boundaries() {
    if !sandbox("indexed_messages_exports_and_project_boundaries") {
        return;
    }
    let cwd = std::env::current_dir().unwrap().join("project");
    fs::create_dir_all(&cwd).unwrap();
    let src = ".codex/sessions/2026/01/01/rollout-test-87aaa56b-a142-4796-9999-010203040506.jsonl";
    let ts = chrono::Utc::now().to_rfc3339();
    let lines = [
        json!({"type":"session_meta","payload":{"cwd":cwd}}),
        json!({"type":"response_item","payload":{"type":"message","role":"user","content":[{"type":"input_text","text":"Searchable <script> password=never-render"}]}}),
        json!({"type":"event_msg","timestamp":ts,"payload":{"type":"task_complete"}}),
    ];
    put(
        src,
        &lines
            .iter()
            .map(Value::to_string)
            .collect::<Vec<_>>()
            .join("\n"),
    );
    let hits = run(json!({"op":"search","query":"searchABLE"})).unwrap();
    assert_eq!(hits["items"][0]["index"], 0);
    assert_eq!(hits["counts"]["user"], 1);
    let empty =
        run(json!({"op":"search","query":"searchABLE","kind":"call","page_size":5})).unwrap();
    assert_eq!(empty["counts"], hits["counts"]);
    assert_eq!(empty["total"], 0);
    assert_eq!(empty["items"], json!([]));
    for arg in [
        json!({"kind":"typo"}),
        json!({"page":0}),
        json!({"page_size":501}),
        json!({"page_size":"5"}),
        json!({"snapshot":"wrong"}),
    ] {
        let mut request = json!({"op":"search","query":"searchABLE"});
        request
            .as_object_mut()
            .unwrap()
            .extend(arg.as_object().unwrap().clone());
        assert!(run(request).is_err());
    }
    let completed = run(json!({"op":"completed","since":0})).unwrap();
    assert_eq!(completed["keys"].as_array().unwrap().len(), 1);
    let p = turnraft::Library::local()
        .unwrap()
        .preview(hits["items"][0]["row"]["key"].as_str().unwrap())
        .unwrap();
    for fmt in ["json", "md", "html"] {
        let data = export(&p.chat, fmt, true).unwrap();
        assert!(!data.contains("never-render"));
        assert!(data.contains("[REDACTED]"));
        if fmt == "html" {
            assert!(!data.contains("<script>"))
        }
    }
    commit(
        json!({"kind":"rules","app":"claude","project":cwd,"op":"edit","hash":"absent","text":"hi"}),
    );
    assert_eq!(fs::read_to_string(cwd.join("CLAUDE.md")).unwrap(), "hi");
    assert!(run(
        json!({"kind":"rules","app":"cursor","project":cwd,"op":"get","file":"../other.mdc"})
    )
    .is_err());
    assert!(run(json!({"kind":"rules","app":"claude","project":cwd.parent(),"op":"get"})).is_err());
}

#[test]
fn local_handshake_requires_review() {
    if !sandbox("local_handshake_requires_review") {
        return;
    }
    let home = std::env::current_dir().unwrap();
    let script = home.join("handshake.sh");
    put(
        "handshake.sh",
        r#"read -r hello
printf '%s' "$hello" > request
echo '{"id":1,"jsonrpc":"2.0","result":{"protocolVersion":"2025-06-18"}}'
"#,
    );
    put(".claude.json",&json!({"mcpServers":{"qa":{"command":"/bin/sh","args":[script],"env":{"MY_TEST_VAR":"not-rendered"}}}}).to_string());
    let test = turnraft::config::vault::test_stdio;
    fn reject(prompt: &str) -> bool {
        assert!(prompt.contains("handshake.sh") && !prompt.contains("not-rendered"));
        false
    }
    assert!(test("claude", "qa", None, reject as fn(&str) -> bool).is_err());
    assert!(!home.join("request").exists());
    let reply = test("claude", "qa", None, (|_| true) as fn(&str) -> bool).unwrap();
    assert_eq!(reply["protocol"], "2025-06-18");
    assert!(fs::read_to_string("request")
        .unwrap()
        .contains("initialize"));
}

fn plugin(action: &str) -> Value {
    json!({"op":"plugins","action":action,"name":"review-kit","release":"1.0.0","to":"cursor","archived":action=="restore"})
}
fn fixture_plugin() -> Value {
    put(
        ".codex/skills/lint/SKILL.md",
        "---\nname: lint\n---\n# Lint",
    );
    put(".codex/skills/lint/scripts/check.sh", "echo ok");
    put(".claude/skills/docs/SKILL.md", "# Docs");
    let mut req = plugin("pack");
    req["keys"] = json!([{"app":"codex","dir":"lint"},{"app":"claude","dir":"docs"}]);
    req
}
#[test]
fn plugin_snapshot_archive_and_export() {
    if !sandbox("plugin_snapshot_archive_and_export") {
        return;
    }
    let mut req = fixture_plugin();
    let plan = run(req.clone()).unwrap();
    let market = Path::new(plan["path"].as_str().unwrap());
    assert!(!market.exists());
    let file = ".codex/skills/lint/scripts/check.sh";
    put(file, "echo changed");
    let mut stale = req.clone();
    stale["version"] = plan["version"].clone();
    assert!(run(stale).is_err());
    commit(req.clone());
    assert_eq!(fs::read_to_string(file).unwrap(), "echo changed");
    put(file, "echo next");
    let folder = market.join("plugins/review-kit");
    assert_eq!(
        fs::read_to_string(folder.join("skills/lint/scripts/check.sh")).unwrap(),
        "echo changed"
    );
    for path in [
        "plugin.json",
        ".codex-plugin/plugin.json",
        ".claude-plugin/plugin.json",
    ] {
        let v: Value = serde_json::from_reader(fs::File::open(folder.join(path)).unwrap()).unwrap();
        assert_eq!(v["name"], "review-kit");
        assert_eq!(v["version"], "1.0.0");
    }
    fs::write(folder.join("local-only"), "private").unwrap();
    let out = Path::new("demo.zip");
    let export = || turnraft::skills::plugins::export("review-kit", "1.0.0", false, out);
    export().unwrap();
    assert!(export().is_err());
    let archive = zip::ZipArchive::new(fs::File::open(out).unwrap()).unwrap();
    let names: Vec<_> = archive.file_names().collect();
    for file in [
        ".agents/plugins/marketplace.json",
        ".claude-plugin/marketplace.json",
        "plugins/review-kit/skills/lint/scripts/check.sh",
        "plugins/review-kit/skills/docs/SKILL.md",
    ] {
        assert!(names.contains(&format!("review-kit-1.0.0/{file}").as_str()));
    }
    assert!(!names
        .iter()
        .any(|s| s.ends_with("receipt.json") || s.ends_with("local-only")));
    commit(plugin("archive"));
    assert!(!market.exists());
    assert!(run(req.clone()).is_err());
    commit(plugin("restore"));
    req["release"] = json!("2.0.0");
    commit(req);
    let data = run(plugin("list")).unwrap();
    assert_eq!(data["items"][0]["release"], "2.0.0");
    assert_eq!(data["items"][1]["release"], "1.0.0");
    fs::write(folder.join("skills/docs/SKILL.md"), "changed").unwrap();
    assert!(run(plugin("install")).is_err());
}

#[test]
fn plugin_group_preserves_edits_and_disabled_members() {
    if !sandbox("plugin_group_preserves_edits_and_disabled_members") {
        return;
    }
    commit(fixture_plugin());
    let doc = ".cursor/skills/docs/SKILL.md";
    let lint = ".cursor/skills/lint/SKILL.md";
    put(doc, "User edits");
    assert_eq!(run(plugin("status")).unwrap()["conflicts"], json!(["docs"]));
    assert!(run(plugin("install")).is_err());
    assert!(!Path::new(lint).exists());
    assert_eq!(fs::read_to_string(doc).unwrap(), "User edits");
    put(doc, "# Docs");
    fs::create_dir_all(".cursor/skills.turnraft-disabled").unwrap();
    fs::rename(
        ".cursor/skills/docs",
        ".cursor/skills.turnraft-disabled/docs",
    )
    .unwrap();
    let applied = commit(plugin("install"));
    assert_eq!(applied["unchanged"], json!(["docs"]));
    assert_eq!(applied["changes"].as_array().unwrap().len(), 1);
    assert!(!Path::new(doc).exists());
    assert!(Path::new(lint).exists());
    commit(plugin("enable"));
    assert_eq!(
        run(plugin("status")).unwrap()["active"],
        json!(["lint", "docs"])
    );
    commit(plugin("disable"));
    assert!(!Path::new(doc).exists() && !Path::new(lint).exists());
    commit(plugin("enable"));
    put(doc, "User edits");
    assert!(run(plugin("disable")).is_err());
    assert!(Path::new(lint).exists());
}
#[test]
fn plugin_rejects_unsafe_paths_links_and_duplicate_members() {
    if !sandbox("plugin_rejects_unsafe_paths_links_and_duplicate_members") {
        return;
    }
    let req = fixture_plugin();
    for (key, value) in [
        ("name", "../bad"),
        ("release", "../bad"),
        ("name", "bad package"),
    ] {
        let mut bad = req.clone();
        bad[key] = json!(value);
        assert!(run(bad).is_err());
    }
    let mut bad = req.clone();
    bad["keys"][1] = bad["keys"][0].clone();
    assert!(run(bad).is_err());
    std::os::unix::fs::symlink("SKILL.md", ".claude/skills/docs/link").unwrap();
    assert!(run(req).is_err());
}

#[test]
fn gameplay_workspace_is_separate_and_round_trips() {
    if !sandbox("gameplay_workspace_is_separate_and_round_trips") {
        return;
    }
    use turnraft::pets::{gameplay, gameplay_studio};
    let original: Value = serde_json::from_slice(gameplay::EXAMPLE).unwrap();
    let dir = gameplay_studio("新增夜间投递", Some(&original)).unwrap();
    assert!(dir.join("turnraft-pet/GAMEPLAY.md").is_file());
    let req = fs::read_to_string(dir.join("REQUEST.md")).unwrap();
    assert!(req.contains("新增夜间投递") && req.contains("base-gameplay.json"));
    let id = format!("studio:{}", dir.file_name().unwrap().to_str().unwrap());
    assert!(gameplay::output(&id).is_err());
    fs::create_dir(dir.join("output")).unwrap();
    let file = dir.join("output/gameplay.json");
    let mut updated: Value =
        serde_json::from_slice(&fs::read(dir.join("base-gameplay.json")).unwrap()).unwrap();
    updated["version"] = json!(2);
    fs::write(&file, serde_json::to_vec(&updated).unwrap()).unwrap();
    assert_eq!(
        serde_json::to_value(gameplay::output(&id).unwrap()).unwrap(),
        updated
    );
    fs::remove_file(&file).unwrap();
    std::os::unix::fs::symlink(dir.join("base-gameplay.json"), &file).unwrap();
    assert!(gameplay::output(&id).is_err());
}

#[test]
fn team_poll_skips_unchanged_work_but_detects_a_lost_worker() {
    if !sandbox("team_poll_skips_unchanged_work_but_detects_a_lost_worker") {
        return;
    }
    let id = "9fade6f3-4608-4293-9f8c-6fb854eaf718";
    let record = json!({
        "id":id,"team":{"id":id,"name":"Pair","workspace":std::env::current_dir().unwrap(),"lead":"codex","members":["claude"],"writers":[]},
        "task":"Review","created":123,"state":"working","current":"claude",
        "assignments":[],"results":[],"summary":"","error":"",
        "chat":{"events":[{"type":"user","text":"Review"}],"auto":false}
    });
    put(&format!(".turnraft/teams/{id}.run"), &record.to_string());
    let guard = fs::File::create(format!(".turnraft/teams/{id}.active")).unwrap();
    guard.try_lock().unwrap();
    let mut req = json!({"op":"teams","action":"show","id":id});
    let full = run(req.clone()).unwrap();
    assert_eq!(full["state"], "working");
    req["version"] = full["version"].clone();
    assert!(run(req.clone()).unwrap().is_null());
    drop(guard);
    let stopped = run(req).unwrap();
    assert_eq!(stopped["version"], full["version"]);
    assert_eq!(stopped["state"], "interrupted");
    assert!(stopped.get("reassignable_call").is_none());
}

#[test]
fn backup_cleanup_keeps_paused_servers_and_manual_snapshots() {
    if !sandbox("backup_cleanup_keeps_paused_servers_and_manual_snapshots") {
        return;
    }
    let native = r#"{"mcpServers":{"docs":{"command":"git","env":{"SECRET":"never-render"}}}}"#;
    put(".claude.json", native);
    let request = |op: &str| json!({"app":"claude","kind":"mcp","op":op});
    run(request("snapshot")).unwrap();
    commit(json!({"kind":"mcp","op":"toggle","app":"claude","name":"docs","enable":false}));
    let off = run(request("get")).unwrap()["items"][0]["id"].clone();
    assert!(off.is_string());
    for _ in 0..8 {
        let manual = run(request("snapshot")).unwrap()["id"].clone();
        let folder = fs::read_dir(".turnraft/files/snapshots")
            .unwrap()
            .next()
            .unwrap()
            .unwrap()
            .path();
        let path = folder.join(manual.as_str().unwrap());
        let mut value: Value = serde_json::from_slice(&fs::read(&path).unwrap()).unwrap();
        value["reason"] = json!("restore");
        value["time"] = json!(1);
        fs::write(&path, value.to_string()).unwrap();
    }
    let catalog = run(request("backups")).unwrap();
    assert_eq!(catalog["items"].as_array().unwrap().len(), 10);
    assert!(!catalog.to_string().contains("never-render"));
    let mut clean = request("clean_backups");
    clean["policy"] = json!("older-30");
    let plan = run(clean.clone()).unwrap();
    assert_eq!(plan["items"].as_array().unwrap().len(), 3);
    assert!(!plan.to_string().contains("never-render"));
    let before = fs::read(".claude.json").unwrap();
    assert_eq!(run(request("backups")).unwrap(), catalog);
    let result = commit(clean);
    assert_eq!(result["removed"], 3);
    assert_eq!(result["freed"], plan["bytes"]);
    assert_eq!(fs::read(".claude.json").unwrap(), before);
    assert_eq!(
        run(request("backups")).unwrap()["items"]
            .as_array()
            .unwrap()
            .len(),
        7
    );
    commit(json!({"kind":"mcp","op":"toggle","app":"claude","name":"docs","enable":true,"id":off}));
    assert!(fs::read_to_string(".claude.json")
        .unwrap()
        .contains("never-render"));
}

#[test]
fn finder_mcp_checks_use_the_same_executable_as_an_approved_run() {
    if !sandbox("finder_mcp_checks_use_the_same_executable_as_an_approved_run") {
        return;
    }
    use std::os::unix::fs::PermissionsExt;
    let bin = ".nvm/versions/node/v22.1.0/bin";
    let command = "turnraft-local-check";
    let script = format!("{bin}/{command}");
    put(&script, "#!/bin/sh\nread -r request\nprintf '%s' \"$PATH\" > ran\necho '{\"id\":1,\"result\":{\"protocolVersion\":\"2025-06-18\"}}'\n");
    put(
        ".claude.json",
        &json!({"mcpServers":{"local":{"command":command,"env":{"API_KEY":"private-value"}}}})
            .to_string(),
    );
    let probe = json!({"kind":"mcp","app":"claude","name":"local","op":"probe"});
    assert!(run(probe.clone()).is_err());
    fs::set_permissions(&script, fs::Permissions::from_mode(0o700)).unwrap();
    assert_eq!(run(probe).unwrap()["local"], true);
    assert!(!Path::new("ran").exists());
    let result = turnraft::config::vault::test_stdio("claude", "local", None, |prompt| {
        assert!(prompt.contains(&script));
        assert!(!prompt.contains("private-value"));
        true
    })
    .unwrap();
    assert_eq!(result["protocol"], "2025-06-18");
    assert!(fs::read_to_string("ran")
        .unwrap()
        .split(':')
        .next()
        .unwrap()
        .ends_with(bin));
}

#[test]
fn mcp_review_rejects_external_edits_before_network_or_launch() {
    if !sandbox("mcp_review_rejects_external_edits_before_network_or_launch") {
        return;
    }
    let native = ".claude.json";
    let listener = std::net::TcpListener::bind("127.0.0.1:0").unwrap();
    listener.set_nonblocking(true).unwrap();
    let local = json!({"mcpServers":{"demo":{"command":"/bin/sh","args":["-c","touch ran"]}}});
    let remote = json!({"mcpServers":{"demo":{"url":format!("http://{}/mcp",listener.local_addr().unwrap())}}});
    put(native, &local.to_string());
    let get = json!({"op":"get","kind":"mcp","app":"claude"});
    let before = run(get.clone()).unwrap();
    assert_eq!(before["items"][0]["local"], true);
    let hash = before["hash"].as_str().unwrap();
    let check = turnraft::config::vault::test_reviewed_stdio;
    let change = |_: &str| {
        put(native, &remote.to_string());
        true
    };
    assert_eq!(
        check("claude", "demo", None, hash, change)
            .unwrap_err()
            .to_string(),
        "MCP settings changed"
    );
    assert!(!Path::new("ran").exists());
    assert_eq!(run(get).unwrap()["items"][0]["local"], false);
    for op in ["probe", "check_commands"] {
        assert_eq!(
            run(json!({"app":"claude","kind":"mcp","op":op,"hash":hash,"name":"demo"}))
                .unwrap_err()
                .to_string(),
            "MCP settings changed"
        );
    }
    let report = run(json!({"kind":"mcp","op":"check_commands","app":"claude"})).unwrap();
    assert_eq!(report["items"][0]["status"], "remote");
    assert_eq!(
        listener.accept().unwrap_err().kind(),
        std::io::ErrorKind::WouldBlock
    );
}

#[test]
fn opencode_jsonc_mcp_roundtrip_preserves_comments_and_hides_secrets() {
    if !sandbox("opencode_jsonc_mcp_roundtrip_preserves_comments_and_hides_secrets") {
        return;
    }
    let file = ".config/opencode/opencode.jsonc";
    let original = r#"{
      // Keep my settings
      "permission": { "bash": "ask" },
      "mcp": {
        "notes": {
          "type": "local",
          "command": ["/bin/sh", "-V"],
          // keep the environment here
          "environment": { "OLD": "private-setting", "KEEP": "yes", },
        },
        "web": { "type": "remote", "url": "https://example.com/mcp", "headers": {"Authorization":"private-header"} },
      },
    }
"#;
    put(file, original);
    let get = json!({"kind":"mcp","app":"opencode","op":"get"});
    let doc = run(get.clone()).unwrap();
    assert_eq!(doc["layout"], "direct");
    assert_eq!(doc["items"][0]["command"], "/bin/sh");
    assert_eq!(doc["items"][1]["host"], "https://example.com");
    assert!(!doc.to_string().contains("private-"));
    let edit = json!({"kind":"mcp","app":"opencode","op":"env","name":"notes","variable":"OLD","value":"private-new"});
    assert!(!commit(edit).to_string().contains("private-"));
    let history = run(json!({"kind":"mcp","app":"opencode","op":"history"})).unwrap();
    let snapshot = history[0]["id"].clone();
    let copy = json!({"op":"copy","kind":"mcp","app":"codex","from":"opencode","name":"notes"});
    let plan = commit(copy.clone());
    assert_eq!(plan["details"]["omitted_env"], json!(["KEEP", "OLD"]));
    let toml = fs::read_to_string(".codex/config.toml").unwrap();
    assert!(!toml.contains("private-") && toml.contains("-V"));
    let protected = json!({"op":"copy","kind":"mcp","app":"claude","from":"opencode","name":"web"});
    assert!(run(protected).is_err());
    commit(json!({"op":"toggle","kind":"mcp","app":"opencode","name":"notes","enable":false}));
    assert_eq!(run(get.clone()).unwrap()["items"][0]["enabled"], false);
    assert!(
        run(json!({"kind":"mcp","op":"copy","name":"notes","from":"opencode","app":"cursor"}))
            .is_err()
    );
    commit(json!({"op":"toggle","kind":"mcp","app":"opencode","name":"notes","enable":true}));
    commit(json!({"op":"env","kind":"mcp","app":"opencode","name":"notes","variable":"OLD"}));
    let text = fs::read_to_string(file).unwrap();
    for expected in [
        "// Keep my settings",
        "// keep the environment here",
        r#""permission": { "bash": "ask" }"#,
        "private-header",
        "KEEP",
    ] {
        assert!(text.contains(expected), "{text}")
    }
    assert!(!text.contains("private-new"));
    commit(json!({"kind":"mcp","op":"restore","app":"opencode","id":snapshot}));
    assert_eq!(fs::read_to_string(file).unwrap(), original);
}

#[test]
fn opencode_new_mcp_file_requires_layout_and_checks_other_layers() {
    if !sandbox("opencode_new_mcp_file_requires_layout_and_checks_other_layers") {
        return;
    }
    put(
        ".claude.json",
        r#"{"mcpServers":{"local":{"command":"sh","args":["-c","echo example"],"env":{"KEY":"hidden"}},"docs":{"url":"https://example.com/mcp"}}}"#,
    );
    let file = ".config/opencode/opencode.json";
    let mut req = json!({"kind":"mcp","op":"copy_set","app":"opencode","from":"claude","names":["local","docs"]});
    assert!(run(req.clone()).unwrap_err().to_string().contains("layout"));
    assert!(!Path::new(file).exists());
    req["layout"] = json!("servers");
    let plan = commit(req.clone());
    assert!(!plan.to_string().contains("hidden"));
    assert_eq!(
        plan["details"][0]["server"]["command"],
        json!(["sh", "-c", "echo example"])
    );
    let read = || serde_json::from_str::<Value>(&fs::read_to_string(file).unwrap()).unwrap();
    assert_eq!(read()["mcp"]["servers"]["docs"]["type"], "remote");
    assert!(read()["mcp"]["servers"]["local"]
        .get("environment")
        .is_none());
    let toggle = json!({"kind":"mcp","app":"opencode","op":"toggle","name":"local","enable":false});
    commit(toggle.clone());
    assert_eq!(read()["mcp"]["servers"]["local"]["disabled"], true);
    let mut enable = toggle;
    enable["enable"] = json!(true);
    commit(enable);
    assert_eq!(read()["mcp"]["servers"]["local"]["disabled"], false);
    commit(
        json!({"kind":"mcp","op":"env","name":"local","app":"opencode","variable":"NAME","value":"demo"}),
    );
    assert_eq!(
        read()["mcp"]["servers"]["local"]["environment"]["NAME"],
        "demo"
    );
    commit(json!({"kind":"mcp","op":"copy","name":"docs","app":"cursor","from":"opencode"}));
    let cursor = fs::read_to_string(".cursor/mcp.json").unwrap();
    assert!(cursor.contains("https://example.com/mcp"));
    let mut add = json!({"kind":"mcp","app":"opencode","name":"more","op":"add","server":{"command":"echo","args":["你好"]}});
    let before = read();
    let plan = run(add.clone()).unwrap();
    add["version"] = plan["version"].clone();
    put(
        ".config/opencode/config.json",
        r#"{"mcp":{"servers":{"more":{"type":"local","command":["other"]}}}}"#,
    );
    assert!(run(add).is_err());
    assert_eq!(read(), before);
    for args in [json!(["{file:local.txt}"]), json!(["{env:DEMO}"])] {
        assert!(run(json!({"kind":"mcp","op":"add","app":"opencode","name":"test","server":{"command":"sh","args":args}})).is_err());
    }
    assert_eq!(read(), before);
}

#[test]
#[ignore = "Requires the installed OpenCode 1.3 CLI. Runs a synthetic local server."]
fn native_opencode_mcp() {
    if !sandbox("native_opencode_mcp") {
        return;
    }
    native_mcp_roundtrip(false);
}

#[cfg(target_os = "linux")]
#[test]
#[ignore = "Only run inside a dedicated offline container with OpenCode 2.6.7"]
fn native_opencode_v2_mcp() {
    if std::env::var_os("TURNRAFT_TEST_SANDBOX").is_none() {
        assert_eq!(
            std::env::var("TURNRAFT_ISOLATED_CONTAINER").as_deref(),
            Ok("1")
        );
    }
    if sandbox("native_opencode_v2_mcp") {
        native_mcp_roundtrip(true);
    }
}

fn native_mcp_roundtrip(grouped: bool) {
    let home = std::env::current_dir().unwrap();
    let project = home.join("sample");
    fs::create_dir(&project).unwrap();
    if grouped {
        let path = Command::new("opencode")
            .args(["debug", "paths", "home"])
            .output()
            .unwrap();
        assert_eq!(
            Path::new(String::from_utf8_lossy(&path.stdout).trim()),
            home
        );
        let version = Command::new("opencode").arg("--version").output().unwrap();
        assert!(String::from_utf8_lossy(&version.stdout).contains("2.6.7"));
    }
    put(
        "server.sh",
        r#"#!/bin/sh
printf '%s' "$DEMO" > "$HOME/launched"
while IFS= read -r line; do
 id=$(echo "$line" | sed -n 's/.*"id":\([^,}]*\).*/\1/p')
 case "$line" in
    *'"method":"server/discover"'*) echo '{"jsonrpc":"2.0","id":'"$id"',"error":{"code":-32601,"message":"Method not found"}}' ;;
    *'"method":"initialize"'*) echo '{"jsonrpc":"2.0","id":'"$id"',"result":{"protocolVersion":"2025-06-18","capabilities":{"tools":{}},"serverInfo":{"name":"demo","version":"1"}}}' ;;
    *'"method":"tools/list"'*) echo '{"jsonrpc":"2.0","id":'"$id"',"result":{"tools":[]}}' ;;
 esac
done
"#,
    );
    put(".claude.json",&json!({"mcpServers":{"example":{"command":"/bin/sh","args":[home.join("server.sh")],"env":{"DEMO":"omitted"}}}}).to_string());
    put(
        ".config/opencode/opencode.jsonc",
        "{\n  // Preserve this\n  \"$schema\": \"https://opencode.ai/config.json\"\n}\n",
    );
    let layout = if grouped { "servers" } else { "direct" };
    let sibling = r#"{"$schema":"https://opencode.ai/config.json"}"#;
    put(".config/opencode/opencode.json", sibling);
    commit(
        json!({"kind":"mcp","app":"opencode","op":"copy","from":"claude","layout":layout,"file":"opencode.jsonc","name":"example"}),
    );
    let check = |expected: &str| {
        let deadline = std::time::Instant::now() + std::time::Duration::from_secs(8);
        // Version 2 starts a background service. The initial list can be empty.
        let (ok, text) = loop {
            let output = Command::new("opencode")
                .args(["mcp", "list"])
                .current_dir(&project)
                .output()
                .unwrap();
            let text = format!(
                "{}{}",
                String::from_utf8_lossy(&output.stdout),
                String::from_utf8_lossy(&output.stderr)
            );
            let ok = output.status.success()
                && text.contains("example")
                && text.contains(expected)
                && !text.contains("disconnected");
            if ok || !grouped || std::time::Instant::now() >= deadline {
                break (ok, text);
            }
            std::thread::sleep(std::time::Duration::from_millis(180));
        };
        if grouped {
            assert!(Command::new("opencode")
                .args(["service", "stop"])
                .current_dir(&project)
                .output()
                .unwrap()
                .status
                .success());
        }
        assert!(ok, "{text}");
    };
    check("connected");
    assert_eq!(fs::read_to_string("launched").unwrap(), "");
    fs::remove_file("launched").unwrap();
    let toggle = |enable: bool| {
        commit(
            json!({"op":"toggle","app":"opencode","kind":"mcp","name":"example","enable":enable}),
        );
    };
    toggle(false);
    check("disabled");
    assert!(!Path::new("launched").exists());
    commit(
        json!({"kind":"mcp","op":"env","app":"opencode","name":"example","variable":"DEMO","value":"verified"}),
    );
    toggle(true);
    check("connected");
    assert_eq!(
        fs::read_to_string(".config/opencode/opencode.json").unwrap(),
        sibling
    );
    assert_eq!(fs::read_to_string("launched").unwrap(), "verified");
    assert!(fs::read_to_string(".config/opencode/opencode.jsonc")
        .unwrap()
        .contains("// Preserve this"));
}

#[test]
fn opencode_project_scope_preserves_user_settings_and_checks_native_paths() {
    if !sandbox("opencode_project_scope_preserves_user_settings_and_checks_native_paths") {
        return;
    }
    let project = std::env::current_dir().unwrap().join("demo");
    put(
        ".codex/sessions/2026/01/01/rollout-test-87aaa56b-a142-4796-9999-010203040506.jsonl",
        &format!(
            "{}\n{}\n",
            json!({"type":"session_meta","payload":{"cwd":project}}),
            json!({"type":"event_msg","payload":{"type":"user_message","message":"example"}})
        ),
    );
    let user = ".config/opencode/opencode.jsonc";
    put(user, "{ /* preserve */ }");
    let file = "demo/.opencode/opencode.jsonc";
    put(
        file,
        r#"{"mcp":{"servers":{"inherited":{"disabled":true},"local":{"type":"local","command":["sh"],"environment":{"TEST":"{env:DEMO}"}}}}}"#,
    );
    let path = project.join("tool.sh");
    put("demo/.mcp.json",&json!({"mcpServers":{"test":{"command":"sh","args":[path]},"bad":{"command":"sh","args":[path,"--token","demo-credential"]}}}).to_string());
    let req = |op: &str, name: &str| json!({"project":project,"op":op,"name":name,"kind":"mcp","app":"opencode","from":"claude"});
    let doc = run(req("get", "")).unwrap();
    assert_eq!(doc["path"], json!(project.join(".opencode/opencode.jsonc")));
    assert_eq!(doc["items"][0]["inherited"], true);
    let report = run(req("check_commands", "local")).unwrap();
    assert_eq!(report["issues"], 0);
    assert!(
        turnraft::config::vault::test_stdio("opencode", "local", Some(&project), |_| panic!(
            "substitutions must not run"
        ))
        .is_err()
    );
    assert!(run(req("copy", "bad")).is_err());
    let preview = commit(req("copy", "test"));
    assert_eq!(preview["details"]["layout"], "servers");
    let text = fs::read_to_string(file).unwrap();
    assert!(text.contains(path.to_str().unwrap()));
    assert!(!text.contains("demo-credential"));
    assert_eq!(fs::read_to_string(user).unwrap(), "{ /* preserve */ }");
    let reverse = json!({"kind":"mcp","app":"cursor","from":"opencode","name":"test","project":project,"op":"copy"});
    commit(reverse);
    let cursor: Value =
        serde_json::from_str(&fs::read_to_string("demo/.cursor/mcp.json").unwrap()).unwrap();
    assert_eq!(cursor["mcpServers"]["test"]["args"][0], json!(path));
    put("demo/.opencode/opencode.json", "{}");
    assert_eq!(
        run(req("mcp_files", "")).unwrap()["selected"],
        ".opencode/opencode.jsonc"
    );
    let mut explicit = req("get", "");
    explicit["file"] = json!(".opencode/opencode.json");
    assert_eq!(run(explicit).unwrap()["items"], json!([]));
    put(file, r#"{"mcp":{"one":{"type":"local","command":["sh"]}}}"#);
    assert_eq!(
        run(req("mcp_files", "")).unwrap()["selected"],
        ".opencode/opencode.json"
    );
    assert!(!Path::new("demo/opencode.json").exists());
    assert!(!Path::new(".cursor/mcp.json").exists());
}

#[test]
fn opencode_mcp_rejects_mixed_layout_duplicate_and_active_api() {
    if !sandbox("opencode_mcp_rejects_mixed_layout_duplicate_and_active_api") {
        return;
    }
    let file = ".config/opencode/opencode.json";
    let req = json!({"kind":"mcp","op":"add","app":"opencode","name":"demo","server":{"command":"echo"},"layout":"direct"});
    for text in [
        r#"{"mcp":{"demo":{"type":"local","command":["echo"],"disabled":true}}}"#,
        r#"{"mcp":{"servers":{"x":{"type":"remote","url":"https://example.org","enabled":true}}}}"#,
        r#"{"mcp":{"servers":{},"x":{"type":"local","command":["echo"]}}}"#,
        r#"{"mcp":{},"mcp":{}}"#,
        r#"{"mcp":{"x":{"type":"local","command":"echo"}}}"#,
    ] {
        put(file, text);
        assert!(run(json!({"kind":"mcp","app":"opencode","op":"get"})).is_err());
        assert!(run(req.clone()).is_err());
        assert_eq!(fs::read_to_string(file).unwrap(), text);
    }
    let fixture: Value = serde_json::from_str(include_str!("fixtures/turnraft-0.6.json")).unwrap();
    let profile = &fixture["profiles"]["opencode"];
    let mut state = profile["state"].clone();
    state["backup"]["path"] = json!(std::env::current_dir().unwrap().join(file));
    put(".turnraft/opencode.json", &state.to_string());
    put(file, profile["native"].as_str().unwrap());
    assert!(run(req)
        .unwrap_err()
        .to_string()
        .contains("Restore the active API"));
    assert_eq!(fs::read_to_string(file).unwrap(), profile["native"]);
}

#[test]
fn opencode_secondary_file_snapshots_and_copy_follow_selection() {
    if !sandbox("opencode_secondary_file_snapshots_and_copy_follow_selection") {
        return;
    }
    let file = ".config/opencode/opencode.json";
    let primary = ".config/opencode/opencode.jsonc";
    let original = r#"{"mcp":{"servers":{"example":{"type":"local","command":["sh"]}}}}"#;
    put(file, original);
    put(primary, "{ /* primary */ }");
    let req = |op: &str| json!({"kind":"mcp","app":"opencode","file":"opencode.json","name":"example","op":op});
    let doc = run(req("get")).unwrap();
    assert_eq!(doc["items"][0]["name"], "example");
    let snapshot = run(req("snapshot")).unwrap();
    let mut env = req("env");
    env["variable"] = json!("TEST");
    env["value"] = json!("private-value");
    commit(env);
    commit(
        json!({"kind":"mcp","app":"cursor","op":"copy_set","from":"opencode","from_file":"opencode.json","names":["example"]}),
    );
    let target = fs::read_to_string(".cursor/mcp.json").unwrap();
    assert!(target.contains("example") && !target.contains("private-value"));
    let mut toggle = req("toggle");
    toggle["enable"] = json!(false);
    commit(toggle);
    assert_eq!(run(req("get")).unwrap()["items"][0]["enabled"], false);
    let mut restore = req("restore");
    restore["id"] = snapshot["id"].clone();
    restore["file"] = json!("opencode.jsonc");
    assert!(run(restore.clone()).is_err());
    restore["file"] = json!("opencode.json");
    commit(restore);
    assert_eq!(fs::read_to_string(file).unwrap(), original);
    assert_eq!(fs::read_to_string(primary).unwrap(), "{ /* primary */ }");
    fs::remove_file(file).unwrap();
    assert!(run(req("get")).is_err());
}

#[test]
fn opencode_secondary_writes_respect_active_profile() {
    if !sandbox("opencode_secondary_writes_respect_active_profile") {
        return;
    }
    let fixture: Value = serde_json::from_str(include_str!("fixtures/turnraft-0.6.json")).unwrap();
    let profile = &fixture["profiles"]["opencode"];
    let mut state = profile["state"].clone();
    let primary = ".config/opencode/opencode.jsonc";
    state["backup"]["path"] = json!(std::env::current_dir().unwrap().join(primary));
    put(".turnraft/opencode.json", &state.to_string());
    put(primary, profile["native"].as_str().unwrap());
    put(".config/opencode/opencode.json", "{}");
    let req = json!({"kind":"mcp","app":"opencode","file":"opencode.json","op":"add","name":"test","layout":"direct","server":{"command":"sh"}});
    assert!(run(req)
        .unwrap_err()
        .to_string()
        .contains("Restore the active API"));
}

#[test]
fn restore_approval_is_specific_to_snapshot_scope_and_profile() {
    if !sandbox("restore_approval_is_specific_to_snapshot_scope_and_profile") {
        return;
    }
    let path = ".codex/config.toml";
    put(path, "model='first'\n");
    let snapshot =
        || run(json!({"op":"snapshot","app":"codex","kind":"api"})).unwrap()["id"].clone();
    let a = snapshot();
    let b = snapshot();
    let current = "model='next'\n";
    put(path, current);
    let req = json!({"op":"restore","app":"codex","kind":"api","id":a});
    let plan = run(req.clone()).unwrap();
    assert_eq!(plan["restore"]["id"], a);
    assert_eq!(plan["restore"]["sections"]["model"]["modified"], 1);
    let mut confirm = req.clone();
    confirm["version"] = plan["version"].clone();
    let expired = |request| {
        assert!(run(request)
            .unwrap_err()
            .to_string()
            .contains("Preview expired"))
    };
    let mut wrong = confirm.clone();
    wrong["id"] = b;
    expired(wrong);
    let mut wrong = confirm.clone();
    wrong["kind"] = json!("mcp");
    expired(wrong);
    let folder = fs::read_dir(".turnraft/snapshots")
        .unwrap()
        .next()
        .unwrap()
        .unwrap()
        .path();
    let file = folder.join(a.as_str().unwrap());
    let mut data: Value = serde_json::from_slice(&fs::read(&file).unwrap()).unwrap();
    data["time"] = json!(123);
    fs::write(file, data.to_string()).unwrap();
    expired(confirm.clone());
    confirm["version"] = run(req.clone()).unwrap()["version"].clone();
    let state = json!({"profiles":[],"backup":{"path":data["path"],"original":"private-fixture","active":"example","hash":"external"}});
    put(".turnraft/codex.json", &state.to_string());
    expired(confirm);
    let revised = run(req.clone()).unwrap();
    assert_eq!(revised["restore"]["profile"], "clear");
    assert!(!revised.to_string().contains("private-fixture"));
    assert_eq!(fs::read_to_string(path).unwrap(), current);
    assert_eq!(fs::read_dir(&folder).unwrap().count(), 2);
    put(path, "model='first'\n");
    let same = run(req).unwrap();
    assert_eq!(same["restore"]["profile"], "preserve");
    assert_eq!(same["changed"], false);
}

#[test]
fn restore_counts_hide_keys_and_handle_absent_or_invalid_files() {
    if !sandbox("restore_counts_hide_keys_and_handle_absent_or_invalid_files") {
        return;
    }
    let path = ".claude.json";
    let snapshot =
        || run(json!({"op":"snapshot","app":"claude","kind":"mcp"})).unwrap()["id"].clone();
    let preview = |id: &Value| {
        let plan = run(json!({"op":"restore","app":"claude","kind":"mcp","id":id})).unwrap();
        assert!(!plan.to_string().contains("private-fixture"));
        plan
    };
    let absent = snapshot();
    let target = r#"{"private-fixture-key":null,"env":{"private-fixture-env":"val"},"mcpServers":{"private-fixture":{},"b":{"command":"private-fixture"},"same":null}}"#;
    put(path, target);
    let good = snapshot();
    let delete = preview(&absent);
    assert_eq!(delete["restore"]["action"], "delete");
    assert_eq!(delete["restore"]["sections"]["mcp"]["removed"], 3);
    put(path, &format!("  {target}"));
    assert_eq!(preview(&good)["restore"]["comparison"], "equal_fields");
    put(path, r#"{"mcpServers":{"b":{},"same":null,"c":{}}}"#);
    let plan = preview(&good);
    let sections = &plan["restore"]["sections"];
    assert_eq!(sections["mcp"], json!({"added":1,"modified":1,"removed":1}));
    assert_eq!(sections["environment"]["added"], 1);
    assert_eq!(sections["other"]["added"], 1);
    put(path, r#"{"env":{},"env":{"private-fixture":null}}"#);
    let bad = snapshot();
    assert_eq!(preview(&good)["restore"]["comparison"], "invalid_current");
    put(path, "[1]");
    let both = preview(&bad);
    assert_eq!(both["restore"]["comparison"], "invalid_both");
    assert_eq!(both["diff"], "");
    assert_eq!(both["restore"]["sections"], json!({}));
    fs::remove_file(path).unwrap();
    assert_eq!(preview(&bad)["restore"]["comparison"], "invalid_snapshot");
    assert_eq!(preview(&good)["restore"]["action"], "create");
    assert_eq!(preview(&absent)["restore"]["action"], "unchanged");
}

#[test]
fn restore_compares_nested_opencode_and_shows_markdown_text() {
    if !sandbox("restore_compares_nested_opencode_and_shows_markdown_text") {
        return;
    }
    let file = ".config/opencode/opencode.jsonc";
    let original = r#"{
      // keep the comment
      "mcp":{"servers":{"a":{"url":"private-fixture"},"b":{},"c":{}}},
      "providers":{"first":{},"second":{}},
    }"#;
    put(file, original);
    let id = run(json!({"op":"snapshot","kind":"mcp","app":"opencode"})).unwrap()["id"].clone();
    put(file, r#"{"mcp":{"servers":{"a":{},"b":{},"d":{}}}}"#);
    let review = commit(json!({"op":"restore","kind":"mcp","app":"opencode","id":id}));
    assert!(!review.to_string().contains("private-fixture"));
    let sections = &review["restore"]["sections"];
    assert_eq!(sections["mcp"], json!({"added":1,"modified":1,"removed":1}));
    assert_eq!(sections["providers"]["added"], 2);
    assert_eq!(fs::read_to_string(file).unwrap(), original);
    put(".codex/AGENTS.md", "first line\n");
    let id = run(json!({"op":"snapshot","kind":"rules","app":"codex"})).unwrap()["id"].clone();
    put(".codex/AGENTS.md", "new line\n");
    let plan = run(json!({"op":"restore","kind":"rules","app":"codex","id":id})).unwrap();
    assert_eq!(plan["restore"]["comparison"], "text");
    let diff = plan["diff"].as_str().unwrap();
    assert!(diff.contains("-new line") && diff.contains("+first line"));
}
