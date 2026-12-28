"use strict";

// All message content stays inert, including code, HTML and remote images.
// Copy uses the original text, independent of the preview's formatting.
function messageCopy(text, label) {
  const button = el("button", "message-copy");
  const hint = el("span", "copy-feedback");
  hint.setAttribute("role", "status");
  button.title = label;
  button.setAttribute("aria-label", label);
  button.append(icon("duplicate"), hint);
  let reset;
  button.onclick = async () => {
    let success = false;
    try {
      await navigator.clipboard.writeText(text);
      success = true;
    } catch {
      // Clipboard access may be disabled in the host webview.
    }
    clearTimeout(reset);
    button.firstChild.replaceWith(icon(success ? "check" : "duplicate"));
    hint.textContent = t(success ? "copied" : "manual");
    reset = setTimeout(() => {
      button.firstChild.replaceWith(icon("duplicate"));
      hint.textContent = "";
    }, 1600);
  };
  return button;
}

function appendInline(p, text) {
  let start = 0;
  for (const match of text.matchAll(/`([^`\n]+)`|\*\*([^*\n]+)\*\*/g)) {
    p.append(text.slice(start, match.index));
    p.append(el(match[1] ? "code" : "strong", "", match[1] || match[2]));
    start = match.index + match[0].length;
  }
  p.append(text.slice(start));
}

// Recognize a small, inert subset of Markdown. Ambiguous rows stay literal.
// No HTML parsing, remote resources, or navigation from imported transcripts.
function proseBlocks(text) {
  const lines = text.split(/\r?\n/);
  const blocks = [];
  const cells = (line) => {
    if (!line || !line.includes("|") || line.includes("\\|")) return null;
    const values = line.trim().replace(/^\||\|$/g, "").split("|");
    return values.length > 1 && values.length <= 32
      ? values.map((value) => value.trim())
      : null;
  };
  for (let i = 0; i < lines.length; i++) {
    const line = lines[i];
    if (!line.trim()) continue;
    if (/^\s*```/.test(line)) {
      blocks.push({ tag: "literal", text: lines.slice(i).join("\n") });
      break;
    }
    const heading = /^(#{1,6})[ \t]+(.+)$/.exec(line);
    if (heading) {
      blocks.push({ tag: heading[1].length <= 2 ? "h3" : "h4", text: heading[2] });
      continue;
    }
    const divider = lines[i + 1]?.includes("---") && cells(lines[i + 1]);
    if (divider && divider.every((cell) => /^:?-{3,}:?$/.test(cell))) {
      const header = cells(line);
      if (header?.length === divider.length) {
        const rows = [header];
        i++;
        for (let row; (row = cells(lines[i + 1]))?.length === header.length; i++)
          rows.push(row);
        blocks.push({ tag: "table", rows });
        continue;
      }
    }
    const marker = /^(?:[-*+]|(\d{1,9})[.)])[ \t]+(.+)$/.exec(line);
    if (marker) {
      const tag = marker[1] ? "ol" : "ul";
      let list = blocks.at(-1);
      if (list?.tag !== tag || !lines[i - 1]?.trim()) {
        list = { tag, items: [] };
        blocks.push(list);
      }
      list.items.push({ number: marker[1], text: marker[2] });
      continue;
    }
    const quoted = /^> ?/.test(line);
    const tag = quoted ? "blockquote" : "p";
    const content = quoted ? line.replace(/^> ?/, "") : line;
    const previous = blocks.at(-1);
    if (previous?.tag === tag && lines[i - 1]?.trim()) previous.text += "\n" + content;
    else blocks.push({ tag, text: content });
  }
  return blocks;
}

function appendProse(body, text) {
  for (const block of proseBlocks(text)) {
    if (block.tag === "literal") {
      body.append(el("p", "", block.text));
      continue;
    }
    const node = el(block.tag);
    if (block.tag === "table") {
      const scroll = el("div", "message-table");
      scroll.tabIndex = 0;
      const header = node.createTHead(), data = node.createTBody();
      block.rows.forEach((cells, index) => {
        const row = (index ? data : header).insertRow();
        for (const content of cells) {
          const cell = el(index ? "td" : "th");
          if (!index) cell.scope = "col";
          appendInline(cell, content);
          row.append(cell);
        }
      });
      scroll.append(node);
      body.append(scroll);
    } else {
      if (block.items) {
        for (const item of block.items) {
          const li = el("li");
          if (item.number) li.value = Number(item.number);
          appendInline(li, item.text);
          node.append(li);
        }
      } else appendInline(node, block.text);
      body.append(node);
    }
  }
}

