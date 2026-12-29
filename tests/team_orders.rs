//! A saved order names steps, never an authorization or a particular guest.
#![cfg(unix)]

use serde_json::{json, Value};
use std::{
    fs,
    os::unix::fs::PermissionsExt,
    path::PathBuf,
    process::{Command, Output},
};

struct Fixture {
    _dir: tempfile::TempDir,
    home: PathBuf,
}

fn id(v: &Value) -> &str {
    v["id"].as_str().unwrap()
}

fn version(v: &Value) -> &str {
    v["version"].as_str().unwrap()
}

impl Fixture {
    fn new() -> Self {
        let dir = tempfile::tempdir().unwrap();
        let home = dir.path().canonicalize().unwrap();
        fs::create_dir(home.join("workspace")).unwrap();
        fs::create_dir(home.join("bin")).unwrap();
        let path = home.join("bin/codex");
        fs::write(
            &path,
            r#"#!/bin/sh
set -eu
cat > "$HOME/prompt"
if grep -q '^TURNRAFT BRIDGE' "$HOME/prompt"; then
    cp "$HOME/prompt" "$HOME/lead"
    cat "$HOME/decision"
else
    grep -q '^TURNRAFT MEMBER' "$HOME/prompt"
    cp "$HOME/prompt" "$HOME/member"
    echo "$*" >> "$HOME/workers"
    echo "checked"
fi
"#,
        )
        .unwrap();
        fs::set_permissions(path, fs::Permissions::from_mode(0o700)).unwrap();
        Self { _dir: dir, home }
    }

    fn isolated(&self, mut cmd: Command) -> Command {
        cmd.env_clear()
            .env("HOME", &self.home)
            .env("TURNRAFT_CODEX_CHAT", "exec")
            .env(
                "PATH",
                format!("{}:/usr/bin:/bin", self.home.join("bin").display()),
            )
            .current_dir(&self.home);
        cmd
    }

    fn output(&self, args: &[&str]) -> Output {
        let mut cmd = self.isolated(Command::new(env!("CARGO_BIN_EXE_turnraft")));
        if !self.home.join("bin/codex").exists() {
            // Force client unavailability even on hosts with a system install.
            cmd.env("CODEX_HOME", "offline")
                .env("CLAUDE_CONFIG_DIR", "offline");
        }
        cmd.arg("teams").args(args).output().unwrap()
    }

    fn call(&self, args: &[&str]) -> Value {
        let out = self.output(args);
        assert!(out.status.success(), "{args:?} {out:?}");
        serde_json::from_slice(&out.stdout).unwrap()
    }

    fn deny(&self, args: &[&str]) {
        let out = self.output(args);
        assert!(
            !out.status.success() && out.stdout.is_empty(),
            "{args:?} {out:?}"
        );
    }

    fn deny_conflicts(&self, args: &[&str]) {
        for extra in [
            &["--auto"][..],
            &["--auto-invite", "codex"],
            &["--route", "codex:2"],
        ] {
            let mut mixed = args.to_vec();
            mixed.extend(extra);
            self.deny(&mixed);
        }
    }

    fn team(&self) -> Value {
        self.call(&[
            "create",
            "demo",
            "--workspace",
            "workspace",
            "--lead",
            "codex",
            "--members",
            "codex:2,codex:3",
            "--write",
            "codex:2",
        ])
    }

    fn lead(&self, decision: &str) {
        fs::write(self.home.join("decision"), decision).unwrap();
    }

    fn prompt(&self, key: &str) -> Value {
        let raw = fs::read_to_string(self.home.join(key)).unwrap();
        assert!(!raw.contains("private order"));
        serde_json::from_str(raw.lines().last().unwrap()).unwrap()
    }
}

