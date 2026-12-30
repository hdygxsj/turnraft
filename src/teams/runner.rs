//! Non-interactive client adapters. Only fixed binaries and flags are executable.
//! A task, including any text supplied by a model, is always standard input.
use super::*;
mod opencode;
pub(super) use crate::interrupt::stopped;
use std::{
    ffi::OsString,
    io::{Seek, Write},
    process::{Command, Stdio},
    sync::Mutex,
    thread,
    time::{Duration, Instant},
};

pub(super) const CLIENTS: [(&str, &str); 4] = [
    ("codex", "codex"),
    ("claude", "claude"),
    ("qoder-cli", "qodercli"),
    ("opencode", "opencode"),
];

pub(super) fn supports_client(agent: &str) -> bool {
    CLIENTS.iter().any(|(key, _)| *key == agent)
}

// Instance IDs are routing keys, never command names or CLI arguments.
pub(super) fn client(id: &str) -> Result<&str> {
    let Some((agent, suffix)) = id.split_once(':') else {
        return Ok(id);
    };
    ensure!(
        matches!(suffix, "2" | "3" | "4"),
        "Use an instance ID such as codex:2"
    );
    Ok(agent)
}

pub(crate) fn locate(agent: &str) -> Result<(PathBuf, OsString)> {
    // Native commands can start in a different workspace than Turnraft.
    // Do not let relative home overrides select a different client profile.
    let variables: &[&str] = match agent {
        "codex" => &["CODEX_HOME"],
        "claude" => &["CLAUDE_CONFIG_DIR"],
        "qoder-cli" => &["QODER_CONFIG_DIR"],
        "opencode" => &["OPENCODE_CONFIG_DIR", "OPENCODE_CONFIG"],
        _ => &[],
    };
    for name in variables {
        ensure!(
            std::env::var_os(name).is_none_or(|v| v.is_empty() || Path::new(&v).is_absolute()),
            "Set {name} to an absolute path and restart Turnraft"
        );
    }
    find_client(agent)
}

fn find_client(agent: &str) -> Result<(PathBuf, OsString)> {
    let (_, name) = CLIENTS
        .iter()
        .find(|(key, _)| *key == agent)
        .context("Unknown agent")?;
    let search = crate::executables::Search::teams();
    let launcher = search
        .find(name)
        .ok()
        .with_context(|| format!("{name} was not found in PATH"))?;
    let path = search.path(&launcher)?;
    Ok((launcher.bin, path))
}
pub(crate) fn cli_available(agent: &str) -> Option<bool> {
    supports_client(agent).then(|| find_client(agent).is_ok())
}

pub(super) fn clients() -> Value {
    Value::Array(
        CLIENTS
            .iter()
            .map(|(agent, _)| json!({"agent":agent,"path":locate(agent).ok().map(|p|p.0)}))
            .collect(),
    )
}
pub(super) fn invitation_clients() -> Vec<&'static str> {
    CLIENTS
        .iter()
        .filter_map(|(agent, _)| locate(agent).ok().map(|_| *agent))
        .collect()
}
pub(super) fn check(agent: &str) -> Result<()> {
    locate(client(agent)?).map(|_| ())
}

pub(super) fn tool_args(agent: &str, write: bool) -> [&'static str; 5] {
    [
        "--strict-mcp-config",
        "--tools",
        if write {
            "Read,Glob,Grep,Edit,Write"
        } else {
            "Read,Glob,Grep"
        },
        "--permission-mode",
        match (agent, write) {
            ("claude", true) => "acceptEdits",
            ("claude", false) => "dontAsk",
            (_, true) => "accept_edits",
            (_, false) => "dont_ask",
        },
    ]
}

fn base(exe: &Path, path: &OsString) -> Command {
    let mut c = Command::new(exe);
    c.env("PATH", path).env("NO_COLOR", "1");
    #[cfg(unix)]
    {
        use std::os::unix::process::CommandExt;
        c.process_group(0);
    }
    c
}

