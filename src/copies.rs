//! Local bookkeeping for batch retries. Never store paths, source IDs, titles
//! or message content. A claim precedes publication, so even a process killed
//! between the two operations cannot silently repeat a write.
pub mod check;
pub mod review;
use super::*;
use rusqlite::{params, Connection, OpenFlags, OptionalExtension};
use std::{fmt, sync::OnceLock, time::Duration};

#[derive(Default)]
pub(super) struct Journal {
    home: Option<PathBuf>,
    // Explicit Library::new users have no Turnraft home. Keep their receipts
    // scoped to the instance, without touching the user's own history.
    temporary: OnceLock<tempfile::TempDir>,
}

#[derive(Default)]
pub(super) struct Index {
    db: Option<Connection>,
    linked: bool,
    has_coverage: bool,
    has_checks: bool,
}
type Fingerprint = [u8; 32];

// A match rules out a gain. It never proves that the destination is
// unchanged, authorizes a write, or binds a source to a family.
struct Coverage {
    native_pairs: usize,
    images: usize,
}

impl Coverage {
    fn read(previous: &Chat) -> Option<Self> {
        // Count the actual blocks read back from the verified output. Text
        // placeholders, even ones that resemble tool calls, do not count.
        let mut calls = 0;
        let mut results = 0;
        let mut images = 0;
        for message in &previous.messages {
            images += message.image_count();
            match message.detail {
                Some(Detail::Call { .. }) => calls += 1,
                Some(Detail::Result { .. }) => results += 1,
                _ => {}
            }
        }
        (calls == results).then_some(Self {
            native_pairs: calls,
            images,
        })
    }

    fn fingerprint(&self, route: Route, id: &str) -> Result<Fingerprint> {
        digest((
            "coverage-v1",
            route.scope,
            id_digest(id),
            self.native_pairs,
            self.images,
        ))
    }
}

const LINKS: &str = "CREATE TABLE IF NOT EXISTS links(
    member BLOB PRIMARY KEY, family BLOB NOT NULL, home BLOB NOT NULL,
    original BLOB NOT NULL, depth INTEGER NOT NULL
) WITHOUT ROWID;
CREATE TABLE IF NOT EXISTS coverage(fingerprint BLOB PRIMARY KEY) WITHOUT ROWID;
CREATE TABLE IF NOT EXISTS copy_checks(stamp BLOB PRIMARY KEY, snapshot BLOB NOT NULL) WITHOUT ROWID;";

impl Journal {
    pub fn local(home: PathBuf) -> Self {
        Self {
            home: Some(home),
            ..Self::default()
        }
    }

    pub fn open(&self, write: bool) -> Result<Index> {
        let root = match &self.home {
            Some(home) => home.as_path(),
            None => {
                if write && self.temporary.get().is_none() {
                    let _ = self.temporary.set(tempfile::tempdir()?);
                }
                let Some(tmp) = self.temporary.get() else {
                    return Ok(Index::default());
                };
                tmp.path()
            }
        };
        ensure!(!root.is_symlink(), "Redirected copy history directory");
        let path = root.join("copies.sqlite");
        ensure!(!path.is_symlink(), "Redirected copy history file");
        if write {
            config::private_dir(root)?;
        } else if !path.try_exists()? {
            return Ok(Index::default());
        }
        let path = root.canonicalize()?.join("copies.sqlite");
        // Publish a fully initialized, private file. Concurrent previews must
        // never observe an empty SQLite database without the copies table.
        if write && !path.try_exists()? {
            let tmp = tempfile::NamedTempFile::new_in(path.parent().unwrap())?;
            {
                let db = Connection::open_with_flags(
                    tmp.path(),
                    OpenFlags::SQLITE_OPEN_READ_WRITE | OpenFlags::SQLITE_OPEN_NOFOLLOW,
                )?;
                db.execute_batch("CREATE TABLE copies(scope BLOB PRIMARY KEY, destination TEXT NOT NULL) WITHOUT ROWID;")?;
            }
            tmp.as_file().sync_all()?;
            if let Err(e) = tmp.persist_noclobber(&path) {
                if e.error.kind() != std::io::ErrorKind::AlreadyExists {
                    return Err(e.into());
                }
            }
            #[cfg(unix)]
            File::open(root)?.sync_all()?;
        }
        let flags = if write {
            OpenFlags::SQLITE_OPEN_READ_WRITE
        } else {
            OpenFlags::SQLITE_OPEN_READ_ONLY
        };
        let db = Connection::open_with_flags(path, flags | OpenFlags::SQLITE_OPEN_NOFOLLOW)?;
        db.busy_timeout(Duration::from_secs(3))?;
        db.prepare("SELECT destination FROM copies WHERE scope=?1")?;
        // Keep pre-0.36 receipts readable without migrating a dry run.
        if write {
            db.execute_batch(LINKS)?;
        }
        let (linked, has_coverage, has_checks) = db.query_row(
            "SELECT EXISTS(SELECT 1 FROM sqlite_master WHERE type='table' AND name='links'),
                    EXISTS(SELECT 1 FROM sqlite_master WHERE type='table' AND name='coverage'),
                    EXISTS(SELECT 1 FROM sqlite_master WHERE type='table' AND name='copy_checks')",
            [],
            |r| Ok((r.get(0)?, r.get(1)?, r.get(2)?)),
        )?;
        Ok(Index {
            db: Some(db),
            linked,
            has_coverage,
            has_checks,
        })
    }
}

