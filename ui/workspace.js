"use strict";
const toolLabels = {
  cost: ["预估费用", "Est. cost"],
  prices: ["模型价表", "Model prices"],
  priceUnit: ["美元 / 百万 Token", "USD / 1M tokens"],
  unpriced: ["未计价", "Unpriced"],
  partial: ["已计价部分", "Priced only"],
  lookUp: ["查找模型", "Find a model"],
  tier: ["计价档", "Tier"],
  standard: ["标准", "Standard"],
  peak: ["高峰", "Peak"],
  offPeak: ["低峰", "Off-peak"],
  priceInfo: ["计价说明", "Pricing notes"],
  priceBasis: [
    "标准 API 文本价格。历史记录统一按此快照估算，不含订阅、折扣、工具和存储费。缺少缓存时长时采用短时写入价。",
    "Standard text API rates applied to all dates. Excludes subscriptions, discounts, tools and storage. Unspecified cache durations use short writes.",
  ],
  peakInfo: [
    "高峰按周一至周五 UTC 01–04 时和 06–10 时估算，未扣除中国法定节假日。",
    "Peak estimates use weekdays 01–04 and 06–10 UTC without Chinese holiday adjustments.",
  ],
  priceSource: ["价格来源", "Source"],
  usage: ["用量", "Usage"],
  api: ["API 配置", "API settings"],
  profileName: ["配置名称", "Profile name"],
  protocol: ["接口类型", "Protocol"],
  model: ["模型", "Model"],
  save: ["保存", "Save"],
  keyStorage: [
    "密钥和备份以明文保存在本机，仅当前用户可读。切换时会将密钥写入 Agent 配置。",
    "Keys and backups are stored locally as owner-only plaintext. Switching writes the key into the agent’s settings.",
  ],
  addProfile: ["添加供应商", "Add provider"],
  editProfile: ["编辑供应商", "Edit provider"],
  removeProfile: ["删除供应商", "Delete provider"],
  switch: ["切换", "Switch"],
  restore: ["恢复原配置", "Restore original"],
  active: ["使用中", "Active"],
  nativePath: ["配置文件", "Settings file"],
  noProfiles: ["尚未添加配置", "No saved profiles"],
  keepKey: ["留空沿用原密钥", "Leave blank to keep the existing key"],
  confirmSwitch: ["确认切换", "Confirm switch"],
  remove: ["删除", "Delete"],
  unknownProvider: ["未记录供应商","Unknown provider"],
  localBackup: ["本机备份", "Local backup"],
  switchWarning: [
    "密钥会写入此文件。新建或继续对话时，内容可能发送至此地址。重启客户端后请核对模型。",
    "Your key will be written to this file. New or resumed chats may send content to this endpoint. Restart the client and verify the model.",
  ],
  restoreWarning: [
    "将恢复首次切换前的文件内容。请重启客户端。",
    "Restore the file as it was before the first switch. Restart the client afterwards.",
  ],
  removeWarning: [
    "首次切换前没有此文件，恢复时会移除它。",
    "This file was created by the first switch and will be removed.",
  ],
  usageLogs: ["日志来源", "Log source"],
  usageAgent: ["Agent", "Agent"],
  usageSessions: ["会话", "Chats"],
  usageTitle: ["Token 用量", "Token usage"],
  today: ["今天", "Today"],
  week: ["近 7 天", "7 days"],
  month: ["近 30 天", "30 days"],
  allTime: ["全部", "All time"],
  totalTokens: ["合计", "Total"],
  input: ["输入", "Input"],
  output: ["输出", "Output"],
  read: ["缓存读取", "Cache read"],
  writeCache: ["缓存写入", "Cache write"],
  otherTokens: ["未细分", "Unclassified"],
  daily: ["日期", "Date"],
  project: ["项目", "Project"],
  noUsage: ["所选范围内没有 Token 记录", "No token records in this range"],
  loading: ["正在读取…", "Loading…"],
  refresh: ["刷新", "Refresh"],
  unknownModel: ["未知模型", "Unknown model"],
  rate: ["缓存命中率", "Cache hit rate"],
};
let toolPage = null,
  toolRequest = 0,
  apiApp = "codex",
  usageData = null;
