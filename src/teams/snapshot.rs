//! Private read-only snapshots. Never create a missing store or follow
//! a redirected path. The raw hash pins a search result between passes.
use super::{bridge::Event, *};

const INVALID: &str = "Invalid team record";

pub(super) fn valid_id(id: &str) -> bool {
    Uuid::parse_str(id).is_ok_and(|uuid| !uuid.is_nil() && uuid.to_string() == id)
}

pub(super) fn load(path: &Path, home: &Path) -> Result<(Job, [u8; 32])> {
    let id = path
        .file_stem()
        .and_then(|name| name.to_str())
        .filter(|name| valid_id(name))
        .context(INVALID)?;
    crate::scan::check_directories(path, home)?;
    let (file, meta) = crate::open_transcript(path)?;
    ensure!(meta.len() < 8 * 1024 * 1024, INVALID);
    let mut bytes = Vec::with_capacity(meta.len() as usize);
    file.take(meta.len()).read_to_end(&mut bytes)?;
    let job: Job = serde_json::from_slice(&bytes)?;
    ensure!(
        job.id == id
            && valid_id(&job.team.id)
            && job.team.name.len() <= 200
            && runner::supports_client(runner::client(&job.team.lead)?),
        INVALID
    );
    if let Some(chat) = &job.chat {
        for event in &chat.events {
            if let Event::Delegate { to, call, .. } = event {
                ensure!(
                    *call > 0 && !to.starts_with('+') && bridge::target_client(to).is_some(),
                    INVALID
                );
            }
        }
    }
    Ok((job, Sha256::digest(&bytes).into()))
}
