// Real CLI receipts in a disposable home, with pending choices from two destinations.
"use strict";
const assert = require("node:assert/strict");
const { execFileSync } = require("node:child_process");
const { createHash, randomUUID } = require("node:crypto");
const fs = require("node:fs");
const { tmpdir } = require("node:os");
const { join, resolve } = require("node:path");
const { pathToFileURL } = require("node:url");
const { chromium } = require("playwright-core");
const binary = resolve(process.argv[2] || "target/debug/turnraft");
const root = fs.realpathSync(fs.mkdtempSync(join(tmpdir(), "turnraft-retry-")));
const hash = (...parts) => createHash("sha256").update(JSON.stringify(parts)).digest("hex");

async function check(browser, en) {
  const home = join(root, en ? "en" : "zh");
  const project = join(home, "bookstore");
  const dir = join(home, ".codex/sessions/2026/12/01");
  for (const path of [dir, project, join(home, ".claude"), join(home, ".qoder")])
    fs.mkdirSync(path, { recursive: true });
  const cli = (...args) =>
    JSON.parse(
      execFileSync(binary, [...args, "--json"], {
        cwd: home,
        env: { HOME: home, PATH: "/usr/bin:/bin" },
        timeout: 12000,
        stdio: "pipe",
      }),
    );
  const storageKey = "turnraft.pending.v1." + hash(project);
  const id = randomUUID(),
    key = "codex:" + id;
  const source = join(dir, "rollout-demo-" + id + ".jsonl");
  const pictures = ["32x32.png", "128x128.png", "128x128@2x.png"].map((name) =>
    fs.readFileSync("src-tauri/icons/" + name).toString("base64"),
  );
  const item = (payload) => ({ type: "response_item", payload });
  const records = [
    { type: "session_meta", payload: { id, cwd: project } },
    item({
      type: "message",
      role: "user",
      content: [
        { type: "input_text", text: en ? "Compare three cover designs" : "对比三张封面设计稿" },
        ...pictures.map((data) => ({
          type: "input_image",
          image_url: "data:image/png;base64," + data,
        })),
      ],
    }),
    item({
      type: "message",
      role: "assistant",
      content: en ? "I prefer the second one." : "我推荐第二张。",
    }),
  ];
  const writeSource = () =>
    fs.writeFileSync(source, records.map((r) => JSON.stringify(r)).join("\n"));
  writeSource();
  const version = cli("preview", key).version;
  const entries = ["claude", "qoder-cli"].map((to, i) => ({
    id: hash(project, key),
    to,
    version,
    numbers: [2 * i + 1],
    hiding: false,
  }));
  const page = await browser.newPage({
    locale: en ? "en-US" : "zh-CN",
    colorScheme: en ? "dark" : "light",
    viewport: en ? { width: 820, height: 540 } : { width: 1136, height: 744 },
  });
  page.setDefaultTimeout(6000);
  const errors = [],
    reviews = [],
    writes = [];
  page.on("pageerror", (e) => errors.push(e.message));
  await page.exposeFunction("bridge", (cmd, args) => {
    if (cmd === "sessions") return cli("list");
    if (cmd === "preview") return cli("preview", args.key);
    if (cmd === "copy_review" || cmd === "migrate") {
      const options = ["copy", args.key, "--to", args.to];
      if (args.excludedImages.length)
        options.push("--exclude-image", args.excludedImages.join(","));
      if (args.hideSensitive) options.push("--hide-sensitive");
      if (cmd === "copy_review") {
        reviews.push(args);
        const plan = cli(...options, "--dry-run");
        assert.equal(plan.version, args.version);
        return plan.review;
      }
      writes.push(args);
      const receipt = cli(...options, "--review", args.token);
      const saved = fs.readFileSync(receipt.path, "utf8");
      assert.deepEqual(
        pictures.map((data) => saved.includes(data)),
        [false, true, false],
      );
      return receipt;
    }
    if (cmd.startsWith("migrate")) errors.push(cmd);
    return {};
  });
  await page.addInitScript(() => {
    window.__TAURI__ = { core: { invoke: window.bridge, Channel: class {} } };
  });
  await page.goto(pathToFileURL(resolve("ui/index.html")).href);
  const set = (raw) =>
    page.evaluate(([name, value]) => localStorage.setItem(name, value), [storageKey, raw]);
  const get = () => page.evaluate((name) => localStorage.getItem(name), storageKey);
  const row = page.locator('.session-row[data-key="' + key + '"]');
  const target = (to) => page.locator('#targets input[value="' + to + '"]').check();
  const cancel = () => page.click('#confirm [value="cancel"]');
  const open = async () => {
    await row.click();
    await page.click("#choices button");
    await target("claude");
  };
  await set("{invalid");
  await open();
  await page.waitForSelector(".pending-warning");
  assert(await page.isDisabled("#write"));
  await cancel();
  assert.equal(await get(), "{invalid");

  await set(JSON.stringify([{ ...entries[0], version: "b".repeat(64) }, entries[1]]));
  await open();
  await page.waitForSelector(".pending-warning");
  assert.deepEqual(reviews.at(-1).excludedImages, []);
  await page.check(".repeat-single input");
  assert(await page.isEnabled("#write"));
  await target("qoder-cli");
  await page.waitForSelector(".pending-warning");
  assert(await page.isDisabled("#write"));
  await cancel();

  const raw = JSON.stringify(entries);
  await set(raw);
  await open();
  await page.waitForSelector("#write:enabled");
  await set("[]");
  await page.click("#write");
  await page.waitForSelector("#error[open]");
  assert.match(await page.innerText("#error-text"), /待处理记录已变化|Pending copies changed/);
  assert.equal(writes.length, 0);
  await page.keyboard.press("Escape");
  await set(raw);
  await page.reload();
  await row.click({ button: "right" });
  await page
    .locator("#item-menu button")
    .filter({ hasText: en ? "Copy to" : "复制到" })
    .click();
  for (const to of ["qoder-cli", "claude"]) {
    await target(to);
    await page.waitForSelector("#write:enabled");
    assert.deepEqual(reviews.at(-1).excludedImages, [1, 3]);
    assert.match(
      await page.innerText(".pending-resolution"),
      to === "claude" ? /Claude Code/ : /Qoder CLI/,
    );
  }
  if (process.env.PENDING_SCREENSHOTS)
    await page.screenshot({
      path: "target/single-pending-" + (en ? "en" : "zh") + ".png",
      animations: "disabled",
    });
  await page.click("#write");
  await page.waitForSelector("#done[open]");
  assert.equal(writes.length, 1);
  assert.deepEqual(JSON.parse(await get()), [entries[1]]);
  assert.match(await page.innerText("#pending-list"), /1$/);

  records.push(item({ type: "message", role: "user", content: "API_KEY=private-marker-87" }));
  writeSource();
  const updated = cli("preview", key);
  assert(updated.privacy.records);
  await set(JSON.stringify([{ ...entries[1], hiding: true, version: updated.version }]));
  await page.reload();
  await open();
  await page.waitForSelector(".hide-sensitive input:checked");
  assert.equal(reviews.at(-1).hideSensitive, true);
  assert.deepEqual(reviews.at(-1).excludedImages, []);
  await page.uncheck(".hide-sensitive input");
  await page.waitForSelector(".sensitive-approval");
  assert.deepEqual(reviews.at(-1).excludedImages, [3]);
  assert(await page.isDisabled("#write"));
  await cancel();
  assert.deepEqual(errors, []);
  await page.close();
  console.log(
    en ? "en" : "zh",
    "single retry, changed versions, stale choices and destination-scoped receipts passed",
  );
}
async function main() {
  const browser = await chromium.launch({
    executablePath:
      process.env.CHROME_BIN || "/Applications/Google Chrome.app/Contents/MacOS/Google Chrome",
    headless: true,
  });
  try {
    for (const en of [false, true]) await check(browser, en);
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
