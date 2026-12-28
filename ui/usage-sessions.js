"use strict";

// Keep the Rust price selected for each request. Never apply a price tier
// to an already aggregated day, model or session.
const measures = ["input", "output", "read", "write", "other"];
function aggregate(rows, key) {
  const groups = new Map();
  for (const r of rows) {
    const id = r[key] || "";
    const g = groups.get(id) || {
      total: 0,
      input: 0,
      output: 0,
      read: 0,
      write: 0,
      other: 0,
      cost_usd: 0,
      unpriced_tokens: 0,
    };
    g.cost_usd += Math.round((r.cost_usd ?? 0) * 1e9);
    g.unpriced_tokens += r.unpriced_tokens || 0;
    for (const field of measures) g[field] += r[field] || 0;
    g.total += r.total;
    groups.set(id, g);
  }
  for (const g of groups.values()) {
    g.cost_usd = g.total === g.unpriced_tokens ? null : g.cost_usd / 1e9;
  }
  return groups;
}

function usageMatches(row, focus) {
  if (!focus) return true;
  if (Array.isArray(focus)) return focus.every((filter) => usageMatches(row, filter));
  if (focus.key === "month") return row.day.slice(0, 7) === focus.value;
  return row[focus.key] === focus.value;
}

function rankSessions(rows, order) {
  const totals = aggregate(rows, "session");
  const items = new Map();
  for (const row of rows) {
    const key = row.session || "";
    if (!items.has(key)) {
      items.set(key, {
        key,
        data: totals.get(key),
        sources: new Set(),
        models: new Set(),
        projects: new Set(),
        app: row.app,
        rows: [],
      });
    }
    const item = items.get(key);
    item.sources.add(row.source || "standard");
    item.models.add(row.model);
    item.projects.add(row.project);
    item.rows.push(row);
  }
  return [...items.values()].sort(
    (a, b) =>
      (b.data[order] ?? -1) - (a.data[order] ?? -1) ||
      b.data.total - a.data.total ||
      a.key.localeCompare(b.key),
  );
}

function usageName(key, value) {
  if (key === "app") return names[value] || value;
  if (key === "source") {
    if (value === "archived") return txt("Codex 归档", "Codex archive");
    if (value === "subagent") return txt("子 Agent", "Subagent");
    return txt("常规日志", "Standard logs");
  }
  if (key === "project") return value ? basename(value) : t("unknown");
  return value || t(key === "provider" ? "unknownProvider" : "unknownModel");
}

function drillUsage(key, value) {
  const filters = (usageFilter.focus || []).filter((item) => item.key !== key);
  usageFilter.focus = [...filters, { key, value, previous: usageFilter.by }];
  usageFilter.by = "session";
  showUsage();
  area().scrollTop = 0;
  area().querySelector(".usage-scope:last-child")?.focus({ preventScroll: true });
}

function scopeButton(focus) {
  const label = usageName(focus.key, focus.value);
  const back = action("", "usage-scope", () => {
    usageFilter.by = focus.previous;
    usageFilter.focus = usageFilter.focus.filter((item) => item !== focus);
    showUsage();
    area().querySelector(".breakdown [aria-pressed=true]")?.focus();
  });
  back.dataset.key = focus.key;
  back.title = txt("清除筛选", "Clear filter") + " · " + (focus.value || label);
  back.setAttribute("aria-label", back.title);
  back.append(el("span", "", label), icon("dismissImage"));
  return back;
}

function usageDetail(item) {
  const body = el("div", "usage-detail");
  const fields = el("dl");
  const counts = item.data;
  for (const key of measures) {
    if (key === "other" && !counts.other) continue;
    const pair = el("div");
    const label = el("dt", "", t(measureLabels[key]));
    label.prepend(el("i", key));
    pair.append(label, el("dd", "", number(counts[key])));
    fields.append(pair);
  }
  body.append(fields);
  for (const [field, entries] of [
    ["source", item.sources],
    ["model", item.models],
  ]) {
    if (entries.size < 2) continue;
    for (const [value, sum] of aggregate(item.rows, field)) {
      const row = el("div", "usage-" + field);
      row.append(
        el("span", "", usageName(field, value)),
        number(sum.total),
        el("strong", "", money(sum) + (sum.unpriced_tokens && sum.cost_usd != null ? " *" : "")),
      );
      body.append(row);
    }
  }
  return body;
}

