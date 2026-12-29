// The desktop passes a one-message limit into the real CLI. Only the
// installed clients and destination review are simulated in a disposable home.
"use strict";
const assert = require("node:assert/strict");
const fs = require("node:fs");
const {execFileSync} = require("node:child_process");
const {join, resolve} = require("node:path");
const {tmpdir} = require("node:os");
const {chromium} = require("playwright-core");
const {openApp} = require("./browser_app.cjs");
const binary = resolve(process.argv[2] || "target/debug/turnraft");

async function check(browser, home, lang) {
  const text = (zh,en) => lang === "zh" ? zh : en;
  const workspace = join(home, "bookstore");
  const bin = join(home, "bin");
  fs.mkdirSync(workspace, {recursive:true});
  fs.mkdirSync(bin);
  fs.mkdirSync(join(home, ".codex"));
  const task = text("请找人分别检查退款重试和优惠券叠加，汇总风险。", "Ask for separate reviews of refund retries and coupon stacking. Summarize the risks.");
  const checks = [
    [text("退款复核","Refunds"), text("核对退款重试的幂等性。","Check refund retries."), text("重复请求只返还一次优惠券。","A repeat request restores the coupon once.")],
    [text("折扣复核","Discounts"), text("检查会员折扣与优惠券的抵扣顺序。","Check discount order."), text("先计算会员折扣，再抵扣优惠券。","The member discount applies first.")],
  ];
  const answer = text("重试不会重复返券。建议再补一组折扣后部分退款的用例。", "Retries do not restore the coupon twice. Add a partial refund case after discounts.");
  for (const name of ["codex","claude","qodercli","opencode"])
    fs.writeFileSync(join(bin,name), '#!/bin/sh\nexec "$NODE" "$HOME/client.cjs" "$@"\n', {mode:0o700});
  fs.writeFileSync(join(home,"client.cjs"), `
    const fs = require("node:fs"), assert = require("node:assert/strict");
    // Only acknowledge the rollout Turnraft actually wrote in this fake home.
    if (process.argv[2] === "app-server") {
      return require("node:readline").createInterface({input:process.stdin}).on("line", line => {
        const {id,method,params} = JSON.parse(line);
        if (method === "initialize") return console.log(JSON.stringify({id,result:{}}));
        assert.equal(method,"thread/read");
        const key = params.threadId;
        assert(fs.readdirSync("sessions",{recursive:true}).some(path => path.endsWith(key + ".jsonl")));
        console.log(JSON.stringify({id,result:{thread:{id:key}}}));
      });
    }
    const {checks, answer} = ${JSON.stringify({checks, answer})};
    const input = JSON.parse(fs.readFileSync(0,"utf8").trim().split("\\n").at(-1));
    fs.appendFileSync(process.env.HOME+"/log", (input.to || input.lead) + "\\n");
    if (input.to) {
      assert(!input.auto_invite && !input.reports);
      assert(process.argv.includes(input.to.startsWith("claude:") ? "dontAsk" : "read-only"));
      return console.log(checks[input.call - 1][2]);
    }
    const n = input.history.events.filter(e => e.type === "report").length;
    const next = input.history.events.filter(e => e.type === "user").length > 1;
    if (!next) assert.deepEqual(input.auto_invite, [["codex","codex","claude"],["codex","codex"],["codex"]][n]);
    else assert(!("auto_invite" in input));
    const [role,task] = checks[n % 2];
    const result = n === 2 && !next ? {type:"reply",text:answer}
      : {type:"invite",agent:n ? "codex" : "claude",role,task};
    console.log(JSON.stringify({...result,protocol:"turnraft/v1"}));
  `);
  const env = {HOME:home, PATH:bin + ":/usr/bin:/bin", NODE:process.execPath, TURNRAFT_CODEX_CHAT:"exec"};
  const cli = (...args) => JSON.parse(execFileSync(binary, ["teams",...args],
    {cwd:workspace,env,timeout:12000,encoding:"utf8"}));
  cli("create", text("书店结算","Bookstore checkout"), "--workspace",workspace,"--lead","codex");
  const page = await browser.newPage({locale:text("zh-CN","en-US"), reducedMotion:"reduce",
    viewport:{width:1120,height:768},colorScheme:"light"});
  page.setDefaultTimeout(12000);
  const errors = [], attempts = [];
  page.on("pageerror",e=>errors.push(e.message));
  await page.exposeFunction("bridge", (cmd, args) => {
    if (cmd === "sessions") return {sessions:[], unreadable:0};
    if (cmd !== "desk_request" || args.req.op !== "teams") return {};
    const req = args.req, {action, id, version} = req;
    if (action === "list" || action === "show") {
      const data = action === "list" ? cli(action) : cli(action,id);
      return JSON.parse(JSON.stringify(data).replaceAll(workspace, "/work/bookstore"));
    }
    attempts.push(req);
    assert(!req.auto && !req.route);
    if (action === "chat")
      return cli(action,id,req.task,"--auto-invite",req.auto_invite.join(","));
    if (action === "say") {
      if (req.auto_invite) return {state:"destination_review",destination_review:{
        current:"https://target.example",previous:"https://old.example",token:"review",
      }};
      return cli(action,id,req.task,"--version",version);
    }
    throw Error("Unexpected action " + action);
  });
  await page.addInitScript(() => { window.__TAURI__ = {core:{invoke:window.bridge}}; });
  await openApp(page);
  await page.click("#view-teams");
  const pick = page.locator(".team-request-draft");
  const chooser = page.locator(".team-recipients[open]");
  const modes = chooser.locator(".team-invite-modes button");
  const submit = chooser.locator(".primary");
  const message = chooser.locator(".team-invite-message");
  const box = page.locator(".team-compose .team-input");
  const step = (id, delta = 1) => chooser.locator('[data-client="'+id+'"] [data-step="'+delta+'"]');
  const shot = async name => {
    if (!process.env.GROUP_SCREENSHOTS) return;
    await page.mouse.move(2,2);
    await page.screenshot({path:join("target",name+"-"+lang+".png"),animations:"disabled"});
  };
  await pick.click();
  await chooser.locator("[data-invite=codex]").click();
  assert(await modes.last().isDisabled());
  await chooser.locator('[data-move="0"]').click();
  await modes.last().click();
  assert(await submit.isDisabled());
  await step("codex").press("Enter");
  assert(await submit.isDisabled());
  await message.fill("🛶".repeat(8192) + "!");
  assert(await submit.isDisabled());
  assert.match(await chooser.locator(".desk-error").innerText(), /32 KiB/);
  await message.fill(task);
  assert(await submit.isEnabled());
  await modes.first().click();
  assert.equal(await chooser.locator(".team-invite-warning").count(),0);
  await modes.last().click();
  assert(await submit.isDisabled());
  await page.keyboard.press("Escape");
  assert.equal(await box.inputValue(),task);
  assert.equal(attempts.length,0);
  await pick.click();
  await modes.last().click();
  for (const client of ["codex","claude","codex","opencode"]) await step(client).click();
  assert.equal(await chooser.locator('[data-step="1"]:enabled').count(),0);
  await step("opencode",-1).click();
  assert(await step("opencode",-1).isDisabled());
  await shot("auto-invite");
  await page.setViewportSize({width:820,height:540});
  await page.emulateMedia({colorScheme:"dark"});
  await shot("auto-invite-compact");
  assert(await chooser.evaluate(d => d.scrollWidth <= d.clientWidth+1 &&
    d.querySelector(".desk-body").scrollWidth <= d.querySelector(".desk-body").clientWidth+1 &&
    d.querySelector(".team-invite-warning").getBoundingClientRect().bottom <= d.querySelector(".primary").getBoundingClientRect().top &&
    d.getBoundingClientRect().bottom <= innerHeight));
  await submit.click();
  await page.locator(".team-answer").waitFor();
  assert.equal(attempts.length,1);
  assert.equal(attempts[0].task,task);
  assert.deepEqual(attempts[0].auto_invite,["codex","codex","claude"]);
  const job = cli("show",cli("list").jobs[0].id);
  assert(job.codex?.id && !job.codex_error);
  assert.deepEqual(job.chat.auto_invited,[1,2]);
  assert.equal(await page.locator(".team-call summary").filter({hasText:text("自动邀请","auto-invites")}).count(),2);
  assert.equal(await page.locator(".team-guest-pending").count(),0);
  await page.setViewportSize({width:1120,height:848});
  await page.emulateMedia({colorScheme:"light"});
  await page.locator("#workspace").evaluate(node => {node.scrollTop = 0;});
  await shot("auto-invite-result");
  await box.fill(text("再找一位独立复核。","Ask for another review."));
  await pick.click();
  await modes.last().click();
  await step("codex").click();
  await step("codex").click();
  assert(await step("claude").isDisabled());
  await submit.click();
  const destination = page.locator(".team-destination[open]");
  assert.match(await destination.locator(".team-route-summary").innerText(), /Codex × 2/);
  await destination.locator(".secondary").click();
  await page.locator(".team-compose .primary").click();
  await page.locator(".team-guest-pending").waitFor();
  assert.equal(attempts.length,3);
  assert.deepEqual(attempts[1].auto_invite,["codex","codex"]);
  assert.equal(attempts[1].task,attempts[2].task);
  assert(!("auto_invite" in attempts[2]));
  assert.deepEqual(fs.readFileSync(join(home,"log"),"utf8").trim().split("\n"),
    ["codex","claude:sub1","codex","codex:sub2","codex","codex"]);
  assert.deepEqual(errors,[]);
  await page.close();
  console.log(lang,"read-only limits, draft, ordered-mode conflict, mixed clients, history and destination cancellation passed");
}

(async () => {
  const dir = fs.realpathSync(fs.mkdtempSync(join(tmpdir(),"turnraft-auto-invite-")));
  const browser = await chromium.launch({executablePath:process.env.CHROME_BIN});
  try {
    for (const lang of ["zh","en"]) await check(browser,join(dir,lang),lang);
  } finally {
    await browser.close();
    fs.rmSync(dir,{recursive:true,force:true});
  }
})().catch(e=>{console.error(e);process.exitCode = 1;});
