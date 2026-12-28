//! OpenCode's JSON event stream identifies the session. Bind only after the
//! corresponding committed SQLite exchange matches both assignment and report.
//! All later turns stay in OpenCode, outside the job and its lead context.
use super::{bridge::OpenCodeLink, *};
use crate::config::opencode_review::{self, Review};
use rusqlite::{params, OptionalExtension};

const INVALID: &str = "Cannot verify the OpenCode member session";
const STALE: &str = "OpenCode member changed or busy. Refresh first.";

// Kept apart from the job: no private prompts, responses or role names.
// A closed prefix remains recognizable after another turn is appended.
// The *last* prefix must also match the native busy/idle timestamps.
type Stops = std::collections::BTreeMap<String, String>;

fn stops(job: &Job, call: usize) -> Result<(PathBuf, Stops)> {
    let path = file(&job.id, &format!("member-{call}.stops"))?;
    let records = if path.try_exists()? {
        load(&path)?
    } else {
        Stops::new()
    };
    Ok((path, records))
}

struct Snapshot {
    last_model: Option<(String, String)>,
    model_override: Option<String>,
    prefix: String,
    clock: String,
    pending: Option<Exchange>,
    after_stop: bool,
    origin: String,
    revision: String,
    page: Page,
    v2: bool,
}

// Keep the comparison separate from the lead version and the native
// assignment fingerprint. Older jobs have no baseline and require review.
fn destination_file(job: &Job, call: usize) -> Result<PathBuf> {
    file(&job.id, &format!("member-{call}.destination"))
}

impl Snapshot {
    fn settings_revision(&self, link: &OpenCodeLink, stamp: &str) -> Result<String> {
        // The override takes precedence. A successful response will update
        // last_model to match it, without changing the reviewed destination.
        match &self.model_override {
            Some(raw) => digest(&(link, stamp, "session", raw)),
            None => digest(&(link, stamp, "last", &self.last_model)),
        }
    }

    fn destination_hint(&self, settings: &Review) -> Value {
        let Some(raw) = &self.model_override else {
            return settings.hint(self.last_model.as_ref(), false);
        };
        let selected = serde_json::from_str::<Value>(raw).ok().and_then(|v| {
            Some((
                v["providerID"].as_str()?.to_owned(),
                v["id"].as_str()?.to_owned(),
            ))
        });
        settings.hint(selected.as_ref(), true)
    }
}

pub(in crate::teams) fn bind_opencode(
    job: &Job,
    call: usize,
    link: &OpenCodeLink,
    prompt: &str,
    report: &str,
    launch: Option<&str>,
) -> Result<String> {
    let workspace = &job.team.workspace;
    let snapshot = read(
        workspace,
        link,
        &job.current,
        Some((prompt, report)),
        None,
        &Stops::new(),
    )?;
    ensure!(!snapshot.page.busy && snapshot.page.total == 0, INVALID);
    if let Ok(settings) = Review::capture(workspace, snapshot.v2) {
        if launch == Some(&settings.stamp) {
            let revision = snapshot.settings_revision(link, &settings.stamp)?;
            let _ = save(&destination_file(job, call)?, &revision);
        }
    }
    Ok(snapshot.origin)
}

