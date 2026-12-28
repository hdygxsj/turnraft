//! Ask the installed Codex app-server about specific IDs. Never edit state databases,
//! start a turn, resume the session, or render a thread preview in diagnostics.
use super::{runner::CodexServer, *};
use crate::Library;
use std::collections::{btree_map::Entry, BTreeMap, BTreeSet};

#[derive(Debug, Copy, Clone, PartialEq, Eq, Serialize)]
#[serde(rename_all = "snake_case")]
pub enum CodexStatus {
    Listed,
    Unindexed,
    Archived,
    Missing,
    AccountFiltered,
    ProviderFiltered,
    NonInteractive,
    ProjectMismatch,
    Conflict,
    CliMissing,
    Unavailable,
}

#[derive(Serialize)]
pub struct CodexCheck {
    pub status: CodexStatus,
    pub refresh_attempted: bool,
    pub custom_home: bool,
}

impl CodexCheck {
    // The caller must use a fresh scoped list result, never a status from the UI.
    #[cfg(any(target_os = "macos", test))]
    fn dispatch(&self, key: &str, open: impl FnOnce(Uuid) -> Result<()>) -> Result<bool> {
        let id = session_id(key)?;
        Ok(self.status == CodexStatus::Listed && !self.custom_home && open(id).is_ok())
    }
}

impl std::fmt::Display for CodexCheck {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        use CodexStatus::*;
        let text = match self.status {
            Listed => "Found in the Codex CLI list for this project and account. Desktop visibility is not verified.",
            Unindexed if self.refresh_attempted => "Still absent from the Codex index. Check the CLI version and CODEX_HOME.",
            Unindexed => "Local session found outside the Codex index. Retry with --refresh.",
            Archived => "Archived in Codex. Restore it there to show it in the active list.",
            Missing => "No active session file in this Codex home. Check CODEX_HOME.",
            AccountFiltered => "Hidden by the current Codex account filter.",
            ProviderFiltered => "Hidden by the default Codex provider filter.",
            NonInteractive => "Excluded from the Codex interactive session list.",
            ProjectMismatch => "The Codex index points to a different project.",
            Conflict => "Conflicting session ID or file path. Check the local files before continuing.",
            Unavailable => "Codex could not verify this thread. Recheck its metadata and the CLI configuration.",
            CliMissing => "Codex CLI not found. Check the installation and PATH.",
        };
        writeln!(f, "{text}")?;
        if self.custom_home {
            writeln!(f, "A custom CODEX_HOME is in use.")?;
        }
        Ok(())
    }
}

struct Rollout {
    path: PathBuf,
    project: PathBuf,
}

impl Rollout {
    // This is a metadata probe, not a full transcription of a possibly busy chat.
    fn load(path: &Path, home: &Path, id: Uuid) -> Result<Self> {
        let meta = crate::adapters::codex_header(path, home, id)?;
        ensure!(
            meta["payload"]["source"].get("subagent").is_none(),
            "Unsupported subagent"
        );
        let project = PathBuf::from(meta["payload"]["cwd"].as_str().context("Missing project")?);
        ensure!(project.is_absolute(), "Invalid Codex project");
        Ok(Self {
            path: path.canonicalize()?,
            project,
        })
    }
    fn matches(&self, thread: &Value) -> Result<bool> {
        let path = Path::new(
            thread["path"]
                .as_str()
                .context("Codex omitted the session path")?,
        );
        Ok(path == self.path
            || (path.is_absolute() && path.canonicalize().is_ok_and(|p| p == self.path)))
    }
}

// Codex restricts includedThreadIds to 100. Keep the exact ID filter on every
// page, and do not infer that absent IDs need repairs from an incomplete page.
const PAGE: usize = 100;
type Rows = BTreeMap<Uuid, Value>;
type Files = BTreeMap<Uuid, Rollout>;
type Statuses = BTreeMap<Uuid, CodexStatus>;
type Checks = BTreeMap<String, CodexCheck>;

