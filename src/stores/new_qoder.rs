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
    fn list(&self, path: &Path) -> Result<Vec<Summary>> {
        let db = open(path, false)?;
        let mut stmt = db.prepare(SESSIONS)?;
        let rows = stmt.query_map([], |r| {
            Ok(Summary {
                key: key(self.name(), &r.get::<_, String>(0)?),
                app: self.name(),
                title: r.get(1)?,
                project: r.get::<_, String>(2)?.into(),
                updated: r.get(3)?,
            })
        })?;
        Ok(rows.collect::<rusqlite::Result<_>>()?)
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
const INSERT_SEGMENT:&str="INSERT INTO chat_session_search_segments(session_id,message_id,turn_id,sequence,position,segment_id,text,normalized_text) VALUES(?1,?2,?3,?4,0,?5,?6,?7)";
fn uuid() -> String {
    Uuid::new_v4().to_string()
}

impl Writer for NewQoder {
    fn format(&self) -> Format {
        Format {
            tools: Tools::Joined,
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
        let dir: String =
            db.query_row(&format!("{SESSIONS} AND session_id=?1"), [id], |r| r.get(2))?;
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
            for block in payload["parts"]
                .as_array()
                .context("Unsupported New Qoder message")?
            {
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
                        joined(
                            &mut chat,
                            &tool["name"],
                            &tool["id"],
                            &tool["input"],
                            result,
                            ts,
                        );
                    }
                    Some("image" | "file") => chat.push_attachment(block, who, ts),
                    Some("thinking" | "reasoning") => chat.push_summary(block, ts),
                    Some(kind) if kind.contains("tool") => chat.skipped.tools += 1,
                    _ => chat.skipped.other += 1,
                }
            }
            plain(&mut chat, who, texts.join("\n"), Some(row.get(1)?));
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
        let mut iter = chat.messages.iter();
        while let Some(m) = iter.next() {
            let ts = m.ts.unwrap_or(now);
            let part_id = uuid();
            let (part, segment) = match &m.detail {
                Some(Detail::Call { id, name }) => {
                    let (output, error) = joined_result(&mut iter, id)?;
                    let input: Value = serde_json::from_str(&m.text)?;
                    let status = if error { "failed" } else { "completed" };
                    (
                        json!({"id":part_id,"type":"tool","tool":{"id":id,"name":name,"input":input,"parentToolUseId":null,"status":status,"response":output}}),
                        name.as_str(),
                    )
                }
                None => (
                    json!({"id":part_id,"type":"text","text":m.text,"parentToolUseId":null}),
                    m.text.as_str(),
                ),
                _ => anyhow::bail!("Unexpected New Qoder record"),
            };
            let mut payload = json!({"parts":[part]});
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
                    payload["forkBoundaryProviderId"] = json!(format!("msg_{part_id}"));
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
            db.execute(
                INSERT_MESSAGE,
                params![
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
                ],
            )?;
            db.execute(
                INSERT_SEGMENT,
                params![id, mid, turn, seq, part_id, segment, segment.to_lowercase()],
            )?;
        }
        Ok((id, String::new()))
    }
}
