//! Find the largest complete call/result batch at each boundary without
//! moving messages or treating display text as an executable record.
use super::{valid_token, Chat, Detail};
use serde::Serialize;
use std::collections::HashMap;

#[derive(Clone, Copy, Debug, Eq, Ord, PartialEq, PartialOrd, Serialize)]
#[serde(rename_all = "snake_case")]
pub enum ToolReason {
    MissingId,
    MismatchedType,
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

#[derive(Clone, Copy, Debug, Eq, Ord, PartialEq, PartialOrd, Serialize)]
#[serde(rename_all = "snake_case")]
pub enum ToolIdChange {
    Reused,
    NonPortable,
}

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub(crate) enum Mode {
    Plain,
    Native,
    Remap(ToolIdChange, usize),
    Text(ToolReason),
}

impl Mode {
    pub(crate) fn is_native(self) -> bool {
        matches!(self, Self::Native | Self::Remap(..))
    }

    pub(crate) fn apply_id(self, detail: &mut Option<Detail>) {
        if let Self::Remap(_, number) = self {
            let Some(Detail::Call { id, .. } | Detail::Result { id, .. }) = detail else {
                unreachable!("only tool records can be remapped");
            };
            *id = portable_id(number);
        }
    }
}

fn portable_id(number: usize) -> String {
    format!("turnraft_call_{number}")
}

#[derive(Clone, Copy)]
struct Occurrence {
    index: usize,
    turn: usize,
    call: bool,
}

// Never guess which of two calls in one turn produced an output. An ID may
// restart only when every occurrence forms a complete pair in a distinct turn.
fn ambiguous(records: &[Occurrence]) -> Option<ToolReason> {
    use ToolReason::*;
    match records {
        [one] => Some(if one.call { MissingResult } else { MissingCall }),
        [a, b] if a.call == b.call => Some(DuplicateId),
        [a, _] if !a.call => Some(Reversed),
        [a, _] if a.turn == 0 => Some(OutsideTurn),
        [a, b] if a.turn != b.turn => Some(DifferentTurns),
        [_, _] => None,
        _ => {
            let mut previous = 0;
            for chunk in records.chunks(2) {
                let [a, b] = chunk else {
                    return Some(DuplicateId);
                };
                if !a.call || b.call || a.turn != b.turn || a.turn <= previous {
                    return Some(DuplicateId);
                }
                previous = a.turn;
            }
            None
        }
    }
}

fn call_issue(id: &str, message: &crate::Message, result: &crate::Message) -> Option<ToolReason> {
    // Accept common namespaced IDs as opaque keys. Never infer a link by
    // trimming, truncating, normalizing case or replacing punctuation.
    if id.len() > 256
        || (!valid_token(id) && !id.bytes().any(|c| c.is_ascii_alphanumeric()))
        || !id
            .bytes()
            .all(|c| c.is_ascii_alphanumeric() || b"_-.:/".contains(&c))
    {
        return Some(ToolReason::InvalidId);
    }
    let Some(Detail::Call { name, .. }) = &message.detail else {
        unreachable!()
    };
    use super::ToolOrigin::*;
    match (message.origin, result.origin) {
        (McpCall, McpResult) => {}
        (McpCall, _) | (_, McpResult) => return Some(ToolReason::MismatchedType),
        (HostedCall, HostedResult(_, names)) if names.contains(&name.as_str()) => {}
        (HostedCall, _) | (_, HostedResult(..)) => return Some(ToolReason::MismatchedType),
        _ => {}
    }
    if !valid_token(name) {
        return Some(ToolReason::InvalidName);
    }
    if !serde_json::from_str::<serde_json::Value>(&message.text).is_ok_and(|v| v.is_object()) {
        return Some(ToolReason::InvalidArguments);
    }
    None
}

impl Chat {
    pub(crate) fn tool_modes(&self) -> Vec<Mode> {
        let mut by_id = HashMap::<&str, Vec<Occurrence>>::new();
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
            if id.is_empty() {
                modes[index] = Mode::Text(ToolReason::MissingId);
                continue;
            }
            by_id
                .entry(id)
                .or_default()
                .push(Occurrence { index, turn, call });
        }
        let mut partners = vec![None; self.messages.len()];
        for (&id, records) in &by_id {
            if let Some(reason) = ambiguous(records) {
                for record in records {
                    modes[record.index] = Mode::Text(reason);
                }
                continue;
            }
            let (pairs, remainder) = records.as_chunks::<2>();
            debug_assert!(remainder.is_empty(), "ambiguous rejects unpaired records");
            for [call, result] in pairs {
                let (i, j) = (call.index, result.index);
                let issue = call_issue(id, &self.messages[i], &self.messages[j]);
                if issue.is_none() {
                    partners[j] = Some(i);
                }
                // The adjacency check below promotes only intact batches.
                modes[i] = Mode::Text(issue.unwrap_or(ToolReason::Interrupted));
                modes[j] = modes[i];
            }
        }
        self.promote_batches(&partners, &mut modes);

        // Allocate in stream order, reserving even IDs that occur later or
        // remain as history. Never put source IDs in diagnostics or derive
        // replacement strings from them.
        let mut number = 0;
        for (j, partner) in partners.into_iter().enumerate() {
            let Some(i) = partner else { continue };
            if modes[j] != Mode::Native {
                continue;
            }
            let Some(Detail::Result { id, .. }) = &self.messages[j].detail else {
                unreachable!()
            };
            let reason = if !valid_token(id) {
                ToolIdChange::NonPortable
            } else if by_id[id.as_str()][0].index != i {
                ToolIdChange::Reused
            } else {
                continue;
            };
            loop {
                number += 1;
                if !by_id.contains_key(portable_id(number).as_str()) {
                    break;
                }
            }
            modes[i] = Mode::Remap(reason, number);
            modes[j] = modes[i];
        }
        modes
    }

    fn promote_batches(&self, partners: &[Option<usize>], modes: &mut [Mode]) {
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
                for (offset, &partner) in partners[i..].iter().take(i - first).enumerate() {
                    let Some(partner) = partner else { break };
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
    fn reuse_requires_one_ordered_pair_per_distinct_turn() {
        let modes = |order: &str| {
            let chat = Chat {
                messages: order.bytes().map(message).collect(),
                ..Chat::default()
            };
            chat.tool_modes()
                .into_iter()
                .filter(|&m| m != Mode::Plain)
                .collect::<Vec<_>>()
        };
        let first = Mode::Native;
        let second = Mode::Remap(ToolIdChange::Reused, 1);
        let third = Mode::Remap(ToolIdChange::Reused, 2);
        assert_eq!(
            modes("?Aa?Aa?Aa"),
            [first, first, second, second, third, third]
        );
        for order in [
            "?AaAa", "Aa?Aa", "?Aa?aA", "?Aa?A", "?AA?aa", "?Aa?A?a", "?Aa?AaAa",
        ] {
            assert!(
                modes(order)
                    .iter()
                    .all(|&m| m == Mode::Text(ToolReason::DuplicateId)),
                "{order}"
            );
        }
        let cut = Mode::Text(ToolReason::Interrupted);
        assert_eq!(
            modes("?Aa?A.a?Aa"),
            [first, first, cut, cut, second, second]
        );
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
