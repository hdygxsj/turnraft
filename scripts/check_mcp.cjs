// Real CLI discovery in an isolated home. The browser never starts a server.
"use strict";
const assert = require("node:assert/strict");
const { execFileSync } = require("node:child_process");
const fs = require("node:fs");
const { tmpdir } = require("node:os");
const { join, resolve } = require("node:path");
const { pathToFileURL } = require("node:url");
const { chromium } = require("playwright-core");
const binary = resolve(process.argv[2] || "target/debug/turnraft");

async function check(browser, home, en) {
  const lang = en ? "en" : "zh";
  const dir = join(home, ".nvm/versions/node/v22.0.0/bin");
  fs.mkdirSync(dir, { recursive: true });
  fs.mkdirSync(join(home, ".codex"));
  fs.writeFileSync(join(dir, "book-search"), "#!/bin/sh\ntouch launched\n", {
    mode: 0o700,
  });
  fs.writeFileSync(join(dir, "lint-docs"), "demo", { mode: 0o600 });
  const items = [
    { name: "Books", command: "book-search" },
    { name: "Markdown", command: "lint-docs" },
    { name: "Notes", command: "notes-preview-demo" },
    { name: "Design", host: "https://design.example" },
    { name: "Calendar", command: "calendar-demo", enabled: false },
  ].map((s) => ({ enabled: true, env: [], local: !!s.command, ...s }));
  const native = join(home, ".codex/config.toml");
  const config = items
    .map((s) =>
      [
        "[mcp_servers." + s.name + "]",
        s.command ? 'command = "' + s.command + '"' : 'url = "' + s.host + '"',
        "enabled = " + s.enabled,
        "",
      ].join("\n"),
    )
    .join("\n");
  fs.writeFileSync(native, config);
  const page = await browser.newPage({
    locale: en ? "en-US" : "zh-CN",
    colorScheme: en ? "dark" : "light",
    viewport: en ? { width: 820, height: 540 } : { width: 1136, height: 744 },
  });
  const errors = [],
    calls = [];
  let layout = null, multiple = false;
  const checkedFiles = [];
  const previews = [];
  let stale = false,
    release,
    started;
  const pending = new Promise((resolve) => {
    started = resolve;
  });
  page.on("pageerror", (e) => errors.push(e.message));
  page.setDefaultTimeout(6000);
  await page.exposeFunction("bridge", async (cmd, args) => {
    if (cmd === "sessions") return { sessions: [], unreadable: 0 };
    if (cmd === "test_stdio") {
      calls.push(cmd);
      assert.equal(args.hash, "shown");
      assert.equal(args.name, "Books");
      throw new Error("Cancelled");
    }
    if (cmd !== "desk_request") return {};
    const req = args.req;
    if (req.op === "app_notices" && req.action === "list") return { items: [] };
    if (req.app === "opencode") {
      if (req.op === "mcp_files") {
        const files = [{ file: "opencode.jsonc", count: layout ? 2 : 0, exists: true, layout }];
        if (multiple) files.push({ file: "opencode.json", count: 1, exists: true, layout });
        return { selected: files[0].file, files };
      }
      const path = "/Users/demo/.config/opencode/" + req.file;
      if (req.op === "check_commands") {
        checkedFiles.push(req.file);
        return { items: [{ name: "Notes", status: "missing" }], issues: 1 };
      }
      if (req.op === "copy") assert.equal(req.file, multiple ? "opencode.json" : "opencode.jsonc");
      if (req.op === "get")
        return {
          path,
          hash: "shown",
          files: [],
          layout,
          items: req.file === "opencode.json" ? items.slice(2, 3) : layout ? items.slice(0, 2) : [],
        };
      assert.equal(req.op, "copy");
      assert.equal(req.name, "Books");
      assert.equal(req.from, "codex");
      assert(!req.version);
      previews.push(req.layout);
      return {
        path,
        before: 2,
        after: 100,
        changed: true,
        version: "test",
        details: {
          layout: req.layout,
          server: { type: "local", command: ["book-search"] },
          omitted_env: [],
        },
      };
    }
    if (req.op === "get")
      return {
        path: "/Users/demo/.codex/config.toml",
        hash: "shown",
        files: [],
        items,
      };
    calls.push(req.op);
    assert.equal(req.hash, "shown");
    assert.equal(req.op, "check_commands");
    assert.equal(req.app, "codex");
    if (stale) throw new Error("MCP settings changed");
    const result = JSON.parse(
      execFileSync(binary, ["mcp-check", "codex", "--json"], {
        cwd: home,
        env: { HOME: home, PATH: "/usr/bin:/bin" },
        timeout: 8000,
      }),
    );
    if (req.name) {
      result.items = result.items.filter((x) => x.name === req.name);
      result.issues = result.items.filter((x) => x.status !== "found").length;
    }
    if (calls.length === 4)
      await new Promise((resolve) => {
        release = resolve;
        started();
      });
    return result;
  });
  await page.addInitScript(() => {
    window.__TAURI__ = {
      core: {
        invoke: async (...args) => {
          try {
            return await window.bridge(...args);
          } catch (e) {
            throw e.message;
          }
        },
      },
    };
  });
  await page.goto(pathToFileURL(resolve("ui/index.html")).href);
  const open = () => page.locator("#view-mcp").click();
  const rows = page.locator(".mcp-server");
  const all = page.getByRole("button", {
    name: en ? "Check all binaries" : "检查全部命令",
    exact: true,
  });
  const single = rows.first().getByRole("button", {
    name: en ? "Check binary" : "检查命令",
    exact: true,
  });
  const run = rows
    .first()
    .getByRole("button", { name: en ? "Run test" : "运行测试", exact: true });
  await open();
  await all.waitFor();
  assert.deepEqual(calls, []);
  await all.click();
  await page
    .locator(".mcp-notice")
    .filter({ hasText: en ? "2 issues" : "2 个需处理" })
    .waitFor();
  assert.equal(await rows.count(), 5);
  const statuses = await rows.locator(".mcp-status").allTextContents();
  assert.match(statuses[0], /nvm/);
  assert.match(statuses[1], /permissions|权限/);
  assert.match(statuses[2], /Not found|未找到/);
  assert.deepEqual(statuses.slice(3), ["", ""]);
  assert.deepEqual(calls, ["check_commands"]);
  assert(
    await page
      .locator("#workspace")
      .evaluate((n) => n.scrollWidth <= n.clientWidth + 1),
  );
  await page.screenshot({
    path: "target/mcp-check-" + lang + ".png",
    animations: "disabled",
  });
  const more = rows.first().locator('button[aria-haspopup="menu"]');
  await more.click();
  const env = page.getByRole("menuitem", {
    name: en ? "Environment variables" : "环境变量",
  });
  await env.waitFor();
  await page.keyboard.press("Escape");
  assert(await more.evaluate((b) => document.activeElement === b));
  await rows.first().click({ button: "right" });
  await env.click();
  await page.locator("dialog[open] input[type=password]").first().waitFor();
  await page.keyboard.press("Escape");
  await rows
    .first()
    .getByRole("button", { name: en ? /Copy to/ : /复制到/ })
    .click();
  await page
    .locator("dialog[open] button")
    .filter({ hasText: "Claude Code" })
    .waitFor();
  const copyTarget = page
    .locator("dialog[open]")
    .getByRole("button", { name: "OpenCode" });
  await copyTarget.click();
  const choices = page.locator(".mcp-layout .mcp-format");
  await choices.first().waitFor();
  assert.equal(await choices.count(), 2);
  assert(
    await page
      .locator(".mcp-layout .desk-body")
      .evaluate((node) => node.scrollWidth <= node.clientWidth + 1),
  );
  await page.screenshot({
    path: "target/mcp-format-" + lang + ".png",
    animations: "disabled",
  });
  await page.keyboard.press("Escape");
  assert.deepEqual(previews, []);
  await copyTarget.click();
  const index = en ? 1 : 0;
  const selected = index ? "servers" : "direct";
  await choices.nth(index).click();
  const preview = page
    .locator("dialog[open] pre")
    .filter({ hasText: "book-search" });
  await preview.waitFor();
  assert.deepEqual(previews, [selected]);
  await page.keyboard.press("Escape");
  layout = selected;
  await copyTarget.click();
  await preview.waitFor();
  assert.equal(await choices.count(), 0);
  assert.deepEqual(previews, [selected, selected]);
  await page.keyboard.press("Escape");
  multiple = true;
  await copyTarget.click();
  await choices.nth(1).click();
  await preview.waitFor();
  assert.deepEqual(previews, [selected, selected, selected]);
  await page.keyboard.press("Escape");
  await page.keyboard.press("Escape");
  await single.click();
  await page
    .locator(".mcp-notice")
    .filter({ hasText: en ? "1 checked" : "已检查 1" })
    .waitFor();
  await run.click();
  await page
    .locator(".mcp-notice")
    .filter({ hasText: en ? "Cancelled" : "已取消" })
    .waitFor();
  await all.click();
  await Promise.race([
    pending,
    new Promise((_, reject) => {
      setTimeout(
        () => reject(new Error("Delayed check did not start")),
        6000,
      ).unref();
    }),
  ]);
  assert(await run.isDisabled());
  await page.locator("#view-rules").click();
  assert(release);
  release();
  await open();
  await all.waitFor();
  assert.equal(await rows.first().locator(".mcp-status").textContent(), "");
  stale = true;
  await all.click();
  const refresh = page.locator(".mcp-notice button");
  await refresh.waitFor();
  assert(await run.isDisabled());
  await refresh.click();
  await all.waitFor();
  assert(await run.isEnabled());
  assert.deepEqual(calls, [
    "check_commands",
    "check_commands",
    "test_stdio",
    "check_commands",
    "check_commands",
  ]);
  await page
    .locator("#tool-side")
    .getByRole("button", { name: "OpenCode" })
    .click();
  await page
    .locator(".desk-path")
    .filter({ hasText: en ? "disabled" : "enabled" })
    .waitFor();
  assert.equal(await rows.count(), 2);
  const file = page.locator("#mcp-file");
  await file.click();
  const option = page.getByRole("option", { name: /^opencode\.json ·/ });
  await option.waitFor();
  await page.screenshot({ path: "target/mcp-files-" + lang + ".png", animations: "disabled" });
  await option.click();
  await rows.filter({hasText:"Notes"}).waitFor();
  assert.equal(await rows.count(), 1);
  await single.click();
  await page.locator(".mcp-notice").filter({ hasText: en ? "1 checked" : "已检查 1" }).waitFor();
  assert.deepEqual(checkedFiles, ["opencode.json"]);
  await page.locator("#reload").click();
  await rows.filter({hasText:"Notes"}).waitFor();
  assert.equal(await file.evaluate(b => b.value), "opencode.json");
  assert.deepEqual(errors, []);
  assert(!fs.existsSync(join(home, "launched")));
  assert.equal(fs.readFileSync(native, "utf8"), config);
  await page.close();
  console.log(
    lang,
    "MCP checks, stale settings, cancellation and navigation passed",
  );
}

async function main() {
  const browser = await chromium.launch({
    executablePath:
      process.env.CHROME_BIN ||
      "/Applications/Google Chrome.app/Contents/MacOS/Google Chrome",
  });
  const home = fs.realpathSync(fs.mkdtempSync(join(tmpdir(), "turnraft-mcp-")));
  try {
    for (const en of [false, true])
      await check(browser, join(home, en ? "en" : "zh"), en);
  } finally {
    await browser.close();
    fs.rmSync(home, { recursive: true, force: true });
  }
}
main().catch((e) => {
  console.error(e);
  process.exitCode = 1;
});
