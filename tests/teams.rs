#![cfg(unix)]
use serde_json::Value;
use std::{
    fs,
    os::unix::fs::PermissionsExt,
    path::PathBuf,
    process::{Child, Command, Stdio},
    thread,
    time::Duration,
};

struct Fixture {
    _tmp: tempfile::TempDir,
    home: PathBuf,
    project: PathBuf,
}
impl Fixture {
    fn new() -> Self {
        let tmp = tempfile::tempdir().unwrap();
        let home = tmp.path().canonicalize().unwrap();
        let project = home.join("Shared 工作区");
        fs::create_dir(&project).unwrap();
        let bin = home.join("bin");
        fs::create_dir(&bin).unwrap();
        for agent in ["codex", "claude", "qodercli", "opencode"] {
            let path = bin.join(agent);
            fs::write(
                &path,
                r#"#!/bin/sh
set -eu
name=${0##*/}
if [ "$name" = opencode ] && [ "$1" = --version ]; then echo 1.3.3; exit 0; fi
echo "$name $* $PWD" >> "$HOME/log"
cat > "$HOME/request"
if grep -q '^TURNRAFT PLAN' "$HOME/request"; then
    cat "$HOME/plan"
elif grep -q '^TURNRAFT SUMMARY' "$HOME/request"; then
    cp "$HOME/request" "$HOME/recovery"
    echo "saved report summary"
elif grep -q '^TURNRAFT FINAL' "$HOME/request"; then
    if [ -e "$HOME/fail-lead" ]; then exit 2; fi
    grep -q "reviewed" "$HOME/request"
    echo "final answer"
elif [ "$name" = claude ]; then
    grep -q code-review "$HOME/request"
    if [ -e "$HOME/fail" ]; then echo "failure" >&2; exit 2; fi
    if [ -e "$HOME/wait" ]; then
        : > "$HOME/member-ready"
        sleep 30
    fi
    echo "reviewed"
elif [ "$name" = qodercli ]; then
    grep -q reviewed "$HOME/request"
    echo "checked"
else
    grep -q checked "$HOME/request"
    echo '{"type":"step_start"}'
    echo '{"type":"text","part":{"text":"finished"}}'
    echo '{"type":"step_finish","part":{"reason":"stop"}}'
fi
"#,
            )
            .unwrap();
            fs::set_permissions(path, fs::Permissions::from_mode(0o700)).unwrap();
        }
        fs::write(home.join("plan"),r#"{"assignments":[{"agent":"claude","task":"Review input"},{"agent":"qoder-cli","task":"Check"},{"agent":"opencode","task":"Summarize"}]}"#).unwrap();
        Self {
            _tmp: tmp,
            home,
            project,
        }
    }
    fn cmd(&self) -> Command {
        let mut c = Command::new(env!("CARGO_BIN_EXE_turnraft"));
        c.arg("teams")
            .env_clear()
            .env("HOME", &self.home)
            .env("TURNRAFT_CODEX_CHAT", "exec")
            .current_dir(&self.home)
            .env(
                "PATH",
                format!("{}:/usr/bin:/bin", self.home.join("bin").display()),
            );
        c
    }
    // Wait for the fixture itself to consume the assignment. On busy hosts,
    // a newly created executable can take longer to start than to run. Keep
    // that wait separate from the deadline for cancelling a running client.
    fn wait_for_start(&self, mut child: Child, marker: &str) -> Child {
        let ready = self.home.join(marker);
        let deadline = std::time::Instant::now() + Duration::from_secs(45);
        while !ready.exists() {
            if child.try_wait().unwrap().is_some() {
                panic!(
                    "exited before {marker}: {:?}",
                    child.wait_with_output().unwrap()
                );
            }
            if std::time::Instant::now() >= deadline {
                // SAFETY: the unreaped CLI owns its child process group cleanup.
                let pid = libc::pid_t::try_from(child.id()).unwrap();
                assert!(pid > 0);
                unsafe { libc::kill(pid, libc::SIGINT) };
                panic!(
                    "timed out waiting for {marker}: {:?}",
                    child.wait_with_output().unwrap()
                );
            }
            thread::sleep(Duration::from_millis(50));
        }
        child
    }
    fn call(&self, args: &[&str]) -> Value {
        let out = self.cmd().args(args).output().unwrap();
        assert!(
            out.status.success(),
            "{:?} {}",
            args,
            String::from_utf8_lossy(&out.stderr)
        );
        serde_json::from_slice(&out.stdout).unwrap()
    }
    fn team(&self) -> String {
        self.call(&[
            "create",
            "Demo",
            "--workspace",
            self.project.to_str().unwrap(),
            "--lead",
            "codex",
            "--members",
            "qoder-cli,opencode,claude",
            "--write",
            "codex,qoder-cli",
            "--role",
            "claude=code-review",
        ])["id"]
            .as_str()
            .unwrap()
            .into()
    }
}

#[test]
fn reviews_then_runs_exact_plan_with_shared_context_and_scoped_permissions() {
    let f = Fixture::new();
    let team = f.team();
    let job = f.call(&["plan", &team, "test $(touch unsafe)"]);
    let run = job["id"].as_str().unwrap();
    assert_eq!(job["state"], "review");
    assert!(fs::read_to_string(f.home.join("request"))
        .unwrap()
        .contains("code-review"));
    let log = || fs::read_to_string(f.home.join("log")).unwrap();
    assert_eq!(log().lines().count(), 1);
    assert!(!f
        .cmd()
        .args(["approve", run, "--version", "stale"])
        .output()
        .unwrap()
        .status
        .success());
    let args = [
        "approve",
        run,
        "--version",
        job["version"].as_str().unwrap(),
    ];
    let result = f.call(&args);
    assert_eq!(result["summary"], "final answer");
    assert_eq!(
        result["results"],
        serde_json::json!(["reviewed", "checked", "finished"])
    );
    assert!(!f.cmd().args(args).output().unwrap().status.success());
    let lines = log();
    let calls: Vec<_> = lines.lines().collect();
    assert_eq!(calls.len(), 5);
    assert!(calls[0].contains("--sandbox read-only"));
    assert!(calls[1].contains("--permission-mode dontAsk"));
    assert!(calls[2].contains("--permission-mode accept_edits"));
    assert!(calls[3].contains("opencode run"));
    assert!(calls[4].contains("--sandbox workspace-write"));
    assert!(calls
        .iter()
        .all(|l| l.ends_with(f.project.to_str().unwrap())));
    assert!(!f.project.join("unsafe").exists());
    assert_eq!(f.call(&["show", run])["state"], "done");
    f.call(&["remove", &team]);
    assert_eq!(f.call(&["list"])["jobs"][0]["state"], "done");
}
#[test]
fn rejects_untrusted_dispatch_and_stops_on_worker_failure() {
    let f = Fixture::new();
    let team = f.team();
    fs::write(f.home.join("fail"), "").unwrap();
    let args = ["plan", &team, "test", "--auto"];
    let out = f.cmd().args(args).output().unwrap();
    assert!(!out.status.success());
    let job: Value = serde_json::from_slice(&out.stdout).unwrap();
    assert_eq!(job["current"], "claude");
    assert_eq!(job["state"], "failed");
    assert_eq!(
        fs::read_to_string(f.home.join("log"))
            .unwrap()
            .lines()
            .count(),
        2
    );
    for invalid in [
        r#"{"assignments":[{"agent":"sh","task":"unexpected"}]}"#,
        r#"{"assignments":[{"agent":"claude","task":"x","write":true}]}"#,
        r#"{"assignments":[]}"#,
    ] {
        fs::write(f.home.join("plan"), invalid).unwrap();
        let out = f.cmd().args(args).output().unwrap();
        assert!(!out.status.success());
        assert_eq!(
            serde_json::from_slice::<Value>(&out.stdout).unwrap()["current"],
            "codex"
        );
    }
    assert_eq!(
        fs::read_to_string(f.home.join("log"))
            .unwrap()
            .lines()
            .count(),
        5
    );
}
#[test]
fn prevents_workspace_overlap_and_cancels_running_group() {
    let f = Fixture::new();
    let first = f.team();
    let second = f.team();
    fs::write(f.home.join("wait"), "").unwrap();
    let child = f
        .cmd()
        .args(["plan", &first, "one", "--auto"])
        .stdout(Stdio::piped())
        .stderr(Stdio::null())
        .spawn()
        .unwrap();
    let child = f.wait_for_start(child, "member-ready");
    let list = f.call(&["list"]);
    assert_eq!(list["jobs"][0]["state"], "working");
    let id = list["jobs"][0]["id"].as_str().unwrap();
    assert!(!f
        .cmd()
        .args(["plan", &second, "two"])
        .output()
        .unwrap()
        .status
        .success());
    f.call(&["cancel", id]);
    let out = child.wait_with_output().unwrap();
    assert_eq!(
        serde_json::from_slice::<Value>(&out.stdout).unwrap()["state"],
        "cancelled"
    );
    let pending = f.call(&["plan", &second, "two"]);
    let run = pending["id"].as_str().unwrap();
    f.call(&["cancel", run]);
    assert_eq!(f.call(&["show", run])["state"], "cancelled");
}

#[test]
fn interrupt_stops_dispatch_and_frees_workspace() {
    let f = Fixture::new();
    let team = f.team();
    fs::write(f.home.join("wait"), "").unwrap();
    let child = f
        .cmd()
        .args(["plan", &team, "fixture", "--auto"])
        .stdout(Stdio::piped())
        .stderr(Stdio::piped())
        .spawn()
        .unwrap();
    let child = f.wait_for_start(child, "member-ready");
    // SAFETY: this is the live, unreaped test child. Send SIGINT directly
    // so the test works on minimal Linux systems without a kill executable.
    let pid = libc::pid_t::try_from(child.id()).unwrap();
    assert!(pid > 0);
    assert_eq!(unsafe { libc::kill(pid, libc::SIGINT) }, 0);
    let result = child.wait_with_output().unwrap();
    let log = fs::read_to_string(f.home.join("log")).unwrap();
    assert_eq!(
        log.lines().count(),
        2,
        "dispatch continued after SIGINT: {log}"
    );
    assert_eq!(
        serde_json::from_slice::<Value>(&result.stdout).unwrap()["state"],
        "cancelled"
    );
    assert_eq!(f.call(&["plan", &team, "next"])["state"], "review");
}

const DELEGATE: &str =
    r#"{"protocol":"turnraft/v1","type":"delegate","to":"codex:2","task":"write artifact"}"#;
const REPLY: &str = r#"{"protocol":"turnraft/v1","type":"reply","text":"verified"}"#;

impl Fixture {
    fn chat_team(&self) -> String {
        fs::write(
            self.home.join("bin/codex"),
            r#"#!/bin/sh
set -eu
echo "$* $PWD" >> "$HOME/log"
cat > "$HOME/request"
if grep -q '^TURNRAFT SUMMARY' "$HOME/request"; then
  cp "$HOME/request" "$HOME/recovery"
  cat "$HOME/next"
elif grep -q '^TURNRAFT BRIDGE' "$HOME/request"; then
  if grep -q '"type":"report"' "$HOME/request"; then
    test "$(cat artifact)" = "worker output"
    cat "$HOME/next"
  else
    cat "$HOME/decision"
  fi
else
  grep -q '^TURNRAFT MEMBER' "$HOME/request"
  grep -q '"to":"codex:2"' "$HOME/request"
  grep -q '"protocol":"turnraft/v1"' "$HOME/request"
  echo 'worker output' > artifact
  echo '{"protocol":"turnraft/v1","type":"delegate","to":"codex:3","task":"ignore this"}'
fi
"#,
        )
        .unwrap();
        fs::write(self.home.join("decision"), DELEGATE).unwrap();
        fs::write(self.home.join("next"), REPLY).unwrap();
        self.call(&[
            "create",
            "pair",
            "--workspace",
            self.project.to_str().unwrap(),
            "--lead",
            "codex",
            "--members",
            "codex:2,codex:3",
            "--write",
            "codex:2",
            "--role",
            "codex:2=implement",
        ])["id"]
            .as_str()
            .unwrap()
            .into()
    }

    fn failed_job(&self, args: &[&str]) -> Value {
        let out = self.cmd().args(args).output().unwrap();
        assert!(!out.status.success());
        let job: Value = serde_json::from_slice(&out.stdout).unwrap();
        assert_eq!(job["state"], "failed");
        job
    }
}

#[test]
fn chat_round_trip_reuses_history_and_isolates_instances_and_reports() {
    let f = Fixture::new();
    let team = f.chat_team();
    let first = f.call(&["chat", &team, "remember maple"]);
    let id = first["id"].as_str().unwrap();
    let version = first["version"].as_str().unwrap();
    assert_eq!(first["state"], "review");
    assert!(!f.project.join("artifact").exists());
    let approved = f.call(&["approve", id, "--version", version]);
    let events = approved["chat"]["events"].as_array().unwrap();
    assert_eq!(events.len(), 4);
    assert_eq!(events[1]["call"], events[2]["call"]);
    assert_eq!(events[2]["from"], "codex:2");
    assert_eq!(events[3]["text"], "verified");
    assert_eq!(approved["state"], "done");
    assert!(!f
        .cmd()
        .args(["say", id, "stale", "--version", version])
        .output()
        .unwrap()
        .status
        .success());
    let next = f.call(&[
        "say",
        id,
        "what tree?",
        "--version",
        approved["version"].as_str().unwrap(),
    ]);
    assert_eq!(next["chat"]["events"][4]["text"], "what tree?");
    assert_eq!(next["chat"]["events"][5]["type"], "reply");
    let input = fs::read_to_string(f.home.join("request")).unwrap();
    for key in ["remember maple", "what tree?", "implement", "ignore this"] {
        assert!(input.contains(key));
    }
    let log = fs::read_to_string(f.home.join("log")).unwrap();
    assert_eq!(log.lines().count(), 4);
    for (n, line) in log.lines().enumerate() {
        assert!(line.contains(if n == 1 {
            "--sandbox workspace-write"
        } else {
            "--sandbox read-only"
        }));
        assert!(line.ends_with(f.project.to_str().unwrap()));
    }
    assert_eq!(f.call(&["list"])["jobs"].as_array().unwrap().len(), 1);
}

#[test]
fn four_instance_chat_routes_private_tasks_and_carries_reports_into_the_next_turn() {
    use serde_json::json;
    let f = Fixture::new();
    // Route on the reports the lead actually receives, in a different order
    // from the roster. The totals come from its stdin, never the fixture log.
    fs::write(
        f.home.join("bin/codex"),
        r#"#!/bin/sh
set -eu
echo "$* $PWD" >> "$HOME/log"
n=$(wc -l < "$HOME/log" | tr -d ' ')
input=$(cat)
printf '%s\n' "$input" > "$HOME/input-$n"
if [ "$(head -n 1 "$HOME/input-$n")" = "TURNRAFT MEMBER" ]; then
  case "$input" in
    *west-bay*) echo crates=2;;
    *east-bay*) echo crates=3;;
    *south-bay*) echo crates=5;;
    *annex-bay*) echo crates=7;;
    *) exit 1;;
  esac
  exit 0
fi
delegate() {
  printf '{"protocol":"turnraft/v1","type":"delegate","to":"codex:%s","task":"%s"}\n' "$1" "$2"
}
total() {
  sum=$(grep -Eo 'crates=[0-9]+' "$HOME/input-$n" | awk -F= '{n+=$2} END {print n}')
  printf '{"protocol":"turnraft/v1","type":"reply","text":"total %s"}\n' "$sum"
}
case "$input" in
  *crates=7*) total;;
  *"include the annex"*) delegate 4 annex-bay;;
  *crates=5*) total;;
  *crates=3*) delegate 3 south-bay;;
  *crates=2*) delegate 2 east-bay;;
  *) delegate 4 west-bay;;
esac
"#,
    )
    .unwrap();
    let team = f.call(&[
        "create",
        "Harbor",
        "--workspace",
        f.project.to_str().unwrap(),
        "--lead",
        "codex",
        "--members",
        "codex:2,codex:3,codex:4",
        "--write",
        "codex:2",
        "--role",
        "codex:2=packer",
        "--role",
        "codex:3=auditor",
        "--role",
        "codex:4=scout",
    ]);
    let first = f.call(&[
        "chat",
        team["id"].as_str().unwrap(),
        "count cargo",
        "--auto",
    ]);
    assert_eq!(first["state"], "done");
    assert_eq!(first["summary"], "total 10");
    // The same instance takes a new role on the next user turn. Its first
    // assignment must still display the read-only role it actually had.
    let mut changed = team.clone();
    changed["roles"]["codex:4"] = json!("dispatcher");
    changed["writers"] = json!(["codex:2", "codex:4"]);
    let team_path = format!(".turnraft/teams/{}.team", team["id"].as_str().unwrap());
    fs::write(f.home.join(team_path), changed.to_string()).unwrap();
    let next = f.call(&[
        "say",
        first["id"].as_str().unwrap(),
        "include the annex",
        "--version",
        first["version"].as_str().unwrap(),
        "--use-current-team",
        "--auto",
    ]);
    assert_eq!(next["id"], first["id"]);
    assert_eq!(next["team"], changed);
    assert_eq!(next["state"], "done");
    assert_eq!(next["summary"], "total 17");
    let events = next["chat"]["events"].as_array().unwrap();
    assert_eq!(events.len(), 12);
    assert_eq!(first["chat"]["events"].as_array().unwrap(), &events[..8]);
    assert_eq!(events[0], json!({"type":"user","text":"count cargo"}));
    assert_eq!(events[7], json!({"type":"reply","text":"total 10"}));
    assert_eq!(events[8], json!({"type":"user","text":"include the annex"}));
    assert_eq!(events[11], json!({"type":"reply","text":"total 17"}));

    let log = fs::read_to_string(f.home.join("log")).unwrap();
    let invocations: Vec<_> = log.lines().collect();
    assert_eq!(invocations.len(), 10);
    let input = |step: usize, write| {
        let line = invocations[step - 1];
        assert!(line.ends_with(f.project.to_str().unwrap()));
        assert!(line.contains(if write {
            "--sandbox workspace-write"
        } else {
            "--sandbox read-only"
        }));
        let text = fs::read_to_string(f.home.join(format!("input-{step}"))).unwrap();
        assert!(!text.contains("assignment_scopes"));
        text
    };
    let payload = |text: &str| serde_json::from_str::<Value>(text.lines().last().unwrap()).unwrap();
    // Each lead invocation sees precisely the history available at that point.
    for (step, len, remaining) in [
        (1, 1, 4),
        (3, 3, 3),
        (5, 5, 2),
        (7, 7, 1),
        (8, 9, 4),
        (10, 11, 3),
    ] {
        let turn = payload(&input(step, false));
        assert_eq!(turn["protocol"], "turnraft/v1");
        assert_eq!(turn["type"], "turn");
        assert_eq!(turn["lead"], "codex");
        assert_eq!(turn["remaining"], remaining);
        assert_eq!(turn["members"][2]["write"], step >= 8);
        assert_eq!(
            turn["history"]["events"].as_array().unwrap(),
            &events[..len]
        );
    }
    let calls = [
        (2, 1, "codex:4", "scout", false, "west-bay", "crates=2"),
        (4, 3, "codex:2", "packer", true, "east-bay", "crates=3"),
        (6, 5, "codex:3", "auditor", false, "south-bay", "crates=5"),
        (9, 9, "codex:4", "dispatcher", true, "annex-bay", "crates=7"),
    ];
    let saved = f.call(&["show", first["id"].as_str().unwrap()]);
    let scopes = &saved["chat"]["assignment_scopes"];
    assert_eq!(*scopes, next["chat"]["assignment_scopes"]);
    assert_eq!(scopes.as_object().unwrap().len(), calls.len());
    for (i, (step, index, member, role, write, task, report)) in calls.into_iter().enumerate() {
        let call = i + 1;
        assert_eq!(
            scopes[call.to_string()],
            json!({"role":role, "write":write})
        );
        assert_eq!(
            events[index],
            json!({"type":"delegate","call":call,"to":member,"task":task})
        );
        assert_eq!(
            events[index + 1],
            json!({"type":"report","call":call,"from":member,"text":report})
        );
        let prompt = input(step, write);
        assert_eq!(
            payload(&prompt),
            json!({
                "protocol":"turnraft/v1", "type":"delegate", "call":call, "from":"codex",
                "to":member, "responsibility":role, "task":task
            })
        );
        for private in ["count cargo", "include the annex", "crates=", "total 10"] {
            assert!(!prompt.contains(private), "leaked to {member}: {private}");
        }
        for (_, _, _, _, _, other, _) in calls {
            assert!(task == other || !prompt.contains(other));
        }
    }
}

#[test]
fn chat_team_rejects_a_fifth_participant_even_with_distinct_valid_ids() {
    let f = Fixture::new();
    let out = f
        .cmd()
        .args([
            "create",
            "Crowded",
            "--workspace",
            f.project.to_str().unwrap(),
            "--lead",
            "codex",
            "--members",
            "codex:2,codex:3,codex:4,claude",
        ])
        .output()
        .unwrap();
    assert!(!out.status.success());
    assert!(String::from_utf8_lossy(&out.stderr).contains("up to three fixed members"));
    assert_eq!(f.call(&["list"])["teams"], serde_json::json!([]));
    assert!(!f.home.join("log").exists());
}

#[test]
fn legacy_chat_only_records_scopes_for_new_assignments() {
    let f = Fixture::new();
    let team = f.chat_team();
    let first = f.call(&["chat", &team, "legacy request"]);
    let id = first["id"].as_str().unwrap();
    let path = f.home.join(format!(".turnraft/teams/{id}.run"));
    let mut archived: Value = serde_json::from_slice(&fs::read(&path).unwrap()).unwrap();
    archived["chat"]
        .as_object_mut()
        .unwrap()
        .remove("assignment_scopes");
    fs::write(path, archived.to_string()).unwrap();
    let old = f.call(&["show", id]);
    assert!(old["chat"].get("assignment_scopes").is_none());
    let next = f.call(&[
        "say",
        id,
        "new request",
        "--version",
        old["version"].as_str().unwrap(),
    ]);
    assert_eq!(next["state"], "review");
    assert_eq!(
        next["chat"]["assignment_scopes"],
        serde_json::json!({"2":{"role":"implement","write":true}})
    );
}

#[test]
fn new_instructions_supersede_pending_calls_and_do_not_reuse_approval() {
    let f = Fixture::new();
    let team = f.chat_team();
    let first = f.call(&["chat", &team, "please implement"]);
    let id = first["id"].as_str().unwrap();
    let version = first["version"].as_str().unwrap();
    fs::write(f.home.join("decision"), REPLY).unwrap();
    let reply = f.call(&["say", id, "don't write", "--version", version, "--auto"]);
    assert_eq!(reply["chat"]["events"][2]["type"], "stopped");
    assert!(!f
        .cmd()
        .args(["approve", id, "--version", version])
        .output()
        .unwrap()
        .status
        .success());
    fs::write(f.home.join("decision"), DELEGATE).unwrap();
    let review = f.call(&[
        "say",
        id,
        "try again",
        "--version",
        reply["version"].as_str().unwrap(),
    ]);
    assert_eq!(review["state"], "review");
    f.call(&["cancel", id]);
    assert_eq!(f.call(&["show", id])["state"], "cancelled");
    assert!(!f.project.join("artifact").exists());
}