#[derive(Debug)]
pub(super) struct Previous(pub String);
impl fmt::Display for Previous {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str("This version already has a copy record")
    }
}
impl std::error::Error for Previous {}

// A family is anchored to one exact native source version. Only a verified,
// unedited output inherits that family, even after multiple conversions.
#[derive(Clone, Copy, Default)]
pub(super) struct Family {
    pub id: Fingerprint,
    home: Fingerprint,
    original: Fingerprint,
    pub depth: u32,
}

#[derive(Clone, Copy, Default)]
pub(super) struct Route {
    family: Family,
    target: Fingerprint,
    scope: Fingerprint,
    legacy: Fingerprint,
}

fn digest(value: impl Serialize) -> Result<Fingerprint> {
    Ok(Sha256::digest(serde_json::to_vec(&value)?).into())
}

pub(super) fn id_digest(id: &str) -> Fingerprint {
    Sha256::digest(id.as_bytes()).into()
}

impl Library {
    fn copy_source_root(&self, app: &str) -> Result<PathBuf> {
        if app == "team" {
            return Ok(self
                .team_home
                .as_ref()
                .context("Team chat unavailable")?
                .join(".turnraft/teams")
                .canonicalize()?);
        }
        Ok(self
            .homes
            .get(app)
            .context("Missing source")?
            .canonicalize()?)
    }

    pub(super) fn family(&self, index: &Index, plan: &Preview) -> Result<Family> {
        let (app, id) = plan.key.split_once(':').context("Invalid source")?;
        let source = self.copy_source_root(app)?;
        let home = digest((app, source, &plan.chat.project))?;
        let original = id_digest(id);
        let content = if app == "team" || ADAPTERS.iter().any(|a| a.name() == app) {
            plan.chat.content_version()?
        } else {
            plan.version.clone()
        };
        let member = digest((home, original, content))?;
        if plan.hidden_records > 0 {
            return Ok(Family {
                id: digest((
                    "hide-sensitive-v1",
                    member,
                    &plan.version,
                    plan.hidden_records,
                ))?,
                home,
                original,
                depth: 0,
            });
        }
        if !plan.excluded.is_empty() {
            // A deliberate omission starts an independent branch. This branch
            // cannot inherit a full copy's receipt or replace it, even via a hop.
            return Ok(Family {
                id: digest(("image-selection-v1", member, &plan.excluded))?,
                home,
                original,
                depth: 0,
            });
        }
        if let Some(db) = index.links() {
            let row = db
                .query_row(
                    "SELECT family,home,original,depth FROM links WHERE member=?1",
                    [member],
                    |r| {
                        Ok(Family {
                            id: r.get(0)?,
                            home: r.get(1)?,
                            original: r.get(2)?,
                            depth: r.get(3)?,
                        })
                    },
                )
                .optional()?;
            if let Some(link) = row {
                return Ok(link);
            }
        }
        Ok(Family {
            id: member,
            home,
            original,
            depth: 0,
        })
    }

    pub(super) fn route(&self, plan: &Preview, family: Family, to: &str) -> Result<Route> {
        let (app, _) = plan.key.split_once(':').context("Invalid source")?;
        let source = self.copy_source_root(app)?;
        let destination = self
            .homes
            .get(to)
            .context("Missing destination")?
            .canonicalize()?;
        let target = digest((to, &destination, &plan.chat.project))?;
        let scope = digest(("v2", family.id, target))?;
        let legacy = digest((
            "v1",
            source,
            &plan.key,
            &plan.version,
            &plan.chat.project,
            to,
            destination,
        ))?;
        let legacy = if plan.hidden_records > 0 {
            digest(("hide-sensitive-v1", legacy, plan.hidden_records))?
        } else if plan.excluded.is_empty() {
            legacy
        } else {
            digest(("image-selection-v1", legacy, &plan.excluded))?
        };
        Ok(Route {
            family,
            target,
            scope,
            legacy,
        })
    }
}

