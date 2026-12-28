// Render real CLI session totals in a disposable home. No provider or network access.
"use strict";
const assert = require("node:assert/strict");
const { execFileSync } = require("node:child_process");
const fs = require("node:fs");
const { tmpdir } = require("node:os");
const { join, resolve } = require("node:path");
const { pathToFileURL } = require("node:url");
const { chromium } = require("playwright-core");

const binary = resolve(process.argv[2] || "target/debug/turnraft");
const root = fs.realpathSync(fs.mkdtempSync(join(tmpdir(), "turnraft-usage-")));
const now = Date.parse("2026-06-15T12:00:00Z");
const stamp = (days) => new Date(now - days * 86400000).toISOString();
function fixture(zh) {
  const home = join(root, zh ? "zh" : "en");
  const project = join(home, "bookstore");
  const dir = join(home, ".claude/projects/bookstore");
  const codex = join(home, ".codex/sessions/2026/06/14");
  for (const path of [project, dir, codex]) fs.mkdirSync(path, { recursive: true });
  const cli = (...args) =>
    JSON.parse(
      execFileSync(binary, [...args, "--json"], {
        cwd: home,
        env: { HOME: home, TZ: "UTC", PATH: "/usr/bin:/bin" },
        timeout: 15000,
        stdio: ["ignore", "pipe", "pipe"],
      }),
    );
  const write = (file, rows) =>
    fs.writeFileSync(file, rows.map((x) => JSON.stringify(x)).join("\n"));
  const uuid = (i) => "00000000-0000-4000-8000-" + String(i).padStart(12, "0");
  const id = uuid(1);
  const title = zh ? "检查结算页的优惠券规则" : "Check coupon rules at checkout";
  const log = join(codex, "rollout-demo-" + id + ".jsonl");
  const messages = [
    { type: "session_meta", payload: { id, cwd: project, model_provider: "openai" } },
    { type: "response_item", payload: { type: "message", role: "user", content: title } },
  ];
  for (let i = 6; i > 0; i--) {
    messages.push(
      { type: "turn_context", payload: { model: "gpt-5.4", turn_id: "turn-" + i } },
      {
        type: "event_msg",
        timestamp: stamp(i),
        payload: {
          type: "token_count",
          info: {
            last_token_usage: {
              input_tokens: i * 8200,
              cached_input_tokens: 3300 * i,
              output_tokens: 920 * i,
            },
          },
        },
      },
    );
  }
  write(log, messages);
  for (const [i, name, model, days, size] of [
    [
      2,
      zh ? "重构购物车状态管理" : "Refactor the shopping cart",
      "claude-sonnet-4-6",
      [6, 4, 2, 1],
      4,
    ],
    [3, zh ? "给批量收藏功能补充测试" : "Test bulk saves", "claude-sonnet-4-6", [5, 3], 3],
    [4, zh ? "整理本地开发环境说明" : "Update the local setup guide", "local-model", [0], 2],
    [5, zh ? "校对书单的导出格式" : "Check reading list exports", "claude-sonnet-4-6", [10], 1],
  ]) {
    const records = [
      { type: "user", uuid: "root", cwd: project, message: { role: "user", content: name } },
    ];
    for (const day of days)
      records.push({
        type: "assistant",
        cwd: project,
        timestamp: stamp(day),
        uuid: "m" + day,
        parentUuid: records.at(-1).uuid,
        message: {
          id: "m" + i + "-" + day,
          role: "assistant",
          model,
          content: "fixture reply",
          usage: {
            input_tokens: 3600 * size,
            output_tokens: 832 * size,
            cache_read_input_tokens: 900 * size,
            cache_creation_input_tokens: 250 * size,
          },
        },
      });
    if (i === 2) {
      const sub = join(dir, uuid(i), "subagents");
      fs.mkdirSync(sub, { recursive: true });
      // One replayed parent message and one new subagent request.
      write(join(sub, "agent-example.jsonl"), [records[1], records.pop()]);
    }
    write(join(dir, uuid(i) + ".jsonl"), records);
  }
  const archive = join(home, ".codex/archived_sessions");
  fs.mkdirSync(archive, { recursive: true });
  write(join(archive, "rollout-demo-" + uuid(6) + ".jsonl"), [
    { type: "session_meta", payload: { id: uuid(6), cwd: project, model_provider: "openai" } },
    { type: "turn_context", payload: { model: "gpt-5.4", turn_id: "archived" } },
    {
      type: "event_msg",
      timestamp: stamp(10),
      payload: { type: "token_count", info: { last_token_usage: { input_tokens: 4000 } } },
    },
  ]);
  return { cli, title, log, home };
}

