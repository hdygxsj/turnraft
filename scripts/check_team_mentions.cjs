// Exercise the actual desktop composer and capture the outgoing bridge request.
// The group, its history and its private thread all live in this process.
"use strict";
const assert = require("node:assert/strict");
const {join} = require("node:path");
const {chromium} = require("playwright-core");
const {openApp} = require("./browser_app.cjs");

async function check(browser, lang) {
  const text = (zh, en) => lang === "zh" ? zh : en;
  const team = {
    id:"shop", name:text("书店结算","Bookstore checkout"), workspace:"/work/bookstore",
    lead:"codex", members:["codex:2","codex:3","qoder-cli"], writers:["codex:2"],
    roles:{"codex:2":text("API 实现","API integration"), "codex:3":text("回归测试","Regression tests")},
  };
  const clients = ["codex","claude","opencode","qoder-cli"].map(agent =>
    ({agent,path:agent === "qoder-cli" ? null : "/bin/" + agent}));
  const guest = "claude:sub1", role = text("退款复核","Refund review");
  const task = text("检查退款重试会不会重复返券。","Can refund retries return the same coupon twice?");
  const thread = "20000000-0000-4000-8000-000000000001";
  const job = {
    id:"checkout",team,task,state:"done",version:"v1",current:"codex",
    chat:{auto:false, guests:{[guest]:{role,write:false}}, invites:{1:{agent:"claude",role}},
      claude_threads:{1:{id:thread,write:false}}, events:[
        {type:"user",text:task},
        {type:"delegate",call:1,to:guest,task},
        {type:"report",call:1,from:guest,text:text("同一订单只返券一次。","A coupon is restored only once per order.")},
        {type:"reply",text:text("返券已按订单去重。还需要验证多次重试后的库存。",
          "Coupons are restored once per order. We still need to check stock after repeated retries.")},
      ]},
  };
  const wide = {width:1200,height:826}, small = {width:820,height:540};
  const page = await browser.newPage({locale:text("zh-CN","en-US"), viewport:wide,
    colorScheme:"light",reducedMotion:"reduce"});
  page.setDefaultTimeout(5000);
  const errors = [], sends = [];
  page.on("pageerror", e => errors.push(e.message));
  await page.exposeFunction("bridge", (cmd,args) => {
    if (cmd === "sessions") return {sessions:[],unreadable:0};
    if (cmd !== "desk_request" || args.req.op !== "teams") return {};
    const req = args.req;
    if (req.action === "list") return {teams:[team],clients,jobs:[
      {id:job.id,team:team.id,name:team.name,task,state:job.state,chat:true},
    ]};
    if (req.action === "show") return req.version ? null : job;
    if (req.action === "member-history") return {member:guest,call:1,thread_id:thread,
      write:false,member_version:"member-v1",turns:[],total:0};
    sends.push(req);
    if (req.action === "chat") {
      job.version = "v3";
      job.id = "new-chat";
      job.state = "done";
      job.chat = {auto:false,events:[{type:"user",text:req.task,route:req.route},{type:"reply",text:"OK"}]};
      return job;
    }
    if (req.action !== "say") throw Error("Unexpected team action " + req.action);
    job.version = "v2";
    job.state = "review";
    job.chat.events.push({type:"user",text:req.task,route:req.route},
      {type:"delegate",call:2,to:"codex:sub2",task:req.task});
    job.chat.invites[2] = {agent:"codex",role};
    return job;
  });
  await page.addInitScript(()=>{ window.__TAURI__ = {core:{invoke:window.bridge}}; });
  await openApp(page);
  await page.click("#view-teams");
  await page.click(".team-task");
  const box = page.locator(".team-chat .team-input");
  const strip = page.locator(".team-chat .team-route-strip");
  const auto = page.locator(".team-chat .team-buttons input[type=checkbox]");
  const menu = page.locator(".team-mentions:not([hidden])");
  const option = id => menu.locator('[role=option][data-id="'+id+'"]');
  const options = menu.locator("[role=option]");
  const ids = () => options.evaluateAll(rows => rows.map(row => row.dataset.id));
  const route = () => box.evaluate(el => el.teamRoute);
  const closed = () => menu.waitFor({state:"hidden"});
  const type = async value => {
    await box.pressSequentially(value);
    await menu.waitFor();
  };
  const screenshot = async name => {
    await page.mouse.move(2,2);
    await page.evaluate(()=>document.fonts.ready);
    await page.evaluate(()=>new Promise(resolve=>requestAnimationFrame(()=>requestAnimationFrame(resolve))));
    const bounds = await menu.evaluate(el => {
      const r = el.getBoundingClientRect();
      return {top:r.top,left:r.left,right:r.right,bottom:r.bottom,overflow:el.scrollWidth-el.clientWidth};
    });
    if (process.env.GROUP_SCREENSHOTS)
      await page.screenshot({path:join("target", name+"-"+lang+".png"),animations:"disabled"});
    const {width,height} = page.viewportSize();
    assert(bounds.top >= 0 && bounds.left >= 0 && bounds.right <= width+1 &&
      bounds.bottom <= height+1 && bounds.overflow <= 1, JSON.stringify(bounds));
    const composer = await box.boundingBox();
    assert(composer.y >= 0 && composer.y + composer.height <= height+1, JSON.stringify(composer));
  };

  // Pasting, IME confirmation, email addresses and code are ordinary text.
  await box.fill("");
  await box.pressSequentially("a@codex.test");
  await closed();
  await box.fill("");
  await box.pressSequentially("`@codex");
  await closed();
  await box.fill("");
  await box.evaluate(el => {
    el.setRangeText("@codex", 0, 0, "end");
    el.dispatchEvent(new InputEvent("input", {bubbles:true,inputType:"insertFromPaste",data:"@codex"}));
  });
  await closed();
  await box.fill("");
  await box.evaluate(el => {
    el.dispatchEvent(new CompositionEvent("compositionstart", {bubbles:true}));
    el.setRangeText("@co", 0, 0, "end");
    el.dispatchEvent(new InputEvent("input", {bubbles:true,data:"@co",inputType:"insertCompositionText",isComposing:true}));
    el.dispatchEvent(new KeyboardEvent("keydown", {bubbles:true,cancelable:true,key:"Enter",ctrlKey:true,isComposing:true}));
  });
  await closed();
  await box.evaluate(el => el.dispatchEvent(new CompositionEvent("compositionend",{bubbles:true,data:"@co"})));
  await menu.waitFor();
  await box.press("Escape");
  assert.equal(await box.inputValue(),"@co");
  assert.deepEqual(await route(),[]);
  assert.equal(sends.length,0);

  await box.fill("");
  await type("@co");
  for (const key of ["Control+Enter","Meta+Enter","Control+Shift+Enter","Control+Alt+Enter"]) {
    await box.press(key);
    assert.equal(sends.length,0,key);
    assert.equal(await box.inputValue(),"@co",key);
    assert.deepEqual(await route(),[],key);
  }
  await box.press("Escape");
  await closed();
  assert.equal(await box.inputValue(),"@co");
  await box.fill("");
  await type("@");
  await page.locator(".team-request-draft").focus();
  await closed();
  assert.deepEqual(await route(),[]);

  // A disabled match cannot be confirmed. A stale row clicked before the
  // next selectionchange event must not remove text or append a step.
  await box.fill("");
  await type("@qoder");
  assert.deepEqual(await ids(),["qoder-cli"]);
  await box.press("Enter");
  assert.deepEqual(await route(),[]);
  assert.equal(await box.inputValue(),"@qoder");
  await box.press("ArrowLeft");
  await closed();
  await box.fill("");
  await type("@co");
  await box.evaluate(el => {
    const row = document.querySelector('.team-mentions [data-id="codex:2"]');
    el.setSelectionRange(0,0);
    row.click();
  });
  await closed();
  assert.equal(await box.inputValue(),"@co");
  assert.deepEqual(await route(),[]);

  // Each new instance occupies one of the three remaining seats. Reuse
  // stays selectable until the per-message step limit is reached.
  await box.fill("");
  for (const client of ["co","cl","op"]) {
    await type("@+"+client);
    await box.press("Enter");
    await closed();
  }
  await type("@");
  assert.equal(await option("+codex").getAttribute("aria-disabled"),"true");
  assert.notEqual(await option("@1").getAttribute("aria-disabled"),"true");
  await box.press("Escape");
  await box.fill("");
  await strip.locator("button").click();
  const picker = page.locator(".team-recipients[open]");
  for (let i=0; i<3; i++) await picker.locator('[data-move="0"]').last().click();
  await picker.locator(".primary").click();
  assert.deepEqual(await route(),[]);

  // Complete in the middle of existing text, preserving the suffix and caret.
  const prefix = text("请","Please "), suffix = text("再核对退款重试后的库存。","double-check stock after a refund retry.");
  const body = prefix + suffix;
  await auto.check();
  await box.fill(body);
  await box.evaluate((el, pos)=>el.setSelectionRange(pos,pos),prefix.length);
  await type("@+co");
  assert.deepEqual(await ids(),["+codex"]);
  await box.press("Enter");
  await closed();
  assert.equal(await box.inputValue(),body);
  assert.deepEqual(await box.evaluate(el=>[el.selectionStart,el.selectionEnd]),[prefix.length,prefix.length]);
  assert.deepEqual(await route(),["+codex"]);
  assert(await auto.isDisabled() && !(await auto.isChecked()));
  assert.equal(await strip.locator(".team-route-summary span").count(),1);

  await box.press("End");
  await type(" @");
  const all = await ids();
  for (const id of ["codex:2","codex:3",guest,"+codex","@1"]) assert(all.includes(id),id);
  assert(!all.includes("codex"));
  assert.equal(await option("qoder-cli").getAttribute("aria-disabled"),"true");
  // Keyboard navigation skips the unavailable client and keeps the
  // highlighted choice discoverable while focus stays in the composer.
  for (const id of ["codex:3",guest,"@1"]) {
    await box.press("ArrowDown");
    assert.equal(await option(id).getAttribute("aria-selected"),"true");
    assert.equal(await box.getAttribute("aria-activedescendant"),await option(id).getAttribute("id"));
  }
  await screenshot("team-mention");
  await page.setViewportSize(small);
  await page.emulateMedia({colorScheme:"dark"});
  await screenshot("team-mention-small");

  // A detached popup must not outlive its composer. Returning to a draft
  // keeps literal text and the explicit route without reopening the menu.
  await page.click("#view-find");
  await closed();
  await page.click("#view-teams");
  await box.waitFor();
  await closed();
  assert.equal(await box.inputValue(),body+" @");
  assert.deepEqual(await route(),["+codex"]);
  await box.fill(body);
  await type("@api");
  assert.deepEqual(await ids(),["codex:2"]);
  await option("codex:2").click();
  await closed();
  assert.equal(await box.inputValue(),body);
  await type("@cla");
  assert.deepEqual(await ids(),[guest,"+claude"]);
  await box.press("ArrowDown");
  await box.press("ArrowUp");
  await box.press("Enter");
  await closed();
  assert.deepEqual(await route(),["+codex","codex:2",guest]);
  await type("@#1");
  assert.deepEqual(await ids(),["@1"]);
  await box.press("Enter");
  await closed();
  const expected = ["+codex","codex:2",guest,"@1"];
  assert.deepEqual(await route(),expected);
  await type("@");
  assert.equal(await options.count(),await menu.locator('[role=option][aria-disabled="true"]').count());
  await box.press("Enter");
  assert.deepEqual(await route(),expected);
  assert.equal(await box.inputValue(),body+"@");
  await box.press("Escape");
  await box.press("Backspace");
  assert.equal(await box.inputValue(),body);
  assert.equal(sends.length,0);
  await box.press("Control+Enter");
  await page.locator('.team-chat[data-version="v2"]').waitFor();
  assert.equal(sends.length,1);
  const sent = sends[0];
  assert.equal(sent.action,"say");
  assert.equal(sent.id,job.id);
  assert.equal(sent.version,"v1");
  assert.deepEqual(sent.route,expected);
  assert.equal(sent.auto,false);
  assert(!("auto_invite" in sent));
  assert.equal(sent.task,body);

  // Pending replacement instructions and private member chats are literal.
  await box.fill("");
  await box.pressSequentially("@co");
  await closed();
  assert.deepEqual(await route(),[]);
  await page.locator('.team-call[data-call="1"] summary').click();
  await page.locator(".member-followups").click();
  const direct = page.locator(".member-history[open] .member-input");
  await direct.pressSequentially("@co");
  await closed();
  assert.equal(await direct.inputValue(),"@co");
  assert.equal(sends.length,1);
  await direct.press("Escape");
  await page.locator(".member-history[open]").waitFor({state:"hidden"});

  // A new chat cannot see the prior run's guests or step references.
  await page.click(".team-side");
  const fresh = page.locator("#workspace .team-input");
  await fresh.fill(body);
  await fresh.pressSequentially("@");
  await menu.waitFor();
  assert.equal(await option(guest).count(),0);
  assert.equal(await option("@1").count(),0);
  await fresh.press("ArrowDown");
  await fresh.press("Enter");
  await closed();
  await page.click(".team-buttons .primary");
  await page.locator('.team-chat[data-version="v3"]').waitFor();
  assert.equal(sends.length,2);
  assert.equal(sends[1].action,"chat");
  assert.equal(sends[1].id,team.id);
  assert.deepEqual(sends[1].route,["codex:3"]);
  assert.equal(sends[1].task,body);
  assert.equal(sends[1].auto,false);
  assert(!("auto_invite" in sends[1]));
  assert.deepEqual(errors,[]);
  await page.close();
  console.log(lang,"team mention routing, literal input, grant reset, draft isolation and send payload passed");
}

(async()=>{
  const browser = await chromium.launch({executablePath:process.env.CHROME_BIN});
  try {
    for (const lang of ["zh","en"]) await check(browser,lang);
  } finally {
    await browser.close();
  }
})().catch(error=>{console.error(error);process.exitCode=1;});
