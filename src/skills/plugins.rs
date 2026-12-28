//! Immutable plugin releases. Only the generated marketplace is exported.
//! A skill-tree deployment never writes an agent's plugin configuration.
use super::*;
use serde_json::{json, Value};
use std::collections::HashSet;

#[derive(Serialize, Deserialize)]
struct Member {
    dir: String,
    name: String,
    digest: String,
    files: Vec<String>,
    bytes: u64,
}
#[derive(Serialize, Deserialize)]
struct Package {
    name: String,
    release: String,
    description: String,
    #[serde(default)]
    author: String,
    members: Vec<Member>,
}
fn valid_name(s: &str) -> Result<()> {
    ensure!(
        s.len() <= 64
            && s.split('-').all(|part| !part.is_empty()
                && part
                    .bytes()
                    .all(|c| c.is_ascii_lowercase() || c.is_ascii_digit())),
        "Use lowercase letters and numbers separated by single hyphens (1–64 characters)"
    );
    Ok(())
}
fn validate(name: &str, release: &str) -> Result<()> {
    valid_name(name)?;
    ensure!(
        release.len() <= 64 && semver::Version::parse(release).is_ok(),
        "Expected a version such as 1.0.0"
    );
    Ok(())
}
fn base() -> Result<PathBuf> {
    let home = dirs::home_dir().context("Home folder unavailable")?;
    let root = home.join(".turnraft");
    for dir in [&root, &root.join("plugins")] {
        if !absent(dir)? {
            require_dir(dir)?
        }
    }
    Ok(root.join("plugins"))
}
fn location(name: &str, release: &str, archived: bool) -> Result<PathBuf> {
    validate(name, release)?;
    let mut dir = base()?;
    for component in [if archived { "archived" } else { "library" }, name, release] {
        dir.push(component);
        if !absent(&dir)? {
            require_dir(&dir)?
        }
    }
    Ok(dir)
}
fn fields(req: &Value) -> Result<(&str, &str, bool)> {
    let name = req["name"].as_str().context("Missing plugin name")?;
    let release = req["release"].as_str().context("Missing version")?;
    validate(name, release)?;
    Ok((name, release, req["archived"] == true))
}
fn load(dir: &Path, name: &str, release: &str) -> Result<Package> {
    let file = open_file(&dir.join("receipt.json"))?;
    ensure!(file.metadata()?.len() <= 8 * 1024 * 1024, "Invalid receipt");
    let p: Package = serde_json::from_reader(file)?;
    ensure!(
        p.name == name && p.release == release,
        "Plugin identity changed"
    );
    p.check()?;
    Ok(p)
}
fn list() -> Result<Value> {
    let mut items = vec![];
    let mut warnings = vec![];
    for archived in [false, true] {
        let folder = base()?.join(if archived { "archived" } else { "library" });
        if absent(&folder)? {
            continue;
        }
        require_dir(&folder)?;
        for entry in fs::read_dir(&folder)? {
            let entry = entry?;
            if !entry.file_type()?.is_dir() {
                continue;
            }
            let name = entry.file_name().to_string_lossy().into_owned();
            if valid_name(&name).is_err() {
                continue;
            }
            for version in fs::read_dir(entry.path())? {
                let version = version?;
                let release = version.file_name().to_string_lossy().into_owned();
                if release.starts_with('.') {
                    continue;
                }
                match location(&name, &release, archived)
                    .and_then(|dir| load(&dir, &name, &release))
                {
                    Ok(p) => items.push((p, archived, version.path().join("market"))),
                    Err(e) => warnings.push(format!("{name}@{release}: {e}")),
                }
            }
        }
    }
    items.sort_by(|(a, ..), (b, ..)| {
        a.name.cmp(&b.name).then_with(|| {
            semver::Version::parse(&b.release)
                .ok()
                .cmp(&semver::Version::parse(&a.release).ok())
        })
    });
    let items: Vec<_> = items
        .into_iter()
        .map(|(p, archived, path)| {
            let members: Vec<_> = p.members.iter().map(|m| &m.name).collect();
            json!({"name":p.name,"release":p.release,"description":p.description,"author":p.author,
               "members":members,"archived":archived,"path":path})
        })
        .collect();
    Ok(json!({"items":items,"warnings":warnings}))
}
impl Package {
    fn check(&self) -> Result<()> {
        ensure!(!self.members.is_empty(), "Select at least one skill");
        ensure!(self.author.len() <= 200, "Author name too long");
        ensure!(self.description.len() <= 2048, "Description too long");
        let mut dirs = HashSet::new();
        let mut names = HashSet::new();
        for m in &self.members {
            check_skill_dir(&m.dir).with_context(|| format!("Invalid skill folder {}", m.dir))?;
            ensure!(
                dirs.insert(m.dir.to_lowercase()) && names.insert(m.name.to_lowercase()),
                "Duplicate skill name or folder: {}",
                m.name
            );
        }
        Ok(())
    }
    fn build(&self, market: &Path, sources: &[PathBuf]) -> Result<()> {
        let plugin = market.join("plugins").join(&self.name);
        let skills = plugin.join("skills");
        fs::create_dir_all(&skills)?;
        for (m, source) in self.members.iter().zip(sources) {
            let target = skills.join(&m.dir);
            fs::create_dir(&target)?;
            ensure!(
                inspect(source, Some(&target))?.version == m.digest,
                "Skill changed: {}",
                m.dir
            );
        }
        let write = |root: &Path, file: &str, value: Value| -> Result<()> {
            let file = root.join(file);
            fs::create_dir_all(file.parent().unwrap())?;
            fs::write(file, serde_json::to_vec_pretty(&value)?)?;
            Ok(())
        };
        let mut manifest =
            json!({"name":self.name,"version":self.release,"description":self.description});
        if !self.author.is_empty() {
            manifest["author"] = json!({"name":self.author});
        }
        write(&plugin, ".claude-plugin/plugin.json", manifest.clone())?;
        manifest["skills"] = json!("./skills/");
        write(&plugin, ".codex-plugin/plugin.json", manifest.clone())?;
        manifest.as_object_mut().unwrap().remove("skills");
        manifest.as_object_mut().unwrap().remove("author");
        manifest["$schema"] = json!("https://agent-plugins.org/schemas/1.0.0/plugin.schema.json");
        write(&plugin, "plugin.json", manifest)?;
        let source = format!("./plugins/{}", self.name);
        let market_name = format!("turnraft-{}", self.name);
        write(
            market,
            ".agents/plugins/marketplace.json",
            json!({"name":market_name,"plugins":[{
                "name":self.name,"source":{"source":"local","path":source},"category":"Productivity",
                "policy":{"installation":"AVAILABLE","authentication":"ON_INSTALL"}
            }]}),
        )?;
        write(
            market,
            ".claude-plugin/marketplace.json",
            json!({"name":market_name,"owner":{"name":if self.author.is_empty(){"Turnraft"}else{&self.author}},"metadata":{"description":self.description},"plugins":[{
                "name":self.name,"source":source,"description":self.description,"version":self.release
            }]}),
        )
    }
    fn sources(&self, dir: &Path) -> Result<Vec<PathBuf>> {
        let mut skills = dir.to_owned();
        for component in ["market", "plugins", &self.name, "skills"] {
            skills.push(component);
            require_dir(&skills)?;
        }
        self.members
            .iter()
            .map(|m| {
                let path = skills.join(&m.dir);
                let tree = inspect(&path, None)?;
                ensure!(
                    tree.version == m.digest && tree.files == m.files,
                    "Modified plugin skill: {}",
                    m.dir
                );
                Ok(path)
            })
            .collect()
    }
}
fn approve(req: &Value, plan: &mut Value) -> Result<bool> {
    let hash = format!("{:x}", Sha256::digest(serde_json::to_vec(plan)?));
    plan["version"] = json!(hash);
    if let Some(token) = req.get("version") {
        ensure!(
            token == &plan["version"],
            "Preview changed. Review the package again."
        );
        return Ok(true);
    }
    Ok(false)
}
fn pack(req: &Value, lib: &Skills) -> Result<Value> {
    let (name, release, _) = fields(req)?;
    let path = location(name, release, false)?;
    ensure!(
        absent(&path)? && absent(&location(name, release, true)?)?,
        "Version already exists. Choose another version."
    );
    let keys: Vec<SkillKey> = serde_json::from_value(req["keys"].clone())?;
    let mut package = Package {
        name: name.into(),
        release: release.into(),
        description: req["description"]
            .as_str()
            .map(str::trim)
            .filter(|s| !s.is_empty())
            .unwrap_or(name)
            .into(),
        author: req["author"].as_str().unwrap_or_default().trim().into(),
        members: vec![],
    };
    let mut paths = vec![];
    for key in keys {
        let (skill, text) = lib.read(&key)?;
        let tree = inspect(&skill.path, None)?;
        ensure!(lib.read(&key)?.1 == text, "Skill changed. Preview again.");
        package.members.push(Member {
            dir: key.dir,
            name: skill.name,
            digest: tree.version,
            files: tree.files,
            bytes: tree.bytes,
        });
        paths.push(skill.path);
    }
    package.check()?;
    let receipt = serde_json::to_vec(&package)?;
    ensure!(receipt.len() <= 8 * 1024 * 1024, "Manifest too large");
    let mut plan =
        json!({"action":"pack","package":package,"sources":paths,"path":path.join("market")});
    if approve(req, &mut plan)? {
        let parent = path.parent().unwrap();
        fs::create_dir_all(parent)?;
        let stage = tempfile::Builder::new()
            .prefix(".stage-")
            .tempdir_in(parent)?;
        package.build(&stage.path().join("market"), &paths)?;
        fs::write(stage.path().join("receipt.json"), receipt)?;
        publish(stage.path(), &path)?;
    }
    Ok(plan)
}

