mod tools;
mod v2;
use super::*;
use rusqlite::{params, OptionalExtension};

pub(super) struct OpenCode;
const SESSIONS:&str="SELECT id,title,directory,time_updated FROM session WHERE parent_id IS NULL AND time_archived IS NULL AND revert IS NULL";
impl Store for OpenCode {
    fn name(&self) -> &'static str {
        "opencode"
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
        let mut times = ReplyTimes::new();
        let modern = v2::present(&db)?;
        let mut query = |sql: &str, old: bool, issues: &mut ScanIssues| -> Result<()> {
            let mut stmt = db.prepare(sql)?;
            let mut rows = stmt.query([window.since])?;
            while let Some(row) = rows.next()? {
                let Ok((id, data)) = reply_data(row) else {
                    issues.record("opencode", "transcript");
                    continue;
                };
                if old && data["role"] != "assistant" {
                    continue;
                }
                let Some(time) = window.event_time(data["time"]["completed"].as_i64()) else {
                    continue;
                };
                if data["finish"] == "stop"
                    && data["error"].is_null()
                    && data["providerID"] != "turnraft"
                    && data["model"]["providerID"] != "turnraft"
                {
                    times
                        .entry(id)
                        .and_modify(|t| *t = (*t).max(time))
                        .or_insert(time);
                }
            }
            Ok(())
        };
        if modern {
            let sql="SELECT m.session_id,m.data FROM session_message m JOIN session_v2 s ON m.session_id=s.id
                WHERE m.time_updated>?1 AND m.type='assistant' AND s.parent_id IS NULL AND s.time_archived IS NULL AND s.revert IS NULL";
            if query(sql, false, issues).is_err() {
                issues.record("opencode", "store");
            }
        }
        if !modern || legacy(&db)? {
            let mut sql=String::from("SELECT m.session_id,m.data FROM message m JOIN session s ON m.session_id=s.id
                WHERE m.time_updated>?1 AND s.parent_id IS NULL AND s.time_archived IS NULL AND s.revert IS NULL");
            if modern {
                sql.push_str(" AND NOT EXISTS(SELECT 1 FROM session_v2 n WHERE n.id=s.id)");
            }
            if query(&sql, true, issues).is_err() {
                issues.record("opencode", "store");
            }
        }
        Ok(times)
    }
    fn list(&self, path: &Path, issues: &mut ScanIssues) -> Result<Vec<Summary>> {
        let db = open(path, false)?;
        if !v2::present(&db)? {
            return list_db(self.name(), &db, SESSIONS, issues);
        }
        // Upgrading OpenCode can leave both generations in one database.
        // Never resurrect an archived or reverted v2 ID from the old table.
        let mut sql = v2::SESSIONS.to_owned();
        if legacy(&db)? {
            sql.push_str(" UNION ALL ");
            sql.push_str(SESSIONS);
            sql.push_str(" AND NOT EXISTS (SELECT 1 FROM session_v2 n WHERE n.id=session.id)");
        }
        list_db(self.name(), &db, &sql, issues)
    }
    fn read(&self, path: &Path, id: &str) -> Result<Chat> {
        let mut db = open(path, false)?;
        let tx = db.transaction()?;
        self.load(&tx, id)
    }
}

fn uses_v2(db: &Connection, id: &str) -> Result<bool> {
    Ok(v2::present(db)?
        && db.query_row(
            "SELECT EXISTS(SELECT 1 FROM session_v2 WHERE id=?1)",
            [id],
            |r| r.get::<_, bool>(0),
        )?)
}

fn has_workspace(db: &Connection) -> Result<bool> {
    Ok(db.query_row(
        "SELECT EXISTS(SELECT 1 FROM pragma_table_info('session') WHERE name='workspace_id')",
        [],
        |r| r.get(0),
    )?)
}

pub(crate) struct ResumeSource {
    pub chat: Chat,
    pub v2: bool,
    pub pinned: Option<String>,
    pub recorded: Option<String>,
    pub project_id: Option<String>,
}

