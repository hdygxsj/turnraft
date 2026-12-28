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
