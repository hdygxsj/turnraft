// Run the pet studio against built-in art in an isolated browser profile.
"use strict";
const assert = require("node:assert/strict");
const { chromium } = require("playwright-core");
const { resolve } = require("node:path");
const { pathToFileURL } = require("node:url");
const fs = require("node:fs");
const art = (meta, path) => ({
  meta,
  src: "data:image/png;base64," + fs.readFileSync(path).toString("base64"),
});
const pets = {
  cat: art(
    { rows: 1, columns: 1, states: { idle: { row: 0, frames: 1, fps: 1 } } },
    "ui/paper-cat.png",
  ),
  bird: art(
    require("../skills/turnraft-pet/assets/example/pet.json"),
    "skills/turnraft-pet/assets/example/spritesheet.png",
  ),
};
async function exercise(browser, compact) {
  const lang = compact ? "en" : "zh";
  const id = compact ? "bird" : "cat";
  const page = await browser.newPage({
    locale: compact ? "en-US" : "zh-CN",
    colorScheme: compact ? "dark" : "light",
    reducedMotion: compact ? "reduce" : "no-preference",
    timezoneId: "Asia/Shanghai",
    viewport: compact
      ? { width: 820, height: 540 }
      : { width: 1120, height: 800 },
  });
  const errors = [];
  page.on("pageerror", (e) => errors.push(e.message));
  page.setDefaultTimeout(5000);
  await page.clock.setFixedTime(Date.parse("2026-06-15T02:00:00Z"));
  await page.exposeFunction("bridge", async (cmd, args) => {
    if (cmd === "sessions") return { sessions: [], unreadable: 0 };
    if (cmd === "usage") return { rows: [], unreadable: 0 };
    if (cmd === "pet_command" && args.req.op === "list")
      return { items: [], warnings: [] };
    if (cmd === "pet_command" && args.req.op === "load")
      return pets[args.req.id];
    return {};
  });
  await page.addInitScript(
    () => (window.__TAURI__ = { core: { invoke: window.bridge } }),
  );
  const get = (selector) => page.locator(selector);
  const click = (selector) => get(selector).click();
  const launch = () => click(".star-launch");
  const start = () => click(".star-catch .primary");
  const checkFit = async () =>
    assert.ok(
      await get(".star-catch").evaluate(
        (e) =>
          e.scrollWidth <= e.clientWidth + 1 &&
          e.scrollHeight <= e.clientHeight + 1,
      ),
    );
  try {
    await page.goto(pathToFileURL(resolve("ui/index.html")).href);
    await click("#view-pets");
    if (compact) {
      await click("[data-pet=bird]");
      await get(".care-level").waitFor();
      await click("[data-scene=garden]");
      await page.waitForFunction(
        () =>
          petSelection === "bird" &&
          document.querySelector(".pet-stage").dataset.scene === "garden",
      );
    }
    await page.screenshot({
      path: "target/star-studio-" + lang + ".png",
      animations: "disabled",
    });
    await launch();
    await checkFit();
    assert.equal(
      await get(".star-modes [aria-pressed=true]").getAttribute("data-mode"),
      compact ? "relaxed" : "timed",
    );
    await start();
    await page.evaluate(() => window.dispatchEvent(new Event("blur")));
    await get(".star-catch[data-step=paused]").waitFor();
    await page.keyboard.press("Escape");
    await get(".star-catch").waitFor({ state: "detached" });
    assert.equal(await page.evaluate(() => !!ledger().starRecords), false);
    await launch();
    await start();
    await click(".star-catch .secondary");
    await get(".star-catch[data-step=paused]").waitFor();
    await start();
    if (!compact) await get(".star-trail i.missed").waitFor();
    for (let i = compact ? 0 : 1; i < 9; i++) {
      const target = get(".star-lane[data-lit]");
      await target.waitFor();
      const key = await target.getAttribute("data-lane");
      if (i === 5) {
        await checkFit();
        await page.screenshot({ path: "target/star-catch-" + lang + ".png" });
      }
      if (i === 2) await page.keyboard.press(String((Number(key) % 3) + 1));
      else if (i % 2) await target.click();
      else await page.keyboard.press(key);
      await get(".star-trail i:not([class=''])").nth(i).waitFor();
    }
    await get(".star-catch[data-step=done]").waitFor();
    await checkFit();
    const hits = compact ? 8 : 7;
    assert.equal(await get(".star-trail i.caught").count(), hits);
    assert.equal(await page.evaluate((id) => ledger().pets[id].xp, id), 15);
    assert.equal(
      await page.evaluate((id) => PetCare.wishes(ledger(), id).played, id),
      true,
    );
    await page.screenshot({ path: "target/star-earned-" + lang + ".png" });
    await click(".star-exit");
    await page.reload();
    await click("#view-pets");
    if (compact) {
      await click("[data-pet=bird]");
      await page.waitForFunction(() =>
        document.querySelector(".care-level")?.textContent.includes("15 / 30"),
      );
    }
    await launch();
    assert.ok((await get(".star-best").textContent()).includes(hits + " / 9"));
    await click(".star-exit");
    await click("[data-routine=study]");
    await click("[data-start=chart]");
    await launch();
    assert.equal(await get(".star-catch").count(), 0);
    assert.deepEqual(errors, []);
    console.log(
      lang,
      "star challenge, pause, input, daily reward, persistence and busy check passed",
    );
  } catch (e) {
    console.error(errors);
    console.error((await get("body").innerText()).slice(-500));
    throw e;
  } finally {
    await page.close();
  }
}
(async () => {
  const browser = await chromium.launch({
    executablePath: process.env.CHROME_BIN,
  });
  try {
    await Promise.all([exercise(browser, false), exercise(browser, true)]);
  } finally {
    await browser.close();
  }
})().catch((e) => {
  console.error(e);
  process.exitCode = 1;
});
