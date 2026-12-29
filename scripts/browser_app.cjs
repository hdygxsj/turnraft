"use strict";
const { join } = require("node:path");

// Chromium may assign a new storage area to file: pages on reload. Give
// persistence checks one origin, as the desktop webviews have. All requests
// terminate in Playwright, with no HTTP server or network access.
const origin = "https://turnraft.test";
const petUrl = origin + "/pet.html";
async function openApp(page) {
  await page.route("**/*", (route) => {
    const url = new URL(route.request().url());
    if (url.origin !== origin || !/^\/(?:[\w-]+\/)*[\w.-]+\.(?:html|js|css|png|jpg|svg|webp)$/.test(url.pathname))
      return route.abort();
    return route.fulfill({ path: join(__dirname, "..", "ui", url.pathname) });
  });
  await page.goto(origin + "/index.html");
}

module.exports = { openApp, petUrl };
