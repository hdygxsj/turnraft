//! Passive Codex copy and terminal review. No client process, credentials file,
//! profile writes or implicit activation of a project's settings.
use super::*;
use std::collections::BTreeSet;

const INVALID: &str = "Cannot verify Codex settings. Check config.toml and the selected profile.";
const PROFILE: &str = "Codex profile unavailable. Review the available profiles again.";

#[derive(Serialize)]
pub struct CodexResume {
    pub profiles: Vec<String>,
    pub profile: Option<String>,
    pub recorded_provider: Option<String>,
    pub recorded_origin: Option<String>,
    pub configured_provider: Option<String>,
    pub configured_origin: Option<String>,
    pub provider_missing: bool,
    pub project_config: bool,
}

fn identifier(id: &str) -> bool {
    !id.is_empty()
        && id.len() <= 128
        && id
            .bytes()
            .all(|b| b.is_ascii_alphanumeric() || b"-_.".contains(&b))
        && !id.starts_with("sk-")
        && !crate::privacy::possible_credential(id)
}

fn profiles(home: &Path) -> Result<Vec<String>> {
    let mut names = Vec::new();
    for entry in fs::read_dir(home)? {
        let entry = entry?;
        let file = entry.file_name();
        let Some(name) = file.to_str().and_then(|n| n.strip_suffix(".config.toml")) else {
            continue;
        };
        if identifier(name)
            && !name.contains('.')
            && !name.starts_with('-')
            && entry.file_type()?.is_file()
        {
            names.push(name.to_owned());
        }
    }
    names.sort_unstable();
    Ok(names)
}

fn overlay(base: &mut toml::Table, extra: toml::Table) {
    for (key, value) in extra {
        if let (Some(parent), Some(child)) = (
            base.get_mut(&key).and_then(|v| v.as_table_mut()),
            value.as_table(),
        ) {
            overlay(parent, child.clone());
        } else {
            base.insert(key, value);
        }
    }
}

fn provider<'a>(doc: &'a toml::Table, id: &str) -> Option<&'a toml::Table> {
    doc.get("model_providers")?.get(id)?.as_table()
}

// Only associate an origin with the ID if all literal candidates agree.
// This is today's configuration, not a log of where a past request went.
fn origin(doc: &toml::Table, id: &str) -> Option<String> {
    let mut urls = Vec::new();
    if let Some(url) = provider(doc, id).and_then(|p| p.get("base_url")) {
        urls.push(url.as_str()?.to_owned());
    }
    if id == "openai" {
        for field in ["openai_base_url", "chatgpt_base_url"] {
            if let Some(url) = doc.get(field) {
                urls.push(url.as_str()?.to_owned());
            }
        }
        if let Some(url) = std::env::var_os("OPENAI_BASE_URL").filter(|v| !v.is_empty()) {
            urls.push(url.into_string().ok()?);
        }
    }
    let mut origins = BTreeSet::new();
    for url in urls {
        origins.insert(configured_origin(&url)?);
    }
    (origins.len() == 1).then(|| origins.pop_first().unwrap())
}

fn env_stamp(doc: &toml::Table) -> Vec<(String, Option<String>)> {
    let mut names = BTreeSet::from([
        "OPENAI_BASE_URL",
        "OPENAI_API_KEY",
        "CODEX_API_KEY",
        "HTTPS_PROXY",
        "HTTP_PROXY",
        "ALL_PROXY",
        "NO_PROXY",
        "https_proxy",
        "http_proxy",
        "all_proxy",
        "no_proxy",
    ]);
    for p in doc
        .get("model_providers")
        .and_then(|v| v.as_table())
        .into_iter()
        .flat_map(|m| m.values())
    {
        if let Some(key) = p.get("env_key").and_then(|v| v.as_str()) {
            names.insert(key);
        }
        if let Some(headers) = p.get("env_http_headers").and_then(|v| v.as_table()) {
            names.extend(headers.values().filter_map(|v| v.as_str()));
        }
    }
    names
        .into_iter()
        .filter(|n| {
            !n.is_empty()
                && n.len() <= 256
                && n.bytes().all(|b| b.is_ascii_alphanumeric() || b == b'_')
        })
        .map(|n| {
            (
                n.to_owned(),
                std::env::var_os(n).map(|v| format!("{:x}", Sha256::digest(v.as_encoded_bytes()))),
            )
        })
        .collect()
}

