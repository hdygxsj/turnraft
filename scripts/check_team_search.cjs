// Real local .run files and the CLI bridge. No agents are configured.
"use strict";
const assert = require("node:assert/strict");
const fs = require("node:fs");
const {join,resolve} = require("node:path");
const {tmpdir} = require("node:os");
const {execFileSync} = require("node:child_process");
const {chromium} = require("playwright-core");
const {openApp} = require("./browser_app.cjs");
const binary = resolve(process.argv[2] || "target/debug/turnraft");
const uuid = n => "a0000000-0000-4000-8000-" + String(n).padStart(12,"0");

async function check(browser, home, lang) {
  const text = (zh,en) => lang === "zh" ? zh : en;
  const dir = join(home,".turnraft","teams");
  fs.mkdirSync(dir,{recursive:true});
  const group = (id,name,lead) => ({
    id:uuid(id),name,workspace:"/work/bookstore",lead,members:["opencode"],writers:[],
  });
  const checkout = group(1,text("书店结算","Bookstore checkout"),"codex");
  const payments = group(2,text("支付服务","Payment service"),"claude");
  const retired = group(3,text("旧版订单","Legacy orders"),"codex");
  const save = (obj,ext="run") => fs.writeFileSync(join(dir,obj.id+"."+ext),JSON.stringify(obj));
  for (const team of [checkout,payments]) save(team,"team");
  function chat(n,team,title,member,task,report,reply) {
    const events = [{type:"user",text:title},{type:"delegate",call:1,to:member,task},
      {type:"report",call:1,from:member,text:report},{type:"reply",text:reply}];
    return {id:uuid(n),team,state:"done",current:team.lead,task:title,created:Date.UTC(2026,4,n,11),
      summary:reply,assignments:[],results:[],error:"",chat:{events,auto:false,
        ...(member.includes(":") ? {dismissed:[member],invites:{1:{agent:member.split(":")[0],role:task}}} : {})}};
  }
  const order = chat(8,checkout,text("检查优惠券的返还条件","Verify coupon eligibility"),"claude:sub1",
    text("核对结算时抵扣的优惠券。","Check the coupon applied at checkout."),
    text("全额退款后，原券回到账户。重复回调不会返还第二张。","A full refund restores the coupon only once."),
    text("验收通过。","All checks passed."));
  order.chat.help_requests = {1:{role:text("支付复核","Payments reviewer"),
    task:text("请核实部分退款时能否重复返券。","Check if partial refunds can return the same coupon twice.")}};
  for (let i=0;i<93;i++)
    order.chat.events.push({type:i%2?"reply":"user",text:text("边界用例 ","Boundary case ")+i});
  order.chat.events.push({type:"reply",text:"Clipping · "+"☀".repeat(60)});
  save(order);
  save(chat(7,payments,text("核对支付回调的幂等性","Check payment callback idempotency"),"opencode",
    text("重放一次支付通知。","Replay a payment notification."),
    text("两个请求使用同一个退款编号，只产生了一笔流水。","Both requests reused one refund ID and created a single ledger entry."),
    text("回调已去重。","Duplicate calls were ignored.")));
  save(chat(6,retired,text("核实跨月订单","Check month-end orders"),"codex:sub2",
    text("验证月末退款的到账日期。","Check the posting date for a month-end refund."),
    text("次月第一天到账。","Posted on the first day of the next month."),
    text("财务已确认。","Finance confirmed the date.")));
  const cli = (...args) => JSON.parse(execFileSync(binary,["teams",...args],
    {env:{HOME:home,PATH:join(home,"empty")},cwd:home,timeout:8000,encoding:"utf8"}));
  const page = await browser.newPage({locale:text("zh-CN","en-US"),timezoneId:"UTC",
    viewport:{width:1120,height:768},colorScheme:"light",reducedMotion:"reduce"});
  page.setDefaultTimeout(6800);
  const errors = [], requests = [];
  let resume;
  page.on("pageerror",e=>errors.push(e.message));
  await page.exposeFunction("bridge",(cmd,args)=>{
    if (cmd === "sessions") return {sessions:[],unreadable:0};
    if (cmd !== "desk_request" || args.req.op !== "teams") return {};
    const req = args.req;
    if (req.action === "list") return cli("list");
    if (req.action === "show") {
      const data = cli("show",req.id);
      data.desktop = {messages:[{type:"reply",text:"Native only",after:1}]};
      return data;
    }
    requests.push(req);
    assert.equal(req.action,"search");
    if (req.query === "hold") return new Promise(resolve=>{resume=resolve;});
    if (req.query === "error") throw Error("confidential path");
    return cli("search",req.query,"--limit",String(req.limit),"--offset",String(req.offset),
      "--kind",req.kind,...req.team ? ["--team",req.team] : [],...req.client ? ["--client",req.client] : []);
  });
  await page.addInitScript(()=>{window.__TAURI__={core:{invoke:window.bridge}};});
  await openApp(page);
  await page.click("#view-teams");
  const ref = text("退款","refund");
  const dialog = page.locator(".team-search[open]");
  const query = dialog.locator(".team-search-query");
  const rows = dialog.locator(".team-search-row");
  const submit = dialog.locator(".team-search-submit");
  const filters = dialog.locator(".desk-picker");
  const first = page.locator(".team-task").first();
  const open = () => page.click(".team-search-open");
  const back = () => page.click(".team-history-nav .team-path:first-child");
  const find = async term => {
    await query.fill(term);
    await query.press("Enter");
  };
  const choose = async (index,label) => {
    await filters.nth(index).click();
    await page.getByRole("option",{name:label,exact:true}).click();
    await rows.first().waitFor();
  };
  const shot = async file=>{
    await page.mouse.move(2,2);
    await page.evaluate(()=>document.fonts.ready);
    assert(await dialog.evaluate(d=>{
      const r = d.getBoundingClientRect();
      return r.left>=0 && r.top>=0 && r.bottom<=innerHeight+1 && r.right<=innerWidth+1 &&
        [...d.querySelectorAll(".desk-body,.team-search-results,.team-search-row")].every(n=>n.scrollWidth<=n.clientWidth+1);
    }));
    if (process.env.GROUP_SCREENSHOTS)
      await page.screenshot({path:join("target",file+"-"+lang+".png"),animations:"disabled"});
  };
  await first.click();
  const box = page.locator(".team-chat .team-input");
  await box.fill("Draft stays with the original chat");
  await open();
  assert.equal(requests.length,0);
  assert(await submit.isDisabled());
  await query.fill("x".repeat(129));
  assert(await submit.isDisabled());
  await find(ref);
  await rows.nth(3).waitFor();
  assert.equal(await rows.count(),4);
  assert((await rows.last().innerText()).includes(text("已删除","deleted")));
  await shot("team-search");
  await rows.filter({hasText:text("两个请求","Both requests")}).click();
  await page.locator(".team-report .reader-match").waitFor();
  assert.equal(await box.inputValue(),"");
  assert.equal(await page.locator(".team-task[aria-pressed=true] span").innerText(),
    text("核对支付回调的幂等性","Check payment callback idempotency"));
  await back();
  await rows.nth(3).waitFor();
  assert.equal(await query.inputValue(),ref);
  await choose(0,checkout.name);
  assert.equal(await rows.count(),2);
  await choose(1,"Claude Code");
  await choose(2,text("报告","Reports"));
  assert.equal(await rows.count(),1);
  assert.equal(requests.at(-1).team,checkout.id);
  assert.equal(requests.at(-1).client,"claude");
  assert.equal(requests.at(-1).kind,"reports");
  await query.focus();
  await query.press("ArrowDown");
  await page.keyboard.press("Enter");
  await page.locator(".team-report .reader-match").waitFor();
  assert.equal(await box.inputValue(),"Draft stays with the original chat");
  assert.equal(await page.locator(".team-report .reader-match").innerText(),ref);
  await back();
  await rows.first().waitFor();
  assert.equal(await rows.count(),1);
  await choose(2,text("求助","Help requests"));
  await rows.first().click();
  await page.locator(".team-help-task .reader-match").waitFor();
  await open();
  await find(ref);
  await rows.nth(3).click();
  await page.locator(".team-call .team-text .reader-match").waitFor();
  assert.equal(await box.count(),0);
  await page.setViewportSize({width:820,height:540});
  await page.emulateMedia({colorScheme:"dark"});
  await back();
  await rows.nth(3).waitFor();
  await shot("team-search-compact");
  await find("Clipping");
  await rows.first().waitFor();
  assert((await rows.first().innerText()).includes("☀…"));
  await find(text("边界用例","Boundary"));
  await rows.nth(29).waitFor();
  const next = dialog.locator(":scope > .desk-group:last-child button").last();
  await next.click();
  await rows.nth(29).waitFor();
  assert.equal(requests.at(-1).offset,30);
  const target = rows.nth(24);
  await target.scrollIntoViewIfNeeded();
  const original = await target.locator(".team-search-excerpt").textContent();
  await target.click();
  await page.locator(".team-text .reader-match").waitFor();
  assert.equal(await page.locator(".team-text:has(.reader-match)").textContent(),original);
  await back();
  await rows.nth(29).waitFor();
  assert.equal(requests.at(-1).offset,30);
  assert((await dialog.locator(".team-search-results").evaluate(el=>el.scrollTop))>0);
  await find("Native only");
  await dialog.getByText(text("没有找到匹配的记录","No matching entries")).waitFor();
  await find("error");
  await dialog.locator(".desk-error:not(:empty)").waitFor();
  assert(!(await dialog.innerText()).includes("confidential"));
  await find("hold");
  await find(ref);
  await rows.nth(3).waitFor();
  resume({total:0,unreadable:0,hits:[]});
  await page.waitForFunction(()=>!document.querySelector(".team-search-results[aria-busy]"));
  assert.equal(await rows.count(),4);
  // The old task remains in the result list but must not point at new text.
  order.chat.events[2].text = "Changed after search";
  save(order);
  await rows.filter({hasText:text("原券","restores")}).click();
  await dialog.locator(".desk-error:not(:empty)").waitFor();
  assert.equal(await page.locator(".team-chat .reader-match").count(),0);
  await page.keyboard.press("Escape");
  assert.equal(await box.inputValue(),"Draft stays with the original chat");
  assert.deepEqual(errors,[]);
  await page.close();
}

(async()=>{
  const dir = fs.realpathSync(fs.mkdtempSync(join(tmpdir(),"turnraft-team-search-")));
  const browser = await chromium.launch({executablePath:process.env.CHROME_BIN});
  try {
    for (const lang of ["zh","en"]) await check(browser,join(dir,lang),lang);
  } finally {
    await browser.close();
    fs.rmSync(dir,{recursive:true,force:true});
  }
})().catch(e=>{console.error(e);process.exitCode=1;});
