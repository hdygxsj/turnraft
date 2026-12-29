"use strict";
const $ = (id) => document.getElementById(id);
const invoke = (cmd,args) => callNative(cmd,args);
const names = {
  claude: "Claude Code",
  codex: "Codex",
  "qoder-cli": "Qoder CLI",
  "new-qoder": "New Qoder",
  trae: "TRAE",
  cursor: "Cursor",
  opencode: "OpenCode",
};
const labels = {
  ...managementLabels, ...deskLabels,
  ...toolLabels,
  ...skillLabels,
  ...providerLabels,
  projects: ["项目", "Projects"],
  batch: ["批量复制", "Batch copy"],
  exitBatch: ["返回会话", "Back to chat"],
  projectSearch: ["搜索项目或路径", "Search projects or paths"],
  projectCount: [" 个项目", " projects"],
  selectAll: ["全选", "Select all"],

  selection: ["已选", "Selected"],
  projectMove: ["复制项目", "Copy project"],
  selectedMove: ["复制所选", "Copy selected"],
  copies: [
    "每条会话单独创建副本，保留原会话。",
    "Separate copies. Originals stay intact.",
  ],
  viewCopies: ["查看副本", "View copies"],
  checking: ["正在检查所选会话…", "Checking sessions…"],
  writing: ["正在复制…", "Copying…"],
  projectResult: ["复制结果", "Copy results"],
  sameAgent: ["已在目标 Agent 中", "Already in destination agent"],
  unavailable: ["目标不可用", "Destination unavailable"],
  omitted: ["未复制", "Excluded"],
  failed: ["失败", "Failed"],
  created: ["已创建", "Created"],
  noneReady: [
    "所选会话没有可用的复制目标。",
    "No available destination for the selected sessions.",
  ],
  include: ["选择会话", "Select session"],
  all: ["全部项目", "All projects"],
  origin: ["来源 Agent", "Source agent"],
  agents: ["全部 Agent", "All agents"],
  browse: ["工作区与项目", "Workspaces and projects"],
  findFolder: ["搜索工作区或文件夹", "Find a workspace or folder"],
  copyTo: ["复制到…", "Copy to…"],
  cursorSource: [
    "Cursor 本地记录，可能缺少历史消息。",
    "Cursor transcript may omit older messages.",
  ],
  snapshot: [
    "TRAE 工作区缓存，可能缺少历史消息。",
    "TRAE workspace cache may omit older messages.",
  ],
  sql: [
    "将直接写入目标数据库。请先关闭目标应用并保留备份。",
    "This writes to the local database. Close the destination app and keep a backup first.",
  ],
  chooseModel: [
    "发送下一条消息前，请在 OpenCode 中核对服务商和模型。",
    "Check the provider and model in OpenCode before sending your next message.",
  ],
  recent: ["最近更新", "Recent first"],
  diagnostics: ["环境诊断", "Diagnostics"],
  reload: ["重新扫描会话", "Rescan sessions"],
  local: ["仅在本机处理", "Local only"],
  unreadable: [" 项不可读取", " unreadable entries"],
  search: ["搜索标题或项目", "Search titles or projects"],
  total: [" 条会话", " sessions"],
  reading: ["正在读取会话…", "Reading sessions…"],
  empty: ["还没有会话", "No sessions yet"],
  setup: [
    "先用示例体验复制，或在 Codex 等客户端创建会话后重新扫描。",
    "Try a sample conversation, or start a chat in Codex or another agent and rescan.",
  ],
  noMatch: ["找不到匹配的会话", "No matches"],
  scanIssues: ["扫描异常", "Scan issues"],
  reviewIssues: ["查看异常", "Review issues"],
  untitled: ["未命名会话", "Untitled session"],
  unknown: ["未知项目", "Unknown project"],
  user: ["你", "You"],
  text: [" 条消息", " messages"],

  source: [
    "保留原会话，不执行历史命令。",
    "Original preserved. No commands run.",
  ],
  skip: ["跳过", "Excluded"],
  tools: ["工具记录", "tool records"],
  reasoning: ["推理记录", "reasoning items"],
  other: ["其他内容", "other items"],
  confirm: ["复制到", "Choose a destination"],
  cancel: ["取消", "Cancel"],
  write: ["创建副本", "Create copy"],
  privacy: [
    "工具参数和输出可能含密钥或文件内容。继续对话时，目标应用可能将历史记录发送给模型服务商。",
    "Tool records can include secrets and file contents. Resuming may send the history to the new model provider.",
  ],
  open: ["查看副本", "View copy"],
  close: ["关闭", "Close"],
  copy: ["复制", "Copy"],
  copyMessage: ["复制消息", "Copy message"],
  copyCode: ["复制代码", "Copy code"],
  copied: ["已复制", "Copied"],
  error: ["操作未完成", "Could not complete operation"],
  readingError: ["无法读取会话", "Unable to read session"],
  no_text: ["没有可复制的用户正文", "No user text to copy"],
  missing_project: [
    "原项目目录不存在或不可用",
    "Original project directory unavailable",
  ],
  qoderProject: [
    "请在该项目中使用相同的 Qoder CLI 配置运行以下命令，然后刷新。",
    "Run this command in the project with the same Qoder CLI profile, then refresh.",
  ],
  claudeProject: [
    "无法确定 Claude Code 的项目目录。请在该项目中用相同配置创建一条 Claude Code 会话，然后刷新。",
    "Could not identify the Claude Code project. Start a Claude Code chat in this folder using the same profile, then refresh.",
  ],
  openCodeProject: [
    "未找到唯一对应的 OpenCode 项目。请在 OpenCode 中打开此目录，核对项目后退出并刷新。",
    "No unique OpenCode project found. Open this folder in OpenCode, verify the project, then quit OpenCode and refresh.",
  ],
  missing_target: [
    "请先初始化另一款应用的配置目录，并确认目录可写。",
    "Initialize the other app and check directory permissions.",
  ],
  waiting: ["正在校验并写入…", "Verifying and saving…"],
  more: ["加载更多消息", "Load more messages"],
  manual: ["请手动复制", "Copy manually"],
};
let zh = (localStorage.getItem("language") || navigator.language).startsWith(
  "zh",
);
const t = (k) => labels[k][zh ? 0 : 1];
const fmt = (ts, opts) =>
  new Date(ts).toLocaleString(zh ? "zh-CN" : "en-US", opts);
