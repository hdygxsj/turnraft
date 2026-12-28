//! OpenCode stores one completed tool per part, with text followed by files.
//! Preserve the source order using positions only. Never put content in metadata.
use super::*;
use crate::history::{embedded_image, OutputPart, ToolBlock};
use std::{iter::Peekable, slice::Iter};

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

    pub(super) fn push_v2(&mut self, chat: &mut Chat, mut part: Value, ts: Option<i64>) {
        let id = part["id"].take();
        let id = &id;
        chat.push_tool(Message::call(
            &part["name"],
            id,
            &part["state"]["input"],
            ts,
        ));
        let state = &mut part["state"];
        let (output, error) = match state["status"].as_str() {
            Some("completed") => {
                if let Some(blocks) = state["content"].as_array_mut() {
                    for b in blocks {
                        if b["type"] == "file" {
                            // Only inline data URLs are portable. Never open an external URI.
                            b["url"] = b["uri"].take();
                            if embedded_image(b).is_some_and(|(mime, _)| b["mime"] == mime) {
                                b["type"] = json!("image");
                            } else if let Some(m) = Message::attachment(b, Role::Assistant, ts) {
                                self.references.push(m);
                            }
                        }
                    }
                }
                (&state["content"], false)
            }
            Some("error") => (&state["error"]["message"], true),
            _ => return,
        };
        let restored = if error {
            None
        } else {
            migrated_layout(output, &state["metadata"]["turnraftLayout"])
                .and_then(|parts| Message::result_parts(id.as_str()?, parts, false, ts, false))
        };
        if let Some(m) =
            restored.or_else(|| Message::result(id, output, error, ts, &mut chat.skipped))
        {
            self.results
                .push((state["metadata"]["turnraftResultIndex"].as_u64(), m));
        } else {
            chat.skipped.tools += 1;
        }
    }

    pub(super) fn finish(&mut self, chat: &mut Chat) {
        // Accept only a complete permutation within this one contiguous batch.
        if self.results.len() > 1 && parts::valid_order(self.results.iter().map(|(i, _)| *i)) {
            self.results.sort_unstable_by_key(|(i, _)| *i);
        }
        chat.messages.extend(self.results.drain(..).map(|(_, m)| m));
        chat.messages.append(&mut self.references);
    }
}

// During a native v1 upgrade the client keeps the old layout metadata,
// joining the original text blocks before appending the image files.
fn migrated_layout<'a>(output: &'a Value, layout: &Value) -> Option<Vec<OutputPart<'a>>> {
    layout.as_array()?;
    let blocks = output.as_array()?;
    let (text, files) = match blocks.split_first()? {
        (first, rest) if first["type"] == "text" => (first["text"].as_str()?, rest),
        _ => ("", blocks.as_slice()),
    };
    let images = files
        .iter()
        .map(|b| {
            if b["type"] != "image" {
                return None;
            }
            let (mime, data) = embedded_image(b)?;
            Some(OutputPart::Image(mime, data))
        })
        .collect::<Option<Vec<_>>>()?;
    restore_layout(text, &images, layout)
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
    let pairs = parts::batch(first, iter)?;
    let parallel = pairs.len() > 1;
    let mut parts = Vec::with_capacity(pairs.len());
    for parts::Pair {
        id,
        name,
        input,
        result,
        index,
        error,
    } in pairs
    {
        let mut state = json!({"input":input,"metadata":{},"time":{"start":ts,"end":ts}});
        if parallel {
            state["metadata"]["turnraftResultIndex"] = json!(index);
        }
        if error {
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