pub fn run(req: &Value) -> Result<Value> {
    let action = req["action"].as_str().context("Missing plugin action")?;
    if action == "list" {
        return list();
    }
    let lib = Skills::scoped(req["project"].as_str().map(Path::new))?;
    if action == "pack" {
        return pack(req, &lib);
    }
    let (name, release, archived) = fields(req)?;
    let dir = location(name, release, archived)?;
    let p = load(&dir, name, release)?;
    let mut plan = json!({"action":action,"package":p,"path":dir.join("market")});
    match action {
        "archive" | "restore" => {
            ensure!(archived == (action == "restore"), "Plugin state changed");
            let dest = location(name, release, !archived)?;
            ensure!(absent(&dest)?, "Version already exists");
            plan["destination"] = json!(dest);
            if approve(req, &mut plan)? {
                fs::create_dir_all(dest.parent().unwrap())?;
                publish(&dir, &dest)?;
            }
        }
        "show" => {
            p.sources(&dir)?;
            approve(req, &mut plan)?;
        }
        "status" => {
            let target = lib.root(req["to"].as_str().context("Choose a destination")?)?;
            ensure!(!target.builtin, "Read-only destination");
            let mut states = json!({"active":[],"disabled":[],"missing":[],"conflicts":[]});
            for m in &p.members {
                let active = target.package(&m.dir, false)?;
                let disabled = target.package(&m.dir, true)?;
                let matches =
                    |path: &Path| inspect(path, None).is_ok_and(|tree| tree.version == m.digest);
                let state = match (absent(&active)?, absent(&disabled)?) {
                    (false, true) if matches(&active) => "active",
                    (true, false) if matches(&disabled) => "disabled",
                    (true, true) => "missing",
                    _ => "conflicts",
                };
                states[state].as_array_mut().unwrap().push(json!(m.dir));
            }
            return Ok(states);
        }
        "install" | "enable" | "disable" => {
            ensure!(!archived, "Restore the plugin first");
            let target = lib.root(req["to"].as_str().context("Choose a destination")?)?;
            ensure!(!target.builtin, "Read-only destination");
            let sources = p.sources(&dir)?;
            let mut moves = vec![];
            let mut changes = vec![];
            let mut unchanged = vec![];
            let disabled = action == "disable";
            for (m, source) in p.members.iter().zip(sources) {
                let key = SkillKey {
                    app: target.app.into(),
                    dir: m.dir.clone(),
                    disabled: !disabled,
                };
                let dest = target.package(&m.dir, disabled)?;
                let opposite = target.package(&m.dir, !disabled)?;
                let skill = Skill {
                    key,
                    name: m.name.clone(),
                    description: String::new(),
                    path: source.clone(),
                    builtin: false,
                };
                if !absent(&dest)? {
                    ensure!(
                        absent(&opposite)? && inspect(&dest, None)?.version == m.digest,
                        "Conflicting skill: {}",
                        m.dir
                    );
                    unchanged.push(m.dir.clone());
                    continue;
                }
                lib.check_slot(target, &skill, disabled)?;
                let from = if action == "install" {
                    if !absent(&opposite)? {
                        ensure!(
                            inspect(&opposite, None)?.version == m.digest,
                            "Conflicting disabled skill: {}",
                            m.dir
                        );
                        unchanged.push(m.dir.clone());
                        continue;
                    }
                    lib.check_slot(target, &skill, true)?;
                    source
                } else {
                    ensure!(
                        !absent(&opposite)? && inspect(&opposite, None)?.version == m.digest,
                        "Missing or modified skill: {}",
                        m.dir
                    );
                    opposite
                };
                changes.push(json!({"from":from,"to":dest}));
                moves.push((from, dest, &m.digest));
            }
            plan["changes"] = json!(changes);
            plan["unchanged"] = json!(unchanged);
            plan["destination"] = json!(target.directory(disabled));
            if approve(req, &mut plan)? && !moves.is_empty() {
                apply_group(&target.directory(disabled), moves, action == "install")?;
            }
        }
        _ => anyhow::bail!("Unknown plugin operation"),
    }
    Ok(plan)
}