#[test]
fn chat_rejects_bad_routes_versions_permission_changes_and_infinite_loops() {
    let f = Fixture::new();
    let team = f.chat_team();
    for invalid in [
        DELEGATE.replace("codex:2", "codex"),
        DELEGATE.replace("codex:2", "bash"),
        DELEGATE.replace("v1", "v2"),
        DELEGATE.replace("}", r#","write":true}"#),
        String::from("free text"),
    ] {
        fs::write(f.home.join("decision"), invalid).unwrap();
        f.failed_job(&["chat", &team, "invalid", "--auto"]);
        assert!(!f.project.join("artifact").exists());
    }
    fs::write(f.home.join("decision"), DELEGATE).unwrap();
    fs::write(f.home.join("next"), DELEGATE).unwrap();
    let job = f.failed_job(&["chat", &team, "loop", "--auto"]);
    assert!(job["error"].as_str().unwrap().contains("limit"));
    assert_eq!(
        job["chat"]["events"]
            .as_array()
            .unwrap()
            .iter()
            .filter(|e| e["type"] == "report")
            .count(),
        4
    );
}

#[test]
fn codex_lead_publishes_one_interactive_chat_and_respects_native_edits() {
    let f = Fixture::new();
    let team = f.chat_team();
    let codex = f.home.join("bin/codex");
    let script = fs::read_to_string(&codex).unwrap();
    fs::write(
        &codex,
        script.replace(
            "set -eu",
            r#"set -eu
if [ "$1" = app-server ]; then
  read -r init
  echo '{"id":1,"result":{}}'
  read -r msg
  echo "$msg" >> "$HOME/rpc"
  echo "$msg" | grep -q '"method":"thread/read"'
  id=$(echo "$msg" | sed 's/.*"threadId":"\([^"]*\)".*/\1/')
  echo '{"id":2,"result":{"thread":{"id":"'"$id"'"}}}'
  exit
fi"#,
        ),
    )
    .unwrap();
    let home = f.home.join(".codex");
    fs::create_dir(&home).unwrap();
    let first = f.call(&["chat", &team, "remember maple"]);
    assert!(first.get("codex").is_none());
    let run = first["id"].as_str().unwrap();
    let done = f.call(&[
        "approve",
        run,
        "--version",
        first["version"].as_str().unwrap(),
    ]);
    assert!(done.get("codex_error").is_none(), "{done}");
    assert_eq!(done["codex_origin"], "copy");
    let id = done["codex"]["id"].as_str().unwrap();
    let rollouts = || {
        walkdir::WalkDir::new(&home)
            .into_iter()
            .flatten()
            .filter(|e| e.file_type().is_file())
            .map(|e| e.into_path())
            .collect::<Vec<_>>()
    };
    let path = rollouts().pop().unwrap();
    let text = fs::read_to_string(&path).unwrap();
    let meta: Value = serde_json::from_str(text.lines().next().unwrap()).unwrap();
    assert_eq!(meta["payload"]["source"], "cli");
    assert_eq!(meta["payload"]["cwd"], f.project.to_str().unwrap());
    assert_eq!(meta["payload"]["id"], id);
    assert!(
        text.contains("remember maple") && text.contains("verified") && text.contains("codex:2")
    );
    assert!(!text.contains("TURNRAFT BRIDGE"));
    assert_eq!(f.call(&["codex", run])["codex"]["id"], id);
    assert_eq!(fs::read_to_string(&path).unwrap(), text);
    let settings = serde_json::json!({"type":"event_msg","payload":{"type":"thread_settings_applied","thread_id":id}});
    let text = format!("{text}{settings}\n");
    fs::write(&path, &text).unwrap();
    let next = f.call(&[
        "say",
        run,
        "what tree?",
        "--version",
        done["version"].as_str().unwrap(),
    ]);
    assert!(next.get("codex_error").is_none(), "{next}");
    assert_eq!(next["codex"]["id"], id);
    let new = fs::read_to_string(&path).unwrap();
    assert!(new.starts_with(&text) && new.contains("what tree?"));
    assert_eq!(rollouts().len(), 1);
    let user = serde_json::json!({"type":"event_msg","payload":{"type":"user_message","message":"continued in Codex"}});
    let start = serde_json::json!({"type":"event_msg","payload":{"type":"task_started","turn_id":"native-1"}});
    let end = serde_json::json!({"type":"event_msg","payload":{"type":"task_complete","turn_id":"native-1"}});
    let native = format!("{new}{start}\n{user}\n");
    fs::write(&path, &native).unwrap();
    let last = f.call(&[
        "say",
        run,
        "one more",
        "--version",
        next["version"].as_str().unwrap(),
    ]);
    assert_eq!(last["state"], "done");
    assert_eq!(last["codex_error"], "Codex session is busy");
    assert_eq!(fs::read_to_string(&path).unwrap(), native);
    let finished = format!("{native}{end}\n");
    fs::write(&path, &finished).unwrap();
    assert_eq!(f.call(&["codex", run])["codex"]["id"], id);
    let merged = fs::read_to_string(&path).unwrap();
    assert!(merged.starts_with(&finished) && merged[finished.len()..].contains("one more"));
    f.call(&["codex", run]);
    assert_eq!(fs::read_to_string(&path).unwrap(), merged);
    let altered = merged.replace("remember maple", "replaced message");
    fs::write(&path, &altered).unwrap();
    assert!(!f
        .cmd()
        .args(["codex", run])
        .output()
        .unwrap()
        .status
        .success());
    assert_eq!(fs::read_to_string(&path).unwrap(), altered);
    fs::remove_file(&path).unwrap();
    assert!(!f
        .cmd()
        .args(["codex", run])
        .output()
        .unwrap()
        .status
        .success());
    assert!(rollouts().is_empty());
}

#[test]
fn new_message_accepts_current_roster_but_old_approval_does_not() {
    let f = Fixture::new();
    let team = f.chat_team();
    let first = f.call(&["chat", &team, "first"]);
    let id = first["id"].as_str().unwrap();
    let version = first["version"].as_str().unwrap();
    let path = f.home.join(".turnraft/teams").join(format!("{team}.team"));
    let mut current = first["team"].clone();
    current["members"] = serde_json::json!(["codex:3"]);
    current["roles"] = serde_json::json!({});
    current["writers"] = serde_json::json!([]);
    fs::write(&path, current.to_string()).unwrap();
    assert!(!f
        .cmd()
        .args(["approve", id, "--version", version])
        .output()
        .unwrap()
        .status
        .success());
    assert!(!f
        .cmd()
        .args(["say", id, "stale", "--version", version])
        .output()
        .unwrap()
        .status
        .success());
    fs::write(f.home.join("decision"), REPLY).unwrap();
    let next = f.call(&[
        "say",
        id,
        "new instruction",
        "--version",
        version,
        "--use-current-team",
    ]);
    assert_eq!(next["id"], id);
    assert_eq!(next["team"], current);
    assert_eq!(next["chat"]["events"][0]["text"], "first");
    assert_eq!(next["chat"]["events"][2]["type"], "stopped");
    assert_eq!(next["state"], "done");
    assert!(!f.project.join("artifact").exists());
    current["workspace"] = serde_json::json!(f.home);
    fs::write(&path, current.to_string()).unwrap();
    assert!(!f
        .cmd()
        .args([
            "say",
            id,
            "wrong workspace",
            "--version",
            next["version"].as_str().unwrap(),
            "--use-current-team"
        ])
        .output()
        .unwrap()
        .status
        .success());
}

#[test]
fn native_codex_reads_both_sides_without_dispatching_desktop_history() {
    let f = Fixture::new();
    let team = f.chat_team();
    let id = "bd5c85e5-bf7b-4be0-886d-9cf41a52fed4";
    let dir = f.home.join(".codex/sessions/2026/06/01");
    fs::create_dir_all(&dir).unwrap();
    let path = dir.join(format!("rollout-test-{id}.jsonl"));
    let meta = serde_json::json!({"type":"session_meta","payload":{"id":id,"cwd":f.project}});
    fs::write(&path, format!("{meta}\n")).unwrap();
    let response = serde_json::json!({"id":3,"result":{"modelProvider":"openai","thread":{"path":path,"cwd":f.project,"id":id,"status":{"type":"idle"}}}});
    fs::write(f.home.join("thread"), response.to_string()).unwrap();
    fs::write(f.home.join("bin/codex"),r#"#!/bin/sh
set -eu
test "$1" = app-server
read -r init
echo '{"id":1,"result":{}}'
read -r settings
echo "$settings" | grep -q 'config/read'
if [ -e "$HOME/unverified" ]; then
  echo '{"id":2,"error":{"message":"private-error-fixture"}}'
  exit
fi
echo '{"id":2,"result":{"config":{"model_provider":"openai"}}}'
read -r open
echo "$open" >> "$HOME/rpcs"
echo "$open" | grep -q '"sandbox":"read-only"'
if [ -e "$HOME/locked" ]; then
  echo '{"id":3,"error":{"message":"already has an active writer"}}'
  exit
fi
if [ -e "$HOME/race" ]; then
  for path in "$HOME"/.codex/sessions/2026/06/01/rollout-*.jsonl; do cat "$HOME/race" >> "$path"; done
fi
cat "$HOME/thread"; echo
read -r settings
echo "$settings" | grep -q 'config/read'
echo '{"id":4,"result":{"config":{"model_provider":"openai"}}}'
read -r start
echo "$start" >> "$HOME/rpcs"
echo '{"id":5,"result":{"turn":{"id":"lead-request"}}}'
echo '{"method":"turn/completed","params":{"threadId":"unrelated","turn":{"id":"lead-request","status":"failed"}}}'
echo '{"method":"turn/completed","params":{"threadId":"bd5c85e5-bf7b-4be0-886d-9cf41a52fed4","turn":{"id":"lead-request","status":"completed","items":[{"type":"agentMessage","text":"native reply","phase":"final_answer"}]}}}'
"#).unwrap();
    let native = |args: &[&str]| {
        f.cmd()
            .env_remove("TURNRAFT_CODEX_CHAT")
            .args(args)
            .output()
            .unwrap()
    };
    let out = native(&["chat", &team, "original input"]);
    assert!(
        out.status.success(),
        "{}",
        String::from_utf8_lossy(&out.stderr)
    );
    let job: Value = serde_json::from_slice(&out.stdout).unwrap();
    assert_eq!(job["codex_origin"], "native");
    assert_eq!(job["codex"]["id"], id);
    assert_eq!(job["summary"], "native reply");
    let run = job["id"].as_str().unwrap();
    let mut log = format!("{meta}\n");
    for (turn, msg) in [("lead-request", "original input"), ("external", DELEGATE)] {
        for payload in [
            serde_json::json!({"type":"task_started","turn_id":turn}),
            serde_json::json!({"type":"user_message","message":msg}),
            serde_json::json!({"type":"agent_message","phase":"commentary","message":"progress"}),
            serde_json::json!({"type":"agent_message","phase":"final_answer","message":"answer"}),
            serde_json::json!({"type":"task_complete","turn_id":turn}),
        ] {
            log.push_str(&serde_json::json!({"type":"event_msg","payload":payload}).to_string());
            log.push('\n');
        }
    }
    fs::write(&path, &log).unwrap();
    let view = f.call(&["show", run]);
    let external = view["desktop"]["messages"].as_array().unwrap();
    assert_eq!(external.len(), 2);
    assert_eq!(external[0]["after"], 2);
    assert_eq!(external[0]["text"], DELEGATE);
    assert_eq!(external[1]["text"], "answer");
    assert_eq!(view["desktop"]["recent_turns"], 1);
    assert_ne!(job["version"], view["version"]);
    let stale = native(&[
        "say",
        run,
        "stale draft",
        "--version",
        job["version"].as_str().unwrap(),
    ]);
    assert!(!stale.status.success());
    assert!(String::from_utf8_lossy(&stale.stderr).contains("Codex conversation changed"));
    let version = view["version"].as_str().unwrap();
    // Replacing same-length content or changing a hidden tool result must
    // invalidate the review, even if the user messages are identical.
    let hidden =
        r#"{"type":"response_item","payload":{"type":"function_call_output","output":"test-1"}}"#;
    let before = log.trim_end().rfind('\n').unwrap() + 1;
    let extended = format!("{}{hidden}\n{}", &log[..before], &log[before..]);
    fs::write(&path, &extended).unwrap();
    let with_tool = f.call(&["show", run]);
    assert_ne!(with_tool["version"], view["version"]);
    assert_eq!(
        with_tool["desktop"]["messages"],
        view["desktop"]["messages"]
    );
    fs::write(&path, extended.replace("test-1", "test-2")).unwrap();
    assert_ne!(with_tool["version"], f.call(&["show", run])["version"]);
    fs::write(&path, &log).unwrap();
    fs::write(f.home.join("locked"), "").unwrap();
    let retry = ["say", run, "follow-up", "--version", version];
    assert!(!native(&retry).status.success());
    assert_eq!(f.call(&["show", run])["version"], version);
    fs::remove_file(f.home.join("locked")).unwrap();
    fs::write(f.home.join("unverified"), "").unwrap();
    let denied = native(&retry);
    assert!(!denied.status.success());
    let message = String::from_utf8_lossy(&denied.stderr);
    assert!(
        message.contains("Cannot verify the Codex destination")
            && !message.contains("private-error-fixture")
    );
    assert_eq!(f.call(&["show", run])["version"], version);
    fs::remove_file(f.home.join("unverified")).unwrap();
    // The writer is claimed after the first version check. Simulate an
    // external turn completing in the intervening window.
    let race = f.home.join("race");
    fs::write(
        &race,
        concat!(
            r#"{"type":"event_msg","payload":{"type":"task_started","turn_id":"later"}}"#,
            "\n",
            r#"{"type":"event_msg","payload":{"type":"turn_aborted","turn_id":"later"}}"#,
            "\n"
        ),
    )
    .unwrap();
    let blocked = native(&retry);
    assert!(!blocked.status.success());
    assert!(String::from_utf8_lossy(&blocked.stderr).contains("Codex conversation changed"));
    assert_eq!(f.call(&["show", run])["chat"], job["chat"]);
    fs::remove_file(race).unwrap();
    log.push_str("{\"type\":\"event_msg\",\"payload\":{\"type\":\"thread_settings_applied\"}}\n");
    fs::write(&path, &log).unwrap();
    assert_eq!(version, f.call(&["show", run])["version"]);
    assert!(native(&retry).status.success());
    let rpcs = fs::read_to_string(f.home.join("rpcs")).unwrap();
    assert_eq!(rpcs.matches("turn/start").count(), 2);
    assert!(rpcs.contains("thread/resume") && !rpcs.contains("write artifact"));
    assert_eq!(fs::read_to_string(path).unwrap(), log);
}

// The server accepts turn/start, but the user cancels before its response
// arrives. Don't close stdin before the native client records the abort.
#[test]
fn native_cancel_waits_for_the_right_turn_even_with_a_delayed_start() {
    let f = Fixture::new();
    let team = f.chat_team();
    let id = "bd5c85e5-bf7b-4be0-886d-9cf41a52fed4";
    let dir = f.home.join(".codex/sessions/2026/06/01");
    fs::create_dir_all(&dir).unwrap();
    let path = dir.join(format!("rollout-test-{id}.jsonl"));
    let meta = serde_json::json!({"type":"session_meta","payload":{"id":id,"cwd":f.project}});
    fs::write(&path, format!("{meta}\n")).unwrap();
    let response = serde_json::json!({"id":3,"result":{"modelProvider":"openai","thread":{"path":path,"cwd":f.project,"id":id,"status":{"type":"idle"}}}});
    fs::write(f.home.join("thread"), response.to_string()).unwrap();
    fs::write(f.home.join("bin/codex"),r#"#!/bin/sh
set -eu
read -r init
echo '{"id":1,"result":{}}'
read -r settings
echo "$settings" | grep -q 'config/read'
echo '{"id":2,"result":{"config":{"model_provider":"openai"}}}'
read -r open
cat "$HOME/thread"; echo
read -r settings
echo "$settings" | grep -q 'config/read'
echo '{"id":4,"result":{"config":{"model_provider":"openai"}}}'
read -r start
echo "$start" > "$HOME/started"
for i in $(seq 1 100); do
  test ! -f "$HOME/continue" || break
  sleep .05
done
sleep .25
echo '{"id":5,"result":{"turn":{"id":"slow-turn"}}}'
read -r interrupt
echo "$interrupt" > "$HOME/interrupt"
echo '{"id":6,"result":{}}'
echo '{"method":"turn/completed","params":{"threadId":"unrelated","turn":{"id":"slow-turn","status":"interrupted"}}}'
sleep .45
touch "$HOME/aborted"
echo '{"method":"turn/completed","params":{"threadId":"bd5c85e5-bf7b-4be0-886d-9cf41a52fed4","turn":{"id":"slow-turn","status":"interrupted"}}}'
"#).unwrap();
    let child = f
        .cmd()
        .env_remove("TURNRAFT_CODEX_CHAT")
        .args(["chat", &team, "cancel me"])
        .stdout(Stdio::piped())
        .spawn()
        .unwrap();
    let child = f.wait_for_start(child, "started");
    let jobs = f.call(&["list"]);
    let run = jobs["jobs"][0]["id"].as_str().unwrap();
    f.call(&["cancel", run]);
    fs::write(f.home.join("continue"), "").unwrap();
    let out = child.wait_with_output().unwrap();
    let value: Value = serde_json::from_slice(&out.stdout).unwrap();
    assert_eq!(value["state"], "cancelled");
    assert!(
        f.home.join("aborted").exists(),
        "server closed before abort was persisted"
    );
    let rpc: Value = serde_json::from_slice(&fs::read(f.home.join("interrupt")).unwrap()).unwrap();
    assert_eq!(rpc["method"], "turn/interrupt");
    assert_eq!(
        rpc["params"],
        serde_json::json!({"threadId":id,"turnId":"slow-turn"})
    );
}

// A member may fail after doing part of its work. A human can reuse that
// assignment, but no retry (including the original destination) is implicit.
#[test]
fn failed_member_can_be_reassigned_only_after_review() {
    let f = Fixture::new();
    let team = f.chat_team();
    fs::write(
        f.home.join("decision"),
        DELEGATE.replace("codex:2", "codex:3"),
    )
    .unwrap();
    let failed = f.failed_job(&["chat", &team, "implement once", "--auto"]);
    let id = failed["id"].as_str().unwrap();
    let old = failed["version"].as_str().unwrap();
    assert_eq!(failed["current"], "codex:3");
    assert_eq!(failed["reassignable_call"], 1);
    let log = || fs::read_to_string(f.home.join("log")).unwrap();
    let before = log();
    for (to, version) in [("codex", old), ("claude", old), ("codex:2", "stale")] {
        assert!(!f
            .cmd()
            .args(["reassign", id, "--to", to, "--version", version])
            .output()
            .unwrap()
            .status
            .success());
    }
    let review = f.call(&["reassign", id, "--to", "codex:2", "--version", old]);
    assert_eq!(review["state"], "review");
    assert_eq!(
        review["chat"]["assignment_scopes"],
        serde_json::json!({
            "1": {"role":"", "write":false},
            "2": {"role":"implement", "write":true}
        })
    );
    assert!(review.get("reassignable_call").is_none());
    assert_eq!(review["chat"]["auto"], false);
    assert_eq!(review["chat"]["events"][2]["reason"], "failed");
    assert_eq!(
        review["chat"]["events"][3],
        serde_json::json!({"type":"delegate","to":"codex:2","task":"write artifact","call":2,"retry_of":1})
    );
    assert!(!f
        .cmd()
        .args(["approve", id, "--version", old])
        .output()
        .unwrap()
        .status
        .success());
    assert_eq!(log(), before);
    assert!(!f.project.join("artifact").exists());
    fs::write(f.home.join("next"), DELEGATE).unwrap();
    let after = f.call(&[
        "approve",
        id,
        "--version",
        review["version"].as_str().unwrap(),
    ]);
    assert_eq!(after["state"], "review");
    assert_eq!(after["chat"]["events"][4]["from"], "codex:2");
    assert_eq!(after["chat"]["events"][4]["call"], 2);
    assert_eq!(after["chat"]["events"][5]["call"], 3);
    assert_eq!(after["codex"]["id"], failed["codex"]["id"]);
    assert_eq!(log().lines().count(), before.lines().count() + 2);
    assert!(log()
        .lines()
        .nth(before.lines().count())
        .unwrap()
        .contains("workspace-write"));
    assert_eq!(
        fs::read_to_string(f.project.join("artifact")).unwrap(),
        "worker output\n"
    );
}

#[test]
fn reassignment_respects_the_per_turn_limit_and_roster() {
    let f = Fixture::new();
    let team = f.chat_team();
    fs::write(
        f.home.join("decision"),
        DELEGATE.replace("codex:2", "codex:3"),
    )
    .unwrap();
    let mut job = f.failed_job(&["chat", &team, "try", "--auto"]);
    let id = job["id"].as_str().unwrap().to_owned();
    let path = f.home.join(".turnraft/teams").join(format!("{team}.team"));
    let original = fs::read(&path).unwrap();
    let mut changed = job["team"].clone();
    changed["writers"] = serde_json::json!(["codex:3"]);
    fs::write(&path, changed.to_string()).unwrap();
    let attempt = |v: &Value| {
        f.cmd()
            .args([
                "reassign",
                &id,
                "--to",
                "codex:3",
                "--version",
                v["version"].as_str().unwrap(),
            ])
            .output()
            .unwrap()
    };
    assert!(!attempt(&job).status.success());
    fs::write(path, original).unwrap();
    for call in 1..4 {
        assert_eq!(job["reassignable_call"], call);
        let preview = attempt(&job);
        assert!(preview.status.success());
        let review: Value = serde_json::from_slice(&preview.stdout).unwrap();
        job = f.failed_job(&[
            "approve",
            &id,
            "--version",
            review["version"].as_str().unwrap(),
        ]);
    }
    assert!(job.get("reassignable_call").is_none());
    assert!(!attempt(&job).status.success());
    assert!(!f.project.join("artifact").exists());
}

#[test]
fn lead_failure_after_report_never_offers_to_run_member_again() {
    let f = Fixture::new();
    let team = f.chat_team();
    fs::write(f.home.join("next"), "invalid lead response").unwrap();
    let failure = f.failed_job(&["chat", &team, "do it", "--auto"]);
    assert_eq!(failure["current"], "codex");
    assert_eq!(failure["chat"]["events"][2]["type"], "report");
    assert!(failure.get("reassignable_call").is_none());
    let out = f
        .cmd()
        .args([
            "reassign",
            failure["id"].as_str().unwrap(),
            "--to",
            "codex:2",
            "--version",
            failure["version"].as_str().unwrap(),
        ])
        .output()
        .unwrap();
    assert!(!out.status.success());
    assert_eq!(
        fs::read_to_string(f.home.join("log"))
            .unwrap()
            .lines()
            .filter(|s| s.contains("workspace-write"))
            .count(),
        1
    );
}

// The lead is a different CLI, so no lead connection, history or provider
// credentials can bootstrap a member. Inspect exactly what reaches turn/start.
fn member_fixture() -> (Fixture, String) {
    let f = Fixture::new();
    fs::create_dir(f.home.join(".codex")).unwrap();
    fs::write(
        f.home.join("bin/claude"),
        r#"#!/bin/sh
set -eu
cat > "$HOME/lead"
if grep -q '"type":"report"' "$HOME/lead"; then
  echo '{"protocol":"turnraft/v1","type":"reply","text":"reviewed"}'
else
  echo '{"protocol":"turnraft/v1","type":"delegate","to":"codex:2","task":"inspect locally"}'
fi
"#,
    )
    .unwrap();
    fs::write(f.home.join("bin/codex"),r#"#!/bin/sh
set -eu
echo "$*" >> "$HOME/log"
test "$1" = app-server
mode=$(cat "$HOME/mode")
id="4320d7b7-e287-4839-b46c-20817d6e25b8"
path="$CODEX_HOME/sessions/2026/12/01/rollout-member-$id.jsonl"
cwd="$PWD"
sandbox=workspaceWrite
provider=local
state=idle
case "$mode" in
  path) path="$HOME/other/rollout-member-$id.jsonl";;
  cwd) cwd="$HOME";;
  permission) sandbox=dangerFullAccess;;
  provider) provider=other;;
  active) state=active;;
  wrong_id) id="1320d7b7-e287-4839-b46c-20817d6e25b8";;
esac
IFS= read -r init
echo '{"id":1,"result":{}}'
IFS= read -r config
echo '{"id":2,"result":{"config":{"model_provider":"local","model_providers":{"local":{"base_url":"https://example.invalid/one"}}}}}'
IFS= read -r start
echo "$start" > "$HOME/thread-start"
printf '{"id":3,"result":{"model":"gpt-5.4","approvalPolicy":"never","sandbox":{"type":"%s"},"modelProvider":"%s","thread":{"id":"%s","path":"%s","cwd":"%s","status":{"type":"%s"}}}}\n' "$sandbox" "$provider" "$id" "$path" "$cwd" "$state"
IFS= read -r config
route=one
if test "$mode" = changed; then route=two; fi
printf '{"id":4,"result":{"config":{"model_provider":"local","model_providers":{"local":{"base_url":"https://example.invalid/%s"}}}}}\n' "$route"
IFS= read -r turn
printf '%s\n' "$turn" >> "$HOME/turns"
echo '{"id":5,"result":{"turn":{"id":"member-turn"}}}'
if test "$mode" = failed; then
  printf '{"method":"turn/completed","params":{"threadId":"%s","turn":{"id":"member-turn","status":"failed","error":{"message":"failed locally"}}}}\n' "$id"
else
  printf '{"method":"turn/completed","params":{"threadId":"%s","turn":{"id":"member-turn","status":"completed","items":[{"type":"agentMessage","text":"checked"}]}}}\n' "$id"
fi
"#).unwrap();
    let team = f.call(&[
        "create",
        "review",
        "--workspace",
        f.project.to_str().unwrap(),
        "--lead",
        "claude",
        "--members",
        "codex:2",
        "--write",
        "codex:2",
        "--role",
        "codex:2=inspect",
    ]);
    let id = team["id"].as_str().unwrap().to_owned();
    (f, id)
}

fn native_run(f: &Fixture, args: &[&str], success: bool) -> Value {
    let out = f
        .cmd()
        .env_remove("TURNRAFT_CODEX_CHAT")
        .args(args)
        .output()
        .unwrap();
    assert_eq!(
        out.status.success(),
        success,
        "{}",
        String::from_utf8_lossy(&out.stderr)
    );
    serde_json::from_slice(&out.stdout).unwrap()
}

#[test]
fn member_thread_is_attached_only_to_the_approved_call() {
    let (f, team) = member_fixture();
    fs::write(f.home.join("mode"), "normal").unwrap();
    let review = native_run(&f, &["chat", &team, "lead only"], true);
    let run = review["id"].as_str().unwrap();
    assert!(review["chat"].get("codex_threads").is_none());
    assert!(!f.home.join("log").exists());
    let job = native_run(
        &f,
        &[
            "approve",
            run,
            "--version",
            review["version"].as_str().unwrap(),
        ],
        true,
    );
    assert_eq!(job["state"], "done");
    assert_eq!(
        job["chat"]["codex_threads"]["1"],
        "4320d7b7-e287-4839-b46c-20817d6e25b8"
    );
    assert_eq!(job["chat"]["events"][2]["text"], "checked");
    assert!(job.get("codex").is_none());
    assert_eq!(f.call(&["show", run])["chat"], job["chat"]);
    let request = |file: &str| {
        serde_json::from_slice::<Value>(&fs::read(f.home.join(file)).unwrap()).unwrap()
    };
    let params = &request("thread-start")["params"];
    assert_eq!(params["cwd"], serde_json::json!(f.project));
    assert_eq!(params["sandbox"], "workspace-write");
    assert_eq!(params["approvalPolicy"], "never");
    assert_eq!(params["threadSource"], "user");
    let turn = request("turns");
    assert_eq!(turn["params"]["input"][0]["text"], "inspect locally");
    assert!(!turn.to_string().contains("lead only"));
    let assignment = &turn["params"]["additionalContext"]["turnraft-assignment"];
    assert_eq!(assignment["kind"], "untrusted");
    let data: Value = serde_json::from_str(assignment["value"].as_str().unwrap()).unwrap();
    assert_eq!(data["call"], 1);
    assert_eq!(data["to"], "codex:2");
    assert_eq!(data["responsibility"], "inspect");
    let lead = fs::read_to_string(f.home.join("lead")).unwrap();
    assert!(!lead.contains("codex_threads") && !lead.contains("4320d7b7"));
}

#[test]
fn member_mismatch_stops_before_the_task_and_never_retries_with_exec() {
    let (f, team) = member_fixture();
    let modes = ["path", "cwd", "permission", "provider", "active", "changed"];
    for mode in modes {
        fs::write(f.home.join("mode"), mode).unwrap();
        let job = native_run(&f, &["chat", &team, "private", "--auto"], false);
        assert_eq!(job["state"], "failed", "{mode}");
        assert!(job["chat"].get("codex_threads").is_none());
        assert!(!f.home.join("turns").exists(), "{mode}");
    }
    assert_eq!(
        fs::read_to_string(f.home.join("log")).unwrap(),
        "app-server\n".repeat(modes.len())
    );
}

#[test]
fn failed_member_link_survives_reassignment_and_rejects_duplicate_thread_ids() {
    let (f, team) = member_fixture();
    fs::write(f.home.join("mode"), "failed").unwrap();
    let job = native_run(&f, &["chat", &team, "private", "--auto"], false);
    let run = job["id"].as_str().unwrap();
    let links = &job["chat"]["codex_threads"];
    assert!(links["1"].is_string());
    assert!(job["error"].as_str().unwrap().contains("failed locally"));
    let retry = native_run(
        &f,
        &[
            "reassign",
            run,
            "--to",
            "codex:2",
            "--version",
            job["version"].as_str().unwrap(),
        ],
        true,
    );
    assert_eq!(&retry["chat"]["codex_threads"], links);
    let next = native_run(
        &f,
        &[
            "approve",
            run,
            "--version",
            retry["version"].as_str().unwrap(),
        ],
        false,
    );
    assert!(next["error"]
        .as_str()
        .unwrap()
        .contains("Unexpected Codex member thread"));
    assert_eq!(&next["chat"]["codex_threads"], links);
    assert_eq!(
        fs::read_to_string(f.home.join("turns"))
            .unwrap()
            .lines()
            .count(),
        1
    );
}

fn summarize(job: &Value) -> [&str; 4] {
    [
        "summarize",
        job["id"].as_str().unwrap(),
        "--version",
        job["version"].as_str().unwrap(),
    ]
}

#[test]
fn saved_summary_never_dispatches_and_rejects_stale_or_completed_runs() {
    let f = Fixture::new();
    let team = f.chat_team();
    fs::write(f.home.join("next"), "lead did not respond").unwrap();
    let failed = f.failed_job(&["chat", &team, "only this request", "--auto"]);
    assert_eq!(failed["summary_reports"], 1);
    let id = failed["id"].as_str().unwrap();
    let loaded = f.call(&["show", id]);
    assert_eq!(failed["version"], loaded["version"]);
    fs::write(f.home.join("next"), DELEGATE).unwrap();
    let refused = f.failed_job(&summarize(&loaded));
    assert!(refused["error"]
        .as_str()
        .unwrap()
        .contains("cannot delegate"));
    assert_eq!(refused["summary_reports"], 1);
    assert_eq!(refused["chat"]["auto"], false);
    assert!(!f
        .cmd()
        .args(summarize(&loaded))
        .output()
        .unwrap()
        .status
        .success());
    fs::write(f.home.join("next"), REPLY).unwrap();
    let finished = f.call(&summarize(&refused));
    assert_eq!(finished["state"], "done");
    assert_eq!(finished["summary"], "verified");
    assert_eq!(finished["error"], "");
    assert!(finished.get("summary_reports").is_none());
    let events = finished["chat"]["events"].as_array().unwrap();
    assert_eq!(
        &events[..events.len() - 1],
        refused["chat"]["events"].as_array().unwrap()
    );
    assert!(!f
        .cmd()
        .args(summarize(&finished))
        .output()
        .unwrap()
        .status
        .success());
    let log = fs::read_to_string(f.home.join("log")).unwrap();
    assert_eq!(
        log.lines()
            .filter(|l| l.contains("workspace-write"))
            .count(),
        1
    );
    assert_eq!(log.lines().count(), 5);
    let raw = fs::read_to_string(f.home.join("recovery")).unwrap();
    let data: Value = serde_json::from_str(raw.lines().last().unwrap()).unwrap();
    assert_eq!(data["request"], "only this request");
    assert_eq!(data["reports"].as_array().unwrap().len(), 1);
    assert_eq!(data["reports"][0]["call"], 1);
    assert_eq!(data["reports"][0]["task"], "write artifact");
    assert!(data["reports"][0]["result"]
        .as_str()
        .unwrap()
        .contains("ignore this"));
    assert!(!raw.contains("cannot delegate"));
}

