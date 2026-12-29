// Four Codex instances in a shared project. Only the model clients are fixtures.
// All assignments, confirmations and reports pass through the Turnraft CLI.
"use strict";
const assert = require("node:assert/strict");
const { execFile, execFileSync } = require("node:child_process");
const exec = require("node:util").promisify(execFile);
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
  const addressed = "📦 qa+returns@example.org \n" + request;
  const tasks = en
    ? ["Fix duplicate deductions.", "Check the deduction order.", "Verify partial refunds."]
    : ["修复优惠券重复抵扣。", "复核优惠券与会员折扣的顺序。", "验证部分退款的计算。"];
  const revised = text("验证部分退款的计算，重点核对优惠券与会员折扣的顺序。", "Verify partial refunds, focusing on coupon and member discount order.");
  const guestTask = text("核对返券次数 <只读>。", "Check coupon counts <read-only>.");
  const reports = en
    ? ["Updated checkout. Retrying now applies the coupon only once.", "Verified the member discount applies before the coupon.", "All three refund cases passed, including a partial refund."]
    : ["已更新结算逻辑。重试时只抵扣一次优惠券。", "已核对抵扣顺序，先计算会员折扣，再抵扣优惠券。", "全额退款、部分退款和重复退款三项测试都通过了。"];
  const answer = text("优惠券现在只抵扣一次，折扣顺序正确。三项退款测试均通过。", "The coupon applies once, after the member discount. All three refund tests passed.");
  const log = join(home, "turns");
  const invite = {
    protocol: "turnraft/v1", type: "invite", agent: "claude",
    role: text("退款审计", "Refund audit"),
    task: text("核对退款重试时优惠券的返还次数，列出尚未覆盖的情况。", "Check how many times a coupon is restored on refund retries and identify missing cases."),
  };
  const result = text("重试只返还一次。建议补充并发退款测试。", "The coupon was restored once. Add a concurrent refund test.");
  const summary = text("退款重试没有重复返券。需要我安排一次并发测试吗？", "Refund retries didn’t duplicate the coupon. Should I arrange a concurrency test?");
  const audit = "<b>审计</b> · Remboursement ✓";
  const prefix = text("📋 内部复核笔记\r\n", "📋 Internal notes\r\n");
  const excerpt = text("部分退款时先计算会员折扣，再分摊优惠券。\r\n重试只返还一次。", "Apply the member discount before splitting the coupon.\r\nRetry restores it once.");
  const offsets = {start:[...prefix].length, end:[...prefix + excerpt].length};
  const help = {
    role: text("退款测试", "Refund testing"),
    task: text("请补测部分退款，确认会员折扣与优惠券的抵扣顺序。", "Check the discount order on a partial refund."),
  };
  const calls = () => fs.readFileSync(log, "utf8").trim().split("\n");
  fs.writeFileSync(join(bin, "codex"), '#!/bin/sh\nexec "$NODE" "$HOME/client.cjs" "$@"\n', {mode: 0o700});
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
    const help = ${JSON.stringify(help)};
    const ask = text => JSON.stringify({protocol:"turnraft/v1",type:"help",text,...help});
    const input = JSON.parse(fs.readFileSync(0, "utf8").trim().split("\\n").at(-1));
    fs.appendFileSync(process.env.HOME + "/turns", (input.to || input.lead) + "\\n");
    if (fs.existsSync(process.env.HOME + "/invite")) {
      const invite = ${JSON.stringify(invite)};
      const text = ${JSON.stringify(result)};
      if (fs.existsSync(process.env.HOME + "/reuse")) {
        if (input.to) {
          if ("reports" in input) process.exit(15);
          if (input.call === 1 && !process.argv.includes("workspace-write")) process.exit(16);
          if (input.call === 3 && !process.argv.includes("read-only")) process.exit(17);
          return console.log(reports[input.call - 1]);
        }
        const n = input.history.events.filter(e => e.type === "report").length;
        const order = ["+codex", "+claude", n ? "codex:sub1" : "@1"];
        require("node:assert/strict").deepEqual(input.history.events[0], {type:"user", text:${JSON.stringify(addressed)}});
        require("node:assert/strict").deepEqual(input.requested_route, order.slice(n));
        const decision = n === 3 ? {type:"reply",text:answer}
          : n === 2 ? {type:"delegate",to:order[n],task:tasks[n]}
          : {...invite,agent:order[n].slice(1),task:tasks[n]};
        return console.log(JSON.stringify({protocol:invite.protocol, ...decision}));
      }
      if (fs.existsSync(process.env.HOME + "/handoff")) {
        const audit = ${JSON.stringify(audit)};
        if (input.to === "codex:sub1") {
          const start = ${JSON.stringify(prefix + excerpt + "\nRestricted\n")};
          return console.log(start + "x".repeat(32768 - Buffer.byteLength(start)));
        }
        if (input.to === "codex:sub2") return console.log(ask(audit));
        if (input.to === "claude:sub3") {
          if (input.task !== ${JSON.stringify(guestTask)}) process.exit(12);
          require("node:assert/strict").deepEqual(input.reports, [
            {call:1,from:"codex:sub1",text:${JSON.stringify(excerpt)},excerpt:true},
            {call:2,from:"codex:sub2",text:audit}
          ]);
          return console.log(text);
        }
        const count = input.history.events.filter(e => e.type === "report").length;
        if (count === 3) return console.log(JSON.stringify({protocol:invite.protocol, type:"reply", text:"done"}));
        if (count === 2) require("node:assert/strict").deepEqual(input.help_request, {call:2,from:"codex:sub2",...help});
        return console.log(JSON.stringify(count < 2 ? {...invite, agent:"codex"} : {...invite, help_for:2, share_reports:[1,2]}));
      }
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
      if (input.call !== 3 && "reports" in input) process.exit(10);
      if (input.call === 3) {
        require("node:assert/strict").deepEqual(input.reports, [
          {call:2, from:"codex:3", text:reports[1]},
        ]);
        if (input.task !== ${JSON.stringify(revised)}) process.exit(11);
      }
      if (input.call === 1) fs.writeFileSync("checkout.txt", "fixed");
      else if (fs.readFileSync("checkout.txt", "utf8") !== "fixed") process.exit(2);
      console.log(input.call === 2 ? ask(reports[1]) : reports[input.call - 1]);
    } else {
      const received = input.history.events.filter(e => e.type === "report");
      if (JSON.stringify(input.requested_route) !== JSON.stringify(agents.slice(received.length+1))) process.exit(8);
      if (received.some((e, i) => e.from !== agents[i + 1] || e.text !== reports[i])) process.exit(3);
      const n = received.length;
      if (n === 3 && input.history.events.find(e => e.type === "delegate" && e.call === 3).task !== ${JSON.stringify(revised)}) process.exit(13);
      const decision = n === 3 ? {type: "reply", text: answer}
        : {type: "delegate", to: agents[n+1], task: tasks[n]};
      if (n === 1 || n === 2) decision.share_reports = [1];
      if (n === 2) {
        require("node:assert/strict").deepEqual(input.help_request, {call:2,from:"codex:3",...help});
        decision.help_for = 2;
      } else if ("help_request" in input) process.exit(14);
      console.log(JSON.stringify({protocol: "turnraft/v1", ...decision}));
    }
  `);
  const cliOptions = {
    cwd: project, timeout: 12000, encoding: "utf8",
    env: { HOME: home, PATH: bin + ":/usr/bin:/bin", NODE: process.execPath, TURNRAFT_CODEX_CHAT: "exec" },
  };
  const cli = (...args) => JSON.parse(execFileSync(binary, ["teams", ...args], cliOptions));
  // Let the browser complete the click and poll progress while the member works.
  const runTurn = async (...args) =>
    JSON.parse((await exec(binary, ["teams", ...args], cliOptions)).stdout);
  const page = await browser.newPage({
    locale: en ? "en-US" : "zh-CN", colorScheme: "light", reducedMotion: "reduce",
    viewport: { width: 1200, height: 838 },
  });
  page.setDefaultTimeout(cliOptions.timeout + 3000);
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
      assert.equal(args.req.auto_invite, undefined);
      if (mode === "create") assert.deepEqual(args.req.route, agents.slice(1));
      if (mode === "solo") assert.deepEqual(args.req.route,
        fs.existsSync(join(home,"reuse")) ? ["+codex","+claude","@1"] :
        fs.existsSync(join(home,"handoff")) ? ["+codex","+codex","+claude"] : ["+claude"]);
      return runTurn("chat", id, task, ...route, ...(auto ? ["--auto"] : []));
    }
    if (action === "approve") {
      const flags = ["approve", id, "--version", version,
        ...(args.req.share_reports ? ["--share-reports", args.req.share_reports.map(item =>
          typeof item === "number" ? item : [item.call,item.start,item.end].join(":")).join(",")] : []),
        ...(args.req.invite ? ["--invite"] : []), ...(args.req.allow_write ? ["--allow-write"] : []),
        ...(args.req.write_once ? ["--write-once"] : [])];
      if (args.req.task_override === undefined) return runTurn(...flags);
      const proc = exec(binary, ["teams", ...flags, "--task-stdin"], cliOptions);
      proc.child.stdin.end(args.req.task_override);
      return proc.then(({stdout}) => JSON.parse(stdout));
    }
    if (action === "dismiss") return cli("dismiss", id, "--member", args.req.member, "--version", version);
    if (action === "cancel") return cli("cancel", id, "--version", version);
    if (action === "say") return runTurn("say", id, task, "--version", version, ...route, ...(auto ? ["--auto"] : []));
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
      await page.screenshot({path: join("target", key + "-" + lang + ".png"), animations:"disabled"});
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
  const noOverflow = async (sel) => assert(await page.locator(sel).evaluate(
    node => node.scrollWidth <= node.clientWidth + 1), sel + " overflowed");
  const attachments = page.locator(".team-reports[open]");
  const chooseReports = attachments.getByRole("checkbox");
  const taskEditor = page.locator(".team-task-editor[open]");
  const body = taskEditor.locator("textarea");
  const apply = taskEditor.locator(".primary");
  for (let i = 1; i <= 3; i++) {
    const call = page.locator('.team-call[data-call="' + i + '"]');
    const approve = call.locator("button.primary");
    await approve.waitFor();
    assert.equal(calls().length, i * 2 - 1);
    assert((await call.innerText()).includes(tasks[i-1]));
    assert((await call.locator(".team-call-scope").innerText()).includes(roles[i]));
    const attach = call.locator(".team-attachments button");
    if (i === 1) {
      assert.equal(await attach.count(), 0);
    } else {
      assert.match(await call.locator(".team-attachments small").innerText(), /#1/);
      await attach.click();
      assert.equal(await chooseReports.count(), i - 1);
      assert.equal(await attachments.locator("input:checked").count(), 0);
      assert.deepEqual(await attachments.locator(".team-report-body").allTextContents(), reports.slice(0,i-1));
      assert.equal(await attachments.locator(".team-reports-task").innerText(), tasks[i-1]);
      await chooseReports.first().check();
      if (i === 2) {
        // A suggestion plus an abandoned selection is not authorization.
        await page.keyboard.press("Escape");
        await attach.click();
        assert.equal(await chooseReports.first().isChecked(), false);
        await attachments.locator(".primary").click();
      } else {
        await chooseReports.first().uncheck();
        await chooseReports.last().check();
        await shot("team-reports");
        const firstPick = attachments.locator(".team-report-pick").first();
        const editExcerpt = page.locator(".team-excerpt[open]");
        await firstPick.click();
        await editExcerpt.locator("textarea").press("Shift+ArrowRight");
        await editExcerpt.locator("button.primary:enabled").waitFor();
        await page.keyboard.press("Escape");
        assert(!(await chooseReports.first().isChecked()));
        await firstPick.click();
        await editExcerpt.locator("textarea").evaluate((area, start) => {
          area.setSelectionRange(start, area.value.length);
        }, en ? "Updated checkout. ".length : "已更新结算逻辑。".length);
        await editExcerpt.locator(".primary").click();
        assert(await chooseReports.first().isChecked());
        assert.equal(await attachments.locator(".team-report-clipped").count(), 1);
        await shot("team-excerpt");
        await attachments.locator(".team-report-whole").first().click();
        assert(!(await chooseReports.first().isChecked()));
        assert.equal(await attachments.locator(".team-report-body").first().textContent(), reports[0]);
        await page.setViewportSize({width:820, height:540});
        await page.emulateMedia({colorScheme:"dark"});
        await noOverflow(".team-reports .desk-body");
        await noOverflow(".team-reports > .desk-group");
        await shot("team-reports-compact");
        await attachments.locator(".primary").click();
        assert.match(await attach.innerText(), /#2/);
        await call.locator(".team-edit-task").click();
        assert.equal(await body.inputValue(), tasks[2]);
        for (const invalid of ["   ", "🛶".repeat(2048) + "!"]) {
          await body.fill(invalid);
          assert(await apply.isDisabled());
          assert(await taskEditor.locator(".desk-error").innerText());
        }
        await taskEditor.locator(".team-path").click();
        assert.equal(await body.inputValue(), tasks[2]);
        await body.fill(revised);
        await noOverflow(".team-task-editor .desk-body");
        await noOverflow(".team-task-editor > .desk-group");
        assert(await taskEditor.locator(".desk-body").evaluate(n => n.scrollHeight <= n.clientHeight + 1));
        await shot("task-edit-compact");
        await page.keyboard.press("Escape");
        assert((await call.innerText()).includes(tasks[2]));
        await page.setViewportSize({width:1200, height:838});
        await page.emulateMedia({colorScheme:"light"});
        const request = page.locator('.team-call[data-call="2"] .team-help');
        await call.locator(".team-help-link").click();
        assert.equal(await request.locator(".team-help-role").textContent(), help.role);
        assert.equal(await request.locator(".team-help-task").textContent(), help.task);
        assert(await request.evaluate(n => n === document.activeElement));
        await noOverflow(".team-chat");
        if (process.env.GROUP_SCREENSHOTS) {
          await page.setViewportSize({width:1200, height:1110});
          await page.locator(".team-overview").evaluate(node => { node.parentNode.scrollTop = 0; });
          await shot("team-help");
          await page.setViewportSize({width:1200, height:838});
        }
        await request.locator(".team-help-link").press("Enter");
        assert(await call.locator("summary").evaluate(n => n === document.activeElement));
        assert.match(await attach.innerText(), /#2/);
        await page.locator('.team-call[data-call="2"] summary').click();
        await call.locator(".team-edit-task").click();
        await body.fill(revised);
        await shot("task-edit");
        await apply.click();
        assert((await call.innerText()).includes(revised));
        assert.match(await attach.innerText(), /#2/);
        await attach.click();
        assert.equal(await attachments.locator(".team-reports-task").textContent(), revised);
        assert(await chooseReports.last().isChecked());
        await chooseReports.first().check();
        await page.keyboard.press("Escape");
        assert(!(await attach.innerText()).includes("#1"));
        await page.setViewportSize({width:1200, height:838});
        await page.emulateMedia({colorScheme:"light"});
      }
    }
    assert.equal(calls().length, i * 2 - 1);
    await approve.click();
  }
  await page.locator(".team-answer").waitFor();
  assert.equal(await page.locator(".team-answer").innerText(), answer);
  const completed = cli("show", cli("list").jobs[0].id);
  assert.equal(completed.codex_error, undefined);
  assert.equal(completed.codex_origin, "copy");
  assert.deepEqual(completed.chat.events[0], {type:"user", text:request, route:agents.slice(1)});
  assert.deepEqual(completed.chat.report_requests, {"2":[1], "3":[1]});
  assert.deepEqual(completed.chat.shared_reports, {"3":[2]});
  assert.deepEqual(completed.chat.original_tasks, {"3": tasks[2]});
  assert.deepEqual(completed.chat.help_requests, {"2":help});
  assert.deepEqual(completed.chat.help_for, {"3":2});
  const history = page.locator('.team-call[data-call="3"]');
  await history.locator("summary").click();
  await history.locator(".team-task-compare").click();
  assert.equal(await body.count(), 0);
  assert.deepEqual(await taskEditor.locator(".team-task-copy").allTextContents(), [tasks[2], revised]);
  await shot("task-compare");
  await page.keyboard.press("Escape");
  await history.locator(".team-attachments button").click();
  assert.equal(await chooseReports.count(), 0);
  assert.deepEqual(await attachments.locator(".team-report-body").allTextContents(), [reports[1]]);
  await page.keyboard.press("Escape");
  await history.locator("summary").click();
  console.log(lang, "report suggestions, explicit choice, cancellation, isolated handoff and receipt passed");
  assert((await page.locator(".team-route-turn").innerText()).includes("3/3"));
  assert(!(await strip.isVisible()));
  assert.deepEqual(calls(), ["codex", "codex:2", "codex", "codex:3", "codex", "codex:4", "codex"]);
  assert.deepEqual(await page.locator(".team-call-preview").allInnerTexts(), reports);
  await page.locator(".team-overview").evaluate(node => { node.parentNode.scrollTop = 0; });
  await shot("group-chat");
  await auto.check();
  await page.locator('.team-call[data-call="2"] summary').click();
  await page.locator(".team-help .member-quote").click();
  assert(!(await auto.isChecked()));
  assert((await page.locator(".team-input").inputValue()).includes(help.task));
  await page.fill(".team-input", "");
  await page.locator('.team-call[data-call="2"] summary').click();
  await auto.check();
  await page.click(".team-request-draft");
  await choose.locator('[data-member="codex:2"]').click();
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
  assert(await pending.locator('input[value="read"]').isChecked());
  assert.equal(await pending.getByRole("radio").count(), 3);
  assert((await pending.innerText()).includes(invite.role));
  assert((await pending.innerText()).includes(invite.task));
  assert.equal(calls().length, 9);
  await page.locator(".team-overview").evaluate(node => { node.parentNode.scrollTop = 0; });
  await shot("guest-invite");
  if (en) await pending.locator('input[value="chat"]').check();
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
  assert.equal(await pending.getByRole("radio").count(), en ? 0 : 2);
  if (!en) assert(await pending.locator('input[value="read"]').isChecked());
  assert.equal(calls().length, 12);
  await pending.locator(".primary").click();
  await page.locator(".team-answer").nth(1).waitFor();
  assert.equal(calls().length, 14);
  await guests.locator(".team-dismiss").click();
  await page.locator("dialog[open] button.primary").click();
  await guests.waitFor({state:"hidden"});
  // Refresh can remove the old chat before restoring the saved reports.
  await page.locator(".team-call-preview").nth(1).waitFor({state:"attached"});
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
  // Verify guest approval separately from granting write access, at minimum window size.
  fs.writeFileSync(join(home,"handoff"), "");
  await page.getByRole("button", {name:text("新对话","New chat"), exact:true}).click();
  await box.fill(draft);
  await pick.click();
  for (const client of ["codex","codex","claude"])
    await choose.locator('[data-invite="'+client+'"]').click();
  await applyOrder.click();
  await page.click(".team-buttons .primary");
  for (const n of [1,2])
    await page.locator('.team-guest-pending[data-call="'+n+'"] button.primary').click();
  const third = page.locator('.team-guest-pending[data-call="3"]');
  await third.locator(".team-help-link").click();
  const helpSection = page.locator('.team-call[data-call="2"] .team-help');
  await noOverflow(".team-help");
  await noOverflow(".team-chat");
  assert(await third.locator(".team-call-state").evaluate(node => {
    const arrow = getComputedStyle(node, "::after");
    return getComputedStyle(node).whiteSpace === "nowrap" && parseFloat(arrow.width) > 0;
  }));
  await shot("team-help-compact");
  await helpSection.locator(".team-help-link").click();
  await third.locator(".team-edit-task").click();
  await body.fill(guestTask);
  await apply.click();
  await third.locator(".team-attachments button").click();
  assert.equal(await attachments.locator(".team-reports-task").textContent(), guestTask);
  assert.equal(await attachments.locator(".team-report-body b").count(), 0);
  assert.equal(await attachments.locator(".team-report-body").last().textContent(), audit);
  assert.equal(await attachments.locator("input:checked").count(), 0);
  await chooseReports.first().press("Space");
  assert(await attachments.locator(".primary").isEnabled());
  await chooseReports.last().check();
  assert(await attachments.locator(".primary").isDisabled());
  assert.match(await attachments.locator(".desk-error").innerText(), /32 KiB/);
  await noOverflow(".team-reports .desk-body");
  await chooseReports.first().uncheck();
  const pickClip = attachments.locator(".team-report-pick").first();
  const clip = page.locator(".team-excerpt[open]");
  const clipEditor = clip.locator("textarea");
  await pickClip.click();
  assert(await clipEditor.evaluate(node => node.readOnly));
  assert(await clip.locator(".primary").isDisabled());
  await clipEditor.evaluate((area, needle) => {
    const start = area.value.indexOf(needle);
    area.setSelectionRange(start, start + needle.length);
  }, excerpt.replaceAll("\r\n", "\n"));
  await noOverflow(".team-excerpt .desk-body");
  await clip.locator(".primary").click();
  assert(await chooseReports.first().isChecked());
  assert.equal(await attachments.locator(".team-report-body").first().textContent(), excerpt);
  assert(await attachments.locator(".primary").isEnabled());
  assert((await attachments.locator("[role=status]").innerText()).includes(String(Buffer.byteLength(excerpt + audit))));
  await attachments.locator(".primary").click();
  const editReports = third.locator(".team-attachments button");
  assert((await editReports.innerText()).includes(text("节选","excerpt")));
  await editReports.click();
  await pickClip.click();
  assert.equal(await clipEditor.evaluate(t => t.value.slice(t.selectionStart,t.selectionEnd)), excerpt.replaceAll("\r\n","\n"));
  await page.keyboard.press("Escape");
  await attachments.locator(".team-report-whole").first().click();
  await page.keyboard.press("Escape");
  assert(await pending.locator('input[value="read"]').isChecked());
  assert.equal(calls().length, 25);
  await pending.locator("button.primary").click();
  await page.locator(".team-answer").waitFor();
  const handoff = cli("show", cli("list").jobs[0].id);
  assert.equal(handoff.summary, "done");
  assert.equal(handoff.chat.guests["claude:sub3"].write, false);
  assert.deepEqual(handoff.chat.shared_reports, {"3":[1,2]});
  assert.deepEqual(handoff.chat.report_excerpts, {"3":{"1":offsets}});
  const recorded = page.locator('.team-call[data-call="3"]');
  await recorded.locator("summary").click();
  await recorded.locator(".team-attachments button").click();
  assert.equal(await chooseReports.count(), 0);
  assert.deepEqual(await attachments.locator(".team-report-body").allTextContents(), [excerpt, audit]);
  assert(!(await attachments.textContent()).includes("Restricted"));
  await page.keyboard.press("Escape");
  await recorded.locator("summary").click();
  assert.deepEqual(handoff.chat.original_tasks, {"3": invite.task});
  assert.deepEqual(handoff.chat.help_for, {"3":2});
  await page.click(".team-find-toggle");
  await page.locator(".team-find [role=combobox]").click();
  await page.getByRole("option", {name:text("成员求助","Help requests"), exact:true}).click();
  assert.equal(await page.locator(".team-find-row").count(), 1);
  await page.fill(".team-find input", help.role);
  await page.locator(".team-find-row").filter({hasText:help.role}).first().click();
  await helpSection.locator(".team-help-role mark").waitFor();
  await helpSection.locator(".member-quote").click();
  assert((await box.inputValue()).includes(help.task));
  assert(!(await box.inputValue()).includes(audit));
  assert.equal(await auto.count(), 0);
  assert.equal(handoff.chat.auto, false);
  assert.equal(calls().length, 27);
  assert.deepEqual(calls().slice(20), ["codex","codex:sub1","codex","codex:sub2","codex","claude:sub3","codex"]);
  console.log(lang, "guest report handoff, UTF-8 limit, literal text and independent write permission passed");

  // A later step can refer back to a specific invitation before a guest ID exists.
  fs.writeFileSync(join(home,"reuse"), "");
  await page.getByRole("button", {name:text("新对话","New chat"), exact:true}).click();
  await box.fill(request);
  await pick.click();
  const inviteCodex = choose.locator("[data-invite=codex]");
  const reuse = slots.first().locator(".team-route-reuse");
  await inviteCodex.click();
  await inviteCodex.click();
  await reuse.click();
  await slots.nth(1).locator(".team-route-reuse").click();
  assert(await reuse.isDisabled());
  assert(await slots.first().locator('[data-move="0"]').isDisabled());
  await slots.first().locator('[data-move="1"]').click();
  assert(await slots.nth(2).locator('[data-move="-1"]').isDisabled());
  await noOverflow(".team-recipients .desk-body");
  await applyOrder.click();
  assert.deepEqual(await box.evaluate(b => b.teamRoute), ["+codex","+codex","@2","@1"]);
  await strip.locator("button").click();
  for (const n of [3,2,1]) await slots.nth(n).locator('[data-move="0"]').click();
  await choose.locator("[data-invite=claude]").click();
  await reuse.press("Enter");
  await noOverflow(".team-recipients .desk-body");
  assert((await slots.last().innerText()).includes(text("第 1 步","step 1")));
  await page.setViewportSize({width:1100, height:780});
  await page.emulateMedia({colorScheme:"light"});
  await applyOrder.click();
  await strip.locator("button").click();
  await choose.locator(".desk-body").evaluate(node => { node.scrollTop = 0; });
  await shot("route-reuse");
  await applyOrder.click();
  assert.equal(await box.inputValue(), request);
  assert.deepEqual(await box.evaluate(b => b.teamRoute), ["+codex","+claude","@1"]);
  // Rebuild the same order inline. Only the chosen mention is removed,
  // leaving the address and the text after the caret intact for the real CLI.
  await strip.locator("button").click();
  for (let i = 0; i < 3; i++) await slots.last().locator('[data-move="0"]').click();
  await applyOrder.click();
  await box.fill(addressed);
  await box.evaluate(b => b.setSelectionRange(b.value.indexOf("\n"), b.value.indexOf("\n")));
  const order = ["+codex", "+claude", "@1"];
  for (const [i, token] of ["@+codex", "@+claude", "@#1"].entries()) {
    await box.pressSequentially(token);
    const option = page.locator('.team-mentions:not([hidden]) [role=option][data-id="' + order[i] + '"]');
    await option.waitFor();
    if (i === 1) await option.click();
    else await box.press("Enter");
    assert.equal(await box.inputValue(), addressed);
    assert.deepEqual(await box.evaluate(b => b.teamRoute), order.slice(0, i + 1));
    assert.equal(await strip.locator(".team-route-summary > span").count(), i + 1);
  }
  assert.equal(calls().length, 27);
  await page.click(".team-buttons .primary");
  for (const n of [1,2,3]) {
    const approve = page.locator('.team-call[data-call="'+n+'"] button.primary');
    await approve.waitFor();
    assert.equal(calls().length, 26 + 2*n);
    assert(await pending.locator('input[value="read"]').isChecked());
    if (n === 1) await pending.locator('input[value="once"]').check();
    await approve.click();
  }
  await page.locator(".team-answer").waitFor();
  const reused = cli("show", cli("list").jobs[0].id);
  assert.deepEqual(reused.chat.write_once,[1]);
  assert.equal(reused.chat.guests["codex:sub1"].write,false);
  const firstScope = await page.locator('.team-call[data-call="1"] .team-call-scope').innerText();
  const lastScope = await page.locator('.team-call[data-call="3"] .team-call-scope').innerText();
  assert(firstScope.includes(text("仅本次可写","Write for this task")));
  assert(lastScope.includes(text("只读","Read only")));
  const progress = page.locator(".team-route-turn .team-route-summary");
  assert.match(await progress.innerText(), /3\/3/);
  assert((await progress.innerText()).includes(text("再请 Codex 子 Agent 1","Reassign to Codex subagent 1")));
  assert.deepEqual(calls().slice(27), ["codex","codex:sub1","codex","claude:sub2","codex","codex:sub1","codex"]);
  console.log(lang, "same-turn reuse, exact order after editing, approval and resolved history passed");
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
