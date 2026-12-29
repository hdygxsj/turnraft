//! Search only the events shown in Turnraft group chats. Never hydrate native
//! threads or consult today's roster, workspace, executables or permissions.
use super::{bridge::Event, *};
use regex::{Regex, RegexBuilder};
use std::{cmp::Reverse, collections::BTreeMap};

const CONTEXT: usize = 48;
const INVALID: &str = "Invalid team search";
const UNAVAILABLE: &str = "Team search unavailable";
const WINDOW: usize = 4096;

pub(super) fn run(req: &Value) -> Result<Value> {
    let query = Query::parse(req)?;
    let home = dirs::home_dir().context("Missing home")?;
    query.page(&home, WINDOW)
}

struct Query<'a> {
    pattern: Regex,
    team: Option<&'a str>,
    client: Option<&'a str>,
    kind: &'a str,
    offset: usize,
    limit: usize,
}

impl<'a> Query<'a> {
    fn parse(req: &'a Value) -> Result<Self> {
        ensure!(
            req.as_object()
                .is_some_and(|fields| fields.keys().all(|key| {
                    matches!(
                        key.as_str(),
                        "op" | "action" | "query" | "team" | "client" | "kind" | "offset" | "limit"
                    )
                }))
                && req.get("op").is_none_or(|op| op == "teams"),
            INVALID
        );
        let text = |key: &str| {
            req.get(key)
                .map(|v| v.as_str().context(INVALID))
                .transpose()
        };
        let number = |key: &str, default| -> Result<usize> {
            let Some(value) = req.get(key) else {
                return Ok(default);
            };
            usize::try_from(value.as_u64().context(INVALID)?).context(INVALID)
        };
        let term = text("query")?.context(INVALID)?.trim();
        ensure!(
            !term.is_empty() && term.chars().count() <= 128,
            "Enter 1 to 128 characters to search"
        );
        let team = text("team")?;
        ensure!(team.is_none_or(valid_id), "Invalid team ID");
        let client = text("client")?;
        ensure!(
            client.is_none_or(runner::supports_client),
            "Invalid team search client"
        );
        let kind = text("kind")?.unwrap_or("all");
        ensure!(
            matches!(kind, "all" | "messages" | "tasks" | "reports" | "help"),
            "Invalid team search kind"
        );
        let limit = number("limit", 40)?;
        ensure!(
            (1..=100).contains(&limit),
            "Team search limit must be 1 to 100"
        );
        Ok(Self {
            pattern: RegexBuilder::new(&regex::escape(term))
                .case_insensitive(true)
                .build()?,
            team,
            client,
            kind,
            limit,
            offset: number("offset", 0)?,
        })
    }

    // Only retain counts and fingerprints of the next window of matching
    // runs. Even a large offset never reserves space for all preceding hits.
    fn page(&self, home: &Path, window: usize) -> Result<Value> {
        let dir = home.join(".turnraft/teams");
        if let Err(error) = crate::scan::check_directory_chain(&dir, home) {
            if error
                .downcast_ref::<std::io::Error>()
                .is_some_and(|e| e.kind() == std::io::ErrorKind::NotFound)
            {
                return Ok(json!({"hits":[],"total":0,"unreadable":0}));
            }
            bail!(UNAVAILABLE);
        }
        let mut total = 0usize;
        let mut unreadable = 0usize;
        let mut skip = self.offset;
        let mut hits = Vec::with_capacity(self.limit);
        let mut cursor = None;
        loop {
            let mut runs = BTreeMap::new();
            let mut overflow = false;
            for entry in fs::read_dir(&dir).map_err(|_| anyhow::anyhow!(UNAVAILABLE))? {
                let Ok(entry) = entry else {
                    unreadable += usize::from(cursor.is_none());
                    continue;
                };
                let path = entry.path();
                if path.extension().is_none_or(|ext| ext != "run") {
                    continue;
                }
                let Ok((job, digest)) = snapshot(&path, home) else {
                    unreadable += usize::from(cursor.is_none());
                    continue;
                };
                let key = (Reverse(job.updated.unwrap_or(job.created)), job.id.clone());
                if cursor.as_ref().is_some_and(|last| &key <= last) {
                    continue;
                }
                let mut count = 0usize;
                self.visit(&job, |_| count += 1);
                if count == 0 {
                    continue;
                }
                if cursor.is_none() {
                    total += count;
                }
                runs.insert(key, (count, digest));
                if runs.len() > window {
                    runs.pop_last();
                    overflow = true;
                }
            }
            if self.offset >= total {
                break;
            }
            for (key, (count, digest)) in runs {
                if skip >= count {
                    skip -= count;
                } else {
                    // Do not mix snippets or offsets from different revisions.
                    let path = dir.join(format!("{}.run", key.1));
                    let changed = "Team history changed during search. Try again.";
                    let (job, current) =
                        snapshot(&path, home).map_err(|_| anyhow::anyhow!(changed))?;
                    ensure!(current == digest, changed);
                    self.visit(&job, |hit| {
                        if skip > 0 {
                            skip -= 1;
                        } else if hits.len() < self.limit {
                            hits.push(hit.snippet(&job));
                        }
                    });
                }
                cursor = Some(key);
                if hits.len() == self.limit {
                    break;
                }
            }
            if !overflow || hits.len() == self.limit {
                break;
            }
        }
        Ok(json!({"hits":hits,"total":total,"unreadable":unreadable}))
    }

