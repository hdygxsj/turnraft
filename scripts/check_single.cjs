// Drive the single-copy dialog through the packaged CLI and disposable agent homes.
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
const root = fs.realpathSync(fs.mkdtempSync(join(tmpdir(), "turnraft-copy-")));
async function check(browser, en) {
  const home = join(root, en ? "en" : "zh");
  const project = join(home, "bookstore");
  const dir = join(home, ".codex/sessions/2026/12/01");
  for (const path of [
    dir,
    project,
    join(home, ".claude"),
    join(home, ".qoder"),
  ])
    fs.mkdirSync(path, { recursive: true });
  function make(title, tool = false, cwd = project) {
    const id = randomUUID();
    const file = join(dir, "rollout-sample-" + id + ".jsonl");
    const records = [
      { type: "session_meta", payload: { id, cwd } },
      { type: "event_msg", payload: { type: "user_message", message: title } },
      { type: "event_msg", payload: { type: "agent_message", message: "OK" } },
    ];
    if (tool) {
      const input = { type: "function_call", name: "read", call_id: "check", arguments: "{}" };
      const result = { type: "function_call_output", call_id: "check", output: [
        { type: "input_text", text: "OK" },
        { type: "input_image", image_url: "data:image/gif;base64,R0lGODlhAQABAIAAAAAAAP///ywAAAAAAQABAAACAUwAOw==" },
      ] };
      records.splice(2, 0, ...[input, result].map((payload) => ({ type: "response_item", payload })));
    }
    fs.writeFileSync(file, records.map((x) => JSON.stringify(x)).join("\n"));
    return "codex:" + id;
  }
  const cli = (...args) =>
    JSON.parse(
      execFileSync(binary, [...args, "--json"], {
        cwd: home,
        env: { HOME: home, PATH: "/usr/bin:/bin" },
        timeout: 12000,
        stdio: "pipe",
      }),
    );
  const first = make(en ? "Check the checkout tests" : "检查优惠券抵扣顺序");
  const page = await browser.newPage({
    locale: en ? "en-US" : "zh-CN",
    colorScheme: en ? "dark" : "light",
    viewport: en ? { width: 820, height: 540 } : { width: 1136, height: 744 },
  });
  const errors = [];
  page.on("pageerror", (e) => errors.push(e.message));
  page.setDefaultTimeout(8000);
  let delayed, resume, written;
  const attempts = [];
  const started = new Promise((resolve) => (delayed = resolve));
  const barrier = new Promise((resolve) => (resume = resolve));
  let delay = false;
  await page.exposeFunction("bridge", async (cmd, args) => {
    if (cmd === "review_codex_target")
      return { profile: null, profiles: [], provider: "openai", token: "default" };
    if (cmd === "sessions") return cli("list");
    if (cmd === "copy_additions") return cli("preview", args.key, "--added-only");
    if (cmd === "check_copies") return cli("copy-check", ...args.keys);
    if (cmd === "preview") return cli("preview", args.key);
    if (cmd === "copy_review") {
      const plan = cli("copy", args.key, "--to", args.to, "--dry-run");
      assert.equal(args.version, plan.version);
      if (delay && args.to === "claude") {
        delay = false;
        delayed();
        await barrier;
      }
      return plan.review;
    }
    if (cmd === "migrate") {
      attempts.push(args);
      try {
        written = cli(
          "copy",
          args.key,
          "--to",
          args.to,
          "--review",
          args.token,
        );
        return written;
      } catch (e) {
        throw new Error(e.stderr.toString());
      }
    }
    return {};
  });
  await page.addInitScript(() => {
    window.__TAURI__ = { core: { invoke: window.bridge } };
  });
  await page.goto(pathToFileURL(resolve("ui/index.html")).href);
  const choose = (target) =>
    page.locator('#targets input[value="' + target + '"]').check();
  const open = async (target) => {
    await page.click("#choices button");
    await choose(target);
  };
  const selected = async (key) => {
    await page
      .locator('.session-row[data-key="' + key + '"][aria-current=true]')
      .waitFor();
    await page.locator("#stream article").first().waitFor();
  };
  const screenshot = async (name) => {
    for (const selector of ["#confirm", ".picker-body", "#copy-records"]) {
      assert(
        await page
          .locator(selector)
          .evaluate((n) => n.scrollWidth <= n.clientWidth + 1),
      );
    }
    if (process.env.COPY_SCREENSHOTS)
      await page.screenshot({
        path: resolve("target/" + name + (en ? "-en" : "-zh") + ".png"),
        animations: "disabled",
      });
  };
  const repeat = page.locator(".repeat-single input");
  const write = page.locator("#write");
  await selected(first);
  await open("claude");
  await page.waitForSelector("#write:enabled");
  // Another writer publishes the first copy after the dialog opens.
  const old = cli("copy", first, "--to", "claude");
  const child = "claude:" + old.id;
  await write.click();
  await page.waitForSelector("#error[open]");
  assert.match(await page.innerText("#error-text"), en ? /refresh/i : /刷新/);
  assert.equal(cli("list").sessions.length, 2);
  await page.keyboard.press("Escape");
  await selected(first);
  delay = true;
  await open("claude");
  await Promise.race([
    started,
    new Promise((_, reject) =>
      setTimeout(
        () => reject(new Error("Target review did not start")),
        8000,
      ).unref(),
    ),
  ]);
  assert(await write.isDisabled());
  await choose("qoder-cli");
  await page.waitForSelector("#write:enabled");
  resume();
  await page.evaluate(
    () =>
      new Promise((r) => requestAnimationFrame(() => requestAnimationFrame(r))),
  );
  assert(await page.isHidden("#copy-records"));
  assert(await write.isEnabled());
  await choose("claude");
  await repeat.waitFor();
  assert.equal(await repeat.isChecked(), false);
  assert(await write.isDisabled());
  await repeat.check();
  assert(await write.isEnabled());
  await choose("qoder-cli");
  await choose("claude");
  await repeat.waitFor();
  assert(await write.isDisabled());
  await page.click(".related-copy button");
  await selected(child);
  await open("codex");
  await repeat.waitFor();
  await screenshot("single-origin");
  await page.click(".related-copy button");
  await selected(first);
  const raw = fs.readFileSync(old.path, "utf8");
  const parent = JSON.parse(raw.trim().split("\n").at(-1));
  const extra = {
    type: "user",
    uuid: randomUUID(),
    parentUuid: parent.uuid,
    cwd: project,
    sessionId: old.id,
    message: { role: "user", content: "continued in Claude Code" },
  };
  const continued = raw.trimEnd() + "\n" + JSON.stringify(extra) + "\n";
  fs.writeFileSync(old.path, continued);
  await open("claude");
  await page.waitForSelector('.related-copy[data-status="changed"]');
  assert(
    !(await page.innerText("#confirm")).includes("continued in Claude Code"),
  );
  await screenshot("single-changed");
  await page.click(".verify-previous");
  const verify = page.locator(".copy-check[open]");
  await verify.locator('[data-status="extended"]').waitFor();
  assert.equal(await verify.locator("tbody tr").count(),2);
  assert.doesNotMatch(await verify.innerText(),/continued in Claude Code/);
  if (process.env.VERIFY_SCREENSHOTS)
    await page.screenshot({path:resolve("target/check-extended-"+(en?"en":"zh")+".png"), animations:"disabled"});
  await verify.locator(".view-additions").click();
  await page.waitForSelector(".copy-additions .added-stream");
  assert.equal(await page.innerText(".added-stream .message-body"), "continued in Claude Code");
  await page.keyboard.press("Escape");
  assert(await verify.isVisible());
  fs.writeFileSync(old.path, continued.replace("OK","private-edit"));
  await verify.locator(".desk-group button").first().click();
  await verify.locator('[data-status="changed"]').waitFor();
  assert.doesNotMatch(await verify.innerText(),/private-edit/);
  fs.writeFileSync(old.path,continued);
  await page.keyboard.press("Escape");
  await verify.waitFor({state:"hidden"});
  assert(await write.isDisabled());
  await page.keyboard.press("Escape");
  const hidden = join(home, "removed");
  fs.renameSync(old.path, hidden);
  await open("claude");
  await page.waitForSelector('.related-copy[data-status="not_listed"]');
  assert.equal(await page.locator(".related-copy button").count(), 0);
  assert(await write.isDisabled());
  await page.keyboard.press("Escape");
  const wrong = join(home, ".claude/projects/old-folder", old.id + ".jsonl");
  fs.mkdirSync(join(home, ".claude/projects/old-folder"));
  fs.renameSync(hidden, wrong);
  await open("claude");
  await page.waitForSelector(".related-copy .folder-label");
  await page.click(".verify-previous");
  await verify.locator('[data-status="extended"][data-folder="misplaced"] .folder-warning').waitFor();
  assert(await verify.locator(".view-additions").isVisible());
  await page.keyboard.press("Escape");
  await verify.waitFor({state:"hidden"});
  assert(await write.isDisabled());
  await page.keyboard.press("Escape");
  fs.renameSync(wrong, old.path);
  await open("claude");
  await repeat.check();
  await write.click();
  await page.waitForSelector("#done[open]");
  assert.equal(attempts.length, 2);
  assert.notEqual(written.id, old.id);
  assert.equal(written.app, "claude");
  await page.click("#verify-copy");
  await verify.locator('[data-status="match"]').waitFor();
  await page.keyboard.press("Escape");
  assert.equal(fs.readFileSync(old.path, "utf8"), continued);
  await page.click("#open");
  await selected("claude:" + written.id);
  assert.equal(cli("list").sessions.length, 3);
  // An image that OpenCode receives as a tool attachment is omitted by Qoder CLI.
  const db = join(home, ".local/share/opencode");
  fs.mkdirSync(db, { recursive: true });
  execFileSync("python3", ["-c", `
import sqlite3, sys
with sqlite3.connect(sys.argv[1]) as connection:
    connection.executescript("""
    CREATE TABLE project(id TEXT PRIMARY KEY,worktree,time_created,time_updated,sandboxes);
    CREATE TABLE session(id TEXT PRIMARY KEY,project_id,slug,title,directory,version,time_created,time_updated,parent_id,time_archived,revert);
    CREATE TABLE message(id TEXT PRIMARY KEY,session_id,time_created,time_updated,data);
    CREATE TABLE part(id TEXT PRIMARY KEY,session_id,message_id,time_created,time_updated,data);
    """)
`, join(db, "opencode.db")]);
  const visual = make(en ? "Check the receipt" : "核对收据截图", true);
  await page.reload();
  await page.locator('.session-row[data-key="' + visual + '"]').click();
  await selected(visual);
  await open("opencode");
  await page.waitForSelector("#write:enabled");
  const summary = await page.innerText("#losses");
  assert.match(summary, en ? /1 image attached after/ : /1 张图片附在工具结果的文字后/);
  assert(!/R0lGODlh|1 embedded image|1 张内嵌图片/.test(summary));
  await screenshot("single-attachment");
  await choose("qoder-cli");
  assert.match(await page.innerText("#losses"), en ? /omitted/ : /无法复制/);
  await choose("opencode");
  await page.waitForSelector("#write:enabled");
  await write.click();
  await page.waitForSelector("#done[open]");
  assert.equal(written.app, "opencode");
  assert.equal(written.preservation.tool_attachments, 1);
  await page.click("#verify-copy");
  await verify.locator('[data-status="match"]').waitFor();
  assert.deepEqual(await verify.locator("tbody td").allTextContents(),["2","1","1","1"]);
  assert.doesNotMatch(await verify.innerText(), /R0lGODlh/);
  await page.keyboard.press("Escape");
  await page.click("#open");
  await selected("opencode:" + written.id);
  await page.locator('.session-row[aria-current="true"]').click({button:"right"});
  await page.locator("#item-menu button").filter({hasText:en?"Verify copies":"核对副本"}).click();
  await verify.locator('[data-status="match"]').waitFor();
  await page.keyboard.press("Escape");

  // A previous hop through Qoder CLI dropped the image. The direct route
  // can recover it from the source without changing the old destination.
  const hop = cli("copy", visual, "--to", "qoder-cli");
  const indirect = cli("copy", "qoder-cli:" + hop.id, "--to", "claude");
  const before = fs.readFileSync(indirect.path);
  await open("codex");
  await page.click(".related-copy button");
  await selected(visual);
  await open("claude");
  await page.waitForSelector(".copy-gain");
  assert.match(await page.innerText(".copy-gain"), en ? /1 image/ : /1 张图片/);
  assert(await write.isDisabled());
  await screenshot("single-gain");
  await choose("qoder-cli");
  await page.waitForSelector(".repeat-single");
  assert.equal(await page.locator(".copy-gain").count(), 0);
  await choose("claude");
  await page.waitForSelector(".copy-gain");
  await repeat.check();
  await write.click();
  await page.waitForSelector("#done[open]");
  assert.equal(written.preservation.images, 1);
  assert.notEqual(written.id, indirect.id);
  assert.deepEqual(fs.readFileSync(indirect.path), before);
  assert(!cli("copy", visual, "--to", "claude", "--dry-run").review.gain);
  await page.keyboard.press("Escape");

  // Adding v2 to a v1 database changes the write target. A parent folder
  // must never silently receive an unregistered child folder's conversation.
  const v2 = (sql) => execFileSync("python3", ["-c", `
import sqlite3, sys
with sqlite3.connect(sys.argv[1]) as db:
    db.executescript(sys.argv[2])
`, join(db, "opencode.db"), sql]);
  v2(fs.readFileSync(resolve("tests/fixtures/opencode-v2.sql"), "utf8"));
  const pending = make(en ? "Find the missing shipment" : "查找缺失的发货单");
  await page.reload();
  await page.locator('.session-row[data-key="' + pending + '"]').click();
  await selected(pending);
  await page.click("#choices button");
  await page.locator("#opencode-project").waitFor();
  assert.equal(await page.locator('#targets input[value="opencode"]').count(), 0);
  await page.locator("#opencode-project summary").click();
  await page.locator("#opencode-project p").waitFor();
  await screenshot("opencode-project");
  await page.keyboard.press("Escape");
  v2("INSERT INTO project(id,worktree) VALUES('native','" + project.replaceAll("'", "''") + "')");
  await page.reload();
  await page.locator('.session-row[data-key="' + pending + '"]').click();
  await selected(pending);
  await open("opencode");
  await page.waitForSelector("#write:enabled");
  assert(await page.locator("#opencode-project").isHidden());
  await write.click();
  await page.waitForSelector("#done[open]");
  assert.equal(written.app, "opencode");
  assert.equal(cli("copy-check", "opencode:" + written.id)[0].status, "match");
  const deep = join(home, "library".repeat(18), "shelf".repeat(22));
  fs.mkdirSync(deep, { recursive: true });
  v2("INSERT INTO project(id,worktree) VALUES('deep','" + deep.replaceAll("'", "''") + "')");
  const title = en ? "Recount the warehouse stock" : "复核仓库库存";
  const deepKey = make(title, false, deep);
  async function selectDeep() {
    await page.reload();
    await page.fill("#search", title);
    await page.locator('.session-row[data-key="' + deepKey + '"]').click();
    await selected(deepKey);
    await page.click("#choices button");
  }
  await selectDeep();
  const hint = page.locator("#qoder-cli-project");
  await hint.locator("summary").click();
  assert.match(await hint.locator("p").innerText(), /qodercli --list-sessions/);
  assert.equal(await page.locator('#targets input[value="qoder-cli"]').count(), 0);
  await screenshot("long-project");
  await page.keyboard.press("Escape");
  const folder = deep.replace(/[^a-zA-Z0-9]/g, "-").slice(0, 200) + "-sample";
  const logs = join(home, ".qoder/logs/sessions", folder, randomUUID(), "segments");
  fs.mkdirSync(logs, { recursive: true });
  fs.writeFileSync(join(logs, "events.jsonl"), JSON.stringify({
    type: "session.config.loaded", data: { project_root: deep },
  }));
  await selectDeep();
  await choose("qoder-cli");
  assert(await hint.isHidden());
  await page.waitForSelector("#write:enabled");
  await write.click();
  await page.waitForSelector("#done[open]");
  assert.equal(written.app, "qoder-cli");
  assert.equal(written.path, join(home, ".qoder/projects", folder, written.id + ".jsonl"));
  assert.deepEqual(errors, []);
  await page.close();
  console.log(
    en ? "en" : "zh",
    "stale receipt, late target response, return links, changed and missing copies, explicit repeat and OpenCode attachment preview passed",
  );
}
async function main() {
  const browser = await chromium.launch({
    executablePath:
      process.env.CHROME_BIN ||
      "/Applications/Google Chrome.app/Contents/MacOS/Google Chrome",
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
