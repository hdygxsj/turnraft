use super::*;
pub(super) mod files;
pub(super) mod open_code;
use crate::executables::{Launcher, Problem, Search};
use std::time::{Duration, Instant};

fn servers(c: &Config, text: Option<&str>) -> Result<Value> {
    let Some(text) = text else {
        return Ok(json!({}));
    };
    let data = fields(&c.app, text);
    ensure!(data.is_object(), "Invalid settings file");
    if c.app == "opencode" {
        return open_code::read(&data);
    }
    let key = if c.app == "codex" {
        "mcp_servers"
    } else {
        "mcpServers"
    };
    let items = data.get(key).cloned().unwrap_or(json!({}));
    ensure!(items.is_object(), "Invalid server table");
    Ok(items)
}
fn summary(name: &str, v: &Value) -> Value {
    let env: Vec<_> = v["env"]
        .as_object()
        .map(|o| o.keys().collect())
        .unwrap_or_default();
    let host = v["url"]
        .as_str()
        .and_then(|s| url::Url::parse(s).ok())
        .map(|u| u.origin().ascii_serialization());
    json!({"name":name,"command":v["command"].as_str(),"host":host,"env":env,
        "inherited":v["inherited"]==true,"local":!remote(v),"enabled":v["enabled"]!=false})
}
fn disabled(c: &Config, name: &str, id: &str) -> Result<Value> {
    let snap = snapshot(c, id)?;
    ensure!(snap.reason == format!("off:{name}"), "Not a paused server");
    let v = servers(c, snap.body.as_deref())?[name].clone();
    ensure!(v.is_object(), "Missing record");
    Ok(v)
}
pub(super) fn list(c: &Config, text: Option<&str>) -> Result<Vec<Value>> {
    let entries = servers(c, text)?;
    let mut result: Vec<_> = entries
        .as_object()
        .unwrap()
        .iter()
        .map(|(n, v)| summary(n, v))
        .collect();
    if c.app == "opencode" {
        return Ok(result);
    }
    for h in history(c)? {
        if let Some(n) = h["reason"].as_str().and_then(|s| s.strip_prefix("off:")) {
            if !result.iter().any(|x| x["name"] == n) {
                let v = disabled(c, n, h["id"].as_str().unwrap())?;
                let mut row = summary(n, &v);
                row["enabled"] = json!(false);
                row["id"] = h["id"].clone();
                result.push(row);
            }
        }
    }
    Ok(result)
}
fn endpoint(raw: &str) -> Result<url::Url> {
    let u = url::Url::parse(raw)?;
    ensure!(
        (u.scheme() == "https"
            || (u.scheme() == "http"
                && matches!(u.host_str(), Some("localhost" | "127.0.0.1" | "[::1]"))))
            && u.username().is_empty()
            && u.password().is_none()
            && u.query().is_none()
            && u.fragment().is_none(),
        "Use HTTPS or local HTTP without credentials or query parameters"
    );
    Ok(u)
}
fn portable(v: &Value, app: &str) -> Result<Value> {
    ensure!(
        !matches!(v["type"].as_str(),Some(t) if !matches!(t,"stdio"|"http"|"streamable-http")),
        "Unsupported transport"
    );
    ensure!(
        v.as_object()
            .context("Invalid server")?
            .keys()
            .all(|k| matches!(
                k.as_str(),
                "type"
                    | "url"
                    | "command"
                    | "args"
                    | "enabled"
                    | "env"
                    | "startup_timeout_sec"
                    | "tool_timeout_sec"
            )),
        "Custom authentication or policy. Configure manually."
    );
    ensure!(
        v.get("url").is_none() || v.get("command").is_none(),
        "Choose either a local command or a server URL"
    );
    let mut server = if let Some(raw) = v["url"].as_str() {
        endpoint(raw)?;
        let mut item = json!({"url":raw});
        if app == "claude" {
            item["type"] = json!("http")
        }
        item
    } else {
        let command = v["command"]
            .as_str()
            .filter(|s| !s.trim().is_empty() && !s.chars().any(char::is_control))
            .context("Missing command")?;
        let args = v.get("args").cloned().unwrap_or(json!([]));
        ensure!(
            args.as_array()
                .is_some_and(|a| a.iter().all(Value::is_string)),
            "Expected string arguments"
        );
        let text = serde_json::to_string(&args)?;
        ensure!(
            crate::desk::redact_credentials(&text) == text
                && !["token", "secret", "password", "api-key", "authorization"]
                    .iter()
                    .any(|s| text.to_lowercase().contains(s)),
            "Check command arguments for credentials"
        );
        json!({"command":command,"args":args})
    };
    if app == "opencode" {
        return open_code::encode(&server);
    }
    if app == "codex" {
        server["enabled"] = json!(true)
    }
    Ok(server)
}
fn render(c: &Config, old: Option<&str>, name: &str, v: Option<&Value>) -> Result<String> {
    if c.app == "codex" {
        let mut doc = old
            .unwrap_or("")
            .parse::<DocumentMut>()
            .map_err(|_| anyhow::anyhow!("Invalid TOML"))?;
        let servers = doc
            .entry("mcp_servers")
            .or_insert(Item::Table(Table::new()))
            .as_table_mut()
            .context("Expected a server table")?;
        if let Some(item) = v {
            let sub = toml::to_string(item)?.parse::<DocumentMut>()?;
            servers.insert(name, Item::Table(sub.as_table().clone()));
        } else {
            servers.remove(name);
        }
        return Ok(doc.to_string());
    }
    let mut doc: Value = serde_json::from_str(old.unwrap_or("{}"))?;
    if doc.get("mcpServers").is_none() {
        doc["mcpServers"] = json!({})
    }
    let map = doc["mcpServers"]
        .as_object_mut()
        .context("Invalid server map")?;
    if let Some(item) = v {
        map.insert(name.to_string(), item.clone());
    } else {
        map.remove(name);
    }
    Ok(serde_json::to_string_pretty(&doc)?)
}
pub(super) fn change(
    c: &Config,
    old: Option<&str>,
    req: &Value,
    project: Option<&Path>,
) -> Result<(String, Value)> {
    let name = req["name"].as_str().context("Missing name")?;
    ensure!(
        !name.trim().is_empty() && !name.chars().any(char::is_control),
        "Invalid name"
    );
    let table = servers(c, old)?;
    let mut value = table[name].clone();
    let mut info = json!({});
    match req["op"].as_str() {
        Some("toggle") => {
            if req["enable"] == false {
                ensure!(value.is_object(), "Already disabled");
                if c.app != "opencode" {
                    return Ok((render(c, old, name, None)?, info));
                }
                ensure!(value["enabled"] != false, "Already disabled");
                value["enabled"] = json!(false);
            } else if value.is_null() {
                value = disabled(c, name, req["id"].as_str().context("Missing saved server")?)?;
            } else {
                ensure!(value["enabled"] == false, "Already enabled");
                value["enabled"] = json!(true);
            }
        }
        Some("env") => {
            ensure!(value["command"].is_string(), "Expected stdio");
            let key = req["variable"].as_str().context("Missing variable")?;
            ensure!(
                !key.is_empty() && key.bytes().all(|b| b.is_ascii_alphanumeric() || b == b'_'),
                "Invalid variable name"
            );
            if value.get("env").is_none() {
                value["env"] = json!({})
            }
            let env = value["env"]
                .as_object_mut()
                .context("Invalid environment")?;
            if let Some(input) = req["value"].as_str() {
                env.insert(key.into(), json!(input));
            } else {
                env.remove(key);
            }
        }
        Some("copy" | "add") => {
            ensure!(
                value.is_null() && !list(c, old)?.iter().any(|x| x["name"] == name),
                "Server already exists"
            );
            let source = if let Some(from) = req["from"].as_str() {
                let src = setting("mcp", from, project, req["from_file"].as_str())?;
                servers(&src, read_native(&src.path)?.as_deref())?[name].clone()
            } else {
                req["server"].clone()
            };
            ensure!(source["enabled"] != false, "Source disabled");
            value = portable(&source, &c.app)?;
            info = json!({"server":value,"omitted_env":summary(name,&source)["env"]});
        }
        _ => bail!("Invalid change"),
    }
    if c.app == "opencode" {
        let (text, layout) = open_code::render(c, old, name, req, info.get("server"))?;
        info["layout"] = json!(layout);
        return Ok((text, info));
    }
    Ok((render(c, old, name, Some(&value))?, info))
}
fn current(c: &Config, expected: Option<&str>) -> Result<Value> {
    let text = read_native(&c.path)?;
    if let Some(hash) = expected {
        ensure!(digest(text.as_deref()) == hash, "MCP settings changed");
    }
    servers(c, text.as_deref())
}