fn command(agent: &str, write: bool, workspace: &Path, stop: &Path) -> Result<Command> {
    let (exe, path) = locate(agent)?;
    let mut c = base(&exe, &path);
    match agent {
        "codex" => {
            c.args([
                "exec",
                "--color",
                "never",
                "--skip-git-repo-check",
                "--sandbox",
                if write {
                    "workspace-write"
                } else {
                    "read-only"
                },
                "-",
            ]);
        }
        "claude" | "qoder-cli" => {
            c.args(["--print", "--output-format", "text"])
                .args(tool_args(agent, write));
        }
        "opencode" => {
            let inline = std::env::var_os("OPENCODE_CONFIG_CONTENT").unwrap_or_default();
            let settings =
                opencode::settings(inline.to_str().context("Invalid OPENCODE_CONFIG_CONTENT")?)?;
            let mut probe = base(&exe, &path);
            probe.arg("--version");
            let version = run(probe, agent, workspace, stop, None, false)?;
            opencode::configure(&mut c, &version, write, settings)?;
        }
        _ => bail!("Unknown client"),
    }
    Ok(c)
}

static CHILDREN: Mutex<Vec<u32>> = Mutex::new(Vec::new());
fn kill_group(pid: u32) -> bool {
    #[cfg(unix)]
    // SAFETY: the child creates a private process group whose ID is its own PID.
    unsafe {
        libc::kill(-(pid as i32), libc::SIGKILL) == 0
    }
    #[cfg(not(unix))]
    {
        let _ = pid;
        false
    }
}
pub fn shutdown() {
    crate::interrupt::request_stop();
    for &id in CHILDREN.lock().unwrap().iter() {
        kill_group(id);
    }
}

pub(super) struct Reply {
    pub text: String,
    pub session: Option<String>,
    pub settings: Option<String>,
}
fn answer(agent: &str, raw: String) -> Result<Reply> {
    let (text, session) = if agent == "opencode" {
        opencode::answer(&raw)?
    } else {
        (raw, None)
    };
    ensure!(!text.trim().is_empty(), "{agent} returned no answer");
    ensure!(text.len() <= 96 * 1024, "{agent} answer exceeded 96 KiB");
    Ok(Reply {
        text: text.trim().to_string(),
        session,
        settings: None,
    })
}

pub(super) fn invoke(
    agent: &str,
    write: bool,
    workspace: &Path,
    prompt: &str,
    stop: &Path,
) -> Result<String> {
    Ok(invoke_session(agent, write, workspace, prompt, stop, None)?.text)
}

pub(super) fn invoke_session(
    agent: &str,
    write: bool,
    workspace: &Path,
    prompt: &str,
    stop: &Path,
    session: Option<Uuid>,
) -> Result<Reply> {
    ensure!(!stop.exists(), "Cancelled");
    let agent = client(agent)?;
    let mut cmd = command(agent, write, workspace, stop)?;
    if agent == "opencode" {
        cmd.args(["--title", "Turnraft"]);
    }
    if let Some(id) = session {
        ensure!(agent == "claude", "Unexpected member session");
        cmd.arg("--session-id").arg(id.to_string());
    }
    // Capture the configuration actually present at launch, after the
    // version probe. Browsing a stored thread never runs the executable.
    let settings = if agent == "opencode" {
        let v2 = cmd.get_args().any(|arg| arg == "--standalone");
        crate::config::opencode_review::Review::capture(workspace, v2)
            .ok()
            .map(|r| r.stamp)
    } else {
        None
    };
    let raw = run(cmd, agent, workspace, stop, Some(prompt), session.is_some())?;
    let mut reply = answer(agent, raw)?;
    reply.settings = settings;
    Ok(reply)
}

