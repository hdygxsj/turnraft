//! File choices are identifiers from a fixed catalog, never renderer paths.
use super::*;

pub(in crate::config::vault) struct Files {
    entries: Vec<(String, PathBuf)>,
    selected: usize,
    project: bool,
}

impl Files {
    pub fn new(project: Option<&Path>) -> Result<Self> {
        let mut entries = Vec::new();
        let mut selected = 0;
        if let Some(root) = project {
            crate::desk::project(root)?;
            ensure!(
                !root.join(".opencode").is_symlink(),
                "Linked directory not supported"
            );
            for key in [
                ".opencode/opencode.json",
                ".opencode/opencode.jsonc",
                "opencode.json",
                "opencode.jsonc",
            ] {
                entries.push((key.to_string(), root.join(key)));
            }
            selected = 2;
            for (i, (_, path)) in entries.iter().enumerate() {
                if path.is_symlink() || path.try_exists()? {
                    selected = i;
                    break;
                }
            }
            // Measured with local MCP servers: v1.3.3 loads JSON last,
            // v2.6.7 loads JSONC last. Use a grouped map as evidence of v2.
            if matches!(selected, 0 | 2)
                && entries[selected + 1].1.is_file()
                && entries[selected..=selected + 1].iter().any(|(_, path)| {
                    read_native(path)
                        .and_then(|text| open_code::format(text.as_deref()))
                        .ok()
                        .flatten()
                        == Some("servers")
                })
            {
                selected += 1;
            }
        } else {
            let user = Config::local("opencode".into())?;
            let explicit = std::env::var_os("OPENCODE_CONFIG").is_some_and(|s| !s.is_empty());
            for (i, path) in std::iter::once(user.path).chain(user.layers).enumerate() {
                let key = if i == 0 && explicit {
                    "OPENCODE_CONFIG"
                } else {
                    path.file_name()
                        .and_then(|n| n.to_str())
                        .context("Invalid OpenCode filename")?
                };
                entries.push((key.to_string(), path));
            }
        }
        Ok(Self {
            entries,
            selected,
            project: project.is_some(),
        })
    }

    pub fn options(&self) -> Result<Value> {
        let mut files = Vec::new();
        for (i, (key, path)) in self.entries.iter().enumerate() {
            let exists = path.is_symlink() || path.try_exists()?;
            if !exists && i != self.selected {
                continue;
            }
            let info = read_native(path).and_then(|body| {
                let layout = open_code::format(body.as_deref())?;
                let count = if let Some(text) = body {
                    open_code::read(&recovery::values("opencode", &text)?)?
                        .as_object()
                        .context("Invalid table")?
                        .len()
                } else {
                    0
                };
                Ok(json!({"layout":layout,"count":count}))
            });
            let mut row = info.unwrap_or_else(|_| json!({"invalid":true}));
            row["file"] = json!(key);
            row["exists"] = json!(exists);
            files.push(row);
        }
        Ok(json!({"selected":self.entries[self.selected].0,"files":files}))
    }

    pub fn config(mut self, choice: Option<&str>) -> Result<Config> {
        let index = if let Some(key) = choice {
            self.entries
                .iter()
                .position(|(k, _)| k == key)
                .context("Unknown OpenCode MCP file")?
        } else {
            self.selected
        };
        let (_, path) = self.entries.remove(index);
        // An old selection must not silently recreate a deleted secondary file.
        ensure!(
            index == self.selected || path.try_exists()?,
            "MCP settings changed"
        );
        let mut layers = self.entries.into_iter().map(|(_, p)| p).collect::<Vec<_>>();
        let mut user = Config::local("opencode".into())?;
        if path == user.path {
            if self.project {
                user.layers.extend(layers);
            }
            return Ok(user);
        }
        let key = digest(path.to_str());
        // A project can be the global config directory. Keep the same lock,
        // sibling checks and backups for that file whichever view opened it.
        let global = user.layers.contains(&path);
        let storage = if self.project && !global {
            dirs::home_dir()
                .context("Missing home")?
                .join(".turnraft/files")
                .join(format!("{key}.json"))
        } else {
            if self.project {
                layers.extend(
                    std::iter::once(user.path)
                        .chain(user.layers)
                        .filter(|p| p != &path),
                );
            }
            // Same snapshot directory as API profiles, separate pending write.
            user.storage
                .with_file_name(format!("opencode-mcp-{key}.json"))
        };
        Ok(Config {
            app: "opencode".into(),
            path,
            layers,
            storage,
        })
    }
}

// Serialise writes to secondary user files with profile changes. Never
// reconcile a pending API write against a different file's contents.
pub(in crate::config::vault) fn guard(c: &Config) -> Result<Option<File>> {
    let api = Config::local("opencode".into())?;
    if c.storage == api.storage || c.storage.parent() != api.storage.parent() {
        return Ok(None);
    }
    let lock = api.acquire()?;
    let state = api.load_state()?;
    ensure!(
        state.pending.is_none() && state.backup.is_none(),
        "Restore the active API profile before changing MCP in this file"
    );
    Ok(Some(lock))
}
