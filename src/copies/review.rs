//! Single-copy review. The destination transcript stays in Rust. Only inspect
//! IDs already associated with this exact source version and target project.
use super::*;

#[derive(Serialize)]
pub struct CopyReview {
    pub token: String,
    pub count: usize,
    pub preservation: Preservation,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub gain: Option<CopyGain>,
    pub previous: Option<Related>,
    pub original: Option<Related>,
}

/// Advice only. Creating a separate copy always needs explicit selection.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize)]
#[serde(rename_all = "snake_case")]
pub enum FolderIssue {
    Recreate,
    Changed,
    Review,
}

#[derive(Serialize)]
pub struct Related {
    #[serde(skip_serializing_if = "Option::is_none")]
    pub folder_issue: Option<FolderIssue>,
    pub id: Option<String>,
    pub status: &'static str,
    #[serde(skip)]
    revision: Option<String>,
}

#[derive(Serialize)]
pub struct CopyGain {
    pub native_pairs: usize,
    pub images: usize,
}

impl CopyGain {
    fn compared_to(plan: &Preservation, previous: &Chat) -> Option<Self> {
        let old = Coverage::read(previous)?;
        // Do not suggest an upgrade if either dimension would regress.
        let native_pairs = plan.native_pairs.checked_sub(old.native_pairs)?;
        let images = plan.images.checked_sub(old.images)?;
        (native_pairs > 0 || images > 0).then_some(Self {
            native_pairs,
            images,
        })
    }
}

impl CopyReview {
    pub fn has_record(&self) -> bool {
        self.previous.is_some() || self.original.is_some()
    }
    fn policy(&self) -> Policy<'_> {
        if let Some(id) = self.previous.as_ref().and_then(|r| r.id.as_deref()) {
            Policy::Reviewed(id)
        } else if self.original.is_some() {
            Policy::Return
        } else {
            Policy::First
        }
    }
}

impl Library {
    pub fn review_selection(&self, key: &str, to: &str, version: &str) -> Result<CopyReview> {
        self.review_excluding(key, to, version, &[])
    }

    pub fn review_excluding(
        &self,
        key: &str,
        to: &str,
        version: &str,
        excluded: &[usize],
    ) -> Result<CopyReview> {
        self.review_filtered(key, to, version, excluded, false)
    }

    pub fn review_filtered(
        &self,
        key: &str,
        to: &str,
        version: &str,
        excluded: &[usize],
        hide_sensitive: bool,
    ) -> Result<CopyReview> {
        let plan = self.preview_filtered(key, excluded, hide_sensitive)?;
        ensure!(
            plan.version == version,
            "The source changed. Refresh and review the new messages."
        );
        self.review_copy(&plan, to)
    }

    pub fn review_copy(&self, plan: &Preview, to: &str) -> Result<CopyReview> {
        self.review_in(plan, to, &self.journal.open(false)?, &mut Scan::new(self))
    }

    pub(crate) fn review_in(
        &self,
        plan: &Preview,
        to: &str,
        index: &Index,
        scan: &mut Scan<'_>,
    ) -> Result<CopyReview> {
        let app = plan
            .targets
            .iter()
            .copied()
            .find(|&name| name == to)
            .context("Destination unavailable")?;
        let route = self.route(plan, self.family(index, plan)?, to)?;
        route.review(plan, app, index, scan, index.previous(route)?)
    }
}

impl Route {
    pub(crate) fn can_compare(self, plan: &Preview, to: &str) -> bool {
        let report = &plan.preservation[to];
        self.family.depth == 0
            && plan.hidden_records == 0
            && plan.excluded.is_empty()
            && (report.native_pairs > 0 || report.images > 0)
    }

