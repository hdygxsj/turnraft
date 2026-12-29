// Exercise the contributor command without installing a browser or touching
// the user's CLI. The fixture includes a path with spaces and a failed check.
const { test } = require("node:test");
const assert = require("node:assert/strict");
const { spawnSync } = require("node:child_process");
const fs = require("node:fs");
const os = require("node:os");
const path = require("node:path");

function fixture(t, env = {}) {
  const root = fs.realpathSync(fs.mkdtempSync(path.join(os.tmpdir(), "turnraft ui ")));
  t.after(() => fs.rmSync(root, { recursive: true, force: true }));
  const scripts = path.join(root, "scripts");
  fs.mkdirSync(scripts);
  const runner = path.join(scripts, "run_ui.cjs");
  fs.copyFileSync(path.resolve(__dirname, "../scripts/run_ui.cjs"), runner);
  const summary = path.join(root, "summary");
  const cli = path.join(root, "user cli");
  const add = (name, body) => fs.writeFileSync(path.join(scripts, name), body);
  const run = (...args) => spawnSync(process.execPath, [runner, ...args], {
    cwd: scripts, encoding: "utf8", timeout: 12000,
    env: {
      PATH: process.env.PATH, GITHUB_ACTIONS: "true", GITHUB_STEP_SUMMARY: summary,
      CHROME_BIN: process.execPath, NATIVE_CODEX_LIST: "1", ...env,
    },
  });
  const prepare = () => {
    fs.mkdirSync(path.join(scripts, "node_modules"));
    add("node_modules/playwright-core.js", "exports.chromium = {};");
    fs.writeFileSync(cli, "unused", { mode: 0o755 });
  };
  return { root, add, cli, prepare, run, summary };
}

test("UI check names are discovered before dependencies, unknown selections run nothing", t => {
  const { add, run, summary } = fixture(t);
  assert.notEqual(run("--list").status, 0);
  add("check_z.cjs", "throw Error('should not run');");
  add("check_a_2.cjs", "");
  add("check_native.py", "");
  add("helper.cjs", "");
  const listed = run("--list");
  assert.equal(listed.status, 0, listed.stderr);
  assert.equal(listed.stdout, "a_2\nz\n");
  const bad = run("z", "../helper");
  assert.notEqual(bad.status, 0);
  assert.match(bad.stderr, /Unknown UI check/);
  for (const limit of ["0", "one", "3.2", "2147483648"]) {
    const result = run("--timeout-ms", limit);
    assert.equal(result.status, 1);
    assert.match(result.stderr, /--timeout-ms/);
  }
  assert(!fs.existsSync(summary));
});

test("UI check failures propagate, later cases run, and only names and outcomes reach the summary", t => {
  const { add, cli, prepare, run, summary } = fixture(t);
  prepare();
  add("check_broken.cjs", "console.error('private diagnostic'); process.exitCode = 2;");
  add("check_next.cjs", `
    const assert = require("node:assert/strict");
    assert.equal(process.env.NATIVE_CODEX_LIST, undefined);
    assert.equal(process.env.CHROME_BIN, process.execPath);
    assert.equal(process.argv[2], require("node:path").resolve("user cli"));
  `);
  const all = run("--cli", cli);
  assert.equal(all.status, 1, all.stderr);
  assert.match(all.stdout, /2 checks, 1 failed/, all.stderr);
  assert.match(all.stderr, /Failed checks: broken/);
  const report = fs.readFileSync(summary, "utf8");
  assert.match(report, /broken. \| FAIL/);
  assert.match(report, /next. \| PASS/);
  assert(!report.includes("private") && !report.includes(cli));
  const subset = run("--cli", cli, "next", "next");
  assert.equal(subset.status, 0, subset.stderr);
  assert.match(subset.stdout, /1 check, 0 failed/);
});

