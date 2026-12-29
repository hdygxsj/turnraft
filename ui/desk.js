"use strict";
const deskLabels = {
  teams: ["协作", "Teams"],
  newTeam: ["新建协作组", "New team"],
  heatmap: ["热力图", "Heatmap"],
  find: ["搜索", "Search"],
  mcp: ["MCP", "MCP"],
  mcpEnv: ["环境变量", "Environment variables"],
  rules: ["规则", "Rules"],
  history: ["备份", "Backups"],
  storage: ["存储", "Storage"],
  pets: ["桌宠", "Pets"],
  inbox: ["消息", "Inbox"],
  vendor: ["供应商", "Provider"],
  exportChat: ["导出会话", "Export chat"],
  openCodex: ["在 Codex 中打开", "Open in Codex"],
  checkCodex: ["检查 Codex 列表", "Check Codex list"],
  resumeChat: ["在终端继续", "Resume in Terminal"],
  environment: ["复制项目环境", "Copy environment"],
  syncSkill: ["同步到其他 Agent", "Sync to agents"],
  upstream: ["从来源检查更新", "Check source for updates"],
};
const deskViews = [
  "teams",
  "find",
  "mcp",
  "rules",
  "history",
  "storage",
  "pets",
  "inbox",
].map((k) => [k, k, k]);
const deskPaths = {
  external: "M14 4h6v6m0-6L10 14M10 5H5a1 1 0 0 0-1 1v13a1 1 0 0 0 1 1h13a1 1 0 0 0 1-1v-5",
  school:"M2 9l10-5 10 5-10 5zM6 11v6q6 5 12 0v-6M22 9v7",
  briefcase:"M3 7h18v13H3zM8 7V4h8v3M3 11q9 5 18 0M12 12v3",
  compass:"M22 12a10 10 0 1 1-20 0 10 10 0 1 1 20 0ZM17 7l-3 7-7 3 3-7z",
  moon:"M20 15A9 9 0 0 1 9 4a9 9 0 1 0 11 11Z",
  room:"M3 11 12 3l9 8M5 10v10h5v-6h4v6h5V10",
  garden:"M12 21v-6M5 17q0 4 7 4M19 17q0 4-7 4M9 5a3 3 0 0 1 6 0 3 3 0 0 1 3 5 3 3 0 0 1-4 4 3 3 0 0 1-4 0 3 3 0 0 1-4-4 3 3 0 0 1 3-5M14 9a2 2 0 1 1-4 0 2 2 0 0 1 4 0",
  desktop:"M4 4h16q2 0 2 2v10H2V6q0-2 2-2M12 16v4m-5 0h10",
  photo:"M5 4h14q2 0 2 2v12q0 2-2 2H5q-2 0-2-2V6q0-2 2-2M3 17l6-6 4 4 3-3 5 5M16 8h.1",
  food:"M3 12h18c0 5-4 8-9 8s-9-3-9-8ZM6 9q0-4 6-4t6 4M10 3h4",
  clean:"M12 2C10 6 5 10 5 14a7 7 0 0 0 14 0c0-4-5-8-7-12ZM9 15q0 2 2 2",
  mood:"M22 12a10 10 0 1 1-20 0 10 10 0 0 1 20 0M8 14q4 5 8 0M9 9v1m6-1v1",
  coin:"M22 12a10 10 0 1 1-20 0 10 10 0 1 1 20 0ZM12 6l1.7 3.5 4 .6-2.9 2.8.7 4-3.5-1.8L8.5 17l.7-4-2.9-2.8 4-.6Z",
  vitality: "M12 2 4 5v6q0 7 8 11 8-4 8-11V5ZM9 11h6m-3-3v6",
  agility: "M14 2 4 14h7l-1 8 10-12h-7z",
  spirit: "M17 12a5 5 0 1 1-10 0 5 5 0 1 1 10 0ZM12 2v2m0 16v2M2 12h2m16 0h2M5 5l1.4 1.4m11.2 11.2L19 19M5 19l1.4-1.4M17.6 6.4 19 5",
  subtract: "M5 12h14",
  snack:"M5 12Q13 1 22 12Q13 23 5 12L2 7V17ZM16 11h.2M13 6l-2-3M13 18l-2 3",
  meal:"M3 15L8 6Q12 0 16 6L21 15Q24 21 17 21H7Q0 21 3 15ZM9 21V14H15V21M10 8l1-1",
  wash:"M2 12h20M4 12v3a5 5 0 0 0 5 5h6a5 5 0 0 0 5-5v-3M7 20l-1 2m11-2 1 2M5 12V6a3 3 0 0 1 6 0M9 7h4M15 9h.1M18 5h.1",
  play:"M12 21 4 13C-2 6 7-1 12 6c5-7 14 0 8 7Z",

  teams: "M9 3h6v5H9zM2 16h6v5H2zM16 16h6v5h-6zM12 8v4M5 16v-4h14v4",
  find: "M19 10a8 8 0 1 1-16 0 8 8 0 1 1 16 0Zm-2 6 5 6",
  mcp: "M8 3v5m8-5v5M5 8h14v3a7 7 0 0 1-14 0zM12 18v4",
  rules: "M5 4h14v16H5zM9 8h6m-6 4h6m-6 4h4",
  history: "M3 10a9 9 0 1 1 2 8M3 4v6h6m3-4v6l4 2",
  storage: "M3 6c0-5 18-5 18 0S3 11 3 6v12c0 5 18 5 18 0V6M3 12c0 5 18 5 18 0",
  pets: "M4 11V4l5 3c2-1 4-1 6 0l5-3v7q3 9-8 9T4 11Zm5 1v1m6-1v1m-4 3h2",
  inbox: "M5 10a7 7 0 0 1 14 0c0 5 2 6 2 7H3c0-1 2-2 2-7m5 10q2 3 4 0",
};
const txt = (cn, en) => (zh ? cn : en);
const desk = (req) => invoke("desk_request", { req });
const native = (action, text = "") =>
  window.__TAURI__.core.invoke("desktop", { action, text,
    spot: action === "show" && text === "stay" ? JSON.parse(localStorage.getItem("pet-spot") || "null") : null });
