"use strict";

let inboxFilter = "all",
  watching = false,
  skippedApps = [];
const watchedApps = () =>
  preferences.replyApps ?? (preferences.watch ? ["codex", "claude", "qoder-cli"] : []);
const watchingSince = new Map(watchedApps().map((app) => [app, Date.now()]));
const replyCursor = new Map(watchingSince);
const replyTimes = new Map();

function alertGroup(m) {
  if (m.localApp) return "local";
  if (m.kind === "warn" || m.kind === "review") return "warn";
  return m.petId ? "pet" : m.key ? "reply" : "other";
}
function quietNow(hour = new Date().getHours()) {
  if (!preferences.quiet) return false;
  const from = preferences.quietFrom ?? 22,
    to = preferences.quietTo ?? 8;
  return from < to ? hour >= from && hour < to : hour >= from || hour < to;
}
function inSection(m, filter = inboxFilter) {
  return filter === "all" || alertGroup(m) === filter || (filter === "warn" && m.kind === "warn");
}
function inboxVisible(m) {
  return (
    toolPage === "inbox" &&
    !document.hidden &&
    document.hasFocus() &&
    !document.querySelector("dialog[open]") &&
    inSection(m)
  );
}
function publishNotices(items, fromReplyPoll = false) {
  if (!items.length) return true;
  const time = Date.now();
  const fresh = items.map((m) => ({ time, ...m, unread: !inboxVisible(m) }));
  // Evict by arrival order. A late event still needs an inbox slot before ack.
  const next = [...fresh, ...alerts].slice(0, 100);
  if (!persistAlerts(next)) return false;
  if (toolPage === "inbox") {
    if (inboxFilter === "prefs" || !fresh.some((m) => inSection(m))) inboxCounts();
    else drawInbox();
  }
  // A delayed poll must not wake a user for an event from quiet hours.
  const audible = quietNow() ? [] : fresh.filter((m) => !quietNow(new Date(m.time).getHours()));
  const delivery = audible[0]?.localApp ? appDelivery(audible, time) : audible[0];
  if (!delivery) {
    updateAvatar().catch(() => {});
    return true;
  }
  const { kind } = delivery;
  const text =
    audible.length === 1 || audible[0].localApp
      ? delivery.text
      : audible.length +
        (kind === "reply"
          ? txt(" 个会话有新消息", " chats have updates")
          : txt(" 条桌宠提醒", " pet updates"));
  const route =
    audible.length === 1 && audible[0].petId === installedPet() ? "attributes" : "focus";
  petNotice(
    text,
    kind === "warn" ? "error" : kind === "reply" || kind === "review" ? "reply" : "success",
    route,
    fromReplyPoll && audible.length === 1 ? delivery : null,
  );
  if (preferences.notify === "all" || (preferences.notify === "errors" && kind === "warn"))
    native("notify", text).catch((e) => feedback(String(e)));
  return true;
}

