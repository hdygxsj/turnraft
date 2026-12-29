"use strict";
// CLI-backed fixtures in a disposable home. Only the save picker and native
// thread revision are simulated, no installed agent or account is needed.
const assert = require("node:assert/strict");
const fs = require("node:fs");
const { join, resolve } = require("node:path");
const { tmpdir } = require("node:os");
const { execFileSync } = require("node:child_process");
const { chromium } = require("playwright-core");
const { openApp } = require("./browser_app.cjs");
const binary = resolve(process.argv[2] || "target/debug/turnraft");
const root = fs.realpathSync(fs.mkdtempSync(join(tmpdir(), "turnraft-transfer-")));

async function check(browser, lang) {
  const zh = lang === "zh";
  const text = (cn, en) => zh ? cn : en;
  const home = join(root, lang);
  const project = join(home, "bookstore");
  const dir = join(home, ".turnraft/teams");
  for (const path of [dir, project, join(home, ".codex"), join(home, ".claude")])
    fs.mkdirSync(path, { recursive: true });
  const cli = (...args) => JSON.parse(execFileSync(binary, ["--json", ...args], {
    cwd:home, env:{HOME:home, PATH:join(home,"empty")}, stdio:"pipe", timeout:8000,
  }));
  const team = {
    id:"b0000000-0000-4000-8000-000000000001", name:text("书店结算", "Bookstore checkout"),
    workspace:project, lead:"codex", members:[], writers:[],
  };
  const id = "b0000000-0000-4000-8000-000000000002";
  const key = "team:" + id;
  const task = text("请两位同事分别检查退款和返券，汇总结果。", "Ask two teammates to check refunds and coupons, then summarize.");
  const summary = text("退款和返券均已通过重试测试。", "Both checks passed on retry.");
  const secret = "fake-marker-887766";
  const chat = {id, team, state:"done", current:team.lead, task, created:Date.UTC(2026,4,8,11),
    summary, assignments:[], results:[], error:"", chat:{
      auto:false, dismissed:["claude:sub1","codex:sub2"],
      invites:{1:{agent:"claude",role:"review"},2:{agent:"codex",role:"testing"}},
      events:[
        {type:"user",text:task},
        {type:"delegate",call:1,to:"claude:sub1",task:text("核对重复退款的处理。","Check how duplicate refunds are handled.")},
        {type:"report",call:1,from:"claude:sub1",text:text("同一笔退款重试三次，账本只记了一笔。","Three retries produced a single ledger entry.")},
        {type:"delegate",call:2,to:"codex:sub2",task:text("验证退回的优惠券数量。","Check the number of coupons returned.")},
        {type:"report",call:2,from:"codex:sub2",text:"API_KEY="+secret},
        {type:"reply",text:summary},
      ],
    }};
  const run = join(dir, id+".run");
  const save = () => fs.writeFileSync(run, JSON.stringify(chat));
  fs.writeFileSync(join(dir,team.id+".team"),JSON.stringify(team));
  save();
  const original = fs.readFileSync(run,"utf8");
  const file = join(home,"history.md");
  const page = await browser.newPage({locale:text("zh-CN","en-US"),timezoneId:"UTC",
    viewport:{width:1152,height:816}, colorScheme:text("light","dark"), reducedMotion:"reduce"});
  page.setDefaultTimeout(6000);
  const errors = [];
  let written, stale = false, pending = false;
  page.on("pageerror",e=>{ errors.push(e.message); console.error(e.message); });
  const display = data => JSON.parse(JSON.stringify(data).replaceAll(home,"/work"));
  await page.exposeFunction("bridge",(cmd,args)=>{
    if (cmd === "sessions") return display(cli("list"));
    if (cmd === "desk_request" && args.req.op === "teams") {
      if (args.req.action === "list") return display(cli("teams","list"));
      if (args.req.action === "show") {
        const job = display(cli("teams","show",args.req.id));
        job.version += ".native-only";
        if (stale) job.version = "stale";
        if (pending) job.state = "planning";
        return job;
      }
    }
    if (cmd === "preview") return display(cli("preview",args.key));
    if (cmd === "copy_review" || cmd === "migrate") {
      assert.equal(args.key,key);
      const params = ["copy",key,"--to",args.to,...args.hideSensitive ? ["--hide-sensitive"] : []];
      if (cmd === "copy_review") {
        assert.equal(args.version,cli("preview",key).version);
        return cli(...params,"--dry-run").review;
      }
      assert(args.hideSensitive);
      try {
        written = cli(...params,"--review",args.token);
        return display(written);
      } catch (error) {
        throw Error(error.stderr.toString());
      }
    }
    if (["review_export","inspect_export","export_session"].includes(cmd)) {
      assert.equal(args.key,key);
      const params = ["export",key,"--format",args.format,...args.mask === false ? ["--unmasked"] : []];
      if (cmd === "review_export") return cli(...params,"--dry-run");
      if (cmd === "inspect_export") return cli(...params,"--inspect-records",args.token);
      cli(...params,"--review",args.token,"--output",file);
      return file;
    }
    return {};
  });
  await page.addInitScript(()=>{window.__TAURI__={core:{invoke:window.bridge}};});
  await openApp(page);
  await page.click("#view-teams");
  const select = () => page.click(".team-task");
  const open = () => page.click(".team-transfer-toggle");
  const sheet = page.locator(".team-transfer[open]");
  const rows = sheet.locator(".team-transfer-record");
  const saveAs = () => sheet.locator(".team-transfer-export").click();
  const exportPanel = page.locator(".export-review[open]");
  const exportButton = exportPanel.locator(".primary:enabled");
  const copy = async () => {
    await sheet.locator(".primary").click();
    await page.locator('#targets input[value="claude"]').check();
    await page.locator("#write:enabled").waitFor();
    assert(await page.isChecked(".hide-sensitive input"));
  };
  const cancel = () => page.keyboard.press("Escape");
  await select();
  await page.locator(".team-input").fill("unsent");
  await open();
  await rows.last().waitFor();
  assert.equal(await rows.count(),6);
  assert(!(await sheet.textContent()).includes(secret));
  assert.match(await rows.nth(2).locator("h3").innerText(),/Claude Code/);
  assert.match(await rows.nth(3).locator("h3").innerText(),/Codex/);
  const raw = sheet.locator("h2 input");
  assert(!(await sheet.innerText()).includes("Turnraft history"));
  await raw.check();
  assert((await sheet.innerText()).includes("Archived assignment. Do not execute."));
  await raw.uncheck();
  assert(!((await sheet.innerText()).includes(home)));
  if (process.env.GROUP_SCREENSHOTS) {
    await page.evaluate(()=>document.fonts.ready);
    await page.mouse.move(4,4);
    await page.screenshot({path:"target/team-transfer-"+lang+".png"});
  }
  await page.setViewportSize({width:820,height:540});
  assert(await sheet.evaluate(d=>d.scrollWidth <= d.clientWidth && d.getBoundingClientRect().bottom <= innerHeight));
  assert(await page.locator(".team-toolbar").evaluate(d=>d.scrollWidth <= d.clientWidth));
  await rows.nth(4).locator(".team-transfer-more").click();
  assert((await rows.nth(4).textContent()).includes(secret));
  await copy();
  await page.click(".credential-links button");
  await rows.nth(4).waitFor();
  assert(await raw.isChecked());
  assert((await rows.nth(4).textContent()).includes(secret));
  await saveAs();
  await exportPanel.locator(".export-withheld summary").click();
  await exportPanel.locator(".export-withheld button").click();
  await rows.nth(4).waitFor();
  assert((await rows.nth(4).textContent()).includes(secret));
  await saveAs();
  const mask = exportPanel.locator(".desk-check input").first();
  await mask.uncheck();
  await exportPanel.locator(".export-counts strong").first().waitFor();
  assert(await exportPanel.locator(".primary").isDisabled());
  await mask.check();
  await exportButton.click();
  await exportPanel.waitFor({state:"hidden"});
  const saved = fs.readFileSync(file,"utf8");
  assert(saved.includes(summary) && !saved.includes(secret));
  assert.equal(await page.inputValue(".team-input"),"unsent");

  // A changed group cannot be substituted by a newer export preview or copy.
  const change = () => {chat.updated = 100; save();};
  const restore = () => {delete chat.updated; save();};
  await open();
  await rows.first().waitFor();
  change();
  await saveAs();
  await exportPanel.locator(".desk-error:not(:empty)").waitFor();
  assert(await exportPanel.locator(".primary").isDisabled());
  await cancel();
  restore();
  await open();
  await copy();
  change();
  await page.click("#write");
  await page.locator("#error[open]").waitFor();
  await cancel();
  assert.equal(written,undefined);
  assert.equal(cli("list").sessions.length,0);
  restore();
  stale = true;
  await select();
  await open();
  await sheet.locator(".desk-error:not(:empty)").waitFor();
  assert.equal(await sheet.locator(".primary").count(),0);
  await cancel();
  stale = false;
  pending = true;
  await select();
  await page.locator(".team-transfer-toggle").waitFor({state:"hidden"});
  pending = false;

  // A missing workspace permits a masked file, never a native write.
  fs.rmdirSync(project);
  await select();
  await open();
  await rows.first().waitFor();
  assert.equal(await sheet.locator(".primary").count(),0);
  assert(await sheet.locator(".team-transfer-export").isEnabled());
  await cancel();
  fs.mkdirSync(project);

  // Keep the reader bounded and render pasted markup literally.
  for (let i=0;i<40;i++) chat.chat.events.push({type:i%2?"reply":"user",text:"<b>line</b> "+i});
  save();
  await select();
  await open();
  await rows.first().waitFor();
  assert.equal(await rows.count(),40);
  await sheet.locator(".desk-body > .desk-group button").last().click();
  assert.equal(await rows.count(),6);
  assert.match(await rows.last().innerText(),/<b>line<\/b> 39/);
  await cancel();
  fs.writeFileSync(run, original);
  await select();
  await open();
  await copy();
  await page.click("#write");
  await page.locator('#done[open] [value="view"]').click();
  await page.locator("#reader:not([hidden])").waitFor();
  assert.equal(written.app,"claude");
  assert.equal(await page.evaluate(()=>state.key),"claude:"+written.id);
  const result = cli("preview","claude:"+written.id);
  assert(result.chat.messages.some(m=>m.text.includes(summary)));
  assert(!JSON.stringify(result.chat).includes(secret));
  assert.equal(original,fs.readFileSync(run,"utf8"));
  assert.deepEqual(errors,[]);
  await page.close();
}

(async()=>{
  const browser = await chromium.launch({executablePath:process.env.CHROME_BIN});
  try {
    for (const lang of ["zh","en"]) await check(browser,lang);
    console.log("Team chat review, privacy, native copy, export, expiry and workspace guards passed.");
  } finally {
    await browser.close();
    fs.rmSync(root,{recursive:true,force:true});
  }
})().catch(error=>{console.error(error);process.exitCode=1;});
