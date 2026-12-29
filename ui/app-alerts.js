"use strict";

// Source labels are supplied by local scripts. They are never executable,
// identifiers of installed applications, or parameters in the sample commands.
const appPreference = (app) =>
  preferences.localSources?.find((entry) => entry.app === app)?.mode || "inbox";
let appRequest = null,
  appUnavailable = false;
function initAppNotices() {
  if (preferences.resident)
    invoke("keep_running", { enabled: true }).catch(() => {
      preferences.resident = false;
      feedback(txt("后台运行未开启", "Could not enable background mode"));
    });
  pollAppNotices();
  setInterval(pollAppNotices, 5000);
  window.addEventListener("focus", pollAppNotices);
}

function backgroundSetting() {
  const control = tick(txt("启用", "Enable"), preferences.resident, async (enabled) => {
    const field = control.querySelector("input");
    field.disabled = true;
    const before = !!preferences.resident;
    try {
      await invoke("keep_running", { enabled });
      preferences.resident = enabled;
      savePrefs();
    } catch {
      field.checked = preferences.resident = before;
      await invoke("keep_running", { enabled: before }).catch(() => {});
      feedback(txt("后台设置未保存", "Could not save background preference"));
    } finally {
      field.disabled = false;
    }
  });
  control.querySelector("input").id = "keep-running";
  return row(
    txt("关闭窗口后继续运行", "Keep running after closing the window"),
    txt("在菜单栏打开主窗口或退出 Turnraft", "Use the menu bar to reopen or quit Turnraft"),
    control,
  );
}

