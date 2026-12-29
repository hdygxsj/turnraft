//! Batch plans contain metadata only. Each conversation is validated and
//! published independently, so one bad transcript need not lose other copies.
use crate::{copies::Policy, Library, Receipt, Skipped};
use anyhow::{ensure, Context, Result};
use serde::{Deserialize, Serialize};
use std::{
    collections::{BTreeMap, HashMap, HashSet},
    path::Path,
};

#[derive(Clone, Copy)]
pub enum ProjectFilter {
    Full,
    WithoutImages,
    HideSensitive,
}

/// Optional destination-specific checks for a project preview.
pub struct ProjectDestination<'a> {
    pub to: &'a str,
    pub filter: ProjectFilter,
    pub include_repeats: bool,
}

#[derive(Serialize)]
pub struct ProjectItem {
    /// Previous copies found outside the current native project folder.
    #[serde(skip_serializing_if = "BTreeMap::is_empty")]
    pub misplaced: BTreeMap<&'static str, crate::FolderIssue>,
    /// Present in Turnraft's scan, independently of the native folder check.
    pub listed: BTreeMap<&'static str, bool>,
    /// Unchanged descendants returning to their original store. Null means
    /// the original ID cannot be resolved in the current project list.
    pub originals: BTreeMap<&'static str, Option<String>>,
    /// Other selected sources from the same version yield one copy per target.
    pub duplicates: BTreeMap<&'static str, String>,
    #[serde(skip)]
    family: Option<crate::copies::Family>,
    /// For a project-wide filter, keep the reviewed destination
    /// separate from the source version used by image inspection.
    #[serde(skip)]
    pub filter_token: Option<String>,
    /// Single-copy confirmation for the requested target. The CLI only
    /// exposes an aggregate token for the selected rows.
    #[serde(skip)]
    pub review_token: Option<String>,
    /// Include the destination-bound review only for verified improvements.
    #[serde(skip_serializing_if = "BTreeMap::is_empty")]
    pub improvements: BTreeMap<&'static str, crate::CopyReview>,
    pub copies: BTreeMap<&'static str, String>,
    pub preservation: BTreeMap<&'static str, crate::Preservation>,
    pub key: String,
    pub version: String,
    pub targets: Vec<&'static str>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub opencode_project_required: Option<bool>,
    #[serde(skip_serializing_if = "Vec::is_empty")]
    pub project_required: Vec<&'static str>,
    pub count: usize,
    pub skipped: Skipped,
    pub privacy: crate::Privacy,
    pub issue: Option<String>,
}

#[derive(Serialize, Deserialize)]
pub struct Selection {
    pub key: String,
    pub version: String,
}

#[derive(Serialize)]
pub struct Outcome {
    /// The job stopped at a session boundary before this row was attempted.
    #[serde(skip_serializing_if = "std::ops::Not::not")]
    pub not_started: bool,
    pub previous: Option<String>,
    pub key: String,
    pub receipt: Option<Receipt>,
    pub error: Option<String>,
}

/// One reviewed selection. Filters and repeat approvals are bound to source keys.
pub struct ProjectCopy<'a> {
    pub project: &'a Path,
    pub to: &'a str,
    pub items: &'a [Selection],
    pub repeats: &'a HashMap<String, String>,
    pub excluded: &'a HashMap<String, Vec<usize>>,
    pub hidden: &'a HashSet<String>,
}

/// Counts only. Never stream source IDs, titles or message text over the progress channel.
#[derive(Clone, Copy, Default, Debug, PartialEq, Eq, Serialize)]
pub struct ProjectProgress {
    pub total: usize,
    pub created: usize,
    pub previous: usize,
    pub failed: usize,
}

impl ProjectProgress {
    pub fn processed(&self) -> usize {
        self.created + self.previous + self.failed
    }
}

fn validate<'a>(project: &Path, keys: impl Iterator<Item = &'a str>) -> Result<()> {
    ensure!(
        project.is_absolute() && project.parent().is_some(),
        "Choose an absolute project folder."
    );
    let mut seen = HashSet::new();
    for key in keys {
        ensure!(seen.insert(key), "Duplicate session in selection");
    }
    ensure!(!seen.is_empty(), "Select at least one session");
    Ok(())
}

impl Library {
    pub fn preview_project(&self, project: &Path, keys: &[String]) -> Result<Vec<ProjectItem>> {
        self.preview_project_controlled(project, keys, None, |_, _| true)?
            .context("Project preview cancelled")
    }

