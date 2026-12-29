//! Read later turns from a single recorded member thread on explicit request.
//! Never add them to Conversation, the lead version, or the bridge context.
use super::{bridge::Event, *};
use crate::{open_transcript, scan::check_directories, Library};
use std::{
    collections::{HashSet, VecDeque},
    io::{BufRead, BufReader},
};

mod claude;
mod opencode;
mod send;
pub(super) use claude::bind_claude;
pub(super) use opencode::bind_opencode;

const PAGE: usize = 10;
const MAX_TEXT: usize = 128 * 1024;
const UNAVAILABLE: &str = "Native member thread unavailable or archived";
const CHANGED: &str = "Codex member thread changed. Check the original in Codex.";

#[derive(Serialize)]
struct Turn {
    number: usize,
    messages: Vec<Value>,
    aborted: bool,
    omitted: usize,
}

// Keep the comparison separate from the lead version and the native
// assignment fingerprint. Older jobs have no baseline and require review.
fn destination_file(job: &Job, call: usize) -> Result<PathBuf> {
    file(&job.id, &format!("member-{call}.destination"))
}

impl Job {
    pub(super) fn member_history(&self, call: usize, before: Option<usize>) -> Result<Value> {
        let chat = self.chat.as_ref().context("Not a conversation")?;
        let (member, task) = chat
            .events
            .iter()
            .find_map(|event| match event {
                Event::Delegate {
                    call: n, to, task, ..
                } if *n == call => Some((to, task)),
                _ => None,
            })
            .context("No assignment for this call")?;
        ensure!(
            chat.events
                .iter()
                .filter(|event| matches!(event,Event::Delegate{call:n,..} if *n==call))
                .count()
                == 1,
            "Ambiguous assignment"
        );
        let origin = chat.member_turns.get(&call).map(String::as_str);
        if let Some(link) = chat.opencode_threads.get(&call) {
            ensure!(
                member.split(':').next() == Some("opencode")
                    && !chat.codex_threads.contains_key(&call)
                    && !chat.claude_threads.contains_key(&call)
                    && chat
                        .opencode_threads
                        .values()
                        .filter(|item| item.id == link.id)
                        .count()
                        == 1,
                "Ambiguous OpenCode member thread"
            );
            return opencode::history(
                self,
                call,
                member,
                link,
                origin.context("Missing assignment fingerprint")?,
                before,
            );
        }
        let (id, page) = match (
            member.split(':').next(),
            chat.codex_threads.get(&call),
            chat.claude_threads.get(&call),
        ) {
            (Some("codex"), Some(&id), None) => {
                ensure!(
                    !id.is_nil()
                        && self.codex.as_ref().is_none_or(|lead| lead.id != id)
                        && chat
                            .codex_threads
                            .values()
                            .filter(|&&value| value == id)
                            .count()
                            == 1,
                    "Ambiguous Codex member thread"
                );
                let (file, meta, _) = open_member("codex", id)?;
                (
                    id,
                    read_page(&file, &meta, &self.team.workspace, id, origin, task, before)?,
                )
            }
            (Some("claude"), None, Some(link)) => {
                ensure!(
                    !link.id.is_nil()
                        && chat
                            .claude_threads
                            .values()
                            .filter(|m| m.id == link.id)
                            .count()
                            == 1,
                    "Ambiguous Claude Code member thread"
                );
                return claude::history(
                    self,
                    call,
                    member,
                    link,
                    origin.context("Missing assignment fingerprint")?,
                    before,
                );
            }
            _ => bail!("No native member session for this call"),
        };
        Ok(json!({
            "call": call,
            "member": member,
            "thread_id": id,
            "turns": page.turns,
            "total": page.total,
            "before": page.turns.front().map(|t|t.number).filter(|&n| n>1),
            "busy": page.busy,
        }))
    }
}

/// Recheck the reviewed target and the current roster before launching Terminal.
/// Only locally resolved paths and fixed flags become arguments.
pub fn claude_resume(
    run: &str,
    call: usize,
    session: &str,
    workspace: &Path,
    write: bool,
) -> Result<Vec<String>> {
    let job = read_job(run)?;
    ensure!(
        job.team.workspace == workspace
            && workspace.is_absolute()
            && workspace.is_dir()
            && workspace.parent().is_some()
            && workspace.canonicalize()? == workspace,
        "Workspace changed"
    );
    let workspace = job.team.workspace.as_path();
    let _guard = lock(workspace)?;
    let current = read_team(&job.team.id)?;
    let link = job
        .chat
        .as_ref()
        .and_then(|c| c.claude_threads.get(&call))
        .context("Missing Claude Code assignment")?;
    ensure!(
        link.id.to_string() == session && link.write == write,
        "Member session or permissions changed"
    );
    let page = job.member_history(call, Some(1))?;
    ensure!(page["busy"] == false, "Claude Code session may be active");
    let member = page["member"]
        .as_str()
        .context("Missing member")?
        .to_owned();
    ensure!(
        current.workspace == workspace
            && current.members.contains(&member)
            && (!write || current.writers.contains(&member)),
        "Team or permissions changed"
    );
    let library = Library::local()?;
    let config = library.session_home("claude")?;
    ensure!(config.is_absolute(), "Invalid configuration directory");
    let exe = runner::locate("claude")?.0;
    let mut args = Vec::new();
    for p in [workspace, config, &exe] {
        let path = p.to_str().context("Invalid path")?;
        ensure!(!path.chars().any(char::is_control), "Invalid path");
        args.push(path.to_owned());
    }
    args.extend(runner::tool_args("claude", write).map(str::to_owned));
    args.extend(["--resume".into(), link.id.to_string()]);
    Ok(args)
}

