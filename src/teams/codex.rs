//! Native lead threads are resumed across turns. Each member assignment gets
//! its own native ID. Only legacy exec conversations use transcript copies.
use super::{bridge::Event, *};
use crate::{adapter, checked_directory, read, verify, Chat, Library, Message, Role};
use std::io::{BufRead, BufReader, Write};

#[derive(Serialize, Deserialize)]
pub(super) struct Mirror {
    pub(super) id: Uuid,
    hash: String,
    events: usize,
    #[serde(default)]
    updates: Vec<(usize, i64)>,
    // Path relative to CODEX_HOME. Existing 0.28 rollouts can be resumed by ID.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    native: Option<PathBuf>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub(super) destination: Option<destination::Destination>,
    #[serde(default, skip_serializing_if = "std::collections::BTreeMap::is_empty")]
    sent: std::collections::BTreeMap<String, usize>,
}

impl Mirror {
    // An old transcript can become a live Codex thread without changing its ID.
    // Keep the provenance separate from transient busy/error state.
    pub(super) fn origin(&self) -> &'static str {
        match (&self.native, self.events) {
            (None, _) => "copy",
            (Some(_), 0) => "native",
            (Some(_), _) => "resumed_copy",
        }
    }
}

// Native Codex turns can interleave with exports. Verify the exact bytes of
// the Turnraft prefix while leaving complete native turns and settings in place.
// Unknown data outside a bounded turn is still covered by the integrity check.
fn mirrored_prefix(file: &File, len: u64, id: Uuid, expected: &str) -> Result<usize> {
    ensure!(len <= 256 * 1024 * 1024, "Codex session exceeds 256 MiB");
    let mut input = BufReader::new(file.take(len));
    let mut line = Vec::new();
    let mut digest = Sha256::new();
    let mut size = 0;
    let mut active = None;
    let id = id.to_string();
    loop {
        line.clear();
        if input.read_until(b'\n', &mut line)? == 0 {
            break;
        }
        ensure!(line.ends_with(b"\n"), "Codex session is incomplete");
        let row: Value = serde_json::from_slice(&line)?;
        let payload = &row["payload"];
        let event = if row["type"] == "event_msg" {
            payload["type"].as_str()
        } else {
            None
        };
        match event {
            Some("thread_rolled_back") => bail!("Codex session has changed"),
            Some("thread_settings_applied") if payload["thread_id"] == id => continue,
            Some("task_started") => {
                ensure!(active.is_none() && size > 0, "Unexpected Codex turn");
                let turn = payload["turn_id"]
                    .as_str()
                    .filter(|s| !s.is_empty())
                    .context("Missing Codex turn ID")?;
                active = Some(turn.to_owned());
                continue;
            }
            Some("task_complete" | "turn_aborted") => {
                ensure!(
                    active.is_some() && payload["turn_id"].as_str() == active.as_deref(),
                    "Incomplete Codex turn"
                );
                active = None;
                continue;
            }
            _ if active.is_some() => {
                ensure!(row["type"] != "session_meta", "Codex session has changed");
                continue;
            }
            _ => {}
        }
        digest.update(&line);
        size += line.len();
    }
    ensure!(active.is_none(), "Codex session is busy");
    ensure!(
        format!("{:x}", digest.finalize()) == expected,
        "Codex session has changed"
    );
    Ok(size)
}

impl Job {
    // Callers hold the job lock. A legacy chat interrupted after its last
    // report can be linked once before resuming the lead for a summary.
    pub(super) fn ready_for_codex(&self) -> bool {
        self.team.lead.split(':').next() == Some("codex")
            && (self.state == "done"
                || (self.chat.is_some()
                    && (matches!(self.state.as_str(), "failed" | "cancelled")
                        || self.summary_count(true).is_some())))
    }

    fn transcript(&self) -> Chat {
        let mut chat = Chat {
            project: self.team.workspace.clone(),
            ..Chat::default()
        };
        let mut push = |role, text| {
            chat.messages
                .push(Message::plain(role, text, Some(self.created)))
        };
        if let Some(history) = &self.chat {
            for event in &history.events {
                match event {
                    Event::User { text } => push(Role::User, text.clone()),
                    Event::Reply { text } => push(Role::Assistant, text.clone()),
                    Event::Delegate { to, task, .. } => {
                        push(Role::Assistant, format!("→ {to}\n{task}"))
                    }
                    Event::Report { from, text, .. } => {
                        push(Role::Assistant, format!("← {from}\n{text}"))
                    }
                    Event::Stopped { reason } => {
                        push(Role::Assistant, format!("[Turnraft · {reason}]"))
                    }
                }
            }
        } else {
            push(Role::User, self.task.clone());
            for (a, report) in self.assignments.iter().zip(&self.results) {
                push(
                    Role::Assistant,
                    format!("→ {}\n{}\n\n← {}\n{}", a.agent, a.task, a.agent, report),
                );
            }
            push(Role::Assistant, self.summary.clone());
        }
        chat
    }

