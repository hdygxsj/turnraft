//! Ordered, portable records. Never replay a tool or copy client control state.
use crate::{Chat, Message, Role, Skipped};
use anyhow::{Context, Result};
use base64::{engine::general_purpose::STANDARD, Engine};
use serde::Serialize;
use serde_json::{json, Value};
use std::collections::BTreeMap;
pub(crate) const CODEX_ERROR_PREFIX: &str = "[Tool error]\n";
mod pairing;
pub(crate) use pairing::Mode;
pub use pairing::{ToolIdChange, ToolReason};

#[derive(Debug, Serialize, PartialEq)]
#[serde(tag = "kind", rename_all = "snake_case")]
pub enum ToolBlock {
    // Byte ranges in Message::text. Never parse displayed image labels as data.
    Text {
        start: usize,
        end: usize,
    },
    Image {
        mime: String,
        #[serde(skip)]
        data: String,
    },
}

#[derive(Debug, Serialize, PartialEq)]
#[serde(tag = "kind", rename_all = "snake_case")]
pub enum Detail {
    Call {
        id: String,
        name: String,
    },
    Result {
        id: String,
        error: bool,
        #[serde(skip_serializing_if = "Vec::is_empty")]
        blocks: Vec<ToolBlock>,
    },
    Summary,
    Attachment,
    Image {
        mime: String,
        #[serde(skip)]
        data: String,
    },
}

#[derive(Clone, Copy, PartialEq)]
pub(crate) enum Tools {
    Blocks, // an assistant call batch followed by a user result batch
    Responses,
    Parts, // each tool part joins a call and its result, with parallel parts per message
}

#[derive(Clone, Copy)]
pub(crate) struct Format {
    pub tools: Tools,
    pub images: bool,
}

#[derive(Debug, Serialize, Clone, PartialEq)]
pub struct ToolIssue {
    pub count: usize,
    /// Zero-based position in the original portable message stream.
    pub first_index: usize,
}

#[derive(Default, Debug, Serialize, Clone, PartialEq)]
pub struct Preservation {
    pub native_pairs: usize,
    #[serde(skip_serializing_if = "BTreeMap::is_empty")]
    pub tool_failures: BTreeMap<ToolFailure, ToolIssue>,
    /// Result records whose original typed fields were projected to visible text.
    #[serde(skip_serializing_if = "BTreeMap::is_empty")]
    pub structured_results: BTreeMap<ToolResultKind, ToolIssue>,
    pub tool_text: usize,
    #[serde(skip_serializing_if = "BTreeMap::is_empty")]
    pub tool_text_reasons: BTreeMap<ToolReason, ToolIssue>,
    /// Native pairs receiving a fresh ID, counted once at the call.
    #[serde(skip_serializing_if = "BTreeMap::is_empty")]
    pub tool_id_changes: BTreeMap<ToolIdChange, ToolIssue>,
    pub summaries: usize,
    pub images: usize,
    pub references: usize,
    pub omitted_images: usize,
    pub excluded_images: usize,
    pub hidden_records: usize,
    pub tool_attachments: usize,
    /// Stored images that the destination may filter from a follow-up request.
    #[serde(skip_serializing_if = "is_zero")]
    pub resume_limited_images: usize,
}

#[derive(Clone, Copy, Debug, Eq, Ord, PartialEq, PartialOrd, Serialize)]
#[serde(rename_all = "snake_case")]
pub enum ToolFailure {
    Flag,
    CodexMarker,
    HistoryText,
}

#[derive(Clone, Copy, Debug, Eq, Ord, PartialEq, PartialOrd, Serialize)]
#[serde(rename_all = "snake_case")]
pub enum ToolResultKind {
    Mcp,
    ToolReference,
    ToolSearch,
    WebSearch,
    WebFetch,
    CodeExecution,
}

fn observe<K: Ord>(entries: &mut BTreeMap<K, ToolIssue>, kind: K, index: usize) {
    entries
        .entry(kind)
        .or_insert(ToolIssue {
            count: 0,
            first_index: index,
        })
        .count += 1;
}

