//! OpenCode 2.6 session projections. The v1 and v2 tables can coexist.
use super::*;
use crate::history::ToolBlock;

pub(super) const SESSIONS: &str = "SELECT id,title,directory,time_updated FROM session_v2 WHERE parent_id IS NULL AND time_archived IS NULL AND revert IS NULL";

// A fork materializes a copy of its parent's messages with new IDs.
// Only assistant steps after the fork notice are new requests.
pub(super) const USAGE: &str = "
    SELECT m.time_created,s.directory,CAST(m.session_id AS TEXT),m.data,m.type
    FROM session_message m JOIN session_v2 s ON s.id=m.session_id
    WHERE m.type='assistant' AND (s.fork_session_id IS NULL OR m.seq>coalesce(
       (SELECT n.seq FROM session_message n WHERE n.id='msg_fork_notice_'||s.id AND n.session_id=s.id AND n.type='synthetic'),
       (SELECT max(h.seq) FROM session_message h WHERE h.session_id=s.id AND h.time_created<s.time_created),0))";

pub(super) fn present(db: &Connection) -> Result<bool> {
    Ok(db.query_row(
        "SELECT EXISTS(SELECT 1 FROM sqlite_master WHERE type='table' AND name='session_v2')",
        [],
        |r| r.get(0),
    )?)
}

pub(super) fn project(db: &Connection, path: &Path) -> Result<Option<String>> {
    // Unlike v1, unrelated non-Git directories have distinct native IDs.
    // A parent directory alone is not proof that this chat belongs to it.
    let mut stmt = db.prepare(
        "SELECT id FROM project WHERE worktree=?1 AND time_archived IS NULL
        UNION SELECT p.id FROM project p JOIN session_v2 s ON s.project_id=p.id
        WHERE s.directory=?1 AND s.workspace_id IS NULL AND p.time_archived IS NULL LIMIT 2",
    )?;
    let ids = stmt
        .query_map(
            [path.to_str().context("Invalid OpenCode project path")?],
            |r| r.get::<_, String>(0),
        )?
        .collect::<rusqlite::Result<Vec<_>>>()?;
    Ok(match ids.as_slice() {
        [id] if !id.is_empty() => Some(id.clone()),
        _ => None,
    })
}

pub(super) fn check(db: &Connection) -> Result<()> {
    db.prepare(SESSIONS)?;
    db.prepare("SELECT project_id,workspace_id,slug,version,time_created,time_idle,idle_outcome,model FROM session_v2 LIMIT 0")?;
    db.prepare("SELECT aggregate_id,seq FROM event_sequence LIMIT 0")?;
    db.prepare("SELECT m.id,m.session_id,m.type,m.seq,m.data,m.time_created,m.time_updated,p.ordinal,p.type,p.call_id,p.data,p.session_id,p.time_created,p.time_updated FROM session_message m JOIN session_part p ON p.message_id=m.id LIMIT 0")?;
    Ok(())
}

