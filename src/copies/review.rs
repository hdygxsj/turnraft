//! Single-copy review. The destination transcript stays in Rust. Only inspect
//! IDs already associated with this exact source version and target project.
use super::*;

#[derive(Serialize)]
pub struct CopyReview {
    pub token: String,
    pub count: usize,
    pub preservation: Preservation,
    pub previous: Option<Related>,
    pub original: Option<Related>,
}

#[derive(Serialize)]
pub struct Related {
    pub id: Option<String>,
    pub status: &'static str,
    #[serde(skip)]
    revision: Option<String>,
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
        self.inspect_route(plan, to, &self.journal.open(false)?)
    }

    fn inspect_route(&self, plan: &Preview, to: &str, index: &Index) -> Result<CopyReview> {
        let app = plan
            .targets
            .iter()
            .copied()
            .find(|&name| name == to)
            .context("Destination unavailable")?;
        let family = self.family(index, plan)?;
        let route = self.route(plan, family, to)?;
        let project = &plan.chat.project;
        let mut scan = Scan::new(self);
        let origin_id = route
            .original()
            .map(|hash| scan.original(app, hash, project));
        let mut inspect = |id: Option<String>, original: bool| -> Result<Related> {
            let mut row = Related {
                id,
                status: "not_listed",
                revision: None,
            };
            let Some(id) = row.id.as_deref().filter(|id| scan.listed(app, id, project)) else {
                return Ok(row);
            };
            row.status = "unverified";
            let Ok((chat, _)) = scan.inspect(&format!("{app}:{id}"), |_| {}) else {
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
                let Some(db) = index.0.as_ref().filter(|_| index.1) else {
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
            row.status = if same { "unchanged" } else { "changed" };
            Ok(row)
        };
        let previous = index
            .previous(route)?
            .map(|id| inspect(Some(id), false))
            .transpose()?;
        let original = origin_id.map(|id| inspect(id, true)).transpose()?;
        // Bind the acknowledgement to both ends, including content changes
        // that leave a previously changed target in the same visible state.
        let token = format!(
            "{:x}",
            Sha256::digest(serde_json::to_vec(&(
                "single-v1",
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
            preservation: plan.preservation[to].clone(),
            token,
            previous,
            original,
        })
    }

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
