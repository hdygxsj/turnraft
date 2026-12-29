//! Ordered, per-message constraints on the lead's next assignment. They
//! narrow the available choices and never authorize a client to run.
use super::*;

pub(super) const INSTRUCTIONS: &str = "\nFor this decision only, requested_route lists the user's remaining targets in order. You may answer or clarify at any time. If remaining is zero or this list is empty, reply without delegating and mention any unfinished steps. Otherwise use ONLY the first target: +client means invite that client without the + as a NEW instance, even on repeats. For other targets delegate to the exact ID.";

pub(super) fn target_client(id: &str) -> Option<&str> {
    id.strip_prefix('+')
        .or_else(|| guests::guest_id(id).map(|(base, _)| base))
        .or_else(|| runner::client(id).ok())
        .filter(|client| runner::supports_client(client))
}

// None means free routing. Some([]) means a reply is the only valid next step.
// A manual reassignment still spends a call, but resolves an existing step.
pub(super) fn remaining(events: &[Event]) -> Option<&[String]> {
    let mut used = 0;
    for event in events.iter().rev() {
        match event {
            Event::User { route, .. } => {
                return (!route.is_empty()).then(|| &route[used.min(route.len())..]);
            }
            Event::Delegate { retry_of: None, .. } => used += 1,
            _ => {}
        }
    }
    None
}

fn check_target(events: &[Event], target: &str, invite: bool) -> Result<()> {
    let Some(route) = remaining(events) else {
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
            !invite && target == next,
            "Routing mismatch: expected delegate to {next}"
        );
    }
    Ok(())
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
                check_target(&chat.events, to, false)?;
                ensure!(
                    self.member_allowed(&self.team, to, false),
                    "Unknown member: {to}"
                );
            }
            Decision::Invite { agent, .. } => check_target(&chat.events, agent, true)?,
            Decision::Reply { .. } => {}
        }
        Ok(())
    }
}

impl Conversation {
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
        self.check_help_target(prior, self.help_for.get(call).copied(), to, *retry_of)?;
        if let Some(original) = retry_of {
            // A retry may override the requested recipient only for the
            // exact failed task, not by adding a retry flag to a proposal.
            // Check the proposal before applying any user edits, including
            // on turns where the lead was free to choose the first member.
            let index = prior
                .iter()
                .rposition(|e| !matches!(e, Event::Stopped { .. }));
            ensure!(
                matches!(index.map(|i| &prior[i..]), Some([
                    Event::Delegate { call: failed, task: previous, .. },
                    Event::Stopped { reason }, ..
                ]) if failed == original && previous == task && reason == "failed"),
                "Routing mismatch: invalid reassignment"
            );
            return Ok(());
        }
        match self.invites.get(call) {
            Some(invite) => check_target(prior, &invite.agent, true),
            None => check_target(prior, to, false),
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