// Only a confirmed process group stop can establish a local interruption
// boundary. An exit code, a stale busy flag or a missing reply cannot.
#[derive(Debug)]
pub(super) struct StoppedMember(pub String);
impl std::fmt::Display for StoppedMember {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.write_str("Cancelled OpenCode follow-up. Check history before continuing.")
    }
}
impl std::error::Error for StoppedMember {}

pub(super) fn resume_claude(
    workspace: &Path,
    write: bool,
    id: &str,
    prompt: &str,
    stop: &Path,
    verify: impl FnOnce() -> Result<()>,
) -> Result<String> {
    let (exe, path) = locate("claude")?;
    let mut cmd = base(&exe, &path);
    cmd.args([
        "--print",
        "--output-format",
        "json",
        "--disable-slash-commands",
    ])
    .args(tool_args("claude", write))
    .args(["--resume", id]);
    verify()?;
    let raw = run(cmd, "claude", workspace, stop, Some(prompt), true)?;
    let result: Value =
        serde_json::from_str(&raw).map_err(|_| anyhow::anyhow!("Invalid Claude Code response"))?;
    ensure!(
        result["type"] == "result"
            && result["subtype"] == "success"
            && result["is_error"] == false
            && result["session_id"] == id,
        "Claude Code follow-up not verified"
    );
    Ok(answer(
        "claude",
        result["result"]
            .as_str()
            .context("Missing Claude Code reply")?
            .to_owned(),
    )?
    .text)
}

pub(super) fn resume_opencode(
    workspace: &Path,
    write: bool,
    id: &str,
    prompt: &str,
    stop: &Path,
    verify: impl FnOnce(bool) -> Result<()>,
) -> Result<String> {
    let mut cmd = command("opencode", write, workspace, stop)?;
    // v2 can create a new session for an unknown ID. Check the database
    // and the selected CLI generation again after the version probe.
    verify(cmd.get_args().any(|arg| arg == "--standalone"))?;
    cmd.args(["--session", id]);
    let raw = run(cmd, "opencode", workspace, stop, Some(prompt), false)?;
    let reply = answer("opencode", raw)?;
    ensure!(
        reply.session.as_deref() == Some(id),
        "OpenCode session changed"
    );
    Ok(reply.text)
}

