//! CLI-level checks of turnraft/v1 parallel reviews. Fake agents rendezvous
//! through files in a private HOME. No network, installed clients or models.
#![cfg(unix)]

use serde_json::{json, Value};
use std::{
    fs,
    os::unix::fs::PermissionsExt,
    path::PathBuf,
    process::{Child, Command, Output, Stdio},
    thread,
    time::{Duration, Instant},
};

fn id(v: &Value) -> &str {
    v["id"].as_str().unwrap()
}

fn version(v: &Value) -> &str {
    v["version"].as_str().unwrap()
}

fn assignment(to: &str, n: usize) -> Value {
    let mut part = json!({"to":to,"task":format!("独立检查 {n}")});
    if to.starts_with('+') {
        part["role"] = json!(format!("reviewer {n}"));
    }
    part
}

fn batch(targets: &str) -> Value {
    let rows: Vec<_> = targets
        .split(',')
        .enumerate()
        .map(|(i, to)| assignment(to, i + 1))
        .collect();
    json!({"type":"parallel","protocol":"turnraft/v1","assignments":rows})
}

fn delegate(to: &str) -> Value {
    json!({"type":"delegate","protocol":"turnraft/v1","to":to,"task":"Check this file"})
}

fn invite() -> Value {
    json!({"type":"invite","protocol":"turnraft/v1","agent":"codex","role":"audit","task":"Review changes"})
}

fn reply() -> Value {
    json!({"type":"reply","protocol":"turnraft/v1","text":"review complete"})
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
        for sub in ["bin", "工作区"] {
            fs::create_dir(home.join(sub)).unwrap();
        }
        for exe in ["claude", "codex", "opencode", "qodercli"] {
            let path = home.join("bin").join(exe);
            fs::write(
                &path,
                r#"#!/bin/sh
set -eu
name=$(basename "$0")
if [ "$name" = opencode ] && [ "$1" = --version ]; then echo 1.3.3; exit; fi
test "$PWD" = "$HOME/工作区"
input=$(cat)
case "$input" in
  "TURNRAFT BRIDGE"*)
    echo "$*" >> "$HOME/leads"
    n=$(awk 'END{print NR}' "$HOME/leads")
    printf '%s\n' "$input" > "$HOME/lead.$n"
    for f in "$HOME"/decision.[0-9]; do
        [ -f "$f" ] || break
        cat "$f"
        rm "$f"
        exit
    done
    echo '{"type":"reply","protocol":"turnraft/v1","text":"review complete"}'
    exit ;;
  "TURNRAFT SUMMARY"*)
    printf '%s\n' "$input" > "$HOME/summary"
    echo "$*" >> "$HOME/summaries"
    echo 'partial summary'
    exit ;;
  "TURNRAFT MEMBER"*) ;;
  *) echo unexpected >> "$HOME/workers"; exit 3 ;;
esac
n=$(printf '%s\n' "$input" | tail -1 | sed -n 's/.*"call":\([0-9][0-9]*\).*/\1/p')
echo "$n" >> "$HOME/workers"
test -n "$n"
echo "$name $*" > "$HOME/args.$n"
printf '%s\n' "$input" > "$HOME/member.$n"
if [ "$name" = opencode ]; then printf '%s\n' "$OPENCODE_CONFIG_CONTENT" > "$HOME/config.$n"; fi
echo "$$" > "$HOME/started.$n"
# No task can finish until every selected client has received its own task.
# Then force the reverse order. A serial implementation can't cross the barrier.
wait_for_file() {
  steps=0
  while [ ! -f "$1" ]; do
    steps=$((steps+1))
    if [ "$steps" -ge 600 ]; then echo "barrier timed out" >&2; exit 4; fi
    sleep 0.025
  done
}
if [ -f "$HOME/barrier" ]; then
  for other in $(cat "$HOME/barrier"); do wait_for_file "$HOME/started.$other"; done
  if [ -f "$HOME/hold" ] || [ -f "$HOME/hold.$n" ]; then
    touch "$HOME/holding.$n"
    wait_for_file "$HOME/release"
  fi
  next=$((n+1))
  if [ -f "$HOME/started.$next" ]; then wait_for_file "$HOME/finished.$next"; fi
