"use strict";
const test = require("node:test");
const assert = require("node:assert/strict");
const {preview, save, changes, validate} = require("../ui/team-task-edit.js");

function review() {
  return {
    state: "review", id: "group", version: "digest.first",
    chat: {events: [{type: "delegate", call: 2, to: "codex:sub2", task: "Review"}]},
  };
}

test("draft survives a native turn without changing the saved job or another run", () => {
  const job = review();
  const draft = preview(job);
  draft.chat.events[0].task = " edited ";
  save(job, draft.chat.events[0].task);
  assert.deepEqual(job, review());
  assert.equal(preview({...job, id:"other"}).chat.events[0].task, "Review");
  assert.equal(preview({...job, version:"digest.next"}).chat.events[0].task, " edited ");
  save(job, "Review");
  assert.deepEqual(preview(job), review());
});

test("discard drafts on changed proposal, recipient, call, record or state", () => {
  for (const change of [
    j => j.chat.events[0].task = "Fix",
    j => j.chat.events[0].to = "claude",
    j => j.chat.events[0].call++,
    j => j.version = "other.first",
    j => j.state = "cancelled",
  ]) {
    const job = review();
    save(job, "Keep private");
    change(job);
    assert.deepEqual(preview(job), job);
    assert.deepEqual(preview(review()), review());
  }
});

test("limit by UTF-8 bytes, preserving whitespace and rejecting NUL", () => {
  const max = "🛶".repeat(2048);
  assert.deepEqual(validate(max), {bytes:8192, valid:true});
  for (const bad of [max + " ", " ", "\n", "", "a\0b"]) assert(!validate(bad).valid);
  assert.deepEqual(validate(" 测试\n"), {bytes:8, valid:true});
});

test("comparisons show additions, deletions and whole graphemes", () => {
  assert.deepEqual(changes("只查。", "只查订单。"), [["只查","","。"], ["只查","订单","。"]]);
  assert.deepEqual(changes("aaa", "aa"), [["aa","a",""], ["aa","",""]]);
  assert.deepEqual(changes("x👩‍💻y", "x👩‍🔧y"), [["x","👩‍💻","y"], ["x","👩‍🔧","y"]]);
});
