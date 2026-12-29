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
  const request = text("请让 Codex 2 修复重复扣券，Codex 3 复核，Codex 4 验证退款，再汇总。", "Have Codex 2 fix duplicate coupons, Codex 3 review and Codex 4 test refunds. Summarize the results.");
  const tasks = en
    ? ["Fix duplicate deductions.", "Check the deduction order.", "Verify partial refunds."]
    : ["修复优惠券重复抵扣。", "复核优惠券与会员折扣的顺序。", "验证部分退款的计算。"];
  const reports = en
    ? ["Removed the duplicate coupon deduction on checkout retries.", "Verified the member discount applies before the coupon.", "All three refund cases passed, including a partial refund."]
    : ["已修复结算重试时重复抵扣优惠券的问题。", "已核对抵扣顺序，先计算会员折扣，再抵扣优惠券。", "全额退款、部分退款和重复退款三项测试都通过了。"];
  const answer = text("优惠券现在只抵扣一次，折扣顺序正确。三项退款测试均通过。", "The coupon applies once, after the member discount. All three refund tests passed.");
  const log = join(home, "turns");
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
    if (input.type === "delegate") {
      if (input.call === 1) fs.writeFileSync("checkout.txt", "fixed");
      else if (fs.readFileSync("checkout.txt", "utf8") !== "fixed") process.exit(2);
      console.log(reports[input.call - 1]);
    } else {
      const received = input.history.events.filter(e => e.type === "report");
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
    if (action === "save") {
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
        for (const c of data.clients) c.path = c.agent === "codex" ? "/bin/codex" : null;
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
      assert.equal(auto, false);
      return cli("chat", id, task);
    }
    if (action === "approve") return cli("approve", id, "--version", version);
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
  assert.deepEqual(calls(), ["codex", "codex:2", "codex", "codex:3", "codex", "codex:4", "codex"]);
  assert.deepEqual(await page.locator(".team-call-preview").allInnerTexts(), reports);
  await page.locator(".team-overview").evaluate(node => { node.parentNode.scrollTop = 0; });
  await shot("group-chat");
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
