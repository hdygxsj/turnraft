"use strict";
const test = require("node:test");
const assert = require("node:assert/strict");
const { teamHistoryEntries } = require("../ui/team-history.js");
const { collect, info, filter } = require("../ui/team-assignments.js");

const delegate = (call, to, task, retry_of) => ({type: "delegate", call, to, task, retry_of});
const report = (call, from, text) => ({type: "report", call, from, text});
const stop = reason => ({type: "stopped", reason});
const numbers = rows => rows.map(row => row.entry.event.call);

function index(job) {
  const entries = teamHistoryEntries(job);
  const result = collect(job, entries);
  for (const {entry, pos} of result.items) {
    assert.equal(entries[pos], entry);
    assert.equal(job.chat.events[entry.index], entry.event);
  }
  return result;
}

test("one-off file access belongs to a single assignment, even if it stopped", () => {
  const guest = "codex:sub1";
  const {items} = index({state:"review", team:{members:[]}, chat:{
    events:[
      {type:"user",text:"Check refunds"},
      delegate(1, guest, "Read"), report(1, guest, "OK"),
      delegate(2, guest, "Edit"), stop("failed"),
      delegate(3, guest, "Retry", 2), report(3, guest, "Done"),
      delegate(4, guest, "Recheck"),
    ], write_once:[2, 4], guests:{[guest]:{role:"test",write:false}},
  }});
  assert.deepEqual(numbers(filter(items, guest, "write_once", "")), [2]);
  assert.deepEqual(numbers(filter(items, "", "write_once", "#2")), [2]);
  assert.deepEqual(filter(items, guest, "write_once", "Retry"), []);
});

test("retain past instances and per-call threads across roster changes and native inserts", () => {
  const job = {
    state: "done",
    team: {members: ["codex:2"], roles: {"codex:2": "Current role"}},
    chat: {
      events: [
        {type: "user", text: "Check order"},
        delegate(1, "codex:2", "Price"), report(1, "codex:2", "Price checked"),
        delegate(2, "claude:sub1", "Tax"), report(2, "claude:sub1", "Tax checked"),
        delegate(3, "opencode", "Stock"), report(3, "opencode", "In stock"),
        {type: "reply", text: "Done"},
        {type: "user", text: "Check again"},
        delegate(4, "codex:2", "Count"), report(4, "codex:2", "Count checked"),
        delegate(5, "qoder-cli", "Dispatch"), report(5, "qoder-cli", "Ready"),
      ],
      assignment_scopes: {1: {role: "Old auditor", write: false}, 4: {role: "Counter", write: true}},
      invites: {2: {agent: "claude", role: "Tax specialist"}},
      dismissed: ["claude:sub1"],
      codex_threads: {1: "first", 4: "second"},
      claude_threads: {2: {id: "removed", write: false}},
      opencode_threads: {3: {id: "former", write: true}},
    },
    desktop: {messages: [
      ...Array.from({length: 90}, () => ({type: "user", text: "External turn", after: 2})),
      {...delegate(99, "codex", "Not a real assignment"), after: 3},
    ]},
  };
  const {items, members} = index(job);
  assert.deepEqual(numbers(items), [5, 4, 3, 2, 1]);
  assert.deepEqual([...members.keys()], ["codex:2", "claude:sub1", "opencode", "qoder-cli"]);
  assert.deepEqual(members.get("codex:2").map(row => row.threadId), ["first", "second"]);
  assert.deepEqual(items.map(row => row.threadId), [null, "second", "former", "removed", "first"]);
  assert.equal(items.at(-1).entry.report, "Price checked");
  assert.equal(items[3].pos, 92);
  assert.equal(items[3].entry.index, 3);
  assert.equal(items[3].state, "reported");
  assert.deepEqual(numbers(filter(items, "codex:2", "", "old auditor")), [1]);
  assert.deepEqual(numbers(filter(items, "", "", "Tax specialist")), [2]);
  for (const term of ["Current role", "External turn", "Not a real assignment"])
    assert.deepEqual(filter(items, "", "", term), []);
});

test("distinguish a declined invitation from an admitted member's cancelled or replaced work", () => {
  const job = {
    state: "review",
    chat: {
      events: [
        delegate(1, "codex:sub1", "Declined"), stop("cancelled"),
        delegate(2, "codex:sub2", "Replaced"), stop("user replaced pending instructions"),
        delegate(3, "codex:2", "Withdrawn"), stop("user replaced pending instructions"),
        delegate(4, "codex:sub3", "Started"), stop("cancelled"),
        delegate(5, "codex:sub4", "Removed later"), stop("cancelled"),
        delegate(6, "codex:sub5", "Awaiting confirmation"),
      ],
      invites: Object.fromEntries([1, 2, 4, 5, 6].map(n => [n, {agent: "codex", role: "Audit"}])),
      guests: {"codex:sub3": {role: "Audit", write: false}},
      dismissed: ["codex:sub4"],
    },
  };
  const {items} = index(job);
  assert.deepEqual(items.map(row => row.state), ["invited", "cancelled", "cancelled", "replaced", "declined", "declined"]);
  assert.deepEqual(numbers(filter(items, "", "review", "")), [6]);
  assert.deepEqual(numbers(filter(items, "", "unfinished", "")), [5, 4, 3, 2, 1]);
  assert.equal(items[0].pending, true);
  assert.equal(items[2].declined, false);
  assert.equal(items[4].declined, true);
});

