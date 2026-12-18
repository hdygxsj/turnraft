//! Local session discovery, preview, and copy-only migration.
mod adapters;
mod project;
mod stores;
pub use project::{Outcome, ProjectItem, Selection};
use stores::STORES;

use adapters::{adapter, Adapter, ADAPTERS};
use anyhow::{bail, ensure, Context, Result};
use chrono::Utc;
use serde::Serialize;
use serde_json::Value;
use sha2::{Digest, Sha256};
use std::{
    collections::HashMap,
    fs::{self, File},
    io::{BufRead, BufReader, Read, Write},
    path::{Component, Path, PathBuf},
    time::UNIX_EPOCH,
};
use uuid::Uuid;
use walkdir::WalkDir;

#[derive(Clone, Copy, Debug, Eq, PartialEq, Serialize)]
#[serde(rename_all = "lowercase")]
pub enum Role {
    User,
    Assistant,
}
#[derive(Debug, Serialize)]
pub struct Message {
    pub role: Role,
    pub text: String,
    pub ts: Option<i64>,
}
#[derive(Debug, Default, Serialize)]
pub struct Skipped {
    pub tools: usize,
    pub reasoning: usize,
    pub other: usize,
}
#[derive(Debug, Default, Serialize)]
pub struct Chat {
    pub project: PathBuf,
    pub messages: Vec<Message>,
    pub skipped: Skipped,
}
#[derive(Serialize)]
pub struct Summary {
    pub key: String,
    pub app: &'static str,
    pub title: String,
    pub project: PathBuf,
    pub updated: u64,
}
#[derive(Serialize)]
pub struct Catalog {
    pub sessions: Vec<Summary>,
    pub unreadable: usize,
}
#[derive(Serialize)]
pub struct Preview {
    pub key: String,
    pub version: String,
    pub chat: Chat,
    pub targets: Vec<&'static str>,
    pub blocked: Option<&'static str>,
}
#[derive(Serialize)]
pub struct Receipt {
    pub id: String,
    pub app: String,
    pub path: PathBuf,
    pub project: PathBuf,
    pub count: usize,
    pub resume: String,
}

pub struct Library {
    homes: HashMap<&'static str, PathBuf>,
}
struct Source {
    key: String,
    path: PathBuf,
    app: &'static dyn Adapter,
}

fn home(variable: &str, default: PathBuf) -> PathBuf {
    std::env::var_os(variable)
        .filter(|v| !v.is_empty())
        .map(PathBuf::from)
        .unwrap_or(default)
}

impl Library {
    pub fn local() -> Result<Self> {
        let base = dirs::home_dir().context("Cannot locate your home directory")?;
        let support = base.join("Library/Application Support");
        let mut lib = Self::new(
            home("CLAUDE_CONFIG_DIR", base.join(".claude")),
            home("CODEX_HOME", base.join(".codex")),
        );
        let data = home("XDG_DATA_HOME", base.join(".local/share"));
        lib.homes.extend([
            ("cursor", home("TURNRAFT_CURSOR_HOME", base.clone())),
            (
                "qoder-cli",
                home(
                    "TURNRAFT_QODER_HOME",
                    home("QODER_CONFIG_DIR", base.join(".qoder")),
                ),
            ),
            (
                "new-qoder",
                home(
                    "TURNRAFT_NEW_QODER_DB",
                    support.join("com.qoder.app.stable/main.sqlite"),
                ),
            ),
            (
                "opencode",
                home("TURNRAFT_OPENCODE_DB", data.join("opencode/opencode.db")),
            ),
            (
                "trae",
                home(
                    "TURNRAFT_TRAE_STORAGE",
                    support.join("Trae/User/workspaceStorage"),
                ),
            ),
        ]);
        Ok(lib)
    }
    pub fn new(claude: PathBuf, codex: PathBuf) -> Self {
        Self {
            homes: HashMap::from([("claude", claude), ("codex", codex)]),
        }
    }

    // Neither the CLI nor the webview may submit arbitrary filesystem paths.
    fn sources(&self) -> (Vec<Source>, usize) {
        let mut sources = vec![];
        let mut unreadable = 0;
        for &app in ADAPTERS {
            let Some(home) = self.homes.get(app.name()) else {
                continue;
            };
            let root = home.join(app.root());
            if root.is_symlink() || !root.is_dir() {
                continue;
            }
            for entry in WalkDir::new(&root).follow_links(false).max_depth(4) {
                let Ok(e) = entry else {
                    unreadable += 1;
                    continue;
                };
                let p = e.path();
                if !e.file_type().is_file()
                    || p.extension().is_none_or(|x| x != "jsonl")
                    || !app.matches(p.strip_prefix(&root).unwrap())
                {
                    continue;
                }
                let Some(stem) = p.file_stem().and_then(|x| x.to_str()) else {
                    continue;
                };
                let Some(id) = stem
                    .get(stem.len().saturating_sub(36)..)
                    .and_then(|v| Uuid::parse_str(v).ok())
                else {
                    continue;
                };
                sources.push(Source {
                    app,
                    key: format!("{}:{id}", app.name()),
                    path: p.to_owned(),
                });
            }
        }
        (sources, unreadable)
    }