impl Route {
    pub fn original(&self) -> Option<Fingerprint> {
        (self.family.depth > 0 && self.target == self.family.home).then_some(self.family.original)
    }
}

#[derive(Clone, Copy)]
pub(super) enum Policy<'a> {
    First,
    Always,
    Reviewed(&'a str),
    Return,
}

fn lookup(db: &Connection, scope: Fingerprint) -> Result<Option<String>> {
    Ok(db
        .query_row(
            "SELECT destination FROM copies WHERE scope=?1",
            [scope],
            |r| r.get(0),
        )
        .optional()?)
}

impl Index {
    fn links(&self) -> Option<&Connection> {
        self.db.as_ref().filter(|_| self.linked)
    }

    // Older receipts have no coverage index. Fall back to the full review
    // for those, and whenever a different writer retained fewer records.
    pub fn same_coverage(&self, route: Route, id: &str, plan: &Preservation) -> Result<bool> {
        let Some(db) = self.links().filter(|_| self.has_coverage) else {
            return Ok(false);
        };
        let expected = Coverage {
            native_pairs: plan.native_pairs,
            images: plan.images,
        };
        Ok(db.query_row(
            "SELECT EXISTS(SELECT 1 FROM coverage WHERE fingerprint=?1)",
            [expected.fingerprint(route, id)?],
            |r| r.get(0),
        )?)
    }
    pub fn available(&self) -> bool {
        self.db.is_some()
    }
    pub fn previous(&self, route: Route) -> Result<Option<String>> {
        let Some(db) = &self.db else { return Ok(None) };
        match lookup(db, route.scope)? {
            None => lookup(db, route.legacy),
            previous => Ok(previous),
        }
    }
    pub fn slot(&self, route: Route, policy: Policy<'_>) -> Result<Slot<'_>> {
        let old = self.previous(route)?;
        match (policy, &old) {
            (Policy::Always, _) => (),
            (Policy::Reviewed(expected), Some(id)) if expected == id => (),
            (_, Some(id)) => return Err(Previous(id.clone()).into()),
            (Policy::Return, None) if route.original().is_some() => (),
            (Policy::First, None) if route.original().is_none() => (),
            (Policy::First, None) => bail!(
                "This unchanged copy came from the destination. Review before copying it back."
            ),
            _ => bail!("Copy record changed. Review your selection again."),
        }
        Ok(Slot {
            team: None,
            db: self.db.as_ref().context("Copy history unavailable")?,
            route,
            old,
            unconditional: matches!(policy, Policy::Always),
        })
    }
}

pub(super) struct Slot<'a> {
    pub(super) team: Option<teams::Gate>,
    db: &'a Connection,
    route: Route,
    old: Option<String>,
    unconditional: bool,
}

