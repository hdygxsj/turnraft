//! Local session discovery, preview, and copy-only migration.
mod activity;
mod adapters;
mod doctor;
pub use doctor::Diagnostics;
mod history;
mod image_review;
pub mod interrupt;
pub use history::{Detail, Preservation, ToolBlock, ToolIdChange, ToolIssue, ToolReason};
use history::{Format, Tools};
pub use image_review::{ImageReview, ImageStatus};
mod copies;
pub use copies::check::{CopyAdditions, CopyCheck, CopyCounts, CopyStatus};
pub use copies::review::{CopyGain, CopyReview, Related};
mod privacy;
pub use privacy::Privacy;
mod project;
mod scan;
use scan::Scan;
pub use scan::ScanIssues;
mod stores;
pub mod teams;
pub use project::{Outcome, ProjectCopy, ProjectFilter, ProjectItem, ProjectProgress, Selection};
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
    #[serde(skip_serializing_if = "Option::is_none")]
    pub detail: Option<Detail>,
    pub role: Role,
    pub text: String,
    pub ts: Option<i64>,
}
#[derive(Clone, Debug, Default, Serialize)]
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
impl Chat {
    // Use the portable record stream for lineage. A client can append local
    // settings just by opening a conversation. The separate raw file version
    // still guards writes against any change after preview.
    fn content_version(&self) -> Result<String> {
        let mut hash = Sha256::new();
        serde_json::to_writer(&mut hash, self)?;
        for m in &self.messages {
            // Inline image bytes are deliberately omitted from renderer JSON.
            if let Some(Detail::Image { data, .. }) = &m.detail {
                hash.update(Sha256::digest(data.as_bytes()));
            } else if let Some(Detail::Result { blocks, .. }) = &m.detail {
                for block in blocks {
                    if let ToolBlock::Image { data, .. } = block {
                        hash.update(Sha256::digest(data.as_bytes()));
                    }
                }
            }
        }
        Ok(format!("{:x}", hash.finalize()))
    }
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
    pub issues: ScanIssues,
}
#[derive(Serialize)]
pub struct Preview {
    #[serde(skip)]
    excluded: Vec<usize>,
    #[serde(skip)]
    hidden_records: usize,
    pub privacy: Privacy,
    pub preservation: std::collections::BTreeMap<&'static str, Preservation>,
    pub key: String,
    pub version: String,
    pub chat: Chat,
    pub targets: Vec<&'static str>,
    pub blocked: Option<&'static str>,
}
#[derive(Serialize)]
pub struct Receipt {
    pub preservation: Preservation,
    pub id: String,
    pub app: String,
    pub path: PathBuf,
    pub project: PathBuf,
    pub count: usize,
    pub resume: String,
}

pub struct Library {
    journal: copies::Journal,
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

// XDG variables must be absolute. Relative values could accidentally point
// into a workspace when a user starts the CLI there.
fn xdg_root(variable: &str, fallback: PathBuf) -> PathBuf {
    std::env::var_os(variable)
        .map(PathBuf::from)
        .filter(|p| p.is_absolute())
        .unwrap_or(fallback)
}

fn config_root(base: &Path) -> PathBuf {
    xdg_root("XDG_CONFIG_HOME", base.join(".config"))
}

fn desktop_config_root(base: &Path) -> PathBuf {
    if cfg!(target_os = "linux") {
        config_root(base)
    } else {
        base.join("Library/Application Support")
    }
}

impl Library {
    pub fn local() -> Result<Self> {
        let base = dirs::home_dir().context("Cannot locate your home directory")?;
        let support = desktop_config_root(&base);
        let mut lib = Self::new(
            home("CLAUDE_CONFIG_DIR", base.join(".claude")),
            home("CODEX_HOME", base.join(".codex")),
        );
        lib.journal = copies::Journal::local(base.join(".turnraft"));
        let data = xdg_root("XDG_DATA_HOME", base.join(".local/share"));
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
            journal: copies::Journal::default(),
            homes: HashMap::from([("claude", claude), ("codex", codex)]),
        }
    }

    // Neither the CLI nor the webview may submit arbitrary filesystem paths.
    fn sources(&self) -> (Vec<Source>, usize) {
        self.sources_for(None)
    }

    fn sources_for(&self, agent: Option<&str>) -> (Vec<Source>, usize) {
        let (files, issues) = self.discover(agent);
        (files, issues.total())
    }

