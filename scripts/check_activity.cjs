// Read, copy and extend a synthetic transcript. Never read a real agent home.
"use strict";
const assert = require("node:assert/strict");
const { execFileSync } = require("node:child_process");
const fs = require("node:fs");
const { tmpdir } = require("node:os");
const { join, resolve } = require("node:path");
const { pathToFileURL } = require("node:url");
const { chromium } = require("playwright-core");

const binary = resolve(process.argv[2] || "target/debug/turnraft");
const root = fs.realpathSync(fs.mkdtempSync(join(tmpdir(), "turnraft-heatmap-")));

async function check(browser, zh, compact) {
  const lang = zh ? "zh" : "en";
  const home = join(root, lang + (compact ? "-compact" : ""));
  const project = join(home, "bookstore");
  const dir = join(home, ".claude/projects/bookstore");
  for (const path of [project, dir, join(home, ".codex")])
    fs.mkdirSync(path, { recursive: true });
  const cli = (...args) => JSON.parse(execFileSync(binary, [...args, "--json"], {
    cwd: home, env: { HOME: home, PATH: "/usr/bin:/bin" }, timeout: 15000,
  }));
  const id = "019d23a1-420b-70ea-8105-c4778365fe72";
  const source = join(dir, id + ".jsonl");
  const rows = [];
  const now = Date.parse("2026-06-15T05:00:00Z");
  const stamp = days => new Date(now - days * 86400000).toISOString();
  function add(type, content, day) {
    const i = rows.length;
    rows.push(JSON.stringify({
      type, timestamp: stamp(day), uuid: String(i),
      parentUuid: i ? String(i-1) : null, cwd: project, message: { role: type, content },
    }));
  }
  for (const day of [86, 80, 75, 64, 63, 58, 53, 46, 41, 39, 35, 31, 28, 27, 18, 15, 12, 11, 10, 8, 7, 3, 2, 1]) {
    add("user", zh ? "检查结算页的优惠券规则" : "Check coupon rules at checkout", day);
    add("assistant", [
      { type: "tool_use", id: "s", name: "Skill", input: { skill: day % 4 ? "code-review" : "test-plan" } },
      { type: "tool_use", id: "a", name: day % 5 ? "mcp__github__list_issues" : "mcp__docs__lookup", input: { day } },
    ], day);
    add("user", ["a","s"].map(tool_use_id => ({ type: "tool_result", tool_use_id, content: "sample response" })), day);
    add("assistant", "Ready", day);
  }
  const original = rows.join("\n");
  fs.writeFileSync(source, original);
  const copy = cli("copy", "claude:" + id, "--to", "codex");
  for (const payload of [
    { type: "message", role: "user", content: "Continue" },
    { type: "function_call", name: "mcp__github__list_issues", arguments: '{"day":0}', call_id: "a" },
    { type: "function_call_output", call_id: "a", output: "done" },
  ]) fs.appendFileSync(copy.path, JSON.stringify({ type: "response_item", payload, timestamp: stamp(0) }) + "\n");
  const page = await browser.newPage({
    locale: zh ? "zh-CN" : "en-US", colorScheme: compact ? "dark" : "light",
    viewport: { width: compact ? 820 : 1120, height: compact ? 540 : 774 }, timezoneId: "Asia/Shanghai",
  });
  await page.clock.setFixedTime(now);
  page.setDefaultTimeout(5000);
  const errors = [];
  page.on("pageerror", e => errors.push(e.message));
  await page.exposeFunction("bridge", (cmd, args) => {
    if (cmd === "sessions") return cli("list");
    if (cmd === "preview") return cli("preview", args.key);
    if (cmd === "usage") return cli("usage");
    if (cmd === "desk_request" && args.req.op === "activity") return cli("activity");
    return {};
  });
  await page.addInitScript(() => { window.__TAURI__ = { core: { invoke: window.bridge } }; });
  await page.goto(pathToFileURL(resolve("ui/index.html")).href);
  const get = selector => page.locator(selector);
  await get("#stream article").first().waitFor();
  await get("#view-usage").click();
  await get(".usage-tabs button").nth(1).click();
  const counts = async expected => assert.deepEqual(await get(".heat-history span").allTextContents(), expected.map(String));
  await get("#heat-exclude").waitFor();
  await counts([24,24,48]);
  assert.equal(await get(".heat-chat").count(),1);
  await get(".usage-tabs button").last().click();
  await get("#heat-exclude").waitFor();
  await counts([25,24,49]);
  assert.equal(await get(".heat-chat").count(),2);
  await get("#heat-only").focus();
  await page.keyboard.press("Enter");
  assert.equal(await get(".heat-chat").count(),1);
  assert.equal(await page.evaluate(() => document.activeElement.id), "heat-only");
  await get("#heat-all").click();
  await get(".heat-chat summary").first().click();
  const links = get(".heat-chat[open] .heat-hit");
  await links.first().waitFor();
  assert.equal(await links.count(),25);
  assert.doesNotMatch(await links.first().innerText(), /Copied|副本/);
  assert.match(await links.nth(1).innerText(), /Copied|副本/);
  assert.ok(await get("#workspace").evaluate(el => el.scrollWidth <= el.clientWidth + 1));
  await page.screenshot({path: "target/activity-" + lang + (compact ? "-dark" : "") + ".png", animations:"disabled"});
  await links.first().click();
  await get("#results-back").waitFor();
  assert.match(await get("#results-back").innerText(), /热力图|heatmap/);
  assert.equal(await get("#results-count").innerText(), "1 / 49");
  assert.match(await get(".activity-record.hit").innerText(), /list_issues/);
  await get("#results-next").click();
  assert.equal(await get("#results-count").innerText(), "2 / 49");
  await page.keyboard.press("Alt+ArrowLeft");
  assert.equal(await get("#heat-all").getAttribute("aria-pressed"),"true");
  assert.ok(await links.nth(1).evaluate(el => document.activeElement === el));
  // Move across the session boundary, then back to the same filtered list.
  await links.last().click();
  await get("#results-back").waitFor();
  assert.equal(await get("#results-count").innerText(), "25 / 49");
  await get("#results-next").click();
  await page.waitForFunction(() => document.getElementById("results-count").textContent === "26 / 49");
  assert.match(await get("#provider").innerText(), /Claude Code/);
  await get("#results-back").click();
  assert.ok(await get(".heat-jump").last().evaluate(el => document.activeElement === el));
  await get("#heat-exclude").click();
  await get('button[data-day="2026-06-15"]').click();
  assert.equal(await get(".heat-chat").count(),1);
  await get(".heat-jump").click();
  await get("#results-back").waitFor();
  await get("#view-usage").click();
  assert.equal(await get('.heat-box[aria-pressed=true]').getAttribute("data-day"),"2026-06-15");
  fs.writeFileSync(copy.path, fs.readFileSync(copy.path,"utf8").replace("Ready", "Edited"));
  await get(".heat-jump").click();
  await get(".stale-search").waitFor();
  await get(".stale-search button").click();
  await get(".heat-warning").waitFor();
  assert.equal(await get(".heat-history").count(),0);
  assert.equal(fs.readFileSync(source,"utf8"),original);
  assert.deepEqual(errors,[]);
  await page.close();
}
async function main() {
  const browser = await chromium.launch({
    executablePath: process.env.CHROME_BIN || "/Applications/Google Chrome.app/Contents/MacOS/Google Chrome",
  });
  try {
    for (const compact of [false,true]) for (const zh of [true,false]) await check(browser,zh,compact);
  } finally { await browser.close(); }
}
main().catch(error => {
  console.error(error);
  process.exitCode = 1;
}).finally(() => fs.rmSync(root, { recursive: true, force: true }));
