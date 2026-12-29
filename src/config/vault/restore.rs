//! Review a full snapshot without sending arbitrary configuration keys or values
//! to the UI. Only user-editable Markdown documents include a textual diff.
use super::*;
use std::collections::BTreeMap;

#[derive(Default, Serialize)]
struct Counts {
    added: usize,
    modified: usize,
    removed: usize,
}

impl Counts {
    fn count(&mut self, old: Option<&Value>, new: Option<&Value>) {
        if old.is_none() {
            self.added += 1;
        } else if new.is_none() {
            self.removed += 1;
        } else if old != new {
            self.modified += 1;
        }
    }
}

#[derive(Serialize)]
pub(super) struct Review {
    id: String,
    time: i64,
    action: &'static str,
    profile: &'static str,
    comparison: &'static str,
    sections: BTreeMap<&'static str, Counts>,
    #[serde(skip)]
    pub diff: String,
}

fn parse(app: &str, text: Option<&str>) -> Option<Value> {
    match text {
        None => Some(json!({})),
        Some(text) => recovery::values(app, text).ok().filter(Value::is_object),
    }
}

fn entries<'a>(old: Option<&'a Value>, new: Option<&'a Value>) -> BTreeSet<&'a str> {
    [old, new]
        .into_iter()
        .flatten()
        .filter_map(Value::as_object)
        .flat_map(|obj| obj.keys().map(String::as_str))
        .collect()
}

impl Review {
    fn compare(&mut self, app: &str, before: Option<&str>, after: Option<&str>) -> &'static str {
        let (old, new) = match (parse(app, before), parse(app, after)) {
            (Some(a), Some(b)) => (a, b),
            (None, None) => return "invalid_both",
            (None, _) => return "invalid_current",
            (_, None) => return "invalid_snapshot",
        };
        if old == new {
            return "equal_fields";
        }
        let mut lines = BTreeSet::new();
        for key in entries(Some(&old), Some(&new)) {
            let (mut a, mut b) = (old.get(key), new.get(key));
            if a == b {
                continue;
            }
            let mark = if a.is_none() {
                "+"
            } else if b.is_none() {
                "-"
            } else {
                "~"
            };
            // Use a fixed vocabulary. Unknown keys can be paths, tokens or URLs.
            let (label, group) = match key {
                "model" | "model_provider" | "model_reasoning_effort" | "small_model" => {
                    (key, None)
                }
                "model_providers" | "providers" | "provider" => (key, Some("providers")),
                "mcp_servers" | "mcpServers" => (key, Some("mcp")),
                "env" => ("env", Some("environment")),
                "mcp" if app == "opencode" => {
                    let layout = (opencode_mcp_layout(&old), opencode_mcp_layout(&new));
                    match layout {
                        (Ok(left), Ok(right))
                            if left.is_none() || right.is_none() || left == right =>
                        {
                            if left.or(right) == Some("servers") {
                                a = a.and_then(|v| v.get("servers"));
                                b = b.and_then(|v| v.get("servers"));
                            }
                            ("mcp", Some("mcp"))
                        }
                        _ => ("mcp", None),
                    }
                }
                "permissions" | "permission" | "sandbox_mode" | "approval_policy" | "projects"
                | "hooks" | "$schema" => (key, None),
                _ => ("[other]", None),
            };
            lines.insert(format!("{mark} {label}"));
            if let Some(section) = group {
                if [a, b].into_iter().flatten().all(Value::is_object) {
                    let names = entries(a, b);
                    if !names.is_empty() {
                        let counts = self.sections.entry(section).or_default();
                        for name in names {
                            counts.count(a.and_then(|v| v.get(name)), b.and_then(|v| v.get(name)));
                        }
                        continue;
                    }
                }
            }
            let section = match label {
                "model" | "model_provider" | "model_reasoning_effort" | "small_model" => "model",
                "permissions" | "permission" | "sandbox_mode" | "approval_policy" => "permissions",
                _ => "other",
            };
            self.sections
                .entry(section)
                .or_default()
                .count(old.get(key), new.get(key));
        }
        self.diff = lines.into_iter().collect::<Vec<_>>().join("\n");
        "fields"
    }
}

pub(super) fn prepare(
    c: &Config,
    kind: &str,
    id: &str,
    state: &State,
    old: Option<&str>,
) -> Result<(Snapshot, String, Review)> {
    let (snap, raw) = backups::load(c, id)?;
    let revision = format!("{:x}", Sha256::digest(&raw));
    let stamp = digest(Some(&serde_json::to_string(&(
        &c.app,
        kind,
        id,
        revision,
        &state.backup,
    ))?));
    let next = snap.body.as_deref();
    let mut review = Review {
        id: id.into(),
        time: snap.time,
        action: if old == next {
            "unchanged"
        } else if old.is_none() {
            "create"
        } else if next.is_none() {
            "delete"
        } else {
            "replace"
        },
        profile: match (&state.backup, &snap.active) {
            (a, b) if a == b => "unchanged",
            _ if old == next => "preserve",
            (_, None) => "clear",
            (None, _) => "activate",
            _ => "replace",
        },
        comparison: "unchanged",
        sections: BTreeMap::new(),
        diff: String::new(),
    };
    if old != next {
        if matches!(kind, "rules" | "notes") {
            review.comparison = "text";
            review.diff = diff(c, old.unwrap_or_default(), next.unwrap_or_default(), true);
        } else {
            review.comparison = review.compare(&c.app, old, next);
        }
    }
    Ok((snap, stamp, review))
}