fn listed(server: &mut CodexServer, ids: &[Uuid], mut params: Value) -> Result<Rows> {
    let mut rows = Rows::new();
    if ids.is_empty() {
        return Ok(rows);
    }
    ensure!(ids.len() <= PAGE, "Too many Codex IDs");
    params["includedThreadIds"] = json!(ids);
    params["limit"] = json!(ids.len());
    params["useStateDbOnly"] = json!(true);
    let mut cursors = BTreeSet::new();
    loop {
        let mut response = server
            .index_rpc("thread/list", params.clone())
            .map_err(|_| {
                anyhow::anyhow!("Codex list unavailable. Check the CLI version and configuration.")
            })?;
        let data = response["data"]
            .as_array_mut()
            .context("Codex returned no thread list")?;
        for row in data.drain(..) {
            let id = row["id"]
                .as_str()
                .and_then(|s| Uuid::parse_str(s).ok())
                .filter(|id| ids.contains(id))
                .context("Codex CLI does not support the requested thread filter")?;
            ensure!(
                rows.insert(id, row).is_none(),
                "Codex returned a duplicate thread"
            );
        }
        if response["nextCursor"].is_null() || rows.len() == ids.len() {
            return Ok(rows);
        }
        let cursor = response["nextCursor"]
            .as_str()
            .context("Invalid Codex list cursor")?;
        ensure!(
            cursors.len() < PAGE && !cursor.is_empty() && cursors.insert(cursor.to_owned()),
            "Incomplete Codex list"
        );
        params["cursor"] = json!(cursor);
    }
}

fn inspect(server: &mut CodexServer, ids: &[Uuid], local: &Files) -> Result<Statuses> {
    use CodexStatus::*;
    let mut statuses = Statuses::new();
    let active = listed(server, ids, json!({"modelProviders":[]}))?;
    let mut absent = Vec::new();
    let mut projects: BTreeMap<&Path, Vec<Uuid>> = BTreeMap::new();
    for &id in ids {
        let Some(thread) = active.get(&id) else {
            absent.push(id);
            continue;
        };
        let Some(file) = local.get(&id) else {
            statuses.insert(id, Missing);
            continue;
        };
        if !file.matches(thread).unwrap_or(false) {
            statuses.insert(id, Conflict);
        } else if thread["cwd"] != json!(file.project) {
            statuses.insert(id, ProjectMismatch);
        } else {
            projects.entry(&file.project).or_default().push(id);
        }
    }
    for (project, mut group) in projects {
        // Each filter narrows the previous set. Never classify a different
        // project's thread from its position in a response.
        for (filter, reason) in [
            (json!({"cwd":project,"modelProviders":[]}), ProjectMismatch),
            (json!({"cwd":project}), ProviderFiltered),
            (
                json!({"cwd":project,"currentAccountOnly":true}),
                AccountFiltered,
            ),
        ] {
            let rows = listed(server, &group, filter)?;
            group.retain(|id| {
                let status = match rows.get(id) {
                    None => reason,
                    Some(row) if !local[id].matches(row).unwrap_or(false) => Conflict,
                    Some(row) if row["cwd"] != json!(project) => ProjectMismatch,
                    Some(_) => return true,
                };
                statuses.insert(*id, status);
                false
            });
        }
        statuses.extend(group.into_iter().map(|id| (id, Listed)));
    }
    let archived = listed(
        server,
        &absent,
        json!({"archived":true,"modelProviders":[]}),
    )?;
    absent.retain(|id| {
        if archived.contains_key(id) {
            statuses.insert(*id, Archived);
        } else if !local.contains_key(id) {
            statuses.insert(*id, Missing);
        } else {
            return true;
        }
        false
    });
    let other = listed(
        server,
        &absent,
        json!({"modelProviders":[],"sourceKinds":["exec","appServer","unknown","subAgent"]}),
    )?;
    for id in absent {
        statuses.insert(
            id,
            if other.contains_key(&id) {
                NonInteractive
            } else {
                Unindexed
            },
        );
    }
    Ok(statuses)
}

fn repair(server: &mut CodexServer, home: &Path, id: Uuid, local: &Rollout) -> (CodexStatus, bool) {
    use CodexStatus::*;
    let Ok(current) = Rollout::load(&local.path, home, id) else {
        return (Conflict, false);
    };
    if current.path != local.path || current.project != local.project {
        return (Conflict, false);
    }
    if server.check().is_err() {
        return (Unavailable, false);
    }
    let Ok(reply) = server.index_rpc("thread/read", json!({"threadId":id,"includeTurns":false}))
    else {
        return (Unavailable, true);
    };
    let thread = &reply["thread"];
    if thread["id"] != id.to_string() || !local.matches(thread).unwrap_or(false) {
        return (Conflict, true);
    }
    // Metadata is readable. The caller must still verify list membership.
    (Unindexed, true)
}

