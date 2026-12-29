// Local counter fixtures exercise the real CLI. Browser commands are limited
// to the chat list, the chat itself and explicit usage queries.
"use strict";
const assert = require("node:assert/strict");
const fs = require("node:fs");
const {join, resolve} = require("node:path");
const {tmpdir} = require("node:os");
const {execFileSync} = require("node:child_process");
const {chromium} = require("playwright-core");
const {openApp} = require("./browser_app.cjs");
const binary = resolve(process.argv[2] || "target/debug/turnraft");
const id = n => "10000000-0000-4000-8000-" + String(n).padStart(12, "0");

function fixture(home, en) {
  const workspace = "/work/bookstore";
  const stamp = "2026-05-01T00:00:00Z";
  const sessions = "sessions/2026/05/01/";
  const file = n => sessions + "rollout-sample-" + id(n) + ".jsonl";
  const codex = (n, input, read, output, model = "gpt-5.4") => {
    const path = join(home,".codex",file(n));
    fs.writeFileSync(path, [
      {type:"session_meta",payload:{id:id(n),cwd:workspace}},
      {type:"turn_context",payload:{model,turn_id:id(n)}},
      {type:"event_msg",timestamp:stamp,payload:{type:"token_count",info:{total_token_usage:{
        input_tokens:input,cached_input_tokens:read,output_tokens:output,
      }}}},
    ].map(x => JSON.stringify(x)).join("\n") + "\n");
    return path;
  };
  fs.mkdirSync(join(home,".codex",sessions),{recursive:true});
  const project = join(home,".claude/projects/demo");
  fs.mkdirSync(project,{recursive:true});
  const claude = join(project,id(2)+".jsonl");
  fs.writeFileSync(claude,JSON.stringify({
    type:"assistant",sessionId:id(2),cwd:workspace,timestamp:stamp,
    message:{id:"private-message",model:"claude-sonnet-4-6",content:"private-reply",
      usage:{input_tokens:13620,output_tokens:2010,cache_read_input_tokens:10800,cache_creation_input_tokens:580}},
  })+"\n");
  codex(0, 38000, 24000, 1820);
  codex(1, 10400, 3100, 650);
  codex(3, 6830, 5600, 440);
  codex(8, 990000, 0, 1); // An unrelated thread in the very same directory.
  const team = {id:id(14), name:en ? "Bookstore checkout" : "书店结算", workspace,
    lead:"codex",members:["claude","qoder-cli"],writers:[]};
  const task = en ? "Review refunds" : "核对退款逻辑";
  const events = [{type:"user", text:task}];
  for (const [i,to] of ["codex:sub1","claude","codex:sub1","qoder-cli"].entries()) {
    events.push({type:"delegate",call:i+1,to,task},{type:"report",call:i+1,from:to,text:"OK"});
  }
  for (let n=0;n<45;n++) events.push({type:"reply",text:"OK"},{type:"user",text:task});
  events.push({type:"reply",text:en ? "Reviewed." : "已核对。"});
  const job = {id:id(15), task, team, state:"done", version:"v1",current:"codex",
    created:1,summary:"OK",error:"",assignments:[],results:[],
    codex:{id:id(0),hash:"",events:0,native:file(0)},codex_origin:"native",
    chat:{auto:false,events,guests:{"codex:sub1":{role:task,write:false}},
      invites:{1:{agent:"codex",role:task}},codex_threads:{1:id(1),3:id(3)},
      claude_threads:{2:{id:id(2),write:false}}}};
  const dir = join(home,".turnraft/teams");
  fs.mkdirSync(dir,{recursive:true});
  fs.writeFileSync(join(dir,job.id+".run"),JSON.stringify(job));
  function query() {
    return JSON.parse(execFileSync(binary, ["teams","usage",job.id],
      {env:{HOME:home, PATH:join(home,"empty")},timeout:8000,encoding:"utf8"}));
  }
  return {job,query,update(){
    codex(3, 6800, 4500, 900, "unknown");
    fs.appendFileSync(claude, "{truncated");
  }};
}

