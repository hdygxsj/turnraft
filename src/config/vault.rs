//! Versioned writes to known settings files. Native configuration contents stay in Rust.
use super::*;
mod backups;
mod mcp;
mod restore;
pub(super) use mcp::open_code::layout as opencode_mcp_layout;
use std::collections::BTreeSet;

#[derive(Serialize, Deserialize)]
struct Snapshot {
    path: PathBuf,
    body: Option<String>,
    active: Option<Backup>,
    time: i64,
    reason: String,
}
fn directory(c: &Config) -> Result<PathBuf> {
    let root = c.storage.parent().context("Missing storage")?;
    let dir = root.join("snapshots").join(digest(c.path.to_str()));
    ensure!(
        !root.is_symlink()
            && !root.parent().is_some_and(Path::is_symlink)
            && !root.join("snapshots").is_symlink()
            && !dir.is_symlink(),
        "Linked snapshot directory"
    );
    Ok(dir)
}
pub(super) fn capture(
    c: &Config,
    state: &State,
    body: Option<String>,
    reason: &str,
) -> Result<String> {
    let id = Uuid::new_v4().to_string();
    let entry = Snapshot {
        path: c.path.clone(),
        body,
        active: state.backup.clone(),
        time: Utc::now().timestamp_millis(),
        reason: reason.into(),
    };
    let dir = directory(c)?;
    private_dir(&dir)?;
    write_file(&dir.join(&id), &serde_json::to_vec(&entry)?, Some("absent"))?;
    Ok(id)
}
fn snapshot(c: &Config, id: &str) -> Result<Snapshot> {
    Ok(backups::load(c, id)?.0)
}
fn history(c: &Config) -> Result<Vec<Value>> {
    backups::history(c)
}

fn setting(kind: &str, app: &str, project: Option<&Path>, rule: Option<&str>) -> Result<Config> {
    let base = dirs::home_dir().context("Missing home")?;
    ensure!(
        kind != "api" || project.is_none(),
        "API profiles are user-scoped"
    );
    if kind == "mcp" && app == "opencode" {
        return mcp::files::Files::new(project)?.config(rule);
    }
    ensure!(
        kind != "mcp" || rule.is_none(),
        "Only OpenCode MCP accepts a file selection"
    );
    if project.is_none() && (kind == "api" || (kind == "mcp" && app == "codex")) {
        return Config::local(app.into());
    }
    let root = project.unwrap_or(&base);
    if let Some(p) = project {
        crate::desk::project(p)?;
    }
    let p = match (kind, app, project.is_some()) {
        ("rules", "claude", true) => root.join("CLAUDE.md"),
        ("rules", "codex", true) => root.join("AGENTS.md"),
        ("rules", "codex" | "claude" | "opencode", false) => Config::local(app.into())?
            .path
            .with_file_name(if app == "claude" {
                "CLAUDE.md"
            } else {
                "AGENTS.md"
            }),
        ("rules", "cursor", true) => {
            let file = rule.unwrap_or("turnraft.mdc");
            ensure!(
                file.ends_with(".mdc")
                    && !file.starts_with('.')
                    && !file.contains(['/', '\\', ':']),
                "Invalid rule file"
            );
            root.join(".cursor/rules").join(file)
        }
        (
            "notes",
            "codex" | "claude" | "cursor" | "opencode" | "new-qoder" | "qoder-cli" | "trae",
            true,
        ) => base
            .join(".turnraft/notes")
            .join(digest(root.to_str()))
            .join(format!("{app}.md")),
        ("mcp", "claude", false) => root.join(".claude.json"),
        ("mcp", "cursor", _) => root.join(".cursor/mcp.json"),
        ("mcp", "codex", true) => root.join(".codex/config.toml"),
        ("mcp", "claude", true) => root.join(".mcp.json"),
        _ => bail!("Unsupported file or scope"),
    };
    for parent in p.ancestors().skip(1).take_while(|x| *x != root) {
        ensure!(!parent.is_symlink(), "Linked directory not supported")
    }
    Ok(Config {
        storage: base
            .join(".turnraft/files")
            .join(format!("{}.json", digest(p.to_str()))),
        path: p,
        app: app.into(),
        layers: vec![],
    })
}

fn fields(app: &str, text: &str) -> Value {
    recovery::values(app, text).unwrap_or_default()
}