// Keep the version check under the same cancellation and process-group
// supervision as a real task, but give it neither task input nor a long timeout.
fn run(
    mut cmd: Command,
    agent: &str,
    workspace: &Path,
    stop: &Path,
    prompt: Option<&str>,
    flush: bool,
) -> Result<String> {
    ensure!(!stop.exists(), "Cancelled");
    let probe = prompt.is_none();
    let (seconds, max_bytes) = if probe {
        (10, 64 * 1024)
    } else {
        (900, 16 * 1024 * 1024)
    };
    let stdin = if let Some(prompt) = prompt {
        let mut input = tempfile::tempfile()?;
        input.write_all(prompt.as_bytes())?;
        input.rewind()?;
        Stdio::from(input)
    } else {
        Stdio::null()
    };
    let mut out = tempfile::tempfile()?;
    let mut err = tempfile::tempfile()?;
    ensure!(
        workspace.canonicalize()? == workspace,
        "Workspace changed during the run"
    );
    cmd.current_dir(workspace)
        .stdin(stdin)
        .stdout(out.try_clone()?)
        .stderr(err.try_clone()?);
    let member_role = (agent == "opencode" && cmd.get_args().any(|a| a == "--session"))
        .then(|| {
            cmd.get_args()
                .skip_while(|a| *a != "--agent")
                .nth(1)?
                .to_str()
                .map(str::to_owned)
        })
        .flatten();
    let mut child = {
        let mut ids = CHILDREN.lock().unwrap();
        ensure!(!stopped(), "Closing");
        let child = cmd
            .spawn()
            .with_context(|| format!("Cannot start {agent}"))?;
        ids.push(child.id());
        child
    };
    let started = Instant::now();
    let wait = (|| -> Result<_> {
        loop {
            if stop.exists() || stopped() {
                #[cfg(unix)]
                if flush {
                    // Claude buffers its transcript. Give just this member a
                    // bounded chance to flush on Ctrl+C. Keep the leader
                    // unreaped until group cleanup so its PID cannot be reused.
                    // SAFETY: base() creates a private process group.
                    let sent = unsafe { libc::kill(-(child.id() as i32), libc::SIGINT) };
                    if sent == 0 {
                        thread::sleep(Duration::from_millis(750));
                    }
                }
                bail!("Cancelled");
            }
            ensure!(
                started.elapsed() < Duration::from_secs(seconds),
                "{agent} timed out"
            );
            ensure!(
                out.metadata()?.len() + err.metadata()?.len() <= max_bytes,
                "Excessive client output"
            );
            if let Some(status) = child.try_wait()? {
                return Ok(status);
            }
            thread::sleep(Duration::from_millis(120));
        }
    })();
    let mut ids = CHILDREN.lock().unwrap();
    ids.retain(|id| *id != child.id());
    if wait.is_err() {
        let signalled = kill_group(child.id());
        let _ = child.kill();
        let reaped = child.wait().is_ok();
        if signalled && reaped && (stop.exists() || stopped()) {
            if let Some(role) = member_role {
                return Err(StoppedMember(role).into());
            }
        }
    }
    drop(ids);
    let status = wait?;
    ensure!(
        out.metadata()?.len() + err.metadata()?.len() <= max_bytes,
        "Excessive client output"
    );
    if !status.success() {
        ensure!(!probe, "OpenCode version check failed");
        if agent == "claude" && cmd.get_args().any(|arg| arg == "--resume") {
            bail!("Claude Code follow-up failed ({status}). Check the member history before retrying.");
        }
        if agent == "opencode" {
            // A non-zero exit can dump request data, tool results or inline
            // configuration. Do not persist raw diagnostics in team history.
            bail!("OpenCode failed ({status}). Check the model, provider and workspace settings.");
        }
        err.rewind()?;
        let mut message = vec![];
        err.take(4096).read_to_end(&mut message)?;
        if message.iter().all(u8::is_ascii_whitespace) {
            out.rewind()?;
            out.take(4096).read_to_end(&mut message)?;
        }
        bail!(
            "{agent} ({status}) {}",
            crate::desk::redact(&String::from_utf8_lossy(&message))
        );
    }
    out.rewind()?;
    let mut raw = String::new();
    out.take(max_bytes).read_to_string(&mut raw)?;
    Ok(raw)
}

// Each native lead or member has an independent stdio connection. Never retry a turn/start:
// a disconnected client may already have started a paid request.
pub(super) struct CodexServer {
    pub(super) temporary_endpoint: Option<String>,
    child: std::process::Child,
    input: Option<std::process::ChildStdin>,
    output: std::sync::mpsc::Receiver<Value>,
    sequence: u32,
    stop: Option<PathBuf>,
    deadline: Instant,
}

#[derive(Clone, Copy)]
enum Wait {
    Normal,
    StartingTurn,
    Interrupting,
}

impl Drop for CodexServer {
    fn drop(&mut self) {
        self.input.take();
        CHILDREN.lock().unwrap().retain(|id| *id != self.child.id());
        for _ in 0..20 {
            if self.child.try_wait().ok().flatten().is_some() {
                return;
            }
            thread::sleep(Duration::from_millis(10));
        }
        kill_group(self.child.id());
        let _ = self.child.kill();
        let _ = self.child.wait();
    }
}

