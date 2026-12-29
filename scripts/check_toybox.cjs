// Exercise a real context menu inside the companion's small transparent window.
"use strict";
const assert = require("node:assert/strict");
const { chromium } = require("playwright-core");
const { resolve } = require("node:path");
const { pathToFileURL } = require("node:url");
const care = require("../ui/care.js");

async function check(browser, zh) {
  const page = await browser.newPage({
    viewport: { width: 180, height: 162 },
    locale: zh ? "zh-CN" : "en-US",
    colorScheme: zh ? "light" : "dark",
    reducedMotion: zh ? "no-preference" : "reduce",
  });
  const errors = [];
  page.on("pageerror", (e) => errors.push(e.message));
  page.setDefaultTimeout(3000);
  await page.addInitScript(() => {
    window.__TAURI__ = { core: { invoke: async () => ({}) } };
    localStorage.setItem("desk-options", JSON.stringify({ pet: true, petMode: "stay" }));
  });
  await page.goto(pathToFileURL(resolve("ui/pet.html")).href);
  const open = () => page.locator("#sail").click({ button: "right" });
  await open();
  await page.locator("#pet-menu").waitFor();
  assert.equal(await page.locator("#toys").isVisible(), false);
  await page.keyboard.press("Escape");
  let book = care.migrate();
  for (let day = 1; day <= 3; day++) {
    const at = new Date(2026, 5, day, 10).getTime();
    book = care.scout(book, "cat", at).book;
    book = care.use(book, "cat", "play", at, "music").book;
    book = care.begin(book, "cat", "chart", at).book;
    book = care.finish(book, "cat", true, book.routines.cat.task.end).book;
  }
  const save = (data) =>
    page.evaluate((b) => localStorage.setItem(PetCare.key, JSON.stringify(b)), data);
  await save(book);
  const toys = page.getByRole("button", { name: zh ? "玩具箱" : "Toys", exact: true });
  const toy = page.locator(".find-toy");
  for (const [tab, index, key] of [
    ["odd", 0, "nuke"],
    ["usual", 8, "lighthouse"],
  ]) {
    await open();
    await toys.click();
    await page.locator("#toy-" + tab).click();
    const buttons = page.locator("#toy-grid button");
    assert.equal(await buttons.count(), 9);
    assert.ok(
      await buttons.evaluateAll((nodes) =>
        nodes.every((b) => {
          const r = b.getBoundingClientRect();
          return (
            r.left >= 0 &&
            r.top >= 0 &&
            r.right <= innerWidth &&
            r.bottom <= innerHeight &&
            b.contains(document.elementFromPoint(r.left + r.width / 2, r.top + r.height / 2))
          );
        }),
      ),
    );
    const button = buttons.nth(index);
    const label = await button.getAttribute("aria-label");
    await button.click();
    await toy.waitFor();
    assert.equal(await toy.getAttribute("data-toy"), key);
    assert.ok((await toy.getAttribute("aria-label")).startsWith(label));
    assert.equal(await page.locator("#pet-menu").isVisible(), false);
    await page.keyboard.press("ArrowUp");
    await toy.locator(".toy-burst").waitFor();
    await page.keyboard.press("Escape");
    await toy.waitFor({ state: "detached" });
  }
  assert.deepEqual(
    await page.evaluate(() => JSON.parse(localStorage.getItem(PetCare.key))),
    JSON.parse(JSON.stringify(book)),
  );
  await save(care.begin(book, "cat", "chart", new Date(2026, 5, 4, 10).getTime()).book);
  await open();
  assert.ok(await toys.isDisabled());
  assert.deepEqual(errors, []);
  await page.close();
}
(async () => {
  const browser = await chromium.launch({ executablePath: process.env.CHROME_BIN });
  try {
    await check(browser, true);
    await check(browser, false);
  } finally {
    await browser.close();
  }
})().catch((error) => {
  console.error(error);
  process.exitCode = 1;
});
