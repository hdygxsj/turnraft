// Exercise the desktop flow against real versioned writes in disposable homes.
"use strict";
const assert = require("node:assert/strict");
const { execFileSync } = require("node:child_process");
const fs = require("node:fs");
const { tmpdir } = require("node:os");
const { join, resolve } = require("node:path");
const { pathToFileURL } = require("node:url");
const { randomUUID } = require("node:crypto");
const { chromium } = require("playwright-core");
const binary = resolve(process.argv[2] || "target/debug/turnraft");
const root = fs.realpathSync(
  fs.mkdtempSync(join(tmpdir(), "turnraft-provider-impact-")),
);
async function check(browser, en) {
  const lang = en ? "en" : "zh";
  const home = join(root, lang);
  for (const directory of [".turnraft", ".codex"])
    fs.mkdirSync(join(home, directory), { recursive: true });
  const native = join(home, ".codex/config.toml");
  const read = () => fs.readFileSync(native, "utf8");
  const original = "model = 'native'\n";
  fs.writeFileSync(native, original);
  const profiles = ["Studio", "Research"].map((name, i) => ({
    profile: {
      name,
      id: "dev" + i,
      model: "gpt-5.4",
      protocol: "openai-responses",
      endpoint: "https://" + name.toLowerCase() + ".example/v1",
    },
    secret: "private-fixture-" + i,
  }));
  fs.writeFileSync(
    join(home, ".turnraft/codex.json"),
    JSON.stringify({ profiles, backup: null, pending: null }),
  );
  const folder = join(home, ".codex/sessions/2026/12/01");
  fs.mkdirSync(folder, { recursive: true });
  for (const [path, count, old] of [
    ["/work/mobile/store", 2, 1],
    ["/work/web/store", 1, 2],
  ]) {
    for (let i = 0; i < count + old; i++) {
      const id = randomUUID();
      const payload = {
        id,
        source: "cli",
        cwd: path,
        model_provider: i < count ? "openai" : "turnraft",
      };
      fs.writeFileSync(
        join(folder, "rollout-demo-" + id + ".jsonl"),
        JSON.stringify({ type: "session_meta", payload }) +
          "\nprivate-fixture-message",
      );
    }
  }
  const cli = (...args) => {
    const result = execFileSync(binary, [...args, "--json"], {
      cwd: home,
      env: { HOME: home, PATH: "/usr/bin:/bin" },
      encoding: "utf8",
      timeout: 12000,
      stdio: "pipe",
    });
    assert(!result.includes("private-fixture"));
    return JSON.parse(result);
  };
  const page = await browser.newPage({
    locale: en ? "en-US" : "zh-CN",
    colorScheme: en ? "dark" : "light",
    viewport: { width: 1136, height: 744 },
  });
  const errors = [];
  page.on("pageerror", (e) => errors.push(e.message));
  page.setDefaultTimeout(6500);
  await page.exposeFunction("bridge", (cmd, args) => {
    if (cmd === "sessions") return { sessions: [], unreadable: 0 };
    const path = "/Users/demo/.codex/config.toml";
    if (cmd === "desk_request") {
      if (args.req.op === "get") return { files: [], items: [], path };
      if (args.req.op === "backups")
        return { ...cli("backups", "list", "codex"), path };
      if (args.req.op === "restore") {
        const flags = args.req.version
          ? ["--version", args.req.version]
          : ["--projects"];
        return {
          ...cli("backups", "restore", "codex", args.req.id, ...flags),
          path,
        };
      }
    }
    if (cmd === "profiles")
      return {
        ...cli("api", "status", args.app),
        path,
        storage: "/Users/demo/.turnraft/codex.json",
      };
    if (cmd === "change_profile" || cmd === "restore_api") {
      const op = args.id
        ? ["switch", args.app, args.id]
        : ["restore", args.app];
      if (cmd === "restore_api") op.push("--keep-edits");
      return {
        ...cli(
          "api",
          ...op,
          ...(args.version ? ["--version", args.version] : ["--projects"]),
        ),
        path,
      };
    }
    return {};
  });
  await page.addInitScript(() => {
    window.__TAURI__ = { core: { invoke: window.bridge } };
  });
  await page.goto(pathToFileURL(resolve("ui/index.html")).href);
  await page.click("#view-api");
  const dialog = page.locator("#switcher[open]");
  const impact = dialog.locator(".history-impact");
  const open = async (button, mode) => {
    await button.click();
    await dialog.locator("#apply-change:enabled").waitFor();
    assert.equal(await impact.getAttribute("data-mode"), mode);
  };
  const checkLayout = async () => {
    assert(
      !(await page.locator("body").innerText()).includes("private-fixture"),
    );
    assert(
      await dialog.evaluate((d) => {
        const r = d.querySelector("#apply-change").getBoundingClientRect();
        return (
          r.bottom <= window.innerHeight &&
          r.top > 0 &&
          [d, ...d.querySelectorAll("#switch-body,.history-impact,li")].every(
            (n) => n.scrollWidth <= n.clientWidth + 1,
          )
        );
      }),
    );
  };
  const capture = async (name) => {
    await checkLayout();
    if (process.env.IMPACT_SCREENSHOTS)
      await page.screenshot({
        path: resolve("target/provider-" + name + "-" + lang + ".png"),
        animations: "disabled",
      });
  };
  const button = page.locator(".provider-status button").first();
  await open(button, "provider_changed");
  assert.match(
    await impact.innerText(),
    en ? /3 may be hidden.*3 may reappear/ : /3 条可能隐藏.*3 条可能重新显示/,
  );
  await impact.locator("summary").press("Enter");
  assert.deepEqual(await impact.locator("bdi").allTextContents(), [
    "/work/mobile/store",
    "/work/web/store",
  ]);
  await impact.locator("strong").click();
  await capture("impact");
  await page.keyboard.press("Escape");
  await dialog.waitFor({ state: "hidden" });
  assert.equal(read(), original);
  await page.locator(".provider-actions button").nth(2).click();
  await dialog.waitFor();
  assert.equal(await impact.count(), 0);
  await page.keyboard.press("Escape");
  await open(button, "provider_changed");
  await page.click("#apply-change");
  await page.locator(".current-provider").waitFor();
  assert(read().includes(profiles[0].secret));
  await open(button, "endpoint_changed");
  assert.match(
    await impact.innerText(),
    en ? /send earlier messages/ : /历史内容可能发送/,
  );
  await capture("endpoint");
  await page.setViewportSize({ width: 820, height: 540 });
  await impact.locator("summary").click();
  await checkLayout();
  await page.keyboard.press("Escape");
  await open(page.locator(".native button"), "provider_changed");
  await checkLayout();
  await page.keyboard.press("Escape");
  fs.appendFileSync(native, "\n[mcp_servers.demo]\ncommand='git'\n");
  await page.reload();
  await page.click("#view-api");
  await open(page.locator("#recover-api"), "provider_changed");
  await checkLayout();
  await page.click("#apply-change");
  await dialog.waitFor({ state: "hidden" });
  assert(
    read().includes("mcp_servers.demo") && !read().includes("private-fixture-"),
  );
  const recovered = read();
  fs.unlinkSync(native);
  const absent = cli("backups", "create", "codex").id;
  fs.writeFileSync(native, "model='private-fixture'\nmodel='invalid'\n");
  const invalid = cli("backups", "create", "codex").id;
  fs.writeFileSync(
    native,
    recovered + "\n[mcp_servers.local]\ncommand='private-fixture'\n",
  );
  const active = cli("backups", "list", "codex").items.find(
    (h) => h.reason === "api-restore",
  ).id;
  await page.click("#view-history");
  const compare = (id) =>
    page
      .locator(".backup-row")
      .filter({ hasText: id.slice(0, 8) })
      .locator("button")
      .click();
  const sheet = page.locator("dialog.restore-review[open]");
  const primary = sheet.locator("button.primary");
  for (const id of [absent, invalid]) {
    await compare(id);
    await sheet.locator(".restore-warning").first().waitFor();
    assert(await primary.isDisabled());
    assert(!(await sheet.innerText()).includes("private-fixture"));
    const ack = sheet.locator("input[type=checkbox]");
    await ack.check();
    assert(await primary.isEnabled());
    await ack.uncheck();
    assert(await primary.isDisabled());
    await page.keyboard.press("Escape");
    await sheet.waitFor({ state: "hidden" });
  }
  await compare(active);
  await page.waitForSelector(
    'dialog[open] .history-impact[data-mode="provider_changed"]',
  );
  assert.match(await sheet.locator(".restore-table").innerText(), /MCP/);
  const fits = () =>
    sheet.evaluate(
      (d) =>
        d.scrollWidth <= d.clientWidth + 1 &&
        d.querySelector(".desk-body").scrollWidth <=
          d.querySelector(".desk-body").clientWidth + 1 &&
        d.querySelector(".primary").getBoundingClientRect().bottom <=
          innerHeight,
    );
  assert(await fits());
  await page.setViewportSize({ width: 1136, height: 800 });
  assert(await fits());
  if (process.env.IMPACT_SCREENSHOTS)
    await page.screenshot({
      path: resolve("target/backup-restore-" + lang + ".png"),
      animations: "disabled",
    });
  await sheet.locator(".restore-fields summary").click();
  assert(!(await sheet.innerText()).includes("private-fixture"));
  await page.keyboard.press("Escape");
  await compare(active);
  fs.writeFileSync(native, recovered);
  await primary.click();
  await sheet
    .getByText(en ? "Review again" : "重新核对", { exact: true })
    .waitFor();
  assert.equal(read(), recovered);
  await primary.click();
  await sheet.getByText(en ? "Restore" : "确认恢复", { exact: true }).waitFor();
  assert.equal(read(), recovered);
  assert(!(await sheet.locator(".restore-table").innerText()).includes("MCP"));
  await primary.click();
  await sheet.waitFor({ state: "hidden" });
  assert(read().includes(profiles[0].secret));
  const undo = cli("backups", "list", "codex").items.find(
    (h) => h.reason === "restore",
  );
  await compare(undo.id);
  await primary.click();
  await sheet.waitFor({ state: "hidden" });
  assert.equal(read(), recovered);
  assert.deepEqual(errors, []);
  await page.close();
  console.log(
    lang,
    "provider impact, selective recovery, full restore, stale review, safeguards and undo passed",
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
