//! Snapshot inventory and explicit retention. Only metadata leaves this module.
//! Restoring paused MCP servers reads their off:<name> snapshots directly.
use super::*;
use std::{collections::HashSet, io::Read};

const KEEP: usize = 5;
const LIMIT: u64 = 48 * 1024 * 1024;

pub(super) fn load(c: &Config, id: &str) -> Result<(Snapshot, Vec<u8>)> {
    let uuid = Uuid::parse_str(id)?;
    ensure!(uuid.to_string() == id, "Invalid snapshot ID");
    let path = directory(c)?.join(id);
    let meta = path.symlink_metadata()?;
    ensure!(meta.is_file() && meta.len() < LIMIT, "Invalid snapshot");
    let mut options = File::options();
    options.read(true);
    #[cfg(unix)]
    {
        use std::os::unix::fs::OpenOptionsExt;
        options.custom_flags(libc::O_NOFOLLOW | libc::O_NONBLOCK);
        use std::os::unix::fs::MetadataExt;
        ensure!(meta.nlink() == 1, "Linked snapshot");
    }
    let file = options.open(path)?;
    ensure!(file.metadata()?.is_file(), "Invalid snapshot");
    let mut raw = vec![];
    file.take(LIMIT).read_to_end(&mut raw)?;
    ensure!(raw.len() as u64 == meta.len(), "Snapshot changed");
    let x: Snapshot =
        serde_json::from_slice(&raw).map_err(|_| anyhow::anyhow!("Invalid snapshot"))?;
    ensure!(x.path == c.path, "Settings path changed");
    ensure!(
        x.time > 0 && x.time <= 8_640_000_000_000_000,
        "Invalid snapshot time"
    );
    Ok((x, raw))
}

#[derive(Serialize)]
struct Record {
    id: String,
    time: i64,
    reason: String,
    bytes: Option<usize>,
    stored_bytes: usize,
    protected: Option<&'static str>,
    duplicate: bool,
    matches_current: bool,
    #[serde(skip)]
    contents: String,
    #[serde(skip)]
    revision: String,
}

fn scan(c: &Config, current: Option<&str>) -> Result<(Vec<Record>, usize)> {
    let dir = directory(c)?;
    let mut rows = vec![];
    let mut skipped = 0;
    if dir.try_exists()? {
        for file in fs::read_dir(dir)? {
            let id = file?.file_name().to_string_lossy().into_owned();
            let Ok((s, raw)) = load(c, &id) else {
                skipped += 1;
                continue;
            };
            let protected = match s.reason.as_str() {
                "manual" => Some("manual"),
                r if r.starts_with("off:") => Some("mcp"),
                "switch" | "api-reset" | "api-restore" | "restore" | "edit" | "toggle" | "env"
                | "add" | "copy" | "copy_set" => None,
                _ => Some("unknown"),
            };
            // Identical native text can still represent distinct active API backups.
            let contents = digest(Some(&serde_json::to_string(&(&s.body, &s.active))?));
            rows.push(Record {
                id,
                time: s.time,
                reason: s.reason,
                bytes: s.body.as_ref().map(String::len),
                stored_bytes: raw.len(),
                protected,
                duplicate: false,
                matches_current: s.body.as_deref() == current,
                contents,
                revision: format!("{:x}", Sha256::digest(&raw)),
            });
        }
    }
    rows.sort_by(|a, b| b.time.cmp(&a.time).then_with(|| b.id.cmp(&a.id)));
    let mut seen = HashSet::new();
    let mut automatic = 0;
    for row in &mut rows {
        row.duplicate = !seen.insert(row.contents.clone());
        if row.protected.is_none() {
            automatic += 1;
            if automatic <= KEEP {
                row.protected = Some("recent");
            }
        }
    }
    Ok((rows, skipped))
}