    pub(crate) fn review(
        self,
        plan: &Preview,
        app: &'static str,
        index: &Index,
        scan: &mut Scan<'_>,
        previous_id: Option<String>,
    ) -> Result<CopyReview> {
        let route = self;
        let family = route.family;
        let project = &plan.chat.project;
        let mut gain = None;
        let origin_id = route
            .original()
            .map(|hash| scan.original(app, hash, project));
        let mut inspect = |id: Option<String>, original: bool| -> Result<Related> {
            let mut row = Related {
                folder_issue: None,
                id,
                status: "not_listed",
                revision: None,
            };
            let Some(id) = row.id.as_deref().filter(|id| scan.listed(app, id, project)) else {
                return Ok(row);
            };
            row.status = "unverified";
            let key = format!("{app}:{id}");
            if !original && scan.project_folder(&key, project) == Some(ProjectFolder::Misplaced) {
                row.folder_issue = Some(FolderIssue::Review);
            }
            let Ok((chat, _)) = scan.inspect(&key) else {
                return Ok(row);
            };
            if chat.project != *project {
                row.status = "not_listed";
                return Ok(row);
            }
            let content = chat.content_version()?;
            let member = digest((route.target, id_digest(id), &content))?;
            row.revision = Some(content);
            let same = if original {
                member == family.id
            } else {
                let Some(db) = index.links() else {
                    return Ok(row);
                };
                // A legacy directional receipt has no verified output version.
                if lookup(db, route.scope)?.as_deref() != Some(id) {
                    return Ok(row);
                }
                db.query_row(
                    "SELECT EXISTS(SELECT 1 FROM links WHERE member=?1 AND family=?2)",
                    params![member, family.id],
                    |r| r.get::<_, bool>(0),
                )?
            };
            if same && !original && route.can_compare(plan, app) {
                gain = CopyGain::compared_to(&plan.preservation[app], &chat);
            }
            row.status = if same { "unchanged" } else { "changed" };
            if row.folder_issue.is_some() {
                if !same {
                    row.folder_issue = Some(FolderIssue::Changed);
                } else if family.depth == 0
                    && plan.privacy.records == 0
                    && plan.hidden_records == 0
                    && plan.excluded.is_empty()
                {
                    // A descendant may have lost records along the way.
                    // Only the unchanged original can be selected in bulk.
                    row.folder_issue = Some(FolderIssue::Recreate);
                }
            }
            Ok(row)
        };
        let previous = previous_id.map(|id| inspect(Some(id), false)).transpose()?;
        let original = origin_id.map(|id| inspect(id, true)).transpose()?;
        // Bind the acknowledgement to both ends, including content changes
        // that leave a previously changed target in the same visible state.
        let token = format!(
            "{:x}",
            Sha256::digest(serde_json::to_vec(&(
                "single-v4",
                plan.folders.get(app),
                &plan.version,
                &plan.preservation[app],
                &gain,
                route.scope,
                route.legacy,
                &previous,
                &original,
                previous.as_ref().and_then(|r| r.revision.as_ref()),
                original.as_ref().and_then(|r| r.revision.as_ref()),
            ))?)
        );
        Ok(CopyReview {
            count: plan.chat.text_count(),
            preservation: plan.preservation[app].clone(),
            token,
            gain,
            previous,
            original,
        })
    }
}

impl Library {
    pub fn copy_reviewed(&self, key: &str, to: &str, token: &str) -> Result<Receipt> {
        self.copy_excluding(key, to, token, &[])
    }

    pub fn copy_excluding(
        &self,
        key: &str,
        to: &str,
        token: &str,
        excluded: &[usize],
    ) -> Result<Receipt> {
        self.copy_filtered(key, to, token, excluded, false)
    }