impl CodexServer {
    pub(super) fn launch(home: &Path, cwd: &Path, stop: Option<&Path>) -> Result<Self> {
        use std::io::{BufRead, BufReader};
        let (exe, path) = locate("codex")?;
        let mut cmd = Command::new(exe);
        cmd.arg("app-server")
            .env("PATH", path)
            .env("CODEX_HOME", home)
            .current_dir(cwd)
            .stdin(Stdio::piped())
            .stdout(Stdio::piped())
            .stderr(Stdio::null());
        #[cfg(unix)]
        {
            use std::os::unix::process::CommandExt;
            cmd.process_group(0);
        }
        let mut child = {
            let mut ids = CHILDREN.lock().unwrap();
            ensure!(!stopped(), "Closing");
            let child = cmd.spawn()?;
            ids.push(child.id());
            child
        };
        let input = child.stdin.take();
        let output = child.stdout.take().unwrap();
        let (tx, rx) = std::sync::mpsc::sync_channel(32);
        thread::spawn(move || {
            let mut reader = BufReader::new(output);
            loop {
                let mut line = Vec::new();
                if !matches!((&mut reader).take(16*1024*1024).read_until(b'\n', &mut line),Ok(n) if n>0)
                    || !line.ends_with(b"\n")
                {
                    break;
                }
                let Ok(msg) = serde_json::from_slice::<Value>(&line) else {
                    break;
                };
                if tx.send(msg).is_err() {
                    break;
                }
            }
        });
        let mut server = Self {
            temporary_endpoint: None,
            child,
            input,
            output: rx,
            sequence: 0,
            stop: stop.map(Path::to_owned),
            deadline: Instant::now() + Duration::from_secs(if stop.is_some() { 30 } else { 8 }),
        };
        server.rpc("initialize",json!({"clientInfo":{"name":"turnraft","version":env!("CARGO_PKG_VERSION")},"capabilities":{"experimentalApi":true}}))?;
        Ok(server)
    }
    // A large index check can span many pages. Keep the per-request limit
    // independent from the existing turn and cancellation deadlines.
    pub(super) fn index_rpc(&mut self, method: &str, params: Value) -> Result<Value> {
        // Do not renew an already expired deadline for each remaining ID.
        self.check()?;
        self.deadline = Instant::now() + Duration::from_secs(8);
        self.rpc(method, params)
    }
    fn write(&mut self, message: Value) -> Result<()> {
        writeln!(
            self.input.as_mut().context("Codex disconnected")?,
            "{message}"
        )?;
        Ok(())
    }
    fn cancelled(&self) -> bool {
        stopped() || self.stop.as_ref().is_some_and(|p| p.exists())
    }
    pub(super) fn check(&self) -> Result<()> {
        ensure!(!self.cancelled(), "Cancelled");
        ensure!(Instant::now() < self.deadline, "Codex timed out");
        Ok(())
    }
    fn next(&mut self, wait: Wait) -> Result<Value> {
        use std::sync::mpsc::RecvTimeoutError;
        loop {
            match wait {
                Wait::Normal => self.check()?,
                Wait::StartingTurn if self.cancelled() => {
                    // A sent request may already be running. Get its ID so we
                    // can interrupt that turn, never another writer's turn.
                    let now = Instant::now();
                    self.deadline = self.deadline.min(now + Duration::from_secs(2));
                    ensure!(now < self.deadline, "Cancelled");
                }
                _ => ensure!(Instant::now() < self.deadline, "Codex timed out"),
            }
            match self.output.recv_timeout(Duration::from_millis(100)) {
                Err(RecvTimeoutError::Timeout) => continue,
                Err(_) => bail!("Codex app-server disconnected"),
                Ok(msg) if msg.get("method").is_some() && msg.get("id").is_some() => {
                    // Do not grant additional approvals or external tool requests.
                    self.write(json!({"id":msg["id"],"error":{"code":-32601,"message":"Unavailable in Turnraft"}}))?;
                }
                Ok(msg) => return Ok(msg),
            }
        }
    }
    pub(super) fn rpc(&mut self, method: &str, params: Value) -> Result<Value> {
        // The lead may be idle for the entire member run. Its next route
        // check needs its own deadline, independent of startup or turn time.
        // Index probes use their shorter budget and never renew it here.
        if self.stop.is_some() && matches!(method, "config/read" | "turn/start") {
            self.deadline = Instant::now() + Duration::from_secs(30);
        }
        let wait = if method == "turn/start" {
            Wait::StartingTurn
        } else {
            Wait::Normal
        };
        self.check()?;
        self.sequence += 1;
        self.write(json!({"id":self.sequence,"method":method,"params":params}))?;
        loop {
            let mut msg = self.next(wait)?;
            if msg["id"] != self.sequence {
                continue;
            }
            if let Some(err) = msg.get("error") {
                if method == "thread/resume" && err["data"]["type"] == "modelProviderNotConfigured"
                {
                    bail!("Codex thread provider unavailable. Restore its configuration before continuing.");
                }
                if self.temporary_endpoint.is_some() {
                    bail!("Codex rejected the temporary profile request");
                }
                bail!(
                    "Codex {method}: {}",
                    crate::desk::redact(err["message"].as_str().unwrap_or("Request rejected"))
                );
            }
            return Ok(msg["result"].take());
        }
    }
    // The interrupt RPC acknowledgement doesn't mean the rollout is flushed.
    // Give the matching completion event a bounded grace period before Drop.
    pub(super) fn interrupt(&mut self, id: Uuid, turn: &str) {
        self.sequence += 1;
        let params = json!({"threadId":id,"turnId":turn});
        if self
            .write(json!({"id": self.sequence, "method":"turn/interrupt", "params":params}))
            .is_err()
        {
            return;
        }
        self.deadline = Instant::now() + Duration::from_secs(2);
        let thread_id = id.to_string();
        while let Ok(msg) = self.next(Wait::Interrupting) {
            if msg["method"] == "turn/completed"
                && msg["params"]["threadId"] == thread_id
                && msg["params"]["turn"]["id"] == turn
            {
                break;
            }
        }
    }

