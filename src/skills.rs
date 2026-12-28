//! Local SKILL.md packages. Clients supply identifiers, never filesystem paths.
pub mod plugins;
use crate::locations::client_home;
use anyhow::{ensure, Context, Result};
use serde::{Deserialize, Serialize};
use sha2::{Digest, Sha256};
use std::{
    fs::{self, File, OpenOptions},
    io::{Read, Write},
    path::{Path, PathBuf},
};
use walkdir::WalkDir;

#[derive(Clone, Debug, Serialize, Deserialize)]
pub struct SkillKey {
    pub app: String,
    pub dir: String,
    #[serde(default)]
    pub disabled: bool,
}
#[derive(Serialize, Clone)]
pub struct Root {
    pub app: &'static str,
    pub path: PathBuf,
    pub builtin: bool,
}
#[derive(Serialize)]
pub struct Skill {
    pub key: SkillKey,
    pub name: String,
    pub description: String,
    pub path: PathBuf,
    pub builtin: bool,
}
#[derive(Serialize)]
pub struct Catalog {
    pub roots: Vec<Root>,
    pub items: Vec<Skill>,
    pub warnings: Vec<String>,
}
#[derive(Serialize)]
pub struct Preview {
    pub skill: Skill,
    pub markdown: String,
    pub files: Vec<String>,
    pub bytes: u64,
    pub version: String,
    pub targets: Vec<&'static str>,
}
#[derive(Deserialize, Serialize, Clone, Debug)]
#[serde(tag = "action", rename_all = "lowercase")]
pub enum Operation {
    Copy { to: String },
    Disable,
    Enable,
}

pub struct Skills {
    roots: Vec<Root>,
    warnings: Vec<String>,
}

