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

function fixture() {
  const dir = join(home, ".codex/sessions/2026/12/01");
  fs.mkdirSync(dir, { recursive: true });
  fs.mkdirSync(join(home, ".claude"));
  for (const name of ["bookstore", "catalog"]) {
    const cwd = join(home, name);
    fs.mkdirSync(cwd);
    const id = require("node:crypto").randomUUID();
    const rows = [{ type: "session_meta", payload: { cwd, id } }];
    const add = (payload) => rows.push({ type: "response_item", payload });
    const message = (role, text) =>
      add({ type: "message", role, content: text });
    message("user", "核对购物车的结算顺序");
    if (name === "bookstore") {
      for (let i = 1; i < 8000; i++)
        message(
          i % 2 ? "assistant" : "user",
          i === 7001
            ? "第 7001 条 · 商品金额已校验"
            : i === 7002
              ? "先应用优惠券，还是先计算会员折扣？"
              : i === 7100
                ? "HTML 示例 <em>OK</em>"
                : "示例消息 " + i,
        );
      for (let i = 0; i < 2500; i++) {
        const call_id = "call-" + i;
        add({
          type: "function_call",
          name: "check_price",
          call_id,
          arguments: "{}",
        });
        add({
          type: "function_call_output",
          call_id,
          output: i === 2321 ? [
            { type: "input_text", text: "优惠券抵扣 20 元，剩余 180 元。" },
            { type: "input_image", image_url: "data:image/gif;base64,R0lGODlhAQABAIAAAAAAAP///ywAAAAAAQABAAACAUwAOw==" },
          ] : "done",
        });
      }
    }
    message("assistant", "先抵扣优惠券，再计算会员折扣。");
    fs.writeFileSync(
      join(dir, "rollout-demo-" + id + ".jsonl"),
      rows.map((r) => JSON.stringify(r)).join("\n"),
    );
  }
}

