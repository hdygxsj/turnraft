//! A live approval carries this grant directly to one dispatch. A serialized
//! record can only restrict future access, never confer permission.
use super::*;

const INVALID: &str = "Invalid write once: approve a read-only subagent with --invite";

pub(in crate::teams) fn read_write_once(req: &Value) -> Result<bool> {
    let Some(value) = req.get("write_once") else {
        return Ok(false);
    };
    ensure!(
        req["action"] == "approve"
            && req["invite"] == true
            && req.get("allow_write").is_none_or(|v| v == false)
            && req.get("auto").is_none_or(|v| v == false)
            && req.get("auto_invite").is_none(),
        INVALID
    );
    value.as_bool().context(INVALID)
}

// No Clone or Deserialize: the approval is consumed at the dispatch boundary.
pub(in crate::teams) struct Grant {
    call: usize,
    member: String,
}

impl Job {
    pub(in crate::teams) fn check_member_resume(&self, call: usize) -> Result<()> {
        if let Some(chat) = &self.chat {
            // A native write on a read-only scope must never become a new
            // launch, even if the display marker was deleted locally.
            let written = chat.codex_permissions.get(&call) == Some(&true)
                || chat
                    .claude_threads
                    .get(&call)
                    .is_some_and(|link| link.write)
                || chat
                    .opencode_threads
                    .get(&call)
                    .is_some_and(|link| link.write);
            let temporary = chat.was_write_once(call)
                || written && chat.assignment_scopes.get(&call).is_some_and(|s| !s.write);
            ensure!(
                !temporary,
                "This assignment was writable once. View its history instead."
            );
        }
        Ok(())
    }

    pub(in crate::teams) fn approve_write_once(&self) -> Result<Grant> {
        ensure!(self.state == "review", INVALID);
        let chat = self.chat.as_ref().context(INVALID)?;
        let Some((Event::Delegate { call, to, .. }, prior)) = chat.events.split_last() else {
            bail!(INVALID);
        };
        let role = match chat.invites.get(call) {
            Some(invite) => {
                ensure!(
                    chat.invitation_matches(*call, to) && !chat.guests.contains_key(to),
                    INVALID
                );
                &invite.role
            }
            None => {
                &chat
                    .guests
                    .get(to)
                    .filter(|s| !s.write)
                    .context(INVALID)?
                    .role
            }
        };
        ensure!(
            guests::guest_id(to).is_some_and(|(client, _)| runner::supports_client(client))
                && self.team.lead != *to
                && !self.team.members.contains(to)
                && !chat.dismissed.contains(to)
                && !chat.auto_invited.contains(call)
                && *call == chat.call_count()
                && guests::valid_role(role)
                && chat
                    .assignment_scopes
                    .get(call)
                    .is_none_or(|s| !s.write && s.role == *role)
                && !prior.iter().any(|event| matches!(
                    event,
                    Event::Delegate {call:n,..} | Event::Report {call:n,..} if n >= call
                )),
            INVALID
        );
        Ok(Grant {
            call: *call,
            member: to.clone(),
        })
    }
}

impl Conversation {
    pub(in crate::teams) fn was_write_once(&self, call: usize) -> bool {
        self.write_once.contains(&call)
    }

