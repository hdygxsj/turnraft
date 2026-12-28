// Drive Stop with a deterministic barrier between two CLI writes in a temporary home.
"use strict";
const assert = require("node:assert/strict");
const { execFileSync } = require("node:child_process");
const { randomUUID } = require("node:crypto");
const fs = require("node:fs");
const { tmpdir } = require("node:os");
const { join, resolve } = require("node:path");
const { pathToFileURL } = require("node:url");
const { chromium } = require("playwright-core");
const binary = resolve(process.argv[2] || "target/debug/turnraft");
const root = fs.realpathSync(fs.mkdtempSync(join(tmpdir(), "turnraft-stop-")));
async function check(browser, en, restart = false) {
  const home = join(root, (en ? "en" : "zh") + (restart ? "-restart" : ""));
  const project = join(home, "bookstore");
  const dir = join(home, ".codex/sessions/2026/12/01");
  for (const path of [dir, project, join(home, ".claude"), join(home, ".qoder")])
    fs.mkdirSync(path, { recursive: true });
  function make(title, image = false, sensitive = false) {
    const id = randomUUID();
    const file = join(dir, "rollout-sample-" + id + ".jsonl");
    const records = [
      { type: "session_meta", payload: { id, cwd: project } },
      { type: "event_msg", payload: { type: "user_message", message: title } },
      { type: "event_msg", payload: { type: "agent_message", message: "OK" } },
    ];
    if (sensitive) records[2].payload.message = "API_KEY=private-marker-87";
    if (image)
      records.splice(2, 0, {
        type: "response_item",
        payload: {
          type: "message",
          role: "user",
          content: [
            {
              type: "input_image",
              image_url: "data:image/gif;base64,R0lGODlhAQABAIAAAAAAAP///ywAAAAAAQABAAACAUwAOw==",
            },
          ],
        },
      });
    fs.writeFileSync(file, records.map((x) => JSON.stringify(x)).join("\n"));
    return "codex:" + id;
  }
  const cli = (...args) =>
    JSON.parse(
      execFileSync(binary, [...args, "--json"], {
        cwd: home,
        env: { HOME: home, PATH: "/usr/bin:/bin" },
        timeout: 12000,
      }),
    );
  const titles = en
    ? ["Cart layout", "Apply discounts", "Review tax rates", "Collect receipts", "Payment screen"]
    : ["购物车布局", "应用折扣", "核对税率", "整理订单收据", "支付页面截图"];
  // One image at the end of the selection. Fix timestamps so both locales
  // exercise the same write order independently of directory iteration.
  const keys = titles.map((title, i) => {
    const key = make(title, i === 4);
    const file = join(dir, "rollout-sample-" + key.split(":")[1] + ".jsonl");
    fs.utimesSync(file, 1700000000, 1700000000 - i);
    return key;
  });
  const batch = ["copy-project", project, "--to", "claude"];
  const page = await browser.newPage({
    locale: en ? "en-US" : "zh-CN",
    colorScheme: en ? "dark" : "light",
    viewport: en ? { width: 820, height: 540 } : { width: 1136, height: 744 },
  });
  const errors = [];
  page.on("pageerror", (e) => errors.push(e.message));
  page.setDefaultTimeout(8000);
  const writes = [];
  const excluded = (numbers) => (numbers?.length ? ["--exclude-image", numbers.join(",")] : []);
  let attempts = 0,
    stops = 0,
    start,
    ready;
  const sent = new Promise((resolve) => {
    ready = resolve;
  });
  const barrier = new Promise((resolve) => {
    start = resolve;
  });
  function copy(item, options) {
    const args = ["copy", item.key, "--to", "claude", ...excluded(options)];
    const dry = cli(...args, "--dry-run");
    assert.equal(item.version, options ? dry.review.token : dry.version);
    const receipt = cli(...args, "--review", dry.review.token);
    writes.push(item.key);
    return { key: item.key, receipt };
  }
  await page.exposeFunction("bridge", async (cmd, args) => {
    if (cmd === "sessions") return cli("list");
    if (cmd === "preview") return cli("preview", args.key);
    if (cmd === "preview_project")
      return cli(...batch, "--dry-run", ...args.keys.flatMap((k) => ["--only", k])).items;
    if (cmd === "copy_review")
      return cli("copy", args.key, "--to", "claude", "--dry-run", ...excluded(args.excludedImages))
        .review;
    if (cmd === "inspect_image")
      return cli(
        "inspect-image",
        args.key,
        String(args.number),
        "--source-version",
        args.version,
        "--to",
        args.to,
        "--include-preview",
      );
    if (cmd === "migrate_project") {
      const { items, excludedImages } = args;
      assert.deepEqual(args.repeats, {});
      assert.deepEqual(args.hideSensitive, []);
      assert.deepEqual(excludedImages, { [keys[4]]: [1] });
      attempts++;
      const selected = items.map((i) => i.key);
      if (attempts === 1) {
        assert.deepEqual(selected, keys);
        const first = copy(items[0]);
        ready();
        await barrier;
        // A session already in progress can still finish after Stop.
        const second = copy(items[1]);
        return [first, second, ...items.slice(2).map(({ key }) => ({ key, not_started: true }))];
      }
      assert.equal(attempts, 2);
      assert.deepEqual(selected, keys.slice(2));
      return items.map((item) => copy(item, excludedImages[item.key]));
    }
    if (cmd === "stop_project_copy") {
      assert.equal(args.job, 17);
      if (!stops++) throw new Error("temporary failure");
      return true;
    }
    return {};
  });
  await page.addInitScript(() => {
    window.__TAURI__ = {
      core: {
        Channel: class {},
        invoke: (cmd, args) => {
          if (cmd !== "migrate_project") return window.bridge(cmd, args);
          window.progress = args.progress;
          return window.bridge(cmd, args.request);
        },
      },
    };
  });
  await page.goto(pathToFileURL(resolve("ui/index.html")).href);
  await page.locator("#stream article").first().waitFor();
  await page.click("#back-project");
  await page.click("#move-project");
  const choose = () => page.locator('#targets input[value="claude"]').check();
  await choose();
  await page.click("#losses .inspect-images");
  await page.click(".image-review .image-toggle");
  await page.keyboard.press("Escape");
  await page.waitForSelector("#write:enabled");
  await page.click("#write");
  const d = page.locator(".project-progress[open]");
  const stop = d.locator("button");
  await d.waitFor();
  await Promise.race([
    sent,
    new Promise((_, fail) => setTimeout(() => fail(Error("No initial write")), 4000).unref()),
  ]);
  const update = (created) =>
    page.evaluate(
      (n) => window.progress.onmessage({ job: 17, total: 5, created: n, previous: 0, failed: 0 }),
      created,
    );
  await update(1);
  assert.equal(await d.locator("progress").evaluate((n) => n.value), 1);
  await update(0);
  assert.equal(await d.locator("strong").innerText(), "1 / 5");
  const text = await d.innerText();
  for (const title of titles) assert(!text.includes(title));
  const shot = async (name, dialog) => {
    assert(
      await dialog.evaluate(
        (el) => el.scrollHeight <= el.clientHeight + 1 && el.scrollWidth <= el.clientWidth + 1,
      ),
    );
    if (process.env.BATCH_STOP_SCREENSHOTS) {
      await page.mouse.move(0, 0);
      await page.screenshot({
        path: resolve("target/batch-" + name + "-" + (en ? "en" : "zh") + ".png"),
        animations: "disabled",
      });
    }
  };
  await shot("progress", d);
  await page.keyboard.press("Escape");
  assert(await d.isVisible());
  assert.equal(stops, 0);
  await page.evaluate(() => window.batchCloseRequested());
  assert.match(await d.innerText(), en ? /before closing/ : /关闭窗口/);
  await stop.click();
  await d.getByText(en ? /Try again/ : /重试/).waitFor();
  assert(await stop.isEnabled());
  await stop.click();
  await d.getByText(en ? /Waiting for/ : /正在等待/).waitFor();
  assert(await stop.isDisabled());
  assert.equal(stops, 2);
  start();
  const report = page.locator("#report[open]");
  await report.waitFor();
  await update(4);
  assert.equal(await page.locator(".project-progress").count(), 0);
  assert.match(await report.innerText(), en ? /Copying stopped/ : /复制已停止/);
  assert.equal(await report.locator(".result-row.pending").count(), 3);
  assert.equal(await report.locator(".result-row button").count(), 2);
  assert.deepEqual(writes, keys.slice(0, 2));
  await shot("stopped", report);
  const pendingStorage = () =>
    page.evaluate(() =>
      Object.entries(localStorage).filter(([key]) => key.startsWith("turnraft.pending.v1.")),
    );
  const saved = await pendingStorage();
  assert.equal(saved.length, 1);
  for (const value of [project, ...titles, ...keys, "data:image", "token", "receipt"])
    assert(!JSON.stringify(saved).includes(value));
  const entries = JSON.parse(saved[0][1]);
  assert.equal(entries.length, 3);
  assert.deepEqual(
    entries.flatMap((e) => e.numbers),
    [1],
  );
  if (restart) {
    await page.keyboard.press("Escape");
    await page.waitForSelector(".pending-copy");
    await page.click("#move-project");
    await choose();
    await page.waitForSelector("#write:enabled");
    assert.match(await page.innerText("#losses"), en ? /1 image excluded/ : /1 张图片由你排除/);
    await page.keyboard.press("Escape");
    make(en ? "New session" : "新会话");
    await page.click("#reload");
    await page.waitForSelector("#reload:enabled");
    assert.equal(await page.locator("#project-items input").count(), 8);
    assert.equal(
      await page.locator("#project-items input:checked").count(),
      3,
      "Refresh must not expand the pending selection",
    );
  }
  if (en) {
    const path = join(dir, "rollout-sample-" + keys[4].split(":")[1] + ".jsonl");
    fs.appendFileSync(
      path,
      "\n" +
        JSON.stringify({
          type: "event_msg",
          payload: { type: "agent_message", message: "Another turn" },
        }),
    );
  }
  if (restart) {
    const reopen = async () => {
      await page.reload();
      await page.locator("#stream article").first().waitFor();
      await page.click("#back-project");
      await page.waitForSelector(".pending-copy");
    };
    const file = join(dir, "rollout-sample-" + keys[3].split(":")[1] + ".jsonl");
    fs.renameSync(file, file + ".moved");
    await reopen();
    assert.match(await page.innerText(".pending-copy small"), /2/);
    assert.equal(await page.locator(".pending-label").count(), 2);
    await page.click(".review-pending");
    await page.waitForSelector("#write:enabled");
    assert.equal(await page.locator("#project-items input:checked").count(), 2);
    assert.equal(await page.locator("#targets input").count(), 1);
    await page.keyboard.press("Escape");
    assert.deepEqual(await pendingStorage(), saved);
    fs.renameSync(file + ".moved", file);
    await reopen();
    assert.equal(await page.locator(".pending-copy small").count(), 0);
    assert.equal(await page.locator(".pending-label").count(), 3);
    await shot("pending", page.locator("#project-panel"));
    await page.click("#exit-batch");
    await page.fill("#search", "not-in-this-catalog");
    await page.click("#pending-list");
    await page.click(".pending-overview .review-active");
    assert.equal(await page.inputValue("#search"), "");
  } else await page.click("#retry-project");
  await page.waitForSelector("#confirm[open]");
  const checked = await page
    .locator("#project-items input:checked")
    .evaluateAll((ns) => ns.map((n) => n.value));
  assert.deepEqual(checked.sort(), keys.slice(2).sort());
  await choose();
  await page.waitForSelector("#write:enabled");
  assert.equal(attempts, 1);
  if (en) {
    assert.match(await page.innerText("#description"), /deselected/);
    assert.equal(await page.locator(".source-changed:visible").count(), 1);
    assert.equal(await page.locator(".fresh-all:visible").count(), 0);
    assert.match(await page.innerText("#write"), /2 copies/);
    await page.keyboard.press("Escape");
    if (restart) {
      await page.click(".clear-pending");
      await page.keyboard.press("Escape");
      assert.deepEqual(await pendingStorage(), saved);
      await page.click(".clear-pending");
      await page.click(".desk-sheet[open] .primary");
      await page.waitForSelector(".pending-copy", { state: "detached" });
      assert.deepEqual(await pendingStorage(), []);
      assert(await page.locator("#pending-list").isHidden());
      assert.deepEqual(writes, keys.slice(0, 2));
      assert.equal(cli("list").sessions.length, 8);
    }
  } else {
    assert.match(await page.innerText("#losses"), /1 张图片由你排除/);
    await page.click("#write");
    await report.waitFor();
    assert.equal(await report.locator(".pending").count(), 0);
    assert(await report.locator("#retry-project").isHidden());
    assert.deepEqual(writes, keys);
    assert.deepEqual(await pendingStorage(), []);
    const copies = cli("list").sessions.filter((r) => r.app === "claude");
    assert.equal(copies.length, keys.length);
    const screenshot = copies.find((r) => r.title === titles[4]);
    assert(
      !JSON.stringify(cli("preview", screenshot.key).chat.messages).includes('"kind":"image"'),
    );
  }
  assert.deepEqual(errors, []);
  await page.close();
  console.log(
    en ? "en" : "zh",
    restart ? "reopened" : "immediate",
    "batch progress, stop, pending selection, image exclusions and retry passed",
  );
}
async function main() {
  const browser = await chromium.launch({
    executablePath:
      process.env.CHROME_BIN || "/Applications/Google Chrome.app/Contents/MacOS/Google Chrome",
    headless: true,
  });
  try {
    for (const restart of [false, true])
      for (const en of [false, true]) await check(browser, en, restart);
  } finally {
    await browser.close();
  }
}
main()
  .catch((e) => {
    console.error(e);
    process.exitCode = 1;
  })
  .finally(() => fs.rmSync(root, { recursive: true, force: true }));