    pub(super) fn sync_codex(&mut self) -> Result<()> {
        if let Some(link) = self.codex.as_ref().filter(|c| c.native.is_some()) {
            return runner::index_codex(&Library::local()?.homes["codex"], link.id);
        }
        ensure!(
            self.ready_for_codex(),
            "A finished Codex-led run is required"
        );
        let mut chat = self.transcript();
        let mut updates = Vec::new();
        if let Some(prev) = &self.codex {
            updates.clone_from(&prev.updates);
            if prev.events < chat.messages.len() {
                updates.push((prev.events, self.updated.unwrap_or(self.created)));
            }
            let mut cursor = chat.messages.len();
            for &(start, time) in updates.iter().rev() {
                for msg in chat
                    .messages
                    .get_mut(start..cursor)
                    .context("Invalid turn offset")?
                {
                    msg.ts = Some(time);
                }
                cursor = start;
            }
        }
        let home = &Library::local()?.homes["codex"];
        let dest = adapter("codex")?;
        let created = chrono::DateTime::from_timestamp_millis(self.created)
            .context("Invalid creation time")?;
        let id = self.codex.as_ref().map_or_else(Uuid::new_v4, |c| c.id);
        let rel = PathBuf::from(dest.root()).join(dest.relative_path(&chat.project, id, created));
        let dir = checked_directory(home, &rel, self.codex.is_none())?;
        let path = dir.join(rel.file_name().context("Missing rollout name")?);
        let mut tmp = tempfile::NamedTempFile::new_in(dir)?;
        dest.encode(&mut tmp, home, id, &chat, created)?;
        tmp.flush()?;
        let (copy, hash) = read(dest, tmp.path())?;
        verify(&chat, &copy)?;
        if let Some(prev) = &self.codex {
            // A user may have archived, deleted, or continued the chat in Codex.
            // Never recreate a missing rollout or truncate one with newer turns.
            ensure!(path.symlink_metadata()?.is_file(), "Invalid Codex rollout");
            let mut out = File::options().read(true).append(true).open(&path)?;
            out.try_lock().context("Codex session is busy")?;
            let before = out.metadata()?;
            let prefix = mirrored_prefix(&out, before.len(), id, &prev.hash)?;
            let next = fs::read(tmp.path())?;
            ensure!(
                prefix <= next.len()
                    && format!("{:x}", Sha256::digest(&next[..prefix])) == prev.hash,
                "Codex session diverged"
            );
            let extra = &next[prefix..];
            let after = path.symlink_metadata()?;
            ensure!(
                after.is_file()
                    && after.len() == before.len()
                    && after.modified()? == before.modified()?,
                "Codex session has changed"
            );
            out.write_all(extra)?;
            out.sync_data()?;
        } else {
            tmp.as_file().sync_all()?;
            tmp.persist_noclobber(path)?;
        }
        self.codex = Some(Mirror {
            id,
            hash,
            events: chat.messages.len(),
            updates,
            native: None,
            destination: None,
            sent: Default::default(),
        });
        // Persist the binding before the best-effort index operation so a
        // timeout can be retried without ever publishing a second copy.
        self.persist()?;
        runner::index_codex(home, id)
    }

    #[cfg(target_os = "macos")]
    pub(super) fn open_codex(&self, call: Option<usize>) -> Result<()> {
        let id = match call {
            None => self.codex.as_ref().context("No Codex session")?.id,
            Some(call) => *self
                .chat
                .as_ref()
                .and_then(|chat| chat.codex_threads.get(&call))
                .context("No Codex member session for this call")?,
        };
        open_thread(id)
    }
}

// Explicitly target the desktop client. A URL handler cannot select a CODEX_HOME.
#[cfg(target_os = "macos")]
pub(crate) fn open_thread(id: Uuid) -> Result<()> {
    let status = std::process::Command::new("/usr/bin/open")
        .args(["-b", "com.openai.codex"])
        .arg(format!("codex://threads/{id}"))
        .status()?;
    ensure!(status.success(), "Unable to open Codex");
    Ok(())
}

