//! Claude Code records a chain of messages, without Codex's turn markers.
//! Only expose complete exchanges following the verified assignment boundary.
use super::{bridge::ClaudeLink, *};

use crate::config::claude_review::Review;

#[derive(Default)]
struct Snapshot {
    page: Page,
    history: Sha256,
    questions: usize,
    assignment: Option<Value>,
    report: Option<String>,
}

const INVALID: &str = "Cannot verify the Claude Code member session";

// Older completed assignments use the digest through the first final reply.
// A stopped CLI might have written only a prompt or a tool result. Record
// the last verified node as well so later replies cannot complete that task.
enum Boundary<'a> {
    BindReport { prompt: &'a str, report: &'a str },
    BindStopped { prompt: &'a str },
    ReadReport,
    ReadStopped { last: Uuid },
}

pub(in crate::teams) fn bind_claude(
    workspace: &Path,
    id: Uuid,
    write: bool,
    prompt: &str,
    report: Option<&str>,
) -> Result<String> {
    let (file, meta, _) = open_member("claude", id)?;
    let (origin, snapshot) = read(
        &file,
        &meta,
        workspace,
        &ClaudeLink { id, write },
        None,
        match report {
            Some(report) => Boundary::BindReport { prompt, report },
            None => Boundary::BindStopped { prompt },
        },
    )?;
    ensure!(snapshot.page.total == 0 && !snapshot.page.busy, INVALID);
    Ok(origin)
}

pub(super) fn history(
    job: &Job,
    call: usize,
    member: &str,
    link: &ClaudeLink,
    expected: &str,
    before: Option<usize>,
) -> Result<Value> {
    let workspace = &job.team.workspace;
    let (file, meta, path) = open_member("claude", link.id)?;
    let boundary = match expected.strip_prefix("stopped:") {
        Some(value) => {
            let (id, _) = value.split_once(':').context(INVALID)?;
            Boundary::ReadStopped {
                last: Uuid::parse_str(id)?,
            }
        }
        None => Boundary::ReadReport,
    };
    let (origin, snapshot) = read(&file, &meta, workspace, link, before, boundary)?;
    ensure!(origin == expected, INVALID);
    let page = &snapshot.page;
    let stopped = expected.starts_with("stopped:");
    let after_stop = page.turns.back().map_or(stopped, |turn| turn.aborted);
    let mut result = json!({
        "call":call, "member":member, "thread_id":link.id, "write":link.write,
        "turns":page.turns, "total":page.total, "busy":page.busy,
        "before":page.turns.front().map(|t|t.number).filter(|&n|n>1),
        "after_stop":after_stop,
    });
    if before.is_some() || page.busy || job.running() {
        return Ok(result);
    }
    // Old links authenticate the first exchange but don't bind the job event.
    // Verify the recorded protocol envelope before offering an in-app send.
    let events = &job.chat.as_ref().context(INVALID)?.events;
    let Some((task, outcome)) = events.windows(2).find_map(|pair| match pair {
        [Event::Delegate { call: n, task, .. }, next] if *n == call => Some((task, next)),
        _ => None,
    }) else {
        return Ok(result);
    };
    let expected_event = match outcome {
        Event::Report {
            call: n,
            from,
            text,
        } => {
            !stopped
                && *n == call
                && from == member
                && snapshot.report.as_deref() == Some(text.trim())
        }
        Event::Stopped { .. } => stopped,
        _ => false,
    };
    let Some(request) = snapshot.assignment else {
        return Ok(result);
    };
    if !expected_event
        || request["protocol"] != "turnraft/v1"
        || request["type"] != "delegate"
        || request["call"] != call
        || request["task"] != *task
        || request["to"] != member
    {
        return Ok(result);
    }
    let Ok(team) = read_team(&job.team.id) else {
        return Ok(result);
    };
    if team.workspace != *workspace
        || !team.members.iter().any(|m| m == member)
        || (link.write && !team.writers.iter().any(|m| m == member))
    {
        return Ok(result);
    }
    let library = Library::local()?;
    let home = library.session_home("claude")?;
    let Some(folder) = crate::adapter("claude")?.project_folder(home, workspace) else {
        return Ok(result);
    };
    if home
        .join("projects")
        .join(folder)
        .join(format!("{}.jsonl", link.id))
        != path
    {
        result["project_folder"] = json!("misplaced");
        return Ok(result);
    }
    let Ok(settings) = Review::capture(workspace) else {
        result["member_destination"] = json!({"state":"unreadable"});
        return Ok(result);
    };
    let revision = digest(&(link, settings.stamp))?;
    let state = match load::<String>(&destination_file(job, call)?) {
        Ok(old) if old == revision => "same",
        Ok(_) => "changed",
        Err(_) => "unknown",
    };
    let history = format!("{:x}", snapshot.history.finalize());
    result["member_destination"] =
        json!({"state":state,"configured_model":settings.model,"origin":settings.origin});
    result["member_version"] = json!(digest(&(
        "claude-member-v1",
        &job.id,
        call,
        member,
        link,
        &team,
        &history,
        expected,
        after_stop,
        &revision,
        state
    ))?);
    result["history_revision"] = json!(history);
    result["history_bytes"] = json!(meta.len());
    result["questions"] = json!(snapshot.questions);
    result["settings_revision"] = json!(revision);
    Ok(result)
}

