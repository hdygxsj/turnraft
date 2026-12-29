// An isolated first launch followed by real CLI scans of synthetic session roots.
"use strict";
const assert = require("node:assert/strict");
const { execFileSync } = require("node:child_process");
const fs = require("node:fs");
const { tmpdir } = require("node:os");
const { join, resolve } = require("node:path");
const { pathToFileURL } = require("node:url");
const { chromium } = require("playwright-core");
const bin = resolve(process.argv[2] || "target/debug/turnraft");
const root = fs.realpathSync(fs.mkdtempSync(join(tmpdir(), "turnraft-scan-")));

async function check(browser, zh) {
  const lang = zh ? "zh" : "en";
  const home = join(root, lang);
  fs.mkdirSync(home);
  const project = join(home, "bookstore");
  const dir = join(home, ".codex/sessions/2026/06/15");
  const id = "019d23a1-420b-70ea-8105-c4778365fe72";
  const duplicate = join(dir, "rollout-b-" + id + ".jsonl");
  const db = join(home, "private-db");
  const env = { HOME: home, PATH: "/usr/bin:/bin", TURNRAFT_OPENCODE_DB: db };
  const cli = (...args) => JSON.parse(execFileSync(bin, [...args, "--json"], {
    cwd: home, env, timeout: 15000,
  }));
  const page = await browser.newPage({
    locale: zh ? "zh-CN" : "en-US", colorScheme: zh ? "light" : "dark",
    viewport: { width: zh ? 1060 : 820, height: zh ? 670 : 540 },
  });
  const errors = [], calls = [];
  let fail = false, failDemo = false, bundled = false;
  const command = "'/Applications/Turnraft.app/Contents/Helpers/turnraft' demo --language " + lang;
  page.on("pageerror", e => errors.push(e.message));
  page.setDefaultTimeout(5000);
  await page.exposeFunction("bridge", (cmd, args) => {
    calls.push(cmd);
    if (cmd === "sessions") {
      if (fail) throw new Error("fixture unavailable");
      return cli("list");
    }
    if (cmd === "copy_demo") {
      if (failDemo) throw new Error("private temporary path");
      assert.deepEqual(Object.keys(args).sort(), ["chinese", "dryRun", "from"]);
      assert.equal(args.chinese, zh);
      return cli("demo", "--from", args.from, "--language", lang, ...(args.dryRun ? ["--dry-run"] : []));
    }
    if (cmd === "diagnostics") return cli("doctor");
    if (cmd === "bundled_cli_demo") {
      assert.deepEqual(args, { chinese: zh });
      return bundled ? command : null;
    }
    if (cmd === "preview") return cli("preview", args.key);
    if (cmd === "preview_project")
      return cli("copy-project", project, "--to", "claude", "--dry-run",
        ...args.keys.flatMap(key => ["--only", key])).items;
    return {};
  });
  await page.addInitScript(() => {
    window.__TAURI__ = { core: { invoke: window.bridge, Channel: class {} } };
    Object.defineProperty(navigator, "clipboard", {
      value: { writeText: async text => { window.reportCopy = text; } },
    });
  });
  const shot = async name => page.screenshot({ path: "target/" + name + "-" + lang + ".png", animations: "disabled" });
  const notice = page.locator("#notice-actions");
  await page.goto(pathToFileURL(resolve("ui/index.html")).href);
  await notice.locator(".primary").waitFor();
  assert.match(await page.locator("#detail").innerText(), /Codex/);
  assert.equal(calls.includes("diagnostics"), false);
  await shot("first-launch");
  const demo = page.locator(".copy-demo[open]");
  await notice.locator(".open-demo").click();
  await demo.locator(".demo-chat").waitFor();
  assert.equal(await demo.locator(".demo-line").count(), 4);
  assert.deepEqual(await demo.locator(".demo-route .badge").allTextContents(),["Codex","Claude Code"]);
  await shot("demo-preview");
  for (const reverse of [false,true]) {
    if (reverse) {
      await demo.locator(".demo-swap").click();
      await demo.locator(".demo-route .badge").first().filter({ hasText: "Claude Code" }).waitFor();
    }
    await demo.getByRole("button", { name: zh ? "复制并校验" : "Copy and verify" }).click();
    await demo.locator(".demo-status.verified").waitFor();
    assert.match(await demo.innerText(), /15/);
    assert.equal(await demo.locator(".demo-line.assistant img." + (reverse ? "codex" : "claude")).count(), 2);
    if (!reverse) await shot("demo-copy");
    await demo.locator(".primary").click();
    await demo.locator(".demo-fields").waitFor();
    assert.deepEqual(await demo.locator(".demo-fields tbody tr:last-child td").allTextContents(), ["80 CNY", "80 CNY"]);
    if (!reverse) await shot("demo-tools");
    await demo.getByRole("button", {name: zh ? "返回对话" : "Back to chat"}).waitFor();
    await demo.locator(".demo-raw summary").click();
    const panes = demo.locator(".demo-panes pre");
    await panes.first().waitFor();
    const types = await panes.allTextContents();
    assert.match(types[Number(reverse)], /function_call_output/);
    assert.match(types[Number(!reverse)], /tool_result/);
    assert(!types.join("").includes(home));
    assert(await demo.evaluate(d => d.getBoundingClientRect().bottom <= innerHeight &&
      [...d.querySelectorAll(".desk-body, pre")].every(n=>n.scrollWidth <= n.clientWidth+1)));
    await demo.locator(".primary").click();
    assert.equal(await demo.locator(".demo-tools[open]").count(), 0);
  }
  await page.keyboard.press("Escape");
  await demo.waitFor({state:"detached"});
  assert.deepEqual(fs.readdirSync(home), []);
  assert.equal(calls.filter(c=>c==="copy_demo").length,4);
  await notice.getByRole("button", { name: zh ? "环境诊断" : "Diagnostics" }).click();
  await page.locator(".diagnostic-table").waitFor();
  const diagnostics = page.locator(".diagnostics[open]");
  const recheck = diagnostics.getByRole("button", { name: zh ? "重新检查" : "Check again" });
  assert.equal(await diagnostics.locator(".diagnostic-cli").count(), 0);
  bundled = true;
  env.CODEX_HOME = "private-relative";
  env.CLAUDE_CONFIG_DIR = join(home, "private-absolute");
  await recheck.click();
  await diagnostics.locator(".diagnostic-warning").waitFor();
  assert.equal(await diagnostics.locator("tr:has(.relative) code").innerText(), "CODEX_HOME");
  assert.equal(await diagnostics.locator(".diagnostic-env").count(), 3);
  assert(await diagnostics.locator(".desk-body").evaluate(b => b.scrollWidth <= b.clientWidth));
  assert(await diagnostics.locator(".diagnostic-table").evaluate(table =>
    table.rows.length === 8 &&
    table.getBoundingClientRect().bottom <= table.closest(".desk-body").getBoundingClientRect().bottom));
  await page.mouse.move(0, 0);
  await shot("storage-roots");
  await diagnostics.getByRole("button", { name: zh ? "复制诊断报告" : "Copy report" }).click();
  const copied = await page.evaluate(() => window.reportCopy);
  assert.deepEqual(JSON.parse(copied), cli("doctor"));
  assert(!copied.includes(home) && !copied.includes("private"));
  assert(!(await diagnostics.innerText()).includes("private"));
  delete env.CODEX_HOME;
  delete env.CLAUDE_CONFIG_DIR;
  await recheck.click();
  await diagnostics.locator(".diagnostic-table").waitFor();
  await shot("diagnostics");
  const details = diagnostics.locator(".diagnostic-cli");
  assert(!(await details.locator("code").isVisible()));
  await details.locator("summary").focus();
  await page.keyboard.press("Enter");
  await details.locator("code").waitFor();
  assert.equal(await details.locator("code").textContent(), command);
  assert(await diagnostics.locator(".desk-body").evaluate(b => b.scrollWidth <= b.clientWidth));
  await page.waitForFunction(() => {
    const section = document.querySelector(".diagnostic-cli");
    const panel = section.closest(".desk-body").getBoundingClientRect();
    const box = section.getBoundingClientRect();
    return box.top >= panel.top && box.bottom <= panel.bottom + 1;
  });
  await shot("bundled-cli");
  await details.getByRole("button").click();
  assert.equal(await page.evaluate(() => window.reportCopy), command);
  await diagnostics.getByRole("button", { name: zh ? "复制诊断报告" : "Copy report" }).click();
  assert.deepEqual(JSON.parse(await page.evaluate(() => window.reportCopy)), cli("doctor"));
  bundled = false;
  await recheck.click();
  await diagnostics.locator(".diagnostic-table").waitFor();
  assert.equal(await details.count(), 0);
  failDemo = true;
  await diagnostics.locator(".open-demo").click();
  await demo.locator("[role=alert]:not(:empty)").waitFor();
  assert(!(await demo.innerText()).includes("private"));
  failDemo = false;
  await demo.getByRole("button", { name: zh ? "重新预览" : "Retry preview" }).click();
  await demo.locator(".demo-chat").waitFor();
  await page.keyboard.press("Escape");
  await demo.waitFor({state:"detached"});
  assert(await diagnostics.isVisible());
  assert.equal(await diagnostics.locator(".diagnostic-warning").count(), 0);
  await page.keyboard.press("Escape");
  assert.deepEqual(fs.readdirSync(home), []);
  fs.mkdirSync(dir, { recursive: true });
  fs.mkdirSync(project);
  fs.mkdirSync(join(home, ".claude"));
  const original = join(dir, "rollout-a-" + id + ".jsonl");
  const data = [
    { type:"session_meta", payload:{id, cwd:project} },
    { type:"event_msg", payload:{type:"user_message",message:zh ? "检查订单金额" : "Check the order total"} },
  ].map(r => JSON.stringify(r)).join("\n");
  fs.writeFileSync(original, data);
  const stamp = new Date("2026-06-15T02:03:00Z");
  fs.utimesSync(original, stamp, stamp);
  fs.writeFileSync(duplicate, '{"type":"session_meta","payload":{"source":{"subagent":"review"}}}');
  fs.writeFileSync(db, "private broken database");
  await notice.getByRole("button", {name: zh ? "重新扫描会话" : "Rescan sessions"}).click();
  await page.locator("#scan-issues").waitFor();
  assert.equal(calls.includes("preview"), false);
  assert.match(await page.locator("#scan-issues").innerText(), /3/);
  await notice.locator(".primary").click();
  const dialog = page.locator(".scan-report[open]");
  await dialog.waitFor();
  assert.deepEqual(await dialog.locator(".scan-reason span").allTextContents(), ["× 2", "× 1"]);
  const text = await dialog.innerText();
  assert.match(text, /Codex/);
  assert.match(text, /OpenCode/);
  assert.ok(![home, id, "private", "Private"].some(s => text.includes(s)));
  const retry = dialog.locator("button.primary");
  assert.ok(await retry.evaluate(b => b.getBoundingClientRect().bottom <= innerHeight));
  await shot("scan-issues");
  await page.keyboard.press("Escape");
  await page.locator("#scan-issues").click();
  fs.unlinkSync(duplicate);
  await retry.click();
  await page.locator("#stream article").first().waitFor();
  assert.match(await page.locator("#scan-issues").innerText(), /1/);
  await page.locator("#scan-issues").click();
  assert.equal(await dialog.locator(".scan-reason").count(), 1);
  await dialog.locator(".desk-group .desk-group button.secondary").click();
  await page.locator(".diagnostic-table").waitFor();
  await page.keyboard.press("Escape");
  // All sources must flag the broken store even if none of its sessions
  // were readable. A Codex-only filter excludes that store from the scope.
  await page.click("#back-project");
  await page.click("#move-project");
  const warning = page.locator("#project-scan-issues");
  await warning.locator("summary").click();
  assert.match(await warning.innerText(), /OpenCode/);
  assert.equal(await page.locator("#write").isEnabled(), true);
  assert.ok(await page.locator("#write").evaluate(b => b.getBoundingClientRect().bottom <= innerHeight));
  await shot("project-scan");
  await page.keyboard.press("Escape");
  await page.click("#exit-batch");
  await page.click("#choices button");
  await page.locator("#confirm[open]").waitFor();
  assert.equal(await warning.isVisible(), false);
  await page.keyboard.press("Escape");
  await page.locator("#agent").click();
  await page.locator("#tree button").filter({ hasText: "Codex" }).click();
  await page.click("#back-project");
  await page.click("#move-project");
  await page.locator("#confirm[open]").waitFor();
  assert.equal(await warning.isVisible(), false);
  await page.keyboard.press("Escape");
  await page.click("#exit-batch");
  assert.ok(!calls.some(cmd => cmd.startsWith("migrate")));
  await page.locator("#search").fill("no-such-query");
  await notice.locator(".secondary").click();
  assert.equal(await page.locator("#search").inputValue(), "no-such-query");
  await notice.locator(".primary").click();
  await page.locator("#stream article").first().waitFor();
  await page.locator("#archives").click();
  await notice.locator(".primary").click();
  await page.locator("#stream article").first().waitFor();
  fs.unlinkSync(db);
  fail = true;
  await page.locator("#reload").click();
  await page.locator("#detail").filter({hasText:"fixture unavailable"}).waitFor();
  fail = false;
  await notice.locator(".primary").click();
  await page.locator("#stream article").first().waitFor();
  assert.equal(await page.locator("#scan-issues").isVisible(), false);
  assert.equal(await page.locator("#health").isVisible(), true);
  assert.equal(fs.readFileSync(original, "utf8"), data);
  assert.deepEqual(errors, []);
  await page.close();
  console.log(lang, "first launch, bidirectional offline demo, retry, conflict, partial recovery, project warnings, filters and rescan passed");
}

async function main() {
  const browser = await chromium.launch({
    executablePath:process.env.CHROME_BIN || "/Applications/Google Chrome.app/Contents/MacOS/Google Chrome",
  });
  try {
    await check(browser,true);
    await check(browser,false);
  } finally {
    await browser.close();
  }
}
main().catch(e => { console.error(e); process.exitCode=1; })
  .finally(() => fs.rmSync(root, {recursive:true,force:true}));
