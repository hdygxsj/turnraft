//! A short-lived lookup for one operation. Never reuse a preflight index to
//! publish copies, persist messages to disk, or accept a path from the UI.
use super::*;
use std::collections::{hash_map::Entry, BTreeMap};

/// Whether the transcript sits in the folder derived from its recorded project.
/// This does not assert that a particular client has indexed the conversation.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize)]
#[serde(rename_all = "snake_case")]
pub enum ProjectFolder {
    Matched,
    Misplaced,
    Unverified,
}

/// Count failures by source and reason. Never include paths, keys or OS errors.
#[derive(Default, Serialize)]
#[serde(transparent)]
pub struct ScanIssues(BTreeMap<&'static str, BTreeMap<&'static str, usize>>);

impl Source {
    pub(super) fn from_file(app: &'static dyn Adapter, path: &Path) -> Option<Self> {
        let stem = path.file_stem()?.to_str()?;
        let id = Uuid::parse_str(stem.get(stem.len().checked_sub(36)?..)?).ok()?;
        Some(Self {
            app,
            key: format!("{}:{id}", app.name()),
            path: path.to_owned(),
        })
    }
}

impl ScanIssues {
    pub(super) fn visit_jsonl(
        &mut self,
        app: &'static str,
        root: &Path,
        depth: usize,
        mut visit: impl FnMut(&Path, &Path),
    ) {
        if !self.available(app, root, true) {
            return;
        }
        for entry in WalkDir::new(root)
            .follow_links(false)
            .follow_root_links(false)
            .max_depth(depth)
        {
            let Ok(e) = entry else {
                self.record(app, "inaccessible");
                continue;
            };
            let path = e.path();
            if e.file_type().is_file() && path.extension().is_some_and(|x| x == "jsonl") {
                if let Ok(relative) = path.strip_prefix(root) {
                    visit(relative, path);
                }
            }
        }
    }

    pub(super) fn record(&mut self, app: &'static str, reason: &'static str) {
        *self.0.entry(app).or_default().entry(reason).or_default() += 1;
    }

    pub(super) fn available(&mut self, app: &'static str, path: &Path, directory: bool) -> bool {
        match doctor::inspect(path, directory) {
            "present" => true,
            "missing" => false,
            reason => {
                self.record(app, reason);
                false
            }
        }
    }

    pub fn total(&self) -> usize {
        self.0.values().flat_map(|reasons| reasons.values()).sum()
    }
}

impl std::fmt::Display for ScanIssues {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        for (app, reasons) in &self.0 {
            for (reason, count) in reasons {
                let hint = match *reason {
                    "duplicate_id" => "conflicting entries. Check for duplicate session IDs",
                    "symlink" => "symlinked session roots. Use the actual storage location",
                    "relative" => {
                        "relative storage overrides. Run turnraft doctor and use absolute paths"
                    }
                    "wrong_type" => "unexpected storage types. Check the configured location",
                    "store" => "unreadable stores. Check permissions and client format",
                    "workspace" => "unreadable workspace maps. Check workspace.json",
                    "cache" => "unreadable chat caches. Check the client version and rescan",
                    "session_meta" => "invalid session headers. Check the client format",
                    "transcript" => "unreadable session files. Check permissions and encoding",
                    _ => "inaccessible locations. Check directory permissions",
                };
                writeln!(f, "{app}  {count} {hint}")?;
            }
        }
        Ok(())
    }
}