    pub fn preview_project_without_images(
        &self,
        project: &Path,
        keys: &[String],
        to: &str,
    ) -> Result<Vec<ProjectItem>> {
        self.preview_project_for(project, keys, to, ProjectFilter::WithoutImages, false)
    }

    pub fn preview_project_hiding_sensitive(
        &self,
        project: &Path,
        keys: &[String],
        to: &str,
    ) -> Result<Vec<ProjectItem>> {
        self.preview_project_for(project, keys, to, ProjectFilter::HideSensitive, false)
    }

    /// Capture the same destination state as a single-copy review while
    /// the source is in memory. Skipped previous copies keep the fast path.
    pub fn preview_project_for(
        &self,
        project: &Path,
        keys: &[String],
        to: &str,
        filter: ProjectFilter,
        include_repeats: bool,
    ) -> Result<Vec<ProjectItem>> {
        self.preview_project_controlled(
            project,
            keys,
            Some(ProjectDestination {
                to,
                filter,
                include_repeats,
            }),
            |_, _| true,
        )?
        .context("Project preview cancelled")
    }

    /// Report (checked, total) at session boundaries. A cancelled preview
    /// returns None, never a partial plan or a token for a smaller selection.
    pub fn preview_project_controlled(
        &self,
        project: &Path,
        keys: &[String],
        destination: Option<ProjectDestination<'_>>,
        mut proceed: impl FnMut(usize, usize) -> bool,
    ) -> Result<Option<Vec<ProjectItem>>> {
        validate(project, keys.iter().map(String::as_str))?;
        if !proceed(0, keys.len()) {
            return Ok(None);
        }
        let index = self.journal.open(false)?;
        let mut items = Vec::with_capacity(keys.len());
        let mut scan = crate::Scan::new(self);
        for key in keys {
            let result = scan.preview(key).and_then(|p| {
                ensure!(
                    p.chat.project == project,
                    "Session belongs to another project"
                );
                let p = match destination.as_ref().map(|d| d.filter) {
                    Some(ProjectFilter::HideSensitive) => p.hiding_sensitive()?,
                    Some(ProjectFilter::WithoutImages) => p.excluding_all()?,
                    _ => p,
                };
                let filtered = !p.excluded.is_empty() || p.hidden_records > 0;
                let mut review_token = None;
                let mut improvements = BTreeMap::new();
                let mut copies = BTreeMap::new();
                let mut misplaced = BTreeMap::new();
                let mut listed = BTreeMap::new();
                let mut originals = BTreeMap::new();
                let mut family = None;
                if (index.available() || destination.is_some()) && !p.targets.is_empty() {
                    let source = self.family(&index, &p)?;
                    family = Some(source);
                    for &to in &p.targets {
                        let requested = destination.as_ref().filter(|d| d.to == to);
                        if !index.available() && requested.is_none() {
                            continue;
                        }
                        let route = self.route(&p, source, to)?;
                        let previous = index.previous(route)?;
                        let repeat = previous.is_some() || route.original().is_some();
                        let confirm =
                            requested.is_some_and(|d| filtered || !repeat || d.include_repeats);
                        let compare = match &previous {
                            Some(id) if !confirm && route.can_compare(&p, to) => {
                                !index.same_coverage(route, id, &p.preservation[to])?
                            }
                            _ => false,
                        };
                        let wrong_folder = previous.as_ref().is_some_and(|id| {
                            scan.project_folder(&format!("{to}:{id}"), project)
                                == Some(crate::ProjectFolder::Misplaced)
                        });
                        if confirm || compare || wrong_folder {
                            let review =
                                route.review(&p, to, &index, &mut scan, previous.clone())?;
                            if let Some(row) = review.previous.as_ref().or(review.original.as_ref())
                            {
                                listed.insert(to, row.status != "not_listed");
                            }
                            if let Some(issue) =
                                review.previous.as_ref().and_then(|r| r.folder_issue)
                            {
                                misplaced.insert(to, issue);
                            }
                            if requested.is_some() {
                                review_token = Some(review.token.clone());
                            }
                            if review.gain.is_some() {
                                improvements.insert(to, review);
                            }
                        }
                        if let Some(id) = previous {
                            listed
                                .entry(to)
                                .or_insert_with(|| scan.listed(to, &id, project));
                            copies.insert(to, id);
                        } else if let Some(digest) = route.original() {
                            let id = scan.original(to, digest, project);
                            listed.entry(to).or_insert(id.is_some());
                            originals.insert(to, id);
                        }
                    }
                }
                Ok(ProjectItem {
                    originals,
                    duplicates: BTreeMap::new(),
                    family,
                    filter_token: if filtered { review_token.clone() } else { None },
                    review_token,
                    misplaced,
                    listed,
                    copies,
                    improvements,
                    key: key.clone(),
                    version: p.version,
                    targets: p.targets,
                    opencode_project_required: p.opencode_project_required,
                    project_required: p.project_required,
                    count: p.chat.text_count(),
                    preservation: p.preservation,
                    skipped: p.chat.skipped,
                    privacy: p.privacy,
                    issue: p.blocked.map(str::to_owned),
                })
            });
            items.push(result.unwrap_or_else(|e| ProjectItem {
                originals: BTreeMap::new(),
                duplicates: BTreeMap::new(),
                family: None,
                filter_token: None,
                review_token: None,
                misplaced: Default::default(),
                listed: Default::default(),
                copies: Default::default(),
                improvements: Default::default(),
                key: key.clone(),
                version: String::new(),
                targets: vec![],
                opencode_project_required: None,
                project_required: Vec::new(),
                count: 0,
                preservation: Default::default(),
                skipped: Skipped::default(),
                privacy: Default::default(),
                issue: Some(e.to_string()),
            }));
            if !proceed(items.len(), keys.len()) {
                return Ok(None);
            }
        }
        // Prefer the original source to a copy that may have lost a tool or
        // image on the way. Never combine unrelated sessions by title or text.
        let mut chosen = HashMap::new();
        for (i, item) in items.iter().enumerate() {
            let Some(family) = item.family else { continue };
            for &to in &item.targets {
                let rank = (family.depth, i);
                let best = chosen.entry((family.id, to)).or_insert(rank);
                *best = rank.min(*best);
            }
        }
        for item in &mut items {
            let Some(family) = item.family else { continue };
            for &to in &item.targets {
                let winner = chosen[&(family.id, to)].1;
                if keys[winner] != item.key {
                    item.duplicates.insert(to, keys[winner].clone());
                }
            }
        }
        Ok(Some(items))
    }

