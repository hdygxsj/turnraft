//! Read-only attribution from a run's own assignment log. A changed roster,
//! matching folder or nearby timestamp never establishes a link.
use super::{bridge::Event, *};
use crate::{usage::LinkedThread, Library};
use std::collections::HashSet;

const INVALID: &str = "Invalid or ambiguous team usage links";

pub(super) fn read(req: &Value) -> Result<Value> {
    ensure!(
        req.as_object().is_some_and(|fields| {
            fields
                .keys()
                .all(|k| matches!(k.as_str(), "action" | "id" | "op"))
                && req.get("op").is_none_or(|op| op == "teams")
        }),
        "Team usage accepts a run ID only"
    );
    let id = req["id"].as_str().context("Missing run ID")?;
    let job = snapshot(id).map_err(|_| anyhow::anyhow!("Team run unavailable"))?;
    let links = job.usage_links()?;
    Ok(Library::local()?.linked_usage(&job.team.workspace, links))
}

// A lookup must not create even the lock files or private directories used
// by mutating team operations. Never expose a deserialization error or path.
fn snapshot(id: &str) -> Result<Job> {
    let home = dirs::home_dir().context("Missing home")?;
    let path = home
        .join(".turnraft/teams")
        .join(format!("{}.run", Uuid::parse_str(id)?));
    crate::scan::check_directories(&path, &home)?;
    let (file, meta) = crate::open_transcript(&path)?;
    ensure!(meta.len() < 8 * 1024 * 1024, INVALID);
    let job: Job = serde_json::from_reader(file.take(meta.len()))?;
    ensure!(job.id == id && job.team.workspace.is_absolute(), INVALID);
    Ok(job)
}

impl Job {
    fn usage_links(&self) -> Result<Vec<LinkedThread<'_>>> {
        let chat = self.chat.as_ref().context("Team usage requires a chat")?;
        let lead = &self.team.lead;
        let client = runner::client(lead)?;
        ensure!(runner::supports_client(client), INVALID);
        let mut keys = HashSet::new();
        let mut lead_key = None;
        if let Some(link) = &self.codex {
            ensure!(client == "codex" && !link.id.is_nil(), INVALID);
            let key = format!("codex:{}", link.id);
            keys.insert(key.clone());
            if link.origin() == "native" {
                lead_key = Some(key);
            }
        }
        let mut links = vec![LinkedThread {
            agent: lead,
            call: None,
            key: lead_key,
        }];
        let mut matched = 0;
        let mut previous = 0;
        for (index, event) in chat.events.iter().enumerate() {
            let Event::Delegate { call, to, .. } = event else {
                continue;
            };
            ensure!(
                *call > previous && !to.starts_with('+') && to != lead,
                INVALID
            );
            previous = *call;
            let client = bridge::target_client(to).context(INVALID)?;
            let key = if let Some(id) = chat.codex_threads.get(call) {
                ensure!(client == "codex" && !id.is_nil(), INVALID);
                Some(format!("codex:{id}"))
            } else if let Some(link) = chat.claude_threads.get(call) {
                ensure!(client == "claude" && !link.id.is_nil(), INVALID);
                Some(format!("claude:{}", link.id))
            } else if let Some(link) = chat.opencode_threads.get(call) {
                ensure!(client == "opencode" && link.valid_id(), INVALID);
                Some(format!("opencode:{}", link.id))
            } else {
                None
            };
            // A cancelled review and a cancelled worker both leave a stop.
            // Only include the latter when a native admission or active
            // assignment actually identifies it.
            let ran = match chat.events.get(index + 1) {
                Some(Event::Report { call: n, from, .. }) => {
                    ensure!(n == call && from == to, INVALID);
                    true
                }
                Some(Event::Stopped { reason }) => match reason.as_str() {
                    "failed" | "interrupted" => true,
                    "cancelled" => {
                        key.is_some()
                            || chat.parallel_assignment(index, *call)
                            || (index + 2 == chat.events.len() && self.current == *to)
                    }
                    _ => false,
                },
                None => self.state == "working" && self.current == *to,
                _ => false,
            };
            if let Some(key) = &key {
                ensure!(ran && keys.insert(key.clone()), INVALID);
                matched += 1;
            }
            if ran {
                links.push(LinkedThread {
                    agent: to,
                    call: Some(*call),
                    key,
                });
            }
        }
        // This also rejects two different client maps bound to one call.
        ensure!(
            matched
                == chat.codex_threads.len()
                    + chat.claude_threads.len()
                    + chat.opencode_threads.len(),
            INVALID
        );
        Ok(links)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn job() -> Job {
        serde_json::from_value(json!({
            "id":uuid(),"task":"local","created":1,"state":"cancelled","current":"claude",
            "team":{"id":uuid(),"name":"test","workspace":"/repo","lead":"qoder-cli",
                "members":[],"writers":[]},
            "assignments":[],"results":[],"summary":"","error":"",
            "chat":{"auto":false,"events":[
                {"type":"user","text":"task"},
                {"type":"delegate","call":1,"to":"codex:sub1","task":"review"},
                {"type":"stopped","reason":"user replaced pending instructions"},
                {"type":"user","text":"replacement"},
                {"type":"delegate","call":2,"to":"codex:2","task":"work"},
                {"type":"stopped","reason":"failed"},
                {"type":"delegate","call":3,"retry_of":2,"to":"claude","task":"work"},
                {"type":"stopped","reason":"cancelled"}
            ]}
        }))
        .unwrap()
    }

    #[test]
    fn ipc_rejects_caller_supplied_selectors_before_opening_any_run() {
        for field in [
            "thread_id",
            "key",
            "keys",
            "workspace",
            "project",
            "agent",
            "path",
            "call",
            "version",
        ] {
            let mut req = json!({"action":"usage","id":uuid()});
            req[field] = json!("private");
            assert_eq!(
                super::super::run(&req).unwrap_err().to_string(),
                "Team usage accepts a run ID only"
            );
        }
    }

    #[test]
    fn only_recorded_work_survives_replacements_roster_changes_and_cancellation() {
        let mut job = job();
        let rows = job.usage_links().unwrap();
        assert_eq!(
            rows.iter().map(|t| (t.agent, t.call)).collect::<Vec<_>>(),
            [
                ("qoder-cli", None),
                ("codex:2", Some(2)),
                ("claude", Some(3))
            ]
        );
        assert!(rows.iter().all(|t| t.key.is_none()));
        job.current.clone_from(&job.team.lead);
        assert_eq!(job.usage_links().unwrap().len(), 2);
        job.chat = None;
        assert!(job.usage_links().is_err());
    }

    #[test]
    fn invalid_instance_names_and_overlapping_links_never_become_output_fields() {
        for name in [
            "+codex",
            "codex:2:sub1",
            "codex:sub01",
            "/tmp/private",
            "qoder-cli",
        ] {
            let mut job = job();
            let Event::Delegate { to, .. } = &mut job.chat.as_mut().unwrap().events[4] else {
                unreachable!()
            };
            *to = name.into();
            assert!(job.usage_links().is_err());
        }
        let mut job = job();
        let chat = job.chat.as_mut().unwrap();
        chat.codex_threads.insert(2, Uuid::new_v4());
        chat.claude_threads.insert(
            2,
            bridge::ClaudeLink {
                id: Uuid::new_v4(),
                write: false,
            },
        );
        assert!(job.usage_links().is_err());
    }
}
