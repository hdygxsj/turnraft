"use strict";

let usageMode = "tokens";
const activityFilter = {
  app: "",
  project: null,
  weeks: 26,
  history: "exclude",
  name: "",
  day: "",
  detail: "",
  search: "",
};

function openActivity(kind, name = "", alias = "") {
  if (state.busy) return;
  usageMode = kind;
  Object.assign(activityFilter, {
    app: "",
    project: null,
    name,
    alias,
    day: "",
    detail: "",
    search: "",
    weeks: name ? 0 : 26,
    history: "exclude",
  });
  setTool("usage");
  refreshPage();
}

function usageTabs() {
  const bar = el("div", "segments usage-tabs");
  for (const [key, title] of [
    ["tokens", "Token"],
    ["skill", "Skill"],
    ["mcp", "MCP"],
  ]) {
    bar.append(
      choice(title, usageMode === key, () => {
        if (key === usageMode) return;
        if (
          usageMode !== "tokens" &&
          key !== "tokens" &&
          activityReport &&
          document.querySelector(".heat-names")
        ) {
          usageMode = key;
          Object.assign(activityFilter, {
            name: "",
            alias: "",
            detail: "",
            day: "",
            search: "",
          });
          showActivity(activityReport);
        } else openActivity(key);
      }),
    );
  }
  return bar;
}

// Construct dates in local calendar days, including across DST boundaries.
function shiftDay(date, offset) {
  return new Date(
    date.getFullYear(),
    date.getMonth(),
    date.getDate() + offset,
    12,
  );
}
function activitySummary(sessions, kind, f, now, dayKey) {
  const end = dayKey(now);
  const start = f.weeks ? dayKey(shiftDay(now, 1 - f.weeks * 7)) : "";
  const counts = new Map(),
    days = new Map(),
    details = new Map(),
    rows = [];
  const history = { exclude: 0, only: 0, all: 0 };
  let count = 0,
    unknown = 0;
  const inc = (map, id) => map.set(id, (map.get(id) || 0) + 1);
  for (const { row, hits, version, unverified_copy } of sessions) {
    if (
      (f.app && row.app !== f.app) ||
      (f.project !== null && row.project !== f.project)
    )
      continue;
    const active = [];
    for (const hit of hits) {
      if (hit.kind !== kind) continue;
      const date = hit.ts == null ? null : new Date(hit.ts);
      const day =
        date && date.getFullYear() >= 1970 && date.getFullYear() <= 9999
          ? dayKey(date)
          : "";
      if (f.weeks && (!day || day < start || day > end)) continue;
      const detail = hit.tool || hit.evidence;
      const scope = hit.copied ? "only" : "exclude";
      const matchDetail = !f.detail || detail === f.detail;
      if (matchDetail && (!f.name || f.name === hit.name)) {
        history[scope]++;
        history.all++;
      }
      if (f.history !== "all" && (f.history || "exclude") !== scope) continue;
      if (matchDetail) inc(counts, hit.name);
      if (f.name && f.name !== hit.name) continue;
      inc(details, detail);
      if (f.detail && detail !== f.detail) continue;
      if (day) inc(days, day);
      else unknown++;
      count++;
      if (!f.day || day === f.day) active.push(hit);
    }
    if (active.length) rows.push({ row, hits: active, version, unverified_copy });
  }
  rows.sort((a, b) => (b.hits[0].ts ?? 0) - (a.hits[0].ts ?? 0));
  return { counts, days, details, rows, count, unknown, start, end, history };
}

