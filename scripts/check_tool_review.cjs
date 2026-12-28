// Check tool fallback reviews with fake tool records in disposable homes.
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
const root = fs.realpathSync(fs.mkdtempSync(join(tmpdir(), "turnraft-reasons-")));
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

  const call = (id, args = "{}") => ({
    type: "function_call",
    call_id: id,
    name: "Read",
    arguments: args,
  });
  const result = (id) => ({
    type: "function_call_output",
    call_id: id,
    output: "private-marker",
  });
  const message = (role, content) => ({ type: "message", role, content });
  function make(title, ...tools) {
    const id = randomUUID();
    const records = [
      { type: "session_meta", payload: { id, cwd: project } },
      ...[message("user", title), ...tools, message("assistant", "OK")].map((payload) => ({
        type: "response_item",
        payload,
      })),
    ];
    fs.writeFileSync(
      join(dir, "rollout-sample-" + id + ".jsonl"),
      records.map((x) => JSON.stringify(x)).join("\n"),
    );
    return "codex:" + id;
  }
  const sample = make(
    en ? "Review checkout" : "核对订单流程",
    call("first", '{"file":"private-marker"}'),
    call("second"),
    result("second"),
    message("assistant", "…"),
    result("first"),
    call("pending"),
    result("orphan"),
    call("third", "[]"),
    result("third"),
  );
  make(en ? "Inspect delivery" : "检查物流", call("pending"));
  const risky = make("Sensitive", call("unsafe", '{"command":"API_KEY=private-marker-87"}'));
  const clean = make("Complete", call("ok"), result("ok"));
  const changed = make(
    en ? "Check payment" : "检查支付流程",
    call("shared"),
    result("shared"),
    message("user", "retry"),
    call("shared", '{"file":"second-round-marker"}'),
    call("item:private-marker"),
    result("item:private-marker"),
    result("shared"),
  );
  const page = await browser.newPage({
    locale: en ? "en-US" : "zh-CN",
    colorScheme: en ? "dark" : "light",
    viewport: en ? { width: 820, height: 540 } : { width: 1136, height: 744 },
  });
  page.setDefaultTimeout(5000);
  const errors = [];
  page.on("pageerror", (e) => errors.push(e.message));
  await page.exposeFunction("bridge", (cmd, args) => {
    if (cmd === "review_codex_target")
      return { profile: null, profiles: [], provider: "openai", token: "default" };
    if (cmd === "sessions") return cli("list");
    if (cmd === "preview") return cli("preview", args.key);
    if (cmd === "copy_review") {
      const plan = cli(
        "copy",
        args.key,
        "--to",
        args.to,
        "--dry-run",
        ...(args.hideSensitive ? ["--hide-sensitive"] : []),
      );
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

    if (cmd.startsWith("migrate")) errors.push(cmd);
    return {};
  });
  await page.addInitScript(() => {
    window.__TAURI__ = { core: { invoke: window.bridge, Channel: class {} } };
  });
  await page.goto(pathToFileURL(resolve("ui/index.html")).href);
  const open = page.locator("#losses .inspect-tools");
  const panel = page.locator(".tool-reasons[open]");
  const choose = () => page.locator('#targets input[value="claude"]').check();
  const select = async (key) => {
    await page.click('.session-row[data-key="' + key + '"]');
    await page.locator("#stream .activity").first().waitFor();
    await page.click("#choices button");
    await choose();
  };
  const close = async () => {
    await page.keyboard.press("Escape");
    await page.locator("#confirm").waitFor({ state: "hidden" });
  };
  await page.locator("#stream article").first().waitFor();
  await select(clean);
  assert.equal(await open.count(), 0);
  await close();
  await select(changed);
  assert.match(await page.locator("#losses").innerText(), /2 对在副本中|2 pairs with new IDs/);
  await open.click();
  assert.equal(await panel.locator(".tool-reason").count(), 2);
  assert.doesNotMatch(await panel.innerText(), /private-marker|second-round|shared|undefined/);
  const reused = panel.locator(".tool-reason").filter({ hasText: en ? "reused" : "不同轮次" });
  assert.match(await reused.innerText(), /1 对|1 pair/);
  await reused.locator("button").click();
  assert.match(
    await page.locator("#stream .activity-record.hit .activity-content pre").innerText(),
    /second-round-marker/,
  );
  await select(risky);
  await open.waitFor();
  await page.locator(".hide-sensitive input").check();
  await page.locator("#write:enabled").waitFor();
  assert.equal(await open.count(), 0);
  await close();
  await select(sample);
  await open.click();
  assert.equal(await panel.locator(".tool-reason").count(), 4);
  assert.doesNotMatch(await panel.innerText(), /private-marker|orphan|pending|third|undefined/);
  assert(
    await panel.evaluate((n) =>
      [n, ...n.querySelectorAll(".desk-body,.tool-reason")].every(
        (el) => el.scrollWidth <= el.clientWidth + 1,
      ),
    ),
  );
  if (process.env.TOOL_SCREENSHOTS)
    await page.screenshot({
      path: resolve("target/tool-reasons-" + (en ? "en" : "zh") + ".png"),
      animations: "disabled",
    });
  const interrupted = panel.locator(".tool-reason").filter({ hasText: en ? "interrupt" : "夹有" });
  assert.match(await interrupted.innerText(), /2 条|2 records/);
  await interrupted.locator("button").click();
  const hit = page.locator("#stream .activity-record.hit .activity-content pre");
  assert.match(await hit.innerText(), /private-marker/);
  await page.click("#back-project");
  await page.click("#move-project");
  await choose();
  await open.click();
  assert.equal(await panel.locator("h3").count(), 2);
  assert.equal(await panel.locator(".tool-reason").count(), 6);
  assert.doesNotMatch(await panel.innerText(), /private-marker|second-round|shared|undefined/);
  if (process.env.TOOL_SCREENSHOTS)
    await page.screenshot({
      path: resolve("target/tool-changes-" + (en ? "en" : "zh") + ".png"),
      animations: "disabled",
    });
  const pending = panel
    .locator(".tool-reason")
    .filter({ hasText: en ? "Missing result" : "找不到对应的结果" });
  assert.match(await pending.innerText(), /2 条|2 records/);
  const expand = pending.locator(".tool-disclosure");
  await expand.click();
  assert.equal(await pending.locator(".tool-example:visible").count(), 2);
  assert(
    await panel.evaluate((node) => {
      const body = node.querySelector(".desk-body");
      return body.scrollWidth <= body.clientWidth + 1;
    }),
  );
  assert.doesNotMatch(await panel.innerText(), /private-marker|second-round|shared|undefined/);
  await expand.click();
  assert.equal(await pending.locator(".tool-example:visible").count(), 0);
  await expand.click();
  await pending.locator(".tool-example button").filter({ hasText: "#7" }).click();
  assert.equal(await page.locator("#stream .activity-record.hit code").innerText(), "pending");
  await page.click("#back-project");
  await page.click("#move-project");
  await choose();
  await open.click();
  await page.keyboard.press("Escape");
  await panel.waitFor({ state: "hidden" });
  const second = page
    .locator(".fresh-record")
    .filter({ hasText: en ? "Inspect delivery" : "检查物流" })
    .locator("input");
  if (!(await second.isVisible())) await page.click(".fresh-group:not(.sensitive-group) summary");
  await second.uncheck();
  await page
    .locator(".fresh-record")
    .filter({ hasText: en ? "Check payment" : "检查支付流程" })
    .locator("input")
    .uncheck();
  await open.click();
  assert.equal(await panel.locator("h3").count(), 0);
  assert.match(await pending.innerText(), /1 条|1 record/);
  await pending.locator("button").click();
  await hit.waitFor();
  assert.equal(await page.locator("#confirm[open]").count(), 0);
  assert.equal(cli("list").sessions.length, 5);

  const source = join(home, ".claude/projects/sample");
  fs.mkdirSync(source, { recursive: true });
  const id = randomUUID();
  const records = [
    ["user", en ? "Find the checkout guide" : "找一下订单支付指南"],
    ["assistant", [
      { type: "server_tool_use", name: "web_search", id: "web", input: { query: "checkout" } },
      { type: "web_search_tool_result", tool_use_id: "web", content: [
        { type: "web_search_result", url: "https://example.test/checkout", title: en ? "Checkout guide" : "订单支付指南", encrypted_content: "opaque-marker" },
      ] },
      { type: "mcp_tool_use", server_name: "manual", name: "lookup", id: "remote", input: { section: "checkout" } },
      { type: "mcp_tool_result", tool_use_id: "remote", is_error: false, content: [{ type: "text", text: "manual-marker" }] },
      { type: "server_tool_use", name: "web_fetch", id: "wrong", input: {} },
      { type: "web_search_tool_result", tool_use_id: "wrong", content: [] },
      { type: "text", text: en ? "I found the guide." : "已找到指南。" },
    ]],
  ].map(([role, content], i) => ({type: role, cwd: project, uuid: "row" + i,
    parentUuid: i ? "row0" : null, message: { role, content }}));
  fs.writeFileSync(join(source, id + ".jsonl"), records.map(x => JSON.stringify(x)).join("\n"));
  await page.reload();
  await page.locator('.session-row[data-key="claude:' + id + '"]').click();
  await page.locator("#stream .activity").first().waitFor();
  await page.click("#choices button");
  await page.locator('#targets input[value="codex"]').check();
  await open.waitFor();
  const losses = await page.locator("#losses").innerText();
  assert.match(losses, /3 条结构化结果|3 structured results/);
  assert.match(losses, /2 对原生工具|2 native tool pairs/);
  assert.doesNotMatch(losses, /opaque-marker|example.test/);
  if (process.env.TOOL_SCREENSHOTS)
    await page.screenshot({
      path: resolve("target/structured-results-" + (en ? "en" : "zh") + ".png"),
      animations: "disabled",
    });
  await open.click();
  assert.match(await panel.innerText(), /类型不一致|types differ/);
  assert.match(await panel.innerText(), /网页搜索|Web search/);
  assert.match(await panel.innerText(), /MCP/);
  assert.doesNotMatch(await panel.innerText(), /opaque-marker|manual-marker|example.test/);
  if (process.env.TOOL_SCREENSHOTS)
    await page.screenshot({
      path: resolve("target/structured-fields-" + (en ? "en" : "zh") + ".png"),
      animations: "disabled",
    });
  await panel.locator(".tool-reason").filter({ hasText: /类型不一致|types differ/ }).locator("button").click();
  await hit.waitFor();
  assert.equal(await page.locator("#stream .activity-record.hit code").innerText(), "wrong");
  assert.doesNotMatch(await page.locator("#stream").textContent(), /opaque-marker/);
  await page.click("#choices button");
  await page.locator('#targets input[value="codex"]').check();
  await open.click();
  await panel.locator(".tool-reason").filter({ hasText: "MCP" }).locator("button").click();
  await hit.waitFor();
  assert.match(await hit.innerText(), /manual-marker/);
  assert.equal(await page.locator("#stream .activity-record.hit code").innerText(), "remote");
  // A status record can precede or follow its output. Neither its raw fields
  // nor the result body belong in a project or single-chat review.
  const failed = randomUUID();
  const payloads = [
    ["session_meta", { id: failed, cwd: project }],
    ["response_item", message("user", en ? "Check the checkout service" : "检查结算服务")],
    ["response_item", { ...call("lookup"), namespace: "mcp__books", name: "inspect" }],
    ["event_msg", { type: "item_completed", item: {
      type: "McpToolCall", server: "books", tool: "inspect", id: "lookup",
      status: "failed", result: { isError: true, _meta: { token: "opaque-marker" } },
    } }],
    ["response_item", result("lookup")],
    ["response_item", { ...result("unpaired"), is_error: true }],
    ["response_item", message("assistant", "OK")],
  ];
  fs.writeFileSync(join(dir, "rollout-demo-" + failed + ".jsonl"),
    payloads.map(([type,payload]) => JSON.stringify({ type,payload })).join("\n"));
  await page.reload();
  await select("codex:" + failed);
  assert.match(await page.locator("#losses").innerText(), /2 条历史工具结果标记为失败|2 historical tool failures/);
  await open.click();
  assert.match(await panel.innerText(), /保留工具的失败状态|Keep the failed status/);
  assert.match(await panel.innerText(), /历史文本中标明失败|Mark the failure in history text/);
  assert.doesNotMatch(await panel.innerText(), /opaque-marker|private-marker|lookup/);
  assert.ok(await panel.evaluate((d) => d.scrollWidth <= d.clientWidth + 1));
  if (process.env.TOOL_SCREENSHOTS)
    await page.screenshot({
      path: resolve("target/tool-failures-" + (en ? "en" : "zh") + ".png"),
      animations: "disabled",
    });
  await panel.locator(".tool-reason").filter({ hasText: /保留工具的失败状态|Keep the failed status/ }).locator("button").click();
  await hit.waitFor();
  assert.match(await hit.innerText(), /private-marker/);
  assert.match(await page.locator("#stream .activity-record.hit").innerText(), /失败|Error/);
  assert.doesNotMatch(await page.locator("#stream").textContent(), /opaque-marker/);
  assert.deepEqual(errors, []);
  console.log(en ? "en" : "zh", "tool reviews, filtering, batch selection and links passed");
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
