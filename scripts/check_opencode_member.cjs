// Desktop → real CLI → isolated OpenCode fixture. The native client and
// loopback model round-trip are tested separately in check_opencode_teams.py.
"use strict";
const assert = require("node:assert/strict");
const fs = require("node:fs");
const { spawnSync, spawn } = require("node:child_process");
const { DatabaseSync } = require("node:sqlite");
const { tmpdir } = require("node:os");
const { join, resolve } = require("node:path");
const { pathToFileURL } = require("node:url");
const { chromium } = require("playwright-core");
const binary = resolve(process.argv[2] || "target/debug/turnraft");
const root = fs.realpathSync(fs.mkdtempSync(join(tmpdir(), "turnraft-member-")));

function fixture() {
  if (process.argv[2] === "--version") {
    if (process.env.DURING_PROBE)
      require("node:fs").writeFileSync("opencode.jsonc", process.env.DURING_PROBE);
    return console.log("opencode v2.6.7");
  }
  const fs = require("node:fs");
  const { DatabaseSync } = require("node:sqlite");
  const prompt = fs.readFileSync(0, "utf8");
  const en = process.env.LANG === "en";
  const member = "opencode:2";
  const sessionID = "ses_2be93f507001VYthvOF2tUqv7F";
  let text;
  if (prompt.startsWith("TURNRAFT BRIDGE")) {
    const context = JSON.parse(prompt.split("\n").at(-1));
    const decision = context.history.events.at(-1).type === "report"
      ? { type: "reply", text: en ? "The totals match." : "已核对，订单总额一致。" }
      : { type: "delegate", to: member, task: en ? "Check discounts." : "复核优惠券抵扣顺序。" };
    text = JSON.stringify({ ...decision, protocol: "turnraft/v1" });
  } else {
    const db = new DatabaseSync(process.env.FIXTURE_DB);
    db.exec("PRAGMA busy_timeout=2000");
    const fresh = prompt.startsWith("TURNRAFT MEMBER");
    if (fresh) {
      db.prepare("INSERT INTO session_v2 VALUES (?,?,'bookstore',1,1,2,NULL,NULL,NULL,NULL,NULL,NULL)").run(sessionID, process.cwd());
    } else {
      if (process.argv[process.argv.indexOf("--session") + 1] !== sessionID) throw Error("Wrong ID");
      const config = JSON.parse(process.env.OPENCODE_CONFIG_CONTENT);
      const role = config.agents[process.argv[process.argv.indexOf("--agent") + 1]];
      if (role.permissions.some(r => r.action === "edit") !== en) throw Error("Wrong scope");
    }
    text = fresh ? (en ? "Verified." : "已核对。") : (en
      ? "The 10% discount is applied first. A $5 coupon then brings the $100 order to $85."
      : "先算会员九折，再减 5 元优惠券。原价 100 元的订单，实付 85 元。");
    const base = db.prepare("SELECT count(*) AS n FROM session_message").get().n;
    const add = (seq, kind, data) => db.prepare("INSERT INTO session_message VALUES (?,?,?,?,?)")
      .run("msg_" + (base + seq), sessionID, kind, base + seq, JSON.stringify(data));
    add(1, "user", { text: prompt });
    if (prompt === "Stop this request") {
      const agent = process.argv[process.argv.indexOf("--agent") + 1];
      add(2, "assistant", { agent, finish: "error", time: { completed: 2 }, error: { type: "aborted" } });
      db.exec("UPDATE session_v2 SET time_busy=3");
      db.close();
      setTimeout(() => process.exit(1), 12000);
      return;
    }
    db.exec("UPDATE session_v2 SET time_idle=4");
    add(2, "assistant", { model: { providerID: "store", id: "review-2" }, finish: "stop", time: { completed: 1 } });
    db.prepare("INSERT INTO session_part VALUES (?,?,1,'text',?)")
      .run("msg_" + (base + 2), sessionID, JSON.stringify({ type: "text", text }));
    add(3, "idle", { outcome: "succeeded" });
    db.close();
  }
  for (const [type, part] of [["step_start", {}], ["text", { text }], ["step_finish", { reason: "stop" }]]) {
    console.log(JSON.stringify({ type, part, sessionID }));
  }
}

