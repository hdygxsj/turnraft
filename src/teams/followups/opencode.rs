//! OpenCode's JSON event stream identifies the session. Bind only after the
//! corresponding committed SQLite exchange matches both assignment and report.
//! All later turns stay in OpenCode, outside the job and its lead context.
use super::{bridge::OpenCodeLink, *};
use rusqlite::{params, OptionalExtension};

const INVALID: &str = "Cannot verify the OpenCode member session";
const STALE: &str = "OpenCode member changed or busy. Refresh first.";

struct Snapshot {
    origin: String,
    revision: String,
    page: Page,
    v2: bool,
}

pub(in crate::teams) fn bind_opencode(
    workspace: &Path,
    link: &OpenCodeLink,
    member: &str,
    prompt: &str,
    report: &str,
) -> Result<String> {
    let snapshot = read(workspace, link, member, Some((prompt, report)), None)?;
    ensure!(!snapshot.page.busy && snapshot.page.total == 0, INVALID);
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
    let snapshot = read(&job.team.workspace, link, member, None, before)?;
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
        digest(&(snapshot.origin, assignment, report))? == expected,
        INVALID
    );
    let page = snapshot.page;
    let mut result = json!({
        "call":call,"member":member,"thread_id":link.id,"write":link.write,
        "turns":page.turns,"total":page.total,"busy":page.busy,
        "before":page.turns.front().map(|t|t.number).filter(|&n|n>1),
        "opencode_format": if snapshot.v2 {"v2"} else {"v1"},
    });
    if !page.busy && !job.running() && before.is_none() {
        if let Ok(team) = read_team(&job.team.id) {
            if team.workspace == job.team.workspace
                && team.members.iter().any(|m| m == member)
                && (!link.write || team.writers.iter().any(|m| m == member))
                && native_location()?
            {
                result["member_version"] = json!(digest(&(
                    &job.id,
                    call,
                    member,
                    link,
                    &team,
                    snapshot.revision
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
    Ok(Library::local()?.homes["opencode"]
        == crate::xdg_root("XDG_DATA_HOME", home.join(".local/share")).join("opencode/opencode.db")
        && ["OPENCODE_DB", "OPENCODE_DATABASE", "OPENCODE_SERVER_URL"]
            .iter()
            .all(|k| std::env::var_os(k).is_none_or(|v| v.is_empty())))
}

struct Exchange {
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
) -> Result<Snapshot> {
    let id = &link.id;
    ensure!(
        id.strip_prefix("ses_")
            .is_some_and(|tail| (12..=96).contains(&tail.len())
                && tail.bytes().all(|b| b.is_ascii_alphanumeric())),
        INVALID
    );
    let lib = Library::local()?;
    let mut db = crate::stores::open(&lib.homes["opencode"], false).context(UNAVAILABLE)?;
    let tx = db.transaction()?;
    read_db(&tx, workspace, link, member, bind, before)
}

fn read_db(
    tx: &rusqlite::Connection,
    workspace: &Path,
    link: &OpenCodeLink,
    member: &str,
    bind: Option<(&str, &str)>,
    before: Option<usize>,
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
        "SELECT directory,project_id,time_created,coalesce(time_busy,0)>coalesce(time_idle,0) FROM session_v2
         WHERE id=?1 AND parent_id IS NULL AND workspace_id IS NULL AND fork_session_id IS NULL AND time_archived IS NULL AND revert IS NULL"
    } else {
        "SELECT directory,project_id,time_created,0 FROM session
         WHERE id=?1 AND parent_id IS NULL AND workspace_id IS NULL AND time_archived IS NULL AND revert IS NULL"
    };
    let (dir, project, created, busy): (String, String, i64, bool) = tx
        .query_row(session, [id], |r| {
            Ok((r.get(0)?, r.get(1)?, r.get(2)?, r.get(3)?))
        })
        .context(UNAVAILABLE)?;
    ensure!(Path::new(&dir) == workspace, INVALID);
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
        let data = parse(&mut hash, mid, ty, row.get_ref(2)?.as_str()?)?;
        let kind = if v2 {
            ty
        } else {
            data["role"].as_str().context(INVALID)?
        };
        let mut text = String::new();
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
                if data["summary"] == true {
                    continue;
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
        if origin.is_none() {
            ensure!(!turn.aborted && turn.omitted == 0, INVALID);
            if let Some((assignment, report)) = bind {
                ensure!(
                    turn.user == assignment.trim() && turn.reply.as_deref() == Some(report.trim()),
                    INVALID
                );
            }
            origin = Some(format!("{:x}", hash.clone().finalize()));
            continue;
        }
        page.total += 1;
        let mut row = Turn::new(page.total);
        row.aborted = turn.aborted;
        row.omitted = turn.omitted;
        let mut bytes = 0;
        for (kind, text) in [
            ("user", Some(turn.user)),
            ("reply", turn.reply.filter(|_| !turn.aborted)),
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
    page.busy = busy || pending.is_some();
    Ok(Snapshot {
        origin: origin.context(INVALID)?,
        revision: format!("{:x}", hash.finalize()),
        page,
        v2,
    })
}

impl Job {
    pub(in crate::teams) fn send_member(
        &self,
        call: usize,
        version: &str,
        task: Option<&str>,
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
        Ok(page)
    }
}

#[cfg(test)]
mod tests;
