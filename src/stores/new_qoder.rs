use super::*;
use rusqlite::params;

pub(super) struct NewQoder;
const SESSIONS:&str="SELECT session_id,title,cwd,updated_at FROM chat_sessions WHERE deleted_at IS NULL AND coalesce(archived,0)=0 AND coalesce(session_kind,'standard')='standard' AND execution_kind='local'";
impl Store for NewQoder {
    fn name(&self) -> &'static str {
        "new-qoder"
    }
    fn writer(&self) -> Option<&dyn Writer> {
        Some(self)
    }
    fn replies(
        &self,
        path: &Path,
        window: crate::desk::Window,
        issues: &mut ScanIssues,
    ) -> Result<ReplyTimes> {
        let db = open(path, false)?;
        let mut stmt=db.prepare(&format!("SELECT m.session_id,m.payload_json FROM chat_session_messages m
            JOIN ({SESSIONS}) s ON s.session_id=m.session_id
            WHERE m.updated_at>?1 AND m.role='assistant' AND m.has_visible_content=1
            AND coalesce(m.source,'')!='cli-import' AND coalesce(m.status,'') NOT IN ('pending','streaming','failed','error','cancelled','canceled')"))?;
        let mut rows = stmt.query([window.since])?;
        let mut times = ReplyTimes::new();
        while let Some(row) = rows.next()? {
            let Ok((id, data)) = reply_data(row) else {
                issues.record("new-qoder", "transcript");
                continue;
            };
            let stamp = data["completedAt"]
                .as_str()
                .and_then(|s| chrono::DateTime::parse_from_rfc3339(s).ok())
                .map(|t| t.timestamp_millis());
            let Some(time) = window.event_time(stamp) else {
                continue;
            };
            if data["parts"].as_array().is_some_and(|parts| {
                parts.iter().any(|p| {
                    p["type"] == "text"
                        && p["parentToolUseId"].is_null()
                        && p["text"].as_str().is_some_and(|s| !s.trim().is_empty())
                })
            }) {
                times
                    .entry(id)
                    .and_modify(|t| *t = (*t).max(time))
                    .or_insert(time);
            }
        }
        Ok(times)
    }
    fn list(&self, path: &Path, issues: &mut ScanIssues) -> Result<Vec<Summary>> {
        list_sql(self.name(), path, SESSIONS, issues)
    }
    fn read(&self, path: &Path, id: &str) -> Result<Chat> {
        let mut db = open(path, false)?;
        let tx = db.transaction()?;
        self.load(&tx, id)
    }
}

const INSERT_SESSION:&str="INSERT INTO chat_sessions(session_id,title,cwd,workspace_id,product_mode,execution_kind,model,permission_mode,extra_json,created_at,updated_at,execution_target_json,message_envelope_version) VALUES(?1,?2,?3,?4,'coding','local','auto','default','{\"source\":\"workspace\"}',?5,?5,?6,1)";
const INSERT_MESSAGE:&str="INSERT INTO chat_session_messages(session_id,message_id,turn_id,sequence,payload_json,source,created_at,updated_at,role,turn_started_at,has_visible_content,payload_bytes,payload_hash,payload_schema_version) VALUES(?1,?2,?3,?4,?5,'cli-import',?6,?6,?7,?8,1,?9,?10,2)";
const INSERT_WORKSPACE:&str="INSERT INTO workspaces(workspace_id,name,workspace_source,root_paths_json,product_mode,created_at,updated_at) VALUES(?1,?2,'local',?3,'coding',?4,?4)";
const INSERT_SEGMENT:&str="INSERT INTO chat_session_search_segments(session_id,message_id,turn_id,sequence,position,segment_id,text,normalized_text) VALUES(?1,?2,?3,?4,?5,?6,?7,?8)";
fn uuid() -> String {
    Uuid::new_v4().to_string()
}

impl Writer for NewQoder {
    fn format(&self) -> Format {
        Format {
            tools: Tools::Parts,
            images: false,
        }
    }
    fn check(&self, db: &Connection) -> Result<()> {
        db.prepare("SELECT workspace_id, root_paths_json, workspace_source, product_mode, archived, deleted_at FROM workspaces LIMIT 0")?;
        db.prepare(
            "SELECT role, created_at, payload_json, status FROM chat_session_messages LIMIT 0",
        )?;
        for statement in [
            SESSIONS,
            INSERT_WORKSPACE,
            INSERT_SESSION,
            INSERT_MESSAGE,
            INSERT_SEGMENT,
        ] {
            db.prepare(statement)?;
        }
        Ok(())
    }
    fn load(&self, db: &Connection, id: &str) -> Result<Chat> {
        let dir: String = unique_project(db, &format!("{SESSIONS} AND session_id=?1"), id)?;
        let mut chat = Chat {
            project: dir.into(),
            ..Default::default()
        };
        let mut stmt=db.prepare("SELECT role,created_at,payload_json,status FROM chat_session_messages WHERE session_id=?1 ORDER BY sequence")?;
        let mut rows = stmt.query([id])?;
        while let Some(row) = rows.next()? {
            let Some(who) = role(&row.get::<_, Option<String>>(0)?.unwrap_or_default()) else {
                chat.skipped.other += 1;
                continue;
            };
            let status = row.get::<_, Option<String>>(3)?.unwrap_or_default();
            ensure!(
                status != "streaming" && status != "pending",
                "Session still in progress"
            );
            let payload: Value = serde_json::from_str(&row.get::<_, String>(2)?)?;
            let ts = Some(row.get(1)?);
            let mut texts = vec![];
            let first = chat.messages.len();
            let parts = payload["parts"]
                .as_array()
                .context("Unsupported New Qoder message")?;
            for block in parts {
                if block["type"] != "text" {
                    plain(&mut chat, who, texts.join("\n"), ts);
                    texts.clear();
                }
                match block["type"].as_str() {
                    Some("text") if block["parentToolUseId"].is_null() => {
                        texts.push(block["text"].as_str().context("Invalid text block")?)
                    }
                    Some("tool")
                        if who == Role::Assistant && block["tool"]["parentToolUseId"].is_null() =>
                    {
                        let tool = &block["tool"];
                        let result = match tool["status"].as_str() {
                            Some("completed") => Some((&tool["response"], false)),
                            Some("failed") => Some((&tool["response"], true)),
                            _ => None,
                        };
                        chat.push_tool(Message::call(
                            &tool["name"],
                            &tool["id"],
                            &tool["input"],
                            ts,
                        ));
                        if let Some((output, error)) = result {
                            let message =
                                Message::result(&tool["id"], output, error, ts, &mut chat.skipped);
                            chat.push_tool(message);
                        }
                    }
                    Some("image" | "file") => chat.push_attachment(block, who, ts),
                    Some("thinking" | "reasoning") => chat.push_summary(block, ts),
                    Some(kind) if kind.contains("tool") => chat.skipped.tools += 1,
                    _ => chat.skipped.other += 1,
                }
            }
            plain(&mut chat, who, texts.join("\n"), ts);
            restore_parallel(
                &mut chat.messages,
                first,
                parts,
                &payload["turnraftResultOrder"],
            );
        }
        Ok(chat)
    }
    fn insert(&self, db: &Connection, chat: &Chat) -> Result<(String, String)> {
        let cwd = chat.project.to_str().context("Non-UTF8 path")?;
        let now = time();
        let id = uuid();
        let mut workspace = None;
        let mut stmt=db.prepare("SELECT workspace_id,root_paths_json FROM workspaces WHERE workspace_source='local' AND product_mode='coding' AND deleted_at IS NULL AND coalesce(archived,0)=0")?;
        let mut rows = stmt.query([])?;
        while let Some(row) = rows.next()? {
            let roots: Vec<String> = serde_json::from_str(&row.get::<_, String>(1)?)?;
            if roots.iter().any(|p| p == cwd) {
                workspace = Some(row.get::<_, String>(0)?);
                break;
            }
        }
        drop(rows);
        drop(stmt);
        let wid = if let Some(w) = workspace {
            w
        } else {
            let w = uuid();
            let name = chat
                .project
                .file_name()
                .context("Invalid workspace")?
                .to_string_lossy();
            db.execute(
                INSERT_WORKSPACE,
                params![w, name, json!([cwd]).to_string(), now],
            )?;
            w
        };
        let target_id = format!(
            "ws_{:x}",
            Sha256::digest(format!("local\0{cwd}").as_bytes())
        );
        let execution = json!({"mode":"local","host":{"id":"local","kind":"local","label":"Local"},"workspace":{"id":target_id,"path":cwd}});
        db.execute(
            INSERT_SESSION,
            params![id, title(chat), cwd, wid, now, execution.to_string()],
        )?;
        let mut turn = String::new();
        let mut started = now;
        let mut answered = false;
        let mut seq = 0;
        let mut write_message = db.prepare(INSERT_MESSAGE)?;
        let mut write_segment = db.prepare(INSERT_SEGMENT)?;
        let mut iter = chat.messages.iter().peekable();
        while let Some(m) = iter.next() {
            let ts = m.ts.unwrap_or(now);
            let mut segments = Vec::new();
            let mut payload = match &m.detail {
                Some(Detail::Call { .. }) => {
                    let pairs = parts::batch(m, &mut iter)?;
                    let mut blocks = Vec::with_capacity(pairs.len());
                    let mut order = Vec::with_capacity(pairs.len());
                    for pair in pairs {
                        let part_id = uuid();
                        let status = if pair.error { "failed" } else { "completed" };
                        blocks.push(json!({
                            "id":part_id, "type":"tool",
                            "tool":{"id":pair.id,"name":pair.name,"input":pair.input,
                                "parentToolUseId":null,"status":status,"response":pair.result.text}
                        }));
                        segments.push((part_id, pair.name));
                        order.push(pair.index);
                    }
                    let mut payload = json!({"parts":[]});
                    payload["parts"] = Value::Array(blocks);
                    if order.len() > 1 {
                        payload["turnraftResultOrder"] = json!(order);
                    }
                    payload
                }
                None => {
                    let part_id = uuid();
                    let payload = json!({"parts":[{"id":part_id,"type":"text","text":m.text,"parentToolUseId":null}]});
                    segments.push((part_id, m.text.as_str()));
                    payload
                }
                _ => anyhow::bail!("Unexpected New Qoder record"),
            };
            let (role, mid, start) = match m.role {
                Role::User => {
                    turn = uuid();
                    started = ts;
                    answered = false;
                    ("user", turn.clone(), None)
                }
                Role::Assistant => {
                    let completed =
                        chrono::DateTime::from_timestamp_millis(ts).context("Invalid timestamp")?;
                    payload["completedAt"] =
                        json!(completed.to_rfc3339_opts(chrono::SecondsFormat::Millis, true));
                    payload["forkBoundaryProviderId"] = json!(format!("msg_{}", segments[0].0));
                    let mid = if answered {
                        format!("assistant:{}", uuid())
                    } else {
                        format!("assistant:{turn}")
                    };
                    answered = true;
                    ("assistant", mid, Some(started))
                }
            };
            let body = payload.to_string();
            let digest = format!("{:x}", Sha256::digest(body.as_bytes()));
            seq += 1;
            write_message.execute(params![
                id,
                mid,
                turn,
                seq,
                body,
                ts,
                role,
                start,
                body.len(),
                digest
            ])?;
            for (position, (part_id, segment)) in segments.into_iter().enumerate() {
                let inserted = write_segment.execute(params![
                    id,
                    mid,
                    turn,
                    seq,
                    position,
                    part_id,
                    segment,
                    segment.to_lowercase()
                ])?;
                ensure!(inserted == 1, "Missing New Qoder search segment");
            }
        }
        Ok((id, String::new()))
    }
}

// Ordinary client messages are read in part order, with each result next to
// its call. Only reorder a complete, all-tool message with a valid permutation.
// No metadata can add or discard content, or move it across a message boundary.
fn restore_parallel(messages: &mut Vec<Message>, first: usize, blocks: &[Value], order: &Value) {
    let Some(positions) = order.as_array() else {
        return;
    };
    if blocks.len() < 2
        || positions.len() != blocks.len()
        || messages.len() - first != 2 * blocks.len()
        || !blocks.iter().all(|part| part["type"] == "tool")
        || !parts::valid_order(positions.iter().map(Value::as_u64))
    {
        return;
    }
    let mut results = Vec::with_capacity(blocks.len());
    for (index, message) in messages.split_off(first).into_iter().enumerate() {
        if index % 2 == 0 {
            messages.push(message);
        } else {
            results.push((positions[index / 2].as_u64(), message));
        }
    }
    results.sort_unstable_by_key(|(position, _)| *position);
    messages.extend(results.into_iter().map(|(_, result)| result));
}
