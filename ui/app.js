"use strict";
const $ = (id) => document.getElementById(id);
const invoke = (cmd, args) => window.__TAURI__.core.invoke(cmd, args);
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
  ...toolLabels,
  ...providerLabels,
  projects: ["项目", "Projects"],
  batch: ["批量迁移", "Batch migrate"],
  exitBatch: ["返回会话", "Back to chat"],
  projectSearch: ["搜索项目或路径", "Search projects or paths"],
  projectCount: [" 个项目", " projects"],
  selectAll: ["全选", "Select all"],

  selection: ["已选", "Selected"],
  projectMove: ["迁移项目", "Migrate project"],
  selectedMove: ["迁移所选", "Migrate selected"],
  copies: [
    "每条会话单独创建副本，保留原会话。",
    "Separate copies. Originals stay intact.",
  ],
  viewCopies: ["查看副本", "View copies"],
  checking: ["正在检查所选会话…", "Checking sessions…"],
  writing: ["正在迁移…", "Migrating…"],
  projectResult: ["迁移结果", "Migration results"],
  sameAgent: ["已在目标 Agent 中", "Already in destination agent"],
  unavailable: ["目标不可用", "Destination unavailable"],
  omitted: ["未迁移", "Excluded"],
  failed: ["失败", "Failed"],
  created: ["已创建", "Created"],
  noneReady: [
    "所选会话没有可用的迁移目标。",
    "No available destination for the selected sessions.",
  ],
  include: ["选择会话", "Select session"],
  all: ["全部项目", "All projects"],
  origin: ["来源 Agent", "Source agent"],
  agents: ["全部 Agent", "All agents"],
  browse: ["工作区与项目", "Workspaces and projects"],
  findFolder: ["搜索工作区或文件夹", "Find a workspace or folder"],
  migrate: ["迁移", "Migrate"],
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
    "如果 OpenCode 没有可用的历史模型，请在继续时选择模型。",
    "Select a model in OpenCode if no previous model is available.",
  ],
  desktop: [
    "在 New Qoder 中打开对应项目查看副本。",
    "Open the project in New Qoder to find your copy.",
  ],
  recent: ["最近更新", "Recent first"],
  reload: ["重新扫描会话", "Rescan sessions"],
  local: ["仅在本机处理", "Local only"],
  unreadable: [" 项不可读取", " unreadable entries"],
  search: ["搜索标题或项目", "Search titles or projects"],
  total: [" 条会话", " sessions"],
  reading: ["正在读取会话…", "Reading sessions…"],
  empty: ["还没有会话", "No sessions yet"],
  setup: [
    "在支持的工具中完成一次对话后，点击刷新。",
    "Start a conversation in a supported agent, then refresh.",
  ],
  noMatch: ["找不到匹配的会话", "No matches"],
  filterHint: ["换个搜索词或切换来源。", "Try another search or source."],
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
  confirm: ["选择迁移目标", "Choose a destination"],
  cancel: ["取消", "Cancel"],
  write: ["创建副本", "Create copy"],
  privacy: [
    "继续对话时，目标应用可能会将消息发送给模型服务商。",
    "Continuing the chat may share its history with the destination’s model provider.",
  ],
  success: ["新会话已创建", "Session created"],
  open: ["查看副本", "View copy"],
  close: ["关闭", "Close"],
  copy: ["复制", "Copy"],
  copied: ["已复制", "Copied"],
  error: ["操作未完成", "Could not complete operation"],
  readingError: ["无法读取会话", "Unable to read session"],
  no_text: ["没有可迁移的用户正文", "No user text to copy"],
  missing_project: [
    "原项目目录不存在或不可用",
    "Original project directory unavailable",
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
  rows: [],
  filter: "all",
  folder: null,
  key: null,
  plan: null,
  receipt: null,
  epoch: 0,
  scan: 0,
  busy: false,
  unreadable: 0,
};
const paths = {
  duplicate: "M9 9h12v12H9zM5 15H3V3h12v2",
  eye: "M2 12S6 5 12 5s10 7 10 7-4 7-10 7S2 12 2 12Zm13 0a3 3 0 1 1-6 0 3 3 0 1 1 6 0",
  hideKey: "M3 3l18 18M10 5a12 12 0 0 1 12 7l-3 4M6 7l-4 5s4 7 10 7l4-1",
  grip: "M9 5v1m0 5v1m0 5v1m6-13v1m0 5v1m0 5v1",
  plug: "m9 3 6 6m-8 2 6 6m-9 3 5-5m3-11 7 7-4 4-7-7zM15 6l4-4m-1 7 4-4",
  batch: "M3 5h4v4H3zM3 15h4v4H3zM11 7h10M11 17h10",
  usage: "M4 20V11m8 9V4m8 16V8",
  api: "M10 14a6 6 0 1 1 4 4L11 21H7v-3H4v-4h6Zm7-6h.01",
  add: "M12 5v14M5 12h14",
  refresh:
    "M20 5v6h-6M4 19v-6h6M5.2 8a8 8 0 0 1 14.6 2M18.8 16a8 8 0 0 1-14.6-2",
  edit: "m4 16 12-12 4 4-12 12-5 1zM13 7l4 4",
  remove: "M3 6h18M9 6V3h6v3M5 6l1 15h12l1-15M10 10v7m4-7v7",

  user: "M16 8a4 4 0 1 1-8 0 4 4 0 1 1 8 0M4 21v-1a6 6 0 0 1 6-6h4a6 6 0 0 1 6 6v1",
  sessions:
    "M5 4h14a2 2 0 0 1 2 2v9a2 2 0 0 1-2 2h-9l-5 4v-4a2 2 0 0 1-2-2V6a2 2 0 0 1 2-2ZM8 9h8m-8 4h5",
  right: "m9 6 6 6-6 6",
  back: "m15 6-6 6 6 6",
  folder:
    "M3 6a2 2 0 0 1 2-2h5l2 3h7a2 2 0 0 1 2 2v9a2 2 0 0 1-2 2H5a2 2 0 0 1-2-2Z",
  workspace: "M3 4h7v6H3ZM14 4h7v6h-7ZM3 14h7v6H3ZM14 14h7v6h-7Z",
  chevron: "m6 9 6 6 6-6",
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
  $("project-panel").hidden = true;
  $("reader").hidden = true;
  $("empty").hidden = false;
  $("notice").textContent = title;
  $("detail").textContent =
    detail === t("setup") || detail === t("filterHint") ? "" : detail;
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
  $("health").textContent = state.unreadable
    ? state.unreadable + t("unreadable")
    : t("local");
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
function renderReader(row, p) {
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
  $("amount").textContent = msgs.length + t("text");
  const stream = $("stream");
  stream.replaceChildren();
  stream.scrollTop = 0;
  let offset = 0;
  function page() {
    const end = Math.min(offset + 80, msgs.length);
    for (; offset < end; offset++) {
      const m = msgs[offset],
        person = m.role === "user" ? "user" : row.app;
      const a = el("article"),
        head = el("div", "sender"),
        avatar = el("span", "avatar " + person);
      avatar.append(icon(person));
      head.append(avatar, person === "user" ? t("user") : names[row.app]);
      if (m.ts) head.append(el("time", "", clock(m.ts)));
      a.append(head, el("p", "", m.text));
      stream.append(a);
    }
    if (offset < msgs.length) {
      const more = el("button", "secondary", t("more"));
      more.onclick = () => {
        more.remove();
        page();
      };
      stream.append(more);
    }
  }
  page();
  $("scope").textContent = p.blocked ? t(p.blocked) : "";
  $("skips").textContent = skips(p) === t("source") ? "" : skips(p);
  $("choices").replaceChildren();
  if (!p.targets.length) return;
  const button = el("button", "primary", t("migrate"));
  button.append(icon("arrow"));
  button.setAttribute("aria-haspopup", "dialog");
  button.onclick = () => review(row, p);
  $("choices").append(button);
}
async function select(row) {
  if (state.busy) return;
  const n = ++state.epoch;
  state.key = row.key;
  state.plan = null;
  for (const b of document.querySelectorAll(".session-row"))
    b.setAttribute("aria-current", String(b.dataset.key === row.key));
  notice(t("reading"));
  try {
    const p = await invoke("preview", { key: row.key });
    if (state.epoch !== n) return;
    state.plan = p;
    renderReader(row, p);
  } catch (e) {
    if (n === state.epoch) notice(t("readingError"), String(e));
  }
}
async function scan(preferred) {
  if (state.busy) return;
  const n = ++state.scan;
  ++state.epoch;
  $("reload").disabled = true;
  $("reader").hidden = true;
  notice(t("reading"));
  try {
    const catalog = await invoke("sessions");
    if (n !== state.scan) return;
    state.rows = catalog.sessions;
    if (
      state.filter !== "all" &&
      !state.rows.some((r) => r.app === state.filter)
    )
      state.filter = "all";
    const scope = sessionFilters.scoped(state.rows, state.filter);
    if (
      state.folder &&
      !scope.some((r) => sessionFilters.matches(r.project, state.folder))
    )
      state.folder = null;
    renderFilters();
    if (menu) renderTree();
    state.unreadable = catalog.unreadable;
    state.key = null;
    state.plan = null;
    await renderList(preferred);
    if (preferred)
      $("list")
        .querySelector('[aria-current="true"]')
        ?.scrollIntoView({ block: "nearest" });
  } catch (e) {
    notice(t("readingError"), String(e));
  } finally {
    if (n === state.scan) $("reload").disabled = false;
  }
}
function review(row, plan) {
  $("description").removeAttribute("title");
  $("excluded").hidden = true;
  $("write").textContent = t("write");
  $("confirm-title").textContent = t("confirm");
  const count = plan.chat.messages.length;
  $("description").textContent = zh
    ? `从 ${names[row.app]} 复制 ${count} 条消息，保留原会话。`
    : `Copy ${count} ${count === 1 ? "message" : "messages"} from ${names[row.app]}. The original stays intact.`;
  const detail = skips(plan);
  $("losses").textContent = detail;
  $("losses").hidden = detail === t("source");
  destinationPicker(
    plan.targets,
    () => {},
    async (target) => {
      state.busy = true;
      $("actions").inert = true;
      document.querySelector("aside").inert = true;
      $("scope").textContent = t("waiting");
      try {
        const r = await invoke("migrate", {
          key: row.key,
          to: target,
          version: plan.version,
        });
        state.receipt = r;
        $("done-title").textContent = t("success");
        $("result").textContent = zh
          ? "已向 " +
            names[r.app] +
            " 写入 " +
            r.count +
            " 条消息。可在以下项目目录中运行恢复命令。"
          : "Saved " +
            r.count +
            " messages to " +
            names[r.app] +
            ". Run the command from this project directory.";
        if (r.app === "opencode")
          $("result").textContent += " " + t("chooseModel");
        document.querySelector(".command").hidden = !r.resume;
        if (!r.resume) $("result").textContent = t("desktop");
        $("resumedir").textContent = r.project;
        $("resume").textContent = r.resume;
        $("copy").textContent = t("copy");
        $("done").showModal();
      } catch (e) {
        $("error-text").textContent = String(e);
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
function destinationPicker(targets, onChoice, onWrite) {
  const modal = $("confirm");
  modal.returnValue = "";
  const group = $("targets");
  group.replaceChildren();
  let target = null;
  function choose(value) {
    target = value;
    onChoice(target);
    $("write").disabled = !target;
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
    if (modal.returnValue === "write" && target && !state.busy)
      await onWrite(target);
  };
  modal.showModal();
  group.querySelector("input").focus({ preventScroll: true });
  group.parentElement.scrollTop = 0;
}
$("copy").onclick = async () => {
  try {
    await navigator.clipboard.writeText(state.receipt.resume);
    $("copy").textContent = t("copied");
  } catch {
    const r = document.createRange();
    r.selectNodeContents($("resume"));
    const s = window.getSelection();
    s.removeAllRanges();
    s.addRange(r);
    $("copy").textContent = t("manual");
  }
};
$("open").onclick = () => {
  $("done").close("open");
};
$("close").onclick = () => {
  $("done").close("stay");
};
$("done").onclose = () => {
  const go = $("done").returnValue === "open";
  $("done").returnValue = "";
  if (go) {
    batchMode = false;
    renderViews();
    $("search").value = "";
    state.filter = "all";
    state.folder = null;
    renderFilters();
  }
  scan(go ? state.receipt.app + ":" + state.receipt.id : state.key);
};
$("error").onclose = () => scan(state.key);
$("reload").onclick = refreshPage;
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
      $("usage-search")?.focus();
      return;
    }
    $("search").focus();
    $("search").select();
  }
});
initWorkspace();
initProjects();
localize();
scan();
