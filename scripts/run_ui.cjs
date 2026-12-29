// The same browser suite runs in a checkout and on CI. Each script owns its
// fixtures and browser, so a failed case can't leave state in the next one.
"use strict";
const fs = require("node:fs");
const path = require("node:path");
const { spawnSync } = require("node:child_process");
const { parseArgs } = require("node:util");

function executable(file) {
  try {
    fs.accessSync(file, fs.constants.X_OK);
    return fs.statSync(file).isFile();
  } catch {
    return false;
  }
}

function browser() {
  const { chromium } = require("playwright-core");
  if (process.env.CHROME_BIN) return path.resolve(process.env.CHROME_BIN);
  const paths = process.platform === "darwin"
    ? ["/Applications/Google Chrome.app/Contents/MacOS/Google Chrome"]
    : (process.env.PATH || "").split(path.delimiter).filter(Boolean).flatMap(dir =>
        ["google-chrome", "chromium", "chromium-browser"].map(name => path.join(dir, name)));
  return path.resolve(paths.find(executable) || chromium.executablePath());
}

function main() {
  const { values, positionals } = parseArgs({
    options: { cli: { type: "string" }, list: { type: "boolean" } },
    allowPositionals: true,
  });
  const cases = fs.readdirSync(__dirname, { withFileTypes: true })
    .filter(file => file.isFile() && /^check_[a-z0-9_]+\.cjs$/.test(file.name))
    .map(file => file.name.slice(6, -4)).sort();
  if (!cases.length) throw Error("No UI checks found");
  if (values.list) return console.log(cases.join("\n"));
  const selected = positionals.length ? [...new Set(positionals)] : cases;
  for (const name of selected) {
    if (!cases.includes(name)) throw Error(`Unknown UI check: ${name}. Use --list to see available checks.`);
  }
  const root = path.dirname(__dirname);
  const cli = values.cli ? path.resolve(values.cli) : path.join(root, "target/release/turnraft");
  if (!executable(cli)) throw Error("Build the CLI with cargo build --release --locked -p turnraft or specify --cli PATH.");
  let chrome;
  try {
    chrome = browser();
  } catch (error) {
    if (error.code !== "MODULE_NOT_FOUND") throw error;
    throw Error("Install Playwright Core with npm ci --prefix scripts --ignore-scripts.");
  }
  if (!executable(chrome)) throw Error("Set CHROME_BIN to a Chrome or Chromium executable.");
  fs.mkdirSync(path.join(root, "target"), { recursive: true });
  const env = { ...process.env, CHROME_BIN: chrome };
  // Native checks require a separate, explicit invocation of their script.
  delete env.NATIVE_CODEX_LIST;
  const failed = [];
  const rows = ["| Browser check | Result | Time |", "| --- | --- | ---: |"];
  for (const name of selected) {
    console.log((env.GITHUB_ACTIONS ? "::group::" : "\n") + "UI · " + name);
    const start = performance.now();
    const result = spawnSync(process.execPath, [`scripts/check_${name}.cjs`, cli], {
      cwd: root, env, stdio: "inherit",
    });
    const seconds = ((performance.now() - start) / 1000).toFixed(1);
    if (env.GITHUB_ACTIONS) console.log("::endgroup::");
    if (result.error) throw result.error;
    if (result.signal === "SIGINT" || result.signal === "SIGTERM")
      throw Error("Browser checks interrupted");
    if (result.status !== 0) failed.push(name);
    const status = result.status === 0 ? "PASS" : "FAIL";
    rows.push(`| \`${name}\` | ${status} | ${seconds}s |`);
    console.log(`${status} ${name} (${seconds}s)`);
  }
  // Keep paths, screenshots and diagnostics out of the public summary.
  if (env.GITHUB_ACTIONS && env.GITHUB_STEP_SUMMARY)
    fs.appendFileSync(env.GITHUB_STEP_SUMMARY, rows.join("\n") + "\n");
  console.log(`${selected.length} ${selected.length === 1 ? "check" : "checks"}, ${failed.length} failed`);
  if (failed.length) {
    console.error(`Failed checks: ${failed.join(" ")}`);
    process.exitCode = 1;
  }
}

try {
  main();
} catch (error) {
  console.error(error.message);
  process.exitCode = 1;
}
