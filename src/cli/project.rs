//! Project copies can run immediately or confirm a previously reviewed write set.
use super::{describe, describe_gain, messages, skipped_records};
use anyhow::{ensure, Context, Result};
use sha2::{Digest, Sha256};
use std::collections::{BTreeMap, HashMap, HashSet};
use turnraft::{Library, ProjectFilter, ProjectItem, ScanIssues, Selection};

#[derive(clap::Args, serde::Serialize)]
pub struct ProjectArgs {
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
    /// Only recreate verified, unchanged copies in the wrong Claude Code or Qoder CLI folder.
    /// Skip possible credentials. Requires --dry-run followed by --review.
    #[arg(long, conflicts_with_all = ["copy_again", "improved_only", "exclude_all_images", "hide_sensitive"])]
    misplaced_only: bool,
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
    /// Use NAME.config.toml for all Codex copies in this batch
    #[arg(long)]
    profile: Option<String>,
    #[arg(long)]
    #[serde(skip)]
    dry_run: bool,
    /// Print preview and copy counts to stderr, including for --dry-run
    #[arg(long)]
    #[serde(skip)]
    progress: bool,
    /// Confirm the exact selection and options from --dry-run --json
    #[arg(long, conflicts_with = "dry_run")]
    #[serde(skip)]
    review: Option<String>,
}

#[derive(Default)]
struct Batch<'a> {
    ready: Vec<Selection>,
    hidden: HashSet<String>,
    exclusions: HashMap<String, Vec<usize>>,
    repeats: HashMap<String, String>,
    skipped: Vec<&'a String>,
    sensitive: Vec<&'a String>,
    previous: BTreeMap<String, String>,
    originals: BTreeMap<&'a String, &'a Option<String>>,
    duplicates: BTreeMap<&'a String, &'a String>,
}

impl ProjectArgs {
    // Bind options even if a filter happens to select the same rows today.
    // The UI ordering and directory mtimes are not part of the approval.
    fn token(&self, selected: &[Selection], target: Option<&str>) -> Result<String> {
        let rows: BTreeMap<_, _> = selected.iter().map(|s| (&s.key, &s.version)).collect();
        let input = ("project-v1", env!("CARGO_PKG_VERSION"), self, rows, target);
        Ok(format!("{:x}", Sha256::digest(serde_json::to_vec(&input)?)))
    }

    fn plan(&self, lib: &Library) -> Result<(Vec<ProjectItem>, ScanIssues)> {
        let Self {
            project,
            from,
            only,
            to,
            ..
        } = self;
        let subset: HashSet<_> = only.iter().collect();
        ensure!(subset.len() == only.len(), "Duplicate session in --only");
        ensure!(
            from.as_deref().is_none_or(|name| lib.has_agent(name)),
            "Unknown source agent"
        );
        let catalog = lib.list_for(from.as_deref());
        let keys = catalog
            .sessions
            .into_iter()
            .filter(|r| r.project == *project)
            .map(|r| r.key)
            .filter(|k| subset.is_empty() || subset.contains(k))
            .collect::<Vec<_>>();
        ensure!(
            subset.is_empty() || keys.len() == subset.len(),
            "One or more --only sessions are outside the selected project or source agent"
        );
        let filter = if self.hide_sensitive {
            ProjectFilter::HideSensitive
        } else if self.exclude_all_images {
            ProjectFilter::WithoutImages
        } else {
            ProjectFilter::Full
        };

        #[cfg(unix)]
        turnraft::interrupt::watch_interrupts();
        let destination = turnraft::ProjectDestination {
            to,
            filter,
            include_repeats: self.copy_again && (self.dry_run || self.review.is_some()),
        };
        let items = lib
            .preview_project_controlled(project, &keys, Some(destination), |checked, total| {
                if self.progress {
                    use std::io::Write;
                    let _ = writeln!(std::io::stderr().lock(), "{checked}/{total} checked");
                }
                !turnraft::interrupt::stopped()
            })?
            .context("Preview cancelled. No copies were created.")?;
        Ok((items, catalog.issues))
    }