fi
echo "$n" >> "$HOME/order"
touch "$HOME/finished.$n"
if [ -f "$HOME/fail.$n" ]; then echo "private-error-$n" >&2; exit 2; fi
if [ -f "$HOME/report.$n" ]; then cat "$HOME/report.$n"; exit; fi
if [ "$name" = opencode ]; then
    echo '{"type":"step_start"}'
    printf '{"type":"text","part":{"text":"report-%s"}}\n' "$n"
    echo '{"type":"step_finish","part":{"reason":"stop"}}'
else
    echo "report-$n"
fi
"#,
            )
            .unwrap();
            fs::set_permissions(path, fs::Permissions::from_mode(0o700)).unwrap();
        }
        let mut f = Self {
            _dir: dir,
            home,
            team: String::new(),
        };
        f.team = f.create("First");
        f
    }

    fn create(&self, name: &str) -> String {
        id(&self.call(&[
            "create",
            name,
            "--workspace",
            "工作区",
            "--lead",
            "codex",
            "--members",
            "codex:2,qoder-cli",
            "--write",
            "codex,codex:2,qoder-cli",
            "--role",
            "codex:2=tests",
        ]))
        .to_owned()
    }

    fn put(&self, file: &str, text: &str) {
        fs::write(self.home.join(file), text).unwrap()
    }

    fn read(&self, file: &str) -> String {
        fs::read_to_string(self.home.join(file)).unwrap_or_default()
    }

    fn queue(&self, answers: &[Value]) {
        for (i, value) in answers.iter().enumerate() {
            self.put(&format!("decision.{i}"), &value.to_string());
        }
    }

    fn prompt(&self, name: &str) -> Value {
        let input = self.read(name);
        serde_json::from_str(input.lines().last().unwrap()).unwrap()
    }

    fn cli(&self) -> Command {
        let mut cmd = Command::new(env!("CARGO_BIN_EXE_turnraft"));
        cmd.env_clear()
            .env("HOME", &self.home)
            .env(
                "PATH",
                format!("{}:/usr/bin:/bin", self.home.join("bin").display()),
            )
            .env("TURNRAFT_CODEX_CHAT", "exec")
            .current_dir(&self.home);
        cmd
    }

    fn cmd(&self, args: &[&str]) -> Command {
        let mut cmd = self.cli();
        cmd.arg("teams").args(args);
        cmd
    }

    fn cancelled_history(&self, run: &str, agents: &[&str]) -> Value {
        let out = self
            .cli()
            .arg("preview")
            .arg(format!("team:{run}"))
            .arg("--json")
            .output()
            .unwrap();
        assert!(out.status.success(), "{out:?}");
        let preview: Value = serde_json::from_slice(&out.stdout).unwrap();
        let usage = self.call(&["usage", run]);
        let threads = usage["threads"].as_array().unwrap();
        assert_eq!(threads.len(), 1 + agents.len());
        // The lead stays current while peers run. These workers never produce
        // native links, so their executed tasks depend on the batch record.
        for (i, &agent) in agents.iter().enumerate() {
            let call = i + 1;
            let task = 2 * call - 1;
            assert_eq!(
                preview["team_records"][task],
                json!({"kind":"task","agent":agent,"call":call})
            );
            assert!(preview["chat"]["messages"][task]["text"]
                .as_str()
                .unwrap()
                .contains(&format!("独立检查 {call}")));
            assert_eq!(threads[call]["agent"], agent);
            assert_eq!(threads[call]["call"], call);
            assert_eq!(threads[call]["status"], "unlinked");
        }
        preview["team_records"].clone()
    }

    fn chat<'a>(&'a self, targets: &'a str) -> [&'a str; 5] {
        [
            "chat",
            &self.team,
            "review the patch",
            "--parallel",
            targets,
        ]
    }

    fn call(&self, args: &[&str]) -> Value {
        let out = self.cmd(args).output().unwrap();
        assert!(out.status.success(), "{args:?} {out:?}");
        serde_json::from_slice(&out.stdout).unwrap()
    }

    fn deny(&self, args: &[&str]) {
        let invocations = || {
            [
                self.read("leads"),
                self.read("workers"),
                self.read("summaries"),
            ]
        };
        let before = invocations();
        let out = self.cmd(args).output().unwrap();
        assert!(
            !out.status.success() && out.stdout.is_empty(),
            "{args:?} {out:?}"
        );
        assert_eq!(invocations(), before, "unexpected dispatch for {args:?}");
    }

    fn failed(&self, args: &[&str]) -> Value {
        stopped(self.cmd(args).output().unwrap(), "failed")
    }

    fn worker(&self, n: usize, member: &str) -> Value {
        let prompt = format!("member.{n}");
        let raw = self.read(&prompt);
        assert!(raw.contains("Read only, no edits"), "{raw}");
        let task = self.prompt(&prompt);
        assert_eq!(task["protocol"], "turnraft/v1");
        assert_eq!(task["type"], "delegate");
        assert_eq!(task["from"], "codex");
        assert_eq!(task["to"], member);
        assert_eq!(task["call"], n);
        for key in [
            "history",
            "parallel",
            "members",
            "reports",
            "write_once",
            "assignments",
        ] {
            assert!(task.get(key).is_none(), "{key} in {task}");
        }
        let args = self.read(&format!("args.{n}"));
        match member.split(':').next().unwrap() {
            "codex" => assert!(args.starts_with("codex ") && args.contains("--sandbox read-only")),
            "claude" => assert!(
                args.starts_with("claude ")
                    && args.contains("Read,Glob,Grep --permission-mode dontAsk")
            ),
            "qoder-cli" => assert!(
                args.starts_with("qodercli ")
                    && args.contains("Read,Glob,Grep --permission-mode dont_ask")
            ),
            "opencode" => {
                let cfg = self.prompt(&format!("config.{n}"));
                let role = args
                    .split_once("--agent ")
                    .unwrap()
                    .1
                    .split_whitespace()
                    .next()
                    .unwrap();
                let rules = &cfg["agent"][role]["permission"];
                assert_eq!(rules["*"], "deny");
                assert_ne!(rules["edit"], "allow");
            }
            _ => panic!("{args}"),
        }
        task
    }

    fn wait(&self, child: &mut Child, files: &[&str]) {
        let end = Instant::now() + Duration::from_secs(45);
        while !files.iter().all(|f| self.home.join(f).exists()) {
            assert!(
                child.try_wait().unwrap().is_none(),
                "ended before {files:?}"
            );
            if Instant::now() >= end {
                self.put("release", "");
                let _ = child.kill();
                let _ = child.wait();
                panic!("timed out waiting for {files:?}");
            }
            thread::sleep(Duration::from_millis(25));
        }
    }
}

