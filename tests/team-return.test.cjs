"use strict";
const test = require("node:test");
const assert = require("node:assert/strict");
const { recipient, combine } = require("../ui/team-return.js");

test("a help response targets the requester's original thread and permissions", () => {
  const chat = {
    codex_threads: {1:"one"}, codex_permissions: {1:false},
    claude_threads: {2:{id:"two", write:true}},
    opencode_threads: {3:{id:"three", write:false}},
    dismissed: ["claude:sub4"],
  };
  const request = {member:"codex:2", call:1};
  assert.deepEqual(recipient(chat, request), {id:"one", write:false});
  assert.deepEqual(recipient(chat, {member:"claude", call:2}), chat.claude_threads[2]);
  assert.deepEqual(recipient(chat, {member:"opencode:sub1", call:3}), chat.opencode_threads[3]);
  assert.equal(recipient(chat, {member:"qodercli", call:1}), null);
  assert.equal(recipient(chat, {member:"claude", call:1}), null);
  assert.equal(recipient(chat, {member:"claude:sub4", call:2}), null);
  assert.equal(recipient(chat, null), null);
  assert.equal(recipient({...chat, write_once:[2]}, {member:"claude", call:2}), null);
  assert.deepEqual(recipient({...chat, write_once:[2]}, request), {id:"one", write:false});
});

test("returning the same draft twice never duplicates the report or overwrites existing notes", () => {
  const note = "Review again.\n", text = "Report\n> Result";
  assert.deepEqual(combine("", text), {next:text});
  assert.deepEqual(combine(text, text), {duplicate:true});
  const {next} = combine(note, text);
  assert.equal(next, note + "\n\n" + text);
  assert.deepEqual(combine(next, text), {duplicate:true});
  assert.deepEqual(combine(note + text, text), {next:note + text + "\n\n" + text});
});

test("the 32 KiB limit includes the separator and counts UTF-8 bytes", () => {
  const text = "🔍".repeat(8191);
  assert.equal(combine("ab", text).next, "ab\n\n" + text);
  assert.deepEqual(combine("字", text), {over:true});
  assert.deepEqual(combine("", text + "🔍!"), {over:true});
});
