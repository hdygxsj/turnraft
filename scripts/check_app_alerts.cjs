"use strict";
// The CLI runs in an empty HOME. A memory bridge allows deterministic ack,
// permission and disk failures without touching system settings.
const { chromium } = require("playwright-core");
const { execFileSync } = require("node:child_process");
const assert = require("node:assert/strict");
const fs = require("node:fs");
const { tmpdir } = require("node:os");
const { join, resolve } = require("node:path");
const { pathToFileURL } = require("node:url");
const binary = resolve(process.argv[2] || "target/debug/turnraft");

async function check(browser, home, zh) {
  const run = (args, input) =>
    execFileSync(binary, args, {
      cwd: home,
      env: { HOME: home, PATH: "/usr/bin:/bin" },
      input,
      encoding: "utf8",
    });
  const post = (app, title, level = "info") =>
    JSON.parse(run(["notify", "--app", app, "--level", level, "--json"], title + "\n"));
  const page = await browser.newPage({
    locale: zh ? "zh-CN" : "en-US",
    colorScheme: zh ? "light" : "dark",
    viewport: zh ? { width: 1120, height: 800 } : { width: 820, height: 540 },
  });
  page.setDefaultTimeout(5000);
  const get = (s) => page.locator(s),
    click = (s) => get(s).click();
  const shot = async (name) => {
    for (const q of ["#workspace", ".connect-apps .desk-body"]) {
      if (await get(q).count())
        assert.ok(await get(q).evaluate((e) => e.scrollWidth <= e.clientWidth + 1));
    }
    await page.screenshot({
      path: "target/" + name + (zh ? "-zh" : "-en") + ".png",
      animations: "disabled",
    });
  };
  const errors = [],
    sent = [],
    residents = [];
  const marker = "<b>Keep as text</b>";
  post("Build", zh ? "桌面版构建完成" : "Desktop build complete", "success");
  post("Shortcuts", zh ? "专注时间结束" : "Focus session finished");
  const masked = post("Tests", marker + " token=private-value", "warning");
  assert.equal(masked.masked, true);
  const file = join(home, ".turnraft/inbox/pending.json");
  let pending = JSON.parse(fs.readFileSync(file, "utf8"));
  let failAck = true;
  let response,
    hasChat = false;
  const project = "/example/harbor";
  const row = {
    title: "Inbox test",
    project,
    app: "codex",
    updated: Date.now(),
    key: "codex:other",
  };
  page.on("pageerror", (e) => errors.push(String(e)));
  await page.exposeFunction("bridge", async (cmd, args) => {
    if (cmd === "sessions")
      return {
        sessions: hasChat ? [row, { ...row, key: "codex:a", title: "Rain" }] : [row],
        unreadable: 0,
      };
    if (cmd === "preview")
      return {
        key: args.key,
        version: "fixture",
        targets: [],
        chat: { project, messages: [{ role: "user", text: "example" }], skipped: {} },
      };
    if (cmd === "usage") return { rows: [] };
    if (cmd === "keep_running") {
      residents.push(args.enabled);
      return;
    }
    if (cmd === "bundled_notify_cli")
      return "'/Applications/Turnraft.app/Contents/Helpers/turnraft'";
    if (cmd === "desktop" && args.action === "notify") sent.push(args.text);
    if (cmd === "desk_request") {
      const r = args.req;
      if (r.op === "app_notices") {
        if (r.action === "list") return { items: pending };
        if (failAck) throw Error("Busy");
        pending = pending.filter((m) => !r.ids.includes(m.id));
        return { removed: r.ids.length };
      }
      if (r.op === "completed") return response || { until: Date.now(), keys: [], times: {} };
    }
    return {};
  });
  await page.addInitScript(() => {
    window.__TAURI__ = { core: { invoke: window.bridge } };
    if (!localStorage.getItem("desk-options"))
      localStorage.setItem("desk-options", JSON.stringify({ notify: "all" }));
    const save = Storage.prototype.setItem;
    Storage.prototype.setItem = function (k, v) {
      if (k === "desk-alerts" && window.diskFull) throw Error("Quota");
      return save.call(this, k, v);
    };
  });
  const drain = () => page.evaluate(() => pollAppNotices());
  await page.goto(pathToFileURL(resolve("ui/index.html")).href);
  await page.waitForFunction(() => alerts.length === 3 && appUnavailable);
  assert.deepEqual(sent, []);
  await click("#view-inbox");
  await click("[data-inbox=local]");
  assert.equal(await get(".inbox-events b").count(), 0);
  assert.ok((await get(".inbox-events").textContent()).includes(marker));
  assert.ok(!(await get(".inbox-events").textContent()).includes("private-value"));
  await click(".tool-heading .primary");
  const example = get(".notice-sample code");
  await example.waitFor();
  assert.ok(
    (await example.innerText()).endsWith(zh ? "--title '构建完成'" : "--title 'Build complete'"),
  );
  const source = get(".source-settings .desk-row")
    .filter({ hasText: "Build" })
    .getByRole("combobox");
  await source.click();
  await page.keyboard.press("ArrowDown");
  await page.keyboard.press("Enter");
  assert.equal(await page.evaluate(() => appPreference("Build")), "alert");
  const ignore = get(".source-settings .desk-row")
    .filter({ hasText: "Tests" })
    .getByRole("combobox");
  await ignore.click();
  await page.keyboard.press("End");
  await page.keyboard.press("Enter");
  await page.keyboard.press("Escape");
  await click(".tool-heading .secondary");
  failAck = false;
  await page.reload();
  await drain();
  assert.equal(pending.length, 0);
  assert.equal(await page.evaluate(() => alerts.length), 0);
  await page.evaluate(() => (window.diskFull = true));
  pending = [
    { app: "Build", title: "do not announce", id: "a", level: "success", time: Date.now() },
    { app: "Tests", title: "ignored", id: "b", level: "warning", time: Date.now() },
  ];
  await drain();
  assert.equal(pending.length, 2);
  assert.deepEqual(sent, []);
  await page.evaluate(() => (window.diskFull = false));
  await drain();
  assert.equal(pending.length, 0);
  assert.equal(await page.evaluate(() => alerts.length), 1);
  assert.equal(sent.length, 1);
  assert.ok(sent[0].includes("Build") && !sent[0].includes("announce"));
  await click("#view-inbox");
  await click("[data-inbox=local]");
  await click(".tool-heading .primary");
  await example.waitFor();
  await page.waitForFunction(() => !document.getElementById("item-status").textContent);
  await shot("connect-apps");
  pending = [{ app: "Editor", title: "Files saved", id: "c", level: "info", time: Date.now() }];
  await drain();
  assert.equal(await get(".source-settings [data-source=Editor]").count(), 1);
  assert.equal(await page.evaluate(() => alerts.find((m) => m.noticeId === "c").unread), true);
  await page.keyboard.press("Escape");
  await page.waitForFunction(() => !alerts.find((m) => m.noticeId === "c").unread);
  await click("[data-inbox=prefs]");
  await click("#keep-running");
  await page.waitForFunction(() => preferences.resident);
  assert.deepEqual(residents, [true]);
  await click("[data-watch=codex]");
  const start = await page.evaluate(() => watchingSince.get("codex"));
  response = {
    keys: ["codex:a"],
    until: start + 15000,
    times: { "codex:a": start + 5000 },
    unavailable: ["codex"],
  };
  await page.evaluate(() => poll());
  response = {
    keys: ["codex:a", "codex:b"],
    until: start + 33500,
    times: { "codex:a": start + 5000, "codex:b": start + 9000 },
  };
  await page.evaluate(() => poll());
  await page.evaluate(() => poll());
  assert.deepEqual(await page.evaluate(() => alerts.filter((m) => m.key).map((m) => m.key)), [
    "codex:b",
    "codex:a",
  ]);
  await click("[data-inbox=reply]");
  await get(".inbox-events button").last().click();
  await get(".inbox-events [role=alert]").waitFor();
  assert.equal(await page.evaluate(() => toolPage), "inbox");
  hasChat = true;
  await get(".inbox-events button").last().click();
  await page.waitForFunction(() => state.plan?.key === "codex:a" && toolPage === null);
  await page.evaluate(() => {
    window.diskFull = true;
    const book = PetCare.begin(ledger(), "cat", "chart", Date.now() - 61000).book;
    localStorage.setItem(PetCare.key, JSON.stringify(book));
    checkPetReminders();
  });
  assert.equal(await page.evaluate(() => !!ledger().routines.cat.task.notified), false);
  await page.reload();
  await page.waitForFunction(() => ledger().routines.cat.task.notified);
  assert.equal(await page.evaluate(() => alerts.filter((m) => m.petId).length), 1);
  assert.deepEqual(residents, [true, true]);
  await page.evaluate(() => {
    const now = Date.now();
    const hour = new Date(now).getHours();
    Object.assign(preferences, { quiet: true, quietFrom: (hour + 23) % 24, quietTo: hour });
    persistAlerts(
      Array.from({ length: 100 }, (_, i) => ({ time: now - i, text: "existing " + i, kind: "ok" })),
    );
    publishNotices([
      { text: "overnight", time: now - 3600000, kind: "reply", key: "codex:late" },
      { text: "awake", time: now, kind: "reply", key: "codex:day" },
    ]);
  });
  await page.evaluate(() => window.bridge("flush"));
  assert.equal(sent.at(-1), "awake");
  pending = [{ app: "Build", title: "late", id: "d", level: "info", time: Date.now() - 86400000 }];
  await drain();
  assert.equal(pending.length, 0);
  assert.equal(
    await page.evaluate(() =>
      JSON.parse(localStorage.getItem("desk-alerts")).some((m) => m.noticeId === "d"),
    ),
    true,
  );
  assert.equal(await page.evaluate(() => alerts.length), 100);
  assert.deepEqual(errors, []);
  await page.close();
}

(async () => {
  const browser = await chromium.launch({ executablePath: process.env.CHROME_BIN });
  try {
    for (const zh of [true, false]) {
      const home = fs.realpathSync(fs.mkdtempSync(join(tmpdir(), "tr-notices-")));
      try {
        await check(browser, home, zh);
      } finally {
        fs.rmSync(home, { recursive: true, force: true });
      }
    }
  } finally {
    await browser.close();
  }
})().catch((e) => {
  console.error(e);
  process.exitCode = 1;
});