async function check(browser, zh, compact, data) {
  const { cli, title, home, log } = data;
  const page = await browser.newPage({
    locale: zh ? "zh-CN" : "en-US",
    colorScheme: compact ? "dark" : "light",
    viewport: { width: compact ? 820 : 1150, height: compact ? 540 : 795 },
    timezoneId: "UTC",
  });
  await page.clock.setFixedTime(now);
  page.setDefaultTimeout(5000);
  const errors = [];
  page.on("pageerror", (e) => errors.push(e.message));
  let requested = false;
  await page.exposeFunction("bridge", (cmd, args) => {
    if (cmd === "sessions") return cli("list");
    if (cmd === "preview") return cli("preview", args.key);
    if (cmd === "usage") {
      requested = args?.bySession === true;
      return cli("usage", ...(requested ? ["--by-session"] : []));
    }
    return {};
  });
  await page.addInitScript(() => {
    window.__TAURI__ = { core: { invoke: window.bridge } };
  });
  const get = (selector) => page.locator(selector);
  await page.goto(pathToFileURL(resolve("ui/index.html")).href);
  await get("#stream article").first().waitFor();
  await get("#view-usage").click();
  await get(".usage-drill").first().waitFor();
  assert.equal(requested, true);
  assert.equal(await get("button.slot").count(), 7);
  const total = async () =>
    Number((await get(".totals strong").first().innerText()).replaceAll(",", ""));
  assert.equal(await total(), 191520 + 5582 * 24);
  assert.match(await page.evaluate(() => checkBudget(usageData)), /未计价|Unpriced/);
  assert.doesNotMatch(await page.evaluate(() => checkBudget(usageData)), /\$/);
  await get(".breakdown button").first().click();
  assert.equal(await get(".usage-chat").count(), 4);
  assert.equal(await get(".usage-open").first().innerText(), title);
  assert.ok(await get("#workspace").evaluate((el) => el.scrollWidth <= el.clientWidth + 1));
  await page.mouse.move(0, 0);
  await page.screenshot({
    path: "target/usage-sessions-" + (zh ? "zh" : "en") + (compact ? "-dark" : "") + ".png",
    animations: "disabled",
  });
  await get(".usage-expand").first().click();
  assert.deepEqual(await get(".usage-detail dd").allTextContents(), [
    "102,900",
    "19,320",
    "69,300",
    "0",
  ]);
  await page.mouse.move(0, 0);
  await page.screenshot({
    path: "target/usage-detail-" + (zh ? "zh" : "en") + (compact ? "-dark" : "") + ".png",
    animations: "disabled",
  });
  await get(".usage-expand").first().click();
  await get(".usage-expand").nth(1).click();
  assert.match(await get(".usage-chat").nth(1).innerText(), /含子 Agent|Includes subagents/);
  assert.equal(await get(".usage-source").count(), 2);
  assert.match(
    await get(".usage-source")
      .filter({ hasText: /子 Agent|Subagent/ })
      .innerText(),
    /22,328/,
  );
  if (!compact) {
    await page.setViewportSize({ width: 1150, height: 1020 });
    await get("#workspace").evaluate((el) => {
      el.scrollTop = 0;
    });
  } else {
    await get(".usage-detail").scrollIntoViewIfNeeded();
  }
  await page.mouse.move(0, 0);
  await page.screenshot({
    path: "target/usage-source-" + (zh ? "zh" : "en") + (compact ? "-dark" : "") + ".png",
    animations: "disabled",
  });
  if (!compact) await page.setViewportSize({ width: 1150, height: 795 });
  await get(".usage-sort button").last().click();
  assert.match(await get(".usage-chat").first().innerText(), /local-model/);
  await get(".usage-sort button").nth(1).click();
  await get(".usage-open").first().click();
  await get("#results-back").waitFor();
  assert.match(await get("#results-back").innerText(), /返回用量|Back to usage/);
  assert.equal(await get("#results-count").innerText(), "1 / 4");
  await get("#results-next").click();
  await page.waitForFunction(
    () => document.getElementById("results-count").textContent === "2 / 4",
  );
  await get("#results-back").click();
  assert.ok(
    await get(".usage-open")
      .nth(1)
      .evaluate((el) => document.activeElement === el),
  );
  await get(".breakdown button").nth(1).click();
  await get(".usage-drill").filter({ hasText: "claude-sonnet" }).click();
  assert.equal(await get(".usage-open").count(), 2);
  assert.equal(await total(), 5582 * 22);
  await get("button.slot").last().click();
  assert.equal(await get(".usage-scope").count(), 2);
  assert.equal(await total(), 5582 * 4);
  await get(".usage-scope").last().click();
  assert.equal(await total(), 5582 * 22);
  await get(".usage-scope").click();
  assert.equal(await get(".usage-drill").count(), 3);
  await get("button.slot").last().focus();
  await page.keyboard.press("Enter");
  assert.equal(await get("#usage-scope").innerText(), "2026-06-15");
  assert.equal(await get(".usage-open").count(), 1);
  assert.equal(await total(), 5582 * 2);
  assert.doesNotMatch(await get(".cost-summary").innerText(), /\$/);
  await get(".usage-scope").click();
  await get(".usage-drill").filter({ hasText: "gpt-5.4" }).click();
  const saved = fs.readFileSync(log);
  try {
    fs.rmSync(log);
    await get(".usage-open").click();
    await get(".stale-search").waitFor();
    fs.writeFileSync(log, saved);
    fs.writeFileSync(
      join(home, ".claude/projects/bookstore/00000000-0000-4000-8000-000000000099.jsonl"),
      "broken",
    );
    await get(".stale-search button").click();
    await get(".usage-warning").waitFor();
    assert.equal(await total(), 191520);
  } finally {
    fs.writeFileSync(log, saved);
    fs.rmSync(join(home, ".claude/projects/bookstore/00000000-0000-4000-8000-000000000099.jsonl"), {
      force: true,
    });
  }
  // An archive is usage-only, even if the project catalog hasn't refreshed.
  await get(".tool-heading .segments button").last().click();
  await get(".breakdown button").last().click();
  assert.equal(await get(".usage-drill").count(), 3);
  await get(".usage-drill")
    .filter({ hasText: /子 Agent|Subagent/ })
    .click();
  assert.equal(await total(), 22328);
  assert.match(await get(".usage-open").getAttribute("aria-label"), /打开主会话|Open parent chat/);
  await get(".usage-open").click();
  await get("#results-back").click();
  assert.equal(await total(), 22328);
  await get(".usage-scope").click();
  await page.evaluate(() => {
    const archive = usageData.rows.find((r) => r.source === "archived");
    state.catalog.push({ ...archive, key: archive.session, title: "stale archived title" });
  });
  await get(".usage-drill")
    .filter({ hasText: /Codex 归档|Codex archive/ })
    .click();
  assert.equal(await total(), 4000);
  assert.equal(await get(".usage-open").count(), 0);
  assert.match(await get(".usage-chat").innerText(), /Codex 归档|Codex archive/);
  assert.doesNotMatch(await get(".usage-chat").innerText(), /stale archived title/);
  // Rows from archived or unlisted sessions still contribute to the total.
  await page.evaluate(() => {
    usageFilter.focus = null;
    usageFilter.by = "session";
    usageFilter.order = "total";
    usageFilter.range = 0;
    const base = usageData.rows[0];
    usageData.rows = Array.from({ length: 120 }, (_, n) => ({ ...base, session: "codex:" + n }));
    usageData.rows.push({
      ...base,
      session: "codex:0",
      model: "unknown",
      cost_usd: null,
      unpriced_tokens: base.total,
    });
    showUsage();
  });
  assert.equal(await get(".usage-missing").count(), 50);
  assert.equal(await get(".usage-open").count(), 0);
  await get(".usage-more").click();
  await get(".usage-more").click();
  assert.equal(await get(".usage-chat").count(), 120);
  await get(".usage-expand").first().click();
  assert.equal(await get(".usage-model").count(), 2);
  assert.match(await get(".usage-price").first().innerText(), /Unpriced|未计价/);
  assert.deepEqual(errors, []);
  await page.close();
}

async function main() {
  const browser = await chromium.launch({
    executablePath:
      process.env.CHROME_BIN || "/Applications/Google Chrome.app/Contents/MacOS/Google Chrome",
  });
  try {
    for (const zh of [true, false]) {
      const data = fixture(zh);
      for (const compact of [false, true]) await check(browser, zh, compact, data);
    }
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