function renderReply(body, text) {
  // Avoid building a large DOM for very long file dumps.
  if (text.length > 100_000 || text.split("\n", 1001).length > 1000) {
    body.textContent = text;
    return;
  }
  // Only closed fences get a separate code panel. Keep incomplete snippets visible.
  const fences = /^```([^\r\n`]*)\r?\n([\s\S]*?)^```[ \t]*\r?$/gm;
  let start = 0;
  for (const match of text.matchAll(fences)) {
    const before = text.slice(start, match.index).trimEnd();
    if (before) appendProse(body, before);
    const code = match[2].replace(/\r?\n$/, "");
    const block = el("div", "code-block");
    const bar = el("div", "code-bar");
    bar.append(
      el("span", "", match[1].trim()),
      messageCopy(code, t("copyCode")),
    );
    const pre = el("pre");
    pre.append(el("code", "", code));
    block.append(bar, pre);
    body.append(block);
    start = match.index + match[0].length;
  }
  const tail = text.slice(start);
  if (tail) appendProse(body, start ? tail.replace(/^(?:\r?\n)+/, "") : tail);
}

function messageArticle(m, agent) {
  const user = m.role === "user";
  const article = el("article", user ? "question" : "reply");
  article.setAttribute("aria-label", user ? t("user") : names[agent]);
  const body = el("div", "message-body");
  if (user) body.textContent = m.text;
  else renderReply(body, m.text);
  const tools = el("div", "message-tools");
  tools.append(messageCopy(m.text, t("copyMessage")));
  if (m.ts) {
    const time = el("time", "", clock(m.ts));
    time.title = date(m.ts) + " " + clock(m.ts);
    tools.append(time);
  }
  article.append(body, tools);
  return article;
}

// Keep runs of tool activity collapsed, even if a long turn spans hundreds of calls.
function historyGroups(messages) {
  const items = [];
  for (const message of messages) {
    if (!message.detail) items.push(message);
    else if (Array.isArray(items.at(-1))) items.at(-1).push(message);
    else items.push([message]);
  }
  return items;
}

function resultImages(detail) {
  return detail.kind === "result"
    ? detail.blocks?.filter((b) => b.kind === "image").length || 0
    : 0;
}

function historyCounts(messages, chinese = zh) {
  let tools = 0, summaries = 0, files = 0;
  for (const { detail } of messages) {
    if (!detail) continue;
    if (detail.kind === "call" || detail.kind === "result") {
      tools++;
      files += resultImages(detail);
    } else if (detail.kind === "summary") summaries++;
    else files++;
  }
  return [
    tools && (chinese ? `${tools} 条工具记录` : `${tools} tool records`),
    summaries && (chinese ? `${summaries} 条推理摘要` : `${summaries} summaries`),
    files && (chinese ? `${files} 个附件` : `${files} attachment${files === 1 ? "" : "s"}`),
  ].filter(Boolean).join(" · ");
}

// Opening a hit near the end of a large chat must not render every page above it.
const readerPageSize = 80;
function readerWindow(length, hit) {
  const start = hit >= 0 && hit < length
    ? Math.max(0, Math.min(hit - readerPageSize / 2, length - readerPageSize))
    : 0;
  return [start, Math.min(start + readerPageSize, length)];
}

function renderPages(container, entries, hit, render, records = false) {
  let [start, end] = readerWindow(entries.length, hit);
  const previous = el("button", "more-messages previous",
    records ? txt("加载更早记录", "Earlier records") : txt("加载更早消息", "Earlier messages"));
  const next = el("button", "more-messages", records ? txt("加载更多记录", "More records") : t("more"));
  previous.append(icon("chevron"));
  next.append(icon("chevron"));
  const page = (low, high) => {
    const batch = document.createDocumentFragment();
    for (let i = low; i < high; i++) {
      const node = render(entries[i], i === hit);
      if (i === hit) node.classList.add("hit");
      batch.append(node);
    }
    return batch;
  };
  function addLater() {
    if (end >= entries.length) return;
    const limit = Math.min(end + readerPageSize, entries.length);
    next.before(page(end, limit));
    end = limit;
    if (end === entries.length) {
      next.remove();
      container.onscroll = null;
    }
  }
  previous.onclick = () => {
    const scroll = container.scrollTop;
    const height = container.scrollHeight;
    const low = Math.max(0, start - readerPageSize);
    previous.after(page(low, start));
    start = low;
    if (!start) {
      previous.remove();
      container.focus({ preventScroll: true });
    }
    // Anchor the same visible message even when the previous button disappears.
    container.scrollTop = scroll + (container.scrollHeight - height);
  };
  next.onclick = () => {
    container.focus({ preventScroll: true });
    addLater();
  };
  container.onscroll = null;
  container.replaceChildren();
  if (start) container.append(previous);
  container.append(page(start, end));
  if (end < entries.length) {
    container.append(next);
    container.onscroll = () => {
      if (container.scrollHeight - container.scrollTop - container.clientHeight < 320)
        addLater();
    };
  }
}

function historyRecord(m, selected, plan) {
  const d = m.detail;
  const row = el("details", "activity-record");
  const title = el("summary");
  const label = {
    call: zh ? "调用" : "Call",
    result: d.error ? (zh ? "失败" : "Error") : (zh ? "结果" : "Result"),
    summary: zh ? "推理摘要" : "Reasoning summary",
    image: zh ? "内嵌图片" : "Embedded image",
    attachment: zh ? "附件引用" : "Attachment reference",
  }[d.kind];
  title.append(icon("right"), el("span", "", label));
  if (d.name) title.append(el("strong", "", d.name));
  const images = resultImages(d);
  if (images) title.append(el("span", "", zh ? `${images} 张图片` : `${images} image${images === 1 ? "" : "s"}`));
  if (d.id) title.append(el("code", "", d.id));
  if (m.ts) title.append(el("time", "", clock(m.ts)));
  row.append(title);
  row.ontoggle = () => {
    if (!row.open || row.childElementCount > 1) return;
    const body = el("div", "activity-content");
    body.append(el("pre", "", m.text));
    if (recordImages(m) && plan) addImageReview(body, [plan], null, {record: m});
    body.append(messageCopy(m.text, t("copy")));
    row.append(body);
  };
  if (selected) {
    row.open = true;
    row.ontoggle();
  }
  return row;
}

function historyGroup(records, hit, plan) {
  const group = el("details", "activity");
  const heading = el("summary");
  heading.append(icon("right"), historyCounts(records));
  group.append(heading);
  group.ontoggle = () => {
    if (!group.open || group.childElementCount > 1) return;
    const list = el("div", "activity-list");
    list.tabIndex = 0;
    renderPages(list, records, hit, (m, on) => historyRecord(m, on, plan), true);
    group.append(list);
  };
  if (hit >= 0) {
    group.open = true;
    group.ontoggle();
  }
  return group;
}

function renderStream(messages, agent, jump = -1) {
  readerFind.close();
  $("reader-first").hidden = $("reader-last").hidden = messages.length <= readerPageSize;
  renderStreamPage(messages, agent, jump);
}

function renderStreamPage(messages, agent, jump, stream = $("stream"), plan = state.plan) {
  const groups = historyGroups(messages);
  stream.scrollTop = 0;
  const target = messages[jump];
  const hit = target ? groups.findIndex((item) =>
    Array.isArray(item) ? item.includes(target) : item === target) : -1;
  renderPages(stream, groups, hit, (item, selected) =>
    Array.isArray(item)
      ? historyGroup(item, selected ? item.indexOf(target) : -1, plan)
      : messageArticle(item, agent),
  );
  if (hit >= 0) {
    const node = stream.querySelector(".activity-record.hit") || stream.querySelector(".hit");
    node?.scrollIntoView({ block: "center" });
    return node;
  }
}

if (typeof module !== "undefined") module.exports = { proseBlocks, readerWindow, historyGroups, historyCounts };
