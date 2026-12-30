use anyhow::{ensure, Result};
use clap::Subcommand;
use serde_json::json;
use std::path::PathBuf;
use turnraft::teams;

#[derive(clap::Args)]
pub struct OrderArgs {
    /// Use a saved manual order for this message, without --route, --auto or --auto-invite
    #[arg(long, requires = "order_version")]
    order: Option<String>,
    /// Exact version from teams orders
    #[arg(long, requires = "order")]
    order_version: Option<String>,
}

impl OrderArgs {
    fn attach(self, mut request: serde_json::Value) -> serde_json::Value {
        if let Some(id) = self.order {
            request["order"] = json!(id);
            request["order_version"] = json!(self.order_version);
        }
        request
    }
}

#[derive(clap::Args)]
pub struct ReviewArgs {
    /// Have the lead split one read-only review across 2–4 targets at once, e.g. +codex,+claude,codex:2
    #[arg(long, value_delimiter = ',', conflicts_with_all = ["order", "auto", "route", "auto_invite"])]
    parallel: Vec<String>,
    /// Let the lead pick read-only reviewers for this message, e.g. +codex,+codex,claude
    #[arg(long, value_delimiter = ',', conflicts_with_all = ["order", "auto", "route", "auto_invite", "parallel"])]
    choose_from: Vec<String>,
    /// Limit this review to 1–4 participants besides the lead (default 4)
    #[arg(long, requires = "choose_from", value_parser = clap::value_parser!(u8).range(1..=4))]
    max_reviewers: Option<u8>,
}

impl ReviewArgs {
    fn attach(self, mut request: serde_json::Value) -> serde_json::Value {
        if !self.parallel.is_empty() {
            request["parallel"] = json!(self.parallel);
        }
        if !self.choose_from.is_empty() {
            request["choose_from"] = json!(self.choose_from);
            if let Some(limit) = self.max_reviewers {
                request["max_reviewers"] = json!(limit);
            }
        }
        request
    }
}