    pub fn list(&self) -> Catalog {
        let (files, mut unreadable) = self.sources();
        let mut sessions = Vec::new();
        for file in files {
            match summarize(file) {
                Ok(Some(row)) => sessions.push(row),
                Ok(None) => {}
                Err(_) => unreadable += 1,
            }
        }
        for &store in STORES {
            let Some(path) = self.homes.get(store.name()).filter(|p| p.exists()) else {
                continue;
            };
            match store.list(path) {
                Ok(rows) => sessions.extend(rows),
                Err(_) => unreadable += 1,
            }
        }
        sessions.sort_by_key(|s| std::cmp::Reverse(s.updated));
        Catalog {
            sessions,
            unreadable,
        }
    }

    fn find(&self, key: &str) -> Result<Source> {
        let mut matches = self.sources().0.into_iter().filter(|s| s.key == key);
        let file = matches
            .next()
            .context("Session not found. Refresh the list.")?;
        ensure!(
            matches.next().is_none(),
            "Duplicate session ID. Resolve the duplicate files first."
        );
        Ok(file)
    }

    pub fn preview(&self, key: &str) -> Result<Preview> {
        let (source, id) = key.split_once(':').context("Invalid session key")?;
        let (chat, version) = if let Some(store) = STORES.iter().find(|s| s.name() == source) {
            let path = self.homes.get(source).context("Source unavailable")?;
            stores::read(*store, path, id)?
        } else {
            let file = self.find(key)?;
            read(file.app, &file.path)?
        };
        let mut targets = Vec::new();
        let blocked = if !chat.messages.iter().any(|m| m.role == Role::User) {
            Some("no_text")
        } else if !chat.project.is_absolute()
            || chat.project.parent().is_none()
            || !chat.project.is_dir()
        {
            Some("missing_project")
        } else {
            for &dest in ADAPTERS {
                if dest.name() == source {
                    continue;
                }
                let Some(home) = self.homes.get(dest.name()) else {
                    continue;
                };
                let rel = PathBuf::from(dest.root()).join(dest.relative_path(
                    &chat.project,
                    Uuid::nil(),
                    Utc::now(),
                ));
                if checked_directory(home, &rel, false).is_ok() {
                    targets.push(dest.name());
                }
            }
            for &store in STORES {
                if store.name() == source {
                    continue;
                }
                let Some(path) = self.homes.get(store.name()) else {
                    continue;
                };
                if store.writer().is_some_and(|w| w.ready(path, &chat)) {
                    targets.push(store.name());
                }
            }
            targets.is_empty().then_some("missing_target")
        };
        Ok(Preview {
            key: key.to_string(),
            version,
            chat,
            targets,
            blocked,
        })
    }

    pub fn migrate(&self, key: &str, to: &str, expected_version: &str) -> Result<Receipt> {
        self.publish(self.preview(key)?, to, expected_version)
    }
    fn publish(&self, plan: Preview, to: &str, expected_version: &str) -> Result<Receipt> {
        ensure!(
            expected_version == plan.version,
            "The source changed. Refresh and review the new messages."
        );
        ensure!(
            plan.targets.contains(&to),
            "Destination not available for this session"
        );
        if let Some(writer) = STORES
            .iter()
            .find(|s| s.name() == to)
            .and_then(|s| s.writer())
        {
            return writer.save(&self.homes[to], &plan.chat);
        }
        let dest = adapter(to)?;
        let home = &self.homes[to];
        let now = Utc::now();
        let id = Uuid::new_v4();
        let relative =
            PathBuf::from(dest.root()).join(dest.relative_path(&plan.chat.project, id, now));
        let dir = checked_directory(home, &relative, true)?;
        let path = dir.join(relative.file_name().context("Invalid destination")?);
        let mut tmp = tempfile::NamedTempFile::new_in(&dir)?;
        dest.encode(&mut tmp, home, id, &plan.chat, now)?;
        tmp.flush()?;
        tmp.as_file().sync_all()?;

        // Re-open what we wrote using the destination reader before publishing it.
        let (copy, _) = read(dest, tmp.path())?;
        verify(&plan.chat, &copy)?;
        tmp.persist_noclobber(&path)?;
        Ok(Receipt {
            id: id.to_string(),
            app: to.to_string(),
            path,
            project: copy.project,
            count: copy.messages.len(),
            resume: dest.resume(id),
        })
    }
}