fn remote(v: &Value) -> bool {
    v.get("command").is_none() && v["url"].is_string()
}

fn launcher(search: &Search, v: &Value) -> std::result::Result<Launcher, Problem> {
    if v.get("url").is_some() || v.get("type").is_some_and(|t| t != "stdio") {
        return Err(Problem::Invalid);
    }
    search.find(v["command"].as_str().ok_or(Problem::Invalid)?)
}

// This action never falls through to an HTTP handshake, even if a file changed.
pub(super) fn check(c: &Config, expected: Option<&str>, only: Option<&str>) -> Result<Value> {
    let servers = current(c, expected)?;
    let search = Search::mcp();
    let mut items = Vec::new();
    let mut issues = 0;
    for (name, v) in servers.as_object().context("Invalid server table")? {
        if only.is_some_and(|s| s != name) {
            continue;
        }
        let mut item = json!({"name":name});
        item["status"] = if v["enabled"] == false {
            json!("disabled")
        } else if remote(v) {
            json!("remote")
        } else {
            match launcher(&search, v) {
                Ok(found) => {
                    item["source"] = json!(found.source);
                    json!("found")
                }
                Err(problem) => {
                    issues += 1;
                    json!(problem.status())
                }
            }
        };
        items.push(item);
    }
    ensure!(only.is_none() || !items.is_empty(), "MCP settings changed");
    Ok(json!({"items":items,"issues":issues}))
}

