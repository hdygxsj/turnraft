// Image review runs against the same version-bound reader as the desktop IPC.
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
const root = fs.realpathSync(fs.mkdtempSync(join(tmpdir(), "turnraft-images-")));
async function check(browser, en) {
  const home = join(root, en ? "en" : "zh");
  const project = join(home, "bookstore");
  const path = join(home, ".codex/sessions/2026/12/01");
  for (const dir of [path, project, join(home, ".claude"), join(home, ".qoder")])
    fs.mkdirSync(dir, { recursive: true });
  const png = (file) => "data:image/png;base64," + fs.readFileSync(file).toString("base64");
  function make(extra) {
    const id = randomUUID();
    const file = join(path, "rollout-demo-" + id + ".jsonl");
    const item = (payload) => ({ type: "response_item", payload });
    const image = (image_url) => ({ type: "input_image", image_url });
    const records = [
      { type: "session_meta", payload: { id, cwd: project } },
      item({ type: "message", role: "user", content: [
        { type: "input_text", text: extra ? "Logo" : en ? "Check the usage chart" : "核对用量图表" },
        image(png("src-tauri/icons/128x128.png")),
        image("https://example.invalid/never.png"),
      ] }),
    ];
    if (!extra) records.push(
      item({ type: "function_call", call_id: "read-01", name: "read", arguments: "{}" }),
      item({ type: "function_call_output", call_id: "read-01", output: [
        { type: "input_text", text: en ? "Usage" : "用量" },
        image(png("docs/usage.png")), image("data:image/png;base64,QUJD"),
      ] }),
    );
    records.push(item({ type: "message", role: "assistant", content: "OK" }));
    fs.writeFileSync(file, records.map((r) => JSON.stringify(r)).join("\n"));
    return { key: "codex:" + id, file };
  }
  const cli = (...args) => JSON.parse(execFileSync(binary, [...args, "--json"], {
    cwd: home, env: { HOME: home, PATH: "/usr/bin:/bin" }, timeout: 20000,
    maxBuffer: 16 * 1024 * 1024, stdio: "pipe",
  }));
  const extra = make(true);
  const source = make(false);
  const page = await browser.newPage({
    locale: en ? "en-US" : "zh-CN", colorScheme: en ? "dark" : "light",
    viewport: en ? { width: 820, height: 540 } : { width: 1136, height: 744 },
  });
  const errors = [], calls = [];
  let delay, release, signal, allowed, written;
  const skip = (numbers) => numbers?.length ? ["--exclude-image",numbers.join(",")] : [];
  function waitForRequest() {
    return new Promise((resolve,reject) => {
      const timer = setTimeout(() => reject(new Error("Image request did not start")), 12000);
      signal = () => { clearTimeout(timer); resolve(); };
    });
  }
  page.on("pageerror", (e) => errors.push(e.message));
  page.on("request", (req) => {
    if (/^https?:/.test(req.url())) errors.push(req.url());
  });
  page.setDefaultTimeout(12000);
  await page.exposeFunction("bridge", async (cmd, args) => {
    if (cmd === "sessions") return cli("list");
    if (cmd === "preview") {
      const p = cli("preview", args.key);
      assert(!JSON.stringify(p).includes("base64,"));
      return p;
    }
    if (cmd === "preview_project")
      return cli("copy-project", project, "--to", "claude", "--dry-run",
        ...args.keys.flatMap((key) => ["--only", key])).items;
    if (cmd === "copy_review") {
      const plan = cli("copy",args.key,"--to",args.to,"--dry-run",...skip(args.excludedImages));
      assert.equal(plan.version,args.version);
      return plan.review;
    }
    if (allowed && cmd === allowed) {
      allowed = null;
      if (cmd === "migrate_project") args = args.request;
      if (cmd === "migrate") {
        assert.deepEqual(args.excludedImages,[1,3]);
        written = cli("copy",args.key,"--to",args.to,"--review",args.token,...skip(args.excludedImages));
        return written;
      }
      assert.deepEqual(args.excludedImages,{[source.key]:[2,3]});
      assert.equal(args.items.length,2);
      return args.items.map(({key, version}) => {
        const selection = skip(args.excludedImages[key]);
        const plan = cli("copy",key,"--to",args.to,"--dry-run",...selection);
        assert.equal(version,selection.length ? plan.review.token : plan.version);
        const receipt = cli("copy",key,"--to",args.to,"--review",plan.review.token,...selection);
        if (key === source.key) written = receipt;
        return {key,receipt};
      });
    }
    if (cmd === "inspect_image") {
      calls.push(args);
      if (delay) {
        delay = false;
        signal();
        await new Promise((resolve) => { release = resolve; });
      }
      try {
        return cli("inspect-image",args.key,String(args.number),"--source-version",args.version,
          ...(args.to ? ["--to", args.to] : []),"--include-preview");
      } catch (e) {
        throw e.stderr.toString().trim().replace(/^Error: /,"");
      }
    }
    if (cmd.startsWith("migrate")) errors.push("Unexpected write");
    return {};
  });
  await page.exposeFunction("layoutError", (message) => errors.push(message));
  await page.addInitScript(() => {
    window.__TAURI__ = { core: { invoke: window.bridge, Channel: class {} } };
    window.addEventListener("error", (event) => {
      if (event.message?.includes("ResizeObserver")) window.layoutError(event.message);
    });
  });
  await page.goto(pathToFileURL(resolve("ui/index.html")).href);
  await page.locator('.session-row[data-key="' + source.key + '"]').click();
  await page.locator("#skips .inspect-images").waitFor();
  await page.click(".activity > summary");
  await page.locator(".activity-record > summary").last().click();
  assert.equal(calls.length, 0);
  const modal = page.locator("dialog.image-review");
  const picture = modal.locator(".image-stage img");
  const close = async () => {
    await page.keyboard.press("Escape");
    await modal.waitFor({state:"detached"});
    assert.equal(await page.locator('img[src^="data:image/png"]').count(), 0);
  };
  await page.click(".activity-record .inspect-images");
  await picture.waitFor();
  assert.equal(calls.at(-1).number, 2);
  assert.equal(await modal.locator(".image-counter").innerText(), "2 / 3");
  const toggle = modal.locator(".image-toggle");
  const state = () => modal.locator(".image-details strong").getAttribute("data-status");
  assert(await toggle.isHidden());
  const measure = () => picture.evaluate((img) => img.getBoundingClientRect().width);
  const fit = await measure();
  await page.keyboard.press("=");
  assert((await measure()) > fit);
  await page.keyboard.press("0");
  assert.equal(await measure(),fit);
  await page.keyboard.press("ArrowRight");
  await modal.locator('[role="alert"]').waitFor();
  assert.equal(await picture.count(),0);
  await close();
  const choose = (target) => page.locator('#targets input[value="' + target + '"]').check();
  await page.click("#choices button");
  await choose("claude");
  await page.click("#losses .inspect-images");
  await picture.waitFor();
  assert.equal(await picture.evaluate((e) => e.naturalWidth),128);
  await page.keyboard.press("ArrowRight");
  await picture.waitFor();
  assert.equal(await modal.locator(".image-details strong").getAttribute("data-status"), "embedded");
  assert(await modal.evaluate((m) => m.scrollWidth <= m.clientWidth && m.scrollHeight <= m.clientHeight));
  if (process.env.IMAGE_SCREENSHOTS) await page.screenshot({
    path: "target/inspect-image-" + (en ? "en" : "zh") + ".png", animations:"disabled",
  });
  await toggle.click();
  assert.equal(await state(),"excluded");
  if (process.env.IMAGE_SCREENSHOTS) await page.screenshot({
    path: "target/exclude-image-" + (en ? "en" : "zh") + ".png", animations:"disabled",
  });
  await close();
  await page.waitForSelector("#write:enabled");
  assert.match(await page.innerText("#losses"),en ? /1 image excluded/ : /1 张图片由你排除/);
  assert(await page.locator("#confirm[open]").isVisible());
  await choose("qoder-cli");
  await page.click("#losses .inspect-images");
  await picture.waitFor();
  assert.equal(await modal.locator(".image-details strong").getAttribute("data-status"), "omitted");
  assert(await toggle.isHidden());
  await page.keyboard.press("ArrowRight");
  await picture.waitFor();
  assert.equal(await state(),"excluded");
  await toggle.click();
  assert.equal(await state(),"omitted");
  await close();
  await page.waitForSelector("#write:enabled");
  await page.keyboard.press("Escape");
  await page.click("#back-project");
  await page.click("#move-project");
  await choose("claude");
  await page.click("#losses .inspect-images");
  await picture.waitFor();
  assert.equal(await modal.locator(".image-counter").innerText(), "1 / 4");
  assert(await modal.locator(".image-selection").isVisible());
  assert((await modal.locator(".image-selection span").textContent()).length > 0);
  for (let i = 1; i < 4; ++i) {
    await page.keyboard.press("ArrowRight");
    await modal.locator('.image-stage img, [role="alert"]').waitFor();
  }
  assert.deepEqual(new Set(calls.slice(-4).map((c) => c.key)), new Set([source.key, extra.key]));
  const deselected = calls.at(-1).key;
  await modal.locator(".image-selection button").click();
  await modal.waitFor({state:"detached"});
  const off = page.locator(".fresh-record input:not(:checked)");
  assert.equal(await off.count(), 1);
  assert((await off.getAttribute("aria-label")).includes(deselected));
  await page.click("#losses .inspect-images");
  await picture.waitFor();
  assert.notEqual(calls.at(-1).key, deselected);
  assert.equal(await modal.locator(".image-counter").innerText(), deselected === source.key ? "1 / 1" : "1 / 3");
  await close();
  await off.check();
  assert.equal(await page.locator(".fresh-record input:checked").count(),2);
  await page.keyboard.press("Escape");
  await page.locator('.session-row[data-key="' + source.key + '"]').click();
  delay = true;
  const started = waitForRequest();
  await page.click("#skips .inspect-images");
  await started;
  await page.keyboard.press("ArrowRight");
  await page.keyboard.press("ArrowRight");
  const n = calls.length;
  release();
  await modal.locator('[role="alert"]').waitFor();
  assert.equal(calls.length, n + 1);
  assert.equal(calls.at(-1).number,3);
  await close();
  // Closing the modal must also discard an in-flight response.
  delay = true;
  const nextStarted = waitForRequest();
  await page.click("#skips .inspect-images");
  await nextStarted;
  await close();
  release();
  await page.waitForFunction(() => !document.querySelector(".image-review"));
  fs.appendFileSync(source.file,"\n");
  await page.click("#skips .inspect-images");
  await modal.locator('[role="alert"]').waitFor();
  assert.match(await modal.innerText(), en ? /changed/ : /已变化/);
  await close();
  assert.deepEqual(errors, []);
  assert.equal(cli("list").sessions.length,2);
  // Exercise the desktop payload against real CLI reviews and isolated stores.
  const before = fs.readFileSync(source.file);
  const selectSource = () => page.locator('.session-row[data-key="' + source.key + '"]').click();
  await page.reload();
  await selectSource();
  await page.click("#back-project");
  await page.click("#move-project");
  await choose("claude");
  const row = page.locator('.fresh-record:has(input[aria-label*="' + source.key + '"])');
  await row.evaluate((r) => { r.closest("details").open = true; });
  await row.locator(".inspect-images").click();
  await picture.waitFor();
  await page.keyboard.press("ArrowRight");
  await picture.waitFor();
  await toggle.click();
  await page.keyboard.press("ArrowRight");
  await modal.locator('[role="alert"]').waitFor();
  await toggle.click();
  await close();
  await page.waitForSelector("#write:enabled");
  assert.match(await page.innerText("#losses"),en ? /2 images excluded/ : /2 张图片由你排除/);
  allowed = "migrate_project";
  await page.click("#write");
  await page.waitForSelector("#report[open]");
  assert.equal(written.preservation.images,1);
  assert.equal(written.preservation.excluded_images,2);
  const batch = fs.readFileSync(written.path,"utf8");
  assert(batch.includes(png("src-tauri/icons/128x128.png").split(",")[1]));
  assert(!batch.includes(png("docs/usage.png").split(",")[1]));
  await page.reload();
  await selectSource();
  await page.click("#choices button");
  await choose("claude");
  await page.click("#losses .inspect-images");
  await picture.waitFor();
  await toggle.click();
  await page.keyboard.press("ArrowRight");
  await picture.waitFor();
  await page.keyboard.press("ArrowRight");
  await modal.locator('[role="alert"]').waitFor();
  await toggle.click();
  await close();
  await page.waitForSelector("#write:enabled");
  allowed = "migrate";
  await page.click("#write");
  await page.waitForSelector("#done[open]");
  const single = fs.readFileSync(written.path,"utf8");
  assert(!single.includes(png("src-tauri/icons/128x128.png").split(",")[1]));
  assert(single.includes(png("docs/usage.png").split(",")[1]));
  assert(!single.includes('"QUJD"') && !batch.includes('"QUJD"'));
  assert.deepEqual(fs.readFileSync(source.file),before);
  const failed = make(false);
  const lines = fs.readFileSync(failed.file,"utf8").split("\n").map(JSON.parse);
  const output = lines.find((l) => l.payload.type === "function_call_output").payload;
  output.is_error = true;
  output.output = [output.output[1]];
  fs.writeFileSync(failed.file, lines.map((l) => JSON.stringify(l)).join("\n"));
  await page.reload();
  await page.locator('.session-row[data-key="' + failed.key + '"]').click();
  await page.click("#choices button");
  await choose("claude");
  await page.waitForSelector("#write:enabled");
  assert.match(await page.innerText("#losses"), /续聊时可能不发送|may omit images/);
  await page.click("#losses .inspect-images");
  await picture.waitFor();
  await page.keyboard.press("ArrowRight");
  await picture.waitFor();
  assert.equal(await state(), "resume_limited");
  assert(await modal.evaluate((m) => m.scrollWidth <= m.clientWidth && m.scrollHeight <= m.clientHeight));
  await toggle.click();
  assert.equal(await state(), "excluded");
  await close();
  await page.waitForSelector("#write:enabled");
  assert.doesNotMatch(await page.innerText("#losses"), /续聊时可能不发送|may omit images/);
  assert.match(await page.innerText("#losses"), /1 张图片由你排除|1 image excluded/);
  assert.deepEqual(errors, []);
  await page.close();
  console.log(en ? "en" : "zh","on-demand images, zoom, target handling, selective single and batch writes, stale and late responses passed");
}
async function main() {
  const browser = await chromium.launch({ executablePath: process.env.CHROME_BIN ||
    "/Applications/Google Chrome.app/Contents/MacOS/Google Chrome", headless:true });
  try { for (const en of [false,true]) await check(browser,en); }
  finally { await browser.close(); }
}
main().catch((e) => { console.error(e);process.exitCode=1; })
  .finally(() => fs.rmSync(root,{recursive:true,force:true}));