// Reject symlinks below the configured home, including redirects to another project.
fn checked_directory(home: &Path, relative: &Path, create: bool) -> Result<PathBuf> {
    let mut dir = home.canonicalize()?;
    ensure!(
        dir.is_dir() && !dir.metadata()?.permissions().readonly(),
        "Destination home is not writable"
    );
    for part in relative.parent().context("Missing directory")?.components() {
        let Component::Normal(name) = part else {
            bail!("Unsafe destination path")
        };
        dir.push(name);
        if create {
            if let Err(e) = fs::create_dir(&dir) {
                if e.kind() != std::io::ErrorKind::AlreadyExists {
                    return Err(e.into());
                }
            }
        }
        match dir.symlink_metadata() {
            Ok(meta) => ensure!(
                meta.is_dir() && !meta.permissions().readonly(),
                "Unsafe or read-only destination directory"
            ),
            Err(e) if !create && e.kind() == std::io::ErrorKind::NotFound => {}
            Err(e) => return Err(e.into()),
        }
    }
    Ok(dir)
}

fn summarize(source: Source) -> Result<Option<Summary>> {
    let f = File::open(source.path)?;
    let updated = f
        .metadata()?
        .modified()?
        .duration_since(UNIX_EPOCH)
        .unwrap_or_default()
        .as_millis() as u64;
    let mut project = PathBuf::new();
    let mut title = String::new();
    // Bound list I/O even when rollouts contain huge tool outputs.
    for l in BufReader::new(f.take(512 * 1024)).lines().take(220) {
        let Ok(v) = serde_json::from_str::<Value>(&l?) else {
            continue;
        };
        if v["isSidechain"] == true || v["payload"]["source"].get("subagent").is_some() {
            return Ok(None);
        }
        if let Some(cwd) = v["cwd"].as_str().or_else(|| v["payload"]["cwd"].as_str()) {
            project = cwd.into();
        }
        let text = match v["type"].as_str() {
            Some("user") if v["isMeta"] != true => Some(&v["message"]["content"]),
            Some("response_item") if v["payload"]["role"] == "user" => {
                Some(&v["payload"]["content"])
            }
            Some("event_msg") if v["payload"]["type"] == "user_message" => {
                Some(&v["payload"]["message"])
            }
            _ => None,
        };
        if let Some(m) =
            text.and_then(|v| adapters::visible(Role::User, v, None, &mut Skipped::default()))
        {
            title = m
                .text
                .split_whitespace()
                .collect::<Vec<_>>()
                .join(" ")
                .chars()
                .take(112)
                .collect();
            break;
        }
    }
    Ok(Some(Summary {
        key: source.key,
        app: source.app.name(),
        project,
        updated,
        title,
    }))
}

fn read(app: &dyn Adapter, path: &Path) -> Result<(Chat, String)> {
    const LIMIT: u64 = 256 * 1024 * 1024;
    let file = File::open(path)?;
    let meta = file.metadata()?;
    ensure!(meta.len() <= LIMIT, "Session larger than 256 MiB");
    let mut reader = app.reader();
    let mut digest = Sha256::new();
    let mut input = BufReader::new(&file).take(LIMIT + 1);
    let mut line = String::new();
    let mut number = 0;
    while input.read_line(&mut line)? > 0 {
        number += 1;
        digest.update(line.as_bytes());
        if !line.trim().is_empty() {
            let v: Value = serde_json::from_str(&line).with_context(|| {
                format!("Invalid JSON on line {number}. No partial copy was made.")
            })?;
            ensure!(v.is_object(), "Invalid session record at line {number}");
            reader.accept(v)?;
        }
        line.clear();
    }
    let after = file.metadata()?;
    ensure!(
        input.limit() > 0 && after.len() == meta.len() && after.modified()? == meta.modified()?,
        "The source is changing. Try again when it is idle."
    );
    Ok((reader.finish()?, format!("{:x}", digest.finalize())))
}

fn verify(source: &Chat, copy: &Chat) -> Result<()> {
    ensure!(
        copy.project == source.project
            && copy.messages.len() == source.messages.len()
            && copy
                .messages
                .iter()
                .zip(&source.messages)
                .all(|(a, b)| a.role == b.role && a.text == b.text),
        "The destination did not preserve the conversation. No session was created."
    );
    Ok(())
}

mod usage;
pub use usage::Usage;
pub mod config;
