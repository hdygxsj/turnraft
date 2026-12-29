//! One approval can temporarily expand a member's permissions, never the roster's.
#![cfg(unix)]

use serde_json::{json, Value};
use std::{
    fs,
    io::Write,
    os::unix::fs::PermissionsExt,
    path::{Path, PathBuf},
    process::{Command, Output, Stdio},
};

const GUEST: &str = "codex:sub1";
const ONCE: &[&str] = &["--invite", "--write-once"];

fn invite(client: &str) -> Value {
    json!({"protocol":"turnraft/v1","type":"invite","agent":client,
        "role":"修复","task":"Prepare a change"})
}

fn delegate(to: &str) -> Value {
    json!({"protocol":"turnraft/v1","type":"delegate","to":to,"task":"Check the change"})
}

fn id(job: &Value) -> &str {
    job["id"].as_str().unwrap()
}

fn version(job: &Value) -> &str {
    job["version"].as_str().unwrap()
}

fn approve<'a>(job: &'a Value, flags: &[&'a str]) -> Vec<&'a str> {
    let mut args = vec!["approve", id(job), "--version", version(job)];
    args.extend_from_slice(flags);
    args
}

struct Fixture {
    _dir: tempfile::TempDir,
    home: PathBuf,
    team: String,
}

impl Fixture {
    fn new() -> Self {
        let dir = tempfile::tempdir().unwrap();
        let home = dir.path().canonicalize().unwrap();
        for sub in ["bin", "共享 项目"] {
            fs::create_dir(home.join(sub)).unwrap();
        }
        // All four clients consume the same turnraft/v1 input. Record the actual
        // CLI options separately from the permission text given to the model.
        for exe in ["codex", "claude", "opencode", "qodercli"] {
            let path = home.join("bin").join(exe);
            fs::write(&path, r#"#!/bin/sh
set -eu
name=${0##*/}
if [ "$name" = opencode ] && [ "$1" = --version ]; then echo 1.3.3; exit; fi
test "$PWD" = "$HOME/共享 项目"
cat > "$HOME/input"
if grep -q '^TURNRAFT PLAN' "$HOME/input"; then
    echo '{"assignments":[{"agent":"codex:2","task":"Check"},{"agent":"codex:3","task":"Ship"}]}'
    exit
fi
if grep -q '^TURNRAFT BRIDGE' "$HOME/input"; then
    echo "$*" >> "$HOME/leads"
    cp "$HOME/input" "$HOME/lead"
    for file in "$HOME"/decision.[0-9]; do
        [ -f "$file" ] || break
        cat "$file"
        rm "$file"
        exit
    done
    echo '{"protocol":"turnraft/v1","type":"reply","text":"done"}'
    exit
fi
echo "$name $*" >> "$HOME/workers"
grep -q '^TURNRAFT MEMBER' "$HOME/input"
n=$(awk 'END {print NR}' "$HOME/workers")
cp "$HOME/input" "$HOME/member.$n"
if [ -f "$HOME/fail" ]; then rm "$HOME/fail"; exit 1; fi
if [ "$name" = opencode ]; then
    echo "$OPENCODE_CONFIG_CONTENT" > "$HOME/config.$n"
    echo '{"type":"step_start"}'
    echo '{"type":"text","part":{"text":"checked"}}'
    echo '{"type":"step_finish","part":{"reason":"stop"}}'
    exit
fi
if [ "$name" = claude ] && [ -f "$HOME/save" ]; then
    while [ "$1" != "--session-id" ]; do shift; done
    id=$2
    dir="$HOME/.claude/projects/shared"
    mkdir -p "$dir"
    prompt=$(awk 'NR>1{printf "\\n"} {gsub(/"/,"\\\""); printf "%s",$0}' "$HOME/input")
    cat > "$dir/$id.jsonl" <<HISTORY
{"type":"user","sessionId":"$id","cwd":"$PWD","uuid":"10000000-0000-4000-8000-000000000001","parentUuid":null,"message":{"role":"user","content":"$prompt"}}
{"type":"assistant","sessionId":"$id","cwd":"$PWD","uuid":"10000000-0000-4000-8000-000000000002","parentUuid":"10000000-0000-4000-8000-000000000001","message":{"role":"assistant","content":[{"type":"text","text":"✅ found bug"}],"stop_reason":"end_turn"}}
HISTORY
fi
echo "✅ found bug"
"#).unwrap();
            fs::set_permissions(path, fs::Permissions::from_mode(0o700)).unwrap();
        }
        let mut f = Self {
            _dir: dir,
            home,
            team: String::new(),
        };
        let saved = f.call(&[
            "create",
            "Demo",
            "--workspace",
            "共享 项目",
            "--lead",
            "codex",
            "--members",
            "codex:2,codex:3",
            "--write",
            "codex:3",
        ]);
        f.team = id(&saved).into();
        f
    }

    fn isolated(&self, mut cmd: Command) -> Command {
        cmd.env_clear()
            .current_dir(&self.home)
            .env("HOME", &self.home)
            .env("TURNRAFT_CODEX_CHAT", "exec")
            .env(
                "PATH",
                format!("{}:/usr/bin:/bin", self.home.join("bin").display()),
            );
        cmd
    }

    fn run(&self, args: &[&str], task: Option<&str>) -> Output {
        let mut cmd = self.isolated(Command::new(env!("CARGO_BIN_EXE_turnraft")));
        cmd.arg("teams").args(args);
        if let Some(task) = task {
            let mut child = cmd
                .stdin(Stdio::piped())
                .stdout(Stdio::piped())
                .stderr(Stdio::piped())
                .spawn()
                .unwrap();
            child
                .stdin
                .take()
                .unwrap()
                .write_all(task.as_bytes())
                .unwrap();
            child.wait_with_output().unwrap()
        } else {
            cmd.output().unwrap()
        }
    }

    fn call(&self, args: &[&str]) -> Value {
        let out = self.run(args, None);
        assert!(out.status.success(), "{args:?} {out:?}");
        serde_json::from_slice(&out.stdout).unwrap()
    }

    fn failed(&self, args: &[&str]) -> Value {
        let out = self.run(args, None);
        assert!(!out.status.success(), "{args:?}");
        let job: Value = serde_json::from_slice(&out.stdout).unwrap();
        assert_eq!(job["state"], "failed");
        job
    }

    fn deny(&self, args: &[&str]) {
        let calls = || [self.log("leads"), self.log("workers")];
        let before = calls();
        let out = self.run(args, None);
        assert!(
            !out.status.success() && out.stdout.is_empty(),
            "{args:?} {out:?}"
        );
        assert_eq!(calls(), before, "client launched for {args:?}");
    }

    fn chat(&self, decisions: &[Value], flags: &[&str]) -> Value {
        self.queue(decisions);
        let mut args = vec!["chat", &self.team, "review"];
        args.extend_from_slice(flags);
        self.call(&args)
    }

    fn queue(&self, decisions: &[Value]) {
        for (i, v) in decisions.iter().enumerate() {
            fs::write(self.home.join(format!("decision.{i}")), v.to_string()).unwrap();
        }
    }

    fn log(&self, name: &str) -> String {
        fs::read_to_string(self.home.join(name)).unwrap_or_default()
    }

    fn check_guest(&self, job: &Value, member: &str, call: usize, write: bool) -> Value {
        let chat = &job["chat"];
        let scope = json!({"write":false,"role":"修复"});
        assert_eq!(chat["guests"][member], scope);
        assert_eq!(chat["assignment_scopes"][call.to_string()], scope);
        assert_eq!(job["team"]["writers"], json!(["codex:3"]));
        let input = self.log(&format!("member.{call}"));
        let request: Value = serde_json::from_str(input.lines().last().unwrap()).unwrap();
        assert_eq!(request["call"], call);
        assert_eq!(request["to"], member);
        assert_eq!(request["responsibility"], "修复");
        assert!(request.get("write_once").is_none());
        let permission = if write {
            "You may edit relevant workspace files only"
        } else {
            "Read only, no edits"
        };
        assert!(input.contains(permission), "{input}");
        let workers = self.log("workers");
        let args = workers.lines().nth(call - 1).unwrap();
        let (exe, _) = member.split_once(':').unwrap();
        match (exe, write) {
            ("codex", true) => assert!(args.contains("--sandbox workspace-write")),
            ("codex", false) => assert!(args.contains("--sandbox read-only")),
            ("opencode", _) => {
                let config: Value =
                    serde_json::from_str(&self.log(&format!("config.{call}"))).unwrap();
                let role = args
                    .split_once("--agent ")
                    .unwrap()
                    .1
                    .split_whitespace()
                    .next()
                    .unwrap();
                let rules = &config["agent"][role]["permission"];
                assert_eq!(rules["*"], "deny");
                assert_eq!(rules["edit"] == "allow", write);
            }
            ("claude" | "qoder-cli", _) => {
                let mode = match (exe, write) {
                    ("claude", true) => "acceptEdits",
                    ("claude", false) => "dontAsk",
                    (_, true) => "accept_edits",
                    (_, false) => "dont_ask",
                };
                assert_eq!(args.contains("Edit,Write"), write);
                assert!(args.contains(&format!("--permission-mode {mode}")));
            }
            _ => panic!("{args}"),
        }
        request
    }
}

#[test]
fn the_same_guest_returns_read_only_on_every_client() {
    for client in ["codex", "claude", "opencode", "qoder-cli"] {
        let f = Fixture::new();
        let guest = format!("{client}:sub1");
        let pending = f.chat(
            &[invite(client), delegate(&guest)],
            &["--route", &format!("+{client},@1")],
        );
        assert_eq!(pending["state"], "review");
        f.deny(&approve(&pending, &["--write-once"]));
        f.deny(&approve(
            &pending,
            &["--invite", "--allow-write", "--write-once"],
        ));
        let first = approve(&pending, ONCE);
        let back = f.call(&first);
        assert_eq!(back["state"], "review");
        assert_eq!(back["chat"]["write_once"], json!([1]));
        f.check_guest(&back, &guest, 1, true);
        let lead: Value = serde_json::from_str(f.log("lead").lines().last().unwrap()).unwrap();
        assert_eq!(lead["requested_route"], json!([guest]));
        let roster = lead["members"].as_array().unwrap();
        let actual = roster.iter().find(|r| r["agent"] == guest).unwrap();
        assert_eq!(actual["write"], false);
        assert_eq!(actual["responsibility"], "修复");
        f.deny(&first); // Same guest, different task and approval version.
        let done = f.call(&approve(&back, &["--invite"]));
        assert_eq!(done["state"], "done");
        assert_eq!(done["chat"]["write_once"], json!([1]));
        f.check_guest(&done, &guest, 2, false);
        assert_eq!(f.log("workers").lines().count(), 2);
        assert!(f
            .log("leads")
            .lines()
            .all(|l| l.contains("--sandbox read-only")));
    }
}

#[test]
fn a_read_only_auto_invite_can_later_receive_one_edited_task_with_an_excerpt() {
    let f = Fixture::new();
    let pending = f.chat(
        &[invite("codex"), delegate(GUEST), delegate(GUEST)],
        &["--auto-invite", "codex,codex"],
    );
    assert_eq!(pending["state"], "review");
    assert_eq!(pending["chat"]["auto_invited"], json!([1]));
    f.check_guest(&pending, GUEST, 1, false);
    f.deny(&approve(&pending, &["--invite", "--allow-write"]));
    f.deny(&approve(
        &pending,
        &["--invite", "--write-once", "--share-reports", "2"],
    ));
    assert_eq!(
        f.call(&["show", id(&pending)])["version"],
        version(&pending)
    );
    let args = approve(
        &pending,
        &[
            "--invite",
            "--write-once",
            "--share-reports",
            "1:2:7",
            "--task-stdin",
        ],
    );
    let out = f.run(&args, Some("仅修正测试用例"));
    assert!(out.status.success(), "{out:?}");
    let next: Value = serde_json::from_slice(&out.stdout).unwrap();
    let member = f.check_guest(&next, GUEST, 2, true);
    assert_eq!(member["task"], "仅修正测试用例");
    assert_eq!(
        member["reports"],
        json!([{"call":1,"from":GUEST,"text":"found","excerpt":true}])
    );
    assert_eq!(next["chat"]["original_tasks"]["2"], "Check the change");
    assert_eq!(next["chat"]["shared_reports"]["2"], json!([1]));
    assert_eq!(next["state"], "review");
    let done = f.call(&approve(&next, &["--invite"]));
    assert_eq!(done["chat"]["write_once"], json!([2]));
    assert_eq!(done["chat"]["auto_invited"], json!([1]));
    assert!(f
        .check_guest(&done, GUEST, 3, false)
        .get("reports")
        .is_none());

    // A later message can authorize the same guest again. Prior grants and
    // attachments remain history even when fixed-member auto mode is on.
    f.queue(&[delegate(GUEST)]);
    let later = f.call(&[
        "say",
        id(&done),
        "adjust tests",
        "--version",
        version(&done),
        "--auto",
    ]);
    assert_eq!(later["state"], "review");
    f.deny(&approve(&pending, ONCE));
    let again = f.call(&approve(&later, ONCE));
    assert_eq!(again["chat"]["write_once"], json!([2, 4]));
    let worker = f.check_guest(&again, GUEST, 4, true);
    assert_eq!(worker["task"], "Check the change");
    assert!(worker.get("reports").is_none());
}

#[test]
fn failure_spends_the_grant_and_the_replacement_needs_fresh_approval() {
    let f = Fixture::new();
    let pending = f.chat(
        &[invite("codex"), delegate(GUEST)],
        &["--route", "+codex,@1"],
    );
    fs::write(f.home.join("fail"), "").unwrap();
    let failed = f.failed(&approve(&pending, ONCE));
    f.check_guest(&failed, GUEST, 1, true);
    assert_eq!(failed["reassignable_call"], 1);
    let retry = f.call(&[
        "reassign",
        id(&failed),
        "--to",
        "+codex",
        "--role",
        "复核",
        "--version",
        version(&failed),
    ]);
    assert_eq!(retry["state"], "review");
    assert_eq!(retry["chat"]["write_once"], json!([1]));
    assert_eq!(f.log("workers").lines().count(), 1);
    f.deny(&approve(&pending, ONCE));
    let back = f.call(&approve(&retry, &["--invite"]));
    assert_eq!(
        back["chat"]["guests"]["codex:sub2"],
        json!({"role":"复核","write":false})
    );
    let worker: Value = serde_json::from_str(f.log("member.2").lines().last().unwrap()).unwrap();
    assert_eq!(worker["to"], "codex:sub2");
    assert_eq!(worker["responsibility"], "复核");
    assert!(f
        .log("workers")
        .lines()
        .nth(1)
        .unwrap()
        .contains("--sandbox read-only"));
    let done = f.call(&approve(&back, &["--invite"]));
    assert_eq!(done["chat"]["write_once"], json!([1]));
    f.check_guest(&done, GUEST, 3, false);
}

#[test]
fn fixed_members_and_already_writable_guests_cannot_receive_temporary_grants() {
    let f = Fixture::new();
    let plan = f.call(&["plan", &f.team, "review"]);
    f.deny(&approve(&plan, ONCE));
    for member in ["codex:2", "codex:3"] {
        let review = f.chat(&[delegate(member)], &[]);
        f.deny(&approve(&review, ONCE));
        assert_eq!(f.call(&["show", id(&review)])["version"], version(&review));
    }
    let review = f.chat(&[invite("codex"), delegate(GUEST)], &[]);
    let back = f.call(&approve(&review, &["--invite", "--allow-write"]));
    f.deny(&approve(&back, ONCE));
    let done = f.call(&approve(&back, &["--invite"]));
    assert_eq!(done["chat"]["guests"][GUEST]["write"], true);
    assert!(done["chat"].get("write_once").is_none());
    assert_eq!(
        f.log("workers")
            .matches("--sandbox workspace-write")
            .count(),
        2
    );
}

#[test]
fn the_model_cannot_add_write_authority_to_an_auto_approved_decision() {
    let f = Fixture::new();
    for (mut decision, flags) in [
        (invite("codex"), &["--auto-invite", "codex"][..]),
        (delegate("codex:2"), &["--auto"][..]),
    ] {
        decision["write_once"] = json!(true);
        f.queue(&[decision]);
        let mut args = vec!["chat", f.team.as_str(), "test"];
        args.extend_from_slice(flags);
        let failed = f.failed(&args);
        assert!(failed["chat"].get("write_once").is_none());
        assert!(f.log("workers").is_empty());
    }
}

#[test]
fn edited_history_cannot_authorize_pending_or_future_calls() {
    let f = Fixture::new();
    let review = f.chat(&[invite("codex"), delegate(GUEST)], &[]);
    let path = f
        .home
        .join(".turnraft/teams")
        .join(format!("{}.run", id(&review)));
    let mut job: Value = serde_json::from_slice(&fs::read(&path).unwrap()).unwrap();
    for conflicting in [
        json!({"role":"复核","write":false}),
        json!({"role":"修复","write":true}),
    ] {
        let mut altered = job.clone();
        altered["chat"]["assignment_scopes"]["1"] = conflicting;
        fs::write(&path, altered.to_string()).unwrap();
        // Even a freshly retrieved version cannot approve mismatched scopes.
        let fresh = f.call(&["show", id(&review)]);
        f.deny(&approve(&fresh, ONCE));
    }
    job["chat"]["write_once"] = json!([1, 2, 4]);
    fs::write(path, job.to_string()).unwrap();
    let changed = f.call(&["show", id(&review)]);
    assert_ne!(version(&review), version(&changed));
    f.deny(&approve(&review, ONCE));
    let next = f.call(&approve(&changed, &["--invite"]));
    f.check_guest(&next, GUEST, 1, false);
    let done = f.call(&approve(&next, &["--invite"]));
    f.check_guest(&done, GUEST, 2, false);
    assert!(done["chat"].get("write_once").is_none());
}

#[test]
fn desktop_approval_does_not_enable_private_sends_or_terminal_resume() {
    // desk::run and the terminal API use the calling process's HOME. Keep it
    // isolated from tests running concurrently in the parent.
    let Ok(raw) = std::env::var("TURNRAFT_TEST_WRITE_ONCE") else {
        let f = Fixture::new();
        fs::write(f.home.join("save"), "").unwrap();
        let pending = f.chat(
            &[invite("claude"), delegate("claude:sub1")],
            &["--route", "+claude,@1"],
        );
        let out = f
            .isolated(Command::new(std::env::current_exe().unwrap()))
            .env("TURNRAFT_TEST_WRITE_ONCE", pending.to_string())
            .args([
                "--exact",
                "desktop_approval_does_not_enable_private_sends_or_terminal_resume",
            ])
            .output()
            .unwrap();
        assert!(
            out.status.success() && String::from_utf8_lossy(&out.stdout).contains("1 passed"),
            "{out:?}"
        );
        let done = f.call(&["show", id(&pending)]);
        assert_eq!(done["chat"]["write_once"], json!([1]));
        assert_eq!(f.log("workers").lines().count(), 2);
        f.check_guest(&done, "claude:sub1", 1, true);
        f.check_guest(&done, "claude:sub1", 2, false);
        return;
    };
    use turnraft::{desk::run, teams::claude_resume};
    let pending: Value = serde_json::from_str(&raw).unwrap();
    let job = id(&pending);
    let approve = json!({"op":"teams","action":"approve","id":job,"version":version(&pending),
        "invite":true,"write_once":true});
    for extra in [
        json!({"write_once":"true"}),
        json!({"write_once":1}),
        json!({"write_once":[1]}),
        json!({"write_once":null}),
        json!({"invite":false}),
        json!({"allow_write":true}),
        json!({"auto":true}),
        json!({"auto_invite":["codex"]}),
        json!({"action":"say","task":"changed"}),
        json!({"action":"chat","id":pending["team"]["id"],"task":"test"}),
    ] {
        let mut bad = approve.clone();
        bad.as_object_mut()
            .unwrap()
            .extend(extra.as_object().unwrap().clone());
        assert!(run(bad.clone()).is_err(), "{bad}");
    }
    assert!(!Path::new("workers").exists());
    let next = run(approve.clone()).unwrap();
    assert_eq!(next["state"], "review");
    assert!(run(approve).is_err());
    let done = run(
        json!({"op":"teams","action":"approve","id":job,"version":version(&next),
        "invite":true,"write_once":false}),
    )
    .unwrap();
    assert_eq!(done["state"], "done");
    let workspace = Path::new(done["team"]["workspace"].as_str().unwrap());
    let projects = Path::new(".claude/projects");
    let folder = workspace
        .to_string_lossy()
        .replace(|c: char| !c.is_ascii_alphanumeric(), "-");
    fs::rename(projects.join("shared"), projects.join(folder)).unwrap();
    let page = |call: usize| {
        run(json!({"op":"teams","action":"member-history","id":job,"call":call})).unwrap()
    };
    let first = page(1);
    assert_eq!(first["write"], true);
    assert_eq!(first["write_once"], true);
    assert!(first.get("member_version").is_none() && first.get("review_revision").is_none());
    let save_draft = |call: usize| {
        run(
            json!({"op":"teams","action":"save-draft","id":done["team"]["id"],
            "run":job,"call":call,"text":"Private follow-up"}),
        )
    };
    assert!(save_draft(1).is_err());
    assert_eq!(save_draft(2).unwrap()["target"]["call"], 2);
    let drafts = run(json!({"op":"teams","action":"drafts"})).unwrap();
    assert_eq!(drafts["drafts"].as_array().unwrap().len(), 1);
    for write in [false, true] {
        assert!(claude_resume(
            job,
            1,
            first["thread_id"].as_str().unwrap(),
            workspace,
            write
        )
        .is_err());
    }
    // Same member and workspace, but only the ordinary read-only thread can
    // issue its own follow-up token or be resumed through Turnraft.
    let second = page(2);
    assert_eq!(second["write"], false);
    assert!(second["member_version"].is_string());
    assert_ne!(first["thread_id"], second["thread_id"]);
    let resume = claude_resume(
        job,
        2,
        second["thread_id"].as_str().unwrap(),
        workspace,
        false,
    )
    .unwrap();
    assert!(resume.iter().any(|a| a == "dontAsk"));
    assert!(
        run(json!({"op":"teams","action":"member-say","id":job,"call":1,
        "task":"try again","version":second["member_version"],"confirm_settings":true}))
        .is_err()
    );
}
