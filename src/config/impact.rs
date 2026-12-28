//! Estimate provider filter changes from session headers only. No client, model,
//! index repair, config values or conversation content is needed in the report.
use super::*;
use std::collections::BTreeMap;

#[derive(Default, Serialize)]
struct Counts {
    leaving: usize,
    returning: usize,
    rerouted: usize,
}

#[derive(Serialize)]
struct Project {
    path: PathBuf,
    #[serde(flatten)]
    counts: Counts,
}

#[derive(Serialize, Default)]
pub(super) struct Impact {
    mode: &'static str,
    #[serde(flatten)]
    counts: Counts,
    unchecked: usize,
    project_count: usize,
    projects: Vec<Project>,
}

pub(super) enum Change {
    Provider(String, String),
    Endpoint(String),
    Unknown,
}

fn provider(text: Option<&str>) -> Option<(String, Option<String>)> {
    let doc = text.unwrap_or("").parse::<toml::Table>().ok()?;
    // A named profile may override the global provider on startup. Don't guess.
    if let Some(profile) = doc.get("profile") {
        let settings = doc.get("profiles")?.get(profile.as_str()?)?;
        if settings.get("model_provider").is_some() {
            return None;
        }
    }
    let id = match doc.get("model_provider") {
        Some(value) => value.as_str()?.trim(),
        None => "openai",
    };
    if id.is_empty() {
        return None;
    }
    let endpoint = doc
        .get("model_providers")
        .and_then(|m| m.get(id))
        .and_then(|p| p.get("base_url"))
        .and_then(|url| url.as_str())
        .map(|url| url.trim_end_matches('/').to_owned());
    Some((id.to_owned(), endpoint))
}

pub(super) fn preview(
    config: &Config,
    before: Option<&str>,
    after: Option<&str>,
    preview: bool,
) -> Option<Change> {
    if !preview || config.app != "codex" || before == after {
        return None;
    }
    let (Some((old, from)), Some((new, to))) = (provider(before), provider(after)) else {
        return Some(Change::Unknown);
    };
    if old != new {
        Some(Change::Provider(old, new))
    } else if from != to {
        Some(Change::Endpoint(old))
    } else {
        None
    }
}

impl Change {
    // Run after releasing the configuration lock. The estimate is informational,
    // and changing chat activity must never invalidate an API-only restore.
    pub(super) fn estimate(&self, config: &Path) -> Impact {
        let mut impact = Impact {
            mode: match self {
                Self::Provider(..) => "provider_changed",
                Self::Endpoint(_) => "endpoint_changed",
                Self::Unknown => "unknown",
            },
            ..Default::default()
        };
        if matches!(self, Self::Unknown) {
            return impact;
        }
        let Some(home) = config.parent() else {
            impact.mode = "unknown";
            return impact;
        };
        let sessions = home.join("sessions");
        if sessions.is_symlink() || (sessions.exists() && !sessions.is_dir()) {
            impact.mode = "unknown";
            return impact;
        }
        let library = Library::new(PathBuf::new(), home.to_owned());
        let (files, errors) = library.sources_for(Some("codex"));
        impact.unchecked = errors;
        let mut projects = BTreeMap::<PathBuf, Counts>::new();
        let mut unique = BTreeMap::new();
        for file in files {
            unique
                .entry(file.key)
                .and_modify(|p| *p = None)
                .or_insert(Some(file.path));
        }
        for (key, path) in unique {
            let header = path.and_then(|path| {
                let id = Uuid::parse_str(key.strip_prefix("codex:")?).ok()?;
                crate::adapters::codex_header(&path, home, id).ok()
            });
            let Some(meta) = header else {
                impact.unchecked += 1;
                continue;
            };
            let payload = &meta["payload"];
            let source = &payload["source"];
            if source.get("subagent").is_some()
                || matches!(source.as_str(), Some("exec" | "appServer" | "app_server"))
            {
                continue;
            }
            if !matches!(source.as_str(), Some("cli" | "vscode")) {
                impact.unchecked += 1;
                continue;
            }
            let (Some(id), Some(path)) = (
                payload["model_provider"].as_str().filter(|v| !v.is_empty()),
                payload["cwd"]
                    .as_str()
                    .map(Path::new)
                    .filter(|p| p.is_absolute()),
            ) else {
                impact.unchecked += 1;
                continue;
            };
            let count: fn(&mut Counts) -> &mut usize = match self {
                Self::Provider(old, _) if old == id => |c| &mut c.leaving,
                Self::Provider(_, new) if new == id => |c| &mut c.returning,
                Self::Endpoint(shared) if shared == id => |c| &mut c.rerouted,
                _ => continue,
            };
            *count(&mut impact.counts) += 1;
            *count(projects.entry(path.to_owned()).or_default()) += 1;
        }
        impact.project_count = projects.len();
        impact.projects = projects
            .into_iter()
            .map(|(path, counts)| Project { path, counts })
            .collect();
        impact
    }
}
