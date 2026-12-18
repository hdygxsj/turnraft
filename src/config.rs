//! Per-agent local profiles. Only public fields cross the outgoing IPC boundary.
use super::*;
use serde::Deserialize;
use serde_json::json;
use tempfile::NamedTempFile;
use toml_edit::{DocumentMut, Item, Table};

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
#[derive(Serialize, Deserialize, Clone)]
struct Backup {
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
    profiles: Vec<Profile>,
    path: PathBuf,
    active: Option<String>,
    conflict: bool,
    modified: bool,
    storage: PathBuf,
}
#[derive(Serialize)]
pub struct Plan {
    profile: Option<Profile>,
    path: PathBuf,
    version: String,
    exists: bool,
    removes: bool,
}
pub struct Config {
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
fn private_dir(dir: &Path) -> Result<()> {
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
fn write_file(p: &Path, bytes: &[u8], guard: Option<&str>) -> Result<()> {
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
fn model_id(id: &str) -> bool {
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
                | ("opencode", "openai" | "anthropic")
                | ("qoder-cli", "openai" | "openai-responses" | "anthropic")
        ),
        "Unsupported protocol"
    );
    Ok(())
}
fn render(app: &str, original: Option<&str>, s: &Stored) -> Result<String> {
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
    let mut doc: Value =
        serde_json::from_str(original.unwrap_or("{}")).context("Settings must be strict JSON")?;
    let root = doc.as_object_mut().context("Expected a JSON object")?;
    let section = match app {
        "claude" => "env",
        "opencode" => "provider",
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
        if app == "opencode" {
            let npm = if p.protocol == "anthropic" {
                "@ai-sdk/anthropic"
            } else {
                "@ai-sdk/openai-compatible"
            };
            let models: serde_json::Map<String, Value> = ids
                .iter()
                .map(|id| (id.to_string(), json!({"name":id})))
                .collect();
            obj.insert("turnraft".into(),json!({"name":p.name,"npm":npm,"options":{"baseURL":p.endpoint,"apiKey":s.secret},"models":models}));
            root.entry("$schema")
                .or_insert_with(|| json!("https://opencode.ai/config.json"));
            root.insert("model".into(), model);
        } else {
            let models: Vec<Value> = ids.iter().map(|id| json!({"model":id})).collect();
            obj.insert("turnraft".into(),json!({"displayName":p.name,"protocol":p.protocol,"baseUrl":p.endpoint,"apiKey":s.secret,"models":models}));
            root.entry("model")
                .or_insert_with(|| json!({}))
                .as_object_mut()
                .context("Invalid model section")?
                .insert("name".into(), model);
        }
    }
    Ok(serde_json::to_string_pretty(&doc)? + "\n")
}

impl Config {
    pub fn local(app: String) -> Result<Self> {
        let base = dirs::home_dir().context("Missing home")?;
        let path = match app.as_str() {
            "codex" => home("CODEX_HOME", base.join(".codex")).join("config.toml"),
            "claude" => home("CLAUDE_CONFIG_DIR", base.join(".claude")).join("settings.json"),
            "qoder-cli" => home(
                "TURNRAFT_QODER_HOME",
                home("QODER_CONFIG_DIR", base.join(".qoder")),
            )
            .join("settings.json"),
            "opencode" => {
                let dir = home("XDG_CONFIG_HOME", base.join(".config")).join("opencode");
                let json = dir.join("opencode.json");
                let jsonc = dir.join("opencode.jsonc");
                let file = home(
                    "OPENCODE_CONFIG",
                    if jsonc.exists() {
                        jsonc.clone()
                    } else {
                        json.clone()
                    },
                );
                ensure!(
                    !(json.exists()
                        && jsonc.exists()
                        && std::env::var_os("OPENCODE_CONFIG").is_none()),
                    "Conflicting OpenCode settings files"
                );
                ensure!(
                    matches!(
                        file.extension().and_then(|e| e.to_str()),
                        Some("json" | "jsonc")
                    ),
                    "Expected an OpenCode JSON file"
                );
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
        Ok(Self { app, path, storage })
    }
    fn store(&self, s: &State) -> Result<()> {
        write_file(&self.storage, &serde_json::to_vec(s)?, None)
    }
    fn locked<T>(&self, op: impl FnOnce(&mut State, Option<String>) -> Result<T>) -> Result<T> {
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
        let mut s: State = match fs::read(&self.storage) {
            Ok(data) => serde_json::from_slice(&data).context("Invalid profile storage")?,
            Err(e) if e.kind() == std::io::ErrorKind::NotFound => State::default(),
            Err(e) => return Err(e.into()),
        };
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
    pub fn status(&self) -> Result<Status> {
        self.locked(|s, native| {
            Ok(Status {
                path: self.path.clone(),
                storage: self.storage.clone(),
                active: s.backup.as_ref().map(|b| b.active.clone()),
                conflict: self.conflict(s, native.as_deref()),
                modified: s.backup.as_ref().is_some_and(|b| {
                    s.profiles
                        .iter()
                        .find(|x| x.profile.id == b.active)
                        .is_some_and(|x| {
                            render(&self.app, b.original.as_deref(), x)
                                .is_ok_and(|text| digest(Some(&text)) != b.hash)
                        })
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
        self.locked(|s, native| {
            ensure!(
                !self.conflict(s, native.as_deref()),
                "External changes detected. Original backup preserved."
            );
            let baseline = match &s.backup {
                Some(b) => b.original.clone(),
                None => native.clone(),
            };
            let next = if let Some(id) = &id {
                let profile = s
                    .profiles
                    .iter()
                    .find(|x| x.profile.id == *id)
                    .context("Unknown profile")?;
                Some(render(&self.app, baseline.as_deref(), profile)?)
            } else {
                ensure!(s.backup.is_some(), "No backup to restore");
                baseline.clone()
            };
            let before = digest(native.as_deref());
            let after = digest(next.as_deref());
            let token = digest(Some(&serde_json::to_string(&(
                &self.path, &id, &before, &after,
            ))?));
            let plan = Plan {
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
                    active,
                    original: baseline,
                    path: self.path.clone(),
                    hash: after.clone(),
                });
                s.pending = Some(Pending {
                    before: before.clone(),
                    after,
                    next: backup,
                });
                self.store(s)?;
                if let Some(text) = next {
                    write_file(&self.path, text.as_bytes(), Some(&before))?;
                } else {
                    ensure!(
                        digest(read_native(&self.path)?.as_deref()) == before,
                        "Settings changed. Refresh first."
                    );
                    fs::remove_file(&self.path)?;
                }
                s.backup = s.pending.take().unwrap().next;
                self.store(s)?;
            }
            Ok(plan)
        })
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    fn test_config(dir: &Path, app: &str) -> Config {
        Config {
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
    fn refuses_malformed_files_and_collisions() {
        let tmp = tempfile::tempdir().unwrap();
        let c = test_config(tmp.path(), "opencode");
        c.save(draft("dev", "openai")).unwrap();
        let id = c.status().unwrap().profiles[0].id.clone();
        for original in [
            r#"{"provider":{"turnraft":{"name":"existing"}}}"#,
            "{malformed",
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
}
