//! Resolve session roots once per operation. An explicit relative override
//! disables that source, including its copy destinations. Falling back to the
//! real home would silently mix a separate profile with the user's own data.
use super::*;

fn override_path(agent: &str) -> Option<(&'static str, PathBuf)> {
    let keys: &[&str] = match agent {
        "codex" => &["CODEX_HOME"],
        "claude" => &["CLAUDE_CONFIG_DIR"],
        "qoder-cli" => &["TURNRAFT_QODER_HOME", "QODER_CONFIG_DIR"],
        "new-qoder" => &["TURNRAFT_NEW_QODER_DB"],
        "cursor" => &["TURNRAFT_CURSOR_HOME"],
        "trae" => &["TURNRAFT_TRAE_STORAGE"],
        "opencode" => &["TURNRAFT_OPENCODE_DB"],
        _ => &[],
    };
    keys.iter().find_map(|&name| {
        std::env::var_os(name)
            .filter(|value| !value.is_empty())
            .map(|value| (name, PathBuf::from(value)))
    })
}

// Only the JSONL clients share their session and settings roots.
pub(super) fn client_home(agent: &str, default: PathBuf) -> PathBuf {
    override_path(agent).map_or(default, |(_, path)| path)
}

fn xdg_source(agent: &str) -> Option<&'static str> {
    let name = match agent {
        "opencode" => "XDG_DATA_HOME",
        "trae" | "new-qoder" if cfg!(target_os = "linux") => "XDG_CONFIG_HOME",
        _ => return None,
    };
    std::env::var_os(name)
        .filter(|v| Path::new(v).is_absolute())
        .map(|_| name)
}

impl Library {
    pub fn local() -> Result<Self> {
        let base = dirs::home_dir().context("Cannot locate your home directory")?;
        ensure!(base.is_absolute(), "Use an absolute home directory");
        let support = desktop_config_root(&base);
        let data = xdg_root("XDG_DATA_HOME", base.join(".local/share"));
        let mut lib = Self {
            team_home: Some(base.clone()),
            journal: copies::Journal::local(base.join(".turnraft")),
            homes: HashMap::new(),
            overrides: HashMap::new(),
            codex_target: None,
        };
        for (agent, default) in [
            ("claude", base.join(".claude")),
            ("codex", base.join(".codex")),
            ("qoder-cli", base.join(".qoder")),
            ("cursor", base),
            (
                "new-qoder",
                support.join("com.qoder.app.stable/main.sqlite"),
            ),
            ("opencode", data.join("opencode/opencode.db")),
            ("trae", support.join("Trae/User/workspaceStorage")),
        ] {
            let path = if let Some((name, path)) = override_path(agent) {
                lib.overrides.insert(agent, name);
                path
            } else {
                if let Some(name) = xdg_source(agent) {
                    lib.overrides.insert(agent, name);
                }
                default
            };
            if path.is_absolute() {
                lib.homes.insert(agent, path);
            }
        }
        Ok(lib)
    }

    pub(super) fn session_home(&self, agent: &str) -> Result<&Path> {
        self.homes
            .get(agent)
            .map(PathBuf::as_path)
            .with_context(|| match self.overrides.get(agent) {
                Some(name) => format!("Set {name} to an absolute path and restart Turnraft"),
                None => "Session storage unavailable".into(),
            })
    }

    pub(super) fn relative_root(&self, agent: &str) -> bool {
        !self.homes.contains_key(agent) && self.overrides.contains_key(agent)
    }
}

pub(super) const OPENCODE_OVERRIDES: [&str; 3] =
    ["OPENCODE_DB", "OPENCODE_DATABASE", "OPENCODE_SERVER_URL"];

impl Library {
    // Turnraft can read arbitrary imported databases. A native CLI launched
    // against its own storage cannot safely resume a session from one of them.
    pub(super) fn native_opencode_data(&self) -> Result<Option<PathBuf>> {
        let home = dirs::home_dir().context("Missing home")?;
        let data = xdg_root("XDG_DATA_HOME", home.join(".local/share"));
        let local = self.session_home("opencode")? == data.join("opencode/opencode.db")
            && OPENCODE_OVERRIDES
                .iter()
                .all(|k| std::env::var_os(k).is_none_or(|v| v.is_empty()));
        Ok(local.then_some(data))
    }
}