    /// Resolve only the previous copies explicitly checked in the desktop
    /// picker, without parsing all destinations during initial discovery.
    pub fn review_project_repeats(
        &self,
        project: &Path,
        to: &str,
        items: &[Selection],
    ) -> Result<BTreeMap<String, crate::CopyReview>> {
        validate(project, items.iter().map(|s| s.key.as_str()))?;
        let index = self.journal.open(false)?;
        let mut scan = crate::Scan::new(self);
        let mut reviews = BTreeMap::new();
        for item in items {
            let plan = scan.preview(&item.key)?;
            ensure!(
                plan.chat.project == project && plan.version == item.version,
                "Copy preview expired. Check the project and source again."
            );
            let review = self.review_in(&plan, to, &index, &mut scan)?;
            ensure!(
                review.has_record(),
                "Copy record changed. Review your selection again."
            );
            reviews.insert(item.key.clone(), review);
        }
        Ok(reviews)
    }

    pub fn migrate_project(
        &self,
        project: &Path,
        to: &str,
        items: &[Selection],
    ) -> Result<Vec<Outcome>> {
        self.copy_project(project, to, items, false)
    }

    pub fn copy_project(
        &self,
        project: &Path,
        to: &str,
        items: &[Selection],
        again: bool,
    ) -> Result<Vec<Outcome>> {
        self.run_project(
            ProjectCopy {
                project,
                to,
                items,
                repeats: &HashMap::new(),
                excluded: &HashMap::new(),
                hidden: &HashSet::new(),
            },
            again,
            |_| true,
        )
    }

    /// Only explicitly checked rows can replace their exact previous receipt.
    /// Newly copied sessions that appeared during confirmation are skipped.
    pub fn copy_reviewed_project(
        &self,
        project: &Path,
        to: &str,
        items: &[Selection],
        repeats: &HashMap<String, String>,
    ) -> Result<Vec<Outcome>> {
        self.copy_project_excluding(project, to, items, repeats, &HashMap::new())
    }

    /// An image-filtered row carries its single-copy review token instead of
    /// the raw version. Dropping or changing the exclusion list fails closed.
    pub fn copy_project_excluding(
        &self,
        project: &Path,
        to: &str,
        items: &[Selection],
        repeats: &HashMap<String, String>,
        excluded: &HashMap<String, Vec<usize>>,
    ) -> Result<Vec<Outcome>> {
        self.copy_project_filtered(project, to, items, repeats, excluded, &HashSet::new())
    }

