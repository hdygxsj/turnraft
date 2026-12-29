"use strict";

const TeamMentionModel = (() => {
  const boundary = /[\s.,;:!?()[\]{}<>"'，。；：！？、…—（）【】《》「」『』“”‘’\p{Script=Han}\p{Script=Hiragana}\p{Script=Katakana}\p{Script=Hangul}]$/u;
  const keyword = /^(?:#\d*|\+?(?:[\p{L}\p{N}_][\p{L}\p{M}\p{N}_-]*(?::[\p{L}\p{N}]*)?)?)$/u;

  // Match backtick runs by length. A single backtick inside a fenced block
  // (or a double-backtick span) cannot close the surrounding code.
  function inCode(before) {
    if (!before.includes("`")) return false;
    let width = 0, fence = 0;
    for (const line of before.split(/\r\n?|\n/)) {
      const block = /^ {0,3}(`{3,})(.*)$/.exec(line);
      if (fence) {
        if (block && block[1].length >= fence && !block[2].trim()) fence = 0;
        continue;
      }
      if (!width && block && !block[2].includes("`")) {
        fence = block[1].length;
        continue;
      }
      for (const run of line.matchAll(/`+/g)) {
        if (width) {
          if (width === run[0].length) width = 0;
        } else {
          let i = run.index;
          while (i && line[i - 1] === "\\") i--;
          if ((run.index - i) % 2 === 0) width = run[0].length;
        }
      }
    }
    return !!(width || fence);
  }

  function query(text, caret) {
    if (typeof text !== "string" || !Number.isInteger(caret) || caret < 1 || caret > text.length) return null;
    // Keep textarea offsets in the original UTF-16 string. Never expand the
    // range past the caret, even when completing in the middle of a word.
    const prefix = text.slice(0, caret);
    const start = Math.max(prefix.lastIndexOf("@"), prefix.lastIndexOf("＠"));
    if (start < 0) return null;
    const term = prefix.slice(start + 1);
    if (!keyword.test(term.normalize("NFKC"))) return null;
    const before = prefix.slice(0, start);
    if (before && !boundary.test(before)) return null;
    // A CJK letter or punctuation can also be part of a path or URL.
    let first = start;
    while (first && !/[\s，。；！？、（）【】《》「」『』“”‘’]/u.test(before[first - 1])) first--;
    const token = before.slice(first);
    if (/[\\/]/.test(token) || /(?:https?|file|mailto|ssh|ftp):$|^www\.|^[a-z]:$/i.test(token)) return null;
    if (/^[@＠]|^[\p{L}\p{N}_-]*[\\/]/u.test(text.slice(caret))) return null;
    // A CJK local part can look like prose when editing inside an email.
    if (/\p{L}$/u.test(before) && /^[\p{L}\p{N}-]+\.[\p{L}\p{N}]/u.test(text.slice(start + 1))) return null;
    if (inCode(before)) return null;
    return { start, end: caret, term };
  }

  const fold = value => (value || "").normalize("NFKC").toLowerCase().trim();
  const compact = value => fold(value).replace(/[\s:_-]/g, "");

  function options(term, choices) {
    const text = fold(term);
    // Explicit step references never fall back to a different member. For
    // bare numbers prefer the step if present, then an exact instance number.
    if (/^[@#]/.test(text))
      return choices.filter(c => text.length === 1 ? c.id.startsWith("@") : c.id === "@" + text.slice(1));
    if (/^\d+$/.test(text)) {
      const steps = choices.filter(c => c.id === "@" + text);
      return steps.length ? steps : choices.filter(c => c.id.endsWith(":" + text) || c.id.endsWith(":sub" + text));
    }
    if (text.startsWith("+")) {
      const client = compact(text.slice(1));
      return choices.filter(c => c.id.startsWith("+") &&
        (compact(c.id.slice(1)).startsWith(client) || compact(c.name).startsWith(client)));
    }
    // An explicit instance must never resolve to a longer ID or somebody
    // else's role (e.g. "review Codex 2").
    if (text.includes(":"))
      return choices.filter(c => /\d$/.test(text) ? c.id === text : c.id.startsWith(text));
    const word = compact(text);
    if (/\d$/.test(word)) {
      const exact = choices.filter(c => compact(c.id) === word || compact(c.name) === word);
      if (exact.length) return exact;
    }
    return choices.filter(c => !word || [c.id, c.name, c.role].some(field => compact(field).includes(word)));
  }

  return { query, options };
})();
if (typeof module !== "undefined") module.exports = TeamMentionModel;
