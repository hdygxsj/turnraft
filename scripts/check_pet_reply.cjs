"use strict";
// Two isolated webviews, synthetic logs and a memory bridge. The floating
// view gets only a generic message and a short-lived opaque ticket.
const assert = require("node:assert/strict");
const { chromium } = require("playwright-core");
const { resolve } = require("node:path");
const { pathToFileURL } = require("node:url");

async function check(browser, zh) {
  const settings = { locale: zh ? "zh-CN" : "en-US", reducedMotion: "reduce" };
  const main = await browser.newPage({ ...settings, viewport: { width: 820, height: 540 } });
  const pet = await browser.newPage({ ...settings, viewport: { width: 180, height: 162 } });
  const errors = [],
    bubbles = [],
    commands = [],
    previews = [];
  for (const page of [main, pet]) {
    page.setDefaultTimeout(5000);
    page.on("pageerror", (e) => errors.push(String(e)));
  }
  const now = Date.parse("2026-06-17T10:00:00Z");
  await main.clock.setFixedTime(now);
  const target = {
    app: "codex",
    key: "codex:hidden-id",
    project: "/private/path",
    title: "Private title",
    updated: now,
  };
  const other = { ...target, key: "codex:other", title: "Other chat" };
  let sessions = [other, target],
    replies = [],
    external = [],
    gate,
    misdirect = false,
    reveals = 0;
  await main.exposeFunction("bridge", async (cmd, args) => {
    if (cmd === "sessions") return { sessions, unreadable: 0 };
    if (cmd === "preview") {
      previews.push(args.key);
      if (gate) await gate;
      return {
        key: misdirect ? other.key : args.key,
        targets: [],
        chat: {
          project: target.project,
          messages: [
            ...Array.from({ length: 100 }, () => ({ role: "user", text: "History" })),
            { role: "assistant", text: "Private body" },
            { role: "assistant", text: "Tool output", detail: { kind: "result" } },
          ],
          skipped: {},
        },
      };
    }
    if (cmd === "usage") return { rows: [] };
    if (cmd === "desk_request") {
      if (args.req.op === "completed") return { keys: replies.splice(0), until: now + 20000 };
      if (args.req.op === "app_notices" && args.req.action === "list")
        return { items: external.splice(0) };
    }
    if (cmd === "desktop" && args.action === "say") bubbles.push(JSON.parse(args.text));
    if (cmd === "desktop" && args.action === "reveal-reader") reveals++;
    return {};
  });
  await pet.exposeFunction("bridge", async (cmd, args) => {
    if (cmd === "desktop") {
      commands.push(args);
      if (args.action === "open-reply")
        await main.evaluate((token) => window.openPetReply(token), args.text);
    }
    return {};
  });
  await main.addInitScript(() => {
    localStorage.setItem(
      "desk-options",
      JSON.stringify({
        pet: true,
        petMode: "stay",
        replyApps: ["codex"],
        localSources: [{ app: "Codex", mode: "alert" }],
      }),
    );
    localStorage.setItem(
      "desk-alerts",
      JSON.stringify([
        { key: "codex:hidden-id", kind: "reply", text: "Older", time: 1, unread: true },
        { key: "codex:other", kind: "reply", text: "Unrelated", time: 2, unread: true },
      ]),
    );
  });
  for (const [page, file] of [
    [main, "index"],
    [pet, "pet"],
  ]) {
    await page.addInitScript(() => {
      window.__TAURI__ = { core: { invoke: window.bridge } };
    });
    await page.goto(pathToFileURL(resolve("ui/" + file + ".html")).href);
  }
  await main.waitForFunction(() => state.plan?.key === "codex:other");
  const show = async (message) => {
    await pet.evaluate((m) => window.speak(JSON.stringify(m)), message);
  };
  const emit = async (...keys) => {
    const count = bubbles.length;
    replies.push(...keys);
    await main.evaluate(async () => {
      await poll();
      await window.bridge("flush");
    });
    assert.equal(bubbles.length, count + 1);
    const msg = bubbles.at(-1);
    if (keys.length === 1) {
      assert.match(msg.route, /^reply:[a-f0-9]{32}$/);
      assert.deepEqual(msg, {
        state: "reply",
        route: msg.route,
        text: zh ? "Codex 已完成回复" : "Codex reply complete",
      });
    } else {
      assert.equal(msg.route, "focus");
    }
    await show(msg);
    return msg.route.slice(6);
  };
  const consume = (token) => main.evaluate((value) => window.openPetReply(value), token);
  const active = () => main.evaluate(() => state.plan.key);
  const bubble = pet.locator("#bubble");
  try {
    const token = await emit(target.key);
    assert.equal(await bubble.getAttribute("role"), "button");
    assert.match(await bubble.getAttribute("aria-label"), /查看会话|Open chat/);
    assert.equal(
      await main.evaluate((s) => JSON.stringify(localStorage).includes(s), token),
      false,
    );
    await consume("0".repeat(32));
    assert.equal(await active(), other.key);
    await bubble.press(zh ? "Enter" : "Space");
    await main.waitForFunction(() => state.plan?.key === "codex:hidden-id");
    await main.evaluate(() => window.bridge("flush"));
    assert.deepEqual(commands.at(-1), { action: "open-reply", text: token });
    assert.equal(reveals, 1);
    assert.deepEqual(await main.evaluate(() => alerts.map((m) => m.unread)), [false, true, true]);
    assert.equal(await main.evaluate(() => document.activeElement.id), "stream");
    assert.match(await main.locator("#stream .hit").textContent(), /Private body/);
    await consume(token);
    assert.equal(reveals, 1);
    assert.deepEqual(previews, [other.key, target.key]);

    const replaced = await emit(other.key);
    await emit(target.key, other.key);
    await consume(replaced);
    await bubble.click();
    await pet.evaluate(() => window.bridge("flush"));
    assert.equal(commands.at(-1).action, "focus");
    assert.equal(await active(), target.key);

    // A caller-controlled label, title, or extra field cannot supply a target.
    external.push({
      id: "local",
      time: now,
      title: "Private body",
      app: "Codex",
      key: other.key,
      route: "reply:" + token,
    });
    await main.evaluate(async () => {
      await pollAppNotices();
      await window.bridge("flush");
    });
    assert.equal(bubbles.at(-1).route, "focus");
    assert.doesNotMatch(JSON.stringify(bubbles.at(-1)), /Private|codex:other/);
    const busy = await emit(other.key);
    await main.evaluate(() => {
      state.busy = true;
    });
    await consume(busy);
    await main.evaluate(() => {
      state.busy = false;
    });
    await consume(busy);
    const modal = await emit(other.key);
    await main.evaluate(() => document.getElementById("confirm").showModal());
    await consume(modal);
    await main.evaluate(() => document.getElementById("confirm").close());
    await consume(modal);
    const expired = await emit(other.key);
    await main.clock.setFixedTime(now + 16000);
    await consume(expired);
    assert.equal(reveals, 1);
    assert.deepEqual(previews, [other.key, target.key]);

    // Missing, moved or ambiguous records cannot select the first chat.
    for (const changed of [[target], [target, { ...other, project: "/moved" }], [other, other]]) {
      sessions = changed;
      await consume(await emit(other.key));
      assert.equal(await active(), target.key);
    }
    assert.deepEqual(previews, [other.key, target.key]);
    sessions = [other, target];
    const mismatch = await emit(target.key);
    misdirect = true;
    await consume(mismatch);
    misdirect = false;
    assert.equal(reveals, 1);
    assert.equal(await main.evaluate(() => alerts[0].unread), true);

    let unblock;
    gate = new Promise((resolve) => {
      unblock = resolve;
    });
    const delayed = consume(await emit(other.key));
    for (let i = 0; i < 100 && previews.at(-1) !== other.key; i++)
      await new Promise((r) => setTimeout(r, 10));
    assert.equal(previews.at(-1), other.key);
    await main.evaluate(() => setTool("inbox"));
    unblock();
    await delayed;
    assert.equal(await main.evaluate(() => toolPage), "inbox");
    assert.equal(await active(), target.key);
    assert.equal(reveals, 1);
    assert.deepEqual(errors, []);
    console.log(
      zh ? "zh" : "en",
      "private reply bubble, single read, keyboard and stale navigation passed",
    );
  } finally {
    await pet.close();
    await main.close();
  }
}

(async () => {
  const browser = await chromium.launch({ executablePath: process.env.CHROME_BIN });
  try {
    for (const zh of [true, false]) await check(browser, zh);
  } finally {
    await browser.close();
  }
})().catch((e) => {
  console.error(e);
  process.exitCode = 1;
});
