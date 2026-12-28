//! Desktop stores keep each call and its result together in a single tool part.
//! Match by ID within one contiguous batch, retaining the original result order.
use super::*;
use std::{collections::HashMap, iter::Peekable, slice::Iter};

pub(super) struct Pair<'a> {
    pub id: &'a str,
    pub name: &'a str,
    pub input: Value,
    pub result: &'a Message,
    pub index: usize,
    pub error: bool,
}

pub(super) fn batch<'a>(
    first: &'a Message,
    iter: &mut Peekable<Iter<'a, Message>>,
) -> Result<Vec<Pair<'a>>> {
    let mut calls = vec![first];
    while let Some(call) = iter.next_if(|m| matches!(m.detail, Some(Detail::Call { .. }))) {
        calls.push(call);
    }
    let mut results = HashMap::with_capacity(calls.len());
    for index in 0..calls.len() {
        let result = iter.next().context("Missing tool result")?;
        let Some(Detail::Result { id, error, .. }) = &result.detail else {
            anyhow::bail!("Unexpected tool result");
        };
        ensure!(
            results.insert(id, (index, result, *error)).is_none(),
            "Duplicate tool result"
        );
    }
    calls
        .into_iter()
        .map(|call| {
            let Some(Detail::Call { id, name }) = &call.detail else {
                anyhow::bail!("Expected a tool call");
            };
            let (index, result, error) = results.remove(id).context("Unpaired tool call")?;
            Ok(Pair {
                id,
                name,
                input: serde_json::from_str(&call.text)?,
                result,
                index,
                error,
            })
        })
        .collect()
}

// Reject missing, duplicate, negative and out-of-range positions. Only the
// observed part count controls allocation, never a position supplied on disk.
pub(super) fn valid_order(positions: impl ExactSizeIterator<Item = Option<u64>>) -> bool {
    let mut seen = vec![false; positions.len()];
    for position in positions {
        let Some(slot) = position
            .and_then(|n| usize::try_from(n).ok())
            .and_then(|i| seen.get_mut(i))
        else {
            return false;
        };
        if std::mem::replace(slot, true) {
            return false;
        }
    }
    true
}
