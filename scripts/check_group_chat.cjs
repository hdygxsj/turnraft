// Four Codex instances in a shared project. Only the model clients are fixtures.
// All assignments, confirmations and reports pass through the Turnraft CLI.
"use strict";
const assert = require("node:assert/strict");
const { execFileSync } = require("node:child_process");
const fs = require("node:fs");
const { tmpdir } = require("node:os");
const { join, resolve } = require("node:path");
const { chromium } = require("playwright-core");
const { openApp } = require("./browser_app.cjs");

const binary = resolve(process.argv[2] || "target/debug/turnraft");
const root = fs.realpathSync(fs.mkdtempSync(join(tmpdir(), "turnraft-group-")));
const agents = ["codex", "codex:2", "codex:3", "codex:4"];

async function check(browser, en) {
  const lang = en ? "en" : "zh";
  const text = (cn, english) => en ? english : cn;
  const home = join(root, lang);
  const project = join(home, "bookstore");
  const bin = join(home, "bin");
  fs.mkdirSync(project, { recursive: true });
  fs.mkdirSync(bin);
  fs.mkdirSync(join(home, ".codex"));
  const name = text("书店结算", "Bookstore checkout");
  const roles = en ? ["Coordinate", "Fix", "Review", "Test"] : ["统筹", "修复", "复核", "测试"];
  const request = text("先修复重复扣券，再复核折扣顺序，最后验证退款并汇总。", "Fix duplicate coupon deductions, review discount order, then test refunds and summarize.");
  const tasks = en
    ? ["Fix duplicate deductions.", "Check the deduction order.", "Verify partial refunds."]
    : ["修复优惠券重复抵扣。", "复核优惠券与会员折扣的顺序。", "验证部分退款的计算。"];
  const reports = en
    ? ["Removed the duplicate coupon deduction on checkout retries.", "Verified the member discount applies before the coupon.", "All three refund cases passed, including a partial refund."]
    : ["已修复结算重试时重复抵扣优惠券的问题。", "已核对抵扣顺序，先计算会员折扣，再抵扣优惠券。", "全额退款、部分退款和重复退款三项测试都通过了。"];
  const answer = text("优惠券现在只抵扣一次，折扣顺序正确。三项退款测试均通过。", "The coupon applies once, after the member discount. All three refund tests passed.");
  const log = join(home, "turns");
  const invite = {
    protocol: "turnraft/v1", type: "invite", agent: "claude",
    role: text("退款审计", "Refund audit"),
    task: text("核对退款重试时优惠券的返还次数，列出尚未覆盖的情况。", "Check how many times a coupon is restored on refund retries and identify missing cases."),
  };
  const result = text("重试只返还一次。建议补充并发退款测试。", "The coupon was restored once. Add a concurrent refund test.");
  const summary = text("退款重试没有重复返券。需要我安排一次并发测试吗？", "Refund retries didn’t duplicate the coupon. Should I arrange a concurrency test?");
  const calls = () => fs.readFileSync(log, "utf8").trim().split("\n");
  fs.writeFileSync(join(bin, "codex"), '#!/bin/sh\nexec "$NODE" "$HOME/client.cjs" "$1"\n', {mode: 0o700});
  fs.writeFileSync(join(home, "client.cjs"), `
    const fs = require("node:fs");
    if (process.argv[2] === "app-server") {
      // Index only a real, freshly mirrored local rollout in this disposable home.
      return require("node:readline").createInterface({input: process.stdin}).on("line", line => {
        const {id, method, params} = JSON.parse(line);
        if (method === "initialize") return console.log(JSON.stringify({id, result: {}}));
        if (method !== "thread/read") process.exit(4);
        const key = params.threadId;
        if (!fs.readdirSync("sessions", {recursive: true}).some(file => file.endsWith(key + ".jsonl"))) process.exit(5);
        console.log(JSON.stringify({id, result: {thread: {id: key}}}));
      });
    }
    const {agents, tasks, reports, answer} = ${JSON.stringify({agents, tasks, reports, answer})};
    const input = JSON.parse(fs.readFileSync(0, "utf8").trim().split("\\n").at(-1));
    fs.appendFileSync(process.env.HOME + "/turns", (input.to || input.lead) + "\\n");
    if (fs.existsSync(process.env.HOME + "/invite")) {
      const invite = ${JSON.stringify(invite)};
      const text = ${JSON.stringify(result)};
      if (input.to === "claude:sub1") return console.log(text);
      if (input.history.events.at(-1).type === "report") {
        if (input.history.events.at(-1).text !== text) process.exit(6);
        return console.log(JSON.stringify({protocol:invite.protocol, type:"reply", text:${JSON.stringify(summary)}}));
      }
      if (input.members.some(m => m.agent === "claude:sub1"))
        return console.log(JSON.stringify({protocol:invite.protocol, type:"delegate", to:"claude:sub1", task:invite.task}));
      if (!input.invite_clients.includes("claude")) process.exit(7);
      return console.log(JSON.stringify(invite));
    }
    if (input.type === "delegate") {
      if (input.call === 1) fs.writeFileSync("checkout.txt", "fixed");
      else if (fs.readFileSync("checkout.txt", "utf8") !== "fixed") process.exit(2);
      console.log(reports[input.call - 1]);
    } else {
      const received = input.history.events.filter(e => e.type === "report");
      if (JSON.stringify(input.requested_route) !== JSON.stringify(agents.slice(received.length+1))) process.exit(8);
      if (received.some((e, i) => e.from !== agents[i + 1] || e.text !== reports[i])) process.exit(3);
      const n = received.length;
      const decision = n === 3 ? {type: "reply", text: answer}
        : {type: "delegate", to: agents[n+1], task: tasks[n]};
      console.log(JSON.stringify({protocol: "turnraft/v1", ...decision}));
    }
  `);
  const cli = (...args) => JSON.parse(execFileSync(binary, ["teams", ...args], {
    cwd: project, timeout: 12000, encoding: "utf8",
    env: { HOME: home, PATH: bin + ":/usr/bin:/bin", NODE: process.execPath, TURNRAFT_CODEX_CHAT: "exec" },
  }));
  const page = await browser.newPage({
    locale: en ? "en-US" : "zh-CN", colorScheme: "light", reducedMotion: "reduce",
    viewport: { width: 1200, height: 838 },
  });
  page.setDefaultTimeout(8000);
  const errors = [];
  page.on("pageerror", e => errors.push(e.message));
  let mode = "create", saved, replacement;
  const display = "/work/bookstore";
  await page.exposeFunction("bridge", (cmd, args) => {
    if (cmd === "sessions") return { sessions: [], unreadable: 0 };
    if (cmd !== "desk_request" || args.req.op !== "teams") return {};
    const {action, team, id, task, version, auto} = args.req;
    const route = args.req.route ? ["--route", args.req.route.join(",")] : [];
    if (action === "save") {
      if (mode === "solo") {
        assert.equal(team.lead, "codex");
        assert.deepEqual(team.members, []);
        assert.deepEqual(team.writers, []);
        assert.deepEqual(team.roles, {});
        saved = cli("create", team.name, "--workspace", project, "--lead", team.lead);
        return saved;
      }
      if (mode !== "create") {
        if (mode === "busy") throw Error("Team is busy. Wait for the current task or stop it before editing or deleting this team.");
        replacement = team;
        return team;
      }
      assert.equal(team.workspace, display);
      assert.equal(team.lead, "codex");
      assert.deepEqual(team.members, agents.slice(1));
      assert.deepEqual(team.writers, ["codex:2"]);
      assert.deepEqual(team.roles, Object.fromEntries(agents.map((id, i) => [id, roles[i]])));
      saved = cli("create", team.name, "--workspace", project, "--lead", team.lead,
        "--members", team.members.join(","), "--write", team.writers.join(","),
        ...Object.entries(team.roles).flatMap(([a, role]) => ["--role", a + "=" + role]));
      return saved;
    }
    if (action === "list" || action === "show") {
      const data = action === "list" ? cli("list") : cli("show", id);
      if (action === "list") {
        for (const c of data.clients) c.path =
          c.agent === "codex" || (["invite","solo"].includes(mode) && c.agent === "claude") ? "/bin/" + c.agent : null;
        if (mode === "missing") {
          data.teams[0].members[0] = "claude";
          data.teams[0].writers = ["claude"];
          data.teams[0].roles = {claude: "Old writer"};
        } else if (mode === "lead") {
          data.teams[0].lead = "claude";
          data.teams[0].roles = {claude: "Lead"};
        } else if (mode === "changed") {
          data.teams[0].writers = [];
          data.teams[0].roles = {"codex:2": "New duty"};
        }
      }
      return JSON.parse(JSON.stringify(data).replaceAll(project, display));
    }
    if (action === "chat") {
      assert.equal(id, saved.id);
      assert.equal(auto, mode === "invite");
      if (mode === "create") assert.deepEqual(args.req.route, agents.slice(1));
      if (mode === "solo") assert.deepEqual(args.req.route, ["+claude"]);
      return cli("chat", id, task, ...route, ...(auto ? ["--auto"] : []));
    }
    if (action === "approve") return cli("approve", id, "--version", version,
      ...(args.req.invite ? ["--invite"] : []), ...(args.req.allow_write ? ["--allow-write"] : []));
    if (action === "dismiss") return cli("dismiss", id, "--member", args.req.member, "--version", version);
    if (action === "cancel") return cli("cancel", id, "--version", version);
    if (action === "say") return cli("say", id, task, "--version", version, ...route, ...(auto ? ["--auto"] : []));
    throw Error("Unexpected request: " + action);
  });
  await page.addInitScript(() => { window.__TAURI__ = { core: {invoke: window.bridge} }; });
  await openApp(page);
  await page.click("#view-teams");
  await page.click(".team-new");
  const editor = page.locator(".team-editor");
  const fields = editor.locator(".team-field input");
  await fields.nth(0).fill(name);
  await fields.nth(1).fill(display);
  const add = editor.getByRole("button", {name: text("添加另一个 Codex", "Add another Codex")}).first();
  const duty = editor.locator(".team-options input[type=text]:enabled");
  const write = editor.locator(".team-options input[type=checkbox]:enabled");
  assert.equal(await duty.count(), 1);
  assert((await editor.locator(".team-capacity").innerText()).includes("1 / 4"));
  await add.click();
  await duty.nth(1).fill("stale");
  await write.nth(1).check();
  await editor.getByRole("combobox", {name: /Codex 2/}).click();
  await page.getByRole("option", {name: text("未加入", "Not included")}).click();
  for (let n = 2; n <= 4; ++n) {
    await add.click();
    assert.equal(await duty.nth(n - 1).inputValue(), "");
    assert.equal(await write.nth(n - 1).isChecked(), false);
    assert((await editor.locator(".team-capacity").innerText()).includes(n + " / 4"));
  }
  assert.equal(await add.count(), 0);
  for (const [i, role] of roles.entries()) await duty.nth(i).fill(role);
  await write.nth(1).check();
  const shot = async (key) => {
    if (process.env.GROUP_SCREENSHOTS) {
      await page.mouse.move(4, 4);
      await page.screenshot({path: join("target", key + "-" + lang + ".png")});
    }
  };
  await shot("group-edit");
  await editor.locator("button.primary").click();
  await page.fill(".team-input", request);
  const auto = page.locator(".team-buttons input");
  const choose = page.locator(".team-recipients[open]");
  const applyOrder = choose.locator("button.primary");
  const slots = choose.locator(".team-route-order li");
  const strip = page.locator(".team-route-strip");
  await auto.check();
  await page.click(".team-request-draft");
  for (const id of ["codex:3", "codex:2", "codex:4", "codex:3"])
    await choose.locator('[data-member="' + id + '"]').click();
  assert.equal(await choose.locator(".team-recipient:enabled").count(), 0);
  await slots.last().locator('[data-move="0"]').click();
  await slots.nth(1).locator('[data-move="-1"]').click();
  assert.deepEqual(await slots.locator("b").allTextContents(), ["Codex 2", "Codex 3", "Codex 4"]);
  await shot("route-edit");
  await applyOrder.click();
  assert(!(await auto.isChecked()) && await auto.isDisabled());
  assert(!(await page.getByRole("button", {name:text("生成分工","Plan task")}).count()));
  assert.equal(await page.locator(".team-input").inputValue(), request);
  await shot("route-draft");
  await page.click(".team-buttons .primary");
  for (let i = 1; i <= 3; i++) {
    const call = page.locator('.team-call[data-call="' + i + '"]');
    const approve = call.locator("button.primary");
    await approve.waitFor();
    assert.equal(calls().length, i * 2 - 1);
    assert((await call.innerText()).includes(tasks[i-1]));
    assert((await call.locator(".team-call-scope").innerText()).includes(roles[i]));
    await approve.click();
  }
  await page.locator(".team-answer").waitFor();
  assert.equal(await page.locator(".team-answer").innerText(), answer);
  const completed = cli("show", cli("list").jobs[0].id);
  assert.equal(completed.codex_error, undefined);
  assert.equal(completed.codex_origin, "copy");
  assert.deepEqual(completed.chat.events[0], {type:"user", text:request, route:agents.slice(1)});
  assert((await page.locator(".team-route-turn").innerText()).includes("3/3"));
  assert(!(await strip.isVisible()));
  assert.deepEqual(calls(), ["codex", "codex:2", "codex", "codex:3", "codex", "codex:4", "codex"]);
  assert.deepEqual(await page.locator(".team-call-preview").allInnerTexts(), reports);
  await page.locator(".team-overview").evaluate(node => { node.parentNode.scrollTop = 0; });
  await shot("group-chat");
  await auto.check();
  await page.click(".team-request-draft");
  await page.click('[data-member="codex:2"]');
  await applyOrder.click();
  assert.equal(await auto.isChecked(), false);
  assert.equal(await page.locator(".team-input").inputValue(), "");
  assert((await strip.innerText()).includes("Codex 2"));
  await strip.locator("button").click();
  await slots.first().locator('[data-move="0"]').click();
  await applyOrder.click();
  assert(!(await strip.isVisible()) && await auto.isEnabled() && !(await auto.isChecked()));
  await page.fill(".team-input", "");
  assert.equal(calls().length, 7);
  await page.setViewportSize({width: 820, height: 540});
  await page.emulateMedia({ colorScheme: "dark" });
  const first = page.locator(".team-call").first();
  await first.locator("summary").click();
  assert.equal(await first.locator(".team-report").innerText(), reports[0]);
  assert(!(await first.locator(".team-call-preview").isVisible()));
  const noOverflow = async (sel) => assert(await page.locator(sel).evaluate(
    node => node.scrollWidth <= node.clientWidth + 1), sel + " overflowed");
  await noOverflow(".team-roster");
  await noOverflow(".team-chat");
  await shot("group-compact");
  const editTeam = page.getByRole("button", {name: text("编辑组", "Edit team")});
  const save = editor.locator("button.primary");
  mode = "changed";
  await page.click(".team-side");
  await page.click(".team-task");
  await page.locator(".team-answer").waitFor();
  assert.match(await page.locator(".team-roster").innerText(), /New duty/);
  assert.equal(await first.locator(".team-call-scope").innerText(), roles[1] + text(" · 可写", " · Write"));
  mode = "busy";
  await page.click(".team-side");
  await editTeam.click();
  await save.click();
  assert((await editor.locator(".desk-error").innerText()).includes(text("正在执行", "busy")));
  await page.keyboard.press("Escape");
  await editor.waitFor({state: "hidden"});
  mode = "missing";
  await page.click(".team-side");
  await editTeam.click();
  await editor.locator(".team-missing").waitFor();
  await save.click();
  assert((await editor.locator(".desk-error").innerText()).includes("Claude Code"));
  assert(!replacement);
  await editor.locator(".team-missing").scrollIntoViewIfNeeded();
  await noOverflow(".team-editor .desk-body");
  await shot("group-missing");
  const remove = editor.getByRole("button", {name: text("移除 Claude Code", "Remove Claude Code")});
  await remove.click();
  await add.click();
  await save.click();
  await editor.waitFor({state: "hidden"});
  assert.deepEqual(replacement.members, ["codex:3", "codex:4", "codex:2"]);
  assert.deepEqual(replacement.roles, {});
  assert.deepEqual(replacement.writers, []);
  mode = "lead";
  replacement = undefined;
  await page.click(".team-side");
  await editTeam.click();
  await remove.click();
  await save.click();
  assert((await editor.locator(".desk-error").innerText()).includes(text("主 Agent", "lead")));
  assert(!replacement);
  await editor.getByRole("combobox", {name: /Codex 3/}).click();
  await page.getByRole("option", {name: text("主 Agent", "Lead")}).click();
  await save.click();
  await editor.waitFor({state: "hidden"});
  assert.equal(replacement.lead, "codex:3");
  assert.deepEqual(replacement.members, ["codex:2", "codex:4"]);
  assert.deepEqual(replacement.writers, ["codex:2"]);
  assert.equal(calls().length, 7);

  // Four permanent members plus a temporary helper, even on an auto-approved turn.
  mode = "invite";
  fs.copyFileSync(join(bin, "codex"), join(bin, "claude"));
  fs.writeFileSync(join(home, "invite"), "");
  const send = async (message) => {
    await page.fill(".team-input", message);
    await page.locator(".team-buttons input").check();
    await page.click(".team-buttons .primary");
  };
  const pending = page.locator(".team-guest-pending");
  const requestHelper = text("请邀请一个 Claude Code 子 Agent，单独核对退款流程。", "Invite a Claude Code subagent to audit refunds independently.");
  await page.click(".team-side");
  await send(text("请找人看看退券有没有问题。", "Ask a helper to check coupon refunds."));
  await pending.waitFor();
  await noOverflow(".team-chat");
  await shot("guest-compact");
  await pending.locator("button.secondary").click();
  await pending.waitFor({state: "hidden"});
  assert.equal(await page.locator(".team-call-state").innerText(), text("未加入", "Not added"));
  assert.equal(calls().length, 8);
  assert.equal(await page.locator(".team-guests").count(), 0);
  await page.setViewportSize({ width: 1200, height: 838 });
  await page.emulateMedia({ colorScheme: "light" });
  await page.click(".team-side");
  await send(requestHelper);
  await pending.waitFor();
  assert.equal(await pending.getByRole("checkbox").isChecked(), false);
  assert((await pending.innerText()).includes(invite.role));
  assert((await pending.innerText()).includes(invite.task));
  assert.equal(calls().length, 9);
  await page.locator(".team-overview").evaluate(node => { node.parentNode.scrollTop = 0; });
  await shot("guest-invite");
  if (en) await pending.getByRole("checkbox").check();
  await pending.locator(".primary").click();
  const guests = page.locator(".team-guests");
  await guests.waitFor();
  assert((await guests.innerText()).includes(en ? "Write" : "只读"));
  assert.equal(await page.locator(".team-answer").innerText(), summary);
  assert.deepEqual(calls().slice(-2), ["claude:sub1","codex"]);
  assert.deepEqual(cli("list").teams[0], saved);
  await shot("guest-joined");
  await send(text("再请它复核一遍。", "Ask it to check again."));
  await pending.waitFor();
  assert.equal(await pending.getByRole("checkbox").count(), 0);
  assert.equal(calls().length, 12);
  await pending.locator(".primary").click();
  await page.locator(".team-answer").nth(1).waitFor();
  assert.equal(calls().length, 14);
  await guests.locator(".team-dismiss").click();
  await page.locator("dialog[open] button.primary").click();
  await guests.waitFor({state:"hidden"});
  assert.equal(await page.locator(".team-call-preview").count(), 2);
  assert.deepEqual(cli("show", cli("list").jobs[0].id).chat.dismissed, ["claude:sub1"]);
  assert.equal(calls().length, 14);
  // A failed, removed helper cannot silently redirect work to a writer.
  const recovery = await page.evaluate(() => {
    const member = "claude:sub1";
    const job = { reassignable_call: 1, chat: { dismissed: [member],
      events: [{type:"delegate", call:1, to:member}] } };
    const bar = memberRecovery(job, {members:["codex:2"], writers:["codex:2"]});
    const links = memberThreadLinks(job, 1, "test-thread", member, true);
    return [bar.querySelector("[role=combobox]").value, bar.lastChild.disabled,
      links.querySelector(".member-followups").textContent, !!links.querySelector(".team-open-member")];
  });
  assert.deepEqual(recovery, ["", true, text("查看历史", "View history"), false]);
  console.log(lang, "subagent decline, invite, permission, reapproval and removal passed");
  // A single lead, then an on-demand helper. Building the draft is local.
  mode = "solo";
  await page.click(".team-new");
  await fields.first().fill(text("退款复核", "Refund review"));
  await fields.nth(1).fill(display);
  assert.equal(await duty.count(), 1);
  await duty.first().fill("old");
  await write.first().check();
  for (const client of ["claude","codex"]) {
    await page.click("#team-role-" + client);
    await page.getByRole("option", {name:text("主 Agent","Lead")}).click();
    assert.equal(await duty.count(), 1);
    assert.equal(await write.first().isChecked(), false);
    assert.equal(await duty.first().inputValue(), "");
  }
  await shot("solo-edit");
  await save.click();
  const box = page.locator(".team-compose .team-input");
  const pick = page.locator(".team-request-draft");
  await pick.waitFor();
  assert.equal(await page.locator(".team-roster .badge").count(), 1);
  assert.equal(await page.locator(".team-buttons input").count(), 0);
  assert.equal(await page.getByRole("button", {name:text("生成分工","Plan task")}).count(), 0);
  const draft = text("核对退款重试时优惠券会不会多次返还。","Check for duplicate coupon refunds on retry.");
  await box.fill(draft);
  await pick.click();
  await choose.waitFor();
  assert.equal(await choose.locator("[data-invite]").count(), 2);
  await page.keyboard.press("Escape");
  assert.equal(await box.inputValue(), draft);
  await pick.click();
  await choose.locator("[data-invite=claude]").click();
  await applyOrder.click();
  const requestDraft = await box.inputValue();
  assert.equal(requestDraft, draft);
  assert((await strip.innerText()).includes("Claude Code"));
  assert.equal(calls().length, 14);
  await shot("solo-draft");
  await page.click(".team-buttons .primary");
  await pending.waitFor();
  assert.equal(calls().length, 15);
  await pending.locator(".primary").click();
  await guests.waitFor();
  assert.equal(calls().length, 17);
  assert.deepEqual(cli("list").teams.find(team => team.id === saved.id), saved);
  assert((await page.locator('.team-task[aria-pressed=true] span').innerText()).startsWith(draft));
  await page.click(".team-find-toggle");
  await page.fill(".team-find input", invite.role);
  await page.locator(".team-find-row").filter({hasText:invite.role}).first().click();
  await page.locator(".team-call-scope mark").waitFor();
  assert((await page.locator(".team-call-scope").innerText()).includes(text("只读","Read only")));
  await page.click(".member-quote");
  assert((await box.inputValue()).includes(result));
  await page.locator(".team-overview").evaluate(node => { node.parentNode.scrollTop = 0; });
  await pick.click();
  const again = choose.locator('[data-member="claude:sub1"]');
  assert((await again.innerText()).includes(invite.role));
  await again.click();
  await choose.locator("[data-invite=codex]").click();
  await page.locator(".team-overview").evaluate(node => { node.parentNode.scrollTop = 0; });
  await shot("solo-helpers");
  await page.setViewportSize({width:820, height:540});
  await page.emulateMedia({colorScheme:"dark"});
  await noOverflow(".team-recipients .desk-body");
  await shot("solo-compact");
  await slots.last().locator('[data-move="0"]').click();
  await applyOrder.click();
  assert((await strip.innerText()).includes("Claude Code"));
  assert((await box.inputValue()).includes(result));
  assert.equal(calls().length, 17);
  await page.click(".team-buttons .primary");
  await pending.waitFor();
  assert.equal(calls().length, 18);
  await pending.locator("button.primary").click();
  await page.locator(".team-answer").nth(1).waitFor();
  assert.deepEqual(calls().slice(17), ["codex", "claude:sub1", "codex"]);
  assert(!(await strip.isVisible()));
  await noOverflow(".team-chat");
  await shot("route-compact");
  console.log(lang, "lead-only creation, client switch, invite drafts, role search and re-use passed");
  assert.deepEqual(errors, []);
  await page.close();
  console.log(lang, "four-instance roster, manual approvals, shared workspace, reports and missing CLI recovery passed");
}

async function main() {
  const browser = await chromium.launch({executablePath: process.env.CHROME_BIN});
  try {
    for (const en of [false, true]) await check(browser, en);
  } finally {
    await browser.close();
  }
}
main().catch(error => {console.error(error); process.exitCode = 1;})
  .finally(() => fs.rmSync(root, {recursive: true, force: true}));