// Only Turnraft's own team notices carry a route. Local app titles and
// session keys are never interpreted as links, commands or approval tokens.
const teamNoticeId = /^[0-9a-f]{8}-[0-9a-f]{4}-4[0-9a-f]{3}-[89ab][0-9a-f]{3}-[0-9a-f]{12}$/;
function teamNotice(m) {
  return (
    !m.localApp && !m.noticeId && !m.key && !m.petId &&
    typeof m.teamId === "string" && teamNoticeId.test(m.teamId) &&
    typeof m.runId === "string" && teamNoticeId.test(m.runId)
  );
}
function reviewCall(job) {
  if (job.state !== "review") return null;
  // Plans have a single review. Chat calls are numbered across all turns.
  return job.chat?.events?.at(-1)?.call ?? 0;
}
function reconcileTeamNotices(job, current = job.team) {
  // A changed or removed roster disables approval in the conversation too.
  const changed = current !== job.team && JSON.stringify(current) !== JSON.stringify(job.team);
  const call = changed ? null : reviewCall(job);
  const stale = (m) => m.kind === "review" && m.runId === job.id &&
    m.teamId === job.team.id && m.reviewCall !== call && teamNotice(m);
  if (!alerts.some(stale)) return;
  const text = changed
    ? txt("协作 · 原提醒已失效", "Teams · Review unavailable")
    : txt("协作 · 无需再确认", "Teams · Review closed");
  if (persistAlerts(alerts.map((m) => stale(m) ? { ...m, text, kind: "ok", unread: false } : m))) {
    if (toolPage === "inbox") drawInbox();
    updateAvatar().catch(() => {});
  }
}
function logTeamNotice(job) {
  reconcileTeamNotices(job);
  const call = reviewCall(job);
  const label = call && job.chat.invites?.[call]
    ? txt("待确认邀请", "Review invitation") : teamStatus(job.state, job.chat);
  const context = call && job.chat.help_for?.[call]
    ? txt("成员求助", "Help request") : t("teams");
  // Only text goes to the desktop pet and system notifications. Keep names
  // in the inbox and never persist the task, model reply or run version here.
  publishNotices([
    {
      text: context + " · " + label,
      kind: call !== null ? "review" : job.state === "failed" ? "warn" : "ok",
      teamName: job.team.name,
      teamId: job.team.id,
      runId: job.id,
      reviewCall: call,
    },
  ]);
}
async function openTeamNotice(m, button) {
  if (!teamNotice(m) || state.busy || document.querySelector("dialog[open]")) return;
  const serial = ++noticeRequest, request = toolRequest;
  const { jobs } = await teamRequest("list");
  if (serial !== noticeRequest || request !== toolRequest || !button.isConnected ||
      state.busy || document.querySelector("dialog[open]")) return;
  const matches = jobs.filter((j) => j.id === m.runId);
  if (matches.length !== 1 || matches[0].team !== m.teamId) {
    const text = txt("协作记录已移除或无法读取", "Team history is missing or unreadable");
    const expired = { text, kind: "ok", time: m.time, unread: false };
    const same = (a) => a.runId === m.runId && a.teamId === m.teamId && a.time === m.time && teamNotice(a);
    if (persistAlerts(alerts.map((a) => same(a) ? expired : a))) drawInbox();
    feedback(text);
    return;
  }
  // selectTeam always reads the latest run. A notification cannot authorize
  // a newer assignment even if the original invitation has already closed.
  await selectTeam(m.teamId, m.runId);
}
async function poll() {
  if (watching) return;
  const agents = watchedApps();
  if (!agents.length) return;
  watching = true;
  const initial = new Map(replyCursor);
  const cursors = new Map(),
    seen = new Map();
  try {
    // Newly enabled apps start now. A locked database keeps its own cursor,
    // without replaying notifications from other clients on the next poll.
    const groups = new Map(),
      items = [];
    for (const app of agents) {
      const since = replyCursor.get(app);
      if (!groups.has(since)) groups.set(since, []);
      groups.get(since).push(app);
    }
    skippedApps = [];
    for (const [since, group] of groups) {
      let data;
      try {
        data = await desk({ op: "completed", since, agents: group });
        if (!Array.isArray(data.keys) || !Number.isSafeInteger(data.until))
          throw Error("Invalid reply events");
      } catch {
        skippedApps.push(...group);
        continue;
      }
      const received = new Set(data.keys);
      for (const app of group) {
        if (replyCursor.get(app) !== since) continue;
        const failed = data.unavailable?.includes(app);
        if (failed) skippedApps.push(app);
        const keys = [...received].filter((k) => k.startsWith(app + ":"));
        // An incomplete database write can become visible on the next scan.
        // Only retry an overlapping window when the backend supplies timestamps.
        const overlap = data.times ? (failed ? 300000 : 30000) : 0;
        cursors.set(app, Math.max(watchingSince.get(app), data.until - overlap));
        for (const key of keys) {
          const time = data.times?.[key];
          if (Number.isSafeInteger(time)) {
            if (time <= (replyTimes.get(key) || watchingSince.get(app))) continue;
            seen.set(key, time);
          }
          const label =
            app === "cursor"
              ? txt(" 有新消息", " has a new message")
              : txt(" 已完成回复", " reply complete");
          items.push({ key, kind: "reply", text: names[app] + label, time: time || Date.now() });
        }
      }
    }
    // A user can toggle a source while another group is still being scanned.
    const active = new Set(agents.filter((app) => initial.get(app) === replyCursor.get(app)));
    if (
      publishNotices(
        items.filter((m) => active.has(m.key.split(":")[0])),
        true,
      )
    ) {
      for (const [app, since] of cursors) if (active.has(app)) replyCursor.set(app, since);
      for (const [key, time] of seen) if (active.has(key.split(":")[0])) replyTimes.set(key, time);
      for (const [key, time] of replyTimes) {
        if (time < Date.now() - 330000 || !replyCursor.has(key.split(":")[0]))
          replyTimes.delete(key);
      }
    }
  } catch {
    skippedApps = agents;
  } finally {
    watching = false;
    updateWatchStatus();
  }
}
function updateWatchStatus() {
  const target = $("reply-health");
  if (!target) return;
  const failed = skippedApps.filter((app) => watchedApps().includes(app));
  target.hidden = !failed.length;
  target.textContent =
    txt("部分记录无法读取，下次自动重试 · ", "Some logs unavailable, retrying · ") +
    failed.map((app) => names[app]).join(", ");
}
function replySettings() {
  const box = el("div", "reply-settings"),
    grid = el("div", "reply-sources");
  const health = el("p", "problem");
  health.id = "reply-health";
  health.hidden = true;
  const set = (apps) => {
    const now = Date.now();
    for (const app of Object.keys(names)) {
      if (!apps.includes(app)) {
        replyCursor.delete(app);
        watchingSince.delete(app);
      } else if (!replyCursor.has(app)) {
        replyCursor.set(app, now);
        watchingSince.set(app, now);
      }
    }
    preferences.replyApps = apps;
    delete preferences.watch;
    savePrefs();
    render();
    updateWatchStatus();
  };
  const all = action("", "secondary", () =>
    set(watchedApps().length === Object.keys(names).length ? [] : Object.keys(names)),
  );
  for (const app of Object.keys(names)) {
    const b = agentChoice(app, false, () => {
      const apps = watchedApps();
      set(apps.includes(app) ? apps.filter((a) => a !== app) : [...apps, app]);
    });
    b.dataset.watch = app;
    b.append(icon("check"));
    grid.append(b);
  }
  function render() {
    const apps = watchedApps();
    all.textContent =
      apps.length === Object.keys(names).length
        ? txt("全部关闭", "Disable all")
        : txt("全部开启", "Enable all");
    for (const b of grid.children)
      b.setAttribute("aria-pressed", String(apps.includes(b.dataset.watch)));
  }
  render();
  box.append(
    row(
      txt("应用消息", "App messages"),
      txt(
        "每 15 秒检查本地记录。Cursor 仅提示带时间的新消息。",
        "Local logs every 15 seconds. Only timestamped messages for Cursor.",
      ),
      all,
    ),
    grid,
    health,
  );
  return box;
}
function quietSettings() {
  const entries = Array.from({ length: 24 }, (_, i) => [i, String(i).padStart(2, "0") + ":00"]);
  const times = group();
  function field(key, label, value) {
    return picker(
      entries,
      preferences[key] ?? value,
      (v) => {
        preferences[key] = Number(v);
        savePrefs();
      },
      { label, id: key },
    );
  }
  times.append(
    field("quietFrom", txt("开始时间", "From"), 22),
    "–",
    field("quietTo", txt("结束时间", "Until"), 8),
  );
  times.hidden = !preferences.quiet;
  return row(
    txt("免打扰", "Quiet hours"),
    txt("只留在消息中心，起止相同为全天", "Inbox only. Equal times mute all day."),
    times,
    tick(txt("启用", "Enable"), preferences.quiet, (on) => {
      preferences.quiet = on;
      times.hidden = !on;
      savePrefs();
    }),
  );
}
function inboxCounts() {
  for (const b of side().querySelectorAll("[data-inbox]")) {
    const filter = b.dataset.inbox;
    const n = alerts.filter((m) => m.unread && inSection(m, filter)).length;
    b.lastChild.textContent = n || "";
  }
}
function readVisible() {
  if (toolPage !== "inbox" || !alerts.some((m) => m.unread && inboxVisible(m))) return;
  const read = alerts.map((m) => (m.unread && inboxVisible(m) ? { ...m, unread: false } : m));
  if (persistAlerts(read)) {
    updateAvatar().catch(() => {});
    inboxCounts();
  }
}
function drawInbox() {
  const a = area();
  side().replaceChildren();
  for (const [key, label, symbol] of [
    ["all", txt("全部消息", "All messages"), "inbox"],
    ["reply", txt("应用回复", "App replies"), "agents"],
    ["local", txt("其他应用", "Other apps"), "desktop"],
    ["pet", txt("桌宠", "Pets"), "pets"],
    ["warn", txt("需要留意", "Needs attention"), "warning"],
    ["prefs", txt("提醒设置", "Alert settings"), "settings"],
  ]) {
    const b = choice(label, key === inboxFilter, () => {
      inboxFilter = key;
      a.scrollTop = 0;
      drawInbox();
      side().querySelector('[aria-pressed="true"]').focus({ preventScroll: true });
    });
    b.dataset.inbox = key;
    b.prepend(icon(symbol));
    b.append(el("small"));
    side().append(b);
  }
  readVisible();
  inboxCounts();
  if (inboxFilter === "prefs") {
    a.replaceChildren(heading(txt("提醒设置", "Alert settings"), el("span")), alertSettings());
    updateWatchStatus();
    return;
  }
  const events = el("section", "inbox-events");
  for (const m of [...alerts].sort((a, b) => b.time - a.time)) {
    if (!inSection(m)) continue;
    const app = m.key?.split(":")[0];
    const team = teamNotice(m);
    const tools = [];
    if (team)
      tools.push(
        button(txt("查看协作", "Open in Teams"), (e) => openTeamNotice(m, e.currentTarget)),
      );
    if (m.key)
      tools.push(
        button(txt("查看会话", "Open chat"), (e) => openNoticeSession(m.key, e.currentTarget)),
      );
    if (m.petId)
      tools.push(
        button(txt("去看看", "Visit"), () => {
          petSelection = m.petId;
          trayPage("pets");
        }),
      );
    const date = new Date(m.time).toLocaleString(zh ? "zh-CN" : "en-US");
    const session = m.key && state.catalog.find((s) => s.key === m.key);
    const line = row(
      m.text,
      m.localApp
        ? txt("本机应用 · ", "Local app · ") + m.localApp + " · " + date
        : team
          ? m.teamName + " · " + date
          : session?.title
            ? date + " · " + session.title.slice(0, 64)
            : date,
      ...tools,
    );
    line.prepend(
      icon(
        (team && "teams") || app ||
          (m.petId ? "pets" : m.kind === "warn" ? "warning" : m.localApp ? "desktop" : "check"),
      ),
    );
    line.dataset.kind = alertGroup(m);
    if (m.kind === "warn") line.classList.add("attention");
    events.append(line);
  }
  const clear = button(txt("清空当前列表", "Clear list"), () => {
    if (!persistAlerts(alerts.filter((m) => !inSection(m)))) return;
    updateAvatar().catch(() => {});
    drawInbox();
  });
  clear.disabled = !events.children.length;
  const local = inboxFilter === "local";
  const connect = button(txt("接入应用", "Connect apps"), connectApps, true);
  if (clear.disabled)
    events.append(
      el(
        "p",
        "blank",
        local
          ? txt(
              "接入脚本或快捷指令后，收到的消息会显示在这里。",
              "Connect a script or shortcut to receive messages here.",
            )
          : txt("暂无消息", "No notifications"),
      ),
    );
  const controls = local ? group(clear, connect) : clear;
  const error = el(
    "p",
    "problem",
    txt(
      "暂时无法接收本机消息，稍后将自动重试。",
      "Local messages unavailable. Retrying automatically.",
    ),
  );
  error.id = "app-notice-error";
  error.hidden = !appUnavailable;
  a.replaceChildren(
    heading(local ? txt("其他应用", "Other apps") : txt("消息中心", "Inbox"), controls),
    ...(local ? [error] : []),
    events,
  );
}