function heatLevel(n, max) {
  return n ? Math.ceil((4 * Math.log1p(n)) / Math.log1p(max)) : 0;
}
let activityReport;
function showActivity(data) {
  activityReport = data;
  const f = activityFilter,
    skill = usageMode === "skill",
    now = new Date();
  const all = txt(
    skill ? "全部技能" : "全部服务",
    skill ? "All skills" : "All servers",
  );
  const quantity = (n) =>
    zh
      ? number(n) + (skill ? " 次命中" : " 次调用")
      : number(n) + (skill ? " hit" : " call") + (n === 1 ? "" : "s");
  const detailLabel = (id) =>
    skill
      ? {
          read: txt("读取 SKILL.md", "Read SKILL.md"),
          call: txt("显式调用", "Explicit call"),
          load: txt("加载技能", "Skill loaded"),
        }[id]
      : id;
  const change = (patch) => {
    Object.assign(f, { day: "" }, patch);
    showActivity(data);
  };
  let summary = activitySummary(data.sessions, usageMode, f, now, localDay);
  if (f.alias && !summary.counts.has(f.name) && summary.counts.has(f.alias)) {
    f.name = f.alias;
    summary = activitySummary(data.sessions, usageMode, f, now, localDay);
  }
  f.alias = "";
  if (f.day && !summary.days.has(f.day)) {
    f.day = "";
    summary = activitySummary(data.sessions, usageMode, f, now, localDay);
  }
  // Keep the selected tool across history changes, even when its only
  // records are in a verified copy.
  if (f.detail && !summary.details.has(f.detail)) summary.details.set(f.detail, 0);
  const { days, counts, details, rows, count, unknown } = summary;
  const ranked = (map) =>
    [...map].sort(([a, x], [b, y]) => y - x || a.localeCompare(b));
  const sidePanel = side(),
    workspace = area();
  const search = input(
    skill
      ? txt("搜索技能", "Search skills")
      : txt("搜索服务", "Search servers"),
    f.search,
    "search",
  );
  search.id = "usage-search";
  const filter = el("label", "search"),
    list = el("div", "heat-names");
  filter.append(icon("find"), search);
  const renderNames = () => {
    list.replaceChildren();
    const add = (name, n) => {
      const b = choice("", f.name === name, () => change({ name }));
      b.title = name || all;
      b.append(el("span", "", b.title), el("small", "", number(n)));
      list.append(b);
    };
    add(
      "",
      [...counts.values()].reduce((x, y) => x + y, 0),
    );
    if (f.name && !counts.has(f.name)) add(f.name, 0);
    for (const [key, n] of ranked(counts))
      if (key.toLowerCase().includes(f.search.trim().toLowerCase()))
        add(key, n);
  };
  search.oninput = () => {
    f.search = search.value;
    renderNames();
  };
  renderNames();
  const scroll = sidePanel.scrollTop;
  sidePanel.replaceChildren(usageTabs(), filter, list);
  if (data.unreadable)
    sidePanel.append(el("p", "problem", data.unreadable + t("unreadable")));
  sidePanel.scrollTop = scroll;

  const period = el("div", "segments");
  for (const weeks of [13, 26, 52, 0]) {
    period.append(
      choice(
        weeks ? txt(weeks + " 周", weeks + "w") : t("allTime"),
        weeks === f.weeks,
        () => change({ weeks, detail: "" }),
      ),
    );
  }
  const help = action("?", "heat-help", () => {
    const x = sheet(txt("如何统计", "How hits are counted"));
    for (const text of [
      txt(
        "Skill 统计显式调用、客户端加载和读取 SKILL.md 的记录。读取只能说明访问过说明文件。可用筛选器单独查看显式调用。",
        "Skill hits include explicit calls, client loads and SKILL.md reads. A read only indicates access. Filter to explicit calls for a stricter count.",
      ),
      txt(
        "MCP 按服务和工具统计调用尝试，包含失败请求。同一轮内按调用 ID 去重，聊天正文和工具返回值不计入。",
        "MCP counts attempted calls including failures, grouped by server and tool. Repeated events with the same call ID count once per turn. Mentions and tool results are ignored.",
      ),
      txt(
        "默认排除经核实的副本历史，续聊新增的调用仍计入。没有复制记录或原有内容已变化时，保留全部命中。Cursor 缺少调用时间时按用户回合时间归类（≈）。未记录时间的命中只计入「全部」，不填入日历。",
        "Verified copied history is excluded by default. Later calls count. Missing receipts or changes to the copied records keep all hits in the count. Cursor may use turn times (≈). Undated hits appear in All time only, outside the calendar.",
      ),
    ])
      x.body.append(el("p", "", text));
  });
  help.setAttribute("aria-label", txt("统计说明", "Counting rules"));
  const title = heading(
    (skill ? "Skill" : "MCP") + txt(" 热力图", " heatmap"),
    group(period, help),
  );
  const unique = (items) => [...new Set(items)].sort();
  const apps = unique(data.sessions.map((s) => s.row.app));
  const projects = unique(
    data.sessions
      .filter((s) => !f.app || f.app === s.row.app)
      .map((s) => s.row.project),
  );
  const menu = (id, symbol, options, value, fn) => {
    const field = picker(options, value, fn, {
      id: "heat-" + id,
      label: options[0][1],
      symbol,
      display: id === "project" && f.project ? basename : null,
    });
    field.classList.add("heat-filter");
    field.classList.toggle("selected", !!field.value);
    return field;
  };
  const controls = group(
    menu(
      "agent",
      brandFiles[f.app] ? f.app : "agents",
      [["", t("agents")], ...apps.map((a) => [a, names[a] || a])],
      f.app,
      (app) => change({ app, project: null, detail: "" }),
    ),
    menu(
      "project",
      "folder",
      [
        ["", t("all")],
        ...projects.map((p, i) => [String(i), p || t("unknown")]),
      ],
      f.project === null ? "" : String(projects.indexOf(f.project)),
      (v) => change({ project: v === "" ? null : projects[+v], detail: "" }),
    ),
    menu(
      "detail",
      skill ? "skills" : "mcp",
      [
        [
          "",
          txt(
            skill ? "全部命中方式" : "全部工具",
            skill ? "All evidence" : "All tools",
          ),
        ],
        ...ranked(details).map(([id, n]) => [
          id,
          detailLabel(id) + " · " + number(n),
        ]),
      ],
      f.detail,
      (detail) => change({ detail }),
    ),
  );
  controls.classList.add("heat-filters");
  const metrics = el("div", "heat-metrics");
  const subject = el("strong", "", f.name || all);
  subject.title = subject.textContent;
  metrics.append(
    subject,
    el("b", "", quantity(count)),
    el(
      "span",
      "",
      txt(
        days.size + " 天活跃",
        days.size + (days.size === 1 ? " active day" : " active days"),
      ),
    ),
  );
  workspace.replaceChildren(title, controls);
  if (summary.history.only || f.history !== "exclude") {
    const history = el("div", "segments heat-history");
    history.setAttribute("role", "group");
    history.setAttribute("aria-label", txt("统计范围", "History filter"));
    for (const [key, label] of [
      ["exclude", txt("排除副本历史", "Exclude copied")],
      ["only", txt("仅副本历史", "Copied only")],
      ["all", txt("全部记录", "All hits")],
    ]) {
      const pick = choice(label, key === f.history, () => {
        if (key === f.history) return;
        change({ history: key });
        $("heat-" + key)?.focus({ preventScroll: true });
      });
      pick.id = "heat-" + key;
      pick.append(el("span", "", number(summary.history[key])));
      history.append(pick);
    }
    workspace.append(history);
  }
  if (data.history_unavailable || data.unverified_copies) {
    const warning = el("p", "heat-warning", data.history_unavailable
      ? txt("无法读取复制记录，所有命中均按未核实处理。", "Copy history is unavailable. No hits could be verified as copied.")
      : txt(data.unverified_copies + " 条会话的副本历史无法核实，仍计入常规统计。",
            "Could not verify copied history in " + data.unverified_copies +
            (data.unverified_copies === 1 ? " chat." : " chats.") + " These hits remain in the default count."));
    warning.setAttribute("role", "status");
    workspace.append(warning);
  }
  workspace.append(metrics);
  workspace.scrollTop = 0;
  if (!count) {
    workspace.append(
      el("p", "blank", txt("当前筛选范围内没有记录", "No matching activity")),
    );
    if (f.name || f.app || f.project !== null || f.detail || f.weeks || f.history !== "all")
      workspace.append(
        button(txt("查看全部", "Show all"), () =>
          change({
            name: "",
            app: "",
            project: null,
            detail: "",
            weeks: 0,
            history: "all",
            search: "",
          }),
        ),
      );
    return;
  }
  if (days.size)
    workspace.append(
      heatCalendar(
        summary,
        f.day,
        (day) => change({ day: f.day === day ? "" : day }),
        quantity,
      ),
    );
  const bar = el("div", "heat-sessions");
  bar.append(
    el(
      "strong",
      "",
      txt(
        rows.length + " 条会话",
        rows.length + (rows.length === 1 ? " chat" : " chats"),
      ),
    ),
  );
  if (f.day)
    bar.append(
      action(
        f.day + " · " + quantity(days.get(f.day)) + "  ×",
        "heat-clear",
        () => change({}),
      ),
    );
  if (unknown)
    bar.append(
      el("small", "", txt(unknown + " 次无日期", unknown + " undated")),
    );
  workspace.append(bar);

  const entries = [];
  for (const { row: r, hits, version, unverified_copy } of rows) {
    const item = el("details", "heat-chat"),
      line = el("summary"),
      desc = el("div");
    const first = entries.length;
    const open = (index) => searchResults.activity(entries, index, f.name || (skill ? "Skill" : "MCP"));
    const copied = hits.filter((h) => h.copied).length;
    const latest = hits[0];
    const name = metadata.get(r.key)?.title || r.title || t("untitled");
    desc.append(
      el("strong", "", name),
      el(
        "small",
        "",
        [
          names[r.app] || r.app,
          basename(r.project),
          latest.ts == null
            ? txt("无日期", "Undated")
            : (latest.turn_time ? "≈ " : "") +
              date(latest.ts) +
              " " +
              clock(latest.ts),
          unverified_copy ? txt("副本未核实", "Copy unverified")
            : copied ? txt(copied + " 次来自副本历史", copied + " copied") : "",
        ].filter(Boolean).join(" · "),
      ),
    );
    desc.title = name + "\n" + r.project;
    const jump = action("", "heat-jump", (e) => {
      e.preventDefault();
      open(first);
    });
    jump.title = txt("打开会话", "Open chat");
    jump.setAttribute("aria-label", jump.title + " · " + name);
    jump.append(icon("right"));
    line.append(icon(r.app), desc, el("span", "", quantity(hits.length)), jump);
    item.append(line);
    // Keep hit rows lazy. Reader navigation can move into a collapsed chat.
    for (const hit of hits) {
      entries.push({ button: jump, hit: { row: r, index: hit.index, version } });
    }
    item.ontoggle = () => {
      if (!item.open || item.children.length > 1) return;
      for (const [offset, h] of hits.entries()) {
        const link = action("", "heat-hit", () => open(first + offset));
        entries[first + offset].link = link;
        link.title =
          h.index == null
            ? txt("打开会话", "Open chat")
            : txt("定位到工具调用", "Jump to tool call");
        link.append(
          el(
            "time",
            "",
            h.ts == null
              ? "—"
              : (h.turn_time ? "≈ " : "") + date(h.ts) + " " + clock(h.ts),
          ),
          el("span", "", h.name),
          el("small", "", (h.copied ? txt("副本历史 · ", "Copied · ") : "") +
            detailLabel(h.tool || h.evidence)),
          icon("right"),
        );
        item.append(link);
      }
    };
    workspace.append(item);
  }
}