pub(super) fn history(
    job: &Job,
    call: usize,
    member: &str,
    link: &OpenCodeLink,
    expected: &str,
    before: Option<usize>,
) -> Result<Value> {
    let snapshot = read(
        &job.team.workspace,
        link,
        member,
        None,
        before,
        &stops(job, call)?.1,
    )?;
    let events = &job.chat.as_ref().context(INVALID)?.events;
    let (assignment, report) = events
        .windows(2)
        .find_map(|pair| match pair {
            [event @ Event::Delegate { call: n, .. }, Event::Report {
                call: m,
                from,
                text,
            }] if *n == call && *m == call && from == member => Some((event, text)),
            _ => None,
        })
        .context(INVALID)?;
    ensure!(
        digest(&(&snapshot.origin, assignment, report))? == expected,
        INVALID
    );
    let page = &snapshot.page;
    let mut result = json!({
        "call":call,"member":member,"thread_id":link.id,"write":link.write,
        "turns":page.turns,"total":page.total,"busy":page.busy,
        "before":page.turns.front().map(|t|t.number).filter(|&n|n>1),
        "after_stop":snapshot.after_stop,"history_revision":snapshot.revision,
        "opencode_format": if snapshot.v2 {"v2"} else {"v1"},
    });
    if !page.busy && !job.running() && before.is_none() {
        if let Ok(team) = read_team(&job.team.id) {
            if team.workspace == job.team.workspace
                && team.members.iter().any(|m| m == member)
                && (!link.write || team.writers.iter().any(|m| m == member))
                && native_location()?
            {
                let Ok(settings) = Review::capture(&job.team.workspace, snapshot.v2) else {
                    result["member_destination"] = json!({"state":"unreadable"});
                    return Ok(result);
                };
                let revision = snapshot.settings_revision(link, &settings.stamp)?;
                let previous = load::<String>(&destination_file(job, call)?).ok();
                let state = match previous.as_ref() {
                    Some(old) if old == &revision => "same",
                    Some(_) => "changed",
                    None => "unknown",
                };
                let mut destination = snapshot.destination_hint(&settings);
                destination["state"] = json!(state);
                result["member_destination"] = destination;
                result["settings_revision"] = json!(revision);
                result["member_version"] = json!(digest(&(
                    &job.id,
                    call,
                    member,
                    link,
                    &team,
                    snapshot.revision,
                    snapshot.clock,
                    snapshot.after_stop,
                    revision,
                    state
                ))?);
            }
        }
    }
    Ok(result)
}

// A custom Turnraft database can be browsed but may not be the one the
// executable would open. Never create a new session there by accident.
fn native_location() -> Result<bool> {
    let home = dirs::home_dir().context(UNAVAILABLE)?;
    Ok(Library::local()?.session_home("opencode")?
        == crate::xdg_root("XDG_DATA_HOME", home.join(".local/share")).join("opencode/opencode.db")
        && ["OPENCODE_DB", "OPENCODE_DATABASE", "OPENCODE_SERVER_URL"]
            .iter()
            .all(|k| std::env::var_os(k).is_none_or(|v| v.is_empty())))
}

struct Exchange {
    role: Option<String>,
    unsafe_tail: bool,
    native_abort: bool,
    user: String,
    reply: Option<String>,
    aborted: bool,
    omitted: usize,
}

fn read(
    workspace: &Path,
    link: &OpenCodeLink,
    member: &str,
    bind: Option<(&str, &str)>,
    before: Option<usize>,
    stops: &Stops,
) -> Result<Snapshot> {
    let id = &link.id;
    ensure!(
        id.strip_prefix("ses_")
            .is_some_and(|tail| (12..=96).contains(&tail.len())
                && tail.bytes().all(|b| b.is_ascii_alphanumeric())),
        INVALID
    );
    let lib = Library::local()?;
    let mut db = crate::stores::open(lib.session_home("opencode")?, false).context(UNAVAILABLE)?;
    let tx = db.transaction()?;
    read_db(&tx, workspace, link, member, bind, before, stops)
}

