//! Local session discovery, preview, and copy-only migration.
mod activity;
pub use activity::ActivityHistory;
mod adapters;
mod demo;
pub use demo::{demo, Demo};
mod doctor;
mod executables;
mod locations;
pub use doctor::Diagnostics;
mod history;
mod image_review;
pub mod interrupt;
pub use history::{
    Detail, Preservation, ToolBlock, ToolFailure, ToolIdChange, ToolIssue, ToolReason,
    ToolResultKind,
};
use history::{Format, Tools};
pub use image_review::{ImageReview, ImageStatus};
mod copies;
pub use copies::check::{CopyAdditions, CopyCheck, CopyCounts, CopyStatus};
pub use copies::review::{CopyGain, CopyReview, FolderIssue, Related};
mod privacy;
mod resume;
pub use config::codex_terminal::{CodexChoice, CodexCopyTarget, CodexResume};
pub use config::opencode_review::ModelHint;
pub use privacy::Privacy;
pub use resume::{OpenCodeResume, ResumeReview};
mod project;
mod scan;
use scan::Scan;
pub use scan::{ProjectFolder, ScanIssues};
mod stores;
pub mod teams;
pub use project::{
    Outcome, ProjectCopy, ProjectDestination, ProjectFilter, ProjectItem, ProjectProgress,
    Selection,
};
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
    // Source-only pairing constraints. Writers emit ordinary portable tool records.
    #[serde(skip)]
    pub(crate) origin: history::ToolOrigin,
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
    #[serde(skip_serializing_if = "Option::is_none")]
    pub team_version: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub team_name: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub team_records: Option<Vec<teams::TeamRecord>>,
    pub chat: Chat,
    pub targets: Vec<&'static str>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub opencode_project_required: Option<bool>,
    #[serde(skip_serializing_if = "Vec::is_empty")]
    pub project_required: Vec<&'static str>,
    #[serde(skip)]
    folders: HashMap<&'static str, PathBuf>,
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
    // Explicit Turnraft records are local-only and never enter the agent catalog.
    team_home: Option<PathBuf>,
    codex_target: Option<CodexCopyTarget>,
    journal: copies::Journal,
    homes: HashMap<&'static str, PathBuf>,
    overrides: HashMap<&'static str, &'static str>,
}
struct Source {
    key: String,
    path: PathBuf,
    app: &'static dyn Adapter,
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
    pub fn new(claude: PathBuf, codex: PathBuf) -> Self {
        Self {
            team_home: None,
            journal: copies::Journal::default(),
            overrides: HashMap::new(),
            codex_target: None,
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
        let issues = self.visit_logs(agent, |app, relative, path| {
            if app.matches(relative) {
                if let Some(source) = Source::from_file(app, path) {
                    sources.push(source)
                }
            }
        });
        (sources, issues)
    }

    fn visit_logs(
        &self,
        agent: Option<&str>,
        mut visit: impl FnMut(&'static dyn Adapter, &Path, &Path),
    ) -> ScanIssues {
        let mut issues = ScanIssues::default();
        for &app in ADAPTERS {
            if agent.is_some_and(|name| name != app.name()) {
                continue;
            }
            if self.relative_root(app.name()) {
                issues.record(app.name(), "relative");
            } else if let Some(home) = self.homes.get(app.name()) {
                issues.visit_jsonl(app.name(), &home.join(app.root()), 4, |relative, path| {
                    visit(app, relative, path)
                });
            }
        }
        issues
    }

    /// A known agent can have no local data on a fresh installation.
    pub fn has_agent(&self, agent: &str) -> bool {
        self.homes.contains_key(agent) || self.overrides.contains_key(agent)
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
                if self.relative_root(app) {
                    issues.record(app, "relative");
                }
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
            match store.list(path, &mut issues) {
                Ok(rows) => sessions.extend(rows),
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
        if let Some(id) = key.strip_prefix("team:") {
            let source = self.team_source(id)?;
            let mut plan = self.plan(
                key,
                "team",
                source.chat,
                source.version,
                &mut HashMap::new(),
                &mut HashMap::new(),
            )?;
            plan.team_version = Some(source.team_version);
            plan.team_name = Some(source.team_name);
            plan.team_records = Some(source.records);
            return Ok(plan);
        }
        Scan::new(self).recheck(key)
    }

    fn plan(
        &self,
        key: &str,
        source: &str,
        chat: Chat,
        version: String,
        writer_checks: &mut HashMap<(&'static str, PathBuf), stores::Availability>,
        folder_checks: &mut HashMap<(&'static str, PathBuf), Option<PathBuf>>,
    ) -> Result<Preview> {
        let mut folders = HashMap::new();
        let mut project_required = Vec::new();
        let mut targets = Vec::new();
        let mut opencode_project_required = None;
        let mut preservation = std::collections::BTreeMap::new();
        let blocked = if !chat.messages.iter().any(Message::user_text) {
            Some("no_text")
        } else if !chat.project.is_absolute()
            || chat.project.parent().is_none()
            || !chat.project.is_dir()
            || (source == "team" && !teams::same_workspace(&chat.project))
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
                if !home.is_dir() {
                    continue;
                }
                let Some(folder) = folder_checks
                    .entry((dest.name(), chat.project.clone()))
                    .or_insert_with(|| dest.project_folder(home, &chat.project))
                    .as_ref()
                else {
                    project_required.push(dest.name());
                    continue;
                };
                let rel = PathBuf::from(dest.root()).join(dest.relative_path(
                    folder,
                    Uuid::nil(),
                    Utc::now(),
                ));
                if checked_directory(home, &rel, false).is_ok() {
                    folders.insert(dest.name(), folder.clone());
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
                if !writer.starts_with_user(&chat, &[]) {
                    continue;
                }
                let ready = *writer_checks
                    .entry((store.name(), chat.project.clone()))
                    .or_insert_with(|| {
                        writer
                            .availability(path, &chat.project)
                            .unwrap_or(stores::Availability::Unavailable)
                    });
                if store.name() == "opencode" && ready == stores::Availability::ProjectRequired {
                    opencode_project_required = Some(true);
                }
                if ready == stores::Availability::Ready {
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
            team_version: None,
            team_name: None,
            team_records: None,
            chat,
            targets,
            opencode_project_required,
            folders,
            project_required,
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
        let mut slot = index.slot(route, policy)?;
        slot.team = self.team_gate(&plan.key, &plan.version)?;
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
            return writer.save(
                self.session_home(to)?,
                &plan.chat,
                count,
                preservation,
                &slot,
            );
        }
        let dest = adapter(to)?;
        plan.chat.prepare(dest.format(), &plan.excluded)?;
        let home = self.session_home(to)?;
        let now = Utc::now();
        let id = Uuid::new_v4();
        let relative = PathBuf::from(dest.root()).join(dest.relative_path(
            plan.folders.get(to).context("Missing destination folder")?,
            id,
            now,
        ));
        let dir = checked_directory(home, &relative, true)?;
        let path = dir.join(relative.file_name().context("Invalid destination")?);
        let mut tmp = tempfile::NamedTempFile::new_in(&dir)?;
        let target = if to == "codex" {
            Some(match &self.codex_target {
                Some(reviewed) => reviewed.clone(),
                None => self.codex_copy_target(None)?,
            })
        } else {
            None
        };
        dest.encode(
            &mut tmp,
            target.as_ref().map(|t| t.provider.as_str()),
            id,
            &plan.chat,
            now,
        )?;
        tmp.flush()?;
        tmp.as_file().sync_all()?;

        // Re-open what we wrote using the destination reader before publishing it.
        let (copy, _) = read(dest, tmp.path())?;
        verify(&plan.chat, &copy)?;
        slot.publish(&id.to_string(), &copy, || {
            if let Some(target) = &target {
                self.verify_codex_target(target.profile.as_deref(), &target.token)?;
            }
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
            resume: match target.and_then(|t| t.profile) {
                Some(name) => format!("codex --profile {name} resume {id}"),
                None => dest.resume(id),
            },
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
    read_observed(app, path, |_, _| {})
}

// Activity also needs native client events that are intentionally excluded from copies.
fn read_observed(
    app: &dyn Adapter,
    path: &Path,
    mut observe: impl FnMut(&Value, usize),
) -> Result<(Chat, String)> {
    let mut reader = app.reader();
    let mut digest = Sha256::new();
    transcript_rows(path, Some(&mut digest), |v| {
        observe(&v, reader.activity_turn());
        reader.accept(v)
    })?;
    Ok((reader.finish()?, format!("{:x}", digest.finalize())))
}

// A visitor's state is provisional until the entire file passes validation.
// Only requests that need a raw file version pay for hashing every byte.
fn transcript_rows(
    path: &Path,
    mut digest: Option<&mut Sha256>,
    mut accept: impl FnMut(Value) -> Result<()>,
) -> Result<u64> {
    const LIMIT: u64 = 256 * 1024 * 1024;
    let (file, meta) = open_transcript(path)?;
    ensure!(meta.len() <= LIMIT, "Session larger than 256 MiB");
    let mut input = BufReader::new(&file).take(LIMIT + 1);
    let mut line = String::new();
    let mut number = 0;
    while input.read_line(&mut line)? > 0 {
        number += 1;
        if let Some(hash) = digest.as_deref_mut() {
            hash.update(line.as_bytes());
        }
        if !line.trim().is_empty() {
            let v: Value = serde_json::from_str(&line).with_context(|| {
                format!("Invalid JSON on line {number}. No partial copy was made.")
            })?;
            ensure!(v.is_object(), "Invalid session record at line {number}");
            accept(v)?;
        }
        line.clear();
    }
    let after = file.metadata()?;
    ensure!(
        input.limit() > 0 && after.len() == meta.len() && after.modified()? == meta.modified()?,
        "The source is changing. Try again when it is idle."
    );
    Ok(meta.len())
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
