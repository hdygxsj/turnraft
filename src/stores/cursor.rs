//! Cursor's exported transcripts do not include a reliable absolute project path.
//! Resolve against workspace metadata only when the match is unambiguous.
use super::*;
use std::{
    collections::{HashMap, HashSet},
    fs,
    io::{BufRead, BufReader},
    path::PathBuf,
};
use walkdir::WalkDir;
pub(super) struct Cursor;
struct File {
    id: String,
    path: PathBuf,
    project: PathBuf,
}
fn projects(base: &Path) -> HashMap<String, HashSet<PathBuf>> {
    let mut result = HashMap::<String, HashSet<PathBuf>>::new();
    // An explicit alternate home also owns its metadata. Never join an
    // imported transcript to a similarly named project in the real home.
    let overridden = std::env::var_os("TURNRAFT_CURSOR_HOME").is_some_and(|v| !v.is_empty());
    let config = if cfg!(target_os = "linux") && overridden {
        base.join(".config")
    } else {
        crate::desktop_config_root(base)
    };
    let root = config.join("Cursor/User/workspaceStorage");
    if root.is_symlink() {
        return result;
    }
    for e in WalkDir::new(root)
        .min_depth(2)
        .max_depth(2)
        .into_iter()
        .flatten()
    {
        if !e.file_type().is_file() || e.file_name() != "workspace.json" {
            continue;
        }
        let Some(path) = fs::read(e.path())
            .ok()
            .and_then(|b| serde_json::from_slice::<Value>(&b).ok())
            .and_then(|v| folder_from_url(v["folder"].as_str()?))
        else {
            continue;
        };
        let name = path.to_string_lossy();
        let slug = name.trim_start_matches('/').replace('/', "-");
        let escaped = slug
            .chars()
            .map(|c| if c.is_ascii_alphanumeric() { c } else { '-' })
            .collect::<String>();
        let short = escaped
            .split('-')
            .filter(|p| !p.is_empty())
            .collect::<Vec<_>>()
            .join("-");
        for key in [slug, escaped, short] {
            result.entry(key).or_default().insert(path.clone());
        }
    }
    result
}
fn files(base: &Path, issues: &mut ScanIssues) -> Vec<File> {
    discover(base, issues, true)
}
// Notifications only need the transcript key. Avoid reopening all workspace
// metadata during frequent background scans or retries.
fn discover(base: &Path, issues: &mut ScanIssues, resolve_projects: bool) -> Vec<File> {
    let root = base.join(PROJECTS);
    if root.is_symlink() || !root.is_dir() {
        return vec![];
    }
    let map = if resolve_projects {
        projects(base)
    } else {
        HashMap::new()
    };
    let mut files = vec![];
    for entry in WalkDir::new(&root).min_depth(4).max_depth(4) {
        let Ok(e) = entry else {
            issues.record("cursor", "inaccessible");
            continue;
        };
        let p = e.path();
        if !e.file_type().is_file() || p.extension().is_none_or(|e| e != "jsonl") {
            continue;
        }
        let Some(id) = p.file_stem().and_then(|n| n.to_str()) else {
            continue;
        };
        let Some(dir) = p.parent() else { continue };
        if Uuid::parse_str(id).is_err()
            || dir.file_name() != p.file_stem()
            || dir
                .parent()
                .and_then(Path::file_name)
                .is_none_or(|n| n != "agent-transcripts")
        {
            continue;
        }
        let Some(slug) = p
            .strip_prefix(&root)
            .ok()
            .and_then(|r| r.iter().next())
            .and_then(|s| s.to_str())
        else {
            continue;
        };
        let project = map
            .get(slug)
            .filter(|s| s.len() == 1)
            .and_then(|s| s.iter().next())
            .cloned()
            .unwrap_or_default();
        let hash = format!("{:x}", Sha256::digest(slug.as_bytes()));
        files.push(File {
            id: format!("{id}-{}", &hash[..12]),
            path: p.to_owned(),
            project,
        });
    }
    files
}
// Cursor prefixes a user turn with a wall-clock time and an explicit UTC offset.
// Keep the timestamp on that user message only. Tool records have no individual clock.
fn turn_time(text: &str) -> Option<i64> {
    let (stamp, _) = text
        .trim_start()
        .strip_prefix("<timestamp>")?
        .split_once("</timestamp>")?;
    let (date, zone) = stamp.trim().strip_suffix(')')?.rsplit_once(" (UTC")?;
    let offset = if zone.is_empty() {
        0
    } else {
        let (hours, mins) = zone.split_once(':').unwrap_or((zone, "0"));
        let hours = hours.parse::<i32>().ok()?;
        let mins = mins.parse::<i32>().ok()?;
        if !(-23..=23).contains(&hours) || !(0..60).contains(&mins) {
            return None;
        }
        hours * 3600
            + if zone.starts_with('-') {
                -mins * 60
            } else {
                mins * 60
            }
    };
    let local = chrono::NaiveDateTime::parse_from_str(date, "%A, %b %e, %Y, %I:%M %p").ok()?;
    Some(local.and_utc().timestamp_millis() - i64::from(offset) * 1000)
}
fn parse(file: &File, summary: bool) -> Result<(Chat, u64)> {
    let mut chat = Chat {
        project: file.project.clone(),
        ..Default::default()
    };
    let (f, meta) = crate::open_transcript(&file.path)?;
    ensure!(
        meta.len() <= 256 * 1024 * 1024,
        "Cursor session larger than 256 MiB"
    );
    for line in BufReader::new(f).lines() {
        let line = line?;
        if line.trim().is_empty() {
            continue;
        }
        let v: Value = serde_json::from_str(&line)?;
        let Some(who) = v["role"].as_str().and_then(role) else {
            chat.skipped.other += 1;
            continue;
        };
        let mut parts = vec![];
        let mut ts = crate::adapters::timestamp(&v);
        for part in v["message"]["content"]
            .as_array()
            .context("Unexpected Cursor format")?
        {
            match part["type"].as_str() {
                Some("text") => {
                    let text = part["text"].as_str().context("Missing Cursor text")?;
                    if who == Role::User {
                        ts = ts.or_else(|| turn_time(text));
                        if let Some((_, tail)) =
                            text.split_once("<user_query>").filter(|(prefix, _)| {
                                prefix.trim().is_empty()
                                    || prefix.trim_start().starts_with("<timestamp>")
                                    || prefix
                                        .trim_start()
                                        .starts_with("<manually_attached_skills>")
                            })
                        {
                            let (query, _) = tail
                                .rsplit_once("</user_query>")
                                .context("Incomplete Cursor query")?;
                            parts.push(query.trim_matches('\n'));
                        } else if text.starts_with("<timestamp>")
                            || text.starts_with("<manually_attached_skills>")
                        {
                            chat.skipped.other += 1;
                        } else {
                            parts.push(text);
                        }
                    } else {
                        parts.push(text);
                    }
                }
                _ if summary => {}
                _ => {
                    plain(&mut chat, who, parts.join("\n"), ts);
                    parts.clear();
                    crate::adapters::blocks(&mut chat, who, &json!([part]), ts);
                }
            }
        }
        plain(&mut chat, who, parts.join("\n"), ts);
        if summary && !chat.messages.is_empty() && who == Role::User {
            break;
        }
    }
    let updated = meta
        .modified()?
        .duration_since(std::time::UNIX_EPOCH)
        .unwrap_or_default()
        .as_millis() as u64;
    Ok((chat, updated))
}
const PROJECTS: &str = ".cursor/projects";
impl Store for Cursor {
    fn session_directory(&self, home: &Path) -> Option<PathBuf> {
        Some(home.join(PROJECTS))
    }
    fn name(&self) -> &'static str {
        "cursor"
    }
    fn replies(
        &self,
        path: &Path,
        window: crate::desk::Window,
        issues: &mut ScanIssues,
    ) -> Result<ReplyTimes> {
        let entries = discover(path, issues, false)
            .into_iter()
            .map(|f| {
                let entry = match window.tail(&f.path, "cursor", issues) {
                    Ok(Some(time)) => Entry::Ready(time),
                    Ok(None) => Entry::Empty,
                    Err(_) => Entry::Invalid("transcript"),
                };
                (f.id, entry)
            })
            .collect::<Vec<_>>();
        Ok(unique("cursor", entries, issues))
    }
    fn list(&self, path: &Path, issues: &mut ScanIssues) -> Result<Vec<Summary>> {
        let rows = files(path, issues).into_iter().map(|file| {
            let entry = match parse(&file, true) {
                Ok((chat, updated)) => Entry::Ready(Summary {
                    key: key(self.name(), &file.id),
                    app: self.name(),
                    title: title(&chat),
                    project: file.project,
                    updated,
                }),
                Err(_) => Entry::Invalid("transcript"),
            };
            (file.id, entry)
        });
        Ok(unique(self.name(), rows, issues).into_values().collect())
    }
    fn batch_reader(&'static self, path: &Path) -> Result<BatchReader> {
        let mut entries = HashMap::new();
        for file in files(path, &mut ScanIssues::default()) {
            entries
                .entry(file.id.clone())
                .and_modify(|entry| *entry = None)
                .or_insert(Some(file));
        }
        let base = path.join(".cursor");
        Ok(Box::new(move |id| {
            let file = entries
                .remove(id)
                .flatten()
                .context("Missing or ambiguous Cursor transcript")?;
            crate::scan::check_directories(&file.path, &base)?;
            parse(&file, false).map(|(chat, _)| chat)
        }))
    }
    fn read(&self, path: &Path, id: &str) -> Result<Chat> {
        let mut matches = files(path, &mut ScanIssues::default())
            .into_iter()
            .filter(|f| f.id == id);
        let file = matches.next().context("Cursor transcript unavailable")?;
        ensure!(matches.next().is_none(), "Ambiguous Cursor transcript");
        parse(&file, false).map(|(chat, _)| chat)
    }
}