    pub(super) fn finish(&mut self, id: Uuid, turn: &str) -> Result<String> {
        self.deadline = Instant::now() + Duration::from_secs(900);
        let thread_id = id.to_string();
        let mut answer = None;
        loop {
            let m = match self.next(Wait::Normal) {
                Ok(v) => v,
                Err(e) => {
                    self.interrupt(id, turn);
                    return Err(e);
                }
            };
            let p = &m["params"];
            if p["threadId"] != thread_id {
                continue;
            }
            match m["method"].as_str() {
                Some("item/completed")
                    if p["turnId"] == turn
                        && p["item"]["type"] == "agentMessage"
                        && p["item"]["phase"] != "commentary" =>
                {
                    answer = p["item"]["text"].as_str().map(str::to_owned);
                }
                Some("turn/completed") if p["turn"]["id"] == turn => {
                    let t = &p["turn"];
                    if self.temporary_endpoint.is_some() && t["status"] != "completed" {
                        bail!("Codex could not complete the turn with this temporary profile");
                    }
                    ensure!(
                        t["status"] == "completed",
                        "Codex: {}",
                        crate::desk::redact(
                            t["error"]["message"].as_str().unwrap_or("Turn interrupted")
                        )
                    );
                    let text = t["items"]
                        .as_array()
                        .and_then(|items| {
                            items.iter().rev().find(|item| {
                                item["type"] == "agentMessage" && item["phase"] != "commentary"
                            })
                        })
                        .and_then(|i| i["text"].as_str())
                        .or(answer.as_deref())
                        .context("Codex returned no final reply")?;
                    ensure!(
                        !text.trim().is_empty() && text.len() <= 96 * 1024,
                        "Empty or oversized Codex reply"
                    );
                    return Ok(text.trim().to_string());
                }
                _ => {}
            }
        }
    }
}

pub(super) fn index_codex(home: &Path, id: Uuid) -> Result<()> {
    let mut server = CodexServer::launch(home, home, None)?;
    let reply = server.rpc("thread/read", json!({"threadId":id,"includeTurns":false}))?;
    ensure!(
        reply["thread"]["id"] == id.to_string(),
        "Codex could not find the session"
    );
    Ok(())
}
