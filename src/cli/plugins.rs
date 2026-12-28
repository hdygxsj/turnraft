use anyhow::{ensure, Result};
use clap::{Args, Subcommand};
use serde_json::{json, Value};
use turnraft::skills::plugins;

#[derive(Args)]
pub struct Release {
    /// Plugin identifier, e.g. review-kit@1.0.0
    plugin: String,
    #[arg(long)]
    archived: bool,
}

#[derive(Subcommand)]
pub enum PluginCommand {
    List,
    Show(Release),
    /// Copy selected skill trees into a new immutable plugin version
    Pack {
        plugin: String,
        #[arg(required = true)]
        skills: Vec<String>,
        #[arg(long, default_value = "")]
        description: String,
        #[arg(long, default_value = "")]
        author: String,
        #[arg(long)]
        dry_run: bool,
    },
    /// Copy the entire package into an agent's skills folder
    Install(Target),
    Enable(Target),
    Disable(Target),
    Archive {
        plugin: String,
    },
    Restore {
        plugin: String,
    },
    /// Export a ZIP containing a local marketplace and plugin
    Export {
        #[command(flatten)]
        release: Release,
        output: std::path::PathBuf,
    },
}
#[derive(Args)]
pub struct Target {
    plugin: String,
    #[arg(long)]
    to: String,
    #[arg(long)]
    dry_run: bool,
}
fn id(plugin: &str) -> Result<(&str, &str)> {
    plugin
        .split_once('@')
        .ok_or_else(|| anyhow::anyhow!("Expected NAME@VERSION"))
}
fn request(plugin: &str, action: &str, archived: bool) -> Result<Value> {
    let (name, release) = id(plugin)?;
    Ok(json!({"name":name,"release":release,"action":action,"archived":archived}))
}
fn execute(mut req: Value, dry_run: bool) -> Result<Value> {
    let plan = plugins::run(&req)?;
    if dry_run {
        return Ok(json!({"dry_run":true,"plan":plan}));
    }
    req["version"] = plan["version"].clone();
    plugins::run(&req)
}
fn target(t: Target, action: &str) -> Result<Value> {
    let mut req = request(&t.plugin, action, false)?;
    req["to"] = json!(t.to);
    execute(req, t.dry_run)
}
pub fn run(cmd: PluginCommand) -> Result<()> {
    use PluginCommand::*;
    let result = match cmd {
        List => plugins::run(&json!({"action":"list"}))?,
        Show(r) => plugins::run(&request(&r.plugin, "show", r.archived)?)?,
        Pack {
            plugin,
            skills,
            description,
            author,
            dry_run,
        } => {
            let mut req = request(&plugin, "pack", false)?;
            let mut keys = vec![];
            for skill in skills {
                let (app, dir) = skill.split_once(':').unwrap_or_default();
                ensure!(!dir.is_empty(), "Expected AGENT:FOLDER");
                keys.push(json!({"app":app,"dir":dir}));
            }
            req["keys"] = json!(keys);
            req["description"] = json!(description);
            req["author"] = json!(author);
            execute(req, dry_run)?
        }
        Install(t) => target(t, "install")?,
        Enable(t) => target(t, "enable")?,
        Disable(t) => target(t, "disable")?,
        Archive { plugin } => execute(request(&plugin, "archive", false)?, false)?,
        Restore { plugin } => execute(request(&plugin, "restore", true)?, false)?,
        Export { release, output } => {
            let (name, version) = id(&release.plugin)?;
            plugins::export(name, version, release.archived, &output)?;
            json!({"path":output})
        }
    };
    println!("{}", serde_json::to_string_pretty(&result)?);
    Ok(())
}
