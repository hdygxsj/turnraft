//! Resolve an existing native conversation for an interactive handoff.
//! Both frontends submit only the key and a review token. No shell input,
//! paths, environment values or executable names come from the renderer.
use super::*;
use crate::config::opencode_review::Review;
use std::process::Command;

#[derive(Serialize)]
pub struct ResumeReview {
    pub project: PathBuf,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub project_folder: Option<ProjectFolder>,
    pub storage: PathBuf,
    pub program: PathBuf,
    pub variable: &'static str,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub codex: Option<CodexResume>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub opencode: Option<OpenCodeResume>,
    pub token: String,
}

#[derive(Serialize)]
pub struct OpenCodeResume {
    pub format: &'static str,
    pub session_model: Option<ModelHint>,
    pub recorded_model: Option<ModelHint>,
    pub default_model: Option<ModelHint>,
    pub check_model: bool,
}

fn opencode_plan(storage: &Path, id: &str) -> Result<(PathBuf, String, Option<OpenCodeResume>)> {
    let source = stores::opencode::resume_source(storage, id)?;
    let project = &source.chat.project;
    ensure!(
        project.is_absolute() && project.is_dir(),
        "Project unavailable"
    );
    let settings = Review::capture(&project.canonicalize()?, source.v2).map_err(|_| {
        anyhow::anyhow!("Cannot verify OpenCode settings. Check the local configuration.")
    })?;
    let hint = |raw: &str, field: &str| {
        let value = serde_json::from_str::<Value>(raw).ok()?;
        settings.model_hint(value["providerID"].as_str()?, value[field].as_str()?)
    };
    let session_model = source.pinned.as_deref().and_then(|s| hint(s, "id"));
    let recorded_model = source
        .recorded
        .as_deref()
        .and_then(|s| hint(s, if source.v2 { "id" } else { "modelID" }));
    let default_model = settings.default_hint();
    // A v1 placeholder or unreadable override must never be labelled with
    // the configured default. The native client decides where to send.
    let check_model = if source.pinned.is_some() {
        session_model.is_none()
    } else {
        recorded_model.is_none() && (!source.v2 || default_model.is_none())
    };
    let version = format!(
        "{:x}",
        Sha256::digest(serde_json::to_vec(&(
            source.chat.content_version()?,
            source.project_id,
            source.pinned,
            source.recorded,
            settings.stamp
        ))?)
    );
    Ok((
        source.chat.project,
        version,
        Some(OpenCodeResume {
            format: if source.v2 { "v2" } else { "v1" },
            session_model,
            recorded_model,
            default_model,
            check_model,
        }),
    ))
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
        self.review_resume_with_profile(key, None)
    }

    pub fn review_resume_with_profile(
        &self,
        key: &str,
        profile: Option<&str>,
    ) -> Result<ResumeReview> {
        Ok(self.resume_plan(key, profile)?.0)
    }

    pub fn resume_command(&self, key: &str, token: &str) -> Result<Command> {
        self.resume_with_profile(key, token, None)
    }

    pub fn resume_with_profile(
        &self,
        key: &str,
        token: &str,
        profile: Option<&str>,
    ) -> Result<Command> {
        let (review, command) = self.resume_plan(key, profile)?;
        ensure!(
            review.token == token,
            "Resume review expired. Check the session again."
        );
        Ok(command)
    }

    fn resume_plan(&self, key: &str, profile: Option<&str>) -> Result<(ResumeReview, Command)> {
        let (app, id) = key.split_once(':').context("Invalid session key")?;
        ensure!(
            profile.is_none() || app == "codex",
            "Only Codex supports --profile on resume"
        );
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
        let mut scan = Scan::new(self);
        let mut recorded_provider = None;
        let (project, version, opencode) = if app == "opencode" {
            opencode_plan(&storage, id)?
        } else {
            let mut identity_matches = None;
            let (chat, version) = scan.source_observed(key, true, |record, _| {
                if app == "codex" && identity_matches.is_none() {
                    identity_matches =
                        Some(record["type"] == "session_meta" && record["payload"]["id"] == id);
                    recorded_provider = record["payload"]["model_provider"]
                        .as_str()
                        .map(str::to_owned);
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
            (chat.project, version, None)
        };
        ensure!(
            project.is_absolute() && project.parent().is_some() && project.is_dir(),
            "Project unavailable"
        );
        valid_path(&project)?;
        let (codex, version) = if app == "codex" {
            let (route, stamp) = config::codex_terminal::capture(
                &storage,
                Some(&project),
                recorded_provider.as_deref(),
                profile,
            )?;
            (Some(route), format!("{version}:{stamp}"))
        } else {
            (None, version)
        };
        let mut review = ResumeReview {
            project_folder: scan.project_folder(key, &project),
            project,
            storage,
            program,
            variable,
            codex,
            opencode,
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
        if let Some(name) = review.codex.as_ref().and_then(|c| c.profile.as_deref()) {
            command.args(["--profile", name]);
        }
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