async function check(browser, home, en) {
  const {job,query,update} = fixture(home,en);
  const page = await browser.newPage({locale:en ? "en-US" : "zh-CN",
    colorScheme:en ? "dark" : "light", viewport:{width:1100,height:738},reducedMotion:"reduce"});
  page.setDefaultTimeout(6000);
  const errors = [], requests = [];
  let fail = false, hold = false, finish;
  page.on("pageerror",e=>errors.push(e.message));
  await page.exposeFunction("bridge",(cmd,args)=>{
    if (cmd === "sessions") return {sessions:[],unreadable:0};
    if (cmd !== "desk_request" || args.req.op !== "teams") return {};
    const req = args.req;
    if (req.action === "list") return {teams:[job.team],clients:[],jobs:[
      {id:job.id,name:job.team.name,task:job.task,team:job.team.id,state:"done",chat:true},
    ]};
    if (req.action === "show") return req.version ? null : job;
    requests.push(req);
    assert.deepEqual(req,{op:"teams",action:"usage",id:job.id});
    if (fail) throw Error("private path");
    if (hold) return new Promise(resolve=>{finish=resolve;});
    return query();
  });
  await page.addInitScript(()=>{ window.__TAURI__ = {core:{invoke:window.bridge}}; });
  await openApp(page);
  await page.click("#view-teams");
  await page.click(".team-task");
  const input = page.locator(".team-input");
  await input.fill("draft");
  const toggle = page.locator(".team-usage-toggle");
  assert.equal(requests.length,0);
  const panel = page.locator(".team-usage[open]");
  const row = panel.locator('[data-agent="codex:sub1"]');
  const refresh = panel.locator("button.icon");
  const total = panel.locator(".team-usage-total");
  const shot = async name => {
    if (!process.env.GROUP_SCREENSHOTS) return;
    await page.mouse.move(2,2);
    await page.screenshot({path:join("target",name+(en ? "-en" : "-zh")+".png"),animations:"disabled"});
  };
  await toggle.click();
  await row.locator("summary").click();
  assert.match(await total.innerText(), /85,150/);
  assert.match(await total.innerText(), /4 \/ 5/);
  assert.equal(await panel.locator("details").count(),4);
  assert.match(await row.locator("summary").innerText(), /18,320/);
  assert.deepEqual(await row.locator("dd").allTextContents(),["8,530","1,090","8,700","0"]);
  assert.equal(await row.locator("button").count(),2);
  assert.doesNotMatch(await panel.innerText(), /private|990,001|bookstore/i);
  await shot("team-usage");
  await row.locator('[data-call="1"]').click();
  await page.waitForSelector('.team-call[data-call="1"][open] summary:focus');
  assert.equal(await input.inputValue(),"draft");
  await page.locator(".team-history-nav button").first().click();
  await row.locator('[data-call="3"]').waitFor();
  assert.equal(requests.length,2);
  await page.setViewportSize({width:820,height:540});
  update();
  await refresh.click();
  await panel.locator(".team-usage-scope strong").waitFor();
  assert.match(await panel.innerText(), /7,700/);
  assert.match(await total.innerText(), /3 \/ 5/);
  assert.ok(await row.evaluate(n=>n.open));
  assert.ok(await panel.evaluate(n=>[n,n.querySelector(".desk-body")].every(x=>x.scrollWidth<=x.clientWidth+1)));
  await shot("team-usage-small");
  fail = true;
  await refresh.click();
  await panel.locator(".desk-error").waitFor();
  assert.equal(await total.count(),0);
  assert.doesNotMatch(await panel.innerText(),/private/);
  fail = false;
  await refresh.click();
  await total.waitFor();
  await page.keyboard.press("Escape");
  await panel.waitFor({state:"hidden"});
  hold = true;
  await toggle.focus();
  await page.keyboard.press("Enter");
  await panel.locator('[aria-busy="true"]').waitFor({state:"attached"});
  await page.keyboard.press("Escape");
  assert.ok(finish);
  hold = false;
  await toggle.click();
  await total.waitFor();
  finish({threads:[],total:0,unpriced_tokens:0,cost_usd:null});
  await row.locator("summary").waitFor();
  assert.equal(requests.length,7);
  assert.equal(await input.inputValue(),"draft");
  assert.deepEqual(errors,[]);
  await page.close();
}

(async()=>{
  const dir = fs.realpathSync(fs.mkdtempSync(join(tmpdir(),"turnraft-team-usage-")));
  const browser = await chromium.launch({executablePath:process.env.CHROME_BIN});
  try {
    for (const lang of ["zh","en"]) await check(browser,join(dir,lang),lang==="en");
  } finally {
    await browser.close();
    fs.rmSync(dir,{recursive:true,force:true});
  }
})().catch(e=>{console.error(e);process.exitCode=1;});