// Read routing metadata and the transcript in the same SQLite snapshot.
// The portable Chat deliberately omits provider fields and client overrides.
pub(crate) fn resume_source(path: &Path, id: &str) -> Result<ResumeSource> {
    let mut db = open(path, false)?;
    let tx = db.transaction()?;
    let chat = OpenCode.load(&tx, id)?;
    let v2 = uses_v2(&tx, id)?;
    let session = if v2 {
        "SELECT project_id,workspace_id IS NULL,model FROM session_v2 WHERE id=?1"
    } else if has_workspace(&tx)? {
        "SELECT project_id,workspace_id IS NULL,NULL FROM session WHERE id=?1"
    } else {
        "SELECT project_id,1,NULL FROM session WHERE id=?1"
    };
    let (project_id, local, pinned) = tx.query_row(session, [id], |r| {
        Ok((r.get(0)?, r.get::<_, bool>(1)?, r.get(2)?))
    })?;
    ensure!(local, "OpenCode workspace is not local");
    let query = if v2 {
        "SELECT data -> '$.model' FROM session_message
         WHERE session_id=?1 AND type='assistant' ORDER BY seq DESC LIMIT 1"
    } else {
        "SELECT data -> '$.model' FROM message
         WHERE session_id=?1 AND json_extract(data,'$.role')='user'
         ORDER BY time_created DESC,id DESC LIMIT 1"
    };
    let recorded = tx
        .query_row(query, [id], |r| r.get(0))
        .optional()?
        .flatten();
    Ok(ResumeSource {
        chat,
        v2,
        pinned,
        recorded,
        project_id,
    })
}

