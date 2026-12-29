// Real Turnraft CLI and desktop UI, isolated Claude fixture, no Terminal launch.
"use strict";
const assert = require("node:assert/strict");
const { spawnSync } = require("node:child_process");
const fs = require("node:fs");
const { tmpdir } = require("node:os");
const { join, resolve } = require("node:path");
const { pathToFileURL } = require("node:url");
const { chromium } = require("playwright-core");
const binary = resolve(process.argv[2] || "target/debug/turnraft");
const root = fs.realpathSync(
  fs.mkdtempSync(join(tmpdir(), "turnraft-claude-")),
);

function fixture() {
  const fs = require("node:fs");
  const { randomUUID } = require("node:crypto");
  const prompt = fs.readFileSync(0, "utf8");
  const en = process.env.LANG === "en";
  if (prompt.startsWith("TURNRAFT BRIDGE")) {
    const { history } = JSON.parse(prompt.split("\n").at(-1));
    const response =
      history.events.at(-1).type === "report"
        ? {
            type: "reply",
            text: en ? "The totals match." : "已核对，订单总额与预期一致。",
          }
        : {
            type: "delegate",
            to: "claude:2",
            task: en
              ? "Check how discounts stack."
              : "检查会员折扣与优惠券的计算顺序。",
          };
    console.log(JSON.stringify({ protocol: "turnraft/v1", ...response }));
    return;
  }
  const resume = process.argv.includes("--resume");
  const sessionId = process.argv[process.argv.indexOf(resume ? "--resume" : "--session-id") + 1];
  const dir = process.env.HOME + "/.claude/projects/" + process.cwd().replace(/[^a-zA-Z0-9]/g, "-");
  const report = en
    ? "All 12 tests passed."
    : "先应用会员折扣，再扣减优惠券。12 项测试通过。";
  fs.mkdirSync(dir, { recursive: true });
  const uuid = randomUUID(),
    cwd = process.cwd();
  const rows = [
    {
      sessionId,
      cwd,
      uuid,
      parentUuid: null,
      type: "user",
      message: { role: "user", content: prompt },
    },
    {
      sessionId,
      cwd,
      uuid: randomUUID(),
      parentUuid: uuid,
      type: "assistant",
      message: { role: "assistant", content: report, stop_reason: "end_turn" },
    },
  ];
  if (resume) {
    const path = dir + "/" + sessionId + ".jsonl";
    const option = flag => process.argv[process.argv.indexOf(flag) + 1];
    if (!process.argv.includes("--strict-mcp-config") || !process.argv.includes("--disable-slash-commands") ||
        option("--tools") !== (en ? "Read,Glob,Grep,Edit,Write" : "Read,Glob,Grep") ||
        option("--permission-mode") !== (en ? "acceptEdits" : "dontAsk") ||
        option("--output-format") !== "json" || process.argv.includes(prompt)) process.exit(1);
    rows[0].parentUuid = JSON.parse(fs.readFileSync(path, "utf8").trim().split("\n").at(-1)).uuid;
    const result = en ? "The remaining credit expires." : "未抵扣的部分会失效，可以补一条边界测试。";
    rows[1].message.content = result;
    fs.appendFileSync(path, rows.map(r => JSON.stringify(r) + "\n").join(""));
    console.log(JSON.stringify({type:"result",subtype:"success",session_id:sessionId,is_error:false,result}));
    return;
  }
  const fail = process.env.TEST_FAILURE === "1";
  if (fail) {
    const last = rows.at(-1);
    last.isApiErrorMessage = true;
    last.message.content = "internal API diagnostic";
    last.message.stop_reason = "stop_sequence";
  }
  fs.writeFileSync(
    dir + "/" + sessionId + ".jsonl",
    rows.map((r) => JSON.stringify(r) + "\n").join(""),
  );
  if (fail) {
    console.error("There is an issue with the selected model");
    process.exitCode = 1;
  } else console.log(report);
}

