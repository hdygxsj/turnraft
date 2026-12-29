//! A local, bounded handoff from CLI invocations to the desktop inbox.
//! Labels are supplied by callers. They confer no permission to run actions.
use super::*;
use serde::Deserialize;
use std::collections::HashSet;

const LIMIT: usize = 100;
const WEEK_MS: i64 = 7 * 86_400_000;
const MAX_BYTES: u64 = 128 * 1024;
const INVALID: &str = "Invalid local notification queue";

#[derive(Clone, Copy, Serialize, Deserialize, clap::ValueEnum)]
#[serde(rename_all = "lowercase")]
pub enum NoticeLevel {
    Info,
    Success,
    Warning,
}

#[derive(Serialize)]
pub struct NoticeReceipt {
    pub id: Uuid,
    pub time: i64,
    pub masked: bool,
}

#[derive(Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
struct Notice {
    id: Uuid,
    app: String,
    title: String,
    level: NoticeLevel,
    time: i64,
}

fn line(text: &str, limit: usize) -> bool {
    text.len() <= 4 * limit
        && !text.trim().is_empty()
        && text.chars().count() <= limit
        && !text.chars().any(|c| {
            c.is_control()
                || matches!(c, '\u{061c}' | '\u{200b}' | '\u{200e}' | '\u{200f}'
                    | '\u{2028}'..='\u{202e}' | '\u{2066}'..='\u{2069}' | '\u{feff}')
        })
}

fn fields(app: &str, title: &str) -> Result<(String, String)> {
    ensure!(
        line(app, 48) && redact_credentials(app) == app,
        "Use a non-sensitive single-line app name of 1–48 characters"
    );
    ensure!(
        line(title, 160),
        "Use a single-line title of 1–160 characters"
    );
    let title = redact_credentials(title.trim());
    let clean = if line(&title, 160) {
        title.into_owned()
    } else {
        "[REDACTED]".into()
    };
    Ok((app.trim().to_owned(), clean))
}

#[cfg(unix)]
fn check_private(meta: &fs::Metadata, private: bool) -> Result<()> {
    use std::os::unix::fs::MetadataExt;
    let disallowed = if private { 0o077 } else { 0o022 };
    // SAFETY: geteuid takes no arguments and always returns the effective UID.
    ensure!(
        meta.uid() == unsafe { libc::geteuid() } && meta.mode() & disallowed == 0,
        "Unsafe local notification permissions"
    );
    ensure!(meta.is_dir() || meta.nlink() == 1, INVALID);
    Ok(())
}

fn directory(create: bool) -> Result<Option<PathBuf>> {
    let mut dir = dirs::home_dir().context("Cannot locate home directory")?;
    ensure!(dir.is_absolute(), INVALID);
    for name in [".turnraft", "inbox"] {
        dir.push(name);
        if create {
            config::private_dir(&dir)?;
        }
        match dir.symlink_metadata() {
            Ok(meta) => {
                ensure!(meta.is_dir(), INVALID);
                #[cfg(unix)]
                check_private(&meta, name == "inbox")?;
            }
            Err(e) if e.kind() == std::io::ErrorKind::NotFound => return Ok(None),
            Err(e) => return Err(e.into()),
        }
    }
    Ok(Some(dir))
}

fn lock(dir: &Path) -> Result<File> {
    let path = dir.join("pending.lock");
    ensure!(!path.is_symlink(), INVALID);
    let mut opts = File::options();
    opts.read(true).write(true).create(true).truncate(false);
    #[cfg(unix)]
    {
        use std::os::unix::fs::OpenOptionsExt;
        opts.mode(0o600)
            .custom_flags(libc::O_NOFOLLOW | libc::O_NONBLOCK);
    }
    let file = opts.open(path)?;
    let meta = file.metadata()?;
    ensure!(meta.is_file(), INVALID);
    #[cfg(unix)]
    check_private(&meta, true)?;
    let started = std::time::Instant::now();
    loop {
        match file.try_lock() {
            Ok(()) => return Ok(file),
            Err(std::fs::TryLockError::WouldBlock) if started.elapsed().as_secs() < 3 => {
                std::thread::sleep(std::time::Duration::from_millis(10))
            }
            Err(e) => return Err(e).context("Local notification queue is busy"),
        }
    }
}

