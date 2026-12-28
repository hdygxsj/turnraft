// A real, isolated catalog. Do not infer whole-project selection from the DOM.
"use strict";
const assert = require("node:assert/strict");
const { execFileSync } = require("node:child_process");
const { createHash, randomUUID } = require("node:crypto");
const fs = require("node:fs");
const { tmpdir } = require("node:os");
const { join, resolve } = require("node:path");
const { pathToFileURL } = require("node:url");
const { chromium } = require("playwright-core");
const bin = resolve(process.argv[2] || "target/debug/turnraft");
const home = fs.realpathSync(fs.mkdtempSync(join(tmpdir(), "turnraft-scale-")));
const project = join(home, "bookstore");
const dir = join(home, ".codex/sessions/2026/06/15");
const count = 5000;
const mid = count / 2;
const keys = [],
  sources = [];
function add(i) {
  const id = randomUUID();
  const file = join(dir, "rollout-demo-" + id + ".jsonl");
  const msg = (i % 2 ? "Search" : "Order") + " #" + i;
  const data = [
    { type: "session_meta", payload: { id, cwd: project } },
    { type: "event_msg", payload: { type: "user_message", message: msg } },
    { type: "event_msg", payload: { type: "agent_message", message: "Answer " + i } },
  ]
    .map((x) => JSON.stringify(x))
    .join("\n");
  fs.writeFileSync(file, data);
  fs.utimesSync(file, 1700000000, 1700000000 - i);
  keys.push("codex:" + id);
  sources.push({ file, data, msg });
}
function cli(...args) {
  return JSON.parse(
    execFileSync(bin, [...args, "--json"], {
      cwd: home,
      env: { HOME: home, PATH: "/usr/bin:/bin" },
      timeout: 60000,
      maxBuffer: 12 * 1024 * 1024,
    }),
  );
}