impl Job {
    pub(super) fn use_native_codex(&self) -> bool {
        self.chat.is_some()
            && self.team.lead.split(':').next() == Some("codex")
            && (self.codex.as_ref().is_some_and(|c| c.native.is_some())
                || super::native_chat_default())
    }

    fn rollout(&self, home: &Path) -> Result<PathBuf> {
        let link = self.codex.as_ref().context("No Codex thread")?;
        let relative = if let Some(rel) = &link.native {
            rel.clone()
        } else {
            let dest = adapter("codex")?;
            let created = chrono::DateTime::from_timestamp_millis(self.created)
                .context("Invalid creation time")?;
            PathBuf::from(dest.root()).join(dest.relative_path(
                &self.team.workspace,
                link.id,
                created,
            ))
        };
        Self::thread_path(home, &relative, link.id)
    }

    fn thread_path(home: &Path, relative: &Path, id: Uuid) -> Result<PathBuf> {
        ensure!(
            relative.starts_with("sessions")
                && relative
                    .file_name()
                    .is_some_and(|name| name.to_string_lossy().ends_with(&format!("-{id}.jsonl"))),
            "Invalid Codex session path"
        );
        let dir = checked_directory(home, relative, false)?;
        Ok(dir.join(relative.file_name().unwrap()))
    }

    pub(super) fn desktop_stamp(&self) -> Option<String> {
        if self.chat.is_none() || self.codex.is_none() {
            return None;
        }
        let path = self.rollout(&Library::local().ok()?.homes["codex"]).ok()?;
        let meta = path.symlink_metadata().ok()?;
        Some(format!(
            "{}-{}",
            meta.len(),
            meta.modified()
                .ok()?
                .duration_since(std::time::UNIX_EPOCH)
                .ok()?
                .as_nanos()
        ))
    }

    // Read only public messages for display. External turns never become bridge
    // decisions, approvals or model prompts. Codex owns the actual history.
    pub(super) fn codex_history(&self) -> Result<(Value, Option<String>)> {
        let link = self.codex.as_ref().context("Missing Codex link")?;
        let path = self.rollout(&Library::local()?.homes["codex"])?;
        let meta = path
            .symlink_metadata()
            .context("Codex thread unavailable or archived")?;
        ensure!(
            meta.is_file() && meta.len() <= 256 * 1024 * 1024,
            "Invalid Codex thread"
        );
        let mut reader = BufReader::new(File::open(path)?.take(meta.len()));
        let mut line = Vec::new();
        let mut after = 0;
        let mut active: Option<String> = None;
        // Only foreign turns change the reviewed conversation. Own events
        // already belong to the job version. A settings write or a delayed
        // flush of our own reply must not invalidate an unrelated action.
        let mut external = Sha256::new();
        let mut has_external = false;
        let mut recent_turns = 0usize;
        let mut recent_from = 0usize;
        let mut messages = vec![];
        let mut incomplete = false;
        let mut first = true;
        loop {
            line.clear();
            if reader.read_until(b'\n', &mut line)? == 0 {
                break;
            }
            if !line.ends_with(b"\n") {
                incomplete = true;
                break;
            }
            let row: Value = serde_json::from_slice(&line)?;
            let p = &row["payload"];
            if first {
                ensure!(
                    row["type"] == "session_meta"
                        && p["id"] == link.id.to_string()
                        && p["cwd"] == json!(self.team.workspace),
                    "Codex workspace or thread changed"
                );
                first = false;
            }
            // Include non-rendered data, such as tool results and images.
            // Hash entire external turns but expose only public messages.
            if active
                .as_ref()
                .is_some_and(|id| !link.sent.contains_key(id))
            {
                external.update(&line);
            }
            if row["type"] != "event_msg" {
                continue;
            }
            match p["type"].as_str() {
                Some("thread_rolled_back") => bail!("Codex history rolled back. Start a new chat."),
                Some("task_started") => {
                    ensure!(active.is_none(), "Overlapping Codex turns");
                    let id = p["turn_id"].as_str().context("Missing Codex turn")?;
                    if !link.sent.contains_key(id) {
                        external.update(&line);
                        has_external = true;
                    }
                    active = Some(id.into());
                }
                Some("task_complete" | "turn_aborted") => {
                    let key = active.take().context("Incomplete Codex turn")?;
                    ensure!(p["turn_id"] == key, "Incomplete Codex turn");
                    if let Some(index) = link.sent.get(&key) {
                        after = *index;
                        recent_turns = 0;
                        recent_from = messages.len();
                    } else {
                        recent_turns += 1;
                    }
                }
                Some(kind @ ("user_message" | "agent_message")) => {
                    let Some(key) = active.as_ref() else {
                        after += 1;
                        continue;
                    };
                    if link.sent.contains_key(key) || p["phase"] == "commentary" {
                        continue;
                    }
                    let text = p["message"].as_str().unwrap_or("");
                    if !text.is_empty() {
                        messages.push(json!({"after":after,"turn":key,"type":if kind=="user_message"{"user"}else{"reply"},"text":text}));
                    }
                }
                _ => {}
            }
        }
        ensure!(!first, "Empty Codex history");
        let revision = has_external.then(|| format!("{:x}", external.finalize()));
        Ok((
            json!({"busy":incomplete || active.is_some(),"messages":messages,"size":meta.len(),
            "recent_turns": recent_turns, "recent_from":recent_from}),
            revision,
        ))
    }

