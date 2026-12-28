//! OpenCode 1.3.3 and newer mcp.servers files use opposite enable flags.
//! Never migrate a document implicitly, or round-trip unrelated JSONC as JSON.
use super::*;
use jsonc_parser::cst::{CstInputValue, CstObject};

const DIRECT: &str = "direct";
const NESTED: &str = "servers";

pub(in crate::config) fn layout(data: &Value) -> Result<Option<&'static str>> {
    let Some(mcp) = data.get("mcp") else {
        return Ok(None);
    };
    let obj = mcp.as_object().context("Invalid OpenCode MCP section")?;
    if obj.is_empty() {
        return Ok(None);
    }
    if let Some(table) = obj.get("servers") {
        // 'servers' is also a valid name for a direct service.
        if !table["type"].is_string() && !table["enabled"].is_boolean() {
            ensure!(
                table.is_object() && obj.len() == 1,
                "Ambiguous OpenCode MCP layout"
            );
            return Ok(Some(NESTED));
        }
    }
    Ok(Some(DIRECT))
}

pub(in crate::config::vault) fn format(text: Option<&str>) -> Result<Option<&'static str>> {
    match text {
        None => Ok(None),
        Some(text) => layout(&recovery::values("opencode", text)?),
    }
}

fn variable(text: &str) -> bool {
    text.contains("{env:") || text.contains("{file:")
}

fn normalize(entry: &Value, nested: bool) -> Result<Value> {
    let obj = entry.as_object().context("Invalid OpenCode MCP server")?;
    let (flag, wrong) = if nested {
        ("disabled", "enabled")
    } else {
        ("enabled", "disabled")
    };
    ensure!(
        !obj.contains_key(wrong) && obj.get(flag).is_none_or(Value::is_boolean),
        "Invalid OpenCode MCP switch"
    );
    let enabled = if nested {
        entry[flag] != true
    } else {
        entry[flag] != false
    };
    let mut result = json!({"enabled":enabled});
    if !enabled && obj.len() == 1 {
        // An override alone supplies no command. Never launch or copy it.
        result["inherited"] = json!(true);
        return Ok(result);
    }
    let local = match entry["type"].as_str() {
        Some("local") => true,
        Some("remote") => false,
        _ => bail!("Invalid OpenCode MCP transport"),
    };
    let fields: &[&str] = if local {
        let command = entry["command"]
            .as_array()
            .context("Expected OpenCode command array")?;
        ensure!(
            !command.is_empty() && command.iter().all(Value::is_string) && !obj.contains_key("url"),
            "Invalid OpenCode command"
        );
        result["command"] = command[0].clone();
        result["args"] = json!(&command[1..]);
        if let Some(env) = obj.get("environment") {
            ensure!(
                env.as_object()
                    .is_some_and(|e| e.values().all(Value::is_string)),
                "Invalid OpenCode environment"
            );
            result["env"] = env.clone();
        }
        &["type", "command", "environment"]
    } else {
        ensure!(
            entry["url"].is_string() && !obj.contains_key("command"),
            "Invalid OpenCode remote server"
        );
        result["url"] = entry["url"].clone();
        &["type", "url"]
    };
    // Mark policy/auth extensions without copying them across the IPC boundary.
    if obj
        .keys()
        .any(|k| k != flag && !fields.contains(&k.as_str()))
    {
        result["custom"] = json!(true);
    }
    if obj.contains_key("cwd")
        || variable(&entry["command"].to_string())
        || variable(&entry["url"].to_string())
    {
        result["requires_opencode"] = json!(true);
    }
    Ok(result)
}

pub(super) fn read(data: &Value) -> Result<Value> {
    let Some(layout) = layout(data)? else {
        return Ok(json!({}));
    };
    let nested = layout == NESTED;
    let entries = if nested {
        &data["mcp"]["servers"]
    } else {
        &data["mcp"]
    };
    let mut servers = json!({});
    for (name, v) in entries.as_object().context("Invalid OpenCode MCP table")? {
        servers[name] = normalize(v, nested)?;
    }
    Ok(servers)
}