async function main() {
  fixture();
  const browser = await chromium.launch({
    executablePath:
      process.env.CHROME_BIN ||
      "/Applications/Google Chrome.app/Contents/MacOS/Google Chrome",
    headless: true,
  });
  try {
    for (const en of [false, true]) {
      const page = await browser.newPage({
        locale: en ? "en-US" : "zh-CN",
        colorScheme: en ? "dark" : "light",
        viewport: en
          ? { width: 820, height: 540 }
          : { width: 1136, height: 744 },
      });
      page.setDefaultTimeout(8000);
      const errors = [];
      page.on("pageerror", (e) => errors.push(e.message));
      // Render all three bindings without invoking a model or using the OS clipboard.
      const team = {
        id: "sample",
        name: "Release review",
        workspace: "/work/bookstore",
        lead: "codex:2",
        members: ["claude"],
        writers: [],
        roles: {},
      };
      const threadId = "019d23a1-420b-70ea-8105-c4778365fe72";
      let updateNative = false;
      const jobs = ["native", "copy", "resumed_copy", "large"].map((id) => ({
        id,
        task: id,
        name: team.name,
        team: team.id,
        state: "done",
        chat: true,
      }));
      await page.exposeFunction("bridge", (cmd, args) => {
        if (cmd === "desk_request" && args.req.op === "codex_check") {
          assert.equal(args.req.key, "codex:" + threadId);
          assert.equal(args.req.refresh, false);
          return {status:"listed"};
        }
        if (cmd === "desk_request" && args.req.op === "teams") {
          const { action, id } = args.req;
          if (action === "list") return { teams: [team], jobs, clients: [] };
          if (action === "show" && id === "large") {
            if (args.req.desktop_stamp && !updateNative) return null;
            const events = Array.from({ length: 8000 }, (_, i) => ({
              type: i % 2 ? "reply" : "user",
              text: "Post " + i,
            }));
            events.push(
              { type: "delegate", call: 1, to: "claude", task: "Check files" },
              {
                type: "report",
                call: 1,
                from: "claude",
                text: "Report retained",
              },
              { type: "reply", text: "Confirmed" },
            );
            const messages = [
              { type: "user", text: "From the client", after: 8000 },
            ];
            if (updateNative)
              messages.push({
                type: "reply",
                text: "New client reply",
                after: 8003,
              });
            return {
              id,
              team,
              version: id,
              state: "done",
              codex_origin: "native",
              codex: { id: threadId },
              chat: { events },
              desktop: { messages },
              desktop_stamp: updateNative ? null : "1",
            };
          }
          if (action === "show")
            return {
              id,
              team,
              version: id,
              state: "done",
              codex_origin: id,
              codex: { id: threadId },
              chat: {
                events: [
                  { type: "user", text: "Review" },
                  { type: "reply", text: "OK" },
                ],
              },
            };
          throw new Error("Unexpected team request");
        }
        if (cmd === "sessions") return cli("list");
        if (cmd === "preview") return cli("preview", args.key);
        if (cmd === "desk_request" && args.req.op === "search") {
          const { query, agent, project } = args.req;
          return cli(
            "search",
            query,
            ...(agent ? ["--agent", agent] : []),
            ...(project ? ["--project", project] : []),
          );
        }
        return {};
      });
      await page.addInitScript(() => {
        window.__TAURI__ = { core: { invoke: window.bridge } };
        Object.defineProperty(navigator, "clipboard", {
          value: {
            writeText: async (value) => {
              window.copied = value;
            },
          },
        });
      });
      await page.goto(pathToFileURL(resolve("ui/index.html")).href);
      await page.locator("#stream article").first().waitFor();
      await page.click("#view-find");
      const choose = async (id, value) => {
        await page.click("#" + id);
        await page.getByRole("option", { name: value, exact: true }).click();
      };
      await choose("find-agent", "Codex");
      await choose("find-project", join(home, "bookstore"));
      assert.equal(await page.locator(".desk-hit").count(), 1);
      const search = async (text) => {
        await page.fill("#chat-search", text);
        await page.press("#chat-search", "Enter");
        await page.locator(".desk-hit mark").first().waitFor();
      };
      await page.fill("#chat-search", "字".repeat(200));
      await page.press("#chat-search", "Enter");
      await page.locator("#workspace [role=alert]").waitFor();
      await page.fill("#chat-search", "not-a-real-hit-101");
      await page.press("#chat-search", "Enter");
      await page.locator("#workspace [role=status]").waitFor();
      assert.equal(await page.locator(".desk-hit").count(), 0);
      await search("HTML 示例");
      assert.equal(await page.locator(".search-excerpt em").count(), 0);
      await search("优惠券");
      assert.equal(await page.locator(".search-thread h2").count(), 1);
      assert.equal(await page.locator(".desk-hit mark").count(), 3);
      assert.deepEqual(
        await page.locator(".match-line small").allTextContents(),
        en ? ["You", "Result", "Reply"] : ["你", "结果", "回复"],
      );
      assert(
        await page
          .locator(".chat-search-bar")
          .evaluate((e) => e.scrollWidth <= e.clientWidth),
      );
      if (process.env.READER_SCREENSHOTS)
        await page.screenshot({
          path: join("target", "search-" + (en ? "en" : "zh") + ".png"),
        });
      await page.locator(".desk-hit").nth(1).click();
      const record = page.locator(".activity-record.hit");
      await record.waitFor();
      assert.equal(
        await record.locator("pre").textContent(),
        "优惠券抵扣 20 元，剩余 180 元。\n[Image · image/gif]",
      );
      assert((await record.locator("summary").textContent()).includes(en ? "1 image" : "1 张图片"));
      assert(!(await record.textContent()).includes("R0lGODlh"));
      assert((await page.locator(".activity-record").count()) <= 80);
      assert(
        await record.evaluate((e) => {
          const box = e.getBoundingClientRect();
          return box.top > 0 && box.bottom < innerHeight;
        }),
      );
      const list = page.locator(".activity-list");
      await list.locator(".previous").click();
      assert.equal(await list.locator(".activity-record").count(), 160);
      await page.click("#view-find");
      await search("第 7001 条");
      await page.locator(".desk-hit").first().click();
      const selected = page.locator("#stream article.hit");
      await selected.waitFor();
      assert((await selected.textContent()).includes("第 7001 条"));
      assert.equal(await page.locator("#stream article").count(), 80);
      await page.click("#stream > button.previous");
      assert.equal(await page.locator("#stream article").count(), 160);
      await page.locator("#stream").evaluate((node) => {
        node.scrollTop = node.scrollHeight;
      });
      await page.waitForFunction(
        () => document.querySelectorAll("#stream article").length === 240,
      );
      assert.equal(await page.locator("#stream .hit").count(), 1);
      await page.click("#view-teams");
      const thread = page.locator(".team-thread");
      const labels = en
        ? ["Native Codex thread", "Codex copy", "Resumed Codex copy"]
        : ["Codex 原生会话", "Codex 副本", "Codex 副本已接续"];
      for (const [i, label] of labels.entries()) {
        await page.locator(".team-task").nth(i).click();
        await thread.filter({ hasText: label }).waitFor();
        assert((await thread.getAttribute("aria-label")).includes(threadId));
        assert(
          await thread.evaluate((node) => {
            const bounds = node.getBoundingClientRect();
            return bounds.left >= 0 && bounds.right <= window.innerWidth;
          }),
        );
        await page.evaluate(() => {
          window.copied = null;
        });
        await thread.click();
        assert.equal(await page.evaluate(() => window.copied), threadId);
        await page.click(".team-meta .check-codex");
        await page.locator('.codex-list[data-status="listed"]').waitFor();
        await page.keyboard.press("Escape");
      }
      await page.locator(".team-task").last().click();
      await page.locator(".team-call").waitFor();
      const visibleRows = page.locator(
        ".team-chat > :is(.team-user,.team-answer,.team-call)",
      );
      assert.equal(await visibleRows.count(), 80);
      assert.equal(await visibleRows.nth(77).textContent(), "From the client");
      await page.locator(".team-call summary").click();
      await page.getByText("Report retained").waitFor();
      await page.locator(".team-input").fill("Unsent draft");
      const previous = page.locator(".team-chat .previous");
      await previous.scrollIntoViewIfNeeded();
      const anchor = await visibleRows.first().textContent();
      const top = (await visibleRows.first().boundingBox()).y;
      await previous.click();
      assert.equal(await visibleRows.count(), 160);
      const retained = page.getByText(anchor, { exact: true });
      assert(Math.abs((await retained.boundingBox()).y - top) < 2);
      updateNative = true;
      await page.getByText("New client reply").waitFor({ state: "attached" });
      assert(Math.abs((await retained.boundingBox()).y - top) < 2);
      assert.equal(await visibleRows.count(), 161);
      assert.equal(
        await page.locator(".team-input").inputValue(),
        "Unsent draft",
      );
      assert.equal(await page.locator(".team-call[open]").count(), 1);
      assert.deepEqual(errors, []);
      await page.close();
      console.log(
        "Search, paging and Codex thread origins passed",
        en ? "en" : "zh",
      );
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
  .finally(() => fs.rmSync(home, { recursive: true, force: true }));