    pub(super) fn check_native_revision(&self, expected: Option<&str>) -> Result<()> {
        let (history, revision) = self.codex_history()?;
        ensure!(history["busy"] != true, "Codex session is busy");
        ensure!(
            revision.as_deref() == expected,
            "Codex conversation changed. Run teams show again and review the latest turns."
        );
        Ok(())
    }

    pub(super) fn pinned_provider(&self, home: &Path) -> Result<Option<String>> {
        let Some(link) = self.codex.as_ref() else {
            return Ok(None);
        };
        let path = self.rollout(home)?;
        let meta = crate::adapters::codex_header(&path, home, link.id)
            .context("Codex thread unavailable or archived")?;
        Ok(meta["payload"]["model_provider"]
            .as_str()
            .map(str::to_owned))
    }

    pub(super) fn open_native(
        &mut self,
        server: &mut runner::CodexServer,
        home: &Path,
        route: destination::Route,
        summary_only: bool,
    ) -> Result<()> {
        let workspace = &self.team.workspace;
        ensure!(
            workspace.canonicalize()? == *workspace,
            "Workspace changed during the run"
        );
        let write = !summary_only && self.team.writers.contains(&self.team.lead);
        let mut params = json!({"cwd":workspace,"sandbox":if write {"workspace-write"}else{"read-only"},"approvalPolicy":"never"});
        let previous = self.codex.as_ref().map(|c| c.id);
        let method = if let Some(id) = previous {
            params["threadId"] = json!(id);
            params["excludeTurns"] = json!(true);
            "thread/resume"
        } else {
            params["historyMode"] = json!("legacy");
            params["threadSource"] = json!("user");
            "thread/start"
        };
        let model = route.temporary.as_ref().map(|p| p.model().to_owned());
        if let Some(profile) = route.temporary {
            ensure!(
                previous.is_some() && route.provider == "turnraft",
                "Invalid temporary profile"
            );
            server.temporary_endpoint = Some(profile.endpoint().to_owned());
            profile.attach(&mut params);
        }
        let response = server.rpc(method, params)?;
        if summary_only {
            ensure!(
                response["sandbox"]["type"] == "readOnly" && response["approvalPolicy"] == "never",
                "Codex did not confirm read-only summary permissions"
            );
        }
        ensure!(
            model.is_none_or(|model| response["model"] == model),
            "Codex selected a different model for this temporary profile"
        );
        ensure!(
            response["modelProvider"] == route.provider,
            "Codex destination changed during startup"
        );
        let th = &response["thread"];
        let id = Uuid::parse_str(th["id"].as_str().context("Missing Codex ID")?)?;
        ensure!(
            previous.is_none_or(|old| id == old)
                && th["cwd"] == json!(workspace)
                && th["status"]["type"] != "active",
            "Unexpected or active Codex thread"
        );
        let path = PathBuf::from(th["path"].as_str().context("No persistent Codex rollout")?);
        let rel = path
            .strip_prefix(home.canonicalize()?)
            .context("Different Codex home")?
            .to_owned();
        if previous.is_some() {
            ensure!(self.rollout(home)? == path, "Codex path changed");
        }
        let link = self.codex.get_or_insert_with(|| Mirror {
            id,
            hash: String::new(),
            events: 0,
            updates: vec![],
            native: None,
            destination: None,
            sent: Default::default(),
        });
        link.native = Some(rel);
        link.destination = Some(route.destination);
        self.rollout(home)?;
        self.codex_error = None;
        Ok(())
    }

