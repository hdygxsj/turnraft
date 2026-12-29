// Synthetic team history. No native commands, clipboard, or real agent sessions.
"use strict";
const assert = require("node:assert/strict");
const { resolve } = require("node:path");
const { pathToFileURL } = require("node:url");
const { chromium } = require("playwright-core");

async function check(browser, en) {
  const local = (zh, english) => (en ? english : zh);
  const team = {
    id: "team",
    name: local("书店结算改版", "Bookstore checkout"),
    lead: "codex",
    workspace: "/work/bookstore",
    members: ["claude", "codex:2"],
    writers: [],
    roles: {},
  };
  const events = Array.from({ length: 8000 }, (_, i) => ({
    type: i % 2 ? "reply" : "user",
    text: local("复核记录 ", "Review note ") + i,
  }));
  const word = local("优惠券", "coupon");
  const excerpt = local(
    "优惠券门槛按折前金额计算。",
    "Check the coupon threshold before discounts.",
  );
  const report =
    excerpt + "\n" + local("边界金额已通过全部 12 项测试。", "All 12 boundary tests pass.");
  events.splice(
    58,
    0,
    {
      type: "delegate",
      call: 1,
      to: "claude",
      task: local("核对优惠券门槛与会员价的计算顺序。", "Verify coupon rules and member pricing."),
    },
    { type: "report", call: 1, from: "claude", text: report },
    {
      type: "delegate",
      call: 2,
      to: "codex:2",
      task: local("给满减优惠券增加回归测试。", "Add regression tests for coupon thresholds."),
    },
    {
      type: "report",
      call: 2,
      from: "codex:2",
      text: local(
        "新增测试覆盖了优惠券刚好达到门槛的订单。",
        "Added a test for the exact coupon threshold.",
      ),
    },
    { type: "delegate", call: 3, to: "claude", task: local("复核新增测试。", "Review the new test.") },
    { type: "report", call: 3, from: "claude", text: local("复核通过。", "Verified.") },
  );
  events.push({ type: "reply", text: "Latest answer" });
  const job = {
    id: "demo",
    team,
    version: "v1",
    state: "done",
    chat: {
      events, help_for: {2:1},
      shared_reports: {3:[2]},
      help_requests: {1:{role:"Regression tester", task:"Test " + "x".repeat(8187)}},
    },
    desktop: { messages: [
      { type: "user", text: "Desktop continuation", after: 41 },
      ...Array.from({length:90}, (_, i) => ({ type:"reply", text:"Native note " + i, after:60 })),
    ] },
  };
  const page = await browser.newPage({
    locale: local("zh-CN", "en-US"),
    colorScheme: local("light", "dark"),
    viewport: en ? { width: 820, height: 540 } : { width: 1136, height: 744 },
  });
  const errors = [],
    sent = [];
  page.on("pageerror", (err) => errors.push(err.message));
  page.setDefaultTimeout(5000);
  await page.exposeFunction("bridge", (cmd, args) => {
    if (cmd === "sessions") return { sessions: [], unreadable: 0 };
    if (cmd !== "desk_request" || args.req.op !== "teams") return {};
    if (args.req.action === "list")
      return {
        teams: [team],
        clients: [],
        jobs: [
          {
            id: job.id,
            team: team.id,
            name: team.name,
            task: local("复核结算逻辑", "Check pricing rules"),
            state: "done",
            chat: true,
          },
        ],
      };
    if (args.req.action === "show") return job;
    sent.push(args.req.action);
    throw new Error("Unexpected team action");
  });
  await page.addInitScript(() => {
    window.__TAURI__ = { core: { invoke: window.bridge } };
  });
  await page.goto(pathToFileURL(resolve("ui/index.html")).href);
  await page.click("#view-teams");
  await page.click(".team-task");
  const draft = page.locator(".team-input");
  const auto = page.locator(".team-compose input");
  await draft.fill("Unsent draft");
  await auto.check();
  const rows = page.locator(".team-chat [data-entry]");
  assert.equal(await rows.count(), 80);
  assert.equal(await page.locator(".team-call").count(), 0);
  await page.keyboard.press("Control+f");
  const dialog = page.locator(".team-find[open]");
  const input = dialog.locator("input");
  const hits = dialog.locator(".team-find-row");
  await input.waitFor();
  assert.equal(await hits.count(), 40);
  await dialog.locator(".more-messages").click();
  assert.equal(await hits.count(), 80);
  await input.fill("no-match-$9");
  await dialog.locator(".team-find-empty button").click();
  assert.equal(await hits.count(), 40);
  await input.fill(word);
  await hits.nth(3).locator("mark").waitFor();
  assert.equal(await hits.count(), 4);
  assert(
    await dialog.evaluate(
      (el) =>
        el.scrollWidth <= el.clientWidth + 1 && el.getBoundingClientRect().bottom <= innerHeight,
    ),
  );
  if (process.env.TEAM_HISTORY_SCREENSHOTS)
    await page.screenshot({
      path: resolve("target/team-find-" + local("zh", "en") + ".png"),
      animations: "disabled",
    });
  await dialog.getByRole("combobox").click();
  await dialog.getByRole("option", { name: "Claude Code", exact: true }).click();
  assert.equal(await hits.count(), 2);
  await hits.first().click();
  const active = page.locator('.team-call[open][data-call="1"]');
  await active.locator(".team-report mark").waitFor();
  assert.equal(await active.locator(".team-report mark").innerText(), word);
  assert.equal(await rows.count(), 80);
  assert.equal(await draft.inputValue(), "Unsent draft");
  assert(await auto.isChecked());
  if (process.env.TEAM_HISTORY_SCREENSHOTS)
    await page.screenshot({
      path: resolve("target/team-jump-" + local("zh", "en") + ".png"),
      animations: "disabled",
    });
  const nav = page.locator(".team-history-nav");
  await nav.locator("button").first().click();
  assert.equal(await input.inputValue(), word);
  assert.equal(await hits.count(), 2);
  await input.press("Enter");
  await active.locator(".team-report").evaluate((el) => {
    const range = document.createRange();
    range.setStart(el, 0);
    const last = el.lastChild;
    range.setEnd(last, last.data.indexOf("\n"));
    getSelection().removeAllRanges();
    getSelection().addRange(range);
  });
  await active.locator(":scope > .member-quote").click();
  const quoted = await draft.inputValue();
  assert(quoted.startsWith("Unsent draft\n\nClaude Code"));
  assert(quoted.includes("#1") && quoted.endsWith("> " + excerpt));
  assert(!(await auto.isChecked()));
  await page.locator(".team-chat .more-messages:not(.previous)").click();
  assert.equal(await rows.count(), 160);
  await nav.locator("button").last().click();
  assert.equal(await rows.count(), 80);
  await page.getByText("Latest answer", { exact: true }).waitFor();
  assert.equal(await draft.inputValue(), quoted);
  await page.click(".team-find-toggle");
  await input.fill("desktop continuation");
  await input.press("Enter");
  await page.locator(".team-user mark").waitFor();
  assert.equal(await page.locator(".team-user mark").innerText(), "Desktop continuation");
  await page.keyboard.press("Control+f");
  await input.fill(word);
  await hits.nth(3).locator("mark").waitFor();
  await hits.nth(2).click();
  await active.locator(":scope > .member-quote").click();
  assert((await draft.inputValue()).endsWith("> " + report.replace("\n", "\n> ")));
  const saved = await draft.inputValue();
  assert(await active.locator(".team-help").evaluate(n => n.scrollWidth <= n.clientWidth + 1));
  const helper = page.locator('.team-call[open][data-call="2"]');
  assert.equal(await helper.count(), 0);
  await active.locator(".team-help-link").click();
  await helper.locator("summary").waitFor();
  assert.equal(await active.count(), 0);
  const followup = page.locator('.team-call[data-call="3"]');
  await followup.locator("summary").click();
  await followup.locator(".team-attachments button").click();
  assert.match(await page.locator(".team-return-marker").innerText(), /#1$/);
  assert.equal(await page.locator(".team-report-source").count(), 1);
  await page.keyboard.press("Escape");
  await helper.locator(".team-help-link").press("Enter");
  assert(await active.locator(".team-help").evaluate(n => n === document.activeElement));
  assert.equal(await draft.inputValue(), saved);
  assert.equal(await rows.count(), 80);
  assert.deepEqual(sent, []);
  assert.deepEqual(errors, []);
  await page.close();
  console.log(
    local("zh", "en"),
    "team search, report jump, selection quote, draft, paging and native messages passed",
  );
}

async function main() {
  const browser = await chromium.launch({
    executablePath:
      process.env.CHROME_BIN || "/Applications/Google Chrome.app/Contents/MacOS/Google Chrome",
  });
  try {
    for (const en of [false, true]) await check(browser, en);
  } finally {
    await browser.close();
  }
}
main().catch((error) => {
  console.error(error);
  process.exitCode = 1;
});
