//! Use saved profiles only. Never accept an API key on the command line.
use anyhow::{Context, Result};
use clap::Subcommand;
use turnraft::config::{Config, OpenCodeFormat};

#[derive(Subcommand)]
pub enum ApiCommand {
    /// Show saved profile IDs and recovery status without API keys
    Status { agent: String },
    /// Preview switching to a saved provider. Pass the preview version to apply.
    Switch {
        agent: String,
        profile: String,
        /// OpenCode provider format. Use v2 for 2.6.7 or v1 for 1.3.3
        #[arg(long, value_enum)]
        format: Option<OpenCodeFormat>,
        #[arg(long)]
        version: Option<String>,
        /// Include affected Codex project paths in the preview
        #[arg(long, conflicts_with = "version")]
        projects: bool,
    },
    /// Preview restoring the original settings. Pass the preview version to apply.
    Restore {
        agent: String,
        /// Restore only API fields after unrelated external edits
        #[arg(long)]
        keep_edits: bool,
        #[arg(long)]
        version: Option<String>,
        /// Include affected Codex project paths in the preview
        #[arg(long, conflicts_with = "version")]
        projects: bool,
    },
}

pub fn run(cmd: ApiCommand, json: bool) -> Result<()> {
    let (plan, applied, projects) = match cmd {
        ApiCommand::Status { agent } => {
            let output = Config::local(agent)?.status()?;
            println!(
                "{}",
                if json {
                    serde_json::to_string(&output)?
                } else {
                    serde_json::to_string_pretty(&output)?
                }
            );
            return Ok(());
        }
        ApiCommand::Switch {
            agent,
            profile,
            format,
            version,
            projects,
        } => {
            let applied = version.is_some();
            let auto = agent == "opencode" && format.is_none();
            let config = Config::local(agent)?;
            let format = if auto {
                Some(config.status()?.opencode_format.context(
                    "Cannot determine OpenCode format. Specify --format v1 or --format v2.",
                )?)
            } else {
                format
            };
            (
                config.change_with_format(Some(profile), version, format)?,
                applied,
                projects,
            )
        }
        ApiCommand::Restore {
            agent,
            keep_edits,
            version,
            projects,
        } => {
            let applied = version.is_some();
            let config = Config::local(agent)?;
            (
                if keep_edits {
                    config.restore_api(version)?
                } else {
                    config.change(None, version)?
                },
                applied,
                projects,
            )
        }
    };
    let mut output = serde_json::to_value(plan)?;
    super::scope_history(&mut output, projects);
    output["applied"] = applied.into();
    if json {
        println!("{}", serde_json::to_string(&output)?);
    } else {
        println!("{}", serde_json::to_string_pretty(&output)?);
        if !applied {
            println!(
                "Preview only. Review the settings, then repeat with --version {}",
                output["version"].as_str().unwrap_or_default()
            );
        } else {
            println!("Settings saved. Restart your client to load them.");
        }
    }
    Ok(())
}