fn open_member(agent: &str, id: Uuid) -> Result<(File, fs::Metadata, PathBuf)> {
    let lib = Library::local()?;
    let key = format!("{agent}:{id}");
    let mut files = lib
        .sources_for(Some(agent))
        .0
        .into_iter()
        .filter(|f| f.key == key);
    let source = files.next().context(UNAVAILABLE)?;
    ensure!(files.next().is_none(), "Ambiguous member thread");
    check_directories(&source.path, lib.session_home(agent)?)?;
    let (file, meta) = open_transcript(&source.path).context(UNAVAILABLE)?;
    ensure!(
        meta.len() <= 256 * 1024 * 1024,
        "Member session exceeds 256 MiB"
    );
    Ok((file, meta, source.path))
}

#[derive(Default)]
struct Page {
    turns: VecDeque<Turn>,
    busy: bool,
    total: usize,
}

impl Page {
    fn include(&mut self, turn: Turn, before: Option<usize>) {
        if before.is_some_and(|end| turn.number >= end) {
            return;
        }
        if self.turns.len() == PAGE {
            self.turns.pop_front();
        }
        self.turns.push_back(turn);
    }
}

fn read_page(
    file: &File,
    meta: &fs::Metadata,
    workspace: &Path,
    id: Uuid,
    assigned: Option<&str>,
    task: &str,
    before: Option<usize>,
) -> Result<Page> {
    let mut reader = BufReader::new(file.take(meta.len()));
    let mut line = String::new();
    let mut started = HashSet::new();
    let mut current = None;
    let mut first_user = false;
    let mut origin_complete = false;
    let mut header = false;
    let mut partial = false;
    let mut page = Page::default();
    let mut bytes = 0;
    let mut turn = Turn::new(0);
    loop {
        line.clear();
        if reader.read_line(&mut line)? == 0 {
            break;
        }
        if !line.ends_with('\n') {
            partial = true;
            break;
        }
        let row: Value = serde_json::from_str(&line).context(CHANGED)?;
        let p = &row["payload"];
        if !header {
            ensure!(
                row["type"] == "session_meta"
                    && p["id"] == id.to_string()
                    && p["cwd"] == json!(workspace),
                CHANGED
            );
            header = true;
            continue;
        }
        ensure!(row["type"] != "session_meta", CHANGED);
        if row["type"] == "turn_context" && p.get("cwd").is_some() {
            ensure!(p["cwd"] == json!(workspace), CHANGED);
        }
        if row["type"] != "event_msg" {
            continue;
        }
        match p["type"].as_str() {
            Some("thread_rolled_back") => bail!(CHANGED),
            Some("task_started") => {
                let tid = p["turn_id"]
                    .as_str()
                    .filter(|s| !s.is_empty())
                    .context(CHANGED)?;
                ensure!(current.is_none() && started.insert(tid.to_owned()), CHANGED);
                if !origin_complete {
                    ensure!(assigned.is_none_or(|expected| expected == tid), CHANGED);
                }
                current = Some(tid.to_owned());
                turn = Turn::new(page.total + 1);
                bytes = 0;
            }
            Some(kind @ ("task_complete" | "turn_aborted")) => {
                let tid = current.take().context(CHANGED)?;
                ensure!(p["turn_id"] == tid, CHANGED);
                if !origin_complete {
                    // Legacy jobs lack a turn ID. Only accept the exact first user task.
                    ensure!(assigned.is_some() || first_user, CHANGED);
                    origin_complete = true;
                    continue;
                }
                page.total += 1;
                turn.aborted = kind == "turn_aborted";
                page.include(turn, before);
                turn = Turn::new(0);
            }
            Some(kind @ ("user_message" | "agent_message")) if current.is_some() => {
                if kind == "agent_message"
                    && !matches!(p["phase"].as_str(), None | Some("final_answer"))
                {
                    continue;
                }
                let Some(text) = p["message"].as_str().filter(|s| !s.is_empty()) else {
                    continue;
                };
                if !origin_complete {
                    if kind == "user_message" && !first_user {
                        ensure!(assigned.is_some() || text == task, CHANGED);
                        first_user = true;
                    }
                    continue;
                }
                if before.is_some_and(|end| turn.number >= end) {
                    continue;
                }
                if bytes + text.len() > MAX_TEXT || turn.messages.len() >= 128 {
                    turn.omitted += 1;
                    continue;
                }
                bytes += text.len();
                turn.messages
                    .push(json!({"type":if kind=="user_message"{"user"}else{"reply"},"text":text}));
            }
            _ => {}
        }
    }
    let after = file.metadata()?;
    ensure!(
        header && after.len() == meta.len() && after.modified()? == meta.modified()?,
        CHANGED
    );
    page.busy = partial || current.is_some();
    Ok(page)
}

impl Turn {
    fn new(number: usize) -> Self {
        Self {
            number,
            messages: vec![],
            aborted: false,
            omitted: 0,
        }
    }
}