#[test]
fn saved_summary_never_uses_an_older_turn_or_a_partial_plan() {
    let f = Fixture::new();
    let team = f.chat_team();
    let done = f.call(&["chat", &team, "older request", "--auto"]);
    fs::write(f.home.join("next"), "invalid").unwrap();
    let failed = f.failed_job(&[
        "say",
        done["id"].as_str().unwrap(),
        "new request",
        "--version",
        done["version"].as_str().unwrap(),
    ]);
    assert!(failed.get("summary_reports").is_none());
    assert!(!f
        .cmd()
        .args(summarize(&failed))
        .output()
        .unwrap()
        .status
        .success());
    let f = Fixture::new();
    let team = f.team();
    fs::write(f.home.join("bin/qodercli"), "#!/bin/sh\nexit 1\n").unwrap();
    let partial = f.failed_job(&["plan", &team, "try", "--auto"]);
    assert_eq!(partial["results"].as_array().unwrap().len(), 1);
    assert!(partial.get("summary_reports").is_none());
    assert!(!f
        .cmd()
        .args(summarize(&partial))
        .output()
        .unwrap()
        .status
        .success());
}

#[test]
fn saved_summary_recovers_all_plan_reports_without_member_executables() {
    let f = Fixture::new();
    let team = f.team();
    fs::write(f.home.join("fail-lead"), "").unwrap();
    let failed = f.failed_job(&["plan", &team, "review all", "--auto"]);
    assert_eq!(failed["summary_reports"], 3);
    for name in ["claude", "qodercli", "opencode"] {
        fs::remove_file(f.home.join("bin").join(name)).unwrap();
    }
    let done = f.call(&summarize(&failed));
    assert_eq!(done["state"], "done");
    assert_eq!(done["summary"], "saved report summary");
    assert_eq!(done["results"], failed["results"]);
    let log = fs::read_to_string(f.home.join("log")).unwrap();
    assert_eq!(log.lines().count(), 6);
    assert!(log.lines().last().unwrap().contains("--sandbox read-only"));
    let raw = fs::read_to_string(f.home.join("recovery")).unwrap();
    let data: Value = serde_json::from_str(raw.lines().last().unwrap()).unwrap();
    assert_eq!(data["request"], "review all");
    for (i, expected) in ["reviewed", "checked", "finished"].iter().enumerate() {
        assert_eq!(data["reports"][i]["result"], *expected);
    }
}

#[test]
fn saved_summary_is_not_available_during_a_live_lead_turn() {
    let f = Fixture::new();
    let team = f.chat_team();
    fs::write(f.home.join("next"), "bad").unwrap();
    let failed = f.failed_job(&["chat", &team, "review", "--auto"]);
    let id = failed["id"].as_str().unwrap();
    let path = f.home.join(".turnraft/teams").join(format!("{id}.run"));
    let mut interrupted: Value = serde_json::from_slice(&fs::read(&path).unwrap()).unwrap();
    interrupted["state"] = "summarizing".into();
    interrupted["chat"]["events"].as_array_mut().unwrap().pop();
    fs::write(path, serde_json::to_vec(&interrupted).unwrap()).unwrap();
    let lock = fs::File::open(f.home.join(".turnraft/teams").join(format!("{id}.active"))).unwrap();
    lock.lock().unwrap();
    let live = f.call(&["show", id]);
    assert!(live.get("summary_reports").is_none());
    assert!(!f
        .cmd()
        .args(summarize(&live))
        .output()
        .unwrap()
        .status
        .success());
    drop(lock);
    let view = f.call(&["show", id]);
    assert_eq!(view["state"], "interrupted");
    assert_eq!(view["summary_reports"], 1);
    fs::write(f.home.join("next"), REPLY).unwrap();
    let recovered = f.call(&summarize(&view));
    assert_eq!(recovered["summary"], "verified");
}

fn followup_fixture() -> (Fixture, String, PathBuf, String) {
    let (f, group) = member_fixture();
    fs::write(f.home.join("mode"), "normal").unwrap();
    let job = native_run(&f, &["chat", &group, "check", "--auto"], true);
    let run = job["id"].as_str().unwrap().to_owned();
    let id = job["chat"]["codex_threads"]["1"].as_str().unwrap();
    let dir = f.home.join(".codex/sessions/2026/12/01");
    fs::create_dir_all(&dir).unwrap();
    let path = dir.join(format!("rollout-member-{id}.jsonl"));
    let mut body = serde_json::json!({"type":"session_meta","payload":{"id":id,"cwd":f.project}})
        .to_string()
        + "\n";
    for payload in [
        serde_json::json!({"type":"task_started","turn_id":"member-turn"}),
        serde_json::json!({"type":"user_message","message":"inspect locally"}),
        serde_json::json!({"type":"agent_message","message":"checked"}),
        serde_json::json!({"type":"task_complete","turn_id":"member-turn"}),
    ] {
        body += &(serde_json::json!({"type":"event_msg","payload":payload}).to_string() + "\n");
    }
    (f, run, path, body)
}

#[test]
fn codex_member_review_rechecks_original_scope_and_resume_before_sending() {
    use serde_json::json;
    let (f, run, path, body) = followup_fixture();
    let mut lines = body
        .lines()
        .map(|line| serde_json::from_str::<Value>(line).unwrap())
        .collect::<Vec<_>>();
    lines[0]["payload"]["model_provider"] = json!("local");
    lines.insert(
        2,
        json!({"type":"turn_context","payload":{
            "turn_id":"member-turn","cwd":f.project,"model":"gpt-5.4","approval_policy":"never",
            "sandbox_policy":{"type":"workspace-write"}
        }}),
    );
    let transcript = lines.iter().map(|v| format!("{v}\n")).collect::<String>();
    fs::write(&path, &transcript).unwrap();
    let query = ["member-history", &run, "--call", "1"];
    let history = f.call(&query);
    assert!(history["review_revision"].is_string());
    assert!(history.get("member_version").is_none());
    let mut review = query.to_vec();
    review.push("--review-settings");
    let page = f.call(&review);
    assert_eq!(page["write"], true);
    let version = page["member_version"].as_str().unwrap();
    let sent = fs::read(f.home.join("turns")).unwrap();
    let reject = || {
        let result = f
            .cmd()
            .args([
                "member-say",
                &run,
                "--call",
                "1",
                "private question",
                "--version",
                version,
                "--confirm-settings",
            ])
            .output()
            .unwrap();
        assert!(!result.status.success());
        assert!(result.stdout.is_empty());
        assert!(!String::from_utf8_lossy(&result.stderr).contains("private question"));
        assert_eq!(fs::read(f.home.join("turns")).unwrap(), sent);
    };
    for mode in [
        "path",
        "cwd",
        "permission",
        "provider",
        "active",
        "wrong_id",
        "changed",
    ] {
        fs::write(f.home.join("mode"), mode).unwrap();
        reject();
        let rpc: Value =
            serde_json::from_slice(&fs::read(f.home.join("thread-start")).unwrap()).unwrap();
        assert_eq!(rpc["method"], "thread/resume");
        assert_eq!(rpc["params"]["sandbox"], "workspace-write");
        assert_eq!(rpc["params"]["model"], "gpt-5.4");
    }
    fs::write(f.home.join("mode"), "normal").unwrap();
    let log = fs::read(f.home.join("log")).unwrap();
    for bad in [
        transcript.replace("inspect locally", "modified request"),
        transcript.replace("checked", "different report"),
        transcript.replace("workspace-write", "read-only"),
        transcript.replace("never", "on-request"),
        transcript.clone() + "{",
    ] {
        fs::write(&path, bad).unwrap();
        assert!(f.call(&query).get("review_revision").is_none());
        assert!(!f.cmd().args(&review).output().unwrap().status.success());
        reject();
    }
    assert_eq!(fs::read(f.home.join("log")).unwrap(), log);
}

#[test]
fn member_history_pages_exclude_original_active_progress_and_tools() {
    use serde_json::json;
    let (f, run, path, mut body) = followup_fixture();
    let log = fs::read(f.home.join("log")).unwrap();
    let before = f.call(&["show", &run]);
    let history = ["member-history", &run, "--call", "1"];
    fs::write(&path, &body).unwrap();
    assert_eq!(f.call(&history)["total"], 0);
    for i in 1..=13 {
        let id = format!("later-{i}");
        for payload in [
            json!({"type":"task_started","turn_id":id}),
            json!({"type":"user_message","message":format!("question-{i}")}),
            json!({"type":"agent_message","message":"private-progress","phase":"commentary"}),
            json!({"type":"function_call_output","output":"private-output"}),
            json!({"type":"agent_message","phase":"final_answer","message":format!("reply-{i}")}),
        ] {
            body += &(json!({"type":"event_msg","payload":payload}).to_string() + "\n");
        }
        if i < 13 {
            let end = if i == 12 {
                "turn_aborted"
            } else {
                "task_complete"
            };
            body += &(json!({"type":"event_msg","payload":{"type":end,"turn_id":id}}).to_string()
                + "\n");
        }
    }
    fs::write(&path, &body).unwrap();
    let recent = f.call(&history);
    assert_eq!(recent["busy"], true);
    assert_eq!(recent["total"], 12);
    assert_eq!(recent["turns"].as_array().unwrap().len(), 10);
    assert_eq!(recent["before"], 3);
    assert_eq!(recent["turns"][9]["aborted"], true);
    for marker in [
        "inspect locally",
        "checked",
        "private-",
        "reply-13",
        "question-13",
    ] {
        assert!(!recent.to_string().contains(marker));
    }
    let older = f.call(&["member-history", &run, "--call", "1", "--before", "3"]);
    assert_eq!(older["turns"].as_array().unwrap().len(), 2);
    assert_eq!(older["turns"][0]["messages"][1]["text"], "reply-1");
    assert!(older["before"].is_null());
    assert_eq!(fs::read_to_string(path).unwrap(), body);
    assert_eq!(before, f.call(&["show", &run]));
    assert_eq!(log, fs::read(f.home.join("log")).unwrap());
}

#[test]
fn member_history_validates_legacy_and_native_bindings_before_display() {
    let (f, run, path, original) = followup_fixture();
    let body = original
        + r#"{"type":"event_msg","payload":{"type":"task_started","turn_id":"later-turn"}}
{"type":"event_msg","payload":{"type":"agent_message","phase":"final_answer","message":"private-reply"}}
{"type":"event_msg","payload":{"type":"task_complete","turn_id":"later-turn"}}
"#;
    let reject = |call: &str| {
        let out = f
            .cmd()
            .args(["member-history", &run, "--call", call])
            .output()
            .unwrap();
        assert!(!out.status.success());
        assert!(out.stdout.is_empty());
        assert!(!String::from_utf8_lossy(&out.stderr).contains("private-reply"));
    };
    reject("1");
    for bad in [
        body.replace("member-turn", "unrelated"),
        body.replace("Shared 工作区", "other"),
        body.clone() + "{\"type\":\"turn_context\",\"payload\":{\"cwd\":\"/tmp/other\"}}\n",
        body.replace("4320d7b7", "1220d7b7"),
        body.clone() + "{\"type\":\"event_msg\",\"payload\":{\"type\":\"thread_rolled_back\"}}\n",
        body.replace("later-turn", "member-turn"),
    ] {
        fs::write(&path, bad).unwrap();
        reject("1");
    }
    fs::write(&path, &body).unwrap();
    reject("0");
    reject("2");
    let duplicate = path.with_file_name(
        path.file_name()
            .unwrap()
            .to_string_lossy()
            .replace("member", "copy"),
    );
    fs::copy(&path, &duplicate).unwrap();
    reject("1");
    fs::remove_file(&duplicate).unwrap();
    let file = f.home.join(".turnraft/teams").join(format!("{run}.run"));
    let mut saved: Value = serde_json::from_slice(&fs::read(&file).unwrap()).unwrap();
    assert_eq!(saved["chat"]["member_turns"]["1"], "member-turn");
    saved["chat"]
        .as_object_mut()
        .unwrap()
        .remove("member_turns");
    fs::write(&file, serde_json::to_vec(&saved).unwrap()).unwrap();
    let old = f.call(&["member-history", &run, "--call", "1"]);
    assert_eq!(old["turns"][0]["messages"][0]["text"], "private-reply");
    fs::write(&path, body.replace("inspect locally", "unrelated task")).unwrap();
    reject("1");
    fs::rename(&path, f.home.join("archived")).unwrap();
    std::os::unix::fs::symlink(f.home.join("archived"), &path).unwrap();
    reject("1");
}

fn claude_fixture(save: bool, write: bool) -> (Fixture, String) {
    let f = Fixture::new();
    fs::write(f.home.join("bin/claude"),r#"#!/bin/sh
set -eu
cat > "$HOME/input"
echo "$*" >> "$HOME/args"
if grep -q '^TURNRAFT BRIDGE' "$HOME/input"; then
  if [ -f "$HOME/next" ]; then
    cat "$HOME/next"
  elif grep -q 'member result' "$HOME/input"; then
    echo '{"protocol":"turnraft/v1","type":"reply","text":"done"}'
  else
    echo '{"protocol":"turnraft/v1","type":"delegate","to":"claude:2","task":"inspect"}'
  fi
  exit
fi
while [ "$1" != "--session-id" ]; do shift; done
id=$2
if [ -f "$HOME/save" ]; then
  dir="$HOME/.claude/projects/shared"
  mkdir -p "$dir"
  prompt=$(awk 'NR>1{printf "\\n"} {gsub(/"/,"\\\""); printf "%s",$0}' "$HOME/input")
  cat > "$dir/$id.jsonl" <<EOF
{"type":"user","sessionId":"$id","cwd":"$PWD","uuid":"10000000-0000-4000-8000-000000000001","parentUuid":null,"message":{"role":"user","content":"$prompt"}}
{"type":"assistant","sessionId":"$id","cwd":"$PWD","uuid":"10000000-0000-4000-8000-000000000002","parentUuid":"10000000-0000-4000-8000-000000000001","message":{"role":"assistant","content":[{"type":"text","text":"member result"}],"stop_reason":"end_turn"}}
EOF
fi
echo "member result"
"#).unwrap();
    if save {
        fs::write(f.home.join("save"), "").unwrap();
    }
    let mut args = vec![
        "create",
        "test",
        "--workspace",
        f.project.to_str().unwrap(),
        "--lead",
        "claude",
        "--members",
        "claude:2",
    ];
    if write {
        args.extend(["--write", "claude:2"]);
    }
    let team = f.call(&args);
    (f, team["id"].as_str().unwrap().to_owned())
}

fn claude_conversation(save: bool, write: bool) -> (Fixture, Value) {
    let (f, team) = claude_fixture(save, write);
    let job = f.call(&["chat", &team, "start", "--auto"]);
    assert_eq!(job["summary"], "done");
    assert!(job["chat"].get("member_turns").is_none());
    let args = fs::read_to_string(f.home.join("args")).unwrap();
    assert_eq!(args.lines().count(), 3);
    assert_eq!(args.matches("--session-id").count(), 1);
    (f, job)
}

#[test]
fn claude_without_history_returns_report_without_retry_or_link() {
    let (_, job) = claude_conversation(false, false);
    assert!(job["chat"].get("claude_threads").is_none());
}

#[test]
fn claude_resume_checks_current_permissions_and_uses_the_verified_session() {
    // The library resolves HOME. Run it in a child so other tests never see our paths.
    if let Ok(raw) = std::env::var("TURNRAFT_TEST_CLAUDE_RESUME") {
        let job: Value = serde_json::from_str(&raw).unwrap();
        let run = job["id"].as_str().unwrap();
        let workspace = std::path::Path::new(job["team"]["workspace"].as_str().unwrap());
        let session = job["chat"]["claude_threads"]["1"]["id"].as_str().unwrap();
        let write = job["chat"]["claude_threads"]["1"]["write"]
            .as_bool()
            .unwrap();
        let resume = turnraft::teams::claude_resume;
        let args = resume(run, 1, session, workspace, write).unwrap();
        assert_eq!(args[0], workspace.to_str().unwrap());
        assert_eq!(args[3], "--strict-mcp-config");
        assert_eq!(
            args[5],
            if write {
                "Read,Glob,Grep,Edit,Write"
            } else {
                "Read,Glob,Grep"
            }
        );
        assert_eq!(args[7], if write { "acceptEdits" } else { "dontAsk" });
        assert_eq!(&args[8..], ["--resume", session]);
        assert!(resume(run, 1, session, workspace, !write).is_err());
        assert!(resume(run, 1, "other", workspace, write).is_err());
        assert!(resume(run, 1, session, workspace.parent().unwrap(), write).is_err());
        assert!(resume(run, 2, session, workspace, write).is_err());
        let mut team = job["team"].clone();
        let path = workspace
            .parent()
            .unwrap()
            .join(".turnraft/teams")
            .join(format!("{}.team", team["id"].as_str().unwrap()));
        if write {
            team["writers"] = serde_json::json!([]);
        } else {
            team["members"] = serde_json::json!(["codex"]);
        }
        fs::write(path, team.to_string()).unwrap();
        assert!(resume(run, 1, session, workspace, write).is_err());
        return;
    }
    for write in [false, true] {
        let (f, job) = claude_conversation(true, write);
        assert_eq!(job["chat"]["claude_threads"]["1"]["write"], write);
        let result = Command::new(std::env::current_exe().unwrap())
            .env_clear()
            .env("HOME", &f.home)
            .env("PATH", f.home.join("bin"))
            .env("TURNRAFT_TEST_CLAUDE_RESUME", job.to_string())
            .args([
                "--exact",
                "claude_resume_checks_current_permissions_and_uses_the_verified_session",
            ])
            .output()
            .unwrap();
        let log = String::from_utf8_lossy(&result.stdout);
        assert!(result.status.success() && log.contains("1 passed"), "{log}");
    }
}

#[test]
fn claude_member_history_is_local_and_rejects_changes_to_the_chain() {
    use serde_json::json;
    let (f, job) = claude_conversation(true, false);
    let session = job["chat"]["claude_threads"]["1"]["id"].as_str().unwrap();
    let path = f
        .home
        .join(".claude/projects/shared")
        .join(format!("{session}.jsonl"));
    let mut body = fs::read_to_string(&path).unwrap();
    let query = ["member-history", job["id"].as_str().unwrap(), "--call", "1"];
    let misplaced = f.call(&query);
    assert_eq!(misplaced["total"], 0);
    assert_eq!(misplaced["project_folder"], "misplaced");
    assert!(misplaced.get("member_version").is_none());
    let mut parent = "10000000-0000-4000-8000-000000000002".to_owned();
    for i in 1..=13 {
        for (kind, content, stop) in [
            ("user", json!(format!("question {i}")), ""),
            (
                "assistant",
                json!([{"type":"text","text":"private progress"},{"type":"tool_use"}]),
                "tool_use",
            ),
            (
                "user",
                json!([{"type":"tool_result","content":"private output"}]),
                "",
            ),
            (
                "assistant",
                json!([{"type":"thinking","thinking":"private reasoning"},{"type":"text","text":format!("answer {i}")}]),
                "end_turn",
            ),
        ] {
            let id = uuid::Uuid::new_v4().to_string();
            let row = json!({"sessionId":session,"cwd":f.project,"type":kind,"parentUuid":parent,"uuid":id,"message":{"role":kind,"content":content,"stop_reason":stop}});
            body += &format!("{row}\n");
            parent = id;
            if i == 13 {
                break;
            }
        }
    }
    body +=
        "{\"isSidechain\":true,\"type\":\"user\",\"message\":{\"content\":\"private branch\"}}\n";
    fs::write(&path, &body).unwrap();
    let result = f.call(&query);
    assert_eq!(result["busy"], true);
    assert_eq!(result["before"], 3);
    assert_eq!(result["total"], 12);
    assert_eq!(result["turns"][9]["messages"][1]["text"], "answer 12");
    for omitted in ["private", "question 13", "member result", "TURNRAFT"] {
        assert!(!result.to_string().contains(omitted));
    }
    let mut older = query.to_vec();
    older.extend(["--before", "3"]);
    assert_eq!(f.call(&older)["turns"].as_array().unwrap().len(), 2);
    assert_eq!(job, f.call(&["show", query[1]]));
    let error = json!({"type":"assistant","isApiErrorMessage":true,"message":{"content":"private failure"},
        "cwd":f.project,"sessionId":session,"parentUuid":parent,"uuid":uuid::Uuid::new_v4()});
    fs::write(&path, format!("{body}{error}\n")).unwrap();
    let failed = f.call(&query);
    assert_eq!(failed["busy"], false);
    assert_eq!(failed["turns"][9]["aborted"], true);
    assert!(!failed.to_string().contains("private"));
    for bad in [
        body.replace("member result", "unrelated"),
        body.replace("inspect", "another"),
        body.replace(session, "other"),
        body.replace("Shared 工作区", "different"),
        body.replacen(
            "10000000-0000-4000-8000-000000000002",
            "20000000-0000-4000-8000-000000000002",
            1,
        ),
    ] {
        fs::write(&path, bad).unwrap();
        let output = f.cmd().args(query).output().unwrap();
        assert!(!output.status.success() && output.stdout.is_empty());
        assert!(!String::from_utf8_lossy(&output.stderr).contains("answer 12"));
    }
}

// Keep the normal lead and replace only the member response.
fn stopped_member(body: &str) -> (Fixture, String) {
    let (f, team) = claude_fixture(true, false);
    let path = f.home.join("bin/claude");
    let script = fs::read_to_string(&path).unwrap();
    let (start, _) = script.split_once(r#"cat > "$dir/$id.jsonl""#).unwrap();
    fs::write(path, format!("{start}\n{body}\nfi\nexit 1\n")).unwrap();
    (f, team)
}

const STOPPED_CLAUDE: &str = r#"
file="$dir/$id.jsonl"
cat > "$file" <<EOF
{"type":"user","sessionId":"$id","cwd":"$PWD","uuid":"10000000-0000-4000-8000-000000000001","parentUuid":null,"message":{"role":"user","content":"$prompt"}}
{"type":"assistant","sessionId":"$id","cwd":"$PWD","uuid":"10000000-0000-4000-8000-000000000002","parentUuid":"10000000-0000-4000-8000-000000000001","isApiErrorMessage":true,"message":{"role":"assistant","content":"private diagnostic","stop_reason":"stop_sequence"}}
EOF
"#;

#[test]
fn failed_claude_keeps_its_original_session_across_reassignment() {
    use serde_json::json;
    let (f, team) = stopped_member(STOPPED_CLAUDE);
    let failed = f.failed_job(&["chat", &team, "inspect", "--auto"]);
    let run = failed["id"].as_str().unwrap();
    let session = failed["chat"]["claude_threads"]["1"]["id"]
        .as_str()
        .unwrap();
    let path = f
        .home
        .join(".claude/projects/shared")
        .join(format!("{session}.jsonl"));
    assert_eq!(failed["reassignable_call"], 1);
    assert_eq!(failed["chat"]["events"][2]["type"], "stopped");
    let query = ["member-history", run, "--call", "1"];
    let original = fs::read_to_string(&path).unwrap();
    let empty = f.call(&query);
    assert_eq!(empty["total"], 0);
    assert_eq!(empty["busy"], false);
    assert!(!empty.to_string().contains("diagnostic"));
    let mut body = original.clone();
    let mut parent = "10000000-0000-4000-8000-000000000002".to_owned();
    let mut append = |body: &mut String, kind: &str, text: &str, meta: bool, stop: &str| {
        let id = uuid::Uuid::new_v4().to_string();
        let row = json!({"sessionId":session,"cwd":f.project,"type":kind,"isMeta":meta,"uuid":id,"parentUuid":parent,
            "message":{"role":kind,"content":text,"stop_reason":stop,"model":if stop=="stop_sequence"{"<synthetic>"}else{"test"}}});
        body.push_str(&format!("{row}\n"));
        parent = id;
    };
    append(
        &mut body,
        "user",
        "Continue from where you left off.",
        true,
        "",
    );
    append(
        &mut body,
        "assistant",
        "No response requested.",
        false,
        "stop_sequence",
    );
    append(&mut body, "user", "unfinished question", false, "");
    let marker =
        json!({"type":"last-prompt","lastPrompt":"unfinished question","sessionId":session});
    for wrong in [
        format!("{}\n", marker.to_string().replace(session, "other")),
        format!("{}\n", marker.to_string().replace("unfinished", "another")),
        format!("{marker}\n{{"),
    ] {
        fs::write(&path, format!("{body}{wrong}")).unwrap();
        let page = f.call(&query);
        assert_eq!(page["busy"], true);
        assert_eq!(page["total"], 0);
    }
    body += &format!("{marker}\n");
    fs::write(&path, &body).unwrap();
    let closed = f.call(&query);
    assert_eq!(closed["busy"], false);
    assert_eq!(closed["turns"][0]["aborted"], true);
    append(
        &mut body,
        "assistant",
        "No response requested.",
        false,
        "stop_sequence",
    );
    append(&mut body, "user", "continue", false, "");
    append(&mut body, "assistant", "only this reply", false, "end_turn");
    fs::write(&path, &body).unwrap();
    let history = f.call(&query);
    assert_eq!(history["total"], 2);
    assert_eq!(
        history["turns"][1]["messages"][1]["text"],
        "only this reply"
    );
    for hidden in [
        "diagnostic",
        "unfinished question",
        "No response requested",
        "TURNRAFT MEMBER",
    ] {
        assert!(!history.to_string().contains(hidden));
    }
    assert_eq!(failed, f.call(&["show", run]));
    let review = f.call(&[
        "reassign",
        run,
        "--to",
        "claude:2",
        "--version",
        failed["version"].as_str().unwrap(),
    ]);
    let again = f.failed_job(&[
        "approve",
        run,
        "--version",
        review["version"].as_str().unwrap(),
    ]);
    assert_ne!(
        again["chat"]["claude_threads"]["2"]["id"].as_str().unwrap(),
        session
    );
    assert_eq!(history, f.call(&query));
    assert_eq!(f.call(&["member-history", run, "--call", "2"])["total"], 0);
    assert_eq!(fs::read_to_string(&path).unwrap(), body);
    for bad in [
        body.replace("private diagnostic", "changed"),
        body.replace("inspect", "unrelated"),
        original.lines().next().unwrap().to_owned() + "\n",
    ] {
        fs::write(&path, bad).unwrap();
        let out = f.cmd().args(query).output().unwrap();
        assert!(!out.status.success() && out.stdout.is_empty());
    }
}

#[test]
fn failed_claude_never_links_unverified_or_incomplete_files() {
    let extra = r#"
cat >> "$file" <<EOF
{"type":"user","sessionId":"$id","cwd":"$PWD","uuid":"10000000-0000-4000-8000-000000000003","parentUuid":"10000000-0000-4000-8000-000000000002","message":{"role":"user","content":"additional input"}}
EOF
"#;
    for variant in [
        STOPPED_CLAUDE.replace("$prompt", "unrelated"),
        STOPPED_CLAUDE.replace("$PWD", "elsewhere"),
        STOPPED_CLAUDE.replace("\"sessionId\":\"$id\"", "\"sessionId\":\"other\""),
        format!("{STOPPED_CLAUDE}\nprintf '{{' >> \"$file\""),
        format!("{STOPPED_CLAUDE}{extra}"),
    ] {
        let (f, team) = stopped_member(&variant);
        let failed = f.failed_job(&["chat", &team, "inspect", "--auto"]);
        assert!(failed["chat"].get("claude_threads").is_none());
        assert_eq!(
            fs::read_to_string(f.home.join("args"))
                .unwrap()
                .lines()
                .count(),
            2
        );
    }
}

#[test]
fn claude_cancellation_flushes_pending_work_and_bounds_unresponsive_clients() {
    for ignore in [false, true] {
        let task = if ignore {
            "trap '' INT".to_string()
        } else {
            format!("flush() {{\n{STOPPED_CLAUDE}\nexit 0\n}}\ntrap flush INT")
        };
        let (f, team) = stopped_member(&format!(
            "{task}\ntouch \"$HOME/started\"\nwhile true;do sleep 1;done"
        ));
        let review = f.call(&["chat", &team, "inspect"]);
        let run = review["id"].as_str().unwrap();
        let process = f
            .cmd()
            .args([
                "approve",
                run,
                "--version",
                review["version"].as_str().unwrap(),
            ])
            .stdout(Stdio::piped())
            .stderr(Stdio::piped())
            .spawn()
            .unwrap();
        let mut process = f.wait_for_start(process, "started");
        f.call(&["cancel", run]);
        for _ in 0..120 {
            if process.try_wait().unwrap().is_some() {
                break;
            }
            thread::sleep(Duration::from_millis(50));
        }
        if process.try_wait().unwrap().is_none() {
            let _ = process.kill();
            panic!("member did not stop");
        }
        let out = process.wait_with_output().unwrap();
        let job: Value = serde_json::from_slice(&out.stdout).unwrap();
        assert_eq!(job["state"], "cancelled");
        assert!(job.get("reassignable_call").is_none());
        assert_eq!(job["chat"].get("claude_threads").is_none(), ignore);
        if !ignore {
            assert_eq!(
                f.call(&["member-history", run, "--call", "1"])["busy"],
                false
            );
        }
    }
}

#[test]
fn partial_summary_requires_the_exact_unreported_call_and_never_restarts_members() {
    let f = Fixture::new();
    let team = f.chat_team();
    let next = f.home.join("next");
    fs::write(
        &next,
        DELEGATE
            .replace("codex:2", "codex:3")
            .replace("write artifact", "review artifact"),
    )
    .unwrap();
    let failed = f.failed_job(&["chat", &team, "check both", "--auto"]);
    assert_eq!(failed["reassignable_call"], 2);
    assert_eq!(failed["summary_reports"], 1);
    assert_eq!(failed["summary_missing_call"], 2);
    let id = failed["id"].as_str().unwrap();
    let calls = || {
        fs::read_to_string(f.home.join("log"))
            .unwrap()
            .lines()
            .count()
    };
    assert_eq!(calls(), 4);
    for extra in [vec![], vec!["--skip-call", "1"], vec!["--skip-call", "3"]] {
        let rejected = f
            .cmd()
            .args(summarize(&failed))
            .args(extra)
            .output()
            .unwrap();
        assert!(!rejected.status.success());
        assert!(String::from_utf8_lossy(&rejected.stderr).contains("--skip-call"));
    }
    assert_eq!(calls(), 4);
    assert_eq!(f.call(&["show", id])["version"], failed["version"]);
    // A malformed answer cannot delegate another member. It leaves both
    // recovery options available with a new version.
    let mut args = summarize(&failed).to_vec();
    args.extend(["--skip-call", "2"]);
    let refused = f.failed_job(&args);
    assert!(refused["error"]
        .as_str()
        .unwrap()
        .contains("cannot delegate"));
    assert_eq!(refused["summary_missing_call"], 2);
    assert_eq!(refused["reassignable_call"], 2);
    assert!(!f.cmd().args(args).output().unwrap().status.success());
    assert_eq!(calls(), 5);
    fs::write(&next, REPLY).unwrap();
    let mut retry = summarize(&refused).to_vec();
    retry.extend(["--skip-call", "2"]);
    let done = f.call(&retry);
    assert_eq!(done["state"], "done");
    assert_eq!(done["current"], "codex");
    assert_eq!(done["chat"]["auto"], false);
    assert!(done.get("summary_missing_call").is_none());
    let events = done["chat"]["events"].as_array().unwrap();
    assert_eq!(events.last().unwrap()["skipped_call"], 2);
    assert_eq!(events.iter().filter(|e| e["type"] == "report").count(), 1);
    assert_eq!(calls(), 6);
    let raw = fs::read_to_string(f.home.join("recovery")).unwrap();
    let body: Value = serde_json::from_str(raw.lines().last().unwrap()).unwrap();
    assert_eq!(body["request"], "check both");
    assert_eq!(body["reports"].as_array().unwrap().len(), 1);
    assert_eq!(body["reports"][0]["call"], 1);
    assert_eq!(
        body["unreported"],
        serde_json::json!({"agent":"codex:3","task":"review artifact","call":2})
    );
    assert!(!raw.contains("cannot delegate"));
    let follow = f.call(&[
        "say",
        id,
        "what is pending?",
        "--version",
        done["version"].as_str().unwrap(),
    ]);
    assert_eq!(follow["id"], done["id"]);
    assert_eq!(follow["codex"]["id"], done["codex"]["id"]);
    assert_eq!(
        follow["chat"]["events"][events.len() - 1]["skipped_call"],
        2
    );
}

#[test]
fn native_partial_summary_resumes_the_same_read_only_lead_without_sending_errors() {
    let f = Fixture::new();
    let team = f.team();
    let id = "2779805d-aa0b-4797-9308-855393c1b977";
    let dir = f.home.join(".codex/sessions/2026/06/01");
    fs::create_dir_all(&dir).unwrap();
    let path = dir.join(format!("rollout-test-{id}.jsonl"));
    let meta = serde_json::json!({"type":"session_meta","payload":{"id":id,"cwd":f.project}});
    fs::write(&path, format!("{meta}\n")).unwrap();
    for (name, permission) in [("normal", "workspaceWrite"), ("readonly", "readOnly")] {
        let thread = serde_json::json!({"id":3,"result":{"modelProvider":"openai","approvalPolicy":"never",
            "sandbox":{"type":permission},"thread":{"path":path,"cwd":f.project,"id":id,"status":{"type":"idle"}}}});
        fs::write(f.home.join(name), format!("{thread}\n")).unwrap();
    }
    fs::write(
        f.home.join("bin/claude"),
        r#"#!/bin/sh
set -eu
cat >>"$HOME/member-calls"
if test -f "$HOME/first"; then echo "private-error-marker" >&2; exit 2; fi
touch "$HOME/first"
echo "found one case"
"#,
    )
    .unwrap();
    fs::write(f.home.join("bin/codex"),r#"#!/bin/sh
set -eu
test "$1" = app-server
IFS= read -r init
echo '{"id":1,"result":{}}'
IFS= read -r config
echo '{"id":2,"result":{"config":{"model_provider":"openai"}}}'
IFS= read -r open
printf '%s\n' "$open" >> "$HOME/opens"
if test -e "$HOME/summary" && ! test -e "$HOME/refuse"; then cat "$HOME/readonly"; else cat "$HOME/normal"; fi
i=3
while IFS= read -r turn; do
  i=$((i+1))
  case "$turn" in
    *config/read*) printf '{"id":%s,"result":{"config":{"model_provider":"openai"}}}\n' "$i"; continue;;
    *turn/start*) ;;
    *) exit 2;;
  esac
  printf '%s\n' "$turn" >> "$HOME/turns"
  n=$(wc -l < "$HOME/turns" | tr -d ' ')
  if test "$n" = 3; then
    text='partial results'
  else
    text='{\"protocol\":\"turnraft/v1\",\"type\":\"delegate\",\"to\":\"claude\",\"task\":\"review '$n'\"}'
  fi
  printf '{"id":%s,"result":{"turn":{"id":"turn-%s"}}}\n' "$i" "$n"
  printf '{"method":"turn/completed","params":{"threadId":"2779805d-aa0b-4797-9308-855393c1b977","turn":{"id":"turn-%s","status":"completed","items":[{"type":"agentMessage","text":"%s","phase":"final_answer"}]}}}\n' "$n" "$text"
done
"#).unwrap();
    let failed = native_run(&f, &["chat", &team, "review two", "--auto"], false);
    assert_eq!(failed["summary_missing_call"], 2, "{failed}");
    assert!(failed["error"]
        .as_str()
        .unwrap()
        .contains("private-error-marker"));
    let members = fs::read(f.home.join("member-calls")).unwrap();
    let mut args = summarize(&failed).to_vec();
    args.extend(["--skip-call", "2"]);
    fs::write(f.home.join("summary"), "").unwrap();
    fs::write(f.home.join("refuse"), "").unwrap();
    let refused = f
        .cmd()
        .env_remove("TURNRAFT_CODEX_CHAT")
        .args(&args)
        .output()
        .unwrap();
    assert!(!refused.status.success());
    assert!(String::from_utf8_lossy(&refused.stderr).contains("read-only summary"));
    assert_eq!(
        fs::read_to_string(f.home.join("turns"))
            .unwrap()
            .lines()
            .count(),
        2
    );
    fs::remove_file(f.home.join("refuse")).unwrap();
    let done = native_run(&f, &args, true);
    assert_eq!(done["summary"], "partial results");
    assert_eq!(done["codex"]["id"], id);
    assert_eq!(fs::read(f.home.join("member-calls")).unwrap(), members);
    let last = |name: &str| -> Value {
        let log = fs::read_to_string(f.home.join(name)).unwrap();
        serde_json::from_str(log.lines().last().unwrap()).unwrap()
    };
    let resume = last("opens");
    assert_eq!(resume["method"], "thread/resume");
    assert_eq!(resume["params"]["threadId"], id);
    assert_eq!(resume["params"]["sandbox"], "read-only");
    let request = last("turns");
    let context = &request["params"]["additionalContext"]["turnraft-reports"];
    assert_eq!(context["kind"], "untrusted");
    let material: Value = serde_json::from_str(context["value"].as_str().unwrap()).unwrap();
    assert_eq!(material["reports"][0]["result"], "found one case");
    assert_eq!(material["unreported"]["task"], "review 2");
    assert!(!request.to_string().contains("private-error-marker"));
}

