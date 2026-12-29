//! Passive hints for private Claude Code follow-ups. Never run a helper, load
//! a plugin, or treat a configured origin as proof of the runtime destination.
use super::*;
use std::collections::{BTreeMap, BTreeSet};

pub(crate) struct Review {
    pub stamp: String,
    pub origin: Option<String>,
    pub model: Option<String>,
}

fn model(raw: &str) -> Option<String> {
    (model_id(raw)
        && !raw.contains('@')
        && !raw.starts_with("sk-")
        && !crate::privacy::possible_credential(raw))
    .then(|| raw.to_owned())
}

fn unique(values: BTreeSet<String>) -> Option<String> {
    (values.len() == 1).then(|| values.into_iter().next().unwrap())
}

impl Review {
    pub fn capture(workspace: &Path) -> Result<Self> {
        let lib = Library::local()?;
        let root = lib.session_home("claude")?;
        let (exe, _) = crate::teams::locate("claude")?;
        let resolved = exe.canonicalize()?;
        let metadata = resolved.metadata()?;
        let mut files = BTreeSet::from([root.join("settings.json")]);
        for dir in workspace.ancestors() {
            for name in ["settings.json", "settings.local.json"] {
                files.insert(dir.join(".claude").join(name));
            }
            if dir.join(".git").try_exists()? {
                break;
            }
        }
        #[cfg(target_os = "macos")]
        files.insert(PathBuf::from(
            "/Library/Application Support/ClaudeCode/managed-settings.json",
        ));
        #[cfg(target_os = "linux")]
        files.insert(PathBuf::from("/etc/claude-code/managed-settings.json"));
        let mut env = BTreeMap::new();
        for (key, value) in std::env::vars_os() {
            let Some(name) = key.to_str() else { continue };
            if name.starts_with("ANTHROPIC_")
                || name.starts_with("CLAUDE_CODE_")
                || matches!(
                    name.to_ascii_uppercase().as_str(),
                    "HTTP_PROXY"
                        | "HTTPS_PROXY"
                        | "ALL_PROXY"
                        | "NO_PROXY"
                        | "CLAUDE_CONFIG_DIR"
                        | "AWS_PROFILE"
                        | "AWS_REGION"
                        | "AWS_DEFAULT_REGION"
                )
            {
                env.insert(
                    name.to_owned(),
                    value
                        .into_string()
                        .map_err(|_| anyhow::anyhow!("Invalid environment"))?,
                );
            }
        }
        let launcher = (exe, resolved, metadata.len(), metadata.modified()?);
        Self::read(files, &env, &launcher)
    }

    fn read(
        files: BTreeSet<PathBuf>,
        env: &BTreeMap<String, String>,
        launcher: &impl Serialize,
    ) -> Result<Self> {
        let mut layers = BTreeMap::new();
        let mut endpoints = BTreeSet::new();
        let mut models = BTreeSet::new();
        let mut external = false;
        let mut collect = |key: &str, value: &str| match key {
            "ANTHROPIC_BASE_URL" => {
                endpoints.insert(value.to_owned());
            }
            "ANTHROPIC_MODEL" | "model" => {
                models.insert(value.to_owned());
            }
            "CLAUDE_CODE_USE_BEDROCK" | "CLAUDE_CODE_USE_VERTEX" | "CLAUDE_CODE_USE_FOUNDRY" => {
                external = true
            }
            _ => (),
        };
        for (key, value) in env {
            collect(key, value);
        }
        for path in files {
            ensure!(
                !path.parent().is_some_and(Path::is_symlink),
                "Redirected settings directory"
            );
            let raw = read_native(&path)?;
            layers.insert(path, digest(raw.as_deref()));
            let Some(text) = raw else { continue };
            let doc = recovery::values("claude", &text)?;
            ensure!(doc.is_object(), "Invalid Claude Code settings");
            if let Some(value) = doc.get("model") {
                collect("model", value.as_str().context("Invalid model")?);
            }
            if let Some(vars) = doc.get("env") {
                for (key, value) in vars.as_object().context("Invalid settings environment")? {
                    if key.starts_with("ANTHROPIC_") || key.starts_with("CLAUDE_CODE_USE_") {
                        collect(key, value.as_str().context("Invalid setting")?);
                    }
                }
            }
        }
        let stamp = format!(
            "{:x}",
            Sha256::digest(serde_json::to_vec(&(launcher, layers, env))?)
        );
        Ok(Self {
            stamp,
            origin: unique(endpoints)
                .filter(|_| !external)
                .and_then(|s| configured_origin(&s)),
            model: unique(models).and_then(|s| model(&s)),
        })
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn no_secrets_or_precedence_guesses_in_hints() {
        let home = tempfile::tempdir().unwrap();
        let path = home.path().join("settings.json");
        let env = BTreeMap::from([(
            "ANTHROPIC_BASE_URL".into(),
            "https://name:password@local.test/secret?key=private".into(),
        )]);
        let read = || Review::read(BTreeSet::from([path.clone()]), &env, &"test");
        let first = read().unwrap();
        assert_eq!(first.origin.as_deref(), Some("https://local.test"));
        fs::write(&path,r#"{"model":"sonnet","env":{"ANTHROPIC_MODEL":"haiku","ANTHROPIC_BASE_URL":"https://other.test"}}"#).unwrap();
        let conflict = read().unwrap();
        assert!(conflict.model.is_none() && conflict.origin.is_none());
        assert_ne!(first.stamp, conflict.stamp);
        fs::write(
            &path,
            r#"{"model":"sk-private","env":{"CLAUDE_CODE_USE_VERTEX":"1"}}"#,
        )
        .unwrap();
        let hidden = read().unwrap();
        assert!(hidden.model.is_none() && hidden.origin.is_none());
        fs::write(&path, r#"{"model":"sonnet","model":"haiku"}"#).unwrap();
        assert!(read().is_err());
    }
}