async function check(browser, en) {
  const lang = en ? "en" : "zh";
  const home = join(root, lang);
  const project = join(home, "bookstore");
  const bin = join(home, "bin");
  const store = join(home, ".local/share/opencode");
  for (const dir of [project, bin, store]) fs.mkdirSync(dir, { recursive: true });
  fs.writeFileSync(join(bin, "opencode"), "#!" + process.execPath + "\n(" + fixture.toString() + ")();\n", { mode: 0o700 });
  const settings = join(project, "opencode.jsonc");
  const config = (host, suffix) => "// Project settings\n" + JSON.stringify({
    providers: { store: { settings: {
      baseURL: "https://fake-user:fake-pass@" + host + "/" + suffix + "?key=private-key#fragment",
      apiKey: "fake-secret",
    } } },
  });
  fs.writeFileSync(settings, config("first.example", "route-one"));
  const path = join(store, "opencode.db");
  const db = new DatabaseSync(path);
  db.exec("PRAGMA busy_timeout=2000; PRAGMA journal_mode=WAL");
  db.exec("CREATE TABLE session_v2(id PRIMARY KEY,directory,project_id,time_created,time_busy,time_idle,parent_id,workspace_id,fork_session_id,time_archived,revert,model);" +
    "CREATE TABLE session_message(id PRIMARY KEY,session_id,type,seq,data);" +
    "CREATE TABLE session_part(message_id,session_id,ordinal,type,data)");
  const env = { HOME: home, PATH: bin + ":/usr/bin:/bin", LANG: lang, FIXTURE_DB: path };
  function cli(...args) {
    const proc = spawnSync(binary, ["teams", ...args], {
      cwd: project, encoding: "utf8", timeout: 16000,
      env,
    });
    assert(!/fake-user|fake-pass|fake-secret|private-key|route-one|route-two/.test(proc.stdout + proc.stderr));
    if (proc.status !== 0) throw Error(proc.stderr);
    return JSON.parse(proc.stdout.replaceAll(project, "/work/bookstore"));
  }
  const team = cli("create", en ? "Checkout" : "结算复核", "--workspace", project,
    "--lead", "opencode", "--members", "opencode:2", ...(en ? ["--write", "opencode:2"] : []));
  const job = cli("chat", team.id, en ? "Check the order total." : "请核对订单总额。", "--auto");
  assert(job.chat.opencode_threads[1]);
  const page = await browser.newPage({
    locale: en ? "en-US" : "zh-CN", colorScheme: en ? "dark" : "light",
    viewport: en ? { width: 820, height: 540 } : { width: 1100, height: 720 },
  });
  page.setDefaultTimeout(7000);
  const errors = [];
  page.on("pageerror", (e) => errors.push(e.message));
  let sends = 0, active;
  await page.exposeFunction("bridge", (cmd, args) => {
    if (cmd === "sessions") return { sessions: [], unreadable: 0 };
    if (cmd !== "desk_request" || args.req.op !== "teams") return {};
    const { action, id, call, task, version } = args.req;
    if (action === "list") return cli("list");
    if (action === "show") return cli("show", id);
    if (action === "member-history") return cli(action, id, "--call", String(call));
    if (action === "member-cancel") {
      assert.equal(active.version, version);
      assert.equal(active.call, call);
      active.child.kill("SIGINT");
      return null;
    }
    assert.equal(action, "member-say");
    sends++;
    const params = [action, id, task, "--call", String(call), "--version", version];
    if (args.req.after_stop) params.push("--after-stop");
    if (args.req.confirm_settings) params.push("--confirm-settings");
    if (task !== "Stop this request") return cli(...params);
    return new Promise((_, reject) => {
      const child = spawn(binary, ["teams", ...params], { cwd: project, env, timeout: 16000 });
      active = { child, call, version };
      let error = "";
      child.stderr.on("data", chunk => { error += chunk; });
      child.on("error", reject);
      child.on("close", () => { active = null; reject(Error(error)); });
    });
  });
  await page.addInitScript(() => { window.__TAURI__ = { core: { invoke: window.bridge } }; });
  await page.goto(pathToFileURL(resolve("ui/index.html")).href);
  await page.click("#view-teams");
  await page.click(".team-task");
  await page.click(".team-call summary");
  const lead = page.locator(".team-chat .team-input");
  await lead.fill("Unsent lead draft");
  assert.equal(await page.locator(".team-open-member").count(), 0);
  await page.click(".member-followups");
  const dialog = page.locator(".member-history");
  const box = dialog.locator(".member-input");
  const question = en ? "How much does a $100 order cost after discounts?" : "原价 100 元的订单，折扣和优惠券如何计算？";
  await dialog.locator(".original-report").waitFor();
  await box.fill(question);
  const send = dialog.locator(".member-compose .primary");
  await send.click();
  const review = page.locator(".member-confirm");
  await review.waitFor();
  assert((await review.innerText()).includes(question));
  assert.deepEqual(await review.locator(".member-route dd").allInnerTexts(), ["store/review-2", "https://first.example"]);
  assert.equal(await review.locator(".member-settings-note").count(), 0);
  await page.keyboard.press("Escape");
  assert.equal(sends, 0);
  assert.equal(await box.inputValue(), question);
  await send.click();
  await review.locator(".primary").click();
  const reply = dialog.locator(".team-answer");
  await reply.waitFor();
  assert.equal(sends, 1);
  assert.equal(await dialog.locator(".original-report").count(), 0);
  assert.equal(await lead.inputValue(), "Unsent lead draft");
  assert.equal(await box.inputValue(), "");
  assert(await dialog.evaluate(d => [...d.querySelectorAll(".desk-body,.member-turns")].every(n => n.scrollWidth <= n.clientWidth + 1 && n.clientHeight > 0)));
  if (process.env.MEMBER_SCREENSHOTS) {
    await page.mouse.move(0, 0);
    await page.screenshot({ path: resolve("target/opencode-member-" + lang + ".png"), animations: "disabled" });
  }
  const answer = await reply.innerText();
  await dialog.locator(".member-quote").click();
  assert((await lead.inputValue()).endsWith("> " + answer));
  assert.deepEqual(cli("show", job.id), job);
  await page.click(".member-followups");
  await box.fill("Do not repeat");
  await send.click();
  db.exec("UPDATE session_message SET data=json_set(data,'$.text','another follow-up') WHERE id='msg_4'");
  await review.locator(".primary").click();
  await dialog.locator(".desk-error").filter({ hasText: en ? "Nothing sent" : "本次未发送" }).waitFor();
  assert.equal(await box.inputValue(), "Do not repeat");
  assert.equal(db.prepare("SELECT count(*) n FROM session_message").get().n, 6);
  await box.fill("Stop this request");
  await send.click();
  await review.locator(".primary").click();
  const stop = dialog.getByRole("button", { name: en ? "Stop" : "停止", exact: true });
  await stop.waitFor();
  for (let i = 0; i < 100 && db.prepare("SELECT time_busy FROM session_v2").get().time_busy !== 3; i++)
    await new Promise(resolve => setTimeout(resolve, 40));
  assert.equal(db.prepare("SELECT time_busy FROM session_v2").get().time_busy, 3);
  await stop.click();
  await dialog.locator(".member-turn[data-number='2'] small").waitFor();
  assert.equal(await dialog.locator(".member-turn[data-number='2'] .member-quote").count(), 0);
  assert.equal(await box.inputValue(), "");
  assert(await send.isDisabled());
  assert.equal(sends, 3);
  await box.fill("Review only. ".repeat(800));
  await send.click();
  const warning = review.locator(".member-stop-note");
  await warning.waitFor();
  assert(await warning.evaluate(w => w.getBoundingClientRect().bottom <= window.innerHeight &&
    w.getBoundingClientRect().top >= w.parentElement.querySelector(".desk-body").getBoundingClientRect().bottom));
  assert(await review.evaluate(d => d.scrollWidth <= d.clientWidth + 1 &&
    d.querySelector(".primary").getBoundingClientRect().bottom <= window.innerHeight));
  await page.keyboard.press("Escape");
  assert.equal(sends, 3);
  await box.fill(en ? "Only review the discount. Leave the order unchanged." : "只复核折扣计算，别再修改订单。");
  await send.click();
  await warning.waitFor();
  if (process.env.MEMBER_SCREENSHOTS)
    await page.screenshot({ path: resolve("target/opencode-stop-" + lang + ".png"), animations: "disabled" });
  await review.locator(".primary").click();
  await dialog.locator(".member-turn[data-number='3'] .team-answer").waitFor();
  assert.equal(sends, 4);
  assert.equal(await box.inputValue(), "");
  assert.deepEqual(cli("show", job.id), job);
  assert((await lead.inputValue()).endsWith("> " + answer));
  // Mutate the endpoint *during* --version, past the first freshness check.
  const draft = en ? "Check the tax line too." : "再帮我核对一下税额。";
  await box.fill(draft);
  await send.click();
  env.DURING_PROBE = config("first.example", "route-two");
  await review.locator(".primary").click();
  const stale = dialog.locator(".desk-error").filter({ hasText: en ? "settings changed" : "配置已变化" });
  await stale.waitFor();
  delete env.DURING_PROBE;
  assert.equal(await box.inputValue(), draft);
  assert.equal(db.prepare("SELECT count(*) n FROM session_message").get().n, 11);
  await send.click();
  const warningSettings = review.locator(".member-settings-note");
  await warningSettings.waitFor();
  assert.deepEqual(await review.locator(".member-route dd").allInnerTexts(), ["store/review-2", "https://first.example"]);
  // Even an affirmative answer to an earlier warning cannot accept a new host.
  fs.writeFileSync(settings, config("gateway.example", "route-two"));
  await review.locator(".primary").click();
  await stale.waitFor();
  assert.equal(db.prepare("SELECT count(*) n FROM session_message").get().n, 11);
  assert.equal(await box.inputValue(), draft);
  await send.click();
  await warningSettings.waitFor();
  assert.deepEqual(await review.locator(".member-route dd").allInnerTexts(), ["store/review-2", "https://gateway.example"]);
  if (process.env.MEMBER_SCREENSHOTS)
    await page.screenshot({ path: resolve("target/opencode-settings-" + lang + ".png"), animations: "disabled" });
  await review.locator(".primary").click();
  await dialog.locator(".member-turn[data-number='4'] .team-answer").waitFor();
  assert.equal(await box.inputValue(), "");
  const history = () => cli("member-history",job.id,"--call","1");
  assert.equal(history().member_destination.state, "same");
  const version = history().member_version;
  db.exec("UPDATE session_v2 SET model=json_object('providerID','other','id','changed')");
  assert.notEqual(history().member_version, version);
  assert.deepEqual(history().member_destination, { state: "changed", session_model: "other/changed", origin: null });
  db.exec("UPDATE session_v2 SET model=NULL");
  fs.unlinkSync(join(home, ".turnraft", "teams", job.id + ".member-1.destination"));
  assert.equal(history().member_destination.state, "unknown");
  assert.notEqual(history().member_version, version);
  fs.writeFileSync(settings, '{"bad":1,"bad":"fake-secret"}');
  await dialog.locator(".member-nav button").last().click();
  await box.waitFor({ state: "hidden" });
  assert.equal(await dialog.locator(".team-answer").count(), 3);
  assert.equal(history().member_destination.state, "unreadable");
  assert.equal(history().member_version, undefined);
  assert.deepEqual(cli("show", job.id), job);
  db.exec("UPDATE session_v2 SET time_archived=1");
  await dialog.locator(".member-nav button").last().click();
  await box.waitFor({ state: "hidden" });
  await dialog.locator(".team-answer").first().waitFor({state:"detached"});
  assert.deepEqual(errors, []);
  db.close();
  await page.close();
  console.log(lang, "OpenCode member review, private follow-up, draft, quote, stale, stop, continuation, destination checks and archive passed");
}

async function main() {
  const browser = await chromium.launch({
    executablePath: process.env.CHROME_BIN || "/Applications/Google Chrome.app/Contents/MacOS/Google Chrome",
    headless: true,
  });
  try {
    for (const en of [false, true]) await check(browser, en);
  } finally {
    await browser.close();
  }
}
main().catch(e => { console.error(e); process.exitCode = 1; })
  .finally(() => fs.rmSync(root, { recursive: true, force: true }));
