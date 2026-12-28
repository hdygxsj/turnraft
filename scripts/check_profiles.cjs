// Exercise the desktop flow against real versioned writes in disposable homes.
"use strict";
const assert = require("node:assert/strict");
const { execFileSync } = require("node:child_process");
const fs = require("node:fs");
const { tmpdir } = require("node:os");
const { join, resolve } = require("node:path");
const { pathToFileURL } = require("node:url");
const { chromium } = require("playwright-core");
const binary = resolve(process.argv[2] || "target/debug/turnraft");
const root = fs.realpathSync(
  fs.mkdtempSync(join(tmpdir(), "turnraft-profiles-")),
);
async function check(browser, en) {
  const lang = en ? "en" : "zh";
  const home = join(root, lang);
  for (const directory of [".turnraft", ".codex"])
    fs.mkdirSync(join(home, directory), { recursive: true });
  const native = join(home, ".codex/config.toml");
  const read = () => fs.readFileSync(native, "utf8");
  const original = "model = 'native'\nmodel_reasoning_effort = 'low'\n";
  fs.writeFileSync(native, original);
  const secret = "demo-private-key";
  const profile = {
    id: "profile-1",
    name: en ? "Development" : "开发环境",
    endpoint: "https://gateway.example/v1",
    model: "model-1",
    protocol: "openai-responses",
    effort: "high",
  };
  fs.writeFileSync(
    join(home, ".turnraft/codex.json"),
    JSON.stringify({
      profiles: [{ profile, secret }],
      backup: null,
      pending: null,
    }),
  );
  const cli = (...args) => execute("api", ...args);
  const backups = (op, ...args) => execute("backups", op, "codex", ...args);
  function execute(...args) {
    const raw = execFileSync(binary, [...args, "--json"], {
      cwd: home,
      env: { HOME: home, PATH: "/usr/bin:/bin" },
      timeout: 12000,
      stdio: "pipe",
      encoding: "utf8",
    });
    assert(!raw.includes(secret) && !raw.includes("changed-secret"));
    return JSON.parse(raw);
  }
  const switchProfile = () => {
    const before = read();
    const args = ["switch", "codex", profile.id];
    const preview = cli(...args);
    assert.equal(preview.applied, false);
    assert.equal(read(), before);
    assert.equal(cli(...args, "--version", preview.version).applied, true);
    assert(read().includes(secret));
  };
  switchProfile();
  const restore = cli("restore", "codex");
  assert.equal(restore.applied, false);
  assert(read().includes(secret));
  assert.equal(
    cli("restore", "codex", "--version", restore.version).applied,
    true,
  );
  assert.equal(read(), original);
  for (let i = 0; i < 5; ++i) {
    switchProfile();
    const plan = cli("restore", "codex");
    cli("restore", "codex", "--version", plan.version);
  }
  switchProfile();
  const extra = "\n# local edit\n[mcp_servers.demo]\ncommand = 'git'\n";
  fs.appendFileSync(native, extra);
  const page = await browser.newPage({
    locale: en ? "en-US" : "zh-CN",
    colorScheme: en ? "dark" : "light",
    viewport: en ? { width: 820, height: 540 } : { width: 1136, height: 744 },
  });
  const errors = [];
  page.on("pageerror", (e) => errors.push(e.message));
  page.setDefaultTimeout(6500);
  let historyRequest;
  await page.exposeFunction("bridge", (cmd, args) => {
    if (cmd === "sessions") return { sessions: [], unreadable: 0 };
    if (cmd === "desk_request") {
      const path = "/Users/demo/.codex/config.toml";
      if (args.req.op === "get") return { files: [], items: [], path };
      if (args.req.op === "backups") {
        historyRequest = args.req;
        return { ...backups("list"), path };
      }
      if (args.req.op === "snapshot") return backups("create");
      if (args.req.op === "clean_backups") {
        const { policy, version, ids } = args.req;
        try {
          return {
            ...backups(
              "clean",
              "--policy",
              policy,
              ...(version
                ? ["--version", version, ...ids.flatMap((id) => ["--only", id])]
                : []),
            ),
            path,
          };
        } catch (e) {
          throw new Error(e.stderr || e.message);
        }
      }
    }
    if (args?.app === "opencode") {
      const version = args.version ? ["--version", args.version] : [];
      const format = args.format ? ["--format", args.format] : [];
      const result = cmd === "profiles"
        ? cli("status", args.app)
        : args.id
          ? cli("switch", args.app, args.id, ...format, ...version)
          : cli("restore", args.app, ...version);
      assert.equal(result.path, join(home, ".config/opencode/opencode.jsonc"));
      return {
        ...result,
        path: "/Users/demo/.config/opencode/opencode.jsonc",
        storage: "/Users/demo/.turnraft/opencode.json",
      };
    }
    if (cmd === "profiles" || cmd === "restore_api") {
      try {
        const data =
          cmd === "profiles"
            ? cli("status", args.app)
            : cli(
                "restore",
                args.app,
                "--keep-edits",
                ...(args.version ? ["--version", args.version] : []),
              );
        assert.equal(data.path, native);
        return { ...data, path: "/Users/demo/.codex/config.toml" };
      } catch (e) {
        throw new Error(e.stderr || e.message);
      }
    }
    return {};
  });
  await page.addInitScript(() => {
    window.__TAURI__ = { core: { invoke: window.bridge } };
  });
  await page.goto(pathToFileURL(resolve("ui/index.html")).href);
  await page.click("#view-api");
  const capture = async (name) => {
    assert(
      !(await page
        .locator("body")
        .evaluate(
          (e) =>
            e.innerText.includes("demo-private-key") ||
            e.innerText.includes("changed-secret"),
        )),
    );
    for (const selector of [
      "#workspace",
      ".api-recovery",
      "#switcher[open]",
      ".backup-dialog[open]",
      ".backup-candidates",
    ])
      assert(
        await page
          .locator(selector)
          .evaluateAll((nodes) =>
            nodes.every((n) => n.scrollWidth <= n.clientWidth + 1),
          ),
        selector,
      );
    if (process.env.PROFILE_SCREENSHOTS)
      await page.screenshot({
        path: resolve("target/" + name + "-" + lang + ".png"),
        animations: "disabled",
      });
  };
  const open = async () => {
    await page.click("#recover-api");
    await page.locator("#apply-change:enabled").waitFor();
    assert.match(
      await page.innerText(".api-fields"),
      /model_providers\.turnraft/,
    );
  };
  await page.waitForSelector("#recover-api");
  const buttons = await page
    .locator(".api-recovery button")
    .evaluateAll((nodes) => nodes.map((n) => n.getBoundingClientRect().top));
  assert.equal(buttons[0], buttons[1]);
  await capture("profiles");
  const current = read();
  await open();
  await capture("restore");
  await page.keyboard.press("Escape");
  assert.equal(read(), current);
  await open();
  const later = "# added after preview\n";
  fs.appendFileSync(native, later);
  await page.click("#apply-change");
  await page.waitForSelector("#switcher .problem:not(:empty)");
  assert.match(
    await page.innerText("#switcher .problem"),
    en ? /refresh/ : /刷新/,
  );
  assert.equal(read(), current + later);
  await page.click('#switcher [data-t="cancel"]');
  await page.click("#reload");
  await open();
  await page.click("#apply-change");
  await page.waitForSelector("#switcher", { state: "hidden" });
  await page.waitForSelector(".provider-status button");
  assert(!read().includes(secret));
  assert(
    read().includes("model = 'native'") &&
      read().includes("model_reasoning_effort = 'low'"),
  );
  assert(read().includes(extra.trim() + "\n" + later));
  assert.equal(cli("status", "codex").active, null);
  switchProfile();
  fs.writeFileSync(native, read().replace(secret, "changed-secret"));
  const modified = read();
  await page.click("#reload");
  await page.waitForSelector("#api-history");
  assert.equal(
    await page.locator("#recover-api,.provider-status button").count(),
    0,
  );
  await capture("conflict");
  await page.click("#api-history");
  await page.waitForSelector("#backup-clean");
  await page.click(".tool-heading .primary");
  await page.waitForSelector(".backup-current");
  await capture("backups");
  const list = () => backups("list").items;
  const beforeCleanup = list();
  const manual = beforeCleanup.find((h) => h.protected === "manual");
  assert(manual.matches_current);
  const openCleanup = async () => {
    await page.click("#backup-clean");
    await page.waitForSelector("#backup-remove:disabled");
  };
  await openCleanup();
  await page.click("#backup-policy");
  await page.click("#picker-item-1");
  await page.waitForSelector(".backup-empty");
  await page.click("#backup-policy");
  await page.click("#picker-item-0");
  await page.waitForSelector("#backup-remove:disabled");
  await page.check(".backup-all input");
  const first = page.locator(".backup-entry input").first();
  assert.equal(
    await page.locator(".backup-entry .backup-id").first().innerText(),
    (await first.inputValue()).slice(0, 8),
  );
  await first.uncheck();
  assert(
    await page.locator(".backup-all input").evaluate((b) => b.indeterminate),
  );
  await capture("cleanup");
  await page.keyboard.press("Escape");
  assert.deepEqual(list(), beforeCleanup);
  await openCleanup();
  await first.check();
  backups("create");
  await page.click("#backup-remove");
  await page.waitForSelector(".backup-dialog .desk-error:not(:empty)");
  assert.equal(list().length, beforeCleanup.length + 1);
  await page.keyboard.press("Escape");
  await openCleanup();
  const id = await first.inputValue();
  await first.check();
  await page.click("#backup-remove");
  await page.waitForSelector(".backup-dialog", { state: "detached" });
  const after = list();
  assert.equal(after.length, beforeCleanup.length);
  assert(!after.some((h) => h.id === id));
  assert(after.some((h) => h.id === manual.id));
  assert(
    beforeCleanup
      .filter((h) => h.id !== id)
      .every((h) => after.some((v) => v.id === h.id)),
  );
  const plan = backups("restore", manual.id);
  assert.equal(plan.changed, false);
  assert.equal(plan.applied, false);
  assert.equal(historyRequest.kind, "api");
  assert.equal(historyRequest.app, "codex");
  assert.equal(read(), modified);
  const target = after.find((h) => h.reason === "api-reset");
  const review = backups("restore", target.id);
  assert(review.changed && !review.applied);
  const restored = backups("restore", target.id, "--version", review.version);
  assert(restored.applied && read().includes(secret));
  assert.equal(cli("status", "codex").active, profile.id);
  const undo = backups("restore", manual.id);
  backups("restore", manual.id, "--version", undo.version);
  assert.equal(read(), modified);
  const directory = join(home, ".config/opencode");
  fs.mkdirSync(directory, { recursive: true });
  const settings = join(directory, "opencode.jsonc");
  const initial = "{ /* local settings */ }";
  fs.writeFileSync(settings, initial);
  const common = { ...profile, effort: "", models: ["model-2"] };
  fs.writeFileSync(
    join(home, ".turnraft/opencode.json"),
    JSON.stringify({
      profiles: [
        { profile: { ...common, protocol: "openai" }, secret },
        { profile: { ...common, name: "Responses", id: "profile-2" }, secret },
      ],
      backup: null,
      pending: null,
    }),
  );
  await page.click("#view-api");
  await page.locator("#tool-side button").filter({ hasText: "OpenCode" }).click();
  const switchButton = page.locator(".provider-status button").first();
  await switchButton.click();
  const picker = page.locator("#switch-format");
  await picker.waitFor();
  assert(await page.isDisabled("#apply-change"));
  await page.keyboard.press("Escape");
  assert.equal(fs.readFileSync(settings, "utf8"), initial);
  await switchButton.click();
  for (const [key, scope] of [["v1", "provider"], ["v2", "providers"]]) {
    await picker.locator(`[data-format="${key}"]`).click();
    await page.locator("#apply-change:enabled").waitFor();
    assert.equal(await picker.locator('[aria-pressed="true"]').getAttribute("data-format"), key);
    assert((await page.innerText(".api-fields")).split(", ").includes(scope + ".turnraft"));
    assert.equal(fs.readFileSync(settings, "utf8"), initial);
  }
  assert(await page.locator("#switch-body").evaluate((b) => b.scrollHeight <= b.clientHeight + 1));
  if (process.env.PROFILE_SCREENSHOTS) await page.waitForSelector("#item-status:empty", { state: "attached" });
  await capture("opencode-api");
  await page.click("#apply-change");
  await page.waitForSelector(".native button");
  assert.match(fs.readFileSync(settings, "utf8"), /"providers"/);
  assert.match(await page.innerText(".native"), /OpenCode 2/);
  await switchButton.click();
  await page.locator("#apply-change:enabled").waitFor();
  assert(await picker.isHidden());
  assert.match(await page.innerText("#change-fields"), /Responses/);
  await page.click("#apply-change");
  await page.locator("#switcher").waitFor({ state: "hidden" });
  assert.match(fs.readFileSync(settings, "utf8"), /openai-compatible\/responses/);
  await page.click(".native button");
  await page.click("#apply-change:enabled");
  await page.locator("#switcher").waitFor({ state: "hidden" });
  assert.equal(fs.readFileSync(settings, "utf8"), initial);
  assert.deepEqual(errors, []);
  await page.close();
  console.log(
    lang,
    "preview, cancel, stale write, selective restore, changed credentials and selective snapshot cleanup and OpenCode format selection passed",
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