    fn visit(&self, job: &Job, mut emit: impl FnMut(Hit<'_>)) {
        let Some(chat) = &job.chat else { return };
        if self.team.is_some_and(|team| team != job.team.id) {
            return;
        }
        let include = |kind| self.kind == "all" || self.kind == kind;
        let messages = include("messages");
        let lead = self
            .client
            .is_none_or(|client| runner::client(&job.team.lead).ok() == Some(client));
        for (index, event) in chat.events.iter().enumerate().rev() {
            let mut check = |field, text: &str| {
                if let Some(found) = self.pattern.find(text) {
                    emit(Hit {
                        index,
                        event,
                        field,
                        text,
                        found,
                    });
                }
            };
            match event {
                Event::User { text, .. } if messages && self.client.is_none() => {
                    check("user", text)
                }
                Event::Reply { text, .. } if messages && lead => check("reply", text),
                Event::Delegate { call, to, task, .. } => {
                    if self
                        .client
                        .is_some_and(|client| bridge::target_client(to) != Some(client))
                    {
                        continue;
                    }
                    // As in team-history.js, reports belong to the immediately
                    // preceding assignment with the same call and instance.
                    let report = match chat.events.get(index + 1) {
                        Some(Event::Report {
                            call: id,
                            from,
                            text,
                        }) if id == call && from == to => Some(text),
                        _ => None,
                    };
                    if let Some(text) = report.filter(|_| include("reports")) {
                        check("report", text);
                    }
                    if include("tasks") {
                        check("task", task);
                    }
                    if include("help") && report.is_some_and(|text| !text.is_empty()) {
                        if let Some((role, task)) = chat.help_text(*call) {
                            check("helpRole", role);
                            check("helpTask", task);
                        }
                    }
                }
                _ => {}
            }
        }
    }
}

struct Hit<'a> {
    index: usize,
    event: &'a Event,
    field: &'static str,
    text: &'a str,
    found: regex::Match<'a>,
}

impl Hit<'_> {
    fn snippet(&self, job: &Job) -> Value {
        let prefix = &self.text[..self.found.start()];
        let start = prefix
            .char_indices()
            .rev()
            .nth(CONTEXT - 1)
            .map_or(0, |(i, _)| i);
        let after: String = self.text[self.found.end()..]
            .chars()
            .take(CONTEXT)
            .collect();
        let mut hit = json!({
            "id": job.id, "team": job.team.id, "name": job.team.name,
            "title": job.task.chars().take(100).collect::<String>(),
            "updated": job.updated.unwrap_or(job.created), "lead": job.team.lead,
            "event": self.index, "field": self.field,
            "before": &prefix[start..], "matched": self.found.as_str(), "after": after,
            "start": prefix.encode_utf16().count(),
            "has_more": self.found.end() + after.len() < self.text.len()
        });
        if let Event::Delegate { to, call, .. } = self.event {
            hit["member"] = json!(to);
            hit["call"] = json!(call);
        }
        hit
    }
}

fn valid_id(id: &str) -> bool {
    Uuid::parse_str(id).is_ok_and(|uuid| !uuid.is_nil() && uuid.to_string() == id)
}

fn snapshot(path: &Path, home: &Path) -> Result<(Job, [u8; 32])> {
    let id = path
        .file_stem()
        .and_then(|name| name.to_str())
        .filter(|name| valid_id(name))
        .context(INVALID)?;
    crate::scan::check_directories(path, home)?;
    let (file, meta) = crate::open_transcript(path)?;
    ensure!(meta.len() < 8 * 1024 * 1024, INVALID);
    let mut bytes = Vec::with_capacity(meta.len() as usize);
    file.take(meta.len()).read_to_end(&mut bytes)?;
    let job: Job = serde_json::from_slice(&bytes)?;
    ensure!(
        job.id == id
            && valid_id(&job.team.id)
            && job.team.name.len() <= 200
            && runner::supports_client(runner::client(&job.team.lead)?),
        INVALID
    );
    if let Some(chat) = &job.chat {
        for event in &chat.events {
            if let Event::Delegate { to, call, .. } = event {
                ensure!(
                    *call > 0 && !to.starts_with('+') && bridge::target_client(to).is_some(),
                    INVALID
                );
            }
        }
    }
    Ok((job, Sha256::digest(&bytes).into()))
}

