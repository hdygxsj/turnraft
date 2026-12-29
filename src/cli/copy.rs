//! One-session CLI copies. Keep command-line decisions distinct from the
//! shared library's source review, which also backs desktop and project rows.
use super::{copy_destination, describe, describe_gain, messages, skipped_records};
use anyhow::{ensure, Context, Result};
use serde::Serialize;
use serde_json::json;
use sha2::{Digest, Sha256};
use turnraft::{CodexCopyTarget, CopyReview, Library, Preview};

#[derive(clap::Args)]
pub struct CopyArgs {
    /// Session key or team:RUN_ID for a finished Turnraft group chat
    pub session: String,
    #[arg(long)]
    to: String,
    /// Use NAME.config.toml for this Codex copy without changing config.toml
    #[arg(long)]
    profile: Option<String>,
    /// Preview a copy or skip decision without writing
    #[arg(long)]
    dry_run: bool,
    #[command(flatten)]
    options: Options,
    /// Include the original transcript in JSON dry runs. May expose secrets.
    #[arg(long, requires_all=["dry_run","json"])]
    include_messages: bool,
    /// Replace --dry-run with --review TOKEN, keeping all copy options unchanged
    #[arg(long, conflicts_with = "dry_run", value_name = "TOKEN")]
    review: Option<String>,
}

// A filter can be a no-op today. It still belongs to the user's decision.
#[derive(clap::Args, Serialize)]
struct Options {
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
}

#[derive(Clone, Copy, Serialize)]
#[serde(rename_all = "snake_case")]
enum Skip {
    Sensitive,
    Existing,
}

impl Skip {
    fn label(self) -> &'static str {
        match self {
            Self::Sensitive => "possible credentials detected (--skip-sensitive)",
            Self::Existing => "previous copy or original found (--if-new)",
        }
    }
}

impl CopyArgs {
    fn approval(
        &self,
        source: &CopyReview,
        target: Option<&CodexCopyTarget>,
        skip: Option<Skip>,
    ) -> Result<String> {
        let input = (
            "copy-cli-v1",
            env!("CARGO_PKG_VERSION"),
            &self.session,
            &self.to,
            &self.options,
            &source.token,
            target.map(|t| &t.token),
            skip,
        );
        Ok(format!("{:x}", Sha256::digest(serde_json::to_vec(&input)?)))
    }

    fn print_plan(&self, plan: &Preview, checked: Option<&CopyReview>, skip: Option<Skip>) {
        let to = &self.to;
        if let Some(check) = checked {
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
                    if r.folder_issue.is_some() {
                        super::print_folder_check(Some(turnraft::ProjectFolder::Misplaced));
                    }
                }
            }
        }
        if let Some(reason) = skip {
            let action = if self.dry_run {
                "Dry run: would skip"
            } else {
                "Skipped"
            };
            println!("{action} — {}. No copy created.", reason.label());
            return;
        }
        if plan.privacy.records > 0 {
            eprintln!(
                "Possible credentials in {} records. {}",
                plan.privacy.records,
                if self.options.hide_sensitive {
                    "Matching records, linked tools and all images are withheld. Review remaining text."
                } else {
                    "Copies preserve the original text."
                }
            );
        }
        if let Some(check) = checked {
            describe_gain(check);
        }
        if self.dry_run {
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
            if self.dry_run {
                println!("{note}");
            } else {
                eprintln!("{note}");
            }
        }
        if let Some(check) = checked.filter(|_| self.dry_run) {
            println!(
                "Keep all copy options and replace --dry-run with --review {}",
                check.token
            );
        }
    }

    pub fn run(mut self, lib: &mut Library, json: bool) -> Result<()> {
        let session = &self.session;
        let to = &self.to;
        self.options.exclude_image.sort_unstable();
        let options = &self.options;
        ensure!(
            options.exclude_image.is_empty() || self.dry_run || self.review.is_some(),
            "Use --dry-run first, then repeat --exclude-image with --review TOKEN."
        );
        let plan = if options.exclude_all_images {
            lib.preview(session)?.excluding_all()?
        } else {
            lib.preview_filtered(session, &options.exclude_image, options.hide_sensitive)?
        };
        ensure!(
            !plan.project_required.contains(&to.as_str()),
            "{}",
            super::project_hint(to)
        );
        ensure!(
            to != "opencode" || plan.opencode_project_required.is_none(),
            "No unique OpenCode project. Open this directory in OpenCode and verify its project mapping first."
        );
        ensure!(
            plan.targets.contains(&to.as_str()),
            "Destination unavailable ({})",
            plan.blocked.unwrap_or("unsupported destination")
        );
        let codex = copy_destination(lib, to, self.profile.as_deref(), json)?;
        let mut checked = if self.dry_run
            || self.review.is_some()
            || options.if_new
            || options.hide_sensitive
            || options.exclude_all_images
        {
            Some(lib.review_copy(&plan, to)?)
        } else {
            None
        };
        let skip = if options.skip_sensitive && plan.privacy.records > 0 {
            Some(Skip::Sensitive)
        } else if options.if_new && checked.as_ref().is_some_and(CopyReview::has_record) {
            Some(Skip::Existing)
        } else {
            None
        };
        let source_token = if let Some(check) = &mut checked {
            let approval = self.approval(check, codex.as_ref(), skip)?;
            ensure!(
                self.review.as_ref().is_none_or(|expected| expected == &approval),
                "Copy preview expired. Repeat --dry-run with the same session, destination and copy options. No copy created."
            );
            Some(std::mem::replace(&mut check.token, approval))
        } else {
            None
        };
        if !json {
            self.print_plan(&plan, checked.as_ref(), skip);
        }
        if self.dry_run {
            if json {
                let mut result = json!({
                    "key": plan.key, "version": plan.version, "count": plan.chat.text_count(),
                    "skipped": plan.chat.skipped, "targets": plan.targets, "blocked": plan.blocked,
                    "privacy": plan.privacy, "preservation": plan.preservation,
                    "review": checked.context("Missing copy review")?,
                    "would_create": skip.is_none()
                });
                result["review"]["to"] = json!(to);
                result["review"]["options"] = json!(options);
                if let Some(reason) = skip {
                    result["reason"] = json!(reason);
                }
                if let Some(target) = codex {
                    result["review"]["codex"] = serde_json::to_value(target)?;
                }
                if self.include_messages {
                    result["chat"] = serde_json::to_value(&plan.chat)?;
                }
                println!("{result}");
            }
            return Ok(());
        }
        if let Some(reason) = skip {
            if json {
                println!(
                    "{}",
                    json!({"created":false,"review":checked,"reason":reason,"privacy":plan.privacy})
                );
            }
            return Ok(());
        }
        let exclude_image = if options.hide_sensitive {
            vec![]
        } else {
            plan.excluded_images().to_vec()
        };
        let version = plan.version;
        drop(plan.chat);
        let r = if let Some(token) = source_token {
            lib.copy_filtered(session, to, &token, &exclude_image, options.hide_sensitive)?
        } else {
            lib.migrate(session, to, &version)?
        };
        if json {
            let mut response = serde_json::to_value(&r)?;
            if options.if_new || options.skip_sensitive {
                response["created"] = true.into();
            }
            println!("{response}");
        } else {
            println!(
                "Copied {} to {}:{}\nProject: {}",
                messages(r.count),
                r.app,
                r.id,
                r.project.to_string_lossy().escape_debug()
            );
        }
        Ok(())
    }
}
