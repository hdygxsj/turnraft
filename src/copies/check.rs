//! Check the published destination without re-reading the source. A new copy
//! can have a different projection (filters, writer version or a lossy hop).
use super::*;
use serde::Deserialize;

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize)]
#[serde(rename_all = "snake_case")]
pub enum CopyStatus {
    Match,
    Extended,
    Changed,
    Shorter,
    NoReceipt,
    Unavailable,
}

#[derive(Clone, Copy, Default, Serialize, Deserialize, PartialEq, Eq)]
pub struct CopyCounts {
    pub records: usize,
    pub messages: usize,
    pub calls: usize,
    pub results: usize,
    pub images: usize,
}

impl CopyCounts {
    fn observe(&mut self, m: &Message) {
        self.records += 1;
        self.images += m.image_count();
        match m.detail {
            Some(Detail::Call { .. }) => self.calls += 1,
            Some(Detail::Result { .. }) => self.results += 1,
            None => self.messages += 1,
            _ => {}
        }
    }
    fn read(records: &[Message]) -> Self {
        let mut counts = Self::default();
        for m in records {
            counts.observe(m);
        }
        counts
    }
}

/// Only normalized records following a verified copy. Image bytes remain local.
#[derive(Serialize)]
pub struct CopyAdditions {
    pub version: String,
    /// One-based position in the destination, including tool records.
    pub first_record: usize,
    /// Number of images before the first new record, for inspect_image.
    pub image_offset: usize,
    pub messages: Vec<Message>,
}

#[derive(Serialize)]
pub struct CopyCheck {
    pub status: CopyStatus,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub project_folder: Option<ProjectFolder>,
    pub saved: Option<CopyCounts>,
    pub current: Option<CopyCounts>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub added: Option<CopyCounts>,
    pub differences: Vec<&'static str>,
    pub legacy: bool,
}

impl CopyCheck {
    fn empty(status: CopyStatus) -> Self {
        Self {
            status,
            project_folder: None,
            saved: None,
            current: None,
            added: None,
            differences: vec![],
            legacy: false,
        }
    }
}

#[derive(Serialize, Deserialize)]
struct Snapshot {
    counts: CopyCounts,
    hashes: [Fingerprint; 4],
}

const GROUPS: [&str; 4] = ["messages", "calls", "results", "images"];

impl Snapshot {
    // Same record equality as verify(): ignore client timestamps, include
    // role, order, typed content and image bytes omitted by normal JSON.
    // Salt each category by destination. Store no per-message index.
    fn read(stamp: Fingerprint, records: &[Message]) -> Result<Self> {
        let mut hashes = GROUPS.map(|name| Sha256::new().chain_update(stamp).chain_update(name));
        let mut counts = CopyCounts::default();
        for (i, m) in records.iter().enumerate() {
            counts.observe(m);
            let group = match &m.detail {
                Some(Detail::Call { .. }) => 1,
                Some(Detail::Result { .. }) => 2,
                Some(Detail::Image { .. }) => 3,
                _ => 0,
            };
            serde_json::to_writer(&mut hashes[group], &(i, m.role, &m.text, &m.detail))?;
            let mut image = |position: usize, mime: &str, data: &str| -> Result<()> {
                serde_json::to_writer(&mut hashes[3], &(i, position, mime))?;
                hashes[3].update(Sha256::digest(data.as_bytes()));
                Ok(())
            };
            match &m.detail {
                Some(Detail::Image { mime, data }) => image(0, mime, data)?,
                Some(Detail::Result { blocks, .. }) => {
                    for (j, b) in blocks.iter().enumerate() {
                        if let ToolBlock::Image { mime, data } = b {
                            image(j, mime, data)?;
                        }
                    }
                }
                _ => {}
            }
        }
        Ok(Self {
            counts,
            hashes: hashes.map(|h| h.finalize().into()),
        })
    }

    fn compare(self, stamp: Fingerprint, records: &[Message]) -> Result<CopyCheck> {
        let n = self.counts.records;
        ensure!(n > 0, "Invalid copy receipt");
        let mut report = CopyCheck {
            saved: Some(self.counts),
            current: Some(CopyCounts::read(records)),
            ..CopyCheck::empty(CopyStatus::Shorter)
        };
        if records.len() < n {
            return Ok(report);
        }
        let prefix = Self::read(stamp, &records[..n])?;
        for (i, name) in GROUPS.iter().enumerate() {
            if prefix.hashes[i] != self.hashes[i] {
                report.differences.push(name);
            }
        }
        report.status = if !report.differences.is_empty() {
            CopyStatus::Changed
        } else {
            ensure!(prefix.counts == self.counts, "Invalid copy counts");
            if records.len() == n {
                CopyStatus::Match
            } else {
                report.added = Some(CopyCounts::read(&records[n..]));
                CopyStatus::Extended
            }
        };
        Ok(report)
    }
}

fn stamp(target: Fingerprint, id: &str) -> Result<Fingerprint> {
    digest(("copy-check-v1", target, id_digest(id)))
}

