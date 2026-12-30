// Real CLI and group history, disposable clients. A file barrier keeps the
// first reviewer busy until the UI has shown both of the other reports.
"use strict";
const assert = require("node:assert/strict");
const {execFile} = require("node:child_process");
const fs = require("node:fs");
const {join,resolve} = require("node:path");
const {tmpdir} = require("node:os");
const {chromium} = require("playwright-core");
const {openApp} = require("./browser_app.cjs");
const binary = resolve(process.argv[2] || "target/debug/turnraft");

function client() {
  const fs = require("node:fs"), assert = require("node:assert/strict");
  const home = process.env.HOME;
  const {rows,answer} = JSON.parse(fs.readFileSync(home + "/fixture"));
  const source = fs.readFileSync(0,"utf8").trim();
  const input = JSON.parse(source.split("\n").at(-1));
  const send = obj => console.log(JSON.stringify({protocol:"turnraft/v1", ...obj}));
  assert(process.argv.includes("read-only") || process.argv.includes("dontAsk"));
  if (input.to) {
    const index = (input.call-1)%3;
    assert.equal(input.task,rows[index][1]);
    fs.appendFileSync(home+"/workers", input.call+"\n");
    if (input.call === 1) {
      const deadline = Date.now()+16000;
      const wait = new Int32Array(new SharedArrayBuffer(4));
      while (!fs.existsSync(home+"/release") && Date.now()<deadline) Atomics.wait(wait,0,0,30);
      assert(fs.existsSync(home+"/release"));
    }
    if (input.call === 4 || input.call === 6) process.exit(1);
    return console.log(rows[index][2]);
  }
  if (source.startsWith("TURNRAFT SUMMARY")) {
    assert.deepEqual(input.unreported_assignments.map(item=>item.call),[4,6]);
    assert.equal(input.reports.length,1);
    return console.log(input.reports[0].result);
  }
  if (input.choose_from) {
    assert(!input.parallel && input.members.every(member=>!member.write));
    assert.deepEqual(input.choose_from,["codex","claude:2","+codex","+codex","+claude"]);
    assert.equal(input.max_reviewers,2);
    assert.equal(input.max_invitations,2);
    return send({type:"parallel",assignments:[
      {to:"+claude",role:rows[0][0],task:rows[0][1]},
      {to:"codex",task:rows[1][1]},
    ]});
  }
  if (input.parallel) {
    assert(input.members.every(member=>!member.write));
    return send({type:"parallel",assignments:input.parallel.map((to,i) =>
      ({to, ...(to.startsWith("+") ? {role:rows[i][0]} : {}), task:rows[i][1]}))});
  }
  assert.equal(input.remaining,0);
  const reports = input.history.events.filter(e=>e.type==="report");
  if (reports.at(-1).call === 8) {
    assert.deepEqual(reports.slice(-2).map(e=>e.text),rows.slice(0,2).map(r=>r[2]));
    return send({type:"reply",text:rows[0][2]+" "+rows[1][2]});
  }
  assert.deepEqual(reports.map(e=>e.text),rows.map(r=>r[2]));
  send({type:"reply",text:answer});
}

