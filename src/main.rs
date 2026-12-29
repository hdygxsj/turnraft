#[path = "cli/api.rs"]
mod api_cli;
#[path = "cli/backups.rs"]
mod backups_cli;
#[path = "cli/demo.rs"]
mod demo_cli;
#[path = "cli/plugins.rs"]
mod plugin_cli;
#[path = "cli/project.rs"]
mod project_cli;
#[path = "cli/skills.rs"]
mod skill_cli;
#[path = "cli/teams.rs"]
mod team_cli;
use anyhow::{ensure, Result};
use clap::{Parser, Subcommand};
use turnraft::{Detail, Library, Preservation, Skipped, ToolIdChange, ToolIssue};

fn copy_destination(
    lib: &mut Library,
    to: &str,
    profile: Option<&str>,
    json: bool,
) -> Result<Option<turnraft::CodexCopyTarget>> {
    let route = lib.prepare_copy(to, profile)?;
    if let Some(route) = route.filter(|_| !json) {
        let profile = route
            .profile
            .as_ref()
            .map(|p| format!("{p}.config.toml"))
            .unwrap_or_else(|| "config.toml".into());
        println!("Codex provider: {} ({profile})", route.provider);
    }
    Ok(route.cloned())
}

fn messages(n: usize) -> String {
    if n == 1 {
        "1 message".into()
    } else {
        format!("{n} messages")
    }
}

fn counts(items: &[(usize, &str, &str)]) -> String {
    items
        .iter()
        .filter(|(n, _, _)| *n > 0)
        .map(|(n, one, many)| format!("{n} {}", if *n == 1 { one } else { many }))
        .collect::<Vec<_>>()
        .join(", ")
}

fn describe_gain(review: &turnraft::CopyReview) {
    if let Some(gain) = &review.gain {
        let extra = counts(&[
            (gain.native_pairs, "native tool pair", "native tool pairs"),
            (gain.images, "image", "images"),
        ]);
        println!("  A new copy would also preserve {extra} compared with the previous copy.");
    }
}

fn tool_reason(reason: turnraft::ToolReason) -> &'static str {
    use turnraft::ToolReason::*;
    match reason {
        MissingId => "missing ID",
        MismatchedType => "call and result types differ",
        DuplicateId => "duplicate ID",
        MissingCall => "missing call",
        MissingResult => "missing result",
        InvalidId => "unsupported ID",
        InvalidName => "unsupported tool name",
        InvalidArguments => "arguments are not a JSON object",
        Reversed => "result before call",
        OutsideTurn => "call before first prompt",
        DifferentTurns => "call and result in different turns",
        Interrupted => "interrupted tool batch",
    }
}

fn tool_details<R: Copy>(
    groups: &std::collections::BTreeMap<R, ToolIssue>,
    label: impl Fn(R) -> &'static str,
) -> String {
    groups
        .iter()
        .map(|(&reason, issue)| {
            format!(
                "{} ({}, first record #{})",
                label(reason),
                issue.count,
                issue.first_index + 1
            )
        })
        .collect::<Vec<_>>()
        .join(", ")
}

