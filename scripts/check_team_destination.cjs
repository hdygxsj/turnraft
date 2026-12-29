// Exercise the desktop collaboration UI through the real Turnraft CLI. All
// agent processes below are local fixtures running in a disposable home.
"use strict";
const assert = require("node:assert/strict");
const { spawnSync } = require("node:child_process");
const fs = require("node:fs");
const { tmpdir } = require("node:os");
const { join, resolve } = require("node:path");
const { openApp } = require("./browser_app.cjs");
const { chromium } = require("playwright-core");

const binary = resolve(process.argv[2] || "target/debug/turnraft");
const root = fs.realpathSync(
  fs.mkdtempSync(join(tmpdir(), "turnraft-destination-")),
);
async function check(browser, en) {
  const home = join(root, en ? "en" : "zh");
  const project = join(home, "bookstore");
  const bin = join(home, "bin");
  fs.mkdirSync(project, { recursive: true });
  fs.mkdirSync(bin);
  const setRoute = (route) => fs.writeFileSync(join(home, "route"), route);
  const initial = "https://studio.example/v1";
  setRoute(initial);
  const thread = "bd5c85e5-bf7b-4be0-886d-9cf41a52fed4";
  const dir = join(home, ".codex/sessions/2026/12/01");
  fs.mkdirSync(dir, { recursive: true });
  fs.writeFileSync(
    join(dir, "rollout-demo-" + thread + ".jsonl"),
    JSON.stringify({
      type: "session_meta",
      payload: { id: thread, cwd: project, model_provider: "turnraft" },
    }) + "\n",
  );
  const member = "4320d7b7-e287-4839-b46c-20817d6e25b8";
  const edited = en ? "Run only the coupon tests. Report failures." : "只运行优惠券相关的测试，列出失败用例。";
  const stub = String.raw`
const fs=require("node:fs");
const home=process.env.HOME;
let id="bd5c85e5-bf7b-4be0-886d-9cf41a52fed4";
let worker=false, followup=false;
const en=process.env.TEST_LANGUAGE==="en";
const assignment=en?"Run the checkout tests.":"运行结算测试，检查优惠券和会员折扣的计算顺序。";
function record(op) {fs.appendFileSync(home+"/log",op+"\n")}
function emit(msg){ console.log(JSON.stringify(msg)); }
if(process.argv[2]!=="app-server"){
  process.exit(2);
} else require("node:readline").createInterface({input:process.stdin}).on("line",line=>{
  const req=JSON.parse(line);
  const ok=result=>emit({id:req.id,result});
  if(req.method==="initialize")return ok({});
  if(req.method==="config/read"){
    const url=fs.readFileSync(home+"/route","utf8");
    const providers={other:{base_url:fs.existsSync(home+"/route-changed")?"https://new.example/private-path/v1":"https://new.example/v1"}};
    if(url!=="missing")providers.turnraft={base_url:url==="pinned"?"https://studio.example/v1":url,experimental_bearer_token:"private-key"};
    return ok({config:{model:"gpt-5.4",model_provider:url.startsWith("https:")?"turnraft":"other",model_providers:providers}});
  }
  const row=id=>({id,cwd:home+"/bookstore",path:home+"/.codex/sessions/2026/12/01/rollout-demo-"+id+".jsonl"});
  if(req.method==="thread/list"){
    const hidden=fs.existsSync(home+"/pending");
    const ids=req.params.includedThreadIds;
    if(!req.params.useStateDbOnly || !ids)process.exit(6);
    return ok({data:ids.filter(key=>!hidden || key===id).map(row)});
  }
  if(req.method==="thread/read"){
    const key=req.params.threadId;
    if(req.params.includeTurns!==false || key!=="4320d7b7-e287-4839-b46c-20817d6e25b8")process.exit(7);
    fs.unlinkSync(home+"/pending");
    return ok({thread:row(key)});
  }
  if(req.method.startsWith("thread/")){
    record(req.method);
    worker=req.method==="thread/start" && fs.readFileSync(home+"/route","utf8")==="pinned";
    followup=req.method==="thread/resume" && req.params.threadId==="4320d7b7-e287-4839-b46c-20817d6e25b8";
    if(followup) {
      if(req.params.config || req.params.approvalPolicy!=="never" || req.params.sandbox!=="read-only" || !req.params.excludeTurns)process.exit(8);
      id=req.params.threadId;
    }
    if(worker) {
      if(req.params.config || req.params.approvalPolicy!=="never" || req.params.sandbox!=="read-only" || req.params.threadSource!=="user")process.exit(4);
      id="4320d7b7-e287-4839-b46c-20817d6e25b8";
    }
    if(req.params.config){
      const selected=req.params.config.model_providers.turnraft;
      if(selected.experimental_bearer_token!=="private-key-research" || selected.base_url!=="https://studio.example/v1")process.exit(3);
      record("temporary");
    }
    return ok({approvalPolicy:"never",sandbox:{type:"readOnly"},modelProvider:(worker||followup)?"other":"turnraft",model:req.params.model,thread:{cwd:process.cwd(),id,path:home+"/.codex/sessions/2026/12/01/rollout-demo-"+id+".jsonl",status:{type:"idle"}}});
  }
  if(req.method!=="turn/start")process.exit(2);
  if(worker && (req.params.threadId!==id || req.params.input[0].text!==${JSON.stringify(edited)} || !req.params.additionalContext["turnraft-assignment"]))process.exit(5);
  record(followup?"private":worker?"member":"turn");
  const count=fs.readFileSync(home+"/log","utf8").split("turn\n").length-1;
  const turn=followup?"private-turn":"lead-"+count;
  const text=followup?(en?"The balance stays at zero.":"应付金额最低为零。"):worker?(en?"Tests passed.":"12 项测试全部通过。先计算会员折扣，再抵扣优惠券。"):
    count===2?JSON.stringify({protocol:"turnraft/v1",type:"delegate",to:"codex:2",task:assignment}):
    count===1?(en?"Ready.":"好的，先检查折扣顺序和应付金额。"):(en?"All checks passed.":"结算顺序符合预期，所有测试均已通过。");
  if(worker||followup){
    const rows = followup?[]:[{type:"session_meta",payload:{id,cwd:process.cwd(),model_provider:"other"}}];
    rows.push({type:"event_msg",payload:{type:"task_started",turn_id:turn}},
      {type:"turn_context",payload:{turn_id:turn,cwd:process.cwd(),model:"gpt-5.4",
          approval_policy:"never",sandbox_policy:{type:"read-only"}}});
    for(const payload of [
      {type:"user_message",message:req.params.input[0].text},
      {type:"agent_message",phase:"final_answer",message:text},
      {type:"task_complete",turn_id:turn}
    ]) rows.push({type:"event_msg",payload});
    fs.appendFileSync(home+"/.codex/sessions/2026/12/01/rollout-demo-"+id+".jsonl",rows.map(r=>JSON.stringify(r)+"\n").join(""));
  }else{
    const records = ["task_started","task_complete"].map(type => JSON.stringify({
      type:"event_msg",payload:{type,turn_id:turn},
    }) + "\n").join("");
    fs.appendFileSync(home+"/.codex/sessions/2026/12/01/rollout-demo-"+id+".jsonl",records);
  }
  ok({turn:{id:turn}});
  emit({method:"turn/completed",params:{threadId:id,turn:{id:turn,status:"completed",items:[{type:"agentMessage",phase:"final_answer",text}]}}});
});
`;
  fs.writeFileSync(join(bin, "codex"), "#!" + process.execPath + "\n" + stub, {
    mode: 0o700,
  });
  const calls = () =>
    fs.readFileSync(join(home, "log"), "utf8").trim().split("\n");
  function cli(...args) {
    return execute(undefined,...args);
  }
  function execute(input,...args) {
    const result = spawnSync(binary, ["teams", ...args], {
      cwd: project, input,
      env: { HOME: home, PATH: bin + ":/usr/bin:/bin", TEST_LANGUAGE: en ? "en" : "zh" },
      encoding: "utf8",
      timeout: 14000,
    });
    if (!result.stdout) throw new Error(result.stderr || String(result.error));
    assert(!/private-key|private-path/.test(result.stdout + result.stderr));
    const data = JSON.parse(result.stdout);
    if (result.status !== 0 && data.state !== "destination_review")
      throw new Error([result.status,result.signal,result.error,result.stderr,result.stdout.slice(-240)].join(" "));
    return data;
  }
  const team = cli(
    "create",
    en ? "Checkout" : "结算流程复核",
    "--workspace",
    project,
    "--lead",
    "codex",
    "--members",
    "codex:2",
  );
  const job = cli(
    "chat",
    team.id,
    en ? "Help me check the checkout tests." : "帮我复核结算流程。",
  );
  assert.equal(job.codex.id, thread);
  setRoute("https://research.example/private-path/v1");
  const page = await browser.newPage({
    locale: en ? "en-US" : "zh-CN",
    colorScheme: en ? "dark" : "light",
    viewport: en ? { width: 820, height: 540 } : { width: 1100, height: 720 },
  });
  const errors = [], opened = [], checked = [];
  let editingDrafts = false;
  page.on("pageerror", (e) => errors.push(e.message));
  page.setDefaultTimeout(9000);
  await page.exposeFunction("bridge", (cmd, args) => {
    if (cmd === "sessions") return { sessions: [], unreadable: 0 };
    if (cmd !== "desk_request" || args.req.op !== "teams") return {};
    if (args.req.action === "codex-check") {
      const {id, keys, refresh, project: workspace} = args.req;
      assert.equal(workspace, "/work/bookstore");
      checked.push({keys, refresh});
      return cli("codex-check", id, ...keys.flatMap(key => ["--only", key]), ...(refresh ? ["--refresh"] : []));
    }
    if (args.req.action === "open-codex") {
      opened.push(args.req);
      const status = opened.length === 2 ? "account_filtered" : "listed";
      return {report:{status, custom_home:false}, sent:status === "listed"};
    }
    const { action, id, version, task, confirm_destination } = args.req;
    if (editingDrafts && ["chat","say","plan","approve","member-say"].includes(action)) {
      errors.push("Draft unexpectedly started " + action);
      throw Error("Unexpected draft dispatch");
    }
    if (action === "drafts") {
      return JSON.parse(JSON.stringify(cli("drafts","--text")).replaceAll(project,"/work/bookstore"));
    }
    if (action === "save-draft") {
      const { run, call, text, target, route } = args.req;
      assert.equal(target.workspace, "/work/bookstore");
      const result = execute(text,action,id,...(run ? ["--run",run] : []),...(call ? ["--call",String(call)] : []),
        ...(route?.length ? ["--route",route.join(",")] : []),
        ...(version ? ["--version",version] : []));
      result.target.workspace = "/work/bookstore";
      assert.deepEqual(result.target,target);
      return result;
    }
    if (action === "remove-draft") return cli(action,id,"--version",version);
    if (action === "member-history")
      return cli(action, id, "--call", String(args.req.call),
        ...(args.req.before ? ["--before", String(args.req.before)] : []),
        ...(args.req.review_settings ? ["--review-settings"] : []));
    if (action === "member-say")
      return cli(action, id, "--call", String(args.req.call), task, "--version",version,
        ...(args.req.confirm_settings ? ["--confirm-settings"] : []));
    // Keep temporary host paths out of documentation screenshots.
    if (action === "list" || action === "show") {
      const data = action === "list" ? cli("list") : cli("show", id);
      return JSON.parse(
        JSON.stringify(data).replaceAll(project, "/work/bookstore"),
      );
    }
    assert(["say", "approve"].includes(action));
    return execute(args.req.task_override,
      action,
      id,
      ...(args.req.task_override === undefined ? [] : ["--task-stdin"]),
      ...(action === "say" ? [task] : []),
      "--version",
      version,
      ...(confirm_destination
        ? ["--confirm-destination", confirm_destination]
        : []),
    );
  });
  await page.addInitScript(() => {
    Object.defineProperty(navigator, "platform", {value:"MacIntel"});
    window.__TAURI__ = { core: { invoke: window.bridge } };
  });
  await openApp(page);
  await page.click("#view-teams");
  await page.click(".team-task");
  const input = page.locator(".team-chat .team-input");
  const draft = en
    ? "Ask Codex 2 to run the tests."
    : "让 Codex 2 跑一下测试。";
  await input.fill(draft);
  const send = page.locator(".team-chat .team-compose .primary");
  const dialog = page.locator(".team-destination[open]");
  const confirm = dialog.locator("button.primary");
  const initialCalls = calls();
  const capture = async (name) => {
    await dialog.waitFor();
    assert(
      !/private-key|private-path|[a-f0-9]{64}/.test(await dialog.innerText()),
    );
    assert(
      await dialog.evaluate(
        (d) =>
          d.scrollWidth <= d.clientWidth + 1 &&
          d.getBoundingClientRect().bottom <= window.innerHeight,
      ),
    );
    if (process.env.DESTINATION_SCREENSHOTS)
      await page.screenshot({
        path: resolve(
          "target/team-" + name + "-" + (en ? "en" : "zh") + ".png",
        ),
        animations: "disabled",
      });
  };
  await send.click();
  await capture("destination");
  assert.deepEqual(await dialog.locator("dd").allTextContents(), [
    "https://studio.example",
    "https://research.example",
  ]);
  assert(
    await dialog
      .locator("button.secondary")
      .evaluate((b) => document.activeElement === b),
  );
  await page.keyboard.press("Escape");
  await dialog.waitFor({ state: "hidden" });
  assert.equal(await input.inputValue(), draft);
  assert.deepEqual(calls(), initialCalls);
  await send.click();
  await dialog.waitFor();
  setRoute("https://studio.example/private-path/v2");
  await confirm.click();
  await dialog.locator(".problem:not(:empty)").waitFor();
  assert.match(
    await dialog.innerText(),
    en ? /host looks the same/ : /主机相同/,
  );
  assert.deepEqual(calls(), initialCalls);
  await confirm.click();
  const approve = page.locator(".team-call button.primary");
  await approve.waitFor();
  const initialTask = await page.locator(".team-call .team-text").first().textContent();
  await page.locator(".team-edit-task").click();
  await page.locator(".team-task-editor textarea").fill(edited);
  await page.locator(".team-task-editor .primary").click();
  assert.equal(await input.inputValue(), "");
  setRoute("missing");
  await approve.click();
  await page.locator(".team-provider-missing[open]").waitFor();
  assert(!calls().includes("member"));
  await page.keyboard.press("Escape");
  setRoute("pinned");
  await approve.click();
  await capture("approval");
  assert.equal(await dialog.locator(".team-task-copy").textContent(), edited);
  assert.deepEqual(await dialog.locator("dd").allTextContents(), [
    "https://studio.example",
    "https://new.example",
  ]);
  await dialog.locator("button.secondary").click();
  await dialog.waitFor({ state: "hidden" });
  assert.equal(cli("show", job.id).state, "review");
  assert(!calls().includes("member"));
  const external = (number, message) => {
    const turn_id = "desktop-" + number;
    const records = [
      { type: "task_started", turn_id },
      { type: "user_message", message },
      { type: "agent_message", phase: "final_answer", message: en ? "Understood." : "收到。" },
      { type: "task_complete", turn_id },
    ];
    fs.appendFileSync(
      join(dir, "rollout-demo-" + thread + ".jsonl"),
      records.map((payload) => JSON.stringify({ type: "event_msg", payload }) + "\n").join(""),
    );
  };
  const review = page.locator(".team-delegation-review[open]");
  const followup = en ? "Keep the logs." : "保留日志，先别删。";
  const first = en ? "Only check the totals for now." : "先只核对订单总价。";
  const latest = en ? "Please run the full tests after all." : "现在可以跑全部测试了。";
  const auto = page.locator(".team-compose input[type=checkbox]");
  await input.fill(followup);
  await auto.check();
  const initialLog = calls();
  external(1, first);
  await page.locator(".team-external-label").waitFor();
  assert.equal(await input.inputValue(), followup);
  assert(await page.locator(".team-call + .team-external-label").count());
  assert(!await auto.isChecked());
  await approve.click();
  assert.equal(await review.locator(".team-recent-codex p").innerText(), first);
  assert((await review.locator(".team-original-task").innerText()).includes("Codex 2"));
  assert.equal(await review.locator(".team-original-task .team-text").textContent(), edited);
  assert(await review.locator("button.secondary").evaluate(b => b === document.activeElement));
  assert(await review.evaluate(d => d.scrollWidth <= d.clientWidth + 1));
  if (process.env.REVIEW_SCREENSHOTS) {
    await page.screenshot({
      path: resolve("target/team-review-" + (en ? "en" : "zh") + ".png"), animations: "disabled",
    });
  }
  await page.keyboard.press("Escape");
  await review.waitFor({ state: "hidden" });
  assert.deepEqual(calls(), initialLog);
  await approve.click();
  external(2, latest);
  await review.locator("button.primary").click();
  await page.locator(".team-user").filter({ hasText: latest }).waitFor();
  assert.deepEqual(calls(), initialLog);
  assert.equal(cli("show", job.id).state, "review");
  assert.equal(await input.inputValue(), followup);
  assert(!await dialog.count());
  await input.fill("");
  await approve.click();
  assert.equal(await review.locator(".team-recent-codex p").innerText(), latest);
  assert.equal(await review.locator(".team-original-task .team-text").textContent(), edited);
  await review.locator("button.primary").click();
  assert.equal(await dialog.locator(".team-task-copy").textContent(), edited);
  await confirm.click();
  await page.getByText(en ? "All checks passed." : "结算顺序符合预期，所有测试均已通过。", { exact: true }).waitFor();
  assert.equal(calls().filter((c) => c === "member").length, 1);
  assert.equal(calls().filter((c) => c === "turn").length, 3);
  assert.equal(cli("show", job.id).codex.id, thread);
  assert.deepEqual(cli("show",job.id).chat.codex_threads, {"1":member});
  assert.deepEqual(cli("show",job.id).chat.original_tasks, {"1":initialTask});
  assert.equal(cli("show", job.id).desktop.recent_turns, 0);
  const call = page.locator('.team-call[data-call="1"]');
  if (!(await call.evaluate((d) => d.open))) await call.locator("summary").click();
  const links = call.locator(".team-member-links");
  const badge = links.locator(".team-thread");
  assert((await badge.getAttribute("title")).includes(member));
  assert((await page.locator(".team-overview .team-thread").getAttribute("title")).includes(thread));
  const actionsBefore = calls();
  assert.deepEqual(checked, []);
  assert.deepEqual(opened, []);
  // A non-Codex lead can assign multiple tasks to the same Codex member.
  const repeated = await page.evaluate(() => teamCodexRows({
    team: { lead: "claude" },
    chat: {
      events: [
        { type:"delegate", to:"codex:2", call:1, task:"Run tests" },
        { type:"delegate", to:"claude:2", call:2 },
        { type:"delegate", to:"codex:2", call:3, task:"Review results" },
        { type:"delegate", to:"codex:2", call:4 },
      ],
      codex_threads: {1:"first",3:"second"},
    },
  }));
  assert.deepEqual(repeated.map(x=>[x.key,x.call]),[["codex:first",1],["codex:second",3]]);
  assert.match(repeated[1].title,/Review results/);
  await links.locator(".check-codex").click();
  await page.locator('.codex-list[data-status="listed"]').waitFor();
  const memberKey = "codex:" + member, leadKey = "codex:" + thread;
  assert.deepEqual(checked,[{keys:[memberKey],refresh:false}]);
  await page.keyboard.press("Escape");
  await links.locator(".team-open-member").click();
  await links.locator(".team-open-member:enabled").waitFor();
  const common = {op:"teams",action:"open-codex",id:job.id,project:"/work/bookstore"};
  const memberRequest = {...common, key:memberKey, call:1};
  assert.deepEqual(opened,[memberRequest]);
  const header = page.locator(".team-overview");
  await header.getByText(en ? "Open in Codex" : "在 Codex 中打开", {exact:true}).click();
  const filtered = page.locator('.codex-list[data-status="account_filtered"]');
  await filtered.waitFor();
  assert.equal(await filtered.locator(".thread-key").innerText(), thread);
  assert.equal(await filtered.locator(".codex-open").count(), 0);
  assert.deepEqual(opened[1], {...common, key:leadKey, call:null});
  await page.keyboard.press("Escape");
  const beforeIndex = cli("show",job.id);
  fs.writeFileSync(join(home,"pending"),"");
  await header.locator(".check-codex").click();
  const batch = page.locator(".codex-batch[open]");
  const pending = batch.locator('[data-state="unindexed"] .index-item');
  await pending.waitFor();
  assert.equal(await pending.locator("input").getAttribute("value"),memberKey);
  assert((await pending.innerText()).includes("Codex 2"));
  assert.deepEqual(checked[1],{keys:[leadKey,memberKey],refresh:false});
  assert.equal(await batch.locator(".codex-open").count(),1);
  await batch.locator("button.primary").click();
  await batch.locator(".codex-open").nth(1).waitFor();
  assert.deepEqual(checked[2],{keys:[memberKey],refresh:true});
  assert(await batch.evaluate(el=>el.scrollWidth<=el.clientWidth+1 && el.getBoundingClientRect().bottom<=innerHeight));
  if (process.env.MEMBER_SCREENSHOTS) {
    await page.locator("#item-status:empty").waitFor({state:"attached"});
    await page.screenshot({path:resolve("target/team-index-"+(en?"en":"zh")+".png"),animations:"disabled"});
  }
  await batch.locator(".codex-open").nth(1).click();
  await batch.locator(".codex-open:enabled").nth(1).waitFor();
  assert.deepEqual(opened[2],memberRequest);
  await page.keyboard.press("Escape");
  assert.deepEqual(cli("show",job.id),beforeIndex);
  assert.deepEqual(calls(),actionsBefore);
  assert(await links.evaluate((e) => e.scrollWidth <= e.clientWidth + 1));
  if (process.env.MEMBER_SCREENSHOTS) {
    await page.locator("#item-status:empty").waitFor({state:"attached"});
    await page.setViewportSize({width:1136,height:920});
    await page.locator(".team-overview").scrollIntoViewIfNeeded();
    await page.screenshot({
      path: resolve("target/team-member-" + (en?"en":"zh") + ".png"), animations:"disabled",
    });
    await page.setViewportSize(en ? {width:820,height:540} : {width:1100,height:720});
  }
  const memberFile = join(dir, "rollout-demo-" + member + ".jsonl");
  const history = page.locator(".member-history[open]");
  const view = links.locator(".member-followups");
  const reply = en
    ? "The totals match. The existing test covers a discount larger than the subtotal."
    : "总额和预期一致。现有测试覆盖了优惠券金额超过商品小计的情况。";
  const ask = en ? "What happens if the coupon exceeds the subtotal?" : "如果优惠券金额比小计还大呢？";
  const appendTurn = (n, message, text) => {
    const turn_id = "later-" + n;
    fs.appendFileSync(memberFile, [
      {type:"task_started",turn_id},
      {type:"user_message",message},
      {type:"agent_message",phase:"commentary",message:"private-commentary"},
      {type:"agent_message",phase:"final_answer",message:text},
      {type:"task_complete",turn_id},
    ].map(payload=>JSON.stringify({type:"event_msg",payload})+"\n").join(""));
  };
  const jobBefore = cli("show",job.id);
  await view.click();
  await history.getByText(en?"No follow-ups yet":"暂无后续对话").waitFor();
  appendTurn(1,ask,reply);
  const reload = history.locator(".member-nav button").last();
  await reload.click();
  await history.getByText(reply).waitFor();
  assert(!/private-commentary|12 项测试|Tests passed/.test(await history.innerText()));
  assert(await history.evaluate(el => el.scrollWidth <= el.clientWidth+1));
  if (process.env.MEMBER_SCREENSHOTS)
    await page.screenshot({path:resolve("target/team-followups-"+(en?"en":"zh")+".png"),animations:"disabled"});
  await page.keyboard.press("Escape");
  await history.waitFor({state:"hidden"});
  assert.equal(await input.inputValue(),"");
  await input.fill(followup);
  await auto.check();
  for(let i=2;i<=12;i++)appendTurn(i,"later "+i,"answer "+i);
  await view.click();
  await history.locator('[data-number="12"]').waitFor();
  assert.equal(await history.locator(".member-turn").count(),10);
  await history.locator(".member-nav button").first().click();
  await history.locator('[data-number="1"]').waitFor();
  assert.equal(await history.locator(".member-turn").count(),12);
  await history.locator(".member-quote").first().click();
  await history.waitFor({state:"hidden"});
  const quoted = await input.inputValue();
  assert(quoted.startsWith(followup) && quoted.includes("Codex 2") && quoted.endsWith("> "+reply));
  assert(!quoted.includes(ask) && !quoted.includes("answer 2") && !(await auto.isChecked()));
  assert.deepEqual(cli("show",job.id),jobBefore);
  assert.deepEqual(calls(),actionsBefore);
  await view.click();
  await history.locator('[data-number="12"]').waitFor();
  const memberBytes = fs.readFileSync(memberFile);
  fs.unlinkSync(memberFile);
  await reload.click();
  await history.locator(".desk-error:not(:empty)").waitFor();
  assert.equal(await history.locator(".member-quote").count(),0);
  assert.doesNotMatch(await history.innerText(), /answer 12/);
  fs.writeFileSync(memberFile,memberBytes);
  await reload.click();
  await history.locator('[data-number="12"]').waitFor();
  await page.keyboard.press("Escape");
  await history.waitFor({state:"hidden"});
  assert.equal(await input.inputValue(),quoted);
  assert.deepEqual(calls(),actionsBefore);
  console.log(en?"en":"zh","member history pagination, local quote, missing file and refresh passed");
  await view.click();
  const box = history.locator(".member-input");
  const submit = history.locator(".member-compose .primary");
  const memberConfirm = page.locator(".member-confirm[open]");
  const question = en ? "Can the balance turn negative?" : "应付金额会变成负数吗？";
  await box.fill(question);
  await history.locator(".draft-button").click();
  await page.locator(".draft-save[open] .primary").click();
  await page.locator(".draft-save[open]").waitFor({state:"hidden"});
  assert.equal(cli("drafts","--text").drafts[0].text,question);
  await submit.click();
  await memberConfirm.waitFor();
  assert.deepEqual(await memberConfirm.locator(".member-route dd").allTextContents(), ["gpt-5.4","https://new.example"]);
  assert.doesNotMatch(await memberConfirm.innerText(), /private-key|private-path/);
  assert.deepEqual(calls(),actionsBefore);
  if (process.env.MEMBER_SCREENSHOTS)
    await page.screenshot({path:resolve("target/codex-review-"+(en?"en":"zh")+".png"),animations:"disabled"});
  fs.writeFileSync(join(home,"route-changed"),"");
  await memberConfirm.locator(".primary").click();
  await history.locator(".desk-error:not(:empty)").waitFor();
  assert.equal(await box.inputValue(),question);
  assert.equal(cli("drafts","--text").drafts[0].text,question);
  assert.deepEqual(calls(),actionsBefore);
  await submit.click();
  await memberConfirm.locator(".primary").click();
  await history.getByText(en?"The balance stays at zero.":"应付金额最低为零。").waitFor();
  assert.equal(await box.inputValue(),"");
  assert.deepEqual(calls().slice(actionsBefore.length),["thread/resume","private"]);
  assert.equal(cli("drafts").drafts.length,0);
  assert.deepEqual(cli("show",job.id),jobBefore);
  await page.keyboard.press("Escape");
  await history.waitFor({state:"hidden"});
  assert.equal(await input.inputValue(),quoted);
  console.log(en?"en":"zh","Codex member review, stale path, private native continuation and lead draft passed");
  const store = join(home, ".turnraft/codex.json");
  const profiles = ["Studio", "Research", "Other"].map((name, i) => ({
    profile: {
      name,
      id: name.toLowerCase(),
      model: i === 1 ? "gpt-5.4-mini" : "gpt-5.4",
      protocol: "openai-responses",
      endpoint: i === 2 ? "https://studio.example/private-path/v2" : initial,
    },
    secret: "private-key-" + name.toLowerCase(),
  }));
  const save = (items) =>
    fs.writeFileSync(
      store,
      JSON.stringify({ profiles: items, backup: null, pending: null }),
    );
  save(profiles);
  setRoute("missing");
  const next = en
    ? "Can you check this once more?"
    : "用原来的服务再检查一遍。";
  await input.fill(next);
  const before = calls();
  await send.click();
  const choice = dialog.locator("#team-profile-choice");
  await choice.waitFor();
  assert(await confirm.isDisabled());
  await choice.click();
  const options = page.locator(".picker-list [role=option]");
  assert.equal(await options.count(), 3);
  await options.last().click();
  await capture("once");
  assert.match(await choice.innerText(), /Research/);
  await page.keyboard.press("Escape");
  await dialog.waitFor({ state: "hidden" });
  assert.equal(await input.inputValue(), next);
  assert.deepEqual(calls(), before);
  await send.click();
  await choice.press("Enter");
  await choice.press("End");
  await choice.press("Enter");
  profiles[1].profile.model = "gpt-5.4";
  save(profiles);
  await confirm.click();
  await dialog.locator(".problem:not(:empty)").waitFor();
  assert(await confirm.isDisabled());
  assert.deepEqual(calls(), before);
  await dialog.locator("button.secondary").click();
  await dialog.waitFor({ state: "hidden" });
  save([profiles[1]]);
  const saved = fs.readFileSync(store, "utf8");
  await send.click();
  await dialog.locator(".team-profile strong").waitFor();
  await confirm.click();
  await page.locator(".team-user").filter({ hasText: next }).waitFor();
  assert.deepEqual(calls().slice(before.length), [
    "thread/resume",
    "temporary",
    "turn",
  ]);
  assert.equal(fs.readFileSync(store, "utf8"), saved);
  assert(!fs.existsSync(join(home, ".codex/config.toml")));
  const lastCalls = calls();
  const lastJob = cli("show",job.id);
  editingDrafts = true;
  assert.equal(lastJob.codex.id,thread);
  const localDraft = en ? "Check refund limits before release." : "发布前再核对一下退款上限。";
  const memberDraft = en ? "What if the order has two coupons?" : "同一订单能叠加两张优惠券吗？";
  const newDraft = en ? "Review the next release." : "帮我检查下次发布的变更。";
  const draftSave = page.locator(".draft-save[open]");
  const drafts = page.locator(".team-drafts[open]");
  const drawer = page.locator(".team-draft-list");
  const newBox = page.locator("#workspace .team-input");
  const saveBox = async (node,text) => {
    await node.fill(text);
    await node.press("Control+s");
    await draftSave.locator(".primary").click();
    await draftSave.waitFor({state:"hidden"});
  };
  await input.fill(localDraft);
  await input.press("Control+s");
  await draftSave.locator(".secondary").click();
  assert.equal(cli("drafts").drafts.length,0);
  await saveBox(input,localDraft);
  await auto.check();
  if (!await view.isVisible()) await page.locator('.team-call[data-call="1"] summary').click();
  await view.click();
  await saveBox(box,memberDraft);
  await page.keyboard.press("Escape");
  await history.waitFor({state:"hidden"});
  await page.locator(".team-side").first().click();
  await saveBox(newBox,newDraft);
  assert.equal(cli("drafts").drafts.length,3);
  assert(!JSON.stringify(cli("drafts")).includes(memberDraft));
  await page.reload();
  await page.click("#view-teams");
  await newBox.waitFor();
  assert.equal(await newBox.inputValue(),"");
  assert(!await page.evaluate(x=>JSON.stringify(localStorage).includes(x),memberDraft));
  await drawer.click();
  const rowFor = text=>drafts.locator(".team-draft").filter({hasText:text});
  await rowFor(memberDraft).waitFor();
  assert.equal(await drafts.locator(".team-draft").count(),3);
  assert(await drafts.evaluate(d=>[d,...d.querySelectorAll(".team-draft,.desk-body")].every(e=>e.scrollWidth<=e.clientWidth+1) &&
    d.getBoundingClientRect().bottom<=innerHeight));
  assert(await drafts.locator(".desk-body").evaluate(d=>d.scrollHeight<=d.clientHeight+1));
  if (process.env.MEMBER_SCREENSHOTS)
    await page.screenshot({path:resolve("target/drafts-"+(en?"en":"zh")+".png"),animations:"disabled"});
  await rowFor(memberDraft).locator(".draft-resume").click();
  await box.waitFor();
  await drafts.waitFor({state:"hidden"});
  assert.equal(await box.inputValue(),memberDraft);
  assert.equal(await input.inputValue(),"");
  await page.keyboard.press("Escape");
  await history.waitFor({state:"hidden"});
  await auto.check();
  await drawer.click();
  await rowFor(localDraft).locator(".draft-resume").click();
  await drafts.waitFor({state:"hidden"});
  assert.equal(await input.inputValue(),localDraft);
  assert(!await auto.isChecked());
  await input.fill("newer unsaved text");
  await drawer.click();
  await rowFor(localDraft).locator(".draft-resume").click();
  const dialog2=page.locator("dialog[open]").last();
  await dialog2.locator(".secondary").click();
  await page.keyboard.press("Escape");
  await drafts.waitFor({state:"hidden"});
  assert.equal(await input.inputValue(),"newer unsaved text");
  await drawer.click();
  await rowFor(newDraft).locator(".draft-resume").click();
  await drafts.waitFor({state:"hidden"});
  assert.equal(await newBox.inputValue(),newDraft);
  const teamFile=join(home,".turnraft/teams",team.id+".team");
  const oldTeam=JSON.parse(fs.readFileSync(teamFile,"utf8"));
  fs.writeFileSync(teamFile,JSON.stringify({...oldTeam,workspace:home}));
  await page.click("#view-teams");
  await page.locator(".team-side").first().click();
  assert.equal(await newBox.inputValue(),"");
  await drawer.click();
  await rowFor(newDraft).locator(".draft-resume").click();
  await drafts.locator(".desk-error:not(:empty)").waitFor();
  assert.equal(await newBox.inputValue(),"");
  await rowFor(newDraft).getByText(en?"Delete":"删除",{exact:true}).click();
  await dialog2.locator(".primary").click();
  await rowFor(newDraft).waitFor({state:"hidden"});
  assert.equal(cli("drafts").drafts.length,2);
  fs.writeFileSync(teamFile,JSON.stringify(oldTeam));

  // Identical text in a different order is a distinct unsent draft.
  const chooser = page.locator(".team-recipients[open]");
  const strip = page.locator(".team-route-strip");
  const order = () => newBox.evaluate(box => box.teamRoute);
  const stored = () => cli("drafts","--text").drafts.find(d=>d.text===newDraft)?.route;
  const original = ["codex:2","+codex","@2"];
  const editOrder = async (...selectors) => {
    await page.click(".team-request-draft");
    for (const selector of selectors) await chooser.locator(selector).first().click();
    await chooser.locator(".primary").click();
  };
  const restartDraft = async () => {
    await page.reload();
    await page.click("#view-teams");
    await drawer.click();
    await rowFor(newDraft).locator(".team-route-summary").waitFor();
    await rowFor(newDraft).locator(".draft-resume").click();
    await drafts.waitFor({state:"hidden"});
    assert.equal(await newBox.inputValue(),newDraft);
    assert.deepEqual(await order(),original);
    assert.deepEqual(await strip.locator(".team-route-summary span").allTextContents(),
      ["Codex 2",en?"Invite Codex":"邀请 Codex",en?"Codex from step 2":"再请第 2 步的 Codex"]);
    assert(await auto.isDisabled());
  };
  await page.reload();
  await page.click("#view-teams");
  await editOrder('[data-member="codex:2"]','[data-invite="codex"]','.team-route-reuse');
  await saveBox(newBox,newDraft);
  assert.deepEqual(stored(),original);
  await restartDraft();
  await editOrder('[data-move="1"]');
  await newBox.press("Control+s");
  await draftSave.locator("details .team-route-summary").waitFor({state:"attached"});
  await draftSave.locator(".primary").click();
  await draftSave.waitFor({state:"hidden"});
  assert.deepEqual(stored(),["+codex","codex:2","@1"]);
  await editOrder('[data-move="1"]');
  await drawer.click();
  const savedRow = rowFor(newDraft).filter({has:page.getByText(en?"Delete":"删除",{exact:true})});
  await savedRow.locator(".draft-resume").click();
  await dialog2.locator(".secondary").click();
  await savedRow.getByText(en?"Delete":"删除",{exact:true}).click();
  await dialog2.locator(".primary").click();
  await savedRow.waitFor({state:"hidden"});
  await page.keyboard.press("Escape");
  assert.equal(stored(),undefined);
  assert.equal(await newBox.inputValue(),newDraft);
  assert.deepEqual(await order(),original);

  // Changing a team must not silently discard or retarget an old order.
  await saveBox(newBox,newDraft);
  fs.writeFileSync(teamFile,JSON.stringify({...oldTeam,members:["codex:3"]}));
  await restartDraft();
  await strip.locator(".problem").waitFor();
  const sendDraft = page.locator(".team-compose .primary");
  assert(await sendDraft.isDisabled());
  await newBox.press("Control+Enter");
  await editOrder('[data-move="0"]','[data-member="codex:3"]');
  assert.deepEqual(await order(),["+codex","@1","codex:3"]);
  assert(await sendDraft.isEnabled());
  await editOrder('[data-move="0"]:enabled','[data-move="0"]','[data-move="0"]');
  assert(await strip.isHidden() && await auto.isEnabled() && !await auto.isChecked());
  const plan = page.getByText(en?"Plan task":"生成分工",{exact:true});
  assert(await plan.isVisible() && await plan.isEnabled() && await sendDraft.isEnabled());
  assert.deepEqual(stored(),original);
  fs.writeFileSync(teamFile,JSON.stringify(oldTeam));
  assert.deepEqual(cli("show",job.id),lastJob);
  assert.deepEqual(calls(),lastCalls);
  console.log(en?"en":"zh","draft restart, route order, target changes, replacement, deletion and no launch passed");
  assert.deepEqual(errors, []);
  await page.close();
  console.log(
    en ? "en" : "zh",
    "destination change, retained draft, stale review, external updates, approved delegation and one-time profile passed",
  );
}
async function main() {
  const browser = await chromium.launch({
    executablePath:
      process.env.CHROME_BIN ||
      "/Applications/Google Chrome.app/Contents/MacOS/Google Chrome",
    headless: true,
  });
  try {
    for (const en of [false, true]) await check(browser, en);
  } finally {
    await browser.close();
  }
}
main()
  .catch((e) => {
    console.error(e);
    process.exitCode = 1;
  })
  .finally(() => fs.rmSync(root, { recursive: true, force: true }));
