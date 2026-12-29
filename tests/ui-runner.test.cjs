// Exercise the contributor command without installing a browser or touching
// the user's CLI. The fixture includes a path with spaces and a failed check.
const { test } = require("node:test");
const assert = require("node:assert/strict");
const { spawnSync } = require("node:child_process");
const fs = require("node:fs");
const os = require("node:os");
const path = require("node:path");

function fixture(t) {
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
    cwd: scripts, encoding: "utf8",
    env: {
      PATH: process.env.PATH, GITHUB_ACTIONS: "true", GITHUB_STEP_SUMMARY: summary,
      CHROME_BIN: process.execPath, NATIVE_CODEX_LIST: "1",
    },
  });
  const prepare = () => {
    fs.mkdirSync(path.join(scripts, "node_modules"));
    add("node_modules/playwright-core.js", "exports.chromium = {};");
    fs.writeFileSync(cli, "unused", { mode: 0o755 });
  };
  return { add, cli, prepare, run, summary };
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