    pub fn copy_filtered(
        &self,
        key: &str,
        to: &str,
        token: &str,
        excluded: &[usize],
        hide_sensitive: bool,
    ) -> Result<Receipt> {
        let plan = self.preview_filtered(key, excluded, hide_sensitive)?;
        let review = self.review_copy(&plan, to)?;
        ensure!(
            review.token == token,
            "Copy preview expired. Review the source and destination again."
        );
        let version = plan.version.clone();
        self.publish(
            plan,
            to,
            &version,
            &self.journal.open(true)?,
            review.policy(),
        )
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    #[test]
    fn reviewed_improvement_expires_on_continuation_and_never_replaces_a_chat() -> Result<()> {
        let tmp = tempfile::tempdir()?;
        let project = tmp.path().canonicalize()?;
        let lib = Library::new(project.join("claude"), project.join("codex"));
        let (id, old) = (Uuid::new_v4(), Uuid::new_v4());
        let key = format!("codex:{id}");
        let source = project.join(format!(
            "codex/sessions/2026/12/19/rollout-check-{id}.jsonl"
        ));
        let destination = project.join(format!("claude/projects/test/{old}.jsonl"));
        for path in [&source, &destination] {
            fs::create_dir_all(path.parent().unwrap())?;
        }
        let records = [
            json!({"type":"session_meta","payload":{"id":id,"cwd":project}}),
            json!({"type":"response_item","payload":{"type":"message","role":"user","content":"review"}}),
            json!({"type":"response_item","payload":{"type":"function_call","name":"read","call_id":"a","arguments":"{}"}}),
            json!({"type":"response_item","payload":{"type":"function_call_output","call_id":"a","output":"done"}}),
        ];
        fs::write(&source, records.map(|r| r.to_string()).join("\n"))?;
        let row = |role: &str, text: &str| {
            json!({"type":role,"sessionId":old,"cwd":project,
            "uuid":Uuid::new_v4(),"message":{"role":role,"content":text}})
        };
        let text = format!(
            "{}\n{}\n",
            row("user", "review"),
            row("assistant", "[Turnraft history · tool read] done")
        );
        fs::write(&destination, &text)?;

        // Model a verified historical writer which flattened the pair to text.
        let plan = lib.preview(&key)?;
        let old_chat = lib.preview(&format!("claude:{old}"))?.chat;
        let index = lib.journal.open(true)?;
        let route = lib.route(&plan, lib.family(&index, &plan)?, "claude")?;
        index
            .slot(route, Policy::First)?
            .publish(&old.to_string(), &old_chat, || Ok(()))?;

        let single = lib.review_copy(&plan, "claude")?;
        let batch = || lib.preview_project(&project, std::slice::from_ref(&key));
        let preview = batch()?;
        let review = &preview[0].improvements["claude"];
        assert_eq!(review.token, single.token);
        assert_eq!(review.gain.as_ref().unwrap().native_pairs, 1);
        let selected = [Selection {
            key: key.clone(),
            version: format!("review:{}", review.token),
        }];
        let repeats = HashMap::from([(key.clone(), old.to_string())]);
        let write = || lib.copy_reviewed_project(&project, "claude", &selected, &repeats);
        let continued = format!("{text}{}\n", row("user", "private continuation"));
        fs::write(&destination, &continued)?;
        let changed = batch()?;
        assert!(changed[0].improvements.is_empty());
        assert!(!serde_json::to_string(&changed)?.contains("private continuation"));
        assert!(write()?[0].error.as_deref().unwrap().contains("expired"));
        assert_eq!(fs::read_to_string(&destination)?, continued);
        assert_eq!(lib.list().sessions.len(), 2);

        fs::write(&destination, &text)?;
        let result = write()?;
        let receipt = result[0].receipt.as_ref().unwrap();
        assert_eq!(receipt.preservation.native_pairs, 1);
        assert_ne!(receipt.id, old.to_string());
        assert_eq!(fs::read_to_string(&destination)?, text);
        assert!(batch()?[0].improvements.is_empty());
        assert!(lib.review_copy(&plan, "claude")?.gain.is_none());
        assert!(write()?[0].receipt.is_none());
        assert_eq!(lib.list().sessions.len(), 3);
        Ok(())
    }
}