    fn discover(&self, agent: Option<&str>) -> (Vec<Source>, ScanIssues) {
        let mut sources = vec![];
        let mut issues = ScanIssues::default();
        for &app in ADAPTERS {
            if agent.is_some_and(|name| name != app.name()) {
                continue;
            }
            let Some(home) = self.homes.get(app.name()) else {
                continue;
            };
            let root = home.join(app.root());
            if !issues.available(app.name(), &root, true) {
                continue;
            }
            for entry in WalkDir::new(&root).follow_links(false).max_depth(4) {
                let Ok(e) = entry else {
                    issues.record(app.name(), "inaccessible");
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
        (sources, issues)
    }

    /// A known agent can have no local data on a fresh installation.
    pub fn has_agent(&self, agent: &str) -> bool {
        self.homes.contains_key(agent)
    }

    pub fn list(&self) -> Catalog {
        self.list_for(None)
    }

    /// Restrict discovery itself, including unreadable counts, to the requested agent.
    pub fn list_for(&self, agent: Option<&str>) -> Catalog {
        let (files, issues) = self.discover(agent);
        self.catalog(&files, issues, agent)
    }

    fn catalog(&self, files: &[Source], mut issues: ScanIssues, agent: Option<&str>) -> Catalog {
        let mut sessions = Vec::new();
        // Match the preview index before parsing headers. Even a hidden
        // subagent or unreadable file can make an ID ambiguous.
        let mut counts = HashMap::with_capacity(files.len());
        for file in files {
            *counts.entry(&file.key).or_insert(0) += 1;
        }
        for file in files {
            let app = file.app.name();
            if counts[&file.key] != 1 {
                issues.record(app, "duplicate_id");
                continue;
            }
            match summarize(file) {
                Ok(Some(row)) => sessions.push(row),
                Ok(None) => {}
                Err(_) => issues.record(app, "transcript"),
            }
        }
        for &store in STORES {
            let app = store.name();
            if agent.is_some_and(|name| name != app) {
                continue;
            }
            let Some(path) = self.homes.get(app) else {
                continue;
            };
            let directory = store.session_directory(path);
            if !issues.available(
                app,
                directory.as_deref().unwrap_or(path),
                directory.is_some(),
            ) {
                continue;
            }
            match store.list(path) {
                Ok(rows) => {
                    let mut counts = HashMap::with_capacity(rows.len());
                    for row in &rows {
                        *counts.entry(row.key.clone()).or_insert(0) += 1;
                    }
                    for row in rows {
                        if counts[&row.key] == 1 {
                            sessions.push(row);
                        } else {
                            issues.record(app, "duplicate_id");
                        }
                    }
                }
                Err(_) => issues.record(app, "store"),
            }
        }
        sessions.sort_by_key(|s| std::cmp::Reverse(s.updated));
        Catalog {
            sessions,
            unreadable: issues.total(),
            issues,
        }
    }

    pub fn preview(&self, key: &str) -> Result<Preview> {
        Scan::new(self).recheck(key)
    }

    fn plan(
        &self,
        key: &str,
        source: &str,
        chat: Chat,
        version: String,
        writer_checks: &mut HashMap<&'static str, bool>,
    ) -> Result<Preview> {
        let mut targets = Vec::new();
        let mut preservation = std::collections::BTreeMap::new();
        let blocked = if !chat.messages.iter().any(Message::user_text) {
            Some("no_text")
        } else if !chat.project.is_absolute()
            || chat.project.parent().is_none()
            || !chat.project.is_dir()
        {
            Some("missing_project")
        } else {
            // All current formats accept the same contiguous call batches.
            // Parse arguments and match IDs only once across available targets.
            let modes = chat.tool_modes();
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
                    preservation.insert(dest.name(), chat.preservation(dest.format(), &[], &modes));
                }
            }
            for &store in STORES {
                if store.name() == source {
                    continue;
                }
                let Some(path) = self.homes.get(store.name()) else {
                    continue;
                };
                let Some(writer) = store.writer() else {
                    continue;
                };
                if writer.starts_with_user(&chat, &[])
                    && *writer_checks
                        .entry(store.name())
                        .or_insert_with(|| writer.ready(path))
                {
                    targets.push(store.name());
                    preservation.insert(
                        store.name(),
                        chat.preservation(writer.format(), &[], &modes),
                    );
                }
            }
            targets.is_empty().then_some("missing_target")
        };
        Ok(Preview {
            excluded: Vec::new(),
            hidden_records: 0,
            privacy: chat.privacy(),
            preservation,
            key: key.to_string(),
            version,
            chat,
            targets,
            blocked,
        })
    }

    pub fn migrate(&self, key: &str, to: &str, expected_version: &str) -> Result<Receipt> {
        self.publish(
            self.preview(key)?,
            to,
            expected_version,
            &self.journal.open(true)?,
            copies::Policy::Always,
        )
    }
    fn publish(
        &self,
        mut plan: Preview,
        to: &str,
        expected_version: &str,
        index: &copies::Index,
        policy: copies::Policy<'_>,
    ) -> Result<Receipt> {
        ensure!(
            expected_version == plan.version,
            "The source changed. Refresh and review the new messages."
        );
        ensure!(
            plan.targets.contains(&to),
            "Destination not available for this session"
        );
        let route = self.route(&plan, self.family(index, &plan)?, to)?;
        let slot = index.slot(route, policy)?;
        let preservation = plan
            .preservation
            .remove(to)
            .context("Missing conversion plan")?;
        let count = plan.chat.text_count();
        if let Some(writer) = STORES
            .iter()
            .find(|s| s.name() == to)
            .and_then(|s| s.writer())
        {
            plan.chat.prepare(writer.format(), &plan.excluded)?;
            return writer.save(&self.homes[to], &plan.chat, count, preservation, &slot);
        }
        let dest = adapter(to)?;
        plan.chat.prepare(dest.format(), &plan.excluded)?;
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
        slot.publish(&id.to_string(), &copy, || {
            tmp.persist_noclobber(&path)?;
            Ok(())
        })?;
        Ok(Receipt {
            id: id.to_string(),
            app: to.to_string(),
            path,
            project: copy.project,
            count,
            preservation,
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

// A transcript can be replaced after discovery. Reject special files and
// don't follow a replacement symlink or wait on a FIFO when opening it.
fn open_transcript(path: &Path) -> Result<(File, fs::Metadata)> {
    let mut options = File::options();
    options.read(true);
    #[cfg(unix)]
    {
        use std::os::unix::fs::OpenOptionsExt;
        options.custom_flags(libc::O_NOFOLLOW | libc::O_NONBLOCK);
    }
    #[cfg(not(unix))]
    ensure!(path.symlink_metadata()?.is_file(), "Invalid transcript");
    let file = options.open(path)?;
    let meta = file.metadata()?;
    ensure!(meta.is_file(), "Invalid transcript");
    Ok((file, meta))
}

fn summarize(source: &Source) -> Result<Option<Summary>> {
    let (f, meta) = open_transcript(&source.path)?;
    let updated = meta
        .modified()?
        .duration_since(UNIX_EPOCH)
        .unwrap_or_default()
        .as_millis() as u64;
    let mut project = PathBuf::new();
    let mut title = String::new();
    // Bound list I/O even when rollouts contain huge tool outputs.
    const HEADER: u64 = 512 * 1024;
    let mut input = BufReader::new(f).take(HEADER);
    let mut line = Vec::new();
    for _ in 0..220 {
        line.clear();
        if input.read_until(b'\n', &mut line)? == 0 {
            break;
        }
        // The byte budget may cut through a UTF-8 character or JSON object.
        if input.limit() == 0 && meta.len() > HEADER && !line.ends_with(b"\n") {
            break;
        }
        let Ok(v) = serde_json::from_str::<Value>(std::str::from_utf8(&line)?) else {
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
        key: source.key.clone(),
        app: source.app.name(),
        project,
        updated,
        title,
    }))
}

fn read(app: &dyn Adapter, path: &Path) -> Result<(Chat, String)> {
    read_observed(app, path, |_| {})
}

// Activity also needs native client events that are intentionally excluded from copies.
fn read_observed(
    app: &dyn Adapter,
    path: &Path,
    mut observe: impl FnMut(&Value),
) -> Result<(Chat, String)> {
    const LIMIT: u64 = 256 * 1024 * 1024;
    let (file, meta) = open_transcript(path)?;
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
            observe(&v);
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
                .all(|(a, b)| a.role == b.role && a.text == b.text && a.detail == b.detail),
        "The destination did not preserve the conversation. No session was created."
    );
    Ok(())
}

mod usage;
pub use usage::Usage;
pub mod config;
pub mod desk;
pub mod pets;
pub mod skills;
