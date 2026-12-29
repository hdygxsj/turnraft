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
            MaskReason::Manual => "selected manually",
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

// Exempt only exact numeric JSON counters from the broad legacy check.
// Keep duplicate keys, malformed fields and short credentials in the rest of
// the original text visible to the matcher. Never parse into a lossy map.
static USAGE_FIELD: LazyLock<Regex> = LazyLock::new(|| {
    Regex::new(r#"(?ix)[,{]\s*"(?:token_?count|(?:max|total|prompt|completion|input|output|reasoning|reasoning_?output|cached_?input|cache_?(?:creation|read)_?input|max_?(?:output|completion))_?tokens)"\s*:\s*[0-9]+"#).unwrap()
});

fn legacy_match(text: &str) -> bool {
    if !KEYS.is_match(text) {
        return false;
    }
    let stripped = USAGE_FIELD.replace_all(text, |c: &regex::Captures<'_>| {
        let field = c.get(0).unwrap();
        if text[field.end()..].trim_start().starts_with([',', '}']) {
            String::from(" 0")
        } else {
            field.as_str().to_owned()
        }
    });
    matches!(stripped, std::borrow::Cow::Borrowed(_)) || KEYS.is_match(&stripped)
}

fn additional_match(m: &Message) -> bool {
    // Keep the older export-specific checks (including short assignments).
    legacy_match(&m.text)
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
        origin: m.origin,
        detail,
        role: m.role,
        ts: m.ts,
        text: protect(&m.text),
    })
}

#[derive(Serialize)]
pub struct ExportRecord {
    record: usize,
    kind: &'static str,
    #[serde(skip_serializing_if = "Option::is_none")]
    reason: Option<MaskReason>,
    text: String,
    #[serde(skip_serializing_if = "Option::is_none")]
    name: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    id: Option<String>,
}

#[derive(Default)]
struct Document {
    team: Option<crate::teams::Gate>,
    content: String,
    hidden: usize,
    withheld: Vec<Withheld>,
    inspection: Vec<ExportRecord>,
}

fn document(
    chat: &Chat,
    format: &str,
    mask: bool,
    start: usize,
    selected: &[usize],
    inspect: bool,
) -> Result<Document> {
    let first_record = (start > 0).then_some(start + 1);
    ensure!(matches!(format, "json" | "md" | "html"), "Invalid format");
    if !mask {
        ensure!(selected.is_empty() && !inspect, "Masking is required");
        return Ok(Document {
            content: render(chat, &chat.messages[start..], format, &[], first_record)?,
            ..Default::default()
        });
    }
    ensure!(
        selected
            .iter()
            .all(|&n| n > start && n <= chat.messages.len()),
        "Record outside export range"
    );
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
    // Key bodies and linked tools can cross the additions boundary.
    let flags = chat.sensitive_mask(|index, m| {
        if additional_match(m) {
            Some(MaskReason::Credential)
        } else {
            selected
                .binary_search(&(index + 1))
                .is_ok()
                .then_some(MaskReason::Manual)
        }
    });
    let flags = &flags[start..];
    let source = &chat.messages[start..];
    let mut doc = Document::default();
    let mut safe = Chat {
        project,
        skipped: chat.skipped.clone(),
        messages: Vec::with_capacity(source.len()),
    };
    let mut labels = Vec::with_capacity(source.len());
    for (i, (m, &reason)) in source.iter().zip(flags).enumerate() {
        if let Some(reason) = reason {
            doc.hidden += 1;
            if doc.withheld.len() < 32 {
                doc.withheld.push(Withheld {
                    record: start + i + 1,
                    kind: record_type(m),
                    reason,
                });
            }
        }
        labels.push(reason.map(|_| record_type(m)));
        safe.messages
            .push(protected_message(m, reason.is_some(), &protect)?);
    }
    doc.content = render(&safe, &safe.messages, format, &labels, first_record)?;
    if inspect {
        // Move only already protected content across the IPC boundary.
        for (i, m) in safe.messages.into_iter().enumerate() {
            let (name, id) = match m.detail {
                Some(Detail::Call { name, id }) => (Some(name), Some(id)),
                Some(Detail::Result { id, .. }) => (None, Some(id)),
                _ => (None, None),
            };
            doc.inspection.push(ExportRecord {
                record: start + i + 1,
                kind: record_type(&source[i]),
                reason: flags[i],
                text: m.text,
                name,
                id,
            });
        }
    }
    Ok(doc)
}