fn stopped(out: Output, state: &str) -> Value {
    assert!(!out.status.success(), "{out:?}");
    let job: Value = serde_json::from_slice(&out.stdout).unwrap_or_else(|_| panic!("{out:?}"));
    assert_eq!(job["state"], state, "{job}");
    job
}

#[test]
fn all_four_start_together_and_report_in_the_selected_order() {
    let f = Fixture::new();
    let targets = "+codex,+claude,codex:2,+codex";
    f.queue(&[batch(targets)]);
    f.put("barrier", "1 2 3 4");
    let done = f.call(&f.chat(targets));
    assert_eq!(done["state"], "done");
    assert_eq!(done["summary"], "review complete");
    assert_eq!(f.read("order"), "4\n3\n2\n1\n");
    let lead = f.prompt("lead.1");
    assert_eq!(
        lead["parallel"],
        json!(["+codex", "+claude", "codex:2", "+codex"])
    );
    assert!(lead["members"]
        .as_array()
        .unwrap()
        .iter()
        .all(|m| m["write"] == false));
    let summary = f.prompt("lead.2");
    assert_eq!(summary["remaining"], 0);
    assert!(summary.get("parallel").is_none());
    assert_eq!(f.read("leads").matches("--sandbox read-only").count(), 2);
    let chat = &done["chat"];
    assert_eq!(chat["parallel"], json!({"1":1,"2":1,"3":1,"4":1}));
    assert!(chat.get("write_once").is_none() && chat.get("auto_invited").is_none());
    let events = chat["events"].as_array().unwrap();
    assert_eq!(events.len(), 10);
    assert_eq!(events[0], json!({"type":"user","text":"review the patch"}));
    assert_eq!(summary["history"]["events"], json!(&events[..9]));
    for (i, member) in ["codex:sub1", "claude:sub2", "codex:2", "codex:sub3"]
        .into_iter()
        .enumerate()
    {
        let n = i + 1;
        let task = f.worker(n, member);
        let role = if member == "codex:2" {
            "tests".to_owned()
        } else {
            format!("reviewer {n}")
        };
        assert_eq!(task["responsibility"], role);
        assert_eq!(task["task"], format!("独立检查 {n}"));
        let scope = json!({"role":role,"write":false});
        assert_eq!(chat["assignment_scopes"][n.to_string()], scope);
        if member != "codex:2" {
            assert_eq!(chat["guests"][member], scope);
        }
        assert_eq!(
            events[n * 2 - 1],
            json!({"type":"delegate","call":n,"to":member,"task":task["task"]})
        );
        assert_eq!(
            events[n * 2],
            json!({"type":"report","call":n,"from":member,"text":format!("report-{n}")})
        );
    }
    // Three invitations used three of the four guest seats. Reject the
    // next pair as a unit before the lead sees this new request.
    f.deny(&[
        "say",
        id(&done),
        "again",
        "--version",
        version(&done),
        "--parallel",
        "+codex,+codex",
    ]);
    f.queue(&[delegate("codex:sub1")]);
    let review = f.call(&["say", id(&done), "again", "--version", version(&done)]);
    assert_eq!(review["state"], "review");
    assert!(f.prompt("lead.3").get("parallel").is_none());
    assert_eq!(f.read("workers").lines().count(), 4);
    assert_eq!(review["chat"]["parallel"], chat["parallel"]);
}