let reminderTimer;
function schedulePetReminders() {
  clearTimeout(reminderTimer);
  const ends =
    preferences.routineAlerts === false
      ? []
      : Object.values(ledger().routines || {})
          .map((r) => r.task)
          .filter((t) => t && !t.notified)
          .map((t) => t.end);
  if (!ends.length && !preferences.lowAlerts) return;
  const delay = Math.max(0, Math.min(60000, ...ends.map((end) => end - Date.now())));
  reminderTimer = setTimeout(checkPetReminders, delay);
}
function checkPetReminders() {
  const book = ledger();
  const result = PetCare.reminders(book, installedPet(), preferences);
  if (result.book !== book) {
    const needs = {
      food: txt("饿了", "Hungry"),
      clean: txt("想洗澡", "Needs a bath"),
      mood: txt("想玩耍", "Wants to play"),
    };
    const entries = result.events
      .map(({ id, kind, low, key }) => {
        const pet =
          id === "cat"
            ? txt("纸船猫", "Paper Cat")
            : id === "bird"
              ? txt("小团雀", "Pip")
              : txt("桌宠", "Pet");
        const title = routineNames[key];
        const text =
          kind === "low"
            ? low.map((k) => needs[k]).join(" · ")
            : (title ? txt(...title) : txt("活动", "Activity")) +
              txt("完成，去看看吧", " complete");
        const eventId = JSON.stringify([
          id,
          kind,
          kind === "low" ? result.book.lowDays[id] : book.routines[id].task.start,
          key,
        ]);
        return {
          petId: id,
          eventId,
          kind: "pet",
          time: kind === "ready" ? book.routines[id].task.end : Date.now(),
          text: pet + " · " + text,
        };
      })
      .filter((entry) => !alerts.some((m) => m.eventId === entry.eventId));
    try {
      if (!publishNotices(entries)) return retryPetReminders();
      writeLedger(result.book);
    } catch {
      return retryPetReminders();
    }
  }
  schedulePetReminders();
}
function retryPetReminders() {
  clearTimeout(reminderTimer);
  reminderTimer = setTimeout(checkPetReminders, 60000);
}
function initPetReminders() {
  window.addEventListener("pet-care", schedulePetReminders);
  window.addEventListener("focus", checkPetReminders);
  try {
    checkPetReminders();
  } catch {
    feedback(t("localError"));
  }
}

