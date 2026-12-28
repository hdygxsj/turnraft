const test = require("node:test");
const assert = require("node:assert/strict");
const { scoped, matches, projects } = require("../ui/filters.js");

const rows = [
  { app: "claude", title: "Build", project: "/work/api" },
  { app: "codex", title: "Build", project: "/work/api" },
  { app: "codex", title: "Fix", project: "/work/api" },
  { app: "claude", title: "Read", project: "/work/docs" },
  { app: "codex", title: "Build", project: "/other/api" },
  { app: "cursor", title: "Unmapped", project: "" },
];
test("project counts include only the selected agent", () => {
  const groups = projects(scoped(rows, "codex"));
  assert.deepEqual([...groups.get("/work")], [["/work/api", 2]]);
  assert.equal(groups.get("/other").get("/other/api"), 1);
  assert.equal(projects(scoped(rows, "all")).get("/work").get("/work/api"), 3);
  assert.equal(projects(scoped(rows, "claude")).has("/other"), false);
});
test("identical folder names and workspace filters use full paths", () => {
  const ids = (folder) =>
    scoped(rows, "codex").filter((r) => matches(r.project, folder));
  assert.equal(ids({ workspace: false, path: "/work/api" }).length, 2);
  assert.equal(ids({ workspace: true, path: "/other" }).length, 1);
  assert.equal(ids({ workspace: false, path: "/other/api" }).length, 1);
  assert.equal(ids(null).length, 3);
});
test("session and folder searches compose without leaking other agents", () => {
  const scope = scoped(rows, "codex", "BUILD");
  assert.equal(scope.length, 2);
  assert.deepEqual(
    [...projects(scope, "WORK").get("/work")],
    [["/work/api", 1]],
  );
  assert.equal(projects(scope, "docs").size, 0);
  assert.equal(projects(scoped(rows, "cursor")).get("").get(""), 1);
});

const { library, update, pinnedFirst } = require("../ui/filters.js");
const catalog = rows.map((r, i) => ({ ...r, key: r.app + ":" + i }));

test("local titles remain searchable by original name and never change source data", () => {
  const key = catalog[1].key;
  const edit = update(new Map(), [key], "title", "Alternate");
  const saved = new Map(JSON.parse(JSON.stringify([...edit])));
  const view = library(catalog, saved, false).rows;
  assert.equal(scoped(view, "codex", "alternate")[0].key, key);
  assert.equal(scoped(view, "codex", "build")[0].title, "Alternate");
  assert.equal(scoped(view, "claude", "alternate").length, 0);
  assert.equal(catalog[1].title, "Build");
  assert.equal(update(saved, [key], "title", "").size, 0);
});

test("project pins use full paths and session pins sort only inside a project", () => {
  const folders = update(new Map(), ["folder:/other/api"], "pinned", true);
  const pins = update(folders, [catalog[2].key], "pinned", true);
  const view = library(catalog, pins, false).rows;
  assert.equal(view[0].project, "/other/api");
  assert.equal(view[1].key, catalog[0].key);
  const group = view.filter((r) => r.project === "/work/api").sort(pinnedFirst);
  assert.deepEqual(group.map((r) => r.key), ["codex:2", "claude:0", "codex:1"]);
  assert.equal(folders.size, 1);
});

test("bulk archive isolates normal copy candidates and unarchive retains pins", () => {
  const keys = ["claude:0", "codex:2"];
  const pinned = update(new Map(), [keys[1]], "pinned", true);
  const saved = update(pinned, keys, "archived", true);
  const active = library(catalog, saved, false);
  assert.equal(active.archiveCount, 2);
  assert.equal(projects(scoped(active.rows, "all")).get("/work").get("/work/api"), 1);
  assert.deepEqual(library(catalog, saved, true).rows.map((r) => r.key), keys);
  assert.deepEqual(update(saved, keys, "archived", false), pinned);
});

test("range selection follows filtered order without changing hidden keys", () => {
  const { checkRange } = require("../ui/filters.js");
  const keys = new Set(["hidden"]);
  const visible = ["e", "b", "d", "a"].map(key => ({ key }));
  checkRange(keys, visible, true, "b", "a");
  assert.deepEqual([...keys], ["hidden", "b", "d", "a"]);
  checkRange(keys, visible, false, "d", "hidden");
  assert.deepEqual([...keys], ["hidden", "b", "a"]);
  checkRange(keys, visible, true, "missing", "a");
  assert.deepEqual([...keys], ["hidden", "b", "a"]);
  checkRange(keys, visible, false);
  assert.deepEqual([...keys], ["hidden"]);
});