function heatCalendar({ days, start, end }, selected, choose, quantity) {
  const wrap = el("section", "heat-chart"),
    viewport = el("div", "heat-scroll"),
    grid = el("div", "heat-grid");
  const ordered = [...days.keys()].sort();
  const until = start ? end : ordered.at(-1);
  const last = new Date(until + "T12:00:00");
  const from = start || [ordered[0], localDay(shiftDay(last, -90))].sort()[0];
  const first = new Date(from + "T12:00:00");
  const monday = shiftDay(first, -((first.getDay() + 6) % 7));
  const max = Math.max(...days.values());
  const labels = el("div", "heat-week");
  for (const key of [
    "",
    txt("一", "Mon"),
    "",
    txt("三", "Wed"),
    "",
    txt("五", "Fri"),
    "",
    txt("日", "Sun"),
  ])
    labels.append(el("small", "", key));
  grid.append(labels);
  const info = el("span", "", ""),
    legend = el("div", "heat-legend");
  const hint = () =>
    (info.textContent = (viewport.dataset.start || from) + " – " + until);
  hint();
  legend.append(info, txt("少", "Less"));
  for (let level = 0; level <= 4; level++) {
    const box = el("i", "heat-box");
    box.dataset.level = level;
    legend.append(box);
  }
  legend.append(txt("多", "More"));
  let lastLabel = -10;
  // Bound the rendered columns even when the source clock is corrupt.
  const lastWeek = Math.floor((last - monday + 3600000) / 604800000);
  for (let week = Math.max(0, lastWeek - 519); week <= lastWeek; week++) {
    const startDate = shiftDay(monday, week * 7);
    if (week > 0 && grid.childElementCount === 1) {
      viewport.dataset.start = localDay(startDate);
      hint();
    }
    const col = el("div", "heat-week");
    const dateLabel = shiftDay(startDate, 6);
    const label =
      (week === 0 && dateLabel.getDate() < 17) ||
      (dateLabel.getDate() <= 7 && week - lastLabel >= 3);
    col.append(
      el(
        "small",
        "",
        label
          ? fmt(dateLabel, {
              month: "short",
              ...(!dateLabel.getMonth() && { year: "2-digit" }),
            })
          : "",
      ),
    );
    if (label) lastLabel = week;
    for (let n = 0; n < 7; n++) {
      const day = localDay(shiftDay(startDate, n));
      if (day < from || day > until) {
        col.append(el("i"));
        continue;
      }
      const amount = days.get(day) || 0;
      const box = amount
        ? action("", "heat-box", () => choose(day))
        : el("i", "heat-box");
      box.dataset.level = heatLevel(amount, max);
      box.title = day + " · " + quantity(amount);
      box.onmouseenter = box.onfocus = () => (info.textContent = box.title);
      box.onmouseleave = box.onblur = hint;
      if (amount) {
        box.dataset.day = day;
        box.setAttribute("aria-label", box.title);
        box.setAttribute("aria-pressed", String(day === selected));
      }
      col.append(box);
    }
    grid.append(col);
  }
  viewport.append(grid);
  wrap.append(viewport, legend);
  requestAnimationFrame(() => {
    const current = grid.querySelector('[aria-pressed="true"]');
    viewport.scrollLeft = current
      ? current.parentElement.offsetLeft - viewport.clientWidth / 2
      : viewport.scrollWidth;
  });
  return wrap;
}
if (typeof module !== "undefined")
  module.exports = { activitySummary, shiftDay, heatLevel };