fn read_db(
    tx: &rusqlite::Connection,
    workspace: &Path,
    link: &OpenCodeLink,
    member: &str,
    bind: Option<(&str, &str)>,
    before: Option<usize>,
    stops: &Stops,
) -> Result<Snapshot> {
    let id = &link.id;
    let v2 = tx
        .query_row(
            "SELECT 1 FROM sqlite_master WHERE type='table' AND name='session_v2'",
            [],
            |_| Ok(()),
        )
        .optional()?
        .is_some()
        && tx
            .query_row("SELECT 1 FROM session_v2 WHERE id=?1", [id], |_| Ok(()))
            .optional()?
            .is_some();
    let session = if v2 {
        "SELECT directory,project_id,time_created,coalesce(time_busy,0),coalesce(time_idle,0) FROM session_v2
         WHERE id=?1 AND parent_id IS NULL AND workspace_id IS NULL AND fork_session_id IS NULL AND time_archived IS NULL AND revert IS NULL"
    } else {
        "SELECT directory,project_id,time_created,0,0 FROM session
         WHERE id=?1 AND parent_id IS NULL AND workspace_id IS NULL AND time_archived IS NULL AND revert IS NULL"
    };
    let (dir, project, created, busy, idle): (String, String, i64, i64, i64) = tx
        .query_row(session, [id], |r| {
            Ok((r.get(0)?, r.get(1)?, r.get(2)?, r.get(3)?, r.get(4)?))
        })
        .context(UNAVAILABLE)?;
    ensure!(Path::new(&dir) == workspace, INVALID);
    // v2 can also carry a model override on the session row. It can
    // change without appending a message or changing the original exchange.
    let model_override: Option<String> = if v2 {
        tx.query_row("SELECT model FROM session_v2 WHERE id=?1", [id], |r| {
            r.get(0)
        })?
    } else {
        None
    };
    let mut last_model = None;
    let mut messages = tx.prepare(if v2 {
        "SELECT id,type,data FROM session_message WHERE session_id=?1 ORDER BY seq"
    } else {
        "SELECT id,'',data FROM message WHERE session_id=?1 ORDER BY time_created,id"
    })?;
    let mut parts = tx.prepare(if v2 {
        "SELECT ordinal,type,data FROM session_part WHERE session_id=?1 AND message_id=?2 ORDER BY ordinal"
    } else {
        "SELECT id,'',data FROM part WHERE session_id=?1 AND message_id=?2 ORDER BY id"
    })?;
    let mut hash = Sha256::new();
    hash.update(serde_json::to_vec(&(
        v2, link, member, dir, project, created,
    ))?);
    let mut page = Page::default();
    let mut pending: Option<Exchange> = None;
    let mut origin = None;
    let mut prefix = String::new();
    let mut after_stop = false;
    let clock = digest(&(busy, idle))?;
    let fingerprint = |state: &Sha256| format!("{:x}", state.clone().finalize());
    let mut size = 0usize;
    let mut parse = |hash: &mut Sha256, mid: &str, kind: &str, raw: &str| -> Result<Value> {
        size = size.saturating_add(raw.len());
        ensure!(size <= 256 * 1024 * 1024, "Member session exceeds 256 MiB");
        for field in [mid, kind, raw] {
            hash.update((field.len() as u64).to_le_bytes());
            hash.update(field.as_bytes());
        }
        serde_json::from_str(raw).context(INVALID)
    };
    let mut rows = messages.query([id])?;
    while let Some(row) = rows.next()? {
        let mid = row.get_ref(0)?.as_str()?;
        let ty = row.get_ref(1)?.as_str()?;
        let previous = (pending.is_some() && !stops.is_empty()).then(|| fingerprint(&hash));
        let data = parse(&mut hash, mid, ty, row.get_ref(2)?.as_str()?)?;
        let kind = if v2 {
            ty
        } else {
            data["role"].as_str().context(INVALID)?
        };
        // v1 leaves an unfinished assistant before the next user. v2
        // switches role but may omit the idle event on interruption.
        if kind == "user" || (v2 && kind == "agent-switched") {
            if let Some(boundary) = previous.filter(|key| stops.contains_key(key)) {
                let mut turn = pending.take().context(INVALID)?;
                turn.aborted = true;
                turn.include(&mut page, before);
                prefix = boundary;
                after_stop = true;
            }
        }
        let mut text = String::new();
        let mut active_tool = false;
        let mut omitted = 0;
        let mut items = parts.query(params![id, mid])?;
        while let Some(item) = items.next()? {
            let key = if v2 {
                item.get::<_, i64>(0)?.to_string()
            } else {
                item.get(0)?
            };
            let ty = item.get_ref(1)?.as_str()?;
            let part = parse(&mut hash, &key, ty, item.get_ref(2)?.as_str()?)?;
            ensure!(!v2 || part["type"] == ty, INVALID);
            if part["type"] == "text" && part["synthetic"] != true && part["ignored"] != true {
                text.push_str(part["text"].as_str().context(INVALID)?);
            } else if part["type"] == "tool" {
                active_tool |= !matches!(
                    part["state"]["status"].as_str(),
                    Some("completed" | "error")
                );
            } else if part["type"] == "file" {
                omitted += 1;
            }
        }
        match kind {
            "user" => {
                ensure!(pending.is_none(), INVALID);
                if v2 {
                    text = data["text"].as_str().context(INVALID)?.to_string();
                    omitted += data["files"].as_array().map_or(0, Vec::len);
                }
                pending = Some(Exchange {
                    role: data["agent"].as_str().map(str::to_owned),
                    unsafe_tail: active_tool,
                    native_abort: false,
                    user: text.trim().to_string(),
                    reply: None,
                    aborted: false,
                    omitted,
                });
                continue;
            }
            "assistant" => {
                let turn = pending.as_mut().context(INVALID)?;
                if !v2 {
                    ensure!(data["path"]["cwd"] == json!(workspace), INVALID);
                }
                if let Some(role) = data["agent"].as_str() {
                    turn.unsafe_tail |= turn.role.get_or_insert_with(|| role.to_owned()) != role;
                } else {
                    turn.unsafe_tail = true;
                }
                turn.unsafe_tail |= active_tool;
                turn.native_abort = data["finish"] == "error"
                    && data["error"]["type"] == "aborted"
                    && data["time"]["completed"].is_number();
                if data["summary"] == true {
                    continue;
                }
                let (source, key) = if v2 {
                    (&data["model"], "id")
                } else {
                    (&data, "modelID")
                };
                if let (Some(provider), Some(model)) =
                    (source["providerID"].as_str(), source[key].as_str())
                {
                    last_model = Some((provider.to_owned(), model.to_owned()));
                }
                if data["error"].is_object() {
                    turn.aborted = true;
                } else if data["finish"] == "stop" && data["time"]["completed"].is_number() {
                    ensure!(turn.reply.is_none(), INVALID);
                    turn.reply = Some(text.trim().to_string());
                } else {
                    continue;
                }
                if v2 {
                    continue;
                }
            }
            // A fresh restricted role is supplied on each follow-up. v2
            // records this before the next user message, outside either turn.
            "agent-switched" | "model-switched" if v2 && origin.is_some() && pending.is_none() => {
                continue
            }
            "idle" if v2 => {
                let Some(turn) = pending.as_mut() else {
                    // The client can reject a follow-up before adding a user message.
                    ensure!(origin.is_some() && data["outcome"] != "succeeded", INVALID);
                    continue;
                };
                turn.aborted |= data["outcome"] != "succeeded";
                ensure!(turn.aborted || turn.reply.is_some(), INVALID);
            }
            _ => bail!(INVALID),
        }
        let turn = pending.take().context(INVALID)?;
        prefix = fingerprint(&hash);
        after_stop = turn.aborted;
        if origin.is_none() {
            ensure!(!turn.aborted && turn.omitted == 0, INVALID);
            if let Some((assignment, report)) = bind {
                ensure!(
                    turn.user == assignment.trim() && turn.reply.as_deref() == Some(report.trim()),
                    INVALID
                );
            }
            origin = Some(prefix.clone());
            continue;
        }
        turn.include(&mut page, before);
    }
    let revision = fingerprint(&hash);
    let stopped_here = pending.is_some() && stops.get(&revision) == Some(&clock);
    if stopped_here {
        let mut turn = pending.take().context(INVALID)?;
        turn.aborted = true;
        turn.include(&mut page, before);
        after_stop = true;
        prefix = revision.clone();
    }
    page.busy = !stopped_here && (busy > idle || pending.is_some());
    Ok(Snapshot {
        last_model,
        model_override,
        origin: origin.context(INVALID)?,
        revision,
        prefix,
        clock,
        pending,
        after_stop,
        page,
        v2,
    })
}