test("Linux prefers Chrome, then Playwright's installed Chromium, before PATH wrappers", t => {
  const { root, add, prepare, cli, run } = fixture(t, { CHROME_BIN: "" });
  prepare();
  // Only the fixture runner imports this module. No installed browser is used.
  add("node_modules/playwright-core.js", `
    Object.defineProperty(process, "platform", { value: "linux" });
    process.env.PATH = ["wrappers", "stable"].join(require("node:path").delimiter);
    exports.chromium = { executablePath: () => require("node:path").resolve("installed") };
  `);
  add("check_show.cjs", "console.log('browser=' + require('node:path').basename(process.env.CHROME_BIN));");
  const executable = file => {
    const dest = path.join(root, "scripts", file);
    fs.mkdirSync(path.dirname(dest), { recursive: true });
    fs.writeFileSync(dest, "", { mode: 0o755 });
  };
  for (const file of ["wrappers/chromium-browser", "installed", "stable/google-chrome"]) {
    executable(file);
    const result = run("--cli", cli);
    assert.equal(result.status, 0, result.stderr);
    assert.ok(result.stdout.includes("browser=" + path.basename(file)), result.stdout);
  }
});

const unix = { skip: process.platform === "win32" };
test("a timeout stops the process group, records failure and continues to the next check", unix, t => {
  const { root, add, prepare, cli, run, summary } = fixture(t);
  prepare();
  add("helper.cjs", `
    process.on("SIGTERM", () => {
      require("node:fs").writeFileSync("helper-stopped", "term");
      process.exit(0);
    });
    setTimeout(() => process.exit(1), 8000);
  `);
  add("check_stuck.cjs", `
    // Simulate a blocked check with a running CLI helper. Ignore the graceful
    // shutdown request so the runner has to escalate.
    process.on("SIGTERM", () => {});
    require("node:child_process").spawn(process.execPath, ["scripts/helper.cjs"]);
    setTimeout(() => process.exit(0), 8000);
  `);
  add("check_after.cjs", "require('node:fs').readFileSync('helper-stopped');");
  const result = run("--cli", cli, "--timeout-ms", "1200", "stuck", "after");
  assert.equal(result.status, 1, result.stderr);
  assert.match(result.stderr, /stuck timed out after 1200 ms/);
  assert.match(result.stdout, /2 checks, 1 failed/);
  assert.equal(fs.readFileSync(path.join(root, "helper-stopped"), "utf8"), "term");
  const report = fs.readFileSync(summary, "utf8");
  assert.match(report, /stuck. \| TIMEOUT/);
  assert.match(report, /after. \| PASS/);
});

test("external cancellation and an interrupted child both stop the suite", unix, t => {
  const { root, add, prepare, cli, run, summary } = fixture(t);
  prepare();
  add("check_next.cjs", "throw Error('should not run');");
  add("check_interrupt.cjs", 'process.kill(process.pid, "SIGINT");');
  const interrupted = run("--cli", cli, "interrupt", "next");
  assert.equal(interrupted.status, 130, interrupted.stderr);
  assert.match(interrupted.stderr, /Browser checks interrupted/);
  assert.doesNotMatch(interrupted.stdout, /UI · next/);
  add("check_cancel.cjs", `
    process.on("SIGTERM", () => {
      require("node:fs").writeFileSync("stopped", "term");
      process.exit(0);
    });
    process.kill(process.ppid, "SIGTERM");
    setTimeout(() => process.exit(1), 8000);
  `);
  const cancelled = run("--cli", cli, "cancel", "next");
  assert.equal(cancelled.status, 143, cancelled.stderr);
  assert.match(cancelled.stderr, /Browser checks interrupted/);
  assert.doesNotMatch(cancelled.stdout, /UI · next/);
  assert.equal(fs.readFileSync(path.join(root, "stopped"), "utf8"), "term");
  assert(!fs.existsSync(summary));
});

test("missing SQLite stops the selected suite before launching checks", t => {
  const { add, cli, prepare, run } = fixture(t, { NODE_OPTIONS: "--require ./no-sqlite.cjs" });
  prepare();
  add("no-sqlite.cjs", `
    delete process.env.NODE_OPTIONS;
    const mod = require("node:module");
    const original = mod.isBuiltin;
    mod.isBuiltin = name => name !== "node:sqlite" && original(name);
  `);
  add("check_a.cjs", "");
  add("check_opencode_member.cjs", "");
  add("check_resume.cjs", "");
  const result = run("--cli", cli);
  assert.equal(result.status, 1);
  assert.match(result.stderr, /node:sqlite for opencode_member, resume.*Node.js 22/);
  assert.equal(result.stdout, "");
  assert.equal(run("--list").status, 0);
  assert.equal(run("--cli", cli, "a").status, 0);
});