pub(crate) fn capture(
    home: &Path,
    workspace: Option<&Path>,
    recorded: Option<&str>,
    selected: Option<&str>,
) -> Result<(CodexResume, String)> {
    let profiles = profiles(home).map_err(|_| anyhow::anyhow!(INVALID))?;
    if let Some(name) = selected {
        ensure!(profiles.iter().any(|id| id == name), PROFILE);
    }
    let load = || -> Result<_> {
        let mut doc = toml::Table::new();
        let mut layers = Vec::new();
        for name in std::iter::once("config.toml".to_string())
            .chain(selected.map(|p| format!("{p}.config.toml")))
        {
            let path = home.join(name);
            let text = read_native(&path)?;
            if let Some(config) = &text {
                overlay(&mut doc, config.parse::<toml::Table>()?);
            } else {
                ensure!(layers.is_empty(), INVALID);
            }
            layers.push((path, digest(text.as_deref())));
        }
        // Trust and project-root policy are determined by the native client.
        // Bind project layers, including files added between preview and launch.
        let mut project_config = false;
        let mut size = 0;
        let root = workspace.map(Path::canonicalize).transpose()?;
        for dir in root.iter().flat_map(|p| p.ancestors()) {
            let folder = dir.join(".codex");
            let path = folder.join("config.toml");
            if folder != home {
                ensure!(!folder.is_symlink(), INVALID);
                let text = read_native(&path)?;
                if let Some(config) = &text {
                    project_config = true;
                    size += config.len();
                    ensure!(size <= 32 * 1024 * 1024, INVALID);
                }
                layers.push((path, digest(text.as_deref())));
            }
            if dir.join(".git").try_exists()? {
                break;
            }
        }
        let stamp = digest(Some(&serde_json::to_string(&(
            "codex-terminal-v1",
            layers,
            env_stamp(&doc),
        ))?));
        let configured = match doc.get("model_provider") {
            _ if doc.contains_key("profile") => None,
            Some(value) => value.as_str().filter(|s| identifier(s)),
            None => Some("openai"),
        };
        let recorded = recorded.filter(|s| identifier(s));
        let hints = CodexResume {
            profiles,
            profile: selected.map(str::to_owned),
            recorded_provider: recorded.map(str::to_owned),
            recorded_origin: recorded.and_then(|id| origin(&doc, id)),
            configured_provider: configured.map(str::to_owned),
            configured_origin: configured.and_then(|id| origin(&doc, id)),
            provider_missing: recorded
                .is_some_and(|id| id != "openai" && provider(&doc, id).is_none()),
            project_config,
        };
        Ok((hints, stamp))
    };
    load().map_err(|_| anyhow::anyhow!(INVALID))
}

// A profile affects the provider on a new rollout, never its storage root
// or the journal's duplicate identity. Do not inspect the source workspace.
#[derive(Clone, Serialize)]
pub struct CodexCopyTarget {
    pub profiles: Vec<String>,
    pub profile: Option<String>,
    pub provider: String,
    pub origin: Option<String>,
    pub token: String,
}

#[derive(Deserialize)]
pub struct CodexChoice {
    profile: Option<String>,
    token: String,
}

impl Library {
    pub fn codex_copy_target(&self, profile: Option<&str>) -> Result<CodexCopyTarget> {
        let home = self
            .session_home("codex")?
            .canonicalize()
            .context(INVALID)?;
        let (route, stamp) = capture(&home, None, None, profile)?;
        let provider = route.configured_provider.context(INVALID)?;
        let token = digest(Some(&serde_json::to_string(&(
            "codex-copy-v1",
            stamp,
            profile,
            &provider,
        ))?));
        Ok(CodexCopyTarget {
            profiles: route.profiles,
            profile: route.profile,
            provider,
            origin: route.configured_origin,
            token,
        })
    }

    pub(crate) fn verify_codex_target(
        &self,
        profile: Option<&str>,
        token: &str,
    ) -> Result<CodexCopyTarget> {
        let target = self.codex_copy_target(profile)?;
        ensure!(
            target.token == token,
            "Codex copy settings changed. Review the provider again."
        );
        Ok(target)
    }

    pub fn prepare_copy(
        &mut self,
        to: &str,
        profile: Option<&str>,
    ) -> Result<Option<&CodexCopyTarget>> {
        ensure!(
            to == "codex" || profile.is_none(),
            "--profile requires --to codex"
        );
        self.codex_target = (to == "codex")
            .then(|| self.codex_copy_target(profile))
            .transpose()?;
        Ok(self.codex_target.as_ref())
    }

    pub fn confirm_copy_target(&mut self, to: &str, choice: Option<CodexChoice>) -> Result<()> {
        ensure!(
            choice.is_some() == (to == "codex"),
            "Missing or unexpected Codex profile review"
        );
        self.codex_target = match choice {
            Some(c) => Some(self.verify_codex_target(c.profile.as_deref(), &c.token)?),
            None => None,
        };
        Ok(())
    }
}