#[derive(Debug, Default, Clone, Copy)]
pub(crate) enum ToolOrigin {
    #[default]
    Standard,
    CodexLiteral,
    References,
    McpCall,
    McpResult,
    HostedCall,
    HostedResult(ToolResultKind, &'static [&'static str]),
}

fn is_zero(n: &usize) -> bool {
    *n == 0
}

impl Format {
    pub(crate) fn limits_error_images(self) -> bool {
        self.images && self.tools == Tools::Blocks
    }

    pub(crate) fn tool_images(self, native: bool, error: bool) -> bool {
        native && self.images && !(self.tools == Tools::Parts && error)
    }
}

#[derive(Clone, Copy)]
pub(crate) enum OutputPart<'a> {
    Text(&'a str),
    Reference(&'a str),
    Image(&'a str, &'a str),
}

impl Message {
    pub(crate) fn image_count(&self) -> usize {
        match &self.detail {
            Some(Detail::Image { .. }) => 1,
            Some(Detail::Result { blocks, .. }) => blocks
                .iter()
                .filter(|b| matches!(b, ToolBlock::Image { .. }))
                .count(),
            _ => 0,
        }
    }
    fn exclude_tool_images(&mut self, mut exclude: impl FnMut() -> bool) -> Result<()> {
        let Some(Detail::Result { id, blocks, error }) = &self.detail else {
            anyhow::bail!("Invalid image exclusion");
        };
        let parts = blocks.iter().map(|b| match b {
            ToolBlock::Text { start, end } => OutputPart::Text(&self.text[*start..*end]),
            ToolBlock::Image { .. } if exclude() => OutputPart::Text("[Image excluded]"),
            ToolBlock::Image { mime, data } => OutputPart::Image(mime, data),
        });
        *self = Self::result_parts(id, parts, *error, self.ts, false)
            .context("Invalid image exclusion")?;
        Ok(())
    }
    fn prepare_result(&mut self, format: Format, native: bool) {
        if let Some(Detail::Result { error, blocks, .. }) = &mut self.detail {
            if !blocks.is_empty() && !format.tool_images(native, *error) {
                self.text = blocks
                    .drain(..)
                    .map(|b| match b {
                        ToolBlock::Text { start, end } => self.text[start..end].to_owned(),
                        ToolBlock::Image { mime, .. } => format!("[Image omitted · {mime}]"),
                    })
                    .collect::<Vec<_>>()
                    .join("\n");
            }
        }
    }

    pub(crate) fn result_content(&self, tools: Tools) -> Result<Value> {
        let Some(Detail::Result { blocks, .. }) = &self.detail else {
            anyhow::bail!("Expected a tool result");
        };
        if blocks.is_empty() {
            return Ok(Value::String(self.text.clone()));
        }
        let mut parts = Vec::with_capacity(blocks.len());
        for block in blocks {
            parts.push(match block {
                ToolBlock::Text { start, end } => {
                    let text = self
                        .text
                        .get(*start..*end)
                        .context("Invalid tool text range")?;
                    let kind = if tools == Tools::Responses {
                        "input_text"
                    } else {
                        "text"
                    };
                    json!({"type":kind,"text":text})
                }
                ToolBlock::Image { mime, data } if tools == Tools::Responses => {
                    json!({"type":"input_image","image_url":format!("data:{mime};base64,{data}")})
                }
                ToolBlock::Image { mime, data } => {
                    json!({"type":"image","source":{"type":"base64","media_type":mime,"data":data}})
                }
            });
        }
        Ok(Value::Array(parts))
    }

    pub(crate) fn plain(role: Role, text: String, ts: Option<i64>) -> Self {
        Self {
            origin: ToolOrigin::Standard,
            role,
            text,
            ts,
            detail: None,
        }
    }
    fn record(detail: Detail, text: String, ts: Option<i64>) -> Self {
        Self {
            origin: ToolOrigin::Standard,
            role: Role::Assistant,
            text,
            ts,
            detail: Some(detail),
        }
    }
    pub(crate) fn user_text(&self) -> bool {
        self.role == Role::User && self.detail.is_none()
    }
    pub(crate) fn call(name: &Value, id: &Value, input: &Value, ts: Option<i64>) -> Option<Self> {
        let name = name.as_str().filter(|s| !s.trim().is_empty())?;
        let id = id.as_str().unwrap_or_default();
        let text = match input {
            Value::String(s) => serde_json::from_str::<Value>(s)
                .map(|v| v.to_string())
                .unwrap_or_else(|_| s.clone()),
            _ => input.to_string(),
        };
        Some(Self::record(
            Detail::Call {
                id: id.into(),
                name: name.into(),
            },
            text,
            ts,
        ))
    }
    pub(crate) fn result(
        id: &Value,
        output: &Value,
        error: bool,
        ts: Option<i64>,
        skipped: &mut Skipped,
    ) -> Option<Self> {
        let id = id.as_str()?;
        let text = match output {
            Value::String(s) => s.clone(),
            Value::Array(items) => {
                let parts = items.iter().filter_map(|b| {
                    if let Some(t) = b.as_str().or_else(|| text_block(b)) {
                        Some(OutputPart::Text(t))
                    } else if let Some(name) = tool_reference(b) {
                        Some(OutputPart::Reference(name))
                    } else if let Some((mime, data)) = tool_image(b) {
                        Some(OutputPart::Image(mime, data))
                    } else {
                        skipped.other += 1;
                        None
                    }
                });
                return Self::result_parts(id, parts, error, ts, items.is_empty());
            }
            Value::Null => return None,
            _ => output.to_string(),
        };
        Some(Self::result_text(id, text, error, ts))
    }

    pub(crate) fn result_text(id: &str, text: String, error: bool, ts: Option<i64>) -> Self {
        Self::record(
            Detail::Result {
                id: id.into(),
                error,
                blocks: Vec::new(),
            },
            text,
            ts,
        )
    }

    pub(crate) fn result_parts<'a>(
        id: &str,
        parts: impl IntoIterator<Item = OutputPart<'a>>,
        error: bool,
        ts: Option<i64>,
        allow_empty: bool,
    ) -> Option<Self> {
        let mut text = String::new();
        let mut blocks = Vec::new();
        let mut has_image = false;
        let mut references = false;
        for part in parts {
            if !blocks.is_empty() {
                text.push('\n');
            }
            match part {
                OutputPart::Text(t) => {
                    let start = text.len();
                    text.push_str(t);
                    blocks.push(ToolBlock::Text {
                        start,
                        end: text.len(),
                    });
                }
                OutputPart::Reference(name) => {
                    references = true;
                    let start = text.len();
                    text.push_str(&reference_label(name));
                    blocks.push(ToolBlock::Text {
                        start,
                        end: text.len(),
                    });
                }
                OutputPart::Image(mime, data) => {
                    has_image = true;
                    text.push_str(&format!("[Image · {mime}]"));
                    blocks.push(ToolBlock::Image {
                        mime: mime.into(),
                        data: data.into(),
                    });
                }
            }
        }
        if blocks.is_empty() && !allow_empty {
            return None;
        }
        if !has_image {
            blocks = Vec::new();
        }
        let mut result = Self::record(
            Detail::Result {
                id: id.into(),
                error,
                blocks,
            },
            text,
            ts,
        );
        if references {
            result.origin = ToolOrigin::References;
        }
        Some(result)
    }
    pub(crate) fn summary(block: &Value, ts: Option<i64>) -> Option<Self> {
        // Only an explicitly published summary, never raw thinking, signatures or ciphertext.
        let value = &block["summary"];
        let text = if let Some(s) = value.as_str() {
            s.to_owned()
        } else {
            value
                .as_array()?
                .iter()
                .filter(|b| b["type"] == "summary_text" || b["type"] == "text")
                .filter_map(|b| b["text"].as_str())
                .collect::<Vec<_>>()
                .join("\n")
        };
        (!text.trim().is_empty()).then(|| Self::record(Detail::Summary, text, ts))
    }
    pub(crate) fn attachment(block: &Value, role: Role, ts: Option<i64>) -> Option<Self> {
        if role == Role::User {
            if let Some((mime, data)) = embedded_image(block) {
                return Some(Self {
                    origin: ToolOrigin::Standard,
                    role,
                    text: mime.into(),
                    ts,
                    detail: Some(Detail::Image {
                        mime: mime.into(),
                        data: data.into(),
                    }),
                });
            }
        }
        let label = ["filename", "file_name", "name", "path", "title"]
            .into_iter()
            .find_map(|key| block[key].as_str().filter(|s| !s.trim().is_empty()))?;
        Some(Self {
            origin: ToolOrigin::Standard,
            role,
            text: label.into(),
            ts,
            detail: Some(Detail::Attachment),
        })
    }
}

