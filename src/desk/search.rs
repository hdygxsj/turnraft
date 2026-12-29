//! Stateless full-text search. Keep only one result page and never persist an index.
use super::*;
use serde::Deserialize;
use std::collections::BTreeMap;

#[derive(Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Serialize, Deserialize, clap::ValueEnum)]
#[serde(rename_all = "lowercase")]
pub enum SearchKind {
    User,
    Assistant,
    Call,
    Result,
    Summary,
    Attachment,
}

impl SearchKind {
    fn of(m: &Message) -> Self {
        match m.detail {
            Some(Detail::Call { .. }) => Self::Call,
            Some(Detail::Result { .. }) => Self::Result,
            Some(Detail::Summary) => Self::Summary,
            Some(Detail::Attachment | Detail::Image { .. }) => Self::Attachment,
            None if m.role == Role::User => Self::User,
            None => Self::Assistant,
        }
    }
}

#[derive(Deserialize)]
#[serde(default)]
pub struct SearchPage {
    pub kind: Option<SearchKind>,
    pub page: usize,
    pub page_size: usize,
    pub snapshot: Option<String>,
}

impl Default for SearchPage {
    fn default() -> Self {
        Self {
            kind: None,
            page: 1,
            page_size: 500,
            snapshot: None,
        }
    }
}

fn excerpt(
    row: &Summary,
    index: usize,
    kind: SearchKind,
    found: regex::Match<'_>,
    text: &str,
    in_id: bool,
) -> Value {
    let start = text[..found.start()]
        .char_indices()
        .rev()
        .nth(39)
        .map_or(0, |(i, _)| i);
    let end = text[found.end()..]
        .char_indices()
        .nth(120)
        .map_or(text.len(), |(i, _)| found.end() + i);
    json!({
        "row":row,"index":index,"kind":kind,"snippet":&text[start..end],
        "matched":found.as_str(),"tool":!matches!(kind, SearchKind::User | SearchKind::Assistant),
        "in_id":in_id, "offset_utf16":text[..found.start()].encode_utf16().count(),
        "has_more":end < text.len()
    })
}

// Commit a session's hits, counters and snapshot together, only after EOF.
// A late rollback or a broken final line must discard even earlier hits.
#[derive(Clone, Default)]
struct SessionMatches {
    index: usize,
    matched: usize,
    counts: BTreeMap<SearchKind, usize>,
    items: Vec<Value>,
    digest: Sha256,
}

impl SessionMatches {
    fn record(
        &mut self,
        m: &Message,
        row: &Summary,
        pattern: &regex::Regex,
        filter: Option<SearchKind>,
        window: &std::ops::Range<usize>,
    ) -> Result<()> {
        let index = self.index;
        self.index += 1;
        let call;
        let body = if let Some(Detail::Call { name, .. }) = &m.detail {
            call = format!("{name} {}", m.text);
            call.as_str()
        } else {
            m.text.as_str()
        };
        // One result per record. Body and tool name take priority over ID.
        let hit = pattern.find(body).map(|v| (body, v, false)).or_else(|| {
            let id = match &m.detail {
                Some(Detail::Call { id, .. } | Detail::Result { id, .. }) => id.as_str(),
                _ => return None,
            };
            pattern.find(id).map(|v| (id, v, true))
        });
        let Some((text, found, in_id)) = hit else {
            return Ok(());
        };
        let kind = SearchKind::of(m);
        *self.counts.entry(kind).or_default() += 1;
        if filter.is_some_and(|filter| kind != filter) {
            return Ok(());
        }
        if self.matched == 0 {
            serde_json::to_writer(&mut self.digest, row)?;
        }
        // Bind the complete ordered match set, including hits outside this
        // page. A changed search must never silently skip or repeat rows.
        serde_json::to_writer(&mut self.digest, &(index, kind, in_id, text.len()))?;
        self.digest.update(text.as_bytes());
        if window.contains(&self.matched) {
            self.items
                .push(excerpt(row, index, kind, found, text, in_id));
        }
        self.matched += 1;
        Ok(())
    }
}

impl Library {
    pub fn search(
        &self,
        query: &str,
        agent: Option<&str>,
        project: Option<&Path>,
    ) -> Result<Value> {
        self.search_page(query, agent, project, SearchPage::default())
    }

    pub fn search_page(
        &self,
        query: &str,
        agent: Option<&str>,
        project: Option<&Path>,
        page: SearchPage,
    ) -> Result<Value> {
        ensure!(
            agent.is_none_or(|name| self.has_agent(name)),
            "Unknown agent"
        );
        ensure!(
            project.is_none_or(Path::is_absolute),
            "Choose an absolute project folder"
        );
        ensure!(
            (1..=500).contains(&page.page_size),
            "Page size must be between 1 and 500"
        );
        let skip = page
            .page
            .checked_sub(1)
            .and_then(|n| n.checked_mul(page.page_size))
            .context("Invalid page number")?;
        let query = query.trim();
        ensure!(
            !query.is_empty() && query.len() <= 512,
            "Enter a search term (up to 512 bytes)"
        );
        // Matching the original text keeps offsets valid for Unicode case folding.
        let pattern = regex::RegexBuilder::new(&regex::escape(query))
            .case_insensitive(true)
            .build()?;
        let mut scan = Scan::new(self);
        let mut catalog = scan.catalog(agent);
        // Directory iteration order is not stable when two timestamps coincide.
        catalog
            .sessions
            .sort_unstable_by(|a, b| b.updated.cmp(&a.updated).then_with(|| a.key.cmp(&b.key)));
        let mut unreadable = catalog.unreadable;
        let mut counts = BTreeMap::<SearchKind, usize>::new();
        let mut items = vec![];
        let (mut total, mut chats) = (0usize, 0usize);
        let mut digest = Sha256::new();
        serde_json::to_writer(
            &mut digest,
            &(
                "search-v1",
                query,
                agent,
                project,
                page.kind,
                page.page_size,
            ),
        )?;
        for row in catalog.sessions {
            if project.is_some_and(|path| path != row.project) {
                continue;
            }
            let start = skip.saturating_sub(total);
            let window = start..start.saturating_add(page.page_size - items.len());
            let initial = SessionMatches {
                digest: digest.clone(),
                ..Default::default()
            };
            let Ok(found) = scan.search_messages(&row, initial, |state, m| {
                state.record(m, &row, &pattern, page.kind, &window)
            }) else {
                unreadable += 1;
                continue;
            };
            for (kind, count) in found.counts {
                *counts.entry(kind).or_default() += count;
            }
            chats += usize::from(found.matched > 0);
            total += found.matched;
            items.extend(found.items);
            digest = found.digest;
        }
        serde_json::to_writer(&mut digest, &(&counts, unreadable))?;
        let snapshot = format!("{:x}", digest.finalize());
        ensure!(
            page.snapshot.is_none_or(|v| v == snapshot),
            "Search results changed. Search again."
        );
        let pages = total.div_ceil(page.page_size).max(1);
        ensure!(page.page <= pages, "Page out of range");
        Ok(json!({
            "items": items, "unreadable": unreadable, "truncated": page.page < pages,
            "counts":counts,"total":total,"chats":chats,"kind":page.kind,
            "page":page.page,"pages":pages,"page_size":page.page_size,"snapshot":snapshot
        }))
    }
}
