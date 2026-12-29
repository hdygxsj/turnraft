//! Aggregate local usage without returning session bodies to the renderer.
mod linked;
mod pricing;
use super::*;
use chrono::{DateTime, Local};
pub(crate) use linked::LinkedThread;
use std::collections::{BTreeMap, HashSet};

#[derive(Default, Serialize, Clone, Copy, PartialEq)]
struct Tokens {
    input: u64,
    output: u64,
    read: u64,
    write: u64,
    other: u64,
    // Included in write, never added to the token total a second time.
    extended_write: u64,
}
impl Tokens {
    fn total(self) -> u64 {
        self.input + self.output + self.read + self.write + self.other
    }
    fn add(&mut self, x: Self) {
        self.input += x.input;
        self.output += x.output;
        self.read += x.read;
        self.write += x.write;
        self.extended_write += x.extended_write;
        self.other += x.other;
    }
}
// Extra logs contribute counters only. They are never indexed as readable
// or copyable sessions. Prefer a regular transcript for replayed requests.
#[derive(Clone, Copy, Serialize, Eq, PartialEq, Ord, PartialOrd)]
#[serde(rename_all = "lowercase")]
enum LogKind {
    Standard,
    Subagent,
    Archived,
}

fn claude_parent(relative: &Path) -> Option<Uuid> {
    let folder = relative.parent()?;
    let parent = folder.parent()?;
    if relative.components().count() != 4 || folder.file_name()? != "subagents" {
        return None;
    }
    let name = relative.file_stem()?.to_str()?.strip_prefix("agent-")?;
    if name.is_empty() {
        return None;
    }
    Uuid::parse_str(parent.file_name()?.to_str()?).ok()
}

#[derive(Serialize, Eq, PartialEq, Ord, PartialOrd)]
struct Group {
    day: String,
    app: &'static str,
    project: String,
    model: String,
    provider: String,
    #[serde(skip_serializing_if = "Option::is_none")]
    session: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    source: Option<LogKind>,
}
#[derive(Serialize)]
struct Row {
    #[serde(flatten)]
    group: Group,
    #[serde(flatten)]
    tokens: Tokens,
    total: u64,
    cost_usd: Option<f64>,
    unpriced_tokens: u64,
}
#[derive(Serialize)]
pub struct Usage {
    rows: Vec<Row>,
    pub total: u64,
    pub unreadable: usize,
    pub cost_usd: Option<f64>,
    pub unpriced_tokens: u64,
    pricing: &'static pricing::Catalog,
}
fn count(v: &Value) -> u64 {
    v.as_u64().unwrap_or_default().min(u32::MAX as u64)
}
fn codex(v: &Value) -> Tokens {
    Tokens {
        input: count(&v["input_tokens"]),
        read: count(&v["cached_input_tokens"]),
        output: count(&v["output_tokens"]),
        ..Default::default()
    }
}
// Subtract before splitting cached input. Reasoning is already included in output.
fn delta(info: &Value, prev: &mut Tokens) -> Tokens {
    let last = codex(&info["last_token_usage"]);
    let mut t = last;
    if info["total_token_usage"].is_object() {
        let current = codex(&info["total_token_usage"]);
        if current.input >= prev.input && current.output >= prev.output && current.read >= prev.read
        {
            t = Tokens {
                input: current.input - prev.input,
                output: current.output - prev.output,
                read: current.read - prev.read,
                ..Default::default()
            };
        } else if last.total() == 0 {
            t = current
        }
        *prev = current;
    } else {
        prev.add(t)
    }
    t.read = t.read.min(t.input);
    t.input -= t.read;
    t
}
struct MessageUsage {
    ms: i64,
    session: String,
    kind: LogKind,
    project: String,
    model: String,
    provider: String,
    tokens: Tokens,
}

