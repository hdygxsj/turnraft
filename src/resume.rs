//! Resolve an existing native conversation for an interactive handoff.
//! Both frontends submit only the key and a review token. No shell input,
//! paths, environment values or executable names come from the renderer.
use super::*;
use std::process::Command;

#[derive(Serialize)]
pub struct ResumeReview {
    pub project: PathBuf,
    pub storage: PathBuf,
    pub program: PathBuf,
    pub variable: &'static str,
    pub token: String,
}

fn valid_path(path: &Path) -> Result<()> {
    ensure!(
        path.is_absolute()
            && path
                .to_str()
                .is_some_and(|p| !p.chars().any(char::is_control)),
        "Invalid terminal path"
    );
    Ok(())
}

// Bind symlink targets and replacements without hashing an entire client
// binary or invalidating a review when an unrelated file enters a folder.
fn identity(path: &Path) -> Result<(PathBuf, u64, u64)> {
    let resolved = path.canonicalize()?;
    valid_path(&resolved)?;
    #[cfg(unix)]
    {
        use std::os::unix::fs::MetadataExt;
        let info = resolved.metadata()?;
        Ok((resolved, info.dev(), info.ino()))
    }
    #[cfg(not(unix))]
    Ok((resolved, 0, 0))
}

impl Library {
    pub fn review_resume(&self, key: &str) -> Result<ResumeReview> {
        Ok(self.resume_plan(key)?.0)
    }

    pub fn resume_command(&self, key: &str, token: &str) -> Result<Command> {
        let (review, command) = self.resume_plan(key)?;
        ensure!(
            review.token == token,
            "Resume review expired. Check the session again."
        );
        Ok(command)
    }

    fn resume_plan(&self, key: &str) -> Result<(ResumeReview, Command)> {
        let (app, id) = key.split_once(':').context("Invalid session key")?;
        ensure!(
            !id.is_empty()
                && !id.starts_with('-')
                && id
                    .bytes()
                    .all(|b| b.is_ascii_alphanumeric() || matches!(b, b'-' | b'_')),
            "Invalid session ID"
        );
        let (argument, variable) = match app {
            "codex" => ("resume", "CODEX_HOME"),
            "claude" => ("--resume", "CLAUDE_CONFIG_DIR"),
            "qoder-cli" => ("--resume", "QODER_CONFIG_DIR"),
            "opencode" => ("--session", "XDG_DATA_HOME"),
            _ => bail!("No supported launcher"),
        };
        let storage = self.session_home(app)?.to_owned();
        valid_path(&storage)?;
        let location = if app == "opencode" {
            self.native_opencode_data()?
                .context("OpenCode storage does not match the local CLI")?
        } else {
            storage.clone()
        };
        let (program, path) = teams::locate(app)?;
        valid_path(&program)?;
        let mut identity_matches = None;
        let (chat, version) = Scan::new(self).source_observed(key, true, |record, _| {
            if app == "codex" && identity_matches.is_none() {
                identity_matches =
                    Some(record["type"] == "session_meta" && record["payload"]["id"] == id);
            } else if matches!(app, "claude" | "qoder-cli")
                && record["isSidechain"] != true
                && matches!(record["type"].as_str(), Some("user" | "assistant"))
            {
                // A fork can retain an earlier session's history. Check the
                // latest explicit owner on the main thread, not its ancestors.
                if let Some(owner) = record["sessionId"].as_str() {
                    identity_matches = Some(owner == id);
                }
            }
        })?;
        ensure!(
            identity_matches.unwrap_or(app != "codex"),
            "Session ID does not match the native record"
        );
        let project = chat.project;
        ensure!(
            project.is_absolute() && project.parent().is_some() && project.is_dir(),
            "Project unavailable"
        );
        valid_path(&project)?;
        let mut review = ResumeReview {
            project,
            storage,
            program,
            variable,
            token: String::new(),
        };
        let executable = review.program.metadata()?;
        review.token = format!(
            "{:x}",
            Sha256::digest(serde_json::to_vec(&(
                "resume-v1",
                key,
                version,
                &review,
                identity(&review.project)?,
                identity(&review.storage)?,
                identity(&review.program)?,
                executable.len(),
                executable.modified()?,
                argument,
                &location
            ))?)
        );
        let mut command = Command::new(&review.program);
        command
            .current_dir(&review.project)
            .env(variable, location)
            .env("PATH", path)
            .args([argument, id]);
        if app == "opencode" {
            for name in locations::OPENCODE_OVERRIDES {
                command.env_remove(name);
            }
        }
        Ok((review, command))
    }
}