// Write inbox entries before acknowledging the queue. If the ack or its
// response is lost, keep just the IDs so clearing the list can't replay them.
async function drainAppNotices() {
  const { items } = await desk({ op: "app_notices", action: "list" });
  if (!Array.isArray(items) || !items.length) return;
  const ids = items.map((m) => m.id);
  const seen = new Set([
    ...JSON.parse(localStorage.getItem("desk-notice-ids") || "[]"),
    ...alerts.map((m) => m.noticeId),
  ]);
  const fresh = [];
  for (const m of items) {
    if (seen.has(m.id)) continue;
    seen.add(m.id);
    if (appPreference(m.app) === "ignore") continue;
    fresh.push({
      time: m.time,
      text: m.title,
      localApp: m.app,
      noticeId: m.id,
      kind: m.level === "warning" ? "warn" : m.level === "success" ? "ok" : "info",
    });
  }
  if (fresh.length && !publishNotices(fresh.reverse())) throw Error("Inbox unavailable");
  const list = document.querySelector(".connect-apps[open] .source-settings");
  if (list && fresh.length) sourceSettings(list);
  localStorage.setItem("desk-notice-ids", JSON.stringify(ids));
  await desk({ op: "app_notices", action: "ack", ids });
  localStorage.removeItem("desk-notice-ids");
}
function pollAppNotices() {
  if (appRequest) return appRequest;
  appRequest = drainAppNotices()
    .then(
      () => {
        appUnavailable = false;
      },
      () => {
        appUnavailable = true;
      },
    )
    .finally(() => {
      appRequest = null;
      for (const el of document.querySelectorAll("#app-notice-error,.local-queue-warning"))
        el.hidden = !appUnavailable;
    });
  return appRequest;
}
function appDelivery(items, now) {
  const live = items.filter(
    (m) => appPreference(m.localApp) === "alert" && now - m.time < 60000 && m.time <= now + 1000,
  );
  if (!live.length) return null;
  // Keep titles out of lock-screen notifications, pet bubbles and process arguments.
  const kind = live.some((m) => m.kind === "warn") ? "warn" : "ok";
  const text =
    live.length > 1
      ? live.length + txt(" 条本机应用消息", " local app messages")
      : txt("本机消息 · ", "Local message · ") + live[0].localApp;
  return { kind, text };
}
function sourceSettings(list = el("div", "source-settings")) {
  const names = new Set([
    ...alerts.map((m) => m.localApp).filter(Boolean),
    ...(preferences.localSources || []).map((m) => m.app),
  ]);
  if (!names.size) return list;
  if (!list.childElementCount) {
    list.append(el("h3", "", txt("按来源设置", "Delivery by source")));
    list.append(
      el(
        "p",
        "",
        txt(
          "来源名称由发送方填写。允许提醒后，桌宠和系统通知只显示来源或条数，遵循全局通知和免打扰设置。忽略后丢弃新消息。",
          "Senders supply their own names. Alerts show a name or count only and follow your notification and quiet hours settings. Ignore discards future messages.",
        ),
      ),
    );
  }
  const showing = new Set([...list.querySelectorAll("[data-source]")].map((e) => e.dataset.source));
  for (const app of names) {
    if (showing.has(app)) continue;
    const options = [
      ["inbox", txt("仅消息中心", "Inbox only")],
      ["alert", txt("允许提醒", "Allow alerts")],
      ["ignore", txt("忽略", "Ignore")],
    ];
    const control = picker(
      options,
      appPreference(app),
      (mode) => {
        const before = preferences.localSources;
        preferences.localSources = (before || []).filter((m) => m.app !== app);
        if (mode !== "inbox") preferences.localSources.push({ app, mode });
        try {
          savePrefs();
        } catch {
          preferences.localSources = before;
          control.setOptions(options, appPreference(app));
          feedback(t("localError"));
        }
      },
      { label: txt("消息来源 ", "Source ") + app },
    );
    const line = row(app, "", control);
    line.dataset.source = app;
    list.append(line);
  }
  return list;
}
async function connectApps() {
  const title = txt("接入其他应用", "Connect other apps");
  const x = sheet(title);
  x.d.setAttribute("aria-label", title);
  x.d.classList.add("connect-apps");
  const help = el(
    "p",
    "",
    txt(
      "在能运行脚本的应用里使用下方命令。首次接入只在消息中心显示。",
      "Run a command in an app that supports scripts. New sources appear in the inbox only.",
    ),
  );
  const examples = el("div", "notice-examples");
  const warning = el(
    "p",
    "problem",
    txt(
      "目前无法读取本机消息，将自动重试。",
      "Local messages are unavailable. Turnraft will retry.",
    ),
  );
  warning.classList.add("local-queue-warning");
  warning.hidden = !appUnavailable;
  x.body.append(help, examples, warning, sourceSettings());
  const cli = await invoke("bundled_notify_cli").catch(() => null);
  if (!x.d.open) return;
  const path = typeof cli === "string" && cli ? cli : "turnraft";
  const presets = [
    [
      txt("试发消息", "Test message"),
      path +
        " notify --app 'Build' --level success --title '" +
        txt("构建完成", "Build complete") +
        "'",
      txt("复制到终端运行，再回到「其他应用」查看。", "Run in Terminal, then check Other apps."),
    ],
    [
      txt("快捷指令", "Shortcuts"),
      path + " notify --app 'Shortcuts'",
      txt(
        "添加「运行 Shell 脚本」，把单行文本以标准输入传递。",
        "Add Run Shell Script. Pass one line of text as standard input.",
      ),
    ],
    [
      txt("任务结束", "After a task"),
      "if npm test; then " +
        path +
        " notify --app 'Tests' --level success --title '" +
        txt("测试通过", "Tests passed") +
        "' || true\nelse status=$?; " +
        path +
        " notify --app 'Tests' --level warning --title '" +
        txt("测试失败", "Tests failed") +
        '\' || true; exit "$status"; fi',
      txt(
        "在脚本中把 npm test 换成你的任务。失败时保留退出码。",
        "Replace npm test with your command in a script. Failures preserve the exit code.",
      ),
    ],
  ];
  const tabs = el("div", "segments"),
    code = el("code"),
    desc = el("p");
  const sample = el("div", "notice-sample");
  const copy = button(txt("复制命令", "Copy command"), async () => {
    try {
      await navigator.clipboard.writeText(code.textContent);
      copy.textContent = t("copied");
    } catch {
      window.getSelection().selectAllChildren(code);
      x.error.textContent = t("manual");
    }
  });
  sample.append(code, copy);
  function choose(index) {
    copy.textContent = txt("复制命令", "Copy command");
    code.textContent = presets[index][1];
    desc.textContent = presets[index][2];
    for (const [i, b] of [...tabs.children].entries())
      b.setAttribute("aria-pressed", String(i === index));
  }
  presets.forEach(([label], i) => tabs.append(choice(label, i === 0, () => choose(i))));
  choose(0);
  examples.append(tabs, sample, desc);
  if (path === "turnraft")
    examples.append(
      el(
        "p",
        "",
        txt("示例要求终端能找到 turnraft 命令。", "These examples require turnraft on PATH."),
      ),
    );
}
