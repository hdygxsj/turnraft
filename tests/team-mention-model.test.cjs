"use strict";
const test = require("node:test");
const assert = require("node:assert/strict");
const { query, options } = require("../ui/team-mention-model.js");

const atEnd = text => query(text, text.length);
const choices = Object.freeze([
  { id: "claude", name: "Claude Code", role: "Review Codex 2" },
  { id: "codex:sub12", name: "Codex subagent 12", role: "测试" },
  { id: "codex:2", name: "Codex 2", role: "性能复核", disabled: true },
  { id: "codex:sub1", name: "Codex 子 Agent 1", role: "API Review" },
  { id: "@1", name: "Claude Code", role: "" },
  { id: "+codex", name: "Codex" },
  { id: "+claude", name: "Claude Code" },
  { id: "+opencode", name: "OpenCode" },
  { id: "+qoder-cli", name: "Qoder CLI" },
].map(Object.freeze));
const ids = term => options(term, choices).map(c => c.id);

test("query keeps original UTF-16 offsets at English and CJK boundaries", () => {
  for (const prefix of ["", " ", "\n", "👀\t", "Start: ", "note:", "请", "和", "確認して", "그리고",
    "𠮷", "现在，", "你好。", "审查【", "审核（", "“", "?", "!", ",", "(", "["]) {
    for (const suffix of ["@", "＠", "@Co", "@codex:sub1", "＠ＣＯＤＥＸ：２", "@+co", "@+", "@#1",
      "@qoder-cli", "@性能", "@東京", "@가", "@e\u0301"]) {
      const text = prefix + suffix;
      assert.deepEqual(atEnd(text), { start: prefix.length, end: text.length, term: suffix.slice(1) }, text);
    }
  }
});

test("only the current mention up to the caret is removable", () => {
  const prefix = "👋 给 @codex 发消息，再请";
  const suffix = "检查后续，保留 @别人 和所有文字。";
  const text = prefix + "＠复" + suffix;
  const caret = text.indexOf(suffix);
  const result = query(text, caret);
  assert.deepEqual(result, { start: prefix.length, end: caret, term: "复" });
  assert.equal(text.slice(0, result.start) + text.slice(result.end), prefix + suffix);
  assert.deepEqual(query("@codex", 3), { start: 0, end: 3, term: "co" });
  for (const invalid of [NaN, 1.2, "1", 0, -1, 3, undefined, null]) assert.equal(query("@c", invalid), null);
  assert.equal(query(null, 1), null);
});

test("email, URI, path, repeated triggers and terminated words do not open the chooser", () => {
  for (const text of ["", "nothing", "a@co", "42@co", "_@co", "alice+qa@host", "name＠domain", "foo@example.com",
    "@@co", "@＠", "＠@1", "＠＠", "abc@first@co", "https://user@co", "https://example.test/path/中文@co",
    "https://example.test?@user", "mailto:@co", "www.example.test?@co", "src/@co", "./项目@co", "C:\\工作区@co",
    "C:@co", "\\@co", "@scope/pkg", "@co ", "@co\n", "@co.", "@co，", "@co。", "@a:b:c", "@#name",
    "请@co，改一下", "先@co 再写测试", "do @co +1"]) {
    assert.equal(atEnd(text), null, text);
  }
  assert.equal(query("@@co", 1), null);
  assert.equal(query("@scope/pkg", 3), null);
  assert.equal(query("成员@项目.测试", 4), null);
  assert.deepEqual(atEnd("https://example.test/，@co"), { start: 22, end: 25, term: "co" });
});

test("inline spans and Markdown fences suppress candidates until the matching close", () => {
  for (const text of ["`code @co", "``a ` @co", "before ```run @co", "```js\n@co",
    "  ```rs\nprintln!(\"\u0060\u0060\u0060\");\n@co", "````\n```\n@co", "```\r\n text ` @co"])
    assert.equal(atEnd(text), null, text);
  for (const text of ["`closed` @co", "``one ` two`` @co", "\\`escaped @co",
    "```js\n@co\n```\n@co", " ```\n`\n````\n@co"])
    assert.deepEqual(atEnd(text), { start: text.length - 3, end: text.length, term: "co" }, text);
});

test("general search preserves item identity, client order, roles and disabled rows", () => {
  const all = options("", choices);
  assert.deepEqual(all, choices);
  all.forEach((row, i) => assert.equal(row, choices[i]));
  assert.deepEqual(ids("复核"), ["codex:2"]);
  assert.deepEqual(ids("review"), ["claude", "codex:sub1"]);
  assert.deepEqual(ids("apiREVIEW"), ["codex:sub1"]);
  assert.deepEqual(ids("子agent"), ["codex:sub1"]);
  assert.deepEqual(ids("QODERcli"), ["+qoder-cli"]);
  assert.deepEqual(ids("claudecode"), ["claude", "@1", "+claude"]);
  assert.deepEqual(ids("unmatched"), []);
});

test("numbered members cannot be confused with a role or a longer ID", () => {
  for (const term of ["CoDeX:2", "ＣＯＤＥＸ２", "codex 2", "2"])
    assert.deepEqual(ids(term), ["codex:2"], term);
  assert.deepEqual(ids("codex:sub"), ["codex:sub12", "codex:sub1"]);
  assert.deepEqual(ids("codex:sub1"), ["codex:sub1"]);
  assert.deepEqual(ids("codexsub1"), ["codex:sub1"]);
  assert.deepEqual(ids("codex:sub3"), []);
});

test("plus narrows to new invitations and numbers prioritize the original step", () => {
  assert.deepEqual(ids("+"), ["+codex", "+claude", "+opencode", "+qoder-cli"]);
  assert.deepEqual(ids("+Co"), ["+codex"]);
  assert.deepEqual(ids("＋ＣＬ"), ["+claude"]);
  assert.deepEqual(ids("+qodercli"), ["+qoder-cli"]);
  for (const term of ["1", "#1", "@1", "＃１", "＠１", "#"])
    assert.deepEqual(ids(term), ["@1"], term);
  for (const term of ["#2", "@2", "01", "#01", "@01", "0"])
    assert.deepEqual(ids(term), [], term);
  const withTwo = [...choices, { id: "@2", name: "Codex" }];
  assert.equal(options("2", withTwo)[0], withTwo.at(-1));
});