#[test]
fn parallel_say_limits_an_existing_writer_for_one_message_only() {
    let f = Fixture::new();
    f.queue(&[invite()]);
    let pending = f.call(&["chat", &f.team, "first"]);
    let previous = f.call(&[
        "approve",
        id(&pending),
        "--version",
        version(&pending),
        "--invite",
        "--allow-write",
    ]);
    assert!(f.read("args.1").contains("--sandbox workspace-write"));
    let targets = "codex:sub1,qoder-cli,+opencode";
    let say = [
        "say",
        id(&previous),
        "compare",
        "--version",
        version(&previous),
        "--parallel",
        targets,
    ];
    f.queue(&[batch(targets)]);
    f.put("barrier", "2 3 4");
    let done = f.call(&say);
    f.deny(&say);
    assert_eq!(done["chat"]["parallel"], json!({"2":2,"3":2,"4":2}));
    assert_eq!(done["chat"]["guests"]["codex:sub1"]["write"], true);
    assert_eq!(done["chat"]["assignment_scopes"]["1"]["write"], true);
    assert_eq!(done["chat"]["assignment_scopes"]["2"]["write"], false);
    assert_eq!(f.worker(2, "codex:sub1")["responsibility"], "audit");
    f.worker(3, "qoder-cli");
    f.worker(4, "opencode:sub2");
    let plan = f.prompt("lead.3");
    assert!(plan["members"]
        .as_array()
        .unwrap()
        .iter()
        .all(|m| m["write"] == false));
    assert_eq!(f.read("leads").matches("--sandbox read-only").count(), 2);
    f.queue(&[delegate("codex:sub1")]);
    let next = f.call(&["say", id(&done), "change", "--version", version(&done)]);
    assert_eq!(next["state"], "review");
    let last = f.call(&[
        "approve",
        id(&next),
        "--version",
        version(&next),
        "--invite",
    ]);
    assert!(f.read("args.5").contains("--sandbox workspace-write"));
    assert_eq!(last["chat"]["parallel"], done["chat"]["parallel"]);
}

