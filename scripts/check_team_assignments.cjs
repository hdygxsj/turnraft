// A long synthetic chat. Only explicit history clicks may read a private thread.
"use strict";
const assert = require("node:assert/strict");
const { mkdtempSync } = require("node:fs");
const { tmpdir } = require("node:os");
const { join, resolve } = require("node:path");
const { pathToFileURL } = require("node:url");
const { chromium } = require("playwright-core");

function fixture(en, state) {
  const team = {
    id: "store",
    name: en ? "Bookstore checkout" : "书店结算",
    workspace: "/work/bookstore",
    lead: "codex",
    members: ["codex:2", "codex:3", "claude"],
    writers: ["codex:2"],
    roles: {},
  };
  const active = [...team.members, "opencode:sub3", "codex:sub4", "qoder-cli:sub5", "claude:sub6"];
  // A dismissed guest, a declined invite and a former fixed member precede the current roster.
  const owners = [
    "claude:sub1",
    "codex:sub2",
    "opencode",
    ...active.slice(3),
    ...Array.from({ length: 80 }, (_, i) => active[i % active.length]),
  ];
  const events = [];
  const chat = {
    events,
    guests: {},
    invites: {},
    dismissed: ["claude:sub1"],
    assignment_scopes: {},
    help_requests: { 8: { role: en ? "Tax review" : "税率复核", task: en ? "Confirm the threshold" : "确认免税门槛" } },
    help_for: { 9: 8 },
    codex_threads: {},
    codex_permissions: {},
    claude_threads: {},
    opencode_threads: {},
  };
  const threads = new Map();
  for (const [i, to] of owners.entries()) {
    const call = i + 1;
    const role = en ? "Review checkout" : "核对结算流程";
    const write = team.writers.includes(to);
    const agent = to.split(":")[0];
    const task =
      (en ? "Review order " : "复核订单 ") +
      (call === 9 ? 8 : call) +
      (call === 8 ? " TX-082" : call === 87 ? " /" + "long-path-".repeat(70) : "");
    if (call !== 9) events.push({ type: "user", text: en ? "Check another order" : "再检查一笔订单" });
    events.push({ type: "delegate", call, to, task });
    chat.assignment_scopes[call] = { role, write };
    if (call <= 7 && to.includes(":sub")) {
      chat.invites[call] = { agent, role };
      if (call >= 4) chat.guests[to] = { role, write };
    }
    // An old link by itself must not make an unaccepted or pending task accessible.
    if (agent !== "qoder-cli" && call !== 10) {
      const id =
        agent === "opencode"
          ? "ses_" + String(call).padStart(30, "a")
          : "10000000-0000-4000-8000-" + String(call).padStart(12, "0");
      if (agent === "codex") {
        chat.codex_threads[call] = id;
        chat.codex_permissions[call] = write;
      } else chat[agent + "_threads"][call] = { id, write };
      threads.set(call, { thread_id: id, member: to, call, write });
    }
    if (state !== "done" && call === owners.length) break;
    if (call === 2) {
      events.push({ type: "stopped", reason: "user replaced pending instructions" });
      continue;
    }
    const text = call === 8
      ? en ? "VAT-07 needs a second check on the tax threshold." : "VAT-07 的免税门槛需要再核对一次。"
      : call === 9
        ? en ? "VAT-07 matches the threshold in the order." : "VAT-07 与订单上的免税门槛一致。"
        : (en ? "Total verified " : "已核实总额 ") + call;
    events.push({ type: "report", call, from: to, text });
    if (call !== 8) events.push({ type: "reply", text: en ? "Done." : "已完成。" });
  }
  const job = {
    id: "run",
    state,
    version: "v1",
    team,
    chat,
    current: owners.at(-1),
    desktop: { messages: [{ type: "reply", text: "Desktop note", after: 3 }] },
  };
  return { job, owners, threads };
}