function sessionUsage(rows) {
  const section = el("section", "usage-chats");
  const catalog = new Map(state.catalog.map((row) => [row.key, row]));
  function draw() {
    const sessions = rankSessions(rows, usageFilter.order);
    const bar = el("div", "usage-sort");
    bar.append(
      el(
        "strong",
        "",
        zh
          ? number(sessions.length) + " 条会话"
          : number(sessions.length) + (sessions.length === 1 ? " chat" : " chats"),
      ),
    );
    const options = [
      ["total", txt("Token", "Tokens")],
      ["cost_usd", t("cost")],
      ["unpriced_tokens", t("unpriced")],
    ];
    for (const [key, title] of options) {
      const control = choice(title, usageFilter.order === key, () => {
        usageFilter.order = key;
        draw();
        section.querySelector("[aria-pressed=true]").focus({ preventScroll: true });
      });
      control.title = txt("从高到低排序", "Sort highest first") + " · " + title;
      if (key === usageFilter.order) control.append(" ↓");
      bar.append(control);
    }
    section.replaceChildren(bar);
    const entries = [];
    let shown = 0;
    const more = action("", "secondary usage-more", () => {
      const first = showPage();
      (first.querySelector("button") || first).focus();
    });
    function showPage() {
      const end = Math.min(shown + 50, sessions.length);
      let first;
      more.remove();
      for (; shown < end; shown++) {
        const item = sessions[shown];
        const { key, app, projects, models, data, sources } = item;
        const row = catalog.get(key);
        const archived = sources.size === 1 && sources.has("archived");
        const child = sources.has("subagent");
        // A refresh of usage can see a native archive before the project tree does.
        const available = !archived && row && row.app === app && projects.has(row.project);
        const title = available
          ? metadata.get(key)?.title || row.title || t("untitled")
          : key || t("unknown");
        const line = el("div", "usage-chat");
        first ||= line;
        const info = el("div", "usage-info");
        const index = entries.length;
        const open = available
          ? action(title, "usage-open", () => searchResults.usage(entries, index))
          : el("strong", "usage-missing", title);
        open.title = [title, ...projects, ...models, key].join("\n");
        if (available) {
          const label =
            child && app === "claude" && sources.size === 1
              ? txt("打开主会话", "Open parent chat")
              : txt("打开会话", "Open chat");
          open.setAttribute("aria-label", label + " · " + title);
          entries.push({ button: open, hit: { row } });
        } else {
          line.tabIndex = -1;
        }
        const model = [...models].map((name) => name || t("unknownModel")).join(" / ");
        const detail = [names[app] || app, ...[...projects].map(basename), model];
        if (archived) detail[0] = usageName("source", "archived");
        else if (!available) detail.unshift(txt("未在项目列表中", "Not listed"));
        if (child) {
          detail.unshift(
            sources.size > 1
              ? txt("含子 Agent", "Includes subagents")
              : usageName("source", "subagent"),
          );
        }
        info.append(open, el("small", "", detail.join(" · ")));
        const toggle = action("", "usage-expand", () => {
          const detail = line.querySelector(".usage-detail");
          if (detail) detail.remove();
          else line.append(usageDetail(item));
          toggle.setAttribute("aria-expanded", String(!detail));
        });
        toggle.setAttribute("aria-expanded", "false");
        toggle.title = txt("用量明细", "Usage details") + " · " + title;
        const counts = el("span", "usage-amount");
        counts.append(
          el("strong", "", number(data.total) + (zh || data.total === 1 ? " Token" : " tokens")),
        );
        const strip = el("span", "usage-strip");
        for (const k of measures) {
          if (!data[k]) continue;
          const part = el("i", k);
          part.style.flexGrow = data[k];
          strip.append(part);
        }
        counts.append(strip);
        const price = el("span", "usage-amount usage-price");
        price.append(el("strong", "", money(data)));
        if (data.unpriced_tokens && data.cost_usd != null) {
          price.append(el("small", "unpriced", number(data.unpriced_tokens) + " " + t("unpriced")));
        }
        if (data.cost_usd == null) price.classList.add("unpriced");
        toggle.append(counts, price, icon("chevron"));
        line.append(icon(app), info, toggle);
        section.append(line);
      }
      if (end < sessions.length) {
        more.textContent =
          txt("加载更多会话", "Load more chats") + " · " + number(sessions.length - end);
        section.append(more);
      }
      return first;
    }
    showPage();
  }
  draw();
  return section;
}

if (typeof module !== "undefined") module.exports = { aggregate, rankSessions, usageMatches };