#[test]
fn offline_crud_checks_names_versions_and_routes_before_writing() {
    let f = Fixture::new();
    let team = f.team();
    let t = id(&team);
    fs::remove_file(f.home.join("bin/codex")).unwrap();
    let empty = json!({"orders":[],"unreadable":0});
    assert_eq!(f.call(&["orders", t]), empty);
    for route in [
        "",
        "codex",
        "codex:4",
        "codex:sub1",
        "+codex:2",
        "+unknown",
        "@1,+codex",
        "codex:2,@1",
        "+codex,@01",
        "+codex,@1,@2",
        "+codex,@1,@1,@1,@1",
    ] {
        f.deny(&["save-order", t, "test", "--route", route]);
    }
    for name in ["   ", "bad\nname", &"长".repeat(61)] {
        f.deny(&["save-order", t, name, "--route", "codex:2"]);
    }
    assert_eq!(f.call(&["orders", t]), empty);
    let saved = f.call(&[
        "save-order",
        t,
        "  复核  ",
        "--route",
        "+claude,codex:2,@1,@1",
    ]);
    assert_eq!(saved["name"], "复核");
    assert_eq!(saved["route"], json!(["+claude", "codex:2", "@1", "@1"]));
    assert_eq!(saved["missing_members"], json!([]));
    let (order, v) = (id(&saved), version(&saved));
    let mut edit = vec!["save-order", t, "复核", "--route", "codex:3"];
    f.deny(&edit);
    edit.extend(["--order", order]);
    f.deny(&edit);
    edit.extend(["--version", v]);
    let next = f.call(&edit);
    assert_eq!(id(&next), order);
    assert_ne!(version(&next), v);
    f.deny(&edit);
    f.deny(&["remove-order", t, order, "--version", v]);
    assert_eq!(f.call(&["orders", t])["orders"], json!([next]));
    assert_eq!(
        f.call(&["remove-order", t, order, "--version", version(&next)]),
        Value::Null
    );
    assert_eq!(f.call(&["orders", t]), empty);
    assert!(!f.home.join("prompt").exists());
}

#[test]
fn an_order_is_scoped_to_one_team_and_cannot_enable_automatic_dispatch() {
    let f = Fixture::new();
    let (team, other) = (f.team(), f.team());
    let saved = f.call(&["save-order", id(&team), "review", "--route", "codex:2"]);
    let (order, v) = (id(&saved), version(&saved));
    assert_eq!(f.call(&["orders", id(&other)])["orders"], json!([]));
    f.deny(&["remove-order", id(&other), order, "--version", v]);
    f.deny(&[
        "save-order",
        id(&other),
        "edit",
        "--route",
        "codex:3",
        "--order",
        order,
        "--version",
        v,
    ]);
    let t = id(&team);
    f.deny(&["chat", t, "work", "--order", order]);
    f.deny(&["chat", t, "work", "--order-version", v]);
    let mut request = ["chat", t, "work", "--order", order, "--order-version", v];
    f.deny_conflicts(&request);
    request[1] = id(&other);
    f.deny(&request);
    request[1] = t;
    request[6] = "stale";
    f.deny(&request);
    assert_eq!(f.call(&["orders", id(&team)])["orders"], json!([saved]));
    assert_eq!(f.call(&["list"])["jobs"], json!([]));
    assert!(!f.home.join("prompt").exists());
}

