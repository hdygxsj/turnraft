//! Build the reviewed file entirely in Rust. Reviews expose counts and positions, never excerpts.
use super::*;
use crate::history::OutputPart;
use crate::privacy::{possible_credential, MaskReason};
use tempfile::NamedTempFile;

#[derive(Clone, Copy)]
pub enum ExportScope<'a> {
    Full,
    /// The desktop pins this to the open additions view. The CLI can review
    /// the latest verified additions and pin the write using its review token.
    Added {
        version: Option<&'a str>,
    },
}

#[derive(Serialize)]
pub struct Withheld {
    pub record: usize,
    pub kind: &'static str,
    reason: MaskReason,
}

impl std::fmt::Display for Withheld {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        let reason = match self.reason {
            MaskReason::Credential => "possible credential",
            MaskReason::PrivateKey => "private key block",
            MaskReason::LinkedTool => "linked tool record",
        };
        write!(f, "#{} {} · {reason}", self.record, self.kind)
    }
}

#[derive(Serialize)]
pub struct ExportReview {
    #[serde(skip_serializing_if = "Vec::is_empty")]
    pub withheld: Vec<Withheld>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub source_version: Option<String>,
    pub token: String,
    pub records: usize,
    pub hidden_records: usize,
    pub images: usize,
    pub bytes: usize,
    pub masked: bool,
    pub format: String,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub first_record: Option<usize>,
}

fn additional_match(m: &Message) -> bool {
    // Keep the older export-specific checks (including short assignments).
    KEYS.is_match(&m.text)
        || match &m.detail {
            Some(Detail::Call { name, id }) => KEYS.is_match(name) || KEYS.is_match(id),
            Some(Detail::Result { id, .. }) => KEYS.is_match(id),
            _ => false,
        }
}

// Image bytes never belong in exports. Rebuild UTF-8 block offsets after
// shortening home paths, including text on both sides of tool screenshots.
fn protected_message(
    m: &Message,
    hide: bool,
    protect: &impl Fn(&str) -> String,
) -> Result<Message> {
    if hide {
        return Ok(Message::plain(m.role, "[REDACTED]".into(), m.ts));
    }
    let detail = match &m.detail {
        Some(Detail::Result { id, blocks, error }) if !blocks.is_empty() => {
            let fields = blocks
                .iter()
                .map(|b| match b {
                    ToolBlock::Text { start, end } => {
                        let text = m
                            .text
                            .get(*start..*end)
                            .context("Invalid export text range")?;
                        Ok((protect(text), false))
                    }
                    ToolBlock::Image { mime, .. } => Ok((mime.clone(), true)),
                })
                .collect::<Result<Vec<_>>>()?;
            let parts = fields.iter().map(|(s, image)| {
                if *image {
                    OutputPart::Image(s, "")
                } else {
                    OutputPart::Text(s)
                }
            });
            let mut rebuilt = Message::result_parts(&protect(id), parts, *error, m.ts, false)
                .context("Invalid export tool result")?;
            rebuilt.role = m.role;
            return Ok(rebuilt);
        }
        Some(Detail::Result { id, error, .. }) => Some(Detail::Result {
            id: protect(id),
            error: *error,
            blocks: Vec::new(),
        }),
        Some(Detail::Call { id, name }) => Some(Detail::Call {
            id: protect(id),
            name: protect(name),
        }),
        Some(Detail::Image { mime, .. }) => Some(Detail::Image {
            mime: mime.clone(),
            data: String::new(),
        }),
        Some(Detail::Summary) => Some(Detail::Summary),
        Some(Detail::Attachment) => Some(Detail::Attachment),
        None => None,
    };
    Ok(Message {
        detail,
        role: m.role,
        ts: m.ts,
        text: protect(&m.text),
    })
}