pub(super) struct Scan<'a> {
    lib: &'a Library,
    files: Option<HashMap<String, Option<Source>>>,
    store_projects: HashMap<&'static str, HashMap<String, PathBuf>>,
    originals: HashMap<&'static str, HashMap<[u8; 32], String>>,
    readers: HashMap<&'static str, stores::BatchReader>,
    // Reuse project mappings and database checks only within a preview.
    // Every write resolves both again.
    folders: HashMap<(&'static str, PathBuf), Option<PathBuf>>,
    writer_checks: HashMap<(&'static str, PathBuf), stores::Availability>,
}

impl<'a> Scan<'a> {
    pub fn new(lib: &'a Library) -> Self {
        Self {
            lib,
            files: None,
            store_projects: HashMap::new(),
            originals: HashMap::new(),
            readers: HashMap::new(),
            folders: HashMap::new(),
            writer_checks: HashMap::new(),
        }
    }

    pub fn catalog(&mut self, agent: Option<&str>) -> Catalog {
        let (files, unreadable) = self.lib.discover(agent);
        let catalog = self.lib.catalog(&files, unreadable, agent);
        self.files = Some(index(files));
        catalog
    }

    fn file(&mut self, key: &str) -> Result<&Source> {
        let file = self
            .files
            .get_or_insert_with(|| index(self.lib.sources().0))
            .get(key)
            .context("Session not found. Refresh the list.")?
            .as_ref()
            .context("Duplicate session ID. Resolve the duplicate files first.")?;
        check_directories(&file.path, &self.lib.homes[file.app.name()])?;
        Ok(file)
    }

    // Reuse the exact same folder resolver as the writer. A Qoder transcript
    // can also be nested inside a legacy transcript/ subdirectory.
    pub fn project_folder(&mut self, key: &str, project: &Path) -> Option<ProjectFolder> {
        let (agent, _) = key.split_once(':')?;
        if !matches!(agent, "claude" | "qoder-cli") {
            return None;
        }
        let home = self.lib.homes.get(agent)?;
        let file = self.file(key).ok()?;
        let app = file.app;
        let relative = file.path.strip_prefix(home.join(app.root())).ok()?;
        let actual = relative.components().next()?.as_os_str().to_owned();
        if !project.is_absolute() || project.parent().is_none() || !project.is_dir() {
            return Some(ProjectFolder::Unverified);
        }
        let expected = self
            .folders
            .entry((app.name(), project.to_owned()))
            .or_insert_with(|| app.project_folder(home, project));
        Some(match expected {
            Some(folder) if folder.as_os_str() == actual => ProjectFolder::Matched,
            Some(_) => ProjectFolder::Misplaced,
            None => ProjectFolder::Unverified,
        })
    }

    // Check only the referenced JSONL summaries. For SQLite-backed
    // targets, load each agent's visible session list once for the batch.
    pub fn listed(&mut self, app: &'static str, id: &str, project: &Path) -> bool {
        let key = format!("{app}:{id}");
        if ADAPTERS.iter().any(|a| a.name() == app) {
            return self
                .file(&key)
                .ok()
                .and_then(|f| summarize(f).ok().flatten())
                .is_some_and(|row| row.project == project);
        }
        let projects = self.store_projects.entry(app).or_insert_with(|| {
            self.lib
                .catalog(&[], ScanIssues::default(), Some(app))
                .sessions
                .into_iter()
                .map(|row| (row.key, row.project))
                .collect()
        });
        projects.get(&key).is_some_and(|p| p == project)
    }

    // Resolve the original in memory only. The journal stores no source ID.
    pub fn original(
        &mut self,
        app: &'static str,
        digest: [u8; 32],
        project: &Path,
    ) -> Option<String> {
        let ids = self.originals.entry(app).or_insert_with(|| {
            let (files, unreadable) = self.lib.discover(Some(app));
            self.lib
                .catalog(&files, unreadable, Some(app))
                .sessions
                .into_iter()
                .filter(|s| s.project == project)
                .filter_map(|s| {
                    s.key
                        .split_once(':')
                        .map(|(_, id)| (copies::id_digest(id), id.to_owned()))
                })
                .collect()
        });
        ids.get(&digest).cloned()
    }

    // Search, storage and activity are source-only. In particular, they must
    // not open unrelated destination databases with write permissions.
    pub fn inspect(&mut self, key: &str) -> Result<(Chat, Option<u64>)> {
        let (app, id) = key.split_once(':').context("Invalid session key")?;
        if let Some(store) = STORES.iter().copied().find(|s| s.name() == app) {
            return Ok((self.store_chat(store, id)?, None));
        }
        let f = self.file(key)?;
        let mut reader = f.app.reader();
        let bytes = transcript_rows(&f.path, None, |v| reader.accept(v))?;
        Ok((reader.finish()?, Some(bytes)))
    }

    pub(super) fn search_messages<T: Clone>(
        &mut self,
        row: &Summary,
        mut state: T,
        mut visit: impl FnMut(&mut T, &Message) -> Result<()>,
    ) -> Result<T> {
        let project = if row.app == "codex" {
            let file = self.file(&row.key)?;
            let (project, matches) = adapters::fold_codex(&file.path, state, visit)?;
            state = matches;
            project
        } else {
            // Other formats may need to resolve branches before visiting messages.
            let (chat, _) = self.inspect(&row.key)?;
            for message in &chat.messages {
                visit(&mut state, message)?;
            }
            chat.project
        };
        ensure!(
            project == row.project,
            "Session project changed during search"
        );
        Ok(state)
    }

    fn store_chat(&mut self, store: &'static dyn stores::Store, id: &str) -> Result<Chat> {
        let name = store.name();
        let reader = match self.readers.entry(name) {
            Entry::Occupied(entry) => entry.into_mut(),
            Entry::Vacant(entry) => {
                let path = self.lib.homes.get(name).context("Source unavailable")?;
                entry.insert(store.batch_reader(path)?)
            }
        };
        reader(id)
    }

    pub fn preview(&mut self, key: &str) -> Result<Preview> {
        self.prepare(key, false)
    }

    // Writes get a new Scan, reread each file and re-resolve workspace
    // mappings. A previous in-memory snapshot is never a publication source.
    pub fn recheck(&mut self, key: &str) -> Result<Preview> {
        self.prepare(key, true)
    }

    fn prepare(&mut self, key: &str, fresh: bool) -> Result<Preview> {
        let (app, _) = key.split_once(':').context("Invalid session key")?;
        let (chat, version) = self.source(key, fresh)?;
        if fresh {
            self.writer_checks.clear();
            self.folders.clear();
        }
        self.lib.plan(
            key,
            app,
            chat,
            version,
            &mut self.writer_checks,
            &mut self.folders,
        )
    }

    // Inspecting an embedded image needs the exact source snapshot, but must
    // not open any destination database or depend on its write availability.
    pub(super) fn source(&mut self, key: &str, fresh: bool) -> Result<(Chat, String)> {
        self.source_observed(key, fresh, |_, _| {})
    }

    pub(super) fn source_observed(
        &mut self,
        key: &str,
        fresh: bool,
        observe: impl FnMut(&Value, usize),
    ) -> Result<(Chat, String)> {
        let (app, id) = key.split_once(':').context("Invalid session key")?;
        if let Some(store) = STORES.iter().copied().find(|s| s.name() == app) {
            if fresh {
                let path = self.lib.homes.get(app).context("Source unavailable")?;
                stores::read(store, path, id)
            } else {
                stores::versioned(self.store_chat(store, id)?)
            }
        } else {
            let f = self.file(key)?;
            read_observed(f.app, &f.path, observe)
        }
    }
}

pub(crate) fn check_directories(path: &Path, base: &Path) -> Result<()> {
    check_directory_chain(path.parent().context("Missing directory")?, base)
}

pub(crate) fn check_directory_chain(dir: &Path, base: &Path) -> Result<()> {
    let mut parent = base.to_path_buf();
    for component in dir.strip_prefix(base)?.components() {
        ensure!(
            matches!(component, std::path::Component::Normal(_)),
            "Invalid session directory"
        );
        parent.push(component);
        ensure!(
            parent.symlink_metadata()?.is_dir(),
            "Session directory changed"
        );
    }
    Ok(())
}

fn index(files: Vec<Source>) -> HashMap<String, Option<Source>> {
    let mut map = HashMap::with_capacity(files.len());
    for file in files {
        map.entry(file.key.clone())
            .and_modify(|entry| *entry = None)
            .or_insert(Some(file));
    }
    map
}

#[cfg(all(test, unix))]
mod tests {
    use super::*;
    use std::os::unix::fs::symlink;

    #[test]
    fn reject_redirects_after_discovery() {
        let tmp = tempfile::tempdir().unwrap();
        let root = tmp.path();
        let lib = Library::new(root.join("claude"), root.join("codex"));
        let dir = root.join("codex/sessions/2026/02/01");
        fs::create_dir_all(&dir).unwrap();
        let path = dir.join(format!("rollout-demo-{}.jsonl", Uuid::new_v4()));
        fs::write(
            &path,
            r#"{"type":"event_msg","payload":{"type":"user_message","message":"readable"}}"#,
        )
        .unwrap();
        let mut scan = Scan::new(&lib);
        let key = scan.catalog(None).sessions.remove(0).key;
        assert!(scan.inspect(&key).is_ok());
        let other = root.join("other.jsonl");
        fs::rename(&path, &other).unwrap();
        symlink(&other, &path).unwrap();
        assert!(scan.inspect(&key).is_err());
        fs::remove_file(&path).unwrap();
        fs::rename(&other, &path).unwrap();
        let outside = root.join("outside");
        fs::rename(&dir, &outside).unwrap();
        symlink(&outside, &dir).unwrap();
        assert!(scan.inspect(&key).is_err());
    }
}