fn read(path: &Path) -> Result<Vec<Notice>> {
    if !path.is_symlink() && !path.try_exists()? {
        return Ok(vec![]);
    }
    let (file, meta) = open_transcript(path)?;
    #[cfg(unix)]
    check_private(&meta, true)?;
    ensure!(meta.len() <= MAX_BYTES, INVALID);
    let mut raw = vec![];
    file.take(MAX_BYTES + 1).read_to_end(&mut raw)?;
    ensure!(raw.len() as u64 == meta.len(), INVALID);
    let mut items: Vec<Notice> =
        serde_json::from_slice(&raw).map_err(|_| anyhow::anyhow!(INVALID))?;
    ensure!(items.len() <= LIMIT, INVALID);
    let mut seen = HashSet::new();
    for item in &mut items {
        ensure!(
            seen.insert(item.id)
                && (1..=8_640_000_000_000_000).contains(&item.time)
                && item.id.get_version_num() == 4,
            INVALID
        );
        (item.app, item.title) = fields(&item.app, &item.title)?;
    }
    Ok(items)
}

// The lock belongs to a separate inode so atomic replacement of the data
// cannot let another process enter a read-modify-write operation early.
fn update<T>(post: bool, apply: impl FnOnce(&mut Vec<Notice>, i64) -> T) -> Result<T> {
    let Some(dir) = directory(post)? else {
        ensure!(!post, INVALID);
        return Ok(apply(&mut vec![], Utc::now().timestamp_millis()));
    };
    let _guard = lock(&dir)?;
    let path = dir.join("pending.json");
    let mut items = read(&path)?;
    let now = Utc::now().timestamp_millis();
    let original = items.len();
    items.retain(|item| item.time > now - WEEK_MS);
    let result = apply(&mut items, now);
    if post || original != items.len() {
        // Evict by arrival order even after a clock correction. Only sort
        // for display so an accepted notification can never evict itself.
        items.drain(..items.len().saturating_sub(LIMIT));
        config::write_file(&path, &serde_json::to_vec(&items)?, None)?;
    }
    Ok(result)
}

pub fn post_notice(app: &str, title: &str, level: NoticeLevel) -> Result<NoticeReceipt> {
    let (app, clean) = fields(app, title)?;
    let masked = clean != title.trim();
    update(true, |items, time| {
        let id = Uuid::new_v4();
        items.push(Notice {
            id,
            app,
            title: clean,
            level,
            time,
        });
        NoticeReceipt { id, time, masked }
    })
}

pub(super) fn run(req: &Value) -> Result<Value> {
    match req["action"].as_str() {
        Some("list") => update(false, |items, _| {
            let mut display = items.iter().collect::<Vec<_>>();
            display.sort_by_key(|item| item.time);
            json!({"items":display})
        }),
        Some("ack") => {
            let ids = req["ids"]
                .as_array()
                .filter(|v| v.len() <= LIMIT)
                .context("Invalid notification IDs")?;
            let ids = ids
                .iter()
                .map(|v| {
                    let id = v.as_str().context("Invalid notification ID")?;
                    let parsed = Uuid::parse_str(id).context("Invalid notification ID")?;
                    ensure!(parsed.to_string() == id, "Invalid notification ID");
                    Ok(parsed)
                })
                .collect::<Result<HashSet<_>>>()?;
            update(false, |items, _| {
                let count = items.len();
                items.retain(|item| !ids.contains(&item.id));
                json!({"removed":count-items.len()})
            })
        }
        _ => bail!("Unsupported notification operation"),
    }
}
