// Verify a continued copy through the UI with only disposable agent homes.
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
const root = fs.realpathSync(fs.mkdtempSync(join(tmpdir(), "turnraft-additions-")));
async function check(browser, en) {
  const home = join(root, en ? "en" : "zh");
  const project = join(home, "bookstore");
  const dir = join(home, ".codex/sessions/2026/12/01");
  for (const path of [dir, project, join(home, ".claude"), join(home, ".qoder")])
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
  const gif = "R0lGODlhAQABAIAAAAAAAP///ywAAAAAAQABAAACAUwAOw==";
  const id = randomUUID();
  const originalTitle = en ? "Review the order page" : "检查订单页布局";
  const original = [
    { type: "session_meta", payload: { id, cwd: project } },
    {
      type: "response_item",
      payload: {
        type: "message",
        role: "user",
        content: [
          { type: "input_text", text: originalTitle },
          { type: "input_image", image_url: "data:image/gif;base64," + gif },
        ],
      },
    },
    {
      type: "response_item",
      payload: { type: "message", role: "assistant", content: "original-only" },
    },
  ];
  fs.writeFileSync(
    join(dir, "rollout-sample-" + id + ".jsonl"),
    original.map((x) => JSON.stringify(x)).join("\n"),
  );
  const dest = cli("copy", "codex:" + id, "--to", "claude");
  const key = "claude:" + dest.id;
  let data = fs.readFileSync(dest.path, "utf8").trimEnd() + "\n";
  let parent = JSON.parse(data.trim().split("\n").at(-1)).uuid;
  function append(role, content) {
    const uuid = randomUUID();
    data +=
      JSON.stringify({
        type: role,
        uuid,
        parentUuid: parent,
        cwd: project,
        sessionId: dest.id,
        message: { role, content },
      }) + "\n";
    parent = uuid;
  }
  append(
    "user",
    en ? "Check the checkout page on a small screen." : "帮我检查一下小屏幕上的结算页。",
  );
  append("assistant", [
    { type: "tool_use", name: "Browser", id: "view-1", input: { page: "/checkout" } },
  ]);
  append("user", [
    {
      type: "tool_result",
      tool_use_id: "view-1",
      content: [
        { type: "text", text: "Checkout ready" },
        { type: "image", source: { type: "base64", media_type: "image/gif", data: gif } },
      ],
    },
  ]);
  append(
    "assistant",
    en
      ? "At **375 px**, the coupon field wraps to a second line. The payment button stays visible."
      : "在 **375 px** 宽度下，优惠券输入框会换到第二行，付款按钮仍然可见。",
  );
  append("user", en ? "What about the order total?" : "订单总价能完整显示吗？");
  append(
    "assistant",
    en ? "The full price and discount fit on one line." : "总价和优惠金额都能在一行内完整显示。",
  );
  append("user", en ? "Try landscape mode too." : "横屏也试一下。");
  append("assistant", en ? "The summary fits next to the cart." : "横屏时，订单摘要会显示在购物车右侧。");
  for (let i = 0; i < 82; i++) append("assistant", "Trace " + i);
  append("assistant", [
    { type: "tool_use", id: "view-2", name: "Browser", input: { page: "/tail-result" } },
  ]);
  append("user", [{ type: "tool_result", tool_use_id: "view-2", content: "tail-result complete" }]);
  append("assistant", "OPENAI_API_KEY=fake-key-only");
  fs.writeFileSync(dest.path, data);
  const path = join(home, "tail.md");
  const page = await browser.newPage({
    locale: en ? "en-US" : "zh-CN",
    colorScheme: en ? "dark" : "light",
    viewport: en ? { width: 820, height: 540 } : { width: 1136, height: 744 },
  });
  const errors = [];
  page.on("pageerror", (e) => errors.push(e.message));
  page.setDefaultTimeout(8000);
  const inspected = [];
  await page.exposeFunction("bridge", async (cmd, args) => {
    if (cmd === "sessions") return cli("list");
    if (cmd === "preview") return cli("preview", args.key);
    if (cmd === "check_copies") return cli("copy-check", ...args.keys);
    if (cmd === "copy_additions") return cli("preview", args.key, "--added-only");
    if (cmd === "inspect_image") {
      inspected.push(args.number);
      return cli(
        "inspect-image",
        args.key,
        String(args.number),
        "--source-version",
        args.version,
        "--include-preview",
      );
    }
    if (["review_export", "export_session", "inspect_export"].includes(cmd)) {
      assert.equal(args.key, key);
      if (cmd !== "inspect_export") assert.equal(args.mask, true);
      const params = ["export", key, "--added-only", "--format", args.format];
      if (args.addedVersion !== cli("preview", key, "--added-only").version)
        throw new Error("Added records changed");
      if (args.selection) {
        params.push("--source-version", args.selection.version);
        for (const n of args.selection.records) params.push("--hide-record", String(n));
      }
      if (cmd === "inspect_export") return cli(...params, "--inspect-records", args.token);
      if (cmd === "review_export") return cli(...params, "--dry-run");
      cli(...params, "--output", path, "--review", args.token);
      return path;
    }
    return {};
  });
  await page.addInitScript(() => {
    window.__TAURI__ = { core: { invoke: window.bridge } };
  });
  await page.goto(pathToFileURL(resolve("ui/index.html")).href);
  await page.locator('.session-row[data-key="' + key + '"]').click({ button: "right" });
  await page
    .locator("#item-menu button")
    .filter({ hasText: en ? "Verify copies" : "核对副本" })
    .click();
  const view = page.locator(".copy-check .view-additions");
  const panel = page.locator(".copy-additions[open]");
  const stream = panel.locator(".added-stream");
  await view.click();
  await stream.waitFor();
  assert(!(await stream.innerText()).includes(originalTitle));
  assert.doesNotMatch(await stream.innerText(), /original-only|tail-result/);
  assert.deepEqual(inspected, []);
  for (const element of [panel, stream])
    assert(await element.evaluate((n) => n.scrollWidth <= n.clientWidth + 1));
  await page.mouse.move(0, 0);
  if (process.env.VERIFY_SCREENSHOTS)
    await page.screenshot({
      path: resolve("target/copy-additions-" + (en ? "en" : "zh") + ".png"),
      animations: "disabled",
    });
  await panel.locator(".added-heading .inspect-images").click();
  await page.waitForSelector(".image-review .image-stage img");
  assert.deepEqual(inspected, [2]);
  await page.keyboard.press("Escape");
  await page.keyboard.press("Control+f");
  const query = panel.locator("input");
  assert(await query.evaluate((n) => document.activeElement === n));
  await query.fill(originalTitle);
  await panel.getByText(en ? "No matches" : "无匹配", { exact: true }).waitFor();
  await query.fill("tail-result");
  await panel.getByText("1 / 2", { exact: true }).waitFor();
  await query.press("Enter");
  await panel.getByText("2 / 2", { exact: true }).waitFor();
  assert.equal(await stream.locator("details[open] mark").innerText(), "tail-result");
  await query.press("Escape");
  assert.equal(await query.inputValue(), "");
  assert(await panel.isVisible());
  const dialog = page.locator(".export-review[open]");
  const save = dialog.locator(".primary");
  await panel.locator(".primary").click();
  await dialog.locator(".export-counts strong").first().waitFor();
  assert.equal(await dialog.locator(".export-counts strong").first().innerText(), "93");
  await dialog.locator(".export-withheld summary").click();
  assert.doesNotMatch(await dialog.textContent(), /fake-key-only|original-only/);
  await dialog.locator(".export-withheld button").last().click();
  await dialog.waitFor({ state: "hidden" });
  assert.match(await stream.locator(".hit").innerText(), /fake-key-only/);
  assert.doesNotMatch(await stream.innerText(), /original-only/);
  await panel.locator(".primary").click();
  await dialog.locator(".export-counts strong").first().waitFor();
  append("user", "Late message");
  fs.writeFileSync(dest.path, data);
  await save.click();
  await dialog.locator(".desk-error:not(:empty)").waitFor();
  assert(await save.isDisabled());
  assert(!fs.existsSync(path));
  await page.keyboard.press("Escape");
  await page.keyboard.press("Escape");
  await view.click();
  await panel.locator(".primary").click();
  await dialog.locator(".export-inspect").click();
  const inspect = page.locator(".export-records[open]");
  await inspect.locator(".export-entry").first().waitFor();
  assert.doesNotMatch(await inspect.textContent(), /original-only|fake-key-only/);
  assert.equal(await inspect.locator(".export-entry").count(), 30);
  await inspect.locator(".export-pages button").last().click();
  assert.match(await inspect.innerText(), /Trace 45/);
  await inspect.locator("input[type=search]").fill("Trace ");
  const bulk = inspect.locator(".export-bulk");
  await bulk.waitFor();
  assert.match(await bulk.innerText(), /82/);
  await bulk.click();
  assert.equal(await inspect.locator("input:checked").count(), 30);
  await inspect.locator(".export-pages button").last().click();
  assert.equal(await inspect.locator("input:checked").count(), 30);
  await bulk.click();
  assert.equal(await inspect.locator("input:checked").count(), 0);
  await inspect.locator("input[type=search]").fill("Trace 78");
  await inspect.locator("output").filter({hasText: "1 – 1 / 1"}).waitFor();
  await inspect.locator("mark").waitFor();
  await inspect.locator("input[type=checkbox]").check();
  await inspect.locator(".primary").click();
  await dialog.locator(".export-counts strong").first().waitFor();
  assert.equal(await dialog.locator(".export-counts strong").nth(1).innerText(), "2");
  await save.click();
  await dialog.waitFor({ state: "hidden" });
  const md = fs.readFileSync(path, "utf8");
  assert.match(md, /tail-result complete/);
  assert.match(md, /Late message/);
  assert.doesNotMatch(md, /Trace 78/);
  assert.match(md, /Trace 79/);
  assert(!md.includes(originalTitle));
  assert.doesNotMatch(md, /original-only|fake-key-only|R0lGODlh/);
  await page.keyboard.press("Escape");
  fs.writeFileSync(dest.path, data.replace("original-only", "edited-before-view"));
  await view.click();
  await panel.locator(".desk-error:not(:empty)").waitFor();
  assert.equal(await stream.count(), 0);
  assert.equal(await panel.locator(".primary").count(), 0);
  assert.deepEqual(errors, []);
  await page.close();
  console.log(
    en ? "en" : "zh",
    "verified additions, isolated search, offset images, masked export and stale copy rejection passed",
  );
}
async function main() {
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
}
main()
  .catch((e) => {
    console.error(e);
    process.exitCode = 1;
  })
  .finally(() => fs.rmSync(root, { recursive: true, force: true }));
