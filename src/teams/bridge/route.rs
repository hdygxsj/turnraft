//! Ordered, per-message constraints on the lead's next assignment. They
//! narrow the available choices and never authorize a client to run.
use super::*;

pub(super) const INSTRUCTIONS: &str = "\nFor this decision only, requested_route lists the user's remaining targets in order. You may answer or clarify at any time. If remaining is zero or this list is empty, reply without delegating and mention any unfinished steps. Otherwise use ONLY the first target: +client means invite that client without the + as a NEW instance, even on repeats. A later @N is a placeholder for the guest invited at step N of the original route. Turnraft will replace it with the exact member ID after approval. Never send @N, guess an ID or invite a replacement. For member IDs delegate to the exact ID.";

// One-based step in the original route, not a call number or a guest ID.
fn reference(id: &str) -> Option<usize> {
    let suffix = id.strip_prefix('@')?;
    let step = suffix.parse::<usize>().ok()?;
    (step.to_string() == suffix).then_some(step)?.checked_sub(1)
}

// Drafts can outlive a roster or be saved while a client is offline.
pub(in crate::teams) fn check_route_syntax(route: &[String]) -> Result<()> {
    ensure!(
        route.len() <= MAX_CALLS,
        "Invalid route: at most four targets"
    );
    for (i, id) in route.iter().enumerate() {
        if id.starts_with('@') {
            ensure!(
                reference(id)
                    .and_then(|index| route[..i].get(index))
                    .is_some_and(|step| step.starts_with('+')),
                "Invalid route: @N must refer to an earlier +client step"
            );
        } else {
            ensure!(target_client(id).is_some(), "Invalid route: invalid target");
        }
    }
    Ok(())
}

pub(in crate::teams) fn target_client(id: &str) -> Option<&str> {
    id.strip_prefix('+')
        .or_else(|| guests::guest_id(id).map(|(base, _)| base))
        .or_else(|| runner::client(id).ok())
        .filter(|client| runner::supports_client(client))
}

fn failed_task(events: &[Event], original: usize) -> Result<&str> {
    reassign::failure(events)
        .filter(|failed| failed.call == original)
        .map(|failed| failed.task)
        .context("Routing mismatch: invalid reassignment")
}

impl Job {
    // The current roster has already been adopted under lock. Never assume
    // that an earlier +client in this route will actually be admitted.
    pub(in crate::teams) fn check_route(&self, route: &[String]) -> Result<()> {
        if route.is_empty() {
            return Ok(());
        }
        let chat = self.chat.as_ref().context("Invalid route: chat only")?;
        let mut slots = chat.slots();
        for target in route {
            // Syntax already requires a preceding invitation. Its client
            // and slot were checked at that step.
            if reference(target).is_some() {
                continue;
            }
            if target.starts_with('+') {
                slots = slots
                    .checked_sub(1)
                    .context("Invalid route: not enough subagent slots")?;
            } else {
                ensure!(
                    self.member_allowed(&self.team, target, false),
                    "Invalid route: unknown member"
                );
            }
            let client = target_client(target).context("Invalid route: invalid target")?;
            runner::locate(client).context("Invalid route: unavailable client")?;
        }
        Ok(())
    }

    pub(super) fn check_decision(&self, decision: &Decision) -> Result<()> {
        let chat = self.chat.as_ref().context("Not a conversation")?;
        match decision {
            Decision::Delegate { to, .. } => {
                chat.check_target(&chat.events, to, false)?;
                ensure!(
                    self.member_allowed(&self.team, to, false),
                    "Unknown member: {to}"
                );
            }
            Decision::Invite { agent, .. } => chat.check_target(&chat.events, agent, true)?,
            Decision::Reply { .. } => {}
        }
        Ok(())
    }
}

