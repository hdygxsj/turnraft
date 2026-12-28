#[path = "cli/api.rs"]
mod api_cli;
#[path = "cli/backups.rs"]
mod backups_cli;
#[path = "cli/plugins.rs"]
mod plugin_cli;
#[path = "cli/skills.rs"]
mod skill_cli;
#[path = "cli/teams.rs"]
mod team_cli;
use anyhow::{ensure, Result};
use clap::{Parser, Subcommand};
use turnraft::{Detail, Library, Preservation, Skipped};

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

fn describe(report: &Preservation) -> String {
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
    },
    /// List local Skill and MCP hits by session as JSON
    Activity,
    /// Report session file sizes and matching transcripts
    Storage,
    /// Print a masked conversation to standard output
    Export {
        session: String,
        #[arg(long, default_value = "md")]
        format: String,
        #[arg(long)]
        unmasked: bool,
        /// Review only counts, byte size and a confirmation token. No transcript.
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
    Usage,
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
    MigrateProject {
        project: std::path::PathBuf,
        /// Source agent. Omit to consider all agents in this project.
        #[arg(long)]
        from: Option<String>,
        /// Restrict to an exact source session key. Repeat for multiple sessions.
        #[arg(long)]
        only: Vec<String>,
        /// Create new copies even for versions with existing local copy records
        #[arg(long)]
        copy_again: bool,
        /// Only recopy unchanged copies that can retain more tools or images. Skip possible credentials.
        #[arg(long, conflicts_with_all = ["copy_again", "exclude_all_images", "hide_sensitive"])]
        improved_only: bool,
        /// Leave every embedded user and tool image out of every copy
        #[arg(long)]
        exclude_all_images: bool,
        /// Skip entire sessions containing possible credentials
        #[arg(long)]
        skip_sensitive: bool,
        /// Withhold matching records, linked tools and all images in flagged chats
        #[arg(long, conflicts_with_all=["skip_sensitive","exclude_all_images"])]
        hide_sensitive: bool,
        #[arg(long)]
        to: String,
        #[arg(long)]
        dry_run: bool,
    },
    /// Create a new session without changing the source
    #[command(name = "copy", alias = "migrate")]
    Migrate {
        session: String,
        #[arg(long)]
        to: String,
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
    let lib = Library::local()?;
    if let Command::Preview { session } | Command::Migrate { session, .. } = &args.command {
        if session.starts_with("trae:") || session.starts_with("cursor:") {
            eprintln!("Local snapshot only. Some messages may be missing.");
        }
    }
    match args.command {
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
        Command::Doctor => {
            let report = lib.diagnostics();
            if args.json {
                println!("{}", serde_json::to_string_pretty(&report)?);
            } else {
                print!("{report}");
            }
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
        } => println!(
            "{}",
            lib.search(&query, agent.as_deref(), project.as_deref())?
        ),
        Command::Activity => println!("{}", lib.activity()?),
        Command::Storage => println!("{}", lib.explore(None)?),
        Command::Export {
            session,
            format,
            unmasked,
            dry_run,
            output,
            review,
        } => {
            let mask = !unmasked;
            if dry_run {
                let report = lib.review_export(&session, &format, mask)?;
                if args.json {
                    println!("{}", serde_json::to_string(&report)?);
                } else {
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
                    println!("Review token: {}", report.token);
                }
            } else if let Some(path) = output {
                let report = lib.save_export(
                    &session,
                    &format,
                    mask,
                    review.as_deref().unwrap_or_default(),
                    &path,
                )?;
                if args.json {
                    println!("{}", serde_json::to_string(&report)?);
                } else {
                    println!("Created export ({} bytes)", report.bytes);
                }
            } else {
                println!(
                    "{}",
                    turnraft::desk::export(&lib.preview(&session)?.chat, &format, mask)?
                );
            }
        }
        Command::Plugins(cmd) => plugin_cli::run(cmd)?,
        Command::Skills(cmd) => skill_cli::run(cmd, args.json)?,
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
            let mut c = lib.list_for(agent.as_deref());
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
                    eprintln!("{} inaccessible entries", c.unreadable);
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
            }
        }
        Command::Preview { session } => {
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
                if let Some(code) = p.blocked {
                    println!("Unavailable: {code}");
                }
                for m in &p.chat.messages {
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
        Command::MigrateProject {
            project,
            from,
            copy_again,
            improved_only,
            exclude_all_images,
            skip_sensitive,
            hide_sensitive,
            only,
            to,
            dry_run,
        } => {
            let subset: std::collections::HashSet<_> = only.iter().collect();
            ensure!(subset.len() == only.len(), "Duplicate session in --only");
            let keys = lib
                .list_for(from.as_deref())
                .sessions
                .into_iter()
                .filter(|r| r.project == project)
                .map(|r| r.key)
                .filter(|k| subset.is_empty() || subset.contains(k))
                .collect::<Vec<_>>();
            ensure!(
                subset.is_empty() || keys.len() == subset.len(),
                "One or more --only sessions are outside the selected project or source agent"
            );
            let plan = if hide_sensitive {
                lib.preview_project_hiding_sensitive(&project, &keys, &to)?
            } else if exclude_all_images {
                lib.preview_project_without_images(&project, &keys, &to)?
            } else {
                lib.preview_project(&project, &keys)?
            };
            let skip_sensitive = skip_sensitive || improved_only;
            let mut hidden = std::collections::HashSet::new();
            let mut exclusions = std::collections::HashMap::new();
            let mut ready = vec![];
            let mut skipped = vec![];
            let mut sensitive = vec![];
            let mut previous = std::collections::BTreeMap::new();
            let mut repeats = std::collections::HashMap::new();
            let mut originals = std::collections::BTreeMap::new();
            let mut duplicates = std::collections::BTreeMap::new();
            for item in &plan {
                let include_repeat =
                    copy_again || (improved_only && item.improvements.contains_key(to.as_str()));
                if let Some(winner) = item.duplicates.get(to.as_str()) {
                    duplicates.insert(&item.key, winner);
                } else if let Some(id) = item.originals.get(to.as_str()).filter(|_| !copy_again) {
                    originals.insert(&item.key, id);
                } else if let Some(id) = item.copies.get(to.as_str()).filter(|_| !include_repeat) {
                    previous.insert(item.key.clone(), id.clone());
                } else if improved_only && !include_repeat {
                    skipped.push(&item.key);
                } else if item.targets.contains(&to.as_str())
                    && skip_sensitive
                    && item.privacy.records > 0
                {
                    sensitive.push(&item.key);
                } else if item.targets.contains(&to.as_str()) {
                    if let Some(id) = item.copies.get(to.as_str()) {
                        repeats.insert(item.key.clone(), id.clone());
                    } else if item.originals.contains_key(to.as_str()) {
                        repeats.insert(item.key.clone(), "@origin".into());
                    }
                    ready.push(turnraft::Selection {
                        key: item.key.clone(),
                        version: if let Some(token) = &item.filter_token {
                            if hide_sensitive {
                                hidden.insert(item.key.clone());
                            } else {
                                let count = item.preservation[to.as_str()].excluded_images;
                                exclusions.insert(item.key.clone(), (1..=count).collect());
                            }
                            token.clone()
                        } else if let Some(check) = item.improvements.get(to.as_str()) {
                            format!("review:{}", check.token)
                        } else {
                            item.version.clone()
                        },
                    });
                } else {
                    skipped.push(&item.key);
                }
            }
            if !args.json {
                for item in &plan {
                    if let Some(winner) = duplicates.get(&item.key) {
                        println!(
                            "{}  same source version as {}",
                            item.key.escape_debug(),
                            winner.escape_debug()
                        );
                        continue;
                    }
                    if let Some(id) = originals.get(&item.key) {
                        println!(
                            "{}  unchanged copy from {}  {}",
                            item.key.escape_debug(),
                            to.escape_debug(),
                            id.as_deref()
                                .unwrap_or("(original not listed)")
                                .escape_debug()
                        );
                        continue;
                    }
                    if let Some(id) = previous.get(&item.key) {
                        println!(
                            "{}  previous copy record  {}:{}{}",
                            item.key.escape_debug(),
                            to.escape_debug(),
                            id.escape_debug(),
                            if item.listed.get(to.as_str()) == Some(&true) {
                                ""
                            } else {
                                " (not listed in target project)"
                            }
                        );
                        if let Some(check) = item.improvements.get(to.as_str()) {
                            describe_gain(check);
                        }
                        continue;
                    }
                    if item.privacy.records > 0 {
                        println!(
                            "  Possible credentials in {} records.",
                            item.privacy.records
                        );
                    }
                    let status = if improved_only
                        && item.targets.contains(&to.as_str())
                        && !item.improvements.contains_key(to.as_str())
                    {
                        "skipped (no verified improvement)"
                    } else if skip_sensitive
                        && item.privacy.records > 0
                        && item.targets.contains(&to.as_str())
                    {
                        "skipped (possible credentials)"
                    } else if item.targets.contains(&to.as_str()) {
                        "ready"
                    } else {
                        item.issue.as_deref().unwrap_or("skipped")
                    };
                    println!(
                        "{}  {}  {}",
                        item.key.escape_debug(),
                        messages(item.count),
                        status.escape_debug(),
                    );
                    if improved_only {
                        if let Some(check) = item.improvements.get(to.as_str()) {
                            describe_gain(check);
                        }
                    }
                    if let Some(note) = skipped_records(&item.skipped) {
                        println!("  {note}");
                    }
                    if let Some(report) = item.preservation.get(to.as_str()) {
                        let details = describe(report);
                        if !details.is_empty() {
                            println!("  {details}");
                        }
                    }
                }
                println!(
                    "{} eligible, {} skipped",
                    ready.len(),
                    skipped.len()
                        + sensitive.len()
                        + previous.len()
                        + duplicates.len()
                        + originals.len()
                );
                if !improved_only && (!previous.is_empty() || !originals.is_empty()) {
                    println!(
                        "{} with previous copies or originals. Use --copy-again to include them.",
                        previous.len() + originals.len()
                    );
                }
            }
            if dry_run {
                if args.json {
                    println!(
                        "{}",
                        serde_json::json!({"project":project,"to":to,"items":plan,"ready":ready.len(),"selected":ready.iter().map(|s| &s.key).collect::<Vec<_>>(),"skipped":skipped,"sensitive":sensitive,"previous":previous,"originals":originals,"duplicates":duplicates})
                    );
                }
                return Ok(());
            }
            ensure!(
                !ready.is_empty()
                    || !previous.is_empty()
                    || !originals.is_empty()
                    || !sensitive.is_empty()
                    || (improved_only
                        && plan.iter().any(|item| item.targets.contains(&to.as_str()))),
                "No eligible sessions for this project and destination"
            );
            let mut results = if ready.is_empty() {
                vec![]
            } else {
                lib.copy_project_filtered(&project, &to, &ready, &repeats, &exclusions, &hidden)?
            };
            results.retain(|r| {
                if let Some(id) = &r.previous {
                    if !args.json {
                        println!(
                            "{}  previous copy record  {}:{}",
                            r.key.escape_debug(),
                            to.escape_debug(),
                            id.escape_debug()
                        );
                    }
                    previous.insert(r.key.clone(), id.clone());
                    return false;
                }
                true
            });
            if args.json {
                println!(
                    "{}",
                    serde_json::json!({"results":results,"skipped":skipped,"sensitive":sensitive,"previous":previous,"originals":originals,"duplicates":duplicates})
                );
            } else {
                for r in &results {
                    if let Some(receipt) = &r.receipt {
                        println!(
                            "{} -> {}:{} ({})",
                            r.key.escape_debug(),
                            receipt.app,
                            receipt.id,
                            messages(receipt.count)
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
                plan.targets.contains(&to.as_str()),
                "Destination unavailable ({})",
                plan.blocked.unwrap_or("unsupported destination")
            );
            let checked = if dry_run
                || if_new
                || hide_sensitive
                || exclude_all_images
                || (review.is_some() && skip_sensitive)
            {
                Some(lib.review_copy(&plan, &to)?)
            } else {
                None
            };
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
                let r = if let Some(token) = review.or_else(|| checked.map(|c| c.token)) {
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
