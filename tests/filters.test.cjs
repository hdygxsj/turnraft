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
