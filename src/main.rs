use anyhow::{ensure, Result};
use clap::{Parser, Subcommand};
use turnraft::Library;

#[derive(Parser)]
#[command(
    version,
    about,
    after_help = "Agents: claude, codex, qoder-cli, new-qoder, opencode, trae (source), cursor (source)."
)]
struct Args {
    #[command(subcommand)]
    command: Command,
    /// Emit machine-readable JSON
    #[arg(long, global = true)]
    json: bool,
}
#[derive(Subcommand)]
enum Command {
    /// Print the embedded standard API price table as JSON
    Prices,
    /// Report local daily token counters and estimated USD costs
    Usage,
    /// List sessions by most recent edit
    List {
        /// Restrict the list to an exact project folder
        #[arg(long)]
        project: Option<std::path::PathBuf>,
        /// Restrict the list to projects directly below a workspace
        #[arg(long)]
        workspace: Option<std::path::PathBuf>,
        #[arg(long)]
        agent: Option<String>,
    },
    /// Review the messages and available destinations
    Preview { session: String },
    /// Copy each eligible conversation in a single project to a separate session
    MigrateProject {
        project: std::path::PathBuf,
        /// Source agent. Omit to consider all agents in this project.
        #[arg(long)]
        from: Option<String>,
        #[arg(long)]
        to: String,
        #[arg(long)]
        dry_run: bool,
    },
    /// Create a new session without changing the source
    Migrate {
        session: String,
        #[arg(long)]
        to: String,
        #[arg(long)]
        dry_run: bool,
    },
}

fn main() -> Result<()> {
    let args = Args::parse();
    let lib = Library::local()?;
    if let Command::Preview { session } | Command::Migrate { session, .. } = &args.command {
        if session.starts_with("trae:") || session.starts_with("cursor:") {
            eprintln!("Local snapshot only. Some messages may be missing.");
        }
    }
    match args.command {
        Command::Prices => print!("{}", include_str!("../pricing.json")),
        Command::Usage => {
            let u = lib.usage();
            if args.json {
                println!("{}", serde_json::to_string(&u)?)
            } else {
                println!("{} tokens ({} unreadable sources)", u.total, u.unreadable);
                if let Some(usd) = u.cost_usd {
                    println!("Estimated API cost (priced usage): USD {usd:.9}");
                }
                if u.unpriced_tokens > 0 {
                    println!("Unpriced: {} tokens", u.unpriced_tokens)
                }
            }
        }
        Command::List {
            project,
            workspace,
            agent,
        } => {
            let mut c = lib.list();
            c.sessions.retain(|s| {
                project.as_ref().is_none_or(|p| p == &s.project)
                    && workspace
                        .as_deref()
                        .is_none_or(|p| Some(p) == s.project.parent())
                    && agent.as_deref().is_none_or(|a| a == s.app)
            });
            if args.json {
                println!("{}", serde_json::to_string(&c)?);
            } else {
                for s in c.sessions {
                    println!(
                        "{}  {}  {}",
                        s.key.escape_debug(),
                        s.project.to_string_lossy().escape_debug(),
                        s.title.escape_debug()
                    );
                }
                if c.unreadable > 0 {
                    eprintln!("{} inaccessible entries", c.unreadable);
                }
            }
        }
        Command::Preview { session } => {
            let p = lib.preview(&session)?;
            if args.json {
                println!("{}", serde_json::to_string(&p)?);
            } else {
                println!(
                    "Project: {}\nTargets: {:?}",
                    p.chat.project.to_string_lossy().escape_debug(),
                    p.targets
                );
                if let Some(code) = p.blocked {
                    println!("Unavailable: {code}");
                }
                for m in &p.chat.messages {
                    println!("{:?}  {}", m.role, m.text.escape_debug());
                }
                println!("Skipped: {:?}", p.chat.skipped);
            }
        }
        Command::MigrateProject {
            project,
            from,
            to,
            dry_run,
        } => {
            let keys = lib
                .list()
                .sessions
                .into_iter()
                .filter(|r| r.project == project && from.as_ref().is_none_or(|a| a == r.app))
                .map(|r| r.key)
                .collect::<Vec<_>>();
            let plan = lib.preview_project(&project, &keys)?;
            let mut ready = vec![];
            let mut skipped = vec![];
            for item in &plan {
                if item.targets.contains(&to.as_str()) {
                    ready.push(turnraft::Selection {
                        key: item.key.clone(),
                        version: item.version.clone(),
                    });
                } else {
                    skipped.push(&item.key);
                }
            }
            if !args.json {
                for item in &plan {
                    let status = if item.targets.contains(&to.as_str()) {
                        "ready"
                    } else {
                        item.issue.as_deref().unwrap_or("skipped")
                    };
                    println!(
                        "{}  {} messages  {}  {:?}",
                        item.key.escape_debug(),
                        item.count,
                        status.escape_debug(),
                        item.skipped
                    );
                }
                println!("{} eligible, {} skipped", ready.len(), skipped.len());
            }
            if dry_run {
                if args.json {
                    println!(
                        "{}",
                        serde_json::json!({"project":project,"to":to,"items":plan,"ready":ready.len(),"skipped":skipped})
                    );
                }
                return Ok(());
            }
            ensure!(
                !ready.is_empty(),
                "No eligible sessions for this project and destination"
            );
            let results = lib.migrate_project(&project, &to, &ready)?;
            if args.json {
                println!(
                    "{}",
                    serde_json::json!({"results":results,"skipped":skipped})
                );
            } else {
                for r in &results {
                    if let Some(receipt) = &r.receipt {
                        println!(
                            "{} -> {}  {}",
                            r.key.escape_debug(),
                            receipt.id,
                            receipt.resume
                        );
                    }
                    if let Some(error) = &r.error {
                        eprintln!("Failed {}  {}", r.key.escape_debug(), error.escape_debug());
                    }
                }
            }
            ensure!(
                results.iter().all(|r| r.error.is_none()),
                "Some sessions failed. Check results before retrying."
            );
        }
        Command::Migrate {
            session,
            to,
            dry_run,
        } => {
            let plan = lib.preview(&session)?;
            ensure!(
                plan.targets.contains(&to.as_str()),
                "Destination unavailable ({})",
                plan.blocked.unwrap_or("unsupported destination")
            );
            if dry_run {
                if args.json {
                    println!("{}", serde_json::to_string(&plan)?);
                } else {
                    println!(
                        "Dry run: {} messages to {}. Skipped: {:?}",
                        plan.chat.messages.len(),
                        to,
                        plan.chat.skipped
                    );
                }
            } else {
                if !args.json {
                    eprintln!("Skipped: {:?}", plan.chat.skipped);
                }
                let r = lib.migrate(&session, &to, &plan.version)?;
                if args.json {
                    println!("{}", serde_json::to_string(&r)?);
                } else {
                    println!(
                        "Created {} messages in {}\nProject: {}\n{}",
                        r.count,
                        r.path.to_string_lossy().escape_debug(),
                        r.project.to_string_lossy().escape_debug(),
                        if r.resume.is_empty() {
                            "Open the destination app and select the project.".to_string()
                        } else {
                            r.resume
                        }
                    );
                }
            }
        }
    }
    Ok(())
}
