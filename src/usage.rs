//! Aggregate local usage without returning session bodies to the renderer.
mod pricing;
use super::*;
use chrono::{DateTime, Local};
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
#[derive(Serialize)]
struct Row {
    day: String,
    app: &'static str,
    project: String,
    model: String,
    provider: String,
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
type Groups = BTreeMap<(String, &'static str, String, String, String), (Tokens, pricing::Cost)>;
fn record(
    groups: &mut Groups,
    ms: i64,
    app: &'static str,
    project: &str,
    model: &str,
    provider: &str,
    tokens: Tokens,
) {
    if tokens.total() == 0 {
        return;
    }
    if let Some(date) = DateTime::from_timestamp_millis(ms) {
        let day = date.with_timezone(&Local).date_naive().to_string();
        let (counts, cost) = groups
            .entry((day, app, project.into(), model.into(), provider.into()))
            .or_default();
        counts.add(tokens);
        cost.add(pricing::estimate(model, tokens, date));
    }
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
type MessageUsage = (i64, String, String, String, Tokens);
#[derive(Default)]
struct Logs {
    groups: Groups,
    // Streaming assistant records may repeat or refine the same message.
    messages: HashMap<(&'static str, String), MessageUsage>,
    events: HashSet<(i64, u64, u64, u64)>,
    anthropic: HashSet<String>,
}
impl Logs {
    fn file(&mut self, source: &Source) -> Result<()> {
        let app = source.app.name();
        let file = File::open(&source.path)?;
        let mut project = String::new();
        let mut model = String::new();
        let mut provider = String::new();
        let mut prev = Tokens::default();
        let mut partial = false;
        let mut input = BufReader::new(file);
        let mut line = String::new();
        loop {
            line.clear();
            if input.by_ref().take(32 * 1024 * 1024).read_line(&mut line)? == 0 {
                break;
            }
            ensure!(line.len() < 32 * 1024 * 1024, "Oversize event");
            if line.trim().is_empty() {
                continue;
            }
            if app == "codex"
                && !["token_count", "turn_context", "session_meta"]
                    .iter()
                    .any(|s| line.contains(s))
            {
                continue;
            }
            let Ok(v) = serde_json::from_str::<Value>(&line) else {
                partial = true;
                continue;
            };
            if app == "codex" {
                let p = &v["payload"];
                match v["type"].as_str() {
                    Some("session_meta" | "turn_context") => {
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
                        let t = delta(&p["info"], &mut prev);
                        if let Some(ms) = adapters::timestamp(&v) {
                            // Forked sessions can replay the same cumulative snapshots.
                            if t.total() > 0
                                && self.events.insert((ms, prev.input, prev.output, prev.read))
                            {
                                record(&mut self.groups, ms, app, &project, &model, &provider, t)
                            }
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
            let Some(ms) = adapters::timestamp(&v) else {
                continue;
            };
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
                    .or_insert_with(|| (ms, project.clone(), name.into(), provider.into(), t));
                let old = &mut entry.4;
                old.input = old.input.max(t.input);
                old.output = old.output.max(t.output);
                old.read = old.read.max(t.read);
                old.write = old.write.max(t.write);
                old.extended_write = old.extended_write.max(t.extended_write);
            } else {
                record(&mut self.groups, ms, app, &project, name, provider, t)
            }
        }
        ensure!(!partial, "Incomplete log");
        Ok(())
    }
    fn db(&mut self, app: &'static str, path: &Path) -> Result<()> {
        let db = stores::open(path, false)?;
        if app == "new-qoder" {
            let mut stmt = db.prepare(
                "SELECT min(m.created_at),s.cwd,s.model,max(m.turn_total_tokens)
          FROM chat_session_messages m JOIN chat_sessions s ON m.session_id=s.session_id
          WHERE m.turn_total_tokens>0 AND coalesce(m.source,'')!='cli-import'
          GROUP BY m.session_id,coalesce(nullif(m.turn_id,''),m.message_id)",
            )?;
            let mut rows = stmt.query([])?;
            while let Some(r) = rows.next()? {
                record(
                    &mut self.groups,
                    r.get(0)?,
                    app,
                    &r.get::<_, Option<String>>(1)?.unwrap_or_default(),
                    &r.get::<_, Option<String>>(2)?.unwrap_or_default(),
                    "",
                    Tokens {
                        other: r.get::<_, u32>(3)?.into(),
                        ..Default::default()
                    },
                )
            }
        } else {
            let mut stmt=db.prepare("SELECT m.time_created,s.directory,m.data FROM message m JOIN session s ON s.id=m.session_id WHERE json_valid(m.data) AND json_extract(m.data,'$.role')='assistant'")?;
            let mut rows = stmt.query([])?;
            while let Some(r) = rows.next()? {
                let m: Value = serde_json::from_str(&r.get::<_, String>(2)?)?;
                let u = &m["tokens"];
                let mut t = Tokens {
                    input: count(&u["input"]),
                    output: count(&u["output"]) + count(&u["reasoning"]),
                    read: count(&u["cache"]["read"]),
                    write: count(&u["cache"]["write"]),
                    extended_write: 0,
                    other: 0,
                };
                t.other = count(&u["total"]).saturating_sub(t.total());
                record(
                    &mut self.groups,
                    r.get(0)?,
                    app,
                    &r.get::<_, String>(1)?,
                    m["modelID"].as_str().unwrap_or_default(),
                    m["providerID"].as_str().unwrap_or_default(),
                    t,
                );
            }
        }
        Ok(())
    }
    fn finish(mut self, unreadable: usize) -> Usage {
        for ((app, _), (ms, project, model, provider, tokens)) in self.messages {
            record(
                &mut self.groups,
                ms,
                app,
                &project,
                &model,
                &provider,
                tokens,
            )
        }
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
            .map(
                |((day, app, project, model, provider), (tokens, cost))| Row {
                    cost_usd: cost.usd(tokens.total()),
                    unpriced_tokens: cost.unpriced,
                    day,
                    provider,
                    app,
                    project,
                    model,
                    tokens,
                    total: tokens.total(),
                },
            )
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
        let (files, mut unreadable) = self.sources();
        let mut logs = Logs::default();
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
        for source in files {
            if logs.file(&source).is_err() {
                unreadable += 1
            }
        }
        for app in ["new-qoder", "opencode"] {
            if let Some(p) = self.homes.get(app) {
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
        logs.file(&source).unwrap();
        logs.file(&source).unwrap();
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
            logs.file(&Source {
                path: path.clone(),
                key: "test".into(),
                app: adapter(app).unwrap(),
            })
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