#[cfg(test)]
mod tests {
    use super::*;

    fn chat(n: u128) -> Value {
        json!({
            "id": Uuid::from_u128(n),
            "team": {"id": Uuid::from_u128(120), "workspace": "/old/repo",
                "lead": "claude", "name": "review", "members": [], "writers": []},
            "task": "one", "created": 7, "state":"done", "current":"",
            "assignments":[], "results":[], "summary":"", "error":"",
            "chat":{"auto":false,"events":[{"type":"user","text":"one"},{"type":"reply","text":"one"}]}
        })
    }

    #[test]
    fn deep_page_can_cross_windows_without_recounting_errors_or_skipped_runs() {
        let home = tempfile::tempdir().unwrap();
        let dir = home.path().join(".turnraft/teams");
        fs::create_dir_all(&dir).unwrap();
        for id in (1..=8).rev() {
            fs::write(
                dir.join(format!("{}.run", Uuid::from_u128(id))),
                chat(id).to_string(),
            )
            .unwrap();
        }
        fs::write(dir.join("bad.run"), b"{").unwrap();
        let req = json!({"query":"one","offset":7,"limit":6});
        let result = Query::parse(&req).unwrap().page(home.path(), 2).unwrap();
        assert_eq!(result["total"], 16);
        assert_eq!(result["unreadable"], 1);
        let hits = result["hits"].as_array().unwrap();
        assert_eq!(hits.len(), 6);
        for (i, hit) in hits.iter().enumerate() {
            assert_eq!(hit["id"], json!(Uuid::from_u128((i as u128 + 7) / 2 + 1)));
            assert_eq!(hit["event"], i % 2);
        }
        let req = json!({"query":"one","offset":usize::MAX});
        let last = Query::parse(&req).unwrap().page(home.path(), 2).unwrap();
        assert_eq!(last, json!({"total":16,"unreadable":1,"hits":[]}));
    }

    #[test]
    fn orphaned_reports_and_help_cannot_attach_to_another_call_or_member() {
        let mut record = chat(1);
        record["chat"]["events"] = json!([
            {"type":"delegate","call":1,"to":"codex","task":"check"},
            {"type":"report","call":1,"from":"codex:sub1","text":"orphan"},
            {"type":"delegate","call":2,"to":"codex","task":"check"},
            {"type":"report","call":3,"from":"codex","text":"orphan"},
            {"type":"delegate","call":4,"to":"codex","task":"check"},
            {"type":"stopped","reason":"failed"},
            {"type":"report","call":4,"from":"codex","text":"orphan"}
        ]);
        let help = json!({"role":"orphan","task":"orphan"});
        record["chat"]["help_requests"] = json!({"1":help,"2":help,"4":help});
        let job = serde_json::from_value(record).unwrap();
        Query::parse(&json!({"query":"orphan"}))
            .unwrap()
            .visit(&job, |_| panic!("unpaired report was searchable"));
    }

    #[test]
    fn case_folding_keeps_the_original_unicode_scalar_and_utf16_start() {
        let mut record = chat(1);
        record["chat"]["events"][1]["text"] = json!("🧪e\u{301}\r\nK.*k.*");
        let job = serde_json::from_value(record).unwrap();
        let mut hits = Vec::new();
        Query::parse(&json!({"query":"k.*"}))
            .unwrap()
            .visit(&job, |hit| hits.push(hit.snippet(&job)));
        assert_eq!(hits.len(), 1);
        assert_eq!(hits[0]["before"], "🧪e\u{301}\r\n");
        assert_eq!(hits[0]["matched"], "K.*");
        assert_eq!(hits[0]["start"], 6);
        assert_eq!(hits[0]["after"], "k.*");
        assert_eq!(hits[0]["has_more"], false);
    }

    #[cfg(unix)]
    #[test]
    fn never_follow_redirected_store_or_echo_private_paths() {
        let home = tempfile::tempdir().unwrap();
        let outside = tempfile::tempdir().unwrap();
        fs::create_dir(outside.path().join("teams")).unwrap();
        std::os::unix::fs::symlink(outside.path(), home.path().join(".turnraft")).unwrap();
        let err = Query::parse(&json!({"query":"one"}))
            .unwrap()
            .page(home.path(), 1)
            .unwrap_err();
        assert_eq!(format!("{err:#}"), UNAVAILABLE);
    }
}