#[test]
fn bad_target_lists_and_conflicting_approvals_never_reach_the_lead() {
    let f = Fixture::new();
    for targets in [
        "+codex",
        "codex:2,codex:2",
        "codex,+codex",
        "codex:3,+codex",
        "codex:sub1,+codex",
        "+codex,@1",
        "+codex,+codex:2",
        "codex:2,unknown",
        "+codex,,+claude",
        "+codex,+codex,+codex,+codex,+codex",
    ] {
        f.deny(&f.chat(targets));
    }
    let order = f.call(&["save-order", &f.team, "Review", "--route", "codex:2"]);
    for extra in [
        &["--auto"][..],
        &["--auto-invite", "codex"],
        &["--route", "codex:2"],
        &["--order", id(&order), "--order-version", version(&order)],
    ] {
        let mut args = f.chat("+codex,+claude").to_vec();
        args.extend_from_slice(extra);
        f.deny(&args);
    }
    assert_eq!(f.call(&["list"])["jobs"], json!([]));
    f.queue(&[reply()]);
    let done = f.call(&f.chat("+codex,+claude"));
    assert_eq!(done["state"], "done");
    assert!(done["chat"].get("parallel").is_none());
    assert!(done["chat"].get("guests").is_none());
    assert!(f.read("workers").is_empty());
}

#[test]
fn proposals_are_strict_and_no_partial_roster_is_saved() {
    let f = Fixture::new();
    let targets = "+codex,codex:2";
    // Parsing via a generic JSON map first would lose the duplicate key.
    f.put(
        "decision.0",
        r#"{"protocol":"turnraft/v1","type":"parallel","assignments":[
        {"to":"+codex","task":"check","role":"test"},
        {"to":"other","to":"codex:2","task":"check"}]}"#,
    );
    f.failed(&f.chat(targets));
    assert!(f.read("workers").is_empty());
    let mut invalid = vec![
        delegate("codex:2"),
        invite(),
        batch("codex:2,+codex"),
        batch("+codex"),
        batch("+codex,+claude"),
        batch("+codex,codex:2,+claude"),
        json!({"protocol":"turnraft/v1","type":"parallel",
            "assignments":[["+codex","task","role"],["codex:2","task"]]}),
    ];
    for (key, val) in [
        ("/assignments/0/role", json!(" ")),
        ("/assignments/0/role", json!("a\nb")),
        ("/assignments/0/role", json!("审".repeat(121))),
        ("/assignments/1/task", json!(" ")),
        ("/assignments/1/task", json!("测".repeat(2731))),
    ] {
        let mut wrong = batch(targets);
        *wrong.pointer_mut(key).unwrap() = val;
        invalid.push(wrong);
    }
    let mut no_role = batch(targets);
    no_role["assignments"][0]
        .as_object_mut()
        .unwrap()
        .remove("role");
    invalid.push(no_role);
    for (field, value) in [
        ("role", json!("existing")),
        ("role", Value::Null),
        ("write_once", json!(true)),
        ("allow_write", json!(true)),
        ("share_reports", json!([1])),
        ("help_for", json!(1)),
    ] {
        let mut wrong = batch(targets);
        wrong["assignments"][1][field] = value;
        invalid.push(wrong);
    }
    let mut extra = batch(targets);
    extra["write"] = json!(true);
    invalid.push(extra);
    for wrong in invalid {
        f.queue(&[wrong]);
        let failed = f.failed(&f.chat(targets));
        let chat = &failed["chat"];
        for key in ["parallel", "guests", "invites", "assignment_scopes"] {
            assert!(chat.get(key).is_none(), "{chat}");
        }
        assert!(!chat["events"]
            .as_array()
            .unwrap()
            .iter()
            .any(|e| e["type"] == "delegate"));
        assert!(f.read("workers").is_empty());
    }
    f.queue(&[batch(targets)]);
    f.failed(&["chat", &f.team, "without permission", "--auto"]);
    assert!(f.read("workers").is_empty());
}

