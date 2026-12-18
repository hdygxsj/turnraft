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
    let root = base.join("Library/Application Support/Cursor/User/workspaceStorage");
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
fn files(base: &Path) -> Vec<File> {
    let root = base.join(".cursor/projects");
    if root.is_symlink() || !root.is_dir() {
        return vec![];
    }
    let map = projects(base);
    let mut files = vec![];
    for e in WalkDir::new(&root)
        .min_depth(4)
        .max_depth(4)
        .into_iter()
        .flatten()
    {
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
fn parse(file: &File, summary: bool) -> Result<Chat> {
    let mut chat = Chat {
        project: file.project.clone(),
        ..Default::default()
    };
    let f = fs::File::open(&file.path)?;
    ensure!(
        f.metadata()?.len() <= 256 * 1024 * 1024,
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
        for part in v["message"]["content"]
            .as_array()
            .context("Unexpected Cursor format")?
        {
            match part["type"].as_str() {
                Some("text") => {
                    let text = part["text"].as_str().context("Missing Cursor text")?;
                    if who == Role::User {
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
                Some("tool_use" | "tool_result") => chat.skipped.tools += 1,
                Some("thinking" | "reasoning") => chat.skipped.reasoning += 1,
                _ => chat.skipped.other += 1,
            }
        }
        plain(&mut chat, who, parts.join("\n"), None);
        if summary && !chat.messages.is_empty() && who == Role::User {
            break;
        }
    }
    Ok(chat)
}
impl Store for Cursor {
    fn name(&self) -> &'static str {
        "cursor"
    }
    fn list(&self, path: &Path) -> Result<Vec<Summary>> {
        let mut rows = vec![];
        for file in files(path) {
            let updated = file
                .path
                .metadata()?
                .modified()?
                .duration_since(std::time::UNIX_EPOCH)
                .unwrap_or_default()
                .as_millis() as u64;
            let title = parse(&file, true)
                .map(|chat| title(&chat))
                .unwrap_or_default();
            rows.push(Summary {
                key: key(self.name(), &file.id),
                app: self.name(),
                title,
                project: file.project,
                updated,
            });
        }
        Ok(rows)
    }
    fn read(&self, path: &Path, id: &str) -> Result<Chat> {
        let f = files(path)
            .into_iter()
            .find(|f| f.id == id)
            .context("Cursor transcript unavailable")?;
        parse(&f, false)
    }
}
