//! Structured stores join the same preview and copy pipeline as JSONL adapters.
mod cursor;
mod new_qoder;
pub(crate) mod opencode;
mod parts;
mod trae;

use crate::{
    Chat, Detail, Format, Message, Preservation, Receipt, Role, ScanIssues, Summary, Tools,
};
use anyhow::{ensure, Context, Result};
use rusqlite::{Connection, OpenFlags, TransactionBehavior};
use serde_json::{json, Value};
use sha2::{Digest, Sha256};
use std::{collections::BTreeMap, path::Path};
use uuid::Uuid;

pub(crate) static STORES: &[&dyn Store] = &[
    &opencode::OpenCode,
    &new_qoder::NewQoder,
    &trae::Trae,
    &cursor::Cursor,
];

// Each ID is requested at most once per catalog scan or validated selection.
pub(crate) type BatchReader = Box<dyn FnMut(&str) -> Result<Chat>>;

// Keep only the latest terminal event per session. Overlapping polls can
// deduplicate on session and time without retaining any conversation text.
pub(crate) type ReplyTimes = BTreeMap<String, u64>;

fn reply_data(row: &rusqlite::Row<'_>) -> Result<(String, Value)> {
    let id: String = row.get(0)?;
    ensure!(!id.trim().is_empty(), "Missing session ID");
    let data = serde_json::from_str::<Value>(row.get_ref(1)?.as_str()?)?;
    ensure!(data.is_object(), "Invalid message");
    Ok((id, data))
}

pub(crate) trait Store: Sync {
    fn name(&self) -> &'static str;
    // Return the session directory for file-backed stores. Other stores use
    // the configured path directly as a database file.
    fn session_directory(&self, _home: &Path) -> Option<std::path::PathBuf> {
        None
    }
    // An individual malformed record must not discard other sessions.
    // Return an error only when the store itself could not be scanned.
    fn replies(
        &self,
        path: &Path,
        window: crate::desk::Window,
        issues: &mut ScanIssues,
    ) -> Result<ReplyTimes>;
    fn list(&self, path: &Path, issues: &mut ScanIssues) -> Result<Vec<Summary>>;
    fn read(&self, path: &Path, id: &str) -> Result<Chat>;
    fn batch_reader(&'static self, path: &Path) -> Result<BatchReader> {
        let path = path.to_owned();
        Ok(Box::new(move |id| self.read(&path, id)))
    }
    fn writer(&self) -> Option<&dyn Writer> {
        None
    }
}

#[derive(Clone, Copy, PartialEq)]
pub(crate) enum Availability {
    Ready,
    ProjectRequired,
    Unavailable,
}

pub(crate) trait Writer: Store {
    fn format(&self) -> Format;
    fn check(&self, db: &Connection) -> Result<()>;
    fn insert(&self, db: &Connection, chat: &Chat) -> Result<(String, String)>;
    fn load(&self, db: &Connection, id: &str) -> Result<Chat>;
    fn starts_with_user(&self, chat: &Chat, excluded: &[usize]) -> bool {
        // Before the first non-image record, the record and image ordinals agree.
        chat.messages
            .iter()
            .enumerate()
            .find(|(i, m)| {
                !matches!(m.detail, Some(Detail::Image { .. }))
                    || (self.format().images && excluded.binary_search(&(i + 1)).is_err())
            })
            .is_some_and(|(_, m)| m.role == Role::User)
    }
    fn check_project(&self, _db: &Connection, _project: &Path) -> Result<bool> {
        Ok(true)
    }
    fn availability(&self, path: &Path, project: &Path) -> Result<Availability> {
        let db = open(path, true)?;
        self.check(&db)?;
        Ok(if self.check_project(&db, project)? {
            Availability::Ready
        } else {
            Availability::ProjectRequired
        })
    }
    fn save(
        &self,
        path: &Path,
        chat: &Chat,
        count: usize,
        preservation: Preservation,
        slot: &crate::copies::Slot<'_>,
    ) -> Result<Receipt> {
        let mut db = open(path, true)?;
        db.pragma_update(None, "foreign_keys", true)?;
        let tx = db.transaction_with_behavior(TransactionBehavior::Immediate)?;
        self.check(&tx)?;
        let (id, resume) = self.insert(&tx, chat)?;
        let copy = self.load(&tx, &id)?;
        crate::verify(chat, &copy)?;
        slot.publish(&id, &copy, || Ok(tx.commit()?))?;
        Ok(Receipt {
            id,
            app: self.name().into(),
            path: path.into(),
            count,
            preservation,
            project: copy.project,
            resume,
        })
    }
}