test("only the current working member is running, even when a busy lead has the last word", () => {
  const job = {state: "working", current: "codex:2", chat: {events: [
    delegate(1, "codex:2", "First"), report(1, "codex:2", "Complete"),
    delegate(2, "codex:2", "Second"),
  ]}};
  const last = teamHistoryEntries(job).at(-1);
  assert.equal(info(job, last).state, "working");
  const {items} = index(job);
  assert.deepEqual(numbers(filter(items, "", "working", "")), [2]);
  assert.deepEqual(filter(items, "", "unfinished", ""), []);
  job.current = "codex";
  assert.equal(info(job, last).state, "stopped");
  for (const [state, expected] of [["review", "review"], ["planning", "stopped"],
    ["summarizing", "stopped"], ["interrupted", "interrupted"]]) {
    job.state = state;
    assert.equal(info(job, last).state, expected);
  }
  job.chat.events.push(stop("interrupted"), {type: "user", text: "Retry later"});
  job.state = "done";
  assert.equal(info(job, last).state, "interrupted");
});

test("a failed summary or a pending retry never changes an earlier assignment's result", () => {
  const job = {state: "review", chat: {
    events: [
      delegate(1, "codex:2", "Verify"), report(1, "codex:2", "Verified"),
      delegate(2, "claude", "Check"), stop("failed"), stop("failed"),
      delegate(3, "claude:2", "Check", 2), stop("failed"),
      delegate(4, "codex:3", "Recheck", 3),
    ],
    claude_threads: {2: {id: "retained", write: true}},
  }};
  const {items} = index(job);
  assert.deepEqual(items.map(row => [row.state, row.retry]), [
    ["review", undefined], ["failed", 4], ["failed", 3], ["reported", undefined],
  ]);
  assert.equal(items[2].threadId, "retained");
  assert.deepEqual(numbers(filter(items, "", "unfinished", "")), [3, 2]);
  job.chat.events.push(stop("cancelled"), stop("failed"), {type: "reply", text: "Partial", skipped_call: 4});
  job.state = "done";
  assert.deepEqual(index(job).items.map(row => row.state), ["cancelled", "failed", "failed", "reported"]);
  job.chat.events.splice(2, Infinity, stop("failed"));
  job.state = "failed";
  assert.equal(index(job).items[0].state, "reported");
});

test("consecutive help requests remain reports and can be filtered by exact instance or request", () => {
  const {items} = index({state: "done", chat: {
    events: [
      delegate(1, "codex:2", "Check"), report(1, "codex:2", "Missing totals"),
      delegate(2, "codex:sub1", "Compute"), report(2, "codex:sub1", "Missing tax"),
      delegate(3, "codex:2", "Finish"), report(3, "codex:2", "Balanced"),
    ],
    help_requests: {1: {role: "Accounting", task: "Sum rows"}, 2: {role: "Audit", task: "Find invoices"}},
    help_for: {2: 1, 3: 2},
  }});
  assert.equal(items[1].entry.requester.call, 1);
  assert.equal(items[1].entry.help.responses[0].call, 3);
  assert.deepEqual(items.map(row => row.state), ["reported", "help", "help"]);
  assert.deepEqual(numbers(filter(items, "", "reported", "")), [3, 2, 1]);
  assert.deepEqual(numbers(filter(items, "codex:2", "help", "")), [1]);
  assert.deepEqual(numbers(filter(items, "", "help", "accounting")), [1]);
  assert.deepEqual(numbers(filter(items, "", "help", "INVOICES")), [2]);
  assert.deepEqual(filter(items, "codex", "", ""), []);
  assert.deepEqual(filter(items, "", "unfinished", ""), []);
});

test("search treats punctuation literally and #digits as an exact call, not task text or a prefix", () => {
  const {items} = index({state: "done", chat: {events: [
    delegate(1, "codex:2", "Find [a+b] (ok)?"), report(1, "codex:2", "Price $5.30"),
    delegate(10, "codex:3", "See #1 and #2"), report(10, "codex:3", "Path C:\\tmp"),
    delegate(11, "codex:3", "Literal .*"), report(11, "codex:2", "Mismatched report"),
  ]}});
  for (const [query, ids] of [
    ["#1", [1]], ["#10", [10]], ["#2", []], ["See #1", [10]],
    ["[A+B] (OK)?", [1]], ["$5.30", [1]], ["$5x30", []],
    ["C:\\tmp", [10]], [".*", [11]], ["Mismatched report", []],
  ]) assert.deepEqual(numbers(filter(items, "", "", query)), ids, query);
  assert.deepEqual(filter(items, "codex:3", "", "#1"), []);
  assert.deepEqual(filter(items, "", "reported", "#11"), []);
  assert.deepEqual(numbers(filter(items, "", "unfinished", "#11")), [11]);
});
