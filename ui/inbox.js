"use strict";

let inboxFilter = "all",
  watching = false,
  skippedApps = [];
const watchedApps = () =>
  preferences.replyApps ?? (preferences.watch ? ["codex", "claude", "qoder-cli"] : []);
const replyCursor = new Map(watchedApps().map((app) => [app, Date.now()]));
const alertGroup = (m) =>
  m.kind === "warn" ? "warn" : m.petId ? "pet" : m.key ? "reply" : "other";
function quietNow(hour = new Date().getHours()) {
  if (!preferences.quiet) return false;
  const from = preferences.quietFrom ?? 22,
    to = preferences.quietTo ?? 8;
  return from < to ? hour >= from && hour < to : hour >= from || hour < to;
}
function inboxVisible(m) {
  return (
    toolPage === "inbox" &&
    !document.hidden &&
    document.hasFocus() &&
    (inboxFilter === "all" || alertGroup(m) === inboxFilter)
  );
}
function publishNotices(items) {
  if (!items.length) return;
  const time = Date.now();
  const fresh = items.map((m) => ({ ...m, time, unread: !inboxVisible(m) }));
  alerts = [...fresh, ...alerts].slice(0, 100);
  persistAlerts();
  if (toolPage === "inbox") {
    if (inboxFilter === "prefs") inboxCounts();
    else drawInbox();
  }
  if (quietNow()) {
    updateAvatar().catch(() => {});
    return;
  }
  const { kind } = items[0];
  const text =
    items.length === 1
      ? items[0].text
      : items.length +
        (kind === "reply"
          ? txt(" 个会话有新消息", " chats have updates")
          : txt(" 条桌宠提醒", " pet updates"));
  const route = items.length === 1 && items[0].petId === installedPet() ? "attributes" : "focus";
  petNotice(text, kind === "warn" ? "error" : kind === "reply" ? "reply" : "success", route);
  if (preferences.notify === "all" || (preferences.notify === "errors" && kind === "warn"))
    native("notify", text).catch((e) => feedback(String(e)));
}
async function poll() {
  if (watching) return;
  const agents = watchedApps();
  if (!agents.length) return;
  watching = true;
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
        replyCursor.set(
          app,
          failed && !keys.length ? Math.max(since, data.until - 300000) : data.until,
        );
        for (const key of keys) {
          const label =
            app === "cursor"
              ? txt(" 有新消息", " has a new message")
              : txt(" 已完成回复", " reply complete");
          items.push({ key, kind: "reply", text: names[app] + label });
        }
      }
    }
    publishNotices(items);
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
      if (!apps.includes(app)) replyCursor.delete(app);
      else if (!replyCursor.has(app)) replyCursor.set(app, now);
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
    const n = alerts.filter(
      (m) => m.unread && (filter === "all" || alertGroup(m) === filter),
    ).length;
    b.lastChild.textContent = n || "";
  }
}
function readVisible() {
  let changed = false;
  for (const m of alerts)
    if (m.unread && inboxVisible(m)) {
      m.unread = false;
      changed = true;
    }
  if (changed) {
    persistAlerts();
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
  for (const m of alerts) {
    if (inboxFilter !== "all" && alertGroup(m) !== inboxFilter) continue;
    const app = m.key?.split(":")[0];
    const tools = [];
    if (m.key) tools.push(button(txt("查看会话", "Open chat"), () => jumpTo(m.key)));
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
      session?.title ? date + " · " + session.title.slice(0, 64) : date,
      ...tools,
    );
    line.prepend(icon(app || (m.petId ? "pets" : m.kind === "warn" ? "warning" : "check")));
    line.dataset.kind = alertGroup(m);
    events.append(line);
  }
  const clear = button(txt("清空当前列表", "Clear list"), () => {
    alerts = alerts.filter((m) => inboxFilter !== "all" && alertGroup(m) !== inboxFilter);
    persistAlerts();
    updateAvatar().catch(() => {});
    drawInbox();
  });
  clear.disabled = !events.children.length;
  if (clear.disabled) events.append(el("p", "blank", txt("暂无消息", "No notifications")));
  a.replaceChildren(heading(txt("消息中心", "Inbox"), clear), events);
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
    writeLedger(result.book);
    const needs = {
      food: txt("饿了", "Hungry"),
      clean: txt("想洗澡", "Needs a bath"),
      mood: txt("想玩耍", "Wants to play"),
    };
    publishNotices(
      result.events.map(({ id, kind, low, key }) => {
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
        return { petId: id, kind: "pet", text: pet + " · " + text };
      }),
    );
  }
  schedulePetReminders();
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