fn diff(c: &Config, before: &str, after: &str, markdown: bool) -> String {
    if markdown {
        return similar::TextDiff::from_lines(before, after)
            .unified_diff()
            .context_radius(2)
            .to_string();
    }
    let (a, b) = (fields(&c.app, before), fields(&c.app, after));
    let keys: BTreeSet<_> = [&a, &b]
        .into_iter()
        .filter_map(Value::as_object)
        .flat_map(|o| o.keys())
        .collect();
    let mut lines = vec![];
    for k in keys {
        if a.get(k) != b.get(k) {
            lines.push(format!(
                "{} {k}",
                if a.get(k).is_none() {
                    "+"
                } else if b.get(k).is_none() {
                    "-"
                } else {
                    "~"
                }
            ))
        }
    }
    lines.join("\n")
}
pub(super) fn apply(
    c: &Config,
    state: &mut State,
    old: Option<String>,
    next: Option<String>,
    active: Option<Backup>,
    reason: &str,
) -> Result<()> {
    // Keep previews, unrelated agents and profile editing available while a
    // member is running. Only native settings replacements for that agent contend.
    let _settings = (matches!(c.app.as_str(), "opencode" | "claude" | "codex")
        && c.path.extension().is_none_or(|s| s != "md"))
    .then(|| member_use::write_guard(c))
    .transpose()?;
    let before = digest(old.as_deref());
    capture(c, state, old, reason)?;
    state.pending = Some(Pending {
        before: before.clone(),
        after: digest(next.as_deref()),
        next: active,
    });
    c.store(state)?;
    if let Some(text) = next {
        ensure!(text.len() <= 8 * 1024 * 1024, "Settings too large");
        write_file(&c.path, text.as_bytes(), Some(&before))?;
    } else if before != "absent" {
        ensure!(
            digest(read_native(&c.path)?.as_deref()) == before,
            "File changed"
        );
        fs::remove_file(&c.path)?;
    }
    state.backup = state.pending.take().unwrap().next;
    c.store(state)
}
pub fn run(req: &Value) -> Result<Value> {
    if req["op"] == "probe" && req["kind"] == "mcp" {
        let app = req["app"].as_str().context("Missing agent")?;
        let name = req["name"].as_str().context("Missing server")?;
        let project = req["project"].as_str().map(Path::new);
        return mcp::probe(
            &setting("mcp", app, project, req["file"].as_str())?,
            name,
            req["hash"].as_str(),
        );
    }
    run_local(req)
}