impl Skills {
    pub fn local() -> Result<Self> {
        let base = dirs::home_dir().context("Cannot locate home directory")?;
        let codex = client_home("codex", base.join(".codex"));
        let config = crate::config_root(&base);
        let qoder = client_home("qoder-cli", base.join(".qoder"));
        let mut roots = vec![
            Root::user("codex", &codex),
            Root::user("claude", &client_home("claude", base.join(".claude"))),
            Root::user("qoder-cli", &qoder),
            Root::user(
                "opencode",
                &std::env::var_os("OPENCODE_CONFIG_DIR")
                    .filter(|v| !v.is_empty())
                    .map(PathBuf::from)
                    .unwrap_or_else(|| config.join("opencode")),
            ),
            Root::user("cursor", &base.join(".cursor")),
            Root::user("trae", &base.join(".trae")),
            Root::user("shared", &base.join(".agents")),
            Root {
                app: "codex-system",
                path: codex.join("skills/.system"),
                builtin: true,
            },
            Root {
                app: "cursor-system",
                path: base.join(".cursor/skills-cursor"),
                builtin: true,
            },
        ];
        let mut warnings = Vec::new();
        roots.retain(|root| {
            if root.path.is_absolute() {
                return true;
            }
            if !root.builtin {
                warnings.push(format!("{}: use an absolute skills directory", root.app));
            }
            false
        });
        Ok(Self { roots, warnings })
    }
    fn root(&self, app: &str) -> Result<&Root> {
        let app = match app {
            "new-qoder" | "qoder" => "qoder-cli",
            other => other,
        };
        self.roots
            .iter()
            .find(|r| r.app == app)
            .context("Unknown skill source")
    }
    pub fn list(&self) -> Catalog {
        let mut list = Catalog {
            roots: self.roots.clone(),
            items: vec![],
            warnings: self.warnings.clone(),
        };
        for root in &self.roots {
            for disabled in [false, true] {
                if disabled && root.builtin {
                    continue;
                }
                let directory = root.directory(disabled);
                let entries = match entries(&directory) {
                    Ok(entries) => entries,
                    Err(e) => {
                        list.warnings.push(format!("{}: {e}", directory.display()));
                        continue;
                    }
                };
                for dir in entries {
                    let key = SkillKey {
                        app: root.app.into(),
                        dir,
                        disabled,
                    };
                    match self.read(&key) {
                        Ok((skill, _)) => list.items.push(skill),
                        Err(e) => list
                            .warnings
                            .push(format!("{}: {e}", directory.join(key.dir).display())),
                    }
                }
            }
        }
        list.items.sort_by_cached_key(|s| s.name.to_lowercase());
        list
    }
    fn read(&self, key: &SkillKey) -> Result<(Skill, String)> {
        let root = self.root(&key.app)?;
        ensure!(!root.builtin || !key.disabled, "Invalid built-in source");
        let path = root.package(&key.dir, key.disabled)?;
        require_dir(&path)?;
        let file = path.join("SKILL.md");
        ensure!(
            file.symlink_metadata()?.is_file(),
            "Expected regular SKILL.md"
        );
        let mut markdown = String::new();
        const MAX: u64 = 2 * 1024 * 1024;
        open_file(&file)?
            .take(MAX + 1)
            .read_to_string(&mut markdown)?;
        ensure!(markdown.len() as u64 <= MAX, "SKILL.md exceeds 2 MiB");
        let (name, description) = metadata(&markdown, &key.dir);
        Ok((
            Skill {
                key: key.clone(),
                path,
                name,
                description,
                builtin: root.builtin,
            },
            markdown,
        ))
    }
    pub fn preview(&self, key: &SkillKey) -> Result<Preview> {
        let (skill, markdown) = self.read(key)?;
        let tree = inspect(&skill.path, None)?;
        ensure!(
            self.read(key)?.1 == markdown,
            "Skill changed. Preview it again."
        );
        let source = self.root(&key.app)?.app;
        let targets = self
            .roots
            .iter()
            .filter(|r| !r.builtin && r.app != source)
            .filter(|r| self.available(r, &skill).is_ok())
            .map(|r| r.app)
            .collect();
        Ok(Preview {
            skill,
            markdown,
            files: tree.files,
            bytes: tree.bytes,
            version: tree.version,
            targets,
        })
    }
    fn check_slot(&self, target: &Root, skill: &Skill, disabled: bool) -> Result<PathBuf> {
        let path = target.package(&skill.key.dir, disabled)?;
        ensure!(absent(&path)?, "Skill folder already exists");
        // An agent may expose the manifest name even if the folder was renamed.
        let name = skill.name.to_lowercase();
        for dir in entries(&target.directory(disabled))? {
            let key = SkillKey {
                app: target.app.into(),
                dir,
                disabled,
            };
            if let Ok((other, _)) = self.read(&key) {
                ensure!(
                    other.name.to_lowercase() != name,
                    "Skill name already exists in {}",
                    other.path.display()
                );
            }
        }
        Ok(path)
    }
    fn available(&self, target: &Root, skill: &Skill) -> Result<()> {
        self.check_slot(target, skill, false)?;
        self.check_slot(target, skill, true)?;
        Ok(())
    }
    pub fn destination(&self, skill: &Skill, op: &Operation) -> Result<PathBuf> {
        let key = &skill.key;
        let root = self.root(&key.app)?;
        match op {
            Operation::Copy { to } => {
                let target = self.root(to)?;
                ensure!(
                    !target.builtin && root.app != target.app,
                    "Choose another user skill directory"
                );
                self.available(target, skill)?;
                target.package(&key.dir, false)
            }
            Operation::Disable | Operation::Enable => {
                ensure!(!root.builtin, "Built-in skills are read-only");
                ensure!(
                    key.disabled == matches!(op, Operation::Enable),
                    "Skill status has changed"
                );
                self.check_slot(root, skill, !key.disabled)
            }
        }
    }
    pub fn apply(&self, key: &SkillKey, op: &Operation, version: &str) -> Result<PathBuf> {
        let (skill, _) = self.read(key)?;
        let path = self.destination(&skill, op)?;
        let parent = path.parent().context("Missing target directory")?;
        fs::create_dir_all(parent)?;
        require_dir(parent)?;
        if matches!(op, Operation::Copy { .. }) {
            let stage = tempfile::Builder::new()
                .prefix(".turnraft-")
                .tempdir_in(parent)?;
            let tree = inspect(&skill.path, Some(stage.path()))?;
            ensure!(tree.version == version, "Skill changed. Preview it again.");
            ensure!(self.destination(&skill, op)? == path, "Destination changed");
            publish(stage.path(), &path)?;
        } else {
            ensure!(
                inspect(&skill.path, None)?.version == version,
                "Skill changed. Preview it again."
            );
            publish(&skill.path, &path)?;
        }
        Ok(path)
    }
}

impl Root {
    fn user(app: &'static str, home: &Path) -> Self {
        Self {
            app,
            path: home.join("skills"),
            builtin: false,
        }
    }
    fn directory(&self, disabled: bool) -> PathBuf {
        if disabled {
            self.path.with_file_name("skills.turnraft-disabled")
        } else {
            self.path.clone()
        }
    }
    fn package(&self, dir: &str, disabled: bool) -> Result<PathBuf> {
        check_skill_dir(dir)?;
        let base = self.directory(disabled);
        ensure!(base.is_absolute(), "Expected absolute skills directory");
        if !absent(&base)? {
            require_dir(&base)?;
        }
        Ok(base.join(dir))
    }
}