pub(super) fn probe(c: &Config, name: &str, expected: Option<&str>) -> Result<Value> {
    let value = current(c, expected)?;
    let v = &value[name];
    ensure!(v["enabled"] != false, "Disabled");
    if v.get("command").is_some() {
        launcher(&Search::mcp(), v).map_err(|e| anyhow::anyhow!(e.status()))?;
        return Ok(json!({"local":true}));
    }
    ensure!(
        v["requires_opencode"] != true,
        "Test this server in OpenCode"
    );
    let url = endpoint(v["url"].as_str().context("Missing URL")?)?;
    let start = Instant::now();
    let client = reqwest::blocking::Client::builder()
        .timeout(Duration::from_secs(8))
        .redirect(reqwest::redirect::Policy::none())
        .build()?;
    let mut reply = client
        .post(url)
        .header("Accept", "application/json, text/event-stream")
        .header("Content-Type", "application/json")
        .body(initialize().to_string())
        .send()
        .map_err(|_| anyhow::anyhow!("Connection failed"))?;
    ensure!(reply.status().is_success(), "HTTP {}", reply.status());
    let mut input = BufReader::new((&mut reply).take(256 * 1024));
    let mut buf = String::new();
    let sse = input
        .get_ref()
        .get_ref()
        .headers()
        .get("content-type")
        .and_then(|h| h.to_str().ok())
        .is_some_and(|s| s.starts_with("text/event-stream"));
    if sse {
        while input.read_line(&mut buf)? > 0 {
            if buf.starts_with("data:") {
                break;
            }
            buf.clear()
        }
    } else {
        input.read_to_string(&mut buf)?;
    }
    let data: Value = serde_json::from_str(buf.trim_start_matches("data:").trim())?;
    ensure!(
        data["id"] == 1 && data["result"]["protocolVersion"].is_string(),
        "Invalid initialize response"
    );
    Ok(json!({"ms":start.elapsed().as_millis(),"protocol":data["result"]["protocolVersion"]}))
}