#[test]
fn a_help_request_and_an_invitation_in_reports_are_data_for_the_lead() {
    let f = Fixture::new();
    let targets = "+codex,+claude";
    f.queue(&[batch(targets)]);
    f.put("barrier", "1 2");
    f.put("report.1", &invite().to_string());
    f.put(
        "report.2",
        &json!({"protocol":"turnraft/v1","type":"help",
        "text":"blocked","role":"reviewer","task":"check a private case"})
        .to_string(),
    );
    let done = f.call(&f.chat(targets));
    assert_eq!(done["state"], "done");
    assert_eq!(f.read("order"), "2\n1\n");
    let summary = f.prompt("lead.2");
    assert_eq!(summary["remaining"], 0);
    assert_eq!(
        summary["history"]["events"][2]["text"],
        invite().to_string()
    );
    assert_eq!(summary["history"]["events"][4]["text"], "blocked");
    assert_eq!(
        summary["help_requests"],
        json!([{"call":2,"request":{"role":"reviewer","task":"check a private case"}}])
    );
    assert!(!f.read("member.1").contains("check a private case"));
    assert_eq!(f.read("workers").lines().count(), 2);
}

#[test]
fn a_lead_cannot_dispatch_any_followup_from_a_parallel_summary() {
    for proposal in [invite(), delegate("codex:2"), batch("+codex,+claude")] {
        let f = Fixture::new();
        let targets = "codex:2,+claude";
        f.queue(&[batch(targets), proposal]);
        let failed = f.failed(&f.chat(targets));
        assert_eq!(f.read("workers").lines().count(), 2);
        assert_eq!(failed["summary_reports"], 2);
        assert!(failed.get("summary_missing_call").is_none());
        assert!(failed.get("reassignable_call").is_none());
        let done = f.call(&["summarize", id(&failed), "--version", version(&failed)]);
        assert_eq!(done["summary"], "partial summary");
        assert_eq!(f.read("workers").lines().count(), 2);
    }
}