fn check_skill_dir(dir: &str) -> Result<()> {
    ensure!(
        !dir.starts_with('.')
            && !dir.contains(['/', '\\', ':'])
            && !dir.chars().any(char::is_control)
            && Path::new(dir).file_name().and_then(|v| v.to_str()) == Some(dir),
        "Invalid skill folder"
    );
    Ok(())
}

fn metadata(text: &str, default: &str) -> (String, String) {
    #[derive(Deserialize, Default)]
    #[serde(default)]
    struct Header {
        name: String,
        description: String,
    }
    let mut lines = text.trim_start_matches('\u{feff}').lines();
    let mut meta = Header::default();
    if lines.next().is_some_and(|s| s.trim() == "---") {
        let mut header = String::new();
        for line in lines {
            if line.trim_end() == "---" {
                meta = serde_yaml::from_str(&header).unwrap_or_default();
                break;
            }
            header.push_str(line);
            header.push('\n');
        }
    }
    let name = if meta.name.trim().is_empty() {
        default
    } else {
        meta.name.trim()
    };
    (name.into(), meta.description.trim().into())
}
fn require_dir(path: &Path) -> Result<()> {
    ensure!(
        path.symlink_metadata()?.is_dir(),
        "Expected a directory, not a link: {}",
        path.display()
    );
    Ok(())
}
fn absent(path: &Path) -> Result<bool> {
    match path.symlink_metadata() {
        Ok(_) => Ok(false),
        Err(e) if e.kind() == std::io::ErrorKind::NotFound => Ok(true),
        Err(e) => Err(e.into()),
    }
}
fn entries(path: &Path) -> Result<Vec<String>> {
    if absent(path)? {
        return Ok(Vec::new());
    }
    require_dir(path)?;
    let mut names = Vec::new();
    for item in fs::read_dir(path)? {
        let item = item?;
        let Ok(dir) = item.file_name().into_string() else {
            continue;
        };
        if dir.starts_with('.') {
            continue;
        }
        let kind = item.file_type()?;
        if kind.is_symlink() || (kind.is_dir() && !absent(&item.path().join("SKILL.md"))?) {
            names.push(dir);
        }
    }
    Ok(names)
}
fn open_file(path: &Path) -> Result<File> {
    let mut opts = OpenOptions::new();
    opts.read(true);
    #[cfg(unix)]
    {
        use std::os::unix::fs::OpenOptionsExt;
        opts.custom_flags(libc::O_NOFOLLOW | libc::O_NONBLOCK);
    }
    let file = opts.open(path)?;
    ensure!(file.metadata()?.is_file(), "Expected a regular file");
    Ok(file)
}
struct Tree {
    digests: std::collections::BTreeMap<String, String>,
    version: String,
    files: Vec<String>,
    bytes: u64,
}
fn inspect(source: &Path, stage: Option<&Path>) -> Result<Tree> {
    require_dir(source)?;
    let mut hash = Sha256::new();
    let mut files = vec![];
    let mut digests = std::collections::BTreeMap::new();
    let mut bytes = 0u64;
    let mut buffer = [0; 65536];
    for entry in WalkDir::new(source)
        .follow_root_links(false)
        .sort_by_file_name()
        .min_depth(1)
    {
        let entry = entry?;
        let rel = entry.path().strip_prefix(source)?;
        let name = rel.to_str().context("Invalid filename")?;
        let kind = entry.file_type();
        ensure!(
            kind.is_file() || kind.is_dir(),
            "Links and special files cannot be copied: {name}"
        );
        hash.update((name.len() as u64).to_le_bytes());
        hash.update(name.as_bytes());
        hash.update([kind.is_dir() as u8]);
        if kind.is_dir() {
            if let Some(stage) = stage {
                fs::create_dir(stage.join(rel))?;
            }
            continue;
        }
        let mut input = open_file(entry.path())?;
        let meta = input.metadata()?;
        hash.update(meta.len().to_le_bytes());
        #[cfg(unix)]
        let mode = {
            use std::os::unix::fs::PermissionsExt;
            meta.permissions().mode() & 0o777
        };
        #[cfg(not(unix))]
        let mode = 0u32;
        let mut file_hash = Sha256::new();
        file_hash.update(mode.to_le_bytes());
        let mut out = stage
            .map(|d| {
                OpenOptions::new()
                    .write(true)
                    .create_new(true)
                    .open(d.join(rel))
            })
            .transpose()?;
        let mut size = 0u64;
        loop {
            let len = input.read(&mut buffer)?;
            if len == 0 {
                break;
            }
            size += len as u64;
            file_hash.update(&buffer[..len]);
            if let Some(out) = &mut out {
                out.write_all(&buffer[..len])?;
            }
        }
        ensure!(size == meta.len(), "File changed during copy");
        #[cfg(unix)]
        if let Some(out) = out {
            use std::os::unix::fs::PermissionsExt;
            out.set_permissions(fs::Permissions::from_mode(mode))?;
        }
        let signature = file_hash.finalize();
        hash.update(signature);
        digests.insert(name.into(), format!("{signature:x}"));
        bytes += size;
        files.push(name.to_owned());
    }
    ensure!(files.iter().any(|f| f == "SKILL.md"), "Missing SKILL.md");
    Ok(Tree {
        digests,
        version: format!("{:x}", hash.finalize()),
        files,
        bytes,
    })
}