impl MessageUsage {
    fn update(&mut self, project: &str, model: &str, provider: &str, t: Tokens) {
        if self.model.is_empty() {
            self.model = model.into();
        }
        if self.provider.is_empty() {
            self.provider = provider.into();
        }
        if self.project.is_empty() {
            self.project = project.into();
        }
        let old = &mut self.tokens;
        old.input = old.input.max(t.input);
        old.output = old.output.max(t.output);
        old.read = old.read.max(t.read);
        old.write = old.write.max(t.write);
        old.extended_write = old.extended_write.max(t.extended_write);
    }
}
type TokenEvent = (String, i64, u64, u64, u64);

#[derive(Default)]
struct Logs {
    by_session: bool,
    groups: BTreeMap<Group, (Tokens, pricing::Cost)>,
    // Some gateways reuse message IDs for different requests. The request
    // identity travels with replays, unlike the path of the session file.
    messages: HashMap<(&'static str, String), BTreeMap<String, MessageUsage>>,
    events: HashSet<TokenEvent>,
    anthropic: HashSet<String>,
}

impl Logs {
    fn record(
        &mut self,
        ms: i64,
        (app, key, kind): (&'static str, &str, LogKind),
        project: &str,
        model: &str,
        provider: &str,
        tokens: Tokens,
    ) {
        if tokens.total() == 0 {
            return;
        }
        if let Some(date) = DateTime::from_timestamp_millis(ms) {
            let group = Group {
                day: date.with_timezone(&Local).date_naive().to_string(),
                app,
                project: project.into(),
                model: model.into(),
                provider: provider.into(),
                session: self.by_session.then(|| key.into()),
                source: self.by_session.then_some(kind),
            };
            let (counts, cost) = self.groups.entry(group).or_default();
            counts.add(tokens);
            cost.add(pricing::estimate(model, tokens, date));
        }
    }
    fn file(&mut self, source: &Source, kind: LogKind) -> Result<()> {
        self.read_file(source, kind, None)
    }
    fn read_file(
        &mut self,
        source: &Source,
        mut kind: LogKind,
        mut scope: Option<&mut linked::Scope<'_>>,
    ) -> Result<()> {
        let app = source.app.name();
        let (file, meta) = open_transcript(&source.path)?;
        let mut turn_id = String::new();
        let mut project = String::new();
        let mut model = String::new();
        let mut provider = String::new();
        let mut prev = Tokens::default();
        let mut partial = false;
        let mut input = BufReader::new(file.take(meta.len()));
        const MAX_LINE: usize = 32 * 1024 * 1024;
        let mut bytes = Vec::new();
        loop {
            bytes.clear();
            if input
                .by_ref()
                .take(MAX_LINE as u64)
                .read_until(b'\n', &mut bytes)?
                == 0
            {
                break;
            }
            // A damaged byte or very large attachment must not hide usage
            // recorded later. Drain the remainder without growing the buffer.
            if bytes.len() == MAX_LINE && !bytes.ends_with(b"\n") {
                input.skip_until(b'\n')?;
                partial = true;
                continue;
            }
            let Ok(line) = std::str::from_utf8(&bytes) else {
                partial = true;
                continue;
            };
            if line.trim().is_empty() {
                continue;
            }
            if scope.is_none()
                && app == "codex"
                && !["token_count", "turn_context", "session_meta"]
                    .iter()
                    .any(|s| line.contains(s))
            {
                continue;
            }
            let Ok(v) = serde_json::from_str::<Value>(line) else {
                partial = true;
                continue;
            };
            if let Some(scope) = scope.as_mut() {
                if !scope.accept(app, &v)? {
                    continue;
                }
            }
            if app == "codex" {
                let p = &v["payload"];
                match v["type"].as_str() {
                    Some("session_meta" | "turn_context") => {
                        if kind == LogKind::Standard && p["source"].get("subagent").is_some() {
                            kind = LogKind::Subagent;
                        }
                        turn_id = p["turn_id"].as_str().unwrap_or_default().into();
                        if let Some(s) = p["cwd"].as_str() {
                            project = s.into()
                        }
                        if let Some(s) = p["model_provider"].as_str() {
                            provider = s.to_string();
                        }
                        if let Some(s) = p["model"].as_str() {
                            model = s.into()
                        }
                    }
                    Some("event_msg") if p["type"] == "token_count" && p["info"].is_object() => {
                        let Some(ms) = adapters::timestamp(&v) else {
                            partial = true;
                            continue;
                        };
                        let t = delta(&p["info"], &mut prev);
                        // Without a turn ID, matching totals and timestamps in two
                        // different sessions do not establish a replay.
                        let turn = p["turn_id"]
                            .as_str()
                            .filter(|s| !s.is_empty())
                            .unwrap_or(&turn_id);
                        if t.total() > 0 {
                            let event = (
                                if turn.is_empty() {
                                    source.key.clone()
                                } else {
                                    format!("turn:{turn}")
                                },
                                ms,
                                prev.input,
                                prev.output,
                                prev.read,
                            );
                            if scope.as_ref().is_some_and(|s| s.prior.contains(&event))
                                || !self.events.insert(event)
                            {
                                continue;
                            }
                            self.record(
                                ms,
                                (app, &source.key, kind),
                                &project,
                                &model,
                                &provider,
                                t,
                            )
                        }
                    }
                    _ => (),
                }
                continue;
            }
            if let Some(s) = v["cwd"].as_str() {
                project = s.into()
            }
            if v["type"] != "assistant" || v["isApiErrorMessage"] == true {
                continue;
            }
            let m = &v["message"];
            let u = &m["usage"];
            let mut t = Tokens {
                input: count(&u["input_tokens"]),
                output: count(&u["output_tokens"]),
                read: count(&u["cache_read_input_tokens"]),
                write: count(&u["cache_creation_input_tokens"]).max(
                    count(&u["cache_creation"]["ephemeral_5m_input_tokens"])
                        + count(&u["cache_creation"]["ephemeral_1h_input_tokens"]),
                ),
                extended_write: count(&u["cache_creation"]["ephemeral_1h_input_tokens"]),
                other: 0,
            };
            if t.total() == 0 {
                continue;
            }
            let Some(ms) = adapters::timestamp(&v) else {
                partial = true;
                continue;
            };
            if app == "qoder-cli"
                && !v["customProviderId"]
                    .as_str()
                    .is_some_and(|s| self.anthropic.contains(s))
            {
                t.input = t.input.saturating_sub(t.read + t.write);
            }
            let provider = v["customProviderId"].as_str().unwrap_or_default();
            let name = m["model"].as_str().unwrap_or_default();
            let name = if app == "qoder-cli" {
                v["customProviderId"]
                    .as_str()
                    .and_then(|id| name.strip_prefix(id)?.strip_prefix('/'))
                    .unwrap_or(name)
            } else {
                name
            };
            if let Some(id) = [&m["id"], &v["requestId"], &v["uuid"]]
                .iter()
                .filter_map(|i| i.as_str())
                .find(|i| !i.is_empty())
            {
                let entry = self
                    .messages
                    .entry((app, id.into()))
                    .or_default()
                    .entry(v["requestId"].as_str().unwrap_or_default().into())
                    .or_insert_with(|| MessageUsage {
                        ms,
                        project: project.clone(),
                        model: name.into(),
                        provider: provider.into(),
                        session: source.key.clone(),
                        kind,
                        tokens: t,
                    });
                entry.update(&project, name, provider, t);
            } else {
                self.record(ms, (app, &source.key, kind), &project, name, provider, t)
            }
        }
        ensure!(!partial && input.get_ref().limit() == 0, "Incomplete log");
        Ok(())
    }
    fn db(&mut self, app: &'static str, path: &Path) -> Result<()> {
        let db = stores::open(path, false)?;
        // A malformed value must not discard later rows. A failed SQLite
        // step still stops the scan, and a partial source is reported once.
        let sql = if app == "new-qoder" {
            "SELECT min(CASE WHEN typeof(m.created_at)='integer' THEN m.created_at END),
                    s.cwd,CAST(s.session_id AS TEXT),s.model,
                    max(CASE WHEN typeof(m.turn_total_tokens)='integer' AND m.turn_total_tokens<=4294967295
                        THEN m.turn_total_tokens END),
                    max(typeof(m.created_at)!='integer' OR typeof(m.turn_total_tokens)!='integer'
                        OR m.turn_total_tokens>4294967295)
             FROM chat_session_messages m JOIN chat_sessions s ON m.session_id=s.session_id
             WHERE m.turn_total_tokens>0 AND coalesce(m.source,'')!='cli-import'
             GROUP BY m.session_id,coalesce(nullif(m.turn_id,''),m.message_id)".into()
        } else {
            stores::opencode::usage_sql(&db)?
        };
        let mut stmt = db.prepare(&sql)?;
        let mut rows = stmt.query([])?;
        let mut partial = false;
        while let Some(row) = rows.next()? {
            if app == "new-qoder" && row.get::<_, bool>(5)? {
                partial = true;
            }
            if self.database_row(app, row).is_err() {
                partial = true;
            }
        }
        ensure!(!partial, "Incomplete usage data");
        Ok(())
    }

    fn database_row(&mut self, app: &'static str, row: &rusqlite::Row<'_>) -> Result<()> {
        let (model, provider, tokens) = if app == "new-qoder" {
            (
                row.get::<_, Option<String>>(3)?.unwrap_or_default(),
                String::new(),
                Tokens {
                    other: row.get::<_, u32>(4)?.into(),
                    ..Default::default()
                },
            )
        } else {
            let m: Value = serde_json::from_str(row.get_ref(3)?.as_str()?)?;
            // OpenCode v2 puts the message type in its own column.
            let role = row
                .get_ref(4)?
                .as_str_or_null()?
                .or_else(|| m["role"].as_str());
            if role != Some("assistant") {
                return Ok(());
            }
            let u = &m["tokens"];
            let mut t = Tokens {
                input: count(&u["input"]),
                output: count(&u["output"]) + count(&u["reasoning"]),
                read: count(&u["cache"]["read"]),
                write: count(&u["cache"]["write"]),
                ..Default::default()
            };
            t.other = count(&u["total"]).saturating_sub(t.total());
            (
                m["modelID"]
                    .as_str()
                    .or_else(|| m["model"]["id"].as_str())
                    .unwrap_or_default()
                    .to_owned(),
                m["providerID"]
                    .as_str()
                    .or_else(|| m["model"]["providerID"].as_str())
                    .unwrap_or_default()
                    .to_owned(),
                t,
            )
        };
        if tokens.total() == 0 {
            return Ok(());
        }
        let ms = row.get(0)?;
        ensure!(
            DateTime::from_timestamp_millis(ms).is_some(),
            "Invalid usage date"
        );
        let project = row.get::<_, Option<String>>(1)?.unwrap_or_default();
        let id = row.get_ref(2)?.as_str()?;
        ensure!(!id.trim().is_empty(), "Missing session ID");
        self.record(
            ms,
            (app, &format!("{app}:{id}"), LogKind::Standard),
            &project,
            &model,
            &provider,
            tokens,
        );
        Ok(())
    }

    fn fold_messages(&mut self) {
        for ((app, _), mut requests) in std::mem::take(&mut self.messages) {
            // A streaming fragment can precede request metadata. Only fold
            // it when this message has one unambiguous request in that chat.
            if requests.len() == 2 && requests.contains_key("") {
                let (_, unnamed) = requests.pop_first().unwrap();
                let named = requests.values_mut().next().unwrap();
                if unnamed.session == named.session {
                    named.ms = named.ms.min(unnamed.ms);
                    named.update(
                        &unnamed.project,
                        &unnamed.model,
                        &unnamed.provider,
                        unnamed.tokens,
                    );
                } else {
                    requests.insert(String::new(), unnamed);
                }
            }
            for msg in requests.into_values() {
                self.record(
                    msg.ms,
                    (app, &msg.session, msg.kind),
                    &msg.project,
                    &msg.model,
                    &msg.provider,
                    msg.tokens,
                );
            }
        }
    }
    fn finish(mut self, unreadable: usize) -> Usage {
        self.fold_messages();
        let mut combined = pricing::Cost::default();
        let total = self
            .groups
            .values()
            .map(|(t, c)| {
                combined.add(*c);
                t.total()
            })
            .sum();
        let rows = self
            .groups
            .into_iter()
            .map(|(group, (tokens, cost))| Row {
                cost_usd: cost.usd(tokens.total()),
                unpriced_tokens: cost.unpriced,
                group,
                tokens,
                total: tokens.total(),
            })
            .collect();
        Usage {
            rows,
            total,
            pricing: &pricing::BOOK,
            cost_usd: combined.usd(total),
            unpriced_tokens: combined.unpriced,
            unreadable,
        }
    }
}
impl Library {
    pub fn usage(&self) -> Usage {
        self.collect_usage(false)
    }
    /// Same counters and rates as usage(), with local session keys in each row.
    pub fn usage_by_session(&self) -> Usage {
        self.collect_usage(true)
    }
    fn usage_sources(&self) -> (Vec<(LogKind, Source)>, usize) {
        let mut files = Vec::new();
        let mut issues = self.visit_logs(None, |app, relative, path| {
            if app.matches(relative) {
                if let Some(source) = Source::from_file(app, path) {
                    files.push((LogKind::Standard, source));
                }
            } else if app.name() == "claude" {
                if let Some(id) = claude_parent(relative) {
                    files.push((
                        LogKind::Subagent,
                        Source {
                            app,
                            key: format!("claude:{id}"),
                            path: path.to_owned(),
                        },
                    ));
                }
            }
        });
        self.visit_archived_codex(&mut issues, |source| {
            files.push((LogKind::Archived, source))
        });
        files.sort_by(|(ka, a), (kb, b)| {
            ka.cmp(kb)
                .then_with(|| a.key.cmp(&b.key))
                .then_with(|| a.path.cmp(&b.path))
        });
        (files, issues.total())
    }