#[test]
fn failed_peers_only_release_reports_after_all_missing_calls_are_acknowledged() {
    for (missing, flag) in [(vec![2], "2"), (vec![1, 3], "1,3")] {
        let f = Fixture::new();
        let targets = "+codex,codex:2,+claude";
        f.queue(&[batch(targets)]);
        f.put("barrier", "1 2 3");
        for n in &missing {
            f.put(&format!("fail.{n}"), "");
        }
        let failed = f.failed(&f.chat(targets));
        assert_eq!(f.read("leads").lines().count(), 1);
        assert!(f.read("summaries").is_empty());
        assert!(!failed.to_string().contains("private-error-"));
        assert_eq!(failed["chat"]["events"].as_array().unwrap().len(), 7);
        assert_eq!(failed["summary_reports"], 3 - missing.len());
        if missing.len() == 1 {
            assert_eq!(failed["summary_missing_call"], 2);
        } else {
            assert_eq!(failed["summary_missing_calls"], json!(missing));
        }
        for n in 1..=3 {
            let result = &failed["chat"]["events"][2 * n];
            if missing.contains(&n) {
                assert_eq!(*result, json!({"type":"stopped","reason":"failed"}));
                assert!(failed["error"].as_str().unwrap().contains(&format!("#{n}")));
            } else {
                assert_eq!(result["type"], "report");
                assert_eq!(result["call"], n);
                assert_eq!(result["text"], format!("report-{n}"));
            }
        }
        assert!(failed.get("reassignable_call").is_none());
        f.deny(&[
            "reassign",
            id(&failed),
            "--version",
            version(&failed),
            "--to",
            "+codex",
            "--role",
            "backup",
        ]);
        let base = ["summarize", id(&failed), "--version", version(&failed)];
        f.deny(&base);
        for wrong in ["1", "3,1", "2,2", "1,2,3"] {
            f.deny(&[&base[..], &["--skip-call", wrong]].concat());
        }
        let confirm = [&base[..], &["--skip-call", flag]].concat();
        let done = f.call(&confirm);
        assert_eq!(done["state"], "done");
        let last = done["chat"]["events"].as_array().unwrap().last().unwrap();
        assert_eq!(last["text"], "partial summary");
        let input = f.prompt("summary");
        if missing.len() == 1 {
            assert_eq!(last["skipped_call"], 2);
            assert_eq!(input["unreported"]["call"], 2);
        } else {
            assert_eq!(last["skipped_calls"], json!(missing));
            assert_eq!(input["unreported_assignments"][0]["call"], 1);
            assert_eq!(input["unreported_assignments"][1]["call"], 3);
        }
        let reports = input["reports"].as_array().unwrap();
        assert_eq!(reports.len(), 3 - missing.len());
        for report in reports {
            let n = report["call"].as_u64().unwrap() as usize;
            assert!(!missing.contains(&n));
            assert_eq!(report["result"], format!("report-{n}"));
        }
        assert!(f.read("summaries").contains("--sandbox read-only"));
        f.deny(&confirm);
        assert_eq!(f.read("workers").lines().count(), 3);
    }
}

#[test]
fn cancellation_stops_every_worker_before_releasing_the_workspace() {
    let f = Fixture::new();
    let other = f.create("Second");
    let targets = "+codex,+claude,codex:2";
    f.queue(&[batch(targets)]);
    f.put("barrier", "1 2 3");
    f.put("hold", "");
    let mut child = f
        .cmd(&f.chat(targets))
        .stdout(Stdio::piped())
        .stderr(Stdio::piped())
        .spawn()
        .unwrap();
    f.wait(&mut child, &["holding.1", "holding.2", "holding.3"]);
    let jobs = f.call(&["list"]);
    let job = &jobs["jobs"][0];
    assert_eq!(job["state"], "working");
    let active = f.call(&["show", id(job)]);
    assert_eq!(active["state"], "working");
    assert_eq!(active["chat"]["parallel"], json!({"1":1,"2":1,"3":1}));
    for n in 1..=3 {
        assert_eq!(active["chat"]["events"][2 * n - 1]["call"], n);
        assert_eq!(
            active["chat"]["events"][2 * n],
            json!({"type":"running","call":n})
        );
    }
    f.deny(&["chat", &other, "overlap", "--parallel", targets]);
    f.deny(&["say", id(job), "replace", "--version", version(&active)]);
    f.deny(&["summarize", id(job), "--version", version(&active)]);
    f.call(&["cancel", id(job)]);
    let cancelled = stopped(child.wait_with_output().unwrap(), "cancelled");
    assert_eq!(cancelled["chat"]["events"].as_array().unwrap().len(), 7);
    assert!(cancelled.get("summary_reports").is_none());
    assert!(cancelled.get("reassignable_call").is_none());
    let records = f.cancelled_history(id(job), &["codex:sub1", "claude:sub2", "codex:2"]);
    assert_eq!(records.as_array().unwrap().len(), 7);
    for n in 1..=3 {
        assert_eq!(records[2 * n], json!({"kind":"stopped"}));
        let pid: libc::pid_t = f.read(&format!("started.{n}")).trim().parse().unwrap();
        assert!(pid > 0);
        // SAFETY: signal zero only checks whether our own worker is still alive.
        assert_eq!(
            unsafe { libc::kill(pid, 0) },
            -1,
            "worker {n} survived cancellation"
        );
        assert_eq!(
            cancelled["chat"]["events"][2 * n],
            json!({"type":"stopped","reason":"cancelled"})
        );
    }
    assert!(f.read("order").is_empty());
    assert_eq!(f.read("leads").lines().count(), 1);
    assert_eq!(
        f.call(&["chat", &other, "reused workspace"])["state"],
        "done"
    );
    assert_eq!(f.call(&["show", id(job)])["state"], "cancelled");
}