// Preflight every member before publishing any of them. If a rename races another
// writer, undo prior moves without replacing files created by that writer.
fn apply_group(parent: &Path, moves: Vec<(PathBuf, PathBuf, &String)>, copy: bool) -> Result<()> {
    fs::create_dir_all(parent)?;
    require_dir(parent)?;
    let stage = tempfile::Builder::new()
        .prefix(".plugin-")
        .tempdir_in(parent)?;
    let mut ready = vec![];
    for (i, (source, dest, digest)) in moves.into_iter().enumerate() {
        let from = if copy {
            let p = stage.path().join(i.to_string());
            fs::create_dir(&p)?;
            ensure!(
                inspect(&source, Some(&p))?.version == *digest,
                "Source changed"
            );
            p
        } else {
            source
        };
        ready.push((from, dest, digest));
    }
    for (i, (from, to, digest)) in ready.iter().enumerate() {
        let result = (|| {
            ensure!(
                inspect(from, None)?.version == **digest,
                "Skill changed: {}",
                from.display()
            );
            publish(from, to)
        })();
        if let Err(e) = result {
            let mut failed = vec![];
            for (src, dst, version) in ready[..i].iter().rev() {
                if !inspect(dst, None).is_ok_and(|v| v.version == **version)
                    || publish(dst, src).is_err()
                {
                    failed.push(dst.display().to_string());
                }
            }
            ensure!(
                failed.is_empty(),
                "{e}. Check these paths: {}",
                failed.join(", ")
            );
            return Err(e);
        }
    }
    Ok(())
}

