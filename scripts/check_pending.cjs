// Exercise cross-project navigation independently of the native file formats.
// check_project_stop.cjs covers the actual CLI receipts and image exclusions.
"use strict";
const assert = require("node:assert/strict");
const { createHash } = require("node:crypto");
const { resolve } = require("node:path");
const { pathToFileURL } = require("node:url");
const { chromium } = require("playwright-core");
const prefix = "turnraft.pending.v1.";
const hash = (...values) => createHash("sha256").update(JSON.stringify(values)).digest("hex");
const a = "/work/bookstore",
  b = "/examples/bookstore",
  c = "/work/reading-notes";
const storageKey = (path) => prefix + hash(path);
const version = "a".repeat(64);
const record = (path, key, to = "claude") => ({
  to,
  id: hash(path, key),
  version,
  numbers: [],
  hiding: false,
});

async function check(browser, en) {
  const page = await browser.newPage({
    locale: en ? "en-US" : "zh-CN",
    colorScheme: en ? "dark" : "light",
    viewport: en ? { width: 820, height: 540 } : { width: 1136, height: 744 },
  });
  page.setDefaultTimeout(5000);
  const errors = [],
    requests = [],
    writes = [];
  page.on("pageerror", (e) => errors.push(e.message));
  const session = (project, n, title) => ({
    project,
    key: "codex:" + n,
    app: "codex",
    title,
    updated: 1781571000000,
  });
  let rows = [
    session(b, 1, en ? "Reading lists" : "书单收藏"),
    session(a, 2, en ? "Checkout totals" : "核对订单金额"),
    session(a, 3, en ? "Book covers" : "封面加载"),
    session(a, 4, en ? "Apply discounts" : "应用折扣"),
    session(a, 5, en ? "New arrivals" : "新书上架"),
    session(c, 6, en ? "Sync bookmarks" : "同步书签"),
  ];
  const settings = {
    "turnraft.library.v1": JSON.stringify([["codex:4", { archived: true }]]),
    [storageKey(b)]: JSON.stringify([record(b, "codex:1", "opencode")]),
    [storageKey(a)]: JSON.stringify([
      record(a, "codex:2"),
      record(a, "codex:3"),
      record(a, "codex:4"),
      record(a, "codex:missing"),
      record(a, "codex:3", "opencode"),
    ]),
    [storageKey(c)]: JSON.stringify([record(c, "codex:6")]),
  };
  await page.exposeFunction("bridge", (cmd, args) => {
    if (cmd === "sessions") return { sessions: rows, unreadable: 0 };
    if (cmd === "preview") {
      const row = rows.find((r) => r.key === args.key);
      return {
        ...row,
        targets: [],
        chat: { project: row.project, skipped: {}, messages: [{ role: "user", text: row.title }] },
      };
    }
    if (cmd === "preview_project") {
      requests.push({ project: args.project, keys: args.keys });
      return args.keys.map((key) => ({
        key,
        version,
        targets: ["claude", "opencode"],
        count: 1,
        skipped: {},
        preservation: {},
        copies: {},
        originals: {},
        duplicates: {},
        listed: {},
      }));
    }
    if (cmd.startsWith("migrate")) writes.push(args);
    return {};
  });
  await page.addInitScript((settings) => {
    window.__TAURI__ = { core: { invoke: window.bridge, Channel: class {} } };
    for (const [key, value] of Object.entries(settings)) localStorage.setItem(key, value);
  }, settings);
  await page.goto(pathToFileURL(resolve("ui/index.html")).href);
  await page.waitForSelector("#stream article");
  const list = page.locator(".pending-overview[open]");
  const open = async () => {
    await page.click("#pending-list");
    await list.locator(".pending-folder").first().waitFor();
  };
  const folder = (path) =>
    list.locator(".pending-folder").filter({ has: page.getByText(path, { exact: true }) });
  const chosen = () =>
    page
      .locator("#project-items input:checked")
      .evaluateAll((items) => items.map((n) => n.value).sort());
  const refresh = async () => {
    await page.click("#reload");
    await page.waitForSelector("#reload:enabled");
  };
  const escape = () => page.keyboard.press("Escape");
  assert.match(await page.innerText("#pending-list"), /7/);
  await open();
  const claude = folder(a).locator(".pending-route").filter({ hasText: "Claude Code" });
  assert.equal(await list.locator(".pending-folder").count(), 3);
  assert.match(await claude.locator(".review-active").innerText(), /2/);
  assert.match(await claude.locator(".review-archived").innerText(), /1/);
  assert.match(await claude.locator(".pending-missing").innerText(), /1/);
  assert(
    await list.evaluate((node) =>
      [node, ...node.querySelectorAll(".desk-body,.pending-route")].every(
        (n) => n.scrollWidth <= n.clientWidth + 1,
      ),
    ),
  );
  if (process.env.BATCH_STOP_SCREENSHOTS) {
    await page.mouse.move(0, 0);
    await page.screenshot({
      path: resolve("target/pending-list-" + (en ? "en" : "zh") + ".png"),
      animations: "disabled",
    });
  }
  await claude.locator(".review-archived").click();
  await page.waitForSelector("#write:enabled");
  assert.equal(await page.getAttribute("#archives", "aria-pressed"), "true");
  assert.deepEqual(await chosen(), ["codex:4"]);
  assert.deepEqual(requests.pop(), { project: a, keys: ["codex:4"] });
  await escape();
  await page.click("#archives");
  await page.waitForSelector("#stream article");
  assert.equal(await page.getAttribute("#cwd", "title"), b);
  await open();
  await claude.locator(".review-active").click();
  await page.waitForSelector("#write:enabled");
  assert.deepEqual(await chosen(), ["codex:2", "codex:3"]);
  assert.deepEqual(requests.pop(), { project: a, keys: ["codex:2", "codex:3"] });
  assert.equal(await page.locator("#targets input:checked").inputValue(), "claude");
  await escape();
  rows = rows.filter((r) => r.key !== "codex:2");
  await refresh();
  assert.deepEqual(await chosen(), ["codex:3"]);
  rows = rows.filter((r) => r.project !== a);
  await refresh();
  assert(await page.locator("#project-panel").isHidden());
  assert.equal(await page.getAttribute("#cwd", "title"), b);
  await open();
  const orphan = list.locator(".pending-folder").filter({ hasText: hash(a).slice(-8) });
  assert.equal(await orphan.locator(".review-active,.review-archived").count(), 0);
  const clear = orphan
    .locator(".pending-route")
    .filter({ hasText: "Claude Code" })
    .locator(".clear-pending");
  await clear.click();
  await escape();
  assert.equal(
    await page.evaluate((k) => localStorage.getItem(k), storageKey(a)),
    settings[storageKey(a)],
  );
  await clear.click();
  await page.click(".desk-sheet:not(.pending-overview)[open] .primary");
  await page.waitForSelector(".desk-sheet:not(.pending-overview)[open]", { state: "detached" });
  assert.equal(await orphan.locator(".pending-route").count(), 1);
  assert.match(await page.innerText("#pending-list"), /3/);
  // Another window edited the local selection. Never act on the stale dialog.
  await page.evaluate((k) => localStorage.removeItem(k), storageKey(b));
  await folder(b).locator(".review-active").click();
  await list.locator(".desk-error").waitFor();
  assert.equal(requests.length, 0);
  await escape();
  await page.evaluate((k) => localStorage.setItem(k, ""), storageKey(b));
  await refresh();
  await page.click("#back-project");
  await page.click("#move-project");
  await page.locator('#targets input[value="claude"]').check();
  assert(await page.locator("#write").isDisabled());
  assert.equal(await page.locator(".source-changed:visible").count(), 1);
  assert.match(await page.innerText("#description"), en ? /could not be read/ : /无法读取/);
  await escape();
  await open();
  const damaged = folder(b);
  assert.equal(await damaged.locator(".review-active").count(), 0);
  await damaged.locator(".clear-pending").click();
  await page.click(".desk-sheet:not(.pending-overview)[open] .primary");
  await damaged.waitFor({ state: "detached" });
  assert.equal(await page.evaluate((k) => localStorage.getItem(k), storageKey(b)), null);
  await folder(c).locator(".review-active").click();
  await page.waitForSelector("#write:enabled");
  await page.evaluate((k) => localStorage.removeItem(k), storageKey(c));
  await page.click("#write");
  await page.waitForSelector("#error[open]");
  assert.match(await page.innerText("#error-text"), /待处理记录已变化|Pending copies changed/);
  assert.deepEqual(errors, []);
  assert.deepEqual(writes, []);
  await page.close();
  console.log(
    en ? "en" : "zh",
    "project scopes, archives, refresh, missing sources and stale pending lists passed",
  );
}
(async () => {
  const browser = await chromium.launch({
    executablePath:
      process.env.CHROME_BIN || "/Applications/Google Chrome.app/Contents/MacOS/Google Chrome",
  });
  try {
    for (const en of [false, true]) await check(browser, en);
  } finally {
    await browser.close();
  }
})().catch((error) => {
  console.error(error);
  process.exitCode = 1;
});