fn document(
    chat: &Chat,
    format: &str,
    mask: bool,
    start: usize,
) -> Result<(String, usize, Vec<Withheld>)> {
    let first_record = (start > 0).then_some(start + 1);
    ensure!(matches!(format, "json" | "md" | "html"), "Invalid format");
    if !mask {
        return Ok((
            render(chat, &chat.messages[start..], format, &[], first_record)?,
            0,
            Vec::new(),
        ));
    }
    let home = dirs::home_dir();
    let protect = |s: &str| match &home {
        Some(path) => s.replace(path.to_string_lossy().as_ref(), "~"),
        None => s.to_owned(),
    };
    let path = chat.project.to_string_lossy();
    let project = if possible_credential(&path) || KEYS.is_match(&path) {
        "[REDACTED]".into()
    } else {
        PathBuf::from(protect(&path))
    };
    // A key may start before the boundary or an earlier sensitive call
    // may share its ID with a later result. Compute the full mask first.
    let flags = chat.sensitive_mask(additional_match);
    let flags = &flags[start..];
    let count = flags.iter().flatten().count();
    let withheld = flags
        .iter()
        .enumerate()
        .filter_map(|(i, reason)| {
            reason.map(|reason| Withheld {
                record: start + i + 1,
                kind: record_type(&chat.messages[start + i]),
                reason,
            })
        })
        .take(32)
        .collect();
    let labels = chat
        .messages
        .iter()
        .skip(start)
        .zip(flags)
        .map(|(m, &hide)| hide.is_some().then(|| record_type(m)))
        .collect::<Vec<_>>();
    let safe = Chat {
        project,
        skipped: chat.skipped.clone(),
        messages: chat
            .messages
            .iter()
            .skip(start)
            .zip(flags)
            .map(|(m, &hide)| protected_message(m, hide.is_some(), &protect))
            .collect::<Result<_>>()?,
    };
    Ok((
        render(&safe, &safe.messages, format, &labels, first_record)?,
        count,
        withheld,
    ))
}

pub fn export(chat: &Chat, format: &str, mask: bool) -> Result<String> {
    Ok(document(chat, format, mask, 0)?.0)
}

impl Library {
    fn export_document(
        &self,
        key: &str,
        format: &str,
        mask: bool,
        scope: ExportScope<'_>,
    ) -> Result<(ExportReview, String)> {
        let (chat, version, start) = match scope {
            ExportScope::Full => {
                let p = self.preview(key)?;
                (p.chat, p.version, 0)
            }
            ExportScope::Added { version: expected } => {
                let (chat, version, saved) = self.verified_extension(key)?;
                ensure!(
                    expected.is_none_or(|v| v == version),
                    "Added records changed. Verify the copy again."
                );
                (chat, version, saved.records)
            }
        };
        let (mut content, hidden_records, withheld) = document(&chat, format, mask, start)?;
        content.push('\n');
        let mut digest = Sha256::new();
        let first_record = (start > 0).then_some(start + 1);
        if let Some(first) = first_record {
            serde_json::to_writer(
                &mut digest,
                &("export-added-v1", key, &version, first, format, mask),
            )?;
        } else {
            serde_json::to_writer(&mut digest, &("export-v1", key, &version, format, mask))?;
        }
        digest.update(content.as_bytes());
        Ok((
            ExportReview {
                token: format!("{:x}", digest.finalize()),
                first_record,
                records: chat.messages.len() - start,
                hidden_records,
                withheld,
                source_version: (hidden_records > 0).then_some(version),
                images: chat.messages[start..]
                    .iter()
                    .map(Message::image_count)
                    .sum(),
                bytes: content.len(),
                masked: mask,
                format: format.into(),
            },
            content,
        ))
    }

    pub fn review_export(&self, key: &str, format: &str, mask: bool) -> Result<ExportReview> {
        self.review_export_scope(key, format, mask, ExportScope::Full)
    }

    pub fn review_export_scope(
        &self,
        key: &str,
        format: &str,
        mask: bool,
        scope: ExportScope<'_>,
    ) -> Result<ExportReview> {
        Ok(self.export_document(key, format, mask, scope)?.0)
    }

    pub fn export_additions(&self, key: &str, format: &str, mask: bool) -> Result<String> {
        let (chat, _, saved) = self.verified_extension(key)?;
        Ok(document(&chat, format, mask, saved.records)?.0)
    }

