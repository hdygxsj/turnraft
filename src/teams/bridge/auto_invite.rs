//! Optional, read-only first assignments for this live send. No permission
//! can be reconstructed from a persisted job, a draft or a lead response.
use super::*;

const HINT: &str = " For this decision only, each entry in auto_invite is the user's prior approval for ONE new read-only helper's first assignment. Entries are optional, may repeat and can be used in any order. Choose a useful client from invite_clients or reply directly. Other assignments and invitations with report suggestions or help requests require separate review. Never rely on approvals from an earlier turn.";

// Serialize for the lead's current input and destination confirmation only.
// Deliberately no Deserialize. This is never a Job field.
#[derive(Default, Serialize)]
#[serde(transparent)]
pub(in crate::teams) struct AutoInvite(Vec<String>);

impl AutoInvite {
    pub(in crate::teams) fn parse(req: &Value) -> Result<Self> {
        const INVALID: &str = "Invalid auto invite: expected up to four client names";
        ensure!(
            req.get("auto_invited").is_none(),
            "Invalid auto invite: history is read-only"
        );
        let Some(value) = req.get("auto_invite") else {
            return Ok(Self::default());
        };
        ensure!(
            matches!(req["action"].as_str(), Some("chat" | "say")),
            "Invalid auto invite: only chat and say accept this option"
        );
        let clients = value.as_array().context(INVALID)?;
        ensure!(clients.len() <= MAX_CALLS, INVALID);
        if clients.is_empty() {
            return Ok(Self::default());
        }
        ensure!(
            req.get("route").is_none_or(|v| v.as_array().is_some_and(Vec::is_empty))
                && req.get("auto").is_none_or(|v| v == false)
                && req["allow_write"] != true && req["invite"] != true,
            "Invalid auto invite: cannot combine with routing, fixed-member auto or write approvals"
        );
        let mut entries = Vec::with_capacity(clients.len());
        for value in clients {
            let client = value
                .as_str()
                .filter(|name| runner::supports_client(name))
                .context(INVALID)?;
            entries.push(client.to_owned());
        }
        Ok(Self(entries))
    }

    pub(in crate::teams) fn is_empty(&self) -> bool {
        self.0.is_empty()
    }

    // Under the team and workspace locks, before saving a user message or
    // starting any client. Validate all choices, including optional ones.
    pub(in crate::teams) fn check(&self, job: &Job) -> Result<()> {
        if self.is_empty() {
            return Ok(());
        }
        let chat = job
            .chat
            .as_ref()
            .context("Invalid auto invite: chat only")?;
        ensure!(
            self.0.len() <= chat.slots(),
            "Invalid auto invite: not enough subagent slots"
        );
        for client in &self.0 {
            runner::locate(client)
                .with_context(|| format!("Invalid auto invite: {client} unavailable"))?;
        }
        Ok(())
    }