impl Exchange {
    fn matches_stop(&self, role: &str, task: &str) -> bool {
        self.role.as_deref() == Some(role)
            && self.user == task
            && self.reply.is_none()
            && self.omitted == 0
            && !self.unsafe_tail
    }

    fn include(self, page: &mut Page, before: Option<usize>) {
        page.total += 1;
        let mut row = Turn::new(page.total);
        row.aborted = self.aborted;
        row.omitted = self.omitted;
        let mut bytes = 0;
        for (kind, text) in [
            ("user", Some(self.user)),
            ("reply", self.reply.filter(|_| !self.aborted)),
        ] {
            if let Some(text) = text.filter(|t| !t.is_empty()) {
                bytes += text.len();
                if bytes > MAX_TEXT {
                    row.omitted += 1;
                } else {
                    row.messages.push(json!({"type":kind,"text":text}));
                }
            }
        }
        page.include(row, before);
    }
}

// Called only after the exact client process has been killed and reaped,
// while the run and workspace are both locked. Never repair the native DB.
fn record_stop(job: &Job, call: usize, reviewed: &Value, task: &str, role: &str) -> Result<()> {
    let (path, mut records) = stops(job, call)?;
    let member = reviewed["member"].as_str().context(INVALID)?;
    let link = job
        .chat
        .as_ref()
        .and_then(|c| c.opencode_threads.get(&call))
        .context(INVALID)?;
    // v2 runs a private server in a separate process group. The CLI may
    // exit first. Never override its busy timestamp without an explicit
    // terminal abort from the server, even after the wait has expired.
    for delay in [0, 40, 100, 250, 500, 1000] {
        if delay != 0 {
            std::thread::sleep(std::time::Duration::from_millis(delay));
        }
        let snapshot = read(&job.team.workspace, link, member, None, None, &records)?;
        let Some(turn) = snapshot.pending else {
            return Ok(());
        };
        if snapshot.v2 && !turn.native_abort {
            continue;
        }
        ensure!(
            reviewed["history_revision"] == snapshot.prefix
                && reviewed["total"] == snapshot.page.total
                && turn.matches_stop(role, task),
            INVALID
        );
        records.insert(snapshot.revision, snapshot.clock);
        return save(&path, &records);
    }
    bail!("OpenCode has not confirmed interruption")
}

