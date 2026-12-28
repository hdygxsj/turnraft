"use strict";

function searchPage(list, data, criteria) {
  const { items, unreadable, total, chats, counts, kind, page, pages, page_size, snapshot } = data;
  const offset = (page - 1) * page_size;
  const fragment = document.createDocumentFragment();
  const kinds = {
    user: t("user"),
    assistant: txt("回复", "Reply"),
    call: txt("调用", "Call"),
    result: txt("结果", "Result"),
    summary: txt("推理摘要", "Summary"),
    attachment: txt("附件", "Attachment"),
  };
  const grouped = new Map();
  for (const hit of items) {
    if (!grouped.has(hit.row.key)) grouped.set(hit.row.key, []);
    grouped.get(hit.row.key).push(hit);
  }
  const all = Object.values(counts).reduce((n, count) => n + count, 0);
  if (Object.keys(counts).length > 1 || kind) {
    const filters = el("div", "search-kinds");
    filters.setAttribute("role", "group");
    filters.setAttribute("aria-label", txt("按记录类型筛选", "Filter by record type"));
    const labels = {
      all: txt("全部", "All"),
      ...kinds,
      user: txt("我的消息", "My messages"),
      assistant: txt("Agent 回复", "Replies"),
      call: txt("工具调用", "Tool calls"),
      result: txt("工具结果", "Tool results"),
    };
    for (const [key, label] of Object.entries(labels)) {
      const value = key === "all" ? null : key;
      const n = value ? counts[key] : all;
      if (value && !n && kind !== value) continue;
      const b = action(label, "", () => {
        if (value !== kind) change(1, value);
      });
      b.append(el("span", "", n || 0));
      b.dataset.kind = key;
      b.setAttribute("aria-pressed", String(value === kind));
      filters.append(b);
    }
    fragment.append(filters);
  }
  const n = total;
  let summary = n
    ? txt(
        `${chats} 条会话，${n} 处匹配`,
        `${n} ${n === 1 ? "match" : "matches"} in ${chats} ${chats === 1 ? "chat" : "chats"}`,
      )
    : txt(
        "没有找到匹配内容，试试其他关键词或筛选条件。",
        "No matches. Try another term or change the filters.",
      );
  if (unreadable) summary += " · " + unreadable + t("unreadable");
  const status = el("p", "desk-meta", summary);
  status.setAttribute("role", "status");
  const line = el("div", "search-info");
  line.append(status);
  if (pages > 1) line.append(searchPager(page, pages, change));
  fragment.append(line);
  const entries = [];
  for (const hits of grouped.values()) {
    const r = hits[0].row;
    const section = el("section", "search-thread");
    const title = metadata.get(r.key)?.title || r.title || t("untitled");
    const heading = el("h2");
    const name = el("strong", "", title);
    name.title = title;
    const info = el("span", "", basename(r.project) + " · " + date(r.updated));
    info.title = r.project;
    heading.append(badge(r.app), name, info);
    section.append(heading);
    for (const hit of hits) {
      const b = el("button", "desk-hit match-line");
      entries.push({ button: b, hit });
      const excerpt = el("span", "search-excerpt");
      const at = hit.matched ? hit.snippet.indexOf(hit.matched) : -1;
      if (at < 0) excerpt.textContent = hit.snippet;
      else
        excerpt.append(
          (hit.offset_utf16 > at ? "…" : "") + hit.snippet.slice(0, at),
          el("mark", "", hit.matched),
          hit.snippet.slice(at + hit.matched.length) + (hit.has_more ? "…" : ""),
        );
      b.append(el("small", "", kinds[hit.kind] || ""), excerpt, icon("right"));
      section.append(b);
    }
    fragment.append(section);
  }
  if (pages > 1 && entries.length) fragment.append(searchPager(page, pages, change));
  const mount = () => {
    findKind = kind;
    list.replaceChildren(fragment);
    area().scrollTop = 0;
  };
  async function load(target, filter = kind) {
    const same = filter === kind;
    const next = await desk({
      ...criteria,
      kind: filter,
      page: target,
      page_size,
      snapshot: same ? snapshot : null,
    });
    if (next.page !== target || next.kind !== filter || (same && next.snapshot !== snapshot))
      throw new Error("Search results changed");
    return searchPage(list, next, criteria);
  }
  async function change(target, filter = kind) {
    if (list.hasAttribute("aria-busy")) return;
    const request = ++toolRequest;
    list.setAttribute("aria-busy", "true");
    list.inert = true;
    try {
      const next = await load(target, filter);
      if (request !== toolRequest || !list.isConnected) return;
      next.mount();
      list.inert = false;
      const focus =
        filter !== kind ? list.querySelector('[aria-pressed="true"]') : next.entries[0]?.button;
      (focus || $("chat-search")).focus({ preventScroll: true });
    } catch (error) {
      list.inert = false;
      if (request === toolRequest && list.isConnected) searchPageError(list, error);
    } finally {
      list.inert = false;
      list.removeAttribute("aria-busy");
    }
  }
  const paging = { total, page, pages, offset, load, list };
  return { ...searchResults.bind(entries, criteria.query, paging), mount };
}

function searchPageError(list, error) {
  list.querySelector(".stale-search")?.remove();
  const warning = el("div", "stale-search");
  const message = /Search results changed/.test(String(error))
    ? txt("搜索结果已变化，请重新搜索。", "Results have changed. Run the search again.")
    : txt("无法读取这一页。", "Could not load this page.");
  const text = el("span", "", message);
  text.setAttribute("role", "alert");
  const retry = action(txt("重新搜索", "Search again"), "", () => refreshPage());
  warning.append(text, retry);
  list.prepend(warning);
  area().scrollTop = 0;
  retry.focus({ preventScroll: true });
}

function searchPager(page, pages, change) {
  const nav = el("nav", "search-pager");
  nav.setAttribute("aria-label", txt("搜索结果分页", "Search result pages"));
  const go = (name, label, symbol, target, disabled) => {
    const b = action("", "icon " + name, () => change(target));
    b.title = label;
    b.setAttribute("aria-label", label);
    b.disabled = disabled;
    b.append(icon(symbol));
    nav.append(b);
  };
  go("first", txt("第一页", "First page"), "toEnd", 1, page === 1);
  go("prev", txt("上一页", "Previous page"), "back", page - 1, page === 1);
  const field = el("input");
  field.value = String(page);
  field.inputMode = "numeric";
  field.autocomplete = "off";
  field.maxLength = String(pages).length;
  field.size = field.maxLength;
  field.title = txt("输入页码后按回车", "Enter a page number and press Return");
  field.setAttribute("aria-label", field.title);
  field.onfocus = () => field.select();
  field.onblur = () => {
    field.value = String(page);
  };
  field.onkeydown = (event) => {
    if (event.isComposing) return;
    if (event.key === "Escape") field.blur();
    if (event.key !== "Enter") return;
    event.preventDefault();
    const n = Number(field.value);
    if (Number.isInteger(n) && n > 0 && n <= pages && n !== page) change(n);
    else {
      field.value = String(page);
      field.select();
    }
  };
  nav.append(field, el("span", "", "/ " + pages));
  go("next", txt("下一页", "Next page"), "right", page + 1, page === pages);
  go("last", txt("最后一页", "Last page"), "toEnd", pages, page === pages);
  return nav;
}