    pub fn save_export(
        &self,
        key: &str,
        format: &str,
        mask: bool,
        token: &str,
        path: &Path,
    ) -> Result<ExportReview> {
        self.save_export_scope(key, format, mask, token, path, ExportScope::Full)
    }

    pub fn save_export_scope(
        &self,
        key: &str,
        format: &str,
        mask: bool,
        token: &str,
        path: &Path,
        scope: ExportScope<'_>,
    ) -> Result<ExportReview> {
        let (review, content) = self.export_document(key, format, mask, scope)?;
        ensure!(
            token == review.token,
            "Export preview expired. Review the session and options again."
        );
        ensure!(
            path.extension().and_then(|s| s.to_str()) == Some(format),
            "Check the filename extension"
        );
        let parent = path
            .parent()
            .filter(|p| !p.as_os_str().is_empty())
            .unwrap_or(Path::new("."));
        let mut file = NamedTempFile::new_in(parent)?;
        file.write_all(content.as_bytes())?;
        file.as_file().sync_all()?;
        file.persist_noclobber(path).map_err(|err| err.error)?;
        Ok(review)
    }
}

fn record_type(m: &Message) -> &'static str {
    match &m.detail {
        Some(Detail::Call { .. }) => "Tool call",
        Some(Detail::Result { error: true, .. }) => "Tool error",
        Some(Detail::Result { .. }) => "Tool result",
        Some(Detail::Summary) => "Summary",
        Some(Detail::Attachment) => "Attachment",
        Some(Detail::Image { .. }) => "Image metadata",
        None if m.role == Role::User => "User",
        None => "Assistant",
    }
}

fn render(
    chat: &Chat,
    records: &[Message],
    format: &str,
    hidden: &[Option<&str>],
    first_record: Option<usize>,
) -> Result<String> {
    if format == "json" {
        if let Some(first_record) = first_record {
            #[derive(Serialize)]
            struct Additions<'a> {
                first_record: usize,
                messages: &'a [Message],
            }
            return Ok(serde_json::to_string_pretty(&Additions {
                first_record,
                messages: records,
            })?);
        }
        return Ok(serde_json::to_string_pretty(chat)?);
    }
    let mut text = String::new();
    if format == "html" {
        text.push_str(include_str!("transcript.html"));
    }
    for (index, m) in records.iter().enumerate() {
        if let Some(Some(kind)) = hidden.get(index) {
            // Only fixed category names and a literal marker may reach this path.
            if format == "html" {
                text.push_str(&format!("<aside>{kind} <span>[REDACTED]</span></aside>"));
            } else {
                text.push_str(&format!("## {kind}\n\n[REDACTED]\n\n"));
            }
            continue;
        }
        let label = match &m.detail {
            Some(d) => serde_json::to_string(d)?,
            None => format!("{:?}", m.role),
        };
        let body = &m.text;
        if format == "html" {
            let escape = |s: &str| {
                s.replace('&', "&amp;")
                    .replace('<', "&lt;")
                    .replace('>', "&gt;")
            };
            let label = escape(&label);
            let body = escape(body);
            if let Some(detail) = &m.detail {
                let title = match detail {
                    Detail::Call { name, .. } => format!("Tool call · {}", escape(name)),
                    _ => record_type(m).into(),
                };
                text.push_str(&format!(
                    "<details><summary>{title}</summary><code>{label}</code><pre dir=auto>{body}</pre></details>"
                ));
            } else {
                text.push_str(&format!(
                    "<article class={label}><b>{label}</b><pre dir=auto>{body}</pre></article>"
                ));
            }
            continue;
        }
        // Fence raw content to prevent Markdown viewers from loading remote resources.
        let n = body
            .split(|c| c != '\u{60}')
            .map(str::len)
            .max()
            .unwrap_or(0);
        let fence = "\u{60}".repeat((n + 1).max(3));
        let heading = if m.detail.is_some() {
            "Record".into()
        } else {
            label.clone()
        };
        text.push_str(&format!(
            "## {heading}\n\n{fence}\n{}\n{body}\n{fence}\n\n",
            if m.detail.is_some() {
                label
            } else {
                String::new()
            }
        ));
    }
    if format == "html" {
        text.push_str("</main></body></html>");
    }
    Ok(text)
}