    pub(super) fn offer(&mut self, chat: &Conversation, input: &mut Value) -> &'static str {
        // A request for help ends the whole allowance, even if the lead
        // chooses to ignore the request or omits help_for.
        if chat.latest_help(&chat.events).is_some() {
            self.0.clear();
        }
        if self.is_empty() {
            return "";
        }
        input["auto_invite"] = json!(self);
        HINT
    }

    // Match the live lead decision. A stored proposal, guest ID or previous
    // admission can never consume these permissions.
    pub(super) fn take(&mut self, decision: &Decision) -> bool {
        let index = match decision {
            Decision::Invite {
                agent,
                share_reports,
                help_for: None,
                ..
            } if share_reports.is_empty() => self.0.iter().position(|entry| entry == agent),
            _ => None,
        };
        let Some(index) = index else {
            self.0.clear();
            return false;
        };
        self.0.remove(index);
        true
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn invite(client: &str) -> Value {
        json!({"protocol":PROTOCOL,"type":"invite","agent":client,"role":"audit","task":"inspect"})
    }

    fn grants() -> AutoInvite {
        AutoInvite::parse(&json!({
            "action":"say","auto":false,"route":[],"auto_invite":["codex","claude","codex"]
        }))
        .unwrap()
    }

    #[test]
    fn only_new_messages_can_request_a_bounded_list_of_client_keys() {
        let invalid = |req: Value| {
            let error = crate::teams::run(&req).unwrap_err().to_string();
            assert!(error.starts_with("Invalid auto invite:"), "{req} {error}");
        };
        for action in [
            "approve",
            "plan",
            "save-draft",
            "reassign",
            "summarize",
            "member-say",
        ] {
            invalid(json!({"action":action,"auto_invite":["codex"]}));
        }
        for clients in [
            json!(null),
            json!("codex"),
            json!(["codex", false]),
            json!([null]),
            json!([""]),
            json!([" codex"]),
            json!(["+codex"]),
            json!(["codex:2"]),
            json!(["claude:sub1"]),
            json!(["@1"]),
            json!(["unknown"]),
            json!([{"agent":"codex","write":true}]),
            json!(vec!["codex"; 5]),
        ] {
            invalid(json!({"action":"chat","auto_invite":clients}));
        }
        for extra in [
            json!({"auto":true}),
            json!({"auto":"false"}),
            json!({"route":["+codex"]}),
            json!({"allow_write":true}),
            json!({"invite":true}),
            json!({"auto_invited":[1]}),
        ] {
            let mut request = json!({"action":"say","auto_invite":["codex"]});
            request
                .as_object_mut()
                .unwrap()
                .extend(extra.as_object().unwrap().clone());
            invalid(request);
        }
        assert!(
            AutoInvite::parse(&json!({"action":"chat","auto_invite":[],"auto":true}))
                .unwrap()
                .is_empty()
        );
        assert!(AutoInvite::parse(
            &json!({"action":"say","auto_invite":["codex","claude","opencode","qoder-cli"]})
        )
        .is_ok());
    }

    #[test]
    fn each_matching_invite_uses_one_entry_with_no_order_constraint() {
        let mut approved = grants();
        let chat = Conversation::default();
        for (client, remaining) in [
            ("claude", json!(["codex", "claude", "codex"])),
            ("codex", json!(["codex", "codex"])),
            ("codex", json!(["codex"])),
        ] {
            let mut input = json!({});
            assert!(approved.offer(&chat, &mut input).contains("read-only"));
            assert_eq!(input["auto_invite"], remaining);
            assert!(approved.take(&Decision::parse(&invite(client).to_string()).unwrap()));
        }
        let mut input = json!({});
        assert!(approved.offer(&chat, &mut input).is_empty());
        assert!(input.get("auto_invite").is_none());
        assert!(!approved.take(&Decision::parse(&invite("codex").to_string()).unwrap()));
    }

    #[test]
    fn ineligible_decisions_revoke_all_entries_even_when_the_client_matches() {
        let mut sharing = invite("codex");
        sharing["share_reports"] = json!([1]);
        let mut help = invite("codex");
        help["help_for"] = json!(1);
        for proposal in [
            sharing,
            help,
            invite("opencode"),
            json!({"protocol":PROTOCOL,"type":"delegate","to":"codex:2","task":"inspect"}),
            json!({"protocol":PROTOCOL,"type":"delegate","to":"codex:sub1","task":"inspect"}),
            json!({"protocol":PROTOCOL,"type":"reply","text":"done"}),
        ] {
            let mut approved = grants();
            assert!(!approved.take(&Decision::parse(&proposal.to_string()).unwrap()));
            assert!(approved.is_empty());
        }
    }

    #[test]
    fn help_revokes_unlinked_invitations_and_history_cannot_restore_authority() {
        let mut chat: Conversation = serde_json::from_value(json!({
            "auto":false,"auto_invited":[1],"auto_invite":["codex"],
            "events":[
                {"type":"user","text":"ask"},
                {"type":"delegate","call":1,"to":"codex:sub1","task":"inspect"}
            ]
        }))
        .unwrap();
        let proposal = Decision::parse(&invite("codex").to_string()).unwrap();
        let mut fresh = AutoInvite::default();
        assert!(!fresh.take(&proposal));
        assert_eq!(json!(chat)["auto_invited"], json!([1]));
        assert!(json!(chat).get("auto_invite").is_none());
        assert!(!chat.context().unwrap().to_string().contains("auto_invit"));
        let raw = json!({"protocol":PROTOCOL,"type":"help","text":"blocked","role":"audit","task":"check files"});
        chat.record_report(1, "codex:sub1".into(), raw.to_string())
            .unwrap();
        let mut approved = grants();
        let mut input = json!({});
        assert!(approved.offer(&chat, &mut input).is_empty());
        assert!(input.get("auto_invite").is_none());
        assert!(approved.is_empty());
        assert!(!approved.take(&proposal));
    }
}