    pub(super) fn check_destination(
        &self,
        server: &mut runner::CodexServer,
    ) -> Result<destination::Destination> {
        let old = self
            .codex
            .as_ref()
            .and_then(|link| link.destination.as_ref());
        let pinned = if old.is_some_and(|d| d.pinned) {
            self.pinned_provider(&Library::local()?.homes["codex"])?
        } else {
            None
        };
        let config = destination::Destination::settings(server, &self.team.workspace)?;
        let current = destination::Destination::check(&config, pinned.as_deref(), old)?;
        ensure!(
            old == Some(&current),
            "Codex destination changed during this turn"
        );
        Ok(destination::Destination::workspace_default(&config)?.0)
    }

    // One native thread per assignment. Keep credentials, old turns, and
    // temporary lead overrides outside the member's independent connection.
    pub(super) fn native_member(
        &mut self,
        stop: &Path,
        reviewed_default: Option<destination::Destination>,
        call: usize,
        task: String,
        context: Value,
    ) -> Result<String> {
        use destination::Destination;
        let workspace = &self.team.workspace;
        let home = &Library::local()?.homes["codex"];
        let write = self.team.writers.contains(&self.current);
        ensure!(
            workspace.canonicalize()? == *workspace,
            "Workspace changed during the run"
        );
        let mut server = runner::CodexServer::launch(home, workspace, Some(stop))?;
        let config = Destination::settings(&mut server, workspace)?;
        let (default, provider) = Destination::workspace_default(&config)?;
        ensure!(
            reviewed_default.is_none_or(|expected| expected == default),
            "Codex member destination changed before dispatch"
        );
        let response = server.rpc(
            "thread/start",
            json!({
                "cwd":workspace, "sandbox":if write {"workspace-write"}else{"read-only"},
                "approvalPolicy":"never", "historyMode":"legacy", "threadSource":"user"
            }),
        )?;
        let thread = &response["thread"];
        let id = Uuid::parse_str(thread["id"].as_str().context("Missing Codex member ID")?)?;
        let chat = self.chat.as_mut().context("Missing conversation")?;
        ensure!(
            response["approvalPolicy"] == "never"
                && response["sandbox"]["type"] == if write { "workspaceWrite" } else { "readOnly" },
            "Codex member permissions did not match the assignment"
        );
        ensure!(
            !id.is_nil()
                && self.codex.as_ref().is_none_or(|lead| lead.id != id)
                && !chat.codex_threads.contains_key(&call)
                && !chat.codex_threads.values().any(|old| *old == id)
                && thread["cwd"] == json!(workspace)
                && thread["status"]["type"] == "idle"
                && response["modelProvider"] == provider,
            "Unexpected Codex member thread or provider"
        );
        let path = Path::new(
            thread["path"]
                .as_str()
                .context("Missing Codex member path")?,
        );
        let relative = path
            .strip_prefix(home.canonicalize()?)
            .context("Different Codex home")?;
        ensure!(
            Self::thread_path(home, relative, id)? == path,
            "Invalid Codex member path"
        );
        let current = Destination::settings(&mut server, workspace)?;
        ensure!(
            Destination::workspace_default(&current)?.0 == default,
            "Codex member destination changed during startup"
        );
        let response = server.rpc(
            "turn/start",
            json!({
                "threadId":id, "input":[{"type":"text","text":task}], "additionalContext":context
            }),
        )?;
        let turn = response["turn"]["id"]
            .as_str()
            .filter(|turn| !turn.is_empty())
            .context("Missing Codex member turn")?;
        chat.codex_threads.insert(call, id);
        chat.member_turns.insert(call, turn.into());
        if let Err(error) = self.persist() {
            server.interrupt(id, turn);
            return Err(error);
        }
        server.finish(id, turn)
    }

    pub(super) fn native_request(
        &mut self,
        server: &mut runner::CodexServer,
        text: &str,
        context: Value,
    ) -> Result<String> {
        let id = self
            .codex
            .as_ref()
            .context("Missing native Codex thread")?
            .id;
        self.check_destination(server)?;
        let result=server.rpc("turn/start",json!({"threadId":id,"input":[{"type":"text","text":text}],"additionalContext":context}))?;
        let turn = result["turn"]["id"]
            .as_str()
            .context("Codex did not return the turn ID")?;
        let offset = self
            .chat
            .as_ref()
            .context("Missing conversation")?
            .events
            .len()
            + 1;
        self.codex
            .as_mut()
            .unwrap()
            .sent
            .insert(turn.to_owned(), offset);
        if let Err(error) = self.persist() {
            server.interrupt(id, turn);
            return Err(error);
        }
        server.finish(id, turn)
    }
}