pub(super) fn history(c: &Config) -> Result<Vec<Value>> {
    let (rows, _) = scan(c, None)?;
    Ok(rows
        .into_iter()
        .map(|r| json!({"id":r.id,"time":r.time,"reason":r.reason,"bytes":r.bytes}))
        .collect())
}

pub(super) fn run(c: &Config, req: &Value) -> Result<Value> {
    let clean = req["op"] == "clean_backups";
    // Serialize cleanup with API writes and MCP toggles, without opening or
    // reconciling the active profile state as a side effect of housekeeping.
    let _guard = clean.then(|| c.acquire()).transpose()?;
    let current = read_native(&c.path)?;
    let (rows, skipped) = scan(c, current.as_deref())?;
    let bytes = rows.iter().map(|r| r.stored_bytes).sum::<usize>();
    if !clean {
        return Ok(json!({"path":c.path,"items":rows,"bytes":bytes,"skipped":skipped}));
    }
    let policy = req["policy"].as_str().context("Select a cleanup policy")?;
    let days = match policy {
        "older-30" => Some(30),
        "older-90" => Some(90),
        "duplicates" => None,
        _ => bail!("Unknown cleanup policy"),
    };
    let now = Utc::now().timestamp_millis();
    let candidates: Vec<_> = rows
        .iter()
        .filter(|r| {
            r.protected.is_none()
                && days.map_or(r.duplicate, |n: i64| r.time < now - n * 86_400_000)
        })
        .collect();
    let revisions: Vec<_> = rows.iter().map(|r| (&r.id, &r.revision)).collect();
    let ids: Vec<_> = candidates.iter().map(|r| &r.id).collect();
    let version = digest(Some(&serde_json::to_string(&(
        "clean_backups",
        &c.path,
        policy,
        digest(current.as_deref()),
        revisions,
        skipped,
        ids,
    ))?));
    let bytes = candidates.iter().map(|r| r.stored_bytes).sum::<usize>();
    let mut removed = 0;
    let mut freed = 0;
    let mut failed = vec![];
    if !req["version"].is_null() {
        ensure!(req["version"] == version, "Snapshot preview expired");
        let selected: HashSet<String> = if req["ids"].is_null() {
            candidates.iter().map(|r| r.id.clone()).collect()
        } else {
            serde_json::from_value(req["ids"].clone()).context("Invalid selection")?
        };
        ensure!(
            !selected.is_empty()
                && candidates
                    .iter()
                    .filter(|r| selected.contains(&r.id))
                    .count()
                    == selected.len(),
            "Invalid selection"
        );
        for row in candidates.iter().filter(|r| selected.contains(&r.id)) {
            // A failed recheck or unlink leaves that snapshot untouched and
            // returns an explicit partial report, including successful removals.
            let unlink = || -> Result<()> {
                let (_, raw) = load(c, &row.id)?;
                ensure!(
                    format!("{:x}", Sha256::digest(raw)) == row.revision,
                    "Snapshot changed"
                );
                fs::remove_file(directory(c)?.join(&row.id))?;
                Ok(())
            };
            if unlink().is_ok() {
                removed += 1;
                freed += row.stored_bytes;
            } else {
                failed.push(&row.id);
            }
        }
    }
    Ok(
        json!({"path":c.path,"policy":policy,"version":version,"items":candidates,
        "bytes":bytes,"skipped":skipped,"removed":removed,"freed":freed,"failed":failed}),
    )
}

