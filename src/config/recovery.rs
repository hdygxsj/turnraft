//! Undo only the native fields owned by the active API switch. No raw
//! configuration values or parser diagnostics cross the IPC boundary.
use super::*;
use jsonc_parser::cst::{CstNode, CstRootNode};
use std::collections::{BTreeMap, HashSet};

#[derive(Clone, Copy, Serialize)]
#[serde(rename_all = "snake_case")]
pub(super) enum StateCode {
    Available,
    PathChanged,
    Missing,
    ManagedChanged,
    Unverified,
}

fn keys(app: &str) -> Result<&'static [&'static str]> {
    Ok(match app {
        "codex" => &[
            "model",
            "model_provider",
            "model_reasoning_effort",
            "model_providers.turnraft",
        ],
        "claude" => &[
            "model",
            "env.ANTHROPIC_MODEL",
            "env.ANTHROPIC_BASE_URL",
            "env.ANTHROPIC_API_KEY",
            "env.ANTHROPIC_AUTH_TOKEN",
            "env.ANTHROPIC_DEFAULT_HAIKU_MODEL",
            "env.ANTHROPIC_DEFAULT_SONNET_MODEL",
            "env.ANTHROPIC_DEFAULT_OPUS_MODEL",
        ],
        "qoder-cli" => &["model.name", "providers.turnraft"],
        "opencode" => &[
            "model",
            "provider.turnraft",
            "providers.turnraft",
            "$schema",
        ],
        _ => bail!("Unsupported agent"),
    })
}

fn unique(node: CstNode, depth: usize) -> Result<()> {
    ensure!(depth <= 128, "Settings too deeply nested");
    if let Some(obj) = node.as_object() {
        let mut names = HashSet::new();
        for prop in obj.properties() {
            ensure!(
                names.insert(prop.decoded_name().context("Invalid property")?),
                "Duplicate setting"
            );
            unique(prop.value().context("Invalid value")?, depth + 1)?;
        }
    } else if let Some(array) = node.as_array() {
        for item in array.elements() {
            unique(item, depth + 1)?;
        }
    }
    Ok(())
}

fn document(text: &str) -> Result<CstRootNode> {
    let doc = opencode::document(text)?;
    ensure!(doc.object_value().is_some(), "Expected a settings object");
    unique(doc.value().context("Empty settings")?, 0)?;
    Ok(doc)
}

pub(super) fn values(app: &str, text: &str) -> Result<Value> {
    if app == "codex" {
        let doc: toml::Value =
            toml::from_str(text).map_err(|_| anyhow::anyhow!("Invalid TOML settings"))?;
        return serde_json::to_value(doc).map_err(|_| anyhow::anyhow!("Unsupported TOML settings"));
    }
    let doc = document(text)?;
    if app != "opencode" {
        return serde_json::from_str(text).context("Invalid JSON settings");
    }
    doc.to_serde_value().context("Invalid settings")
}

fn get<'a>(doc: &'a Value, key: &str) -> Option<&'a Value> {
    key.split('.').try_fold(doc, |node, name| node.get(name))
}

// Hash the whole provider (including model mappings and credentials).
// Absent fields and explicit nulls have different representations.
fn fingerprint(app: &str, doc: &Value) -> Result<String> {
    let mut fields = BTreeMap::new();
    for &key in keys(app)? {
        if let Some(v) = get(doc, key) {
            fields.insert(key, v);
        }
    }
    Ok(digest(Some(&serde_json::to_string(&(app, fields))?)))
}
pub(super) fn signature(app: &str, text: &str) -> Result<String> {
    fingerprint(app, &values(app, text)?)
}

fn toml_patch(current: &str, original: &str, changes: &[&str]) -> Result<String> {
    let parse = |s: &str| {
        s.parse::<DocumentMut>()
            .map_err(|_| anyhow::anyhow!("Invalid TOML settings"))
    };
    let mut doc = parse(current)?;
    let before = parse(original)?;
    for &name in changes {
        if let Some((section, key)) = name.split_once('.') {
            // A successful switch always reserved its own provider name.
            let table = doc
                .get_mut(section)
                .and_then(Item::as_table_mut)
                .context("Invalid provider table")?;
            table.remove(key);
            if table.is_empty() && before.get(section).is_none() {
                doc.remove(section);
            }
        } else if let Some(item) = before.get(name) {
            ensure!(item.is_str(), "Unsupported original setting");
            doc[name] = item.clone();
        } else {
            doc.remove(name);
        }
    }
    Ok(doc.to_string())
}

fn json_patch(text: &str, before: &Value, changes: &[&str]) -> Result<String> {
    let doc = document(text)?;
    let root = doc.object_value().context("Expected object")?;
    for &path in changes {
        let (section, name) = match path.split_once('.') {
            Some((parent, key)) => (root.object_value(parent).context("Missing section")?, key),
            None => (root.clone(), path),
        };
        match (section.get(name), get(before, path)) {
            (Some(prop), None) => prop.remove(),
            (existing, Some(Value::String(v))) => {
                if let Some(prop) = existing {
                    prop.set_value(v.clone().into());
                } else {
                    section.append(name, v.clone().into());
                }
            }
            _ => bail!("Unsupported original setting"),
        }
        if let Some((parent, _)) = path.split_once('.') {
            if before.get(parent).is_none() && section.properties().is_empty() {
                root.get(parent)
                    .context("Missing settings section")?
                    .remove();
            }
        }
    }
    Ok(doc.to_string())
}