pub(super) fn encode(server: &Value) -> Result<Value> {
    ensure!(
        !variable(&server.to_string()),
        "Review OpenCode substitutions in the native configuration"
    );
    if let Some(url) = server["url"].as_str() {
        return Ok(json!({"type":"remote","url":url}));
    }
    let mut command = vec![server["command"].clone()];
    command.extend_from_slice(server["args"].as_array().context("Expected arguments")?);
    Ok(json!({"type":"local","command":command}))
}

fn input(value: &Value) -> Result<CstInputValue> {
    Ok(match value {
        Value::String(s) => s.clone().into(),
        Value::Array(a) => CstInputValue::Array(a.iter().map(input).collect::<Result<_>>()?),
        Value::Object(o) => CstInputValue::Object(
            o.iter()
                .map(|(k, v)| Ok((k.clone(), input(v)?)))
                .collect::<Result<_>>()?,
        ),
        _ => bail!("Unexpected OpenCode MCP field"),
    })
}
fn set(obj: &CstObject, key: &str, value: CstInputValue) {
    if let Some(prop) = obj.get(key) {
        prop.set_value(value)
    } else {
        obj.append(key, value);
    }
}

pub(super) fn render(
    c: &Config,
    old: Option<&str>,
    name: &str,
    req: &Value,
    server: Option<&Value>,
) -> Result<(String, &'static str)> {
    ensure!(!variable(name), "Invalid OpenCode server name");
    let requested = req["layout"].as_str();
    let layout = match format(old)? {
        Some(found) => {
            ensure!(
                requested.is_none_or(|v| v == found),
                "OpenCode MCP layout changed"
            );
            found
        }
        None => match requested {
            Some(DIRECT) => DIRECT,
            Some(NESTED) => NESTED,
            _ => bail!("Choose an OpenCode MCP layout"),
        },
    };
    for file in &c.layers {
        if let Some(text) = read_native(file)? {
            let data = recovery::values("opencode", &text)?;
            ensure!(
                self::layout(&data)?.is_none_or(|other| other == layout),
                "OpenCode files use different MCP layouts"
            );
            ensure!(
                read(&data)?.get(name).is_none(),
                "Server also defined in another OpenCode file"
            );
        }
    }
    let nested = layout == NESTED;
    let doc = opencode::document(old.unwrap_or("{}\n"))?;
    let root = doc.object_value().context("Expected JSON object")?;
    let mcp = root
        .object_value_or_create("mcp")
        .context("Invalid MCP section")?;
    let table = if nested {
        mcp.object_value_or_create("servers")
            .context("Invalid MCP table")?
    } else {
        mcp
    };
    if let Some(value) = server {
        ensure!(table.get(name).is_none(), "Server already exists");
        table.append(name, input(value)?);
    } else {
        let entry = table
            .object_value(name)
            .context("Missing OpenCode server")?;
        if req["op"] == "toggle" {
            let enable = req["enable"].as_bool().context("Expected enable flag")?;
            ensure!(
                entry.get("type").is_some(),
                "Edit the inherited override in OpenCode"
            );
            set(
                &entry,
                if nested { "disabled" } else { "enabled" },
                (enable != nested).into(),
            );
        } else {
            let key = req["variable"].as_str().context("Missing variable")?;
            let env = entry
                .object_value_or_create("environment")
                .context("Invalid environment")?;
            if let Some(value) = req["value"].as_str() {
                ensure!(!variable(value), "Edit substitutions in OpenCode");
                set(&env, key, value.into());
            } else {
                env.get(key).context("Missing variable")?.remove();
            }
        }
    }
    let next = doc.to_string();
    let data = recovery::values("opencode", &next)?;
    let checked = read(&data)?;
    let actual = checked
        .get(name)
        .context("Missing edited OpenCode server")?;
    if let Some(server) = server {
        ensure!(
            *actual == normalize(server, nested)?,
            "OpenCode command changed during formatting"
        );
    } else if req["op"] == "toggle" {
        ensure!(
            actual["enabled"] == req["enable"],
            "OpenCode toggle failed validation"
        );
    } else {
        let key = req["variable"].as_str().context("Missing variable")?;
        ensure!(
            actual["env"].get(key).and_then(Value::as_str) == req["value"].as_str(),
            "OpenCode variable failed validation"
        );
    }
    Ok((next, layout))
}