#[derive(Subcommand)]
pub enum TeamCommand {
    /// Show teams, runs and available clients
    List,
    /// Search local group chat events offline. Results include original text excerpts
    Search {
        /// Literal substring, ignoring case (1 to 128 characters)
        query: String,
        /// Team ID, including deleted teams
        #[arg(long)]
        team: Option<String>,
        /// Speaker or assignee (codex, claude, qoder-cli, opencode)
        #[arg(long)]
        client: Option<String>,
        #[arg(long, default_value = "all", value_parser = ["all", "messages", "tasks", "reports", "help"])]
        kind: String,
        /// Number of fields to return (1 to 100)
        #[arg(long, default_value_t = 40)]
        limit: usize,
        /// Number of matching fields to skip
        #[arg(long, default_value_t = 0)]
        offset: usize,
    },
    /// List saved assignment orders for the team's current lead and workspace
    Orders { team: String },
    /// Save one to four steps without messages, guest IDs or permissions
    SaveOrder {
        team: String,
        name: String,
        /// Fixed members, +client and @N references, e.g. '+codex,claude,@1'
        #[arg(long, value_delimiter = ',', required = true)]
        route: Vec<String>,
        /// Existing order to update (omit to create)
        #[arg(long, requires = "version")]
        order: Option<String>,
        #[arg(long, requires = "order")]
        version: Option<String>,
    },
    /// Remove a saved order without changing past messages or pending assignments
    RemoveOrder {
        team: String,
        order: String,
        #[arg(long)]
        version: String,
    },
    /// List saved draft metadata without starting an agent
    Drafts {
        /// Include unredacted draft text
        #[arg(long)]
        text: bool,
    },
    /// Save unsent text from stdin to a local plaintext draft
    SaveDraft {
        team: String,
        /// Existing conversation (omit for the team's new chat)
        #[arg(long)]
        run: Option<String>,
        /// Save to a member assignment instead of the lead
        #[arg(long, requires = "run")]
        call: Option<usize>,
        /// Save the order, e.g. --route '+codex,claude,@1' (@1 reuses the guest from step 1)
        #[arg(long, value_delimiter = ',', conflicts_with = "call")]
        route: Vec<String>,
        /// Required to replace an existing draft
        #[arg(long)]
        version: Option<String>,
    },
    /// Delete only the specified version of a saved draft
    RemoveDraft {
        draft: String,
        #[arg(long)]
        version: String,
    },
    /// Create a workspace team. All clients are read-only unless listed in --write
    Create {
        name: String,
        #[arg(long)]
        workspace: PathBuf,
        #[arg(long)]
        lead: String,
        /// Up to three fixed members. Omit to start with the lead and invite subagents in chat
        #[arg(long, value_delimiter = ',')]
        members: Vec<String>,
        #[arg(long, value_delimiter = ',')]
        write: Vec<String>,
        /// Optional responsibilities, e.g. --role claude=reviewer
        #[arg(long)]
        role: Vec<String>,
    },
    /// Start a conversation. Use instance IDs like codex:2 for repeated clients
    Chat {
        team: String,
        message: String,
        #[command(flatten)]
        saved: OrderArgs,
        /// Require an order, e.g. --route '+codex,claude,@1' (@1 reuses the guest from step 1)
        #[arg(long, value_delimiter = ',', conflicts_with = "auto")]
        route: Vec<String>,
        /// Preapprove one new read-only first assignment per entry for this message only
        /// (e.g. codex,claude,codex). Incompatible with --auto, --route and --order
        #[arg(long, value_delimiter = ',')]
        auto_invite: Vec<String>,
        #[command(flatten)]
        review: ReviewArgs,
        /// Allow fixed-member delegations without review for this message
        #[arg(long)]
        auto: bool,
    },
    /// Continue a conversation. A new message replaces any pending delegation
    Say {
        run: String,
        message: String,
        #[command(flatten)]
        saved: OrderArgs,
        /// Adopt an edited roster for this new instruction, keeping lead and workspace
        #[arg(long)]
        use_current_team: bool,
        /// Require an order, e.g. --route '+codex,claude,@1' (@1 reuses the guest from step 1)
        #[arg(long, value_delimiter = ',', conflicts_with = "auto")]
        route: Vec<String>,
        /// Preapprove one new read-only first assignment per entry for this message only
        /// (e.g. codex,claude,codex). Incompatible with --auto, --route and --order
        #[arg(long, value_delimiter = ',')]
        auto_invite: Vec<String>,
        #[command(flatten)]
        review: ReviewArgs,
        #[arg(long)]
        version: String,
        /// Confirm the reviewed destination for this exact native Codex action
        #[arg(long)]
        confirm_destination: Option<String>,
        #[arg(long)]
        auto: bool,
    },
    /// Plan work for at least one fixed member. --auto also approves it and starts members
    Plan {
        team: String,
        task: String,
        #[arg(long)]
        auto: bool,
    },
    /// Review assignments, progress or the final answer
    Show { run: String },
    /// Read token counts and estimated USD for linked native chat threads, including follow-ups
    Usage { run: String },
    /// Draft a private follow-up to the original member who asked for help. Does not send
    ReturnReport {
        run: String,
        /// Number of the helper's completed assignment
        #[arg(long)]
        call: usize,
        /// Current conversation version from teams show
        #[arg(long)]
        version: String,
        /// Quote the exact excerpt provided on stdin instead of the full report
        #[arg(long)]
        excerpt_stdin: bool,
        /// Language of the introduction. The report keeps its original language
        #[arg(long, default_value = "en", value_parser = ["en", "zh"])]
        language: String,
    },
    /// Send one private follow-up to a Codex, Claude Code or OpenCode member using the reviewed member_version
    MemberSay {
        /// Acknowledge the interrupted request is still in the model's context
        #[arg(long)]
        after_stop: bool,
        /// Accept the reviewed client settings when changed or previously unknown
        #[arg(long)]
        confirm_settings: bool,
        run: String,
        #[arg(long)]
        call: usize,
        #[arg(required_unless_present = "message_stdin")]
        message: Option<String>,
        /// Read the reviewed private message from stdin (UTF-8, up to 32 KiB)
        #[arg(long, conflicts_with = "message")]
        message_stdin: bool,
        #[arg(long)]
        version: String,
    },
    /// Read later Codex, Claude Code or OpenCode turns for one delegation locally, without contacting the lead
    MemberHistory {
        run: String,
        #[arg(long)]
        call: usize,
        /// Start the local Codex app-server to review a member destination and obtain member_version. No model turn.
        #[arg(long, conflicts_with = "before")]
        review_settings: bool,
        /// Get up to ten earlier turns, excluding this follow-up number
        #[arg(long)]
        before: Option<usize>,
    },
    /// Check Codex list visibility for the lead and all recorded Codex assignments
    CodexCheck {
        run: String,
        /// Limit the check to these recorded codex:UUID keys (repeatable)
        #[arg(long)]
        only: Vec<String>,
        /// Ask Codex to index missing entries in the selection, then recheck
        #[arg(long)]
        refresh: bool,
    },
    /// Publish or retry a completed Codex-led conversation locally
    Codex { run: String },
    /// Queue a failed assignment for fresh review. Does not execute any agent
    Reassign {
        run: String,
        /// Existing member ID or +client for a new subagent (e.g. +codex)
        #[arg(long)]
        to: String,
        /// Required only for a new subagent. Up to 120 characters without controls
        #[arg(long)]
        role: Option<String>,
        #[arg(long)]
        version: String,
    },
    /// Ask only the read-only lead to summarize saved reports after a failed or interrupted answer
    Summarize {
        run: String,
        #[arg(long)]
        version: String,
        /// Acknowledge all missing reports in order, e.g. --skip-call 2,4
        #[arg(long, value_delimiter = ',')]
        skip_call: Vec<usize>,
        /// Confirm the reviewed destination for this summary only
        #[arg(long)]
        confirm_destination: Option<String>,
    },
    /// Approve the pending assignment or plan displayed by show
    Approve {
        run: String,
        #[arg(long)]
        version: String,
        /// Confirm a subagent invitation or a new assignment to a guest
        #[arg(long)]
        invite: bool,
        /// Allow the invited subagent to edit files in this chat (first approval only)
        #[arg(long, requires = "invite")]
        allow_write: bool,
        /// Allow a read-only subagent to edit files for this assignment only
        #[arg(long, requires = "invite", conflicts_with = "allow_write")]
        write_once: bool,
        /// Attach reports by CALL or CALL:START:END (e.g. 1:2:8,2).
        /// Excerpts use zero-based Unicode scalar indices, end exclusive. Default: none
        #[arg(long, value_delimiter = ',', value_parser = report_selection)]
        share_reports: Vec<serde_json::Value>,
        /// Read the replacement chat assignment from stdin (UTF-8, up to 8192 bytes)
        #[arg(long)]
        task_stdin: bool,
        /// Confirm the reviewed destination for this exact native Codex action
        #[arg(long)]
        confirm_destination: Option<String>,
    },
    /// Remove a subagent from this chat, keeping its previous reports
    Dismiss {
        run: String,
        #[arg(long)]
        member: String,
        #[arg(long)]
        version: String,
    },
    /// Stop a pending or running job. Workspace changes remain
    Cancel {
        run: String,
        /// Decline only the displayed pending assignment, never a newer turn
        #[arg(long)]
        version: Option<String>,
    },
    /// Remove a group without removing its run history
    Remove { team: String },
}

