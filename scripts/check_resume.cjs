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
  for (const path of [home, project, sessions, bin, join(home, ".claude")]) fs.mkdirSync(path, { recursive: true });
  const script =
    '#!/bin/sh\nset -eu\nprintf "%s\\n" "$PWD" "$CODEX_HOME" "$@" > "$HOME/client-log"\n';
  fs.writeFileSync(client, script, { mode: 0o700 });
  const records = [
    { type: "session_meta", payload: { id, cwd: project, model_provider: "work" } },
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
  const primary = join(profile, "config.toml");
  const office = join(profile, "office.config.toml");
  const codexConfig = (provider, host, suffix) =>
    `model_provider="${provider}"\n[model_providers.${provider}]\n` +
    `base_url="https://${host}/${suffix}?key=private-query"\nexperimental_bearer_token="private-token"\n`;
  const original = codexConfig("home", "home.example", "personal");
  fs.writeFileSync(primary, original);
  fs.writeFileSync(office, codexConfig("work", "office.example", "internal"));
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
    const flags = args?.profile ? ["--profile", args.profile] : [];
    if (cmd === "review_resume") {
      assert.deepEqual(args, flags.length ? { key, profile: "office" } : { key });
      const preview = read("resume", key, ...flags);
      if (delay)
        await new Promise((resolve) => {
          release = resolve;
          delayed.resolve();
        });
      return preview;
    }
    if (cmd === "resume_session") {
      assert.deepEqual(Object.keys(args).sort(), flags.length ? ["key", "profile", "token"] : ["key", "token"]);
      assert.equal(args.key, key);
      attempts.push(args.token);
      cli("resume", key, ...flags, "--review", args.token);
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
  assert.deepEqual(await dialog.locator(".resume-paths:not(.resume-models) dd").allTextContents(), [project, profile, client]);
  assert.match(await dialog.innerText(), en ? /provider missing/ : /找不到会话服务商/);
  assert.match(await dialog.innerText(), /https:\/\/home.example/);
  assert.doesNotMatch(await dialog.innerText(), /private-|personal/);
  const choose = dialog.getByRole("combobox", { name: en ? "Launch profile" : "本次配置" });
  assert.equal(await dialog.locator("select").count(), 0);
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
  if (en) {
    // Reproduce opening a fixed-position menu during the entry animation,
    // then receiving a late scroll event without moving the scroll container.
    const anchored = await choose.evaluate((field) => {
      const body = field.closest(".desk-body");
      body.style.maxHeight = "165px";
      body.scrollTop = 10;
      const modal = field.closest("dialog");
      modal.style.animation = "none";
      void modal.offsetHeight;
      modal.style.animation = "";
      const entry = modal.getAnimations().find((a) => a.animationName === "present");
      entry?.pause();
      if (entry) entry.currentTime = 20;
      field.click();
      const popup = modal.querySelector('[role="listbox"]');
      const anchor = field.getBoundingClientRect();
      const menu = popup.getBoundingClientRect();
      if (entry) entry.currentTime = 100;
      body.dispatchEvent(new Event("scroll"));
      entry?.finish();
      return {
        aligned: Math.abs(anchor.left - menu.left) < 1,
        adjacent: Math.abs(anchor.bottom + 5 - menu.top) < 1,
        open: popup.isConnected,
      };
    });
    assert.deepEqual(anchored, { aligned: true, adjacent: true, open: true });
    await dialog.getByRole("option", { name: "office.config.toml" }).waitFor();
    await choose.evaluate((field) => {
      const body = field.closest(".desk-body");
      body.scrollTop = 0;
      body.dispatchEvent(new Event("scroll"));
      body.style.maxHeight = "";
    });
    await dialog.getByRole("listbox").waitFor({ state: "detached" });
  }
  await choose.click();
  await dialog.getByRole("option", { name: "office.config.toml" }).click();
  await dialog.getByText("https://office.example", { exact: true }).waitFor();
  assert.doesNotMatch(await dialog.innerText(), /private-|internal|home.example|provider missing|找不到会话服务商/);
  assert(!fs.existsSync(log));
  fs.writeFileSync(office, codexConfig("work", "office.example", "changed"));
  await confirm.click();
  await again.waitFor();
  assert(!fs.existsSync(log));
  await again.click();
  await dialog.getByText("https://office.example", { exact: true }).waitFor();
  await confirm.click();
  await dialog.waitFor({ state: "detached" });
  assert.equal(fs.readFileSync(log, "utf8"), [project, profile, "--profile", "office", "resume", id, ""].join("\n"));
  assert.equal(fs.readFileSync(primary, "utf8"), original);
  fs.unlinkSync(log);
  attempts.length = 0;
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
  fs.unlinkSync(log);
  fs.writeFileSync(join(bin, "claude"), script, { mode: 0o700 });
  const chat = read("copy", "codex:" + id, "--to", "claude");
  key = "claude:" + chat.id;
  const former = join(home, ".claude/projects/former");
  fs.mkdirSync(former);
  const moved = join(former, chat.id + ".jsonl");
  fs.renameSync(chat.path, moved);
  await page.reload();
  await open();
  await dialog.locator(".folder-warning").waitFor();
  fs.renameSync(moved, chat.path);
  await confirm.click();
  await again.waitFor();
  assert(!fs.existsSync(log));
  await again.click();
  await confirm.waitFor();
  assert.equal(await dialog.locator(".folder-warning").count(), 0);
  await page.keyboard.press("Escape");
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
