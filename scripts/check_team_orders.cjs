// A synthetic chat exercises both languages of the desktop editor. All order
// operations use the real CLI with disposable home and workspace directories.
"use strict";
const assert = require("node:assert/strict");
const fs = require("node:fs");
const {join,resolve} = require("node:path");
const {tmpdir} = require("node:os");
const {execFileSync} = require("node:child_process");
const {chromium} = require("playwright-core");
const {openApp} = require("./browser_app.cjs");
const binary = resolve(process.argv[2] || "target/debug/turnraft");

async function check(browser,home,lang) {
  const text = (zh,en) => lang === "zh" ? zh : en;
  const workspace = join(home,"bookstore"), bin = join(home,"bin");
  fs.mkdirSync(workspace,{recursive:true});
  fs.mkdirSync(bin);
  for (const cli of ["codex","claude","opencode","qodercli"])
    fs.writeFileSync(join(bin,cli),'#!/bin/sh\ntouch "$HOME/started"\nexit 1\n',{mode:0o700});
  const env = {HOME:home,PATH:bin+":/usr/bin:/bin"};
  const cli = (...args) => JSON.parse(execFileSync(binary,["teams",...args],
    {cwd:workspace,env,timeout:8000,encoding:"utf8",stdio:"pipe"}));
  const team = cli("create",text("书店结算","Bookstore checkout"),"--workspace",workspace,
    "--lead","codex","--members","codex:2","--write","codex:2");
  team.workspace = "/work/bookstore";
  const clients = ["codex","claude","qoder-cli","opencode"].map(agent=>({agent,path:"/bin/"+agent}));
  const task = text("核对退款重试逻辑","Check refund retries");
  const job = {id:"checkout",team,task,state:"done",version:"v1",current:"codex",
    chat:{auto:false,guests:{"claude:sub1":{role:task,write:true}},
      events:[{type:"user",text:task},{type:"reply",text:text("已核对。","Reviewed.")}]}};
  const wide = {width:1120,height:768}, small = {width:820,height:540};
  const page = await browser.newPage({locale:text("zh-CN","en-US"),colorScheme:"light",
    viewport:wide,reducedMotion:"reduce"});
  page.setDefaultTimeout(6000);
  const errors = [], requests = [];
  page.on("pageerror",err=>errors.push(err.message));
  await page.exposeFunction("bridge",(cmd,args)=>{
    if (cmd === "sessions") return {sessions:[],unreadable:0};
    if (cmd !== "desk_request" || args.req.op !== "teams") return {};
    const req = args.req;
    if (req.action === "list") return {teams:[team],clients,jobs:[
      {id:job.id,name:team.name,task,team:team.id,state:"done",chat:true},
    ]};
    if (req.action === "show") return req.version ? null : job;
    requests.push(req);
    assert.equal(req.id,team.id);
    assert.deepEqual(req.team,team);
    assert(["orders","save-order","remove-order"].includes(req.action));
    const extra = req.order ? ["--version",req.version] : [];
    if (req.action === "orders") return cli("orders",team.id);
    if (req.action === "remove-order") return cli("remove-order",team.id,req.order,...extra);
    return cli("save-order",team.id,req.name,"--route",req.route.join(","),
      ...req.order ? ["--order",req.order,...extra] : []);
  });
  await page.addInitScript(()=>{window.__TAURI__ = {core:{invoke:window.bridge}};});
  await openApp(page);
  await page.click("#view-teams");
  await page.click(".team-task");
  const input = page.locator(".team-compose .team-input");
  const route = () => input.evaluate(node=>node.teamRoute);
  const chooser = page.locator(".team-recipients[open]");
  const browse = () => chooser.locator(".team-order-browse").click();
  const edit = page.locator(".team-order-edit[open]");
  const name = edit.locator(".team-order-name");
  const lib = page.locator(".team-orders[open]");
  const rows = lib.locator(".team-order-row");
  const save = async () => {
    await edit.locator(".primary").click();
    await edit.waitFor({state:"hidden"});
  };
  const list = () => cli("orders",team.id).orders;
  const shot = async (dialog,file) => {
    await page.mouse.move(2,2);
    await page.evaluate(()=>document.fonts.ready);
    assert(await dialog.evaluate(node=>{
      const r = node.getBoundingClientRect();
      return r.top >= 0 && r.left >= 0 && r.bottom <= innerHeight+1 && r.right <= innerWidth+1 &&
        [...node.querySelectorAll(".desk-body,.team-order-list,.team-order-row")].every(n=>n.scrollWidth<=n.clientWidth+1);
    }));
    if (file && process.env.GROUP_SCREENSHOTS)
      await page.screenshot({path:join("target",file+"-"+lang+".png"),animations:"disabled"});
  };
  await input.fill(task);
  await page.click(".team-request-draft");
  assert.equal(requests.length,0);
  await browse();
  await lib.locator(".team-orders-empty").waitFor();
  await page.keyboard.press("Escape");
  for (const id of ["claude:sub1","codex:2","claude:sub1"])
    await chooser.locator('[data-member="'+id+'"]').click();
  await chooser.locator(".team-order-save").click();
  const title = text("排查、修复、验收","Investigate, fix and verify");
  await name.fill("a".repeat(61));
  assert(await edit.locator(".primary").isDisabled());
  await name.fill(title);
  assert.equal(await edit.locator(".team-order-preview li").count(),3);
  await edit.locator(".team-order-convert").waitFor();
  await shot(edit,"team-order-save");
  await save();
  const first = list()[0];
  const expected = ["+claude","codex:2","@1"];
  assert.deepEqual(first.route,expected);
  assert.equal(first.name,title);
  assert(!JSON.stringify(first).includes("sub1"));
  await chooser.locator(".team-order-save").click();
  await name.fill(title);
  await edit.locator(".primary").click();
  await edit.locator(".desk-error:not(:empty)").waitFor();
  assert.match(await edit.locator(".desk-error").innerText(),/名称已被使用|name is in use/);
  await page.keyboard.press("Escape");
  await chooser.locator(".secondary").click();
  assert.equal(await input.inputValue(),task);
  assert.deepEqual(await route(),[]);
  await page.getByRole("button",{name:text("新对话","New chat"),exact:true}).click();
  await page.locator(".team-chat").waitFor({state:"hidden"});
  const draft = text("检查重复返券问题，修复后让最初发现问题的人验收。",
    "Check duplicate coupons and have the original reviewer verify the fix.");
  await input.fill(draft);
  const auto = page.locator(".team-compose .team-buttons input[type=checkbox]");
  await auto.check();
  const add = (name,route) => cli("save-order",team.id,name,"--route",route);
  add(text("实现与回归测试","Implementation and regression tests"),"codex:2,+qoder-cli");
  add(text("退款复核","Refund review"),"+codex,+claude,@1");
  await page.click(".team-request-draft");
  await browse();
  const row = lib.locator('[data-id="'+first.id+'"]');
  await row.waitFor();
  await shot(lib,"team-orders");
  const updated = title + " 2";
  cli("save-order",team.id,updated,"--route",expected.join(","),"--order",first.id,"--version",first.version);
  await row.locator(".team-order-load").click();
  await lib.locator(".desk-error:not(:empty)").waitFor();
  assert.equal(await chooser.locator(".team-route-order li").count(),0);
  await lib.locator(":scope > .desk-group .icon").click();
  await row.getByText(updated,{exact:true}).waitFor();
  await row.locator(".team-order-load").click();
  assert.equal(await chooser.locator(".team-route-order li").count(),3);
  await chooser.locator(".secondary").click();
  assert.deepEqual(await route(),[]);
  assert(await auto.isChecked());
  await page.click(".team-request-draft");
  await browse();
  await row.locator(".team-order-load").click();
  await chooser.locator(".primary").click();
  assert.deepEqual(await route(),expected);
  assert(!await auto.isChecked());
  assert.equal(await input.inputValue(),draft);
  await page.setViewportSize(small);
  await page.emulateMedia({colorScheme:"dark"});
  add("A".repeat(60),"+codex,+claude,@2,@1");
  add("Test","codex:2");
  await page.click(".team-request-draft");
  await chooser.locator('[data-invite="codex"]').click();
  await browse();
  await lib.locator(".team-order-search").waitFor();
  await shot(lib,"team-orders-compact");
  await lib.locator(".team-order-search").fill(updated);
  assert.equal(await rows.count(),1);
  await row.locator('[data-action="edit"]').click();
  await name.fill(title);
  await edit.locator("input[type=checkbox]").check();
  await shot(edit);
  await save();
  await row.getByText(title,{exact:true}).waitFor();
  assert.deepEqual(list().find(o=>o.id===first.id).route,[...expected,"+codex"]);
  await row.locator('[data-action="remove"]').click();
  await page.keyboard.press("Escape");
  assert.equal(list().length,5);
  await row.locator('[data-action="remove"]').click();
  await save();
  await lib.locator(".team-order-search").waitFor({state:"hidden"});
  assert(!list().some(o=>o.id===first.id));
  await page.keyboard.press("Escape");
  await page.keyboard.press("Escape");
  assert.deepEqual(await route(),expected);
  assert.equal(await input.inputValue(),draft);
  assert(!fs.existsSync(join(home,"started")));
  for (const req of requests) {
    assert(["orders","save-order","remove-order"].includes(req.action));
    for (const prop of ["auto","auto_invite","task","writers","roles","guests"]) assert(!(prop in req));
  }
  assert.deepEqual(errors,[]);
  await page.close();
}

(async()=>{
  const dir = fs.realpathSync(fs.mkdtempSync(join(tmpdir(),"turnraft-orders-")));
  const browser = await chromium.launch({executablePath:process.env.CHROME_BIN});
  try {
    for (const lang of ["zh","en"]) await check(browser,join(dir,lang),lang);
  } finally {
    await browser.close();
    fs.rmSync(dir,{recursive:true,force:true});
  }
})().catch(e=>{console.error(e);process.exitCode=1;});