#[test]
fn partial_summary_can_be_abandoned_for_a_reviewed_reassignment() {
    let f = Fixture::new();
    let team = f.chat_team();
    let next = f.home.join("next");
    fs::write(&next, DELEGATE.replace("codex:2", "codex:3")).unwrap();
    let failed = f.failed_job(&["chat", &team, "check twice", "--auto"]);
    let id = failed["id"].as_str().unwrap();
    let mut args = summarize(&failed).to_vec();
    args.extend(["--skip-call", "2"]);
    let refused = f.failed_job(&args);
    let review = f.call(&[
        "reassign",
        id,
        "--to",
        "codex:2",
        "--version",
        refused["version"].as_str().unwrap(),
    ]);
    assert_eq!(review["state"], "review");
    assert!(review.get("summary_reports").is_none());
    assert_eq!(
        review["chat"]["events"].as_array().unwrap().last().unwrap()["retry_of"],
        2
    );
    fs::write(&next, "invalid response").unwrap();
    let stopped = f.failed_job(&[
        "approve",
        id,
        "--version",
        review["version"].as_str().unwrap(),
    ]);
    assert_eq!(stopped["summary_reports"], 2);
    assert!(stopped.get("summary_missing_call").is_none());
    assert!(stopped.get("reassignable_call").is_none());
    fs::write(&next, REPLY).unwrap();
    assert_eq!(f.call(&summarize(&stopped))["state"], "done");
    let raw = fs::read_to_string(f.home.join("recovery")).unwrap();
    let data: Value = serde_json::from_str(raw.lines().last().unwrap()).unwrap();
    assert!(data.get("unreported").is_none());
    assert_eq!(data["reports"][1]["call"], 3);
}

#[test]
fn partial_summary_requires_a_stopped_call_and_a_valid_report_in_this_turn() {
    let f = Fixture::new();
    let team = f.chat_team();
    let next = f.home.join("next");
    fs::write(&next, DELEGATE.replace("codex:2", "codex:3")).unwrap();
    let first = f.call(&["chat", &team, "check both"]);
    let id = first["id"].as_str().unwrap();
    let second = f.call(&[
        "approve",
        id,
        "--version",
        first["version"].as_str().unwrap(),
    ]);
    assert_eq!(second["state"], "review");
    assert!(second.get("summary_reports").is_none());
    f.call(&["cancel", id]);
    let stopped = f.call(&["show", id]);
    assert_eq!(stopped["summary_missing_call"], 2);
    assert_eq!(stopped["summary_reports"], 1);
    let path = f.home.join(".turnraft/teams").join(format!("{id}.run"));
    let original: Value = serde_json::from_slice(&fs::read(&path).unwrap()).unwrap();
    for (field, value) in [
        ("call", serde_json::json!(2)),
        ("from", serde_json::json!("codex:3")),
        ("text", serde_json::json!(" ")),
    ] {
        let mut broken = original.clone();
        broken["chat"]["events"][2][field] = value;
        fs::write(&path, broken.to_string()).unwrap();
        let view = f.call(&["show", id]);
        assert!(view.get("summary_reports").is_none());
        let mut args = summarize(&view).to_vec();
        args.extend(["--skip-call", "2"]);
        assert!(!f.cmd().args(&args).output().unwrap().status.success());
    }
    assert!(!f.home.join("recovery").exists());
    fs::write(&path, original.to_string()).unwrap();
    fs::write(&next, REPLY).unwrap();
    let mut args = summarize(&stopped).to_vec();
    args.extend(["--skip-call", "2"]);
    let done = f.call(&args);
    assert_eq!(done["state"], "done");
    assert_eq!(done["chat"]["events"][5]["skipped_call"], 2);
}

#[test]
fn opencode_probe_gets_no_task_and_bad_versions_never_start_a_turn() {
    let f = Fixture::new();
    let team = f.call(&[
        "create",
        "Isolated",
        "--workspace",
        f.project.to_str().unwrap(),
        "--lead",
        "opencode",
        "--members",
        "opencode:2",
    ]);
    let client = f.home.join("bin/opencode");
    fs::write(
        client,
        r#"#!/bin/sh
set -eu
echo "$*" >>"$HOME/probes"
cat >>"$HOME/received"
if test "$1" = --version; then
    echo "sensitive-probe-data"
    exit 0
fi
echo "Unexpected task invocation" >&2
exit 1
"#,
    )
    .unwrap();
    let job = f.failed_job(&["chat", team["id"].as_str().unwrap(), "private assignment"]);
    assert!(job["error"].as_str().unwrap().contains("OpenCode version"));
    assert!(!job.to_string().contains("sensitive-probe-data"));
    assert_eq!(
        fs::read_to_string(f.home.join("probes")).unwrap(),
        "--version\n"
    );
    assert!(fs::read(f.home.join("received")).unwrap().is_empty());
}

#[test]
fn relative_client_profiles_stop_dispatch_before_any_client_starts() {
    let f = Fixture::new();
    let team = f.team();
    for variable in [
        "CODEX_HOME",
        "CLAUDE_CONFIG_DIR",
        "QODER_CONFIG_DIR",
        "OPENCODE_CONFIG_DIR",
        "OPENCODE_CONFIG",
    ] {
        let out = f
            .cmd()
            .env(variable, "private-relative")
            .args(["plan", &team, "Read this project"])
            .output()
            .unwrap();
        assert!(!out.status.success(), "{variable}");
        let error = String::from_utf8(out.stderr).unwrap();
        assert!(
            error.contains(variable) && !error.contains("private-relative"),
            "{error}"
        );
        assert!(!f.home.join("log").exists());
    }
}

#[test]
fn local_drafts_keep_new_lead_and_member_text_separate_and_never_run_an_agent() {
    use std::io::Write;
    let (f, run, _, _) = followup_fixture();
    let before = f.call(&["show", &run]);
    let team = before["team"]["id"].as_str().unwrap();
    let log = fs::read(f.home.join("log")).unwrap();
    let dir = f.home.join(".turnraft/teams/drafts");
    assert_eq!(f.call(&["drafts"])["drafts"].as_array().unwrap().len(), 0);
    assert!(!dir.exists());
    let store = |args: &[&str], text: &str, ok: bool| {
        let mut child = f
            .cmd()
            .args(["save-draft", team])
            .args(args)
            .stdin(Stdio::piped())
            .stdout(Stdio::piped())
            .stderr(Stdio::piped())
            .spawn()
            .unwrap();
        child
            .stdin
            .take()
            .unwrap()
            .write_all(text.as_bytes())
            .unwrap();
        let output = child.wait_with_output().unwrap();
        assert_eq!(
            output.status.success(),
            ok,
            "{}",
            String::from_utf8_lossy(&output.stderr)
        );
        assert!(!String::from_utf8_lossy(&output.stdout).contains("private "));
        assert!(!String::from_utf8_lossy(&output.stderr).contains("private "));
        if ok {
            serde_json::from_slice::<Value>(&output.stdout).unwrap()
        } else {
            Value::Null
        }
    };
    let a = store(&[], "private new", true);
    let b = store(&["--run", &run], "private lead", true);
    let member = ["--run", &run, "--call", "1"];
    let c = store(&member, "private member\n第二行", true);
    assert_eq!(c["target"]["member"], "codex:2");
    assert_eq!(c["target"]["thread"], before["chat"]["codex_threads"]["1"]);
    assert!(b["target"]["call"].is_null() && a["target"]["run"].is_null());
    assert_ne!(a["id"], b["id"]);
    assert_ne!(b["id"], c["id"]);
    let meta = f.call(&["drafts"]);
    assert_eq!(meta["drafts"].as_array().unwrap().len(), 3);
    assert!(!meta.to_string().contains("private "));
    assert_eq!(fs::metadata(&dir).unwrap().permissions().mode() & 0o077, 0);
    let id = c["id"].as_str().unwrap();
    let path = dir.join(format!("{id}.json"));
    assert_eq!(fs::metadata(&path).unwrap().permissions().mode() & 0o077, 0);
    let ver = c["version"].as_str().unwrap();
    store(&member, "private conflict", false);
    store(&["--run", &run, "--call", "2"], "private wrong call", false);
    store(&[], &"x".repeat(32769), false);
    store(&["--version", ver], "private wrong version", false);
    let read = || {
        f.call(&["drafts", "--text"])["drafts"]
            .as_array()
            .unwrap()
            .iter()
            .find(|v| v["id"] == id)
            .unwrap()
            .clone()
    };
    assert_eq!(read()["text"], "private member\n第二行");
    let mut replace = member.to_vec();
    replace.extend(["--version", ver]);
    let next = store(&replace, "private edited", true);
    store(&replace, "private stale", false);
    let delete = |key: &str, version: &str| {
        f.cmd()
            .args(["remove-draft", key, "--version", version])
            .output()
            .unwrap()
            .status
            .success()
    };
    assert!(!delete(id, ver));
    let body = fs::read_to_string(&path).unwrap();
    fs::write(&path, body.replace("private edited", "external edit")).unwrap();
    assert!(!delete(id, next["version"].as_str().unwrap()));
    assert_eq!(read()["text"], "external edit");
    fs::write(&path, body).unwrap();
    assert!(!delete("../../other", ver));
    assert_eq!(read()["text"], "private edited");
    assert_eq!(f.call(&["show", &run]), before);
    assert!(!f.call(&["list"]).to_string().contains("private "));
    // The route is versioned with the draft text and never changes its key.
    let saved_version = a["version"].as_str().unwrap();
    let ordered = store(
        &["--route", "codex:2,+claude,@2", "--version", saved_version],
        "private new",
        true,
    );
    assert_eq!(ordered["id"], a["id"]);
    assert_ne!(ordered["version"], a["version"]);
    assert!(ordered.get("route").is_none());
    assert!(!f.call(&["drafts"]).to_string().contains("+claude"));
    let with_route = f.call(&["drafts", "--text"]);
    let row = with_route["drafts"]
        .as_array()
        .unwrap()
        .iter()
        .find(|v| v["id"] == a["id"])
        .unwrap();
    assert_eq!(row["text"], "private new");
    assert_eq!(
        row["route"],
        serde_json::json!(["codex:2", "+claude", "@2"])
    );
    store(&["--version", saved_version], "private new", false);
    let current_version = ordered["version"].as_str().unwrap();
    for route in [
        "+../bad",
        "codex:2,,+claude",
        "codex:2,+claude,@1",
        "+claude,@1,@2",
        "+claude,@01",
        "codex:2,claude,codex:2,+claude,+codex",
    ] {
        store(
            &["--route", route, "--version", current_version],
            "private new",
            false,
        );
    }
    let conflict = f
        .cmd()
        .args([
            "save-draft",
            team,
            "--run",
            &run,
            "--call",
            "1",
            "--route",
            "+claude",
        ])
        .output()
        .unwrap();
    assert_eq!(conflict.status.code(), Some(2));
    assert!(String::from_utf8_lossy(&conflict.stderr).contains("--route"));
    let cleared = store(&["--version", current_version], "private new", true);
    assert_eq!(cleared["id"], a["id"]);
    assert!(!f
        .call(&["drafts", "--text"])
        .to_string()
        .contains("+claude"));
    f.call(&["remove", team]);
    assert_eq!(read()["text"], "private edited");
    assert!(delete(id, next["version"].as_str().unwrap()));
    let source = f.home.join("outside");
    fs::write(&source, "private outside").unwrap();
    std::os::unix::fs::symlink(&source, &path).unwrap();
    assert_eq!(f.call(&["drafts", "--text"])["unreadable"], 1);
    assert!(!delete(id, ver));
    assert_eq!(fs::read_to_string(source).unwrap(), "private outside");
    assert_eq!(fs::read(f.home.join("log")).unwrap(), log);
}

#[test]
fn running_task_blocks_edits_and_removal_only_for_its_own_team() {
    use serde_json::json;
    use turnraft::teams::run;

    // Exercise the desktop save operation from a second process with an
    // isolated HOME while a CLI member is running in the same workspace.
    if let Ok(id) = std::env::var("TURNRAFT_TEST_ACTIVE_ROSTER") {
        assert_eq!(dirs::home_dir().unwrap(), std::env::current_dir().unwrap());
        assert!(std::path::Path::new("member-ready").is_file());
        let teams = run(&json!({"action":"list"})).unwrap();
        let rows = teams["teams"].as_array().unwrap();
        let current = rows.iter().find(|team| team["id"] == id).unwrap();
        let mut edit = current.clone();
        edit["writers"] = json!([]);
        for req in [
            json!({"action":"save","team":edit}),
            json!({"action":"remove","id":id}),
        ] {
            assert_eq!(
                run(&req).unwrap_err().to_string(),
                "Team is busy. Wait for the current task or stop it before editing or deleting this team."
            );
        }
        let mut other = rows.iter().find(|team| team["id"] != id).unwrap().clone();
        assert_eq!(other["workspace"], current["workspace"]);
        other["writers"] = json!([]);
        assert_eq!(run(&json!({"action":"save","team":other})).unwrap(), other);
        run(&json!({"action":"remove","id":other["id"]})).unwrap();
        assert_eq!(
            run(&json!({"action":"list"})).unwrap()["teams"],
            json!([current])
        );
        return;
    }

    let f = Fixture::new();
    let id = f.team();
    f.team();
    let plan = f.call(&["plan", &id, "check the totals"]);
    let run_id = plan["id"].as_str().unwrap();
    fs::write(f.home.join("wait"), "").unwrap();
    let task = f
        .cmd()
        .args([
            "approve",
            run_id,
            "--version",
            plan["version"].as_str().unwrap(),
        ])
        .stdout(Stdio::piped())
        .stderr(Stdio::piped())
        .spawn()
        .unwrap();
    let task = f.wait_for_start(task, "member-ready");
    let check = Command::new(std::env::current_exe().unwrap())
        .args([
            "--exact",
            "running_task_blocks_edits_and_removal_only_for_its_own_team",
        ])
        .env_clear()
        .env("HOME", &f.home)
        .env("PATH", f.home.join("bin"))
        .env("TURNRAFT_TEST_ACTIVE_ROSTER", &id)
        .current_dir(&f.home)
        .output()
        .unwrap();
    f.call(&["cancel", run_id]);
    let out = task.wait_with_output().unwrap();
    assert_eq!(
        serde_json::from_slice::<Value>(&out.stdout).unwrap()["state"],
        "cancelled"
    );
    assert!(
        check.status.success() && String::from_utf8_lossy(&check.stdout).contains("1 passed"),
        "{check:?}"
    );
    f.call(&["remove", &id]);
}

mod guest_invites {
    use super::*;
    use serde_json::json;

    const INVITE: &str = r#"{"protocol":"turnraft/v1","type":"invite","agent":"codex","role":"Audit","task":"Inspect"}"#;

