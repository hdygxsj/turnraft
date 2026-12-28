//! Local, advisory checks on the portable records that a copy can transmit.
//! No excerpts, credential values, tool names or paths belong in the report.
use super::{Chat, Detail, Message, Role};
use anyhow::{ensure, Result};
use regex::Regex;
use serde::Serialize;
use std::{collections::HashSet, sync::LazyLock};

#[derive(Default, Serialize)]
pub struct Privacy {
    pub records: usize,
    pub hits: Vec<Hit>,
}

#[derive(Serialize)]
pub struct Hit {
    index: usize,
    kind: &'static str,
}

// Prefer specific assignments and header shapes to token-count fields,
// environment variable names, and unresolved shell variables.
static CREDENTIAL: LazyLock<Regex> = LazyLock::new(|| {
    Regex::new(r#"(?ix)
        -----BEGIN\x20(?:[A-Z0-9]+\x20)*PRIVATE\x20KEY-----
      | \b(?:sk-|gh[pousr]_|github_pat_|xox[baprs]-)[a-z0-9_-]{8,}
      | (?:https?|postgres(?:ql)?|mysql|redis|mongodb(?:\+srv)?)://[^/@:\s]*:[^/@\s]+@
      | \bbearer\s+[a-z0-9_+./=-]{8,}
      | \b_*(?:[a-z0-9]+[_-])*(?:api[_-]?key|(?:secret)?access[_-]?key(?:[_-]?id)?|password|passwd|(?:access|refresh|auth|session|id|bearer|api)?token|(?:client|app|oauth|api)?secret|authorization|cookie|private[_-]?key)
        (?:\\?["'])?\s*[:=]\s*(?:\\?["'])?[a-z0-9_+/.-][^\s"'\\,;\]\}]{3,}
      | --(?:password|token|api-key|secret|access-token|auth-token|client-secret|cookie)
        (?:\s+|=|\\?["']\s*,\s*\\?["'])(?:\\?["'])?[^\s"'$\\][^\s"']{3,}
      | (?:--(?:proxy-)?user|(?:^|[\s"'])-u)
        (?:\s+|=|\\?["']\s*,\s*\\?["'])(?:\\?["'])?[^:\s"'\\]*:[^$\s"'\\]{3,}
      | (?:^|[\s"'])-b(?:\s+|=|\\?["']\s*,\s*\\?["'])(?:\\?["'])?[\w.-]+=[^$\s"'\\]{3,}
    "#).expect("credential pattern")
});

pub(crate) fn possible_credential(text: &str) -> bool {
    CREDENTIAL.is_match(text)
}

fn kind(m: &Message) -> Option<&'static str> {
    let matches = possible_credential;
    let (kind, metadata) = match &m.detail {
        Some(Detail::Image { .. }) => return None,
        Some(Detail::Call { name, id }) => ("call", matches(name) || matches(id)),
        Some(Detail::Result { id, .. }) => ("result", matches(id)),
        Some(Detail::Attachment) => ("attachment", false),
        Some(Detail::Summary) => ("summary", false),
        None if m.role == Role::User => ("user", false),
        None => ("assistant", false),
    };
    (metadata || matches(&m.text)).then_some(kind)
}

impl Chat {
    pub(crate) fn privacy(&self) -> Privacy {
        let mut result = Privacy::default();
        for (index, record) in self.messages.iter().enumerate() {
            if let Some(kind) = kind(record) {
                result.records += 1;
                if result.hits.len() < 32 {
                    result.hits.push(Hit { index, kind });
                }
            }
        }
        result
    }
}

fn tool_id(record: &Message) -> Option<&str> {
    match &record.detail {
        Some(Detail::Call { id, .. } | Detail::Result { id, .. }) => Some(id),
        _ => None,
    }
}

static KEY_BOUNDARY: LazyLock<Regex> =
    LazyLock::new(|| Regex::new(r"(?i)-----(BEGIN|END) (?:[A-Z0-9]+ )*PRIVATE KEY-----").unwrap());

#[derive(Clone, Copy, Serialize)]
#[serde(rename_all = "snake_case")]
pub(crate) enum MaskReason {
    Credential,
    PrivateKey,
    LinkedTool,
    Manual,
}

impl Chat {
    pub(crate) fn sensitive_mask(
        &self,
        extra: impl Fn(usize, &Message) -> Option<MaskReason>,
    ) -> Vec<Option<MaskReason>> {
        // The summary shows at most 32 positions. Always scan the complete stream,
        // including key bodies that span records and results before their call.
        let mut depth = 0usize;
        let mut ids = HashSet::new();
        let mut mask = Vec::with_capacity(self.messages.len());
        for (index, m) in self.messages.iter().enumerate() {
            let mut hide = if depth > 0 {
                Some(MaskReason::PrivateKey)
            } else {
                kind(m)
                    .map(|_| MaskReason::Credential)
                    .or_else(|| extra(index, m))
            };
            for boundary in KEY_BOUNDARY.captures_iter(&m.text) {
                if boundary[1].eq_ignore_ascii_case("BEGIN") {
                    depth += 1;
                    hide = Some(MaskReason::PrivateKey);
                } else {
                    depth = depth.saturating_sub(1);
                }
            }
            if hide.is_some() {
                if let Some(id) = tool_id(m) {
                    ids.insert(id.to_owned());
                }
            }
            mask.push(hide);
        }
        for (m, hide) in self.messages.iter().zip(&mut mask) {
            if hide.is_none() && tool_id(m).is_some_and(|id| ids.contains(id)) {
                *hide = Some(MaskReason::LinkedTool);
            }
        }
        mask
    }

    fn withhold_records(&mut self) -> usize {
        let mask = self.sensitive_mask(|_, _| None);
        let mut count = 0;
        for (m, hide) in self.messages.iter_mut().zip(mask) {
            if hide.is_some() && !matches!(m.detail, Some(Detail::Image { .. })) {
                *m = Message::plain(m.role, "[Turnraft · record withheld]".into(), m.ts);
                count += 1;
            }
        }
        count
    }
}

impl crate::Preview {
    /// Withhold entire matching records and linked tools. Images are opaque,
    /// so exclude all of them in affected sessions. Preserve source hit positions.
    pub fn hiding_sensitive(mut self) -> Result<Self> {
        ensure!(
            self.excluded.is_empty() && self.hidden_records == 0,
            "Copy filter already applied"
        );
        if self.privacy.records == 0 {
            return Ok(self);
        }
        let images: usize = self.chat.messages.iter().map(Message::image_count).sum();
        self.hidden_records = self.chat.withhold_records();
        ensure!(
            self.hidden_records >= self.privacy.records && self.chat.privacy().records == 0,
            "Unable to withhold all matching records"
        );
        // Tool records removed above may themselves have contained images.
        // Number the remaining ones for prepare(), but report the original total.
        let remaining: usize = self.chat.messages.iter().map(Message::image_count).sum();
        let mut plan = self.project_selection((1..=remaining).collect())?;
        for report in plan.preservation.values_mut() {
            report.hidden_records = plan.hidden_records;
            report.excluded_images = images;
        }
        Ok(plan)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn credential_shapes_across_message_types_without_usage_counters() {
        for s in [
            "Authorization: Bearer local-token-22",
            "OPENAI_API_KEY=fake-key-only",
            r#"{"secret":"hidden_marker"}"#,
            r#"{\"token\":\"hidden_marker\"}"#,
            "https://name:fake-password@example.test",
            "postgres://name:fake-password@example.test",
            "-----BEGIN OPENSSH PRIVATE KEY-----",
            "cmd --token sample-value",
            "cmd --password '!example-only'",
            "curl -b sid=sample-value",
            "curl --user alice:sample-value",
            "redis://:sample-value@example.test",
            r#"["--api-key","sample-value"]"#,
            "sk-testvalue00",
            "github_pat_examplevalue",
            "x-api-key: placeholder",
        ] {
            assert!(CREDENTIAL.is_match(s), "{s}");
            assert_ne!(crate::desk::redact(s), s);
        }
        for s in [
            "max_tokens=12345, token_count=12000, output_tokens: 9999",
            "set API_KEY=$API_KEY",
            "password: [REDACTED]",
            "token: \"\"",
            "tokenizer: default",
            "python -u script.py",
            "git push -u origin main",
            "git checkout -b release",
            r#"["--token","$API_KEY"]"#,
            "task-111111111111 and basic commands",
            "普通中文消息",
        ] {
            assert!(!CREDENTIAL.is_match(s), "{s}");
        }
    }

    #[test]
    fn masked_exports_cover_command_arguments_and_escaped_fields() {
        let mut chat = Chat::default();
        for text in [
            "run --token private-marker-1",
            r#"{\"api_key\":\"private-marker-2\"}"#,
            "postgres://user:private-marker-3@example.test",
        ] {
            chat.messages
                .push(Message::plain(Role::Assistant, text.into(), None));
        }
        for fmt in ["md", "json", "html"] {
            let safe = crate::desk::export(&chat, fmt, true).unwrap();
            assert!(!safe.contains("private-marker"));
            assert!(safe.contains("[REDACTED]"));
            assert!(crate::desk::export(&chat, fmt, false)
                .unwrap()
                .contains("private-marker"));
        }
    }

    #[test]
    fn withholds_reordered_pairs_and_multirecord_key_bodies() {
        let mut chat = Chat::default();
        for text in [
            "before",
            "linked",
            "token=private-example",
            "-----BEGIN RSA PRIVATE KEY-----",
            "body",
            "-----END RSA PRIVATE KEY-----",
            "after",
        ] {
            chat.messages
                .push(Message::plain(Role::Assistant, text.into(), Some(7)));
        }
        chat.messages[1].detail = Some(Detail::Call {
            id: "a".into(),
            name: "Read".into(),
        });
        chat.messages[2].detail = Some(Detail::Result {
            id: "a".into(),
            error: false,
            blocks: vec![],
        });
        chat.messages.swap(1, 2);
        assert_eq!(chat.withhold_records(), 5);
        assert_eq!(chat.messages[0].text, "before");
        assert_eq!(chat.messages[6].text, "after");
        for m in &chat.messages[1..6] {
            assert!(m.detail.is_none() && m.text.contains("record withheld"));
            assert_eq!(m.ts, Some(7));
        }
    }

    #[test]
    fn one_hit_per_record_with_bounded_locations_and_no_values() {
        let mut chat = Chat::default();
        for _ in 0..60 {
            chat.messages.push(Message::plain(
                Role::User,
                "password=private-example token=private-other".into(),
                None,
            ));
        }
        let report = chat.privacy();
        assert_eq!(report.records, 60);
        assert_eq!(report.hits.len(), 32);
        assert_eq!(chat.withhold_records(), 60);
        assert_eq!(chat.privacy().records, 0);
        assert!(!serde_json::to_string(&report).unwrap().contains("private-"));
    }
}
