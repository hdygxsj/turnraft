"use strict";
const test = require("node:test");
const assert = require("node:assert/strict");
const { teamHistoryEntries, teamHistoryHits, teamQuoteText } = require("../ui/team-history.js");

test("help links anchor to a valid report, including native inserts and reassignments", () => {
  const chat = {
    events: [
      {type:"user", text:"Check checkout"},
      {type:"delegate", to:"codex:sub1", call:1, task:"Check price"},
      {type:"report", from:"codex:sub1", call:1, text:"Discount is applied twice"},
      {type:"delegate", to:"claude", call:2, task:"Investigate"},
      {type:"stopped", reason:"failed"},
      {type:"delegate", to:"codex:2", call:3, retry_of:2, task:"Inspect coupons"},
    ],
    help_requests:{1:{role:"Refund audit", task:"Verify retry #5"}},
    help_for:{2:1, 3:1},
  };
  const desktop = {messages: Array.from({length: 90}, () => ({type:"user", text:"Wait", after:3}))};
  const rows = teamHistoryEntries({chat, desktop});
  assert.deepEqual(rows[1].help.responses.map(link => link.index), [92, 93]);
  assert.deepEqual(rows[93].requester, {index:1, member:"codex:sub1", call:1});
  assert.equal(teamHistoryHits(rows, "", "all").length, 95);
  assert.equal(teamHistoryHits(rows, "", "help").length, 1);
  assert.equal(teamHistoryHits(rows, "discount", "help")[0].field, "report");
  assert.equal(teamHistoryHits(rows, "audit", "member:codex:sub1")[0].field, "helpRole");
  assert.equal(teamHistoryHits(rows, "#5", "all")[0].field, "helpTask");
  assert.equal(teamHistoryHits(rows, "retry", "member:codex:2").length, 0);
  assert.equal(teamHistoryHits(rows, "price", "help").length, 0);
  chat.events.splice(3, 0, {type:"user", text:"Next turn"});
  assert(!teamHistoryEntries({chat}).some(row => row.requester));
  chat.events[2].from = "claude";
  assert(!teamHistoryEntries({chat}).some(row => row.help));
});

test("search the role as recorded at assignment time without duplicating empty searches", () => {
  const events = [
    { type: "delegate", to: "claude:sub1", call: 1, task: "Check totals" },
    { type: "stopped", reason: "cancelled" },
    { type: "delegate", to: "claude:sub2", call: 2, task: "Check coupons" },
    { type: "report", from: "claude:sub2", call: 2, text: "Looks good" },
  ];
  const chat = { events, invites: {1:{role:"Delivery"}}, assignment_scopes:{2:{role:"Refund audit"}} };
  const entries = teamHistoryEntries({chat});
  assert.equal(teamHistoryHits(entries, "", "all").length, 3);
  assert.equal(teamHistoryHits(entries, "delivery", "member:claude:sub2").length, 0);
  assert.equal(teamHistoryHits(entries, "delivery", "member:claude:sub1")[0].field, "role");
  assert.equal(teamHistoryHits(entries, "audit", "assignments")[0].value, "Refund audit");
  assert.equal(teamHistoryHits(entries, "audit", "external").length, 0);
});

test("index assignments with the correct reports, including native inserts and retries", () => {
  const events = [
    { type: "delegate", to: "codex:2", call: 1, task: "Test" },
    { type: "stopped", reason: "failed" },
    { type: "delegate", to: "claude", call: 2, retry_of: 1, task: "Test" },
    { type: "report", from: "claude", call: 2, text: "All passed" },
    { type: "reply", text: "Go ahead" },
  ];
  const messages = [
    { type: "user", text: "Test again", after: 2 },
    { type: "delegate", to: "unknown", task: "ignore", after: 4 },
  ];
  const entries = teamHistoryEntries({ chat: { events }, desktop: { messages } });
  assert.equal(entries.length, 4);
  assert.deepEqual(
    teamHistoryHits(entries, "", "assignments").map((h) => h.field),
    ["report", "task", "task"],
  );
  assert.deepEqual(
    teamHistoryHits(entries, "test", "all").map((h) => h.index),
    [2, 1, 0],
  );
  assert.equal(teamHistoryHits(entries, "test", "external")[0].value, "Test again");
  assert.equal(teamHistoryHits(entries, "passed", "member:codex:2").length, 0);
  assert.equal(teamHistoryHits(entries, "passed", "member:claude")[0].match, "passed");
  for (const wrong of [{ from: "codex:2" }, { call: 1 }]) {
    const copy = structuredClone(events);
    Object.assign(copy[3], wrong);
    assert(!teamHistoryEntries({ chat: { events: copy } }).some((e) => e.report));
  }
});

test("team search uses literal UTF-16 offsets and ignores hidden fields", () => {
  const text = "📦 订单 $5.30 [A+B] (ok)?";
  const entries = [{ event: { type: "reply", text, secret: "unrelated" } }];
  const [hit] = teamHistoryHits(entries, "$5.30 [a+b] (OK)?", "all");
  assert.equal(hit.offset, 6);
  assert.equal(hit.match, text.slice(hit.offset));
  assert.equal(teamHistoryHits(entries, "unrelated", "all").length, 0);
  assert.equal(teamHistoryHits(entries, "$5x30", "all").length, 0);
});

test("quotes preserve drafts, prefix each line and check byte length after formatting", () => {
  assert.equal(
    teamQuoteText("draft", "Claude", "a\r\nb\rc\n\nz"),
    "draft\n\nClaude\n> a\n> b\n> c\n> \n> z",
  );
  assert.equal(teamQuoteText("", "x", "a".repeat(32764)).length, 32768);
  assert.equal(teamQuoteText("", "x", "a".repeat(32765)), null);
  assert.equal(teamQuoteText("草稿", "x", "书".repeat(11000)), null);
});