#[cfg(test)]
mod tests {
    use super::*;
    fn config(dir: &Path) -> Config {
        Config {
            app: "codex".into(),
            storage: dir.join("local/codex.json"),
            path: dir.join("config.toml"),
            layers: vec![],
        }
    }
    fn seed(c: &Config, time: i64, text: &str, active: Option<Backup>) -> String {
        let id = Uuid::new_v4().to_string();
        let dir = directory(c).unwrap();
        private_dir(&dir).unwrap();
        let entry = Snapshot {
            path: c.path.clone(),
            body: Some(text.into()),
            time,
            reason: "switch".into(),
            active,
        };
        fs::write(dir.join(&id), serde_json::to_vec(&entry).unwrap()).unwrap();
        id
    }
    #[test]
    fn duplicate_identity_includes_profile_state_and_protects_recent_copies() {
        let temp = tempfile::tempdir().unwrap();
        let c = config(temp.path());
        let first = seed(&c, 1, "secret", None);
        let active = Backup {
            opencode_format: None,
            path: c.path.clone(),
            active: "saved".into(),
            original: Some("original".into()),
            hash: "other".into(),
            managed: None,
        };
        seed(&c, 2, "secret", Some(active));
        for n in 3..=7 {
            seed(&c, n, "secret", None);
        }
        let req = json!({"op":"clean_backups","policy":"duplicates"});
        let preview = run(&c, &req).unwrap();
        assert_eq!(preview["items"].as_array().unwrap().len(), 1);
        assert_eq!(preview["items"][0]["id"], first);
        assert!(!preview.to_string().contains("secret"));
        assert!(!preview.to_string().contains("original"));
    }
    #[test]
    fn stale_catalog_changed_body_and_unlisted_ids_cannot_authorize_deletion() {
        let temp = tempfile::tempdir().unwrap();
        let c = config(temp.path());
        fs::write(&c.path, "model='now'").unwrap();
        let records: Vec<_> = (1..10).map(|n| seed(&c, n, "original", None)).collect();
        let preview = || {
            let mut req = json!({"op":"clean_backups","policy":"older-90"});
            req["version"] = run(&c, &req).unwrap()["version"].clone();
            req
        };
        let req = preview();
        seed(&c, 11, "extra", None);
        assert!(run(&c, &req).is_err());
        let req = preview();
        let dir = directory(&c).unwrap();
        let path = dir.join(&records[0]);
        fs::write(
            &path,
            fs::read_to_string(&path)
                .unwrap()
                .replace("original", "modified"),
        )
        .unwrap();
        assert!(run(&c, &req).is_err());
        let mut req = preview();
        fs::write(&c.path, "model='edit'").unwrap();
        assert!(run(&c, &req).is_err());
        req = preview();
        req["ids"] = json!([records[0], records[8]]);
        assert!(run(&c, &req).is_err());
        assert_eq!(fs::read_dir(&dir).unwrap().count(), 10);
        req["ids"] = json!([records[0]]);
        assert_eq!(run(&c, &req).unwrap()["removed"], 1);
        assert!(!path.exists() && dir.join(&records[1]).exists());
        assert!(run(&c, &req).is_err());
        assert_eq!(fs::read_to_string(&c.path).unwrap(), "model='edit'");
        assert!(!c.storage.exists());
    }
    #[cfg(unix)]
    #[test]
    fn skip_broken_linked_foreign_or_aliased_snapshots() {
        use std::os::unix::fs::symlink;
        let temp = tempfile::tempdir().unwrap();
        let c = config(temp.path());
        let id = seed(&c, 1, "sensitive", None);
        let dir = directory(&c).unwrap();
        let new = || dir.join(Uuid::new_v4().to_string());
        symlink(dir.join(&id), new()).unwrap();
        fs::write(new(), "invalid").unwrap();
        fs::write(new(), r#"{"path":"/foreign","time":1,"reason":"restore"}"#).unwrap();
        fs::write(dir.join(id.replace('-', "")), "bad alias").unwrap();
        let catalog = run(&c, &json!({"op":"backups"})).unwrap();
        assert_eq!(catalog["skipped"], 4);
        assert_eq!(catalog["items"].as_array().unwrap().len(), 1);
        fs::rename(&dir, temp.path().join("moved")).unwrap();
        symlink(temp.path().join("moved"), &dir).unwrap();
        assert!(run(&c, &json!({"op":"clean_backups","policy":"older-30"})).is_err());
    }
}
