//! A narrow view of usage for recorded local links. Discovery only
//! examines names. Content reads and SQL queries are limited to the supplied
//! sessions. No session ID, source metadata or transcript is serialized.
use super::*;
use serde_json::json;

pub(crate) struct LinkedThread<'a> {
    pub agent: &'a str,
    pub call: Option<usize>,
    pub key: Option<String>,
}

pub(super) struct Scope<'a> {
    id: &'a str,
    workspace: &'a str,
    verified: bool,
    pub(super) prior: &'a HashSet<TokenEvent>,
}

impl Scope<'_> {
    // Validate the same byte stream that provides usage. A conflicting ID
    // or directory invalidates this entire source, even after valid records.
    pub(super) fn accept(&mut self, app: &str, row: &Value) -> Result<bool> {
        let valid = if app == "codex" {
            let p = &row["payload"];
            if !self.verified {
                row["type"] == "session_meta" && p["id"] == self.id && p["cwd"] == self.workspace
            } else {
                row["type"] != "session_meta"
                    && (row["type"] != "turn_context"
                        || p.get("cwd").is_none()
                        || p["cwd"] == self.workspace)
            }
        } else {
            if row["isSidechain"] == true
                || !matches!(row["type"].as_str(), Some("user" | "assistant"))
            {
                return Ok(false);
            }
            row["sessionId"] == self.id && row["cwd"] == self.workspace
        };
        self.verified = valid;
        ensure!(valid, "Unverified session");
        Ok(true)
    }
}

impl Logs {
    fn linked_file(&mut self, source: &Source, home: &Path, workspace: &str) -> Result<bool> {
        scan::check_directories(&source.path, home)?;
        let (_, id) = source.key.split_once(':').context("Missing ID")?;
        let mut scope = Scope {
            id,
            workspace,
            verified: false,
            prior: &self.events,
        };
        let mut local = Self {
            by_session: true,
            ..Default::default()
        };
        let partial = local
            .read_file(source, LogKind::Standard, Some(&mut scope))
            .is_err();
        ensure!(scope.verified, "Unverified session");
        // Commit only a verified source. Replayed Codex turns and Claude
        // request fragments must also deduplicate across linked threads.
        self.groups.extend(local.groups);
        self.events.extend(local.events);
        for (key, requests) in local.messages {
            let entry = self.messages.entry(key).or_default();
            for (request, msg) in requests {
                entry
                    .entry(request)
                    .and_modify(|old| {
                        old.update(&msg.project, &msg.model, &msg.provider, msg.tokens)
                    })
                    .or_insert(msg);
            }
        }
        Ok(partial)
    }

    fn linked_database(
        &mut self,
        db: &rusqlite::Connection,
        id: &str,
        workspace: &str,
    ) -> Result<bool> {
        let sql = stores::opencode::linked_usage_sql(db, id, workspace)?;
        let mut statement = db.prepare_cached(&sql)?;
        let mut rows = statement.query([id, workspace])?;
        let mut partial = false;
        loop {
            match rows.next() {
                Ok(Some(row)) => partial |= self.database_row("opencode", row).is_err(),
                Ok(None) => return Ok(partial),
                Err(_) => return Ok(true),
            }
        }
    }
}

impl Library {
    fn linked_files(&self, keys: &HashSet<&str>) -> HashMap<String, Option<Source>> {
        let mut sources = HashMap::new();
        // Duplicate IDs (including a file in both active and archived
        // storage) cannot be resolved by traversal order or modification time.
        let mut index = |source: Source| {
            if keys.contains(source.key.as_str()) {
                sources
                    .entry(source.key.clone())
                    .and_modify(|v| *v = None)
                    .or_insert(Some(source));
            }
        };
        for agent in ["codex", "claude"] {
            if !keys.iter().any(|key| key.starts_with(agent)) {
                continue;
            }
            self.visit_logs(Some(agent), |app, relative, path| {
                if app.matches(relative) {
                    if let Some(source) = Source::from_file(app, path) {
                        index(source);
                    }
                }
            });
            if agent == "codex" {
                self.visit_archived_codex(&mut ScanIssues::default(), &mut index);
            }
        }
        sources
    }

