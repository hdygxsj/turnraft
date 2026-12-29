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
              : i === 7101
                ? "HTML 示例 <em>OK</em>\n\n**Search** search"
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
      let searches = 0, previews = 0, lists = 0, changed = "", release;
      await page.exposeFunction("bridge", async (cmd, args) => {
        if (cmd === "desk_request" && args.req.action === "codex-check") {
          assert.deepEqual(args.req.keys, ["codex:" + threadId]);
          assert.equal(args.req.project, team.workspace);
          assert.equal(args.req.refresh, false);
          return { ["codex:" + threadId]: {status:"listed", custom_home:false} };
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
        if (cmd === "sessions") {
          lists++;
          return cli("list");
        }
        if (cmd === "preview") {
          previews++;
          const mode = changed;
          if (mode === "missing") throw new Error("Fixture removed");
          if (mode === "delay") await new Promise((resolve) => { release = resolve; });
          const plan = cli("preview", args.key);
          if (mode === "moved") plan.chat.project += "-other";
          if (mode === "edited") plan.chat.messages[0].text += " updated";
          return plan;
        }
        if (cmd === "desk_request" && args.req.op === "search") {
          searches++;
          if (args.req.snapshot && changed === "stale-page") throw new Error("Search results changed");
          if (args.req.snapshot && changed === "late-page")
            await new Promise((done) => { release = done; });
          const { query, agent, project, page: number, kind, snapshot, page_size } = args.req;
          return cli(
            "search",
            query,
            ...(agent ? ["--agent", agent] : []),
            ...(project ? ["--project", project] : []),
            ...(number ? ["--page", String(number)] : []),
            ...(kind ? ["--kind", kind] : []),
            ...(page_size ? ["--page-size", String(page_size)] : []),
            ...(snapshot ? ["--snapshot", snapshot] : []),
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
      // Cross-chat navigation must follow the grouped result order and re-read
      // the destination once. The recent view also has a stable return path.
      await page.locator(".desk-hit").first().click();
      await page.locator("#results-back").waitFor();
      await page.click("#results-back");
      await page.fill("#chat-search", "核对购物车");
      await page.press("#chat-search", "Enter");
      await page.locator(".desk-hit mark").first().waitFor();
      const folders = await page.locator(".search-thread h2 > span:last-child").allTextContents();
      assert.equal(folders.length, 2);
      await page.locator(".desk-hit").first().click();
      await page.locator("#results-back").waitFor();
      assert.equal(await page.textContent("#cwd"), folders[0].split(" · ")[0]);
      const readCount = previews;
      await page.click("#results-next");
      await page.waitForFunction(() => document.getElementById("results-count").textContent === "2 / 2");
      assert.equal(await page.textContent("#cwd"), folders[1].split(" · ")[0]);
      assert.equal(previews, readCount + 1);
      await page.click("#results-back");
      await page.fill("#chat-search", "");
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
      // Stale results stay in the original list. Never fall back to a
      // different chat, even when the old query still occurs in the text.
      await search("核对购物车");
      for (changed of ["missing", "edited", "moved"]) {
        await page.locator(".desk-hit").first().click();
        await page.waitForFunction(() => document.activeElement.matches(".desk-hit") &&
          !document.querySelector(".desk-hit[aria-busy]") && document.querySelector(".stale-search [role=alert]"));
        assert.ok(await page.isVisible("#chat-search"));
        assert.equal(await page.inputValue("#chat-search"), "核对购物车");
      }
      changed = "";
      await page.click(".stale-search button");
      await page.locator(".desk-hit mark").first().waitFor();
      assert.equal(await page.locator(".stale-search").count(), 0);
      assert.equal(await page.inputValue("#chat-search"), "核对购物车");
      await search("示例消息");
      const deep = page.locator(".desk-hit").nth(247);
      await deep.evaluate((b) => b.scrollIntoView({block: "center"}));
      const scroll = () => page.locator("#workspace").evaluate((el) => el.scrollTop);
      const offset = await scroll();
      assert.ok(offset > 5000);
      const before = [searches, previews, lists];
      await deep.click();
      await page.locator("#search-context").waitFor();
      assert.equal(await page.textContent("#results-count"), "248 / 7996");
      await page.click("#results-next");
      assert.equal(await page.textContent("#results-count"), "249 / 7996");
      await page.click("#results-prev");
      await page.keyboard.press(en ? "Alt+ArrowLeft" : "Meta+[");
      await deep.waitFor();
      assert.ok(await deep.evaluate((b) => document.activeElement === b));
      assert.ok(Math.abs(await scroll() - offset) <= 1);
      assert.deepEqual([searches, previews, lists], [before[0], before[1] + 1, before[2]]);
      const pager = page.locator(".search-info .search-pager");
      const atPage = (n) => page.waitForFunction(
        n => document.querySelector(".search-info .search-pager input")?.value === String(n)
          && !document.querySelector("#workspace [aria-busy=true]"), n,
      );
      const currentHit = (n) => page.waitForFunction(
        n => document.getElementById("results-count").textContent === n + " / 7996"
          && !document.getElementById("search-context").hidden, n,
      );
      await pager.locator(".next").click();
      await atPage(2);
      assert.match(await page.locator(".match-line").first().innerText(), /示例消息 501/);
      await page.locator(".match-line").first().click();
      await currentHit(501);
      await page.click("#results-prev");
      await currentHit(500);
      await page.click("#results-next");
      await currentHit(501);
      await page.click("#results-back");
      await atPage(2);
      assert(await page.locator(".match-line").first().evaluate(n=>document.activeElement===n));
      await pager.locator(".last").click();
      await atPage(16);
      assert.equal(await page.locator(".match-line").count(),496);
      await page.locator(".match-line").last().click();
      await currentHit(7996);
      await page.click("#results-next");
      await currentHit(1);
      await page.click("#results-back");
      await atPage(1);
      // A hidden result list cannot replace the active one after Back.
      await page.locator(".match-line").first().click();
      await currentHit(1);
      changed="late-page";
      await page.click("#results-prev");
      await page.waitForSelector("#search-context[aria-busy=true]");
      await page.click("#results-back");
      changed="";
      release();
      await atPage(1);
      const chooseKind = async (key) => {
        await page.click('.search-kinds [data-kind="'+key+'"]');
        await page.waitForSelector('.search-kinds [data-kind="'+key+'"][aria-pressed=true]');
      };
      await chooseKind("user");
      assert.equal(await page.locator('.search-kinds [data-kind=user] span').innerText(),"3998");
      await pager.locator("input").fill("3");
      await pager.locator("input").press("Enter");
      await page.waitForFunction(()=>document.querySelector(".match-line")?.innerText.includes("示例消息 2002"));
      assert.equal(await page.locator(".match-line").count(),500);
      assert.deepEqual([...new Set(await page.locator(".match-line small").allTextContents())],[en?"You":"你"]);
      assert(await page.locator("#workspace").evaluate(n=>n.scrollWidth<=n.clientWidth+1));
      assert(await page.locator(".search-kinds").evaluate(n=>n.scrollWidth<=n.clientWidth+1));
      if(process.env.READER_SCREENSHOTS) {
        await page.mouse.move(0,0);
        await page.screenshot({path:join("target","search-page-"+(en?"en":"zh")+".png")});
      }
      changed="stale-page";
      await page.locator(".search-pager .next").last().click();
      await page.waitForSelector(".stale-search [role=alert]");
      assert.equal(await pager.locator("input").inputValue(),"3");
      assert(await page.locator(".stale-search button").evaluate(n=>document.activeElement===n));
      changed="";
      await page.click(".stale-search button");
      await atPage(1);
      assert.equal(await page.locator('.search-kinds [aria-pressed=true]').getAttribute("data-kind"),"user");
      await search("call-2321");
      assert.equal(await page.locator(".desk-hit").count(), 2);
      await chooseKind("result");
      assert.equal(await page.locator(".match-line small").innerText(),en?"Result":"结果");
      await chooseKind("all");
      assert.equal(await page.locator(".match-line").count(),2);
      await page.locator(".desk-hit").first().click();
      await page.locator(".activity-record.hit summary code mark").waitFor();
      assert.match(await page.textContent(".activity-record.hit summary"), /check_price/);
      await page.click("#results-next");
      assert.equal(await page.textContent(".activity-record.hit summary code mark"), "call-2321");
      assert.match(await page.textContent(".activity-record.hit pre"), /180/);
      await page.click("#results-back");
      assert.ok(await page.locator(".desk-hit").nth(1).evaluate((b) => document.activeElement === b));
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
      assert.equal(await record.locator("pre mark").textContent(), "优惠券");
      if (process.env.READER_SCREENSHOTS)
        await page.screenshot({path: join("target", "search-return-" + (en ? "en" : "zh") + ".png")});
      const list = page.locator(".activity-list");
      await list.locator(".previous").click();
      assert.equal(await list.locator(".activity-record").count(), 160);
      await page.click("#view-find");
      assert.ok(await page.locator(".desk-hit").nth(1).evaluate((b) => document.activeElement === b));
      assert.equal(await page.inputValue("#chat-search"), "优惠券");
      // A delayed response from a replaced query must never steal navigation.
      changed = "delay";
      await page.locator(".desk-hit").first().click();
      await page.locator(".desk-hit[aria-busy]").waitFor();
      changed = "";
      await search("第 7001 条");
      release();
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
      // In-conversation search must reach pages that have never entered the DOM.
      await page.click("#reader-last");
      assert.match(await page.locator("#stream article").last().textContent(), /先抵扣/);
      assert.ok(await page.locator("#stream article").count() <= 80);
      await page.click("#reader-first");
      assert.match(await page.locator("#stream article").first().textContent(), /核对购物车/);
      await page.keyboard.press(en ? "Control+f" : "Meta+f");
      const input = page.locator("#reader-query");
      const mark = page.locator("#stream mark.reader-match");
      const expectHit = async (query, text, status) => {
        await input.fill(query);
        await page.waitForFunction(
          ({ text, status }) => document.querySelector("#stream mark.reader-match")?.textContent === text &&
            document.querySelector("#reader-count").textContent === status,
          { text, status },
        );
      };
      await expectHit("优惠券", "优惠券", "1 / 3");
      await input.press("Enter");
      assert.equal(await page.textContent("#reader-count"), "2 / 3");
      assert.equal(await record.locator("pre mark").textContent(), "优惠券");
      assert.ok(await page.locator(".activity-record").count() <= 80);
      assert.ok(await mark.evaluate((m) => {
        const box = m.getBoundingClientRect();
        const bounds = m.closest(".activity-list").getBoundingClientRect();
        const outer = document.getElementById("stream").getBoundingClientRect();
        return box.top >= Math.max(bounds.top, outer.top) &&
          box.bottom <= Math.min(bounds.bottom, outer.bottom);
      }));
      if (process.env.READER_SCREENSHOTS)
        await page.screenshot({path: join("target", "reader-find-" + (en ? "en" : "zh") + ".png")});
      await page.click("#reader-next");
      assert.equal(await page.textContent("#reader-count"), "3 / 3");
      await page.click("#reader-next");
      assert.equal(await page.textContent("#reader-count"), "1 / 3");
      await input.press("Shift+Enter");
      assert.equal(await page.textContent("#reader-count"), "3 / 3");
      await expectHit("CHECK_PRICE", "check_price", "1 / 2500");
      await input.press("Shift+Enter");
      assert.equal(await page.textContent("#reader-count"), "2500 / 2500");
      assert.match(await record.locator("summary").textContent(), /call-2499/);
      await expectHit("call-2321", "call-2321", "1 / 2");
      await expectHit("<em>OK</em>", "<em>OK</em>", "1 / 1");
      assert.equal(await page.locator("article.hit em").count(), 0);
      await expectHit("search", "Search", "1 / 2");
      assert.equal(await page.locator("article.hit strong mark").count(), 1);
      await input.press("Enter");
      assert.equal(await mark.textContent(), "search");
      await expectHit("**Search**", "**Search**", "1 / 1");
      await page.click("article.hit .message-tools .message-copy");
      assert.equal(await page.evaluate(() => window.copied), "HTML 示例 <em>OK</em>\n\n**Search** search");
      await input.fill("R0lGODlh");
      assert.equal(await page.locator("#stream article strong").first().textContent(), "Search");
      await page.waitForFunction(() => ["No matches", "无匹配"].includes(
        document.querySelector("#reader-count").textContent));
      assert.equal(await mark.count(), 0);
      await expectHit("第 7001 条", "第 7001 条", "1 / 1");
      await input.press("Escape");
      assert.equal(await input.isVisible(), false);
      assert.equal(await mark.count(), 0);
      assert.equal(await page.locator("#stream .hit").count(), 0);
      assert.equal(await page.locator("#stream article").count(), 80);
      assert.ok(await page.locator("#reader-find-toggle").evaluate((b) => b === document.activeElement));
      await page.click("#reader-find-toggle");
      await input.fill("优惠券");
      await page.click("#view-teams");
      assert.equal(await input.inputValue(), "");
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
      const preview = page.locator(".team-call-preview");
      assert.equal(await preview.innerText(), "Report retained");
      assert(await preview.isVisible());
      await page.locator(".team-call summary").click();
      await page.locator(".team-call[open] .team-report").filter({hasText: "Report retained"}).waitFor();
      assert(!(await preview.isVisible()));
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
