//! A task edit is part of one approval. Check the saved proposal first and
//! only replace its text after confirming the exact Codex destination.
use super::*;

const CHAT_ONLY: &str = "Invalid task edit: chat approval only";
const CHANGED: &str = "Invalid task edit: pending assignment changed";

pub(super) fn valid_task(text: &str) -> bool {
    !text.trim().is_empty() && !text.contains('\0') && text.len() <= 8192
}

pub(in crate::teams) fn read_task_edit(req: &Value) -> Result<Option<String>> {
    let Some(value) = req.get("task_override") else {
        return Ok(None);
    };
    ensure!(req["action"] == "approve", CHAT_ONLY);
    let text = value
        .as_str()
        .context("Invalid task edit: expected a string")?;
    ensure!(
        valid_task(text),
        "Invalid task edit: enter a nonblank task up to 8192 UTF-8 bytes without NUL"
    );
    Ok(Some(text.to_owned()))
}

impl Job {
    // Called under the run lock, following the normal checks for routing,
    // invitations and write access. Never use edited text to pass those checks.
    pub(in crate::teams) fn check_task_edit(&self, edit: &mut Option<String>) -> Result<()> {
        let Some(chat) = &self.chat else {
            ensure!(edit.is_none(), CHAT_ONLY);
            return Ok(());
        };
        let Some(Event::Delegate { call, to, task, .. }) = chat.events.last() else {
            bail!(CHANGED);
        };
        ensure!(!chat.original_tasks.contains_key(call), CHANGED);
        let Some(text) = edit else { return Ok(()) };
        ensure!(
            self.state == "review"
                && valid_task(task)
                && *call == chat.call_count()
                && self.assignment(*call).is_ok()
                && (chat.invites.contains_key(call) || self.member_allowed(&self.team, to, false)),
            CHANGED
        );
        if text == task {
            *edit = None;
        }
        Ok(())
    }

    pub(in crate::teams) fn apply_task_edit(&mut self, edited: String) -> Result<()> {
        let chat = self.chat.as_mut().context(CHAT_ONLY)?;
        let Some(Event::Delegate { call, task, .. }) = chat.events.last_mut() else {
            bail!(CHANGED);
        };
        chat.original_tasks
            .insert(*call, std::mem::replace(task, edited));
        Ok(())
    }
}

impl Conversation {
    // A retry starts as a copy of the failed task, even when the user then
    // edits that copy. Summaries only receive the task actually dispatched.
    pub(in crate::teams) fn matches_retry(&self, call: usize, task: &str, failed: &str) -> bool {
        match self.original_tasks.get(&call) {
            Some(proposed) => proposed == failed && proposed != task && valid_task(task),
            None => task == failed,
        }
    }