impl Job {
    pub(in crate::teams) fn send_member(
        &self,
        call: usize,
        version: &str,
        task: Option<&str>,
        after_stop: bool,
        confirm_settings: bool,
    ) -> Result<Value> {
        ensure!(
            version.len() == 64 && version.bytes().all(|b| b.is_ascii_hexdigit()),
            STALE
        );
        let stop = file(&self.id, &format!("member-{call}-{version}.stop"))?;
        let Some(task) = task else {
            ensure!(
                acquire(file(&self.id, "active")?).is_err(),
                "No active request"
            );
            File::create_new(stop)?;
            return Ok(Value::Null);
        };
        let _active = acquire(file(&self.id, "active")?)?;
        let workspace = &self.team.workspace;
        ensure!(
            workspace.is_absolute()
                && workspace.parent().is_some()
                && workspace.canonicalize()? == *workspace,
            STALE
        );
        let _guard = lock(workspace)?;
        let _settings = opencode_review::read_guard()?;
        if stop.exists() {
            fs::remove_file(&stop)?;
        }
        let check = || -> Result<Value> {
            let current = read_job(&self.id)?;
            ensure!(current.team.workspace == *workspace, STALE);
            let page = current.member_history(call, None)?;
            ensure!(page["member_version"] == version, STALE);
            Ok(page)
        };
        let reviewed = check()?;
        ensure!(
            reviewed["member_destination"]["state"] == "same" || confirm_settings,
            "Review the OpenCode settings and last model in member-history. Use --confirm-settings to acknowledge the current settings."
        );
        ensure!(
            reviewed["after_stop"] != true || after_stop,
            "Review the interrupted request and workspace changes first. \
             OpenCode retains the request in context. Use --after-stop to confirm."
        );
        let session = reviewed["thread_id"].as_str().context(INVALID)?;
        let result = runner::resume_opencode(
            workspace,
            reviewed["write"] == true,
            session,
            task,
            &stop,
            |v2| {
                let current = check()?;
                ensure!(
                    (current["opencode_format"] == "v2") == v2,
                    "OpenCode version and session storage differ"
                );
                Ok(())
            },
        );
        if let Some(runner::StoppedMember(role)) =
            result.as_ref().err().and_then(|e| e.downcast_ref())
        {
            // If verification or persistence fails, history stays read-only.
            if record_stop(self, call, &reviewed, task, role).is_err() {
                let _ = fs::remove_file(&stop);
                bail!(
                    "Cancelled. Could not verify the interruption. Check OpenCode before retrying."
                );
            }
        }
        if stop.exists() {
            let _ = fs::remove_file(&stop);
        }
        let reply = result?;
        let page = read_job(&self.id)?.member_history(call, None)?;
        ensure!(
            page["busy"] == false
                && page["total"].as_u64() == reviewed["total"].as_u64().map(|n| n + 1)
                && page["turns"]
                    .as_array()
                    .and_then(|a| a.last())
                    .is_some_and(|t| t["aborted"] == false
                        && t["messages"][0]["text"] == task
                        && t["messages"][1]["text"] == reply),
            "OpenCode follow-up not verified. Check the session before retrying."
        );
        // Only a verified reply with unchanged inputs establishes a new
        // baseline. Return its new token immediately, including to CLI users.
        if page["member_destination"]["state"] != "same"
            && reviewed["settings_revision"].is_string()
            && reviewed["settings_revision"] == page["settings_revision"]
            && save(&destination_file(self, call)?, &page["settings_revision"]).is_ok()
        {
            return read_job(&self.id)?.member_history(call, None);
        }
        Ok(page)
    }
}

#[cfg(test)]
mod tests;
