//! Passive OpenCode settings review. Never launch a client, resolve plugins,
//! read {file:...} substitutions or include settings text in a review.
use super::*;
use std::collections::{BTreeMap, BTreeSet};

const INVALID: &str = "Cannot verify OpenCode settings";

// A shared lease spans the final two checks and the actual client request.
// Native writes through Turnraft fail promptly instead of blocking the UI.
fn lease(directory: &Path, write: bool) -> Result<File> {
    private_dir(directory)?;
    let path = directory.join("opencode-use.lock");
    ensure!(!path.is_symlink(), INVALID);
    let file = File::options()
        .read(true)
        .write(true)
        .create(true)
        .truncate(false)
        .open(path)?;
    if write {
        file.try_lock()
            .context("An OpenCode member is using the settings")?;
    } else {
        file.try_lock_shared()
            .context("OpenCode settings are being changed. Refresh first.")?;
    }
    Ok(file)
}

pub(crate) fn read_guard() -> Result<File> {
    lease(&dirs::home_dir().context(INVALID)?.join(".turnraft"), false)
}

pub(super) fn write_guard(config: &Config) -> Result<File> {
    let mut dir = config.storage.parent().context(INVALID)?;
    if dir.ends_with(".turnraft/files") {
        dir = dir.parent().context(INVALID)?;
    }
    lease(dir, true)
}

// Include candidate filenames even when absent. A second file can override
// the first without changing it. Do not infer precedence across CLI versions.
fn paths(home: &Path, workspace: &Path, v2: bool) -> Result<BTreeSet<PathBuf>> {
    let global = config_root(home).join("opencode");
    let mut dirs = BTreeSet::from([global.clone(), home.join(".opencode")]);
    let mut paths = BTreeSet::new();
    if !v2 {
        paths.insert(global.join("config.json"));
    }
    for name in ["OPENCODE_CONFIG", "OPENCODE_CONFIG_DIR"] {
        if let Some(path) = std::env::var_os(name)
            .filter(|s| !s.is_empty())
            .map(PathBuf::from)
        {
            ensure!(path.is_absolute(), INVALID);
            if name == "OPENCODE_CONFIG_DIR" {
                dirs.insert(path);
            } else {
                ensure!(
                    matches!(
                        path.extension().and_then(|e| e.to_str()),
                        Some("json" | "jsonc")
                    ),
                    INVALID
                );
                paths.insert(path);
            }
        }
    }
    for root in workspace.ancestors() {
        dirs.insert(root.to_owned());
        dirs.insert(root.join(".opencode"));
        if root.join(".git").try_exists()? {
            break;
        }
    }
    for dir in dirs {
        ensure!(!dir.is_symlink(), INVALID);
        for name in ["opencode.json", "opencode.jsonc"] {
            paths.insert(dir.join(name));
        }
    }
    Ok(paths)
}

pub(crate) struct Review {
    pub stamp: String,
    // None also covers conflicting layers and nonliteral base URLs.
    origins: BTreeMap<String, Option<String>>,
    default: Option<(String, String)>,
}

#[derive(Serialize, PartialEq)]
pub struct ModelHint {
    pub model: String,
    pub origin: Option<String>,
}

fn safe_model(provider: &str, model: &str) -> bool {
    let valid = |s: &str| {
        model_id(s)
            && s.as_bytes()[0].is_ascii_alphanumeric()
            && !s.contains('@')
            && !s.starts_with("sk-")
            && !crate::privacy::possible_credential(s)
    };
    valid(provider)
        && !provider.contains(['/', ':'])
        && model.len() <= 256
        && model.split('/').all(valid)
        && !(provider == "turnraft" && model == "imported")
}

// Only v1 needs an explicit model on every imported user message. Do not
// expand settings or guess which of two conflicting layers wins.
#[derive(Default)]
struct ModelDefaults {
    models: BTreeSet<String>,
    enabled: Vec<BTreeSet<String>>,
    disabled: BTreeSet<String>,
}

impl ModelDefaults {
    fn collect(&mut self, doc: &Value) -> Option<()> {
        doc.as_object()?;
        if let Some(model) = doc.get("model") {
            self.models.insert(model.as_str()?.to_owned());
        }
        for key in ["enabled_providers", "disabled_providers"] {
            if let Some(value) = doc.get(key) {
                let ids = value
                    .as_array()?
                    .iter()
                    .map(|id| id.as_str().map(str::to_owned))
                    .collect::<Option<BTreeSet<_>>>()?;
                if key == "enabled_providers" {
                    self.enabled.push(ids);
                } else {
                    self.disabled.extend(ids);
                }
            }
        }
        Some(())
    }

