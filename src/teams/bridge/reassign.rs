//! A user may replace the recipient of a failed task. The replacement is
//! always a fresh proposal, with no approval or attachments carried over.
use super::*;

pub(in crate::teams) enum Reassignment {
    Member(String),
    Invite(Invitation),
}

impl Reassignment {
    pub(in crate::teams) fn parse(req: &Value) -> Result<Self> {
        ensure!(
            req["auto"] != true && req["invite"] != true && req["allow_write"] != true,
            "Review the reassignment before granting permissions"
        );
        let to = req["to"].as_str().context("Missing to")?;
        if let Some(agent) = to.strip_prefix('+') {
            ensure!(
                runner::supports_client(agent),
                "Choose a supported subagent client"
            );
            let role = req["role"]
                .as_str()
                .filter(|role| !role.chars().any(char::is_control))
                .map(str::trim)
                .filter(|role| guests::valid_role(role))
                .context("A new subagent requires --role (1 to 120 characters without controls)")?;
            Ok(Self::Invite(Invitation {
                agent: agent.into(),
                role: role.into(),
            }))
        } else {
            ensure!(
                req.get("role").is_none(),
                "--role requires a new +client subagent"
            );
            Ok(Self::Member(to.into()))
        }
    }
}

pub(in crate::teams) struct Failure<'a> {
    pub call: usize,
    pub member: &'a str,
    pub task: &'a str,
    summary_attempted: bool,
}

// Only a failed member invocation qualifies. A successful report followed
// by a failed lead turn must never offer to run that member again.
pub(super) fn failure(events: &[Event]) -> Option<Failure<'_>> {
    let index = events
        .iter()
        .rposition(|e| !matches!(e, Event::Stopped { .. }))?;
    let [Event::Delegate { call, to, task, .. }, Event::Stopped { reason }, later @ ..] =
        &events[index..]
    else {
        return None;
    };
    if reason != "failed" || !later.iter().all(|event| {
        matches!(event, Event::Stopped { reason } if reason == "failed" || reason == "cancelled")
    }) {
        return None;
    }
    Some(Failure {
        call: *call,
        member: to,
        task,
        summary_attempted: !later.is_empty(),
    })
}

impl Conversation {
    // Count only invitations still reachable after spending one call on
    // this retry. An @N needs the original member, never another slot.
    pub(super) fn check_replacement_slot(&self, prior: &[Event]) -> Result<()> {
        let left = Self::calls_left(prior)
            .checked_sub(1)
            .context("Delegation limit reached")?;
        let reserved = self
            .requested_route(prior)?
            .unwrap_or_default()
            .into_iter()
            .take(left)
            .filter(|target| target.starts_with('+'))
            .count();
        ensure!(
            self.slots() > reserved,
            "No subagent slot available after reserving requested invitations"
        );
        Ok(())
    }

    // Recompute the proposal from the history before the pending call.
    // This check precedes any user-approved task edits or attachments.
    pub(super) fn check_replacement_invite(
        &self,
        prior: &[Event],
        call: usize,
        to: &str,
        request: &Invitation,
    ) -> Result<()> {
        self.check_replacement_slot(prior)?;
        let id = format!("{}:sub{}", request.agent, self.next_guest_number(prior)?);
        ensure!(
            to == id
                && self
                    .assignment_scopes
                    .get(&call)
                    .is_some_and(|scope| !scope.write && scope.role == request.role)
                && !self.report_requests.contains_key(&call)
                && !self.shared_reports.contains_key(&call)
                && !self.report_excerpts.contains_key(&call)
                && !self.auto,
            "Subagent reassignment changed"
        );
        Ok(())
    }
}

