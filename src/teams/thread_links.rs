//! Resolve a run's native threads without touching messages or calling an agent.
use super::*;
use crate::Library;
use std::collections::BTreeMap;

// The recorded assignment, not the current roster, identifies each member.
// Never guess the source of a thread from its title or its location on disk.
struct Link<'a> {
    agent: &'a str,
    call: Option<usize>,
}

impl Job {
    fn codex_links(&self) -> Result<BTreeMap<String, Link<'_>>> {
        let mut links = BTreeMap::new();
        if let Some(lead) = &self.codex {
            ensure!(
                !lead.id.is_nil() && self.team.lead.split(':').next() == Some("codex"),
                "Invalid Codex lead"
            );
            links.insert(
                format!("codex:{}", lead.id),
                Link {
                    agent: &self.team.lead,
                    call: None,
                },
            );
        }
        if let Some(chat) = &self.chat {
            let mut found = 0;
            for event in &chat.events {
                let bridge::Event::Delegate { call, to, .. } = event else {
                    continue;
                };
                let Some(id) = chat.codex_threads.get(call) else {
                    continue;
                };
                ensure!(
                    *call > 0
                        && !id.is_nil()
                        && !chat.claude_threads.contains_key(call)
                        && !chat.opencode_threads.contains_key(call)
                        && to.split(':').next() == Some("codex"),
                    "Invalid Codex assignment"
                );
                let link = Link {
                    agent: to,
                    call: Some(*call),
                };
                ensure!(
                    links.insert(format!("codex:{id}"), link).is_none(),
                    "Ambiguous Codex assignment"
                );
                found += 1;
            }
            ensure!(
                found == chat.codex_threads.len(),
                "Unmatched Codex assignment"
            );
        }
        Ok(links)
    }

    pub(super) fn check_codex_links(
        &self,
        selection: Option<Vec<String>>,
        refresh: bool,
    ) -> Result<Value> {
        let links = self.codex_links()?;
        let keys = match selection {
            None if links.is_empty() => return Ok(json!({})),
            None => links.keys().cloned().collect(),
            Some(keys) => {
                ensure!(
                    keys.iter().all(|key| links.contains_key(key)),
                    "Thread outside this run"
                );
                keys
            }
        };
        let checks =
            Library::local()?.check_codex_many(&keys, Some(&self.team.workspace), refresh)?;
        let mut out = json!({});
        for (key, check) in checks {
            let link = &links[&key];
            let mut value = json!(check);
            value["agent"] = json!(link.agent);
            value["call"] = json!(link.call);
            out[key] = value;
        }
        Ok(out)
    }

    #[cfg(any(target_os = "macos", test))]
    pub(super) fn verify_codex_link(&self, key: &str, call: Option<usize>) -> Result<()> {
        if let Some(n) = call {
            self.check_member_resume(n)?;
        }
        ensure!(
            self.codex_links()?
                .get(key)
                .is_some_and(|link| link.call == call),
            "Codex assignment changed"
        );
        Ok(())
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn recorded_run() -> Job {
        // The current team no longer includes the old Codex member.
        serde_json::from_value(json!({
            "id":uuid(), "task":"private task", "summary":"private summary", "error":"",
            "created":1, "state":"done", "current":"", "assignments":[], "results":[],
            "team":{"id":uuid(),"name":"demo","workspace":"/project","lead":"codex",
                "members":["claude"], "writers":[]},
            "codex":{"id":uuid(),"hash":"","events":0},
            "chat":{"auto":false,"events":[
                {"type":"delegate","call":1,"to":"codex:2","task":"first"},
                {"type":"delegate","call":2,"to":"claude","task":"second"},
                {"type":"delegate","call":3,"to":"codex:2","task":"third"}
            ],"codex_threads":{"1":uuid(),"3":uuid()}}
        }))
        .unwrap()
    }

    #[test]
    fn link_check_binds_the_exact_lead_and_assignment() {
        let job = recorded_run();
        let lead = format!("codex:{}", job.codex.as_ref().unwrap().id);
        let member = format!("codex:{}", job.chat.as_ref().unwrap().codex_threads[&3]);
        let links = job.codex_links().unwrap();
        assert_eq!(links.len(), 3);
        assert_eq!(links[&member].agent, "codex:2");
        job.verify_codex_link(&lead, None).unwrap();
        job.verify_codex_link(&member, Some(3)).unwrap();
        assert!(job.verify_codex_link(&member, Some(1)).is_err());
        assert!(job.verify_codex_link(&member, None).is_err());
        assert!(job.verify_codex_link(&lead, Some(1)).is_err());
        assert!(job
            .check_codex_links(Some(vec![member, format!("codex:{}", uuid())]), true)
            .is_err());
    }

    #[test]
    fn reject_ambiguous_and_unbound_links_before_list_or_refresh() {
        for call in [1, 2, 3, 4] {
            let mut job = recorded_run();
            let links = &mut job.chat.as_mut().unwrap().codex_threads;
            let id = match call {
                1 => job.codex.as_ref().unwrap().id,
                3 => links[&1],
                _ => Uuid::new_v4(),
            };
            links.insert(call, id);
            assert!(job.codex_links().is_err());
        }
        let mut job = recorded_run();
        job.codex = None;
        job.team.lead = "claude".to_owned();
        assert_eq!(job.codex_links().unwrap().len(), 2);
        job.chat = None;
        assert_eq!(job.check_codex_links(None, false).unwrap(), json!({}));
    }
}