impl Conversation {
    // None means free routing. Some([]) means only a reply is allowed.
    // Resolve only in the decision input. The user's saved route is immutable.
    pub(super) fn requested_route<'a>(&self, events: &'a [Event]) -> Result<Option<Vec<&'a str>>> {
        let Some((start, Event::User { route, .. })) = events
            .iter()
            .enumerate()
            .rfind(|(_, event)| matches!(event, Event::User { .. }))
        else {
            return Ok(None);
        };
        check_route_syntax(route).context("Routing mismatch: invalid saved route")?;

        // A manual reassignment spends a call but neither consumes a step
        // nor changes the identity of the original invitee.
        let mut steps = Vec::new();
        for (i, event) in events.iter().enumerate().skip(start + 1) {
            match event {
                Event::Delegate {
                    call,
                    retry_of: Some(failed),
                    task,
                    to,
                } => {
                    let previous = failed_task(&events[..i], *failed)?;
                    ensure!(
                        failed.checked_add(1) == Some(*call)
                            && (!self.invites.contains_key(call)
                                || self.invitation_matches(*call, to))
                            && self.matches_retry(*call, task, previous),
                        "Routing mismatch: invalid reassignment"
                    );
                }
                Event::Delegate { .. } => {
                    ensure!(
                        !matches!(events[i - 1], Event::Stopped { .. }),
                        "Routing mismatch: stopped assignment needs reassignment"
                    );
                    steps.push(i);
                }
                Event::Reply { .. } => bail!("Routing mismatch: turn already closed"),
                _ => {}
            }
        }
        if route.is_empty() {
            return Ok(None);
        }
        // Resolve only unconsumed references. A dismissed guest's completed
        // work can still be summarized after an unrelated manual retry.
        let remaining = route
            .get(steps.len()..)
            .context("Routing mismatch: no assignments left")?;
        let mut targets = Vec::with_capacity(remaining.len());
        for id in remaining {
            let target = match reference(id) {
                Some(n) if n < steps.len() => self.invitee(events, steps[n], &route[n])?,
                _ => id,
            };
            targets.push(target);
        }
        Ok(Some(targets))
    }

    fn invitee<'a>(&self, events: &'a [Event], i: usize, step: &str) -> Result<&'a str> {
        const INVALID: &str = "Routing mismatch: original subagent is unavailable";
        let Event::Delegate {
            call,
            to,
            retry_of: None,
            ..
        } = &events[i]
        else {
            bail!(INVALID);
        };
        let invite = self.invites.get(call).context(INVALID)?;
        let guest = self.guests.get(to).context(INVALID)?;
        let scope = self.assignment_scopes.get(call).context(INVALID)?;
        ensure!(
            step.strip_prefix('+') == Some(invite.agent.as_str())
                && self.invitation_matches(*call, to)
                && !self.dismissed.contains(to)
                && guests::valid_role(&invite.role)
                && guest.role == invite.role
                && scope.role == guest.role
                && scope.write == guest.write,
            INVALID
        );
        // A guest ID and the admission call both originate at this step.
        // Do not accept a previous turn's invitation, even for the same client.
        let mut expected = 1;
        for prior in &events[..i] {
            if let Event::Delegate { to: member, .. } = prior {
                ensure!(member != to, INVALID);
                expected += 1;
            }
        }
        ensure!(*call == expected, INVALID);
        match events.get(i + 1) {
            Some(Event::Report {
                call: reported,
                from,
                ..
            }) if reported == call && from == to => Ok(to),
            Some(Event::Stopped { reason }) if reason == "failed" => Ok(to),
            _ => bail!(INVALID),
        }
    }

    fn check_target(&self, events: &[Event], target: &str, invite: bool) -> Result<()> {
        let Some(route) = self.requested_route(events)? else {
            return Ok(());
        };
        let next = route
            .first()
            .context("Routing mismatch: no assignments left")?;
        if let Some(client) = next.strip_prefix('+') {
            ensure!(
                invite && target == client,
                "Routing mismatch: expected invite for {client}"
            );
        } else {
            ensure!(
                !invite && target == *next,
                "Routing mismatch: expected delegate to {next}"
            );
        }
        Ok(())
    }

    // Check the saved proposal again before approval, excluding that proposal
    // from the progress count. An invite is stored as a generated delegate ID.
    pub(super) fn check_pending_target(&self) -> Result<()> {
        let Some((
            Event::Delegate {
                call,
                to,
                task,
                retry_of,
            },
            prior,
        )) = self.events.split_last()
        else {
            bail!("No pending delegation");
        };
        ensure!(*call == self.call_count(), "Routing mismatch: invalid call");
        self.check_help_target(prior, self.help_for.get(call).copied(), to, *retry_of)?;
        if let Some(original) = retry_of {
            // A retry may override the requested recipient only for the
            // exact failed task, not by adding a retry flag to a proposal.
            // Check the proposal before applying any user edits, including
            // on turns where the lead was free to choose the first member.
            ensure!(
                original.checked_add(1) == Some(*call) && failed_task(prior, *original)? == task,
                "Routing mismatch: invalid reassignment"
            );
            if let Some(invite) = self.invites.get(call) {
                self.check_replacement_invite(prior, *call, to, invite)?;
            } else {
                self.requested_route(prior)?;
            }
            return Ok(());
        }
        ensure!(
            !matches!(prior.last(), Some(Event::Stopped { .. })),
            "Routing mismatch: stopped assignment needs reassignment"
        );
        match self.invites.get(call) {
            Some(invite) => self.check_target(prior, &invite.agent, true),
            None => self.check_target(prior, to, false),
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn draft_routes_require_canonical_targets_without_checking_installations() {
        assert!(check_route_syntax(&[]).is_ok());
        for client in ["codex", "claude", "qoder-cli", "opencode"] {
            let mut route = vec![
                client.into(),
                format!("{client}:4"),
                format!("{client}:sub17"),
                format!("+{client}"),
            ];
            check_route_syntax(&route).unwrap();
            route.push(client.into());
            assert!(check_route_syntax(&route).is_err());
        }
        for target in [
            "",
            " codex",
            "codex:",
            "claude:1",
            "codex:sub0",
            "claude:sub02",
            "codex:sub+1",
            "opencode:2:sub3",
            "++claude",
            "+claude:2",
            "+codex:sub1",
            "unknown",
        ] {
            assert!(check_route_syntax(&[target.into()]).is_err(), "{target}");
        }
    }

    #[test]
    fn raw_requests_reject_invalid_routes_before_looking_up_a_team() {
        for request in [
            json!({"action":"chat","route":"+claude"}),
            json!({"action":"chat","route":["+claude", null]}),
            json!({"action":"chat","route":["+claude", "@01"]}),
            json!({"action":"say","route":["+claude", "@1", "@2"]}),
            json!({"action":"chat","route":["codex:2"],"auto":true}),
            json!({"action":"say","route":["+claude"],"auto":true}),
            json!({"action":"plan","route":["codex:2"]}),
            json!({"action":"approve","route":["codex:2"]}),
        ] {
            let error = crate::teams::run(&request).unwrap_err().to_string();
            assert!(error.starts_with("Invalid route:"), "{error}");
        }
    }

    #[test]
    fn references_only_name_earlier_invitation_steps() {
        for valid in [
            "+codex,@1,@1,@1",
            "+codex,+codex,@2,@1",
            "opencode,claude:sub2,+qoder-cli,@3",
        ] {
            check_route_syntax(&valid.split(',').map(String::from).collect::<Vec<_>>()).unwrap();
        }
        for invalid in [
            "@1",
            "@2,+codex",
            "codex,@1",
            "claude:sub1,@1",
            "+codex,@2",
            "+codex,@1,@2",
            "+codex,@+1",
            "+codex,@01",
            "+codex,@0",
            "+codex,@-1",
            "+codex,@1 ",
            "+codex,@@1",
            "+codex,@18446744073709551615",
            "+codex,@18446744073709551616",
        ] {
            let route = invalid.split(',').map(String::from).collect::<Vec<_>>();
            assert!(check_route_syntax(&route).is_err(), "{invalid}");
        }
        assert_eq!(target_client("@1"), None);
    }

    #[test]
    fn pending_reference_requires_the_original_approved_guest_in_this_turn() {
        let scope = json!({"role":"audit","write":false});
        let invitation = json!({"agent":"codex","role":"audit"});
        let saved = json!({
            "auto":false,
            "guests":{"codex:sub1":scope,"codex:sub2":scope},
            "invites":{"1":invitation,"2":invitation},
            "assignment_scopes":{"1":scope,"2":scope,"3":scope},
            "events":[
                {"type":"user","text":"first"},
                {"type":"delegate","call":1,"to":"codex:sub1","task":"inspect"},
                {"type":"report","call":1,"from":"codex:sub1","text":"done"},
                {"type":"reply","text":"ok"},
                {"type":"user","text":"second","route":["+codex","@1"]},
                {"type":"delegate","call":2,"to":"codex:sub2","task":"inspect"},
                {"type":"report","call":2,"from":"codex:sub2","text":"done"},
                {"type":"delegate","call":3,"to":"codex:sub2","task":"follow up"}
            ]
        });
        let chat: Conversation = serde_json::from_value(saved.clone()).unwrap();
        chat.check_pending_target().unwrap();
        let events = &chat.events;
        assert_eq!(
            chat.requested_route(&events[..5]).unwrap().unwrap(),
            ["+codex", "@1"]
        );
        assert!(chat.requested_route(&events[..6]).is_err());
        assert_eq!(
            chat.requested_route(&events[..7]).unwrap().unwrap(),
            ["codex:sub2"]
        );
        for (field, value) in [
            ("/guests", json!({"codex:sub1":scope})),
            ("/guests/codex:sub2/write", json!(true)),
            ("/invites", json!({"1":invitation})),
            ("/invites/2/agent", json!("claude")),
            ("/invites/2/role", json!("other")),
            ("/assignment_scopes/2/write", json!(true)),
            ("/events/4/route/0", json!("+claude")),
            ("/events/5/call", json!(1)),
            ("/events/6/from", json!("codex:sub1")),
            ("/events/6", json!({"type":"stopped","reason":"cancelled"})),
            ("/events/7/to", json!("codex:sub1")),
            ("/events/7/to", json!("@1")),
            ("/events/7/call", json!(4)),
        ] {
            let mut edited = saved.clone();
            *edited.pointer_mut(field).unwrap() = value;
            let chat: Conversation = serde_json::from_value(edited).unwrap();
            assert!(chat.check_pending_target().is_err(), "{field}");
        }
        let mut swapped = saved;
        for field in ["/events/5/to", "/events/6/from", "/events/7/to"] {
            *swapped.pointer_mut(field).unwrap() = json!("codex:sub1");
        }
        let chat: Conversation = serde_json::from_value(swapped).unwrap();
        assert!(chat.check_pending_target().is_err());
    }

    #[test]
    fn edited_retries_preserve_step_numbers_and_only_future_references_require_membership() {
        let mut chat: Conversation = serde_json::from_value(json!({
            "auto":false,
            "guests":{"codex:sub1":{"role":"audit","write":true}},
            "invites":{"2":{"agent":"codex","role":"audit"}},
            "assignment_scopes":{"2":{"role":"audit","write":true}},
            "original_tasks":{"3":"inspect"},
            "events":[
                {"type":"user","text":"pair","route":["claude","+codex","@2"]},
                {"type":"delegate","call":1,"to":"claude","task":"plan"},
                {"type":"report","call":1,"from":"claude","text":"ready"},
                {"type":"delegate","call":2,"to":"codex:sub1","task":"inspect"},
                {"type":"stopped","reason":"failed"},
                {"type":"delegate","call":3,"to":"claude","task":"edited","retry_of":2},
                {"type":"report","call":3,"from":"claude","text":"done"},
                {"type":"delegate","call":4,"to":"codex:sub1","task":"review"}
            ]
        }))
        .unwrap();
        chat.check_pending_target().unwrap();
        chat.original_tasks.clear();
        assert!(chat.check_pending_target().is_err());
        chat.original_tasks.insert(3, "inspect".into());
        chat.dismissed.push("codex:sub1".into());
        assert!(chat.check_pending_target().is_err());
        chat.guests.clear();
        chat.record_report(4, "codex:sub1".into(), "done".into())
            .unwrap();
        assert!(chat
            .requested_route(&chat.events)
            .unwrap()
            .unwrap()
            .is_empty());
    }

    #[test]
    fn a_retry_marker_cannot_bypass_the_current_route() {
        let mut chat: Conversation = serde_json::from_value(json!({
            "auto":false, "events":[
                {"type":"user","text":"first","route":["claude"]},
                {"type":"delegate","call":1,"to":"claude","task":"inspect"},
                {"type":"stopped","reason":"failed"},
                {"type":"delegate","call":2,"to":"codex:2","task":"different","retry_of":1}
            ]
        }))
        .unwrap();
        assert!(chat.check_pending_target().is_err());
        chat.events.insert(
            3,
            Event::User {
                text: "second".into(),
                route: vec!["opencode".into()],
            },
        );
        assert!(chat.check_pending_target().is_err());
    }
}