// Only the current bubble has a ticket. Never send a session key, title,
// project or body to the floating window, and never persist its ticket.
let petReplyTicket = null;
function petReplyRoute(item) {
  petReplyTicket = null;
  if (!item || item.kind !== "reply" || item.localApp || !item.key) return;
  const token = Array.from(crypto.getRandomValues(new Uint8Array(16)), (b) =>
    b.toString(16).padStart(2, "0"),
  ).join("");
  const project = state.catalog.find((row) => row.key === item.key)?.project;
  const ticket = { token, item, project, start: Date.now() };
  petReplyTicket = ticket;
  setTimeout(() => {
    if (petReplyTicket === ticket) petReplyTicket = null;
  }, 15000);
  return "reply:" + token;
}
window.openPetReply = async (token) => {
  const ticket = petReplyTicket;
  if (!ticket || token !== ticket.token) return;
  petReplyTicket = null;
  const { item, start, project } = ticket;
  const live = () =>
    preferences.pet &&
    petPlacement() !== "menu" &&
    alerts.includes(item) &&
    Date.now() >= start &&
    Date.now() - start < 15000;
  const opened = await openNoticeSession(item.key, null, live, project);
  if (!opened) return;
  if (item.unread && persistAlerts(alerts.map((m) => (m === item ? { ...m, unread: false } : m))))
    updateAvatar().catch(() => {});
  $("stream").focus({ preventScroll: true });
  native("reveal-reader").catch(() => feedback(txt("无法显示主窗口", "Cannot show Turnraft")));
};