const preferences = JSON.parse(localStorage.getItem("desk-options") || "{}");
let alerts = JSON.parse(localStorage.getItem("desk-alerts") || "[]");
const savePrefs = () =>
  localStorage.setItem("desk-options", JSON.stringify(preferences));
const area = () => $("workspace"),
  side = () => $("tool-side");
function renderDeskNav() {
  $("desk-caption").textContent = t(toolPage || "projects");
  $("view-inbox").classList.toggle(
    "unread",
    alerts.some((a) => a.unread),
  );
  for (const b of document.querySelectorAll(".views button"))
    b.title = b.textContent;
}
function logNotice(text, kind = "ok", key = null) {
  alerts.unshift({
    text,
    kind,
    key,
    time: Date.now(),
    unread: toolPage !== "inbox",
  });
  alerts = alerts.slice(0, 100);
  persistAlerts();
  if (toolPage === "inbox" && !$("budget")?.matches(":focus")) drawInbox();
  petNotice(
    text,
    kind === "warn" ? "error" : kind === "reply" ? "reply" : "success",
  );
  if (
    preferences.notify === "all" ||
    (preferences.notify === "errors" && kind === "warn")
  )
    native("notify", text).catch((e) => feedback(String(e)));
}
function persistAlerts() {
  try {
    localStorage.setItem("desk-alerts", JSON.stringify(alerts));
  } catch {
    feedback(t("localError"));
  }
  renderDeskNav();
}
let batchAlerts = null;
async function oneReport(label, run) {
  if (batchAlerts) return run();
  const counts = (batchAlerts = { ok: 0, fail: 0 });
  if (preferences.pet) petNotice(label + "…", "work");
  try {
    return await run();
  } finally {
    batchAlerts = null;
    if (counts.ok + counts.fail)
      logNotice(
        label + " · " + counts.ok + " / " + (counts.ok + counts.fail),
        counts.fail ? "warn" : "ok",
      );
  }
}
async function callNative(cmd, args) {
  const key =
    cmd === "desk_request"
      ? args.req.version && args.req.op === "clean_backups"
        ? "cleanup"
        : (args.req.version && args.req.op !== "teams") || args.req.op === "snapshot"
          ? "write"
          : ""
      : cmd;
  const messages = {
    migrate: ["会话复制", "Copy chat"],
    migrate_project: ["批量复制", "Batch copy"],
    skill_apply: ["技能变更", "Skill change"],
    export_plugin: ["导出插件", "Export plugin"],
    cleanup: ["快照清理", "Snapshot cleanup"],
    restore_api: args?.version ? ["API 恢复", "API restore"] : null,
    change_profile: args?.version ? ["API 切换", "API switch"] : null,
    save_profile: ["保存配置", "Save profile"],
    write: args?.req?.op === "plugins" ? ["插件变更", "Plugin change"] : ["保存变更", "Save changes"],
    export_session: ["导出会话", "Export chat"],
  };
  const label = messages[key]?.[zh ? 0 : 1];
  if (label && preferences.pet && !batchAlerts) petNotice(label + "…", "work");
  let result;
  try {
    result = await window.__TAURI__.core.invoke(cmd, args);
  } catch (e) {
    if (label && batchAlerts) batchAlerts.fail++;
    else if (label) logNotice(label + txt("失败", " failed"), "warn");
    throw e;
  }
  if (label && !(["export_session","export_plugin"].includes(cmd) && !result)) {
    const failed = (Array.isArray(result) && result.some((x) => x.error)) || (key === "cleanup" && result.failed.length > 0);
    const stopped = cmd === "migrate_project" && result.some((row) => row.not_started);
    if (batchAlerts) batchAlerts[failed || stopped ? "fail" : "ok"]++;
    else if (stopped) logNotice(txt("批量复制已停止", "Batch copy stopped"), "warn");
    else
      logNotice(
        label +
          (failed
            ? txt("部分失败", " had errors")
            : txt("已完成", " complete")),
        failed ? "warn" : "ok",
      );
  }
  if(cmd === "usage") {
    try { collectPoints(result.rows); } catch(e) { console.warn(String(e)); }
  }
  return result;
}
function checkBudget(data) {
  const day = localDay(new Date());
  const today = data.rows.filter((x) => x.day === day);
  const summary = aggregate(today, "all").get("");
  const cost = summary?.cost_usd;
  const line = [
    txt("今日", "Today"),
    number(summary?.total || 0) + " tokens",
    summary && (cost == null ? t("unpriced") : "≈ " + money(summary)),
    cost != null && summary.unpriced_tokens ? t("partial") : "",
    data.unreadable ? txt("数据不完整", "Incomplete data") : "",
  ].filter(Boolean).join(" · ");
  if (window.__TAURI__?.core?.convertFileSrc)
    native("usage", line).catch(() => {});
  if (
    preferences.budget > 0 &&
    cost != null && cost >= preferences.budget &&
    preferences.sent !== day
  ) {
    preferences.sent = day;
    savePrefs();
    logNotice(
      txt("今日预估费用已达预算", "Daily budget reached") +
        " · $" +
        cost.toFixed(2),
      "warn",
    );
  }
  return line;
}
let lastRead = Date.now(),
  watching = false;
