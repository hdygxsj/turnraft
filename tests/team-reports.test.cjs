"use strict";
const test = require("node:test");
const assert = require("node:assert/strict");
const { prior, bytes, repliesTo, fromEditor, toEditor, excerpt, receipt } = require("../ui/team-reports.js");

const user = {type: "user", text: "Inspect"};
const task = call => ({type: "delegate", call, to: "codex:2", task: "Read"});
const report = call => ({type: "report", call, from: "codex:2", text: "Result " + call});

test("only completed reports preceding the selected task in the same turn are eligible", () => {
  const events = [
    user, task(1), report(1), {type:"reply", text:"Done"},
    user, task(2), {type:"stopped",reason:"failed"},
    {...task(3),retry_of:2}, report(3), task(4), report(4), task(5), report(5),
    user, task(6),
  ];
  assert.deepEqual(prior(events, 7), []);
  assert.deepEqual(prior(events, 9), [report(3)]);
  assert.deepEqual(prior(events, 11), [report(3), report(4)]);
  assert.deepEqual(prior(events, 14), []);
});

test("reports with a missing or mismatched assignment do not appear as attachments", () => {
  for (const broken of [report(2), {...report(1),from:"claude"}, {...report(1),text:"  "}, {type:"report"}]) {
    assert.deepEqual(prior([user, task(1), broken, task(2)], 3), []);
  }
  assert.deepEqual(prior([user, report(1), task(2)], 2), []);
});

test("the selection limit counts UTF-8 report bodies only", () => {
  const full = {call:1, from:"codex:2", text:"🔍".repeat(8192)};
  assert.equal(bytes([full]), 32768);
  assert.equal(bytes([full, {text:"字"}]), 32771);
});

test("map textarea selections back to exact source positions across emoji and CRLF", () => {
  const text = "🛶\r\n先验\rA🛶\r\nB\nA🛶\r\nB";
  const range = fromEditor(text, 12, 17);
  assert.deepEqual(range, {start: 12, end: 17});
  assert.equal(excerpt(text, range), "A🛶\r\nB");
  assert.deepEqual(toEditor(text, range), [12, 17]);
  assert.equal(excerpt(text, fromEditor(text, 3, 6)), "先验\r");
  for (const [start,end] of [[-1,2],[0,1],[1,2],[0,0],[0,99],[2,1],[1.5,2]])
    assert.equal(fromEditor(text, start, end), null);
});

test("receipts preserve order and never expand invalid excerpts", () => {
  const choices = [{...report(1),text:"🌙  复核"},report(2)];
  const span = {start:3,end:5};
  const state = {shared_reports:{4:[2,1]},report_excerpts:{4:{1:span}}};
  assert.deepEqual(receipt(state,4,choices),[2,{call:1,...span}]);
  assert.deepEqual(receipt({shared_reports:{4:[2,1]}},4,choices),[2,1]);
  assert.equal(receipt(state,4,choices.slice(1)),null);
  for (const invalid of [null,{}, {...span, text:"fake"}, {start:1,end:3}, {start:5,end:1}, {start:0,end:10}, {start:-1,end:3}]) {
    state.report_excerpts[4][1] = invalid;
    assert.equal(receipt(state,4,choices),null);
  }
  for (const ledger of [false, null, [], {4:null}, {4:[]}, {4:""}, {4:{3:span}}])
    assert.equal(receipt({...state, report_excerpts:ledger},4,choices),null);
  assert.equal(receipt({shared_reports:{4:[1,1]}},4,choices),null);
});

test("only a linked response to this recipient's earlier request is marked", () => {
  const chat = {help_requests:{1:{}, 2:{}}, help_for:{2:1, 3:2, 4:1, 5:6}};
  const choices = [report(1), {...report(2),from:"claude"}, report(3), report(4), report(5)];
  assert.deepEqual([...repliesTo(chat, choices, "codex:2")], [[2, 1]]);
  assert.deepEqual([...repliesTo(chat, choices, "claude")], [[3, 2]]);
  assert.deepEqual([...repliesTo(chat, choices.slice(1), "codex:2")], []);
  assert.deepEqual([...repliesTo(chat, choices, "codex:3")], []);
});
