//! One guarded send per reviewed member thread. Sending a follow-up never
//! mutates the bridge events, consumes a lead approval or delegates a task.
use super::*;
const INVALID: &str = "Cannot verify the member session";
const STALE: &str = "Member changed or busy. Refresh first.";

impl Job {
    pub(in crate::teams) fn send_member(
        &self,
        call: usize,
        version: &str,
        task: Option<&str>,
        after_stop: bool,
        confirm_settings: bool,
    ) -> Result<Value> {
        self.check_member_resume(call)?;
        ensure!(
            version.len() == 64 && version.bytes().all(|b| b.is_ascii_hexdigit()),
            STALE
        );
        let stop = file(&self.id, &format!("member-{call}-{version}.stop"))?;
        let Some(task) = task else {
            ensure!(
                acquire(file(&self.id, "active")?).is_err(),
                "No active request"
            );
            File::create_new(stop)?;
            return Ok(Value::Null);
        };
        let _active = acquire(file(&self.id, "active")?)?;
        let workspace = &self.team.workspace;
        ensure!(
            workspace.is_absolute()
                && workspace.parent().is_some()
                && workspace.canonicalize()? == *workspace,
            STALE
        );
        let _guard = lock(workspace)?;
        let _roster = lock_roster(&self.team.id)?;
        if self
            .chat
            .as_ref()
            .is_some_and(|c| c.codex_threads.contains_key(&call))
        {
            let _settings = crate::config::member_use::read_guard("codex")?;
            if stop.exists() {
                fs::remove_file(&stop)?;
            }
            let result =
                self.send_codex_member(call, version, task, after_stop, confirm_settings, &stop);
            let _ = fs::remove_file(&stop);
            return result;
        }
        let claude = self
            .chat
            .as_ref()
            .is_some_and(|c| c.claude_threads.contains_key(&call));
        let (agent, name) = if claude {
            ("claude", "Claude Code")
        } else {
            ("opencode", "OpenCode")
        };
        let _settings = crate::config::member_use::read_guard(agent)?;
        if stop.exists() {
            fs::remove_file(&stop)?;
        }
        let check = || -> Result<Value> {
            let current = read_job(&self.id)?;
            ensure!(current.team.workspace == *workspace, STALE);
            let page = current.member_history(call, None)?;
            ensure!(
                page["member_version"] == version
                    && page["member"].as_str().and_then(|m| m.split(':').next()) == Some(agent),
                STALE
            );
            Ok(page)
        };
        let reviewed = check()?;
        ensure!(
            reviewed["member_destination"]["state"] == "same" || confirm_settings,
            "Review the {name} settings and model in member-history. Use --confirm-settings to acknowledge the current settings."
        );
        ensure!(
            reviewed["after_stop"] != true || after_stop,
            "Review the interrupted request and workspace changes first. \
             {name} may retain the request in context. Use --after-stop to confirm."
        );
        let session = reviewed["thread_id"].as_str().context(INVALID)?;
        let result = if claude {
            runner::resume_claude(
                workspace,
                reviewed["write"] == true,
                session,
                task,
                &stop,
                || check().map(|_| ()),
            )
        } else {
            runner::resume_opencode(
                workspace,
                reviewed["write"] == true,
                session,
                task,
                &stop,
                |v2| {
                    let current = check()?;
                    ensure!(
                        (current["opencode_format"] == "v2") == v2,
                        "OpenCode version and session storage differ"
                    );
                    Ok(())
                },
            )
        };
        if let Some(runner::StoppedMember(role)) =
            result.as_ref().err().and_then(|e| e.downcast_ref())
        {
            // If verification or persistence fails, history stays read-only.
            if opencode::record_stop(self, call, &reviewed, task, role).is_err() {
                let _ = fs::remove_file(&stop);
                bail!(
                    "Cancelled. Could not verify the interruption. Check OpenCode before retrying."
                );
            }
        }
        if stop.exists() {
            let _ = fs::remove_file(&stop);
        }
        let reply = result?;
        let page = read_job(&self.id)?.member_history(call, None)?;
        ensure!(
            (!claude
                || (page["thread_id"] == session && claude::verified_append(&reviewed, &page)?))
                && page["busy"] == false
                && page["total"].as_u64() == reviewed["total"].as_u64().map(|n| n + 1)
                && page["turns"]
                    .as_array()
                    .and_then(|a| a.last())
                    .is_some_and(|t| t["aborted"] == false
                        && t["messages"][0]["text"] == task
                        && t["messages"][1]["text"] == reply),
            "{name} follow-up not verified. Check the session before retrying."
        );
        // Only a verified reply with unchanged inputs establishes a new
        // baseline. Return its new token immediately, including to CLI users.
        if page["member_destination"]["state"] != "same"
            && reviewed["settings_revision"].is_string()
            && reviewed["settings_revision"] == page["settings_revision"]
            && save(&destination_file(self, call)?, &page["settings_revision"]).is_ok()
        {
            return read_job(&self.id)?.member_history(call, None);
        }
        Ok(page)
    }
}