impl Job {
    pub(in crate::teams) fn failed_assignment(&self) -> Option<Failure<'_>> {
        let chat = self.chat.as_ref()?;
        let failed = failure(&chat.events)?;
        if chat.parallel.contains_key(&failed.call) {
            return None;
        }
        // A failed read-only partial summary appends another stop. The
        // original member is still eligible until a lead reply is accepted.
        let eligible = if failed.summary_attempted {
            self.current == self.team.lead
                && self
                    .summary_options(false)
                    .is_some_and(|(_, missing)| missing == [failed.call])
        } else {
            self.state == "failed" && self.current == failed.member
        };
        // A missing guest needed later would leave an unapprovable review.
        (eligible
            && self.recorded_member(failed.member)
            && failed.call == chat.call_count()
            && edits::valid_task(failed.task)
            && chat.remaining() > 0
            && chat.requested_route(&chat.events).is_ok())
        .then_some(failed)
    }

    // Only the exact member being replaced can be offline. A different
    // instance using the same executable must still pass the usual checks.
    pub(in crate::teams) fn replaced_member(&self, action: &Action) -> Option<&str> {
        let chat = self.chat.as_ref()?;
        match action {
            Action::Reassign(Reassignment::Invite(_)) => Some(self.failed_assignment()?.member),
            Action::Approve { invite: true, .. } => {
                let (
                    Event::Delegate {
                        call,
                        retry_of: Some(source),
                        ..
                    },
                    prior,
                ) = chat.events.split_last()?
                else {
                    return None;
                };
                chat.invites.get(call)?;
                let failed = failure(prior)?;
                (failed.call == *source && self.recorded_member(failed.member))
                    .then_some(failed.member)
            }
            _ => None,
        }
    }

    pub(in crate::teams) fn reassign_clients(&self, failed: &str) -> Vec<&'static str> {
        let Some(chat) = &self.chat else {
            return vec![];
        };
        if self.team.check_clients(false, Some(failed)).is_err()
            || chat.check_replacement_slot(&chat.events).is_err()
            || chat.next_guest_number(&chat.events).is_err()
        {
            return vec![];
        }
        runner::invitation_clients()
    }

    pub(in crate::teams) fn reassign(&mut self, target: Reassignment) -> Result<()> {
        let failed = self
            .failed_assignment()
            .context("No failed assignment available for review")?;
        let call = failed.call;
        let task = failed.task.to_owned();
        if let Reassignment::Member(to) = &target {
            ensure!(
                self.member_allowed(&self.team, to, false),
                "Choose an existing team member"
            );
        }
        let chat = self.chat.as_mut().context("Not a conversation")?;
        let help_for = chat.help_for.get(&call).copied();
        match target {
            Reassignment::Member(to) => {
                chat.delegate(&self.team, to, task, Some(call), vec![], help_for)?;
            }
            Reassignment::Invite(request) => {
                chat.invite(&self.team, request, task, Some(call), vec![], help_for)?;
            }
        }
        chat.auto = false;
        self.current.clone_from(&self.team.lead);
        self.error.clear();
        self.updated = Some(chrono::Utc::now().timestamp_millis());
        self.state = "review".into();
        self.persist()
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn explicit_role_is_only_valid_for_a_new_client_and_grants_no_permissions() {
        let request = json!({"to":"+codex","role":" 复核 "});
        let Reassignment::Invite(invitation) = Reassignment::parse(&request).unwrap() else {
            panic!("expected invitation")
        };
        assert_eq!(invitation.agent, "codex");
        assert_eq!(invitation.role, "复核");
        for id in ["claude", "codex:2", "opencode:sub1"] {
            assert!(
                matches!(Reassignment::parse(&json!({"to":id})), Ok(Reassignment::Member(to)) if to == id)
            );
            for role in [Value::Null, json!(""), json!("new role")] {
                assert!(Reassignment::parse(&json!({"to":id,"role":role})).is_err());
            }
        }
        assert!(Reassignment::parse(&json!({"to":"+claude","role":"审".repeat(120)})).is_ok());
        for invalid in [
            json!({"to":"+claude"}),
            json!({"to":"+claude","role":null}),
            json!({"to":"+claude","role":42}),
            json!({"to":"+claude","role":"   "}),
            json!({"to":"+claude","role":"审".repeat(121)}),
            json!({"to":"+claude","role":"audit\n"}),
            json!({"to":"+codex:2","role":"audit"}),
            json!({"to":"++codex","role":"audit"}),
            json!({"to":"+unknown","role":"audit"}),
        ] {
            assert!(Reassignment::parse(&invalid).is_err(), "{invalid}");
        }
        for flag in ["auto", "invite", "allow_write"] {
            let mut unsafe_request = request.clone();
            unsafe_request[flag] = json!(true);
            assert!(Reassignment::parse(&unsafe_request).is_err());
        }
        for action in ["say", "approve", "plan", "chat"] {
            let raw = json!({"action":action,"role":"override"});
            assert!(crate::teams::run(&raw)
                .unwrap_err()
                .to_string()
                .contains("--role"));
        }
        for action in ["reassign", "approve", "say"] {
            let raw = json!({"action":action,"retry_of":1});
            assert!(crate::teams::run(&raw)
                .unwrap_err()
                .to_string()
                .contains("failed assignment"));
        }
    }

    fn replacement() -> Value {
        json!({
            "auto":false,
            "invites":{"1":{"agent":"codex","role":"build"},"2":{"agent":"codex","role":"audit"}},
            "guests":{"codex:sub1":{"role":"build","write":true}},
            "assignment_scopes":{"1":{"role":"build","write":true},"2":{"role":"audit","write":false}},
            "events":[
                {"type":"user","text":"review","route":["+codex","@1"]},
                {"type":"delegate","call":1,"to":"codex:sub1","task":"inspect"},
                {"type":"stopped","reason":"failed"},
                {"type":"delegate","call":2,"to":"codex:sub2","task":"inspect","retry_of":1}
            ]
        })
    }

    #[test]
    fn pending_replacement_rechecks_the_failure_role_id_and_read_only_scope() {
        let chat: Conversation = serde_json::from_value(replacement()).unwrap();
        chat.check_pending_target().unwrap();
        for (field, value) in [
            ("/events/2/reason", json!("cancelled")),
            ("/events/3/task", json!("other")),
            ("/events/3/retry_of", json!(null)),
            ("/events/3/retry_of", json!(2)),
            ("/events/3/to", json!("codex:sub3")),
            ("/events/3/to", json!("codex:sub1")),
            ("/invites/2/role", json!("other")),
            ("/assignment_scopes/2/write", json!(true)),
            ("/assignment_scopes/2/role", json!("other")),
            ("/auto", json!(true)),
        ] {
            let mut data = replacement();
            *data.pointer_mut(field).unwrap() = value;
            let chat: Conversation = serde_json::from_value(data).unwrap();
            assert!(chat.check_pending_target().is_err(), "{field}");
        }
        for field in ["report_requests", "shared_reports"] {
            let mut data = replacement();
            data[field] = json!({"2":[1]});
            let chat: Conversation = serde_json::from_value(data).unwrap();
            assert!(chat.check_pending_target().is_err(), "{field}");
        }
    }

    #[test]
    fn only_reachable_invitations_reserve_slots_for_the_original_route() {
        let mut data = replacement();
        // With one failed call and a pending retry, two later steps can run.
        data["guests"]["claude:sub2"] = json!({"role":"audit","write":false});
        data["guests"]["claude:sub3"] = json!({"role":"tests","write":false});
        data["events"][3]["to"] = json!("codex:sub4");
        for (route, allowed) in [
            (json!(["+codex", "@1", "@1", "+claude"]), true),
            (json!(["+codex", "@1", "+claude", "@3"]), false),
            (json!(["+codex", "+claude", "@2"]), false),
        ] {
            data["events"][0]["route"] = route;
            let chat: Conversation = serde_json::from_value(data.clone()).unwrap();
            assert_eq!(
                chat.check_replacement_slot(&chat.events[..3]).is_ok(),
                allowed
            );
            assert_eq!(chat.check_pending_target().is_ok(), allowed);
        }
    }

    #[test]
    fn repeated_replacements_keep_the_edited_task_and_original_route_identity() {
        let mut data = replacement();
        data["original_tasks"] = json!({"2":"inspect"});
        data["events"][3]["task"] = json!("focused check");
        data["guests"]["codex:sub2"] = data["assignment_scopes"]["2"].clone();
        data["invites"]["3"] = json!({"agent":"claude","role":"verify"});
        data["assignment_scopes"]["3"] = json!({"role":"verify","write":false});
        data["events"].as_array_mut().unwrap().extend([
            json!({"type":"stopped","reason":"failed"}),
            json!({"type":"delegate","call":3,"to":"claude:sub3","task":"focused check","retry_of":2}),
        ]);
        let mut chat: Conversation = serde_json::from_value(data).unwrap();
        chat.check_pending_target().unwrap();
        chat.guests
            .insert("claude:sub3".into(), chat.assignment_scopes[&3].clone());
        chat.record_report(3, "claude:sub3".into(), "done".into())
            .unwrap();
        assert_eq!(chat.remaining(), 1);
        assert_eq!(
            chat.requested_route(&chat.events).unwrap().unwrap(),
            ["codex:sub1"]
        );
        chat.original_tasks.remove(&2);
        assert!(chat.requested_route(&chat.events).is_err());
    }
}