impl Slot<'_> {
    fn transaction(&self) -> rusqlite::Result<rusqlite::Transaction<'_>> {
        rusqlite::Transaction::new_unchecked(self.db, rusqlite::TransactionBehavior::Immediate)
    }

    // Capture the target version from the exact bytes or uncommitted database
    // rows that passed verification. Both receipt keys and the link are atomic.
    pub fn publish(&self, id: &str, copy: &Chat, write: impl FnOnce() -> Result<()>) -> Result<()> {
        let Route {
            family,
            target,
            scope,
            legacy,
        } = self.route;
        let member = digest((target, id_digest(id), copy.content_version()?))?;
        let (stamp, snapshot) = check::snapshot(target, id, copy)?;
        let coverage = Coverage::read(copy)
            .filter(|c| c.native_pairs > 0 || c.images > 0)
            .map(|c| c.fingerprint(self.route, id))
            .transpose()?;
        let tx = self.transaction()?;
        let prior = [(scope, lookup(&tx, scope)?), (legacy, lookup(&tx, legacy)?)];
        let current = prior[0].1.as_ref().or(prior[1].1.as_ref());
        if !self.unconditional && current != self.old.as_ref() {
            if let Some(existing) = current {
                return Err(Previous(existing.clone()).into());
            }
            bail!("Copy record changed. Review your selection again.");
        }
        for key in [scope, legacy] {
            tx.execute(
                "INSERT OR REPLACE INTO copies(scope,destination) VALUES(?1,?2)",
                params![key, id],
            )?;
        }
        tx.execute(
            "INSERT INTO links(member,family,home,original,depth) VALUES(?1,?2,?3,?4,?5)",
            params![
                member,
                family.id,
                family.home,
                family.original,
                family.depth.checked_add(1).context("Invalid copy depth")?
            ],
        )?;
        tx.execute(
            "INSERT INTO copy_checks(stamp,snapshot) VALUES(?1,?2)",
            params![stamp, snapshot],
        )?;
        if let Some(hash) = coverage {
            tx.execute("INSERT INTO coverage(fingerprint) VALUES(?1)", [hash])?;
        }
        // Check after the destination reader has verified the exact output,
        // for both file and database writers. Hold until publication ends.
        let _guard = self
            .team
            .as_ref()
            .map(|gate| gate.check(true))
            .transpose()?;
        tx.commit()?;
        if let Err(error) = write() {
            // Leave later successful claims intact if another writer won.
            let tx = self.transaction()?;
            for (key, old) in prior {
                if let Some(old) = old {
                    tx.execute(
                        "UPDATE copies SET destination=?1 WHERE scope=?2 AND destination=?3",
                        params![old, key, id],
                    )?;
                } else {
                    tx.execute(
                        "DELETE FROM copies WHERE scope=?1 AND destination=?2",
                        params![key, id],
                    )?;
                }
            }
            tx.execute("DELETE FROM links WHERE member=?1", [member])?;
            tx.execute("DELETE FROM copy_checks WHERE stamp=?1", [stamp])?;
            if let Some(hash) = coverage {
                tx.execute("DELETE FROM coverage WHERE fingerprint=?1", [hash])?;
            }
            tx.commit()?;
            return Err(error);
        }
        Ok(())
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn failed_publication_does_not_consume_a_retry() {
        let log = Journal::default();
        let index = log.open(true).unwrap();
        let key = Route {
            scope: [7; 32],
            legacy: [8; 32],
            ..Default::default()
        };
        let copy = Chat {
            messages: vec![Message {
                origin: Default::default(),
                role: Role::User,
                text: String::new(),
                ts: None,
                detail: Some(Detail::Image {
                    mime: "image/gif".into(),
                    data: "private".into(),
                }),
            }],
            ..Default::default()
        };
        let report = Preservation {
            images: 1,
            ..Default::default()
        };
        let one = index.slot(key, Policy::First).unwrap();
        assert!(one
            .publish("failed", &copy, || bail!("simulated publish failure"))
            .is_err());
        assert!(index.previous(key).unwrap().is_none());
        assert!(!index.same_coverage(key, "failed", &report).unwrap());
        let count: usize = index
            .db
            .as_ref()
            .unwrap()
            .query_row("SELECT count(*) FROM copy_checks", [], |row| row.get(0))
            .unwrap();
        assert_eq!(count, 0);
        let second = index.slot(key, Policy::First).unwrap();
        let concurrent = index.slot(key, Policy::First).unwrap();
        second.publish("saved", &copy, || Ok(())).unwrap();
        assert!(index.same_coverage(key, "saved", &report).unwrap());
        assert!(!index
            .same_coverage(key, "saved", &Preservation::default())
            .unwrap());
        assert!(!index.same_coverage(key, "different", &report).unwrap());
        let e = concurrent
            .publish("duplicate", &copy, || panic!("duplicate published"))
            .unwrap_err();
        assert_eq!(e.downcast_ref::<Previous>().unwrap().0, "saved");
        let repeat = index.slot(key, Policy::Always).unwrap();
        assert!(repeat
            .publish("failed", &copy, || bail!("simulated failure"))
            .is_err());
        assert_eq!(index.previous(key).unwrap().unwrap(), "saved");
        let delayed = index.slot(key, Policy::Always).unwrap();
        let reviewed = index.slot(key, Policy::Reviewed("saved")).unwrap();
        let competing = index.slot(key, Policy::Reviewed("saved")).unwrap();
        reviewed.publish("next", &copy, || Ok(())).unwrap();
        let e = competing
            .publish("stale", &copy, || panic!("stale receipt replaced"))
            .unwrap_err();
        assert_eq!(e.downcast_ref::<Previous>().unwrap().0, "next");
        assert!(delayed
            .publish("failed", &copy, || bail!("simulated failure"))
            .is_err());
        assert_eq!(index.previous(key).unwrap().unwrap(), "next");
        assert!(index.slot(key, Policy::Reviewed("saved")).is_err());
        assert!(index
            .slot(Route::default(), Policy::Reviewed("missing"))
            .is_err());
    }
}