struct Restore {
    text: String,
    fields: Vec<&'static str>,
}

fn restore(
    app: &str,
    current: &str,
    original: Option<&str>,
    mut expected: Value,
) -> Result<Restore> {
    let original = original.unwrap_or(if app == "codex" { "" } else { "{}" });
    let before = values(app, original)?;
    let mut fields = vec![];
    for &path in keys(app)? {
        let old = get(&before, path);
        if old == get(&expected, path) {
            continue;
        }
        fields.push(path);
        let (parent, key) = path
            .split_once('.')
            .map_or((None, path), |(p, k)| (Some(p), k));
        let table = match parent {
            Some(p) => expected.get_mut(p).context("Missing settings section")?,
            None => &mut expected,
        }
        .as_object_mut()
        .context("Invalid section")?;
        if let Some(v) = old {
            table.insert(key.into(), v.clone());
        } else {
            table.remove(key);
        }
        if table.is_empty() {
            if let Some(p) = parent.filter(|p| before.get(*p).is_none()) {
                expected
                    .as_object_mut()
                    .context("Expected settings object")?
                    .remove(p);
            }
        }
    }
    ensure!(!fields.is_empty(), "No API changes to restore");
    let text = if app == "codex" {
        toml_patch(current, original, &fields)?
    } else {
        json_patch(current, &before, &fields)?
    };
    ensure!(
        text.len() <= 8 * 1024 * 1024 && values(app, &text)? == expected,
        "Cannot preserve unrelated settings"
    );
    Ok(Restore { text, fields })
}

impl Config {
    fn recovery_plan(&self, s: &State, current: Option<&str>) -> Result<Restore, StateCode> {
        use StateCode::*;
        let b = s.backup.as_ref().ok_or(Unverified)?;
        if b.path != self.path {
            return Err(PathChanged);
        }
        let current = current.ok_or(Missing)?;
        let expected = if let Some(managed) = &b.managed {
            managed.clone()
        } else {
            // An older profile may have staged changes. Trust reconstruction
            // only if it reproduces the last applied file byte for byte.
            let profile = s
                .profiles
                .iter()
                .find(|x| x.profile.id == b.active)
                .ok_or(Unverified)?;
            let text = b.applied_text(&self.app, profile).map_err(|_| Unverified)?;
            signature(&self.app, &text).map_err(|_| Unverified)?
        };
        let doc = values(&self.app, current).map_err(|_| Unverified)?;
        if fingerprint(&self.app, &doc).map_err(|_| Unverified)? != expected {
            return Err(ManagedChanged);
        }
        restore(&self.app, current, b.original.as_deref(), doc).map_err(|_| Unverified)
    }
    pub(super) fn recovery_status(&self, s: &State, current: Option<&str>) -> Option<StateCode> {
        self.conflict(s, current).then(|| {
            self.recovery_plan(s, current)
                .err()
                .unwrap_or(StateCode::Available)
        })
    }
    /// A separate, version-bound action, never an implicit fallback from full restore.
    pub fn restore_api(&self, version: Option<String>) -> Result<Plan> {
        let (mut plan, change) = self.locked(|s, native| {
            ensure!(
                self.conflict(s, native.as_deref()),
                "No external changes. Review the original restore instead."
            );
            let restore = self.recovery_plan(s, native.as_deref()).map_err(|code| {
                anyhow::anyhow!(match code {
                    StateCode::PathChanged => "Settings path changed",
                    StateCode::Missing => "Settings file is missing",
                    StateCode::ManagedChanged =>
                        "API settings were edited externally. Review your backups.",
                    _ => "Unable to verify API fields. Review your backups.",
                })
            })?;
            let opencode_format = s.backup.as_ref().and_then(|b| b.opencode_format);
            let token = digest(Some(&serde_json::to_string(&(
                "restore-api",
                &self.app,
                &self.path,
                &native,
                &s.backup,
                &restore.text,
            ))?));
            let change = impact::preview(
                self,
                native.as_deref(),
                Some(&restore.text),
                version.is_none(),
            );
            if let Some(expected) = version {
                ensure!(expected == token, "Settings changed. Preview again.");
                vault::apply(self, s, native, Some(restore.text), None, "api-restore")?;
            }
            Ok((
                Plan {
                    opencode_format,
                    codex_history: None,
                    fields: restore.fields,
                    profile: None,
                    path: self.path.clone(),
                    exists: true,
                    removes: false,
                    version: token,
                },
                change,
            ))
        })?;
        plan.codex_history = change.map(|c| c.estimate(&self.path));
        Ok(plan)
    }
}
