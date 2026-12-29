// Exercise the real UI in a fresh browser profile. No desktop notifications
// or agent homes are used. The SQLite/JSONL readers have separate Rust tests.
"use strict";
const assert = require("node:assert/strict");
const { chromium } = require("playwright-core");
const { resolve } = require("node:path");
const { pathToFileURL } = require("node:url");
const fs = require("node:fs");
const cat = "data:image/png;base64," + fs.readFileSync("ui/paper-cat.png").toString("base64");
const bird = {
  meta: require("../skills/turnraft-pet/assets/example/pet.json"),
  src:
    "data:image/png;base64," +
    fs.readFileSync("skills/turnraft-pet/assets/example/spritesheet.png").toString("base64"),
};

async function check(browser, compact) {
  const lang = compact ? "en" : "zh";
  const page = await browser.newPage({
    locale: compact ? "en-US" : "zh-CN",
    colorScheme: compact ? "dark" : "light",
    reducedMotion: compact ? "reduce" : "no-preference",
    timezoneId: "Asia/Shanghai",
    viewport: compact ? { width: 820, height: 540 } : { width: 1120, height: 800 },
  });
  const errors = [],
    notifications = [],
    actions = [];
  page.on("pageerror", (error) => errors.push(String(error)));
  page.setDefaultTimeout(5000);
  const now = Date.parse("2026-06-15T02:00:00Z");
  await page.clock.setFixedTime(now);
  let pending = [];
  await page.exposeFunction("bridge", async (cmd, args) => {
    if (cmd === "sessions") return { sessions: [], unreadable: 0 };
    if (cmd === "usage") return { rows: [], unreadable: 0 };
    if (cmd === "desktop") actions.push(args.action);
    if (cmd === "desktop" && args.action === "notify") notifications.push(args.text);
    if (cmd === "pet_command" && args.req.op === "list") return { items: [], warnings: [] };
    if (cmd === "pet_command" && args.req.op === "load")
      return args.req.id === "bird"
        ? bird
        : {
            meta: { rows: 1, columns: 1, states: { idle: { row: 0, frames: 1, fps: 1 } } },
            src: cat,
          };
    if (cmd === "desk_request" && args.req.op === "completed") {
      const selected = (k) => args.req.agents.includes(k.split(":")[0]);
      const keys = pending.filter(selected);
      pending = pending.filter((k) => !selected(k));
      return { keys, until: now + 1 };
    }
    return {};
  });
  await page.addInitScript(() => {
    window.__TAURI__ = { core: { invoke: window.bridge } };
  });
  const get = (selector) => page.locator(selector);
  const click = (selector) => get(selector).click();
  const screenshot = async (name) => {
    assert.deepEqual(errors, []);
    assert.ok(await get("#workspace").evaluate((e) => e.scrollWidth <= e.clientWidth + 1));
    await page.screenshot({ path: "target/" + name + "-" + lang + ".png", animations: "disabled" });
  };
  try {
    await page.goto(pathToFileURL(resolve("ui/index.html")).href);
    await click("#view-inbox");
    await click("[data-inbox=prefs]");
    assert.equal(await get("[data-watch][aria-pressed=true]").count(), 0);
    await click("[data-watch=codex]");
    await click("[data-watch=opencode]");
    await click("[data-watch=new-qoder]");
    await click("#section-prefs .desk-picker >> nth=0");
    await page.keyboard.press("ArrowDown");
    await page.keyboard.press("Enter");
    assert.equal(await page.evaluate(() => preferences.notify), "all");
    await click("#section-prefs .desk-check input >> nth=0");
    await screenshot("app-alerts");
    pending = ["codex:one", "claude:disabled", "codex:one", "opencode:two"];
    await page.evaluate(() => poll());
    await page.waitForFunction(() => alerts.length === 2);
    assert.equal(
      await page.evaluate(() => quietNow(22) && quietNow(7) && !quietNow(8) && !quietNow(21)),
      true,
    );
    await page.waitForFunction(
      () => document.querySelector("[data-inbox=reply] small").textContent === "2",
    );
    assert.equal(notifications.length, 1);
    assert.equal(await get("[data-watch=codex]").getAttribute("aria-pressed"), "true");
    await click("#view-pets");
    await click("[data-step='0']");
    await click("[data-step='1']");
    await click("[data-step='2']");
    await click("[data-start=chart]");
    await click("#view-inbox");
    await page.clock.setFixedTime(now + 61000);
    await page.reload();
    await click("#view-inbox");
    await get("[data-kind=pet]").waitFor();
    await page.reload();
    await click("#view-inbox");
    assert.equal(await get("[data-kind=pet]").count(), 1);
    await screenshot("inbox");
    await click("[data-kind=pet] button");
    await click(".routine-task .primary");
    await click("[data-routine=care]");
    await click(".wish-toggle");
    await get('[data-item-charm=star][aria-pressed="true"]').waitFor();
    await click("[data-item-charm=star]");
    assert.equal(await get(".pet-character").getAttribute("data-charm"), "");
    await click("[data-item-charm=star]");
    assert.equal(await get(".pet-character").getAttribute("data-charm"), "star");
    assert.equal(await get(".wish-step:disabled").count(), 3);
    await page.evaluate(() => (document.getElementById("workspace").scrollTop = 0));
    await screenshot("pet-wishes");
    await page.clock.setFixedTime(now + 13 * 3600000);
    pending = ["new-qoder:quiet"];
    await page.evaluate(() => poll());
    assert.equal(notifications.length, 2);
    await click("#view-inbox");
    assert.equal(await get("[data-kind=reply]").count(), 3);
    await click("[data-inbox=pet]");
    assert.equal(await get(".inbox-events > div").count(), 1);
    await click("#workspace .tool-heading button");
    await click("[data-inbox=all]");
    assert.equal(await get(".inbox-events > div").count(), 3);
    await page.goto(pathToFileURL(resolve("ui/pet.html")).href);
    await page.evaluate(() =>
      window.speak(JSON.stringify({ text: "Ready", route: "attributes", state: "success" })),
    );
    await click("#bubble");
    await page.waitForFunction(
      () => document.getElementById("pet-charm").getAttribute("data-charm") === "star",
    );
    assert.ok(actions.includes("attributes"));
    await page.evaluate(() =>
      window.speak(JSON.stringify({ text: "Codex", route: "focus", state: "reply" })),
    );
    await get("#bubble").press("Enter");
    await page.evaluate(() => window.pausePet());
    assert.ok(actions.includes("focus"));
    assert.deepEqual(errors, []);
  } catch (e) {
    console.error(errors);
    console.error((await get("body").innerText()).slice(-450));
    throw e;
  } finally {
    await page.close();
  }
}
(async () => {
  const browser = await chromium.launch({ executablePath: process.env.CHROME_BIN });
  try {
    for (const compact of [false, true]) await check(browser, compact);
  } finally {
    await browser.close();
  }
})().catch((e) => {
  console.error(e);
  process.exitCode = 1;
});