fn describe(report: &Preservation) -> String {
    let reasons = tool_details(&report.tool_text_reasons, tool_reason);
    let changes = tool_details(&report.tool_id_changes, |reason| match reason {
        ToolIdChange::Reused => "ID reused across turns",
        ToolIdChange::NonPortable => "non-portable ID",
    });
    let failures = tool_details(&report.tool_failures, |kind| match kind {
        turnraft::ToolFailure::Flag => "native error status",
        turnraft::ToolFailure::CodexMarker => "Codex error label",
        turnraft::ToolFailure::HistoryText => "error as history text",
    });
    let projections = tool_details(&report.structured_results, |kind| {
        use turnraft::ToolResultKind::*;
        match kind {
            Mcp => "MCP results",
            ToolReference => "tool references",
            ToolSearch => "tool search",
            WebSearch => "search titles and links",
            WebFetch => "web fetch",
            CodeExecution => "execution output",
        }
    });
    let kept = counts(&[
        (report.native_pairs, "native tool pair", "native tool pairs"),
        (
            report.tool_text,
            "tool record as text",
            "tool records as text",
        ),
        (report.summaries, "summary", "summaries"),
        (report.images, "image", "images"),
        (
            report.references,
            "attachment reference",
            "attachment references",
        ),
    ]);
    let attached = counts(&[(report.tool_attachments, "tool image", "tool images")]);
    let excluded = counts(&[(report.excluded_images, "image", "images")]);
    let omitted = counts(&[(report.omitted_images, "image", "images")]);
    [
        (!kept.is_empty()).then(|| format!("Preserved: {kept}")),
        (!failures.is_empty()).then(|| format!("Historical tool failures: {failures}")),
        (!changes.is_empty()).then(|| format!("Native pairs with new IDs in the copy: {changes}")),
        (!reasons.is_empty()).then(|| format!("Tool records as text: {reasons}")),
        (!projections.is_empty())
            .then(|| format!("Readable fields within these results: {projections}")),
        (report.resume_limited_images>0).then(||format!("Claude Code may omit images from failed tool results on resume ({} stored locally).", report.resume_limited_images)),
        (!attached.is_empty())
            .then(|| format!("Stored after result text as attachments: {attached}")),
        (report.hidden_records > 0).then(|| format!("Records withheld: {}", report.hidden_records)),
        (!excluded.is_empty()).then(|| format!("Excluded by selection: {excluded}")),
        (!omitted.is_empty()).then(|| format!("Unsupported by target: {omitted}")),
    ]
    .into_iter()
    .flatten()
    .collect::<Vec<_>>()
    .join(". ")
}

fn print_messages(messages: &[turnraft::Message]) {
    for m in messages {
        let label = match &m.detail {
            Some(Detail::Call { id, name }) => format!("Tool {name} [{id}]"),
            Some(Detail::Result { id, error, .. }) => {
                format!("Tool {} [{id}]", if *error { "error" } else { "result" })
            }
            Some(Detail::Image { .. }) => "Embedded image".into(),
            Some(Detail::Attachment) => "Attachment reference".into(),
            Some(Detail::Summary) => "Reasoning summary".into(),
            None => format!("{:?}", m.role),
        };
        println!("{}  {}", label.escape_debug(), m.text.escape_debug());
    }
}

fn print_copy_check(number: usize, check: &turnraft::CopyCheck) {
    use turnraft::CopyStatus::*;
    let label = match check.status {
        Match => "Matches the saved copy",
        Extended => "Copy intact with additional records",
        Changed => "Copied records differ",
        Shorter => "Fewer records than the saved copy",
        NoReceipt => "No matching local receipt",
        Unavailable => "Could not read the session or receipt",
    };
    println!("#{number}  {label}");
    let line = |name: &str, row: turnraft::CopyCounts| {
        println!(
            "  {name}: {} records ({} messages, {} calls, {} results), {} images",
            row.records, row.messages, row.calls, row.results, row.images
        );
    };
    if let Some(saved) = check.saved {
        line("Saved", saved);
    }
    if let Some(added) = check.added {
        line("Added", added);
    } else if let Some(current) = check.current.filter(|_| check.status != Match) {
        line("Current", current);
    }
    if !check.differences.is_empty() {
        println!("  Differences: {}", check.differences.join(", "));
    }
    if check.legacy {
        println!("  Confirmed using the original version link.");
    }
}