/// Local settings and snapshots. Does not dispatch network or subprocess probes.
pub fn run_local(req: &Value) -> Result<Value> {
    let field = |k: &str| req[k].as_str().context("Missing parameter");
    let op = field("op")?;
    let kind = field("kind")?;
    let app = field("app")?;
    let project = req["project"].as_str().map(Path::new);
    let open_code = kind == "mcp" && app == "opencode";
    if open_code && op == "mcp_files" {
        return mcp::files::Files::new(project)?.options();
    }
    let c = setting(kind, app, project, req["file"].as_str())?;
    let markdown = matches!(kind, "rules" | "notes");
    if matches!(op, "backups" | "clean_backups") {
        return backups::run(&c, req);
    }
    if kind == "mcp" && op == "check_commands" {
        return mcp::check(&c, req["hash"].as_str(), req["name"].as_str());
    }
    if op == "history" {
        return Ok(json!(history(&c)?));
    }
    if op == "get" {
        let body = read_native(&c.path)?;
        let mut files = vec![];
        if kind == "rules" && app == "cursor" {
            if let Ok(dir) = fs::read_dir(c.path.parent().unwrap()) {
                for entry in dir {
                    let file = entry?.file_name().to_string_lossy().into_owned();
                    if !file.starts_with('.') && file.ends_with(".mdc") {
                        files.push(file)
                    }
                }
                files.sort();
            }
        }
        let items = if kind == "mcp" {
            mcp::list(&c, body.as_deref())?
        } else {
            vec![]
        };
        let layout = if kind == "mcp" && c.app == "opencode" {
            mcp::open_code::format(body.as_deref())?
        } else {
            None
        };
        return Ok(
            json!({"layout":layout,"path":c.path,"exists":body.is_some(),"hash":digest(body.as_deref()),"body":if markdown{body.as_deref()}else{None},"files":files,"items":items}),
        );
    }
    let other_layer = if open_code {
        mcp::files::guard(&c)?
    } else {
        None
    };
    let (mut output, change) = c.locked(|state, old| {
        if op == "snapshot" {
            return Ok((json!({"id":capture(&c,state,old,"manual")?}), None));
        }
        let mut restored = None;
        let mut review = None;
        let mut reason = op.to_string();
        let mut details = Value::Null;
        let next = match op {
            "restore" => {
                let (snap, stamp, summary) =
                    restore::prepare(&c, kind, field("id")?, state, old.as_deref())?;
                review = Some((stamp, summary));
                ensure!(
                    other_layer.is_none() || snap.active.is_none(),
                    "Restore this API snapshot from its original profile file"
                );
                restored = snap.active;
                snap.body
            }
            "edit" if markdown => {
                ensure!(
                    digest(old.as_deref()) == field("hash")?,
                    "File changed. Refresh first."
                );
                Some(field("text")?.to_owned())
            }
            "copy_set" if kind == "mcp" => {
                ensure!(state.backup.is_none(), "Restore the API profile first");
                let names = req["names"].as_array().context("Missing servers")?;
                ensure!(
                    !names.is_empty() && names.len() <= 128,
                    "Invalid batch length"
                );
                let mut result = old.clone();
                let mut summaries = Vec::new();
                for name in names {
                    let mut change = req.clone();
                    change["op"] = json!("copy");
                    change["name"] = name.clone();
                    let (text, summary) = mcp::change(&c, result.as_deref(), &change, project)?;
                    result = Some(text);
                    summaries.push(summary);
                }
                details = json!(summaries);
                result
            }
            "copy" | "toggle" | "env" | "add" if kind == "mcp" => {
                ensure!(
                    state.backup.is_none(),
                    "Restore the active API profile before changing MCP in this file"
                );
                let (text, summary) = mcp::change(&c, old.as_deref(), req, project)?;
                details = summary;
                if op == "toggle" && req["enable"] == false {
                    reason = if c.app == "opencode" {
                        "disable".into()
                    } else {
                        format!("off:{}", field("name")?)
                    }
                }
                Some(text)
            }
            _ => bail!("Unknown action"),
        };
        let stamp = review.as_ref().map(|(stamp, _)| stamp);
        let token = if let Some(stamp) = stamp {
            digest(Some(&serde_json::to_string(&(
                &c.path, &old, &reason, stamp,
            ))?))
        } else {
            digest(Some(&serde_json::to_string(&(
                &c.path, &old, &next, &reason, &restored,
            ))?))
        };
        let changed = old != next;
        let changes = review
            .as_mut()
            .map(|(_, r)| std::mem::take(&mut r.diff))
            .unwrap_or_else(|| {
                diff(
                    &c,
                    old.as_deref().unwrap_or_default(),
                    next.as_deref().unwrap_or_default(),
                    markdown,
                )
            });
        let mut preview = json!({
            "hash": digest(old.as_deref()),
            "path": c.path,
            "changed": changed,
            "version": token,
            "details": details,
            "removes": next.is_none(),
            "diff": changes,
            "before": old.as_ref().map(String::len),
            "after": next.as_ref().map(String::len)
        });
        if let Some((_, summary)) = review {
            preview["restore"] = serde_json::to_value(summary)?;
        }
        let change = impact::preview(
            &c,
            old.as_deref(),
            next.as_deref(),
            op == "restore"
                && project.is_none()
                && matches!(kind, "api" | "mcp")
                && !req["version"].is_string(),
        );
        if let Some(approved) = req["version"].as_str() {
            ensure!(changed && approved == token, "Preview expired");
            apply(&c, state, old, next, restored, &reason)?;
        }
        Ok((preview, change))
    })?;
    if let Some(change) = change {
        output["codex_history"] = serde_json::to_value(change.estimate(&c.path))?;
    }
    Ok(output)
}

#[cfg(unix)]
pub fn test_stdio(
    app: &str,
    name: &str,
    project: Option<&Path>,
    approve: impl FnOnce(&str) -> bool,
) -> Result<Value> {
    mcp::stdio(&setting("mcp", app, project, None)?, name, None, approve)
}

#[cfg(unix)]
pub fn test_reviewed_stdio(
    app: &str,
    name: &str,
    project: Option<&Path>,
    hash: &str,
    approve: impl FnOnce(&str) -> bool,
) -> Result<Value> {
    test_selected_stdio(app, name, project, None, hash, approve)
}
#[cfg(unix)]
pub fn test_selected_stdio(
    app: &str,
    name: &str,
    project: Option<&Path>,
    file: Option<&str>,
    hash: &str,
    approve: impl FnOnce(&str) -> bool,
) -> Result<Value> {
    mcp::stdio(
        &setting("mcp", app, project, file)?,
        name,
        Some(hash),
        approve,
    )
}