    fn visit_archived_codex(&self, issues: &mut ScanIssues, mut visit: impl FnMut(Source)) {
        if let (Some(home), Ok(app)) = (self.homes.get("codex"), adapter("codex")) {
            issues.visit_jsonl("codex", &home.join("archived_sessions"), 1, |_, path| {
                if path
                    .file_name()
                    .is_some_and(|f| f.to_string_lossy().starts_with("rollout-"))
                {
                    if let Some(source) = Source::from_file(app, path) {
                        visit(source);
                    }
                }
            });
        }
    }

    fn collect_usage(&self, by_session: bool) -> Usage {
        let (files, mut unreadable) = self.usage_sources();
        let mut logs = Logs {
            by_session,
            ..Default::default()
        };
        if let Some(home) = self.homes.get("qoder-cli") {
            if let Ok(settings) = File::open(home.join("settings.json")) {
                if let Ok(v) = serde_json::from_reader::<_, Value>(settings.take(4 * 1024 * 1024)) {
                    if let Some(providers) = v["providers"].as_object() {
                        logs.anthropic.extend(
                            providers
                                .iter()
                                .filter(|(_, p)| p["protocol"] == "anthropic")
                                .map(|(k, _)| k.clone()),
                        );
                    }
                }
            }
        }
        for (kind, source) in files {
            let home = &self.homes[source.app.name()];
            if scan::check_directories(&source.path, home)
                .and_then(|_| logs.file(&source, kind))
                .is_err()
            {
                unreadable += 1
            }
        }
        for app in ["new-qoder", "opencode"] {
            if self.relative_root(app) {
                unreadable += 1;
            } else if let Some(p) = self.homes.get(app) {
                if p.exists() && logs.db(app, p).is_err() {
                    unreadable += 1
                }
            }
        }
        logs.finish(unreadable)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;
    #[test]
    fn repeated_snapshots_forks_and_cache_are_counted_once() {
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("log");
        let mut f = File::create(&path).unwrap();
        writeln!(
            f,
            "{}",
            json!({"type":"turn_context","payload":{"cwd":"/repo","model":"test"}})
        )
        .unwrap();
        for (i, n) in [1, 1, 2].iter().enumerate() {
            writeln!(f,"{}",json!({"timestamp":format!("2026-01-10T12:00:0{i}Z"),"type":"event_msg","payload":{"type":"token_count","info":{"total_token_usage":{"input_tokens":100*n,"cached_input_tokens":20*n,"output_tokens":10*n,"reasoning_output_tokens":5*n},"last_token_usage":{"input_tokens":100}}}})).unwrap();
        }
        let source = Source {
            path,
            key: "codex:test".into(),
            app: adapter("codex").unwrap(),
        };
        let mut logs = Logs::default();
        logs.file(&source, LogKind::Standard).unwrap();
        logs.file(&source, LogKind::Standard).unwrap();
        let u = logs.finish(0);
        assert_eq!(u.total, 220);
        assert_eq!(u.rows[0].tokens.input, 160);
        assert_eq!(u.rows[0].tokens.read, 40);
    }
    #[test]
    fn streaming_and_cache_semantics() {
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("log");
        let mut f = File::create(&path).unwrap();
        for n in [1, 5] {
            writeln!(f,"{}",json!({"type":"assistant","timestamp":"2026-01-01T03:00:00Z","message":{"id":"same","usage":{"input_tokens":100,"output_tokens":n,"cache_read_input_tokens":20,"cache_creation_input_tokens":10}}})).unwrap();
        }
        let mut logs = Logs::default();
        for app in ["claude", "qoder-cli"] {
            logs.file(
                &Source {
                    path: path.clone(),
                    key: "test".into(),
                    app: adapter(app).unwrap(),
                },
                LogKind::Standard,
            )
            .unwrap();
        }
        let u = logs.finish(0);
        assert_eq!(u.total, 240);
        assert_eq!(u.rows.len(), 2);
    }
    #[test]
    fn database_turns_and_imported_messages() {
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("db");
        let db = rusqlite::Connection::open(&path).unwrap();
        db.execute_batch(r#"CREATE TABLE chat_sessions(session_id,cwd,model);
    CREATE TABLE chat_session_messages(session_id,message_id,turn_id,turn_total_tokens,created_at,source);
    INSERT INTO chat_sessions VALUES(1,'/repo','x');
    INSERT INTO chat_session_messages VALUES(1,1,'a',123,1700000000000,'local'),(1,2,'a',123,1700000000001,'local'),(1,3,'b',222,1700000001000,'cli-import');
    CREATE TABLE session(id,directory); INSERT INTO session VALUES(1,'/repo');
    CREATE TABLE message(session_id,time_created,data);
    INSERT INTO message VALUES(1,1700000000000,'{"role":"assistant","tokens":{"input":10,"output":30,"reasoning":5,"cache":{"read":10,"write":15}}}'),(1,1700000000001,'{"role":"assistant","tokens":{"input":0}}');"#).unwrap();
        let mut logs = Logs::default();
        logs.db("opencode", &path).unwrap();
        logs.db("new-qoder", &path).unwrap();
        let u = logs.finish(0);
        assert_eq!(u.total, 193);
        assert_eq!(u.rows.len(), 2);
    }
}
