//! Claude Code records a chain of messages, without Codex's turn markers.
//! Only expose complete exchanges following the verified assignment boundary.
use super::{bridge::ClaudeLink, *};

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
    let (file, meta) = open_member("claude", id)?;
    let (origin, page) = read(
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
    ensure!(page.total == 0 && !page.busy, INVALID);
    Ok(origin)
}

pub(super) fn history(
    workspace: &Path,
    link: &ClaudeLink,
    expected: &str,
    before: Option<usize>,
) -> Result<Page> {
    let (file, meta) = open_member("claude", link.id)?;
    let boundary = match expected.strip_prefix("stopped:") {
        Some(value) => {
            let (id, _) = value.split_once(':').context(INVALID)?;
            Boundary::ReadStopped {
                last: Uuid::parse_str(id)?,
            }
        }
        None => Boundary::ReadReport,
    };
    let (origin, page) = read(&file, &meta, workspace, link, before, boundary)?;
    ensure!(origin == expected, INVALID);
    Ok(page)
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
) -> Result<(String, Page)> {
    let mut reader = BufReader::new(file.take(meta.len()));
    let mut page = Page::default();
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
                interrupted(&mut page, before);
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
        interrupted(&mut page, before);
    }
    page.busy |= pending.is_some();
    Ok((origin.context(INVALID)?, page))
}