async function check(browser, en, failed) {
  const home = join(root, (en ? "en" : "zh") + (failed ? "-failed" : ""));
  const project = join(home, "bookstore");
  const bin = join(home, "bin");
  fs.mkdirSync(project, { recursive: true });
  fs.mkdirSync(bin);
  fs.writeFileSync(
    join(bin, "claude"),
    "#!" + process.execPath + "\n(" + fixture.toString() + ")();\n",
    { mode: 0o700 },
  );
  const settings = join(project, ".claude/settings.json");
  fs.mkdirSync(join(project, ".claude"));
  const config = (suffix) => JSON.stringify({ model: "sonnet", env: {
    ANTHROPIC_BASE_URL: "https://demo.example/" + suffix + "?api_key=private-key",
    ANTHROPIC_AUTH_TOKEN: "private-token",
  }});
  fs.writeFileSync(settings, config("route-one"));
  function cli(...args) {
    const out = spawnSync(binary, ["teams", ...args], {
      cwd: project,
      encoding: "utf8",
      timeout: 15000,
      env: {
        HOME: home,
        PATH: bin + ":/usr/bin:/bin",
        LANG: en ? "en" : "zh",
        TEST_FAILURE: failed ? "1" : "0",
      },
    });
    if (args[0] === "member-say" && out.status) throw Error(out.stderr);
    assert.equal(
      out.status,
      failed && args[0] === "chat" ? 1 : 0,
      out.stderr + out.stdout.slice(-640),
    );
    return JSON.parse(out.stdout.replaceAll(project, "/work/bookstore"));
  }
  const team = cli(
    "create",
    en ? "Checkout" : "结算流程复核",
    "--workspace",
    project,
    "--lead",
    "claude",
    "--members",
    "claude:2",
    ...(en ? ["--write", "claude:2"] : []),
  );
  const job = cli(
    "chat",
    team.id,
    en ? "Check the totals." : "请让同事复核订单总额。",
    "--auto",
  );
  const { id: session, write } = job.chat.claude_threads[1];
  assert.equal(write, en);
  const page = await browser.newPage({
    locale: en ? "en-US" : "zh-CN",
    colorScheme: en ? "dark" : "light",
    viewport: en ? { width: 820, height: 540 } : { width: 1100, height: 720 },
  });
  const opened = [],
    errors = [];
  page.on("pageerror", (e) => errors.push(e.message));
  page.setDefaultTimeout(6000);
  await page.exposeFunction("bridge", (cmd, args) => {
    if (cmd === "sessions") return { sessions: [], unreadable: 0 };
    if (cmd === "resume_claude_member") {
      opened.push(args);
      if (opened.length === 1)
        throw new Error("Claude Code session may be active");
      return null;
    }
    if (cmd !== "desk_request" || args.req.op !== "teams") return {};
    const { action, id, call } = args.req;
    if (action === "list") return cli("list");
    if (action === "show") return cli("show", id);
    if (action === "member-say") {
      const {task, version, after_stop, confirm_settings} = args.req;
      return cli(action, id, "--call", String(call), task, "--version", version,
        ...(after_stop ? ["--after-stop"] : []), ...(confirm_settings ? ["--confirm-settings"] : []));
    }
    assert.equal(action, "member-history");
    return cli(action, id, "--call", String(call));
  });
  await page.addInitScript(() => {
    Object.defineProperty(navigator, "platform", { value: "MacIntel" });
    window.__TAURI__ = { core: { invoke: window.bridge } };
  });
  await page.goto(pathToFileURL(resolve("ui/index.html")).href);
  await page.click("#view-teams");
  await page.click(".team-task");
  if (failed) {
    assert.equal(job.state, "failed");
    await page.waitForSelector(".team-call[open] .team-resume-note");
    await page.waitForSelector(".team-reassign");
    assert.equal(await page.locator(".team-report").count(), 0);
    if (process.env.MEMBER_SCREENSHOTS) {
      await page.screenshot({
        path: resolve("target/claude-recovery-" + (en ? "en" : "zh") + ".png"),
        animations: "disabled",
      });
    }
  } else await page.click(".team-call summary");
  const links = page.locator(".team-member-links");
  const open = links.locator(".team-open-member");
  await open.waitFor();
  assert.equal(await links.locator(".check-codex").count(), 0);
  assert((await links.innerText()).includes(session.slice(0, 8)));
  await open.click();
  const dialog = page.locator(".desk-sheet[open]");
  assert(
    (await dialog.innerText()).includes(
      en ? "approved automatically" : "只启用文件读取和搜索",
    ),
  );
  await page.keyboard.press("Escape");
  assert.equal(opened.length, 0);
  await open.click();
  await dialog.locator(".primary").click();
  await dialog.getByText(en ? /workspace is busy/ : /正在使用/).waitFor();
  await dialog.locator(".primary").click();
  await dialog.waitFor({ state: "hidden" });
  assert.equal(opened.length, 2);
  for (const args of opened)
    assert.deepEqual(args, {
      run: job.id,
      call: 1,
      session,
      workspace: "/work/bookstore",
      write,
    });
  const path = join(home, ".claude/projects", project.replace(/[^a-zA-Z0-9]/g, "-"), session + ".jsonl");
  const lead = page.locator(".team-chat .team-input");
  const note = en ? "Preserve my draft" : "保留主对话草稿";
  await lead.fill(note);
  await links.locator(".member-followups").click();
  const panel = page.locator(".member-history[open]");
  const box = panel.locator(".member-input");
  const send = panel.locator(".member-compose .primary");
  const review = page.locator(".member-confirm[open]");
  const task = en ? "What happens to the remaining credit?" : "没抵扣完的金额怎么处理？";
  await box.fill(task);
  await send.click();
  await review.waitFor();
  assert.equal(await review.locator(".member-stop-note").count(), Number(failed));
  assert.deepEqual(await review.locator(".member-route dd").allTextContents(), ["sonnet", "https://demo.example"]);
  assert.doesNotMatch(await review.innerText(), /route-one|private-key|private-token/);
  const untouched = fs.readFileSync(path, "utf8");
  fs.writeFileSync(settings, config("route-two"));
  await review.locator(".primary").click();
  await panel.locator(".desk-error").filter({hasText: en ? "Nothing sent" : "本次未发送"}).waitFor();
  assert.equal(await box.inputValue(), task);
  assert.equal(fs.readFileSync(path, "utf8"), untouched);
  await send.click();
  await review.waitFor();
  assert(await review.locator(".desk-body").evaluate(n => n.scrollHeight <= n.clientHeight + 1));
  if (process.env.MEMBER_SCREENSHOTS && failed)
    await page.screenshot({path: resolve("target/claude-confirm-" + (en ? "en" : "zh") + ".png"), animations: "disabled"});
  await review.locator(".primary").click();
  await panel.locator(".member-turn .team-answer").waitFor();
  assert.equal(await box.inputValue(), "");
  assert.equal(await lead.inputValue(), note);
  if (process.env.MEMBER_SCREENSHOTS && !failed)
    await page.screenshot({path: resolve("target/claude-member-" + (en ? "en" : "zh") + ".png"), animations: "disabled"});
  assert.equal(cli("member-history", job.id, "--call", "1").member_destination.state, "same");
  assert.deepEqual(cli("show", job.id), job);
  assert(await panel.evaluate(d => [d,...d.querySelectorAll(".desk-body,.member-nav,.member-compose")].every(n => n.scrollWidth <= n.clientWidth+1) && d.getBoundingClientRect().bottom <= innerHeight));
  await page.keyboard.press("Escape");
  const original = fs.readFileSync(path, "utf8");
  const reply = en
    ? "It stays at zero."
    : "最低为零，优惠券的剩余金额不会转为余额。";
  let parentUuid = JSON.parse(original.trim().split("\n").at(-1)).uuid;
  for (const type of ["user", "assistant"]) {
    const uuid = require("node:crypto").randomUUID();
    const content =
      type === "user"
        ? en
          ? "What if the coupon exceeds the subtotal?"
          : "优惠券金额超过小计时呢？"
        : reply;
    fs.appendFileSync(
      path,
      JSON.stringify({
        uuid,
        parentUuid,
        type,
        cwd: project,
        sessionId: session,
        message: { role: type, content, stop_reason: "end_turn" },
      }) + "\n",
    );
    parentUuid = uuid;
  }
  await links.locator(".member-followups").click();
  await dialog.getByText(reply).waitFor();
  assert(!/Codex|internal API diagnostic/.test(await dialog.innerText()));
  if (process.env.MEMBER_SCREENSHOTS && !failed)
    await page.screenshot({
      path: resolve("target/claude-followups-" + (en ? "en" : "zh") + ".png"),
      animations: "disabled",
    });
  await dialog.locator(".member-quote").last().click();
  const draft = await page.locator(".team-chat .team-input").inputValue();
  assert(draft.includes(note) && draft.includes("Claude Code 2") && draft.endsWith("> " + reply));
  assert.deepEqual(cli("show", job.id), job);
  assert.deepEqual(errors, []);
  await page.close();
  console.log(
    en ? "en" : "zh",
    failed
      ? "Claude failure, retained link, Terminal review and explicit quote passed"
      : "Claude member links, Terminal review and local quoting passed",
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
    for (const en of [false, true]) {
      await check(browser, en, false);
      await check(browser, en, true);
    }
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
