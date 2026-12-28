//! Operate on the same known settings paths and retention plans as the desktop.
use anyhow::{ensure, Result};
use clap::{Args, Subcommand};
use serde_json::json;
use std::path::PathBuf;

#[derive(Args)]
pub struct Scope {
    agent: String,
    #[arg(long,default_value="api",value_parser=["api","mcp","rules","notes"])]
    kind: String,
    /// Absolute path to a project in the local session catalog
    #[arg(long)]
    project: Option<PathBuf>,
    /// Cursor project rule or OpenCode MCP file identifier
    #[arg(long)]
    file: Option<String>,
}

#[derive(Subcommand)]
pub enum BackupCommand {
    /// List snapshots and their sizes without showing settings values
    List(Scope),
    /// Save a manual snapshot, excluded from cleanup
    Create(Scope),
    /// Preview a full file restore. A confirmed restore saves the current file first.
    Restore {
        #[command(flatten)]
        scope: Scope,
        id: String,
        /// Include affected Codex project paths in the preview
        #[arg(long, conflicts_with = "version")]
        projects: bool,
        #[arg(long)]
        version: Option<String>,
    },
    /// Preview cleanup. Pass the preview version to permanently remove candidates.
    Clean {
        #[command(flatten)]
        scope: Scope,
        #[arg(long, value_parser=["duplicates","older-30","older-90"])]
        policy: String,
        #[arg(long)]
        version: Option<String>,
        /// On confirmation, only delete these previewed snapshot IDs. Repeatable.
        #[arg(long, requires = "version")]
        only: Vec<String>,
    },
}

pub fn run(command: BackupCommand, json: bool) -> Result<()> {
    let projects = matches!(&command, BackupCommand::Restore { projects: true, .. });
    let (scope, mut request) = match command {
        BackupCommand::List(scope) => (scope, json!({"op":"backups"})),
        BackupCommand::Create(scope) => (scope, json!({"op":"snapshot"})),
        BackupCommand::Restore {
            scope, id, version, ..
        } => (scope, json!({"op":"restore","id":id,"version":version})),
        BackupCommand::Clean {
            scope,
            policy,
            version,
            only,
        } => {
            let ids = (!only.is_empty()).then_some(only);
            (
                scope,
                json!({"op":"clean_backups","policy":policy,"version":version,"ids":ids}),
            )
        }
    };
    ensure!(
        scope.project.is_none() || scope.kind != "api",
        "API profiles are user-scoped"
    );
    ensure!(
        scope.file.is_none()
            || (scope.agent == "opencode" && scope.kind == "mcp")
            || (scope.agent == "cursor" && scope.kind == "rules" && scope.project.is_some()),
        "Choose a project Cursor rule or an OpenCode MCP file"
    );
    request["kind"] = json!(scope.kind);
    request["app"] = json!(scope.agent);
    request["project"] = json!(scope.project);
    request["file"] = json!(scope.file);
    let mut output = turnraft::config::vault::run_local(&request)?;
    super::scope_history(&mut output, projects);
    let confirmed = request["version"].is_string();
    if output["version"].is_string() {
        output["applied"] = json!(confirmed);
    }
    if json {
        println!("{}", serde_json::to_string(&output)?);
    } else {
        println!("{}", serde_json::to_string_pretty(&output)?);
        if let Some(token) = output["version"].as_str() {
            if !confirmed
                && (output["changed"] == true
                    || output["items"].as_array().is_some_and(|xs| !xs.is_empty()))
            {
                println!("Preview only. Review before repeating with --version {token}");
            }
        }
    }
    ensure!(
        output["failed"].as_array().is_none_or(|xs| xs.is_empty()),
        "Some snapshots were not removed. Review the report and preview again."
    );
    Ok(())
}
