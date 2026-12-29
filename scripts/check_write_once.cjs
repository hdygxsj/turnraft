"use strict";

// Use a real group in a temporary workspace. Fake clients inspect the actual
// invocation permissions. The two Codex review screens use local fixtures.
const assert = require("node:assert/strict");
const {execFileSync} = require("node:child_process");
const fs = require("node:fs");
const {join, resolve} = require("node:path");
const {tmpdir} = require("node:os");
const {chromium} = require("playwright-core");
const {openApp} = require("./browser_app.cjs");
const binary = resolve(process.argv[2] || "target/debug/turnraft");

async function check(browser,home,lang) {
  const text = (cn,en) => lang === "zh" ? cn : en;
  const work = join(home,"bookstore"), bin = join(home,"bin");
  fs.mkdirSync(work,{recursive:true});
  fs.mkdirSync(bin);
  const first = text("请找一位同事检查退款重试。","Ask someone to check refund retries.");
  const task = text("让刚才的复核员补上这个用例。","Have the reviewer add that test.");
  const role = text("退款复核","Refund review");
  const review = text("核对重复回调时的返券次数。","Check how many coupons are restored on retry.");
  const report = text("只返还一次。还缺一个重复回调的测试用例。","One coupon was restored. The duplicate callback case needs a test.");
  const change = text("在退款测试中补充重复回调的用例。","Add a duplicate callback case to the refund tests.");
  const edited = text("只改退款测试，补一个重复回调用例。","Only edit the refund tests. Add one duplicate callback case.");
  const finished = text("已补充测试。","Test added.");
  const again = text("请复核新增用例。","Review the new test.");
  for (const name of ["claude","codex"])
    fs.writeFileSync(join(bin,name),'#!/bin/sh\nexec "$NODE" "$HOME/client.cjs" "$@"\n',{mode:0o700});
  fs.writeFileSync(join(home,"client.cjs"), `
    const fs=require("node:fs"), assert=require("node:assert/strict");
    const {review,role,report,change,finished,again,edited}=${JSON.stringify({review,role,report,change,finished,again,edited})};
    const input=JSON.parse(fs.readFileSync(0,"utf8").trim().split("\\n").at(-1));
    const log=value=>fs.appendFileSync(process.env.HOME+"/access",value+"\\n");
    if (input.to) {
      const access=process.argv[process.argv.indexOf("--sandbox")+1];
      log(access);
      assert.equal(input.to,"codex:sub1");
      assert.equal(access,input.call===2 ? "workspace-write" : "read-only");
      if (input.call===2) assert.equal(input.task,edited);
      return console.log([report,finished,"OK"][input.call-1]);
    }
    const events=input.history.events;
    if (input.members.length) assert.equal(input.members[0].write,false);
    if (events.at(-1).type==="report")
      return console.log(JSON.stringify({type:"reply",protocol:"turnraft/v1",text:events.at(-1).text}));
    const n=events.filter(e=>e.type==="report").length;
    const next=n===0 ? {type:"invite",agent:"codex",role,task:review}
      : {type:"delegate",to:"codex:sub1",task:n===1 ? change : again};
    console.log(JSON.stringify({...next,protocol:"turnraft/v1"}));
  `);
  const cli = (...args) => JSON.parse(execFileSync(binary,["teams",...args],{
    env:{HOME:home,PATH:bin+":/usr/bin:/bin",NODE:process.execPath,TURNRAFT_CODEX_CHAT:"exec"},
    cwd:work,stdio:"pipe",encoding:"utf8",timeout:12000,input:args.includes("--task-stdin") ? edited : undefined,
  }));
  const team = cli("create",text("书店结算","Bookstore checkout"),"--workspace",work,"--lead","claude");
  const job = cli("chat",team.id,first,"--auto-invite","codex");
  assert.equal(job.state,"done");
  assert.deepEqual(job.chat.auto_invited,[1]);
  const pending = cli("say",job.id,task,"--version",job.version);
  assert.equal(pending.state,"review");
  const thread = "e0000000-0000-4000-8000-000000000002";
  const attempts=[], errors=[];
  const page = await browser.newPage({locale:text("zh-CN","en-US"), reducedMotion:"reduce",
    viewport:{width:1120,height:836},colorScheme:text("light","dark")});
  page.setDefaultTimeout(7000);
  page.on("pageerror",e=>errors.push(e.message));
  let external=false, interrupted=false;
  await page.exposeFunction("bridge",(cmd,args)=>{
    if (cmd==="sessions") return {sessions:[],unreadable:0};
    if (cmd!=="desk_request" || args.req.op!=="teams") return {};
    const req = args.req;
    if (req.action==="list" || req.action==="show") {
      const data = req.action==="list" ? cli("list") : cli("show",job.id);
      if (req.action==="show" && external && data.chat.events.at(-1).call===2)
        data.desktop={recent_turns:1,recent_from:0,messages:[{type:"user",text:task}]};
      if (data.chat?.write_once) {
        data.chat.codex_threads={2:thread};
        data.chat.codex_permissions={2:true};
        if (interrupted) {
          data.state="interrupted";
          data.current="codex:sub1";
          data.chat.events.splice(data.chat.events.findIndex(e=>e.type==="delegate" && e.call===2)+1);
        }
      }
      return JSON.parse(JSON.stringify(data).replaceAll(work,"/work/bookstore"));
    }
    if (req.action==="member-history") return {
      thread_id:thread,member:"codex:sub1",call:2,turns:[],total:0,write:true,write_once:true,busy:interrupted,
    };
    if (req.action==="say") return cli("say",job.id,req.task,"--version",req.version);
    assert.equal(req.action,"approve");
    attempts.push(req);
    assert(req.invite && !req.allow_write);
    if (req.write_once && !req.confirm_destination)
      return {state:"destination_review",destination_review:{
        current:"https://new.example",previous:"https://old.example",token:"write-once-review",
      }};
    if (req.write_once) {
      assert.equal(req.confirm_destination,"write-once-review");
      assert.equal(req.task_override,edited);
    }
    return cli("approve",job.id,"--version",req.version,"--invite",
      ...req.write_once ? ["--write-once"] : [],...req.task_override ? ["--task-stdin"] : []);
  });
  await page.addInitScript(()=>{window.__TAURI__={core:{invoke:window.bridge}};});
  await openApp(page);
  await page.click("#view-teams");
  await page.click(".team-task");
  const approval=page.locator(".team-guest-review");
  const radio=value=>approval.locator('input[value="'+value+'"]');
  const grant=radio("once");
  const read=radio("read");
  const approve=approval.locator(".primary");
  const recent=page.locator(".team-delegation-review[open]");
  const destination=page.locator(".team-destination[open]");
  const scope=text("仅本次可写","Write for this task");
  const shot=async name=>{
    if (!process.env.GROUP_SCREENSHOTS) return;
    await page.mouse.move(3,3);
    await page.screenshot({path:join("target",name+"-"+lang+".png"),animations:"disabled"});
  };
  await read.waitFor();
  assert.equal(await approval.getByRole("radio").count(),2);
  assert(await read.isChecked());
  await read.press("ArrowRight");
  assert(await grant.isChecked());
  assert.equal(attempts.length,0);
  await page.click(".team-guest-pending .team-edit-task");
  await page.fill(".team-task-editor textarea",edited);
  await page.click(".team-task-editor .primary");
  assert(await read.isChecked());
  await grant.check();
  assert((await page.locator(".team-guest-pending .team-call-scope").innerText()).includes(scope));
  await page.locator("#workspace").evaluate(node=>node.scrollTop=0);
  await shot("write-once");
  external=true;
  await page.click("#reload");
  await read.waitFor();
  assert(await read.isChecked());
  await grant.check();
  await page.setViewportSize({width:820,height:540});
  await approve.scrollIntoViewIfNeeded();
  assert(await approval.evaluate(d=>d.scrollWidth<=d.clientWidth+1 &&
    [...d.querySelectorAll("label")].every(el=>el.getBoundingClientRect().right<=innerWidth)));
  await shot("write-once-compact");
  await approve.click();
  assert((await recent.innerText()).includes(scope));
  await recent.locator(".secondary").click();
  await page.waitForFunction(()=>document.querySelector('.team-access input[value="read"]')?.checked);
  assert.equal(attempts.length,0);
  for (const cancel of [true,false]) {
    await grant.check();
    await approve.click();
    await recent.locator(".primary").click();
    await destination.waitFor();
    assert((await destination.innerText()).includes(edited));
    assert.match(await destination.innerText(),/仅本次指派|this assignment only/);
    await destination.locator(cancel?".secondary":".primary").click();
    if (cancel) {
      await page.waitForFunction(()=>document.querySelector('.team-access input[value="read"]')?.checked);
      assert.equal(cli("show",job.id).state,"review");
    }
  }
  const history=page.locator('.team-call[data-call="2"]');
  await history.locator(".team-call-preview").waitFor({state:"attached"});
  assert((await history.locator("summary").innerText()).includes(scope));
  assert((await page.locator(".team-guests").innerText()).includes(text("只读","Read only")));
  assert.equal(await history.locator(".team-open-member").count(),0);
  if (!await history.evaluate(d=>d.open)) await history.locator("summary").click();
  await history.locator(".member-followups").click();
  await page.locator(".member-history .original-report").waitFor();
  assert.equal(await page.locator(".member-history .member-input").count(),0);
  assert((await page.locator(".member-history").innerText()).includes(finished));
  await page.keyboard.press("Escape");
  interrupted=true;
  await page.click("#reload");
  await history.locator(".member-followups").click();
  const panel=page.locator(".member-history");
  await panel.locator(".original-report").waitFor();
  assert((await panel.innerText()).includes(edited));
  assert.match(await panel.innerText(),/原指派中断|Assignment interrupted/);
  assert.match(await panel.innerText(),/无法确认已停止|could not be verified/);
  assert(!(await panel.innerText()).includes(finished));
  assert.equal(await panel.locator(".member-input").count(),0);
  await page.keyboard.press("Escape");
  interrupted=false;
  await page.click("#reload");
  await history.locator(".team-call-preview").waitFor({state:"attached"});
  await page.fill(".team-compose .team-input",again);
  await page.click(".team-compose .primary");
  await read.waitFor();
  assert(await read.isChecked());
  await approve.click();
  await page.locator(".team-answer").nth(2).waitFor();
  assert.equal(attempts.length,4);
  assert(!("write_once" in attempts.at(-1)));
  const saved=cli("show",job.id);
  assert.deepEqual(saved.chat.write_once,[2]);
  assert.equal(saved.chat.guests["codex:sub1"].write,false);
  await page.click(".team-assignments-toggle");
  const assignments=page.locator(".team-assignments[open]");
  await assignments.getByRole("combobox").click();
  await page.getByRole("option",{name:scope,exact:true}).click();
  assert.equal(await assignments.locator(".assignment-item").count(),1);
  assert.equal(await assignments.locator(".assignment-item").getAttribute("data-call"),"2");
  assert((await assignments.locator(".assignment-foot").innerText()).includes(scope));
  await assignments.locator(".assignment-thread").click();
  await page.locator(".member-history .original-report").waitFor();
  assert.equal(await page.locator(".member-history .member-input").count(),0);
  assert.deepEqual(fs.readFileSync(join(home,"access"),"utf8").trim().split("\n"),["read-only","workspace-write","read-only"]);
  assert.deepEqual(errors,[]);
  await page.close();
  console.log(lang,"automatic invite, single write, cancellation, history and read-only reassignment passed");
}

(async()=>{
  const root=fs.realpathSync(fs.mkdtempSync(join(tmpdir(),"turnraft-once-")));
  const browser=await chromium.launch({executablePath:process.env.CHROME_BIN});
  try {
    for (const lang of ["zh","en"]) await check(browser,join(root,lang),lang);
  } finally {
    await browser.close();
    fs.rmSync(root,{recursive:true,force:true});
  }
})().catch(error=>{console.error(error);process.exitCode=1;});
