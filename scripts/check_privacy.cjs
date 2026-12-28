// Check credential warnings with fake tool records in disposable homes.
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
  fs.mkdtempSync(join(tmpdir(), "turnraft-privacy-")),
);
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
  const cli = (...args) =>
    JSON.parse(
      execFileSync(binary, [...args, "--json"], {
        cwd: home,
        env: { HOME: home, PATH: "/usr/bin:/bin" },
        timeout: 12000,
        stdio: "pipe",
      }),
    );
  function make(title, flagged = false) {
    const id = randomUUID();
    const messages = [{ type: "message", role: "user", content: title }];
    if (flagged)
      messages.push(
        {
          type: "function_call",
          call_id: "call_01",
          name: "Run",
          arguments: JSON.stringify({ command: "API_KEY=private-marker-87" }),
        },
        {
          type: "function_call_output",
          call_id: "call_01",
          output: "Authorization: Bearer fake-output-73",
        },
      );
    messages.push({ type: "message", role: "assistant", content: "OK" });
    const records = [
      { type: "session_meta", payload: { id, cwd: project } },
      ...messages.map((payload) => ({ type: "response_item", payload })),
    ];
    fs.writeFileSync(
      join(dir, "rollout-sample-" + id + ".jsonl"),
      records.map((x) => JSON.stringify(x)).join("\n"),
    );
    return "codex:" + id;
  }
  const plain = make(en ? "Update checkout tests" : "更新订单测试");
  const risky = make(en ? "Check the deployment script" : "核对部署脚本", true);
  const page = await browser.newPage({
    locale: en ? "en-US" : "zh-CN",
    colorScheme: en ? "dark" : "light",
    viewport: en ? { width: 820, height: 540 } : { width: 1136, height: 744 },
  });
  page.setDefaultTimeout(5000);
  const errors = [];
  page.on("pageerror", (e) => errors.push(e.message));
  let batchAttempts = 0;
  await page.exposeFunction("bridge", (cmd, args) => {
    if (cmd === "sessions") return cli("list");
    if (cmd === "preview") return cli("preview", args.key);
    if (cmd === "copy_review") {
      const plan = cli("copy", args.key, "--to", args.to, "--dry-run", ...(args.hideSensitive ? ["--hide-sensitive"] : []));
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
    if (cmd === "migrate_project") {
      args = args.request;
      assert.deepEqual(args.hideSensitive, [risky]);
      assert.deepEqual(args.excludedImages, {});
      assert.deepEqual(args.items.map((i) => i.key).sort(), [plain, risky].sort());
      const check = cli("copy", risky, "--to", args.to, "--hide-sensitive", "--dry-run");
      assert.equal(args.items.find((i) => i.key === risky).version, check.review.token);
      if (++batchAttempts === 1)
        return [{ key: risky, error: "fixture write failure" }, { key: plain, not_started: true }];
      return cli("copy-project", project, "--to", args.to, "--only", plain, "--only", risky, "--hide-sensitive").results;
    }
    if (cmd === "migrate")
      return cli("copy", args.key, "--to", args.to, "--review", args.token, ...(args.hideSensitive ? ["--hide-sensitive"] : []));
    return {};
  });
  await page.addInitScript(() => {
    window.__TAURI__ = { core: { invoke: window.bridge, Channel: class {} } };
  });
  await page.goto(pathToFileURL(resolve("ui/index.html")).href);
  const choose = (target) =>
    page.locator('#targets input[value="' + target + '"]').check();
  const snapshot = async (name) => {
    const dialog = page.locator("#confirm");
    assert.doesNotMatch(await dialog.innerText(), /private-marker|fake-output/);
    for (const selector of ["#confirm", ".picker-body", "#copy-records"])
      assert(
        await page
          .locator(selector)
          .evaluate((n) => n.scrollWidth <= n.clientWidth + 1),
      );
    if (process.env.PRIVACY_SCREENSHOTS)
      await page.screenshot({
        path: resolve("target/private-" + name + (en ? "-en" : "-zh") + ".png"),
        animations: "disabled",
      });
  };
  const selectRisk = async () => {
    await page.click('.session-row[data-key="' + risky + '"]');
    await page.locator("#stream .activity").first().waitFor();
  };
  const approve = page.locator(".sensitive-approval input"),
    write = page.locator("#write");
  const inspect = page.locator(
    "#stream .activity-record.hit .activity-content pre",
  );
  await page.locator("#stream article").first().waitFor();
  // The project environment wizard has a separate selection model.
  await page.locator(".project-row").first().click({ button: "right" });
  await page
    .locator("#item-menu button")
    .filter({ hasText: en ? "Copy environment" : "复制项目环境" })
    .click();
  const sheet = page.locator(".desk-sheet[open]");
  const options = sheet.locator(".desk-check input");
  await options.nth(1).uncheck();
  await options.nth(2).uncheck();
  await sheet
    .getByText(en ? "Preview copy" : "预览复制", { exact: true })
    .click();
  await sheet.locator(".desk-body strong").first().waitFor();
  assert.equal(await options.count(), 2);
  assert.equal(await sheet.locator(".desk-check input:checked").count(), 1);
  assert.match(
    await sheet.locator(".desk-check:has(input:checked)").innerText(),
    /更新订单测试|Update checkout tests/,
  );
  assert.doesNotMatch(
    await sheet.innerText(),
    /private-marker|fake-output|核对部署脚本|Check the deployment script/,
  );
  await page.keyboard.press("Escape");
  await selectRisk();
  await page.click("#choices button");
  await choose("claude");
  await approve.waitFor();
  assert(await write.isDisabled());
  assert.equal(await page.locator(".credential-links button").count(), 2);
  await snapshot("single");
  const hide = page.locator(".hide-sensitive input");
  await hide.check();
  await page.locator(".filter-note").waitFor();
  assert(await write.isEnabled());
  assert.match(await page.locator("#losses").innerText(), /2 条记录已隐藏|2 records withheld/);
  assert.equal(await approve.count(), 0);
  await snapshot("filtered");
  await hide.uncheck();
  await approve.waitFor();
  assert(await write.isDisabled());
  await approve.check();
  assert(await write.isEnabled());
  await choose("qoder-cli");
  assert(!(await approve.isChecked()));
  assert(await write.isDisabled());
  await page.locator(".credential-links button").nth(1).click();
  assert.match(await inspect.innerText(), /fake-output-73/);
  const openBatch = async () => {
    await page.click("#back-project");
    await page.click("#move-project");
    await choose("claude");
  };
  await openBatch();
  const flagged = page.locator(".sensitive-group .fresh-record input");
  assert(!(await flagged.isChecked()));
  assert(
    await page
      .locator(".fresh-group:not(.sensitive-group) .fresh-record input")
      .isChecked(),
  );
  assert.match(await write.textContent(), /1/);
  await snapshot("batch");
  await flagged.check();
  assert.match(await write.textContent(), /2/);
  await flagged.uncheck();
  assert.match(await write.textContent(), /1/);
  await page.click(".inspect-hit");
  assert.match(await inspect.innerText(), /private-marker-87/);
  await openBatch();
  await flagged.check();
  await page.locator(".hide-sensitive-batch input").check();
  await flagged.waitFor();
  assert(!(await flagged.isChecked()));
  await flagged.check();
  assert.match(await page.locator("#losses").innerText(), /2 条记录已隐藏|2 records withheld/);
  await snapshot("filtered-project");
  await write.click();
  await page.locator("#report[open]").waitFor();
  // Restore masking after a failure, but never restore a credential approval.
  await page.click("#report button[value=close]");
  await page.click(".review-pending");
  await flagged.waitFor();
  assert(await page.locator(".hide-sensitive-batch input").isChecked());
  assert(!(await flagged.isChecked()));
  assert.match(await write.textContent(), /1/);
  assert.equal(batchAttempts, 1);
  await flagged.check();
  assert.match(await page.locator("#losses").innerText(), /2 条记录已隐藏|2 records withheld/);
  await write.click();
  await page.locator("#report[open]").waitFor();
  assert.equal(batchAttempts, 2);
  const filtered = cli("list", "--agent", "claude").sessions;
  assert.equal(filtered.length, 2);
  const body = filtered.map((r) => JSON.stringify(cli("preview", r.key).chat)).join("");
  assert.match(body, /record withheld/);
  assert.doesNotMatch(body, /private-marker|fake-output/);
  await page.click("#report button[value=close]");
  await selectRisk();
  await page.click("#choices button");
  await choose("claude");
  await approve.check();
  await write.click();
  await page.locator("#done[open]").waitFor();
  const copies = cli("list", "--agent", "claude").sessions;
  assert.equal(copies.length, 3);
  const transcripts = copies.map((row) =>
    JSON.stringify(cli("preview", row.key).chat),
  );
  for (const marker of ["private-marker-87", "fake-output-73"])
    assert.equal(transcripts.filter((text) => text.includes(marker)).length, 1);
  await page.keyboard.press("Escape");
  await selectRisk();
  await page.click("#choices button");
  await choose("qoder-cli");
  await hide.check();
  await page.locator(".filter-note").waitFor();
  await write.click();
  await page.locator("#done[open]").waitFor();
  assert.match(await page.locator("#result").innerText(), /2 条记录已隐藏|2 records withheld/);
  const qoder = cli("list", "--agent", "qoder-cli").sessions;
  assert.equal(qoder.length, 1);
  assert.doesNotMatch(JSON.stringify(cli("preview", qoder[0].key).chat), /private-marker|fake-output/);
  assert.deepEqual(errors, []);
  await page.close();
  console.log(
    en ? "en" : "zh",
    "credential links, target reset, filtered project, original and filtered single copies passed",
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