// OpenCode sorts parts by ID. Keep a sortable prefix even for equal timestamps.
fn native_id(prefix: &str, stamp: i64) -> String {
    let random = Uuid::new_v4().simple().to_string();
    format!(
        "{prefix}_{:012x}{}",
        (stamp as u64).wrapping_mul(4096) & 0xffffffffffff,
        &random[..14]
    )
}
impl Writer for OpenCode {
    fn format(&self) -> Format {
        Format {
            tools: Tools::Parts,
            images: true,
        }
    }
    fn check_project(&self, db: &Connection, project: &Path) -> Result<bool> {
        Ok(!v2::present(db)? || v2::project(db, project)?.is_some())
    }
    fn check(&self, db: &Connection) -> Result<()> {
        if v2::present(db)? {
            return v2::check(db);
        }
        db.prepare(SESSIONS)?;
        db.prepare("SELECT project_id,slug,version FROM session LIMIT 0")?;
        db.prepare("SELECT id,worktree,time_created,time_updated,sandboxes FROM project LIMIT 0")?;
        db.prepare("SELECT m.id,m.session_id,m.data,m.time_created,m.time_updated,p.data,p.id,p.session_id,p.time_created,p.time_updated FROM message m JOIN part p ON m.id=p.message_id LIMIT 0")?;
        Ok(())
    }
    fn load(&self, db: &Connection, id: &str) -> Result<Chat> {
        if uses_v2(db, id)? {
            return v2::load(db, id);
        }
        let dir: String = unique_project(db, &format!("{SESSIONS} AND id=?1"), id)?;
        let mut chat = Chat {
            project: dir.into(),
            ..Default::default()
        };
        let mut stmt=db.prepare("SELECT m.id,m.time_created,m.data,p.data FROM message m LEFT JOIN part p ON p.message_id=m.id AND p.session_id=m.session_id WHERE m.session_id=?1 ORDER BY m.time_created,m.id,p.id")?;
        let mut rows = stmt.query([id])?;
        let mut batch = tools::Batch::default();
        let mut current = String::new();
        let mut who = None;
        let mut parts = Vec::new();
        let mut when = None;
        while let Some(row) = rows.next()? {
            let mid: String = row.get(0)?;
            if mid != current {
                batch.finish(&mut chat);
                if let Some(r) = who {
                    plain(&mut chat, r, parts.join("\n"), when);
                }
                parts.clear();
                current = mid;
                when = Some(row.get(1)?);
                let meta: Value = serde_json::from_str(&row.get::<_, String>(2)?)?;
                who = role(meta["role"].as_str().unwrap_or_default());
                if meta["summary"] == true || meta["error"].is_object() {
                    who = None;
                }
            }
            let Some(data) = row.get::<_, Option<String>>(3)? else {
                continue;
            };
            let p: Value = serde_json::from_str(&data)?;
            let tool = p["type"] == "tool"
                && who == Some(Role::Assistant)
                && p["ignored"] != true
                && p["synthetic"] != true;
            if !tool {
                batch.finish(&mut chat);
            }
            if let Some(r) = who {
                if !matches!(
                    p["type"].as_str(),
                    Some("text" | "step-start" | "step-finish")
                ) {
                    plain(&mut chat, r, parts.join("\n"), when);
                    parts.clear();
                }
            }
            match p["type"].as_str() {
                Some("text") if who.is_some() && p["synthetic"] != true && p["ignored"] != true => {
                    parts.push(
                        p["text"]
                            .as_str()
                            .context("Invalid OpenCode text")?
                            .to_owned(),
                    )
                }
                Some("tool") if tool => batch.push(&mut chat, &p, when),
                Some("file") if who.is_some() && p["ignored"] != true && p["synthetic"] != true => {
                    chat.push_attachment(&p, who.unwrap(), when)
                }
                Some("reasoning") if who == Some(Role::Assistant) => chat.push_summary(&p, when),
                Some("step-start" | "step-finish") => {}
                _ => chat.skipped.other += 1,
            }
        }
        batch.finish(&mut chat);
        if let Some(r) = who {
            plain(&mut chat, r, parts.join("\n"), when);
        }
        Ok(chat)
    }
    fn insert(&self, db: &Connection, chat: &Chat) -> Result<(String, String)> {
        if v2::present(db)? {
            return v2::insert(db, chat);
        }
        let cwd = chat.project.to_str().context("Non-UTF8 path")?;
        let now = time();
        let id = native_id("ses", now);
        let (project,root)=db.query_row("SELECT id,worktree FROM project WHERE worktree=?1 OR (worktree!='/' AND substr(?1,1,length(worktree)+1)=worktree||'/') ORDER BY length(worktree) DESC LIMIT 1",[cwd],|r|Ok((r.get::<_,String>(0)?,r.get::<_,String>(1)?))).optional()?.unwrap_or(("global".into(),"/".into()));
        if project == "global" {
            db.execute("INSERT INTO project (id,worktree,time_created,time_updated,sandboxes) VALUES ('global','/',?1,?1,'[]') ON CONFLICT(id) DO NOTHING",[now])?;
        }
        let version: String = db
            .query_row(
                "SELECT version FROM session ORDER BY time_updated DESC LIMIT 1",
                [],
                |r| r.get(0),
            )
            .optional()?
            .unwrap_or_else(|| "1.3.3".into());
        db.execute("INSERT INTO session(id,project_id,slug,directory,title,version,time_created,time_updated) VALUES(?1,?2,?3,?4,?5,?6,?7,?7)",params![id,project,format!("turnraft-{}",&id[16..]),cwd,title(chat),version,now])?;
        // Non-Git directories share "global". A project ID alone cannot
        // establish that the previous session belongs to this workspace.
        let selected = crate::config::opencode_review::copy_model(&chat.project, || {
            let workspace = has_workspace(db).ok()?;
            let scope = if workspace { "AND s.workspace_id IS NULL" } else { "" };
            db.query_row(&format!(
                "SELECT json_extract(m.data,'$.model.providerID'),json_extract(m.data,'$.model.modelID')
                 FROM session s JOIN message m ON m.session_id=s.id
                 WHERE s.project_id=?1 AND s.directory=?2 AND s.parent_id IS NULL
                 AND s.time_archived IS NULL AND s.revert IS NULL {scope}
                 AND coalesce(s.slug,'') NOT LIKE 'turnraft-%'
                 AND CASE WHEN json_valid(m.data) THEN json_extract(m.data,'$.role')='user' END
                 ORDER BY m.time_created DESC,m.id DESC LIMIT 1"),params![project,cwd],
                |r| Ok((r.get::<_,String>(0)?,r.get::<_,String>(1)?))
            ).ok()
        }).unwrap_or_else(||("turnraft".into(),"imported".into()));
        let mut parent = String::new();
        let mut last = 0i64;
        let mut iter = chat.messages.iter().peekable();
        while let Some(m) = iter.next() {
            let ts =
                m.ts.unwrap_or(now)
                    .max(last.checked_add(1).context("OpenCode timestamp overflow")?);
            last = ts;
            let mid = native_id("msg", ts);
            let parts = match &m.detail {
                Some(Detail::Call { .. }) => tools::encode(m, &mut iter, &id, &mid, ts)?,
                Some(Detail::Image { mime, data }) => {
                    vec![
                        json!({"type":"file","mime":mime,"url":format!("data:{mime};base64,{data}")}),
                    ]
                }
                None => vec![json!({"type":"text","text":m.text})],
                _ => anyhow::bail!("Unexpected OpenCode record"),
            };
            let data = match m.role {
                Role::User => {
                    parent = mid.clone();
                    json!({"role":"user","agent":"build","model":{"providerID":selected.0,"modelID":selected.1},"time":{"created":ts}})
                }
                Role::Assistant => {
                    json!({"role":"assistant","time":{"created":ts,"completed":ts},"parentID":parent,"modelID":"imported","providerID":"turnraft","mode":"build","agent":"build","path":{"cwd":cwd,"root":root},"cost":0,"tokens":{"total":0,"input":0,"output":0,"reasoning":0,"cache":{"read":0,"write":0}},"finish":"stop"})
                }
            };
            db.execute("INSERT INTO message(id,session_id,time_created,time_updated,data) VALUES(?1,?2,?3,?3,?4)",params![mid,id,ts,data.to_string()])?;
            // OpenCode reads a message's parts in lexicographic ID order.
            let mut ids: Vec<_> = parts.iter().map(|_| native_id("prt", ts)).collect();
            ids.sort_unstable();
            for (pid, part) in ids.into_iter().zip(parts) {
                db.execute("INSERT INTO part(id,message_id,session_id,time_created,time_updated,data) VALUES(?1,?2,?3,?4,?4,?5)",params![pid,mid,id,ts,part.to_string()])?;
            }
        }
        Ok((id.clone(), format!("opencode --session {id}")))
    }
}

fn legacy(db: &Connection) -> Result<bool> {
    Ok(db.query_row(
        "SELECT COUNT(*)=2 FROM sqlite_master WHERE type='table' AND name IN ('session','message')",
        [],
        |r| r.get(0),
    )?)
}

const LEGACY_USAGE: &str = "SELECT m.time_created,s.directory,CAST(m.session_id AS TEXT),m.data,NULL FROM message m JOIN session s ON s.id=m.session_id";

pub(crate) fn usage_sql(db: &Connection) -> Result<String> {
    if !v2::present(db)? {
        return Ok(LEGACY_USAGE.into());
    }
    let mut sql = v2::USAGE.to_owned();
    if legacy(db)? {
        sql.push_str(" UNION ALL ");
        sql.push_str(LEGACY_USAGE);
        sql.push_str(" WHERE NOT EXISTS (SELECT 1 FROM session_v2 n WHERE n.id=s.id)");
    }
    Ok(sql)
}

// Resolve the authoritative projection before filtering by directory. A
// different v2 workspace must never fall back to the older v1 copy.
pub(crate) fn linked_usage_sql(db: &Connection, id: &str, workspace: &str) -> Result<String> {
    let modern = v2::present(db)?
        && db.query_row(
            "SELECT EXISTS(SELECT 1 FROM session_v2 WHERE id=?1)",
            [id],
            |row| row.get::<_, bool>(0),
        )?;
    let (table, query, join) = if modern {
        ("session_v2", v2::USAGE, "AND")
    } else {
        ("session", LEGACY_USAGE, "WHERE")
    };
    let directory: String = db.query_row(
        &format!("SELECT min(directory) FROM {table} WHERE id=?1 HAVING count(*)=1"),
        [id],
        |row| row.get(0),
    )?;
    ensure!(directory == workspace, "OpenCode workspace changed");
    Ok(format!("{query} {join} m.session_id=?1 AND s.directory=?2"))
}
