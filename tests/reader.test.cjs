const test = require("node:test");
const assert = require("node:assert/strict");
const { proseBlocks } = require("../ui/reader.js");

test("headings, paragraphs and list types keep their original order", () => {
  const blocks = proseBlocks("## 结果\r\n第一行\r\n第二行\r\n\r\n- a\n- b\n3. c\n4. d\n> e");
  assert.deepEqual(blocks.map((b) => b.tag), ["h3", "p", "ul", "ol", "blockquote"]);
  assert.equal(blocks[1].text, "第一行\n第二行");
  assert.deepEqual(blocks[2].items.map((i) => i.text), ["a", "b"]);
  assert.equal(blocks[3].items[0].number, "3");
});

test("tables require matching separators and leave malformed rows visible", () => {
  const table = proseBlocks("| a | b |\n| --- | :---: |\n| 1 | 2 |\n| 3 | 4 |\n| 5 |");
  assert.deepEqual(table[0].rows, [["a", "b"], ["1", "2"], ["3", "4"]]);
  assert.equal(table[1].text, "| 5 |");
  for (const text of ["a | b\n---", "a | b\n---|---|---", "a \\| b\n---|---"])
    assert.deepEqual(proseBlocks(text), [{ tag: "p", text }]);
});

test("unfinished code fences and HTML remain text", () => {
  const remaining = "```js\n## comment\n- item";
  const html = "<img src=x onerror=bad()>";
  assert.deepEqual(proseBlocks(html + "\n" + remaining), [
    { tag: "p", text: html },
    { tag: "literal", text: remaining },
  ]);
});

const { readerWindow, historyGroups } = require("../ui/reader.js");

test("message jumps render one page surrounding the hit, including boundary cases", () => {
  assert.deepEqual(readerWindow(0, -1), [0, 0]);
  assert.deepEqual(readerWindow(15, 14), [0, 15]);
  assert.deepEqual(readerWindow(8100, -1), [0, 80]);
  assert.deepEqual(readerWindow(8100, 0), [0, 80]);
  assert.deepEqual(readerWindow(8100, 8000), [7960, 8040]);
  assert.deepEqual(readerWindow(8100, 8099), [8020, 8100]);
  assert.deepEqual(readerWindow(8100, 8100), [0, 80]);
});

test("tool results remain individually addressable inside large activity groups", () => {
  const records = Array.from({length: 5000}, (_, i) => ({detail: {kind: "result"}, text: String(i)}));
  const groups = historyGroups([{text:"before"}, ...records, {text:"after"}]);
  assert.equal(groups.length, 3);
  assert.equal(groups[1].indexOf(records[4870]), 4870);
  assert.deepEqual(readerWindow(groups[1].length, 4870), [4830, 4910]);
});

test("tool images count as attachments without adding tool or user messages", () => {
  const { historyCounts } = require("../ui/reader.js");
  const records = [
    { detail: { kind: "call" } },
    { detail: { kind: "result", blocks: [{ kind: "text" }, { kind: "image" }] } },
  ];
  assert.equal(historyCounts(records, false), "2 tool records · 1 attachment");
  records.push({ detail: { kind: "image" } }, { detail: { kind: "result" } });
  assert.equal(historyCounts(records, true), "3 条工具记录 · 2 个附件");
});

const { readerMatches } = require("../ui/reader-find.js");

test("find uses literal Unicode offsets across text, tool names, ids and results", () => {
  const records = [
    { text: "🙂İa+B[0] A+b[0]" },
    { text: "args", detail: { kind: "call", id: "a+b[0]", name: "a+b[0]" } },
    { text: "a+b[0]", detail: { kind: "result", blocks: [{ kind: "image", data: "a+b[0]" }] } },
  ];
  const hits = readerMatches(records, "a+b[0]");
  assert.equal(hits.count, 5);
  assert.deepEqual([0, 1, 2, 3, 4].map((i) => {
    const { index, field, offset } = hits.at(i);
    return [index, field, offset];
  }), [[0,"text",3], [0,"text",10], [1,"name",0], [1,"id",0], [2,"text",0]]);
  assert.equal(hits.at(0).match, "a+B[0]");
  assert.equal(hits.at(-1), null);
  assert.equal(hits.at(5), null);
  assert.equal(readerMatches(records, "").count, 0);
  assert.equal(readerMatches(records, "nothing").count, 0);
});

test("find can seek in either direction through dense output and adjacent messages", () => {
  const hits = readerMatches([{ text: "中>".repeat(25000) }, { text: "中" }], "中");
  assert.equal(hits.count, 25001);
  for (const n of [24999, 256, 0, 255, 257, 1024, 10001])
    assert.equal(hits.at(n).offset, n * 2);
  assert.equal(hits.at(25000).offset, 0);
  assert.equal(hits.at(25000).index, 1);
});

const { searchHitParts } = require("../ui/search-results.js");

test("global results preserve UTF-16 positions, clipped excerpts and record kinds", () => {
  const text = "🌱".repeat(50) + "Example note " + "字".repeat(130);
  const hit = {kind: "assistant", matched: "Example", snippet: text.slice(20, 227),
    offset_utf16: 100, in_id: false, has_more: true};
  assert.deepEqual(searchHitParts({role: "assistant", text}, hit),
    [{field: "text", value: text, offset: 100, match: "Example"}]);
  assert.equal(searchHitParts({role: "user", text}, hit), null);
  assert.equal(searchHitParts({role: "assistant", text: "!" + text}, hit), null);
  assert.equal(searchHitParts({role: "assistant", text: text.replace("note", "edit")}, hit), null);
  assert.equal(searchHitParts({role: "assistant", text: text.slice(0, 227)}, hit), null);
});

test("a match across a tool name and its arguments selects both visible fragments", () => {
  const message = {detail: {kind: "call", id: "job-1", name: "read_file"}, text: "example.txt"};
  const hit = {kind: "call", matched: "file example", snippet: "read_file example.txt",
    offset_utf16: 5, in_id: false, has_more: false};
  assert.deepEqual(searchHitParts(message, hit), [
    {field: "name", value: "read_file", offset: 5, match: "file"},
    {field: "text", value: "example.txt", offset: 0, match: "example"},
  ]);
  const byId = {...hit, in_id: true, matched: "job", offset_utf16: 0, snippet: "job-1"};
  assert.deepEqual(searchHitParts(message, byId),
    [{field: "id", value: "job-1", offset: 0, match: "job"}]);
  assert.equal(searchHitParts({...message, text: "example.txt.bak"}, hit), null);
  assert.equal(searchHitParts(undefined, hit), null);
});