    fn resolve(
        self,
        recent: impl FnOnce() -> Option<(String, String)>,
    ) -> Option<(String, String)> {
        if self.models.len() > 1 {
            return None;
        }
        let (provider, model) = if let Some(id) = self.models.first() {
            let (p, m) = id.split_once('/')?;
            (p.to_owned(), m.to_owned())
        } else {
            recent()?
        };
        (safe_model(&provider, &model)
            && !self.disabled.contains(&provider)
            && self.enabled.iter().all(|ids| ids.contains(&provider)))
        .then_some((provider, model))
    }
}

pub(crate) fn copy_model(
    workspace: &Path,
    recent: impl FnOnce() -> Option<(String, String)>,
) -> Option<(String, String)> {
    if !workspace.is_absolute()
        || !workspace.is_dir()
        || std::env::var_os("OPENCODE_DISABLE_PROJECT_CONFIG").is_some()
    {
        return None;
    }
    // Match the physical cwd clients see (including macOS /var → /private/var).
    let files = paths(&dirs::home_dir()?, &workspace.canonicalize().ok()?, false).ok()?;
    let mut defaults = ModelDefaults::default();
    read_layers(files, &inline_config().ok()?, |_, doc| {
        defaults.collect(doc).context(INVALID)
    })
    .ok()?;
    defaults.resolve(recent)
}

fn inline_config() -> Result<String> {
    std::env::var("OPENCODE_CONFIG_CONTENT").or_else(|e| match e {
        std::env::VarError::NotPresent => Ok(String::new()),
        _ => Err(anyhow::anyhow!(INVALID)),
    })
}

// Share the same layer discovery, limits and strict parser. Only a settings
// review needs to inspect the environment referenced by substitutions.
fn read_layers(
    files: BTreeSet<PathBuf>,
    inline: &str,
    mut visit: impl FnMut(&str, &Value) -> Result<()>,
) -> Result<Vec<(PathBuf, String)>> {
    let mut bytes = 0usize;
    let mut layers = Vec::new();
    let mut collect = |text: &str| -> Result<()> {
        bytes += text.len();
        ensure!(bytes <= 32 * 1024 * 1024, INVALID);
        visit(text, &opencode_settings(text)?)
    };
    for path in files {
        let text = read_native(&path)?;
        if let Some(text) = &text {
            collect(text)?;
        }
        layers.push((path, digest(text.as_deref())));
    }
    if !inline.trim().is_empty() {
        collect(inline)?;
    }
    Ok(layers)
}

fn origin(value: &Value) -> Option<String> {
    let raw = value.as_str()?;
    if raw.contains(['{', '}', '$', '\\']) || raw.chars().any(char::is_control) {
        return None;
    }
    let url = url::Url::parse(raw).ok()?;
    (matches!(url.scheme(), "http" | "https")
        && url
            .host_str()
            .is_some_and(|h| !crate::privacy::possible_credential(h)))
    .then(|| url.origin().ascii_serialization())
}

impl Review {
    pub fn capture(workspace: &Path, v2: bool) -> Result<Self> {
        let home = dirs::home_dir().context(INVALID)?;
        let files = paths(&home, workspace, v2)?;
        let mut review = Self::read(files, &inline_config()?, v2)?;
        // The stamp still covers all candidate files, but a disabled project
        // layer must not supply an apparent route to a launch preview.
        if std::env::var_os("OPENCODE_DISABLE_PROJECT_CONFIG").is_some() {
            review.default = None;
            review.origins.clear();
        }
        Ok(review)
    }

    fn read(files: BTreeSet<PathBuf>, inline: &str, v2: bool) -> Result<Self> {
        let mut origins = BTreeMap::new();
        let mut defaults = Some(ModelDefaults::default());
        let mut vars = BTreeSet::from(
            [
                "OPENCODE_CONFIG",
                "OPENCODE_CONFIG_DIR",
                "OPENCODE_DISABLE_PROJECT_CONFIG",
                "OPENAI_BASE_URL",
                "ANTHROPIC_BASE_URL",
                "OPENCODE_MODELS_URL",
                "HTTP_PROXY",
                "HTTPS_PROXY",
                "ALL_PROXY",
                "NO_PROXY",
                "http_proxy",
                "https_proxy",
                "all_proxy",
                "no_proxy",
            ]
            .map(String::from),
        );
        let (providers, options) = if v2 {
            ("providers", "settings")
        } else {
            ("provider", "options")
        };
        let layers = read_layers(files, inline, |text, doc| {
            if let Some(d) = &mut defaults {
                if d.collect(doc).is_none() {
                    defaults = None;
                }
            }
            for token in text.split("{env:").skip(1) {
                if let Some((name, _)) = token.split_once('}') {
                    if name.len() <= 256
                        && name.bytes().all(|b| b.is_ascii_alphanumeric() || b == b'_')
                    {
                        vars.insert(name.to_owned());
                    }
                }
            }
            if let Some(entries) = doc[providers].as_object() {
                for (id, entry) in entries {
                    if let Some(url) = entry[options].get("baseURL") {
                        let next = origin(url);
                        let current = origins.entry(id.clone()).or_insert_with(|| next.clone());
                        if *current != next {
                            *current = None;
                        }
                    }
                }
            }
            Ok(())
        })?;
        let env = vars
            .into_iter()
            .map(|name| {
                let value = std::env::var_os(&name)
                    .map(|s| format!("{:x}", Sha256::digest(s.as_encoded_bytes())));
                (name, value)
            })
            .collect::<Vec<_>>();
        let stamp = digest(Some(&serde_json::to_string(&(
            "opencode-settings-v1",
            v2,
            layers,
            digest(Some(inline)),
            env,
        ))?));
        let default = defaults.and_then(|d| d.resolve(|| None));
        Ok(Self {
            stamp,
            origins,
            default,
        })
    }