#[test]
fn cancelling_only_the_remaining_peer_preserves_the_completed_report() {
    let f = Fixture::new();
    let targets = "+codex,+claude";
    f.queue(&[batch(targets)]);
    f.put("barrier", "1 2");
    f.put("hold.1", "");
    let mut child = f
        .cmd(&f.chat(targets))
        .stdout(Stdio::piped())
        .stderr(Stdio::piped())
        .spawn()
        .unwrap();
    f.wait(&mut child, &["holding.1", "finished.2"]);
    let jobs = f.call(&["list"]);
    let run = id(&jobs["jobs"][0]);
    // Only cancel once the second result is actually published to the run.
    let deadline = Instant::now() + Duration::from_secs(10);
    let live = loop {
        let view = f.call(&["show", run]);
        if view["chat"]["events"][4]["type"] == "report" {
            break view;
        }
        assert!(Instant::now() < deadline, "{view}");
        thread::sleep(Duration::from_millis(40));
    };
    let record = format!(".turnraft/teams/{run}.run");
    let snapshot = f.read(&record);
    f.call(&["cancel", run]);
    let cancelled = stopped(child.wait_with_output().unwrap(), "cancelled");
    assert_eq!(live["state"], "working");
    assert_eq!(
        live["chat"]["events"][2],
        json!({"type":"running","call":1})
    );
    assert_eq!(live["chat"]["events"][4]["text"], "report-2");
    assert_eq!(cancelled["chat"]["events"][4], live["chat"]["events"][4]);
    assert_eq!(
        cancelled["chat"]["events"][2],
        json!({"type":"stopped","reason":"cancelled"})
    );
    assert_eq!(cancelled["summary_reports"], 1);
    assert_eq!(cancelled["summary_missing_call"], 1);
    let records = f.cancelled_history(run, &["codex:sub1", "claude:sub2"]);
    assert_eq!(records[2], json!({"kind":"stopped"}));
    assert_eq!(
        records[4],
        json!({"kind":"report","agent":"claude:sub2","call":2})
    );
    assert_eq!(f.read("order"), "2\n");
    assert_eq!(f.read("leads").lines().count(), 1);
    f.deny(&[
        "summarize",
        run,
        "--version",
        version(&live),
        "--skip-call",
        "1",
    ]);
    let summary = f.call(&[
        "summarize",
        run,
        "--version",
        version(&cancelled),
        "--skip-call",
        "1",
    ]);
    assert_eq!(summary["state"], "done");
    assert_eq!(f.prompt("summary")["reports"][0]["result"], "report-2");
    // Restore the exact checkpoint as if the process died while #1 ran.
    // The ephemeral 'running' presentation must not survive losing the lock.
    f.put(&record, &snapshot);
    let recovered = f.call(&["show", run]);
    assert_eq!(recovered["state"], "interrupted");
    assert_eq!(
        recovered["chat"]["events"][2],
        json!({"type":"stopped","reason":"interrupted"})
    );
    assert_eq!(recovered["chat"]["events"][4], live["chat"]["events"][4]);
    assert_eq!(recovered["summary_missing_call"], 1);
    assert_eq!(recovered["summary_reports"], 1);
    assert_eq!(f.read("workers").lines().count(), 2);
}