async function visible(locator) {
  await locator.waitFor();
  assert(
    await locator.evaluate((node) => {
      const r = node.getBoundingClientRect();
      return (
        r.top >= -1 &&
        r.bottom <= innerHeight + 1 &&
        r.left >= -1 &&
        r.right <= innerWidth + 1 &&
        node.contains(document.elementFromPoint(r.x + r.width / 2, r.y + r.height / 2))
      );
    }),
    "Control outside viewport or covered: " + locator,
  );
}

async function check(browser, en, state, shots, launch) {
  const { job, owners, threads } = fixture(en, state);
  if (launch) job.chat.events.at(-1).task = "Review audit-87";
  let finishApproval;
  const reloads = [];
  const page = await browser.newPage({
    locale: en ? "en-US" : "zh-CN",
    colorScheme: en ? "dark" : "light",
    viewport: { width: 820, height: 540 },
  });
  page.setDefaultTimeout(5000);
  const errors = [],
    reads = [],
    polls = [];
  page.on("pageerror", (e) => errors.push(e.message));
  await page.route(/^https?:/, (route) => route.abort());
  await page.exposeFunction("bridge", (cmd, args) => {
    if (cmd === "sessions") return { sessions: [], unreadable: 0 };
    if (cmd.startsWith("resume_")) errors.push("Unexpected native launch: " + cmd);
    if (cmd !== "desk_request" || args.req.op !== "teams") return {};
    const { action, id, call, review_settings } = args.req;
    if (action === "list")
      return {
        teams: [job.team],
        clients: [],
        jobs: [
          {
            id: job.id,
            team: job.team.id,
            name: job.team.name,
            task: "Review",
            state: job.state,
            chat: true,
          },
        ],
      };
    if (action === "show" && id === job.id) {
      if (args.req.version === job.version) return null;
      if (args.req.version) polls.push([args.req.version, job.version]);
      else reloads.push(job.version);
      return job;
    }
    if (launch && action === "approve" && id === job.id && args.req.version === "v1" && !finishApproval) {
      job.version = "v2";
      job.state = "working";
      return new Promise((resolve) => {
        finishApproval = resolve;
      });
    }
    if (action === "member-history" && id === job.id && !review_settings && threads.has(call)) {
      reads.push(call);
      const link = threads.get(call);
      const access = job.chat.dismissed.includes(link.member) ? {} : { review_revision: "checked" };
      return {
        ...link,
        ...access,
        // A stale response for call 9 claims more authority than the assignment.
        write: call === 9 || link.write,
        busy: false,
        total: 1,
        turns: [{ number: 1, messages: [{ type: "reply", text: "Private reply " + call }] }],
      };
    }
    errors.push("Unexpected team action: " + action);
    throw Error("Unexpected request");
  });
  await page.addInitScript(() => {
    window.__TAURI__ = { core: { invoke: window.bridge } };
  });
  const host = page.locator("#workspace");
  const toggle = page.locator(".team-assignments-toggle");
  const panel = page.locator("dialog.team-assignments[open]");
  const input = panel.locator(".assignment-query");
  const items = panel.locator(".assignment-item[data-call]");
  const item = (n) => panel.locator('.assignment-item[data-call="' + n + '"]');
  const member = (name) => panel.locator('.assignment-members button[data-member="' + name + '"]');
  const history = page.locator("dialog.member-history[open]");
  const shot = (name) =>
    shots &&
    page.screenshot({
      path: join(shots, name + (en ? "-en" : "-zh") + ".png"),
      animations: "disabled",
    });
  async function open(byKeyboard = false) {
    await visible(toggle);
    // Locator.click would scroll a sticky button toward the viewport center.
    if (byKeyboard) await page.keyboard.press("Enter");
    else {
      const { x, y, width, height } = await toggle.boundingBox();
      await page.mouse.click(x + width / 2, y + height / 2);
    }
    await visible(input);
    assert(await input.evaluate((node) => document.activeElement === node));
  }
  const calls = () => items.evaluateAll((nodes) => nodes.map((n) => +n.dataset.call).sort((a, b) => a - b));
  const assignedTo = (id) => owners.flatMap((owner, i) => (owner === id ? [i + 1] : []));
  async function search(term) {
    await input.fill(term);
    // Typing clears the old rows while the debounced filter is pending.
    await panel.locator(".assignment-item, .team-find-empty").first().waitFor({ state: "attached" });
  }
  async function close(dialog) {
    await page.keyboard.press("Escape");
    await dialog.waitFor({ state: "hidden" });
  }
  try {
    await page.goto(pathToFileURL(resolve("ui/index.html")).href);
    await page.click("#view-teams");
    await page.click(".team-task");
    await page.locator('.team-call[data-call="87"]').waitFor();
    assert.equal(await page.locator(".team-chat [data-entry]").count(), 80);
    assert.equal(await page.locator('.team-call[data-call="8"]').count(), 0);
    if (launch) {
      // Keep the approval open until launchTeam's watcher has loaded the active run.
      // Completing it reloads the workspace through selectTeam, outside the normal poll.
      await page.locator('.team-call[data-call="87"] button.primary').click();
      await page.locator('.team-chat[data-version="v2"]').waitFor();
      const find = launch === "find";
      const dialog = find ? page.locator("dialog.team-find[open]") : panel;
      if (find) await page.keyboard.press("Control+f");
      else await open();
      const query = dialog.locator("input");
      const hits = dialog.locator(find ? ".team-find-row" : ".assignment-jump");
      await query.fill("audit-87");
      await hits.locator("mark").waitFor();
      const text = "Completed audit-87";
      job.state = "done";
      job.version = "v3";
      job.chat.events.push(
        { type: "report", call: 87, from: owners.at(-1), text },
        { type: "reply", text: "Done." },
      );
      finishApproval(job);
      const latest = page.locator('.team-chat[data-version="v3"]');
      await latest.waitFor();
      assert.deepEqual(reloads, ["v1", "v2", "v3"]);
      assert.equal(await query.inputValue(), "audit-87");
      assert(await query.evaluate((node) => document.activeElement === node));
      await hits.filter({ hasText: text }).click();
      await dialog.waitFor({ state: "hidden" });
      const report = latest.locator('.team-call[open][data-call="87"] .team-report');
      assert.equal(await report.innerText(), text);
      if (find) assert.equal(await report.locator("mark").innerText(), "audit-87");
      return;
    }
    if (state !== "done") {
      await open();
      await search("#87");
      assert.deepEqual(await calls(), [87]);
      assert.equal(await item(87).locator(".assignment-thread").count(), 0);
      if (state === "review") {
        await search("long-path-long-path");
        assert.equal(await item(87).locator(".assignment-task mark").innerText(), "long-path-long-path");
        return await close(panel);
      }
      assert.equal(await item(87).getAttribute("data-state"), "working");
      // Change only the synthetic backing data. The app's normal show poll
      // must update both the open assignment list and its jump destination.
      const text = "已复核第 87 笔订单的退款差额。";
      job.version = "v2";
      job.state = "done";
      job.chat.events.push(
        { type: "report", call: 87, from: owners.at(-1), text },
        { type: "reply", text: "全部订单已核对。" },
      );
      await panel.locator('.assignment-item[data-call="87"][data-state="reported"]').waitFor();
      assert.deepEqual(polls, [["v1", "v2"]]);
      assert.equal(await input.inputValue(), "#87");
      assert(await input.evaluate((n) => document.activeElement === n));
      assert.deepEqual(await calls(), [87]);
      assert.equal(await item(87).locator(".assignment-report").innerText(), text);
      assert.equal(await item(87).locator(".assignment-thread").count(), 1);
      assert.deepEqual(reads, []);
      await shot("completed");
      await item(87).locator(".assignment-jump").click();
      await panel.waitFor({ state: "hidden" });
      const updated = page.locator('.team-chat[data-version="v2"] .team-call[open][data-call="87"]');
      assert.equal(await updated.locator(".team-report").innerText(), text);
      assert(await updated.locator("summary").evaluate((n) => n === document.activeElement));
      return;
    }

    const draft = page.locator(".team-chat .team-input");
    const auto = page.locator(".team-chat .team-compose input[type=checkbox]");
    await draft.fill("Unsent lead draft");
    await auto.check();
    const bottom = await host.evaluate((node) => {
      node.scrollTop = node.scrollHeight;
      return node.scrollTop;
    });
    assert(bottom > 540);
    await open();
    await close(panel);
    assert(await toggle.evaluate((n) => n === document.activeElement));
    await open(true);
    assert.equal(await panel.locator("select").count(), 0);
    const ids = await panel
      .locator(".assignment-members button[data-member]")
      .evaluateAll((nodes) => nodes.map((node) => node.dataset.member));
    assert.deepEqual(ids.sort(), ["", ...new Set(owners)].sort());
    assert.match(await member("claude:sub1").innerText(), en ? /Removed/ : /已移出/);
    assert.match(await member("codex:sub2").innerText(), en ? /Not added/ : /未加入/);
    assert.equal(await items.count(), 40);
    assert(
      await panel.evaluate(
        (node) =>
          node.scrollWidth <= node.clientWidth + 1 && node.getBoundingClientRect().bottom <= innerHeight + 1,
      ),
    );
    await shot("assignments");
    const more = panel.locator(".assignment-more");
    for (const count of [80, 87]) {
      await more.scrollIntoViewIfNeeded();
      await visible(more);
      await more.press("Enter");
      assert.equal(await items.count(), count);
    }
    assert.deepEqual(
      await calls(),
      owners.map((_, i) => i + 1),
    );
    assert(!(await more.isVisible()));
    assert.equal(await item(2).locator(".assignment-thread").count(), 0);
    assert.equal(await item(10).locator(".assignment-thread").count(), 0);
    assert.equal(await item(6).locator(".assignment-thread").count(), 0);
    assert.equal(await item(11).locator(".assignment-thread").count(), 1);
    await items.last().scrollIntoViewIfNeeded();
    await visible(items.last().locator(".assignment-jump"));
    assert.equal(await host.evaluate((n) => n.scrollTop), bottom);

    const status = panel.locator(".assignment-filters").getByRole("combobox");
    await status.press("Enter");
    await panel.getByRole("option", { name: en ? /Unfinished/ : /未完成/ }).click();
    assert.deepEqual(await calls(), [2]);
    assert.match(await item(2).innerText(), en ? /Not added/ : /未加入/);
    await status.press("Enter");
    await panel.getByRole("option", { name: en ? /Reported/ : /已返回/ }).click();
    await member("codex:2").press("Enter");
    assert.deepEqual(await calls(), assignedTo("codex:2"));
    await search("vat-07");
    assert.deepEqual(await calls(), [8]);
    assert.equal(await member("").locator(".assignment-count").innerText(), "2");
    assert.equal(await member("codex:3").locator(".assignment-count").innerText(), "1");
    assert.equal(await member("claude").locator(".assignment-count").innerText(), "0");
    assert.equal(await item(8).locator(".assignment-report mark").innerText(), "VAT-07");
    assert.match(await item(8).innerText(), en ? /Help requested/ : /请求协助/);
    await member("codex:3").click();
    assert.deepEqual(await calls(), [9]);
    await member("").click();
    assert.deepEqual(await calls(), [8, 9]);
    await shot("lookup");
    await search("TX-082");
    assert.deepEqual(await calls(), [8]);
    await search("Private reply");
    assert.equal(await items.count(), 0);
    await search("#8");
    assert.deepEqual(await calls(), [8]);
    assert.deepEqual(reads, []);
    await item(8).locator(".assignment-thread").press("Enter");
    await history.getByText("Private reply 8", { exact: true }).waitFor();
    assert(await history.locator(".member-input").isVisible());
    assert(!(await panel.isVisible()));
    assert.deepEqual(reads, [8]);
    await close(history);
    await open();
    assert.equal(await input.inputValue(), "#8");
    await search("#1");
    await item(1).locator(".assignment-thread").click();
    await history.getByText("Private reply 1", { exact: true }).waitFor();
    assert(!(await history.locator(".member-input").isVisible()));
    assert.deepEqual(reads, [8, 1]);
    await close(history);

    await open();
    await search("#9");
    await item(9).locator(".assignment-thread").click();
    await history.getByText(en ? /Could not verify the local thread/ : /无法核对本地记录/).waitFor();
    assert(!(await history.innerText()).includes("Private reply 9"));
    assert(!(await history.locator(".member-input").isVisible()));
    await close(history);
    await open();
    await search("#8");
    await input.press("ArrowDown");
    assert(
      await item(8)
        .locator(".assignment-jump")
        .evaluate((n) => n === document.activeElement),
    );
    await page.keyboard.press("Enter");
    await panel.waitFor({ state: "hidden" });
    const target = page.locator('.team-call[open][data-call="8"]');
    const summary = target.locator("summary");
    await visible(summary);
    assert(await summary.evaluate((n) => n === document.activeElement));
    assert.match(await target.locator(".team-report").innerText(), /VAT-07/);
    assert.equal(await draft.inputValue(), "Unsent lead draft");
    assert(await auto.isChecked());
    assert.deepEqual(reads, [8, 1, 9]);
    await shot("jump");
    const nav = page.locator(".team-history-nav");
    await nav.locator("button").first().click();
    assert.equal(await input.inputValue(), "#8");
    await close(panel);
    await nav.locator("button").last().click();
    await page.locator('.team-call[data-call="87"]').waitFor();
    assert.equal(await target.count(), 0);
    await host.evaluate((n) => {
      n.scrollTop = 0;
    });
    assert.equal(await page.locator('.team-records-for[data-member="codex"]').count(), 0);
    for (const [roster, id] of [
      ["team-roster", "codex:2"],
      ["team-guests", "codex:sub4"],
    ]) {
      await page.locator("." + roster + ' .team-records-for[data-member="' + id + '"]').click();
      await visible(input);
      assert.equal(await input.inputValue(), "");
      assert.equal(await member(id).getAttribute("aria-pressed"), "true");
      assert.deepEqual(await calls(), assignedTo(id));
      await close(panel);
    }
    assert.equal(await draft.inputValue(), "Unsent lead draft");
    assert.deepEqual(reads, [8, 1, 9]);
  } catch (error) {
    await shot("failure-" + state);
    throw error;
  } finally {
    await page.close();
    assert.deepEqual(errors, []);
    if (state !== "done") assert.deepEqual(reads, []);
  }
}

async function main() {
  const shots =
    process.env.TEAM_ASSIGNMENT_SCREENSHOTS && mkdtempSync(join(tmpdir(), "turnraft-assignments-"));
  if (shots) console.log("Screenshots", shots);
  const browser = await chromium.launch({
    executablePath: process.env.CHROME_BIN || "/Applications/Google Chrome.app/Contents/MacOS/Google Chrome",
  });
  try {
    for (const en of [false, true]) await check(browser, en, "done", shots);
    for (const state of ["review", "working"]) await check(browser, false, state, shots);
    await check(browser, false, "review", shots, "assignments");
    await check(browser, true, "review", shots, "find");
    console.log("Team assignments, paging, navigation, drafts and private thread access passed");
  } finally {
    await browser.close();
  }
}
main().catch((error) => {
  console.error(error);
  process.exitCode = 1;
});
