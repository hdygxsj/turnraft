// Use the real CLI and temporary agent homes. The UI sends the selection to
// the bridge. Compare it with CLI preflight before allowing any writes.
"use strict";
const assert = require("node:assert/strict");
const { execFileSync } = require("node:child_process");
const { randomUUID } = require("node:crypto");
const fs = require("node:fs");
const { tmpdir } = require("node:os");
const { join, resolve } = require("node:path");
const { pathToFileURL } = require("node:url");
const { chromium } = require("playwright-core");
const binary = resolve(process.argv[2] || "target/debug/turnraft");
const root = fs.realpathSync(fs.mkdtempSync(join(tmpdir(), "turnraft-batch-")));
async function check(browser, en) {
  const home = join(root, en ? "en" : "zh");
  const project = join(home, "bookstore");
  const dir = join(home, ".codex/sessions/2026/12/01");
  for (const path of [
    dir,
    project,
    join(home, ".claude"),
    join(home, ".qoder"),
  ])
    fs.mkdirSync(path, { recursive: true });
  function make(title, image = false, sensitive = false) {
    const id = randomUUID();
    const file = join(dir, "rollout-sample-" + id + ".jsonl");
    const records = [
      { type: "session_meta", payload: { id, cwd: project } },
      { type: "event_msg", payload: { type: "user_message", message: title } },
      { type: "event_msg", payload: { type: "agent_message", message: "OK" } },
    ];
    if (sensitive) records[2].payload.message = "API_KEY=private-marker-87";
    if (image) records.splice(2, 0, {
      type: "response_item",
      payload: { type: "message", role: "user", content: [
        { type: "input_image", image_url: "data:image/gif;base64,R0lGODlhAQABAIAAAAAAAP///ywAAAAAAQABAAACAUwAOw==" },
      ] },
    });
    fs.writeFileSync(file, records.map((x) => JSON.stringify(x)).join("\n"));
    return "codex:" + id;
  }
  const cli = (...args) =>
    JSON.parse(
      execFileSync(binary, [...args, "--json"], {
        cwd: home,
        env: { HOME: home, PATH: "/usr/bin:/bin" },
        timeout: 12000,
      }),
    );
  const first = make(en ? "Check the checkout tests" : "检查优惠券抵扣顺序");
  const second = make(en ? "Update delivery estimates" : "调整预计送达时间");
  const old = cli("copy", first, "--to", "claude");
  const batch = ["copy-project", project, "--to", "claude"];
  const page = await browser.newPage({
    locale: en ? "en-US" : "zh-CN",
    colorScheme: en ? "dark" : "light",
    viewport: en ? { width: 820, height: 540 } : { width: 1136, height: 744 },
  });
  const errors = [];
  page.on("pageerror", (e) => errors.push(e.message));
  page.setDefaultTimeout(8000);
  let writes = 0;
  let lastCopy, third, visual, misplaced;
  const opened = [];
  let holdReview, signalReview;
  const pendingReview = new Promise((resolve) => { signalReview = resolve; });
  const release = new Promise((resolve) => { holdReview = resolve; });
  let delay = true;
  await page.exposeFunction("bridge", async (cmd, args) => {
    if (cmd === "review_codex_target")
      return { profile: null, profiles: [], provider: "openai", token: "default" };
    if (cmd === "sessions") return cli("list");
    if (cmd === "check_copies") return cli("copy-check", ...args.keys);
    if (cmd === "preview") {
      opened.push(args.key);
      return cli("preview", args.key);
    }
    if (cmd === "copy_review") {
      const plan = cli("copy", args.key, "--to", args.to, "--dry-run");
      assert.equal(args.version, plan.version);
      return plan.review;
    }
    if (cmd === "review_project_repeats") {
      assert.equal(args.project, project);
      const reviews = Object.fromEntries(args.items.map(({key, version}) => {
        const plan = cli("copy", key, "--to", args.to, "--dry-run");
        assert.equal(plan.version, version);
        return [key, plan.review];
      }));
      if (delay) {
        delay = false;
        signalReview();
        await release;
        throw new Error("Copy record changed");
      }
      return reviews;
    }
    if (cmd === "preview_project")
      return cli(
        ...batch,
        "--dry-run",
        ...args.keys.flatMap((key) => ["--only", key]),
      ).items;
    if (cmd === "migrate_project") {
      args = args.request;
      if (args.to === "codex") {
        const key = "claude:" + lastCopy.id;
        assert.equal(writes, 2);
        assert.deepEqual(
          args.items.map((x) => x.key),
          [key],
        );
        assert.deepEqual(args.repeats, { [key]: "@origin" });
        const check = cli("copy", key, "--to", "codex", "--dry-run").review;
        assert.equal(args.items[0].version, "review:" + check.token);
        writes++;
        return cli(
          "copy-project",
          project,
          "--to",
          "codex",
          "--only",
          key,
          "--copy-again",
        ).results;
      }
      assert.equal(args.to, "claude");
      assert.equal(args.project, project);
      if (writes === 4) {
        const selection = [...batch, "--from", "codex", "--misplaced-only"];
        const plan = cli(...selection, "--dry-run");
        assert.deepEqual(plan.selected, [misplaced]);
        const check = cli("copy", misplaced, "--to", args.to, "--dry-run").review;
        assert.deepEqual(args.items, [{key: misplaced, version: "review:" + check.token}]);
        assert.deepEqual(args.repeats, { [misplaced]: check.previous.id });
        writes++;
        return cli(...selection, "--review", plan.review.token).results;
      }
      if (writes === 3) {
        // The desktop selected a reviewed project row. A standalone copy
        // approval also binds CLI policy and cannot replace its row token.
        const selection = [...batch, "--only", visual, "--improved-only"];
        const plan = cli(...selection, "--dry-run");
        assert.deepEqual(plan.selected, [visual]);
        const check = plan.items[0].improvements.claude;
        assert.deepEqual(args.items, [{ key: visual, version: "review:" + check.token }]);
        assert.deepEqual(args.repeats, { [visual]: check.previous.id });
        writes++;
        return cli(...selection, "--review", plan.review.token).results;
      }
      const keys = args.items.map((x) => x.key);
      const expected = writes ? [second, third] : [second];
      assert.deepEqual(keys.sort(), expected.sort());
      assert.deepEqual(args.repeats, writes ? { [second]: lastCopy.id } : {});
      for (const item of args.items) {
        const check = cli("copy", item.key, "--to", args.to, "--dry-run");
        assert.equal(item.version, args.repeats[item.key] ? "review:" + check.review.token : check.version);
      }
      const results = args.items.flatMap(
        ({ key }) =>
          cli(
            ...batch,
            "--only",
            key,
            ...(args.repeats[key] ? ["--copy-again"] : []),
          ).results,
      );
      lastCopy = results.find((r) => r.key === second).receipt;
      writes++;
      return results;
    }
    return {};
  });
  await page.addInitScript(
    (archiveId) => {
      window.__TAURI__ = { core: { invoke: window.bridge, Channel: class {} } };
      if (archiveId)
        localStorage.setItem(
          "turnraft.library.v1",
          JSON.stringify([["claude:" + archiveId, { archived: true }]]),
        );
    },
    en ? old.id : null,
  );
  await page.goto(pathToFileURL(resolve("ui/index.html")).href);
  await page.locator("#stream article").first().waitFor();
  await page.click("#back-project");
  await page.click("#move-project");
  const choose = async (name) =>
    page.locator('#targets input[value="' + name + '"]').check();
  await choose("claude");
  const button = page.locator("#write");
  const again = page.locator(".copy-record input").first();
  assert.equal(await again.isChecked(), false);
  assert((await button.textContent()).includes("1"));
  await again.check();
  await Promise.race([
    pendingReview,
    new Promise((_, reject) => setTimeout(
      () => reject(new Error("Repeat review never started")), 8000,
    ).unref()),
  ]);
  assert(await button.isDisabled());
  assert((await button.textContent()).includes("2"));
  await choose("qoder-cli");
  holdReview();
  assert(await page.locator("#copy-records").isHidden());
  await choose("claude");
  assert.equal(await again.isChecked(), false);
  assert.equal(await page.locator(".copy-record button").count(), 1);
  assert.equal(await page.locator(".repeat-notice").count(), 0);
  await button.click();
  await page.locator("#report[open]").waitFor();
  assert.equal(writes, 1);
  assert.equal(await page.locator("#report-rows .result-row").count(), 1);
  await page.click("#verify-report");
  const verify = page.locator(".copy-check[open]");
  await verify.locator('[data-status="match"]').waitFor();
  await page.keyboard.press("Escape");
  await page.click("#report button[value=close]");
  await page.waitForFunction(
    (expected) =>
      document.querySelectorAll("#project-items input").length === expected,
    en ? 3 : 4,
  );
  await page.locator("#check-all").check();
  const originalCopy = fs.readFileSync(old.path,"utf8");
  fs.writeFileSync(old.path,originalCopy.replace("OK","private-marker"));
  await page.click("#verify-project");
  await verify.locator('[data-status="match"]').waitFor();
  assert.equal(await verify.locator('[data-status="no_receipt"]').count(),2);
  assert.equal(await verify.locator('[data-status="changed"]').count(),en?0:1);
  const changedCopy = verify.locator(en ? '[data-status="match"]' : '[data-status="changed"]');
  await changedCopy.locator("summary").click();
  await changedCopy.locator("table").waitFor();
  assert.doesNotMatch(await verify.innerText(), /private-marker/);
  assert(await verify.evaluate((node) => [node,...node.querySelectorAll(".desk-body,table,.copy-check-entry")].every(el=>el.scrollWidth<=el.clientWidth+1)));
  if (process.env.VERIFY_SCREENSHOTS)
    await page.screenshot({path:resolve("target/check-batch-"+(en?"en":"zh")+".png"), animations:"disabled"});
  await verify.locator(".copy-check-filters button").last().click();
  assert.equal(await verify.locator("details:visible").count(),2);
  await page.keyboard.press("Escape");
  fs.writeFileSync(old.path,originalCopy);
  assert.equal(writes,1);
  await page.click("#move-project");
  await choose("claude");
  assert(await button.isDisabled());
  assert.equal(await page.locator(".copy-record").count(), 2);
  const all = page.locator(".repeat-all input");
  const raw = fs.readFileSync(old.path, "utf8");
  fs.writeFileSync(old.path, raw.replace("OK", "private continuation"));
  await all.check();
  await page.waitForSelector(".repeat-notice[role=status]");
  assert(!(await page.innerText("#copy-records")).includes("private continuation"));
  const notice = page.locator(".repeat-notice[role=status]");
  await notice.scrollIntoViewIfNeeded();
  assert(await notice.evaluate((n) => n.scrollWidth <= n.clientWidth + 1));
  if (process.env.BATCH_SCREENSHOTS)
    await page.screenshot({path: join("target", en ? "repeat-review-en.png" : "repeat-review-zh.png")});
  assert(await button.isEnabled());
  assert.equal(await page.locator(".copy-record input:checked").count(), 2);
  await all.uncheck();
  fs.writeFileSync(old.path, raw);
  assert.equal(await page.locator(".repeat-notice").count(), 0);
  assert(await button.isDisabled());
  const archived = page
    .locator(".copy-record")
    .filter({
      hasText: en ? "Check the checkout tests" : "检查优惠券抵扣顺序",
    })
    .locator("button");
  if (en) assert.equal(await archived.textContent(), "View archived");

  // Remove the destination while the dialog is open. Never preview another
  // session, even when the target agent still has a session in this project.
  fs.unlinkSync(lastCopy.path);
  await all.check();
  await page.waitForSelector(".repeat-notice[role=alert]");
  assert(await button.isDisabled());
  await all.uncheck();
  assert.equal(await page.locator(".repeat-notice").count(), 0);
  assert.equal(writes, 1);
  const before = opened.length;
  await page
    .locator(".copy-record")
    .filter({
      hasText: en ? "Update delivery estimates" : "调整预计送达时间",
    })
    .locator("button")
    .click();
  await page.locator("#error[open]").waitFor();
  assert.equal(opened.length, before);
  third = make(en ? "Check the inventory sync" : "核对库存同步结果");
  await page.click("#error button");
  // Wait for the new catalog itself. The dialog close event starts the
  // refresh asynchronously, so the reload button can still be enabled.
  const newRow = page.locator('#project-items input[value="' + third + '"]');
  await newRow.waitFor();
  assert(!(await newRow.isChecked()));
  await page.locator("#check-all").check();
  assert(await newRow.isChecked());
  await page.click("#move-project");
  await choose("claude");
  assert.equal(await page.locator(".copy-record small").count(), 1);
  await again.check();
  assert.equal(await all.evaluate((box) => box.indeterminate), true);
  const fresh = page.locator(".fresh-record input");
  await fresh.uncheck();
  assert((await button.textContent()).includes("1"));
  assert((await page.locator("#losses").textContent()).includes("2"));
  await fresh.check();
  assert((await button.textContent()).includes("2"));
  for (const selector of [
    "#confirm .privacy",
    "#write",
    ".copy-record input:checked",
  ]) {
    const bounds = await page.locator(selector).boundingBox();
    assert(
      bounds &&
        bounds.y >= 0 &&
        bounds.y + bounds.height <= page.viewportSize().height,
      selector,
    );
  }
  assert(
    await page
      .locator("#confirm .privacy")
      .evaluate((el) => !el.closest(".picker-body")),
  );
  if (process.env.BATCH_SCREENSHOTS)
    await page.screenshot({
      path: join("target", en ? "batch-en.png" : "batch-zh.png"),
    });
  await button.click();
  await page.locator("#report[open]").waitFor();
  assert.equal(writes, 2);
  assert.equal(await page.locator(".result-row button").count(), 2);
  const view = page
    .locator(".result-row")
    .filter({
      hasText: en ? "Update delivery estimates" : "调整预计送达时间",
    })
    .locator("button");
  await view.click();
  await page
    .locator(
      '.session-row[aria-current="true"][data-key="claude:' +
        lastCopy.id +
        '"]',
    )
    .waitFor();
  await page.reload();
  await page.locator("#stream article").first().waitFor();
  await page.click("#back-project");
  await page.click("#move-project");
  await choose("qoder-cli");
  assert((await button.textContent()).includes("3"));
  assert.equal(await page.locator("#excluded p").count(), en ? 2 : 3);
  assert(
    (await page.locator("#excluded p").first().textContent()).includes("Codex"),
  );
  await choose("codex");
  assert(await button.isDisabled());
  const originRow = page
    .locator(".origin-group .copy-record")
    .filter({ hasText: en ? "Update delivery estimates" : "调整预计送达时间" });
  assert.equal(
    await originRow.locator("button").textContent(),
    en ? "View original" : "查看原会话",
  );
  if (process.env.BATCH_SCREENSHOTS)
    await page.screenshot({
      path: join("target", en ? "origin-en.png" : "origin-zh.png"),
    });
  await originRow.locator("button").click();
  await page
    .locator('.session-row[aria-current="true"][data-key="' + second + '"]')
    .waitFor();
  await page.reload();
  await page.locator("#stream article").first().waitFor();
  await page.click("#back-project");
  await page.click("#move-project");
  await choose("claude");
  assert(await button.isDisabled());
  await archived.click();
  await page
    .locator(
      '.session-row[aria-current="true"][data-key="claude:' + old.id + '"]',
    )
    .waitFor();
  assert.equal(
    await page.locator("#archives").getAttribute("aria-pressed"),
    String(en),
  );
  await page.click("#choices button");
  assert(await page.locator("#copy-records").isHidden());
  await choose("codex");
  const link = page.locator(".related-copy button");
  assert.equal(await link.textContent(), en ? "View original" : "查看原会话");
  assert.equal(await page.locator(".copy-record").count(), 0);
  assert(await button.isDisabled());
  await page.locator(".repeat-single input").check();
  assert(await button.isEnabled());
  await choose("qoder-cli");
  await page.waitForSelector("#write:enabled");
  assert(await page.locator("#copy-records").isHidden());
  assert.equal(writes, 2);
  await page.reload();
  await page.locator("#stream article").first().waitFor();
  await page.click("#back-project");
  await page.click("#move-project");
  await choose("codex");
  const box = originRow.locator("input");
  await box.focus();
  await page.keyboard.press("Space");
  assert(await box.isChecked());
  assert((await button.textContent()).includes("1"));
  await button.click();
  await page.locator("#report[open]").waitFor();
  assert.equal(writes, 3);
  assert.equal(cli("list", "--agent", "codex").sessions.length, 4);
  visual = make(en ? "Review order screenshot" : "核对订单截图", true);
  const flagged = make(en ? "Private screenshot" : "含隐私的截图", true, true);
  for (const key of [visual, flagged]) {
    const hop = cli("copy", key, "--to", "qoder-cli");
    cli("copy", "qoder-cli:" + hop.id, "--to", "claude");
  }
  make(en ? "Another fresh chat" : "其他新会话");
  await page.reload();
  await page.locator("#stream article").first().waitFor();
  await page.click("#back-project");
  await page.click("#move-project");
  await choose("claude");
  await page.waitForSelector(".select-improved");
  assert.equal(await page.locator(".copy-gain").count(), 2);
  assert.equal(await page.locator(".sensitive-group .copy-gain").count(), 1);
  assert(!(await page.innerText("#copy-records")).includes("private-marker-87"));
  assert(await page.locator(".fresh-record input:checked").count() > 0);
  assert.equal(await page.locator(".copy-record input:checked").count(), 0);
  const privateRow = page.locator(".sensitive-group .copy-record input");
  await privateRow.check();
  await page.click(".select-improved");
  assert(!(await privateRow.isChecked()));
  assert.equal(await page.locator(".fresh-record input:checked").count(), 0);
  assert.equal(await page.locator(".copy-record input:checked").count(), 1);
  assert(await page.locator(".repeat-group:not(.sensitive-group) .copy-gain").evaluate((el) => {
    const bounds = el.getBoundingClientRect();
    const pane = el.closest(".picker-body").getBoundingClientRect();
    return bounds.top >= pane.top - 1 && bounds.bottom <= pane.bottom + 1;
  }));
  assert(await all.evaluate((box) => box.indeterminate));
  if (process.env.BATCH_SCREENSHOTS)
    await page.screenshot({path: join("target", en ? "gain-en.png" : "gain-zh.png")});
  await button.click();
  await page.locator("#report[open]").waitFor();
  assert.equal(writes, 4);
  const previous = join(home, ".claude/projects/previous-folder");
  fs.mkdirSync(previous);
  misplaced = make(en ? "Check inventory" : "核对库存");
  const restricted = make(en ? "Check billing" : "核对账单", false, true);
  const kept = new Map();
  for (const source of [misplaced, restricted]) {
    const copy = cli("copy", source, "--to", "claude");
    const path = join(previous, copy.id + ".jsonl");
    fs.renameSync(copy.path, path);
    kept.set(path, fs.readFileSync(path));
  }
  await page.reload();
  await page.locator("#stream article").first().waitFor();
  await page.click("#back-project");
  await page.locator("#check-all").check();
  await page.click("#verify-project");
  await verify.locator('[data-folder="misplaced"]').first().waitFor();
  await verify.locator(".copy-check-filters button").filter({ hasText: en ? "Wrong folder" : "目录不符" }).click();
  assert.equal(await verify.locator(".copy-check-entry:visible").count(), 2);
  await verify.locator(".copy-check-entry:visible summary").first().click();
  await verify.locator(".folder-warning").waitFor();
  assert.doesNotMatch(await verify.innerText(), /private-marker|previous-folder/);
  assert(await verify.evaluate((d) => [...d.querySelectorAll(".desk-body, .copy-check-label")].every(n => n.scrollWidth <= n.clientWidth + 1)));
  if (process.env.BATCH_SCREENSHOTS) await page.screenshot({
    path: join("target", en ? "folder-en.png" : "folder-zh.png"), animations: "disabled",
  });
  await page.keyboard.press("Escape");
  await page.click("#move-project");
  await choose("claude");
  await page.click(".select-misplaced");
  await page.waitForSelector("#write:enabled");
  assert.equal(await page.locator(".copy-record input:checked").count(), 1);
  assert.equal(await page.locator('.copy-record[data-folder="recreate"] input:checked').count(), 1);
  assert.equal(await page.locator(".sensitive-group input:checked, .fresh-record input:checked").count(), 0);
  await button.click();
  await page.locator("#report[open]").waitFor();
  assert.equal(writes, 5);
  for (const [path, bytes] of kept) assert.deepEqual(fs.readFileSync(path), bytes);
  assert.deepEqual(errors, []);
  await page.close();
  console.log(
    en ? "en" : "zh",
    "selective repeats, stale links, origin links, multi-hop deduplication, keyboard confirmation, archive navigation and selective improvements passed",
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
