const test = require("node:test");
const assert = require("node:assert/strict");
const { aggregate, rankSessions, usageMatches } = require("../ui/usage-sessions.js");
const rows = [
  {
    session: "claude:a",
    day: "2026-02-28",
    model: "first",
    project: "/a",
    cost_usd: 0.1,
    total: 10,
    input: 10,
  },
  {
    session: "claude:a",
    day: "2026-03-01",
    model: "second",
    project: "/b",
    cost_usd: 0.2,
    total: 20,
    output: 20,
  },
  {
    session: "codex:b",
    day: "2026-03-01",
    model: "third",
    project: "/a",
    cost_usd: 0.1,
    total: 40,
    read: 40,
  },
  {
    session: "codex:b",
    day: "2026-03-02",
    model: "alias",
    project: "/a",
    cost_usd: null,
    total: 50,
    unpriced_tokens: 50,
  },
  {
    session: "codex:c",
    day: "2026-03-02",
    model: "alias",
    project: "/a",
    cost_usd: null,
    total: 60,
    unpriced_tokens: 60,
  },
];
test("session totals preserve unknown and partial prices across models and days", () => {
  const sums = aggregate(rows, "session");
  assert.equal(sums.get("claude:a").cost_usd, 0.3);
  assert.equal(sums.get("codex:b").cost_usd, 0.1);
  assert.equal(sums.get("codex:b").unpriced_tokens, 50);
  assert.equal(sums.get("codex:c").cost_usd, null);
  const all = aggregate(rows, "all").get("");
  assert.equal(all.total, 180);
  assert.equal(all.unpriced_tokens, 110);
  assert.equal(all.cost_usd, 0.4);
});
test("ranking and scope selection use full session keys and exact dates", () => {
  for (const [order, expected] of [
    ["total", "codex:b"],
    ["cost_usd", "claude:a"],
    ["unpriced_tokens", "codex:c"],
  ])
    assert.equal(rankSessions(rows, order)[0].key, expected);
  const matching = (key, value) => rows.filter((row) => usageMatches(row, { key, value }));
  assert.equal(matching("month", "2026-03").length, 4);
  assert.equal(matching("day", "2026-03-01").length, 2);
  assert.equal(matching("project", "/b").length, 1);
  assert.equal(matching("model", "alias").length, 2);
  assert.equal(matching("model", "ali").length, 0);
  assert.equal(rankSessions(matching("month", "2026-03"), "cost_usd").length, 3);
  assert.equal(rows.filter((row) => usageMatches(row, null)).length, 5);
});

test("log-source filters separate child work without inflating the parent chat count", () => {
  const logs = [
    { ...rows[0], source: "standard" },
    { ...rows[1], source: "subagent" },
    { ...rows[2], source: "archived" },
  ];
  const ranked = rankSessions(logs, "total");
  assert.equal(ranked.length, 2);
  assert.equal(ranked[1].data.total, 30);
  assert.equal(ranked[1].data.cost_usd, 0.3);
  assert.deepEqual([...ranked[1].sources], ["standard", "subagent"]);
  const source = { key: "source", value: "subagent" };
  const month = { key: "month", value: "2026-03" };
  assert.deepEqual(
    logs.filter((r) => usageMatches(r, [source, month])),
    [logs[1]],
  );
  assert.equal(aggregate(logs, "source").get("archived").total, 40);
});