    fn select<'a>(&self, plan: &'a [ProjectItem]) -> Result<Batch<'a>> {
        let Self {
            ref to,
            copy_again,
            improved_only,
            hide_sensitive,
            ..
        } = *self;
        let confirming = self.dry_run || self.review.is_some();
        let skip_sensitive = self.skip_sensitive || improved_only || self.misplaced_only;
        let mut batch = Batch::default();
        let Batch {
            ready,
            hidden,
            exclusions,
            repeats,
            skipped,
            sensitive,
            previous,
            originals,
            duplicates,
        } = &mut batch;
        for item in plan {
            let include_repeat = copy_again
                || (improved_only && item.improvements.contains_key(to.as_str()))
                || (self.misplaced_only
                    && item.misplaced.get(to.as_str()) == Some(&turnraft::FolderIssue::Recreate));
            if let Some(winner) = item.duplicates.get(to.as_str()) {
                duplicates.insert(&item.key, winner);
            } else if let Some(id) = item.originals.get(to.as_str()).filter(|_| !copy_again) {
                originals.insert(&item.key, id);
            } else if let Some(id) = item.copies.get(to.as_str()).filter(|_| !include_repeat) {
                previous.insert(item.key.clone(), id.clone());
            } else if (improved_only || self.misplaced_only) && !include_repeat {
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
                ready.push(Selection {
                    key: item.key.clone(),
                    version: if let Some(token) = &item.filter_token {
                        if hide_sensitive {
                            hidden.insert(item.key.clone());
                        } else {
                            let count = item.preservation[to.as_str()].excluded_images;
                            exclusions.insert(item.key.clone(), (1..=count).collect());
                        }
                        token.clone()
                    } else if confirming {
                        let token = item
                            .review_token
                            .as_ref()
                            .context("Missing destination review")?;
                        format!("review:{token}")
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
        Ok(batch)
    }

    fn print_plan(&self, plan: &[ProjectItem], batch: &Batch<'_>) {
        let Batch {
            ready,
            duplicates,
            originals,
            previous,
            ..
        } = batch;
        let to = &self.to;
        let improved_only = self.improved_only;
        let skip_sensitive = self.skip_sensitive || improved_only || self.misplaced_only;
        for item in plan {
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
                    if item.misplaced.contains_key(to.as_str()) {
                        " (project folder mismatch)"
                    } else if item.listed.get(to.as_str()) == Some(&true) {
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
            let status = if item.project_required.contains(&to.as_str()) {
                super::project_hint(to)
            } else if self.misplaced_only
                && item.misplaced.get(to.as_str()) != Some(&turnraft::FolderIssue::Recreate)
            {
                "skipped (no verified copy to recreate)"
            } else if improved_only
                && item.targets.contains(&to.as_str())
                && !item.improvements.contains_key(to.as_str())
            {
                "skipped (no verified improvement)"
            } else if skip_sensitive
                && item.privacy.records > 0
                && item.targets.contains(&to.as_str())
            {
                "skipped (possible credentials)"
            } else if item.misplaced.contains_key(to.as_str()) {
                "ready (project folder mismatch, old copy kept)"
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
            plan.len() - ready.len()
        );
        if !improved_only && !self.misplaced_only && (!previous.is_empty() || !originals.is_empty())
        {
            println!(
                "{} with previous copies or originals. Use --copy-again to include them.",
                previous.len() + originals.len()
            );
        }
    }

    pub fn run(mut self, lib: &mut Library, json: bool) -> Result<()> {
        if self.misplaced_only {
            ensure!(
                matches!(self.to.as_str(), "claude" | "qoder-cli"),
                "--misplaced-only supports Claude Code and Qoder CLI"
            );
            ensure!(
                self.dry_run || self.review.is_some(),
                "Use --misplaced-only with --dry-run first, then confirm with --review TOKEN."
            );
        }
        let codex = super::copy_destination(lib, &self.to, self.profile.as_deref(), json)?;
        self.only.sort();
        let (plan, issues) = self.plan(lib)?;
        if !json && issues.total() > 0 {
            eprintln!("Incomplete source scan. Some entries may belong to other projects.");
            eprint!("{issues}");
        }
        let batch = self.select(&plan)?;
        let token = if self.dry_run || self.review.is_some() {
            let current = self.token(&batch.ready, codex.as_ref().map(|c| c.token.as_str()))?;
            ensure!(
                self.review.as_ref().is_none_or(|expected| expected == &current),
                "Project preview expired. Check the selection, options and destinations with --dry-run again. No copies were created."
            );
            Some(current)
        } else {
            None
        };
        ensure!(
            !turnraft::interrupt::stopped(),
            "Preview cancelled. No copies were created."
        );
        if !json {
            self.print_plan(&plan, &batch);
        }
        let Self {
            ref project,
            ref to,
            dry_run,
            improved_only,
            ..
        } = self;
        let Batch {
            ready,
            hidden,
            exclusions,
            repeats,
            skipped,
            sensitive,
            mut previous,
            originals,
            duplicates,
        } = batch;
        if dry_run {
            let token = token.context("Missing project review")?;
            if json {
                let selected: Vec<_> = ready.iter().map(|s| &s.key).collect();
                println!(
                    "{}",
                    serde_json::json!({
                        "project":project, "to":to, "items":plan, "ready":ready.len(),
                        "unreadable":issues.total(), "issues":issues,
                        "selected":selected, "skipped":skipped, "sensitive":sensitive,
                        "previous":previous, "originals":originals, "duplicates":duplicates,
                        "review":{"token":token,"codex":codex}
                    })
                );
            } else {
                println!("Confirm this selection with --review {token}");
            }
            return Ok(());
        }
        ensure!(
            !ready.is_empty()
                || !previous.is_empty()
                || !originals.is_empty()
                || !sensitive.is_empty()
                || ((improved_only || self.misplaced_only)
                    && plan.iter().any(|item| item.targets.contains(&to.as_str()))),
            "No eligible sessions for this project and destination"
        );
        let mut results = if ready.is_empty() {
            vec![]
        } else {
            let request = turnraft::ProjectCopy {
                project,
                to,
                items: &ready,
                repeats: &repeats,
                excluded: &exclusions,
                hidden: &hidden,
            };
            lib.copy_project_controlled(request, |p| {
                if self.progress {
                    use std::io::Write;
                    let _ = writeln!(
                        std::io::stderr().lock(),
                        "{}/{} processed, {} created, {} previous, {} failed",
                        p.processed(),
                        p.total,
                        p.created,
                        p.previous,
                        p.failed
                    );
                }
                !turnraft::interrupt::stopped()
            })?
        };
        let mut not_started = vec![];
        results.retain(|r| {
            if r.not_started {
                not_started.push(r.key.clone());
                return false;
            }
            if let Some(id) = &r.previous {
                if !json {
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
        if json {
            let mut report = serde_json::json!({"results":results,"skipped":skipped,"sensitive":sensitive,"previous":previous,"originals":originals,"duplicates":duplicates});
            report["unreadable"] = serde_json::json!(issues.total());
            report["issues"] = serde_json::to_value(issues)?;
            if !not_started.is_empty() {
                report["not_started"] = serde_json::json!(not_started);
            }
            println!("{report}");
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
        if !json {
            for key in &not_started {
                println!("{}  not started", key.escape_debug());
            }
        }
        ensure!(
            not_started.is_empty(),
            "Copy stopped with {} unstarted sessions. Completed copies were kept.",
            not_started.len()
        );
        ensure!(
            results.iter().all(|r| r.error.is_none()),
            "Some sessions failed. Check results before retrying."
        );
        Ok(())
    }
}
