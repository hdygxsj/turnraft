//! Read only published fields of hosted tool results. No network requests,
//! file lookups, encrypted context, or arbitrary object serialization.
use crate::history::{reference_label, tool_reference, OutputPart, ToolOrigin, ToolResultKind};
use crate::{Message, Skipped};
use serde_json::Value;

pub(super) fn mcp_call(block: &Value, ts: Option<i64>) -> Option<Message> {
    let field = |key: &str| {
        block[key]
            .as_str()
            .filter(|s| !s.trim().is_empty() && !s.chars().any(char::is_control))
    };
    let server = field("server_name")?;
    let tool = field("name")?;
    let input = &block["input"];
    let name = format!("mcp__{server}__{tool}");
    // Keep the service boundary unambiguous when a label contains the
    // separator or the combined name is outside the portable alphabet.
    let mut call =
        if server.ends_with('_') || server.contains("__") || !crate::history::valid_token(&name) {
            if !input.is_object() {
                return None;
            }
            let args = serde_json::json!({"server_name":server,"tool_name":tool,"arguments":input});
            Message::call(&Value::from("call_mcp_tool"), &block["id"], &args, ts)?
        } else {
            Message::call(&Value::from(name), &block["id"], input, ts)?
        };
    call.origin = ToolOrigin::McpCall;
    Some(call)
}

pub(super) fn result(
    kind: &str,
    block: &Value,
    ts: Option<i64>,
    skipped: &mut Skipped,
) -> Option<Message> {
    use ToolResultKind::*;
    if kind == "mcp_tool_result" {
        let content = &block["content"];
        if !content.is_array() && !content.is_string() {
            return None;
        }
        let mut result = Message::result(
            &Value::from(block["tool_use_id"].as_str().unwrap_or_default()),
            content,
            block["is_error"] == true,
            ts,
            skipped,
        )?;
        result.origin = ToolOrigin::McpResult;
        return Some(result);
    }
    let (category, names): (_, &'static [&'static str]) = match kind {
        "tool_search_tool_result" => (
            ToolSearch,
            &["tool_search_tool_regex", "tool_search_tool_bm25"],
        ),
        "web_search_tool_result" => (WebSearch, &["web_search"]),
        "web_fetch_tool_result" => (WebFetch, &["web_fetch"]),
        "bash_code_execution_tool_result" => (CodeExecution, &["bash_code_execution"]),
        "code_execution_tool_result" => (CodeExecution, &["code_execution"]),
        _ => return None,
    };
    let content = &block["content"];
    let tag = content["type"].as_str();
    let id = block["tool_use_id"].as_str().unwrap_or_default();
    let (text, error) = match (kind, tag) {
        (_, Some(t)) if t.strip_suffix("_error") == Some(kind) => {
            let code = content["error_code"].as_str()?;
            if code.is_empty() || !code.bytes().all(|c| c.is_ascii_alphanumeric() || c == b'_') {
                return None;
            }
            (format!("Error: {code}"), true)
        }
        ("tool_search_tool_result", Some("tool_search_tool_search_result")) => {
            let refs = content["tool_references"].as_array()?;
            (
                list(refs, skipped, |item| {
                    tool_reference(item).map(reference_label)
                })?,
                false,
            )
        }
        ("web_search_tool_result", None) => (
            list(content.as_array()?, skipped, |item| {
                if item["type"] != "web_search_result" {
                    return None;
                }
                link(item, &item["title"])
            })?,
            false,
        ),
        ("web_fetch_tool_result", Some("web_fetch_result")) => {
            let doc = &content["content"];
            if doc["type"] != "document" {
                return None;
            }
            let mut text = link(content, &doc["title"])?;
            let src = &doc["source"];
            match (
                src["type"].as_str(),
                src["media_type"].as_str(),
                src["data"].as_str(),
            ) {
                (Some("text"), Some("text/plain"), Some(body)) => {
                    text.push_str("\n\n");
                    text.push_str(body);
                }
                _ => skipped.other += 1,
            }
            (text, false)
        }
        ("bash_code_execution_tool_result", Some("bash_code_execution_result"))
        | ("code_execution_tool_result", Some("code_execution_result")) => {
            let code = content["return_code"].as_i64()?;
            let mut text = format!("Exit code: {code}");
            for stream in ["stdout", "stderr"] {
                let value = content[stream].as_str()?;
                if !value.is_empty() {
                    text.push_str(&format!("\n{stream}:\n"));
                    text.push_str(value);
                }
            }
            // Execution files are external handles, not embedded output.
            if let Some(items) = content["content"].as_array() {
                skipped.other += items.len();
            }
            (text, code != 0)
        }
        _ => return None,
    };
    let mut result = Message::result_parts(id, [OutputPart::Text(&text)], error, ts, false)?;
    result.origin = ToolOrigin::HostedResult(category, names);
    Some(result)
}

fn link(item: &Value, title: &Value) -> Option<String> {
    let url = item["url"].as_str()?;
    let parsed = url::Url::parse(url).ok()?;
    if !matches!(parsed.scheme(), "http" | "https") || url.chars().any(char::is_control) {
        return None;
    }
    Some(match title.as_str().filter(|s| !s.is_empty()) {
        Some(title) => format!("{title}\n{url}"),
        None => url.to_owned(),
    })
}

fn list(
    items: &[Value],
    skipped: &mut Skipped,
    project: impl Fn(&Value) -> Option<String>,
) -> Option<String> {
    if items.is_empty() {
        return Some("[]".into());
    }
    let entries = items.iter().filter_map(project).collect::<Vec<_>>();
    skipped.other += items.len() - entries.len();
    (!entries.is_empty()).then(|| entries.join("\n"))
}