// A stale inbox entry must not trigger projectList's default first-session fallback.
let noticeRequest = 0;
async function openNoticeSession(key, button, live = () => true, project) {
  const request = toolRequest,
    epoch = state.epoch;
  if (!live() || state.busy || document.querySelector("dialog[open]")) return;
  const serial = ++noticeRequest;
  const current = () =>
    request === toolRequest &&
    epoch === state.epoch &&
    serial === noticeRequest &&
    (button ? button.isConnected : live()) &&
    !state.busy &&
    !document.querySelector("dialog[open]");
  let catalog, plan;
  const matches = (row) =>
    row.key === key &&
    row.app === key.split(":")[0] &&
    (project === undefined || project === row.project);
  try {
    catalog = await invoke("sessions");
    if (!current()) return;
    const candidates = catalog.sessions.filter((row) => row.key === key);
    if (candidates.length === 1 && matches(candidates[0])) plan = await invoke("preview", { key });
  } catch {
    plan = null;
  }
  if (!current()) return;
  if (
    plan?.key !== key ||
    !Array.isArray(plan.chat?.messages) ||
    !catalog.sessions.some((row) => matches(row) && row.project === plan.chat.project)
  ) {
    const error = txt("原会话已移动或无法读取。", "The original chat has moved or cannot be read.");
    if (!button) {
      feedback(error);
      if (!petReplyTicket) petNotice(error, "error", "focus");
      return;
    }
    const desc = button.closest(".desk-row").querySelector(".desk-desc");
    if (!desc.querySelector("[role=alert]")) {
      const stale = el("span", "problem", error);
      stale.setAttribute("role", "alert");
      desc.append(stale);
    }
    return;
  }
  readerFind.close();
  searchResults.clear();
  setTool(null);
  ++state.scan;
  ++state.epoch;
  $("reload").disabled = false;
  setCatalog(catalog);
  state.archived = !!metadata.get(key)?.archived;
  state.filter = "all";
  state.folder = null;
  batchMode = false;
  $("search").value = "";
  refreshLibrary();
  state.key = key;
  state.plan = plan;
  // The first page of a long conversation may not contain the new reply.
  let jump = -1;
  if (!button) {
    for (let i = plan.chat.messages.length - 1; i >= 0; i--) {
      const message = plan.chat.messages[i];
      if (message.role === "assistant" && !message.detail) {
        jump = i;
        break;
      }
    }
  }
  renderReader(state.rows.find(matches), plan, jump);
  renderList(key);
  $("list").querySelector('[aria-current="true"]')?.scrollIntoView({ block: "nearest" });
  return true;
}