async function poll() {
  if (watching) return;
  watching = true;
  try {
    if (preferences.watch) {
      const data = await desk({ op: "completed", since: lastRead });
      lastRead = data.until;
      for (const key of data.keys)
        logNotice(
          names[key.split(":")[0]] + txt(" 已完成回复", " reply complete"),
          "reply",
          key,
        );
    } else lastRead = Date.now();
  } catch (e) {
    console.warn(String(e));
  } finally {
    watching = false;
  }
}
function initDesk() {
  window.trayPage = (page) => {
    if (state.busy || document.querySelector("dialog[open]")) return;
    if (page === "pet") return setPet(!preferences.pet);
    if (page === "pet-attributes") {
      petSelection = installedPet();
      area().scrollTop = 0;
      page = "pets";
    }
    if (page === "usage") { usageMode = "tokens"; usageFilter.range = 1; usageFilter.focus = null; }
    if (page === "recent") {
      findText = findAgent = findProject = "";
      findKind = null;
      scan(state.key).then(() => {
        if (toolPage === "find" && !findText) refreshPage();
      });
    }
    setTool(page === "home" ? null : page === "recent" ? "find" : page);
    refreshPage();
  };
  if (preferences.pet) setPet(true);
  setInterval(poll, 15000);
  const update = () => {
    if (preferences.budget > 0 || preferences.pet || toolPage === "pets")
      syncPoints()
        .then(checkBudget)
        .catch(() => {});
  };
  update();
  setInterval(update, 300000);
  document.addEventListener("keydown", (e) => {
    if ((e.metaKey || e.ctrlKey) && e.shiftKey && e.key.toLowerCase() === "f") {
      e.preventDefault();
      trayPage("find");
    }
  });
}
function group(...nodes) {
  const g = el("div", "desk-group");
  g.append(...nodes);
  return g;
}
function button(label, fn, primary = false) {
  return action(label, primary ? "primary" : "secondary", async (e) => {
    const node = e.currentTarget;
    if (node.disabled) return;
    node.disabled = true;
    try {
      await fn(e);
    } catch (err) {
      const d = node.closest("dialog");
      if (d?.querySelector(".desk-error"))
        d.querySelector(".desk-error").textContent = String(err);
      else feedback(String(err));
    } finally {
      node.disabled = false;
    }
  });
}
function row(name, detail, ...tools) {
  const line = el("div", "desk-row"),
    desc = el("div", "desk-desc");
  desc.append(el("strong", "", name));
  if (detail) desc.append(el("span", "", detail));
  line.append(desc, ...tools);
  return line;
}
function input(placeholder, value = "", type = "text") {
  const x = el("input", "desk-input");
  x.type = type;
  x.placeholder = placeholder;
  x.value = value;
  x.setAttribute("aria-label", placeholder);
  return x;
}
function tick(label, checked, onchange) {
  const c = el("input");
  c.type = "checkbox";
  c.checked = checked;
  c.onchange = () => onchange?.(c.checked);
  const l = el("label", "desk-check");
  l.append(c, label);
  return l;
}
function sheet(title) {
  const d = el("dialog", "desk-sheet"),
    body = el("div", "desk-body"),
    bar = group(),
    error = el("p", "problem desk-error");
  const close = () => d.close();
  d.onclose = () => d.remove();
  d.oncancel = (e) => {
    if (d.dataset.busy) e.preventDefault();
  };
  d.append(el("h2", "", title), body, error, bar);
  document.body.append(d);
  const run = async (fn) => {
    if (d.dataset.busy) return;
    d.dataset.busy = "1";
    body.inert = true;
    bar.inert = true;
    error.textContent = "";
    try {
      await fn();
    } finally {
      delete d.dataset.busy;
      body.inert = false;
      bar.inert = false;
    }
  };
  const actions = (label, fn) => {
    bar.replaceChildren(button(t(label ? "cancel" : "close"), close));
    if (label) bar.append(button(label, () => run(fn), true));
  };
  actions();
  d.showModal();
  return { d, body, actions, close, error, run, bar };
}
function resumeModels(route) {
  const list = el("dl", "resume-paths resume-models");
  const seen = new Set();
  for (const [label, hint] of [
    [txt("会话指定模型", "Session model"), route.session_model],
    [txt("历史模型", "Recorded model"), route.recorded_model],
    [txt("默认模型", "Config default"), route.default_model],
  ]) {
    if (!hint || seen.has(hint.model)) continue;
    seen.add(hint.model);
    const value = el("dd");
    value.append(
      el("strong", "", hint.model),
      el("span", "", hint.origin || txt("配置地址未知", "Configured origin unknown")),
    );
    const same = hint !== route.default_model && hint.model === route.default_model?.model;
    list.append(el("dt", "", same ? label + txt(" · 默认", " · default") : label), value);
  }
  if (route.check_model) {
    list.append(
      el("dt", "", txt("需要确认", "Check model")),
      el("dd", "resume-unknown", txt(
        "无法确认续聊模型，请在 OpenCode 中选择。",
        "Choose a model in OpenCode before sending.",
      )),
    );
  }
  return list;
}
function codexProfilePicker(route, label, choose) {
  return picker(
    [["", "config.toml"], ...route.profiles.map((name) => [name, name + ".config.toml"])],
    route.profile || "", choose, { label },
  );
}
function resumeCodex(route, choose) {
  const panel = el("div", "resume-codex");
  const list = el("dl", "resume-paths resume-models");
  if (route.profiles.length) {
    const label = txt("本次配置", "Launch profile");
    const field = codexProfilePicker(route, label, choose);
    const row = el("dd");
    row.append(field);
    list.append(el("dt", "", label), row);
  }
  const same = route.recorded_provider && route.recorded_provider === route.configured_provider;
  const add = (label, id, origin) => {
    const value = el("dd");
    value.append(el("strong", "", id || txt("未知", "Unknown")));
    if (origin) value.append(el("span", "", origin));
    list.append(el("dt", "", label), value);
  };
  add(same ? txt("会话与默认", "Session & default") : txt("会话服务商", "Session provider"),
    route.recorded_provider, route.recorded_origin);
  if (!same)
    add(txt("配置默认值", "Config default"), route.configured_provider, route.configured_origin);
  panel.append(list);
  const warn = (zh, en) => panel.append(el("p", "resume-notice", txt(zh, en)));
  if (route.provider_missing && !route.profiles.length)
    warn("当前配置中找不到会话服务商，请先恢复原配置。", "Session provider missing. Restore its settings first.");
  else if (route.provider_missing)
    warn("当前配置中找不到会话服务商。请选择包含该服务商的配置，或先恢复原配置。",
      "Session provider missing. Choose a profile that includes it or restore its settings.");
  else if (route.recorded_provider && route.configured_provider && !same)
    warn("此会话可能继续使用原服务商。", "This session can keep its original provider.");
  if (route.project_config)
    warn("检测到项目配置，请在 Codex 内核对。", "Project settings found. Check them in Codex.");
  return panel;
}
function launchChat(r, initialProfile = "") {
  const x = sheet(t("resumeChat"));
  x.d.classList.add("resume-review");
  x.d.setAttribute("aria-label", t("resumeChat"));
  x.error.setAttribute("role", "alert");
  const header = el("div", "resume-source");
  header.append(badge(r.app), el("strong", "", r.title || t("untitled")));
  const retry = txt("重新核对", "Check again");
  let profile = initialProfile;
  const notice = el("p", "resume-notice", txt(
    "仅在信任此项目和程序时继续。终端的服务商设置可能不同，发送消息前请先核对。",
    "Continue only if you trust this project and program. Check the provider in Terminal before sending a message.",
  ));
  function problem(error) {
    if (!x.d.open) return;
    const reason = String(error);
    notice.remove();
    x.body.replaceChildren(header);
    x.actions(retry, check);
    if (reason.includes("not found in PATH"))
      x.error.textContent = txt(
        "找不到 " + names[r.app] + " 的命令行程序。请检查安装位置或打开「环境诊断」。",
        "Cannot find the " + names[r.app] + " CLI. Check its installation or open Diagnostics.",
      );
    else if (reason.includes("Codex profile unavailable") || reason.includes("Cannot verify Codex settings")) {
      profile = "";
      x.error.textContent = txt(
        "无法读取 Codex 配置。请检查配置文件和目录，重新核对时将从默认配置开始。",
        "Cannot read the Codex profile. Check the files and folder. A new review starts with the default configuration.",
      );
    } else if (r.app === "codex" && reason.includes("Resume review expired"))
      x.error.textContent = txt(
        "会话、启动环境或 Codex 配置已变化。请重新核对服务商。",
        "The session, launcher or Codex settings changed. Review the provider again.",
      );
    else if (reason.includes("Cannot verify OpenCode settings"))
      x.error.textContent = txt(
        "无法读取 OpenCode 配置。请检查项目和用户配置的格式、路径与读取权限。",
        "Cannot verify OpenCode settings. Check user and project config syntax, paths and permissions.",
      );
    else if (reason.includes("OpenCode workspace is not local"))
      x.error.textContent = txt(
        "此会话关联了其他工作区，请在 OpenCode 中打开。",
        "This session uses a separate workspace. Open it in OpenCode.",
      );
    else if (reason.includes("OpenCode storage"))
      x.error.textContent = txt(
        "OpenCode 的会话库与本机 CLI 不一致。请核对数据库位置和服务器设置后再试。",
        "This database does not match the local OpenCode CLI. Check the storage and server settings.",
      );
    else if (r.app === "opencode" && reason.includes("Resume review expired"))
      x.error.textContent = txt(
        "会话、启动环境或 OpenCode 配置已变化。请重新核对模型和服务商。",
        "The session, launcher or OpenCode settings changed. Review the model and provider again.",
      );
    else if (reason.includes("Project unavailable"))
      x.error.textContent = txt("找不到原项目目录，请检查文件夹。", "The original project folder is unavailable.");
    else if (reason.includes("Could not open Terminal"))
      x.error.textContent = txt(
        "无法打开终端。请检查 macOS「隐私与安全性」中的自动化权限。",
        "Could not open Terminal. Check Automation permissions in macOS Privacy & Security.",
      );
    else if (reason.includes("absolute path") || reason.includes("terminal path"))
      x.error.textContent = txt(
        "启动路径无效，请检查环境变量和项目目录。",
        "Invalid launch path. Check the environment variables and project folder.",
      );
    else x.error.textContent = txt(
      "会话、项目或程序已变化或不可用，请重新核对。",
      "The session, project or program changed or is unavailable. Check again.",
    );
  }
  async function check() {
    x.error.textContent = "";
    x.actions();
    notice.remove();
    const request = profile ? { key: r.key, profile } : { key: r.key };
    x.body.replaceChildren(header, el("span", "desk-path", txt("正在核对…", "Checking…")));
    try {
      const plan = await invoke("review_resume", request);
      if (!x.d.open) return;
      if (!plan?.token || !plan.project || !plan.storage || !plan.program)
        throw Error("Incomplete review");
      const locations = el("dl", "resume-paths");
      for (const [label, value] of [
        [txt("项目目录", "Project"), plan.project],
        [txt("会话存储", "Session storage"), plan.storage],
        [txt("启动程序", "Program"), plan.program],
      ]) {
        const path = el("dd", "", value);
        path.dir = "auto";
        locations.append(el("dt", "", label), path);
      }
      x.body.replaceChildren(header);
      const folderNotice = projectFolderNotice(plan.project_folder);
      if (folderNotice) x.body.append(el("p", "folder-warning", folderNotice));
      if (plan.codex || plan.opencode) {
        const route = plan.codex ? resumeCodex(plan.codex, (name) => {
          profile = name;
          check();
        }) : resumeModels(plan.opencode);
        x.body.append(route, locations);
        x.body.after(notice);
      } else x.body.append(locations, notice);
      x.actions(t("resumeChat"), async () => {
        try {
          await invoke("resume_session", { ...request, token: plan.token });
          x.close();
        } catch (error) { problem(error); }
      });
    } catch (error) { problem(error); }
    if (x.d.open) x.bar.querySelector("button").focus({ preventScroll: true });
  }
  check();
}
function drawInbox() {
  const a = area();
  side().replaceChildren();
  for (const [key, text] of [
    ["events", txt("通知中心", "Notifications")],
    ["prefs", txt("提醒与桌宠", "Alerts & pet")],
  ])
    side().append(
      choice(text, false, () =>
        $("section-" + key).scrollIntoView({ behavior: "smooth" }),
      ),
    );
  const section = el("div");
  section.id = "section-prefs";
  const notify = picker(
    [
      ["off", txt("仅应用内", "In app only")],
      ["all", txt("所有提醒", "All alerts")],
      ["errors", txt("失败与超限", "Failures & budget")],
    ],
    preferences.notify || "off",
    (v) => {
      preferences.notify = v;
      savePrefs();
    },
    { label: txt("提醒方式", "Notification preference") },
  );
  const budget = input("USD", preferences.budget || "", "number");
  budget.id = "budget";
  budget.min = "0";
  budget.step = ".01";
  const save = button(txt("保存", "Save"), async () => {
    if (!budget.reportValidity()) return;
    preferences.budget = Number(budget.value);
    delete preferences.sent;
    savePrefs();
    const line = checkBudget(await invoke("usage"));
    feedback(line);
  });
  section.append(
    row(
      txt("桌面通知", "Desktop notifications"),
      "",
      notify,
      button(txt("测试", "Test"), () =>
        logNotice(txt("测试提醒", "Test notification"), "warn"),
      ),
    ),
    row(
      txt("Agent 回复完成", "Agent replies"),
      "Codex · Claude Code",
      tick(txt("监听", "Watch"), preferences.watch, (v) => {
        lastRead = Date.now();
        preferences.watch = v;
        savePrefs();
      }),
    ),
    row(
      txt("桌宠", "Desktop pet"),
      "",
      button(txt("定制桌宠", "Customize"), () => trayPage("pets")),
      tick(txt("显示", "Show"), preferences.pet, setPet),
    ),
    row(
      txt("每日预算", "Daily budget"),
      txt(
        "美元 · 仅计已定价用量，0 关闭",
        "USD · priced tokens only, 0 disables",
      ),
      budget,
      save,
    ),
  );
  const events = el("section");
  events.id = "section-events";
  for (const m of alerts)
    events.append(
      row(
        m.text,
        new Date(m.time).toLocaleString(),
        ...(m.key ? [button(txt("查看", "View"), () => jumpTo(m.key))] : []),
      ),
    );
  if (!alerts.length)
    events.append(el("p", "blank", txt("暂无消息", "No notifications")));
  a.replaceChildren(
    heading(
      txt("消息与偏好", "Inbox & preferences"),
      button(txt("清空消息", "Clear inbox"), () => {
        alerts = [];
        persistAlerts();
        drawInbox();
      }),
    ),
    section,
    events,
  );
}
async function jumpTo(key, index) {
  state.archived = !!metadata.get(key)?.archived;
  state.filter = "all";
  state.folder = null;
  batchMode = false;
  $("search").value = "";
  setTool(null);
  await scan(key);
  if (state.plan?.key !== key)
    return feedback(txt("会话已变化，请刷新", "Session changed, refresh"));
  if (index != null) {
    const messages = state.plan.chat.messages;
    const message = messages[index];
    if (!message)
      return feedback(txt("命中位置已变化，请重新搜索", "Match changed. Search again."));
    renderStream(messages, key.split(":")[0], index);
  }
}
let findKind = null,
  findText = "",
  findAgent = "",
  findProject = "",
  storageView = "all";
