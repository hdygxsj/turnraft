"use strict";
// Real CLI, synthetic sessions and a disposable save target in place of the native chooser.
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
  fs.mkdtempSync(join(tmpdir(), "turnraft-export-")),
);

async function check(browser, en) {
  const home = join(root, en ? "en" : "zh");
  const project = join(home, "bookstore");
  const dir = join(home, ".codex/sessions/2026/12/01");
  for (const path of [dir, project]) fs.mkdirSync(path, { recursive: true });
  const cli = (...args) =>
    JSON.parse(
      execFileSync(binary, [...args, "--json"], {
        cwd: home,
        env: { HOME: home, PATH: "/usr/bin:/bin" },
        timeout: 12000,
        stdio: "pipe",
      }),
    );
  const id = randomUUID();
  const source = join(dir, "rollout-sample-" + id + ".jsonl");
  const message = (role, content) => ({ type: "message", role, content });
  const records = [
    message("user", en ? "Review the checkout tests" : "检查订单测试"),
    {
      type: "function_call",
      call_id: "check",
      name: "Run",
      arguments: JSON.stringify({args: ["deploy", "--token", "test-marker"]}),
    },
    { type: "function_call_output", call_id: "check", output: "linked-marker" },
    message(
      "assistant",
      en ? "The checkout tests passed." : "订单测试已通过。",
    ),
    message("user", en ? "Which files changed?" : "改动了哪些文件？"),
    { type: "function_call", call_id: "diff", name: "Read", arguments: "{}" },
    {
      type: "function_call_output",
      call_id: "diff",
      output: "checkout.test.ts",
    },
    message(
      "assistant",
      en ? "Only checkout.test.ts changed." : "只改动了 checkout.test.ts。",
    ),
  ];
  const write = () =>
    fs.writeFileSync(
      source,
      [
        { type: "session_meta", payload: { id, cwd: project } },
        ...records.map((payload) => ({ type: "response_item", payload })),
      ]
        .map((r) => JSON.stringify(r))
        .join("\n"),
    );
  write();
  const page = await browser.newPage({
    locale: en ? "en-US" : "zh-CN",
    colorScheme: en ? "dark" : "light",
    viewport: en ? { width: 820, height: 540 } : { width: 1136, height: 744 },
  });
  page.setDefaultTimeout(6000);
  const errors = [];
  page.on("pageerror", (e) => errors.push(e.message));
  const path = join(home, "export.html");
  let stale = true,
    delayed;
  await page.exposeFunction("bridge", async (cmd, args) => {
    if (cmd === "sessions") return cli("list");
    if (cmd === "preview") return cli("preview", args.key);
    if (["review_export", "export_session", "inspect_export"].includes(cmd)) {
      const params = [
        "export",
        args.key,
        "--format",
        args.format,
        ...(args.mask !== false ? [] : ["--unmasked"]),
      ];
      if (args.selection) {
        params.push("--source-version", args.selection.version);
        for (const n of args.selection.records) params.push("--hide-record", String(n));
      }
      if (cmd === "inspect_export") return cli(...params, "--inspect-records", args.token);
      if (cmd === "review_export") {
        const r = cli(...params, "--dry-run");
        if (args.format === "md" && !args.mask)
          await new Promise((resolve) => {
            delayed = resolve;
          });
        return r;
      }
      if (stale) {
        stale = false;
        records.push(message("user", "Changed"));
        write();
        assert.throws(
          () => cli(...params, "--review", args.token, "--output", path),
          /preview expired/,
        );
        throw new Error("Export preview expired");
      }
      cli(...params, "--review", args.token, "--output", path);
      return path;
    }
    return {};
  });
  await page.addInitScript(() => {
    window.__TAURI__ = { core: { invoke: window.bridge } };
  });
  await page.goto(pathToFileURL(resolve("ui/index.html")).href);
  const open = async () => {
    await page.locator(".session-row").first().click({ button: "right" });
    await page
      .locator("#item-menu button")
      .filter({ hasText: en ? "Export chat" : "导出会话" })
      .click();
  };
  await open();
  const d = page.locator(".export-review[open]");
  const mask = d.locator(".desk-check input").first();
  const consent = d.locator(".export-consent input");
  const picker = d.getByRole("combobox");
  const save = d.locator(".primary");
  const ready = () => d.locator(".export-counts strong").first().waitFor();
  await ready();
  assert.equal(
    await d.locator(".export-counts strong").nth(1).innerText(),
    "2",
  );
  assert.doesNotMatch(
    await d.innerText(),
    /test-marker|linked-marker|checkout tests|检查订单测试/,
  );
  assert.equal(await d.locator("select").count(), 0);
  const expand = d.locator(".export-withheld summary");
  const links = d.locator(".export-withheld button");
  await expand.click();
  assert.equal(await links.count(), 2);
  assert.doesNotMatch(await d.textContent(), /test-marker|linked-marker/);
  assert.match(await d.innerText(), en ? /Linked tool record/ : /关联工具记录/);
  records[2].output = "changed-marker";
  write();
  await links.last().click();
  await d.locator(".desk-error:not(:empty)").waitFor();
  assert(!fs.existsSync(path));
  assert.equal(await page.locator("#stream .hit").count(), 0);
  assert.doesNotMatch(await d.textContent(), /changed-marker/);
  fs.renameSync(source, source + ".gone");
  await expand.click();
  await links.first().click();
  assert(await save.isDisabled());
  assert.equal(await links.count(), 0);
  assert.equal(await page.locator("#stream .hit").count(), 0);
  records[2].output = "linked-marker";
  write();
  await page.keyboard.press("Escape");
  await open();
  await expand.click();
  await links.last().click();
  await d.waitFor({ state: "detached" });
  const hit = page.locator("#stream .activity-record.hit");
  await hit.waitFor();
  assert.match(await hit.innerText(), /linked-marker/);
  assert(await page.locator("#stream").evaluate(n => n === document.activeElement));
  assert(!fs.existsSync(path));
  await page.reload();
  await open();
  await ready();
  await mask.uncheck();
  assert.equal(await links.count(), 0);
  assert(await d.locator(".export-inspect").isHidden());
  assert(await save.isDisabled());
  await picker.click();
  await page.getByRole("option", { name: "HTML", exact: true }).click();
  await ready();
  assert(delayed);
  delayed();
  await page.waitForFunction(
    () =>
      document.querySelector(".export-review .desk-picker").value === "html",
  );
  assert(await save.isDisabled());
  await consent.check();
  assert(await save.isEnabled());
  await save.click();
  await d.locator(".desk-error:not(:empty)").waitFor();
  assert(!fs.existsSync(path));
  assert(!(await consent.isChecked()));
  assert(await save.isDisabled());
  assert.equal(
    await d.locator(".export-counts strong").first().innerText(),
    "9",
  );
  await mask.check();
  await ready();
  assert(await save.isEnabled());
  assert(await d.evaluate((n) => n.scrollWidth <= n.clientWidth + 1));
  const shot = async (name) => {
    if (process.env.EXPORT_SCREENSHOTS)
      await page.screenshot({
        path: resolve("target/export-" + name + (en ? "-en" : "-zh") + ".png"),
        animations: "disabled",
      });
  };
  await shot("review");
  await expand.click();
  await page.mouse.move(0, 0);
  assert(await d.evaluate(n => n.scrollWidth <= n.clientWidth + 1));
  await shot("withheld");
  const panel = page.locator(".export-records[open]");
  const inspect = d.locator(".export-inspect");
  const search = panel.locator("input[type=search]");
  const checks = panel.locator("input[type=checkbox]");
  const apply = panel.locator(".primary");
  await inspect.click();
  await search.waitFor();
  assert.doesNotMatch(await panel.textContent(), /test-marker|linked-marker/);
  assert.equal(await checks.count(), 7);
  assert(await panel.evaluate(n => n.scrollWidth <= n.clientWidth + 1));
  assert(await search.evaluate(n => n === document.activeElement));
  await checks.first().check();
  await page.mouse.move(0, 0);
  await panel.locator(".export-list").evaluate(n => n.scrollTop = 0);
  await shot("records");
  await search.fill("checkout.test.ts");
  await panel.locator("mark").first().waitFor();
  assert.equal(await checks.count(), 2);
  await page.mouse.move(0, 0);
  await shot("matches");
  await checks.first().check();
  await panel.locator("[aria-pressed]").click();
  assert.equal(await checks.count(), 1);
  await page.keyboard.press("Escape");
  assert.equal(await checks.count(), 2);
  await apply.click();
  await ready();
  assert.equal(await d.locator(".export-counts strong").nth(1).innerText(), "5");
  assert(await mask.isDisabled());
  await picker.click();
  await page.getByRole("option", { name: "JSON", exact: true }).click();
  await ready();
  await inspect.click();
  await search.waitFor();
  assert.doesNotMatch(await panel.textContent(), /Review the checkout|检查订单测试|\bdiff\b|\bRead\b/);
  assert.equal(await panel.locator("input:checked").count(), 2);
  await page.keyboard.press("Escape");
  await d.locator(".export-clear").click();
  await ready();
  assert(await mask.isEnabled());
  await picker.click();
  await page.getByRole("option", { name: "HTML", exact: true }).click();
  await ready();
  await inspect.click();
  await search.fill("#9");
  await panel.getByText("Changed", {exact:true}).waitFor();
  await panel.locator("output").filter({hasText: "1 – 1 / 1"}).waitFor();
  await checks.check();
  records[8].content = "New value";
  write();
  await apply.click();
  await d.locator(".desk-error:not(:empty)").waitFor();
  assert(await save.isDisabled());
  assert(!fs.existsSync(path));
  await d.locator(".export-clear").click();
  await ready();
  await inspect.click();
  await search.fill("#9");
  await panel.getByText("New value", {exact:true}).waitFor();
  await panel.locator("output").filter({hasText: "1 – 1 / 1"}).waitFor();
  await checks.check();
  await apply.click();
  await ready();
  await save.click();
  await d.waitFor({ state: "detached" });
  const html = fs.readFileSync(path, "utf8");
  assert.doesNotMatch(html, /linked-marker|test-marker/);
  assert.match(html, /checkout.test.ts/);
  assert.match(html, /<aside>Tool call /);
  assert.match(html, /<aside>Tool result /);
  assert.equal(html.match(/\[REDACTED\]/g).length, 3);
  assert.doesNotMatch(html, /New value/);
  const requests = [];
  page.on("request", (r) => requests.push(r.url()));
  await page.setViewportSize({ width: en ? 390 : 880, height: 820 });
  await page.goto(pathToFileURL(path).href);
  assert.deepEqual(requests, [pathToFileURL(path).href]);
  assert(
    await page.evaluate(
      () => document.documentElement.scrollWidth <= innerWidth,
    ),
  );
  await page.locator("summary").last().click();
  assert.match(
    await page.locator("details[open]").innerText(),
    /checkout.test.ts/,
  );
  await shot("file");
  assert.deepEqual(errors, []);
  await page.close();
  console.log(
    en ? "en" : "zh",
    "export review, stale content, raw consent, saved file and offline HTML passed",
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