    pub(crate) fn linked_usage(&self, workspace: &Path, threads: Vec<LinkedThread<'_>>) -> Value {
        let keys: HashSet<_> = threads.iter().filter_map(|t| t.key.as_deref()).collect();
        let files = self.linked_files(&keys);
        let mut database = keys
            .iter()
            .any(|k| k.starts_with("opencode:"))
            .then(|| {
                self.session_home("opencode")
                    .and_then(|p| stores::open(p, false))
                    .ok()
            })
            .flatten();
        let db = database.as_mut().and_then(|db| db.transaction().ok());
        let mut logs = Logs {
            by_session: true,
            ..Default::default()
        };
        let mut states = HashMap::new();
        for thread in &threads {
            let Some(key) = thread.key.as_deref() else {
                continue;
            };
            let Some(workspace) = workspace.to_str() else {
                continue;
            };
            let result = if let Some(id) = key.strip_prefix("opencode:") {
                let Some(db) = db.as_ref() else { continue };
                logs.linked_database(db, id, workspace)
            } else {
                let Some(Some(source)) = files.get(key) else {
                    continue;
                };
                let Ok(home) = self.session_home(source.app.name()) else {
                    continue;
                };
                logs.linked_file(source, home, workspace)
            };
            if let Ok(partial) = result {
                states.insert(key, partial);
            }
        }
        logs.fold_messages();
        let mut sums = HashMap::<String, (Tokens, pricing::Cost)>::new();
        for (group, (tokens, cost)) in logs.groups {
            let Some(key) = group.session else { continue };
            let (sum, price) = sums.entry(key).or_default();
            sum.add(tokens);
            price.add(cost);
        }
        let mut total = 0;
        let mut price = pricing::Cost::default();
        let mut rows = vec![];
        for thread in &threads {
            let key = thread.key.as_deref();
            let (t, cost) = key.and_then(|k| sums.remove(k)).unwrap_or_default();
            let status = match key {
                None => "unlinked",
                Some(k) => match states.get(k) {
                    None => "missing",
                    Some(true) => "partial",
                    Some(false) if t.total() == 0 => "empty",
                    Some(false) => "ok",
                },
            };
            total += t.total();
            price.add(cost);
            rows.push(json!({
                "agent":thread.agent, "call":thread.call, "status":status, "total":t.total(),
                "input":t.input, "output":t.output, "read":t.read, "write":t.write, "other":t.other,
                "cost_usd":cost.usd(t.total()), "unpriced_tokens":cost.unpriced
            }));
        }
        json!({"threads":rows,"total":total,"cost_usd":price.usd(total),"unpriced_tokens":price.unpriced})
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn thread(agent: &'static str, n: usize, key: String) -> LinkedThread<'static> {
        LinkedThread {
            agent,
            call: Some(n),
            key: Some(key),
        }
    }

    #[test]
    fn archived_link_is_unique_and_conflicting_source_cannot_suppress_a_valid_replay() {
        let root = tempfile::tempdir().unwrap();
        let lib = Library::new(root.path().join("claude"), root.path().to_owned());
        let active = root.path().join("sessions/2026/01/01");
        let archive = root.path().join("archived_sessions");
        fs::create_dir_all(&active).unwrap();
        fs::create_dir_all(&archive).unwrap();
        let ids = [Uuid::new_v4(), Uuid::new_v4(), Uuid::new_v4()];
        let path = |id| active.join(format!("rollout-test-{id}.jsonl"));
        let archived = archive.join(path(ids[1]).file_name().unwrap());
        let query = || {
            lib.linked_usage(
                Path::new("/repo"),
                ids.iter()
                    .enumerate()
                    .map(|(i, id)| thread("codex:2", i + 1, format!("codex:{id}")))
                    .collect(),
            )
        };
        let event = json!({"type":"event_msg","timestamp":"2026-01-01T00:00:00Z",
            "payload":{"type":"token_count","turn_id":"same-request","info":{
                "last_token_usage":{"input_tokens":55,"output_tokens":5}}}});
        for id in ids {
            let meta = json!({"type":"session_meta","payload":{"id":id,"cwd":"/repo"}});
            fs::write(path(id), format!("{meta}\n{event}\n")).unwrap();
        }
        let mut corrupted = fs::OpenOptions::new()
            .append(true)
            .open(path(ids[0]))
            .unwrap();
        writeln!(
            corrupted,
            "{}",
            json!({"type":"turn_context","payload":{"cwd":"/other"}})
        )
        .unwrap();
        fs::rename(path(ids[1]), &archived).unwrap();
        let usage = query();
        assert_eq!(usage["total"], 60);
        assert_eq!(usage["threads"][0]["status"], "missing");
        assert_eq!(usage["threads"][1]["total"], 60);
        assert_eq!(usage["threads"][2]["total"], 0);
        fs::copy(archived, path(ids[1])).unwrap();
        let ambiguous = query();
        assert_eq!(ambiguous["threads"][1]["status"], "missing");
        assert_eq!(ambiguous["threads"][2]["total"], 60);
    }

    #[test]
    fn claude_ignores_sidechains_and_deduplicates_replayed_requests_across_links() {
        let root = tempfile::tempdir().unwrap();
        let lib = Library::new(root.path().to_owned(), root.path().join("codex"));
        let dir = root.path().join("projects/demo");
        fs::create_dir_all(&dir).unwrap();
        let mut links = vec![];
        for n in 1..=2 {
            let id = Uuid::new_v4();
            links.push(thread("claude", n, format!("claude:{id}")));
            let mut row = json!({"type":"assistant","sessionId":id,"cwd":"/repo",
                "timestamp":"2026-01-01T00:00:00Z","requestId":"request",
                "message":{"id":"stream","usage":{"input_tokens":12,"output_tokens":n}}});
            let mut file = File::create(dir.join(format!("{id}.jsonl"))).unwrap();
            writeln!(file, "{row}").unwrap();
            row["isSidechain"] = json!(true);
            row["message"]["usage"]["output_tokens"] = json!(500);
            writeln!(file, "{row}").unwrap();
        }
        let usage = lib.linked_usage(Path::new("/repo"), links);
        assert_eq!(usage["total"], 14);
        assert_eq!(usage["threads"][0]["output"], 2);
        assert_eq!(usage["threads"][1]["total"], 0);
    }

    #[test]
    fn a_migrated_opencode_thread_uses_only_v2_even_when_its_directory_changes() {
        let db = rusqlite::Connection::open_in_memory().unwrap();
        db.execute_batch("
            CREATE TABLE session(id,directory);
            CREATE TABLE session_v2(id,directory,fork_session_id,time_created);
            CREATE TABLE session_message(id,session_id,type,time_created,data,seq);
            INSERT INTO session VALUES('bound','/repo');
            INSERT INTO session_v2 VALUES('bound','/other',NULL,0);
            INSERT INTO session_message VALUES('a','bound','assistant',1000,'bad',1);
            INSERT INTO session_message VALUES('b','bound','assistant',1001,'{\"tokens\":{\"input\":8}}',2);
        ").unwrap();
        let mut logs = Logs {
            by_session: true,
            ..Default::default()
        };
        assert!(logs.linked_database(&db, "bound", "/repo").is_err());
        assert!(logs.groups.is_empty());
        db.execute("UPDATE session_v2 SET directory='/repo'", [])
            .unwrap();
        assert!(logs.linked_database(&db, "bound", "/repo").unwrap());
        assert_eq!(logs.finish(0).total, 8);
    }
}