pub(crate) fn reference_label(name: &str) -> String {
    format!("[Tool reference · {}]", json!(name))
}

pub(crate) fn tool_reference(block: &Value) -> Option<&str> {
    if block["type"] != "tool_reference" {
        return None;
    }
    block["tool_name"]
        .as_str()
        .filter(|s| !s.trim().is_empty() && !s.chars().any(char::is_control))
}

fn tool_image(block: &Value) -> Option<(&str, &str)> {
    match block["type"].as_str()? {
        "image" | "input_image" => embedded_image(block),
        _ => None,
    }
}

// Only use bytes already in the session. Do not fetch URLs or open paths.
pub(crate) fn embedded_image(block: &Value) -> Option<(&str, &str)> {
    let src = &block["source"];
    let (mime, data) = if src["type"] == "base64" {
        (src["media_type"].as_str()?, src["data"].as_str()?)
    } else {
        block["image_url"]
            .as_str()
            .or_else(|| block["url"].as_str())?
            .strip_prefix("data:")?
            .split_once(";base64,")?
    };
    (matches!(
        mime,
        "image/png" | "image/jpeg" | "image/webp" | "image/gif"
    ) && !data.is_empty()
        && STANDARD.decode(data).is_ok())
    .then_some((mime, data))
}

pub(crate) fn text_block(b: &Value) -> Option<&str> {
    match b["type"].as_str()? {
        "text" | "input_text" | "output_text" => b["text"].as_str(),
        _ => None,
    }
}

