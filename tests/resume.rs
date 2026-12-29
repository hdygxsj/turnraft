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

#[test]
fn opencode_review_binds_hidden_settings_and_recorded_model_without_leaking_them() {
    let f = Fixture::new();
    let settings = f.project.join("opencode.jsonc");
    let config = json!({
        "model":"local/recorded",
        "provider":{"local":{"options":{
            "baseURL":"https://username:password@models.example:8443/private-path?key=hidden-param#fragment",
            "apiKey":"{env:LOCAL_KEY}"
        }}}
    });
    fs::write(&settings, format!("// project\n{config}")).unwrap();
    let receipt = f.json(&["copy", &f.key, "--to", "opencode"]);
    let key = format!("opencode:{}", receipt["id"].as_str().unwrap());
    let db = Connection::open(receipt["path"].as_str().unwrap()).unwrap();
    let read = || f.json(&["resume", &key]);
    let first = read();
    let hint = json!({"model":"local/recorded","origin":"https://models.example:8443"});
    assert_eq!(first["opencode"]["recorded_model"], hint);
    assert_eq!(first["opencode"]["default_model"], hint);
    assert_eq!(first["opencode"]["check_model"], false);
    let out = f.command().args(["resume", &key]).output().unwrap();
    let text = String::from_utf8(out.stdout).unwrap();
    assert!(text.contains("Recorded model: local/recorded"));
    assert!(text.contains("https://models.example:8443"));
    for secret in [
        "username",
        "password",
        "private-path",
        "hidden-param",
        "fragment",
        "LOCAL_KEY",
        "private reply",
    ] {
        assert!(!text.contains(secret) && !first.to_string().contains(secret));
    }
    let token = first["token"].as_str().unwrap();
    let args = ["resume", &key, "--review", token];
    let expired = "Resume review expired";
    for (name, value) in [
        ("LOCAL_KEY", "changed-secret"),
        ("OPENCODE_CONFIG_CONTENT", r#"{"model":"changed/default"}"#),
        ("OPENCODE_DISABLE_PROJECT_CONFIG", "1"),
    ] {
        f.denied(
            f.command().env(name, value).args(args).output().unwrap(),
            expired,
        );
    }
    let changed = config.to_string().replace("private-path", "other-path");
    fs::write(&settings, format!("// project\n{changed}")).unwrap();
    assert_eq!(read()["opencode"], first["opencode"]);
    f.denied(f.command().args(args).output().unwrap(), expired);
    fs::write(&settings, format!("// project\n{config}")).unwrap();
    assert_eq!(first, read());
    db.execute("UPDATE message SET data=json_set(data,'$.model.modelID','new') WHERE json_extract(data,'$.role')='user'",[]).unwrap();
    assert_eq!(read()["opencode"]["recorded_model"]["model"], "local/new");
    f.denied(f.command().args(args).output().unwrap(), expired);
    db.execute("UPDATE message SET data=json_set(data,'$.model.modelID','ghp_doNotShowThis') WHERE json_extract(data,'$.role')='user'",[]).unwrap();
    let hidden = read();
    assert!(hidden["opencode"]["recorded_model"].is_null());
    assert_eq!(hidden["opencode"]["check_model"], true);
    assert!(!hidden.to_string().contains("doNotShowThis"));
    fs::write(&settings, r#"{"model":"secret-value","model":null}"#).unwrap();
    let error = f.command().args(args).output().unwrap();
    assert!(!String::from_utf8_lossy(&error.stderr).contains("secret-value"));
    f.denied(error, "Cannot verify OpenCode settings");
}

#[test]
fn opencode_v2_distinguishes_session_recorded_and_default_models_in_a_mixed_store() {
    let f = Fixture::new();
    let old = f.json(&["copy", &f.key, "--to", "opencode"]);
    let old_key = format!("opencode:{}", old["id"].as_str().unwrap());
    let db = Connection::open(old["path"].as_str().unwrap()).unwrap();
    db.execute_batch(include_str!("fixtures/opencode-v2.sql"))
        .unwrap();
    db.execute(
        "INSERT INTO project(id,worktree) VALUES('project',?1)",
        [f.project.to_str().unwrap()],
    )
    .unwrap();
    fs::write(
        f.project.join("opencode.json"),
        json!({
            "model":"current/default",
            "providers":{
                "current":{"settings":{"baseURL":"https://default.example/v1"}},
                "pinned":{"settings":{"baseURL":"https://{env:HOST}/private"}}
            }
        })
        .to_string(),
    )
    .unwrap();
    let legacy = f.json(&["resume", &old_key]);
    assert_eq!(legacy["opencode"]["format"], "v1");
    assert_eq!(legacy["opencode"]["check_model"], true);
    assert!(!legacy.to_string().contains("imported"));
    let copy = f.json(&["copy", &f.key, "--to", "opencode"]);
    let key = format!("opencode:{}", copy["id"].as_str().unwrap());
    let read = || f.json(&["resume", &key]);
    let first = read();
    assert_eq!(first["opencode"]["format"], "v2");
    assert_eq!(
        first["opencode"]["default_model"],
        json!({"model":"current/default","origin":"https://default.example"})
    );
    assert!(first["opencode"]["recorded_model"].is_null());
    assert!(first["opencode"]["session_model"].is_null());
    db.execute("UPDATE session_message SET data=json_set(data,'$.model.providerID','previous','$.model.id','chat') WHERE type='assistant'",[]).unwrap();
    let next = read();
    assert_eq!(next["opencode"]["recorded_model"]["model"], "previous/chat");
    assert_ne!(first["token"], next["token"]);
    let token = next["token"].as_str().unwrap();
    let args = ["resume", &key, "--review", token];
    db.execute(
        "UPDATE session_v2 SET model=?1",
        [r#"{"providerID":"pinned","id":"chat","variant":"private-variant"}"#],
    )
    .unwrap();
    let pinned = read();
    assert_eq!(
        pinned["opencode"]["session_model"],
        json!({"model":"pinned/chat","origin":null})
    );
    assert!(!pinned.to_string().contains("private-variant"));
    f.denied(
        f.command().args(args).output().unwrap(),
        "Resume review expired",
    );
    db.execute("UPDATE session_v2 SET model='invalid'", [])
        .unwrap();
    assert_eq!(read()["opencode"]["check_model"], true);
    db.execute("UPDATE session_v2 SET workspace_id='another'", [])
        .unwrap();
    f.denied(
        f.command().args(["resume", &key]).output().unwrap(),
        "OpenCode workspace is not local",
    );
}

#[test]
fn codex_one_off_profile_binds_provider_layers_and_env_without_changing_defaults() {
    let f = Fixture::new();
    let home = f.home.join("custom codex");
    let config = home.join("config.toml");
    let office = home.join("office.config.toml");
    let base = r#"model_provider="personal"
[model_providers.personal]
base_url="https://home.example/v1"
[model_providers.work]
name="shared"
env_key="WORK_KEY"
[model_providers.work.env_http_headers]
X-Test="WORK_HEADER"
"#;
    let named = r#"model_provider="work"
[model_providers.work]
base_url="https://fake:user@api.example:8443/route-one?token=private-key#fragment"
experimental_bearer_token="hidden-marker"
"#;
    fs::write(&config, base).unwrap();
    fs::write(&office, named).unwrap();
    fs::write(home.join("second.config.toml"), named).unwrap();
    let original = fs::read_to_string(&f.file).unwrap().replacen(
        r#""cwd":"#,
        r#""model_provider":"work","cwd":"#,
        1,
    );
    fs::write(&f.file, &original).unwrap();
    let plain = f.json(&["resume", &f.key]);
    assert_eq!(plain["codex"]["recorded_provider"], "work");
    assert_eq!(plain["codex"]["configured_provider"], "personal");
    assert_eq!(plain["codex"]["configured_origin"], "https://home.example");
    assert!(plain["codex"]["recorded_origin"].is_null());
    let review = ["resume", &f.key, "--profile", "office"];
    let plan = f.json(&review);
    let route = &plan["codex"];
    assert_eq!(route["profile"], "office");
    assert_eq!(route["recorded_origin"], "https://api.example:8443");
    assert_eq!(route["configured_provider"], "work");
    assert_eq!(route["provider_missing"], false);
    let raw = f.command().args(review).output().unwrap();
    let summary = String::from_utf8(raw.stdout).unwrap();
    assert!(summary.contains("--profile office --review "));
    for private in [
        "fake",
        "route-one",
        "private-key",
        "hidden-marker",
        "fragment",
        "WORK_HEADER",
        "WORK_KEY",
    ] {
        assert!(!summary.contains(private) && !plan.to_string().contains(private));
    }
    let token = plan["token"].as_str().unwrap();
    let launch = ["resume", &f.key, "--profile", "office", "--review", token];
    let stale = "Resume review expired";
    for cmd in [
        vec!["resume", &f.key, "--review", token],
        vec!["resume", &f.key, "--profile", "second", "--review", token],
    ] {
        f.denied(f.command().args(cmd).output().unwrap(), stale);
    }
    for name in ["WORK_KEY", "WORK_HEADER", "OPENAI_BASE_URL"] {
        f.denied(
            f.command()
                .env(name, "changed")
                .args(launch)
                .output()
                .unwrap(),
            stale,
        );
    }
    fs::write(&office, named.replace("route-one", "route-two")).unwrap();
    assert_eq!(f.json(&review)["codex"], *route);
    f.denied(f.command().args(launch).output().unwrap(), stale);
    fs::write(&office, named).unwrap();
    fs::write(&config, base.replace("shared", "changed")).unwrap();
    f.denied(f.command().args(launch).output().unwrap(), stale);
    fs::write(&config, base).unwrap();
    fs::create_dir(f.project.join(".codex")).unwrap();
    let local = f.project.join(".codex/config.toml");
    fs::write(&local, "model_provider='private-project'").unwrap();
    let altered = f.json(&review);
    assert_eq!(altered["codex"]["project_config"], true);
    assert!(!altered.to_string().contains("private-project"));
    f.denied(f.command().args(launch).output().unwrap(), stale);
    fs::remove_file(&local).unwrap();
    let out = f.command().args(launch).output().unwrap();
    assert!(
        out.status.success(),
        "{}",
        String::from_utf8_lossy(&out.stderr)
    );
    assert_eq!(
        fs::read_to_string(f.home.join("called")).unwrap(),
        format!(
            "{}\n{}\n{}\n--profile\noffice\nresume\n{}\n",
            f.project.display(),
            home.display(),
            f.bin.join("codex").display(),
            &f.key[6..]
        )
    );
    assert_eq!(fs::read_to_string(config).unwrap(), base);
    assert_eq!(fs::read_to_string(office).unwrap(), named);
    assert_eq!(fs::read_to_string(f.file).unwrap(), original);
}

#[test]
fn codex_profile_names_are_local_plain_files_and_do_not_supply_shell_fragments() {
    let f = Fixture::new();
    let home = f.home.join("custom codex");
    let good = home.join("safe-1.config.toml");
    fs::write(&good, "model_provider='work'").unwrap();
    std::os::unix::fs::symlink(&good, home.join("link.config.toml")).unwrap();
    fs::create_dir(home.join("folder.config.toml")).unwrap();
    for name in [
        "name.ext",
        "-help",
        "bad name",
        "$(echo)",
        "ghp_doNotShowThis",
    ] {
        fs::write(home.join(format!("{name}.config.toml")), "").unwrap();
    }
    let p = f.json(&["resume", &f.key, "--profile", "safe-1"]);
    assert_eq!(p["codex"]["profiles"], json!(["safe-1"]));
    for name in [
        "../safe-1",
        "name.ext",
        "link",
        "folder",
        "other",
        "bad name",
        "$(echo)",
        "ghp_doNotShowThis",
        "",
    ] {
        f.denied(
            f.command()
                .args(["resume", &f.key, "--profile", name])
                .output()
                .unwrap(),
            "Codex profile unavailable",
        );
    }
    f.denied(
        f.command()
            .args(["resume", "claude:other", "--profile", "safe-1"])
            .output()
            .unwrap(),
        "Only Codex",
    );
    fs::remove_file(&good).unwrap();
    std::os::unix::fs::symlink(&f.file, &good).unwrap();
    f.denied(
        f.command()
            .args([
                "resume",
                &f.key,
                "--profile",
                "safe-1",
                "--review",
                p["token"].as_str().unwrap(),
            ])
            .output()
            .unwrap(),
        "Codex profile unavailable",
    );
    fs::write(
        home.join("config.toml"),
        "model_provider='secret-value'\nbroken",
    )
    .unwrap();
    let out = f.command().args(["resume", &f.key]).output().unwrap();
    assert!(!String::from_utf8_lossy(&out.stderr).contains("secret-value"));
    f.denied(out, "Cannot verify Codex settings");
}

#[test]
fn codex_copy_profile_is_pinned_across_single_and_project_reviews() {
    for batch in [false, true] {
        let f = Fixture::new();
        let home = f.home.join("custom codex");
        let config = home.join("config.toml");
        let office = home.join("office.config.toml");
        let default="model_provider='home'\n[model_providers.work]\nbase_url='https://office.example/private-path'\n";
        let settings="model_provider='work'\n[model_providers.work]\nexperimental_bearer_token='private-secret'\n";
        fs::write(&config, default).unwrap();
        fs::write(&office, settings).unwrap();
        let source = f.json(&["copy", &f.key, "--to", "claude"]);
        let key = format!("claude:{}", source["id"].as_str().unwrap());
        let mut base = if batch {
            vec![
                "copy-project",
                f.project.to_str().unwrap(),
                "--from",
                "claude",
                "--copy-again",
            ]
        } else {
            vec!["copy", &key]
        };
        base.extend(["--to", "codex"]);
        let mut args = base.clone();
        args.extend(["--profile", "office"]);
        let preview = || f.json(&[args.as_slice(), &["--dry-run"]].concat());
        let plan = preview();
        let review = &plan["review"];
        assert_eq!(review["codex"]["profile"], "office");
        assert_eq!(review["codex"]["provider"], "work");
        assert_eq!(review["codex"]["origin"], "https://office.example");
        assert!(!review.to_string().contains("private-"));
        let approval = ["--review", review["token"].as_str().unwrap()];
        f.denied(
            f.command().args(&base).args(approval).output().unwrap(),
            "preview expired",
        );
        fs::write(&office, settings.replace("private-secret", "different")).unwrap();
        f.denied(
            f.command().args(&args).args(approval).output().unwrap(),
            "preview expired",
        );
        fs::write(&office, settings).unwrap();
        assert_eq!(
            f.json(&["list", "--agent", "codex"])["sessions"]
                .as_array()
                .unwrap()
                .len(),
            1
        );
        let done = f.json(&[args.as_slice(), &approval].concat());
        let receipt = if batch {
            &done["results"][0]["receipt"]
        } else {
            &done
        };
        let file = fs::read_to_string(receipt["path"].as_str().unwrap()).unwrap();
        let header: Value = serde_json::from_str(file.lines().next().unwrap()).unwrap();
        assert_eq!(header["payload"]["model_provider"], "work");
        assert!(!file.contains("private-") && !file.contains("office"));
        assert_eq!(
            receipt["resume"],
            format!(
                "codex --profile office resume {}",
                receipt["id"].as_str().unwrap()
            )
        );
        assert_eq!(fs::read_to_string(config).unwrap(), default);
        assert_eq!(fs::read_to_string(office).unwrap(), settings);
        assert_eq!(
            f.json(&["copy", &key, "--to", "codex", "--if-new"])["created"],
            false
        );
        assert!(!f.home.join("called").exists());
    }
}

#[test]
fn invalid_or_mismatched_copy_profile_never_falls_back_to_default() {
    let f = Fixture::new();
    f.denied(
        f.command()
            .args(["copy", &f.key, "--to", "claude", "--profile", "office"])
            .output()
            .unwrap(),
        "--to codex",
    );
    let source = f.json(&["copy", &f.key, "--to", "claude"]);
    let key = format!("claude:{}", source["id"].as_str().unwrap());
    let home = f.home.join("custom codex");
    fs::write(
        home.join("broken.config.toml"),
        "model_provider='private-secret",
    )
    .unwrap();
    std::os::unix::fs::symlink(
        home.join("broken.config.toml"),
        home.join("link.config.toml"),
    )
    .unwrap();
    for name in ["missing", "../office", "broken", "link"] {
        let out = f
            .command()
            .args(["copy", &key, "--to", "codex", "--profile", name])
            .output()
            .unwrap();
        assert!(!out.status.success());
        assert!(!String::from_utf8_lossy(&out.stderr).contains("private-secret"));
    }
    assert_eq!(
        f.json(&["list", "--agent", "codex"])["sessions"]
            .as_array()
            .unwrap()
            .len(),
        1
    );
}

#[test]
fn desktop_choice_is_verified_before_the_batch_and_again_before_publishing() {
    let f = Fixture::new();
    let home = f.home.join("custom codex");
    let mut lib = turnraft::Library::new(f.home.join("custom claude"), home.clone());
    let source = f.json(&["copy", &f.key, "--to", "claude"]);
    let key = format!("claude:{}", source["id"].as_str().unwrap());
    let plan = lib.preview(&key).unwrap();
    let office = home.join("office.config.toml");
    let settings = "model_provider='work'";
    fs::write(&office, settings).unwrap();
    let route = lib.codex_copy_target(Some("office")).unwrap();
    let choice =
        || Some(serde_json::from_value(json!({"profile":"office","token":route.token})).unwrap());
    assert!(lib.confirm_copy_target("claude", choice()).is_err());
    assert!(lib.confirm_copy_target("codex", None).is_err());
    lib.confirm_copy_target("codex", choice()).unwrap();
    fs::write(&office, "model_provider='different'").unwrap();
    assert!(lib
        .migrate(&key, "codex", &plan.version)
        .is_err_and(|e| e.to_string().contains("settings changed")));
    assert!(lib.confirm_copy_target("codex", choice()).is_err());
    assert_eq!(
        f.json(&["list", "--agent", "codex"])["sessions"]
            .as_array()
            .unwrap()
            .len(),
        1
    );
    fs::write(&office, settings).unwrap();
    lib.confirm_copy_target("codex", choice()).unwrap();
    let receipt = lib.migrate(&key, "codex", &plan.version).unwrap();
    assert!(receipt.resume.contains("--profile office"));
}

#[test]
fn project_folder_check_is_independent_of_content_and_invalidates_old_launch() {
    let f = Fixture::new();
    for agent in ["claude", "qoder-cli"] {
        let copy = f.json(&["copy", &f.key, "--to", agent]);
        let key = format!("{agent}:{}", copy["id"].as_str().unwrap());
        let path = PathBuf::from(copy["path"].as_str().unwrap());
        let review = f.json(&["resume", &key]);
        assert_eq!(review["project_folder"], "matched");
        let token = review["token"].as_str().unwrap();
        let other = path.parent().unwrap().with_file_name("previous-location");
        fs::create_dir(&other).unwrap();
        let moved = other.join(path.file_name().unwrap());
        fs::rename(&path, &moved).unwrap();
        let check = f.json(&["copy-check", &key, "--require-intact"]);
        assert_eq!(check[0]["status"], "match");
        assert_eq!(check[0]["project_folder"], "misplaced");
        let output = f
            .command()
            .args(["copy-check", &key, "--json", "--require-project-folder"])
            .output()
            .unwrap();
        assert!(!output.status.success());
        let text = String::from_utf8(output.stdout).unwrap();
        assert!(
            !text.contains("previous-location")
                && !text.contains(&key)
                && !text.contains("private")
        );
        let plan = f.json(&["resume", &key]);
        assert_eq!(plan["project_folder"], "misplaced");
        f.denied(
            f.command()
                .args(["resume", &key, "--review", token])
                .output()
                .unwrap(),
            "expired",
        );
        fs::rename(&moved, &path).unwrap();
        assert_eq!(
            f.json(&["copy-check", &key, "--require-project-folder"])[0]["project_folder"],
            "matched"
        );
        fs::remove_dir(&f.project).unwrap();
        assert_eq!(
            f.json(&["copy-check", &key])[0]["project_folder"],
            "unverified"
        );
        fs::create_dir(&f.project).unwrap();
    }
    f.denied(
        f.command()
            .args(["copy-check", &f.key, "--require-project-folder"])
            .output()
            .unwrap(),
        "Only Claude Code",
    );
}
