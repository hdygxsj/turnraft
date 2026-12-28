"use strict";

// Only index display text. Image payloads, private annotations and session
// metadata are never searched. Keep one checkpoint per 256 matches in long dumps.
function readerMatches(messages, query) {
  if (!query) return { count: 0 };
  const pattern = new RegExp(query.replace(/[.*+?^${}()|[\]\\]/g, "\\$&"), "giu");
  const runs = [];
  let count = 0;
  for (const [index, message] of messages.entries()) {
    const { detail, text } = message;
    for (const [field, value] of [
      ["name", detail?.name], ["id", detail?.id], ["text", text],
    ]) {
      if (!value) continue;
      const start = count;
      pattern.lastIndex = 0;
      let run, match;
      while ((match = pattern.exec(value))) {
        if ((count - start) % 256 === 0) {
          run = { index, field, value, base: count, offset: match.index };
          runs.push(run);
        }
        run.end = ++count;
      }
    }
  }
  function at(position) {
    if (position < 0 || position >= count) return null;
    let low = 0, high = runs.length - 1;
    while (low < high) {
      const mid = (low + high) >>> 1;
      if (runs[mid].end > position) high = mid;
      else low = mid + 1;
    }
    const { index, field, value, base, offset } = runs[low];
    pattern.lastIndex = offset;
    for (let i = base; i < position; i++) pattern.exec(value);
    const match = pattern.exec(value);
    return { index, field, value, offset: match.index, match: match[0] };
  }
  return { count, at };
}

// Prefer the formatted message. A query may include a hidden Markdown delimiter
// or span several nodes. In that case show just this message in its raw form.
function markReaderHit(row, hit) {
  const target = hit.field === "name" ? "summary strong" :
    hit.field === "id" ? "summary code" :
    row.matches("article") ? ".message-body" : ".activity-content pre";
  const root = row.querySelector(target);
  const mark = el("mark", "reader-match", hit.match);
  const walker = document.createTreeWalker(root, NodeFilter.SHOW_TEXT);
  // Relate visible text to the original offsets. Skip controls inserted by the
  // renderer. Never turn a hidden Markdown match into a later visible match.
  let cursor = 0;
  for (let node; (node = walker.nextNode());) {
    if (!node.data || node.parentElement.closest("button")) continue;
    const start = hit.value.indexOf(node.data, cursor);
    if (start < 0 || start > hit.offset) break;
    cursor = start + node.length;
    if (hit.offset >= cursor) continue;
    if (hit.offset + hit.match.length > cursor) break;
    const part = node.splitText(hit.offset - start);
    part.splitText(hit.match.length);
    part.replaceWith(mark);
    mark.scrollIntoView({ block: "center", inline: "center" });
    return () => {
      const parent = mark.parentNode;
      mark.replaceWith(part);
      parent.normalize();
    };
  }
  const saved = [...root.childNodes];
  root.replaceChildren(hit.value.slice(0, hit.offset), mark, hit.value.slice(hit.offset + hit.match.length));
  mark.scrollIntoView({ block: "center", inline: "center" });
  return () => root.replaceChildren(...saved);
}

function bindReaderSearch({query, count, prev, next, getMessages, renderHit, stream}) {
  let pending, results, position, restore, activeRow, activeIndex;
  function clearHit() {
    restore?.();
    restore = null;
    if (activeRow) {
      activeRow.classList.remove("hit");
      activeRow.closest(".activity")?.classList.remove("hit");
      activeRow = activeIndex = null;
    }
  }
  function reset() {
    clearTimeout(pending);
    pending = results = null;
    clearHit();
    prev.disabled = next.disabled = true;
    count.textContent = "";
  }
  function go(index) {
    const hit = results.at(index);
    restore?.();
    if (activeIndex !== hit.index || !activeRow?.isConnected ||
        activeRow.closest("details:not([open])")) {
      activeRow = renderHit(hit.index);
      activeIndex = hit.index;
    }
    restore = markReaderHit(activeRow, hit);
    position = index;
    count.textContent = (index + 1) + " / " + results.count;
  }
  function search(backward = false) {
    reset();
    const messages = getMessages();
    if (!query.value || !messages) return;
    results = readerMatches(messages, query.value);
    if (!results.count) {
      count.textContent = txt("无匹配", "No matches");
      return;
    }
    prev.disabled = next.disabled = results.count === 1;
    go(backward ? results.count - 1 : 0);
  }
  function move(by) {
    if (pending) return search(by < 0);
    if (results?.count) go((position + by + results.count) % results.count);
  }
  next.onclick = () => move(1);
  prev.onclick = () => move(-1);
  query.oninput = (event) => {
    reset();
    if (!event.isComposing && query.value) pending = setTimeout(search, 140);
  };
  function highlight(parts) {
    activeRow = stream.querySelector(".activity-record.hit, article.hit");
    if (!activeRow) return;
    const undo = parts.map((part) => markReaderHit(activeRow, part));
    restore = () => undo.forEach((reset) => reset());
  }
  return {reset, move, highlight};
}