const usageFilter = {
  app: "",
  project: null,
  range: 7,
  by: "model",
  focus: null,
  order: "total",
  search: "",
};
const protocols = {
  codex: ["openai-responses"],
  claude: ["anthropic", "bearer"],
  "qoder-cli": ["openai", "openai-responses", "anthropic"],
  opencode: ["openai", "openai-responses", "anthropic"],
};
const protocolNames = {
  openai: "OpenAI Chat",
  "openai-responses": "OpenAI Responses",
  anthropic: "Anthropic",
  bearer: "Bearer Token",
};
function action(text, cls, fn) {
  const b = el("button", cls, text);
  b.type = "button";
  b.onclick = fn;
  return b;
}
function choice(text, on, fn) {
  const b = action(text, "choice", fn);
  b.setAttribute("aria-pressed", String(on));
  return b;
}
function initWorkspace() {
  for (const name of ["usage", "api", "skills",...deskViews.map(v=>v[0])])
    $("view-" + name).onclick = () => {
      if (!state.busy && toolPage !== name) {
        if (searchResults.back(name)) return;
        setTool(name);
        refreshPage();
      }
    };
  for (const name of ["switcher", "editor"]) {
    const dialog = $(name);
    dialog.querySelector(".buttons [data-t=cancel]").onclick = () =>
      dialog.close();
    dialog.oncancel = (e) => {
      if (state.busy) e.preventDefault();
    };
  }
  $("editor").onclose = () => $("profile-form").reset();
}
function setTool(name) {
  if (name) {
    readerFind.close();
    searchResults.clear();
  }
  dismissItemMenu();
  closeMenu();
  toolPage = name;
  ++toolRequest;
  document.querySelector("aside").hidden = !!name;
  document.querySelector("main").hidden = !!name;
  $("workspace").hidden = !name;
  $("tool-side").hidden = !name || name === "find";
  renderViews();
  $("reload").title = t(name ? "refresh" : "reload");
  $("reload").setAttribute("aria-label", $("reload").title);
}
async function refreshPage() {
  if (state.busy) return;
  if (!toolPage) return scan(state.key);
  const request = ++toolRequest;
  $("reload").title = t("refresh");
  $("reload").setAttribute("aria-label", t("refresh"));
  const area = $("workspace");
  area.replaceChildren(el("p", "blank", t("loading")));
  $("tool-side").replaceChildren();
  if (toolPage === "api") apiMenu();
  try {
    if(deskViews.some(v=>v[0]===toolPage))return await renderDesk(request);
    if (toolPage === "skills") {
      const catalog = await invoke("skill_list",{project:skillScope});
      if (request !== toolRequest) return;
      if (pluginView.open) {
        const plugins = await desk({op:"plugins", action:"list"});
        if (request === toolRequest) showPlugins(catalog,plugins);
      } else showSkills(catalog);
      return;
    }
    if (toolPage === "usage") {
      $("tool-side").append(usageTabs());
      if (usageMode !== "tokens") {
        const activity = await desk({ op: "activity" });
        if (request === toolRequest) showActivity(activity);
        return;
      }
    }
    const data = toolPage === "usage"
      ? await invoke("usage", { bySession: true })
      : await invoke("profiles", { app: apiApp });
    if (request !== toolRequest) return;
    if (toolPage === "usage") {
      usageData = data;
      checkBudget(data);
      usageMenu();
      showUsage();
    } else showProfiles(data);
  } catch (e) {
    if (request === toolRequest)
      area.replaceChildren(el("p", "problem", String(e)));
  }
}
function agentChoice(app, on, fn) {
  const b = choice("", on, fn);
  b.append(icon(app || "agents"), app ? names[app] : t("agents"));
  return b;
}
function apiMenu() {
  for (const app of Object.keys(protocols))
    $("tool-side").append(
      agentChoice(app, app === apiApp, () => {
        apiApp = app;
        refreshPage();
      }),
    );
}
function heading(title, control) {
  const header = el("header", "tool-heading");
  header.append(el("h1", "", title), control);
  return header;
}
async function submitDialog(dialog, fn) {
  if (state.busy) return;
  const error = dialog.querySelector(".problem");
  const controls = dialog.querySelectorAll("button");
  error.textContent = "";
  state.busy = true;
  controls.forEach((b) => (b.disabled = true));
  try {
    await fn();
    dialog.close();
  } catch (e) {
    error.textContent = String(e);
    return;
  } finally {
    state.busy = false;
    controls.forEach((b) => (b.disabled = false));
  }
  refreshPage();
}
async function previewChange(data, p, operation = "change") {
  const deleting = operation === "delete";
  const recover = operation === "recover";
  const dialog = $("switcher"),
    apply = $("apply-change"),
    fields = $("change-fields"),
    warning = $("change-warning");
  dialog.querySelector(".problem").textContent = "";
  const label = t(recover ? "recoverApi" : deleting ? "removeProfile" : p ? "confirmSwitch" : "restore");
  $("switch-title").textContent = label + " · " + names[apiApp];
  apply.textContent = deleting ? t("remove") : label;
  apply.disabled = true;
  apply.onclick = null;
  fields.replaceChildren();
  $("history-impact").replaceChildren();
  $("switch-body").scrollTop = 0;
  warning.hidden = true;
  function detail(k, v) {
    fields.append(el("dt", "", k), el("dd", "", v));
  }
  function describe(p) {
    fields.replaceChildren();
    detail(t("profileName"), p.name);
    detail("Base URL", p.endpoint);
    detail(t("model"), p.model);
    detail(t("protocol"), protocolTitle(p.protocol));
    if (p.effort) detail(t("effort"), p.effort);
    for (const [name, id] of Object.entries(p.aliases || {})) detail(name, id);
    if (p.models?.length) detail(t("extra"), p.models.join(", "));
  }
  const args = { app: apiApp, id: p?.id || null };
  const openCodeSwitch = args.app === "opencode" && p && !deleting;
  const choice = $("switch-format");
  dialog.request = null;
  choice.replaceChildren();
  choice.hidden = true;
  if (p) describe(p);
  dialog.showModal();

  async function preview(format) {
    const request = Symbol();
    dialog.request = request;
    apply.disabled = true;
    apply.onclick = null;
    warning.hidden = true;
    dialog.querySelector(".problem").textContent = "";
    if (p) describe(p);
    const change = async (version) => {
      try {
        return await (recover
          ? invoke("restore_api", { app: args.app, version })
          : invoke("change_profile", { ...args, version, format }));
      } catch (error) {
        const message = String(error);
        if (/Settings changed|Settings path changed|Settings file is missing|No external changes|API settings were edited|Unable to verify API fields/.test(message))
          throw t("staleSettings");
        if (message.includes("OpenCode member is using"))
          throw txt("OpenCode 成员正在回复，完成后再切换配置。", "An OpenCode member is replying. Try switching when it finishes.");
        if (message.includes("Conflicting OpenCode formats"))
          throw txt("不同配置文件的 OpenCode 格式不一致。请核对 provider、providers 和 MCP。", "OpenCode formats conflict. Check provider, providers and MCP across settings files.");
        if (message.includes("A native turnraft provider"))
          throw txt("已有名为 turnraft 的供应商。请先核对 OpenCode 配置。", "A provider named turnraft already exists. Check your OpenCode settings.");
        if (message.includes("OpenAI Responses requires"))
          throw txt("Responses 需要 OpenCode 2。请核对版本或编辑方案更换协议。", "Responses requires OpenCode 2. Check the version or edit the profile to use another protocol.");
        throw error;
      }
    };
    try {
      const plan = deleting ? null : await change(null);
      if (!dialog.open || request !== dialog.request) return;
      if (plan) {
        const impact = historyImpact(plan.codex_history);
        if (impact) $("history-impact").append(impact);
        if (plan.profile) describe(plan.profile);
        if (plan.opencode_format && choice.hidden)
          detail(txt("配置格式", "Format"), plan.opencode_format === "v2" ? "OpenCode 2" : "OpenCode 1");
        detail(t("nativePath"), plan.path);
        if (recover || (openCodeSwitch && plan.fields?.length)) {
          detail(recover ? t("recoveryFields") : txt("写入字段", "Fields to write"), plan.fields.join(recover ? "\n" : ", "));
          fields.lastElementChild.className = "api-fields";
        }
        if (p) detail(t("localBackup"), data.storage);
        warning.hidden = false;
        warning.textContent = t(
          recover ? "recoveryWarning" : p ? "switchWarning" : plan.removes ? "removeWarning" : "restoreWarning",
        );
      }
      apply.disabled = false;
      apply.onclick = () => submitDialog(dialog, () =>
        deleting ? invoke("remove_profile", args) : change(plan.version));
    } catch (e) {
      if (dialog.request === request) dialog.querySelector(".problem").textContent = String(e);
    }
  }

  if (openCodeSwitch && !data.opencode_format && p.protocol !== "openai-responses") {
    choice.hidden = false;
    const title = txt("选择 OpenCode 版本", "Choose the OpenCode version");
    choice.setAttribute("aria-label", title);
    choice.append(el("strong", "", title));
    for (const [value, label, section] of [["v1", "OpenCode 1", "provider"], ["v2", "OpenCode 2", "providers"]]) {
      const button = action("", "secondary", () => {
        for (const item of choice.querySelectorAll("button"))
          item.setAttribute("aria-pressed", String(item === button));
        preview(value);
      });
      button.dataset.format = value;
      button.setAttribute("aria-pressed", "false");
      button.append(el("span", "", label), el("code", "", section));
      choice.append(button);
    }
    choice.querySelector("button").focus();
    return;
  }
  return preview(openCodeSwitch ? data.opencode_format || "v2" : null);
}
const measureLabels = {
  input: "input",
  output: "output",
  read: "read",
  write: "writeCache",
  other: "otherTokens",
  total: "totalTokens",
};
function number(n) {
  return n.toLocaleString(zh ? "zh-CN" : "en-US");
}
function usageMenu() {
  const side = $("tool-side"),
    f = usageFilter;
  side.replaceChildren(usageTabs());
  const apps = [...new Set(usageData.rows.map((r) => r.app))].sort();
  if (!apps.includes(f.app)) f.app = "";
  for (const app of ["", ...apps]) {
    side.append(
      agentChoice(app, app === f.app, () => {
        f.app = app;
        f.project = null;
        f.search = "";
        f.focus = null;
        usageMenu();
        showUsage();
      }),
    );
  }
  const projects = [
    ...new Set(
      usageData.rows
        .filter((r) => !f.app || r.app === f.app)
        .map((r) => r.project),
    ),
  ].sort();
  if (!projects.includes(f.project)) f.project = null;
  const filter = el("label", "search"),
    search = el("input");
  search.type = "search";
  search.id = "usage-search";
  search.value = f.search;
  search.placeholder = zh ? "搜索项目或路径" : "Find a project";
  search.setAttribute("aria-label", search.placeholder);
  filter.append(search);
  const list = el("div", "usage-projects");
  function update() {
    list.replaceChildren();
    for (const project of [
      null,
      ...projects.filter((s) =>
        s.toLowerCase().includes(f.search.toLowerCase()),
      ),
    ]) {
      const b = choice("", project === f.project, () => {
        f.project = project;
        f.focus = null;
        update();
        showUsage();
      });
      const same =
        project &&
        projects.some(
          (p) => p !== project && basename(p) === basename(project),
        );
      b.title = project || t(project === null ? "all" : "unknown");
      b.append(
        icon("folder"),
        el(
          "span",
          "",
          project === null ? t("all") : same ? project : basename(project),
        ),
      );
      list.append(b);
    }
  }
  search.oninput = () => {
    f.search = search.value;
    update();
  };
  update();
  side.append(filter, list);
}
function segments(items, key) {
  const node = el("div", "segments");
  for (const [value, label] of items)
    node.append(
      choice(t(label), usageFilter[key] === value, () => {
        usageFilter[key] = value;
        if (key === "range") usageFilter.focus = null;
        showUsage();
        area().querySelector((key === "range" ? ".tool-heading" : ".breakdown") +
          " [aria-pressed=true]")?.focus({ preventScroll: true });
      }),
    );
  return node;
}
function localDay(date) {
  return [
    date.getFullYear(),
    String(date.getMonth() + 1).padStart(2, "0"),
    String(date.getDate()).padStart(2, "0"),
  ].join("-");
}
function showUsage() {
  const area = $("workspace"),
    f = usageFilter;
  const now = new Date(),
    start = new Date(now);
  start.setDate(now.getDate() - f.range + 1);
  const rows = usageData.rows.filter(
    (r) =>
      usageMatches(r, f.focus) &&
      (!f.app || r.app === f.app) &&
      (f.project === null || r.project === f.project) &&
      (!f.range || (r.day >= localDay(start) && r.day <= localDay(now))),
  );
  area.replaceChildren(
    heading(
      t("usageTitle"),
      segments(
        [
          [1, "today"],
          [7, "week"],
          [30, "month"],
          [0, "allTime"],
        ],
        "range",
      ),
    ),
  );
  if (f.focus?.length) {
    const scopes = group(...f.focus.map(scopeButton));
    scopes.id = "usage-scope";
    area.append(scopes);
  }
  if (usageData.unreadable) {
    const count = number(usageData.unreadable);
    area.append(el("p", "usage-warning", txt(
      "有 " + count + " 个数据源未能完整读取，用量和费用可能偏低。",
      "Incomplete usage data from " + count + (usageData.unreadable === 1 ? " source." : " sources.") + " Totals may be low.",
    )));
  }
  const priceButton = action(t("prices"), "price-button", showPrices);
  priceButton.append(icon("right"));
  priceButton.setAttribute("aria-haspopup", "dialog");
  if (!rows.length) {
    area.append(priceButton, el("p", "blank", t("noUsage")));
    return;
  }
  const summary = aggregate(rows, "all").get("");
  const keys = measures.filter((k) => k !== "other" || summary.other);
  const totals = el("div", "totals");
  for (const k of ["total", ...keys]) {
    const n = el("div", "stat");
    const label = el("span", "", t(measureLabels[k]));
    if (k !== "total") label.prepend(el("i", k));
    n.append(label, el("strong", "", number(summary[k])));
    totals.append(n);
  }
  const prompt = summary.input + summary.read + summary.write;
  if (prompt) {
    const hit = el("div", "stat");
    hit.title = zh
      ? "缓存读取 ÷（输入 + 缓存读取 + 缓存写入）"
      : "Cache reads / (input + cache reads + cache writes)";
    hit.append(
      el("span", "", t("rate")),
      el("strong", "", ((summary.read * 100) / prompt).toFixed(1) + "%"),
    );
    totals.append(hit);
  }
  const costs = el("div", "cost-summary");
  costs.append(el("span", "", t("cost")), el("strong", "", money(summary)));
  if (summary.unpriced_tokens) {
    costs.append(
      el(
        "span",
        "unpriced",
        number(summary.unpriced_tokens) +
          (zh ? " Token 未计价" : " unpriced tokens"),
      ),
    );
  }
  costs.append(priceButton);
  area.append(totals, costs);
  if (f.range !== 1 && !f.focus?.some(x => x.key === "day"))
    area.append(trend(rows, keys, start, now));
  const tabs = segments(
    [
      ["session", "usageSessions"],
      ["model", "model"], ["provider","vendor"],
      ["app", "usageAgent"],
      ["project", "project"],
      ["day", "daily"],
      ["source", "usageLogs"],
    ],
    "by",
  );
  tabs.classList.add("breakdown");
  if (f.by === "session") {
    area.append(tabs, sessionUsage(rows));
    return;
  }
  const table = el("table", "usage-table"),
    head = table.createTHead().insertRow();
  const by = f.by;
  const cols = [...keys, "total"];
  head.append(
    el(
      "th",
      "",
      t(
        { app: "origin", project: "project", provider: "vendor", model: "model", day: "daily", source: "usageLogs" }[by],
      ),
    ),
    ...cols.map((k) => el("th", "", t(measureLabels[k]))),
    el("th", "", t("cost")),
  );
  const body = table.createTBody();
  for (const [name, data] of [...aggregate(rows, by)].sort(([a, x], [b, y]) =>
    by === "day" ? b.localeCompare(a) : y.total - x.total,
  )) {
    const tr = body.insertRow(),
      cell = tr.insertCell();
    const label = usageName(by, name);
    const drill = action("", "usage-drill", () => drillUsage(by, name));
    drill.title = txt("查看相关会话", "View chats") + " · " + (name || label);
    drill.setAttribute("aria-label", txt("查看相关会话", "View chats") + " · " + label);
    if (by === "app") drill.append(icon(name));
    drill.append(el("span", "", label), icon("right"));
    cell.append(drill);
    for (const k of cols) tr.insertCell().textContent = number(data[k]);
    const price = tr.insertCell();
    price.textContent = money(data);
    if (data.unpriced_tokens) {
      price.title =
        t("unpriced") + " · " + number(data.unpriced_tokens) + " Token";
      price.className = "unpriced";
      if (data.total > data.unpriced_tokens) {
        price.textContent += " *";
        price.setAttribute(
          "aria-label",
          t("partial") + " " + money(data) + ", " + price.title,
        );
      }
    }
  }
  const scroll = el("div", "table-wrap");
  scroll.append(table);
  area.append(tabs, scroll);
}
function trend(rows, keys, start, now) {
  const chart = el("div", "trend");
  const monthly =
    !usageFilter.range && new Set(rows.map((r) => r.day.slice(0, 7))).size > 1;
  const points = aggregate(
    monthly ? rows.map((r) => ({ ...r, month: r.day.slice(0, 7) })) : rows,
    monthly ? "month" : "day",
  );
  if (usageFilter.range) {
    const d = new Date(start);
    while (localDay(d) <= localDay(now)) {
      const day = localDay(d);
      if (!points.has(day)) points.set(day, { total: 0 });
      d.setDate(d.getDate() + 1);
    }
  }
  const series = [...points].sort(([a], [b]) => a.localeCompare(b));
  const peak = Math.max(...series.map(([, data]) => data.total), 1);
  const axis = el("div", "axis");
  const compact = new Intl.NumberFormat("en", {
    notation: "compact",
    maximumFractionDigits: 1,
  });
  for (const fraction of [1, 0.75, 0.5, 0.25, 0])
    axis.append(el("span", "", compact.format(Math.round(peak * fraction))));
  const plot = el("div", "plot");
  chart.append(axis, plot);
  const tooltip = el("div", "chart-tip");
  tooltip.hidden = true;
  series.forEach(([day, point], i) => {
    const slot = point.total
      ? action("", "slot", () => drillUsage(monthly ? "month" : "day", day))
      : el("div", "slot");
    if (!point.total) slot.tabIndex = 0;
    const caption = [
      day + " · " + number(point.total),
      ...(point.total
        ? [
            t("cost") + " " + money(point),
            ...(point.unpriced_tokens
              ? [t("unpriced") + " " + number(point.unpriced_tokens)]
              : []),
          ]
        : []),
      ...keys
        .filter((k) => point[k])
        .map((k) => t(measureLabels[k]) + " " + number(point[k])),
    ].join("\n");
    slot.setAttribute("aria-label", caption + (point.total ? txt(" · 查看会话", " · View chats") : ""));
    slot.onmouseenter = slot.onfocus = () => {
      tooltip.textContent = caption;
      tooltip.hidden = false;
      tooltip.classList.toggle("tip-left", i >= series.length / 2);
    };
    slot.onmouseleave = slot.onblur = () => {
      tooltip.hidden = true;
    };
    const svg = document.createElementNS("http://www.w3.org/2000/svg", "svg");
    svg.setAttribute("viewBox", "0 0 100 100");
    svg.setAttribute("preserveAspectRatio", "none");
    let y = 100;
    for (const k of keys) {
      if (!point[k]) continue;
      const rect = document.createElementNS(svg.namespaceURI, "rect");
      const height = (point[k] * 100) / peak;
      y -= height;
      rect.setAttribute("y", y);
      rect.setAttribute("height", height);
      rect.setAttribute("width", "100");
      rect.setAttribute("class", k);
      svg.append(rect);
    }
    slot.append(svg);
    if (i % Math.ceil(series.length / 7) === 0)
      slot.append(
        el("span", "tick", monthly ? day : day.slice(5).replace("-", "/")),
      );
    plot.append(slot);
  });
  plot.append(tooltip);
  return chart;
}

