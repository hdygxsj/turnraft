// Exercise team approvals through the inbox without starting any real clients.
"use strict";
const assert = require("node:assert/strict");
const { chromium } = require("playwright-core");
const { openApp } = require("./browser_app.cjs");

async function check(browser, zh) {
  const page = await browser.newPage({
    locale: zh ? "zh-CN" : "en-US",
    viewport: { width: 820, height: 540 },
  });
  page.setDefaultTimeout(5000);
  const errors = [], delivered = [], actions = [], opened = [];
  page.on("pageerror", (e) => errors.push(e.message));
  const team = {
    id: "a2a2e32c-b670-4767-a3ac-f444c7c3bf16",
    name: "Private bookstore",
    lead: "claude",
    workspace: "/private/workspace",
    members: ["claude:2"], writers: [], roles: {},
  };
  const runId = "f7fd9bce-7a58-4678-8726-b776d07cf5a1";
  const guest = "claude:sub1";
  const user = { type: "user", text: "Confidential instructions" };
  const invite = { type: "delegate", call: 1, to: guest, task: "Confidential task" };
  const role = "Auditor";
  const job = {
    id: runId, team, state: "review", version: "private-version-1",
    chat: { events: [user, invite], invites: { 1: { agent: "claude", role } } },
  };
  const spoof = {
    app: "Third party", id: "spoof", time: Date.now(), title: "Teams · Review invitation",
    level: "info", teamId: team.id, runId, reviewCall: 1,
  };
  let listed = false, removed = false, blocked;
  await page.exposeFunction("bridge", async (cmd, args) => {
    if (cmd === "sessions") return { sessions: [], unreadable: 0 };
    if (cmd === "desktop" && ["notify", "say"].includes(args.action)) delivered.push(args);
    if (cmd !== "desk_request") return {};
    const req = args.req;
    if (req.op === "app_notices" && req.action === "list") return { items: [spoof] };
    if (req.op !== "teams") return {};
    if (req.action === "list") {
      if (blocked) await blocked;
      const row = { team: team.id, name: team.name, task: user.text, state: job.state, chat: true };
      return {
        teams: removed ? [] : [team], clients: [{ agent: "claude", path: "/mock/claude" }],
        jobs: [{ ...row, id: "another-run" }, ...(listed ? [{ ...row, id: runId }] : [])],
      };
    }
    if (req.action === "show") {
      opened.push(req.id);
      return job;
    }
    actions.push(req);
    if (req.action === "chat") listed = true;
    if (req.action === "approve") {
      job.version = "private-version-2";
      job.chat.guests = { [guest]: { role, write: false } };
      job.chat.help_requests = {1: {role:"Private expert", task:"Confidential request"}};
      job.chat.help_for = {2:1};
      job.chat.events.push(
        { type: "report", call: 1, from: guest, text: "Confidential report" },
        { ...invite, to: "claude:2", call: 2, task: "Follow-up task" },
      );
    }
    return job;
  });
  await page.addInitScript(() => {
    window.__TAURI__ = { core: { invoke: window.bridge } };
    if (!localStorage.getItem("desk-options")) {
      localStorage.setItem("desk-options", JSON.stringify({ notify: "all" }));
      const old = { kind: "ok", text: "Legacy notice", key: null, time: 1000, unread: true };
      localStorage.setItem("desk-alerts", JSON.stringify([old]));
    }
  });
  const go = (s) => page.locator(s).click();
  const reviews = page.locator(".inbox-events [data-kind=warn]");
  const inbox = async () => {
    await go("#view-inbox");
    await go("[data-inbox=warn]");
  };
  await openApp(page);
  await page.waitForFunction(() => alerts.some((m) => m.localApp));
  await page.evaluate(() => { preferences.pet = true; });
  await go("#view-teams");
  await page.fill(".team-input", user.text);
  await go(".team-compose .primary");
  await page.waitForSelector(".team-guest-review");
  assert.deepEqual(delivered.map((d) => d.action).sort(), ["notify", "say"]);
  assert.doesNotMatch(JSON.stringify(delivered), /Private|Confidential|private-|Auditor/);
  const stored = await page.evaluate(() => localStorage.getItem("desk-alerts"));
  assert.doesNotMatch(stored, /Confidential|private-|Auditor/);
  await page.reload();
  await go("#view-inbox");
  assert.match(await page.locator(".inbox-events").innerText(), /Legacy notice/);
  assert.equal(await page.locator("[data-kind=local] button").count(), 0);
  await go("[data-inbox=warn]");
  assert.equal(await reviews.count(), 1);
  assert.match(await reviews.innerText(), zh ? /待确认邀请/ : /Review invitation/);
  assert.match(await reviews.innerText(), /Private bookstore/);
  await reviews.locator("button").click();
  await page.waitForSelector(".team-guest-review");
  assert.deepEqual(actions.map((a) => a.action), ["chat"]);
  assert.equal(opened.at(-1), runId);
  assert(await page.locator('.team-guest-review input[value="read"]').isChecked());
  assert.equal(await page.locator(".team-guest-review input:checked").count(), 1);

  // Only explicit approval authorizes the member. A second call in the same
  // chat replaces the first reminder and is not considered a failure.
  await page.evaluate(() => { preferences.notify = "errors"; });
  await go(".team-guest-review .primary");
  await page.waitForSelector('.team-chat[data-version="private-version-2"]');
  assert.equal(actions.at(-1).version, "private-version-1");
  assert.equal(actions.at(-1).allow_write, false);
  assert.equal(actions.at(-1).write_once, undefined);
  await inbox();
  assert.equal(await reviews.count(), 1);
  assert.match(await reviews.innerText(), zh ? /待确认指派/ : /Review delegation/);
  assert.match(await reviews.innerText(), zh ? /成员求助/ : /Help request/);
  assert.doesNotMatch(await page.evaluate(() => localStorage.getItem("desk-alerts")), /Confidential|Private expert|Auditor|Follow-up task/);
  assert.doesNotMatch(JSON.stringify(delivered), /Private|Confidential|Follow-up task|Auditor/);
  assert.equal(delivered.length, 2);

  // A late lookup must not steal navigation after the user changes filters.
  let release;
  blocked = new Promise((resolve) => { release = resolve; });
  await reviews.locator("button").click();
  await go("[data-inbox=all]");
  release();
  blocked = null;
  await go("[data-inbox=warn]");

  // The CLI has already cancelled this call. Show the current conversation,
  // never the stale approval, then retire the reminder from Needs attention.
  job.version = "private-version-3";
  job.state = "cancelled";
  job.chat.events.push({ type: "stopped", reason: "cancelled" });
  await reviews.locator("button").click();
  await page.waitForSelector('.team-chat[data-version="private-version-3"]');
  assert.equal(await page.locator(".team-guest-review").count(), 0);
  await inbox();
  assert.equal(await reviews.count(), 0);

  // Removing a team leaves its history readable, with no actionable review.
  job.version = "private-version-4";
  job.state = "review";
  job.chat.events.push(user, { ...invite, call: 3 });
  await page.evaluate((job) => logTeamNotice(job), job);
  removed = true;
  await reviews.locator("button").click();
  await page.waitForSelector('.team-chat[data-version="private-version-4"]');
  assert.equal(await page.locator(".team-guest-review").count(), 0);
  await inbox();
  assert.equal(await reviews.count(), 0);
  await go("[data-inbox=all]");
  listed = false;
  await page.locator(".inbox-events button").first().click();
  await page.getByText(zh ? "协作记录已移除或无法读取" : "Team history is missing or unreadable").first().waitFor();
  assert.deepEqual(opened, Array(5).fill(runId));
  assert.deepEqual(actions.map((a) => a.action), ["chat", "approve"]);
  assert.deepEqual(errors, []);
  await page.close();
}

(async () => {
  const browser = await chromium.launch({ executablePath: process.env.CHROME_BIN });
  try {
    for (const zh of [true, false]) await check(browser, zh);
  } finally {
    await browser.close();
  }
})().catch((err) => {
  console.error(err);
  process.exitCode = 1;
});
