// Desktop → real CLI → isolated OpenCode fixture. The native client and
// loopback model round-trip are tested separately in check_opencode_teams.py.
"use strict";
const assert = require("node:assert/strict");
const fs = require("node:fs");
const { spawnSync } = require("node:child_process");
const { DatabaseSync } = require("node:sqlite");
const { tmpdir } = require("node:os");
const { join, resolve } = require("node:path");
const { pathToFileURL } = require("node:url");
const { chromium } = require("playwright-core");
const binary = resolve(process.argv[2] || "target/debug/turnraft");
const root = fs.realpathSync(fs.mkdtempSync(join(tmpdir(), "turnraft-member-")));

function fixture() {
  if (process.argv[2] === "--version") return console.log("opencode v2.6.7");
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
    const fresh = prompt.startsWith("TURNRAFT MEMBER");
    if (fresh) {
      db.prepare("INSERT INTO session_v2 VALUES (?,?,'bookstore',1,1,2,NULL,NULL,NULL,NULL,NULL)").run(sessionID, process.cwd());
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
    add(2, "assistant", { finish: "stop", time: { completed: 1 } });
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
  const path = join(store, "opencode.db");
  const db = new DatabaseSync(path);
  db.exec("CREATE TABLE session_v2(id PRIMARY KEY,directory,project_id,time_created,time_busy,time_idle,parent_id,workspace_id,fork_session_id,time_archived,revert);" +
    "CREATE TABLE session_message(id PRIMARY KEY,session_id,type,seq,data);" +
    "CREATE TABLE session_part(message_id,session_id,ordinal,type,data)");
  function cli(...args) {
    const proc = spawnSync(binary, ["teams", ...args], {
      cwd: project, encoding: "utf8", timeout: 16000,
      env: { HOME: home, PATH: bin + ":/usr/bin:/bin", LANG: lang, FIXTURE_DB: path },
    });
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
  let sends = 0;
  await page.exposeFunction("bridge", (cmd, args) => {
    if (cmd === "sessions") return { sessions: [], unreadable: 0 };
    if (cmd !== "desk_request" || args.req.op !== "teams") return {};
    const { action, id, call, task, version } = args.req;
    if (action === "list") return cli("list");
    if (action === "show") return cli("show", id);
    if (action === "member-history") return cli(action, id, "--call", String(call));
    assert.equal(action, "member-say");
    sends++;
    return cli(action, id, task, "--call", String(call), "--version", version);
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
  db.exec("UPDATE session_v2 SET time_archived=1");
  await dialog.locator(".member-nav button").last().click();
  await box.waitFor({ state: "hidden" });
  assert.equal(await dialog.locator(".team-answer").count(), 0);
  assert.deepEqual(errors, []);
  db.close();
  await page.close();
  console.log(lang, "OpenCode member review, private follow-up, draft, quote, stale and archived session passed");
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