function money(data) {
  if (data.total === data.unpriced_tokens) return t("unpriced");
  if (data.cost_usd > 0 && data.cost_usd < 0.0001) return "< $0.0001";
  return data.cost_usd.toLocaleString("en-US", {
    style: "currency",
    currency: "USD",
    minimumFractionDigits: 2,
    maximumFractionDigits: data.cost_usd < 1 ? 4 : 2,
  });
}
function showPrices() {
  const book = usageData.pricing;
  const dialog = el("dialog");
  dialog.id = "prices";
  dialog.setAttribute("aria-labelledby", "price-title");
  const title = el("h2", "", t("prices"));
  title.id = "price-title";
  const bar = el("header", "price-header"),
    search = el("input");
  search.type = "search";
  search.placeholder = t("lookUp");
  search.setAttribute("aria-label", search.placeholder);
  const label = el("label", "search");
  label.append(search);
  const close = action(t("close"), "secondary", () => dialog.close());
  bar.append(title, el("span", "", book.as_of), label, close);
  const tabs = el("div", "segments"),
    top = el("div", "price-top");
  top.append(tabs, el("span", "", t("priceUnit")));
  const wrap = el("div", "table-wrap"),
    table = el("table", "usage-table");
  wrap.append(table);
  const foot = el("div", "price-note"),
    source = el("div", "price-source"),
    notes = el("details");
  notes.append(el("summary", "", t("priceInfo")), el("p", "", t("priceBasis")));
  foot.append(source, notes);
  dialog.append(bar, top, wrap, foot);
  const groups = book.groups;
  let provider = groups[0].provider;
  function render() {
    const q = search.value.trim().toLowerCase();
    tabs.replaceChildren(
      ...[...new Set(groups.map((g) => g.provider))].map((name) =>
        choice(name, provider === name, () => {
          provider = name;
          search.value = "";
          render();
          tabs.querySelector("[aria-pressed=true]").focus();
        }),
      ),
    );
    table.replaceChildren();
    const head = table.createTHead().insertRow();
    const durations =
      provider === "OpenAI"
        ? ["30m", "12h"]
        : provider === "Anthropic"
          ? ["5m", "1h"]
          : [];
    head.append(
      ...["model", "tier", "input", "output", "read"].map((k) =>
        el("th", "", t(k)),
      ),
      ...durations.map((d) => el("th", "", t("writeCache") + " " + d)),
    );
    const body = table.createTBody();
    const sources = new Set();
    for (const g of groups.filter((g) => g.provider === provider)) {
      for (const model of g.models.filter((m) => m.includes(q))) {
        const url = (g.source || book.sources[provider]).replace(
          "{model}",
          model,
        );
        sources.add(url);
        for (const [tier, rate] of [
          [g.peak ? t("offPeak") : t("standard"), g.standard],
          ["> " + number(g.above || 0), g.long],
          [t("peak"), g.peak],
        ]) {
          if (!rate) continue;
          const tr = body.insertRow(),
            name = tr.insertCell();
          name.textContent = model;
          name.title = model;
          tr.insertCell().textContent = tier;
          for (const value of [
            rate.input,
            rate.output,
            rate.read,
            ...(durations.length ? [rate.write, rate.extended_write] : []),
          ])
            tr.insertCell().textContent = value ?? "—";
        }
      }
    }
    if (!body.rows.length) {
      const empty = body.insertRow().insertCell();
      empty.colSpan = head.cells.length;
      empty.textContent = zh ? "没有匹配的模型" : "No matching models";
    }
    source.textContent =
      t("priceSource") +
      " · " +
      (sources.size === 1 ? [...sources][0] : book.sources[provider]);
    notes.lastChild.textContent =
      t("priceBasis") + (provider === "DeepSeek" ? " " + t("peakInfo") : "");
    wrap.scrollTop = 0;
  }
  search.oninput = render;
  render();
  dialog.onclose = () => dialog.remove();
  document.body.append(dialog);
  dialog.showModal();
  search.focus();
}