pub(super) fn snapshot(
    target: Fingerprint,
    id: &str,
    chat: &Chat,
) -> Result<(Fingerprint, Vec<u8>)> {
    let key = stamp(target, id)?;
    let snapshot = Snapshot::read(key, &chat.messages)?;
    Ok((key, serde_json::to_vec(&snapshot)?))
}

fn destination_parts(key: &str) -> Result<(&str, &str)> {
    let (app, id) = key.split_once(':').context("Invalid destination")?;
    ensure!(
        adapter(app).is_ok()
            || STORES
                .iter()
                .any(|s| s.name() == app && s.writer().is_some()),
        "Unsupported destination"
    );
    Ok((app, id))
}

impl Library {
    /// Read only destination chats. Preserve input order without reflecting
    /// supplied keys, paths, hashes, or any transcript content in the report.
    pub fn check_copies(&self, keys: &[String]) -> Result<Vec<CopyCheck>> {
        ensure!(!keys.is_empty(), "Specify a destination session");
        let index = self
            .journal
            .open(false)
            .map_err(|_| anyhow::anyhow!("Copy history unavailable"))?;
        let mut scan = Scan::new(self);
        Ok(keys
            .iter()
            .map(|key| {
                self.check_one(key, &index, &mut scan)
                    .unwrap_or_else(|_| CopyCheck::empty(CopyStatus::Unavailable))
            })
            .collect())
    }

    /// Verify and slice the same immutable read. Never accept a client-provided
    /// offset, or locate additions by totals alone after an edit.
    pub fn copy_additions(&self, key: &str) -> Result<CopyAdditions> {
        let (mut chat, version, saved) = self.verified_extension(key)?;
        Ok(CopyAdditions {
            version,
            first_record: saved.records + 1,
            image_offset: saved.images,
            messages: chat.messages.split_off(saved.records),
        })
    }

    pub(crate) fn verified_extension(&self, key: &str) -> Result<(Chat, String, CopyCounts)> {
        let index = self
            .journal
            .open(false)
            .map_err(|_| anyhow::anyhow!("Copy history unavailable"))?;
        let dest = destination_parts(key)?;
        let (chat, version) = Scan::new(self)
            .source(key, true)
            .map_err(|_| anyhow::anyhow!("Destination unavailable"))?;
        let check = self
            .check_destination(dest, &index, &chat)
            .map_err(|_| anyhow::anyhow!("Copy verification failed"))?;
        ensure!(
            check.status != CopyStatus::Match,
            "No added records in this copy"
        );
        ensure!(
            check.status == CopyStatus::Extended,
            "Cannot verify the original copied records"
        );
        Ok((chat, version, check.saved.context("Missing copy receipt")?))
    }

    fn check_one(&self, key: &str, index: &Index, scan: &mut Scan<'_>) -> Result<CopyCheck> {
        let dest = destination_parts(key)?;
        let (chat, _) = scan.inspect(key)?;
        let mut check = self.check_destination(dest, index, &chat)?;
        check.project_folder = scan.project_folder(key, &chat.project);
        Ok(check)
    }

    // A read-only source or a chat with no receipt has no provable
    // copied prefix. An edited receipt must remain distinguishable.
    pub(crate) fn copied_records(&self, key: &str, index: &Index, chat: &Chat) -> Result<usize> {
        let Ok(dest) = destination_parts(key) else {
            return Ok(0);
        };
        if !index.linked && !index.has_checks {
            return Ok(0);
        }
        let check = self.check_destination(dest, index, chat)?;
        match check.status {
            CopyStatus::Match | CopyStatus::Extended => {
                Ok(check.saved.context("Missing copy receipt")?.records)
            }
            CopyStatus::NoReceipt => Ok(0),
            _ => bail!("Cannot verify copied history"),
        }
    }

    fn check_destination(
        &self,
        (app, id): (&str, &str),
        index: &Index,
        chat: &Chat,
    ) -> Result<CopyCheck> {
        let home = self
            .homes
            .get(app)
            .context("Unknown destination")?
            .canonicalize()?;
        let target = digest((app, home, &chat.project))?;
        let key = stamp(target, id)?;
        if let Some(db) = index.db.as_ref().filter(|_| index.has_checks) {
            let stored: Option<Vec<u8>> = db
                .query_row(
                    "SELECT snapshot FROM copy_checks WHERE stamp=?1",
                    [key],
                    |row| row.get(0),
                )
                .optional()?;
            if let Some(bytes) = stored {
                let saved: Snapshot = serde_json::from_slice(&bytes)?;
                return saved.compare(key, &chat.messages);
            }
        }
        // Legacy links can prove an exact match only. A missing link cannot
        // distinguish an edited old copy from an unrelated conversation.
        if let Some(db) = index.links() {
            let member = digest((target, id_digest(id), chat.content_version()?))?;
            if db.query_row(
                "SELECT EXISTS(SELECT 1 FROM links WHERE member=?1)",
                [member],
                |r| r.get::<_, bool>(0),
            )? {
                let saved = Some(CopyCounts::read(&chat.messages));
                return Ok(CopyCheck {
                    saved,
                    current: saved,
                    legacy: true,
                    ..CopyCheck::empty(CopyStatus::Match)
                });
            }
        }
        Ok(CopyCheck::empty(CopyStatus::NoReceipt))
    }
}
