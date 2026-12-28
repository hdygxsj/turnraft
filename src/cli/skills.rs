use anyhow::{ensure, Result};
use clap::Subcommand;
use turnraft::skills::{Operation, SkillKey, Skills};

#[derive(Subcommand)]
pub enum SkillCommand {
    /// Show installed and disabled skill folders
    List,
    /// Inspect the manifest, files and available destinations
    Show {
        skill: String,
        #[arg(long)]
        disabled: bool,
    },
    /// Copy AGENT:FOLDER to another agent without overwriting
    Copy {
        skill: String,
        #[arg(long)]
        to: String,
        #[arg(long)]
        disabled: bool,
        #[arg(long)]
        dry_run: bool,
    },
    /// Move a skill outside the active skills directory
    Disable {
        skill: String,
        #[arg(long)]
        dry_run: bool,
    },
    /// Put a disabled skill back into its original directory
    Enable {
        skill: String,
        #[arg(long)]
        dry_run: bool,
    },
}
pub fn run(cmd: SkillCommand, json: bool) -> Result<()> {
    let library = Skills::local()?;
    let (id, disabled, action, dry_run) = match cmd {
        SkillCommand::List => {
            let catalog = library.list();
            if json {
                println!("{}", serde_json::to_string(&catalog)?);
            } else {
                for s in catalog.items {
                    let status = if s.builtin {
                        "built-in"
                    } else if s.key.disabled {
                        "disabled"
                    } else {
                        "active"
                    };
                    println!(
                        "{}:{}  [{}]  {}",
                        s.key.app,
                        s.key.dir.escape_debug(),
                        status,
                        s.name.escape_debug()
                    );
                }
                for warning in catalog.warnings {
                    eprintln!("{}", warning.escape_debug());
                }
            }
            return Ok(());
        }
        SkillCommand::Show { skill, disabled } => (skill, disabled, None, true),
        SkillCommand::Copy {
            skill,
            to,
            disabled,
            dry_run,
        } => (skill, disabled, Some(Operation::Copy { to }), dry_run),
        SkillCommand::Enable { skill, dry_run } => (skill, true, Some(Operation::Enable), dry_run),
        SkillCommand::Disable { skill, dry_run } => {
            (skill, false, Some(Operation::Disable), dry_run)
        }
    };
    let (app, dir) = id.split_once(':').unwrap_or_default();
    ensure!(
        !dir.is_empty(),
        "Expected AGENT:FOLDER, see 'turnraft skills list'"
    );
    let key = SkillKey {
        app: app.into(),
        dir: dir.into(),
        disabled,
    };
    let p = library.preview(&key)?;
    if let Some(op) = action {
        let path = if dry_run {
            library.destination(&p.skill, &op)?
        } else {
            library.apply(&key, &op, &p.version)?
        };
        if json {
            println!(
                "{}",
                serde_json::json!({"operation":op,"dry_run":dry_run,"path":path,"files":p.files.len(),"bytes":p.bytes})
            );
        } else {
            println!(
                "{}{} files, {} bytes -> {}",
                if dry_run { "Dry run: " } else { "" },
                p.files.len(),
                p.bytes,
                path.to_string_lossy().escape_debug()
            );
        }
    } else if json {
        println!("{}", serde_json::to_string(&p)?);
    } else {
        println!(
            "{}\n{} files, {} bytes\nTargets: {}",
            p.skill.path.to_string_lossy().escape_debug(),
            p.files.len(),
            p.bytes,
            p.targets.join(", ")
        );
        for line in p.markdown.lines() {
            println!(
                "{}",
                line.replace(|c: char| c.is_control() && c != '\t', "�")
            );
        }
    }
    Ok(())
}