impl Chat {
    pub fn text_count(&self) -> usize {
        self.messages.iter().filter(|m| m.detail.is_none()).count()
    }

    pub(crate) fn push_tool(&mut self, message: Option<Message>) {
        if let Some(m) = message {
            self.messages.push(m);
        } else {
            self.skipped.tools += 1;
        }
    }
    pub(crate) fn push_summary(&mut self, b: &Value, ts: Option<i64>) {
        if let Some(m) = Message::summary(b, ts) {
            self.messages.push(m);
        } else {
            self.skipped.reasoning += 1;
        }
    }
    pub(crate) fn push_attachment(&mut self, b: &Value, r: Role, ts: Option<i64>) {
        if let Some(m) = Message::attachment(b, r, ts) {
            self.messages.push(m);
        } else {
            self.skipped.other += 1;
        }
    }
    pub(crate) fn preservation(
        &self,
        format: Format,
        excluded: &[usize],
        modes: &[Mode],
    ) -> Preservation {
        debug_assert_eq!(modes.len(), self.messages.len());
        let mut excluded = excluded.iter().copied().peekable();
        let mut number = 0;
        let mut report = Preservation::default();
        for (index, (m, &mode)) in self.messages.iter().zip(modes).enumerate() {
            let native = mode.is_native();
            if let (Mode::Remap(reason, _), Some(Detail::Call { .. })) = (mode, &m.detail) {
                observe(&mut report.tool_id_changes, reason, index);
            }
            if let Mode::Text(reason) = mode {
                report.tool_text += 1;
                observe(&mut report.tool_text_reasons, reason, index);
            }
            let projected = match m.origin {
                ToolOrigin::References => Some(ToolResultKind::ToolReference),
                ToolOrigin::HostedResult(kind, _) => Some(kind),
                ToolOrigin::McpResult => Some(ToolResultKind::Mcp),
                _ => None,
            };
            if let Some(kind) = projected {
                observe(&mut report.structured_results, kind, index);
            }
            let mut count = m.image_count();
            number += count;
            while excluded.next_if(|&n| n <= number).is_some() {
                report.excluded_images += 1;
                count -= 1;
            }
            if let Some(Detail::Result { error, .. }) = &m.detail {
                if *error {
                    let kind = if !native {
                        ToolFailure::HistoryText
                    } else if format.tools == Tools::Responses {
                        ToolFailure::CodexMarker
                    } else {
                        ToolFailure::Flag
                    };
                    observe(&mut report.tool_failures, kind, index);
                }
                if format.tool_images(native, *error) {
                    report.images += count;
                    if *error && format.limits_error_images() {
                        report.resume_limited_images += count;
                    }
                    if format.tools == Tools::Parts {
                        report.tool_attachments += count;
                    }
                } else {
                    report.omitted_images += count;
                }
            }
            match &m.detail {
                Some(Detail::Call { .. }) if native => report.native_pairs += 1,
                Some(Detail::Image { .. }) if format.images => report.images += count,
                Some(Detail::Image { .. }) => report.omitted_images += count,
                Some(Detail::Summary) => report.summaries += 1,
                Some(Detail::Attachment) => report.references += 1,
                _ => {}
            }
        }
        report
    }
    pub(crate) fn prepare(&mut self, format: Format, excluded: &[usize]) -> Result<()> {
        // Match the original records first. Removing an image between a call
        // and a result must never turn an interrupted pair into a native one.
        let modes = self.tool_modes();
        let mut number = 0;
        let mut excluded = excluded.iter().copied().peekable();
        let mut removed = Vec::new();
        for (index, (m, mode)) in self.messages.iter_mut().zip(modes).enumerate() {
            let native = mode.is_native();
            if let Some(&next) = excluded.peek() {
                let mut image = number;
                number += m.image_count();
                if next <= number {
                    if matches!(m.detail, Some(Detail::Image { .. })) {
                        excluded.next();
                        removed.push(index);
                        continue;
                    }
                    m.exclude_tool_images(|| {
                        image += 1;
                        excluded.next_if_eq(&image).is_some()
                    })?;
                }
            }
            mode.apply_id(&mut m.detail);
            m.prepare_result(format, native);
            if native {
                continue;
            }
            let label = match &m.detail {
                Some(Detail::Call { id, name }) => {
                    format!("tool call {}{}", json!(name), history_id(id))
                }
                Some(Detail::Result { id, error, .. }) => format!(
                    "tool {}{}",
                    if *error { "error" } else { "result" },
                    history_id(id)
                ),
                Some(Detail::Summary) => "reasoning summary".into(),
                Some(Detail::Attachment) => "attachment reference".into(),
                _ => continue,
            };
            m.text = format!("[Turnraft history · {label}]\n{}", m.text);
            m.detail = None;
        }
        anyhow::ensure!(excluded.next().is_none(), "Invalid image exclusion");
        if !format.images || !removed.is_empty() {
            let mut drop = removed.into_iter().peekable();
            let mut index = 0;
            self.messages.retain(|m| {
                let keep = drop.next_if_eq(&index).is_none()
                    && (format.images || !matches!(m.detail, Some(Detail::Image { .. })));
                index += 1;
                keep
            });
        }
        Ok(())
    }
}
fn history_id(id: &str) -> String {
    if id.is_empty() {
        String::new()
    } else {
        format!(" · {}", json!(id))
    }
}

pub(crate) fn valid_token(s: &str) -> bool {
    !s.is_empty()
        && s.len() <= 64
        && s.bytes()
            .all(|c| c.is_ascii_alphanumeric() || b"_-".contains(&c))
}