fn session_id(key: &str) -> Result<Uuid> {
    let id = key
        .strip_prefix("codex:")
        .and_then(|s| Uuid::parse_str(s).ok())
        .context("Expected codex:UUID")?;
    ensure!(format!("codex:{id}") == key, "Expected codex:UUID");
    Ok(id)
}

impl Library {
    pub fn check_codex(&self, key: &str, refresh: bool) -> Result<CodexCheck> {
        self.check_codex_at(key, None, refresh)
    }
    pub(crate) fn check_codex_at(
        &self,
        key: &str,
        project: Option<&Path>,
        refresh: bool,
    ) -> Result<CodexCheck> {
        self.check_codex_many(&[key.to_owned()], project, refresh)?
            .remove(key)
            .context("Missing Codex result")
    }
    #[cfg(target_os = "macos")]
    pub(crate) fn open_codex_at(&self, key: &str, project: &Path) -> Result<Value> {
        let report = self.check_codex_at(key, Some(project), false)?;
        let sent = report.dispatch(key, codex::open_thread)?;
        Ok(json!({"report":report,"sent":sent}))
    }

    pub fn check_codex_project(&self, project: &Path, refresh: bool) -> Result<Checks> {
        ensure!(
            project.is_absolute() && project.parent().is_some(),
            "Choose an absolute project folder"
        );
        let home = self.session_home("codex")?;
        let (files, unreadable) = self.sources_for(Some("codex"));
        ensure!(unreadable == 0, "Unable to scan all Codex session folders");
        // Restrict the operation to the session header, even if later turns
        // have changed cwd. Never use an arbitrary message to select a project.
        let mut requested = BTreeSet::new();
        for file in &files {
            let id = session_id(&file.key)?;
            if Rollout::load(&file.path, home, id).is_ok_and(|r| r.project == project) {
                requested.insert(id);
            }
        }
        self.check_selection(requested, files, Some(project), refresh)
    }
    pub fn check_codex_many(
        &self,
        keys: &[String],
        project: Option<&Path>,
        refresh: bool,
    ) -> Result<Checks> {
        ensure!(
            project.is_none_or(|p| p.is_absolute() && p.parent().is_some()),
            "Choose an absolute project folder"
        );
        ensure!(!keys.is_empty(), "Select at least one Codex session");
        let requested = keys
            .iter()
            .map(|k| session_id(k))
            .collect::<Result<BTreeSet<_>>>()?;
        ensure!(requested.len() == keys.len(), "Duplicate Codex session");
        self.check_selection(
            requested,
            self.sources_for(Some("codex")).0,
            project,
            refresh,
        )
    }
    fn check_selection(
        &self,
        requested: BTreeSet<Uuid>,
        files: Vec<crate::Source>,
        project: Option<&Path>,
        refresh: bool,
    ) -> Result<Checks> {
        use CodexStatus::*;
        let home = self.session_home("codex")?;
        let custom_home = dirs::home_dir().is_none_or(|p| p.join(".codex") != home);
        let mut local = Files::new();
        let mut results = Checks::new();
        let mut pending = requested;
        let bulk = pending.len() > 1;
        for file in files {
            let id = session_id(&file.key)?;
            if !pending.contains(&id) {
                continue;
            }
            if let Entry::Vacant(entry) = local.entry(id) {
                if let Ok(f) = Rollout::load(&file.path, home, id) {
                    if project.is_none_or(|path| path == f.project) {
                        entry.insert(f);
                        continue;
                    }
                }
            }
            pending.remove(&id);
            results.insert(
                file.key,
                CodexCheck {
                    status: Conflict,
                    refresh_attempted: false,
                    custom_home,
                },
            );
        }
        if pending.is_empty() {
            return Ok(results);
        }
        if !home.is_dir() || runner::cli_available("codex") != Some(true) {
            let status = if home.is_dir() { CliMissing } else { Missing };
            for id in pending {
                results.insert(
                    format!("codex:{id}"),
                    CodexCheck {
                        status,
                        refresh_attempted: false,
                        custom_home,
                    },
                );
            }
            return Ok(results);
        }
        let mut server = CodexServer::launch(home, home, None).map_err(|_| {
            anyhow::anyhow!(
                "Codex app-server unavailable. Check the CLI installation and configuration."
            )
        })?;
        let base = home.canonicalize()?;
        for chunk in pending.into_iter().collect::<Vec<_>>().chunks(PAGE) {
            let mut statuses = match inspect(&mut server, chunk, &local) {
                Ok(rows) => rows,
                Err(_) if bulk => chunk.iter().map(|&id| (id, Unavailable)).collect(),
                Err(err) => return Err(err),
            };
            let mut attempted = BTreeSet::new();
            if refresh {
                let mut verify = vec![];
                for (&id, status) in &mut statuses {
                    if *status != Unindexed {
                        continue;
                    }
                    let (outcome, started) = repair(&mut server, &base, id, &local[&id]);
                    if started {
                        attempted.insert(id);
                    }
                    if outcome == Unindexed {
                        verify.push(id);
                    }
                    *status = outcome;
                }
                if !verify.is_empty() {
                    let verified = inspect(&mut server, &verify, &local)
                        .unwrap_or_else(|_| verify.iter().map(|&id| (id, Unavailable)).collect());
                    statuses.extend(verified);
                }
            }
            for (id, status) in statuses {
                results.insert(
                    format!("codex:{id}"),
                    CodexCheck {
                        status,
                        refresh_attempted: attempted.contains(&id),
                        custom_home,
                    },
                );
            }
        }
        Ok(results)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn desktop_dispatch_requires_a_listed_default_home_thread() {
        let id = Uuid::new_v4();
        let key = format!("codex:{id}");
        let mut check = CodexCheck {
            status: CodexStatus::Listed,
            custom_home: false,
            refresh_attempted: false,
        };
        let mut opened = Vec::new();
        let mut open = |thread| {
            opened.push(thread);
            Ok(())
        };
        assert!(check.dispatch(&key, &mut open).unwrap());
        assert!(!check.dispatch(&key, |_| bail!("App missing")).unwrap());
        for invalid in [
            format!("{key}/extra"),
            format!("claude:{id}"),
            format!("codex:{}", id.simple()),
        ] {
            assert!(check.dispatch(&invalid, &mut open).is_err());
        }
        check.custom_home = true;
        assert!(!check.dispatch(&key, &mut open).unwrap());
        check.custom_home = false;
        for status in [
            CodexStatus::Archived,
            CodexStatus::AccountFiltered,
            CodexStatus::Conflict,
            CodexStatus::Unindexed,
            CodexStatus::Unavailable,
        ] {
            check.status = status;
            assert!(!check.dispatch(&key, &mut open).unwrap());
        }
        assert_eq!(opened, vec![id]);
    }

    #[test]
    fn scoped_selection_refuses_files_from_other_folders_before_launching() {
        let temp = tempfile::tempdir().unwrap();
        let root = temp.path().canonicalize().unwrap();
        let home = root.join(".codex");
        let sessions = home.join("sessions/2026/01/01");
        fs::create_dir_all(&sessions).unwrap();
        let id = Uuid::new_v4();
        let key = format!("codex:{id}");
        let project = root.join("store");
        // The header controls the project. A later message cannot override it.
        let header =
            json!({"type":"session_meta","payload":{"id":id,"cwd":project.join("nested")}});
        let message = json!({"type":"event_msg","payload":{"type":"user_message","cwd":project,"message":"unrelated"}});
        fs::write(
            sessions.join(format!("rollout-demo-{id}.jsonl")),
            format!("{header}\n{message}\n"),
        )
        .unwrap();
        let library = Library::new(root.join(".claude"), home);
        let checks = library
            .check_codex_many(std::slice::from_ref(&key), Some(&project), true)
            .unwrap();
        assert_eq!(checks[&key].status, CodexStatus::Conflict);
        assert!(!checks[&key].refresh_attempted);
        assert!(library
            .check_codex_project(&project, true)
            .unwrap()
            .is_empty());
    }

    #[test]
    fn invalid_or_duplicate_selection_never_touches_the_client() {
        let temp = tempfile::tempdir().unwrap();
        let library = Library::new(temp.path().join(".claude"), temp.path().join(".codex"));
        let key = format!("codex:{}", Uuid::new_v4());
        for invalid in [
            vec![],
            vec![key.clone(), key.clone()],
            vec![key, "claude:other".into()],
        ] {
            assert!(library.check_codex_many(&invalid, None, true).is_err());
        }
        assert!(library
            .check_codex_project(Path::new("relative"), true)
            .is_err());
        assert_eq!(temp.path().read_dir().unwrap().count(), 0);
    }
}