    pub(super) fn begin_dispatch(&mut self, grant: Option<Grant>) -> Result<bool> {
        let Some(Event::Delegate { call, to, .. }) = self.events.last() else {
            bail!("No pending delegation");
        };
        self.write_once.retain(|n| *n < *call);
        let Some(grant) = grant else { return Ok(false) };
        ensure!(
            *call == grant.call
                && *to == grant.member
                && self.guests.get(to).is_some_and(|guest| !guest.write)
                && !self.dismissed.contains(to),
            INVALID
        );
        self.write_once.push(*call);
        Ok(true)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn pending() -> Job {
        serde_json::from_value(json!({
            "id":uuid(), "state":"review", "current":"codex", "task":"inspect",
            "created":1, "assignments":[], "results":[], "summary":"", "error":"",
            "team":{"id":uuid(),"name":"review","workspace":"/project",
                "lead":"codex","members":["claude"],"writers":[]},
            "chat":{"auto":false,
                "events":[
                    {"type":"user","text":"inspect","route":["+codex","@1"]},
                    {"type":"delegate","call":1,"to":"codex:sub1","task":"edit"}
                ],
                "invites":{"1":{"agent":"codex","role":"reviewer"}},
                "assignment_scopes":{"1":{"role":"reviewer","write":false}}
            }
        }))
        .unwrap()
    }

    #[test]
    fn only_explicit_manual_approval_can_request_write_once() {
        let req = json!({"action":"approve","invite":true,"write_once":true});
        assert!(read_write_once(&req).unwrap());
        assert!(!read_write_once(&json!({"action":"approve","invite":true})).unwrap());
        for (field, value) in [
            ("invite", json!(false)),
            ("invite", json!("true")),
            ("allow_write", json!(true)),
            ("allow_write", json!(0)),
            ("auto", json!(true)),
            ("auto_invite", json!(["codex"])),
            ("write_once", Value::Null),
            ("write_once", json!(1)),
            ("write_once", json!("true")),
            ("write_once", json!([1])),
        ] {
            let mut invalid = req.clone();
            invalid[field] = value;
            assert_eq!(
                crate::teams::run(&invalid).unwrap_err().to_string(),
                INVALID
            );
        }
        for action in [
            "orders",
            "chat",
            "say",
            "reassign",
            "plan",
            "save-draft",
            "member-say",
            "summarize",
        ] {
            let mut invalid = req.clone();
            invalid["action"] = json!(action);
            assert_eq!(
                crate::teams::run(&invalid).unwrap_err().to_string(),
                INVALID
            );
        }
        for mut proposal in [
            json!({"protocol":PROTOCOL,"type":"delegate","to":"codex:sub1","task":"edit"}),
            json!({"protocol":PROTOCOL,"type":"invite","agent":"codex","role":"review","task":"edit"}),
        ] {
            proposal["write_once"] = json!(true);
            assert!(Decision::parse(&proposal.to_string()).is_err());
        }
    }

    #[test]
    fn archived_markers_cannot_grant_writes_or_reach_the_lead() {
        let mut job = pending();
        job.admit_guest(false).unwrap();
        let chat = job.chat.as_mut().unwrap();
        chat.write_once = vec![1, 2];
        assert!(!chat.begin_dispatch(None).unwrap());
        assert!(chat.write_once.is_empty());
        assert!(!job.member_write("codex:sub1"));
        assert!(json!(job)["chat"].get("write_once").is_none());
    }

    #[test]
    fn the_same_guest_must_be_approved_again_even_on_an_explicit_return() {
        let mut job = pending();
        let grant = job.approve_write_once().unwrap();
        job.admit_guest(false).unwrap();
        let chat = job.chat.as_mut().unwrap();
        assert!(chat.begin_dispatch(Some(grant)).unwrap());
        assert!(!chat.guests["codex:sub1"].write && !chat.assignment_scopes[&1].write);
        assert_eq!(chat.write_once, [1]);
        assert!(chat.context().unwrap().get("write_once").is_none());
        chat.record_report(1, "codex:sub1".into(), "reviewed".into())
            .unwrap();
        assert_eq!(
            chat.requested_route(&chat.events).unwrap().unwrap(),
            ["codex:sub1"]
        );
        chat.delegate(
            &job.team,
            "codex:sub1".into(),
            "again".into(),
            None,
            vec![],
            None,
        )
        .unwrap();
        let mut renewed: Job = serde_json::from_value(json!(job)).unwrap();
        let grant = renewed.approve_write_once().unwrap();
        let chat = job.chat.as_mut().unwrap();
        assert!(!chat.begin_dispatch(None).unwrap());
        assert_eq!(chat.write_once, [1]);
        let second = renewed.chat.as_mut().unwrap();
        assert!(second.begin_dispatch(Some(grant)).unwrap());
        assert_eq!(second.write_once, [1, 2]);
        assert!(!renewed.member_write("codex:sub1"));
    }

    #[test]
    fn only_the_reviewed_read_only_guest_and_exact_call_can_receive_a_grant() {
        for (path, value) in [
            ("/state", json!("working")),
            ("/chat/events/1/to", json!("claude")),
            ("/chat/events/1/call", json!(2)),
            ("/chat/assignment_scopes/1/write", json!(true)),
            ("/chat/assignment_scopes/1/role", json!("changed")),
        ] {
            let mut job = json!(pending());
            *job.pointer_mut(path).unwrap() = value;
            let changed: Job = serde_json::from_value(job).unwrap();
            assert!(changed.approve_write_once().is_err());
        }
        let mut job = pending();
        let grant = job.approve_write_once().unwrap();
        job.admit_guest(true).unwrap();
        let chat = job.chat.as_mut().unwrap();
        assert!(chat.begin_dispatch(Some(grant)).is_err());
        assert!(chat.write_once.is_empty());
        chat.record_report(1, "codex:sub1".into(), "ok".into())
            .unwrap();
        chat.delegate(
            &job.team,
            "codex:sub1".into(),
            "again".into(),
            None,
            vec![],
            None,
        )
        .unwrap();
        assert!(job.approve_write_once().is_err());
    }

    #[test]
    fn one_time_threads_cannot_reopen_via_a_group_launch() {
        let mut job = pending();
        let id = Uuid::new_v4();
        let key = format!("codex:{id}");
        let chat = job.chat.as_mut().unwrap();
        chat.codex_threads.insert(1, id);
        chat.write_once.push(1);
        assert!(job.verify_codex_link(&key, Some(1)).is_err());
        let chat = job.chat.as_mut().unwrap();
        chat.write_once.clear();
        chat.codex_permissions.insert(1, true);
        assert!(job.verify_codex_link(&key, Some(1)).is_err());
    }
}