fn skipped_records(skipped: &Skipped) -> Option<String> {
    let records = counts(&[
        (skipped.tools, "tool record", "tool records"),
        (skipped.reasoning, "reasoning record", "reasoning records"),
        (skipped.other, "other record", "other records"),
    ]);
    (!records.is_empty()).then(|| format!("Skipped: {records}"))
}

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
enum Pets {
    List,
    CheckGameplay { path: std::path::PathBuf },
    Check { path: std::path::PathBuf },
    Import { path: std::path::PathBuf },
    Kit { directory: std::path::PathBuf },
}
#[derive(Subcommand)]
enum Command {
    /// Check session storage and collaboration CLI discovery without opening chats
    Doctor,
    /// Copy and verify an offline example in a disposable library
    Demo(demo_cli::DemoArgs),
    /// Locate local MCP commands without running them or connecting to servers
    McpCheck {
        #[arg(value_parser=["codex","claude","cursor","opencode"])]
        agent: String,
        /// Check the project configuration instead of user settings
        #[arg(long)]
        project: Option<std::path::PathBuf>,
        /// Select a known OpenCode file by the identifier from --files
        #[arg(long)]
        file: Option<String>,
        /// List OpenCode file identifiers, layouts and server counts
        #[arg(long,conflicts_with_all=["file","strict"])]
        files: bool,
        /// Return a nonzero exit code for unresolved commands
        #[arg(long)]
        strict: bool,
    },
    /// Review, switch or restore saved API profiles
    #[command(subcommand)]
    Api(api_cli::ApiCommand),
    /// Inspect, create, restore and clean up local settings snapshots
    #[command(subcommand)]
    Backups(backups_cli::BackupCommand),
    /// Coordinate local agent CLIs in a shared workspace
    #[command(subcommand)]
    Teams(team_cli::TeamCommand),
    /// Check and import local desktop pets or export the maker skill
    #[command(subcommand)]
    Pets(Pets),
    /// Search normalized messages and tool records
    Search {
        query: String,
        /// Search only the selected agent
        #[arg(long)]
        agent: Option<String>,
        /// Search only an exact, absolute project path
        #[arg(long)]
        project: Option<std::path::PathBuf>,
        /// Filter matching records before pagination
        #[arg(long, value_enum)]
        kind: Option<turnraft::desk::SearchKind>,
        /// One-based result page
        #[arg(long, default_value_t = 1)]
        page: usize,
        /// Records per page (1 to 500)
        #[arg(long, default_value_t = 500)]
        page_size: usize,
        /// Fail if the ordered results differ from a previous search
        #[arg(long)]
        snapshot: Option<String>,
    },
    /// List local Skill and MCP hits by session as JSON
    Activity {
        /// Filter hits using verified Turnraft copy receipts
        #[arg(long, value_enum, default_value = "all")]
        history: turnraft::ActivityHistory,
    },
    /// Report session file sizes and matching transcripts
    Storage,
    /// Print a masked conversation to standard output
    Export {
        session: String,
        #[arg(long, default_value = "md")]
        format: String,
        #[arg(long)]
        unmasked: bool,
        /// Only records appended after an intact, verified copy
        #[arg(long)]
        added_only: bool,
        /// Hide a full-chat record number and any linked tool records. Repeatable.
        #[arg(long, requires = "source_version", conflicts_with = "unmasked")]
        hide_record: Vec<usize>,
        /// Bind record positions to source_version from the masked dry run
        #[arg(long)]
        source_version: Option<String>,
        /// Print masked records as JSON for local review. May contain private text.
        #[arg(long,value_name="TOKEN",conflicts_with_all=["unmasked","dry_run","output","review"])]
        inspect_records: Option<String>,
        /// Review counts, positions, byte size and a confirmation token. No transcript.
        #[arg(long, conflicts_with_all=["output","review"])]
        dry_run: bool,
        /// Create a new private file with a matching extension. Requires --review.
        #[arg(long, requires = "review")]
        output: Option<std::path::PathBuf>,
        /// Confirm the exact --dry-run review for this source, format and masking mode
        #[arg(long, requires = "output")]
        review: Option<String>,
    },

