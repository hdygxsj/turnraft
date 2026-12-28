//! Find the largest complete call/result batch at each boundary without
//! moving messages or treating display text as an executable record.
use super::{valid_token, Chat, Detail};
use serde::Serialize;
use std::collections::HashMap;

#[derive(Clone, Copy, Debug, Eq, Ord, PartialEq, PartialOrd, Serialize)]
#[serde(rename_all = "snake_case")]
pub enum ToolReason {
    MissingId,
    DuplicateId,
    MissingCall,
    MissingResult,
    InvalidId,
    InvalidName,
    InvalidArguments,
    Reversed,
    OutsideTurn,
    DifferentTurns,
    Interrupted,
}

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub(crate) enum Mode {
    Plain,
    Native,
    Text(ToolReason),
}

#[derive(Default)]
struct Pair {
    call: Option<(usize, usize)>,
    result: Option<(usize, usize)>,
    duplicate: bool,
}

impl Pair {
    fn reason(&self, id: &str, chat: &Chat) -> ToolReason {
        use ToolReason::*;
        if id.is_empty() {
            return MissingId;
        }
        let Some((i, turn)) = self.call else {
            return MissingCall;
        };
        let Some((j, other)) = self.result else {
            return MissingResult;
        };
        if i >= j {
            return Reversed;
        }
        if turn == 0 {
            return OutsideTurn;
        }
        if turn != other {
            return DifferentTurns;
        }
        if !valid_token(id) {
            return InvalidId;
        }
        let message = &chat.messages[i];
        let Some(Detail::Call { name, .. }) = &message.detail else {
            unreachable!()
        };
        if !valid_token(name) {
            return InvalidName;
        }
        if !serde_json::from_str::<serde_json::Value>(&message.text).is_ok_and(|v| v.is_object()) {
            return InvalidArguments;
        }
        // Eligible only if both records belong to a complete adjacent batch.
        Interrupted
    }
}