pub(super) fn load(db: &Connection, id: &str) -> Result<Chat> {
    let dir = unique_project(db, &format!("{SESSIONS} AND id=?1"), id)?;
    let mut chat = Chat {
        project: dir.into(),
        ..Default::default()
    };
    let mut messages = db.prepare(
        "SELECT id,type,time_created,data FROM session_message WHERE session_id=?1 ORDER BY seq",
    )?;
    let mut parts = db.prepare(
        "SELECT type,data FROM session_part WHERE session_id=?1 AND message_id=?2 ORDER BY ordinal",
    )?;
    let mut rows = messages.query([id])?;
    while let Some(row) = rows.next()? {
        let kind: String = row.get(1)?;
        let ts = Some(row.get(2)?);
        let mut data: Value = serde_json::from_str(row.get_ref(3)?.as_str()?)?;
        match kind.as_str() {
            "user" => {
                plain(
                    &mut chat,
                    Role::User,
                    data["text"]
                        .as_str()
                        .context("Invalid OpenCode user message")?
                        .into(),
                    ts,
                );
                for file in data["files"].as_array().into_iter().flatten() {
                    if file["source"]["type"] == "inline" && file["data"].is_string() {
                        let block = json!({"name":file["name"],"source":{"type":"base64","media_type":file["mime"],"data":file["data"]}});
                        chat.push_attachment(&block, Role::User, ts);
                    } else {
                        chat.push_attachment(&json!({"name":file["name"]}), Role::User, ts);
                    }
                }
            }
            "assistant" => {
                let mut batch = tools::Batch::default();
                let mut items = parts.query(params![id, row.get_ref(0)?.as_str()?])?;
                // OpenCode 2.6.7 upgrades legacy messages in place with their
                // parts in data.content. New assistant steps use session_part.
                // Prefer a present projection and never replay both copies.
                let mut projected = false;
                while let Some(item) = items.next()? {
                    projected = true;
                    let part: Value = serde_json::from_str(item.get_ref(1)?.as_str()?)?;
                    ensure!(
                        part["type"] == item.get_ref(0)?.as_str()?,
                        "Inconsistent OpenCode part"
                    );
                    push_part(&mut chat, &mut batch, part, ts)?;
                }
                if !projected {
                    if let Some(inline) = data["content"].as_array_mut() {
                        for part in inline.drain(..) {
                            push_part(&mut chat, &mut batch, part, ts)?;
                        }
                    }
                }
                batch.finish(&mut chat);
            }
            "idle" => {}
            _ => chat.skipped.other += 1,
        }
    }
    Ok(chat)
}

fn push_part(
    chat: &mut Chat,
    batch: &mut tools::Batch,
    part: Value,
    ts: Option<i64>,
) -> Result<()> {
    let ty = part["type"].as_str().context("Invalid OpenCode part")?;
    if ty != "tool" {
        batch.finish(chat);
    }
    match ty {
        "text" => plain(
            chat,
            Role::Assistant,
            part["text"]
                .as_str()
                .context("Invalid OpenCode text")?
                .into(),
            ts,
        ),
        "tool" => batch.push_v2(chat, part, ts),
        "reasoning" => chat.push_summary(&part, ts),
        _ => chat.skipped.other += 1,
    }
    Ok(())
}

fn tool_part(pair: parts::Pair<'_>, parallel: bool, ts: i64) -> Result<Value> {
    let parts::Pair {
        id,
        name,
        input,
        result,
        error,
        index,
    } = pair;
    let mut metadata = json!({});
    if parallel {
        metadata["turnraftResultIndex"] = json!(index);
    }
    let state = if error {
        json!({"status":"error","input":input,"error":{"type":"tool.execution","message":result.text},"metadata":metadata})
    } else {
        let Some(Detail::Result { blocks, .. }) = &result.detail else {
            anyhow::bail!("Missing tool result")
        };
        let mut content = Vec::new();
        if blocks.is_empty() {
            content.push(json!({"type":"text","text":result.text}));
        }
        for block in blocks {
            content.push(match block{
                ToolBlock::Text{start,end}=>json!({"type":"text","text":result.text.get(*start..*end).context("Invalid text range")?}),
                ToolBlock::Image{mime,data}=>json!({"type":"file","uri":format!("data:{mime};base64,{data}"),"mime":mime}),
            });
        }
        json!({"status":"completed","input":input,"content":content,"metadata":metadata})
    };
    Ok(
        json!({"type":"tool","id":id,"name":name,"executed":false,"state":state,"time":{"created":ts,"ran":ts,"completed":ts}}),
    )
}