    pub fn default_hint(&self) -> Option<ModelHint> {
        let (provider, model) = self.default.as_ref()?;
        self.model_hint(provider, model)
    }

    pub fn model_hint(&self, provider: &str, model: &str) -> Option<ModelHint> {
        safe_model(provider, model).then(|| ModelHint {
            model: format!("{provider}/{model}"),
            origin: self.origins.get(provider).cloned().flatten(),
        })
    }

    // Use the model recorded by the client. A default model from another
    // layer is not evidence of the route of a resumed session.
    pub fn hint(&self, selected: Option<&(String, String)>, session: bool) -> Value {
        let Some(hint) = selected.and_then(|(p, m)| self.model_hint(p, m)) else {
            return json!({});
        };
        let key = if session {
            "session_model"
        } else {
            "last_model"
        };
        json!({key: hint.model, "origin": hint.origin})
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn redacts_both_formats_and_binds_paths_keys_and_new_layers() {
        let root = tempfile::tempdir().unwrap();
        let settings = root.path().join("opencode.json");
        let overlay = root.path().join("opencode.jsonc");
        let model = ("alpha".into(), "chat".into());
        for (v2, providers, options) in [
            (false, "provider", "options"),
            (true, "providers", "settings"),
        ] {
            let read = |inline: &str| {
                Review::read(
                    BTreeSet::from([settings.clone(), overlay.clone()]),
                    inline,
                    v2,
                )
                .unwrap()
            };
            let config=json!({providers:{"alpha":{options:{"baseURL":"https://user:password@host.example:8443/path?a=private#fragment","apiKey":"secret"}}}}).to_string();
            let first = read(&config);
            let hint = first.hint(Some(&model), false);
            assert_eq!(
                hint,
                json!({"last_model":"alpha/chat","origin":"https://host.example:8443"})
            );
            for field in ["secret", "path", "private", "password"] {
                let updated = read(&config.replace(field, "updated"));
                assert_ne!(updated.stamp, first.stamp);
                assert_eq!(updated.hint(Some(&model), false), hint);
            }
            fs::write(&settings, &config).unwrap();
            let before = read("");
            assert_ne!(before.stamp, first.stamp);
            fs::write(&overlay, config.replace("host.example", "another.example")).unwrap();
            let conflict = read("");
            assert_ne!(conflict.stamp, before.stamp);
            assert!(conflict.hint(Some(&model), false)["origin"].is_null());
            fs::remove_file(&overlay).unwrap();
            fs::remove_file(&settings).unwrap();
        }
    }

    #[test]
    fn no_resolution_of_dynamic_or_ambiguous_settings() {
        for url in [
            "https://{env:HOST}/api",
            "https://$HOST",
            "{file:secret}",
            "file:///user",
            "data:x",
            "not a url",
        ] {
            assert!(origin(&json!(url)).is_none());
        }
        for input in [r#"{"model":"x","\u006dodel":"y"}"#, r#"[]"#, "{"] {
            assert!(Review::read(BTreeSet::new(), input, true).is_err());
        }
        let review = Review::read(BTreeSet::new(), "{}", false).unwrap();
        assert_eq!(
            review.hint(Some(&("fake@host".into(), "x".into())), false),
            json!({})
        );
    }

    #[test]
    fn readers_share_a_nonblocking_guard_with_native_settings_writers() {
        let home = tempfile::tempdir().unwrap();
        let dir = home.path().join(".turnraft");
        let a = lease(&dir, false).unwrap();
        let b = lease(&dir, false).unwrap();
        let mut config = Config {
            layers: vec![],
            app: "opencode".to_string(),
            path: home.path().join("opencode.json"),
            storage: dir.join("opencode.json"),
        };
        assert!(write_guard(&config).is_err());
        drop(a);
        config.storage = dir.join("files/project.json");
        assert!(write_guard(&config).is_err());
        drop(b);
        let exclusive = write_guard(&config).unwrap();
        assert!(lease(&dir, false).is_err());
        drop(exclusive);
        assert!(lease(&dir, false).is_ok());
    }
}
