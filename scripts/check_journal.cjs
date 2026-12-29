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
    viewport: compact ? { width: 820, height: 540 } : { width: 1120, height: 800 },
  });
  const errors = [];
  page.on("pageerror", (e) => errors.push(e.message));
  page.setDefaultTimeout(5000);
  await page.clock.setFixedTime(Date.parse("2026-06-15T02:00:00Z"));
  await page.exposeFunction("bridge", async (cmd, args) => {
    if (cmd === "sessions") return { sessions: [], unreadable: 0 };
    if (cmd === "usage") return { rows: [], unreadable: 0 };
    if (cmd === "pet_command" && args.req.op === "list") return { items: [], warnings: [] };
    if (cmd === "pet_command" && args.req.op === "load") return pets[args.req.id];
    return {};
  });
  await page.addInitScript(() => (window.__TAURI__ = { core: { invoke: window.bridge } }));
  const get = (selector) => page.locator(selector);
  const click = (selector) => get(selector).click();
  const launch = () => click(".journal-launch");
  const shot = async (name) => {
    const fit = await get(".pet-journal").evaluate((e) => [
      e.scrollWidth - e.clientWidth,
      e.scrollHeight - e.clientHeight,
    ]);
    await page.screenshot({ path: "target/" + name + "-" + lang + ".png", animations: "disabled" });
    assert.ok(
      fit.every((x) => x <= 1),
      JSON.stringify(fit),
    );
  };
  const album = () => page.evaluate(() => PetCare.journal(ledger(), petSelection));
  const close = async () => {
    await page.keyboard.press("Escape");
    await page.waitForSelector(".pet-journal", { state: "detached" });
  };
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

    await launch();
    await shot("finds-start");
    await click("[data-trail=beach]");
    assert.equal((await album()).today.beach, "shell");
    await click(".journal-pin");
    assert.equal((await album()).pinned, "nuke");
    await close();
    assert.equal(await get(".pet-character .find-art").getAttribute("data-find"), "nuke");
    await launch();
    await click("[data-trail=garden]");
    await page.waitForFunction(() => !document.querySelector("dialog[open]"));
    assert.equal((await album()).today.garden, "daisy");
    await launch();
    await click("[data-trail=pier]");
    await click("[data-start=chart]");
    await launch();
    assert.ok(await get("[data-trail=beach]").isDisabled());
    await close();
    await page.clock.setFixedTime(Date.parse("2026-06-15T02:02:00Z"));
    await page.evaluate(() => window.dispatchEvent(new Event("pet-care")));
    await click(".routine-task .primary");
    assert.equal((await album()).today.pier, "bottle");
    await click("[data-routine=care]");
    await click("[data-item=snack]");
    await click("[data-item=wash]");
    await launch();
    await click(".journal-nav .choice:last-of-type");
    assert.ok((await get(".journal-log li").count()) >= 5);
    await shot("finds-log");
    await get(".journal-replay").last().click();
    const toy = get(".pet-stage .find-toy");
    await get(".find-toy[data-toy=nuke] .tr-find-fx").waitFor();
    await page.waitForTimeout(520);
    await page.screenshot({ path: "target/nuke-" + lang + ".png" });
    await page.keyboard.press("Escape");
    assert.equal(await toy.count(), 0);
    await page.clock.setFixedTime(Date.parse("2026-06-17T02:00:00Z"));
    await page.evaluate(() => {
      let b = ledger();
      const id = petSelection;
      for (let d = 1; d < 3; d++) {
        const time = Date.now() - (2 - d) * 86400000 - 120000;
        b = PetCare.scout(b, id, time).book;
        b = PetCare.use(b, id, "play", time, "ball").book;
        b = PetCare.finish(PetCare.begin(b, id, "nature", time).book, id, true, time + 90000).book;
      }
      writeLedger(b);
    });
    await launch();
    await shot("oddities");
    await click(".journal-nav .choice:nth-child(2)");
    await click("[data-key=lighthouse]");
    await click(".journal-pin");
    await shot("finds");
    await close();
    await page.reload();
    await click("#view-pets");
    if (compact) await click("[data-pet=bird]");
    await get(".pet-character [data-find=lighthouse]").waitFor();
    assert.equal((await album()).pinned, "lighthouse");
    await launch();
    await click(".journal-nav .choice:nth-child(2)");
    await click(".journal-pin");
    assert.equal((await album()).pinned, "");
    assert.equal(await get(".find-cell:visible").count(), 9);
    await close();
    const startBook = await page.evaluate(() => localStorage.getItem(PetCare.key));
    const keys = await page.evaluate(() => [
      ...PetCare.oddities,
      ...Object.values(PetCare.trails).flat(),
    ]);
    for (const [index, key] of keys.entries()) {
      await launch();
      if (index >= 9) await click(".journal-nav .choice:nth-child(2)");
      await click(".find-cell[data-key=" + key + "]");
      await click(".journal-use");
      await get(".find-toy[data-toy=" + key + "] .tr-find-fx").waitFor();
      assert.equal(await toy.count(), 1);
      if (key === "ufo" || key === "hole") {
        await page.waitForTimeout(500);
        await get(".pet-stage").screenshot({ path: "target/" + key + "-" + lang + ".png" });
      }
      if (key === "nuke") {
        const start = await toy.boundingBox();
        const x = start.x + start.width / 2,
          y = start.y + start.height / 2;
        await page.mouse.move(x, y);
        await page.mouse.down();
        await page.mouse.move(x - 70, y - 68, { steps: 6 });
        const high = await toy.boundingBox();
        assert.ok(high.x < start.x - 30 && high.y < start.y - 30);
        await page.waitForTimeout(120);
        await page.mouse.up();
        await get(".find-toy .tr-find-fx").waitFor();
        await page.waitForFunction(
          (y) => Math.abs(document.querySelector(".find-toy").getBoundingClientRect().y - y) < 2,
          start.y,
        );
        await toy.focus();
        await page.keyboard.press("ArrowRight");
        await page.keyboard.press("Enter");
        assert.equal(await get(".find-toy .tr-find-fx").count(), 1);
      }
      await click(".find-controls button");
      assert.equal(await toy.count(), 0);
    }
    assert.equal(await page.evaluate(() => localStorage.getItem(PetCare.key)), startBook);
    await click("[data-pet=" + (compact ? "cat" : "bird") + "]");
    await page.waitForFunction((id) => petSelection !== id, id);
    await get(".journal-launch").waitFor();
    assert.equal(Object.keys((await album()).items).length, 0);
    assert.deepEqual(errors, []);
    console.log(
      lang,
      "journal actions, all 18 toys, interactions, per-pet pinning, storage and layout passed",
    );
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
