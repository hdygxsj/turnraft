// Drive project selection against a synthetic catalog without touching user sessions.
"use strict";
const assert = require("node:assert/strict");
const { resolve } = require("node:path");
const { pathToFileURL } = require("node:url");
const { chromium } = require("playwright-core");

async function check(browser, en) {
  const page = await browser.newPage({
    locale: en ? "en-US" : "zh-CN",
    colorScheme: en ? "dark" : "light",
    viewport: en ? { width: 820, height: 540 } : { width: 1136, height: 744 },
    timezoneId: "Asia/Shanghai",
  });
  page.setDefaultTimeout(4000);
  const errors = [],
    requests = [],
    writes = [];
  page.on("pageerror", (e) => errors.push(e.message));
  const project = "/work/bookstore";
  const rows = [
    ["codex", "核对订单金额", "Check order totals"],
    ["claude", "加快书单搜索", "Speed up book search"],
    ["codex", "订单取消后返还优惠券", "Refund coupons on order cancellation"],
    ["opencode", "更新封面缓存", "Refresh the cover cache"],
    ["claude", "添加订单筛选", "Filter orders by date"],
    ["cursor", "修复搜索栏焦点", "Fix search focus"],
    ["codex", "导出订单明细", "Export order details"],
    ["codex", "搜索排序", "Sort search results"],
  ].map(([app, zh, english], n) => ({
    project: n === 7 ? "/other/bookstore" : project,
    key: app + ":" + n,
    app,
    title: en ? english : zh,
    updated: 1781571000000 - 86400000 * n,
  }));
  await page.exposeFunction("bridge", (cmd, args) => {
    if (cmd === "sessions") return { sessions: rows, unreadable: 0 };
    if (cmd === "preview") {
      const row = rows.find((r) => r.key === args.key);
      return {
        ...row,
        targets: [],
        chat: {
          project: row.project,
          skipped: {},
          messages: [{ role: "user", text: row.title }],
        },
      };
    }
    if (cmd === "preview_project") {
      requests.push({ project: args.project, keys: args.keys });
      return args.keys.map((key) => ({
        key,
        version: "a".repeat(64),
        targets: ["opencode"],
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
  await page.addInitScript(() => {
    window.previewChannels = [];
    window.stopJobs = [];
    window.__TAURI__ = {
      core: {
        Channel: class {},
        async invoke(cmd, args) {
          if (cmd === "stop_project_copy") {
            window.stopJobs.push(args.job);
            if (window.stopJobs.length === 1) throw Error("Delivery failed");
            return args.job === 21;
          }
          if (cmd !== "preview_project") return window.bridge(cmd, args);
          const { project, keys, progress } = args;
          const result = await window.bridge(cmd, { project, keys });
          window.previewChannels.push(progress);
          switch (window.previewChannels.length) {
            case 1:
            case 2: {
              // Keep progress delivery and worker completion independently controllable.
              const cancelled = await new Promise((resolve) => {
                window.finishPreview = resolve;
              });
              return cancelled ? null : result;
            }
            case 3:
              return result.slice(1);
            case 4:
              return [...result.slice(1), result.at(-1)];
            default:
              return result;
          }
        },
      },
    };
  });
  await page.goto(pathToFileURL(resolve("ui/index.html")).href);
  const field = page.locator("#batch-search");
  const all = page.locator("#check-all");
  const visible = page.locator("#project-items input:visible");
  // Read the complete selection through the review control. Rows outside the
  // current filter no longer need to exist in the DOM.
  const selected = async () => {
    await page.click("#selection");
    const keys = await page
      .locator("#project-items input:checked")
      .evaluateAll((nodes) => nodes.map((n) => n.value));
    await page.click("#back-filters");
    return keys;
  };
  const layout = async () => {
    const overflow = await page.evaluate(() =>
      [
        ...document.querySelectorAll(
          "#project-panel, #batch-filters, .project-tools, .project-actions, #project-items",
        ),
      ]
        .filter((n) => n.scrollWidth > n.clientWidth + 1)
        .map((n) => n.id || n.className),
    );
    assert.deepEqual(overflow, []);
    assert.ok(
      await page
        .locator("#move-project")
        .evaluate((n) => n.getBoundingClientRect().bottom <= innerHeight),
    );
  };
  const order = en ? "order" : "订单",
    search = en ? "search" : "搜索";
  await page.click("#back-project");
  await all.uncheck();
  await page.keyboard.press("Control+f");
  assert.ok(await field.evaluate((n) => document.activeElement === n));
  await field.fill(search);
  assert.equal(await visible.count(), 2);
  await all.check();
  await field.fill(order);
  await visible.first().click();
  await visible.nth(2).click({ modifiers: ["Shift"] });
  const keys = ["codex:0", "claude:1", "codex:2", "claude:4", "cursor:5"];
  assert.deepEqual(await selected(), keys);
  assert.equal(await all.evaluate((n) => n.indeterminate), true);
  assert.match(await page.innerText("#outside-selection"), /2/);
  await layout();
  await page.screenshot({
    path: "target/batch-filters-" + (en ? "en" : "zh") + ".png",
    animations: "disabled",
  });
  const progress = page.locator(".project-progress[open]");
  const cancel = progress.locator("button");
  const update = (channel, job, checked) =>
    page.evaluate(
      ([index, id, n]) =>
        window.previewChannels[index].onmessage({ job: id, checked: n, total: 5 }),
      [channel, job, checked],
    );
  const stopped = async () => {
    await progress.waitFor({ state: "detached" });
    assert.equal(await page.locator("#confirm[open], #report[open], #error[open]").count(), 0);
    assert.ok(
      await page
        .locator("#move-project")
        .evaluate((b) => b === document.activeElement && !b.disabled),
    );
    assert.equal(await field.inputValue(), order);
    assert.deepEqual(await selected(), keys);
    assert.deepEqual(writes, []);
  };
  await page.click("#move-project");
  await progress.waitFor();
  await page.waitForFunction(() => window.previewChannels.length === 1);
  await update(0, 21, 3);
  await update(0, 21, 1);
  await update(0, 22, 5);
  assert.equal(await progress.locator("strong").innerText(), "3 / 5");
  assert.equal(await progress.locator("progress").evaluate((n) => n.value), 3);
  const status = await progress.innerText();
  for (const r of rows) assert(!status.includes(r.title) && !status.includes(r.key));
  assert(!status.includes(project));
  await page.mouse.move(0, 0);
  await page.screenshot({
    path: "target/batch-preview-" + (en ? "en" : "zh") + ".png",
    animations: "disabled",
  });
  await page.evaluate(() => window.batchCloseRequested());
  assert.match(await progress.innerText(), en ? /before closing/ : /关闭窗口/);
  await cancel.click();
  await progress.getByText(en ? /Try again/ : /重试/).waitFor();
  await cancel.click();
  assert.ok(await cancel.isDisabled());
  await page.evaluate(() => window.finishPreview(true));
  await stopped();

  // Cancel before the first progress packet. Even if the worker already
  // completed, the late plan must not open the destination dialog.
  await page.click("#move-project");
  await progress.waitFor();
  await page.waitForFunction(() => window.previewChannels.length === 2);
  await page.keyboard.press("Escape");
  await update(0, 21, 5);
  assert.equal(await progress.locator("strong").innerText(), "0 / 5");
  await update(1, 22, 0);
  await update(1, 22, 5);
  assert.deepEqual(await page.evaluate(() => window.stopJobs), [21, 21, 22]);
  await page.evaluate(() => window.finishPreview(false));
  await stopped();

  for (let i = 0; i < 2; i++) {
    await page.click("#move-project");
    await page.locator("#error[open]").waitFor();
    assert.match(await page.innerText("#error-text"), en ? /does not match/ : /不一致/);
    await page.keyboard.press("Escape");
    await page.locator("#batch-search").waitFor();
    assert.deepEqual(await selected(), keys);
    assert.deepEqual(writes, []);
  }

  await page.click("#move-project");
  await page.waitForSelector("#confirm[open]");
  assert.deepEqual(requests.at(-1), { project, keys });
  assert.match(await page.innerText("#description"), en ? /2 outside/ : /2 条不在/);
  await page.keyboard.press("Escape");
  await page.click("#archive-selection");
  await page.waitForSelector(".desk-sheet[open]");
  await page.keyboard.press("Escape");
  await page.click("#selection");
  assert.equal(await visible.count(), 5);
  // The removed row detaches immediately, so check its replacement by ID.
  await visible.nth(1).click();
  assert.equal(await page.evaluate(() => document.activeElement.value), "codex:2");
  assert.equal(await visible.count(), 4);
  await page.click("#back-filters");
  assert.equal(await field.inputValue(), order);
  await page.click("#batch-agent");
  await page.locator("#picker-list [role=option]").filter({ hasText: "Codex" }).click();
  assert.equal(await visible.count(), 3);
  await all.check();
  await all.uncheck();
  assert.deepEqual(await selected(), ["claude:4", "cursor:5"]);
  await page.click("#only-matches");
  const codex = ["codex:0", "codex:2", "codex:6"];
  assert.deepEqual(await selected(), codex);
  await page.locator(".session-entry:visible button").first().click();
  await page.click("#back-project");
  assert.equal(await field.inputValue(), order);
  assert.equal(await visible.count(), 3);
  rows.unshift({ ...rows[0], key: "codex:8" });
  await page.click("#reload");
  await page.waitForSelector("#reload:enabled");
  assert.equal(await visible.count(), 4);
  assert.deepEqual(await selected(), codex);
  await field.fill("zzz");
  assert.equal(await all.isDisabled(), true);
  assert.equal(await page.isVisible("#batch-empty"), true);
  await field.press("Escape");
  assert.equal(await visible.count(), 4);
  await page.click("#exit-batch");
  await page.fill("#search", search);
  await page.click("#back-project");
  assert.equal(await field.inputValue(), search);
  assert.deepEqual(await selected(), ["claude:1", "cursor:5"]);
  await field.fill(order);
  await visible.first().check();
  await page.click("#archive-selection");
  await page.click(".desk-sheet[open] .primary");
  await page.waitForSelector("#project-panel", { state: "hidden" });
  const archived = await page.evaluate(() =>
    JSON.parse(localStorage.getItem("turnraft.library.v1")),
  );
  assert.deepEqual(
    archived.filter(([, r]) => r.archived).map(([k]) => k),
    ["codex:8", "claude:1", "cursor:5"],
  );
  assert.deepEqual(errors, []);
  assert.deepEqual(writes, []);
  await page.close();
  console.log(en ? "en" : "zh", "filtered ranges, review, preview, refresh and archive passed");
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