fn report_selection(input: &str) -> Result<serde_json::Value, &'static str> {
    const INVALID: &str = "Invalid report sharing: expected CALL or CALL:START:END";
    let number = |raw: &str| {
        if raw.bytes().all(|b| b.is_ascii_digit()) {
            raw.parse::<usize>().map_err(|_| INVALID)
        } else {
            Err(INVALID)
        }
    };
    let mut parts = input.split(':');
    let call = number(parts.next().ok_or(INVALID)?)?;
    match (parts.next(), parts.next(), parts.next()) {
        (None, None, None) => Ok(json!(call)),
        (Some(start), Some(end), None) => {
            Ok(json!({"call":call, "start":number(start)?, "end":number(end)?}))
        }
        _ => Err(INVALID),
    }
}

fn stdin_text(limit: usize, label: &str) -> Result<String> {
    use std::io::Read;
    let mut bytes = Vec::new();
    std::io::stdin()
        .take(limit as u64 + 1)
        .read_to_end(&mut bytes)?;
    ensure!(bytes.len() <= limit, "{label}: maximum {limit} UTF-8 bytes");
    String::from_utf8(bytes).map_err(|_| anyhow::anyhow!("{label}: expected UTF-8 text"))
}

pub fn run(cmd: TeamCommand) -> Result<()> {
    use TeamCommand::*;
    let req = match cmd {
        List => json!({"action":"list"}),
        Search {
            query,
            team,
            client,
            kind,
            limit,
            offset,
        } => {
            let mut req =
                json!({"action":"search","query":query,"kind":kind,"limit":limit,"offset":offset});
            if let Some(id) = team {
                req["team"] = json!(id);
            }
            if let Some(client) = client {
                req["client"] = json!(client);
            }
            req
        }
        Orders { team } => json!({"action":"orders","id":team}),
        SaveOrder {
            team,
            name,
            route,
            order,
            version,
        } => {
            let mut req = json!({"action":"save-order","id":team,"name":name,"route":route});
            if let Some(order) = order {
                req["order"] = json!(order);
                req["version"] = json!(version);
            }
            req
        }
        RemoveOrder {
            team,
            order,
            version,
        } => json!({"action":"remove-order","id":team,"order":order,"version":version}),
        Drafts { text } => json!({"action":"drafts","text":text}),
        SaveDraft {
            team,
            run,
            call,
            route,
            version,
        } => {
            use std::io::Read;
            let mut text = String::new();
            std::io::stdin().take(32769).read_to_string(&mut text)?;
            json!({"action":"save-draft","id":team,"run":run,"call":call,"version":version,"text":text,"route":route})
        }
        RemoveDraft { draft, version } => {
            json!({"action":"remove-draft","id":draft,"version":version})
        }
        Create {
            name,
            workspace,
            lead,
            members,
            write,
            role,
        } => {
            let mut roles = std::collections::BTreeMap::new();
            for r in &role {
                let Some((agent, text)) = r.split_once('=') else {
                    anyhow::bail!("Expected agent=role")
                };
                roles.insert(agent, text);
            }
            json!({"action":"save","team":{"name":name,"workspace":workspace,"lead":lead,"members":members,"writers":write,"roles":roles}})
        }
        Chat {
            team,
            message,
            saved,
            auto,
            route,
            auto_invite,
            review,
        } => saved.attach(review.attach(
            json!({"action":"chat","id":team,"task":message,"auto":auto,"route":route,
                    "auto_invite":auto_invite}),
        )),
        Say {
            run,
            message,
            saved,
            version,
            auto,
            route,
            auto_invite,
            review,
            use_current_team,
            confirm_destination,
        } => {
            let mut req = json!({"action":"say","id":run,"task":message,"version":version,
                                 "auto":auto,"route":route,"auto_invite":auto_invite});
            req["confirm_destination"] = json!(confirm_destination);
            if use_current_team {
                let job = teams::run(&json!({"action":"show","id":run}))?;
                let list = teams::run(&json!({"action":"list"}))?;
                req["team"] = list["teams"]
                    .as_array()
                    .and_then(|teams| teams.iter().find(|t| t["id"] == job["team"]["id"]))
                    .cloned()
                    .ok_or_else(|| anyhow::anyhow!("Team no longer exists"))?;
            }
            saved.attach(review.attach(req))
        }
        Plan { team, task, auto } => json!({"action":"plan","id":team,"task":task,"auto":auto}),
        CodexCheck { run, only, refresh } => {
            let mut request = json!({"action":"codex-check","id":run,"refresh":refresh});
            if !only.is_empty() {
                request["keys"] = json!(only);
            }
            request
        }
        Codex { run } => json!({"action":"codex","id":run}),
        Show { run } => json!({"action":"show","id":run}),
        Usage { run } => json!({"action":"usage","id":run}),
        ReturnReport {
            run,
            call,
            version,
            excerpt_stdin,
            language,
        } => {
            let mut request = json!({"action":"return-report","id":run,"call":call,
                "version":version,"language":language});
            if excerpt_stdin {
                request["excerpt"] = json!(stdin_text(128 * 1024, "Invalid report return")?);
            }
            request
        }
        MemberSay {
            after_stop,
            confirm_settings,
            run,
            call,
            message,
            message_stdin,
            version,
        } => {
            let message = if message_stdin {
                let text = stdin_text(32768, "Invalid private message")?;
                ensure!(
                    !text.contains('\0'),
                    "Invalid private message: unexpected NUL"
                );
                text
            } else {
                message.ok_or_else(|| anyhow::anyhow!("Missing private message"))?
            };
            json!({"action":"member-say","after_stop":after_stop,"confirm_settings":confirm_settings,"id":run,"call":call,"task":message,"version":version})
        }
        MemberHistory {
            run,
            call,
            before,
            review_settings,
        } => {
            json!({"action":"member-history","review_settings":review_settings,"id":run,"call":call,"before":before})
        }
        Reassign {
            run,
            to,
            role,
            version,
        } => {
            let mut request = json!({"action":"reassign","id":run,"to":to,"version":version});
            if let Some(role) = role {
                request["role"] = json!(role);
            }
            request
        }
        Summarize {
            run,
            version,
            skip_call,
            confirm_destination,
        } => {
            let mut req = json!({"action":"summarize","id":run,"version":version,"confirm_destination":confirm_destination});
            match &skip_call[..] {
                [] => {}
                [n] => req["skip_call"] = json!(n),
                _ => req["skip_calls"] = json!(skip_call),
            }
            req
        }
        Approve {
            run,
            version,
            invite,
            allow_write,
            write_once,
            share_reports,
            task_stdin,
            confirm_destination,
        } => {
            let mut request = json!({"action":"approve","id":run,"version":version,"invite":invite,
                "allow_write":allow_write,"share_reports":share_reports,"confirm_destination":confirm_destination});
            if write_once {
                request["write_once"] = json!(true);
            }
            if task_stdin {
                request["task_override"] = json!(stdin_text(8192, "Invalid task edit")?);
            }
            request
        }
        Dismiss {
            run,
            member,
            version,
        } => json!({"action":"dismiss","id":run,"member":member,"version":version}),
        Cancel { run, version } => json!({"action":"cancel","id":run,"version":version}),
        Remove { team } => json!({"action":"remove","id":team}),
    };
    #[cfg(unix)]
    if matches!(
        req["action"].as_str(),
        Some("plan" | "approve" | "summarize" | "chat" | "say" | "member-say" | "codex-check")
    ) {
        teams::watch_interrupts();
    }
    let result = teams::run(&req)?;
    println!("{}", serde_json::to_string_pretty(&result)?);
    if result["destination_review"]["temporary_profiles"].is_array() {
        anyhow::bail!("The original Codex provider is missing. Review the matching temporary_profiles and repeat the exact command with --confirm-destination TOKEN from the chosen profile. This applies only to this lead action. Members keep their own defaults. No message or delegation was sent.");
    }
    if result["state"] == "destination_review" {
        anyhow::bail!("Codex destination requires review. Continuing may send history to this service. Review the origin and local settings, then repeat the exact command with --confirm-destination TOKEN. No turn or delegation started.");
    }
    if matches!(
        req["action"].as_str(),
        Some("plan" | "approve" | "summarize" | "chat" | "say")
    ) {
        ensure!(
            result["state"] == "done" || result["state"] == "review",
            "Team run did not complete"
        );
    }
    Ok(())
}
