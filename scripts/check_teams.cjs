// Exercise the desktop collaboration UI through the real Turnraft CLI. All
// agent processes below are local fixtures running in a disposable home.
"use strict";
const assert = require("node:assert/strict");
const { spawnSync } = require("node:child_process");
const fs = require("node:fs");
const { tmpdir } = require("node:os");
const { join, resolve } = require("node:path");
const { pathToFileURL } = require("node:url");
const { chromium } = require("playwright-core");

const binary = resolve(process.argv[2] || "target/debug/turnraft");
const root = fs.realpathSync(fs.mkdtempSync(join(tmpdir(), "turnraft-teams-")));
async function check(browser, en) {
  const home = join(root, en ? "en" : "zh");
  const project = join(home, "bookstore");
  const bin = join(home, "bin");
  const duty = en ? "Refund audit" : "退款复核";
  const task = en ? "Check whether retrying a partial refund can restore the coupon twice."
    : "检查部分退款重试时，同一张优惠券是否会返还两次。";
  const reply = en ? "The replacement verified the refund." : "接手的成员已核对退款。";
  fs.mkdirSync(project, { recursive: true });
  fs.mkdirSync(bin);
  for (const [name, body] of Object.entries({
    opencode: `if [ "$1" = --version ]; then echo "3.0.0"; exit 0; fi
exit 1`,
    qodercli: `cat >"$HOME/lead"
if grep -q '^TURNRAFT SUMMARY' "$HOME/lead"; then
  if grep -q '"unreported"' "$HOME/lead"; then
    echo "Checkout verified. Refunds remain unverified."
  else
    echo "Ready to merge."
  fi
elif test -f "$HOME/replacement"; then
  if grep -q '"type":"report"' "$HOME/lead"; then
    echo '${JSON.stringify({protocol:"turnraft/v1", type:"reply", text:reply})}'
  else
    echo '${JSON.stringify({protocol:"turnraft/v1", type:"invite", agent:"claude", role:duty, task})}'
  fi
elif test -f "$HOME/partial"; then
  if grep -q '"type":"report"' "$HOME/lead"; then
    printf '%s\\n' '{"protocol":"turnraft/v1","type":"delegate","to":"claude","task":"${en ? "Check partial refunds." : "核对部分退款时优惠券金额的分摊。"}"}'
  else
    printf '%s\\n' '{"protocol":"turnraft/v1","type":"delegate","to":"codex:2","task":"${en ? "Check the checkout tests." : "检查结算测试和折扣抵扣顺序。"}"}'
  fi
elif grep -q '^TURNRAFT PLAN' "$HOME/lead"; then
  echo '{"assignments":[{"agent":"codex:2","task":"Check the totals."}]}'
elif grep -Eq '^TURNRAFT FINAL|"type":"report"' "$HOME/lead"; then
  echo "Model timed out" >&2
  exit 1
else
  echo '{"protocol":"turnraft/v1","type":"delegate","to":"claude","task":"${en ? "Check the checkout tests." : "检查优惠券抵扣与会员折扣的结算顺序，报告测试结果。"}"}'
fi`,
    claude: `cat >/dev/null
echo "There's an issue with the selected model (sample-1)." >&2
exit 1`,
    codex: `cat > "$HOME/member"
if test "$TEST_LANG" = zh; then
  echo "结算测试全部通过。会员折扣先计算，优惠券在折后抵扣。"
else
  echo "All tests passed. The membership discount is applied before the coupon."
fi`,
  }))
    fs.writeFileSync(
      join(bin, name),
      '#!/bin/sh\nset -eu\necho "' +
        name +
        ' $*" >> "$HOME/log"\n' +
        body +
        "\n",
      { mode: 0o700 },
    );
  function cli(...args) {
    const result = spawnSync(binary, ["teams", ...args], {
      env: { HOME: home, PATH: bin + ":/usr/bin:/bin", TURNRAFT_CODEX_CHAT: "exec", TEST_LANG: en ? "en" : "zh" },
      cwd: project,
      encoding: "utf8",
      timeout: 12000,
    });
    if (result.error) throw result.error;
    if (!result.stdout) throw new Error(result.stderr);
    const job = JSON.parse(result.stdout);
    if (result.status !== 0 && job.state !== "failed")
      throw new Error(result.stderr);
    return job;
  }
  const team = cli(
    "create",
    en ? "Checkout" : "结算流程复核",
    "--workspace",
    project,
    "--lead",
    "qoder-cli",
    "--members",
    "claude,codex:2",
    "--write",
    "codex:2",
  );
  const page = await browser.newPage({
    locale: en ? "en-US" : "zh-CN",
    colorScheme: en ? "dark" : "light",
    viewport: en ? { width: 820, height: 540 } : { width: 1136, height: 744 },
  });
  const errors = [];
  page.on("pageerror", (e) => errors.push(e.message));
  // The exposed bridge can wait for the CLI's 12s timeout inside a click.
  page.setDefaultTimeout(15000);
  await page.exposeFunction("bridge", (cmd, args) => {
    if (cmd === "sessions") return { sessions: [], unreadable: 0 };
    if (cmd !== "desk_request" || args.req.op !== "teams") return {};
    const { action, id, version, to, task, auto } = args.req;
    if (action === "list" || action === "show") {
      const data = action === "list" ? cli("list") : cli("show", id);
      return JSON.parse(JSON.stringify(data).replaceAll(project, "/work/bookstore"));
    }
    if (action === "chat") {
      assert.equal(id, team.id);
      assert(auto);
      return cli("chat", id, task, "--auto");
    }
    if (action === "reassign")
      return cli(action, id, "--to", to, "--version", version,
        ...(args.req.role ? ["--role", args.req.role] : []));
    if (action === "dismiss")
      return cli(action, id, "--member", args.req.member, "--version", version);
    if (action === "approve" || action === "summarize")
      return cli(action, id, "--version", version,
        ...(args.req.invite ? ["--invite"] : []),
        ...(args.req.allow_write ? ["--allow-write"] : []),
        ...(args.req.skip_call ? ["--skip-call", String(args.req.skip_call)] : []));
    throw new Error("Unexpected action " + action);
  });
  await page.addInitScript(() => {
    window.__TAURI__ = { core: { invoke: window.bridge } };
  });
  await page.goto(pathToFileURL(resolve("ui/index.html")).href);
  await page.click("#view-teams");
  const input = page.locator(".team-input");
  await input.fill(
    en ? "Please review the checkout tests." : "请安排一位成员复核结算逻辑。",
  );
  await page.locator(".team-buttons input").check();
  await page.locator(".team-buttons .primary").click();
  const retry = page.locator(".team-reassign");
  await retry.waitFor();
  assert.equal(await input.inputValue(), "");
  assert.equal(await page.locator(".team-buttons input").isChecked(), false);
  assert(
    (await page.locator(".team-failure .problem").textContent()).includes(
      en ? "Model unavailable" : "当前模型不可用",
    ),
  );
  await page.click(".team-failure summary");
  assert(
    (await page.locator(".team-failure details").innerText()).includes(
      "sample-1",
    ),
  );
  await page.click(".team-failure summary");
  if (process.env.TEAM_SCREENSHOTS)
    await page.screenshot({
      path: join("target", en ? "team-failure-en.png" : "team-failure-zh.png"),
    });
  const draft = en ? "Draft follow-up" : "再检查一下部分退款。";
  await input.fill(draft);
  await page.click("#view-find");
  await page.click("#view-teams");
  await retry.waitFor();
  assert.equal(await input.inputValue(), draft);
  await retry.getByRole("combobox").click();
  await page.getByRole("option", { name: /Codex 2/ }).click();
  await retry
    .getByRole("button", { name: en ? "Reassign" : "重新指派" })
    .click();
  const approve = page.locator(".team-call .primary");
  await approve.waitFor();
  const calls = () =>
    fs.readFileSync(join(home, "log"), "utf8").trim().split("\n");
  assert.equal(calls().length, 2);
  assert(!(await retry.count()));
  assert.equal(await input.inputValue(), draft);
  assert(
    (await page.locator(".team-call[open]").innerText()).includes(
      en ? "Write" : "可写",
    ),
  );
  if (process.env.TEAM_SCREENSHOTS)
    await page.screenshot({
      path: join("target", en ? "team-review-en.png" : "team-review-zh.png"),
    });
  await approve.click();
  const recover = page.locator(".team-summary-recovery button");
  await recover.waitFor();
  assert.equal(calls().length,4);
  assert.equal(await retry.count(),0);
  const previous = cli("show",cli("list").jobs[0].id);
  assert.equal(previous.summary_reports,1);
  assert.equal(previous.chat.events.at(-2).from,"codex:2");
  await recover.click();
  const dialog = page.locator(".team-summary-review[open]");
  await dialog.waitFor();
  assert.equal(await dialog.locator("details").count(),1);
  assert.equal(await dialog.locator(".team-summary-request p").textContent(), previous.task);
  await dialog.locator("summary").click();
  assert((await dialog.innerText()).includes(previous.chat.events.at(-2).text));
  assert(await dialog.evaluate((d)=>d.clientWidth>=d.scrollWidth && d.clientHeight>=d.scrollHeight));
  if (process.env.SUMMARY_SCREENSHOTS)
    await page.screenshot({
      path: join("target",en ? "team-summary-en.png" : "team-summary-zh.png"),
      animations:"disabled",
    });
  await page.keyboard.press("Escape");
  await dialog.waitFor({state:"hidden"});
  assert.equal(calls().length,4);
  assert.equal(await input.inputValue(),draft);
  await recover.click();
  await dialog.locator("button.primary").click();
  await page.getByText("Ready to merge.").waitFor();
  assert.equal(await recover.count(),0);
  assert.equal(calls().length,5);
  assert(calls()[4].startsWith("qodercli ") && !calls()[4].includes("Write"));
  const material = JSON.parse(fs.readFileSync(join(home,"lead"),"utf8").trim().split("\n").at(-1));
  assert.equal(material.reports[0].result,previous.chat.events.at(-2).text);
  assert.equal(material.reports[0].call,2);
  assert.equal(material.reports.length,1);
  assert.equal(material.request,previous.task);
  assert(!JSON.stringify(material).includes("Model timed out"));
  assert.equal(await page.locator(".team-member-links").count(), 0);
  assert(calls()[2].includes("workspace-write"));
  assert.equal(await input.inputValue(), draft);
  assert.equal(cli("list").jobs.length, 1);
  const second = cli(
    "create", "Plan", "--workspace", project, "--lead", "qoder-cli",
    "--members", "codex:2", "--write", "qoder-cli",
  );
  const planned = cli("plan", second.id, "Check order totals", "--auto");
  assert.equal(planned.summary_reports, 1);
  const before = calls().length;
  await page.reload();
  await page.click("#view-teams");
  await page.locator(".team-task").filter({ hasText: planned.task }).click();
  await recover.click();
  assert.equal(await dialog.locator(".team-summary-request p").textContent(), planned.task);
  await dialog.locator("button.primary").click();
  await page.getByText("Ready to merge.", { exact: true }).waitFor();
  assert.equal(calls().length, before + 1);
  assert.equal(cli("show", planned.id).state, "done");

  fs.writeFileSync(join(home, "partial"), "");
  const request = en ? "Review checkout and refunds." : "请分别核对结算顺序和部分退款。";
  const partial = cli("chat", team.id, request, "--auto");
  assert.equal(partial.summary_missing_call, 2);
  assert.equal(partial.reassignable_call, 2);
  const prior = calls().length;
  await page.reload();
  await page.click("#view-teams");
  await page.locator(".team-task").filter({hasText: request}).click();
  await retry.waitFor();
  await input.fill(draft);
  await recover.click();
  await dialog.waitFor();
  const missing = dialog.locator(".team-unreported");
  assert.match(await missing.innerText(), /Claude Code/);
  assert.match(await missing.innerText(), /#2/);
  assert.equal(await missing.locator(".team-text").innerText(), partial.chat.events[3].task);
  assert.doesNotMatch(await dialog.innerText(), /sample-1/);
  assert.equal(await dialog.locator("details").count(), 1);
  assert.match(await dialog.locator("button.primary").innerText(), /#2/);
  assert(await dialog.evaluate(d => [d, d.querySelector(".desk-body"), d.querySelector(".team-unreported")]
    .every(n => n.scrollWidth <= n.clientWidth + 1) && d.scrollHeight <= d.clientHeight + 1));
  const visibleCosts = () => dialog.evaluate(d => {
    const cost = d.querySelector(".caution").getBoundingClientRect();
    const confirm = d.querySelector("button.primary").getBoundingClientRect();
    return cost.top >= d.getBoundingClientRect().top && cost.bottom <= confirm.top && confirm.bottom <= innerHeight;
  });
  assert(await visibleCosts());
  await dialog.locator("summary").click();
  assert(await visibleCosts());
  await dialog.locator("summary").click();
  if (process.env.SUMMARY_SCREENSHOTS) {
    await page.mouse.move(0, 0);
    await page.screenshot({
      path: join("target", en ? "team-partial-en.png" : "team-partial-zh.png"),
      animations: "disabled",
    });
  }
  await page.keyboard.press("Escape");
  assert.equal(calls().length, prior);
  assert.equal(await input.inputValue(), draft);
  await recover.click();
  await dialog.locator("button.primary").click();
  await page.locator(".team-partial").waitFor();
  assert.match(await page.locator(".team-partial").innerText(), /#2/);
  assert.equal(calls().length, prior + 1);
  assert(calls().at(-1).startsWith("qodercli "));
  assert.equal(await input.inputValue(), draft);
  assert.equal(await retry.count(), 0);
  assert.equal(await recover.count(), 0);
  const finished = cli("show", partial.id);
  assert.equal(finished.chat.events.at(-1).skipped_call, 2);
  assert.equal(finished.chat.events.filter(e => e.type === "report").length, 1);
  const payload = JSON.parse(fs.readFileSync(join(home,"lead"),"utf8").trim().split("\n").at(-1));
  assert.equal(payload.unreported.call, 2);
  assert.equal(payload.reports.length, 1);
  assert(!JSON.stringify(payload).includes("sample-1"));
  const unsupported = cli(
    "create", "Compatibility", "--workspace", project, "--lead", "opencode",
    "--members", "opencode:2",
  );
  const invalid = cli("chat", unsupported.id, "Version check");
  assert.equal(invalid.state, "failed");
  await page.reload();
  await page.click("#view-teams");
  await page.locator(".team-task").filter({ hasText: invalid.task }).click();
  const hint = page.locator(".team-failure .problem");
  await hint.waitFor();
  assert((await hint.innerText()).includes(en ? "task was not sent" : "本次未发送任务"));
  assert((await hint.innerText()).includes("opencode --version"));
  assert.deepEqual(calls().filter((line) => line.startsWith("opencode ")), ["opencode --version"]);

  // The only helper failed with a write grant. Removing it must leave an
  // explicit, read-only path to invite a new instance in the original chat.
  fs.writeFileSync(join(home, "replacement"), "");
  const solo = cli("create", en ? "Bookstore" : "书店结算", "--workspace", project, "--lead", "qoder-cli");
  const prompt = en ? "Find a reviewer for refund retries." : "找一位成员复核退款重试流程。";
  const proposal = cli("chat", solo.id, prompt);
  const failed = cli("approve", proposal.id, "--version", proposal.version, "--invite", "--allow-write");
  const sinceFailure = calls().length;
  assert.equal(failed.state, "failed");
  assert.equal(failed.chat.guests["claude:sub1"].write, true);
  await page.reload();
  await page.click("#view-teams");
  await page.locator(".team-task").filter({hasText:prompt}).click();
  await input.fill(draft);
  const invite = retry.locator(".team-invite-replacement");
  await invite.click();
  const sheet = page.locator(".team-replacement[open]");
  const choices = sheet.getByRole("radio");
  const responsibility = sheet.getByRole("textbox");
  const next = sheet.locator("button.primary");
  assert.deepEqual(await choices.evaluateAll(nodes => nodes.map(node => node.value)), failed.reassign_clients);
  assert.equal(await sheet.locator(".team-task-copy").textContent(), task);
  assert.equal(await responsibility.inputValue(), duty);
  assert(await next.isDisabled());
  await page.keyboard.press("Escape");
  assert.equal(calls().length, sinceFailure);
  assert.equal(await input.inputValue(), draft);
  await page.click(".team-dismiss");
  await page.click("dialog[open] button.primary");
  await page.locator(".team-guests").waitFor({state:"hidden"});
  await invite.waitFor();
  assert.equal(await retry.getByRole("combobox").count(), 0);
  await invite.click();
  const codex = sheet.getByRole("radio", {name:"Codex", exact:true});
  await codex.press("Space");
  assert(await codex.isChecked());
  for (const invalid of ["   ", "猫".repeat(121), "audit\trole"]) {
    await responsibility.fill(invalid);
    assert(await next.isDisabled());
  }
  await responsibility.fill("🛶".repeat(120));
  assert(await next.isEnabled());
  const role = en ? "Coupon verification" : "优惠券验证";
  await responsibility.fill(role);
  assert(await sheet.evaluate(node => [node, node.querySelector(".desk-body")].every(d =>
    d.scrollWidth <= d.clientWidth + 1) && node.querySelector(".primary").getBoundingClientRect().bottom <= innerHeight));
  if (process.env.TEAM_SCREENSHOTS) {
    await page.mouse.move(0, 0);
    await page.screenshot({
      path: join("target", en ? "team-replacement-en.png" : "team-replacement-zh.png"),
      animations: "disabled",
    });
  }
  await next.click();
  const pending = page.locator(".team-guest-pending");
  await pending.waitFor();
  assert(await pending.locator('input[value="read"]').isChecked());
  assert.equal(await pending.getByRole("radio").count(), 3);
  assert((await pending.innerText()).includes(role));
  assert.equal(await input.inputValue(), draft);
  const queued = cli("show", failed.id);
  assert.equal(queued.state, "review");
  assert.deepEqual(queued.chat.events.at(-1), {type:"delegate", call:2, to:"codex:sub2", task, retry_of:1});
  assert.equal(calls().length, sinceFailure);
  await pending.locator("button.primary").click();
  await page.getByText(reply, {exact:true}).waitFor();
  const completed = cli("show", failed.id);
  assert.deepEqual(completed.chat.guests, {"codex:sub2": {role,write:false}});
  assert.equal(completed.chat.events.at(-2).from, "codex:sub2");
  assert.equal(calls().length, sinceFailure + 2);
  assert.match(calls()[sinceFailure], /^codex .*read-only/);
  assert.match(calls().at(-1), /^qodercli /);
  assert.equal(await input.inputValue(), draft);
  assert.equal(await retry.count(), 0);
  console.log(en ? "en" : "zh", "replacement after removal, explicit role, review, permissions and original lead passed");
  assert.deepEqual(errors, []);
  await page.close();
  console.log(
    en ? "en" : "zh",
    "member recovery, draft, explicit approval, single execution, partial and complete summary recovery passed",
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
