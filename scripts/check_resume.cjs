// Exercise the Terminal dialog using the packaged CLI and a local recording
// client. The recording client never contacts an agent or model provider.
"use strict";
const assert = require("node:assert/strict");
const { execFileSync } = require("node:child_process");
const { randomUUID } = require("node:crypto");
const { DatabaseSync } = require("node:sqlite");
const fs = require("node:fs");
const { tmpdir } = require("node:os");
const { join, resolve } = require("node:path");
const { pathToFileURL } = require("node:url");
const { chromium } = require("playwright-core");
const binary = resolve(process.argv[2] || "target/debug/turnraft");
const root = fs.realpathSync(fs.mkdtempSync(join(tmpdir(), "turnraft-resume-")));

async function check(browser, en) {
  const home = join(root, en ? "en" : "zh");
  const project = join(home, "bookstore");
  const profile = join(home, "profiles/work");
  const sessions = join(profile, "sessions/2026/06/15");
  const bin = join(home, ".local/bin");
  const client = join(bin, "codex");
  const log = join(home, "client-log");
  const id = randomUUID();
  let key = "codex:" + id;
  const file = join(sessions, "rollout-sample-" + id + ".jsonl");
  for (const path of [home, project, sessions, bin]) fs.mkdirSync(path, { recursive: true });
  const script =
    '#!/bin/sh\nset -eu\nprintf "%s\\n" "$PWD" "$CODEX_HOME" "$@" > "$HOME/client-log"\n';
  fs.writeFileSync(client, script, { mode: 0o700 });
  const records = [
    { type: "session_meta", payload: { id, cwd: project } },
    {
      type: "event_msg",
      payload: { type: "user_message", message: en ? "Check the order total" : "核对订单合计" },
    },
    {
      type: "event_msg",
      payload: {
        type: "agent_message",
        message: en ? "The discount applies once." : "优惠券只抵扣一次。",
      },
    },
  ];
  function save() {
    fs.writeFileSync(file, records.map((x) => JSON.stringify(x)).join("\n") + "\n");
  }
  save();
  const cli = (...args) => {
    try {
      return execFileSync(binary, args, {
        cwd: home,
        env: { HOME: home, CODEX_HOME: profile, PATH: bin },
        timeout: 12000,
        stdio: "pipe",
        encoding: "utf8",
      });
    } catch (error) {
      throw Error(error.stderr?.trim() || "CLI error");
    }
  };
  const read = (...args) => JSON.parse(cli(...args, "--json"));
  const page = await browser.newPage({
    locale: en ? "en-US" : "zh-CN",
    colorScheme: en ? "dark" : "light",
    viewport: en ? { width: 820, height: 540 } : { width: 1136, height: 744 },
  });
  const delayed = Promise.withResolvers();
  const errors = [],
    attempts = [];
  let release,
    delay = false;
  page.on("pageerror", (error) => errors.push(error.message));
  page.setDefaultTimeout(8000);
  await page.exposeFunction("bridge", async (cmd, args) => {
    if (cmd === "sessions") return read("list");
    if (cmd === "preview") return read("preview", args.key);
    if (cmd === "review_resume") {
      assert.deepEqual(args, { key });
      const preview = read("resume", key);
      if (delay)
        await new Promise((resolve) => {
          release = resolve;
          delayed.resolve();
        });
      return preview;
    }
    if (cmd === "resume_session") {
      assert.deepEqual(Object.keys(args).sort(), ["key", "token"]);
      assert.equal(args.key, key);
      attempts.push(args.token);
      cli("resume", key, "--review", args.token);
      return null;
    }
    return {};
  });
  await page.addInitScript(() => {
    window.__TAURI__ = { core: { invoke: window.bridge, Channel: class {} } };
  });
  await page.goto(pathToFileURL(resolve("ui/index.html")).href);
  const dialog = page.locator(".resume-review[open]");
  const open = async () => {
    await page.locator('.session-row[data-key="' + key + '"]').click({ button: "right" });
    await page
      .locator("#item-menu button")
      .filter({ hasText: en ? "Resume in Terminal" : "在终端继续" })
      .click();
    await dialog.waitFor();
  };
  const confirm = dialog.getByRole("button", { name: en ? "Resume in Terminal" : "在终端继续" });
  const again = dialog.getByRole("button", { name: en ? "Check again" : "重新核对" });
  await open();
  await confirm.waitFor();
  assert.deepEqual(await dialog.locator("dd").allTextContents(), [project, profile, client]);
  assert(
    await dialog.evaluate(
      (d) =>
        d.scrollWidth <= d.clientWidth &&
        d.getBoundingClientRect().bottom <= innerHeight &&
        d.querySelector(".desk-body").scrollWidth <= d.querySelector(".desk-body").clientWidth,
    ),
  );
  assert(!fs.existsSync(log));
  if (process.env.RESUME_SCREENSHOTS) {
    await page.mouse.move(0, 0);
    await page.screenshot({
      path: "target/resume-" + (en ? "en" : "zh") + ".png",
      animations: "disabled",
    });
  }
  await page.keyboard.press("Escape");
  await dialog.waitFor({ state: "detached" });
  assert.equal(attempts.length, 0);
  await open();
  await confirm.waitFor();
  records.push({ type: "event_msg", payload: { type: "user_message", message: "Changed" } });
  save();
  await confirm.click();
  await again.waitFor();
  assert.equal(await confirm.count(), 0);
  assert.match(await dialog.locator("[role=alert]").innerText(), en ? /changed/ : /已变化/);
  assert(!fs.existsSync(log));
  await again.click();
  await confirm.click();
  await dialog.waitFor({ state: "detached" });
  assert.equal(new Set(attempts).size, 2);
  assert.equal(fs.readFileSync(log, "utf8"), [project, profile, "resume", id, ""].join("\n"));
  fs.unlinkSync(log);
  delay = true;
  await open();
  await delayed.promise;
  await page.keyboard.press("Escape");
  await dialog.waitFor({ state: "detached" });
  assert(release);
  release();
  delay = false;
  fs.renameSync(project, project + "-gone");
  await open();
  await again.waitFor();
  assert.match(
    await dialog.locator("[role=alert]").innerText(),
    en ? /project folder/ : /项目目录/,
  );
  assert(!fs.existsSync(log));
  assert.equal(attempts.length, 2);
  await page.keyboard.press("Escape");
  await dialog.waitFor({ state: "detached" });
  fs.renameSync(project + "-gone", project);
  const store = join(home, ".local/share/opencode");
  fs.mkdirSync(store, { recursive: true });
  const db = new DatabaseSync(join(store, "opencode.db"));
  db.exec(fs.readFileSync("tests/fixtures/opencode.sql", "utf8"));
  db.exec(fs.readFileSync("tests/fixtures/opencode-v2.sql", "utf8"));
  db.prepare("INSERT INTO project(id,worktree) VALUES('p',?)").run(project);
  fs.writeFileSync(join(bin, "opencode"), script.replace("CODEX_HOME", "XDG_DATA_HOME"), { mode: 0o700 });
  const settings = join(project, "opencode.jsonc");
  const config = (path) => JSON.stringify({
    model: "cloud/review",
    providers: {
      cloud: { settings: { baseURL: "https://api.example/v1" } },
      local: { settings: {
        baseURL: "http://fake-user:fake-pass@localhost:8000/" + path + "?key=private-query",
        apiKey: "private-value",
      } },
    },
  });
  fs.writeFileSync(settings, config("first-path"));
  const copy = read("copy", key, "--to", "opencode");
  key = "opencode:" + copy.id;
  db.prepare("UPDATE session_v2 SET model=? WHERE id=?")
    .run(JSON.stringify({ providerID: "local", id: "coder" }), copy.id);
  await page.reload();
  await open();
  await confirm.waitFor();
  const routes = dialog.locator(".resume-models");
  assert.deepEqual(await routes.locator("dd").allTextContents(), [
    "local/coderhttp://localhost:8000", "cloud/reviewhttps://api.example",
  ]);
  assert.doesNotMatch(await dialog.innerText(), /fake-user|fake-pass|private-|first-path|turnraft\/imported/);
  assert(await dialog.evaluate((d) => d.getBoundingClientRect().bottom <= innerHeight &&
    d.querySelector(".resume-notice").getBoundingClientRect().bottom <= d.querySelector("button").getBoundingClientRect().top &&
    d.querySelector(".resume-models").getBoundingClientRect().bottom <= d.querySelector(".desk-body").getBoundingClientRect().bottom &&
    [...d.querySelectorAll("dd, .desk-body")].every((n) => n.scrollWidth <= n.clientWidth)));
  if (process.env.RESUME_SCREENSHOTS) {
    await page.mouse.move(0, 0);
    await page.screenshot({
      path: "target/resume-opencode-" + (en ? "en" : "zh") + ".png",
      animations: "disabled",
    });
  }
  fs.writeFileSync(settings, config("second-path"));
  await confirm.click();
  await again.waitFor();
  assert.match(await dialog.locator("[role=alert]").innerText(), en ? /settings changed/ : /配置已变化/);
  assert.equal(await routes.count(), 0);
  assert(!fs.existsSync(log));
  fs.writeFileSync(settings, "{");
  await again.click();
  await dialog.getByText(en ? /Cannot verify OpenCode/ : /无法读取 OpenCode/).waitFor();
  assert(!fs.existsSync(log));
  fs.writeFileSync(settings, "{}");
  db.exec("UPDATE session_v2 SET model=NULL");
  db.close();
  await again.click();
  await routes.locator(".resume-unknown").waitFor();
  await confirm.click();
  await dialog.waitFor({ state: "detached" });
  assert.equal(fs.readFileSync(log, "utf8"), [project, join(home, ".local/share"), "--session", copy.id, ""].join("\n"));
  assert.deepEqual(errors, []);
  await page.close();
  console.log(
    en ? "en" : "zh",
    "terminal review, cancellation, stale source and provider, model hints, retry and exact launch passed",
  );
}
(async () => {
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
})()
  .catch((e) => {
    console.error(e);
    process.exitCode = 1;
  })
  .finally(() => fs.rmSync(root, { recursive: true, force: true }));