impl Chat {
    pub(crate) fn tool_modes(&self) -> Vec<Mode> {
        let mut pairs = HashMap::<&str, Pair>::new();
        let mut modes = vec![Mode::Plain; self.messages.len()];
        let mut turn = 0;
        for (index, message) in self.messages.iter().enumerate() {
            if message.user_text() {
                turn += 1;
            }
            let (id, call) = match &message.detail {
                Some(Detail::Call { id, .. }) => (id, true),
                Some(Detail::Result { id, .. }) => (id, false),
                _ => continue,
            };
            // If this ID occurs more than once on either side, none of
            // its records can be paired unambiguously.
            modes[index] = Mode::Text(if id.is_empty() {
                ToolReason::MissingId
            } else {
                ToolReason::DuplicateId
            });
            let pair = pairs.entry(id).or_default();
            let slot = if call {
                &mut pair.call
            } else {
                &mut pair.result
            };
            if slot.replace((index, turn)).is_some() {
                pair.duplicate = true;
            }
        }
        for (&id, pair) in &pairs {
            if pair.duplicate {
                continue;
            }
            let mode = Mode::Text(pair.reason(id, self));
            for (index, _) in pair.call.into_iter().chain(pair.result) {
                modes[index] = mode;
            }
        }

        // Every valid batch is a suffix of a call run followed by a prefix
        // of its result run. With unique IDs, k results match exactly the
        // last k calls iff their earliest partner is k places before the
        // boundary. Keep scanning for a larger match even after a small one.
        let mut first = 0;
        for (i, message) in self.messages.iter().enumerate() {
            if matches!(message.detail, Some(Detail::Call { .. })) {
                continue;
            }
            if first < i {
                let mut earliest = i;
                let mut best = 0;
                for (offset, result) in self.messages[i..].iter().take(i - first).enumerate() {
                    let Some(Detail::Result { id, .. }) = &result.detail else {
                        break;
                    };
                    if modes[i + offset] != Mode::Text(ToolReason::Interrupted) {
                        break;
                    }
                    let Some((partner, _)) = pairs[id.as_str()].call else {
                        break;
                    };
                    if partner < first {
                        break;
                    }
                    earliest = earliest.min(partner);
                    if i - earliest == offset + 1 {
                        best = offset + 1;
                    }
                }
                modes[i - best..i + best].fill(Mode::Native);
            }
            first = i + 1;
        }
        modes
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::{Message, Role};

    fn message(c: u8) -> Message {
        let id = (c.to_ascii_lowercase() as char).to_string();
        match c {
            b'?' => Message::plain(Role::User, "start".into(), None),
            b'.' => Message::plain(Role::Assistant, "note".into(), None),
            b'A'..=b'Z' => Message::record(
                Detail::Call {
                    id,
                    name: "Read".into(),
                },
                "{}".into(),
                None,
            ),
            _ => Message::record(
                Detail::Result {
                    id,
                    error: false,
                    blocks: vec![],
                },
                "ok".into(),
                None,
            ),
        }
    }

    #[test]
    fn all_three_pair_orders_agree_with_exact_set_matching() {
        fn check(order: &mut [u8], start: usize) {
            if start < order.len() {
                for i in start..order.len() {
                    order.swap(start, i);
                    check(order, start + 1);
                    order.swap(start, i);
                }
                return;
            }
            // Independent reference: enumerate every possible complete batch.
            let mut expected = vec![false; order.len()];
            for size in 1..=3 {
                for (i, window) in order.windows(2 * size).enumerate() {
                    let (calls, results) = window.split_at(size);
                    if calls.iter().all(|c| {
                        c.is_ascii_uppercase() && results.contains(&c.to_ascii_lowercase())
                    }) {
                        expected[i..i + size * 2].fill(true);
                    }
                }
            }
            let chat = Chat {
                messages: order.iter().copied().map(message).collect(),
                ..Chat::default()
            };
            let actual: Vec<_> = chat
                .tool_modes()
                .iter()
                .map(|&m| m == Mode::Native)
                .collect();
            assert_eq!(actual, expected, "{}", String::from_utf8_lossy(order));
        }
        let mut order = *b"?ABCabc.";
        check(&mut order, 1);
    }

    #[test]
    fn malformed_or_unmatched_records_explain_why_they_stay_text() {
        use ToolReason::*;
        for (order, reason) in [
            ("Aa", OutsideTurn),
            ("?aA", Reversed),
            ("?a", MissingCall),
            ("?A", MissingResult),
            ("?A?a", DifferentTurns),
            ("?A.a", Interrupted),
            ("?Aaa", DuplicateId),
            ("?AAa", DuplicateId),
            ("?Aa", InvalidId),
            ("?Aa", InvalidName),
            ("?Aa", InvalidArguments),
            ("?Aa", MissingId),
        ] {
            let mut chat = Chat {
                messages: order.bytes().map(message).collect(),
                ..Chat::default()
            };
            for m in &mut chat.messages {
                match &mut m.detail {
                    Some(Detail::Call { id, .. } | Detail::Result { id, .. })
                        if reason == MissingId =>
                    {
                        id.clear()
                    }
                    Some(Detail::Call { id, .. } | Detail::Result { id, .. })
                        if reason == InvalidId =>
                    {
                        id.push(' ')
                    }
                    Some(Detail::Call { name, .. }) if reason == InvalidName => name.push('/'),
                    Some(Detail::Call { .. }) if reason == InvalidArguments => m.text = "[]".into(),
                    _ => {}
                }
            }
            for (m, mode) in chat.messages.iter().zip(chat.tool_modes()) {
                assert_eq!(
                    mode,
                    if m.detail.is_some() {
                        Mode::Text(reason)
                    } else {
                        Mode::Plain
                    },
                    "{order}"
                );
            }
        }
    }
}