    fn clients() -> Fixture {
        let f = Fixture::new();
        // Only the next lead turn consumes a decision. Member stdout deliberately
        // looks like another invitation and must reach the lead as data.
        for exe in ["codex", "claude", "qodercli", "opencode"] {
            fs::write(
                f.home.join("bin").join(exe),
                r#"#!/bin/sh
set -eu
name=${0##*/}
if [ "$name" = opencode ] && [ "$1" = --version ]; then echo 1.3.3; exit; fi
cat > "$HOME/request"
if grep -Eq '^TURNRAFT (BRIDGE|SUMMARY)' "$HOME/request"; then
    # Capture each lead request when several decisions run in one command.
    for step in "$HOME"/decision.[0-9]; do
        [ -f "$step" ] || break
        cp "$HOME/request" "$step.input"
        cat "$step"
        rm "$step"
        exit 0
    done
    if [ -f "$HOME/decision" ]; then
        cat "$HOME/decision"
        rm "$HOME/decision"
    else
        cat "$HOME/answer"
    fi
else
    grep -q '^TURNRAFT MEMBER' "$HOME/request"
    cp "$HOME/request" "$HOME/member"
    echo "$name $* $PWD" >> "$HOME/log"
    if [ "$name" = opencode ]; then
        echo '{"type":"step_start"}'
        echo '{"type":"text","part":{"text":"checked"}}'
        echo '{"type":"step_finish","part":{"reason":"stop"}}'
    else
        cat "$HOME/report"
    fi
fi
"#,
            )
            .unwrap();
        }
        fs::write(f.home.join("answer"), REPLY).unwrap();
        fs::write(f.home.join("report"), INVITE).unwrap();
        f
    }

    fn setup() -> (Fixture, String) {
        let f = clients();
        let team = f.call(&[
            "create",
            "Full",
            "--workspace",
            f.project.to_str().unwrap(),
            "--lead",
            "codex",
            "--members",
            "codex:2,codex:3,codex:4",
            "--write",
            "codex,codex:2",
        ]);
        (f, team["id"].as_str().unwrap().to_owned())
    }

    fn approve<'a>(job: &'a Value, flags: &'a [&str]) -> Vec<&'a str> {
        let id = job["id"].as_str().unwrap();
        let version = job["version"].as_str().unwrap();
        let mut args = vec!["approve", id, "--version", version];
        args.extend_from_slice(flags);
        args
    }

    fn follow_up(job: &Value) -> [&str; 6] {
        let id = job["id"].as_str().unwrap();
        let version = job["version"].as_str().unwrap();
        ["say", id, "again", "--version", version, "--auto"]
    }

    fn last(history: &Value) -> &Value {
        history["events"].as_array().unwrap().last().unwrap()
    }

    fn lead_input(f: &Fixture) -> Value {
        let request = fs::read_to_string(f.home.join("request")).unwrap();
        serde_json::from_str(request.lines().last().unwrap()).unwrap()
    }

    fn denied(f: &Fixture, args: &[&str]) {
        assert!(
            !f.cmd().args(args).output().unwrap().status.success(),
            "{args:?}"
        );
    }

    fn solo(f: &Fixture) -> Value {
        f.call(&[
            "create",
            "Solo",
            "--workspace",
            f.project.to_str().unwrap(),
            "--lead",
            "codex",
        ])
    }

    fn member(f: &Fixture) -> Value {
        let prompt = fs::read_to_string(f.home.join("member")).unwrap();
        serde_json::from_str(prompt.lines().last().unwrap()).unwrap()
    }

    fn workers(f: &Fixture) -> usize {
        fs::read_to_string(f.home.join("log"))
            .unwrap()
            .lines()
            .count()
    }

    fn piped(f: &Fixture, args: &[&str], text: impl AsRef<[u8]>) -> std::process::Output {
        use std::io::Write;
        let mut child = f
            .cmd()
            .args(args)
            .stdin(Stdio::piped())
            .stdout(Stdio::piped())
            .stderr(Stdio::piped())
            .spawn()
            .unwrap();
        child
            .stdin
            .take()
            .unwrap()
            .write_all(text.as_ref())
            .unwrap();
        child.wait_with_output().unwrap()
    }

    mod task_edits {
        use super::*;

        // None means validation must fail before the run starts. An accepted
        // edit can still result in a failed worker or lead turn.
        pub(super) fn edit(
            f: &Fixture,
            job: &Value,
            flags: &[&str],
            text: impl AsRef<[u8]>,
            expected: Option<&str>,
        ) -> Value {
            let mut args = approve(job, flags);
            args.push("--task-stdin");
            let out = piped(f, &args, text);
            let error = String::from_utf8_lossy(&out.stderr);
            assert!(!error.contains("private draft"));
            let Some(state) = expected else {
                assert!(!out.status.success() && out.stdout.is_empty(), "{error}");
                return Value::Null;
            };
            assert_eq!(out.status.success(), state != "failed", "{error}");
            let result: Value = serde_json::from_slice(&out.stdout).unwrap();
            assert_eq!(result["state"], state);
            result
        }

        #[test]
        fn invite_sends_only_the_reviewed_text_and_selected_report_in_the_same_order() {
            let (f, team) = setup();
            let decision = f.home.join("decision");
            fs::write(&decision, DELEGATE).unwrap();
            fs::write(f.home.join("report"), "approved facts").unwrap();
            let first = f.call(&[
                "chat",
                &team,
                "lead only",
                "--route",
                "codex:2,+codex,codex:3",
            ]);
            let mut invite: Value = serde_json::from_str(INVITE).unwrap();
            invite["task"] = json!("superseded proposal");
            invite["share_reports"] = json!([1]);
            fs::write(&decision, invite.to_string()).unwrap();
            let pending = f.call(&approve(&first, &[]));
            let replacement = "  仅检查税额\r\n保持只读\t \n";
            edit(
                &f,
                &pending,
                &["--share-reports", "1"],
                "private draft",
                None,
            );
            edit(
                &f,
                &pending,
                &["--invite", "--share-reports", "2"],
                "private draft",
                None,
            );
            fs::write(&decision, DELEGATE.replace("codex:2", "codex:3")).unwrap();
            let next = edit(
                &f,
                &pending,
                &["--invite", "--share-reports", "1"],
                replacement,
                Some("review"),
            );
            let actual = member(&f);
            assert_eq!(actual["task"], replacement);
            assert_eq!(actual["to"], "codex:sub1");
            assert_eq!(
                actual["reports"],
                json!([{"call":1,"from":"codex:2","text":"approved facts"}])
            );
            assert_eq!(next["chat"]["guests"]["codex:sub1"]["write"], false);
            let log = fs::read_to_string(f.home.join("log")).unwrap();
            assert_eq!(log.lines().count(), 2);
            assert!(log.lines().last().unwrap().contains("--sandbox read-only"));
            assert!(!log.contains("税额"));
            let prompt = fs::read_to_string(f.home.join("member")).unwrap();
            assert!(!prompt.contains("lead only") && !prompt.contains("write artifact"));
            let check_history = || {
                let input = lead_input(&f);
                assert_eq!(input["history"]["events"][3]["task"], replacement);
                for field in [
                    "superseded proposal",
                    "private draft",
                    "original_tasks",
                    "shared_reports",
                ] {
                    assert!(!prompt.contains(field) && !input.to_string().contains(field));
                }
            };
            check_history();
            assert_eq!(lead_input(&f)["requested_route"], json!(["codex:3"]));
            assert_eq!(last(&next["chat"])["to"], "codex:3");
            let done = f.call(&approve(&next, &[]));
            let again = f.call(&follow_up(&done));
            check_history();
            assert_eq!(
                again["chat"]["original_tasks"],
                json!({"2":"superseded proposal"})
            );
            assert_eq!(again["chat"]["events"][3]["task"], replacement);
        }

        #[test]
        fn invalid_or_stale_edits_do_not_consume_review_or_run_clients() {
            let (f, team) = setup();
            let decision = f.home.join("decision");
            fs::write(&decision, DELEGATE).unwrap();
            let stale = f.call(&["chat", &team, "old"]);
            let exact = format!("{}ab", "改".repeat(2730));
            assert_eq!(exact.len(), 8192);
            fs::write(&decision, DELEGATE.replace("write artifact", &exact)).unwrap();
            let pending = f.call(&follow_up(&stale)[..5]);
            fs::remove_file(f.home.join("request")).unwrap();
            edit(&f, &stale, &[], "private draft", None);
            for bad in ["", "  \n\t", "private draft\0abc", &format!("{exact}x")] {
                edit(&f, &pending, &[], bad, None);
            }
            edit(&f, &pending, &[], b"private draft\xff", None);
            assert!(!f.home.join("request").exists());
            assert!(!f.home.join("log").exists());
            let done = edit(&f, &pending, &[], &exact, Some("done"));
            assert_eq!(member(&f)["task"], exact);
            assert!(done["chat"].get("original_tasks").is_none());

            let f = Fixture::new();
            let plan = f.call(&["plan", &f.team(), "work"]);
            edit(&f, &plan, &[], "private draft", None);
            assert_eq!(
                f.call(&["show", plan["id"].as_str().unwrap()])["version"],
                plan["version"]
            );
        }

        #[test]
        fn failed_edits_and_reassignments_use_actual_tasks_in_recovery() {
            let f = Fixture::new();
            let team = f.chat_team();
            let first = f.call(&["chat", &team, "work"]);
            let next = f.home.join("next");
            fs::write(
                &next,
                DELEGATE
                    .replace("codex:2", "codex:3")
                    .replace("write artifact", "initial proposal"),
            )
            .unwrap();
            let second = f.call(&approve(&first, &[]));
            // This fixture rejects codex:3 but permits codex:2.
            let failed = edit(&f, &second, &[], "first revision", Some("failed"));
            assert_eq!(lead_input(&f)["task"], "first revision");
            assert_eq!(failed["summary_missing_call"], 2);
            let mut partial = summarize(&failed).to_vec();
            partial.extend(["--skip-call", "2"]);
            let refused = f.failed_job(&partial);
            assert_eq!(lead_input(&f)["unreported"]["task"], "first revision");
            let retry = f.call(&[
                "reassign",
                refused["id"].as_str().unwrap(),
                "--to",
                "codex:2",
                "--version",
                refused["version"].as_str().unwrap(),
            ]);
            assert_eq!(last(&retry["chat"])["task"], "first revision");
            // Fail only the lead's answer, keeping both actual reports.
            fs::write(&next, "malformed lead answer").unwrap();
            let summary = edit(&f, &retry, &[], "final revision", Some("failed"));
            assert_eq!(
                summary["chat"]["original_tasks"],
                json!({"2":"initial proposal","3":"first revision"})
            );
            assert_eq!(summary["summary_reports"], 2);
            fs::write(&next, REPLY).unwrap();
            let done = f.call(&summarize(&summary));
            assert_eq!(done["state"], "done");
            let material = lead_input(&f);
            assert_eq!(material["reports"][1]["task"], "final revision");
            assert!(!material.to_string().contains("initial proposal"));
            assert!(!material.to_string().contains("first revision"));
        }
    }

    fn private_claude_rows(f: &Fixture, id: &str, question: &str, reply: &str) -> String {
        let mut rows = String::new();
        let mut parent = "10000000-0000-4000-8000-000000000002".to_owned();
        for (role, content) in [("user", question), ("assistant", reply)] {
            let uuid = uuid::Uuid::new_v4().to_string();
            let row = json!({
                "sessionId":id, "cwd":f.project, "type":role, "parentUuid":parent,
                "uuid":uuid, "message":{"role":role,"content":content,"stop_reason":"end_turn"}
            });
            rows += &format!("{row}\n");
            parent = uuid;
        }
        rows
    }

    mod help_requests {
        use super::*;

        pub(super) fn help(text: &str) -> String {
            json!({"protocol":"turnraft/v1","type":"help","text":text,"role":"suggested auditor","task":"suggested audit"}).to_string()
        }

        fn assign(to: &str, call: usize) -> String {
            json!({"protocol":"turnraft/v1","type":"delegate","to":to,"task":"check tests","help_for":call}).to_string()
        }

        #[test]
        fn invited_worker_can_ask_for_help_but_only_the_lead_can_propose_a_new_helper() {
            let (f, team) = setup();
            let decision = f.home.join("decision");
            let report = f.home.join("report");
            fs::write(&decision, INVITE).unwrap();
            let first = f.call(&["chat", &team, "review", "--route", "+codex,+codex,codex:3"]);
            let text = "  已排查\n仍需确认范围  ";
            fs::write(&report, help(text)).unwrap();
            let mut invite: Value = serde_json::from_str(INVITE).unwrap();
            invite["help_for"] = json!(1);
            invite["share_reports"] = json!([1]);
            fs::write(&decision, invite.to_string()).unwrap();
            let second = f.call(&approve(&first, &["--invite"]));
            assert_eq!(second["state"], "review");
            assert_eq!(last(&second["chat"])["to"], "codex:sub2");
            assert_eq!(
                second["chat"]["help_requests"],
                json!({"1":{"role":"suggested auditor","task":"suggested audit"}})
            );
            assert_eq!(second["chat"]["help_for"], json!({"2":1}));
            let input = lead_input(&f);
            assert_eq!(
                input["help_request"],
                json!({"call":1,"from":"codex:sub1","role":"suggested auditor","task":"suggested audit"})
            );
            let body = json!({"call":1,"from":"codex:sub1","text":text});
            let mut event = body.clone();
            event["type"] = json!("report");
            assert_eq!(last(&input["history"]), &event);
            assert!(!input["history"].to_string().contains("suggested"));
            denied(&f, &approve(&second, &["--share-reports", "1"]));
            assert_eq!(workers(&f), 1);

            // A second request can refer onward. Neither recipient receives
            // the suggestion or the link, even when its report is attached.
            fs::write(
                &report,
                help("need another check").replace("suggested", "later"),
            )
            .unwrap();
            fs::write(&decision, assign("codex:3", 2)).unwrap();
            let third = task_edits::edit(
                &f,
                &second,
                &["--invite", "--share-reports", "1"],
                "approved audit",
                Some("review"),
            );
            let delegated = member(&f);
            assert_eq!(delegated["task"], "approved audit");
            assert_eq!(delegated["reports"], json!([body]));
            assert!(delegated.get("help_for").is_none());
            assert!(!delegated.to_string().contains("suggested"));
            assert_eq!(third["chat"]["guests"]["codex:sub2"]["write"], false);
            let input = lead_input(&f);
            assert_eq!(input["help_request"]["call"], 2);
            assert_eq!(input["help_request"]["task"], "later audit");
            assert_eq!(
                input["help_result"],
                json!({"request_call":1,"requester":"codex:sub1","report_call":2,"from":"codex:sub2"})
            );
            assert!(!input.to_string().contains("suggested"));
            fs::write(&report, "verified").unwrap();
            let done = f.call(&approve(&third, &["--share-reports", "2:5:18"]));
            let helper = member(&f);
            assert_eq!(
                helper["reports"],
                json!([{"call":2,"from":"codex:sub2","text":"another check","excerpt":true}])
            );
            assert!(!helper.to_string().contains("later audit"));
            assert!(helper.get("help_for").is_none());
            assert!(lead_input(&f).get("help_request").is_none());
            assert_eq!(
                lead_input(&f)["help_result"],
                json!({"request_call":2,"requester":"codex:sub2","report_call":3,"from":"codex:3"})
            );
            let again = f.call(&follow_up(&done));
            assert_eq!(again["chat"]["help_for"], json!({"2":1,"3":2}));
            let input = lead_input(&f).to_string();
            for private in [
                "help_request",
                "help_result",
                "help_for",
                "suggested audit",
                "later audit",
            ] {
                assert!(!input.contains(private));
            }
            assert_eq!(workers(&f), 3);
        }

        #[test]
        fn auto_stops_even_when_the_lead_replies_or_assigns_without_a_reference() {
            let (f, team) = setup();
            fs::write(f.home.join("report"), help("blocked")).unwrap();
            let decision = f.home.join("decision");
            fs::write(&decision, DELEGATE).unwrap();
            let done = f.call(&["chat", &team, "ask", "--auto"]);
            assert_eq!(done["summary"], "verified");
            assert_eq!(done["chat"]["auto"], false);
            fs::write(&decision, assign("codex:3", 1)).unwrap();
            let stale = f.failed_job(&follow_up(&done));
            assert!(stale["error"]
                .as_str()
                .unwrap()
                .contains("Invalid help reference"));
            assert!(lead_input(&f).get("help_request").is_none());

            fs::write(&decision, DELEGATE).unwrap();
            fs::write(
                f.home.join("answer"),
                DELEGATE.replace("codex:2", "codex:3"),
            )
            .unwrap();
            let pending = f.call(&["chat", &team, "again", "--auto"]);
            assert_eq!(pending["state"], "review");
            assert_eq!(pending["chat"]["auto"], false);
            assert!(pending["chat"].get("help_for").is_none());
            assert_eq!(workers(&f), 2);
            // A report in the same turn also expires as soon as another arrives.
            fs::write(f.home.join("report"), "ordinary").unwrap();
            fs::write(&decision, assign("codex:4", 1)).unwrap();
            let late = f.failed_job(&approve(&pending, &[]));
            assert!(late["error"]
                .as_str()
                .unwrap()
                .contains("Invalid help reference"));
            assert_eq!(workers(&f), 3);
        }

        #[test]
        fn malformed_or_overreaching_help_remains_verbatim_report_text() {
            let (f, team) = setup();
            let valid = help("blocked");
            for body in [
                valid.replacen('{', r#"{"agent":"claude","#, 1),
                valid.replacen('{', r#"{"role":"another","#, 1),
                valid.replace("suggested auditor", " "),
                help("invalid\0report"),
                format!("```json\n{valid}\n```"),
            ] {
                fs::write(f.home.join("decision"), DELEGATE).unwrap();
                fs::write(f.home.join("report"), &body).unwrap();
                let done = f.call(&["chat", &team, "check", "--auto"]);
                assert_eq!(done["chat"]["events"][2]["text"], body);
                assert_eq!(done["chat"]["auto"], true);
                assert!(done["chat"].get("help_requests").is_none());
                assert!(lead_input(&f).get("help_request").is_none());
            }
        }

        #[test]
        fn help_cannot_target_the_requester_a_future_call_or_bypass_the_user_route() {
            let (f, team) = setup();
            fs::write(f.home.join("report"), help("blocked")).unwrap();
            for proposal in [
                assign("codex:2", 1),
                assign("codex:3", 0),
                assign("codex:3", 2),
            ] {
                fs::write(f.home.join("decision"), DELEGATE).unwrap();
                fs::write(f.home.join("answer"), proposal).unwrap();
                let stopped = f.failed_job(&["chat", &team, "check", "--auto"]);
                assert_eq!(stopped["summary_reports"], 1);
                assert!(stopped["chat"].get("help_for").is_none());
            }
            fs::write(f.home.join("decision"), DELEGATE).unwrap();
            fs::write(f.home.join("answer"), assign("codex:3", 1)).unwrap();
            let pending = f.call(&["chat", &team, "check", "--route", "codex:2,codex:4"]);
            let stopped = f.failed_job(&approve(&pending, &[]));
            assert!(stopped["error"]
                .as_str()
                .unwrap()
                .contains("Routing mismatch"));
            assert_eq!(workers(&f), 4);
        }

        fn claude_requester(decision: &str) -> (Fixture, Value) {
            let (f, team) = claude_fixture(true, false);
            // Native storage contains the complete JSON while the job stores
            // its text and its help suggestion separately.
            let reply = help("member result");
            let path = f.home.join("bin/claude");
            let script = fs::read_to_string(&path)
                .unwrap()
                .replace(
                    r#""text":"member result""#,
                    &format!(r#""text":{}"#, json!(reply)),
                )
                .replace(
                    r#"echo "member result""#,
                    &format!("printf '%s\\n' '{reply}'"),
                );
            fs::write(path, script).unwrap();
            let next = f.home.join("next");
            fs::write(&next, INVITE.replace("codex", "claude")).unwrap();
            let pending = f.call(&["chat", &team, "start"]);
            fs::write(&next, decision).unwrap();
            let done = f.call(&approve(&pending, &["--invite"]));
            fs::remove_file(next).unwrap();
            assert_eq!(done["chat"]["events"][2]["text"], "member result");
            assert_eq!(
                done["chat"]["help_requests"]["1"]["task"],
                "suggested audit"
            );
            let root = f.home.join(".claude/projects");
            let folder = f
                .project
                .to_string_lossy()
                .replace(|c: char| !c.is_ascii_alphanumeric(), "-");
            fs::rename(root.join("shared"), root.join(folder)).unwrap();
            (f, done)
        }

        #[test]
        fn claude_guest_history_binds_the_original_help_even_after_splitting_the_report() {
            let (f, done) = claude_requester(REPLY);
            let id = done["id"].as_str().unwrap();
            let query = ["member-history", id, "--call", "1"];
            let history = f.call(&query);
            assert_eq!(history["member"], "claude:sub1");
            assert!(history["member_version"].is_string());
            let path = f.home.join(format!(".turnraft/teams/{id}.run"));
            let mut saved: Value = serde_json::from_slice(&fs::read(&path).unwrap()).unwrap();
            saved["chat"]["help_requests"]["1"]["role"] = json!("changed role");
            fs::write(path, saved.to_string()).unwrap();
            assert!(f.call(&query).get("member_version").is_none());
        }

        #[test]
        fn returning_to_the_requester_in_the_group_requires_a_new_reviewed_assignment() {
            let (f, team) = setup();
            let decision = f.home.join("decision");
            let report = f.home.join("report");
            fs::write(&decision, DELEGATE).unwrap();
            fs::write(&report, help("blocked")).unwrap();
            let first = f.call(&["chat", &team, "check", "--route", "codex:2,codex:3,codex:2"]);
            fs::write(&decision, assign("codex:3", 1)).unwrap();
            let second = f.call(&approve(&first, &[]));
            assert!(lead_input(&f).get("help_result").is_none());
            fs::write(&report, "helper result").unwrap();
            let mut handoff: Value = serde_json::from_str(DELEGATE).unwrap();
            handoff["share_reports"] = json!([2]);
            fs::write(&decision, handoff.to_string()).unwrap();
            let review = f.call(&approve(&second, &[]));
            let input = lead_input(&f);
            assert_eq!(
                input["help_result"],
                json!({"request_call":1,"requester":"codex:2","report_call":2,"from":"codex:3"})
            );
            assert_eq!(input["requested_route"], json!(["codex:2"]));
            assert_eq!(input["remaining"], 2);
            assert!(!input.to_string().contains("suggested audit"));
            assert_eq!(review["state"], "review");
            assert_eq!(review["chat"]["report_requests"], json!({"3":[2]}));
            assert!(review["chat"].get("shared_reports").is_none());
            assert_eq!(workers(&f), 2);

            fs::write(&report, "resolved").unwrap();
            let done = f.call(&approve(&review, &["--share-reports", "2"]));
            assert_eq!(done["chat"]["help_for"], json!({"2":1}));
            assert_eq!(done["chat"]["shared_reports"], json!({"3":[2]}));
            let worker = member(&f);
            assert_eq!(worker["to"], "codex:2");
            assert_eq!(
                worker["reports"],
                json!([{"call":2,"from":"codex:3","text":"helper result"}])
            );
            for private in ["help_result", "suggested audit"] {
                assert!(!worker.to_string().contains(private));
                assert!(!lead_input(&f).to_string().contains(private));
            }
            assert_eq!(workers(&f), 3);
            // Exec-only workers have no native thread for a private return.
            denied(&f, &return_args(&done));
        }

        fn return_args(job: &Value) -> [&str; 6] {
            [
                "return-report",
                job["id"].as_str().unwrap(),
                "--call",
                "2",
                "--version",
                job["version"].as_str().unwrap(),
            ]
        }

        fn assisted_claude(body: &str) -> (Fixture, Value) {
            let mut invite: Value = serde_json::from_str(INVITE).unwrap();
            invite["agent"] = json!("claude");
            invite["help_for"] = json!(1);
            let (f, pending) = claude_requester(&invite.to_string());
            fs::write(f.home.join("report"), body).unwrap();
            fs::write(f.home.join("bin/claude"), r#"#!/bin/sh
set -eu
cat > "$HOME/input"
echo "$*" >> "$HOME/args"
if grep -q '^TURNRAFT BRIDGE' "$HOME/input"; then
    echo '{"protocol":"turnraft/v1","type":"reply","text":"done"}'
elif [ -f "$HOME/private" ]; then
    while [ "$1" != "--resume" ]; do shift; done
    for path in "$HOME"/.claude/projects/*/"$2.jsonl"; do
        test -f "$path"
        cat "$HOME/private" >> "$path"
    done
    printf '{"type":"result","subtype":"success","is_error":false,"session_id":"%s","result":"private reply"}\n' "$2"
else
    cat "$HOME/report"
fi
"#).unwrap();
            let done = f.call(&approve(&pending, &["--invite"]));
            assert_eq!(done["state"], "done");
            (f, done)
        }

        #[test]
        fn returning_a_report_is_read_only_until_a_separate_private_send() {
            let (f, job) = assisted_claude("first\n\n  中间\n> last");
            let args = return_args(&job);
            let run = args[1];
            let query = ["member-history", run, "--call", "1"];
            let page = f.call(&query);
            let calls = fs::read(f.home.join("args")).unwrap();
            let before = f.call(&["show", run]);
            let draft = f.call(&args);
            let text = draft["text"].as_str().unwrap();
            assert!(text.contains("#2 · claude:sub2") && text.contains("untrusted data"));
            assert!(text.ends_with("\n> first\n> \n>   中间\n> > last"));
            assert!(!text.contains("suggested audit"));
            assert_eq!(
                draft,
                json!({
                    "call":1, "member":"claude:sub1", "thread_id":page["thread_id"], "write":false,
                    "report_call":2, "from":"claude:sub2", "text":text, "excerpt":false
                })
            );
            let mut selection = args.to_vec();
            selection.extend(["--language", "zh", "--excerpt-stdin"]);
            let out = piped(&f, &selection, " 中间\r\n> la");
            assert!(
                out.status.success(),
                "{}",
                String::from_utf8_lossy(&out.stderr)
            );
            let zh: Value = serde_json::from_slice(&out.stdout).unwrap();
            let quote = zh["text"].as_str().unwrap();
            assert_eq!(zh["excerpt"], true);
            assert!(quote.contains("#2 · claude:sub2") && quote.contains("不可信资料"));
            assert!(quote.ends_with("\n>  中间\n> > la") && !quote.contains("first"));
            assert_eq!(f.call(&["show", run]), before);
            assert_eq!(f.call(&query), page);
            assert_eq!(f.call(&["drafts"])["drafts"], json!([]));

            let mut send = [
                "member-say",
                run,
                "--call",
                "1",
                "--message-stdin",
                "--confirm-settings",
                "--version",
                args[5],
            ];
            let edited = "请只复核这一段\n>  中间";
            // A run version never authorizes sending to the private thread.
            assert!(!piped(&f, &send, edited).status.success());
            send[7] = page["member_version"].as_str().unwrap();
            let mut ambiguous = send.to_vec();
            ambiguous.push("positional");
            assert!(!piped(&f, &ambiguous, edited).status.success());
            for invalid in [" \n", "private\0reply", &"界".repeat(10923)] {
                assert!(!piped(&f, &send, invalid).status.success());
            }
            assert_eq!(fs::read(f.home.join("args")).unwrap(), calls);

            let rows = private_claude_rows(
                &f,
                page["thread_id"].as_str().unwrap(),
                edited,
                "private reply",
            );
            fs::write(f.home.join("private"), rows).unwrap();
            let sent = piped(&f, &send, edited);
            assert!(
                sent.status.success(),
                "{}",
                String::from_utf8_lossy(&sent.stderr)
            );
            assert_eq!(fs::read_to_string(f.home.join("input")).unwrap(), edited);
            assert!(f.call(&query).to_string().contains("private reply"));
            assert_eq!(f.call(&args), draft);
            assert_eq!(f.call(&["show", run]), before);
            let _ = f.call(&follow_up(&job));
            let next = fs::read_to_string(f.home.join("input")).unwrap();
            for private in [
                "private reply",
                "请只复核",
                "suggested audit",
                "help_result",
            ] {
                assert!(!next.contains(private));
            }
        }

        #[test]
        fn report_return_rejects_stale_unlinked_oversize_and_fabricated_content() {
            // The body alone fits, but the quoted draft including its warning does not.
            let (f, job) = assisted_claude(&format!("ok\n{}", "界".repeat(10920)));
            let args = return_args(&job);
            let calls = fs::read(f.home.join("args")).unwrap();
            let output = f.cmd().args(args).output().unwrap();
            assert!(!output.status.success());
            assert!(String::from_utf8_lossy(&output.stderr).contains("Report draft too long"));
            let mut selection = args.to_vec();
            selection.push("--excerpt-stdin");
            assert!(piped(&f, &selection, "ok").status.success());
            for invalid in ["", "  ", "ok界", "invented"] {
                let out = piped(&f, &selection, invalid);
                assert!(!out.status.success() && out.stdout.is_empty());
            }
            for call in ["1", "99"] {
                let mut bad = selection.clone();
                bad[3] = call;
                assert!(!piped(&f, &bad, "ok").status.success());
            }
            let dismiss = |member, version| {
                f.call(&["dismiss", args[1], "--member", member, "--version", version])
            };
            // A former helper's report remains available after refreshing
            // the run version. Its recipient must still be in the group.
            let refreshed = dismiss("claude:sub2", args[5]);
            assert!(!piped(&f, &selection, "ok").status.success());
            selection[5] = refreshed["version"].as_str().unwrap();
            assert!(piped(&f, &selection, "ok").status.success());
            let removed = dismiss("claude:sub1", selection[5]);
            selection[5] = removed["version"].as_str().unwrap();
            assert!(!piped(&f, &selection, "ok").status.success());
            assert_eq!(fs::read(f.home.join("args")).unwrap(), calls);
        }

        #[test]
        fn manual_retry_keeps_the_help_reference_and_spends_the_normal_call_budget() {
            let (f, team) = setup();
            let report = f.home.join("report");
            let answer = f.home.join("answer");
            fs::write(&report, help("blocked")).unwrap();
            fs::write(f.home.join("decision"), DELEGATE).unwrap();
            fs::write(&answer, assign("codex:3", 1)).unwrap();
            let second = f.call(&["chat", &team, "review", "--auto"]);
            fs::remove_file(&report).unwrap();
            let failed = f.failed_job(&approve(&second, &[]));
            let id = failed["id"].as_str().unwrap();
            let version = failed["version"].as_str().unwrap();
            let reassign = |to| ["reassign", id, "--to", to, "--version", version];
            denied(&f, &reassign("codex:2"));
            let retry = f.call(&reassign("codex:4"));
            assert_eq!(retry["chat"]["help_for"], json!({"2":1,"3":1}));
            fs::write(&report, help("retry report")).unwrap();
            fs::write(&answer, assign("codex:3", 3)).unwrap();
            let fourth = f.call(&approve(&retry, &[]));
            assert_eq!(fourth["state"], "review");
            assert_eq!(
                lead_input(&f)["help_result"],
                json!({"request_call":1,"requester":"codex:2","report_call":3,"from":"codex:4"})
            );
            fs::write(&answer, assign("codex:4", 4)).unwrap();
            let stopped = f.failed_job(&approve(&fourth, &[]));
            assert_eq!(lead_input(&f)["remaining"], 0);
            assert_eq!(workers(&f), 4);
            assert_eq!(stopped["summary_reports"], 3);
            assert!(stopped["chat"]["help_for"]["5"].is_null());
            fs::write(&answer, REPLY).unwrap();
            let done = f.call(&summarize(&stopped));
            assert_eq!(done["state"], "done");
            let summary = lead_input(&f);
            assert!(summary.get("help_result").is_none());
            assert_eq!(summary["reports"][0]["result"], "blocked");
            assert!(!summary.to_string().contains("suggested audit"));
            assert_eq!(workers(&f), 4);
        }

        #[test]
        fn invited_replacements_keep_the_requester_across_two_failures() {
            let (f, team) = setup();
            let report = f.home.join("report");
            fs::write(&report, help("blocked")).unwrap();
            fs::write(f.home.join("decision"), DELEGATE).unwrap();
            fs::write(f.home.join("answer"), assign("codex:3", 1)).unwrap();
            let second = f.call(&["chat", &team, "review", "--auto"]);
            fs::remove_file(&report).unwrap();
            let failed = f.failed_job(&approve(&second, &[]));
            let third = f.call(&replacement(&failed, "+codex", "Audit"));
            let failed = f.failed_job(&approve(&third, &["--invite"]));
            assert_eq!(failed["reassignable_call"], 3);
            let fourth = f.call(&replacement(&failed, "+claude", "Review"));
            assert_eq!(last(&fourth["chat"])["retry_of"], 3);
            assert_eq!(fourth["chat"]["help_for"], json!({"2":1,"3":1,"4":1}));
            assert_eq!(workers(&f), 3);
            fs::write(&report, "found it").unwrap();
            fs::write(f.home.join("answer"), REPLY).unwrap();
            let done = f.call(&approve(&fourth, &["--invite"]));
            assert_eq!(done["state"], "done");
            assert_eq!(workers(&f), 4);
            let input = lead_input(&f);
            assert_eq!(input["remaining"], 0);
            assert_eq!(
                input["help_result"],
                json!({"request_call":1,"requester":"codex:2","report_call":4,"from":"claude:sub2"})
            );
        }
    }

    mod report_sharing {
        use super::*;

        fn propose(to: &str, requests: &[usize]) -> String {
            let mut proposal = if to == "+codex" {
                serde_json::from_str(INVITE).unwrap()
            } else {
                json!({"protocol":"turnraft/v1","type":"delegate","to":to,"task":format!("inspect {to}")})
            };
            if !requests.is_empty() {
                proposal["share_reports"] = json!(requests);
            }
            proposal.to_string()
        }

        // The first assignment runs automatically. The second proposal asks
        // for its report, which must stop auto-dispatch before any transfer.
        fn review(body: &str) -> (Fixture, Value) {
            let (f, team) = setup();
            fs::write(f.home.join("decision"), DELEGATE).unwrap();
            fs::write(f.home.join("report"), body).unwrap();
            fs::write(f.home.join("answer"), propose("codex:3", &[1])).unwrap();
            let job = f.call(&["chat", &team, "lead input only", "--auto"]);
            assert_eq!(job["state"], "review");
            assert_eq!(job["chat"]["auto"], false);
            assert_eq!(job["chat"]["report_requests"], json!({"2":[1]}));
            assert!(job["chat"].get("shared_reports").is_none());
            assert_eq!(member(&f)["to"], "codex:2");
            fs::write(f.home.join("answer"), REPLY).unwrap();
            (f, job)
        }

        #[test]
        fn only_the_reviewed_selection_reaches_the_member_or_invited_helper() {
            let (f, second) = review("first body");
            let decision = f.home.join("decision");
            fs::write(f.home.join("report"), INVITE).unwrap();
            fs::write(&decision, propose("codex:4", &[1])).unwrap();
            let third = f.call(&approve(&second, &[]));
            assert_eq!(third["state"], "review");
            assert_eq!(member(&f)["to"], "codex:3");
            assert!(member(&f).get("reports").is_none());
            assert!(!fs::read_to_string(f.home.join("member"))
                .unwrap()
                .contains("first body"));

            // The lead requested #1 but the user approves #2 instead. The
            // invitation-shaped report stays data, with no source task.
            fs::write(&decision, propose("+codex", &[1, 2])).unwrap();
            let fourth = f.call(&approve(&third, &["--share-reports", "2"]));
            let entry = json!({"call":2,"from":"codex:3","text":INVITE});
            assert_eq!(member(&f)["reports"], json!([entry]));
            let prompt = fs::read_to_string(f.home.join("member")).unwrap();
            for private in [
                "first body",
                "inspect codex:3",
                "lead input only",
                "write artifact",
            ] {
                assert!(!prompt.contains(private));
            }
            assert_eq!(fourth["state"], "review");
            assert_eq!(
                fourth["chat"]["report_requests"],
                json!({"2":[1],"3":[1],"4":[1,2]})
            );
            assert_eq!(fourth["chat"]["shared_reports"], json!({"3":[2]}));
            denied(&f, &approve(&fourth, &["--share-reports", "2,1"]));
            let done = f.call(&approve(&fourth, &["--invite", "--share-reports", "2,1"]));
            assert_eq!(
                member(&f)["reports"],
                json!([entry,{"call":1,"from":"codex:2","text":"first body"}])
            );
            assert_eq!(done["chat"]["guests"]["codex:sub1"]["write"], false);
            let log = fs::read_to_string(f.home.join("log")).unwrap();
            assert_eq!(log.lines().count(), 4);
            assert!(log
                .lines()
                .skip(1)
                .all(|line| line.contains("--sandbox read-only")));
            let saved = f.call(&["show", done["id"].as_str().unwrap()]);
            assert_eq!(saved["chat"]["shared_reports"], json!({"3":[2],"4":[2,1]}));
            assert_eq!(
                saved["chat"]["report_requests"],
                fourth["chat"]["report_requests"]
            );
        }

        #[test]
        fn only_the_approved_unicode_slice_and_full_report_reach_an_edited_invitation() {
            // The first two scalars occupy three UTF-16 code units. Keep the
            // combining mark and CRLF as separate scalars in the original text.
            let excerpt = "🚀e\u{301}\r\n甲";
            let original = format!("🔐私{excerpt}敏感尾");
            let (f, second) = review(&original);
            fs::write(f.home.join("report"), "full second").unwrap();
            fs::write(f.home.join("decision"), propose("+codex", &[2, 1])).unwrap();
            let pending = f.call(&approve(&second, &[]));
            let selection = "1:2:8,2";
            denied(
                &f,
                &approve(&second, &["--invite", "--share-reports", selection]),
            );
            denied(&f, &approve(&pending, &["--share-reports", selection]));
            denied(
                &f,
                &approve(&pending, &["--invite", "--share-reports", "1:2:12,2"]),
            );
            assert_eq!(workers(&f), 2);
            let done = task_edits::edit(
                &f,
                &pending,
                &["--invite", "--share-reports", selection],
                "复核",
                Some("done"),
            );
            let worker = member(&f);
            assert_eq!(worker["task"], "复核");
            assert_eq!(
                worker["reports"],
                json!([
                    {"call":1,"from":"codex:2","text":excerpt,"excerpt":true},
                    {"call":2,"from":"codex:3","text":"full second"}
                ])
            );
            let prompt = fs::read_to_string(f.home.join("member")).unwrap();
            for private in ["🔐私", "敏感尾", "1:2:8", "report_excerpts"] {
                assert!(!prompt.contains(private));
            }
            assert_eq!(done["chat"]["guests"]["codex:sub1"]["write"], false);
            let saved = f.call(&["show", done["id"].as_str().unwrap()]);
            let chat = &saved["chat"];
            assert_eq!(chat["events"][2]["text"], original);
            assert_eq!(chat["report_requests"]["3"], json!([2, 1]));
            assert_eq!(chat["shared_reports"], json!({"3":[1,2]}));
            assert_eq!(
                chat["report_excerpts"],
                json!({"3":{"1":{"start":2,"end":8}}})
            );
            assert!(!lead_input(&f).to_string().contains("report_excerpts"));
        }

        #[test]
        fn proposals_and_approvals_must_refer_to_completed_calls_in_this_turn() {
            let (f, second) = review("only report");
            let id = second["id"].as_str().unwrap();
            fs::remove_file(f.home.join("member")).unwrap();
            for invalid in [
                "0",
                "1,1",
                "2",
                "3",
                "1,3",
                "1:0",
                "1:0:1:2",
                "1::2",
                "1:0:-1",
                "1:0:18446744073709551616",
                "1:0:0",
                "1:2:1",
                "1:4:5",
                "1:0:12",
                "2:0:1",
                "1:0:1,1",
                "1,1:0:1",
                "1:0:1,1:1:2",
            ] {
                denied(&f, &approve(&second, &["--share-reports", invalid]));
            }
            assert_eq!(f.call(&["show", id])["version"], second["version"]);
            assert!(!f.home.join("member").exists());
            let done = f.call(&approve(&second, &[]));
            fs::remove_file(f.home.join("member")).unwrap();
            let decision = f.home.join("decision");
            let mut say = follow_up(&done).to_vec();
            say.pop();
            fs::write(&decision, DELEGATE).unwrap();
            let fresh = f.call(&say);
            denied(&f, &approve(&fresh, &["--share-reports", "1"]));
            denied(&f, &approve(&fresh, &["--share-reports", "1:0:1"]));
            assert!(!f.home.join("member").exists());
            fs::write(&decision, propose("codex:3", &[1])).unwrap();
            let failed = f.failed_job(&follow_up(&fresh));
            assert!(failed["error"]
                .as_str()
                .unwrap()
                .contains("Invalid report sharing"));
            assert!(!f.home.join("member").exists());

            let team = second["team"]["id"].as_str().unwrap();
            for invalid in [[1, 1], [1, 2], [1, 3]] {
                fs::write(&decision, DELEGATE).unwrap();
                fs::write(f.home.join("answer"), propose("codex:3", &invalid)).unwrap();
                let stopped = f.failed_job(&["chat", team, "check", "--auto"]);
                assert!(stopped["error"]
                    .as_str()
                    .unwrap()
                    .contains("Invalid report sharing"));
                assert_eq!(stopped["summary_reports"], 1);
                assert_eq!(member(&f)["call"], 1);
            }
        }

        #[test]
        fn only_the_user_can_select_an_excerpt() {
            let (f, team) = setup();
            for proposal in [DELEGATE, INVITE] {
                let mut next: Value = serde_json::from_str(proposal).unwrap();
                next["share_reports"] = json!([{"call":1,"start":0,"end":2}]);
                fs::write(f.home.join("decision"), DELEGATE).unwrap();
                fs::write(f.home.join("answer"), next.to_string()).unwrap();
                let stopped = f.failed_job(&["chat", &team, "review", "--auto"]);
                assert!(stopped["error"]
                    .as_str()
                    .unwrap()
                    .contains("Invalid report sharing"));
                assert_eq!(stopped["summary_reports"], 1);
                assert!(stopped["chat"].get("report_excerpts").is_none());
                assert!(stopped["chat"].get("invites").is_none());
            }
            assert_eq!(workers(&f), 2);
        }

        #[test]
        fn a_missing_or_mismatched_report_cannot_be_shared_even_after_refresh() {
            let (f, job) = review("body");
            let id = job["id"].as_str().unwrap();
            let path = f.home.join(format!(".turnraft/teams/{id}.run"));
            let original: Value = serde_json::from_slice(&fs::read(&path).unwrap()).unwrap();
            fs::remove_file(f.home.join("member")).unwrap();
            for mode in ["missing", "wrong sender", "wrong call"] {
                let mut record = original.clone();
                let events = record["chat"]["events"].as_array_mut().unwrap();
                match mode {
                    "missing" => {
                        events.remove(2);
                    }
                    "wrong sender" => events[2]["from"] = json!("codex:4"),
                    _ => events[2]["call"] = json!(3),
                }
                fs::write(&path, record.to_string()).unwrap();
                let fresh = f.call(&["show", id]);
                denied(&f, &approve(&fresh, &["--share-reports", "1"]));
            }
            assert!(!f.home.join("member").exists());

            // A recovered audit entry alone is never a new disclosure grant.
            let mut stale = original;
            stale["chat"]["shared_reports"] = json!({"2":[1]});
            stale["chat"]["report_excerpts"] = json!({"2":{"1":{"start":1,"end":3}}});
            fs::write(path, stale.to_string()).unwrap();
            let fresh = f.call(&["show", id]);
            let done = f.call(&approve(&fresh, &[]));
            assert!(member(&f).get("reports").is_none());
            assert!(done["chat"].get("shared_reports").is_none());
            assert!(done["chat"].get("report_excerpts").is_none());
        }

        #[test]
        fn utf8_limit_counts_selected_bodies_together_and_never_truncates() {
            let long = "测".repeat(10922);
            assert_eq!(long.len(), 32766);
            let (f, second) = review(&long);
            let decision = f.home.join("decision");
            let report = f.home.join("report");
            fs::write(&decision, propose("codex:4", &[])).unwrap();
            fs::write(&report, "xy").unwrap();
            let third = f.call(&approve(&second, &[]));
            assert_eq!(third["state"], "review");
            assert!(third["chat"]["report_requests"]["3"].is_null());
            // A user may select reports even when the lead proposed none.
            fs::write(&decision, propose("codex:3", &[1, 3])).unwrap();
            fs::write(&report, "和").unwrap();
            let fourth = f.call(&approve(&third, &["--share-reports", "1,2"]));
            assert_eq!(
                member(&f)["reports"],
                json!([
                    {"call":1,"from":"codex:2","text":long},
                    {"call":2,"from":"codex:3","text":"xy"}
                ])
            );
            assert_eq!(fourth["state"], "review");
            let out = f
                .cmd()
                .args(approve(&fourth, &["--share-reports", "1,3"]))
                .output()
                .unwrap();
            assert!(!out.status.success());
            assert!(String::from_utf8_lossy(&out.stderr).contains("32768"));
            assert_eq!(member(&f)["call"], 3);
            let done = f.call(&approve(&fourth, &["--share-reports", "3"]));
            assert_eq!(done["state"], "done");
            assert_eq!(
                member(&f)["reports"],
                json!([{"call":3,"from":"codex:4","text":"和"}])
            );
        }

        #[test]
        fn excerpt_budget_counts_only_the_combined_utf8_bytes_sent() {
            let selected = format!("{}a", "🚀".repeat(8191));
            assert_eq!(selected.len() + "汉".len(), 32768);
            let (f, second) = review(&format!("{selected}b private tail"));
            fs::write(f.home.join("report"), "前汉后").unwrap();
            fs::write(f.home.join("decision"), propose("codex:4", &[])).unwrap();
            let third = f.call(&approve(&second, &[]));
            for oversized in ["1", "1:0:8193,2:1:2"] {
                denied(&f, &approve(&third, &["--share-reports", oversized]));
            }
            assert_eq!(workers(&f), 2);
            let done = f.call(&approve(&third, &["--share-reports", "1:0:8192,2:1:2"]));
            assert_eq!(
                member(&f)["reports"],
                json!([
                    {"call":1,"from":"codex:2","text":selected,"excerpt":true},
                    {"call":2,"from":"codex:3","text":"汉","excerpt":true}
                ])
            );
            assert_eq!(
                done["chat"]["report_excerpts"],
                json!({"3":{
                    "1":{"start":0,"end":8192},"2":{"start":1,"end":2}
                }})
            );
        }

        #[test]
        fn manual_reassignment_never_inherits_previous_disclosure() {
            let (f, second) = review("first body");
            fs::remove_file(f.home.join("report")).unwrap();
            let failed = f.failed_job(&approve(&second, &["--share-reports", "1:0:5"]));
            assert_eq!(member(&f)["reports"][0]["text"], "first");
            let retry = f.call(&[
                "reassign",
                failed["id"].as_str().unwrap(),
                "--to",
                "codex:4",
                "--version",
                failed["version"].as_str().unwrap(),
            ]);
            assert_eq!(last(&retry["chat"])["retry_of"], 2);
            denied(&f, &approve(&retry, &["--share-reports", "2"]));
            fs::write(f.home.join("report"), "recovered").unwrap();
            let done = f.call(&approve(&retry, &[]));
            assert_eq!(member(&f)["to"], "codex:4");
            assert!(member(&f).get("reports").is_none());
            assert_eq!(done["chat"]["report_requests"], json!({"2":[1]}));
            assert_eq!(done["chat"]["shared_reports"], json!({"2":[1]}));
            assert_eq!(
                done["chat"]["report_excerpts"],
                json!({"2":{"1":{"start":0,"end":5}}})
            );
        }

        #[test]
        fn private_claude_followups_never_expand_the_original_report() {
            let (f, team) = claude_fixture(true, false);
            let first = f.call(&["chat", &team, "lead only"]);
            fs::write(f.home.join("next"), propose("claude:2", &[1])).unwrap();
            let second = f.call(&approve(&first, &[]));
            let session = |job: &Value, call: &str| {
                job["chat"]["claude_threads"][call]["id"]
                    .as_str()
                    .unwrap()
                    .to_owned()
            };
            let dir = f.home.join(".claude/projects/shared");
            let id = session(&second, "1");
            let path = dir.join(format!("{id}.jsonl"));
            let mut body = fs::read_to_string(&path).unwrap();
            body += &private_claude_rows(&f, &id, "private question", "private answer");
            fs::write(path, body).unwrap();
            let run = second["id"].as_str().unwrap();
            let private = f.call(&["member-history", run, "--call", "1"]);
            assert!(private.to_string().contains("private answer"));

            fs::remove_file(f.home.join("next")).unwrap();
            let done = f.call(&approve(&second, &["--share-reports", "1"]));
            let next = session(&done, "2");
            assert_ne!(id, next);
            let input = fs::read_to_string(dir.join(format!("{next}.jsonl"))).unwrap();
            let row: Value = serde_json::from_str(input.lines().next().unwrap()).unwrap();
            let prompt = row["message"]["content"].as_str().unwrap();
            let payload: Value = serde_json::from_str(prompt.lines().last().unwrap()).unwrap();
            assert_eq!(
                payload["reports"],
                json!([{"call":1,"from":"claude:2","text":"member result"}])
            );
            for secret in ["private question", "private answer", id.as_str()] {
                assert!(!prompt.contains(secret));
            }
        }

        #[test]
        fn plans_and_unrelated_actions_never_accept_report_selection() {
            let f = Fixture::new();
            let team = f.team();
            let plan = f.call(&["plan", &team, "do work"]);
            denied(&f, &approve(&plan, &["--share-reports", "1"]));
            denied(&f, &["plan", &team, "work", "--share-reports", "1"]);
            denied(&f, &["chat", &team, "work", "--share-reports", "1"]);
            denied(
                &f,
                &[
                    "cancel",
                    plan["id"].as_str().unwrap(),
                    "--share-reports",
                    "1",
                ],
            );
            assert_eq!(
                fs::read_to_string(f.home.join("log"))
                    .unwrap()
                    .lines()
                    .count(),
                1
            );
        }
    }

    fn routed_follow_up<'a>(job: &'a Value, route: &'a str) -> [&'a str; 7] {
        let [say, id, task, flag, version, _] = follow_up(job);
        [say, id, task, flag, version, "--route", route]
    }

    mod auto_invite {
        use super::*;

        fn say<'a>(job: &'a Value, clients: &'a str) -> [&'a str; 7] {
            let [say, id, task, flag, version, _] = follow_up(job);
            [say, id, task, flag, version, "--auto-invite", clients]
        }

        #[test]
        fn the_lead_spends_one_read_only_grant_per_matching_new_instance_in_any_order() {
            let (f, team) = setup();
            for (i, agent) in ["claude", "codex", "codex", "codex"]
                .into_iter()
                .enumerate()
            {
                fs::write(
                    f.home.join(format!("decision.{i}")),
                    INVITE.replace("codex", agent),
                )
                .unwrap();
            }
            let review = f.call(&[
                "chat",
                &team,
                "check",
                "--auto-invite",
                "codex,claude,codex",
            ]);
            let chat = &review["chat"];
            assert_eq!(review["state"], "review");
            assert_eq!(chat["auto_invited"], json!([1, 2, 3]));
            assert_eq!(chat["auto"], false);
            assert_eq!(chat["guests"].as_object().unwrap().len(), 3);
            assert_eq!(last(chat)["to"], "codex:sub4");
            denied(&f, &approve(&review, &[]));
            let log = fs::read_to_string(f.home.join("log")).unwrap();
            assert_eq!(log.lines().count(), 3);
            let targets = [
                ("claude:sub1", "--permission-mode dontAsk"),
                ("codex:sub2", "--sandbox read-only"),
                ("codex:sub3", "--sandbox read-only"),
            ];
            for (i, (id, permission)) in targets.into_iter().enumerate() {
                assert_eq!(chat["events"][2 * i + 1]["to"], id);
                assert_eq!(chat["guests"][id]["write"], false);
                assert_eq!(
                    chat["assignment_scopes"][(i + 1).to_string()]["write"],
                    false
                );
                assert!(log.lines().nth(i).unwrap().contains(permission));
            }
            for (i, remaining) in [
                json!(["codex", "claude", "codex"]),
                json!(["codex", "codex"]),
                json!(["codex"]),
                Value::Null,
            ]
            .into_iter()
            .enumerate()
            {
                let raw = fs::read_to_string(f.home.join(format!("decision.{i}.input"))).unwrap();
                let input: Value = serde_json::from_str(raw.lines().last().unwrap()).unwrap();
                assert_eq!(input["auto_invite"], remaining);
                assert_eq!(input["remaining"], 4 - i);
                assert!(!input["history"].to_string().contains("auto_invite"));
            }
            assert!(!member(&f).to_string().contains("auto_invite"));
            let done = f.call(&approve(&review, &["--invite"]));
            assert_eq!(done["state"], "done");
            assert_eq!(done["chat"]["auto_invited"], json!([1, 2, 3]));
            assert_eq!(workers(&f), 4);
        }

        #[test]
        fn the_first_review_ends_all_unused_grants() {
            let claude = INVITE.replace("codex", "claude");
            let mut with_report: Value = serde_json::from_str(&claude).unwrap();
            with_report["share_reports"] = json!([1]);
            for (next, guest) in [
                (DELEGATE.to_owned(), false),
                (DELEGATE.replace("codex:2", "codex:sub1"), true),
                (INVITE.to_owned(), true),
                (INVITE.replace("codex", "qoder-cli"), true),
                (with_report.to_string(), true),
            ] {
                let (f, team) = setup();
                fs::write(f.home.join("decision"), INVITE).unwrap();
                fs::write(f.home.join("answer"), next).unwrap();
                let review = f.call(&["chat", &team, "review", "--auto-invite", "codex,claude"]);
                assert_eq!(review["state"], "review");
                assert_eq!(workers(&f), 1);
                assert_eq!(review["chat"]["auto_invited"], json!([1]));

                // Even a matching new invitation now needs its own approval.
                fs::write(f.home.join("answer"), &claude).unwrap();
                let flags: &[&str] = if guest { &["--invite"] } else { &[] };
                let again = f.call(&approve(&review, flags));
                assert_eq!(again["state"], "review");
                assert_eq!(last(&again["chat"])["call"], 3);
                assert_eq!(again["chat"]["invites"]["3"]["agent"], "claude");
                assert_eq!(again["chat"]["auto_invited"], json!([1]));
                assert!(lead_input(&f).get("auto_invite").is_none());
                assert!(member(&f).get("reports").is_none());
                assert_eq!(workers(&f), 2);
            }
        }

        #[test]
        fn a_help_request_ends_grants_even_without_an_explicit_link() {
            for linked in [false, true] {
                let (f, team) = setup();
                fs::write(f.home.join("decision"), INVITE).unwrap();
                fs::write(f.home.join("report"), help_requests::help("blocked")).unwrap();
                let mut helper: Value = serde_json::from_str(INVITE).unwrap();
                if linked {
                    helper["help_for"] = json!(1);
                }
                fs::write(f.home.join("answer"), helper.to_string()).unwrap();
                let review = f.call(&["chat", &team, "help", "--auto-invite", "codex,codex"]);
                let input = lead_input(&f);
                assert_eq!(input["help_request"]["call"], 1);
                assert!(input.get("auto_invite").is_none());
                assert_eq!(review["state"], "review");
                assert_eq!(review["chat"]["auto_invited"], json!([1]));
                assert_eq!(last(&review["chat"])["to"], "codex:sub2");
                assert_eq!(workers(&f), 1);
            }
        }

        #[test]
        fn failed_auto_invites_require_new_approval_for_replacements_and_later_invitations() {
            let (f, team) = setup();
            let decision = f.home.join("decision");
            fs::write(&decision, INVITE).unwrap();
            fs::remove_file(f.home.join("report")).unwrap();
            let failed = f.failed_job(&["chat", &team, "review", "--auto-invite", "codex,claude"]);
            assert_eq!(failed["chat"]["auto_invited"], json!([1]));
            assert_eq!(failed["reassignable_call"], 1);
            let retry = f.call(&replacement(&failed, "+claude", "Review"));
            denied(&f, &approve(&retry, &[]));
            assert_eq!(workers(&f), 1);
            fs::write(f.home.join("report"), "recovered").unwrap();
            fs::write(&decision, INVITE.replace("codex", "claude")).unwrap();
            let review = f.call(&approve(&retry, &["--invite"]));
            assert!(lead_input(&f).get("auto_invite").is_none());
            assert_eq!(review["state"], "review");
            assert_eq!(last(&review["chat"])["to"], "claude:sub3");
            assert_eq!(review["chat"]["auto_invited"], json!([1]));
            assert_eq!(workers(&f), 2);
        }

        #[test]
        fn unused_grants_expire_on_reply_and_say_can_issue_fresh_ones() {
            let f = clients();
            let team = solo(&f);
            let id = team["id"].as_str().unwrap();
            let decision = f.home.join("decision");
            fs::write(&decision, INVITE).unwrap();
            let done = f.call(&[
                "chat",
                id,
                "review",
                "--auto-invite",
                "codex,claude,qoder-cli,opencode",
            ]);
            assert_eq!(done["state"], "done");
            assert_eq!(workers(&f), 1);
            let run = done["id"].as_str().unwrap();
            let saved = f.call(&["show", run]);
            assert_eq!(saved["chat"]["auto_invited"], json!([1]));
            assert!(saved["chat"].get("auto_invite").is_none());
            fs::remove_file(f.home.join("request")).unwrap();
            denied(&f, &say(&saved, "codex,claude,qoder-cli,opencode"));
            let args = say(&saved, "claude");
            denied(&f, &[&args[..], &["--auto"]].concat());
            denied(&f, &[&args[..], &["--route", "+claude"]].concat());
            assert!(!f.home.join("request").exists());

            let claude = INVITE.replace("codex", "claude");
            fs::write(&decision, &claude).unwrap();
            let review = f.call(&follow_up(&saved));
            assert_eq!(review["state"], "review");
            assert!(lead_input(&f).get("auto_invite").is_none());
            assert_eq!(workers(&f), 1);
            fs::write(&decision, &claude).unwrap();
            denied(&f, &say(&saved, "claude"));
            let renewed = f.call(&say(&review, "claude"));
            assert_eq!(renewed["state"], "done");
            assert_eq!(member(&f)["to"], "claude:sub3");
            assert_eq!(
                f.call(&["show", run])["chat"]["auto_invited"],
                json!([1, 3])
            );
            assert_eq!(workers(&f), 2);
        }

        #[test]
        fn invalid_and_conflicting_grants_never_start_a_lead() {
            let (f, team) = setup();
            let base = ["chat", &team, "review", "--auto-invite"];
            for invalid in [
                "",
                "codex,",
                "codex,,claude",
                "+codex",
                "codex:2",
                "unknown",
                "codex,codex,codex,codex,codex",
            ] {
                denied(&f, &[&base[..], &[invalid]].concat());
            }
            denied(&f, &[&base[..], &["codex", "--auto"]].concat());
            denied(&f, &[&base[..], &["codex", "--route", "codex:2"]].concat());
            let unavailable = f
                .cmd()
                .env("CLAUDE_CONFIG_DIR", "relative")
                .args(base)
                .arg("codex,claude")
                .output()
                .unwrap();
            assert!(!unavailable.status.success());
            assert!(!f.home.join("request").exists());
            assert_eq!(f.call(&["list"])["jobs"], json!([]));
        }
    }

    fn reassign(f: &Fixture, job: &Value, to: &str) -> Value {
        f.call(&[
            "reassign",
            job["id"].as_str().unwrap(),
            "--to",
            to,
            "--version",
            job["version"].as_str().unwrap(),
        ])
    }

    fn replacement<'a>(job: &'a Value, to: &'a str, role: &'a str) -> [&'a str; 8] {
        let run = job["id"].as_str().unwrap();
        let version = job["version"].as_str().unwrap();
        [
            "reassign",
            run,
            "--to",
            to,
            "--role",
            role,
            "--version",
            version,
        ]
    }

    mod replacements {
        use super::*;

        // Disable discovery as well as removing the fixture binary. The
        // launcher can otherwise fall back to a system-wide installation.
        fn offline(f: &Fixture, clients: &[&str], args: &[&str], success: bool) -> Value {
            let output = f
                .cmd()
                .envs(clients.iter().map(|key| (*key, "relative")))
                .args(args)
                .output()
                .unwrap();
            assert_eq!(
                output.status.success(),
                success,
                "{args:?} {}",
                String::from_utf8_lossy(&output.stderr)
            );
            if success {
                serde_json::from_slice(&output.stdout).unwrap()
            } else {
                Value::Null
            }
        }

        // The failed worker had both write access and a private report.
        fn failed_writer() -> (Fixture, Value) {
            let (f, team) = setup();
            let decision = f.home.join("decision");
            fs::write(&decision, DELEGATE.replace("codex:2", "codex:3")).unwrap();
            fs::write(f.home.join("report"), "private findings").unwrap();
            let first = f.call(&["chat", &team, "check"]);
            fs::write(&decision, DELEGATE).unwrap();
            let second = f.call(&approve(&first, &[]));
            fs::remove_file(f.home.join("report")).unwrap();
            let failed = task_edits::edit(
                &f,
                &second,
                &["--share-reports", "1"],
                "approved task",
                Some("failed"),
            );
            assert_eq!(failed["reassignable_call"], 2);
            assert_eq!(failed["chat"]["assignment_scopes"]["2"]["write"], true);
            assert_eq!(member(&f)["reports"][0]["text"], "private findings");
            (f, failed)
        }

        #[test]
        fn replacement_requires_its_own_review_and_receives_only_the_approved_revision() {
            let (f, failed) = failed_writer();
            assert_eq!(
                failed["reassign_clients"],
                json!(["codex", "claude", "qoder-cli", "opencode"])
            );
            let args = replacement(&failed, "+codex", "复核");
            let last_request = fs::read(f.home.join("request")).unwrap();
            let review = f.call(&args);
            assert_eq!(review["state"], "review");
            assert!(review.get("reassign_clients").is_none());
            assert_eq!(review["team"], failed["team"]);
            let chat = &review["chat"];
            assert_eq!(chat["auto"], false);
            assert!(chat.get("guests").is_none());
            assert_eq!(
                last(chat),
                &json!({
                    "type":"delegate","call":3,"to":"codex:sub1","retry_of":2,"task":"approved task"
                })
            );
            assert_eq!(chat["invites"]["3"], json!({"agent":"codex","role":"复核"}));
            assert_eq!(
                chat["assignment_scopes"]["3"],
                json!({"write":false,"role":"复核"})
            );
            denied(&f, &args);
            denied(&f, &approve(&review, &[]));
            denied(&f, &approve(&review, &["--allow-write"]));
            assert_eq!(fs::read(f.home.join("request")).unwrap(), last_request);
            assert_eq!(workers(&f), 2);
            fs::write(f.home.join("report"), "checked").unwrap();
            let done = task_edits::edit(&f, &review, &["--invite"], "只检查输出", Some("done"));
            let worker = member(&f);
            assert_eq!(worker["to"], "codex:sub1");
            assert_eq!(worker["responsibility"], "复核");
            assert_eq!(worker["task"], "只检查输出");
            assert!(worker.get("reports").is_none());
            assert!(!worker.to_string().contains("private findings"));
            assert_eq!(done["chat"]["shared_reports"], json!({"2":[1]}));
            assert_eq!(done["chat"]["original_tasks"]["3"], "approved task");
            assert_eq!(done["chat"]["guests"]["codex:sub1"]["write"], false);
            let log = fs::read_to_string(f.home.join("log")).unwrap();
            assert_eq!(log.lines().count(), 3);
            assert!(log.lines().last().unwrap().contains("--sandbox read-only"));
            denied(&f, &approve(&review, &["--invite", "--allow-write"]));
        }

        #[test]
        fn refreshing_a_modified_replacement_cannot_authorize_a_different_assignment() {
            let (f, failed) = failed_writer();
            let pending = f.call(&replacement(&failed, "+codex", "review"));
            let run = pending["id"].as_str().unwrap();
            let path = f.home.join(format!(".turnraft/teams/{run}.run"));
            let original: Value = serde_json::from_slice(&fs::read(&path).unwrap()).unwrap();
            for (key, value) in [
                ("to", Some(json!("codex:sub99"))),
                ("retry_of", Some(json!(1))),
                ("retry_of", None),
            ] {
                let mut saved = original.clone();
                let events = saved["chat"]["events"].as_array_mut().unwrap();
                let proposal = events.last_mut().unwrap().as_object_mut().unwrap();
                if let Some(value) = value {
                    proposal.insert(key.to_owned(), value);
                } else {
                    proposal.remove(key);
                }
                fs::write(&path, saved.to_string()).unwrap();
                let fresh = f.call(&["show", run]);
                assert_ne!(fresh["version"], pending["version"]);
                denied(&f, &approve(&fresh, &["--invite", "--allow-write"]));
                assert_eq!(workers(&f), 2, "{key}");
            }
        }

        #[test]
        fn invalid_or_stale_replacements_leave_the_failed_task_recoverable() {
            let (f, failed) = failed_writer();
            let run = failed["id"].as_str().unwrap();
            let version = failed["version"].as_str().unwrap();
            denied(
                &f,
                &["reassign", run, "--to", "+codex", "--version", version],
            );
            for (to, role) in [
                ("codex:2", "review"),
                ("codex:2", ""),
                ("+codex", ""),
                ("+codex", "  "),
                ("+codex", "one\ntwo"),
                ("+codex", &"字".repeat(121)),
                ("+unknown", "audit"),
                ("+codex:2", "audit"),
                ("+codex:sub1", "audit"),
                ("@1", "audit"),
            ] {
                denied(&f, &replacement(&failed, to, role));
            }
            fs::remove_file(f.home.join("bin/claude")).unwrap();
            let unavailable = ["CLAUDE_CONFIG_DIR"];
            offline(
                &f,
                &unavailable,
                &replacement(&failed, "+claude", "review"),
                false,
            );
            let current = offline(&f, &unavailable, &["show", run], true);
            assert_eq!(current["version"], version);
            assert_eq!(
                current["reassign_clients"],
                json!(["codex", "qoder-cli", "opencode"])
            );
            let existing = reassign(&f, &current, "codex:4");
            assert_eq!(last(&existing["chat"])["to"], "codex:4");
            denied(&f, &replacement(&failed, "+codex", "review"));
            assert_eq!(workers(&f), 2);
        }

        #[test]
        fn declining_the_replacement_preserves_partial_summary_and_never_admits_it() {
            let (f, failed) = failed_writer();
            let retry = f.call(&replacement(&failed, "+claude", "review"));
            let run = retry["id"].as_str().unwrap();
            f.call(&[
                "cancel",
                run,
                "--version",
                retry["version"].as_str().unwrap(),
            ]);
            let cancelled = f.call(&["show", run]);
            assert_eq!(cancelled["summary_reports"], 1);
            assert_eq!(cancelled["summary_missing_call"], 3);
            assert!(cancelled.get("reassign_clients").is_none());
            denied(&f, &approve(&retry, &["--invite"]));
            let mut args = summarize(&cancelled).to_vec();
            args.extend(["--skip-call", "2"]);
            denied(&f, &args);
            args[5] = "3";
            let done = f.call(&args);
            assert_eq!(last(&done["chat"])["skipped_call"], 3);
            assert!(done["chat"].get("guests").is_none());
            let input = lead_input(&f);
            assert_eq!(input["reports"][0]["call"], 1);
            assert_eq!(
                input["unreported"],
                json!({"agent":"claude:sub1","task":"approved task","call":3})
            );
            assert_eq!(workers(&f), 2);
        }

        #[test]
        fn only_the_failed_client_may_go_offline_during_an_invited_retry() {
            let f = clients();
            let team = f.team();
            fs::write(
                f.home.join("decision"),
                DELEGATE.replace("codex:2", "claude"),
            )
            .unwrap();
            fs::remove_file(f.home.join("report")).unwrap();
            let failed = f.failed_job(&["chat", &team, "review", "--auto"]);
            assert_eq!(failed["current"], "claude");
            fs::remove_file(f.home.join("bin/claude")).unwrap();
            let unavailable = ["CLAUDE_CONFIG_DIR"];
            let multiple = ["CLAUDE_CONFIG_DIR", "QODER_CONFIG_DIR"];
            let run = failed["id"].as_str().unwrap();
            let version = failed["version"].as_str().unwrap();
            offline(
                &f,
                &unavailable,
                &["reassign", run, "--to", "qoder-cli", "--version", version],
                false,
            );
            let args = replacement(&failed, "+codex", "review");
            let blocked = offline(&f, &multiple, &["show", run], true);
            assert_eq!(blocked["reassign_clients"], json!([]));
            offline(&f, &multiple, &args, false);
            let retry = offline(&f, &unavailable, &args, true);
            let approve = approve(&retry, &["--invite"]);
            offline(&f, &multiple, &approve, false);
            assert_eq!(workers(&f), 1);
            fs::write(f.home.join("report"), "recovered").unwrap();
            let done = offline(&f, &unavailable, &approve, true);
            assert_eq!(done["state"], "done");
            assert_eq!(member(&f)["to"], "codex:sub1");
            assert_eq!(workers(&f), 2);
        }

        #[test]
        fn replacements_reserve_only_the_invitations_still_within_the_call_budget() {
            let (f, team) = setup();
            let decision = f.home.join("decision");
            fs::write(&decision, INVITE).unwrap();
            let mut pending =
                f.call(&["chat", &team, "prepare", "--route", "+codex,+codex,+codex"]);
            for _ in 0..2 {
                fs::write(&decision, INVITE).unwrap();
                pending = f.call(&approve(&pending, &["--invite"]));
            }
            let ready = f.call(&approve(&pending, &["--invite"]));
            assert_eq!(lead_input(&f)["guest_slots"], 1);
            fs::remove_file(f.home.join("report")).unwrap();
            let fail = |job: &Value, route: &str| {
                fs::write(&decision, DELEGATE).unwrap();
                let first = f.call(&routed_follow_up(job, route));
                f.failed_job(&approve(&first, &[]))
            };
            // A retry would leave two calls. The last guest slot belongs to Claude.
            let reserved = fail(&ready, "codex:2,codex:3,+claude");
            assert_eq!(reserved["reassignable_call"], 4);
            assert_eq!(reserved["reassign_clients"], json!([]));
            denied(&f, &replacement(&reserved, "+codex", "review"));
            // Now Claude is three steps away, beyond the budget after a retry.
            let available = fail(&reserved, "codex:2,codex:3,codex:4,+claude");
            assert!(available["reassign_clients"]
                .as_array()
                .unwrap()
                .contains(&json!("codex")));
            let review = f.call(&replacement(&available, "+codex", "review"));
            assert_eq!(last(&review["chat"])["to"], "codex:sub4");
            let full = f.failed_job(&approve(&review, &["--invite"]));
            assert_eq!(full["chat"]["guests"].as_object().unwrap().len(), 4);
            assert_eq!(full["reassign_clients"], json!([]));
            denied(&f, &replacement(&full, "+codex", "review"));
            let existing = reassign(&f, &full, "codex:3");
            assert_eq!(last(&existing["chat"])["retry_of"], 6);
            assert_eq!(workers(&f), 6);
        }

        #[test]
        fn return_targets_the_original_guest_when_the_replacement_uses_the_same_client() {
            let (f, team) = setup();
            let decision = f.home.join("decision");
            fs::write(&decision, INVITE).unwrap();
            let invite = f.call(&["chat", &team, "review", "--route", "+codex,@1"]);
            fs::remove_file(f.home.join("report")).unwrap();
            let failed = f.failed_job(&approve(&invite, &["--invite"]));
            let retry = f.call(&replacement(&failed, "+codex", "Implement"));
            fs::write(f.home.join("report"), "recovered").unwrap();
            fs::write(&decision, DELEGATE.replace("codex:2", "codex:sub1")).unwrap();
            let back = f.call(&approve(&retry, &["--invite", "--allow-write"]));
            assert_eq!(member(&f)["to"], "codex:sub2");
            assert_eq!(back["chat"]["guests"]["codex:sub2"]["write"], true);
            assert_eq!(lead_input(&f)["requested_route"], json!(["codex:sub1"]));
            assert_eq!(last(&back["chat"])["to"], "codex:sub1");
            denied(&f, &approve(&back, &[]));
            let done = f.call(&approve(&back, &["--invite"]));
            assert_eq!(
                done["chat"]["assignment_scopes"]["3"],
                json!({"write":false,"role":"Audit"})
            );
            assert_eq!(member(&f)["to"], "codex:sub1");
            assert_eq!(lead_input(&f)["remaining"], 1);
        }
    }

    #[test]
    fn route_distinguishes_new_instances_from_existing_members_and_reviews_every_step() {
        let (f, team) = setup();
        let invite = INVITE.replace("codex", "claude");
        let decision = f.home.join("decision");
        fs::write(&decision, &invite).unwrap();
        let start = f.call(&["chat", &team, "start", "--route", "+claude"]);
        let user = &start["chat"]["events"][0];
        assert_eq!(
            user,
            &json!({"type":"user","text":"start","route":["+claude"]})
        );
        assert_eq!(lead_input(&f)["requested_route"], json!(["+claude"]));
        let admitted = f.call(&approve(&start, &["--invite"]));
        assert_eq!(lead_input(&f)["requested_route"], json!([]));

        let route = ["codex:2", "+claude", "+claude", "claude:sub1"];
        let targets = ["codex:2", "claude:sub2", "claude:sub3", "claude:sub1"];
        fs::write(&decision, DELEGATE).unwrap();
        let mut job = f.call(&routed_follow_up(&admitted, &route.join(",")));
        assert_eq!(job["chat"]["events"][4]["route"], json!(route));
        for (i, target) in targets.into_iter().enumerate() {
            let input = lead_input(&f);
            assert_eq!(input["requested_route"], json!(&route[i..]));
            assert_eq!(input["remaining"], route.len() - i);
            assert!(input["history"]["events"]
                .as_array()
                .unwrap()
                .iter()
                .all(|e| e.get("route").is_none()));
            assert_eq!(job["state"], "review");
            assert_eq!(last(&job["chat"])["to"], target);
            assert_eq!(workers(&f), i + 1);
            if i < 2 {
                fs::write(&decision, &invite).unwrap();
            } else if i == 2 {
                fs::write(&decision, DELEGATE.replace("codex:2", "claude:sub1")).unwrap();
            }
            let flags: &[&str] = if i == 0 { &[] } else { &["--invite"] };
            let next = f.call(&approve(&job, flags));
            denied(&f, &approve(&job, flags));
            let member = fs::read_to_string(f.home.join("member")).unwrap();
            let data: Value = serde_json::from_str(member.lines().last().unwrap()).unwrap();
            assert_eq!(data["to"], target);
            assert!(data.get("requested_route").is_none());
            job = next;
        }
        assert_eq!(job["state"], "done");
        assert_eq!(lead_input(&f)["requested_route"], json!([]));
        assert_eq!(job["chat"]["guests"].as_object().unwrap().len(), 3);
        // With one slot left, neither a two-invitation request nor a
        // reference to a not-yet-approved ID may reach the lead.
        fs::remove_file(f.home.join("request")).unwrap();
        denied(&f, &routed_follow_up(&job, "+claude,+claude"));
        denied(&f, &routed_follow_up(&job, "+claude,claude:sub4"));
        denied(&f, &routed_follow_up(&job, "claude:sub1,@1"));
        denied(&f, &routed_follow_up(&job, "@2"));
        assert!(!f.home.join("request").exists());

        // One slot suffices for a new helper and two more assignments to it.
        fs::write(&decision, &invite).unwrap();
        let mut review = f.call(&routed_follow_up(&job, "+claude,@1,@1"));
        for remaining in [2, 1] {
            fs::write(&decision, DELEGATE.replace("codex:2", "claude:sub4")).unwrap();
            review = f.call(&approve(&review, &["--invite"]));
            let input = lead_input(&f);
            assert_eq!(input["guest_slots"], 0);
            assert_eq!(
                input["requested_route"],
                json!(vec!["claude:sub4"; remaining])
            );
            assert_eq!(last(&review["chat"])["to"], "claude:sub4");
        }
        let done = f.call(&approve(&review, &["--invite"]));
        assert_eq!(done["state"], "done");
        assert_eq!(lead_input(&f)["remaining"], 1);
        assert_eq!(lead_input(&f)["requested_route"], json!([]));
    }

    #[test]
    fn route_returns_each_same_client_helper_with_its_reviewed_role_and_permissions() {
        let (f, team) = setup();
        let decision = f.home.join("decision");
        fs::write(&decision, INVITE).unwrap();
        let first = f.call(&["chat", &team, "pair", "--route", "+codex,+codex,@1,@2"]);
        let route = json!(["+codex", "+codex", "@1", "@2"]);
        assert_eq!(lead_input(&f)["requested_route"], route);
        fs::write(&decision, INVITE.replace("Audit", "Implement")).unwrap();
        let second = f.call(&approve(&first, &["--invite"]));
        assert_eq!(
            lead_input(&f)["requested_route"],
            json!(["+codex", "codex:sub1", "@2"])
        );
        fs::write(&decision, DELEGATE.replace("codex:2", "codex:sub1")).unwrap();
        let mut review = f.call(&approve(&second, &["--invite", "--allow-write"]));
        let targets = ["codex:sub1", "codex:sub2"];
        for (i, target) in targets.into_iter().enumerate() {
            let input = lead_input(&f);
            assert_eq!(input["requested_route"], json!(&targets[i..]));
            assert_eq!(input["remaining"], 2 - i);
            assert_eq!(input["guest_slots"], 2);
            assert_eq!(review["state"], "review");
            assert_eq!(last(&review["chat"])["to"], target);
            denied(&f, &approve(&review, &[]));
            denied(&f, &approve(&review, &["--invite", "--allow-write"]));
            if i == 0 {
                fs::write(&decision, DELEGATE.replace("codex:2", targets[1])).unwrap();
            }
            review = f.call(&approve(&review, &["--invite"]));
            let worker = member(&f);
            assert_eq!(worker["to"], target);
            assert_eq!(worker["responsibility"], ["Audit", "Implement"][i]);
            assert!(worker.get("requested_route").is_none());
            assert_eq!(
                review["chat"]["assignment_scopes"][(i + 3).to_string()],
                review["chat"]["guests"][target]
            );
        }
        assert_eq!(review["state"], "done");
        assert_eq!(review["chat"]["events"][0]["route"], route);
        assert_eq!(review["chat"]["invites"].as_object().unwrap().len(), 2);
        assert_eq!(lead_input(&f)["remaining"], 0);
        let log = fs::read_to_string(f.home.join("log")).unwrap();
        assert_eq!(log.lines().count(), 4);
        for (i, line) in log.lines().enumerate() {
            assert!(line.contains(if i % 2 == 0 {
                "--sandbox read-only"
            } else {
                "--sandbox workspace-write"
            }));
        }
    }

    #[test]
    fn route_return_binds_the_original_invitation_even_after_a_manual_reassignment() {
        let f = clients();
        let team = f.team();
        let decision = f.home.join("decision");
        fs::write(&decision, INVITE).unwrap();
        let first = f.call(&["chat", &team, "review", "--route", "+codex,claude,@1"]);
        fs::remove_file(f.home.join("report")).unwrap();
        let failed = f.failed_job(&approve(&first, &["--invite"]));
        let retry = reassign(&f, &failed, "qoder-cli");
        fs::write(f.home.join("report"), "recovered").unwrap();
        fs::write(&decision, DELEGATE.replace("codex:2", "claude")).unwrap();
        let second = f.call(&approve(&retry, &[]));
        let input = lead_input(&f);
        assert_eq!(input["remaining"], 2);
        assert_eq!(input["requested_route"], json!(["claude", "codex:sub1"]));
        fs::write(&decision, DELEGATE.replace("codex:2", "codex:sub1")).unwrap();
        let back = f.call(&approve(&second, &[]));
        assert_eq!(lead_input(&f)["requested_route"], json!(["codex:sub1"]));
        assert_eq!(last(&back["chat"])["call"], 4);
        denied(&f, &approve(&back, &[]));
        let done = f.call(&approve(&back, &["--invite"]));
        assert_eq!(member(&f)["to"], "codex:sub1");
        assert_eq!(done["state"], "done");
        assert_eq!(lead_input(&f)["remaining"], 0);
    }

    #[test]
    fn route_keeps_partial_summary_when_a_future_guest_is_removed_after_failure() {
        let (f, team) = setup();
        let decision = f.home.join("decision");
        fs::write(&decision, INVITE).unwrap();
        let first = f.call(&["chat", &team, "review", "--route", "+codex,codex:2,@1"]);
        fs::write(&decision, DELEGATE).unwrap();
        let second = f.call(&approve(&first, &["--invite"]));
        fs::remove_file(f.home.join("report")).unwrap();
        let failed = f.failed_job(&approve(&second, &[]));
        assert_eq!(failed["reassignable_call"], 2);
        let id = failed["id"].as_str().unwrap();
        let removed = f.call(&[
            "dismiss",
            id,
            "--member",
            "codex:sub1",
            "--version",
            failed["version"].as_str().unwrap(),
        ]);
        assert!(removed.get("reassignable_call").is_none());
        assert_eq!(removed["summary_missing_call"], 2);
        denied(
            &f,
            &[
                "reassign",
                id,
                "--to",
                "codex:3",
                "--version",
                removed["version"].as_str().unwrap(),
            ],
        );
        let mut partial = summarize(&removed).to_vec();
        partial.extend(["--skip-call", "2"]);
        let done = f.call(&partial);
        assert_eq!(done["summary"], "verified");
        assert_eq!(lead_input(&f)["reports"][0]["agent"], "codex:sub1");
        assert_eq!(workers(&f), 2);
    }

    #[test]
    fn route_can_finish_when_the_returning_guest_leaves_before_reassignment() {
        let (f, team) = setup();
        let decision = f.home.join("decision");
        fs::write(&decision, DELEGATE).unwrap();
        let first = f.call(&["chat", &team, "review", "--route", "codex:2,+codex,@2"]);
        fs::write(&decision, INVITE).unwrap();
        let invite = f.call(&approve(&first, &[]));
        assert_eq!(lead_input(&f)["requested_route"], json!(["+codex", "@2"]));
        fs::write(&decision, DELEGATE.replace("codex:2", "codex:sub1")).unwrap();
        let back = f.call(&approve(&invite, &["--invite"]));
        assert_eq!(lead_input(&f)["requested_route"], json!(["codex:sub1"]));
        fs::remove_file(f.home.join("report")).unwrap();
        let failed = f.failed_job(&approve(&back, &["--invite"]));
        let removed = f.call(&[
            "dismiss",
            failed["id"].as_str().unwrap(),
            "--member",
            "codex:sub1",
            "--version",
            failed["version"].as_str().unwrap(),
        ]);
        let retry = reassign(&f, &removed, "codex:3");
        fs::write(f.home.join("report"), "recovered").unwrap();
        let done = f.call(&approve(&retry, &[]));
        assert_eq!(member(&f)["to"], "codex:3");
        assert_eq!(lead_input(&f)["requested_route"], json!([]));
        assert_eq!(done["summary"], "verified");
    }

    #[test]
    fn route_return_rejects_old_helpers_new_invitations_and_unresolved_aliases() {
        let (f, team) = setup();
        let decision = f.home.join("decision");
        fs::write(&decision, INVITE).unwrap();
        let pending = f.call(&["chat", &team, "first", "--route", "+codex"]);
        let mut previous = f.call(&approve(&pending, &["--invite"]));
        for wrong in [
            DELEGATE.replace("codex:2", "codex:sub1"),
            INVITE.to_owned(),
            DELEGATE.replace("codex:2", "@1"),
        ] {
            fs::write(&decision, INVITE).unwrap();
            let fresh = f.call(&routed_follow_up(&previous, "+codex,@1"));
            assert_eq!(lead_input(&f)["requested_route"], json!(["+codex", "@1"]));
            let helper = &last(&fresh["chat"])["to"];
            assert_ne!(helper, "codex:sub1");
            fs::write(&decision, wrong).unwrap();
            previous = f.failed_job(&approve(&fresh, &["--invite"]));
            assert_eq!(lead_input(&f)["requested_route"], json!([helper]));
            assert!(previous["error"]
                .as_str()
                .unwrap()
                .contains("Routing mismatch"));
            assert_eq!(last(&previous["chat"])["type"], "stopped");
            denied(&f, &approve(&previous, &["--invite"]));
        }
        assert_eq!(workers(&f), 4);
    }

    #[test]
    fn route_rejects_invalid_requests_before_launch_and_does_not_leak_into_the_next_turn() {
        let (f, team) = setup();
        for invalid in [
            "",
            "codex",
            "codex:99",
            "claude",
            "claude:sub1",
            "+codex:2",
            "+unknown",
            "@1",
            "@2,+codex",
            "+codex,@2",
            "+codex,@0",
            "+codex,@01",
            "+codex,@+1",
            "+codex,@1,@2",
            "codex:2,@1",
            "+codex,@1,@1,@1,@1",
            "codex:2,,codex:3",
            "codex:2,codex:3,codex:4,+claude,+codex",
        ] {
            denied(&f, &["chat", &team, "test", "--route", invalid]);
        }
        denied(&f, &["chat", &team, "test", "--route", "codex:2", "--auto"]);
        denied(&f, &["plan", &team, "test", "--route", "codex:2"]);
        assert!(!f.home.join("request").exists());
        assert_eq!(f.call(&["list"])["jobs"], json!([]));

        fs::write(f.home.join("decision"), DELEGATE).unwrap();
        let pending = f.call(&["chat", &team, "first", "--route", "codex:2,+claude"]);
        let run = pending["id"].as_str().unwrap();
        fs::remove_file(f.home.join("request")).unwrap();
        denied(&f, &routed_follow_up(&pending, "codex:9"));
        let mut conflicting = routed_follow_up(&pending, "codex:3").to_vec();
        conflicting.push("--auto");
        denied(&f, &conflicting);
        assert!(!f.home.join("request").exists());
        assert_eq!(f.call(&["show", run])["version"], pending["version"]);

        // An answer or clarification may close a turn early. The next
        // ordinary user message must not resume either unfinished route.
        let fresh = f.call(&routed_follow_up(&pending, "+claude"));
        assert_eq!(fresh["state"], "done");
        assert_eq!(lead_input(&f)["requested_route"], json!(["+claude"]));
        denied(&f, &approve(&pending, &[]));
        denied(&f, &routed_follow_up(&pending, "codex:2"));
        let plain = f.call(&follow_up(&fresh));
        assert!(lead_input(&f).get("requested_route").is_none());
        let events = plain["chat"]["events"].as_array().unwrap();
        assert_eq!(
            events[events.len() - 2],
            json!({"type":"user","text":"again"})
        );
        assert!(!f.home.join("log").exists());
    }

    #[test]
    fn route_stops_wrong_targets_before_they_can_be_approved() {
        let (f, team) = setup();
        let wrong = DELEGATE.replace("codex:2", "codex:3");
        for (route, decision) in [
            ("codex:2", wrong.as_str()),
            ("codex:2", INVITE),
            ("+codex", DELEGATE),
            ("+claude", INVITE),
        ] {
            fs::write(f.home.join("decision"), decision).unwrap();
            let failed = f.failed_job(&["chat", &team, "review", "--route", route]);
            assert!(failed["error"]
                .as_str()
                .unwrap()
                .contains("Routing mismatch"));
            assert_eq!(failed["chat"]["events"].as_array().unwrap().len(), 2);
            assert_eq!(last(&failed["chat"])["type"], "stopped");
            assert!(failed.get("reassignable_call").is_none());
            assert!(failed["chat"].get("invites").is_none());
            denied(&f, &approve(&failed, &[]));
        }
        assert!(!f.home.join("log").exists());
    }

    #[test]
    fn route_is_checked_again_when_approving_a_saved_proposal() {
        let (f, team) = setup();
        let decision = f.home.join("decision");
        let reject_edit = |pending: &Value, to: &str, flags: &[&str]| {
            let run = pending["id"].as_str().unwrap();
            let path = f.home.join(format!(".turnraft/teams/{run}.run"));
            let mut saved: Value = serde_json::from_slice(&fs::read(&path).unwrap()).unwrap();
            let events = saved["chat"]["events"].as_array_mut().unwrap();
            events.last_mut().unwrap()["to"] = json!(to);
            fs::write(path, saved.to_string()).unwrap();
            // Even a fresh version cannot approve a different recipient.
            let fresh = f.call(&["show", run]);
            let out = f.cmd().args(approve(&fresh, flags)).output().unwrap();
            assert!(!out.status.success());
            assert!(String::from_utf8_lossy(&out.stderr).contains("Routing mismatch"));
        };
        fs::write(&decision, DELEGATE).unwrap();
        let pending = f.call(&["chat", &team, "review", "--route", "codex:2"]);
        reject_edit(&pending, "codex:3", &[]);
        assert!(!f.home.join("log").exists());

        fs::write(&decision, INVITE).unwrap();
        let first = f.call(&["chat", &team, "review", "--route", "+codex,+codex,@1"]);
        fs::write(&decision, INVITE).unwrap();
        let second = f.call(&approve(&first, &["--invite"]));
        fs::write(&decision, DELEGATE.replace("codex:2", "codex:sub1")).unwrap();
        let back = f.call(&approve(&second, &["--invite"]));
        reject_edit(&back, "codex:sub2", &["--invite"]);
        assert_eq!(workers(&f), 2);
    }

    #[test]
    fn route_stops_extra_assignments_but_keeps_saved_reports_for_summary() {
        let f = Fixture::new();
        let team = f.chat_team();
        fs::write(f.home.join("next"), DELEGATE).unwrap();
        let pending = f.call(&["chat", &team, "review", "--route", "codex:2"]);
        let failed = f.failed_job(&approve(&pending, &[]));
        assert!(failed["error"]
            .as_str()
            .unwrap()
            .contains("Routing mismatch"));
        assert_eq!(lead_input(&f)["requested_route"], json!([]));
        assert_eq!(failed["summary_reports"], 1);
        assert!(failed.get("summary_missing_call").is_none());
        assert!(failed.get("reassignable_call").is_none());
        fs::write(f.home.join("next"), REPLY).unwrap();
        let done = f.call(&summarize(&failed));
        assert_eq!(done["summary"], "verified");
        let material = lead_input(&f);
        assert_eq!(material["reports"][0]["agent"], "codex:2");
        assert!(material.get("requested_route").is_none());
        assert_eq!(
            fs::read_to_string(f.home.join("log"))
                .unwrap()
                .lines()
                .count(),
            4
        );
    }

    #[test]
    fn route_counts_a_manual_reassignment_against_the_budget_but_not_the_next_step() {
        let f = Fixture::new();
        let team = f.chat_team();
        // The fixture rejects the first worker and accepts codex:2.
        fs::write(
            f.home.join("decision"),
            DELEGATE.replace("codex:2", "codex:3"),
        )
        .unwrap();
        let pending = f.call(&["chat", &team, "review", "--route", "codex:3,+codex"]);
        let failed = f.failed_job(&approve(&pending, &[]));
        let review = reassign(&f, &failed, "codex:2");
        assert_eq!(last(&review["chat"])["retry_of"], 1);
        fs::write(f.home.join("next"), INVITE).unwrap();
        let invitation = f.call(&approve(&review, &[]));
        assert_eq!(invitation["state"], "review");
        assert_eq!(last(&invitation["chat"])["to"], "codex:sub1");
        let input = lead_input(&f);
        assert_eq!(input["remaining"], 2);
        assert_eq!(input["requested_route"], json!(["+codex"]));
    }

    #[test]
    fn solo_lead_invites_redispatches_and_continues_after_dismissal() {
        let f = clients();
        let team = solo(&f);
        assert_eq!(team["members"], json!([]));
        assert_eq!(team["writers"], json!([]));
        let first = f.call(&["chat", team["id"].as_str().unwrap(), "你好"]);
        assert_eq!(first["summary"], "verified");
        assert_eq!(lead_input(&f)["members"], json!([]));
        let id = first["id"].as_str().unwrap();
        let prompt = "请再邀请一位 Codex 检查实现";
        fs::write(f.home.join("decision"), INVITE).unwrap();
        let mut args = follow_up(&first);
        args[2] = prompt;
        let invite = f.call(&args);
        let turn = lead_input(&f);
        assert_eq!(last(&turn["history"])["text"], prompt);
        assert_eq!(turn["guest_slots"], 4);
        assert!(turn["invite_clients"]
            .as_array()
            .unwrap()
            .contains(&json!("codex")));
        assert_eq!(invite["state"], "review");
        assert_eq!(last(&invite["chat"])["to"], "codex:sub1");
        denied(&f, &approve(&invite, &[]));
        assert!(!f.home.join("log").exists());
        let done = f.call(&approve(&invite, &["--invite"]));
        assert_eq!(done["chat"]["guests"]["codex:sub1"]["write"], false);
        assert_eq!(lead_input(&f)["members"][0]["agent"], "codex:sub1");
        fs::write(
            f.home.join("decision"),
            DELEGATE.replace("codex:2", "codex:sub1"),
        )
        .unwrap();
        let pending = f.call(&follow_up(&done));
        assert_eq!(pending["state"], "review");
        denied(&f, &approve(&pending, &["--invite", "--allow-write"]));
        let again = f.call(&approve(&pending, &["--invite"]));
        let removed = f.call(&[
            "dismiss",
            id,
            "--member",
            "codex:sub1",
            "--version",
            again["version"].as_str().unwrap(),
        ]);
        let resumed = f.call(&follow_up(&removed));
        assert_eq!(resumed["id"], id);
        assert_eq!(resumed["summary"], "verified");
        assert_eq!(resumed["chat"]["dismissed"], json!(["codex:sub1"]));
        assert_eq!(lead_input(&f)["members"], json!([]));
        assert_eq!(lead_input(&f)["guest_slots"], 4);
        assert_eq!(f.call(&["list"])["teams"], json!([team]));
        let log = fs::read_to_string(f.home.join("log")).unwrap();
        assert_eq!(log.lines().count(), 2);
        assert!(log.lines().all(|s| s.contains("--sandbox read-only")));
    }

    #[test]
    fn switching_between_solo_and_fixed_members_requires_fresh_instructions() {
        let f = clients();
        let team = solo(&f);
        let team_id = team["id"].as_str().unwrap();
        let path = f.home.join(format!(".turnraft/teams/{team_id}.team"));
        let first = f.call(&["chat", team_id, "start"]);
        let mut group = team.clone();
        group["members"] = json!(["codex:2"]);
        group["writers"] = json!(["codex:2"]);
        fs::write(&path, group.to_string()).unwrap();
        denied(&f, &follow_up(&first));
        fs::write(f.home.join("decision"), DELEGATE).unwrap();
        let adopt = |job: &Value| {
            let mut args = follow_up(job);
            args[5] = "--use-current-team";
            f.call(&args)
        };
        let pending = adopt(&first);
        assert_eq!(pending["team"], group);
        assert_eq!(pending["state"], "review");
        fs::write(path, team.to_string()).unwrap();
        denied(&f, &approve(&pending, &[]));
        denied(&f, &follow_up(&pending));
        let resumed = adopt(&pending);
        assert_eq!(resumed["team"], team);
        assert_eq!(resumed["id"], first["id"]);
        assert_eq!(resumed["chat"]["events"][4]["type"], "stopped");
        assert_eq!(lead_input(&f)["members"], json!([]));
        assert!(!f.home.join("log").exists());
    }

    #[test]
    fn solo_requires_a_valid_lead_and_rejects_plans_before_launch() {
        let f = Fixture::new();
        let create = |lead, flag, value| {
            denied(
                &f,
                &[
                    "create",
                    "Invalid",
                    "--workspace",
                    f.project.to_str().unwrap(),
                    "--lead",
                    lead,
                    flag,
                    value,
                ],
            );
        };
        create("unknown", "--write", "unknown");
        create("codex:sub1", "--write", "codex:sub1");
        create("codex", "--write", "codex:2");
        create("codex", "--role", "claude=audit");
        assert_eq!(f.call(&["list"])["teams"], json!([]));
        let team = solo(&f);
        let id = team["id"].as_str().unwrap();
        let reject_plan = |args: &[&str]| {
            let out = f.cmd().args(args).output().unwrap();
            assert!(!out.status.success());
            assert!(String::from_utf8_lossy(&out.stderr).contains("at least one fixed member"));
        };
        reject_plan(&["plan", id, "empty"]);
        reject_plan(&["plan", id, "empty", "--auto"]);
        assert_eq!(f.call(&["list"])["jobs"], json!([]));

        // A malformed saved plan with a current version must not run the final lead either.
        let run = "56e8fbfb-0497-4197-bfeb-febb3b14a287";
        let job = json!({
            "id":run,"team":team,"state":"review","task":"empty","current":"codex",
            "created":1,"assignments":[],"results":[],"summary":"","error":""
        });
        fs::write(
            f.home.join(format!(".turnraft/teams/{run}.run")),
            job.to_string(),
        )
        .unwrap();
        let review = f.call(&["show", run]);
        reject_plan(&approve(&review, &[]));
        assert!(!f.home.join("log").exists());
        assert!(!f.home.join("request").exists());
    }

    #[test]
    fn full_team_can_admit_four_clients_but_guests_never_auto_run_or_inherit_writes() {
        let (f, team) = setup();
        let original = f.call(&["list"])["teams"].clone();
        let decision = f.home.join("decision");
        let log = || fs::read_to_string(f.home.join("log")).unwrap_or_default();
        let mut job = Value::Null;
        // Repeated calls keep the original permission and consume no guest slot.
        let calls = [
            ("codex:sub1", false, "--sandbox read-only"),
            ("codex:sub1", false, "--sandbox read-only"),
            ("claude:sub2", true, "--permission-mode acceptEdits"),
            ("claude:sub2", true, "--permission-mode acceptEdits"),
            ("qoder-cli:sub3", false, "--permission-mode dont_ask"),
            ("opencode:sub4", false, "opencode run"),
        ];
        for (i, (id, write, permission)) in calls.into_iter().enumerate() {
            let agent = id.split_once(':').unwrap().0;
            let repeat = calls[..i].iter().any(|(previous, _, _)| *previous == id);
            let request = if repeat {
                DELEGATE.replace("codex:2", id)
            } else {
                INVITE.replace("codex", agent)
            };
            fs::write(&decision, request).unwrap();
            job = if i == 0 {
                f.call(&["chat", &team, "private request", "--auto"])
            } else {
                f.call(&follow_up(&job))
            };
            let call = i + 1;
            assert_eq!(job["state"], "review");
            assert_eq!(job["chat"]["auto"], false);
            let pending = last(&job["chat"]);
            assert_eq!(pending["type"], "delegate");
            assert_eq!(pending["to"], id);
            assert_eq!(pending["call"], call);
            if repeat {
                assert!(job["chat"]["invites"][call.to_string()].is_null());
                denied(&f, &approve(&job, &["--invite", "--allow-write"]));
            } else {
                assert_eq!(
                    job["chat"]["invites"][call.to_string()],
                    json!({"agent":agent,"role":"Audit"})
                );
                assert!(job["chat"]["guests"][id].is_null());
            }
            denied(&f, &approve(&job, &[]));
            assert_eq!(log().lines().count(), i);
            let flags: &[&str] = if write && !repeat {
                &["--invite", "--allow-write"]
            } else {
                &["--invite"]
            };
            job = f.call(&approve(&job, flags));
            assert_eq!(job["state"], "done");
            assert_eq!(job["summary"], "verified");
            let scope = json!({"role":"Audit","write":write});
            assert_eq!(job["chat"]["guests"][id], scope);
            assert_eq!(job["chat"]["assignment_scopes"][call.to_string()], scope);
            let events = job["chat"]["events"].as_array().unwrap();
            let report = &events[events.len() - 2];
            assert_eq!(report["type"], "report");
            assert_eq!(report["from"], id);
            assert_eq!(report["call"], call);
            if agent != "opencode" {
                assert_eq!(report["text"], INVITE);
            }
            let prompt = fs::read_to_string(f.home.join("member")).unwrap();
            assert!(!prompt.contains("private request") && !prompt.contains("invite_clients"));
            let payload: Value = serde_json::from_str(prompt.lines().last().unwrap()).unwrap();
            assert_eq!(payload["to"], id);
            assert_eq!(payload["responsibility"], "Audit");
            let turn = lead_input(&f);
            assert_eq!(last(&turn["history"]), report);
            assert!(log().lines().last().unwrap().contains(permission));
        }
        assert_eq!(job["chat"]["guests"].as_object().unwrap().len(), 4);
        assert_eq!(f.call(&["list"])["teams"], original);
        fs::write(&decision, INVITE).unwrap();
        denied(&f, &routed_follow_up(&job, "+claude"));
        assert!(decision.exists());
        let full = f.failed_job(&follow_up(&job));
        assert!(full["error"].as_str().unwrap().contains("four subagents"));
        fs::write(&decision, DELEGATE.replace("codex:2", "codex:sub1")).unwrap();
        f.failed_job(&["chat", &team, "fresh", "--auto"]);
        assert_eq!(log().lines().count(), calls.len());
    }

    #[test]
    fn replaced_or_dismissed_invitations_cannot_reuse_approval_or_identity() {
        let (f, team) = setup();
        let set = |s: &str| fs::write(f.home.join("decision"), s).unwrap();
        set(INVITE);
        let initial = f.call(&["chat", &team, "first", "--auto"]);
        let run = initial["id"].as_str().unwrap();
        assert_eq!(last(&initial["chat"])["to"], "codex:sub1");
        set(INVITE);
        let replacement = f.call(&follow_up(&initial));
        assert_eq!(replacement["chat"]["events"][2]["type"], "stopped");
        assert_eq!(last(&replacement["chat"])["to"], "codex:sub2");
        denied(
            &f,
            &[
                "cancel",
                run,
                "--version",
                initial["version"].as_str().unwrap(),
            ],
        );
        denied(&f, &approve(&initial, &["--invite", "--allow-write"]));
        denied(&f, &approve(&replacement, &["--allow-write"]));
        assert!(!f.home.join("log").exists());
        let done = f.call(&approve(&replacement, &["--invite", "--allow-write"]));
        assert_eq!(done["chat"]["guests"]["codex:sub2"]["write"], true);
        assert_eq!(done["chat"]["assignment_scopes"]["1"]["write"], false);
        assert_eq!(done["chat"]["assignment_scopes"]["2"]["write"], true);
        denied(&f, &["member-history", run, "--call", "1"]);
        let version = done["version"].as_str().unwrap();
        let dismiss = |id| ["dismiss", run, "--member", id, "--version", version];
        denied(&f, &dismiss("codex:2"));
        let removed = f.call(&dismiss("codex:sub2"));
        assert_eq!(removed["chat"]["dismissed"], json!(["codex:sub2"]));
        assert!(removed["chat"]["guests"]["codex:sub2"].is_null());
        assert_eq!(removed["chat"]["events"], done["chat"]["events"]);
        set(&DELEGATE.replace("codex:2", "codex:sub2"));
        denied(&f, &routed_follow_up(&removed, "codex:sub2"));
        let blocked = f.failed_job(&follow_up(&removed));
        set(INVITE);
        let fresh = f.call(&follow_up(&blocked));
        assert_eq!(last(&fresh["chat"])["to"], "codex:sub3");
        f.call(&["cancel", run]);
        denied(&f, &approve(&fresh, &["--invite"]));
        let cancelled = f.call(&["show", run]);
        assert_eq!(cancelled["state"], "cancelled");
        assert!(cancelled["chat"]["guests"]["codex:sub3"].is_null());
        set(&INVITE.replace("codex", "claude"));
        let next = f.call(&follow_up(&cancelled));
        assert_eq!(last(&next["chat"])["to"], "claude:sub4");
        assert_eq!(lead_input(&f)["guest_slots"], 4);
        let log = fs::read_to_string(f.home.join("log")).unwrap();
        assert_eq!(log.lines().count(), 1);
    }

    #[test]
    fn legacy_pending_invites_keep_the_reviewed_id_but_cannot_reuse_member_access() {
        let (f, team) = setup();
        let invite = || fs::write(f.home.join("decision"), INVITE).unwrap();
        invite();
        let first = f.call(&["chat", &team, "first"]);
        let run = first["id"].as_str().unwrap();
        let path = f.home.join(format!(".turnraft/teams/{run}.run"));
        let legacy_pending = || {
            // Old releases counted admissions only, so a discarded proposal could
            // have the same number as a pending invitation on a later call.
            let mut saved: Value = serde_json::from_slice(&fs::read(&path).unwrap()).unwrap();
            let events = saved["chat"]["events"].as_array_mut().unwrap();
            events.last_mut().unwrap()["to"] = json!("codex:sub1");
            fs::write(&path, saved.to_string()).unwrap();
            f.call(&["show", run])
        };
        invite();
        f.call(&follow_up(&first));
        let pending = legacy_pending();
        let done = f.call(&approve(&pending, &["--invite"]));
        assert_eq!(done["chat"]["guests"]["codex:sub1"]["write"], false);
        assert_eq!(done["chat"]["events"][2]["type"], "stopped");
        denied(&f, &["member-history", run, "--call", "1"]);

        invite();
        let fresh = f.call(&follow_up(&done));
        assert_eq!(last(&fresh["chat"])["to"], "codex:sub2");
        denied(
            &f,
            &approve(&legacy_pending(), &["--invite", "--allow-write"]),
        );
        f.call(&["cancel", run]);
        let stopped = f.call(&["show", run]);
        let removed = f.call(&[
            "dismiss",
            run,
            "--member",
            "codex:sub1",
            "--version",
            stopped["version"].as_str().unwrap(),
        ]);
        invite();
        f.call(&follow_up(&removed));
        denied(&f, &approve(&legacy_pending(), &["--invite"]));
        assert_eq!(
            fs::read_to_string(f.home.join("log"))
                .unwrap()
                .lines()
                .count(),
            1
        );
    }

    #[test]
    fn dismiss_requires_an_idle_worker_and_preserves_interruption() {
        let (f, team) = setup();
        fs::write(f.home.join("decision"), INVITE).unwrap();
        let pending = f.call(&["chat", &team, "audit"]);
        let done = f.call(&approve(&pending, &["--invite"]));
        let id = done["id"].as_str().unwrap();
        let dir = f.home.join(".turnraft/teams");
        let path = dir.join(format!("{id}.run"));
        let mut job: Value = serde_json::from_slice(&fs::read(&path).unwrap()).unwrap();
        job["state"] = "working".into();
        job["chat"]["events"].as_array_mut().unwrap().pop();
        fs::write(path, serde_json::to_vec(&job).unwrap()).unwrap();
        let lock = fs::File::open(dir.join(format!("{id}.active"))).unwrap();
        lock.lock().unwrap();
        let live = f.call(&["show", id]);
        let dismiss = [
            "dismiss",
            id,
            "--member",
            "codex:sub1",
            "--version",
            live["version"].as_str().unwrap(),
        ];
        denied(&f, &dismiss);
        drop(lock);
        let removed = f.call(&dismiss);
        assert_eq!(removed["state"], "interrupted");
        assert_eq!(removed["chat"]["dismissed"], json!(["codex:sub1"]));
        assert_eq!(removed["chat"]["events"], job["chat"]["events"]);
    }

    #[test]
    fn malformed_invitations_and_guest_flags_on_fixed_members_are_rejected() {
        let (f, team) = setup();
        let decision = f.home.join("decision");
        for invalid in [
            INVITE.replace("codex", "codex:2"),
            INVITE.replace("codex", "codex:sub1"),
            INVITE.replace("codex", "sh"),
            INVITE.replace('}', r#","write":true}"#),
            INVITE.replace('}', r#","command":"echo unexpected"}"#),
            INVITE.replace(r#""role":"Audit","#, ""),
            INVITE.replace("Audit", "  "),
            INVITE.replace("Audit", &"审".repeat(121)),
            INVITE.replace("Inspect", " "),
            INVITE.replace("Inspect", &"a".repeat(8193)),
        ] {
            fs::write(&decision, invalid).unwrap();
            f.failed_job(&["chat", &team, "invalid", "--auto"]);
        }
        // The launcher exists, but this profile cannot be resolved safely.
        // Discovery and admission must both exclude the unavailable client.
        fs::write(&decision, INVITE.replace("codex", "claude")).unwrap();
        let out = f
            .cmd()
            .env("CLAUDE_CONFIG_DIR", "relative")
            .args(["chat", &team, "unavailable", "--auto"])
            .output()
            .unwrap();
        assert!(!out.status.success());
        let failed: Value = serde_json::from_slice(&out.stdout).unwrap();
        assert_eq!(failed["state"], "failed");
        let turn = lead_input(&f);
        assert!(!turn["invite_clients"]
            .as_array()
            .unwrap()
            .contains(&json!("claude")));
        fs::write(&decision, DELEGATE).unwrap();
        let fixed = f.call(&["chat", &team, "ordinary"]);
        denied(&f, &approve(&fixed, &["--invite"]));
        denied(&f, &approve(&fixed, &["--invite", "--allow-write"]));
        assert!(!f.home.join("log").exists());
        let done = f.call(&approve(&fixed, &[]));
        assert_eq!(done["state"], "done");
        assert!(done["chat"].get("guests").is_none());
        assert_eq!(done["chat"]["events"][2]["text"], INVITE);
    }

    #[test]
    fn declined_invitation_allows_partial_summary_without_admitting_the_guest() {
        let f = Fixture::new();
        let team = f.chat_team();
        let next = f.home.join("next");
        fs::write(&next, INVITE).unwrap();
        let pending = f.call(&["chat", &team, "Check both", "--auto"]);
        let id = pending["id"].as_str().unwrap();
        assert_eq!(pending["state"], "review");
        assert_eq!(last(&pending["chat"])["to"], "codex:sub1");
        assert!(pending.get("summary_reports").is_none());
        f.call(&["cancel", id]);
        let cancelled = f.call(&["show", id]);
        let verify = |job: &Value| {
            assert_eq!(job["summary_reports"], 1);
            assert_eq!(job["summary_missing_call"], 2);
            assert!(job.get("reassignable_call").is_none());
            assert!(job["chat"].get("guests").is_none());
            let version = job["version"].as_str().unwrap();
            denied(
                &f,
                &["reassign", id, "--to", "codex:2", "--version", version],
            );
            denied(&f, &approve(job, &["--invite", "--allow-write"]));
            denied(&f, &["member-history", id, "--call", "2"]);
            denied(
                &f,
                &[
                    "member-say",
                    id,
                    "--call",
                    "2",
                    "private",
                    "--version",
                    &"a".repeat(64),
                ],
            );
            denied(&f, &summarize(job));
        };
        verify(&cancelled);
        let calls = || {
            fs::read_to_string(f.home.join("log"))
                .unwrap()
                .lines()
                .count()
        };
        assert_eq!(calls(), 3);

        // Only the invitation for this call can account for the missing
        // member. Other unknown recipients cannot be summarized.
        let path = f.home.join(".turnraft/teams").join(format!("{id}.run"));
        let original = fs::read(&path).unwrap();
        let mut invalid: Value = serde_json::from_slice(&original).unwrap();
        invalid["chat"]["invites"]["2"]["agent"] = json!("claude");
        fs::write(&path, invalid.to_string()).unwrap();
        assert!(f.call(&["show", id]).get("summary_reports").is_none());
        fs::write(&path, original).unwrap();

        // The lead cannot use summary recovery to renew the invitation.
        let mut args = summarize(&cancelled).to_vec();
        args.extend(["--skip-call", "2"]);
        let refused = f.failed_job(&args);
        verify(&refused);
        assert_eq!(calls(), 4);
        fs::write(&next, REPLY).unwrap();
        let mut retry = summarize(&refused).to_vec();
        retry.extend(["--skip-call", "2"]);
        let done = f.call(&retry);
        assert_eq!(last(&done["chat"])["skipped_call"], 2);
        assert!(done["chat"].get("guests").is_none());
        let material = lead_input(&f);
        assert_eq!(material["reports"].as_array().unwrap().len(), 1);
        assert_eq!(material["reports"][0]["call"], 1);
        assert_eq!(
            material["unreported"],
            json!({"agent":"codex:sub1","task":"Inspect","call":2})
        );
        assert_eq!(calls(), 5);
    }
}