    pub fn copy_project_filtered(
        &self,
        project: &Path,
        to: &str,
        items: &[Selection],
        repeats: &HashMap<String, String>,
        excluded: &HashMap<String, Vec<usize>>,
        hidden: &HashSet<String>,
    ) -> Result<Vec<Outcome>> {
        self.copy_project_controlled(
            ProjectCopy {
                project,
                to,
                items,
                repeats,
                excluded,
                hidden,
            },
            |_| true,
        )
    }

    /// Return false from the callback to stop before the next session.
    /// The returned outcomes always cover the entire selection in order.
    pub fn copy_project_controlled(
        &self,
        batch: ProjectCopy<'_>,
        proceed: impl FnMut(ProjectProgress) -> bool,
    ) -> Result<Vec<Outcome>> {
        self.run_project(batch, false, proceed)
    }

    fn run_project(
        &self,
        batch: ProjectCopy<'_>,
        again: bool,
        mut proceed: impl FnMut(ProjectProgress) -> bool,
    ) -> Result<Vec<Outcome>> {
        let ProjectCopy {
            project,
            to,
            items,
            repeats,
            excluded,
            hidden,
        } = batch;
        validate(project, items.iter().map(|s| s.key.as_str()))?;
        let keys: HashSet<_> = items.iter().map(|s| &s.key).collect();
        ensure!(
            hidden
                .iter()
                .all(|key| keys.contains(key) && !excluded.contains_key(key)),
            "Unexpected or conflicting copy filters"
        );
        ensure!(
            excluded
                .iter()
                .all(|(k, v)| keys.contains(k) && !v.is_empty()),
            "Unexpected image selection"
        );
        ensure!(
            repeats.keys().all(|k| keys.contains(k)),
            "Unexpected repeat selection"
        );
        let mut progress = ProjectProgress {
            total: items.len(),
            ..Default::default()
        };
        let mut results = Vec::with_capacity(items.len());
        if proceed(progress) {
            let index = self.journal.open(true)?;
            let mut scan = crate::Scan::new(self);
            for s in items {
                let policy = match repeats.get(&s.key) {
                    _ if again => Policy::Always,
                    Some(id) if id == "@origin" => Policy::Return,
                    Some(id) => Policy::Reviewed(id),
                    None => Policy::First,
                };
                let result = scan.recheck(&s.key).and_then(|plan| {
                    ensure!(
                        plan.chat.project == project,
                        "Session belongs to another project"
                    );
                    // Explicit confirmations bind the source and destination.
                    // The single-copy token also covers any reported gain.
                    let compared = s.version.strip_prefix("review:");
                    if hidden.contains(&s.key)
                        || excluded.contains_key(&s.key)
                        || compared.is_some()
                    {
                        let plan = if hidden.contains(&s.key) {
                            ensure!(
                                plan.privacy.records > 0,
                                "Copy preview expired. Review the source again."
                            );
                            plan.hiding_sensitive()?
                        } else if let Some(indices) = excluded.get(&s.key) {
                            plan.excluding(indices)?
                        } else {
                            plan
                        };
                        let review = self.review_copy(&plan, to)?;
                        ensure!(
                            compared.unwrap_or(&s.version) == review.token,
                            "Copy preview expired. Review the source and destination again."
                        );
                        let version = plan.version.clone();
                        self.publish(plan, to, &version, &index, policy)
                    } else {
                        self.publish(plan, to, &s.version, &index, policy)
                    }
                });
                results.push(match result {
                    Ok(receipt) => {
                        progress.created += 1;
                        Outcome {
                            not_started: false,
                            previous: None,
                            key: s.key.clone(),
                            receipt: Some(receipt),
                            error: None,
                        }
                    }
                    Err(e) => {
                        let previous = e
                            .downcast_ref::<crate::copies::Previous>()
                            .map(|p| p.0.clone());
                        if previous.is_some() {
                            progress.previous += 1;
                        } else {
                            progress.failed += 1;
                        }
                        Outcome {
                            not_started: false,
                            key: s.key.clone(),
                            receipt: None,
                            error: previous.is_none().then(|| e.to_string()),
                            previous,
                        }
                    }
                });
                // Only signal after publication and its receipt transaction have finished.
                if !proceed(progress) {
                    break;
                }
            }
        }
        results.extend(items[results.len()..].iter().map(|s| Outcome {
            not_started: true,
            key: s.key.clone(),
            receipt: None,
            previous: None,
            error: None,
        }));
        Ok(results)
    }
}