pub(super) fn insert(db: &Connection, chat: &Chat) -> Result<(String, String)> {
    let project = project(db, &chat.project)?.context("Open this directory in OpenCode first")?;
    let cwd = chat.project.to_str().context("Invalid project path")?;
    let now = time();
    let id = native_id("ses", now);
    // Only borrow a native model reference from this project. Historical
    // assistant messages carry no billable usage, credentials or control state.
    let model = db
        .query_row(
            "SELECT json_extract(model,'$.providerID'),json_extract(model,'$.id')
        FROM session_v2 WHERE project_id=?1 AND json_valid(model)
        AND json_type(model,'$.providerID')='text' AND json_type(model,'$.id')='text'
        AND json_extract(model,'$.providerID')!='turnraft' ORDER BY time_updated DESC LIMIT 1",
            [&project],
            |r| Ok((r.get::<_, String>(0)?, r.get::<_, String>(1)?)),
        )
        .optional()?
        .map(|(provider, model)| json!({"providerID":provider,"id":model}).to_string());
    let version:String = db.query_row(
        "SELECT version FROM session_v2 WHERE typeof(version)='text' AND version LIKE '2.%' ORDER BY time_updated DESC LIMIT 1",
        [], |r|r.get(0)).optional()?.unwrap_or_else(||"2.6.7".to_owned());
    db.execute("INSERT INTO session_v2(id,project_id,slug,directory,title,version,time_created,time_updated,time_idle,idle_outcome,model)
        VALUES(?1,?2,?3,?4,?5,?8,?6,?6,?6,'succeeded',?7)",params![id,project,format!("turnraft-{}",&id[16..]),cwd,title(chat),now,model,version])?;
    let mut message=db.prepare("INSERT INTO session_message(id,session_id,type,seq,time_created,time_updated,data) VALUES(?1,?2,?3,?4,?5,?5,?6)")?;
    let mut part=db.prepare("INSERT INTO session_part(message_id,session_id,ordinal,type,call_id,time_created,time_updated,data) VALUES(?1,?2,?3,?4,?5,?6,?6,?7)")?;
    let mut iter = chat.messages.iter().peekable();
    let mut seq = 0i64;
    while let Some(m) = iter.next() {
        seq += 1;
        let ts = m.ts.unwrap_or(now);
        let mid = native_id("msg", ts);
        if m.role == Role::User {
            let (text, files) = match &m.detail {
                Some(Detail::Image { mime, data }) => (
                    "",
                    vec![
                        json!({"data":data,"mime":mime,"source":{"type":"inline"},"name":"image"}),
                    ],
                ),
                None => (m.text.as_str(), vec![]),
                _ => anyhow::bail!("Unexpected user record"),
            };
            let data = json!({"time":{"created":ts},"text":text,"files":files});
            message.execute(params![mid, id, "user", seq, ts, data.to_string()])?;
        } else {
            let contents = match &m.detail {
                Some(Detail::Call { .. }) => {
                    let pairs = parts::batch(m, &mut iter)?;
                    let parallel = pairs.len() > 1;
                    pairs
                        .into_iter()
                        .map(|p| tool_part(p, parallel, ts))
                        .collect::<Result<Vec<_>>>()?
                }
                None => vec![json!({"type":"text","text":m.text})],
                _ => anyhow::bail!("Unexpected assistant record"),
            };
            let finish = if contents[0]["type"] == "tool" {
                "tool-calls"
            } else {
                "stop"
            };
            let data = json!({"time":{"created":ts,"completed":ts},"agent":"build","model":{"id":"imported","providerID":"turnraft","variant":"default"},"content":[],"finish":finish,"cost":0,"tokens":{"input":0,"output":0,"reasoning":0,"cache":{"read":0,"write":0}}});
            message.execute(params![mid, id, "assistant", seq, ts, data.to_string()])?;
            for (ordinal, p) in contents.iter().enumerate() {
                part.execute(params![
                    mid,
                    id,
                    ordinal,
                    p["type"].as_str(),
                    p["id"].as_str(),
                    ts,
                    p.to_string()
                ])?;
            }
        }
    }
    // End the imported turn explicitly. The next native event must allocate
    // a sequence number beyond the entire transcript, including this marker.
    seq += 1;
    let idle = json!({"time":{"created":now},"outcome":"succeeded"});
    message.execute(params![
        native_id("msg", now),
        id,
        "idle",
        seq,
        now,
        idle.to_string()
    ])?;
    db.execute(
        "INSERT INTO event_sequence(aggregate_id,seq) VALUES(?1,?2)",
        params![id, seq],
    )?;
    Ok((id.clone(), format!("opencode --session {id}")))
}
