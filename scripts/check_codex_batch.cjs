// Check project list repair through the packaged CLI. No model calls.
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
const root = fs.realpathSync(
  fs.mkdtempSync(join(tmpdir(), "turnraft-codex-batch-")),
);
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
  const calls = join(home, "log");
  const database = join(home, "rows");
  if (native) {
    fs.writeFileSync(
      join(store, "config.toml"),
      'model_provider="sample"\n[model_providers.sample]\nname="Fixture"\nwire_api="responses"\nbase_url="http://127.0.0.1:1/v1"\n',
    );
    cli("codex-check", "codex:" + randomUUID());
  } else {
    fs.writeFileSync(
      join(home, "codex"),
      "#!" + process.execPath + "\n(" + mock.toString() + ")();\n",
      { mode: 0o700 },
    );
  }
  const titles = en
    ? [
        "Validate price rounding",
        "Check the receipts",
        "Review the checkout page",
        "Update address validation",
      ]
    : [
        "核对商品价格的舍入规则",
        "检查小票合计金额",
        "检查结算页面",
        "更新收货地址校验规则",
      ];
  for (const title of titles) {
    fs.writeFileSync(
      join(dir, randomUUID() + ".jsonl"),
      JSON.stringify({
        type: "user",
        uuid: randomUUID(),
        cwd: project,
        message: { role: "user", content: title },
      }) + "\n",
    );
  }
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
  page.setDefaultTimeout(8000);
  const errors = [];
  page.on("pageerror", (e) => errors.push(e.message));
  let copies, original;
  const probes = [], opens = [];
  await page.exposeFunction("bridge", (cmd, args) => {
    if (cmd === "review_codex_target") return target(args.profile);
    if (cmd === "sessions") return cli("list");
    if (cmd === "preview") return cli("preview", args.key);
    const batch = (keys) => [
      "copy-project",
      project,
      "--to",
      "codex",
      ...keys.flatMap((k) => ["--only", k]),
    ];
    if (cmd === "preview_project")
      return cli(...batch(args.keys), "--dry-run").items;
    if (cmd === "migrate_project") {
      args = args.request;
      assert.deepEqual(args.codexTarget, { profile: "office", token: target("office").token });
      const result = cli(...batch(args.items.map((x) => x.key)), "--profile", args.codexTarget.profile).results;
      copies = result.map((r) => r.receipt);
      original = copies.map((r) => fs.readFileSync(r.path));
      if (!native)
        fs.writeFileSync(
          database,
          JSON.stringify(
            copies.map((r) => ({
              id: r.id,
              cwd: project,
              path: r.path,
              preview: "private-marker",
              state: "pending",
            })),
          ),
        );
      return result;
    }
    if (cmd === "desk_request" && args.req.op === "codex_open") {
      opens.push(args.req);
      return { report: { status: "account_filtered", custom_home: false }, sent: false };
    }
    if (cmd === "desk_request" && args.req.op === "codex_check_many") {
      const { keys, refresh } = args.req;
      assert.equal(args.req.project,project);
      probes.push(args.req);
      const result = cli(
        "codex-check",
        ...keys,
        ...(refresh ? ["--refresh"] : []),
      );
      return keys.length === 1 ? { [keys[0]]: result } : result;
    }
    return {};
  });
  await page.addInitScript(() => {
    Object.defineProperty(navigator, "platform", { value: "MacIntel" });
    window.__TAURI__ = { core: { invoke: window.bridge, Channel: class {} } };
    Object.defineProperty(navigator, "clipboard", {
      value: {
        writeText: async (text) => {
          window.copied = text;
        },
      },
    });
  });
  await page.goto(pathToFileURL(resolve("ui/index.html")).href);
  await page.locator("#stream article").first().waitFor();
  await page.click("#back-project");
  assert(await page.locator("#check-project").isHidden());
  await page.click("#move-project");
  await page.locator('#targets input[value="codex"]').check();
  const provider = page.locator(".copy-provider");
  await provider.getByRole("combobox").click();
  await page.getByRole("option", { name: "office.config.toml" }).click();
  await provider.getByText(native ? "sample" : "work", {exact:true}).waitFor();
  assert.doesNotMatch(await provider.innerText(), /private-path/);
  assert.equal(await provider.locator("select").count(), 0);
  assert(await provider.evaluate((node) => node.scrollWidth <= node.clientWidth));
  if (process.env.TARGET_SCREENSHOTS) {
    await page.mouse.move(0, 0);
    await page.screenshot({ path: "target/codex_batch-profile-" + (en ? "en" : "zh") + ".png", animations: "disabled" });
  }
  await page.click("#write");
  await page.locator("#report[open]").waitFor();
  assert.equal(copies.length, 4);
  for (const file of original)
    assert.equal(JSON.parse(file.toString().split("\n")[0]).payload.model_provider, native ? "sample" : "work");
  const keys = copies.map((r) => "codex:" + r.id);
  assert.equal(probes.length, 0);
  await page.click("#check-copies");
  const dialog = page.locator(".codex-batch[open]");
  const inputs = dialog.locator(".index-item input");
  const go = dialog.locator("button.primary");
  const count = async (n) =>
    page.waitForFunction(
      (n) =>
        document.querySelectorAll(".codex-batch[open] .index-item input")
          .length === n,
      n,
    );
  await count(4);
  assert.deepEqual(probes[0].keys.sort(), [...keys].sort());
  await dialog.locator(".index-all input").uncheck();
  assert(await go.isDisabled());
  const chosen = await inputs.first().getAttribute("value");
  await inputs.first().check();
  await go.click();
  await count(3);
  assert.deepEqual(probes[1].keys, [chosen]);
  assert(await go.isDisabled());
  await dialog.locator(".index-all input").check();
  assert.match(await go.textContent(), /3/);
  const screenshot = async (name) => {
    assert(
      await dialog.evaluate(
        (d) =>
          d.scrollWidth <= d.clientWidth + 1 &&
          d.getBoundingClientRect().bottom <= innerHeight,
      ),
    );
    assert.doesNotMatch(await dialog.innerText(), /private-marker/);
    if (process.env.BATCH_INDEX_SCREENSHOTS)
      await page.screenshot({
        path: resolve("target/index-" + name + (en ? "-en" : "-zh") + ".png"),
        animations: "disabled",
      });
  };
  await screenshot("partial");
  assert.equal(await dialog.locator(".codex-open").count(), 1);
  assert.equal(await dialog.locator('[data-state="unindexed"] .codex-open').count(), 0);
  await go.click();
  await dialog.locator('[data-state="listed"] .index-item').nth(3).waitFor();
  assert(!probes[2].keys.includes(chosen));
  await screenshot("listed");
  assert.equal(opens.length, 0);
  assert.equal(await dialog.locator(".codex-open").count(), 4);
  const item = dialog.locator(".index-item").nth(2);
  const id = (await item.locator(".index-key").getAttribute("title")).split(" · ").pop();
  await item.locator(".codex-open").click();
  await dialog.locator('[data-state="account_filtered"]').waitFor();
  assert.deepEqual(opens, [{op: "codex_open", project, key: "codex:" + id}]);
  assert.equal(await dialog.locator(".codex-open").count(), 3);
  await dialog.locator(".index-key").first().click();
  assert(keys.includes("codex:" + (await page.evaluate(() => window.copied))));
  await page.keyboard.press("Escape");
  await page.click('#report button[value="close"]');
  await page.locator("#project-items .session-entry").nth(7).waitFor();
  await page.locator("#check-all").check();
  const excluded = page.locator(
    '#project-items input[value="' + keys[0] + '"]',
  );
  await excluded.uncheck();
  assert.match(await page.locator("#check-project").textContent(), /3/);
  await page.click("#check-project");
  await dialog.locator('[data-state="listed"] .index-item').nth(2).waitFor();
  assert.deepEqual(probes[3].keys.sort(), keys.slice(1).sort());
  await page.keyboard.press("Escape");
  assert(!(await excluded.isChecked()));
  assert.deepEqual(errors, []);
  assert.equal(cli("list").sessions.length, 8);
  assert.deepEqual(
    copies.map((r) => fs.readFileSync(r.path)),
    original,
  );
  if (!native) {
    const log = () =>
      fs
        .readFileSync(calls, "utf8")
        .trim()
        .split("\n")
        .map((s) => JSON.parse(s));
    assert.equal(log().filter((r) => r.method === "initialize").length, 4);
    assert.equal(log().filter((r) => r.method === "thread/read").length, 4);
    const size = fs.statSync(calls).size;
    assert.throws(() => cli("codex-check", keys[0], "invalid", "--refresh"));
    assert.throws(() => cli("codex-check", keys[0], keys[0], "--refresh"));
    assert.throws(() => cli("codex-check", keys[0], "--project", project));
    assert.equal(fs.statSync(calls).size, size);
    const rows = JSON.parse(fs.readFileSync(database));
    const set = (states) =>
      fs.writeFileSync(
        database,
        JSON.stringify(rows.map((r, i) => ({ ...r, state: states[i] }))),
      );
    set(["broken", "pending", "listed", "archived"]);
    const result = cli("codex-check", "--project", project, "--refresh");
    assert.deepEqual(
      keys.map((k) => result[k].status),
      ["unavailable", "listed", "listed", "archived"],
    );
    assert.deepEqual(
      keys.map((k) => result[k].refresh_attempted),
      [true, true, false, false],
    );
    set(["loop", "pending", "listed", "archived"]);
    const guarded = cli("codex-check", ...keys, "--refresh");
    assert(
      Object.values(guarded).every(
        (r) => r.status === "unavailable" && !r.refresh_attempted,
      ),
    );
    const history = log();
    assert.equal(history.filter((r) => r.method === "thread/read").length, 6);
    assert(history.some((r) => r.params.cursor));
    for (const r of history.filter((r) => r.method === "thread/list")) {
      assert(
        r.params.includedThreadIds.length > 0 &&
          r.params.includedThreadIds.length <= 100,
      );
      assert(r.params.useStateDbOnly);
    }
  }
  await page.close();
  console.log(
    en ? "en" : "zh",
    native ? "Codex CLI" : "fixture",
    "project list, selective refresh, checked scope and repeat passed",
  );
}
function mock() {
  const fs = require("node:fs");
  const file = process.env.HOME + "/rows";
  const rows = JSON.parse(fs.readFileSync(file));
  require("node:readline")
    .createInterface({ input: process.stdin })
    .on("line", (line) => {
      fs.appendFileSync(process.env.HOME + "/log", line + "\n");
      const { method, id, params } = JSON.parse(line);
      const result = {};
      if (method === "thread/list") {
        const data = rows
          .filter(
            (r) =>
              params.includedThreadIds.includes(r.id) &&
              (params.archived ? r.state === "archived" : r.state === "listed"),
          )
          .reverse();
        const start = Number(params.cursor || 0);
        result.data = data.slice(start, start + 2);
        if (start + 2 < data.length) result.nextCursor = String(start + 2);
        if (rows[0].state === "loop") {
          result.data = [];
          result.nextCursor = "stuck";
        }
      } else if (method === "thread/read") {
        const row = rows.find((r) => r.id === params.threadId);
        if (row.state === "broken") {
          console.log(
            JSON.stringify({ id, error: { message: "private-marker" } }),
          );
          return;
        }
        row.state = "listed";
        fs.writeFileSync(file, JSON.stringify(rows));
        result.thread = row;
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
