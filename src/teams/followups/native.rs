//! Codex follow-ups use the original native thread. Local history never
//! starts Codex. A separate explicit review reads the workspace settings.
use super::*;
use crate::teams::{destination::Destination, runner::CodexServer};
const STALE: &str = "Codex member changed or busy. Refresh first.";
const PROVIDER: &str =
    "Codex member provider unavailable. Restore its configuration before continuing.";

#[derive(Default)]
struct Snapshot {
    page: Page,
    hash: Sha256,
    provider: Option<String>,
    model: Option<String>,
    write: Option<bool>,
    task_matches: bool,
    aborted: bool,
    report: Option<String>,
    last_turn: Option<String>,
}

fn read_page(
    file: &File,
    meta: &fs::Metadata,
    workspace: &Path,
    id: Uuid,
    assigned: Option<&str>,
    task: &str,
    before: Option<usize>,
) -> Result<Snapshot> {
    let mut reader = BufReader::new(file.take(meta.len()));
    let mut line = String::new();
    let mut started = HashSet::new();
    let mut current = None;
    let mut first_user = false;
    let mut origin_complete = false;
    let mut header = false;
    let mut partial = false;
    let mut snapshot = Snapshot::default();
    let page = &mut snapshot.page;
    let mut bytes = 0;
    let mut turn = Turn::new(0);
    loop {
        line.clear();
        if reader.read_line(&mut line)? == 0 {
            break;
        }
        snapshot.hash.update(line.as_bytes());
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
            snapshot.provider = p["model_provider"].as_str().map(str::to_owned);
            header = true;
            continue;
        }
        ensure!(row["type"] != "session_meta", CHANGED);
        if row["type"] == "turn_context" && p.get("cwd").is_some() {
            ensure!(p["cwd"] == json!(workspace), CHANGED);
            if !origin_complete
                && current.is_some()
                && p["turn_id"].as_str() == assigned
                && p["approval_policy"] == "never"
            {
                snapshot.write = match p["sandbox_policy"]["type"].as_str() {
                    Some("read-only") => Some(false),
                    Some("workspace-write") => Some(true),
                    _ => None,
                };
            }
            snapshot.model = p["model"].as_str().map(str::to_owned);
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
                snapshot.last_turn = Some(tid);
                if !origin_complete {
                    snapshot.aborted = kind == "turn_aborted";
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
                        snapshot.task_matches = text == task;
                        first_user = true;
                    } else if kind == "user_message" {
                        snapshot.task_matches = false;
                    } else if kind == "agent_message" && text.len() <= MAX_TEXT {
                        snapshot.report = Some(text.trim().to_owned());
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
    Ok(snapshot)
}

// Keep paths and raw provider IDs inside Rust. Read them from the same
// snapshot as the reviewed text, without scanning the session tree again.
pub(super) struct Record {
    id: Uuid,
    path: PathBuf,
    provider: Option<String>,
    pub(super) page: Value,
}

pub(super) fn history(job: &Job, call: usize, before: Option<usize>) -> Result<Record> {
    let workspace = &job.team.workspace;
    let chat = job.chat.as_ref().context(CHANGED)?;
    let (member, task) = job.assignment(call)?;
    let assigned = chat.member_turns.get(&call).map(String::as_str);
    let &id = chat.codex_threads.get(&call).context(CHANGED)?;
    ensure!(
        member.split(':').next() == Some("codex")
            && !id.is_nil()
            && !chat.claude_threads.contains_key(&call)
            && !chat.opencode_threads.contains_key(&call)
            && job.codex.as_ref().is_none_or(|lead| lead.id != id)
            && chat.codex_threads.values().filter(|&&v| v == id).count() == 1,
        "Ambiguous Codex member thread"
    );
    let (file, meta, path) = open_member("codex", id)?;
    let snapshot = read_page(&file, &meta, workspace, id, assigned, task, before)?;
    let page = snapshot.page;
    let expected = chat.codex_permissions.get(&call).copied();
    let write = snapshot.write.unwrap_or(false);
    let after_stop = page.turns.back().map_or(snapshot.aborted, |t| t.aborted);
    let mut record = Record {
        id,
        path,
        provider: snapshot.provider,
        page: json!({
            "call":call,"member":member,"thread_id":id,"write":write,"turns":page.turns,
            "total":page.total,"before":page.turns.front().map(|t|t.number).filter(|&n| n>1),
            "busy":page.busy,"after_stop":after_stop,
        }),
    };
    let once = chat.was_write_once(call);
    // Older jobs can use the sandbox recorded in the original native turn.
    let valid = chat.events.windows(2).any(|pair| match pair {
        [Event::Delegate { call: n, .. }, Event::Report {
            call: m,
            from,
            text,
        }] => {
            *n == call
                && *m == call
                && from == member
                && !snapshot.aborted
                && chat.matches_report(call, text, snapshot.report.as_deref())
        }
        // Codex also ends rejected requests with task_complete and no
        // report. This is sufficient only for a view-only assignment.
        [Event::Delegate { call: n, .. }, Event::Stopped { reason }] => {
            *n == call
                && (snapshot.aborted
                    || (once && (snapshot.report.is_none() || reason == "interrupted")))
        }
        _ => false,
    });
    if once {
        // A crash after turn/start can leave the last assignment without an
        // outcome. Verify the original turn and released worker lock. Never
        // treat a local reply as a group report or grant a follow-up token.
        let interrupted = job.state == "working"
            && job.current == member
            && matches!(chat.events.last(), Some(Event::Delegate { call: n, .. }) if *n == call)
            && job.interrupted();
        ensure!(
            assigned.is_some()
                && expected == Some(true)
                && write
                && snapshot.task_matches
                && (valid || interrupted),
            CHANGED
        );
        record.page["write_once"] = json!(true);
        return Ok(record);
    }
    if before.is_some()
        || page.busy
        || job.running()
        || assigned.is_none()
        || snapshot.last_turn.is_none()
        || !snapshot.task_matches
        || snapshot.write.is_none()
        || expected.is_some_and(|w| w != write)
        || record.provider.as_deref().is_none_or(str::is_empty)
    {
        return Ok(record);
    }
    let Ok(team) = read_team(&job.team.id) else {
        return Ok(record);
    };
    if !valid || team.workspace != *workspace || !job.member_allowed(&team, member, write) {
        return Ok(record);
    }
    let hash = format!("{:x}", snapshot.hash.finalize());
    let result = &mut record.page;
    result["review_revision"] = json!(digest(&(
        "codex-member-v1",
        &job.id,
        call,
        member,
        id,
        assigned,
        write,
        &team,
        &record.path,
        &hash
    ))?);
    result["history_revision"] = json!(hash);
    result["history_bytes"] = json!(meta.len());
    result["last_turn"] = json!(snapshot.last_turn);
    result["last_model"] = json!(snapshot.model.filter(|s| safe_model(s)));
    Ok(record)
}

fn safe_model(value: &str) -> bool {
    crate::config::model_id(value)
        && !value.contains('@')
        && !value.starts_with("sk-")
        && !crate::privacy::possible_credential(value)
}

struct Review {
    id: Uuid,
    path: PathBuf,
    provider: String,
    model: String,
    page: Value,
}

impl Review {
    fn read(job: &Job, call: usize) -> Result<Record> {
        let current = read_job(&job.id)?;
        let workspace = &job.team.workspace;
        ensure!(
            current.team.workspace == *workspace && workspace.canonicalize()? == *workspace,
            STALE
        );
        let record = history(&current, call, None)?;
        ensure!(record.page["review_revision"].is_string(), STALE);
        Ok(record)
    }

    fn capture(job: &Job, call: usize, server: &mut CodexServer, record: Record) -> Result<Self> {
        let Record {
            id,
            path,
            provider,
            mut page,
        } = record;
        let workspace = &job.team.workspace;
        let revision = page["review_revision"].as_str().context(STALE)?;
        let provider = provider.context(PROVIDER)?;
        let config = Destination::settings(server, workspace)?;
        let custom = &config["model_providers"][&provider];
        ensure!(provider == "openai" || custom.is_object(), PROVIDER);
        let target = Destination::check(&config, Some(&provider), None)?;
        // A different default provider may have an unrelated model catalog.
        let last = page["last_model"].as_str();
        let model = if target.pinned {
            last
        } else {
            config["model"].as_str().or(last)
        }
        .filter(|s| safe_model(s))
        .context("Check the Codex model before continuing")?
        .to_owned();
        let settings = digest(&("codex-member-settings-v1", id, &target, &model, custom))?;
        let state = match load::<String>(&destination_file(job, call)?) {
            Ok(old) if old == settings => "same",
            Ok(_) => "changed",
            Err(_) => "unknown",
        };
        let version = digest(&(revision, &settings, state))?;
        page["member_version"] = json!(version);
        page["settings_revision"] = json!(settings);
        page["member_destination"] = json!({
            "state":state,"configured_model":model,"pinned":target.pinned,
            "origin":target.origin.as_deref().and_then(crate::config::configured_origin),
        });
        Ok(Self {
            id,
            path,
            provider,
            model,
            page,
        })
    }
}

impl Job {
    pub(in crate::teams) fn review_codex_member(&self, call: usize) -> Result<Value> {
        let workspace = &self.team.workspace;
        ensure!(
            workspace.parent().is_some() && workspace.canonicalize()? == *workspace,
            STALE
        );
        let _guard = lock(workspace)?;
        let record = Review::read(self, call)?;
        let _settings = crate::config::member_use::read_guard("codex")?;
        let library = Library::local()?;
        let home = library.session_home("codex")?;
        let mut server = CodexServer::launch(home, workspace, None)?;
        Ok(Review::capture(self, call, &mut server, record)?.page)
    }

    pub(super) fn send_codex_member(
        &self,
        call: usize,
        version: &str,
        task: &str,
        after_stop: bool,
        confirm_settings: bool,
        stop: &Path,
    ) -> Result<Value> {
        let workspace = &self.team.workspace;
        let library = Library::local()?;
        let home = library.session_home("codex")?;
        let record = Review::read(self, call)?;
        let mut server = CodexServer::launch(home, workspace, Some(stop))?;
        let review = Review::capture(self, call, &mut server, record)?;
        let id = review.id;
        let page = &review.page;
        ensure!(page["member_version"] == version, STALE);
        ensure!(page["member_destination"]["state"]=="same" || confirm_settings,
            "Review member-history --review-settings and acknowledge the Codex settings with --confirm-settings.");
        ensure!(page["after_stop"]!=true || after_stop,
            "Check the interrupted request and workspace changes before continuing with --after-stop.");
        let write = page["write"] == true;
        let response=server.rpc("thread/resume",json!({
            "threadId":id,"cwd":workspace,"excludeTurns":true,"model":review.model,
            "approvalPolicy":"never","sandbox":if write {"workspace-write"} else {"read-only"}
        })).map_err(|_|anyhow::anyhow!("Codex could not resume this member. Check for an active writer or missing provider."))?;
        let th = &response["thread"];
        ensure!(
            th["id"] == id.to_string()
                && th["cwd"] == json!(workspace)
                && th["path"] == json!(review.path)
                && th["status"]["type"] == "idle"
                && response["approvalPolicy"] == "never"
                && response["sandbox"]["type"] == if write { "workspaceWrite" } else { "readOnly" }
                && response["modelProvider"] == review.provider
                && response["model"] == review.model,
            STALE
        );
        let checked = Review::capture(self, call, &mut server, Review::read(self, call)?)?;
        ensure!(
            checked.page["member_version"] == version && checked.path == review.path,
            STALE
        );
        let sent = server
            .rpc(
                "turn/start",
                json!({"threadId":id,"input":[{"type":"text","text":task}]}),
            )
            .map_err(|_| anyhow::anyhow!("Check the Codex member before retrying"))?;
        let turn = sent["turn"]["id"]
            .as_str()
            .filter(|s| !s.is_empty())
            .context(CHANGED)?;
        let reply = server.finish(id, turn).map_err(|_| {
            anyhow::anyhow!("Codex member interrupted or failed. Check history before retrying.")
        })?;
        drop(server);
        let latest = read_job(&self.id)?.member_history(call, None)?;
        ensure!(
            latest["thread_id"] == page["thread_id"]
                && latest["last_turn"] == turn
                && latest["total"].as_u64() == page["total"].as_u64().map(|n| n + 1)
                && latest["turns"]
                    .as_array()
                    .and_then(|a| a.last())
                    .is_some_and(|item| item["aborted"] == false
                        && item["omitted"] == 0
                        && item["messages"].as_array().is_some_and(|m| m.len() == 2
                            && m[0]["type"] == "user"
                            && m[0]["text"] == task
                            && m[1]["type"] == "reply"
                            && m[1]["text"].as_str().is_some_and(|s| s.trim() == reply)))
                && verified_prefix("codex", page, &latest)?,
            "Codex follow-up not verified. Check history before retrying."
        );
        if page["member_destination"]["state"] != "same" {
            let _ = save(&destination_file(self, call)?, &page["settings_revision"]);
        }
        Ok(latest)
    }
}