const date = (ts) => fmt(ts, { month: "short", day: "numeric" });
const clock = (ts) =>
  fmt(ts, { hour: "2-digit", minute: "2-digit", hour12: false });
const state = {
  catalog: [],
  archived: false,
  rows: [],
  filter: "all",
  folder: null,
  key: null,
  plan: null,
  epoch: 0,
  scan: 0,
  busy: false,
  unreadable: 0,
  issues: {},
};
const paths = { ...deskPaths,
  draft: "M5 3h12l4 4v13H3V3zM7 3v6h9V3M7 20v-7h10v7",
  bookmark: "M6 4a1 1 0 0 1 1-1h10a1 1 0 0 1 1 1v17l-6-4-6 4z",
  skills: "m12 3 9 5-9 5-9-5 9-5zM3 12l9 5 9-5M3 16l9 5 9-5",
  document: "M14 3H6a2 2 0 0 0-2 2v14a2 2 0 0 0 2 2h12a2 2 0 0 0 2-2V9zM14 3v6h6M8 13h8M8 17h5",
  disable: "M8 5v14m8-14v14",
  enable: "M6 4l13 8-13 8z",
  dots: "M5 12h.1M12 12h.1M19 12h.1",
  pin: "m15 3 6 6-2 1-5 5-1 5-9-9 5-1 5-5zM9 15l-6 6",
  archive: "M3 4h18v4H3zM5 8v12h14V8M10 12h4",
  unarchive: "M4 15v5h16v-5M12 16V3m-5 5 5-5 5 5",
  identifier: "M10 4 6 20m12-16-4 16M4 9h17M3 15h17",
  duplicate: "M10 8h9a2 2 0 0 1 2 2v9a2 2 0 0 1-2 2h-9a2 2 0 0 1-2-2v-9a2 2 0 0 1 2-2ZM5 16a2 2 0 0 1-2-2V5a2 2 0 0 1 2-2h9a2 2 0 0 1 2 2",
  eye: "M2 12S6 5 12 5s10 7 10 7-4 7-10 7S2 12 2 12Zm13 0a3 3 0 1 1-6 0 3 3 0 1 1 6 0",
  hideKey: "M3 3l18 18M10 5a12 12 0 0 1 12 7l-3 4M6 7l-4 5s4 7 10 7l4-1",
  grip: "M9 5v1m0 5v1m0 5v1m6-13v1m0 5v1m0 5v1",
  plug: "m9 3 6 6m-8 2 6 6m-9 3 5-5m3-11 7 7-4 4-7-7zM15 6l4-4m-1 7 4-4",
  batch: "M3 6l2 2 3-4m3 2h10M3 16l2 2 3-4m3 2h10",
  usage: "M4 20V11m8 9V4m8 16V8",
  api: "M13 4a6 6 0 1 1-1.2 9.5L9 16H6v3H3v-4l7.5-7.5A6 6 0 0 1 13 4ZM17 7h.01",
  add: "M12 5v14M5 12h14",
  inviteAgent: "M14 8a4 4 0 1 1-8 0 4 4 0 0 1 8 0M2 21v-1a6 6 0 0 1 6-6h4a6 6 0 0 1 5 2.7M19 6v6m-3-3h6",
  refresh:
    "M20 5v6h-6M4 19v-6h6M5.2 8a8 8 0 0 1 14.6 2M18.8 16a8 8 0 0 1-14.6-2",
  edit: "m4 16 12-12 4 4-12 12-5 1zM13 7l4 4",
  remove: "M3 6h18M9 6V3h6v3M5 6l1 15h12l1-15M10 10v7m4-7v7",

  user: "M16 8a4 4 0 1 1-8 0 4 4 0 1 1 8 0M4 21v-1a6 6 0 0 1 6-6h4a6 6 0 0 1 6 6v1",
  sessions:
    "M5 4h14a2 2 0 0 1 2 2v9a2 2 0 0 1-2 2h-9l-5 4v-4a2 2 0 0 1-2-2V6a2 2 0 0 1 2-2ZM8 9h8m-8 4h5",
  dismissImage: "M6 6l12 12M6 18 18 6",
  right: "m9 6 6 6-6 6",
  back: "m15 6-6 6 6 6",
  folder:
    "M3 6a2 2 0 0 1 2-2h5l2 3h7a2 2 0 0 1 2 2v9a2 2 0 0 1-2 2H5a2 2 0 0 1-2-2Z",
  workspace: "M3 4h7v6H3ZM14 4h7v6h-7ZM3 14h7v6H3ZM14 14h7v6h-7Z",
  toEnd: "M12 4v12m-5-5 5 5 5-5M5 20h14",
  chevron: "m6 9 6 6 6-6",
  paperclip: "m20 11-8.5 8.5a5.66 5.66 0 0 1-8-8l9-9a4 4 0 1 1 5.66 5.66l-9 9a2.34 2.34 0 0 1-3.31-3.31L14 5.7",
  check: "m4 12 5 5 11-11",
  agents:
    "M5 3h14a2 2 0 0 1 2 2v10a2 2 0 0 1-2 2H5a2 2 0 0 1-2-2V5a2 2 0 0 1 2-2ZM8 21h8m-4-4v4M7 8l3 2-3 2m6 0h4",
  arrow: "M3 12h18m-7-7 7 7-7 7",
};
const brandFiles = {
  codex: "codex-color",
  claude: "claudecode-color",
  opencode: "opencode",
  cursor: "cursor",
  trae: "trae-color",
  "qoder-cli": "qoder",
  "new-qoder": "qoder-color",
};
function icon(name) {
  if (brandFiles[name]) {
    const img = el("img", "agent-logo " + name);
    img.src = "icons/" + brandFiles[name] + ".svg";
    img.alt = "";
    img.draggable = false;
    return img;
  }
  const ns = "http://www.w3.org/2000/svg",
    svg = document.createElementNS(ns, "svg"),
    p = document.createElementNS(ns, "path");
  svg.setAttribute("viewBox", "0 0 24 24");
  svg.setAttribute("aria-hidden", "true");
  p.setAttribute("d", paths[name]);
  svg.append(p);
  return svg;
}
function el(tag, cls, text) {
  const node = document.createElement(tag);
  if (cls) node.className = cls;
  if (text !== undefined) node.textContent = text;
  return node;
}
function badge(app) {
  const b = el("span", "badge " + app);
  b.append(icon(app), names[app]);
  return b;
}
function localize() {
  readerFind.localize();
  document.documentElement.lang = zh ? "zh-CN" : "en";
  document
    .querySelectorAll("[data-t]")
    .forEach((n) => (n.textContent = t(n.dataset.t)));
  document.querySelectorAll("[data-label]").forEach((n) => {
    n.title = t(n.dataset.label);
    n.setAttribute("aria-label", n.title);
  });
  $("find-folder").placeholder = t("findFolder");
  renderFilters();
  $("language").textContent = zh ? "English" : "中文";
  renderViews();
  $("search").setAttribute("aria-label", t("search"));
  $("shortcut").textContent = /Mac/.test(navigator.platform) ? "⌘ K" : "Ctrl K";
}
function notice(title, detail = "") {
  searchResults.clear();
  readerFind.close();
  $("project-panel").hidden = true;
  $("reader").hidden = true;
  $("empty").hidden = false;
  $("notice").textContent = title;
  $("detail").textContent = detail;
  $("notice-actions").replaceChildren();
}
const basename = (path) => path.split("/").pop() || path || t("unknown");
let menu = null;
function scopedRows() {
  return sourceRows(state.filter);
}
function renderFilters() {
  function selector(id, symbol, label, title, active) {
    const b = $(id);
    b.replaceChildren(icon(symbol), el("span", "", label), icon("chevron"));
    b.title = title;
    b.setAttribute("aria-label", title);
    b.classList.toggle("selected", active);
  }
  const f = state.folder;
  const agent = state.filter === "all" ? t("agents") : names[state.filter];
  selector(
    "agent",
    state.filter === "all" ? "agents" : state.filter,
    agent,
    t("origin") + " · " + agent,
    state.filter !== "all",
  );
  selector(
    "folders",
    f?.workspace ? "workspace" : "folder",
    f ? basename(f.path) : t("all"),
    agent + " · " + (f?.path || (f ? t("unknown") : t("browse"))),
    !!f,
  );
}
function closeMenu(restore = false) {
  if (!menu) return;
  const button = $(menu);
  button.setAttribute("aria-expanded", "false");
  $("filter-menu").hidden = true;
  menu = null;
  if (restore) button.focus({ preventScroll: true });
}
function chooseFilter(agent, folder) {
  closeMenu(true);
  state.filter = agent;
  state.folder = folder;
  renderFilters();
  filterList();
  $("list").scrollTop = 0;
  $("list")
    .querySelector('[aria-current="true"]')
    ?.scrollIntoView({ block: "nearest" });
}
function renderTree() {
  const tree = $("tree");
  tree.replaceChildren();
  tree.setAttribute("aria-label", $(menu).title);
  function entry(kind, symbol, label, count, active, onClick, title = label) {
    const b = el("button", kind);
    b.setAttribute("aria-pressed", String(Boolean(active)));
    b.title = title;
    b.append(icon(symbol), el("span", "", label));
    if (active) b.append(icon("check"));
    b.append(el("small", "", count));
    b.onclick = onClick;
    tree.append(b);
  }
  if (menu === "agent") {
    const totals = new Map();
    for (const { app } of state.rows) totals.set(app, 0);
    const matching = sourceRows("all");
    for (const { app } of matching) totals.set(app, totals.get(app) + 1);
    for (const id of [
      "all",
      ...Object.keys(names).filter((id) => totals.has(id)),
    ]) {
      const active = id === state.filter;
      entry(
        "agent-entry",
        id === "all" ? "agents" : id,
        id === "all" ? t("agents") : names[id],
        id === "all" ? matching.length : totals.get(id),
        active,
        () => chooseFilter(id, active ? state.folder : null),
      );
    }
    return;
  }
  const rows = scopedRows();
  const q = $("find-folder").value.trim();
  const groups = sessionFilters.projects(rows, q);
  const f = state.folder;
  if (!q)
    entry("all-projects", "workspace", t("all"), rows.length, !f, () =>
      chooseFilter(state.filter, null),
    );
  const workspaceNames = new Map();
  for (const path of groups.keys()) {
    const name = basename(path);
    workspaceNames.set(name, (workspaceNames.get(name) || 0) + 1);
  }
  for (const [path, items] of groups) {
    if (path)
      entry(
        "workspace",
        "workspace",
        workspaceNames.get(basename(path)) > 1 ? path : basename(path),
        [...items.values()].reduce((a, b) => a + b, 0),
        f?.workspace && f.path === path,
        () => chooseFilter(state.filter, { path, workspace: true }),
        path,
      );
    for (const [dir, count] of [...items].sort(([a], [b]) =>
      basename(a).localeCompare(basename(b)),
    )) {
      entry(
        "directory",
        "folder",
        basename(dir),
        count,
        f?.workspace === false && f.path === dir,
        () => chooseFilter(state.filter, { path: dir, workspace: false }),
        dir || t("unknown"),
      );
    }
  }
  if (!tree.childElementCount) tree.append(el("p", "", t("noMatch")));
}
function toggleMenu(id) {
  const wasOpen = menu === id;
  closeMenu();
  if (wasOpen || state.busy) return;
  menu = id;
  $(id).setAttribute("aria-expanded", "true");
  $("find-folder").value = "";
  $("project-search").hidden = id !== "folders";
  renderTree();
  $("filter-menu").hidden = false;
  $("tree").scrollTop = 0;
  const selected = $("tree").querySelector('[aria-pressed="true"]');
  selected?.scrollIntoView({ block: "nearest" });
  if (id === "folders") $("find-folder").focus({ preventScroll: true });
  else selected?.focus({ preventScroll: true });
}
for (const id of ["agent", "folders"]) $(id).onclick = () => toggleMenu(id);
$("find-folder").oninput = renderTree;
function dismissOutside(e) {
  if (menu && !$("selectors").contains(e.target)) closeMenu();
}
document.addEventListener("pointerdown", dismissOutside);
document.addEventListener("focusin", dismissOutside);
$("selectors").addEventListener("keydown", (e) => {
  if (e.key === "Escape" && menu) {
    e.preventDefault();
    closeMenu(true);
    return;
  }
  if (!["ArrowDown", "ArrowUp"].includes(e.key)) return;
  e.preventDefault();
  if (!menu) {
    toggleMenu(e.target.id);
    return;
  }
  const entries = [...$("tree").querySelectorAll("button")];
  if (!entries.length) return;
  const current = entries.indexOf(document.activeElement);
  const next =
    e.key === "ArrowDown"
      ? (current + 1) % entries.length
      : current <= 0
        ? entries.length - 1
        : current - 1;
  entries[next].focus();
});
function renderList(preferred = state.key) {
  const visible = scopedRows().filter((r) =>
    sessionFilters.matches(r.project, state.folder),
  );
  renderScanHealth();
  return projectList(visible, preferred);
}
function filterList() {
  if (state.busy) return;
  batchMode = false;
  selectionScope = null;
  renderList();
}
function skips(plan) {
  const parts = Object.entries(plan.chat.skipped)
    .filter(([, n]) => n)
    .map(([k, n]) => n + " " + t(k));
  const detail = parts.length
    ? t("skip") + " · " + parts.join(" / ")
    : t("source");
  if (plan.key.startsWith("cursor:")) return t("cursorSource") + " " + detail;
  return plan.key.startsWith("trae:") ? t("snapshot") + " " + detail : detail;
}
function transferSummary(plans, to) {
  if (!to) return "";
  const counts = {};
  for (const plan of plans) {
    const report = plan.preservation?.[to] || {};
    for (const issue of Object.values(report.tool_id_changes || {}))
      counts.remapped = (counts.remapped || 0) + issue.count;
    for (const issue of Object.values(report.tool_failures || {}))
      counts.failed = (counts.failed || 0) + issue.count;
    for (const issue of Object.values(report.structured_results || {}))
      counts.projected = (counts.projected || 0) + issue.count;
    for (const [key, count] of Object.entries(report))
      if (typeof count === "number") counts[key] = (counts[key] || 0) + count;
  }
  const lines = [];
  const add = (n, cn, one, many) => {
    if (n) lines.push(n + " " + (zh ? cn : n === 1 ? one : many));
  };
  add(counts.hidden_records, "条记录已隐藏", "record withheld", "records withheld");
  add(counts.native_pairs, "对原生工具调用与结果", "native tool pair", "native tool pairs");
  add(counts.remapped, "对在副本中更换调用 ID", "pair with a new ID in the copy", "pairs with new IDs in the copy");
  add(counts.tool_text, "条工具记录转为历史文本", "tool record as text", "tool records as text");
  add(counts.failed, "条历史工具结果标记为失败", "historical tool failure", "historical tool failures");
  if (counts.projected)
    lines.push(zh ? "其中 " + counts.projected + " 条结构化结果保留可读内容"
      : "Includes " + counts.projected + (counts.projected === 1 ? " structured result" : " structured results") + " with readable fields");
  add(counts.summaries, "条推理摘要转为文本", "summary as text", "summaries as text");
  const attached = counts.tool_attachments || 0;
  add(counts.images - attached, "张内嵌图片", "embedded image", "embedded images");
  add(attached, "张图片附在工具结果的文字后", "image attached after tool output", "images attached after tool output");
  if (counts.resume_limited_images) lines.push(txt(
    "失败结果中的 " + counts.resume_limited_images + " 张图片会存入副本，Claude Code 续聊时可能不发送。",
    "Claude Code may omit images from failed results on resume (" + counts.resume_limited_images + " saved locally).",
  ));
  add(counts.references, "个附件仅保留引用", "attachment reference only", "attachment references only");
  add(counts.excluded_images, "张图片由你排除", "image excluded by you", "images excluded by you");
  add(counts.omitted_images, "张图片无法复制", "image omitted", "images omitted");
  if (counts.images)
    lines.push(zh ? "未检查图片中的敏感信息。" : "Images have not been scanned for secrets.");
  return lines.join("\n");
}

