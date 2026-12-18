//! Static standard text rates. Select the tier before combining requests.
use super::Tokens;
use chrono::{DateTime, Datelike, NaiveDate, Timelike, Utc};
use serde::{Deserialize, Serialize};
use std::{collections::BTreeMap, sync::LazyLock};

#[derive(Deserialize, Serialize)]
#[serde(deny_unknown_fields)]
pub(super) struct Catalog {
    as_of: String,
    unit: String,
    sources: BTreeMap<String, String>,
    groups: Vec<Group>,
}
#[derive(Deserialize, Serialize)]
#[serde(deny_unknown_fields)]
struct Group {
    provider: String,
    models: Vec<String>,
    source: Option<String>,
    standard: Rates,
    above: Option<u64>,
    long: Option<Rates>,
    peak: Option<Rates>,
}
#[derive(Deserialize, Serialize)]
#[serde(deny_unknown_fields)]
struct Rates {
    input: f64,
    output: f64,
    read: Option<f64>,
    write: Option<f64>,
    extended_write: Option<f64>,
}
pub(super) static BOOK: LazyLock<Catalog> = LazyLock::new(|| {
    serde_json::from_str(include_str!("../../pricing.json")).expect("invalid bundled pricing table")
});

fn lookup(model: &str) -> Option<&'static Group> {
    let lower = model.trim().to_ascii_lowercase();
    let (provider, mut id) = lower.rsplit_once('/').unwrap_or(("", &lower));
    id = id.strip_suffix("[1m]").unwrap_or(id);
    let find = |s: &str| {
        BOOK.groups.iter().find(|g| {
            (provider.is_empty()
                || provider.eq_ignore_ascii_case(&g.provider)
                || matches!(
                    provider,
                    "turnraft" | "openrouter" | "models" | "openai-codex"
                ))
                && g.models.iter().any(|m| m == s)
        })
    };
    if let Some(g) = find(id) {
        return Some(g);
    }
    // Only accept a terminal snapshot date. Similar names can have different prices.
    for (size, fmt) in [(11, "%Y-%m-%d"), (9, "%Y%m%d")] {
        if let Some((base, stamp)) = id.split_at_checked(id.len().saturating_sub(size)) {
            if stamp.len() == size
                && stamp
                    .strip_prefix('-')
                    .is_some_and(|s| NaiveDate::parse_from_str(s, fmt).is_ok())
            {
                return find(base);
            }
        }
    }
    None
}

#[derive(Default, Clone, Copy)]
pub(super) struct Cost {
    // A rate in USD per million multiplied by 1000 is nanodollars per token.
    nanos: u128,
    pub unpriced: u64,
}
impl Cost {
    pub fn usd(&self, total: u64) -> Option<f64> {
        (total > self.unpriced).then_some(self.nanos as f64 / 1_000_000_000.)
    }
    pub fn add(&mut self, x: Self) {
        self.nanos += x.nanos;
        self.unpriced += x.unpriced
    }
    fn charge(&mut self, n: u64, rate: Option<f64>) {
        if let Some(price) = rate {
            self.nanos += u128::from(n) * (price * 1000.).round() as u128
        } else {
            self.unpriced += n
        }
    }
}
pub(super) fn estimate(model: &str, t: Tokens, at: DateTime<Utc>) -> Cost {
    let Some(group) = lookup(model) else {
        return Cost {
            unpriced: t.total(),
            ..Cost::default()
        };
    };
    let prompt = t.input + t.read + t.write;
    let long = group.above.is_some_and(|limit| prompt > limit);
    // DeepSeek's weekday windows in UTC. Holiday exceptions are not modeled.
    let peak = at.weekday().number_from_monday() <= 5 && matches!(at.hour(),1..=3|6..=9);
    let rates = if long {
        group.long.as_ref()
    } else if peak {
        group.peak.as_ref()
    } else {
        None
    }
    .unwrap_or(&group.standard);
    let mut cost = Cost {
        unpriced: t.other,
        ..Cost::default()
    };
    cost.charge(t.input, Some(rates.input));
    cost.charge(t.output, Some(rates.output));
    cost.charge(t.read, rates.read);
    let extended = t.extended_write.min(t.write);
    cost.charge(t.write - extended, rates.write);
    cost.charge(extended, rates.extended_write);
    cost
}
#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn catalog_is_unambiguous_and_nanodollar_exact() {
        let mut names = std::collections::HashSet::new();
        for g in &BOOK.groups {
            assert!(BOOK.sources[&g.provider].starts_with("https://"));
            assert_eq!(g.long.is_some(), g.above.is_some());
            for name in &g.models {
                assert!(names.insert(name));
                assert!(lookup(name).is_some());
            }
            for r in [Some(&g.standard), g.long.as_ref(), g.peak.as_ref()]
                .into_iter()
                .flatten()
            {
                for n in [
                    Some(r.input),
                    Some(r.output),
                    r.read,
                    r.write,
                    r.extended_write,
                ]
                .into_iter()
                .flatten()
                {
                    assert!(n > 0. && (n * 1000. - (n * 1000.).round()).abs() < 1e-8);
                }
            }
        }
    }
    #[test]
    fn tiers_cache_and_partial_coverage() {
        let now = "2026-12-18T01:00:00Z".parse().unwrap();
        let mut t = Tokens {
            input: 270000,
            read: 2000,
            output: 1000,
            ..Default::default()
        };
        let short = estimate("openai/gpt-5.4-2026-03-05", t, now);
        assert_eq!(short.nanos, 690_500_000);
        t.read += 1;
        assert_eq!(estimate("gpt-5.4", t, now).nanos, 1_373_500_500);
        let c = Tokens {
            input: 1000,
            output: 500,
            write: 300,
            extended_write: 100,
            read: 500,
            other: 4,
        };
        let claude = estimate("claude-sonnet-4-5-20250929", c, now);
        assert_eq!(claude.nanos, 12_000_000);
        assert_eq!(claude.unpriced, 4);
        assert_eq!(estimate("gpt-5.4-custom", c, now).usd(c.total()), None);
        assert_eq!(estimate("gpt-5.4", c, now).unpriced, 304);
        let one = Tokens {
            input: 1,
            ..Default::default()
        };
        assert_eq!(estimate("deepseek-flash", one, now).nanos, 300);
        assert_eq!(
            estimate(
                "deepseek-flash",
                one,
                "2026-12-19T01:00:00Z".parse().unwrap()
            )
            .nanos,
            150
        );
    }
}
