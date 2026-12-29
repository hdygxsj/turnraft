// The same browser suite runs in a checkout and on CI. Each script owns its
// fixtures and browser, so a failed case can't leave state in the next one.
"use strict";
const fs = require("node:fs");
const path = require("node:path");
const { spawn } = require("node:child_process");
const { once } = require("node:events");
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
  const dirs = (process.env.PATH || "").split(path.delimiter).filter(Boolean);
  const find = name => dirs.map(dir => path.join(dir, name)).find(executable);
  const chrome = process.platform === "darwin"
    ? "/Applications/Google Chrome.app/Contents/MacOS/Google Chrome"
    : find("google-chrome");
  if (chrome && executable(chrome)) return path.resolve(chrome);
  // Some Ubuntu images have executable chromium wrappers without a browser.
  const cached = chromium.executablePath();
  if (executable(cached)) return cached;
  return path.resolve(find("chromium") || find("chromium-browser") || cached);
}

async function check(name, cli, cwd, env, timeout) {
  // Keep each check's CLI helpers in their own process group. Give Playwright
  // time to close its browser, then reap any remaining helpers before continuing.
  const grouped = process.platform !== "win32";
  const child = spawn(process.execPath, [`scripts/check_${name}.cjs`, cli], {
    cwd, env, stdio: "inherit", detached: grouped,
  });
  function send(signal) {
    if (!child.pid) return;
    if (!grouped) return child.kill(signal);
    try {
      process.kill(-child.pid, signal);
    } catch (error) {
      if (error.code !== "ESRCH") throw error;
    }
  }
  let interrupted, force, timedOut = false;
  function stop(signal) {
    if (force) return send("SIGKILL");
    send(signal);
    force = setTimeout(() => send("SIGKILL"), 2000);
  }
  function cancel(signal) {
    interrupted ||= signal;
    stop(signal);
  }
  process.on("SIGINT", cancel);
  process.on("SIGTERM", cancel);
  const timer = setTimeout(() => {
    timedOut = true;
    stop("SIGTERM");
  }, timeout);
  try {
    const [status, signal] = await once(child, "exit");
    if (grouped) send("SIGKILL");
    return { status, signal: interrupted || signal, timedOut: timedOut && !interrupted };
  } finally {
    clearTimeout(timer);
    clearTimeout(force);
    process.off("SIGINT", cancel);
    process.off("SIGTERM", cancel);
  }
}

async function main() {
  const { values, positionals } = parseArgs({
    options: {
      cli: { type: "string" }, list: { type: "boolean" },
      "timeout-ms": { type: "string", default: "120000" },
    },
    allowPositionals: true,
  });
  const timeout = Number(values["timeout-ms"]);
  if (!Number.isInteger(timeout) || timeout < 1 || timeout > 2147483647)
    throw Error("--timeout-ms must be an integer between 1 and 2147483647.");
  const cases = fs.readdirSync(__dirname, { withFileTypes: true })
    .filter(file => file.isFile() && /^check_[a-z0-9_]+\.cjs$/.test(file.name))
    .map(file => file.name.slice(6, -4)).sort();
  if (!cases.length) throw Error("No UI checks found");
  if (values.list) return console.log(cases.join("\n"));
  const selected = positionals.length ? [...new Set(positionals)] : cases;
  for (const name of selected) {
    if (!cases.includes(name)) throw Error(`Unknown UI check: ${name}. Use --list to see available checks.`);
  }
  const sqlite = selected.filter(name => name === "opencode_member" || name === "resume");
  if (sqlite.length && !require("node:module").isBuiltin("node:sqlite"))
    throw Error(`Missing node:sqlite for ${sqlite.join(", ")}. Use Node.js 22 with SQLite enabled (tested with 22.22.2). Running ${process.version}.`);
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
    const result = await check(name, cli, root, env, timeout);
    const seconds = ((performance.now() - start) / 1000).toFixed(1);
    if (result.timedOut) console.error(`${name} timed out after ${timeout} ms`);
    if (env.GITHUB_ACTIONS) console.log("::endgroup::");
    if (!result.timedOut && (result.signal === "SIGINT" || result.signal === "SIGTERM")) {
      console.error("Browser checks interrupted");
      process.exitCode = result.signal === "SIGINT" ? 130 : 143;
      return;
    }
    const status = result.timedOut ? "TIMEOUT" : result.status === 0 ? "PASS" : "FAIL";
    if (status !== "PASS") failed.push(name);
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

main().catch(error => {
  console.error(error.message);
  process.exitCode = 1;
});