// On resuming an interrupted question, Claude can insert a synthetic
// completion before the next user message. Compare exact byte prefixes,
// including non-message rows, rather than guessing the previous boundary.
pub(super) fn verified_append(before: &Value, after: &Value) -> Result<bool> {
    let id = Uuid::parse_str(before["thread_id"].as_str().context(INVALID)?)?;
    let (mut file, meta, _) = open_member("claude", id)?;
    let prior = before["history_bytes"].as_u64().context(INVALID)?;
    ensure!(
        prior < meta.len()
            && after["history_bytes"] == meta.len()
            && after["questions"].as_u64() == before["questions"].as_u64().map(|n| n + 1),
        INVALID
    );
    let mut hash = Sha256::new();
    std::io::copy(&mut (&mut file).take(prior), &mut hash)?;
    ensure!(
        before["history_revision"] == format!("{:x}", hash.clone().finalize()),
        INVALID
    );
    std::io::copy(&mut file.take(meta.len() - prior), &mut hash)?;
    Ok(after["history_revision"] == format!("{:x}", hash.finalize()))
}

fn stopped_digest(id: Uuid, hash: &Sha256) -> String {
    format!("stopped:{id}:{:x}", hash.clone().finalize())
}

fn contains_tool(content: &Value) -> bool {
    content.as_array().is_some_and(|blocks| {
        blocks
            .iter()
            .any(|block| matches!(block["type"].as_str(), Some("tool_use" | "tool_result")))
    })
}

fn user_text(row: &Value) -> Option<String> {
    let msg = &row["message"];
    if row["type"] != "user"
        || msg["role"] != "user"
        || row["isMeta"] == true
        || row["isApiErrorMessage"] == true
        || contains_tool(&msg["content"])
    {
        return None;
    }
    text(&msg["content"])
}

fn text(content: &Value) -> Option<String> {
    let value = match content {
        Value::String(s) => s.clone(),
        Value::Array(blocks) => blocks
            .iter()
            .filter(|b| b["type"] == "text")
            .filter_map(|b| b["text"].as_str())
            .collect::<Vec<_>>()
            .join("\n"),
        _ => return None,
    };
    (!value.trim().is_empty()).then_some(value)
}

fn interrupted(page: &mut Page, before: Option<usize>) {
    // Never expose a partial question, internal completion marker or API diagnostic.
    page.total += 1;
    let mut turn = Turn::new(page.total);
    turn.aborted = true;
    turn.omitted = 1;
    page.include(turn, before);
}

