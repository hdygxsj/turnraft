//! Project directories for clients with JavaScript-style session storage.
//! Never put an arbitrary path from a transcript or log into a write path.
use crate::{open_transcript, scan::check_directories};
use serde_json::Value;
use std::{
    fs,
    io::{BufRead, BufReader, Read},
    path::{Path, PathBuf},
};
use walkdir::WalkDir;

const LIMIT: usize = 200;

pub(super) fn resolve(agent: &str, home: &Path, project: &Path) -> Option<PathBuf> {
    let project = project.canonicalize().ok()?;
    let path = project.to_str()?;
    // Both clients replace each non-alphanumeric UTF-16 code unit, including
    // both halves of a surrogate pair. The original cwd stays in the copy.
    let mut units = path.encode_utf16();
    let prefix: String = units
        .by_ref()
        .take(LIMIT)
        .map(|unit| {
            u8::try_from(unit)
                .ok()
                .filter(u8::is_ascii_alphanumeric)
                .map_or('-', char::from)
        })
        .collect();
    if units.next().is_none() {
        return Some(prefix.into());
    }

    // The npm build of Claude Code 2.1.86 and the standalone runtime
    // shorten long names differently. Only use the npm rule for that launcher.
    if agent == "claude"
        && crate::teams::locate(agent)
            .ok()
            .and_then(|(bin, _)| bin.canonicalize().ok())
            .is_some_and(|p| p.ends_with("@anthropic-ai/claude-code/cli.js"))
    {
        return Some(format!("{prefix}-{}", node_suffix(path)).into());
    }
    let mut found = None;
    for base in ["projects", "logs/sessions"] {
        let logs = base != "projects";
        if logs && agent != "qoder-cli" {
            continue;
        }
        let base = home.join(base);
        if crate::scan::check_directory_chain(&base, home).is_err() {
            continue;
        }
        for entry in fs::read_dir(&base).ok()? {
            let entry = entry.ok()?;
            let name = entry.file_name();
            let Some(suffix) = name
                .to_str()
                .and_then(|n| n.strip_prefix(&prefix))
                .and_then(|s| s.strip_prefix('-'))
            else {
                continue;
            };
            if !(1..=13).contains(&suffix.len())
                || !suffix
                    .bytes()
                    .all(|b| b.is_ascii_lowercase() || b.is_ascii_digit())
                || !entry.file_type().ok()?.is_dir()
            {
                continue;
            }
            let candidate = PathBuf::from(name);
            if found.as_ref() == Some(&candidate) {
                continue;
            }
            if matches_project(&entry.path(), home, &project, logs) {
                if found.is_some() {
                    return None;
                }
                found = Some(candidate);
            }
        }
    }
    found
}

// The npm client uses signed 32-bit JavaScript string arithmetic and base 36.
fn node_suffix(path: &str) -> String {
    let mut value = path
        .encode_utf16()
        .fold(0i32, |n, unit| {
            n.wrapping_mul(31).wrapping_add(i32::from(unit))
        })
        .unsigned_abs();
    let mut digits = Vec::new();
    loop {
        digits.push(char::from_digit(value % 36, 36).unwrap());
        value /= 36;
        if value == 0 {
            return digits.into_iter().rev().collect();
        }
    }
}

fn matches_project(dir: &Path, home: &Path, project: &Path, logs: bool) -> bool {
    // A Qoder CLI --list-sessions run creates a session.config.loaded header
    // even before the first chat. Read just that line, never the event stream.
    let depth = if logs { 3 } else { 1 };
    WalkDir::new(dir)
        .follow_root_links(false)
        .min_depth(depth)
        .max_depth(depth)
        .into_iter()
        .filter_map(Result::ok)
        .filter(|e| {
            e.file_type().is_file()
                && e.path().extension().is_some_and(|x| x == "jsonl")
                && (!logs || e.path().parent().is_some_and(|d| d.ends_with("segments")))
        })
        .take(128)
        .any(|e| header_matches(e.path(), home, project, logs).unwrap_or(false))
}

fn header_matches(path: &Path, home: &Path, project: &Path, logs: bool) -> Option<bool> {
    check_directories(path, home).ok()?;
    let (file, _) = open_transcript(path).ok()?;
    let mut lines = BufReader::new(file.take(64 * 1024)).lines();
    if logs {
        let row: Value = serde_json::from_str(&lines.next()?.ok()?).ok()?;
        return Some(
            row["type"] == "session.config.loaded"
                && row["data"]["project_root"].as_str().map(Path::new) == Some(project),
        );
    }
    for line in lines.take(32) {
        let row: Value = serde_json::from_str(&line.ok()?).ok()?;
        if let Some(cwd) = row["cwd"].as_str() {
            return Some(Path::new(cwd) == project);
        }
    }
    None
}

#[cfg(test)]
mod tests {
    #[test]
    fn npm_suffix_includes_the_unsanitized_utf16_tail() {
        let path = format!("/{}书🚤", "abc/".repeat(51));
        assert_eq!(super::node_suffix(&path), "h9r1bb");
    }
}
