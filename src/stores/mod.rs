//! Structured stores join the same preview and copy pipeline as JSONL adapters.
mod cursor;
mod new_qoder;
mod opencode;
mod trae;

use crate::{Chat, Detail, Format, Message, Preservation, Receipt, Role, Summary, Tools};
use anyhow::{ensure, Context, Result};
use rusqlite::{Connection, OpenFlags, TransactionBehavior};
use serde_json::{json, Value};
use sha2::{Digest, Sha256};
use std::path::Path;
use uuid::Uuid;

pub(crate) static STORES: &[&dyn Store] = &[
    &opencode::OpenCode,
    &new_qoder::NewQoder,
    &trae::Trae,
    &cursor::Cursor,
];

// Each ID is requested at most once per catalog scan or validated selection.
pub(crate) type BatchReader = Box<dyn FnMut(&str) -> Result<Chat>>;

pub(crate) trait Store: Sync {
    fn name(&self) -> &'static str;
    // Return the session directory for file-backed stores. Other stores use
    // the configured path directly as a database file.
    fn session_directory(&self, _home: &Path) -> Option<std::path::PathBuf> {
        None
    }
    fn list(&self, path: &Path) -> Result<Vec<Summary>>;
    fn read(&self, path: &Path, id: &str) -> Result<Chat>;
    fn batch_reader(&'static self, path: &Path) -> Result<BatchReader> {
        let path = path.to_owned();
        Ok(Box::new(move |id| self.read(&path, id)))
    }
    fn writer(&self) -> Option<&dyn Writer> {
        None
    }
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
    fn ready(&self, path: &Path, chat: &Chat) -> bool {
        self.starts_with_user(chat, &[]) && open(path, true).and_then(|db| self.check(&db)).is_ok()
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
        let version = copy.content_version()?;
        slot.publish(&id, &version, || Ok(tx.commit()?))?;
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

// The two desktop databases store a call and its final state in one part.
fn joined(
    chat: &mut Chat,
    name: &Value,
    id: &Value,
    input: &Value,
    result: Option<(&Value, bool)>,
    ts: Option<i64>,
) {
    chat.push_tool(Message::call(name, id, input, ts));
    if let Some((output, error)) = result {
        let m = Message::result(id, output, error, ts, &mut chat.skipped);
        chat.push_tool(m);
    }
}
fn joined_result<'a>(
    messages: &mut std::slice::Iter<'a, Message>,
    id: &str,
) -> Result<(&'a str, bool)> {
    let result = messages.next().context("Missing tool result")?;
    match &result.detail {
        Some(Detail::Result {
            id: other, error, ..
        }) if other == id => Ok((&result.text, *error)),
        _ => anyhow::bail!("Unexpected tool result"),
    }
}