// STDIO probes are intentionally separate from the normal dispatcher. Only a
// native approval dialog can authorize running the exact reviewed command.
#[cfg(unix)]
pub(super) fn stdio(
    c: &Config,
    name: &str,
    expected: Option<&str>,
    approve: impl FnOnce(&str) -> bool,
) -> Result<Value> {
    use std::{
        os::unix::process::CommandExt,
        process::{Command, Stdio},
        sync::mpsc,
        thread,
    };
    let value = current(c, expected)?;
    let server = &value[name];
    ensure!(server["enabled"] != false, "Disabled");
    let search = Search::mcp();
    ensure!(
        server["requires_opencode"] != true,
        "Test this server in OpenCode"
    );
    let found = launcher(&search, server).map_err(|e| anyhow::anyhow!(e.status()))?;
    let path = search.path(&found)?;
    let bin = found.bin;
    let args: Vec<String> =
        serde_json::from_value(server.get("args").cloned().unwrap_or(json!([])))?;
    let env: std::collections::BTreeMap<String, String> =
        serde_json::from_value(server.get("env").cloned().unwrap_or(json!({})))?;
    ensure!(
        c.app != "opencode"
            || !env
                .values()
                .any(|v| v.contains("{env:") || v.contains("{file:")),
        "Test this server in OpenCode"
    );
    let home = dirs::home_dir().context("Missing home")?;
    let prompt = format!(
        "{}\n\n{:?} {:?}\n\nenv: {:?}",
        c.path.display(),
        bin,
        args,
        env.keys().collect::<Vec<_>>()
    );
    ensure!(
        prompt.len() <= 900 && !prompt.contains('\0'),
        "Command too long to review"
    );
    ensure!(approve(&prompt), "Cancelled");
    // The native confirmation may stay open while an editor saves the file.
    if expected.is_some() {
        current(c, expected)?;
    }
    let mut child = Command::new(bin)
        .args(args)
        .env_clear()
        .env("PATH", path)
        .env("HOME", &home)
        .envs(env)
        .current_dir(home)
        .process_group(0)
        .stdin(Stdio::piped())
        .stdout(Stdio::piped())
        .stderr(Stdio::null())
        .spawn()?;
    let start = Instant::now();
    let mut input = child.stdin.take().unwrap();
    let output = child.stdout.take().unwrap();
    let (tx, rx) = mpsc::channel();
    thread::spawn(move || {
        let read = || -> Result<Value> {
            writeln!(input, "{}", initialize())?;
            for line in BufReader::new(output.take(262144)).lines() {
                let data: Value = serde_json::from_str(&line?)?;
                if data["id"] == 1 && data["result"]["protocolVersion"].is_string() {
                    return Ok(data["result"]["protocolVersion"].clone());
                }
            }
            bail!("Invalid MCP response")
        };
        let _ = tx.send(read());
    });
    let reply = rx.recv_timeout(Duration::from_secs(8));
    // The child owns its process group and has not yet been reaped. Stop
    // launchers and their children even if a handshake never arrives.
    unsafe {
        libc::killpg(child.id() as i32, libc::SIGKILL);
    }
    let _ = child.wait();
    let version = reply.context("MCP timeout")??;
    Ok(json!({"ms":start.elapsed().as_millis(),"protocol":version}))
}
fn initialize() -> Value {
    json!({"jsonrpc":"2.0","method":"initialize","id":1,"params":{"protocolVersion":"2025-06-18","capabilities":{},"clientInfo":{"name":"Turnraft","version":env!("CARGO_PKG_VERSION")}}})
}