#[test]
fn pending_steps_are_frozen_and_each_new_turn_resolves_its_own_guest() {
    const INVITE: &str = r#"{"protocol":"turnraft/v1","type":"invite","agent":"codex","role":"Review","task":"Read"}"#;
    const ASSIGN: &str =
        r#"{"protocol":"turnraft/v1","type":"delegate","to":"codex:2","task":"Implement"}"#;
    const REPLY: &str = r#"{"protocol":"turnraft/v1","type":"reply","text":"done"}"#;
    let f = Fixture::new();
    let team = f.team();
    let t = id(&team);
    let saved = f.call(&[
        "save-order",
        t,
        "private order",
        "--route",
        "+codex,codex:2,@1",
    ]);
    let (order, v) = (id(&saved), version(&saved));
    f.lead(INVITE);
    let mut job = f.call(&["chat", t, "work", "--order", order, "--order-version", v]);
    assert_eq!(
        job["chat"]["events"][0],
        json!({"type":"user","text":"work","route":saved["route"]})
    );
    assert_eq!(f.prompt("lead")["requested_route"], saved["route"]);
    assert!(!f.home.join("workers").exists());
    let updated = f.call(&[
        "save-order",
        t,
        "again",
        "--route",
        "+codex,@1",
        "--order",
        order,
        "--version",
        v,
    ]);
    let guest = "codex:sub1";
    for (i, target) in [guest, "codex:2", guest].into_iter().enumerate() {
        assert_eq!(job["state"], "review");
        assert_eq!(job["chat"]["auto"], false);
        assert_eq!(
            job["chat"]["events"].as_array().unwrap().last().unwrap()["to"],
            target
        );
        let mut approval = vec!["approve", id(&job), "--version", version(&job)];
        if target == guest {
            f.deny(&approval);
            approval.push("--invite");
        }
        let log = fs::read_to_string(f.home.join("workers")).unwrap_or_default();
        assert_eq!(log.lines().count(), i);
        f.lead([ASSIGN, &ASSIGN.replace("codex:2", guest), REPLY][i]);
        job = f.call(&approval);
        let worker = f.prompt("member");
        assert_eq!(worker["to"], target);
        assert!(worker.get("requested_route").is_none());
        assert_eq!(
            f.prompt("lead")["requested_route"],
            json!(&["codex:2", guest][i..])
        );
    }
    assert_eq!(job["state"], "done");
    let log = fs::read_to_string(f.home.join("workers")).unwrap();
    assert_eq!(log.lines().count(), 3);
    for (line, mode) in log
        .lines()
        .zip(["read-only", "workspace-write", "read-only"])
    {
        assert!(line.contains(&format!("--sandbox {mode}")), "{line}");
    }
    // Even a real guest in the source conversation must not become a reusable ID.
    f.deny(&["save-order", t, "bad", "--route", guest]);
    let mut say = vec![
        "say",
        id(&job),
        "again",
        "--version",
        version(&job),
        "--order",
        order,
        "--order-version",
        v,
    ];
    fs::remove_file(f.home.join("prompt")).unwrap();
    f.deny(&say);
    *say.last_mut().unwrap() = version(&updated);
    f.deny_conflicts(&say);
    assert!(!f.home.join("prompt").exists());
    f.lead(INVITE);
    let pending = f.call(&say);
    assert_eq!(f.prompt("lead")["requested_route"], json!(["+codex", "@1"]));
    let events = pending["chat"]["events"].as_array().unwrap();
    assert_eq!(events[events.len() - 1]["to"], "codex:sub2");
    assert_eq!(pending["state"], "review");
    assert_eq!(fs::read_to_string(f.home.join("workers")).unwrap(), log);
    f.call(&["remove-order", t, order, "--version", version(&updated)]);
    f.lead(&ASSIGN.replace("codex:2", "codex:sub2"));
    let back = f.call(&[
        "approve",
        id(&pending),
        "--version",
        version(&pending),
        "--invite",
    ]);
    assert_eq!(back["state"], "review");
    assert_eq!(f.prompt("lead")["requested_route"], json!(["codex:sub2"]));
}