fn read(
    file: &File,
    meta: &fs::Metadata,
    workspace: &Path,
    link: &ClaudeLink,
    before: Option<usize>,
    boundary: Boundary<'_>,
) -> Result<(String, Snapshot)> {
    let mut reader = BufReader::new(file.take(meta.len()));
    let mut snapshot = Snapshot::default();
    let page = &mut snapshot.page;
    let mut hash = Sha256::new();
    hash.update([u8::from(link.write)]);
    let mut origin = None;
    let mut found_prompt = false;
    let mut pending: Option<String> = None;
    let mut closed_prompt = false;
    let mut last = None;
    let mut seen = HashSet::new();
    let mut line = String::new();
    let session = link.id.to_string();
    let cwd = json!(workspace);
    loop {
        line.clear();
        if reader.read_line(&mut line)? == 0 {
            break;
        }
        snapshot.history.update(line.as_bytes());
        if !line.ends_with('\n') {
            page.busy = true;
            break;
        }
        let row: Value = serde_json::from_str(&line).map_err(|_| anyhow::anyhow!(INVALID))?;
        if row["isSidechain"] == true {
            continue;
        }
        let kind = row["type"].as_str().context(INVALID)?;
        // Claude Code can append a matching last-prompt when exiting on
        // Ctrl+C with no assistant message. Require a complete, exact match
        // at EOF. A stale marker must not release a later pending question.
        closed_prompt = kind == "last-prompt"
            && row["sessionId"] == session
            && pending
                .as_ref()
                .is_some_and(|question| row["lastPrompt"] == *question);
        let message = matches!(kind, "user" | "assistant");
        if !message && (row.get("uuid").is_none() || kind == "progress") {
            continue;
        }
        ensure!(row["sessionId"] == session && row["cwd"] == cwd, INVALID);
        let uuid = Uuid::parse_str(row["uuid"].as_str().context(INVALID)?)?;
        let parent = match &row["parentUuid"] {
            Value::Null => None,
            Value::String(s) => Some(Uuid::parse_str(s)?),
            _ => bail!(INVALID),
        };
        // A rewind, compaction or missing parent can invalidate earlier pages.
        ensure!(
            parent == last && seen.insert(uuid) && row["isCompactSummary"] != true,
            INVALID
        );
        last = Some(uuid);
        if kind == "user" {
            if origin.is_none() && snapshot.assignment.is_none() {
                if let Some(text) = user_text(&row) {
                    snapshot.assignment = text
                        .lines()
                        .last()
                        .and_then(|raw| serde_json::from_str(raw).ok());
                }
            } else if origin.is_some() && user_text(&row).is_some() {
                snapshot.questions += 1;
            }
        }
        if origin.is_none() {
            hash.update(line.as_bytes());
            match boundary {
                Boundary::ReadStopped { last } => {
                    if uuid == last {
                        origin = Some(stopped_digest(uuid, &hash));
                    }
                    continue;
                }
                Boundary::BindStopped { prompt } => {
                    // Do not link an empty file, an unrelated task or a second question.
                    if let Some(question) = user_text(&row) {
                        ensure!(!found_prompt && question == prompt, INVALID);
                        found_prompt = true;
                    }
                    ensure!(found_prompt || !message || row["isMeta"] == true, INVALID);
                    continue;
                }
                _ => {}
            }
        }
        let msg = &row["message"];
        if row["isApiErrorMessage"] == true
            || (kind == "assistant"
                && msg["model"] == "<synthetic>"
                && msg["stop_reason"] == "stop_sequence")
        {
            ensure!(origin.is_some(), INVALID);
            if pending.take().is_some() {
                interrupted(page, before);
            }
            continue;
        }
        if !message || row["isMeta"] == true {
            continue;
        }
        ensure!(msg["role"] == kind, INVALID);
        let content = &msg["content"];
        if kind == "user" {
            let Some(question) = user_text(&row) else {
                continue;
            };
            if origin.is_none() {
                ensure!(pending.is_none(), INVALID);
                if let Boundary::BindReport { prompt, .. } = boundary {
                    ensure!(prompt == question, INVALID);
                }
            }
            pending = Some(question);
            continue;
        }
        if msg["stop_reason"] != "end_turn" || contains_tool(content) {
            continue;
        }
        let Some(reply) = text(content) else {
            continue;
        };
        let question = pending.take().context(INVALID)?;
        if origin.is_none() {
            if let Boundary::BindReport { report, .. } = boundary {
                ensure!(report == reply.trim(), INVALID);
            }
            snapshot.report = Some(reply.trim().to_owned());
            origin = Some(format!("{:x}", hash.clone().finalize()));
            continue;
        }
        page.total += 1;
        let mut turn = Turn::new(page.total);
        if question.len() + reply.len() > MAX_TEXT {
            turn.omitted = 2;
        } else {
            turn.messages.push(json!({"type":"user","text":question}));
            turn.messages.push(json!({"type":"reply","text":reply}));
        }
        page.include(turn, before);
    }
    let after = file.metadata()?;
    ensure!(
        after.len() == meta.len() && after.modified()? == meta.modified()?,
        INVALID
    );
    if let Boundary::BindStopped { .. } = boundary {
        ensure!(found_prompt && !page.busy, INVALID);
        origin = Some(stopped_digest(last.context(INVALID)?, &hash));
    }
    if closed_prompt && !page.busy && pending.take().is_some() {
        interrupted(page, before);
    }
    page.busy |= pending.is_some();
    Ok((origin.context(INVALID)?, snapshot))
}