// Rebuild from the reviewed members, excluding receipts, local paths and any files
// that someone may have added beside the generated manifests.
pub fn export(name: &str, release: &str, archived: bool, output: &Path) -> Result<()> {
    use zip::{write::SimpleFileOptions, ZipWriter};
    let dir = location(name, release, archived)?;
    let package = load(&dir, name, release)?;
    let sources = package.sources(&dir)?;
    ensure!(
        output.extension().is_some_and(|s| s == "zip") && absent(output)?,
        "Choose a new .zip file"
    );
    let tmp = tempfile::tempdir()?;
    package.build(tmp.path(), &sources)?;
    let parent = output
        .parent()
        .filter(|p| !p.as_os_str().is_empty())
        .unwrap_or(Path::new("."));
    let mut file = tempfile::NamedTempFile::new_in(parent)?;
    let mut zip = ZipWriter::new(file.as_file_mut());
    for entry in WalkDir::new(tmp.path()).sort_by_file_name().min_depth(1) {
        let entry = entry?;
        let path = entry.path();
        let rel = path
            .strip_prefix(tmp.path())?
            .to_str()
            .context("Invalid file name")?;
        ensure!(
            !rel.contains('\\') && !rel.contains(':'),
            "Unsafe archive path"
        );
        let member = format!("{name}-{release}/{rel}");
        if entry.file_type().is_dir() {
            zip.add_directory(member, SimpleFileOptions::default())?;
        } else {
            let mut options =
                SimpleFileOptions::default().compression_method(zip::CompressionMethod::Deflated);
            #[cfg(unix)]
            {
                use std::os::unix::fs::PermissionsExt;
                options = options.unix_permissions(entry.metadata()?.permissions().mode() & 0o777);
            }
            zip.start_file(member, options)?;
            std::io::copy(&mut open_file(path)?, &mut zip)?;
        }
    }
    zip.finish()?;
    file.persist_noclobber(output)?;
    Ok(())
}
