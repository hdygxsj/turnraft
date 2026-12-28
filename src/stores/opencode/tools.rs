//! OpenCode stores one completed tool per part, with text followed by files.
//! Preserve the source order using positions only. Never put content in metadata.
use super::*;
use crate::history::{embedded_image, OutputPart, ToolBlock};
use std::{collections::HashMap, iter::Peekable, slice::Iter};

#[derive(Default)]
pub(super) struct Batch {
    results: Vec<(Option<u64>, Message)>,
    references: Vec<Message>,
}

impl Batch {
    pub(super) fn push(&mut self, chat: &mut Chat, part: &Value, ts: Option<i64>) {
        let state = &part["state"];
        let id = &part["callID"];
        chat.push_tool(Message::call(&part["tool"], id, &state["input"], ts));
        let (output, error) = match state["status"].as_str() {
            Some("completed") => (&state["output"], false),
            Some("error") => (&state["error"], true),
            _ => return,
        };
        let mut images = Vec::new();
        if let Some(files) = state["attachments"].as_array() {
            for file in files {
                if file["ignored"] == true || file["synthetic"] == true {
                    chat.skipped.other += 1;
                    continue;
                }
                if file["type"] == "file" {
                    if let Some((mime, data)) = embedded_image(file) {
                        if file["mime"] == mime {
                            images.push(OutputPart::Image(mime, data));
                            continue;
                        }
                    }
                }
                if let Some(label) = Message::attachment(file, Role::Assistant, ts) {
                    self.references.push(label);
                } else {
                    chat.skipped.other += 1;
                }
            }
        }
        let metadata = &state["metadata"];
        let result = if images.is_empty() {
            Message::result(id, output, error, ts, &mut chat.skipped)
        } else {
            let text = output.as_str().unwrap_or("");
            if !output.is_string() && !output.is_null() {
                chat.skipped.other += 1;
            }
            let parts =
                restore_layout(text, &images, &metadata["turnraftLayout"]).unwrap_or_else(|| {
                    if !text.is_empty() {
                        images.insert(0, OutputPart::Text(text));
                    }
                    images
                });
            id.as_str()
                .and_then(|id| Message::result_parts(id, parts, error, ts, false))
        };
        if let Some(m) = result {
            self.results
                .push((metadata["turnraftResultIndex"].as_u64(), m));
        } else {
            chat.skipped.tools += 1;
        }
    }

    pub(super) fn finish(&mut self, chat: &mut Chat) {
        // Accept only a complete permutation within this one contiguous batch.
        if self.results.len() > 1 && self.results.iter().all(|(i, _)| i.is_some()) {
            let mut positions: Vec<_> = self.results.iter().filter_map(|(i, _)| *i).collect();
            positions.sort_unstable();
            if positions.into_iter().eq(0..self.results.len() as u64) {
                self.results.sort_unstable_by_key(|(i, _)| *i);
            }
        }
        chat.messages.extend(self.results.drain(..).map(|(_, m)| m));
        chat.messages.append(&mut self.references);
    }
}

// A null describes the next attachment. A number is a UTF-8 byte length.
// The only allowed gaps are the newlines inserted when joining text blocks.
fn restore_layout<'a>(
    mut text: &'a str,
    images: &[OutputPart<'a>],
    layout: &Value,
) -> Option<Vec<OutputPart<'a>>> {
    let mut files = images.iter();
    let mut parts = Vec::new();
    let mut first = true;
    for item in layout.as_array()? {
        if item.is_null() {
            parts.push(*files.next()?);
        } else {
            if !first {
                text = text.strip_prefix('\n')?;
            }
            first = false;
            let n = usize::try_from(item.as_u64()?).ok()?;
            let (block, rest) = text.split_at_checked(n)?;
            parts.push(OutputPart::Text(block));
            text = rest;
        }
    }
    (text.is_empty() && files.next().is_none()).then_some(parts)
}

pub(super) fn encode<'a>(
    first: &'a Message,
    iter: &mut Peekable<Iter<'a, Message>>,
    session: &str,
    mid: &str,
    ts: i64,
) -> Result<Vec<Value>> {
    let mut calls = vec![first];
    while let Some(call) = iter.next_if(|m| matches!(m.detail, Some(Detail::Call { .. }))) {
        calls.push(call);
    }
    let mut results = HashMap::new();
    for index in 0..calls.len() {
        let result = iter.next().context("Missing OpenCode result")?;
        let Some(Detail::Result { id, .. }) = &result.detail else {
            anyhow::bail!("Unexpected OpenCode result");
        };
        ensure!(
            results.insert(id, (index, result)).is_none(),
            "Duplicate OpenCode result"
        );
    }
    let parallel = calls.len() > 1;
    let mut parts = Vec::with_capacity(calls.len());
    for call in calls {
        let Some(Detail::Call { id, name }) = &call.detail else {
            anyhow::bail!("Unexpected OpenCode call");
        };
        let (index, result) = results.remove(id).context("Unpaired OpenCode call")?;
        let input: Value = serde_json::from_str(&call.text)?;
        let mut state = json!({"input":input,"metadata":{},"time":{"start":ts,"end":ts}});
        if parallel {
            state["metadata"]["turnraftResultIndex"] = json!(index);
        }
        if matches!(result.detail, Some(Detail::Result { error: true, .. })) {
            state["status"] = json!("error");
            state["error"] = json!(result.text);
        } else {
            state["status"] = json!("completed");
            state["title"] = json!(name);
            output(&mut state, result, session, mid, ts)?;
        }
        let mut part = json!({"type":"tool","callID":id,"tool":name});
        part["state"] = state;
        parts.push(part);
    }
    Ok(parts)
}

fn output(state: &mut Value, result: &Message, session: &str, mid: &str, ts: i64) -> Result<()> {
    let Some(Detail::Result { blocks, .. }) = &result.detail else {
        anyhow::bail!("Expected OpenCode result");
    };
    if blocks.is_empty() {
        state["output"] = json!(result.text);
        return Ok(());
    }
    let mut texts = Vec::new();
    let mut files = Vec::new();
    let mut layout = Vec::new();
    for block in blocks {
        match block {
            ToolBlock::Text { start, end } => {
                let text = result
                    .text
                    .get(*start..*end)
                    .context("Invalid result text range")?;
                texts.push(text);
                layout.push(json!(text.len()));
            }
            ToolBlock::Image { mime, data } => {
                files.push(
                    json!({"id":native_id("prt",ts), "sessionID":session, "messageID":mid,
                    "type":"file", "mime":mime, "url":format!("data:{mime};base64,{data}")}),
                );
                layout.push(Value::Null);
            }
        }
    }
    state["output"] = Value::String(texts.join("\n"));
    state["attachments"] = Value::Array(files);
    state["metadata"]["turnraftLayout"] = Value::Array(layout);
    Ok(())
}
