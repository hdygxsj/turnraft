//! An explicitly chosen group chat is a portable transcript, never an
//! executable agent, a live native thread or a member's private history.
use super::{bridge::Event, *};
use crate::{Chat, Library, Message, Role};

const INVALID: &str = "Team chat unavailable";
const BUSY: &str = "Finish the team chat before copying or exporting";

// Only fixed labels and validated routing keys go to the preview header.
#[derive(Serialize)]
#[serde(tag = "kind", rename_all = "lowercase")]
pub enum TeamRecord {
    User,
    Lead { agent: String },
    Task { agent: String, call: usize },
    Report { agent: String, call: usize },
    Stopped,
}

pub(crate) struct Source {
    pub chat: Chat,
    pub records: Vec<TeamRecord>,
    pub version: String,
    pub team_version: String,
    pub team_name: String,
}

// Kept inside Rust until the copy or export is ready for publication.
pub(crate) struct Gate {
    home: PathBuf,
    id: String,
    version: String,
}

impl Library {
    pub(crate) fn team_source(&self, id: &str) -> Result<Source> {
        let (source, _guard) = read(self.team_home.as_deref().context(INVALID)?, id)?;
        Ok(source)
    }

    pub(crate) fn team_gate(&self, key: &str, version: &str) -> Result<Option<Gate>> {
        let Some(id) = key.strip_prefix("team:") else {
            return Ok(None);
        };
        Ok(Some(Gate {
            home: self.team_home.clone().context(INVALID)?,
            id: id.to_owned(),
            version: version.to_owned(),
        }))
    }
}

impl Gate {
    pub(crate) fn check(&self, copying: bool) -> Result<Option<File>> {
        let (source, guard) = read(&self.home, &self.id)?;
        ensure!(
            self.version == source.version && (!copying || same_workspace(&source.chat.project)),
            "The source changed. Refresh and review the new messages."
        );
        Ok(guard)
    }
}

pub(crate) fn same_workspace(project: &Path) -> bool {
    project.is_dir() && project.canonicalize().is_ok_and(|dir| dir == project)
}

fn read(home: &Path, id: &str) -> Result<(Source, Option<File>)> {
    ensure!(snapshot::valid_id(id), INVALID);
    let path = home.join(".turnraft/teams").join(format!("{id}.run"));
    crate::scan::check_directories(&path, home).map_err(|_| anyhow::anyhow!(INVALID))?;
    // Only a previously acquired, now idle lock distinguishes an interrupted
    // worker from an unverified running record. Never create a missing lock.
    let active = path.with_extension("active");
    let guard = match active.symlink_metadata() {
        Err(err) if err.kind() == std::io::ErrorKind::NotFound => None,
        Ok(meta) if meta.is_file() => {
            let (file, _) =
                crate::open_transcript(&active).map_err(|_| anyhow::anyhow!(INVALID))?;
            file.try_lock_shared().map_err(|_| anyhow::anyhow!(BUSY))?;
            Some(file)
        }
        _ => bail!(INVALID),
    };
    let (job, _) = snapshot::load(&path, home).map_err(|_| anyhow::anyhow!(INVALID))?;
    ensure!(
        job.chat.is_some() && !job.team.name.trim().is_empty(),
        INVALID
    );
    ensure!(
        matches!(
            job.state.as_str(),
            "done" | "failed" | "cancelled" | "interrupted"
        ) || (job.running() && guard.is_some()),
        BUSY
    );
    let project = &job.team.workspace;
    ensure!(
        project.is_absolute()
            && project.parent().is_some()
            && !project
                .components()
                .any(|p| matches!(p, std::path::Component::ParentDir)),
        INVALID
    );
    let (chat, records) = job.portable_chat()?;
    // Match show.version before any optional revision of an external thread.
    let team_version = digest(&job)?;
    let version = digest(&(
        "turnraft-team-history-v1",
        home,
        &team_version,
        chat.content_version()?,
    ))?;
    Ok((
        Source {
            chat,
            records,
            version,
            team_version,
            team_name: job.team.name,
        },
        guard,
    ))
}

fn history(label: &str, body: &str) -> Message {
    let mut text = format!("[Turnraft history · {label}]");
    if !body.is_empty() {
        text.push('\n');
        text.push_str(body);
    }
    Message::plain(Role::Assistant, text, None)
}

