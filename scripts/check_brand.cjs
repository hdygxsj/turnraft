// Optional integration check. Drive the static UI through the CLI in a fresh HOME.
"use strict";
const assert = require("node:assert/strict");
const { execFileSync } = require("node:child_process");
const fs = require("node:fs");
const { tmpdir } = require("node:os");
const { join, resolve } = require("node:path");
const { pathToFileURL } = require("node:url");
const { chromium } = require("playwright-core");

const home = fs.realpathSync(
  fs.mkdtempSync(join(tmpdir(), "turnraft-reader-")),
);
const binary = resolve(process.argv[2] || "target/debug/turnraft");
function cli(...args) {
  return JSON.parse(
    execFileSync(binary, [...args, "--json"], {
      cwd: home,
      env: { HOME: home, PATH: "/usr/bin:/bin" },
      maxBuffer: 12 * 1024 * 1024,
      timeout: 15000,
    }),
  );
}

// A private fixture keeps the overview reproducible without reading local chats.
function fixture(en) {
  const project = join(home, "bookstore");
  const dir = join(home, ".codex/sessions/2026/06/15");
  for (const path of [project, dir, join(home, ".claude")])
    fs.mkdirSync(path, { recursive: true });
  const id = "019d23a1-420b-70ea-8105-c4778365fe72";
  const rows = [{ type: "session_meta", payload: { cwd: project, id } }];
  const messages = en ? [
    "Check the order of discounts at checkout",
    "In \`checkout.ts\`, we apply the coupon before the member discount.\n\nFor a **$200** order with a $20 coupon and a 10% member discount, the order matters.\n\n- Coupon first, then 10% off → **$162**.\n- Member discount first, then coupon → **$160**.",
    "Keep the first option and add a test for it.",
    "Added a regression test in \`checkout.test.ts\`.\n\n\`\`\`ts\nconst order = { subtotal: 200, coupon: 20, discount: 0.9 }\nexpect(checkout(order)).toBe(162)\n\`\`\`\n\nAll 12 checkout tests pass.",
  ] : [
    "帮我检查购物车的结算顺序",
    "现在 `checkout.ts` 里先扣优惠券，再算会员折扣。\n\n拿一笔 **200 元** 的订单举例，用户有一张 20 元券，还能享受会员九折。\n\n- 先用券，再打折，实付 **162 元**。\n- 先打折，再用券，实付 **160 元**。",
    "保留第一种，给这个场景补个测试。",
    "已在 `checkout.test.ts` 加入回归测试。\n\n```ts\nconst order = { subtotal: 200, coupon: 20, discount: 0.9 }\nexpect(checkout(order)).toBe(162)\n```\n\n结算模块的 12 项测试全部通过。",
  ];
  for (const [i, content] of messages.entries()) {
    rows.push({
      type: "response_item",
      timestamp: "2026-06-15T02:0" + i + ":00Z",
      payload: { type: "message", role: i % 2 ? "assistant" : "user", content },
    });
  }
  const file = join(dir, "rollout-demo-" + id + ".jsonl");
  fs.writeFileSync(file, rows.map((r) => JSON.stringify(r)).join("\n"));
  const stamp = new Date("2026-06-15T02:03:00Z");
  fs.utimesSync(file, stamp, stamp);
  const catalog = cli("list");
  const first = catalog.sessions[0];
  const preview = cli("preview", first.key);
  // Only the first row is opened. Other rows exercise agent badges and folders.
  for (const [app, folder, zhTitle, enTitle] of [
    ["claude", "bookstore", "为书单增加批量收藏", "Save books in bulk"],
    ["opencode", "bookstore", "优化封面图片加载", "Load cover images faster"],
    ["cursor", "bookstore", "修复移动端搜索栏", "Fix mobile search"],
    ["codex", "paper-kit", "整理配色方案", "Review colors"],
    ["claude", "paper-kit", "更新组件示例", "Update components"],
    ["codex", "reading-notes", "同步阅读进度", "Sync reading progress"],
    ["trae", "shelf-api", "检查缓存", "Check the cache"],
  ]) {
    const index = catalog.sessions.length;
    catalog.sessions.push({
      ...first, key: app + ":" + index, project: join(home, folder), app, title: en ? enTitle : zhTitle,
      updated: first.updated - index * 86400000,
    });
  }
  return { catalog, preview };
}

async function main() {
  const locales = { "zh-CN": fixture(false), "en-US": fixture(true) };
  const browser = await chromium.launch({
    executablePath: process.env.CHROME_BIN ||
      "/Applications/Google Chrome.app/Contents/MacOS/Google Chrome",
  });
  try {
    for (const [name, width, height, locale, colorScheme] of [
      ["overview", 1136, 744, "zh-CN", "light"],
      ["compact", 820, 540, "en-US", "dark"],
      ["english", 1136, 744, "en-US", "light"],
      ["dark", 1136, 744, "zh-CN", "dark"],
    ]) {
      const { catalog, preview } = locales[locale];
      const page = await browser.newPage({
        locale, colorScheme, viewport: { width, height }, timezoneId: "Asia/Shanghai",
      });
      page.setDefaultTimeout(5000);
      const errors = [];
      page.on("pageerror", (error) => errors.push(error.message));
      await page.exposeFunction("bridge", (cmd) => {
        if (cmd === "sessions") return catalog;
        if (cmd === "preview") return preview;
        return {};
      });
      await page.addInitScript(() => {
        window.__TAURI__ = { core: { invoke: window.bridge } };
      });
      await page.goto(pathToFileURL(resolve("ui/index.html")).href);
      await page.locator("#stream article").first().waitFor();
      await page.locator(".brand img").evaluate((img) => img.decode());
      await page.screenshot({ path: "target/brand-" + name + ".png", animations: "disabled" });
      assert.deepEqual(errors, []);
      assert.equal(await page.locator(".views button svg").count(), 12);
      assert.ok(await page.locator(".views").evaluate((nav) =>
        nav.scrollHeight <= nav.clientHeight + 1 && nav.scrollWidth <= nav.clientWidth + 1
      ), name + " navigation overflow");
      await page.close();
    }
  } finally {
    await browser.close();
  }
}

main().catch((error) => {
  console.error(error);
  process.exitCode = 1;
}).finally(() => fs.rmSync(home, { recursive: true, force: true }));