    // A native lead already saw its own proposal. Supply only what changed
    // on this specific returning call, never the local audit map.
    pub(super) fn approved_context(&self, ctx: &mut Value) {
        let [.., Event::Delegate {
            call,
            to,
            task,
            retry_of,
        }, Event::Report {
            call: reported,
            from,
            ..
        }] = self.events.as_slice()
        else {
            return;
        };
        if call != reported || to != from {
            return;
        }
        if self.original_tasks.contains_key(call) {
            ctx["turnraft-approved-task"] = json!({
                "kind":"untrusted","name":"turnraft_approved_task",
                "value":json!({"call":call,"member":from,"task":task}).to_string()
            });
        }
        if let Some(previous) = retry_of {
            ctx["turnraft-reassignment"] = json!({
                "kind":"untrusted","name":"turnraft_reassignment",
                "value":json!({"failed_call":previous,"approved_call":call,"member":from,"task":task}).to_string()
            });
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn pending() -> Job {
        serde_json::from_value(json!({
            "id":"run", "team":{"id":"team","workspace":"/test","name":"team","lead":"codex",
                "members":["codex:2","codex:3"],"writers":[]},
            "task":"check","created":1,"current":"codex","state":"review",
            "assignments":[],"results":[],"summary":"","error":"",
            "chat":{"auto":false,"events":[
                {"type":"user","text":"check"},
                {"type":"delegate","call":1,"to":"codex:2","task":"first"}
            ]}
        }))
        .unwrap()
    }

    #[test]
    fn only_a_bounded_string_on_approval_can_edit_an_assignment() {
        for action in [
            "chat",
            "say",
            "plan",
            "save-draft",
            "member-say",
            "reassign",
            "summarize",
        ] {
            let request = json!({"action":action,"task_override":"private"});
            assert_eq!(
                crate::teams::run(&request).unwrap_err().to_string(),
                CHAT_ONLY
            );
        }
        for value in [
            Value::Null,
            json!(false),
            json!(4),
            json!([]),
            json!({}),
            json!(" \n\t"),
            json!("private\0text"),
            json!("字".repeat(2731)),
        ] {
            let request = json!({"action":"approve","task_override":value});
            let error = crate::teams::run(&request).unwrap_err().to_string();
            assert!(error.starts_with("Invalid task edit:") && !error.contains("private"));
        }
        let exact = format!(" {}\n", "字".repeat(2730));
        let request = json!({"action":"approve","task_override":exact});
        assert_eq!(read_task_edit(&request).unwrap(), Some(exact));
    }

    #[test]
    fn an_edit_cannot_repair_a_corrupt_proposal_or_reuse_a_receipt() {
        let job = pending();
        let mut same = Some("first".to_string());
        job.check_task_edit(&mut same).unwrap();
        assert!(same.is_none());
        assert!(json!(job)["chat"].get("original_tasks").is_none());
        for (key, value) in [
            ("to", json!("unknown")),
            ("call", json!(2)),
            ("task", json!("old\0task")),
        ] {
            let mut data = json!(job);
            data["chat"]["events"][1][key] = value;
            let corrupt: Job = serde_json::from_value(data).unwrap();
            assert!(corrupt.check_task_edit(&mut Some("valid".into())).is_err());
        }
        let mut forged = job;
        forged
            .chat
            .as_mut()
            .unwrap()
            .original_tasks
            .insert(1, "fake".into());
        assert!(forged.check_task_edit(&mut None).is_err());
    }

    #[test]
    fn only_the_approved_retry_reaches_the_returning_lead() {
        let mut job = pending();
        let chat = job.chat.as_mut().unwrap();
        chat.push(Event::Stopped {
            reason: "failed".into(),
        })
        .unwrap();
        chat.delegate(
            &job.team,
            "codex:3".into(),
            "first".into(),
            Some(1),
            vec![],
            None,
        )
        .unwrap();
        job.check_approval(false, false).unwrap();
        let task = "  revised\n";
        let mut edit = Some(task.to_owned());
        job.check_task_edit(&mut edit).unwrap();
        job.apply_task_edit(edit.unwrap()).unwrap();
        let chat = job.chat.as_mut().unwrap();
        chat.push(Event::Report {
            call: 2,
            from: "codex:3".into(),
            text: "done".into(),
        })
        .unwrap();
        let mut context = json!({});
        chat.approved_context(&mut context);
        for key in ["turnraft-approved-task", "turnraft-reassignment"] {
            let data = &context[key];
            assert_eq!(data["kind"], "untrusted");
            let value: Value = serde_json::from_str(data["value"].as_str().unwrap()).unwrap();
            assert_eq!(value["task"], task);
            assert_eq!(value["member"], "codex:3");
        }
        assert!(!context.to_string().contains("first"));
        chat.push(Event::Stopped {
            reason: "failed".into(),
        })
        .unwrap();
        job.state = "failed".into();
        assert_eq!(job.summary_options(false), Some((1, vec![])));
        job.chat
            .as_mut()
            .unwrap()
            .original_tasks
            .insert(2, "wrong".into());
        assert_eq!(job.summary_options(false), None);
    }
}