pub fn export(chat: &Chat, format: &str, mask: bool) -> Result<String> {
    Ok(document(chat, format, mask, 0, &[], false)?.content)
}

#[derive(Clone, Copy)]
pub struct ExportRequest<'a> {
    pub key: &'a str,
    pub format: &'a str,
    pub mask: bool,
    pub scope: ExportScope<'a>,
    pub hide: &'a [usize],
    pub source_version: Option<&'a str>,
}

impl<'a> ExportRequest<'a> {
    pub fn new(key: &'a str, format: &'a str, mask: bool, scope: ExportScope<'a>) -> Self {
        Self {
            key,
            format,
            mask,
            scope,
            hide: &[],
            source_version: None,
        }
    }

    fn prepare(self, lib: &Library, inspect: bool) -> Result<(ExportReview, Document)> {
        let Self {
            key,
            format,
            mask,
            scope,
            hide,
            source_version,
        } = self;
        ensure!(
            hide.is_empty() || source_version.is_some(),
            "Manual selection requires a source version"
        );
        let mut selected = hide.to_vec();
        selected.sort_unstable();
        ensure!(
            !selected.windows(2).any(|w| w[0] == w[1]),
            "Duplicate record"
        );
        let (chat, version, start) = match scope {
            ExportScope::Full => {
                let (chat, version) = if let Some(id) = key.strip_prefix("team:") {
                    let source = lib.team_source(id)?;
                    (source.chat, source.version)
                } else {
                    Scan::new(lib).source(key, true)?
                };
                (chat, version, 0)
            }
            ExportScope::Added { version: expected } => {
                let (chat, version, saved) = lib.verified_extension(key)?;
                ensure!(
                    expected.is_none_or(|v| v == version),
                    "Added records changed. Verify the copy again."
                );
                (chat, version, saved.records)
            }
        };
        ensure!(
            source_version.is_none_or(|v| v == version),
            "Export preview expired. Review the session and options again."
        );
        let mut doc = document(&chat, format, mask, start, &selected, inspect)?;
        doc.team = lib.team_gate(key, &version)?;
        doc.content.push('\n');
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
        if !selected.is_empty() {
            serde_json::to_writer(&mut digest, &("hide-records-v1", &selected))?;
        }
        digest.update(doc.content.as_bytes());
        Ok((
            ExportReview {
                token: format!("{:x}", digest.finalize()),
                first_record,
                records: chat.messages.len() - start,
                hidden_records: doc.hidden,
                withheld: std::mem::take(&mut doc.withheld),
                source_version: (mask || doc.team.is_some()).then_some(version),
                images: chat.messages[start..]
                    .iter()
                    .map(Message::image_count)
                    .sum(),
                bytes: doc.content.len(),
                masked: mask,
                format: format.into(),
            },
            doc,
        ))
    }

    pub fn review(self, lib: &Library) -> Result<ExportReview> {
        Ok(self.prepare(lib, false)?.0)
    }
    pub fn text(self, lib: &Library) -> Result<String> {
        Ok(self.prepare(lib, false)?.1.content)
    }
    pub fn inspect(self, lib: &Library, token: &str) -> Result<Vec<ExportRecord>> {
        let (review, doc) = self.prepare(lib, true)?;
        review.verify(token)?;
        Ok(doc.inspection)
    }
    pub fn save(self, lib: &Library, token: &str, path: &Path) -> Result<ExportReview> {
        let (review, doc) = self.prepare(lib, false)?;
        review.verify(token)?;
        let content = doc.content;
        let format = self.format;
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
        let _guard = doc
            .team
            .as_ref()
            .map(|gate| gate.check(false))
            .transpose()?;
        file.persist_noclobber(path).map_err(|err| err.error)?;
        Ok(review)
    }
}

impl ExportReview {
    fn verify(&self, token: &str) -> Result<()> {
        ensure!(
            self.token == token,
            "Export preview expired. Review the session and options again."
        );
        Ok(())
    }
}

impl Library {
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
        ExportRequest::new(key, format, mask, scope).review(self)
    }
    pub fn export_additions(&self, key: &str, format: &str, mask: bool) -> Result<String> {
        let (chat, _, saved) = self.verified_extension(key)?;
        Ok(document(&chat, format, mask, saved.records, &[], false)?.content)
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
        ExportRequest::new(key, format, mask, scope).save(self, token, path)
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
