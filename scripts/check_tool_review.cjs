// Check tool fallback reviews with fake tool records in disposable homes.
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
const root = fs.realpathSync(fs.mkdtempSync(join(tmpdir(), "turnraft-reasons-")));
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

  const call = (id, args = "{}") => ({
    type: "function_call",
    call_id: id,
    name: "Read",
    arguments: args,
  });
  const result = (id) => ({
    type: "function_call_output",
    call_id: id,
    output: "private-marker",
  });
  const message = (role, content) => ({ type: "message", role, content });
  function make(title, ...tools) {
    const id = randomUUID();
    const records = [
      { type: "session_meta", payload: { id, cwd: project } },
      ...[message("user", title), ...tools, message("assistant", "OK")].map((payload) => ({
        type: "response_item",
        payload,
      })),
    ];
    fs.writeFileSync(
      join(dir, "rollout-sample-" + id + ".jsonl"),
      records.map((x) => JSON.stringify(x)).join("\n"),
    );
    return "codex:" + id;
  }
  const sample = make(
    en ? "Review checkout" : "核对订单流程",
    call("first", '{"file":"private-marker"}'),
    call("second"),
    result("second"),
    message("assistant", "…"),
    result("first"),
    call("pending"),
    result("orphan"),
    call("third", "[]"),
    result("third"),
  );
  make(en ? "Inspect delivery" : "检查物流", call("pending"));
  const risky = make("Sensitive", call("unsafe", '{"command":"API_KEY=private-marker-87"}'));
  const clean = make("Complete", call("ok"), result("ok"));
  const page = await browser.newPage({
    locale: en ? "en-US" : "zh-CN",
    colorScheme: en ? "dark" : "light",
    viewport: en ? { width: 820, height: 540 } : { width: 1136, height: 744 },
  });
  page.setDefaultTimeout(5000);
  const errors = [];
  page.on("pageerror", (e) => errors.push(e.message));
  await page.exposeFunction("bridge", (cmd, args) => {
    if (cmd === "sessions") return cli("list");
    if (cmd === "preview") return cli("preview", args.key);
    if (cmd === "copy_review") {
      const plan = cli(
        "copy",
        args.key,
        "--to",
        args.to,
        "--dry-run",
        ...(args.hideSensitive ? ["--hide-sensitive"] : []),
      );
      assert(!plan.chat);
      assert.equal(args.version, plan.version);
      return plan.review;
    }
    if (cmd === "preview_project")
      return cli(
        "copy-project",
        project,
        "--to",
        "claude",
        "--dry-run",
        ...args.keys.flatMap((k) => ["--only", k]),
      ).items;

    if (cmd.startsWith("migrate")) errors.push(cmd);
    return {};
  });
  await page.addInitScript(() => {
    window.__TAURI__ = { core: { invoke: window.bridge } };
  });
  await page.goto(pathToFileURL(resolve("ui/index.html")).href);
  const open = page.locator("#losses .inspect-tools");
  const panel = page.locator(".tool-reasons[open]");
  const choose = () => page.locator('#targets input[value="claude"]').check();
  const select = async (key) => {
    await page.click('.session-row[data-key="' + key + '"]');
    await page.locator("#stream .activity").first().waitFor();
    await page.click("#choices button");
    await choose();
  };
  const close = async () => {
    await page.keyboard.press("Escape");
    await page.locator("#confirm").waitFor({ state: "hidden" });
  };
  await page.locator("#stream article").first().waitFor();
  await select(clean);
  assert.equal(await open.count(), 0);
  await close();
  await select(risky);
  await open.waitFor();
  await page.locator(".hide-sensitive input").check();
  await page.locator("#write:enabled").waitFor();
  assert.equal(await open.count(), 0);
  await close();
  await select(sample);
  await open.click();
  assert.equal(await panel.locator(".tool-reason").count(), 4);
  assert.doesNotMatch(await panel.innerText(), /private-marker|orphan|pending|third|undefined/);
  assert(
    await panel.evaluate((n) =>
      [n, ...n.querySelectorAll(".desk-body,.tool-reason")].every(
        (el) => el.scrollWidth <= el.clientWidth + 1,
      ),
    ),
  );
  if (process.env.TOOL_SCREENSHOTS)
    await page.screenshot({
      path: resolve("target/tool-reasons-" + (en ? "en" : "zh") + ".png"),
      animations: "disabled",
    });
  const interrupted = panel.locator(".tool-reason").filter({ hasText: en ? "interrupt" : "夹有" });
  assert.match(await interrupted.innerText(), /2 条|2 records/);
  await interrupted.locator("button").click();
  const hit = page.locator("#stream .activity-record.hit .activity-content pre");
  assert.match(await hit.innerText(), /private-marker/);
  await page.click("#back-project");
  await page.click("#move-project");
  await choose();
  await open.click();
  const pending = panel
    .locator(".tool-reason")
    .filter({ hasText: en ? "Missing result" : "找不到对应的结果" });
  assert.match(await pending.innerText(), /2 条|2 records/);
  await page.keyboard.press("Escape");
  await panel.waitFor({ state: "hidden" });
  const second = page
    .locator(".fresh-record")
    .filter({ hasText: en ? "Inspect delivery" : "检查物流" })
    .locator("input");
  if (!(await second.isVisible())) await page.click(".fresh-group:not(.sensitive-group) summary");
  await second.uncheck();
  await open.click();
  assert.match(await pending.innerText(), /1 条|1 record/);
  await pending.locator("button").click();
  await hit.waitFor();
  assert.equal(await page.locator("#confirm[open]").count(), 0);
  assert.equal(cli("list").sessions.length, 4);
  assert.deepEqual(errors, []);
  console.log(en ? "en" : "zh", "tool reviews, filtering, batch selection and links passed");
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