async function browse(request, storage) {
  const a = area(), list = el("div");
  let data;
  if (storage) {
    a.replaceChildren(heading(t("storage"), el("span")), list);
  } else {
    const search = input(
      txt("搜索消息、代码和工具记录", "Search messages, code and tool records"),
      findText,
      "search",
    );
    search.id = "chat-search";
    search.setAttribute("aria-label", search.placeholder);
    const run = () => {
      findText = search.value.trim();
      findKind = null;
      refreshPage();
    };
    search.onkeydown = (e) => {
      if (e.isComposing) return;
      if (e.key === "Enter") run();
      if (e.key === "Escape") {
        search.value = "";
        if (findText) run();
      }
    };
    search.oninput = (e) => {
      if (!e.isComposing && !search.value && findText) run();
    };
    const field = el("label", "search");
    field.append(icon("find"), search);
    const apps = [...new Set(state.catalog.map((r) => r.app))].sort();
    if (findAgent && !apps.includes(findAgent)) findAgent = findProject = "";
    const projects = [...new Set(state.catalog
      .filter((r) => !findAgent || r.app === findAgent)
      .map((r) => r.project).filter(Boolean))].sort();
    if (!projects.includes(findProject)) findProject = "";
    const agent = picker(
      [["", t("agents")], ...apps.map((a) => [a, names[a] || a])],
      findAgent,
      (app) => { findAgent = app; findProject = ""; run(); },
      { id: "find-agent", label: t("agents"), symbol: findAgent || "agents" },
    );
    const project = picker(
      [["", t("all")], ...projects.map((path) => [path, path])],
      findProject,
      (path) => { findProject = path; run(); },
      { id: "find-project", label: t("all"), symbol: "folder", display: findProject ? basename : null },
    );
    agent.classList.toggle("selected", !!findAgent);
    project.classList.toggle("selected", !!findProject);
    const bar = group(field, agent, project, button(t("find"), run, true));
    bar.classList.add("chat-search-bar");
    bar.setAttribute("role", "search");
    a.replaceChildren(bar, list);
    search.focus();
  }
  const criteria = {
    op: "search", query: findText, kind: findKind,
    agent: findAgent || null, project: findProject || null,
  };
  if (storage || findText) {
    list.append(el("p", "blank", t("loading")));
    try {
      if (!storage && new TextEncoder().encode(findText).length > 512)
        throw new Error(txt("关键词过长，请缩短到 512 字节以内。", "Shorten the search term to 512 bytes or fewer."));
      data = await desk(storage ? { op: "storage" } : criteria);
    } catch (error) {
      if (storage) throw error;
      if (request !== toolRequest) return;
      const problem = el("p", "problem", error.message || String(error));
      problem.setAttribute("role", "alert");
      list.replaceChildren(problem);
      return;
    }
    if (request !== toolRequest) return;
  } else {
    data = { items: state.catalog
      .filter((r) => (!findAgent || r.app === findAgent) && (!findProject || r.project === findProject))
      .slice(0, 100).map((row) => ({ row })) };
  }
  if (storage) {
    for (const [key, title] of [
      ["all", txt("全部会话", "All chats")],
      ["dupes", txt("正文重复", "Matching text")],
      ["old", txt("90 天未更新", "Inactive 90 days")],
    ])
      side().append(
        choice(title, key === storageView, () => {
          storageView = key;
          refreshPage();
        }),
      );
    data.items = data.items
      .filter(
        (r) =>
          storageView === "all" ||
          (storageView === "dupes"
            ? r.duplicate
            : Date.now() - r.row.updated > 90 * 86400000),
      )
      .sort((a, b) => b.bytes - a.bytes);
  }
  list.replaceChildren();
  if (!storage && findText) return searchPage(list, data, criteria).mount();
  const size = (n) => (n / 1024 / 1024).toFixed(2) + " MB";
  let summary = !storage
    ? txt("最近会话", "Recent chats") + " · " + data.items.length
    : data.items.length + txt(" 条", " results");
  if (data.truncated) summary += "+";
  if (storage)
    summary +=
      " · " +
      txt("正文与工具文本 ", "Message & tool text ") +
      size(data.items.reduce((s, x) => s + x.bytes, 0));
  if (data.unreadable) summary += " · " + data.unreadable + t("unreadable");
  list.append(el("p", "desk-meta", summary));
  const entries = [];
  for (const hit of data.items) {
    const r = hit.row;
    const detail = [names[r.app], basename(r.project), date(r.updated)];
    if (storage) {
      detail.push(size(hit.bytes));
      if (hit.physical) detail.push(txt("文件 ", "File ") + size(hit.physical));
      if (hit.duplicate) detail.push(txt("疑似重复", "Possible duplicate"));
    }
    const b = el("button", "desk-hit");
    if (storage) b.onclick = () => jumpTo(r.key, hit.index);
    else entries.push({ button: b, hit });
    b.append(
      el("strong", "", metadata.get(r.key)?.title || r.title || t("untitled")),
      el("small", "", detail.join(" · ")),
    );
    const line = group(b);
    line.classList.add("hit-row");
    if (storage) {
      const archived = metadata.get(r.key)?.archived;
      line.append(
        button(t(archived ? "restoreItem" : "archiveItem"), () => {
          manageItems([r.key], "archived", !archived);
          refreshPage();
        }),
      );
    }
    list.append(line);
  }
  if (!storage) searchResults.bind(entries, "");
}
async function renderDesk(request) {
  area().scrollTop = 0;
  if (toolPage === "teams") return showTeams(request);
  if (toolPage === "pets") return showStudio(request);
  if (toolPage === "inbox") {
    alerts.forEach((x) => (x.unread = false));
    updateAvatar().catch(() => {});
    persistAlerts();
    return drawInbox();
  }
  if (["find", "storage"].includes(toolPage))
    return browse(request, toolPage === "storage");
  return extensions(request);
}
