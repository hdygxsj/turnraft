// Check targeted list repair through the packaged CLI. No model calls.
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
const root = fs.realpathSync(fs.mkdtempSync(join(tmpdir(), "turnraft-list-")));
async function check(browser, en) {
  const home = join(root, en ? "en" : "zh");
  const project = join(home, "bookstore");
  const dir = join(home, ".claude/projects/bookstore");
  const store = join(home, ".codex");
  const native = process.env.NATIVE_CODEX_LIST === "1";
  for (const path of [dir, store, project])
    fs.mkdirSync(path, { recursive: true });
  const env = {
    HOME: home,
    CODEX_HOME: store,
    PATH: native ? process.env.PATH : home + ":/usr/bin:/bin",
    HTTP_PROXY: "http://127.0.0.1:1",
    HTTPS_PROXY: "http://127.0.0.1:1",
    LANG: "en_US.UTF-8",
  };
  const cli = (...args) =>
    JSON.parse(
      execFileSync(binary, [...args, "--json"], {
        env,
        cwd: home,
        timeout: 15000,
        stdio: "pipe",
      }),
    );
  const log = join(home, "calls");
  if (!native) {
    // A separate executable makes the CLI exercise its normal app-server transport.
    fs.writeFileSync(
      join(home, "codex"),
      "#!" + process.execPath + "\n" + "(" + mockServer.toString() + ")();\n",
      { mode: 0o700 },
    );
  } else {
    fs.writeFileSync(
      join(store, "config.toml"),
      'model_provider="sample"\n[model_providers.sample]\nname="Fixture"\nwire_api="responses"\nbase_url="http://127.0.0.1:1/v1"\n',
    );
    // Initialize the native index before publication.
    cli("codex-check", "codex:" + randomUUID());
  }
  const first = randomUUID();
  fs.writeFileSync(
    join(dir, randomUUID() + ".jsonl"),
    [
      {
        type: "user",
        cwd: project,
        uuid: first,
        message: {
          role: "user",
          content: en ? "Review the receipt layout" : "检查订单小票的排版",
        },
      },
      {
        type: "assistant",
        cwd: project,
        uuid: randomUUID(),
        parentUuid: first,
        message: {
          role: "assistant",
          content: en ? "The totals line up." : "合计金额已对齐。",
        },
      },
    ]
      .map((x) => JSON.stringify(x))
      .join("\n"),
  );
  fs.writeFileSync(join(store, "office.config.toml"), native
    ? 'model_provider="sample"\n'
    : 'model_provider="work"\n[model_providers.work]\nbase_url="https://office.example/private-path"\n');
  const source = cli("list").sessions[0].key;
  const target = (profile) => cli("copy", source, "--to", "codex", "--dry-run",
    ...(profile ? ["--profile", profile] : [])).review.codex;
  const page = await browser.newPage({
    locale: en ? "en-US" : "zh-CN",
    colorScheme: en ? "dark" : "light",
    viewport: en ? { width: 820, height: 540 } : { width: 1136, height: 744 },
  });
  const errors = [];
  page.setDefaultTimeout(9000);
  page.on("pageerror", (e) => errors.push(e.message));
  const opens = [];
  let retryProfile = true;
  let copy,
    checks = 0;
  await page.exposeFunction("bridge", (cmd, args) => {
    if (cmd === "review_codex_target") {
      if (args.profile && retryProfile) {
        retryProfile = false;
        throw Error("Codex profile unavailable");
      }
      return target(args.profile);
    }
    if (cmd === "review_resume") {
      assert.deepEqual(args, { key: "codex:" + copy.id, profile: "office" });
      return cli("resume", args.key, "--profile", args.profile);
    }
    if (cmd === "sessions") return cli("list");
    if (cmd === "preview") return cli("preview", args.key);
    if (cmd === "copy_review")
      return cli("copy", args.key, "--to", args.to, "--dry-run").review;
    if (cmd === "migrate") {
      assert.deepEqual(args.codexTarget, { profile: "office", token: target("office").token });
      assert.equal(args.token, cli("copy", args.key, "--to", args.to, "--dry-run").review.token);
      copy = cli("copy", args.key, "--to", args.to, "--profile", args.codexTarget.profile);
      if (!native)
        fs.writeFileSync(
          join(home, "row"),
          JSON.stringify({
            id: copy.id,
            cwd: project,
            path: copy.path,
            preview: "private-marker",
          }),
        );
      return copy;
    }
    if (cmd === "desk_request" && args.req.op === "codex_open") {
      opens.push(args.req);
      // No real desktop client should receive a test URL.
      const report = { status: "listed", custom_home: false };
      if (opens.length === 3) report.status = "archived";
      return { report, sent: opens.length === 2 };
    }
    if (cmd === "desk_request" && args.req.op === "codex_check") {
      assert.equal(args.req.project, project);
      checks++;
      assert.equal(args.req.key, "codex:" + copy.id);
      return cli(
        "codex-check",
        args.req.key,
        ...(args.req.refresh ? ["--refresh"] : []),
      );
    }
    return {};
  });
  await page.addInitScript(() => {
    Object.defineProperty(navigator, "platform", { value: "MacIntel", configurable: true });
    window.__TAURI__ = { core: { invoke: window.bridge } };
  });
  await page.goto(pathToFileURL(resolve("ui/index.html")).href);
  await page.click("#choices button");
  await page.locator('#targets input[value="codex"]').check();
  const provider = page.locator(".copy-provider");
  await provider.getByRole("combobox").click();
  await page.getByRole("option", { name: "office.config.toml" }).click();
  await provider.locator(".problem").waitFor();
  assert(await page.locator("#write").isDisabled());
  assert.equal(copy, undefined);
  await provider.locator("button").click();
  await provider.getByRole("combobox").click();
  await page.getByRole("option", { name: "office.config.toml" }).click();
  await provider.getByText(native ? "sample" : "work", {exact:true}).waitFor();
  assert.doesNotMatch(await provider.innerText(), /private-path/);
  assert.equal(await provider.locator("select").count(), 0);
  assert(await provider.evaluate((node) => node.scrollWidth <= node.clientWidth));
  if (process.env.TARGET_SCREENSHOTS) {
    await page.mouse.move(0, 0);
    await page.screenshot({ path: "target/codex_list-profile-" + (en ? "en" : "zh") + ".png", animations: "disabled" });
  }
  await page.click("#write");
  await page.waitForSelector("#done[open]");
  await page.locator("#result button").click();
  await page.locator(".resume-review [role=combobox]").getByText("office.config.toml").waitFor();
  await page.keyboard.press("Escape");
  await page.locator(".resume-review").waitFor({ state: "detached" });
  const original = fs.readFileSync(copy.path);
  assert.equal(JSON.parse(original.toString().split("\n")[0]).payload.model_provider, native ? "sample" : "work");
  assert.equal(checks, 0);
  const status = (s) =>
    page.locator('.codex-list[open][data-status="' + s + '"]');
  await page.click("#check-copy");
  await status("unindexed").waitFor();
  assert.equal(
    await page.locator(".codex-list .thread-key").textContent(),
    copy.id,
  );
  const screenshot = async (state) => {
    const box = status(state);
    await box.waitFor();
    assert(
      await box.evaluate(
        (b) =>
          b.scrollWidth <= b.clientWidth + 1 &&
          b.getBoundingClientRect().bottom <= innerHeight,
      ),
    );
    if (process.env.LIST_SCREENSHOTS)
      await page.screenshot({
        path: resolve(
          "target/codex-list-" + state + (en ? "-en" : "-zh") + ".png",
        ),
        animations: "disabled",
      });
  };
  const launch = page.locator(".codex-list .codex-open");
  await screenshot("unindexed");
  assert.equal(await launch.count(), 0);
  await page.click(".codex-list button.primary");
  await screenshot("listed");
  assert.equal(checks, 2);
  assert.equal(opens.length, 0);
  await launch.click();
  await page.locator(".codex-list .desk-error:not(:empty)").waitFor();
  await launch.click();
  await launch.filter({hasText: en ? "Open request sent" : "已发送打开请求"}).waitFor();
  assert.equal(await page.locator(".codex-list .desk-error").textContent(), "");
  await launch.click();
  await status("archived").waitFor();
  assert.equal(await launch.count(), 0);
  assert.equal(opens.length, 3);
  for (const req of opens)
    assert.deepEqual(req, {op: "codex_open", key: "codex:" + copy.id, project});
  await page.keyboard.press("Escape");
  await page.click("#open");
  await page
    .locator('.session-row[data-key="codex:' + copy.id + '"]')
    .click({ button: "right" });
  await page
    .locator("#item-menu button")
    .filter({ hasText: en ? "Check Codex list" : "检查 Codex 列表" })
    .click();
  await status("listed").waitFor();
  assert.equal(checks, 3);
  await launch.waitFor();
  assert.equal(await page.evaluate(() => {
    const standard = {status: "listed", custom_home: false};
    if (canOpenCodex({...standard, custom_home: true}, "/project")) return false;
    if (canOpenCodex(standard, null)) return false;
    Object.defineProperty(navigator, "platform", { value: "Linux" });
    return !canOpenCodex(standard, "/project");
  }), true);
  assert.deepEqual(fs.readFileSync(copy.path), original);
  assert.equal(cli("list").sessions.length, 2);
  if (!native) {
    const key = "codex:" + copy.id;
    const probe = () => cli("codex-check", key, "--refresh");
    const mode = (s) => fs.writeFileSync(join(home, "mode"), s);
    for (const expected of [
      "listed",
      "archived",
      "non_interactive",
      "account_filtered",
      "provider_filtered",
      "project_mismatch",
      "conflict",
    ]) {
      mode(expected);
      assert.deepEqual(probe(), {
        status: expected,
        refresh_attempted: false,
        custom_home: false,
      });
    }
    mode("unsupported");
    assert.throws(
      probe,
      (e) =>
        !e.stderr.toString().includes("private-marker") &&
        e.stderr.toString().includes("thread filter"),
    );
    mode("unindexed");
    assert.deepEqual(probe(), {
      status: "unindexed",
      refresh_attempted: true,
      custom_home: false,
    });
    const calls = fs
      .readFileSync(log, "utf8")
      .trim()
      .split("\n")
      .map((line) => JSON.parse(line));
    assert.equal(calls.filter((c) => c.method === "thread/read").length, 2);
    for (const c of calls) {
      if (c.method === "initialize") continue;
      if (c.method === "thread/read")
        assert.deepEqual(c.params, { threadId: copy.id, includeTurns: false });
      else {
        assert.equal(c.method, "thread/list");
        assert.deepEqual(c.params.includedThreadIds, [copy.id]);
        assert.equal(c.params.useStateDbOnly, true);
      }
    }
    const size = fs.statSync(log).size;
    fs.copyFileSync(
      copy.path,
      copy.path.replace("rollout-", "rollout-duplicate-"),
    );
    assert.equal(probe().status, "conflict");
    assert.equal(fs.statSync(log).size, size);
  }
  assert.deepEqual(errors, []);
  await page.close();
  console.log(
    en ? "en" : "zh",
    native ? "Codex CLI" : "fixture",
    "index refresh, list verification, context menu and preserved copy passed",
  );
}
function mockServer() {
  const fs = require("node:fs");
  const path = (file) => process.env.HOME + "/" + file;
  const row = JSON.parse(fs.readFileSync(path("row")));
  let mode = fs.existsSync(path("mode"))
    ? fs.readFileSync(path("mode"), "utf8")
    : "pending";
  require("node:readline")
    .createInterface({ input: process.stdin })
    .on("line", (line) => {
      fs.appendFileSync(path("calls"), line + "\n");
      const { method, id, params } = JSON.parse(line);
      let result = {};
      if (method === "thread/read") {
        if (mode === "pending") {
          mode = "listed";
          fs.writeFileSync(path("mode"), mode);
        }
        result.thread = row;
      } else if (method === "thread/list") {
        let visible = true;
        switch (mode) {
          case "pending":
          case "unindexed":
            visible = false;
            break;
          case "archived":
            visible = params.archived;
            break;
          case "non_interactive":
            visible = !!params.sourceKinds;
            break;
          case "account_filtered":
            visible = !params.currentAccountOnly;
            break;
          case "provider_filtered":
            visible = !!params.modelProviders;
            break;
          case "project_mismatch":
            row.cwd = "/different";
            break;
          case "conflict":
            row.path = "/other";
            break;
          case "unsupported":
            row.id = "unrelated";
            break;
        }
        result.data = visible ? [row] : [];
      }
      console.log(JSON.stringify({ id, result }));
    });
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