async function check(browser) {
  for (const path of [dir, project, join(home, ".claude")]) fs.mkdirSync(path, { recursive: true });
  for (let i = 0; i < count; i++) add(i);
  const page = await browser.newPage({
    locale: "en-US",
    colorScheme: "dark",
    viewport: { width: 820, height: 540 },
  });
  page.setDefaultTimeout(20000);
  const errors = [],
    previews = [],
    writes = [];
  page.on("pageerror", (e) => errors.push(e.message));
  const indices = [0, mid, count - 1];
  const expected = indices.map((i) => keys[i]);
  const batch = ["copy-project", project, "--from", "codex", "--to", "claude"];
  const only = expected.flatMap((key) => ["--only", key]);
  let items;
  await page.exposeFunction("bridge", (cmd, args) => {
    if (cmd === "sessions") return cli("list");
    if (cmd === "preview") return cli("preview", args.key);
    if (cmd === "preview_project") {
      previews.push(args);
      assert.equal(args.project, project);
      assert.deepEqual(args.keys, expected);
      items = cli(...batch, ...only, "--dry-run").items;
      return items;
    }
    if (cmd === "migrate_project") {
      const req = args.request;
      writes.push(req);
      assert.deepEqual(
        req.items,
        items.map(({ key, version }) => ({ key, version })),
      );
      assert.deepEqual(
        req.items.map((r) => r.key),
        expected,
      );
      assert.equal(req.project, project);
      assert.equal(req.to, "claude");
      assert.deepEqual(req.repeats, {});
      assert.deepEqual(req.hideSensitive, []);
      assert.deepEqual(req.excludedImages, {});
      return cli(...batch, ...req.items.flatMap(({ key }) => ["--only", key])).results;
    }
    return {};
  });
  const hash = (...parts) => createHash("sha256").update(JSON.stringify(parts)).digest("hex");
  const pending = [
    "turnraft.pending.v1." + hash(project),
    JSON.stringify([
      {
        to: "opencode",
        id: hash(project, keys[mid]),
        version: "a".repeat(64),
        numbers: [],
        hiding: false,
      },
    ]),
  ];
  await page.addInitScript(([key, value]) => {
    localStorage.setItem(key, value);
    window.__TAURI__ = { core: { invoke: window.bridge, Channel: class {} } };
  }, pending);
  await page.goto(pathToFileURL(resolve("ui/index.html")).href);
  await page.waitForSelector("#back-project:visible");
  // Timings include synchronous event handling and layout, not IPC or paint.
  // Keep timing informational. The DOM bound is independent of CI host load.
  const timing = await page.evaluate(() => {
    function time(fn) {
      const start = performance.now();
      fn();
      document.body.getBoundingClientRect();
      return Math.round(performance.now() - start);
    }
    const open = time(() => document.getElementById("back-project").click());
    const nodes = document.querySelectorAll("#project-items *").length;
    const field = document.getElementById("batch-search");
    function set(value) {
      field.value = value;
      field.dispatchEvent(new Event("input"));
    }
    const filter = time(() => set("Order"));
    const clear = time(() => set(""));
    return { open, nodes, filter, clear };
  });
  console.log(count, "sessions, layout (ms) and node count", timing);
  assert.ok(timing.nodes > 0 && timing.nodes < 500);
  const row = (i) => page.locator('.session-entry[aria-posinset="' + (i + 1) + '"]');
  const box = (i) => row(i).locator("input");
  const field = page.locator("#batch-search");
  const all = page.locator("#check-all");
  const summary = page.locator("#selection");
  const scrollTo = async (i) => {
    await page.locator("#project-items").evaluate((list, index) => {
      list.scrollTop = index * list.querySelector(".session-entry").getBoundingClientRect().height;
    }, i);
    await box(i).waitFor();
  };
  await page.locator(".pending-copy").waitFor();
  assert.equal(await row(0).getAttribute("aria-setsize"), String(count));
  assert.equal(await box(0).inputValue(), keys[0]);
  await all.uncheck();
  await box(0).click();
  await box(0).press("ArrowDown");
  assert.equal(await page.evaluate(() => document.activeElement.value), keys[1]);
  await page.keyboard.press("PageDown");
  assert.ok(
    await page.evaluate(
      () => Number(document.activeElement.closest(".session-entry").dataset.index) > 1,
    ),
  );
  await page.keyboard.press("PageUp");
  assert.equal(await page.evaluate(() => document.activeElement.value), keys[1]);
  await page.keyboard.press("End");
  assert.equal(await page.evaluate(() => document.activeElement.value), keys.at(-1));
  await box(count - 1).press("Shift+Space");
  assert.equal(await all.isChecked(), true);
  await field.fill("Search");
  await all.uncheck();
  assert.match(await summary.innerText(), /2500 of 5000/);
  await field.fill("");
  await all.check();
  await all.uncheck();
  await box(0).click();
  await scrollTo(mid);
  assert.equal(await page.evaluate(() => document.activeElement.value), keys[0]);
  await page.keyboard.press("Tab");
  await page.keyboard.press("Tab");
  assert.equal(await page.evaluate(() => document.activeElement.value), keys[1]);
  await scrollTo(mid);
  await row(mid).locator(".pending-label").waitFor();
  await box(mid).click();
  await row(mid).locator("button").click();
  const active = page.locator('.session-row[aria-current="true"]');
  assert.equal(await active.getAttribute("data-key"), keys[mid]);
  assert.ok((await page.locator(".session-row").count()) <= 16);
  assert.equal(await page.locator(".branch .show-more").count(), 2);
  await page.locator(".branch .show-more").first().click();
  assert.equal(await page.evaluate(() => document.activeElement.dataset.key), keys[8]);
  await page.locator(".branch .show-more").last().click();
  assert.equal(await page.evaluate(() => document.activeElement.dataset.key), keys[mid + 4]);
  const menu = await page
    .locator(".session-row")
    .evaluateAll((nodes) => nodes.map((n) => n.dataset.key));
  assert.deepEqual(menu, [...keys.slice(0, 48), ...keys.slice(mid - 4, mid + 44)]);
  await page.click("#back-project");
  assert.equal(await box(mid).isChecked(), true);
  await page.click("#selection");
  assert.equal(await page.locator("#project-items input:checked").count(), 2);
  await page.click("#back-filters");
  assert.ok(
    await row(mid).evaluate(
      (line) =>
        line.getBoundingClientRect().top >=
        line.closest("#project-items").getBoundingClientRect().top - 1,
    ),
  );
  await scrollTo(count - 1);
  await box(count - 1).click();
  await box(count - 1).press("Home");
  assert.equal(await box(0).isChecked(), true);
  await page.setViewportSize({ width: 1136, height: 744 });
  await scrollTo(mid);
  // A scan must keep the current chat anchored even when its index changes.
  add(-1);
  await page.click("#reload");
  await page.waitForSelector("#reload:enabled");
  assert.equal(await box(mid + 1).inputValue(), keys[mid]);
  assert.ok(
    await row(mid + 1).evaluate(
      (line) =>
        Math.abs(
          line.getBoundingClientRect().top -
            line.closest("#project-items").getBoundingClientRect().top,
        ) < 2,
    ),
  );
  await row(mid + 1)
    .locator(".pending-label")
    .waitFor();
  assert.ok((await page.locator(".session-entry").count()) < 50);
  await field.fill("Order");
  assert.match(await page.innerText("#outside-selection"), /1 outside/);
  await page.click("#move-project");
  await page.locator('#targets input[value="claude"]').check();
  // The receipt belongs to an older version. The middle row still needs
  // explicit approval even though the project already has three checks.
  const changed = page.locator(".fresh-record:has(.source-changed) input");
  assert.equal(await changed.isChecked(), false);
  assert.match(await page.innerText("#write"), /2 copies/);
  await changed.check();
  assert.match(await page.innerText("#write"), /3 copies/);
  await page.click("#write");
  await page.waitForSelector("#report[open], #error[open]");
  assert.equal(await page.isVisible("#error[open]"), false, await page.textContent("#error-text"));
  await page.waitForSelector("#report[open]");
  assert.equal(previews.length, 1);
  assert.equal(writes.length, 1);
  assert.equal(await page.locator("#report-rows .result-row").count(), 3);
  const copied = cli("list").sessions.filter((r) => r.app === "claude");
  assert.equal(copied.length, 3);
  for (const i of indices) {
    const source = sources[i];
    const dest = copied.find((r) => r.title === source.msg);
    assert.ok(dest, source.msg);
    assert.equal(dest.project, project);
    assert.deepEqual(
      cli("preview", dest.key).chat.messages.map((m) => m.text),
      [source.msg, "Answer " + i],
    );
  }
  for (const { file, data } of sources) assert.equal(fs.readFileSync(file, "utf8"), data);
  assert.deepEqual(errors, []);
  console.log(
    "Virtual scrolling, range selection, pending badges, refresh anchor and native copy passed",
  );
}
(async () => {
  const browser = await chromium.launch({
    executablePath:
      process.env.CHROME_BIN || "/Applications/Google Chrome.app/Contents/MacOS/Google Chrome",
  });
  try {
    await check(browser);
  } finally {
    await browser.close();
  }
})()
  .catch((e) => {
    console.error(e);
    process.exitCode = 1;
  })
  .finally(() => fs.rmSync(home, { recursive: true, force: true }));
