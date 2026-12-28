const test = require("node:test");
const assert = require("node:assert/strict");
const { activitySummary, heatLevel, shiftDay } = require("../ui/activity.js");
const now = new Date(2026, 2, 9, 12);
const key = (d) =>
  [
    d.getFullYear(),
    String(d.getMonth() + 1).padStart(2, "0"),
    String(d.getDate()).padStart(2, "0"),
  ].join("-");
function skill(days, name = "draw", evidence = "call") {
  return {
    kind: "skill",
    name,
    evidence,
    ts: days == null ? null : +shiftDay(now, days),
  };
}
const sessions = [
  {
    row: { app: "codex", project: "/a/docs" },
    hits: [
      skill(0),
      skill(0),
      skill(-6, "design", "read"),
      skill(-7),
      skill(null),
    ],
  },
  {
    row: { app: "claude", project: "/b/docs" },
    hits: [
      skill(-1),
      { kind: "mcp", name: "repo", tool: "list", ts: +now },
      { kind: "mcp", name: "repo", tool: "get", ts: +now },
    ],
  },
];
const summary = (options, kind = "skill") =>
  activitySummary(
    sessions,
    kind,
    { weeks: 1, project: null, ...options },
    now,
    key,
  );
test("activity counts use local days and separate sessions from hits", () => {
  const r = summary({});
  assert.equal(r.count, 4);
  assert.equal(r.rows.length, 2);
  assert.equal(r.days.get("2026-03-09"), 2);
  assert.equal(r.start, "2026-03-03");
  assert.equal(r.counts.get("draw"), 3);
  assert.equal(summary({ weeks: 0 }).unknown, 1);
  assert.equal(summary({ weeks: 0 }).count, 6);
});
test("day drills into matching sessions without removing neighboring cells", () => {
  const r = summary({ name: "draw", day: "2026-03-09" });
  assert.equal(r.rows.length, 1);
  assert.equal(r.rows[0].hits.length, 2);
  assert.equal(r.days.size, 2);
  assert.equal(summary({ project: "/a/docs", detail: "read" }).count, 1);
  assert.equal(summary({ app: "claude", name: "design" }).count, 0);
});
test("MCP tool filters retain the server and exclude skills", () => {
  const r = summary({ name: "repo", detail: "get" }, "mcp");
  assert.equal(r.count, 1);
  assert.equal(r.details.size, 2);
  assert.equal(r.rows[0].hits[0].tool, "get");
  assert.deepEqual(
    [0, 1, 3, 7, 15].map((n) => heatLevel(n, 15)),
    [0, 1, 2, 3, 4],
  );
});

test("copied history is optional and continuations keep their original indices", () => {
  const row = { app: "codex", project: "/a" };
  const hits = [
    { ...skill(0), index: 12 },
    { ...skill(-1), copied: true, index: 2 },
    { ...skill(-2, "deploy"), copied: true, index: 1 },
  ];
  const data = [{ row, hits, version: "v1" }];
  const scope = (history, extra = {}) =>
    activitySummary(data, "skill", { project: null, history, ...extra }, now, key);
  const recent = scope();
  assert.deepEqual(recent.history, { exclude: 1, only: 2, all: 3 });
  assert.equal(recent.rows[0].version, "v1");
  assert.deepEqual(recent.rows[0].hits.map(h => h.index), [12]);
  assert.equal(recent.days.size, 1);
  assert.equal(recent.counts.has("deploy"), false);
  assert.deepEqual(scope("only").rows[0].hits.map(h => h.index), [2, 1]);
  assert.equal(scope("all", { name: "draw" }).count, 2);
  assert.equal(scope("only", { name: "draw", day: key(now) }).rows.length, 0);
  assert.equal(scope("exclude", { name: "deploy" }).history.only, 1);
  assert.equal(scope("all", { app: "claude" }).history.all, 0);
  assert.equal(scope("only", { detail: "read" }).count, 0);
  assert.equal(scope("only", { weeks: 1, project: "/b" }).count, 0);
});