pub(crate) fn open(path: &Path, write: bool) -> Result<Connection> {
    ensure!(
        !path.is_symlink() && path.is_file(),
        "Store is missing or redirected"
    );
    let flags = if write {
        OpenFlags::SQLITE_OPEN_READ_WRITE
    } else {
        OpenFlags::SQLITE_OPEN_READ_ONLY
    };
    // macOS exposes /var and /tmp via symlinks. Normalize the configured
    // parent while keeping SQLite NOFOLLOW on the database file itself.
    let parent = path.parent().context("Missing store directory")?;
    let db_path = parent
        .canonicalize()?
        .join(path.file_name().context("No database file")?);
    let db = Connection::open_with_flags(
        db_path,
        flags | OpenFlags::SQLITE_OPEN_NO_MUTEX | OpenFlags::SQLITE_OPEN_NOFOLLOW,
    )?;
    db.busy_timeout(std::time::Duration::from_millis(1200))?;
    if write {
        ensure!(
            !db.is_readonly(rusqlite::DatabaseName::Main)?
                && !path.metadata()?.permissions().readonly(),
            "Read-only database"
        );
    }
    Ok(db)
}
// Reserve IDs before discarding malformed or incomplete entries. Otherwise
// the same key could resolve to a different conversation when a store recovers.
enum Entry<T> {
    Ready(T),
    Empty,
    Invalid(&'static str),
    Conflict(usize),
}

fn unique<T>(
    app: &'static str,
    rows: impl IntoIterator<Item = (String, Entry<T>)>,
    issues: &mut ScanIssues,
) -> BTreeMap<String, T> {
    let mut index = BTreeMap::new();
    for (id, item) in rows {
        index
            .entry(id)
            .and_modify(|previous| {
                *previous = Entry::Conflict(match previous {
                    Entry::Conflict(n) => *n + 1,
                    _ => 2,
                });
            })
            .or_insert(item);
    }
    index
        .into_iter()
        .filter_map(|(id, entry)| {
            match entry {
                Entry::Ready(value) => return Some((id, value)),
                Entry::Empty => {}
                Entry::Invalid(reason) => issues.record(app, reason),
                Entry::Conflict(n) => {
                    for _ in 0..n {
                        issues.record(app, "duplicate_id");
                    }
                }
            }
            None
        })
        .collect()
}

// Both SQLite adapters select id, title, project and updated in that order.
// A failed SQLite step invalidates the query. Conversion errors are local to a row.
fn list_sql(
    app: &'static str,
    path: &Path,
    sql: &str,
    issues: &mut ScanIssues,
) -> Result<Vec<Summary>> {
    list_db(app, &open(path, false)?, sql, issues)
}

fn list_db(
    app: &'static str,
    db: &Connection,
    sql: &str,
    issues: &mut ScanIssues,
) -> Result<Vec<Summary>> {
    let mut stmt = db.prepare(sql)?;
    let mut rows = stmt.query([])?;
    let mut entries = Vec::new();
    while let Some(row) = rows.next()? {
        let Some(id) = row
            .get::<_, String>(0)
            .ok()
            .filter(|id| !id.trim().is_empty())
        else {
            issues.record(app, "session_meta");
            continue;
        };
        let entry = match (
            row.get::<_, Option<String>>(1),
            row.get::<_, String>(2),
            row.get::<_, Option<u64>>(3),
        ) {
            (Ok(title), Ok(project), Ok(updated)) => Entry::Ready(Summary {
                key: key(app, &id),
                app,
                title: title.unwrap_or_default(),
                project: project.into(),
                updated: updated.unwrap_or_default(),
            }),
            _ => Entry::Invalid("session_meta"),
        };
        entries.push((id, entry));
    }
    Ok(unique(app, entries, issues).into_values().collect())
}

fn unique_project(db: &Connection, query: &str, id: &str) -> Result<String> {
    let mut stmt = db.prepare(query)?;
    let mut rows = stmt.query([id])?;
    let dir = rows.next()?.context("Session not found")?.get(2)?;
    ensure!(rows.next()?.is_none(), "Ambiguous session ID");
    Ok(dir)
}

fn title(chat: &Chat) -> String {
    chat.messages
        .iter()
        .find(|m| m.user_text())
        .map(|m| {
            m.text
                .split_whitespace()
                .collect::<Vec<_>>()
                .join(" ")
                .chars()
                .take(112)
                .collect()
        })
        .unwrap_or_default()
}
fn key(app: &str, id: &str) -> String {
    format!("{app}:{id}")
}
pub(crate) fn versioned(chat: Chat) -> Result<(Chat, String)> {
    let version = chat.content_version()?;
    Ok((chat, version))
}
pub(crate) fn read(store: &dyn Store, path: &Path, id: &str) -> Result<(Chat, String)> {
    versioned(store.read(path, id)?)
}
fn plain(chat: &mut Chat, role: Role, text: String, ts: Option<i64>) {
    if !text.trim().is_empty() {
        chat.messages.push(Message::plain(role, text, ts));
    }
}
fn role(s: &str) -> Option<Role> {
    match s {
        "user" => Some(Role::User),
        "assistant" => Some(Role::Assistant),
        _ => None,
    }
}
fn time() -> i64 {
    chrono::Utc::now().timestamp_millis()
}

fn folder_from_url(raw: &str) -> Option<std::path::PathBuf> {
    let url = url::Url::parse(raw).ok()?;
    if url.scheme() != "file" {
        return None;
    }
    let dir = url.to_file_path().ok()?;
    Some(dir.components().collect())
}

// SQLite can commit to the WAL without changing the database mtime.
pub(crate) fn changed(path: &Path, since: u64, app: &'static str, issues: &mut ScanIssues) -> bool {
    let mut wal = path.as_os_str().to_owned();
    wal.push("-wal");
    [path, Path::new(&wal)]
        .iter()
        .any(|p| match p.symlink_metadata() {
            Ok(m) if m.is_file() => m
                .modified()
                .ok()
                .and_then(|t| t.duration_since(std::time::UNIX_EPOCH).ok())
                .is_none_or(|t| t.as_millis() >= since as u128),
            Err(e) if e.kind() == std::io::ErrorKind::NotFound => false,
            _ => {
                // A permanently inaccessible cache must not force the caller to
                // decode every unrelated workspace on every poll.
                issues.record(app, "inaccessible");
                false
            }
        })
}