impl Job {
    fn portable_chat(&self) -> Result<(Chat, Vec<TeamRecord>)> {
        let chat = self.chat.as_ref().context(INVALID)?;
        let events = &chat.events;
        ensure!(
            matches!(events.first(), Some(Event::User {text, ..}) if !text.trim().is_empty()),
            INVALID
        );
        let mut messages = Vec::new();
        let mut records = Vec::new();
        let mut previous = 0;
        for (index, event) in events.iter().enumerate() {
            let (record, message) = match event {
                Event::User { text, .. } => (
                    TeamRecord::User,
                    Message::plain(Role::User, text.clone(), None),
                ),
                Event::Reply {
                    text,
                    skipped_call,
                    skipped_calls,
                } => {
                    let mut label = format!("Lead {}", self.team.lead);
                    for n in skipped_call.iter().chain(skipped_calls) {
                        label.push_str(&format!(" · skipped #{n}"));
                    }
                    (
                        TeamRecord::Lead {
                            agent: self.team.lead.clone(),
                        },
                        history(&label, text),
                    )
                }
                Event::Delegate {
                    to,
                    call,
                    task,
                    retry_of,
                } => {
                    ensure!(*call > previous && to != &self.team.lead, INVALID);
                    if let Some(original) = retry_of {
                        ensure!(*original != 0 && *original == previous, INVALID);
                    }
                    previous = *call;
                    // A proposed task can be cancelled before approval. Use
                    // execution evidence, never the presence of a role or ID.
                    let ran = match events.get(index + 1) {
                        Some(Event::Report { call: n, from, .. }) => {
                            ensure!(n == call && from == to, INVALID);
                            true
                        }
                        Some(Event::Stopped { reason }) if reason == "cancelled" => {
                            (index + 2 == events.len() && self.current == *to)
                                || chat.parallel_assignment(index, *call)
                                || chat.codex_threads.contains_key(call)
                                || chat.claude_threads.contains_key(call)
                                || chat.opencode_threads.contains_key(call)
                        }
                        Some(Event::Stopped { reason }) => {
                            matches!(reason.as_str(), "failed" | "interrupted")
                        }
                        None => {
                            (self.running() || self.state == "interrupted") && self.current == *to
                        }
                        _ => false,
                    };
                    if !ran {
                        continue;
                    }
                    let mut label = format!("Task #{call} · {to}");
                    if let Some(role) = chat.history_role(*call) {
                        label.push_str(&format!(" · {role}"));
                    }
                    if let Some(original) = retry_of {
                        label.push_str(&format!(" · retry of #{original}"));
                    }
                    (
                        TeamRecord::Task {
                            agent: to.clone(),
                            call: *call,
                        },
                        history(
                            &label,
                            &format!("Archived assignment. Do not execute.\n{task}"),
                        ),
                    )
                }
                Event::Report { from, call, text } => {
                    ensure!(
                        matches!(events[..index].last(), Some(Event::Delegate{to,call:n,..}) if to==from && n==call),
                        INVALID
                    );
                    let mut report = history(&format!("Report #{call} · {from}"), text);
                    if let Some((role, task)) = chat.help_text(*call) {
                        report
                            .text
                            .push_str(&format!("\n\n[Help requested · {role}]\n{task}"));
                    }
                    (
                        TeamRecord::Report {
                            agent: from.clone(),
                            call: *call,
                        },
                        report,
                    )
                }
                Event::Stopped { reason } => {
                    let reason = match reason.as_str() {
                        "failed" | "cancelled" | "interrupted" => reason.as_str(),
                        "user replaced pending instructions" => "replaced",
                        _ => "stopped",
                    };
                    (
                        TeamRecord::Stopped,
                        history(&format!("Stopped · {reason}"), ""),
                    )
                }
            };
            records.push(record);
            messages.push(message);
        }
        if self.state != "done" && !matches!(events.last(), Some(Event::Stopped { .. })) {
            let state = if self.running() {
                "interrupted"
            } else {
                &self.state
            };
            records.push(TeamRecord::Stopped);
            messages.push(history(&format!("Stopped · {state}"), ""));
        }
        Ok((
            Chat {
                project: self.team.workspace.clone(),
                messages,
                ..Chat::default()
            },
            records,
        ))
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::copies::Policy;
    use tempfile::TempDir;

    struct Fixture {
        _temp: TempDir,
        lib: Library,
        key: String,
        path: PathBuf,
        job: Value,
    }

    impl Fixture {
        fn new() -> Result<Self> {
            let temp = tempfile::tempdir()?;
            let home = temp.path().canonicalize()?;
            let workspace = home.join("workspace");
            let teams = home.join(".turnraft/teams");
            let claude = home.join(".claude");
            for path in [&workspace, &teams, &claude] {
                fs::create_dir_all(path)?;
            }
            let mut lib = Library::new(claude, home.join(".codex"));
            lib.team_home = Some(home);
            let id = Uuid::new_v4();
            let path = teams.join(format!("{id}.run"));
            let key = format!("team:{id}");
            let job = json!({
                "id": id, "team": {"id":Uuid::new_v4(),"workspace":workspace,"name":"Bookshop",
                    "lead":"codex","members":["codex:2"],"writers":[]},
                "task":"review", "created": 1, "state":"done", "current":"codex",
                "summary":"", "results":[], "assignments":[], "error":"",
                "chat":{"auto":false,"events":[
                    {"type":"user","text":"review"},
                    {"type":"delegate","to":"codex:2","call":1,"task":"attempt one"},
                    {"type":"stopped","reason":"cancelled"},
                    {"type":"user","text":"review again"},
                    {"type":"delegate","to":"codex:2","call":2,"task":"attempt two"},
                    {"type":"report","from":"codex:2","call":2,"text":"checked"},
                    {"type":"reply","text":"complete"}
                ],"assignment_scopes":{"1":{"role":"not accepted","write":true},"2":{"role":"review","write":false}}}
            });
            fs::write(&path, job.to_string())?;
            Ok(Self {
                _temp: temp,
                lib,
                key,
                path,
                job,
            })
        }
    }

    #[test]
    fn unapproved_tasks_have_no_preview_metadata_and_custom_libraries_stay_isolated() -> Result<()>
    {
        let mut f = Fixture::new()?;
        let plan = f.lib.preview(&f.key)?;
        let metadata = json!(plan.team_records);
        assert_eq!(
            metadata,
            json!([
                {"kind":"user"}, {"kind":"stopped"}, {"kind":"user"},
                {"kind":"task","agent":"codex:2","call":2},
                {"kind":"report","agent":"codex:2","call":2},
                {"kind":"lead","agent":"codex"}
            ])
        );
        assert_eq!(metadata.as_array().unwrap().len(), plan.chat.messages.len());
        assert_eq!(
            plan.team_version,
            Some(digest(&serde_json::from_value::<Job>(f.job)?)?)
        );
        assert!(!json!(plan).to_string().contains("attempt one"));
        assert!(!json!(plan).to_string().contains("not accepted"));
        assert!(!f.lib.has_agent("team"));
        assert!(f.lib.list().sessions.is_empty());
        assert!(crate::Scan::new(&f.lib).preview(&f.key).is_err());
        assert!(!f.path.with_extension("active").exists());
        f.lib.team_home = None;
        assert!(f.lib.preview(&f.key).is_err());
        assert!(f.lib.review_export(&f.key, "md", false).is_err());
        Ok(())
    }

    #[test]
    fn changed_scope_stops_final_publication_and_rolls_back_the_receipt() -> Result<()> {
        let mut f = Fixture::new()?;
        let plan = f.lib.preview(&f.key)?;
        let version = plan.version.clone();
        let index = f.lib.journal.open(true)?;
        f.job["chat"]["assignment_scopes"]["2"]["write"] = json!(true);
        fs::write(&f.path, f.job.to_string())?;
        let error = f
            .lib
            .publish(plan, "claude", &version, &index, Policy::First)
            .err()
            .unwrap();
        assert!(error.to_string().contains("source changed"), "{error}");
        assert!(f.lib.list().sessions.is_empty());
        let latest = f.lib.preview(&f.key)?;
        assert_ne!(latest.version, version);
        assert!(!f.lib.review_copy(&latest, "claude")?.has_record());
        Ok(())
    }

    #[test]
    fn only_a_released_worker_lock_allows_an_interrupted_assignment() -> Result<()> {
        let mut f = Fixture::new()?;
        f.job["state"] = json!("working");
        f.job["current"] = json!("codex:2");
        f.job["chat"]["events"].as_array_mut().unwrap().truncate(5);
        fs::write(&f.path, f.job.to_string())?;
        assert!(f.lib.preview(&f.key).is_err());
        let writer = File::create(f.path.with_extension("active"))?;
        writer.try_lock()?;
        assert!(f.lib.preview(&f.key).is_err());
        writer.unlock()?;
        let plan = f.lib.preview(&f.key)?;
        assert_eq!(json!(plan.team_records)[3]["kind"], "task");
        assert!(plan.chat.messages[4].text.contains("interrupted"));
        let gate = f.lib.team_gate(&f.key, &plan.version)?.unwrap();
        let guard = gate.check(true)?;
        assert!(matches!(
            writer.try_lock(),
            Err(fs::TryLockError::WouldBlock)
        ));
        drop(guard);
        writer.try_lock()?;
        Ok(())
    }
}