function initReaderFind() {
  const bar = $("reader-find"), query = $("reader-query"), count = $("reader-count");
  const toggle = $("reader-find-toggle"), prev = $("reader-prev"), next = $("reader-next");
  const {reset, move, highlight} = bindReaderSearch({
    query, count, prev, next, stream: $("stream"),
    getMessages: () => !bar.hidden && !toolPage && state.plan?.chat.messages,
    renderHit: (index) => renderStreamPage(state.plan.chat.messages, state.plan.key.split(":")[0], index),
  });
  function localize() {
    const shortcut = /Mac/.test(navigator.platform) ? "⌘ F" : "Ctrl F";
    const hint = txt("在此会话中查找", "Find in conversation");
    query.placeholder = hint;
    query.setAttribute("aria-label", hint);
    bar.setAttribute("aria-label", hint);
    for (const [button, symbol, title] of [
      [toggle, "find", hint + " (" + shortcut + ")"],
      [$("reader-first"), "toEnd", txt("跳到开头", "Jump to start")],
      [$("reader-last"), "toEnd", txt("跳到末尾", "Jump to end")],
      [prev, "chevron", txt("上一个匹配项", "Previous match") + " (Shift Enter)"],
      [next, "chevron", txt("下一个匹配项", "Next match") + " (Enter)"],
      [$("reader-close"), "dismissImage", txt("关闭查找", "Close find") + " (Esc)"],
    ]) {
      button.replaceChildren(icon(symbol));
      button.title = title;
      button.setAttribute("aria-label", title);
    }
  }
  function close(focus = false) {
    reset();
    query.value = "";
    bar.hidden = true;
    toggle.setAttribute("aria-expanded", "false");
    if (focus) toggle.focus({ preventScroll: true });
  }
  function open() {
    bar.hidden = false;
    toggle.setAttribute("aria-expanded", "true");
    query.focus();
    query.select();
  }
  function boundary(last) {
    close();
    const { chat, key } = state.plan;
    const stream = $("stream");
    renderStreamPage(chat.messages, key.split(":")[0], last ? chat.messages.length - 1 : 0);
    for (const node of stream.querySelectorAll(".hit")) node.classList.remove("hit");
    stream.scrollTop = last ? stream.scrollHeight : 0;
    stream.focus({ preventScroll: true });
  }
  $("reader-first").onclick = () => boundary(false);
  $("reader-last").onclick = () => boundary(true);
  toggle.onclick = () => bar.hidden ? open() : close(true);
  $("reader-close").onclick = () => close(true);
  document.addEventListener("keydown", (event) => {
    if (toolPage || $("reader").hidden || state.busy || !state.plan ||
        event.isComposing || event.defaultPrevented || document.querySelector("dialog[open]")) return;
    if ((event.metaKey || event.ctrlKey) && !event.altKey && !event.shiftKey &&
        event.key.toLowerCase() === "f") {
      event.preventDefault();
      open();
    } else if (!bar.hidden && event.key === "Escape" && $("reader").contains(event.target)) {
      event.preventDefault();
      close(true);
    } else if (event.target === query && event.key === "Enter") {
      event.preventDefault();
      move(event.shiftKey ? -1 : 1);
    }
  });
  return { localize, close, highlight };
}

if (typeof module !== "undefined") module.exports = { readerMatches };