function renderReader(row, p, jump = -1) {
  $("project-panel").hidden = true;
  $("empty").hidden = true;
  $("reader").hidden = false;
  $("provider").replaceChildren(badge(row.app));
  $("when").textContent = date(row.updated) + "  " + clock(row.updated);
  $("title").textContent = row.title || t("untitled");
  $("title").title = row.title;
  $("cwd").title = p.chat.project || t("unknown");
  $("cwd").textContent = basename(p.chat.project);
  const msgs = p.chat.messages;
  $("amount").textContent = msgs.filter((m) => !m.detail).length + t("text");
  renderStream(msgs, row.app, jump);
  $("scope").textContent = p.blocked ? projectHelp(projectRequirements([p])) || t(p.blocked) : "";
  const detail = skips(p);
  $("skips").textContent = [historyCounts(msgs), detail === t("source") ? "" : detail]
    .filter(Boolean).join("\n");
  addImageReview($("skips"), [p]);
  $("actions").hidden = !p.targets.length && !p.blocked && !$("skips").textContent;
  $("choices").replaceChildren();
  if (!p.targets.length) return;
  const button = el("button", "primary", t("copyTo"));
  button.prepend(icon("duplicate"));
  button.setAttribute("aria-haspopup", "dialog");
  button.onclick = () => review(row, p);
  $("choices").append(button);
}
async function select(row, verified = null) {
  if (state.busy) return;
  for (const b of document.querySelectorAll(".session-row"))
    b.setAttribute("aria-current", String(b.dataset.key === row.key));
  // A local title or pin edit should not reset the reader's scroll or open details.
  if (!verified && state.plan?.key === row.key && !$("reader").hidden) {
    $("title").textContent = row.title || t("untitled");
    $("title").title = row.title;
    return;
  }
  const n = ++state.epoch;
  state.key = row.key;
  state.plan = null;
  notice(t("reading"));
  try {
    const p = verified?.plan ?? await invoke("preview", { key: row.key });
    if (state.epoch !== n) return;
    state.plan = p;
    renderReader(row, p, verified?.index ?? -1);
  } catch (e) {
    if (n === state.epoch) scanError(e);
  }
}
async function scan(preferred, copy) {
  if (state.busy) return;
  dismissItemMenu();
  const n = ++state.scan;
  ++state.epoch;
  $("reload").disabled = true;
  $("reader").hidden = true;
  notice(t("reading"));
  try {
    const catalog = await invoke("sessions");
    if (n !== state.scan) return;
    if (copy) {
      // Never let the normal list fallback silently open a different session.
      if (!catalog.sessions.some((r) => r.key === preferred && r.project === copy.project && r.app === copy.app)) {
        projectError(txt("目标项目中未列出这份副本。请在目标端检查它是否已移动、归档或删除。", "This copy is no longer listed in the target project. Check whether it was moved, archived or deleted."));
        return;
      }
      state.archived = metadata.get(preferred)?.archived === true;
      batchMode = false;
      state.filter = copy.app;
      state.folder = { workspace: false, path: copy.project };
      $("search").value = "";
    }
    setCatalog(catalog);
    refreshLibrary();
    if (menu) renderTree();
    state.key = null;
    state.plan = null;
    await renderList(preferred);
    if (preferred)
      $("list")
        .querySelector('[aria-current="true"]')
        ?.scrollIntoView({ block: "nearest" });
  } catch (e) {
    if (n === state.scan) scanError(e);
  } finally {
    if (n === state.scan) $("reload").disabled = false;
  }
}
async function review(row, plan) {
  const team = row.app === "team";
  const epoch = state.epoch;
  const project = plan.chat.project || row.project;
  let pending;
  try {
    if (project && !team) pending = await pendingCopies.read(project, [row.key]);
  } catch {
    pending = { groups: new Map(), incomplete: true };
  }
  if (epoch !== state.epoch || state.busy || document.querySelector("dialog[open]")) return;
  if (team ? !TeamTransfer.current(row, plan) : state.plan !== plan || toolPage || batchMode) return;
  const { images, hiding } = pendingFilters(pending?.groups || new Map());
  const prior = images.get(row.key);
  const changed = !!pending?.incomplete || (!!prior && prior.version !== plan.version);
  const edits = imageEdits(choose);
  if (prior && prior.version === plan.version)
    for (const number of prior.numbers) edits.toggle(row.key, number);
  $("project-scan-issues").hidden = true;
  $("description").removeAttribute("title");
  $("excluded").hidden = true;
  $("copy-records").hidden = true;
  $("write").textContent = t("write");
  $("confirm-title").textContent = t("confirm");
  const count = plan.chat.messages.filter((m) => !m.detail).length;
  const describe = (count) => $("description").textContent = team
    ? txt(`将群聊中的 ${count} 条记录复制为新会话，原群聊保持不变。`,
        `Copy ${count} ${count === 1 ? "record" : "records"} to a new chat. The team chat stays intact.`)
    : zh
    ? `从 ${names[row.app]} 复制 ${count} 条消息，保留原会话。`
    : `Copy ${count} ${count === 1 ? "message" : "messages"} from ${names[row.app]}. The original stays intact.`;
  const detail = skips(plan);
  const check = singleCopyReview(row, plan, choose, { hiding: team || hiding, changed, pending });
  function choose(to) {
    const hiding = check.hiding();
    const excluded = hiding ? [] : edits.numbers(row.key);
    describe(count);
    function summary(report, reviewedCount = count) {
      describe(reviewedCount);
      const preview = report ? { ...plan, preservation: { [to]: report } } : plan;
      const kept = to ? transferSummary([preview], to) : historyCounts(plan.chat.messages);
      const info = [kept, detail === t("source") ? "" : detail].filter(Boolean);
      $("losses").hidden = !info.length;
      $("losses").textContent = info.join("\n");
      if (to) addToolReview($("losses"), [preview], to);
      if (to && !hiding) addImageReview($("losses"), [plan], to, {edits});
    }
    if (to && (hiding || excluded.length)) {
      $("losses").hidden = false;
      $("losses").textContent = txt("正在核对…", "Checking…");
    } else summary();
    check.choose(to, excluded, summary, edits);
  }
  destinationPicker(
    plan.targets,
    projectRequirements([plan]),
    choose,
    async (target, route) => {
      if (!check.token()) return;
      if (pending?.current && !pending.current()) return projectError(pendingChanged());
      state.busy = true;
      $("actions").inert = true;
      document.querySelector("aside").inert = true;
      $("scope").textContent = t("waiting");
      try {
        const r = await invoke("migrate", {
          key: row.key,
          to: target,
          token: check.token(),
          ...codexChoice(route),
          excludedImages: check.hiding() ? [] : edits.numbers(row.key),
          hideSensitive: check.hiding(),
        });
        const done = $("done");
        const app = names[r.app];
        $("done-title").replaceChildren(
          icon(r.app),
          zh ? "已复制到 " + app : "Copied to " + app,
        );
        $("result").textContent = basename(r.project) + " · " + messageCount(r.count);
        if (pending?.groups.get(target)?.images.has(row.key)) {
          const saved = await pendingCopies.record(
            project, target, [{ key: row.key, receipt: r }], new Map(), pending.current,
          ).catch(() => false);
          refreshPendingList();
          if (!saved) $("result").append(el("br"), txt(
            "副本已创建，请核对待处理记录。",
            "Copy created. Check the pending list.",
          ));
        }
        if (r.preservation?.hidden_records)
          $("result").append(el("br"), transferSummary([{ preservation: { [r.app]: r.preservation } }], r.app));
        if (route?.profile) {
          $("result").append(el("br"), route.profile + ".config.toml · " + route.provider);
          $("result").append(el("br"), action(t("resumeChat"), "inspect-tools", () =>
            launchChat({ key: "codex:" + r.id, app: r.app, title: copyItemTitle(row, plan) }, route.profile)));
        }
        if (r.app === "opencode") $("result").append(el("br"), t("chooseModel"));
        bindCopyChecks($("verify-copy"), [{key: r.app + ":" + r.id, app: r.app}]);
        const checkCopy = $("check-copy");
        checkCopy.hidden = r.app !== "codex";
        checkCopy.onclick = checkCopy.hidden ? null : () => checkCodexList("codex:" + r.id, r.project);
        done.returnValue = "";
        done.onclose = () => {
          if (done.returnValue === "view") viewCopy(r);
          else if (!team) scan(row.key);
        };
        done.showModal();
      } catch (e) {
        $("error-text").textContent = copyReviewError(e);
        $("error").showModal();
      } finally {
        state.busy = false;
        $("actions").inert = false;
        document.querySelector("aside").inert = false;
        $("scope").textContent = "";
      }
    },
  );
}
function codexChoice(route) {
  return route ? { codexTarget: { profile: route.profile, token: route.token } } : {};
}
const projectHints = {
  opencode: "openCodeProject",
  "qoder-cli": "qoderProject",
  claude: "claudeProject",
};
function projectRequirements(plans, only) {
  return Object.keys(projectHints).filter((app) =>
    (!only || only === app) && plans.some((p) =>
      app === "opencode" ? p.opencode_project_required : p.project_required?.includes(app),
    ),
  );
}
const listQoderSessions = "qodercli --list-sessions";
function projectHelp(agents) {
  return agents.map((agent) => [
    t(projectHints[agent]),
    ...(agent === "qoder-cli" ? [listQoderSessions] : []),
  ].join(" ")).join(" ");
}
function destinationPicker(targets, required, onChoice, onWrite) {
  for (const agent of Object.keys(projectHints)) {
    const note = $(agent + "-project");
    note.hidden = !required.includes(agent);
    note.open = false;
    if (note.hidden) continue;
    const status = el("span", "", txt("核对项目", "Check project"));
    status.append(icon("chevron"));
    note.querySelector("summary").replaceChildren(badge(agent), status);
    const hint = note.querySelector("p");
    hint.textContent = t(projectHints[agent]);
    if (agent === "qoder-cli") hint.append(el("code", "", listQoderSessions));
  }
  const modal = $("confirm");
  modal.copyRequest = null;
  modal.returnValue = "";
  const group = $("targets");
  group.replaceChildren();
  const gate = $("destination-gate");
  const panel = el("div", "copy-provider");
  panel.setAttribute("aria-live", "polite");
  let target = null, route = null, revision = 0;
  // The profile check and source review complete independently. Each owns
  // one disable condition, including while editing a batch or changing agents.
  async function reviewProvider(profile = null, focus = false) {
    const request = ++revision;
    gate.disabled = true;
    route = null;
    panel.textContent = txt("正在核对服务商…", "Checking provider…");
    try {
      const info = await invoke("review_codex_target", { profile });
      if (request !== revision || !panel.isConnected) return;
      if (!info?.token || !info.provider || info.profile !== profile) throw Error("Cannot verify Codex settings");
      const label = txt("目标配置", "Target profile");
      const field = info.profiles.length
        ? codexProfilePicker(info, label, (name) => reviewProvider(name || null, true))
        : el("span", "", "config.toml");
      const provider = el("div", "copy-provider-name");
      provider.append(el("strong", "", info.provider));
      if (info.origin) provider.append(el("span", "", info.origin));
      panel.replaceChildren(el("span", "", label), field,
        el("span", "", txt("服务商", "Provider")), provider);
      if (profile) panel.append(el("small", "", txt(
        "仅用于本次复制。Codex 可能按服务商筛选会话。",
        "Applies to this copy only. Codex may filter sessions by provider.",
      )));
      route = info;
      gate.disabled = false;
      if (focus) field.focus();
    } catch (e) {
      if (request !== revision || !panel.isConnected) return;
      const retry = action(txt("重新核对", "Retry"), "inspect-tools", () => reviewProvider(null, true));
      panel.replaceChildren(el("small", "problem", copyReviewError(e)), retry);
    }
  }
  function choose(value) {
    ++revision;
    panel.remove();
    route = null;
    gate.disabled = false;
    if (value === "codex") {
      group.querySelector('input[value="codex"]').parentElement.after(panel);
      reviewProvider();
    }
    target = value;
    $("write").disabled = !target;
    onChoice(target);
    $("storage-warning").hidden = !["opencode", "new-qoder"].includes(target);
  }
  for (const app of targets) {
    const option = el("label", "target");
    const radio = el("input");
    radio.type = "radio";
    radio.name = "target";
    radio.value = app;
    radio.checked = targets.length === 1;
    radio.onchange = () => choose(app);
    option.append(badge(app), radio);
    group.append(option);
  }
  choose(group.querySelector(":checked")?.value ?? null);
  modal.onclose = async () => {
    ++revision;
    if (modal.returnValue === "write" && target && !$("write").matches(":disabled") && !state.busy)
      await onWrite(target, route);
  };
  modal.showModal();
  group.querySelector("input").focus({ preventScroll: true });
  group.parentElement.scrollTop = 0;
}
function messageCount(n) {
  return zh ? n + t("text") : n + (n === 1 ? " message" : " messages");
}

function viewCopy(copy) {
  if (toolPage === "teams") setTool(null);
  return scan(copy.app + ":" + copy.id, copy);
}
$("error").onclose = () => { if (toolPage !== "teams") scan(state.key); };
$("reload").onclick = refreshPage;
$("diagnostics").onclick = showDiagnostics;
$("search").oninput = filterList;
$("language").onclick = () => {
  if (state.busy) return;
  zh = !zh;
  localStorage.setItem("language", zh ? "zh" : "en");
  localize();
  if (toolPage) scan(state.key);
  refreshPage();
};
document.addEventListener("keydown", (e) => {
  if (document.querySelector("dialog[open]") || state.busy) return;
  if ((e.metaKey || e.ctrlKey) && e.key.toLowerCase() === "k") {
    e.preventDefault();
    if (toolPage) {
      const search = $("chat-search") || $("skill-search") || $("usage-search");
      search?.focus();
      search?.select();
      return;
    }
    $("search").focus();
    $("search").select();
  }
});
const readerFind = initReaderFind();
const searchResults = initSearchResults();
initWorkspace();
initProjects();
initManagement();
initDesk();
localize();
scan();