#[test]
fn desktop_orders_follow_the_workspace_lead_and_current_roster() {
    // Run desk::run against the CLI fixture without changing HOME in any sibling test.
    if std::env::var_os("TURNRAFT_TEST_ORDER_HOME").is_none() {
        let f = Fixture::new();
        let team = f.team();
        f.call(&["save-order", id(&team), "Review", "--route", "codex:3"]);
        let out = f
            .isolated(Command::new(std::env::current_exe().unwrap()))
            .env("TURNRAFT_TEST_ORDER_HOME", "1")
            .args([
                "--exact",
                "desktop_orders_follow_the_workspace_lead_and_current_roster",
            ])
            .output()
            .unwrap();
        assert!(
            out.status.success() && String::from_utf8_lossy(&out.stdout).contains("1 passed"),
            "{out:?}"
        );
        let remaining = f.call(&["orders", id(&team)]);
        assert_eq!(remaining["orders"].as_array().unwrap().len(), 1);
        assert_eq!(remaining["orders"][0]["name"], "Review");
        assert!(!f.home.join("prompt").exists());
        return;
    }

    use turnraft::desk::run;
    let team = &run(json!({"op":"teams","action":"list"})).unwrap()["teams"][0];
    let list = json!({"op":"teams","action":"orders","id":id(team)});
    let mut create = json!({"op":"teams","action":"save-order","id":id(team),"team":team,
        "name":"Build","route":["codex:2","+codex","@2"]});
    for (field, value) in [
        ("auto", json!(true)),
        ("allow_write", json!(true)),
        ("task", json!("private")),
    ] {
        let mut extra = create.clone();
        extra[field] = value;
        assert!(run(extra).is_err());
    }
    let saved = run(create.clone()).unwrap();
    let remove = json!({"op":"teams","action":"remove-order","id":id(team),
        "order":id(&saved),"version":version(&saved)});
    let mut extra = remove.clone();
    extra["route"] = json!(["codex:3"]);
    assert!(run(extra).is_err());
    let send = json!({"op":"teams","action":"chat","id":id(team),"task":"test",
        "order":id(&saved),"order_version":version(&saved)});
    create["order"] = saved["id"].clone();
    create["version"] = saved["version"].clone();
    create["name"] = json!("Review");
    assert!(run(create.clone()).is_err()); // Cannot replace another entry by renaming.
    for (key, value) in [
        ("lead", json!("codex:4")),
        ("workspace", json!("other-workspace")),
    ] {
        let mut changed = team.clone();
        if key == "workspace" {
            fs::create_dir("other-workspace").unwrap();
        }
        changed[key] = value;
        run(json!({"op":"teams","action":"save","team":changed})).unwrap();
        assert_eq!(run(list.clone()).unwrap()["orders"], json!([]));
        assert!(run(remove.clone()).is_err());
        assert!(run(send.clone()).is_err());
    }
    let mut fewer = team.clone();
    fewer["members"] = json!(["codex:3"]);
    fewer["writers"] = json!([]);
    run(json!({"op":"teams","action":"save","team":fewer})).unwrap();
    let entries = run(list.clone()).unwrap();
    let unavailable = entries["orders"]
        .as_array()
        .unwrap()
        .iter()
        .find(|v| id(v) == id(&saved))
        .unwrap();
    assert_eq!(unavailable["missing_members"], json!(["codex:2"]));
    assert!(run(send).is_err());
    create["route"] = json!(["codex:3"]);
    create["name"] = json!("Build again");
    assert!(run(create.clone()).is_err()); // The old roster is stale.
    create["team"] = fewer;
    create["version"] = unavailable["version"].clone();
    let fixed = run(create).unwrap();
    assert_eq!(fixed["missing_members"], json!([]));
    assert_eq!(id(&fixed), id(&saved));
    assert!(run(remove.clone()).is_err());
    let mut current = remove;
    current["version"] = fixed["version"].clone();
    assert_eq!(run(current).unwrap(), Value::Null);
}

#[test]
fn damaged_or_redirected_orders_are_counted_without_exposing_or_dispatching_them() {
    let f = Fixture::new();
    let team = f.team();
    let t = id(&team);
    let good = f.call(&["save-order", t, "Good", "--route", "codex:2"]);
    let saved = f.call(&["save-order", t, "Bad", "--route", "codex:3"]);
    let (order, v) = (id(&saved), version(&saved));
    let scope = f.home.join(".turnraft/teams/orders").join(t);
    let dir = fs::read_dir(scope).unwrap().next().unwrap().unwrap().path();
    let file = dir.join(format!("{order}.json"));
    assert_eq!(fs::metadata(&file).unwrap().permissions().mode() & 0o077, 0);
    let original = fs::read(&file).unwrap();
    let isolated = || {
        assert_eq!(
            f.call(&["orders", t]),
            json!({"orders":[good],"unreadable":1})
        );
        f.deny(&["chat", t, "work", "--order", order, "--order-version", v]);
        f.deny(&["remove-order", t, order, "--version", v]);
    };
    fs::write(&file, "{private broken record").unwrap();
    isolated();
    let mut forged: Value = serde_json::from_slice(&original).unwrap();
    forged["auto"] = json!(true);
    fs::write(&file, serde_json::to_vec(&forged).unwrap()).unwrap();
    isolated();
    fs::remove_file(&file).unwrap();
    let outside = f.home.join("outside");
    fs::write(&outside, &original).unwrap();
    std::os::unix::fs::symlink(&outside, &file).unwrap();
    isolated();
    assert!(file.is_symlink());
    assert_eq!(fs::read(outside).unwrap(), original);
    assert!(!f.home.join("prompt").exists());
}