    /// Create, export and manage versioned multi-skill plugins
    #[command(subcommand)]
    Plugins(plugin_cli::PluginCommand),
    /// Manage local SKILL.md packages
    #[command(subcommand)]
    Skills(skill_cli::SkillCommand),
    /// Print the embedded standard API price table as JSON
    Prices,
    /// Report local daily token counters and estimated USD costs
    Usage {
        /// Split daily usage by local session ID and log source, and return JSON
        #[arg(long)]
        by_session: bool,
    },
    /// Compare destination sessions with their local copy receipts without modifying them
    CopyCheck {
        /// Destination session keys in report order, for example codex:UUID
        #[arg(required = true)]
        sessions: Vec<String>,
        /// Exit with an error if any copied history cannot be confirmed intact
        #[arg(long)]
        require_intact: bool,
    },
    /// Review a native terminal session. Only --review launches the interactive client
    Resume {
        session: String,
        /// Use an existing CODEX_HOME/<NAME>.config.toml for this launch only
        #[arg(long, value_name = "NAME")]
        profile: Option<String>,
        /// Confirm the current session, project, storage, CLI and reviewed settings
        #[arg(long, value_name = "TOKEN", conflicts_with = "json")]
        review: Option<String>,
    },
    /// Check local threads against the installed Codex CLI's indexed list
    CodexCheck {
        /// One or more session keys (codex:UUID)
        #[arg(required_unless_present = "project")]
        sessions: Vec<String>,
        /// Check all local Codex sessions in one exact project folder
        #[arg(long, conflicts_with = "sessions")]
        project: Option<std::path::PathBuf>,
        /// Ask Codex to read missing metadata, then check the list again
        #[arg(long)]
        refresh: bool,
    },
    /// List sessions by most recent edit
    List {
        /// Show scan issues by agent without printing paths, session IDs or titles
        #[arg(long, conflicts_with_all = ["project", "workspace"])]
        issues_only: bool,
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
    Preview {
        session: String,
        /// Show only records added after copying. Includes unmasked text.
        #[arg(long)]
        added_only: bool,
    },
    /// Inspect one embedded image by its position in the conversation
    InspectImage {
        session: String,
        /// Image number starting at 1, including tool images
        number: usize,
        /// Exact version returned by preview --json
        #[arg(long)]
        source_version: String,
        /// Show how this agent format would store the image
        #[arg(long)]
        to: Option<String>,
        /// Include the unmasked, static PNG preview in JSON
        #[arg(long, requires = "json")]
        include_preview: bool,
    },
    /// Copy each eligible conversation in a single project to a separate session
    #[command(name = "copy-project", alias = "migrate-project")]
    MigrateProject(project_cli::ProjectArgs),
    /// Create a new session without changing the source
    #[command(name = "copy", alias = "migrate")]
    Migrate {
        session: String,
        #[arg(long)]
        to: String,
        /// Use NAME.config.toml for this Codex copy without changing config.toml
        #[arg(long)]
        profile: Option<String>,
        #[arg(long)]
        dry_run: bool,
        /// Skip a previously copied version or an unchanged return to its origin
        #[arg(long)]
        if_new: bool,
        /// Skip the entire session if local checks find possible credentials
        #[arg(long)]
        skip_sensitive: bool,
        /// Withhold matching records, linked tools and all images in a flagged chat
        #[arg(long, conflicts_with_all=["skip_sensitive","exclude_all_images","exclude_image","include_messages"])]
        hide_sensitive: bool,
        /// Leave every embedded user and tool image out of this copy
        #[arg(long, conflicts_with = "exclude_image")]
        exclude_all_images: bool,
        /// Omit specific embedded images (1-based, comma-separated). Write with --review.
        #[arg(long, value_delimiter = ',')]
        exclude_image: Vec<usize>,
        /// Include the original transcript in JSON dry runs. May expose secrets.
        #[arg(long,requires_all=["dry_run","json"])]
        include_messages: bool,
        /// Confirm the specific source and destination reviewed with --dry-run --json
        #[arg(long, conflicts_with = "dry_run")]
        review: Option<String>,
    },
}

fn main() -> Result<()> {
    let args = Args::parse();
    let mut lib = Library::local()?;
    if let Command::Preview { session, .. } | Command::Migrate { session, .. } = &args.command {
        if session.starts_with("trae:") || session.starts_with("cursor:") {
            eprintln!("Local snapshot only. Some messages may be missing.");
        }
    }
    match args.command {
        Command::CopyCheck {
            sessions,
            require_intact,
        } => {
            let checks = lib.check_copies(&sessions)?;
            if args.json {
                println!("{}", serde_json::to_string(&checks)?);
            } else {
                for (i, check) in checks.iter().enumerate() {
                    print_copy_check(i + 1, check);
                }
            }
            if require_intact {
                ensure!(
                    checks.iter().all(|c| matches!(
                        c.status,
                        turnraft::CopyStatus::Match | turnraft::CopyStatus::Extended
                    )),
                    "Could not confirm every copy. No session was modified."
                );
            }
        }
        Command::Resume {
            session,
            review,
            profile,
        } => {
            if let Some(token) = review {
                let mut client = lib.resume_with_profile(&session, &token, profile.as_deref())?;
                #[cfg(unix)]
                {
                    use std::os::unix::process::CommandExt;
                    return Err(client.exec().into());
                }
                #[cfg(not(unix))]
                ensure!(client.status()?.success(), "Native client failed");
            } else {
                let plan = lib.review_resume_with_profile(&session, profile.as_deref())?;
                if args.json {
                    println!("{}", serde_json::to_string(&plan)?);
                } else {
                    println!("Project: {}", plan.project.display());
                    println!("Storage: {}", plan.storage.display());
                    println!("Client: {}", plan.program.display());
                    if let Some(route) = &plan.codex {
                        if !route.profiles.is_empty() {
                            println!("Available Codex profiles: {}", route.profiles.join(", "));
                            println!(
                                "Selected: {}",
                                route.profile.as_deref().unwrap_or("config.toml")
                            );
                        }
                        for (label, provider, origin) in [
                            (
                                "Session provider",
                                &route.recorded_provider,
                                &route.recorded_origin,
                            ),
                            (
                                "Configured default",
                                &route.configured_provider,
                                &route.configured_origin,
                            ),
                        ] {
                            println!(
                                "{label}: {} (configured origin: {})",
                                provider.as_deref().unwrap_or("unknown"),
                                origin.as_deref().unwrap_or("unknown")
                            );
                        }
                        if route.provider_missing {
                            println!("Session provider absent from the reviewed files. Select a matching --profile or restore its settings.");
                        } else if route.recorded_provider.is_some()
                            && route.recorded_provider != route.configured_provider
                        {
                            println!("This session can keep its original provider after a default switch.");
                        }
                        if route.project_config {
                            println!("Project settings found. Check their effect in Codex.");
                        }
                    }
                    if let Some(route) = &plan.opencode {
                        for (label, hint) in [
                            ("Session model", &route.session_model),
                            ("Recorded model", &route.recorded_model),
                            ("Configured default", &route.default_model),
                        ] {
                            if let Some(hint) = hint {
                                println!(
                                    "{label}: {} (configured origin: {})",
                                    hint.model,
                                    hint.origin.as_deref().unwrap_or("unknown")
                                );
                            }
                        }
                        if route.check_model {
                            println!(
                                "Model unresolved. Choose a model in OpenCode before sending."
                            );
                        }
                    }
                    println!("Only continue in trusted projects. Check the client's provider before sending.");
                    let selection = profile
                        .map(|p| format!(" --profile {p}"))
                        .unwrap_or_default();
                    println!(
                        "turnraft resume {session}{selection} --review {}",
                        plan.token
                    );
                }
            }
        }
        Command::CodexCheck {
            sessions,
            project,
            refresh,
        } => {
            #[cfg(unix)]
            turnraft::teams::watch_interrupts();
            if let Some(path) = project {
                let checks = lib.check_codex_project(&path, refresh)?;
                print_codex_checks(&checks, args.json)?;
            } else if sessions.len() == 1 {
                let check = lib.check_codex(&sessions[0], refresh)?;
                if args.json {
                    println!("{}", serde_json::to_string(&check)?);
                } else {
                    print!("{check}");
                }
            } else {
                let checks = lib.check_codex_many(&sessions, None, refresh)?;
                print_codex_checks(&checks, args.json)?;
            }
        }
        Command::Demo(options) => options.run(args.json)?,
        Command::Doctor => {
            let report = lib.diagnostics();
            if args.json {
                println!("{}", serde_json::to_string_pretty(&report)?);
            } else {
                print!("{report}");
            }
        }
        Command::McpCheck {
            agent,
            project,
            file,
            files,
            strict,
        } => {
            ensure!(
                agent == "opencode" || (!files && file.is_none()),
                "File selection requires OpenCode"
            );
            let report = turnraft::config::vault::run_local(&serde_json::json!({
                "op":if files{"mcp_files"}else{"check_commands"},"kind":"mcp","app":agent,"project":project,"file":file
            }))?;
            if files {
                if args.json {
                    println!("{}", serde_json::to_string(&report)?)
                } else {
                    for row in report["files"].as_array().into_iter().flatten() {
                        let mark = if row["file"] == report["selected"] {
                            "*"
                        } else {
                            " "
                        };
                        let mode = if row["invalid"] == true {
                            "unreadable"
                        } else {
                            row["layout"].as_str().unwrap_or("empty")
                        };
                        println!(
                            "{mark} {}  {mode}  {}",
                            row["file"].as_str().unwrap_or_default(),
                            row["count"]
                        );
                    }
                    println!("* Default Turnraft file");
                }
                return Ok(());
            }
            if args.json {
                println!("{}", serde_json::to_string(&report)?);
            } else {
                for item in report["items"].as_array().into_iter().flatten() {
                    println!(
                        "{}  {}  {}",
                        item["name"],
                        item["status"].as_str().unwrap_or("invalid"),
                        item["source"].as_str().unwrap_or("")
                    );
                }
                println!(
                    "{} issues. Only local commands checked. No servers started or contacted.",
                    report["issues"]
                );
            }
            ensure!(!strict || report["issues"] == 0, "Unresolved MCP commands");
        }
        Command::Api(op) => api_cli::run(op, args.json)?,
        Command::Backups(op) => backups_cli::run(op, args.json)?,
        Command::Teams(op) => team_cli::run(op)?,
        Command::Pets(op) => {
            use turnraft::pets;
            let value = match op {
                Pets::List => pets::catalog()?,
                Pets::CheckGameplay { path } => serde_json::to_value(pets::gameplay::load(&path)?)?,
                Pets::Check { path } => serde_json::to_value(pets::Pack::load(&path)?.meta)?,
                Pets::Import { path } => serde_json::json!({"id":pets::import(&path)?}),
                Pets::Kit { directory } => {
                    let path = directory.join("turnraft-pet");
                    pets::kit(&path)?;
                    serde_json::json!({"skill":path})
                }
            };
            println!("{}", serde_json::to_string_pretty(&value)?)
        }
        Command::Search {
            query,
            agent,
            project,
            kind,
            page,
            page_size,
            snapshot,
        } => println!(
            "{}",
            lib.search_page(
                &query,
                agent.as_deref(),
                project.as_deref(),
                turnraft::desk::SearchPage {
                    kind,
                    page,
                    page_size,
                    snapshot
                }
            )?
        ),
        Command::Activity { history } => println!("{}", lib.activity_with_history(history)?),
        Command::Storage => println!("{}", lib.explore(None)?),
        Command::Export {
            session,
            format,
            unmasked,
            hide_record,
            source_version,
            inspect_records,
            added_only,
            dry_run,
            output,
            review,
        } => {
            let mask = !unmasked;
            use turnraft::desk::ExportScope;
            let scope = if added_only {
                ExportScope::Added { version: None }
            } else {
                ExportScope::Full
            };
            let req = turnraft::desk::ExportRequest {
                key: &session,
                format: &format,
                mask,
                scope,
                hide: &hide_record,
                source_version: source_version.as_deref(),
            };
            if let Some(token) = inspect_records {
                println!("{}", serde_json::to_string(&req.inspect(&lib, &token)?)?);
            } else if dry_run {
                let report = req.review(&lib)?;
                if args.json {
                    println!("{}", serde_json::to_string(&report)?);
                } else {
                    if let Some(first) = report.first_record {
                        println!("Only added records, starting at #{first}");
                    }
                    println!(
                        "{} records, {} withheld, {} images (metadata only), {} bytes",
                        report.records, report.hidden_records, report.images, report.bytes
                    );
                    println!(
                        "{}",
                        if mask {
                            "Masking enabled. Checks may miss secrets."
                        } else {
                            "Unmasked export. May contain secrets."
                        }
                    );
                    for item in &report.withheld {
                        println!("  {item}");
                    }
                    if report.hidden_records > report.withheld.len() {
                        println!(
                            "  … and {} more",
                            report.hidden_records - report.withheld.len()
                        );
                    }
                    if let Some(version) = report.source_version {
                        println!("Source version: {version}");
                    }
                    println!("Review token: {}", report.token);
                }
            } else if let Some(path) = output {
                let report = req.save(&lib, review.as_deref().unwrap_or_default(), &path)?;
                if args.json {
                    println!("{}", serde_json::to_string(&report)?);
                } else {
                    println!("Created export ({} bytes)", report.bytes);
                }
            } else {
                print!("{}", req.text(&lib)?);
            }
        }
        Command::Plugins(cmd) => plugin_cli::run(cmd)?,
        Command::Skills(cmd) => skill_cli::run(cmd, args.json)?,
        Command::Prices => print!("{}", include_str!("../pricing.json")),
        Command::Usage { by_session } => {
            let u = if by_session {
                lib.usage_by_session()
            } else {
                lib.usage()
            };
            if args.json || by_session {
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
            issues_only,
            project,
            workspace,
            agent,
        } => {
            ensure!(
                agent.as_deref().is_none_or(|name| lib.has_agent(name)),
                "Unknown agent"
            );
            let mut c = lib.list_for(agent.as_deref());
            if issues_only {
                if args.json {
                    println!(
                        "{}",
                        serde_json::json!({"unreadable":c.unreadable,"issues":c.issues})
                    );
                } else if c.unreadable == 0 {
                    println!("No scan issues detected");
                } else {
                    print!("{}", c.issues);
                }
                return Ok(());
            }
            c.sessions.retain(|s| {
                project.as_ref().is_none_or(|p| p == &s.project)
                    && workspace
                        .as_deref()
                        .is_none_or(|p| Some(p) == s.project.parent())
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
                    eprint!("{}", c.issues);
                }
            }
        }
        Command::InspectImage {
            session,
            number,
            source_version,
            to,
            include_preview,
        } => {
            let review = lib.inspect_image(
                &session,
                &source_version,
                number,
                to.as_deref(),
                include_preview,
            )?;
            if args.json {
                println!("{}", serde_json::to_string(&review)?);
            } else {
                println!(
                    "Record {} · {} · {} · {} × {} · {} bytes · {:?}",
                    review.record,
                    if review.tool {
                        "tool result"
                    } else {
                        "user image"
                    },
                    review.mime,
                    review.width,
                    review.height,
                    review.bytes,
                    review.status
                );
                if review.resume_limited {
                    println!(
                        "Claude Code may omit this image from the failed tool result on resume."
                    );
                }
            }
        }
        Command::Preview {
            session,
            added_only: true,
        } => {
            let added = lib.copy_additions(&session)?;
            if args.json {
                println!("{}", serde_json::to_string(&added)?);
            } else {
                println!("Added records starting at #{}", added.first_record);
                print_messages(&added.messages);
            }
        }
        Command::Preview {
            session,
            added_only: false,
        } => {
            let p = lib.preview(&session)?;
            if args.json {
                println!("{}", serde_json::to_string(&p)?);
            } else {
                println!(
                    "Project: {}\nTargets: {}",
                    p.chat.project.to_string_lossy().escape_debug(),
                    if p.targets.is_empty() {
                        "none".to_owned()
                    } else {
                        p.targets.join(", ")
                    }
                );
                if p.opencode_project_required.is_some() {
                    println!("OpenCode: open this directory in OpenCode and verify its project mapping first.");
                }
                if let Some(code) = p.blocked {
                    println!("Unavailable: {code}");
                }
                print_messages(&p.chat.messages);
                for (target, report) in &p.preservation {
                    let details = describe(report);
                    if !details.is_empty() {
                        println!("{target} · {details}");
                    }
                }
                if let Some(note) = skipped_records(&p.chat.skipped) {
                    println!("{note}");
                }
            }
        }
        Command::MigrateProject(options) => options.run(&mut lib, args.json)?,
        Command::Migrate {
            session,
            profile,
            to,
            dry_run,
            if_new,
            skip_sensitive,
            hide_sensitive,
            include_messages,
            review,
            exclude_image,
            exclude_all_images,
        } => {
            ensure!(
                exclude_image.is_empty() || dry_run || review.is_some(),
                "Use --dry-run --json first, then repeat --exclude-image with --review TOKEN."
            );
            let plan = if exclude_all_images {
                lib.preview(&session)?.excluding_all()?
            } else {
                lib.preview_filtered(&session, &exclude_image, hide_sensitive)?
            };
            ensure!(
                to!="opencode" || plan.opencode_project_required.is_none(),
                "No unique OpenCode project. Open this directory in OpenCode and verify its project mapping first."
            );
            ensure!(
                plan.targets.contains(&to.as_str()),
                "Destination unavailable ({})",
                plan.blocked.unwrap_or("unsupported destination")
            );
            let codex = copy_destination(&mut lib, &to, profile.as_deref(), args.json)?;
            let mut checked =
                if dry_run || if_new || hide_sensitive || exclude_all_images || review.is_some() {
                    Some(lib.review_copy(&plan, &to)?)
                } else {
                    None
                };
            // Keep the source review (also used by project rows) separate
            // from the CLI approval of this particular provider configuration.
            let source_token = checked.as_ref().map(|check| check.token.clone());
            if let (Some(target), Some(check)) = (&codex, &mut checked) {
                use sha2::{Digest, Sha256};
                check.token = format!(
                    "{:x}",
                    Sha256::digest(serde_json::to_vec(&(&check.token, &target.token))?)
                );
            }
            if let (Some(token), Some(check)) = (&review, &checked) {
                ensure!(
                    &check.token == token,
                    "Copy preview expired. Review the source and destination again."
                );
            }
            let flagged = skip_sensitive && plan.privacy.records > 0;
            let skip = flagged || (if_new && checked.as_ref().is_some_and(|c| c.has_record()));
            if !args.json {
                if plan.privacy.records > 0 {
                    eprintln!(
                        "Possible credentials in {} records. {}",
                        plan.privacy.records,
                        if hide_sensitive {
                            "Only detected records and linked tools are withheld. Review remaining text."
                        } else {
                            "Copies preserve the original text."
                        }
                    );
                }
                if let Some(check) = &checked {
                    for (label, item) in [
                        ("Previous copy", &check.previous),
                        ("Original", &check.original),
                    ] {
                        if let Some(r) = item {
                            println!(
                                "{label}: {to}:{} ({})",
                                r.id.as_deref().unwrap_or("unknown").escape_debug(),
                                r.status
                            );
                        }
                    }
                    describe_gain(check);
                }
                if dry_run {
                    println!(
                        "Dry run: {} to {to}. No copy created.",
                        messages(plan.chat.text_count())
                    );
                }
                let details = describe(&plan.preservation[to.as_str()]);
                for note in [
                    (!details.is_empty()).then_some(details),
                    skipped_records(&plan.chat.skipped),
                ]
                .into_iter()
                .flatten()
                {
                    if dry_run {
                        println!("{note}");
                    } else {
                        eprintln!("{note}");
                    }
                }
            }
            if dry_run {
                if args.json {
                    let mut result = serde_json::json!({
                        "key":plan.key,"version":plan.version,"count":plan.chat.text_count(),
                        "skipped":plan.chat.skipped,"targets":plan.targets,"blocked":plan.blocked,
                        "privacy":plan.privacy,"preservation":plan.preservation,"review":checked,
                        "would_create":!skip
                    });
                    if let Some(target) = codex {
                        result["review"]["codex"] = serde_json::to_value(target)?;
                    }
                    if include_messages {
                        result["chat"] = serde_json::to_value(&plan.chat)?;
                    }
                    println!("{}", serde_json::to_string(&result)?);
                }
            } else if skip {
                if args.json {
                    println!(
                        "{}",
                        serde_json::json!({"created":false,"review":checked,"reason":if flagged {"sensitive"} else {"existing"},"privacy":plan.privacy})
                    );
                } else {
                    println!("Skipped. No new session created.");
                }
            } else {
                let exclude_image = if hide_sensitive {
                    vec![]
                } else {
                    plan.excluded_images().to_vec()
                };
                let version = plan.version;
                drop(plan.chat);
                let r = if let Some(token) = source_token {
                    lib.copy_filtered(&session, &to, &token, &exclude_image, hide_sensitive)?
                } else {
                    lib.migrate(&session, &to, &version)?
                };
                if args.json {
                    let mut response = serde_json::to_value(&r)?;
                    if if_new || skip_sensitive {
                        response["created"] = true.into();
                    }
                    println!("{}", serde_json::to_string(&response)?);
                } else {
                    println!(
                        "Copied {} to {}:{}\nProject: {}",
                        messages(r.count),
                        r.app,
                        r.id,
                        r.project.to_string_lossy().escape_debug()
                    );
                }
            }
        }
    }
    Ok(())
}

fn print_codex_checks(
    checks: &std::collections::BTreeMap<String, turnraft::teams::CodexCheck>,
    json: bool,
) -> Result<()> {
    if json {
        println!("{}", serde_json::to_string(checks)?);
    } else if checks.is_empty() {
        println!("No Codex sessions found in this project.");
    } else {
        for (key, check) in checks {
            print!("{key}  {check}");
        }
    }
    Ok(())
}

// Only explicit CLI requests should log the project folders behind a count.
fn scope_history(output: &mut serde_json::Value, include_paths: bool) {
    if !include_paths {
        if let Some(history) = output
            .get_mut("codex_history")
            .and_then(|v| v.as_object_mut())
        {
            history.remove("projects");
        }
    }
}