async function check(browser,home,lang) {
  const text = (zh,en) => lang==="zh" ? zh : en;
  const work = join(home,"bookstore"), bin=join(home,"bin");
  fs.mkdirSync(work,{recursive:true});
  fs.mkdirSync(bin);
  const task=text("分别检查退款重试、优惠叠加和库存回补，再告诉我哪里还缺测试。",
    "Review refund retries, coupon stacking and restocking. Which tests are missing?");
  const rows = [
    [text("退款","Refunds"), text("核对重试请求是否重复退款。","Check whether a retry refunds twice."),text("重复回调命中同一退款单，只退一次。","Retries reuse the original refund ID.")],
    [text("优惠券","Coupons"),text("检查会员折扣和优惠券的抵扣顺序。","Check how discounts stack."),text("先打会员折扣，再抵扣优惠券。","The member discount applies first.")],
    [text("库存","Inventory"),text("检查部分退款后的库存变动。","Check stock after a partial refund."),text("只回补退货数量，缺少并发退货测试。","Only returned items are restocked. Concurrent returns need a test.")],
  ];
  const answer=text("退款和优惠计算符合预期。建议补一条用例，验证两次同时退货不会重复回补库存。","Refunds and discounts look correct. Test simultaneous returns to guard against duplicate restocking.");
  fs.writeFileSync(join(home,"fixture"),JSON.stringify({rows,answer}));
  fs.writeFileSync(join(home,"client.cjs"),"("+client.toString()+")();");
  for (const exe of ["claude","codex","qodercli","opencode"])
    fs.writeFileSync(join(bin,exe),'#!/bin/sh\nexec "$NODE" "$HOME/client.cjs" "$@"\n',{mode:0o700});
  function cli(...args) {
    return new Promise((yes,no) => {
      execFile(binary,["teams",...args],{cwd:work,timeout:24000,env:{
        HOME:home, PATH:bin+":/usr/bin:/bin",NODE:process.execPath,TURNRAFT_CODEX_CHAT:"exec",
      }},(err,out,stderr)=>{
        if (err && !out) return no(Error(stderr.slice(-300)));
        try {yes(JSON.parse(out.replaceAll(work,"/work/bookstore")));} catch(e){ no(e); }
      });
    });
  }
  await cli("create",text("书店结算","Bookstore checkout"),"--workspace",work,"--lead","claude",
    "--members","codex,claude:2","--write","claude,codex","--role","codex="+rows[0][0],"--role","claude:2="+text("测试","Testing"));
  const page = await browser.newPage({locale:text("zh-CN","en-US"),reducedMotion:"reduce",
    viewport:{width:1120,height:836},colorScheme:text("light","dark")});
  page.setDefaultTimeout(13000);
  const errors=[], attempts=[];
  page.on("pageerror",err=>errors.push(err.message));
  await page.exposeFunction("bridge",async (cmd,args)=>{
    if (cmd==="sessions") return {sessions:[],unreadable:0};
    if (cmd!=="desk_request" || args.req.op!=="teams") return {};
    const req=args.req, {action,id,version}=req;
    if (action==="list") return cli(action);
    if (action==="show") return cli(action,id);
    attempts.push(req);
    if (action==="summarize") return cli(action,id,"--version",version,"--skip-call",req.skip_calls.join(","));
    assert(!req.route && !req.auto && !req.auto_invite);
    if (action==="say" && !req.confirm_destination) return {state:"destination_review",destination_review:{
      current:"https://new.example",previous:"https://old.example",token:"parallel-test",
    }};
    if (action==="say") assert.equal(req.confirm_destination,"parallel-test");
    const flags = req.choose_from
      ? ["--choose-from",req.choose_from.join(","),"--max-reviewers",String(req.max_reviewers)]
      : ["--parallel",req.parallel.join(",")];
    return cli(action,id,req.task,...flags,...action==="say"?["--version",version]:[]);
  });
  await page.addInitScript(()=>{window.__TAURI__={core:{invoke:window.bridge}};});
  await openApp(page);
  await page.click("#view-teams");
  const pick=page.locator(".team-request-draft");
  const dialog=page.locator(".team-recipients[open]");
  const parallel=dialog.locator(".team-parallel-mode");
  const lead=dialog.locator(".team-lead-mode");
  const submit=dialog.locator(".primary");
  const member=id=>dialog.locator('[data-member="'+id+'"]');
  const add=id=>dialog.locator('[data-client="'+id+'"] [data-step="1"]');
  const shot=async name=>{
    if (!process.env.GROUP_SCREENSHOTS) return;
    await page.mouse.move(3,3);
    await page.screenshot({path:join("target",name+"-"+lang+".png"),animations:"disabled"});
  };
  const choose=async()=>{
    await pick.click();
    await parallel.click();
    assert(await submit.isDisabled());
    await member("codex").press("Enter");
    assert(await submit.isDisabled());
    await add("codex").click();
    await add("claude").click();
  };
  await pick.click();
  await dialog.locator("[data-invite=codex]").click();
  assert(await parallel.isDisabled());
  assert(await lead.isDisabled());
  await page.keyboard.press("Escape");
  await choose();
  await dialog.locator("textarea").fill(task);
  assert(await submit.isEnabled());
  await member("claude:2").click();
  assert(await add("claude").isDisabled());
  await member("claude:2").click();
  await shot("parallel");
  await page.keyboard.press("Escape");
  assert.equal(attempts.length,0);
  assert.equal(await page.locator(".team-compose textarea").inputValue(),task);
  await choose();
  await submit.click();
  const progress=page.locator(".team-parallel-progress");
  await progress.filter({hasText:"2 / 3"}).waitFor();
  assert((await page.locator(".team-roster").innerText()).includes(text("本轮只读","Read only this turn")));
  assert((await page.locator('.team-call[data-call="1"] summary').innerText()).includes(text("执行中","Running")));
  assert(!(await page.locator(".team-chat").innerText()).includes(text("已停止本轮","Turn stopped")));
  await shot("parallel-running");
  fs.writeFileSync(join(home,"release"),"");
  await page.locator(".team-answer").waitFor();
  assert((await page.locator(".team-roster").innerText()).includes(text("默认可写","Write by default")));
  assert.deepEqual(attempts[0].parallel,["codex","+codex","+claude"]);
  assert((await progress.innerText()).includes("3 / 3"));
  await page.setViewportSize({width:820,height:540});
  await pick.click();
  await parallel.click();
  await dialog.locator("textarea").fill(task);
  for (const id of ["codex","codex:sub1","claude:sub2"]) await member(id).click();
  assert(await dialog.evaluate(d=>d.scrollWidth<=d.clientWidth+1 && d.querySelector(".primary").getBoundingClientRect().bottom<=innerHeight));
  await shot("parallel-compact");
  await submit.click();
  const destination=page.locator(".team-destination[open]");
  await destination.waitFor();
  assert((await destination.locator(".team-route-summary").innerText()).includes(text("并行复核","Parallel review")));
  await destination.locator(".primary").click();
  await page.locator(".team-summary-recovery button").click();
  const summary=page.locator(".team-summary-review[open]");
  assert.equal(await summary.locator(".team-unreported").count(),2);
  assert.match(await summary.locator(".primary").innerText(),/#4.*#6/);
  await summary.locator(".primary").click();
  await page.locator(".team-partial").waitFor();
  assert.deepEqual(attempts.at(-1).skip_calls,[4,6]);
  assert.match(await page.locator(".team-partial").innerText(),/#4.*#6/);
  await page.click(".team-assignments-toggle");
  const list=page.locator(".team-assignments[open]");
  await list.getByRole("combobox").click();
  await page.getByRole("option",{name:text("并行复核","Parallel review"),exact:true}).click();
  assert.equal(await list.locator(".assignment-item").count(),6);
  assert.equal(await list.locator('[data-state="failed"]').count(),2);
  assert.deepEqual(fs.readFileSync(join(home,"workers"),"utf8").trim().split("\n").sort(),["1","2","3","4","5","6"]);
  await page.keyboard.press("Escape");
  const cap=n=>dialog.locator('[data-maximum="'+n+'"]');
  const reviewTask=text("请按需找人并行核对退款重试和优惠叠加，汇总两边的结论。",
    "Choose reviewers for refund retries and coupon stacking, then compare their findings.");
  await pick.click();
  await lead.press("Enter");
  await dialog.locator("textarea").fill(reviewTask);
  assert(await submit.isDisabled());
  await member("codex").click();
  await cap(1).click();
  assert(await submit.isEnabled());
  await parallel.click();
  assert(await submit.isDisabled());
  await lead.click();
  assert.equal(await cap(4).getAttribute("aria-pressed"),"true");
  assert(await submit.isDisabled());
  assert.equal(await dialog.locator("textarea").inputValue(),reviewTask);
  await cap(2).press("Enter");
  await member("codex").click();
  await member("claude:2").press("Enter");
  await add("codex").click();
  await add("codex").click();
  assert(await add("codex").isDisabled());
  // Two open guest seats, three new alternatives across clients.
  await add("claude").click();
  assert(await submit.isEnabled());
  assert.match(await dialog.locator(".team-review-count").innerText(),/5.*2/);
  assert(await dialog.evaluate(d=>d.scrollWidth<=d.clientWidth+1 &&
    d.querySelector(".desk-body").scrollWidth <= d.querySelector(".desk-body").clientWidth+1 &&
    d.querySelector(".team-invite-warning").getBoundingClientRect().bottom <= d.querySelector(".primary").getBoundingClientRect().top &&
    d.querySelector(".team-review-count").getBoundingClientRect().right < d.querySelector(".secondary").getBoundingClientRect().left &&
    d.getBoundingClientRect().bottom <= innerHeight));
  await shot("lead-choice-compact");
  await page.setViewportSize({width:1120,height:872});
  await dialog.locator(".desk-body").evaluate(el=>el.scrollTop=0);
  await shot("lead-choice");
  await submit.click();
  await destination.waitFor();
  const details=destination.locator(".team-route-summary");
  assert.match(await details.innerText(),/Codex × 2/);
  assert((await details.innerText()).includes(text("最多 2 位","up to 2")));
  assert(!attempts.at(-1).parallel);
  await destination.locator(".primary").click();
  const picked = progress.filter({hasText:text("主 Agent 选人","Lead picks")});
  await picked.filter({hasText:"2 / 2"}).waitFor();
  await pick.waitFor();
  assert.equal(attempts.at(-1).max_reviewers,2);
  assert.deepEqual(attempts.at(-1).choose_from,["codex","claude:2","+codex","+codex","+claude"]);
  const final=await cli("show",attempts.at(-1).id);
  assert.equal(final.state,"done");
  assert.deepEqual(final.chat.lead_selected,[7,8]);
  assert.deepEqual(final.chat.events.filter(e=>e.type==="delegate").slice(-2).map(e=>e.to),["claude:sub3","codex"]);
  assert.deepEqual(fs.readFileSync(join(home,"workers"),"utf8").trim().split("\n").sort(),["1","2","3","4","5","6","7","8"]);
  await page.click(".team-assignments-toggle");
  await list.getByRole("combobox").click();
  await page.getByRole("option",{name:text("主 Agent 选人","Lead picks"),exact:true}).click();
  assert.equal(await list.locator(".assignment-item").count(),2);
  await page.keyboard.press("Escape");
  await pick.click();
  await lead.click();
  assert(await submit.isDisabled());
  assert.equal(await cap(4).getAttribute("aria-pressed"),"true");
  assert.equal(await dialog.locator('[data-member][aria-pressed=true]').count(),0);
  await dialog.locator("textarea").fill(reviewTask);
  await add("codex").click();
  await add("claude").click();
  assert(await add("codex").isDisabled());
  assert.match(await dialog.locator(".team-review-count").innerText(),/2.*1/);
  await submit.click();
  await destination.waitFor();
  assert((await details.innerText()).includes(text("最多 1 位","up to 1")));
  assert.equal(attempts.at(-1).max_reviewers,1);
  await destination.locator(".secondary").click();
  assert.equal(await page.locator(".team-compose textarea").inputValue(),reviewTask);
  await pick.click();
  await lead.click();
  assert(await submit.isDisabled());
  await page.keyboard.press("Escape");
  assert.deepEqual((await cli("show",final.id)).chat,final.chat);
  assert.deepEqual(errors,[]);
  await page.close();
  console.log(lang,"parallel selection, lead picks, candidate limits, draft isolation, live progress, destination, missing reports and summary passed");
}

(async()=>{
  const dir=fs.realpathSync(fs.mkdtempSync(join(tmpdir(),"turnraft-parallel-")));
  const browser=await chromium.launch({executablePath:process.env.CHROME_BIN});
  try {
    for (const lang of ["zh","en"]) await check(browser,join(dir,lang),lang);
  } finally {
    await browser.close();
    fs.rmSync(dir,{recursive:true,force:true});
  }
})().catch(e=>{console.error(e);process.exitCode=1;});
