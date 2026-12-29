//! Per-agent local profiles. Only public fields cross the outgoing IPC boundary.
pub(crate) mod claude_review;
pub(crate) mod codex_resume;
pub(crate) mod member_use;

pub(crate) mod codex_terminal;
mod impact;
mod opencode;
pub(crate) mod opencode_review;
pub use opencode::OpenCodeFormat;
mod recovery;
pub mod vault;
use super::*;
use crate::locations::client_home;
use serde::Deserialize;
use serde_json::json;
use tempfile::NamedTempFile;
use toml_edit::{DocumentMut, Item, Table};

pub(crate) fn opencode_settings(text: &str) -> Result<Value> {
    recovery::values("opencode", text)
}

#[derive(Serialize, Deserialize, Clone)]
pub struct Profile {
    #[serde(default)]
    id: String,
    name: String,
    endpoint: String,
    model: String,
    protocol: String,
    #[serde(default)]
    notes: String,
    #[serde(default)]
    effort: String,
    #[serde(default)]
    aliases: std::collections::BTreeMap<String, String>,
    #[serde(default)]
    models: Vec<String>,
}
#[derive(Deserialize)]
pub struct Draft {
    #[serde(flatten)]
    profile: Profile,
    #[serde(default)]
    copy_from: String,
    secret: String,
}
#[derive(Serialize, Deserialize)]
struct Stored {
    profile: Profile,
    secret: String,
}
#[derive(Serialize, Deserialize, Clone, PartialEq)]
struct Backup {
    #[serde(skip_serializing_if = "Option::is_none")]
    opencode_format: Option<OpenCodeFormat>,
    #[serde(default)]
    managed: Option<String>,
    path: PathBuf,
    original: Option<String>,
    active: String,
    hash: String,
}
#[derive(Serialize, Deserialize)]
struct Pending {
    before: String,
    after: String,
    next: Option<Backup>,
}
#[derive(Default, Serialize, Deserialize)]
struct State {
    profiles: Vec<Stored>,
    backup: Option<Backup>,
    pending: Option<Pending>,
}
#[derive(Serialize)]
pub struct Status {
    #[serde(skip_serializing_if = "Option::is_none")]
    pub opencode_format: Option<OpenCodeFormat>,
    profiles: Vec<Profile>,
    path: PathBuf,
    active: Option<String>,
    conflict: bool,
    recovery: Option<recovery::StateCode>,
    modified: bool,
    storage: PathBuf,
}
#[derive(Serialize)]
pub struct Plan {
    #[serde(skip_serializing_if = "Option::is_none")]
    opencode_format: Option<OpenCodeFormat>,
    #[serde(skip_serializing_if = "Option::is_none")]
    codex_history: Option<impact::Impact>,
    fields: Vec<&'static str>,
    profile: Option<Profile>,
    path: PathBuf,
    version: String,
    exists: bool,
    removes: bool,
}
pub struct Config {
    layers: Vec<PathBuf>,
    app: String,
    path: PathBuf,
    storage: PathBuf,
}
fn digest(s: Option<&str>) -> String {
    s.map(|s| format!("{:x}", Sha256::digest(s.as_bytes())))
        .unwrap_or_else(|| "absent".into())
}
fn read_native(p: &Path) -> Result<Option<String>> {
    ensure!(!p.is_symlink(), "Symlinked settings are not supported");
    match fs::metadata(p) {
        Ok(m) => {
            ensure!(
                m.is_file() && m.len() <= 8 * 1024 * 1024,
                "Invalid settings file"
            );
            Ok(Some(fs::read_to_string(p)?))
        }
        Err(e) if e.kind() == std::io::ErrorKind::NotFound => Ok(None),
        Err(e) => Err(e.into()),
    }
}
pub(crate) fn private_dir(dir: &Path) -> Result<()> {
    ensure!(dir.is_absolute() && !dir.is_symlink(), "Invalid directory");
    let mut b = fs::DirBuilder::new();
    #[cfg(unix)]
    {
        use std::os::unix::fs::DirBuilderExt;
        b.mode(0o700);
    }
    b.recursive(true).create(dir)?;
    Ok(())
}
pub(crate) fn write_file(p: &Path, bytes: &[u8], guard: Option<&str>) -> Result<()> {
    let dir = p.parent().context("Missing parent")?;
    private_dir(dir)?;
    let mut tmp = NamedTempFile::new_in(dir)?;
    #[cfg(unix)]
    {
        use std::os::unix::fs::PermissionsExt;
        tmp.as_file()
            .set_permissions(fs::Permissions::from_mode(0o600))?;
    }
    tmp.write_all(bytes)?;
    tmp.as_file().sync_all()?;
    if let Some(expected) = guard {
        ensure!(
            digest(read_native(p)?.as_deref()) == expected,
            "Settings changed. Refresh first."
        );
        if expected == "absent" {
            tmp.persist_noclobber(p)?;
        } else {
            tmp.persist(p)?;
        }
    } else {
        tmp.persist(p)?;
    }
    #[cfg(unix)]
    File::open(dir)?.sync_all()?;
    Ok(())
}
pub(crate) fn configured_origin(raw: &str) -> Option<String> {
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

pub(crate) fn model_id(id: &str) -> bool {
    !id.is_empty()
        && id.len() <= 256
        && id
            .chars()
            .all(|c| c.is_ascii_alphanumeric() || "-_./:@+".contains(c))
        && !matches!(id, "__proto__" | "constructor" | "prototype")
}
fn validate(app: &str, p: &Profile, key: &str) -> Result<()> {
    let url = url::Url::parse(&p.endpoint).context("Invalid base URL")?;
    let local = matches!(url.host_str(), Some("127.0.0.1" | "localhost" | "[::1]"));
    ensure!(
        url.has_host()
            && (url.scheme() == "https" || (url.scheme() == "http" && local))
            && url.username().is_empty()
            && url.password().is_none()
            && url.query().is_none()
            && url.fragment().is_none()
            && !p.endpoint.contains(['{', '}', '\\'])
            && !p.endpoint.chars().any(char::is_whitespace),
        "Use HTTPS or loopback HTTP without embedded credentials, queries or fragments"
    );
    ensure!(
        !p.name.trim().is_empty()
            && p.name.len() <= 128
            && !p.name.chars().any(char::is_control)
            && !p.name.contains(['{', '}']),
        "Invalid profile name"
    );
    ensure!(model_id(&p.model), "Invalid model ID");
    ensure!(
        p.notes.len() <= 512 && !p.notes.chars().any(char::is_control),
        "Invalid notes"
    );
    ensure!(
        p.effort.is_empty()
            || (app == "codex" && matches!(p.effort.as_str(), "low" | "medium" | "high" | "xhigh")),
        "Invalid reasoning effort"
    );
    ensure!(
        p.aliases.is_empty()
            || (app == "claude"
                && p.aliases.iter().all(|(name, id)| matches!(
                    name.as_str(),
                    "haiku" | "sonnet" | "opus"
                ) && model_id(id))),
        "Invalid model mapping"
    );
    ensure!(
        p.models.is_empty()
            || (matches!(app, "opencode" | "qoder-cli")
                && p.models.len() <= 64
                && p.models.iter().all(|m| model_id(m))),
        "Invalid extra model IDs"
    );
    ensure!(
        !key.is_empty()
            && key.len() <= 8192
            && !key.contains(['{', '}'])
            && !key.chars().any(|c| c.is_whitespace() || c.is_control()),
        "Enter an API key"
    );
    ensure!(
        matches!(
            (app, p.protocol.as_str()),
            ("codex", "openai-responses")
                | ("claude", "anthropic" | "bearer")
                | ("opencode", "openai" | "anthropic" | "openai-responses")
                | ("qoder-cli", "openai" | "openai-responses" | "anthropic")
        ),
        "Unsupported protocol"
    );
    Ok(())
}
fn render(
    app: &str,
    original: Option<&str>,
    s: &Stored,
    format: Option<OpenCodeFormat>,
) -> Result<String> {
    let p = &s.profile;
    validate(app, p, &s.secret)?;
    if app == "codex" {
        let mut doc = original
            .unwrap_or("")
            .parse::<DocumentMut>()
            .map_err(|_| anyhow::anyhow!("Invalid TOML settings"))?;
        if !doc.contains_key("model_providers") {
            doc["model_providers"] = Item::Table(Table::new());
        }
        let table = doc["model_providers"]
            .as_table_mut()
            .context("Unsupported provider table")?;
        ensure!(
            !table.contains_key("turnraft"),
            "A native turnraft provider already exists"
        );
        let mut provider = Table::new();
        for (k, v) in [
            ("name", p.name.as_str()),
            ("base_url", &p.endpoint),
            ("wire_api", "responses"),
            ("experimental_bearer_token", &s.secret),
        ] {
            provider[k] = toml_edit::value(v);
        }
        table["turnraft"] = Item::Table(provider);
        doc["model_provider"] = toml_edit::value("turnraft");
        doc["model"] = toml_edit::value(&p.model);
        if !p.effort.is_empty() {
            doc["model_reasoning_effort"] = toml_edit::value(&p.effort);
        }
        return Ok(doc.to_string());
    }
    if app == "opencode" {
        return opencode::render(original, s, format.unwrap_or(OpenCodeFormat::V1));
    }
    let mut doc = recovery::values(app, original.unwrap_or("{}"))?;
    let root = doc.as_object_mut().context("Expected a JSON object")?;
    let section = match app {
        "claude" => "env",
        "qoder-cli" => "providers",
        _ => bail!("Unsupported agent"),
    };
    let obj = root
        .entry(section)
        .or_insert_with(|| json!({}))
        .as_object_mut()
        .context("Invalid settings section")?;
    if app == "claude" {
        obj.remove("ANTHROPIC_AUTH_TOKEN");
        obj.remove("ANTHROPIC_API_KEY");
        let auth = if p.protocol == "bearer" {
            "ANTHROPIC_AUTH_TOKEN"
        } else {
            "ANTHROPIC_API_KEY"
        };
        obj.insert(auth.into(), json!(s.secret));
        obj.insert("ANTHROPIC_BASE_URL".into(), json!(p.endpoint));
        obj.insert("ANTHROPIC_MODEL".into(), json!(p.model));
        for (name, id) in &p.aliases {
            obj.insert(
                format!("ANTHROPIC_DEFAULT_{}_MODEL", name.to_uppercase()),
                json!(id),
            );
        }
        root.insert("model".into(), json!(p.model));
    } else {
        ensure!(
            !obj.contains_key("turnraft"),
            "A native turnraft provider already exists"
        );
        let model = json!(format!("turnraft/{}", p.model));
        let mut ids = vec![&p.model];
        for id in &p.models {
            if !ids.contains(&id) {
                ids.push(id);
            }
        }
        let models: Vec<Value> = ids.iter().map(|id| json!({"model":id})).collect();
        obj.insert("turnraft".into(),json!({"displayName":p.name,"protocol":p.protocol,"baseUrl":p.endpoint,"apiKey":s.secret,"models":models}));
        root.entry("model")
            .or_insert_with(|| json!({}))
            .as_object_mut()
            .context("Invalid model section")?
            .insert("name".into(), model);
    }
    Ok(serde_json::to_string_pretty(&doc)? + "\n")
}

impl Backup {
    // Before JSONC support, 0.6 rendered OpenCode as sorted, pretty-printed
    // strict JSON with a final LF. Reconstruct that form only as evidence of
    // what was applied. Never use it to rewrite the user's settings.
    fn applied_text(&self, app: &str, stored: &Stored) -> Result<String> {
        let text = render(app, self.original.as_deref(), stored, self.opencode_format)?;
        if digest(Some(&text)) == self.hash {
            return Ok(text);
        }
        ensure!(
            app == "opencode" && self.managed.is_none(),
            "Profile differs from backup"
        );
        // Reject ambiguous duplicate fields before normalizing the JSON.
        let mut legacy = recovery::values(app, &text)?;
        legacy.sort_all_objects();
        let original_format = serde_json::to_string_pretty(&legacy)? + "\n";
        ensure!(
            digest(Some(&original_format)) == self.hash,
            "Profile differs from backup"
        );
        Ok(original_format)
    }
}

impl Config {
    pub fn local(app: String) -> Result<Self> {
        let base = dirs::home_dir().context("Missing home")?;
        let mut layers = Vec::new();
        let path = match app.as_str() {
            "codex" => client_home("codex", base.join(".codex")).join("config.toml"),
            "claude" => client_home("claude", base.join(".claude")).join("settings.json"),
            "qoder-cli" => client_home("qoder-cli", base.join(".qoder")).join("settings.json"),
            "opencode" => {
                let dir = config_root(&base).join("opencode");
                let explicit = std::env::var_os("OPENCODE_CONFIG")
                    .filter(|v| !v.is_empty())
                    .map(PathBuf::from);
                let (file, others) = opencode::paths(&dir, explicit)?;
                layers = others;
                file
            }
            _ => bail!("Unsupported agent"),
        };
        ensure!(path.is_absolute(), "Use an absolute settings path");
        let storage = base.join(".turnraft").join(format!("{app}.json"));
        ensure!(
            !path.starts_with(base.join(".turnraft")),
            "Invalid settings path"
        );
        Ok(Self {
            app,
            path,
            storage,
            layers,
        })
    }
    fn store(&self, s: &State) -> Result<()> {
        write_file(&self.storage, &serde_json::to_vec(s)?, None)
    }
    fn acquire(&self) -> Result<File> {
        let dir = self.storage.parent().context("Missing storage")?;
        private_dir(dir)?;
        let lock = self.storage.with_extension("lock");
        ensure!(
            !lock.is_symlink() && !self.storage.is_symlink(),
            "Invalid profile storage"
        );
        let file = File::options()
            .read(true)
            .write(true)
            .create(true)
            .truncate(false)
            .open(lock)?;
        file.lock()?;
        Ok(file)
    }
    fn load_state(&self) -> Result<State> {
        match fs::read(&self.storage) {
            Ok(data) => serde_json::from_slice(&data)
                .map_err(|_| anyhow::anyhow!("Invalid profile storage")),
            Err(e) if e.kind() == std::io::ErrorKind::NotFound => Ok(State::default()),
            Err(e) => Err(e.into()),
        }
    }
    fn locked<T>(&self, op: impl FnOnce(&mut State, Option<String>) -> Result<T>) -> Result<T> {
        let _guard = self.acquire()?;
        let mut s = self.load_state()?;
        let native = read_native(&self.path)?;
        // Recover either side of an interrupted atomic native-file replacement.
        if let Some(p) = s.pending.take() {
            let current = digest(native.as_deref());
            if current == p.after {
                s.backup = p.next
            } else {
                ensure!(
                    current == p.before,
                    "Interrupted switch and external changes. Preserve the local backup."
                )
            }
            self.store(&s)?;
        }
        // The user may already have restored the exact baseline externally.
        if s.backup.as_ref().is_some_and(|b| {
            b.path == self.path && b.original == native && b.hash != digest(native.as_deref())
        }) {
            s.backup = None;
            self.store(&s)?;
        }
        op(&mut s, native)
    }
    fn conflict(&self, s: &State, native: Option<&str>) -> bool {
        s.backup
            .as_ref()
            .is_some_and(|b| b.path != self.path || b.hash != digest(native))
    }
    fn implicit_legacy_path(&self) -> bool {
        self.app == "opencode"
            && opencode::legacy(&self.path)
            && std::env::var_os("OPENCODE_CONFIG").is_none_or(|v| v.is_empty())
    }
    pub fn status(&self) -> Result<Status> {
        self.locked(|s, native| {
            let opencode_format = if self.app != "opencode" {
                None
            } else if let Some(active) = &s.backup {
                Some(active.opencode_format.unwrap_or(OpenCodeFormat::V1))
            } else if self.implicit_legacy_path() {
                None
            } else {
                // A leftover config.json alone cannot distinguish the installed client.
                let current: Vec<_> = self
                    .layers
                    .iter()
                    .filter(|p| !opencode::legacy(p))
                    .cloned()
                    .collect();
                opencode::inspect_layers(native.as_deref(), &current, None)
                    .ok()
                    .and_then(|(detected, _)| detected)
            };
            Ok(Status {
                opencode_format,
                path: self.path.clone(),
                storage: self.storage.clone(),
                active: s.backup.as_ref().map(|b| b.active.clone()),
                conflict: self.conflict(s, native.as_deref()),
                recovery: self.recovery_status(s, native.as_deref()),
                modified: s.backup.as_ref().is_some_and(|b| {
                    s.profiles
                        .iter()
                        .find(|x| x.profile.id == b.active)
                        .is_some_and(|x| b.applied_text(&self.app, x).is_err())
                }),
                profiles: s.profiles.iter().map(|x| x.profile.clone()).collect(),
            })
        })
    }
    fn resolve_key(s: &State, draft: &mut Draft) -> Result<()> {
        let p = &draft.profile;
        ensure!(
            draft.copy_from.is_empty() || p.id.is_empty(),
            "Choose one source"
        );
        let id = if p.id.is_empty() {
            &draft.copy_from
        } else {
            &p.id
        };
        if !id.is_empty() {
            let old = s
                .profiles
                .iter()
                .find(|x| x.profile.id == *id)
                .context("Unknown profile")?;
            if draft.secret.is_empty() {
                ensure!(
                    old.profile.endpoint == p.endpoint,
                    "Re-enter the key for a new endpoint"
                );
                draft.secret = old.secret.clone();
            }
        }
        Ok(())
    }
    pub fn save(&self, mut draft: Draft) -> Result<String> {
        self.locked(|s, _| {
            Self::resolve_key(s, &mut draft)?;
            let p = &mut draft.profile;
            ensure!(
                !s.profiles
                    .iter()
                    .any(|x| x.profile.id != p.id && x.profile.name == p.name),
                "Duplicate profile name"
            );
            validate(&self.app, p, &draft.secret)?;
            let index = if p.id.is_empty() {
                p.id = Uuid::new_v4().to_string();
                s.profiles
                    .iter()
                    .position(|x| x.profile.id == draft.copy_from)
                    .map(|i| i + 1)
                    .unwrap_or(s.profiles.len())
            } else {
                let index = s
                    .profiles
                    .iter()
                    .position(|x| x.profile.id == p.id)
                    .context("Unknown profile")?;
                s.profiles.remove(index);
                index
            };
            let id = p.id.clone();
            s.profiles.insert(
                index,
                Stored {
                    profile: draft.profile,
                    secret: draft.secret,
                },
            );
            self.store(s)?;
            Ok(id)
        })
    }
    pub fn reorder(&self, ids: Vec<String>) -> Result<()> {
        self.locked(|s, _| {
            let order: HashMap<_, _> = ids.iter().enumerate().map(|(i, id)| (id, i)).collect();
            ensure!(
                order.len() == ids.len()
                    && ids.len() == s.profiles.len()
                    && s.profiles.iter().all(|x| order.contains_key(&x.profile.id)),
                "Provider list changed. Refresh first."
            );
            s.profiles.sort_by_key(|x| order[&x.profile.id]);
            self.store(s)
        })
    }
    /// Invoked explicitly by the editor. Never hold the file lock during HTTP.
    pub fn fetch_models(&self, mut draft: Draft) -> Result<Vec<String>> {
        self.locked(|s, _| Self::resolve_key(s, &mut draft))?;
        let p = &mut draft.profile;
        p.name = "Lookup".into();
        p.model = "lookup".into();
        validate(&self.app, p, &draft.secret)?;
        let mut url = url::Url::parse(&p.endpoint)?;
        let base = url.path().trim_end_matches('/');
        let anthropic = matches!(p.protocol.as_str(), "anthropic" | "bearer");
        let deepseek = url.host_str() == Some("api.deepseek.com") && base == "/anthropic";
        let path = if deepseek {
            "/models".to_string()
        } else if anthropic && !base.ends_with("/v1") {
            format!("{base}/v1/models")
        } else {
            format!("{base}/models")
        };
        url.set_path(&path);
        let client = reqwest::blocking::Client::builder()
            .redirect(reqwest::redirect::Policy::none())
            .no_proxy()
            .timeout(std::time::Duration::from_secs(10))
            .build()
            .context("Could not start HTTP client")?;
        let mut req = client.get(url);
        if anthropic && !deepseek {
            req = req.header("anthropic-version", "2023-06-01");
        }
        req = if p.protocol == "anthropic" && !deepseek {
            req.header("x-api-key", &draft.secret)
        } else {
            req.bearer_auth(&draft.secret)
        };
        let res = req
            .send()
            .context("Model request failed. Check the endpoint and network.")?;
        ensure!(
            res.status().is_success(),
            "Model request returned HTTP {}",
            res.status().as_u16()
        );
        let mut body = Vec::new();
        res.take(2_000_001)
            .read_to_end(&mut body)
            .context("Incomplete model list")?;
        ensure!(body.len() <= 2_000_000, "Model response too large");
        let value: Value = serde_json::from_slice(&body).context("Expected a JSON model list")?;
        let mut ids = Vec::new();
        for item in value["data"].as_array().context("No model list returned")? {
            if let Some(id) = item["id"].as_str().filter(|id| {
                model_id(id)
                    && *id != draft.secret
                    && (draft.secret.len() < 8 || !id.contains(&draft.secret))
            }) {
                ids.push(id.to_string());
            }
        }
        ids.sort();
        ids.dedup();
        ids.truncate(2000);
        ensure!(!ids.is_empty(), "No supported models found");
        Ok(ids)
    }
    pub fn remove(&self, id: String) -> Result<()> {
        self.locked(|s, _| {
            ensure!(
                s.backup.as_ref().is_none_or(|b| b.active != id),
                "Restore before removing an active profile"
            );
            s.profiles.retain(|x| x.profile.id != id);
            self.store(s)
        })
    }
    // A null id restores the baseline. With no version this is strictly a preview.
    pub fn change(&self, id: Option<String>, version: Option<String>) -> Result<Plan> {
        self.change_with_format(id, version, None)
    }

    pub fn change_with_format(
        &self,
        id: Option<String>,
        version: Option<String>,
        format: Option<OpenCodeFormat>,
    ) -> Result<Plan> {
        ensure!(
            format.is_none() || (self.app == "opencode" && id.is_some()),
            "Format selection requires an OpenCode switch"
        );
        // With only config.json present, v2 needs a new opencode.json. The
        // explicit OPENCODE_CONFIG override always wins, even for config.json.
        if format == Some(OpenCodeFormat::V2) && self.implicit_legacy_path() {
            let path = self.path.with_file_name("opencode.json");
            let mut layers = self.layers.clone();
            layers.retain(|p| p != &path);
            layers.push(self.path.clone());
            let target = Self {
                app: self.app.clone(),
                storage: self.storage.clone(),
                path,
                layers,
            };
            return target.change_with_format(id, version, format);
        }
        let (mut plan, change) = self.locked(|s, native| {
            ensure!(
                !self.conflict(s, native.as_deref()),
                "External changes detected. Original backup preserved."
            );
            let baseline = match &s.backup {
                Some(b) => b.original.clone(),
                None => native.clone(),
            };
            let active_format = s
                .backup
                .as_ref()
                .filter(|_| self.app == "opencode")
                .map(|b| b.opencode_format.unwrap_or(OpenCodeFormat::V1));
            let (opencode_format, layers) = if self.app == "opencode" && id.is_some() {
                ensure!(
                    active_format.is_none() || format.is_none() || format == active_format,
                    "Restore the active OpenCode profile before changing formats"
                );
                let (detected, layers) = opencode::inspect_layers(
                    baseline.as_deref(),
                    &self.layers,
                    format.or(active_format),
                )?;
                let selected = detected.unwrap_or(OpenCodeFormat::V1);
                ensure!(
                    selected != OpenCodeFormat::V2 || !self.implicit_legacy_path(),
                    "OpenCode 2 ignores config.json. Select --format v2"
                );
                (Some(selected), layers)
            } else {
                (active_format, Vec::new())
            };
            let next = if let Some(id) = &id {
                let profile = s
                    .profiles
                    .iter()
                    .find(|x| x.profile.id == *id)
                    .context("Unknown profile")?;
                Some(render(
                    &self.app,
                    baseline.as_deref(),
                    profile,
                    opencode_format,
                )?)
            } else {
                ensure!(s.backup.is_some(), "No backup to restore");
                baseline.clone()
            };
            let before = digest(native.as_deref());
            let after = digest(next.as_deref());
            let token = digest(Some(&serde_json::to_string(&(
                &self.path, &id, &before, &after, &layers,
            ))?));
            ensure!(
                next.as_ref()
                    .is_none_or(|text| text.len() <= 8 * 1024 * 1024),
                "Settings too large"
            );
            let managed = next
                .as_deref()
                .filter(|_| id.is_some())
                .map(|text| recovery::signature(&self.app, text))
                .transpose()?;
            let change =
                impact::preview(self, native.as_deref(), next.as_deref(), version.is_none());
            let plan = Plan {
                opencode_format,
                codex_history: None,
                fields: opencode_format
                    .map(|f| f.fields(baseline.as_deref()))
                    .transpose()?
                    .unwrap_or_default(),
                profile: id
                    .as_ref()
                    .and_then(|id| s.profiles.iter().find(|x| &x.profile.id == id))
                    .map(|x| x.profile.clone()),
                version: token,
                path: self.path.clone(),
                exists: native.is_some(),
                removes: next.is_none(),
            };
            if let Some(version) = version {
                ensure!(version == plan.version, "Settings changed. Preview again.");
                let backup = id.map(|active| Backup {
                    opencode_format,
                    managed,
                    active,
                    original: baseline,
                    path: self.path.clone(),
                    hash: after,
                });
                let reason = if backup.is_some() {
                    "switch"
                } else {
                    "api-reset"
                };
                vault::apply(self, s, native, next, backup, reason)?;
            }
            Ok((plan, change))
        })?;
        plan.codex_history = change.map(|c| c.estimate(&self.path));
        Ok(plan)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    fn test_config(dir: &Path, app: &str) -> Config {
        Config {
            layers: Vec::new(),
            app: app.into(),
            storage: dir.join("private/state.json"),
            path: dir.join("native"),
        }
    }
    fn draft(name: &str, protocol: &str) -> Draft {
        Draft {
            profile: Profile {
                id: String::new(),
                name: name.into(),
                endpoint: "https://gateway.example/v1".into(),
                model: "model-1".into(),
                protocol: protocol.into(),
                effort: String::new(),
                notes: String::new(),
                aliases: Default::default(),
                models: vec![],
            },
            secret: format!("dummy-{name}"),
            copy_from: String::new(),
        }
    }
    fn apply(c: &Config, id: Option<String>) {
        let plan = c.change(id.clone(), None).unwrap();
        c.change(id, Some(plan.version)).unwrap();
    }
    #[test]
    fn switches_and_restores_each_native_format() {
        for (app, protocol) in [
            ("codex", "openai-responses"),
            ("claude", "anthropic"),
            ("claude", "bearer"),
            ("opencode", "openai"),
            ("qoder-cli", "openai-responses"),
        ] {
            let tmp = tempfile::tempdir().unwrap();
            let c = test_config(tmp.path(), app);
            let original = if app == "codex" {
                "# keep\nmodel='old'\n[tools]\nx=true\n"
            } else {
                r#"{ "keep":true, "env":{"ANTHROPIC_AUTH_TOKEN":"previous"} }"#
            };
            fs::write(&c.path, original).unwrap();
            for name in ["first", "second"] {
                c.save(draft(name, protocol)).unwrap();
                let view = c.status().unwrap();
                assert!(!serde_json::to_string(&view).unwrap().contains("dummy"));
                let id = view.profiles.last().unwrap().id.clone();
                let old = fs::read(&c.path).unwrap();
                let plan = c.change(Some(id.clone()), None).unwrap();
                assert_eq!(fs::read(&c.path).unwrap(), old);
                c.change(Some(id.clone()), Some(plan.version)).unwrap();
                assert!(c.remove(id).is_err());
                let data = fs::read_to_string(&c.path).unwrap();
                assert!(data.contains(&format!("dummy-{name}")) && data.contains("keep"));
                if app == "codex" {
                    let doc: toml::Value = toml::from_str(&data).unwrap();
                    assert_eq!(doc["model_provider"].as_str(), Some("turnraft"));
                    assert_eq!(
                        doc["model_providers"]["turnraft"]["wire_api"].as_str(),
                        Some("responses")
                    );
                } else {
                    let doc: Value = serde_json::from_str(&data).unwrap();
                    match app {
                        "claude" => {
                            assert_eq!(doc["env"]["ANTHROPIC_MODEL"], "model-1");
                            assert!(!data.contains("previous"))
                        }
                        "qoder-cli" => assert_eq!(doc["model"]["name"], "turnraft/model-1"),
                        _ => assert_eq!(doc["model"], "turnraft/model-1"),
                    }
                }
                #[cfg(unix)]
                {
                    use std::os::unix::fs::PermissionsExt;
                    for p in [&c.path, &c.storage] {
                        assert_eq!(fs::metadata(p).unwrap().permissions().mode() & 0o777, 0o600);
                    }
                }
            }
            apply(&c, None);
            assert_eq!(fs::read_to_string(&c.path).unwrap(), original);
            assert!(c.status().unwrap().active.is_none());
        }
    }
    #[test]
    fn opencode_coexisting_files_switch_and_restore_losslessly() {
        let tmp = tempfile::tempdir().unwrap();
        let dir = tmp.path();
        let lower = dir.join("opencode.json");
        let upper = dir.join("opencode.jsonc");
        let json = r#"{"model":"other/old","provider":{"other":{}}}"#;
        let jsonc = r#"{
  // Keep comments and unrelated options.
  "provider": { "existing": { "name": "https://example.org" }, },
  "model": /* selected */ "existing/old",
  "share": "disabled",
}
"#;
        fs::write(&lower, json).unwrap();
        fs::write(&upper, jsonc).unwrap();
        let mut c = test_config(dir, "opencode");
        (c.path, c.layers) = opencode::paths(dir, None).unwrap();
        assert_eq!(c.status().unwrap().path, upper);
        let id = c.save(draft("test", "openai")).unwrap();
        apply(&c, Some(id));
        let text = fs::read_to_string(&upper).unwrap();
        for kept in [
            "// Keep comments",
            "/* selected */",
            "https://example.org",
            "turnraft/model-1",
            "dummy-test",
            "disabled",
        ] {
            assert!(text.contains(kept), "missing {kept}");
        }
        assert_eq!(fs::read_to_string(&lower).unwrap(), json);
        assert!(!c.status().unwrap().modified);
        apply(&c, None);
        assert_eq!(fs::read_to_string(&upper).unwrap(), jsonc);
        assert_eq!(fs::read_to_string(&lower).unwrap(), json);
    }
    #[test]
    fn opencode_respects_explicit_path_and_guards_merged_providers() {
        let tmp = tempfile::tempdir().unwrap();
        let dir = tmp.path();
        let lower = dir.join("opencode.json");
        let upper = dir.join("opencode.jsonc");
        let custom = dir.join("my.jsonc");
        assert_eq!(opencode::paths(dir, None).unwrap().0, lower);
        fs::write(dir.join("config.json"), "{}").unwrap();
        assert_eq!(
            opencode::paths(dir, None).unwrap().0,
            dir.join("config.json")
        );
        fs::write(&lower, "{}").unwrap();
        assert_eq!(opencode::paths(dir, None).unwrap().0, lower);
        fs::write(&upper, "{}").unwrap();
        let mut c = test_config(dir, "opencode");
        (c.path, c.layers) = opencode::paths(dir, Some(custom.clone())).unwrap();
        assert_eq!(c.status().unwrap().path, custom);
        let id = Some(c.save(draft("test", "openai")).unwrap());
        let plan = c.change(id.clone(), None).unwrap();
        fs::write(&lower, r#"{"model":"another/model"}"#).unwrap();
        assert!(c.change(id.clone(), Some(plan.version)).is_err());
        assert!(!custom.exists());
        fs::write(&lower, r#"{"provider":{"turnraft":{}}}"#).unwrap();
        assert!(c.change(id.clone(), None).is_err());
        fs::write(&lower, "{}").unwrap();
        apply(&c, id);
        assert!(custom.exists());
        fs::write(&lower, "invalid").unwrap();
        apply(&c, None);
        assert!(!custom.exists());
        assert_eq!(fs::read_to_string(lower).unwrap(), "invalid");
    }

    #[test]
    fn refuses_malformed_files_and_collisions() {
        let tmp = tempfile::tempdir().unwrap();
        let c = test_config(tmp.path(), "opencode");
        c.save(draft("dev", "openai")).unwrap();
        let id = c.status().unwrap().profiles[0].id.clone();
        for original in [
            r#"{"provider":{"turnraft":{"name":"existing"}}}"#,
            "{malformed",
            r#"{"model":"old","model":"duplicate"}"#,
            r#"{"provider":true}"#,
            r#"{"a":1 "b":2}"#,
            "[]",
        ] {
            fs::write(&c.path, original).unwrap();
            assert!(c.change(Some(id.clone()), None).is_err());
            assert_eq!(fs::read_to_string(&c.path).unwrap(), original);
        }
        #[cfg(unix)]
        {
            fs::remove_file(&c.path).unwrap();
            std::os::unix::fs::symlink(&c.storage, &c.path).unwrap();
            assert!(c.change(Some(id), None).is_err());
        }
    }
    #[test]
    fn blocks_stale_preview_external_changes_and_unsafe_keys() {
        let tmp = tempfile::tempdir().unwrap();
        let c = test_config(tmp.path(), "claude");
        let mut d = draft("x", "anthropic");
        d.profile.endpoint = "http://example.com".into();
        assert!(c.save(d).is_err());
        c.save(draft("x", "anthropic")).unwrap();
        let id = c.status().unwrap().profiles[0].id.clone();
        let mut d = draft("x", "anthropic");
        d.profile.id = id.clone();
        d.secret.clear();
        d.profile.endpoint = "https://other.example".into();
        assert!(c.save(d).is_err());
        let plan = c.change(Some(id.clone()), None).unwrap();
        fs::write(&c.path, "{}").unwrap();
        assert!(c.change(Some(id.clone()), Some(plan.version)).is_err());
        fs::remove_file(&c.path).unwrap();
        apply(&c, Some(id.clone()));
        apply(&c, None);
        assert!(!c.path.exists());
        apply(&c, Some(id));
        fs::write(&c.path, "external").unwrap();
        assert!(c.change(None, None).is_err());
        assert!(c.status().unwrap().conflict);
        assert_eq!(fs::read_to_string(&c.path).unwrap(), "external");
    }
    #[test]
    fn staged_edits_copy_and_order_do_not_change_native_settings() {
        let tmp = tempfile::tempdir().unwrap();
        let c = test_config(tmp.path(), "codex");
        let a = c.save(draft("first", "openai-responses")).unwrap();
        let b = c.save(draft("second", "openai-responses")).unwrap();
        apply(&c, Some(a.clone()));
        let native = fs::read(&c.path).unwrap();
        let mut change = draft("first", "openai-responses");
        change.profile.id = a.clone();
        change.secret.clear();
        change.profile.effort = "high".into();
        c.save(change).unwrap();
        assert!(c.status().unwrap().modified);
        let mut copy = draft("third", "openai-responses");
        copy.copy_from = a.clone();
        copy.secret.clear();
        copy.profile.endpoint = "https://other.example".into();
        assert!(c.save(copy).is_err());
        let mut copy = draft("third", "openai-responses");
        copy.copy_from = a.clone();
        copy.secret.clear();
        let id = c.save(copy).unwrap();
        assert_eq!(c.status().unwrap().profiles[1].id, id);
        assert!(c.reorder(vec![a.clone(), a.clone(), b.clone()]).is_err());
        c.reorder(vec![b.clone(), id.clone(), a.clone()]).unwrap();
        assert_eq!(c.status().unwrap().profiles[0].id, b);
        assert_eq!(fs::read(&c.path).unwrap(), native);
        apply(&c, Some(a));
        assert!(!c.status().unwrap().modified);
        let toml: toml::Value = fs::read_to_string(&c.path).unwrap().parse().unwrap();
        assert_eq!(toml["model_reasoning_effort"].as_str(), Some("high"));
        apply(&c, Some(id));
        assert!(fs::read_to_string(&c.path).unwrap().contains("dummy-first"));
        apply(&c, None);
        assert!(!c.path.exists());
    }
    #[test]
    fn multiple_models_and_mappings_are_reversible() {
        for (app, protocol) in [
            ("qoder-cli", "openai"),
            ("opencode", "openai"),
            ("claude", "anthropic"),
        ] {
            let tmp = tempfile::tempdir().unwrap();
            let c = test_config(tmp.path(), app);
            fs::write(&c.path, r#"{"env":{"keep":"yes"}}"#).unwrap();
            let mut d = draft("a", protocol);
            if app == "claude" {
                d.profile.aliases.insert("sonnet".into(), "model-2".into());
            } else {
                d.profile.models = vec!["model-1".into(), "model-2".into(), "model-2".into()];
            }
            let id = c.save(d).unwrap();
            apply(&c, Some(id));
            let json: Value = serde_json::from_str(&fs::read_to_string(&c.path).unwrap()).unwrap();
            assert_eq!(json["env"]["keep"], "yes");
            match app {
                "opencode" => assert_eq!(
                    json["provider"]["turnraft"]["models"]
                        .as_object()
                        .unwrap()
                        .len(),
                    2
                ),
                "qoder-cli" => assert_eq!(
                    json["providers"]["turnraft"]["models"]
                        .as_array()
                        .unwrap()
                        .len(),
                    2
                ),
                _ => assert_eq!(json["env"]["ANTHROPIC_DEFAULT_SONNET_MODEL"], "model-2"),
            }
            apply(&c, None);
            assert_eq!(
                fs::read_to_string(&c.path).unwrap(),
                r#"{"env":{"keep":"yes"}}"#
            );
        }
    }
    #[test]
    fn fetch_is_explicit_limited_and_does_not_follow_redirects() {
        for (app, protocol, status) in [
            ("codex", "openai-responses", 200),
            ("claude", "anthropic", 200),
            ("claude", "bearer", 302),
        ] {
            let tmp = tempfile::tempdir().unwrap();
            let c = test_config(tmp.path(), app);
            let server = std::net::TcpListener::bind("127.0.0.1:0").unwrap();
            let address = server.local_addr().unwrap();
            let mut d = draft("sample", protocol);
            d.profile.endpoint = format!(
                "http://{address}{}",
                if app == "codex" { "/v1" } else { "" }
            );
            let id = c.save(d).unwrap();
            let thread = std::thread::spawn(move || {
                let (mut stream, _) = server.accept().unwrap();
                let mut req = String::new();
                for line in BufReader::new(&stream).lines() {
                    let line = line.unwrap();
                    if line.is_empty() {
                        break;
                    }
                    req.push_str(&line.to_ascii_lowercase());
                    req.push('\n');
                }
                let body = r#"{"data":[{"id":"z"},{"id":"a"},{"id":"z"},{"id":"dummy-sample"},{"id":"bad model"}]}"#;
                write!(stream,"HTTP/1.1 {status} Test\r\nContent-Length: {}\r\nLocation: http://127.0.0.1:1/never\r\nConnection: close\r\n\r\n{body}",body.len()).unwrap();
                req
            });
            let mut lookup = draft("sample", protocol);
            lookup.profile.id = id;
            lookup.secret.clear();
            lookup.profile.endpoint = format!("http://{address}/different");
            assert!(c.fetch_models(lookup).is_err());
            let mut lookup = draft("sample", protocol);
            lookup.profile.id = c.status().unwrap().profiles[0].id.clone();
            lookup.profile.endpoint = c.status().unwrap().profiles[0].endpoint.clone();
            lookup.secret.clear();
            let response = c.fetch_models(lookup);
            let req = thread.join().unwrap();
            assert!(req.starts_with("get /v1/models "));
            if protocol == "anthropic" {
                assert!(
                    req.contains("x-api-key: dummy-sample") && req.contains("anthropic-version:")
                )
            } else {
                assert!(req.contains("authorization: bearer dummy-sample"))
            }
            if status == 302 {
                assert!(response.unwrap_err().to_string().contains("302"))
            } else {
                assert_eq!(response.unwrap(), ["a", "z"])
            }
            assert!(!c.path.exists());
        }
    }

    mod external_edits;
    mod history;
}