pub(crate) fn publish(from: &Path, to: &Path) -> Result<()> {
    #[cfg(any(target_vendor = "apple", target_os = "linux"))]
    {
        use rustix::fs::{renameat_with, RenameFlags, CWD};
        renameat_with(CWD, from, CWD, to, RenameFlags::NOREPLACE)?;
    }
    #[cfg(windows)]
    fs::rename(from, to)?;
    #[cfg(not(any(target_vendor = "apple", target_os = "linux", windows)))]
    anyhow::bail!("Exclusive directory moves are unavailable on this platform");
    Ok(())
}

#[cfg(test)]
mod tests;

impl Skills {
    pub fn scoped(project: Option<&Path>) -> Result<Self> {
        let mut lib = Self::local()?;
        if let Some(p) = project {
            crate::desk::project(p)?;
            for (app, dir) in [
                ("project-codex", ".agents"),
                ("project-claude", ".claude"),
                ("project-cursor", ".cursor"),
                ("project-qoder-cli", ".qoder"),
                ("project-opencode", ".opencode"),
                ("project-trae", ".trae"),
            ] {
                let root = p.join(dir);
                if !root.is_symlink() {
                    lib.roots.push(Root::user(app, &root));
                }
            }
        }
        Ok(lib)
    }
}

// Rebuild a fresh source on confirmation. A changed checkout invalidates the preview.
pub fn install(req: &serde_json::Value) -> Result<serde_json::Value> {
    use serde_json::json;
    let lib = Skills::scoped(req["project"].as_str().map(Path::new))?;
    let to = lib.root(req["to"].as_str().context("Choose a destination")?)?;
    ensure!(!to.builtin, "Read-only");
    let temporary = tempfile::tempdir()?;
    let (source, dir) = if !req["key"].is_null() {
        let key: SkillKey = serde_json::from_value(req["key"].clone())?;
        ensure!(lib.root(&key.app)?.app != to.app, "Same source");
        (lib.read(&key)?.0.path, key.dir)
    } else {
        let location = req["location"]
            .as_str()
            .context("Choose a skill folder or HTTPS Git URL")?;
        let (base, default) = if location.starts_with("https://") {
            let url = url::Url::parse(location)?;
            ensure!(
                url.username().is_empty()
                    && url.password().is_none()
                    && url.query().is_none()
                    && url.fragment().is_none(),
                "Use a public repository URL without credentials"
            );
            let checkout = temporary.path().join("repo");
            let git = std::process::Command::new("git")
                .env_clear()
                .env("PATH", "/usr/bin:/bin:/opt/homebrew/bin:/usr/local/bin")
                .env("GIT_CONFIG_NOSYSTEM", "1")
                .env("GIT_CONFIG_GLOBAL", "/dev/null")
                .env("GIT_TERMINAL_PROMPT", "0")
                .env("GIT_ALLOW_PROTOCOL", "https")
                .env("GIT_HTTP_LOW_SPEED_LIMIT", "10")
                .env("GIT_HTTP_LOW_SPEED_TIME", "20")
                .args([
                    "-c",
                    "core.hooksPath=/dev/null",
                    "-c",
                    "http.followRedirects=false",
                    "clone",
                    "--depth=1",
                    "--single-branch",
                    "--no-tags",
                    "--",
                    url.as_str(),
                ])
                .arg(&checkout)
                .output()?;
            ensure!(
                git.status.success(),
                "Git clone failed. Check the public HTTPS URL and Git installation."
            );
            fs::remove_dir_all(checkout.join(".git"))?;
            (
                checkout,
                url.path()
                    .trim_end_matches('/')
                    .rsplit('/')
                    .next()
                    .unwrap_or("")
                    .trim_end_matches(".git")
                    .to_string(),
            )
        } else {
            let path = PathBuf::from(location);
            ensure!(path.is_absolute(), "Use an absolute folder path");
            let name = path
                .file_name()
                .and_then(|x| x.to_str())
                .context("Missing folder name")?
                .to_owned();
            (path, name)
        };
        require_dir(&base)?;
        let mut path = base;
        let mut name = default;
        for part in Path::new(req["subdir"].as_str().unwrap_or_default()).components() {
            let std::path::Component::Normal(c) = part else {
                anyhow::bail!("Use a relative subfolder")
            };
            name = c.to_str().context("Invalid folder")?.to_string();
            path.push(c);
            require_dir(&path)?;
        }
        (path, name)
    };
    let dest = to.package(&dir, false)?;
    ensure!(absent(&to.package(&dir, true)?)?, "A disabled copy exists");
    let manifest = source.join("SKILL.md");
    ensure!(
        manifest.symlink_metadata()?.is_file() && manifest.metadata()?.len() <= 2 * 1024 * 1024,
        "Invalid skill manifest"
    );
    let text = fs::read_to_string(manifest)?;
    let (name, description) = metadata(&text, &dir);
    let tree = inspect(&source, None)?;
    let prior = if absent(&dest)? {
        None
    } else {
        let key = SkillKey {
            app: to.app.into(),
            dir: dir.clone(),
            disabled: false,
        };
        ensure!(
            lib.read(&key)?.0.name.eq_ignore_ascii_case(&name),
            "Different skill in destination"
        );
        Some(inspect(&dest, None)?)
    };
    for other in lib.list().items {
        if other.key.app == to.app && other.key.dir != dir {
            ensure!(
                other.name.to_lowercase() != name.to_lowercase(),
                "Another folder uses this skill name"
            );
        }
    }
    if let Some(parent) = dest.parent().filter(|p| p.exists()) {
        ensure!(
            !parent.canonicalize()?.starts_with(source.canonicalize()?),
            "Destination inside source"
        );
    }
    let old = prior.as_ref().map(|p| p.version.as_str());
    let token = format!(
        "{:x}",
        Sha256::digest(serde_json::to_vec(&(&dest, &tree.version, old))?)
    );
    let same = old == Some(&tree.version);
    let mut changes = Vec::new();
    if let Some(previous) = &prior {
        for (file, signature) in &tree.digests {
            match previous.digests.get(file) {
                None => changes.push(format!("+ {file}")),
                Some(hash) if hash != signature => changes.push(format!("~ {file}")),
                _ => (),
            }
        }
        for file in previous
            .digests
            .keys()
            .filter(|name| !tree.digests.contains_key(*name))
        {
            changes.push(format!("- {file}"));
        }
    }
    let mut backup = None;
    if let Some(approved) = req["version"].as_str() {
        ensure!(!same && approved == token, "Source or destination changed");
        fs::create_dir_all(&to.path)?;
        require_dir(&to.path)?;
        ensure!(
            !to.path.canonicalize()?.starts_with(source.canonicalize()?),
            "Recursive copy"
        );
        let stage = tempfile::Builder::new()
            .prefix(".turnraft-sync-")
            .tempdir_in(&to.path)?;
        ensure!(
            inspect(&source, Some(stage.path()))?.version == tree.version,
            "Source changed"
        );
        if let Some(hash) = old {
            ensure!(inspect(&dest, None)?.version == hash, "Destination changed");
            #[cfg(any(target_vendor = "apple", target_os = "linux"))]
            {
                use rustix::fs::{renameat_with, RenameFlags, CWD};
                renameat_with(CWD, stage.path(), CWD, &dest, RenameFlags::EXCHANGE)?;
                backup = Some(stage.keep());
            }
            #[cfg(not(any(target_vendor = "apple", target_os = "linux")))]
            anyhow::bail!("Updates unavailable on this platform");
        } else {
            publish(stage.path(), &dest)?;
        }
    }
    Ok(
        json!({"name":name,"description":description,"path":dest,"files":tree.files,"same":same,"update":old.is_some(),"version":token,"changes":changes,"source_hash":tree.version,"target_hash":old,"backup":backup}),
    )
}
