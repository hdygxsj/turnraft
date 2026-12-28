"use strict";

// Rust searches a call as "tool-name arguments". Map the exact match back to
// the two displayed fields, checking the excerpt before highlighting anything.
function searchHitParts(message, hit) {
  if (!message || !hit.matched || !hit.snippet) return null;
  const detail = message.detail;
  const kind = detail?.kind === "image" ? "attachment" : detail?.kind || message.role;
  if (kind !== hit.kind) return null;
  const fields = hit.in_id ? [["id", detail?.id]]
    : kind === "call" ? [["name", detail.name], ["text", message.text]]
    : [["text", message.text]];
  if (fields.some(([, value]) => typeof value !== "string")) return null;
  const source = fields.map(([, value]) => value).join(" ");
  const start = hit.offset_utf16;
  const at = hit.snippet.indexOf(hit.matched);
  if (!Number.isInteger(start) || at < 0 || start < at ||
      !source.startsWith(hit.snippet, start - at) ||
      hit.has_more !== (start - at + hit.snippet.length < source.length)) return null;
  const end = start + hit.matched.length;
  const parts = [];
  let base = 0;
  for (const [field, value] of fields) {
    const offset = Math.max(0, start - base);
    const limit = Math.min(value.length, end - base);
    if (offset < limit)
      parts.push({ field, value, offset, match: value.slice(offset, limit) });
    base += value.length + 1;
  }
  return parts.length ? parts : null;
}

// The search view stays mounted while the project reader is open. Keep only
// the active result list in memory and restore its actual button on return.
function initSearchResults() {
  const bar = $("search-context"), backButton = $("results-back");
  const prev = $("results-prev"), next = $("results-next");
  let current, generation = 0;

  function clear() {
    generation++;
    current = null;
    bar.hidden = true;
    bar.removeAttribute("aria-busy");
    $("desk-caption").hidden = false;
    $("results-term").textContent = "";
    $("results-term").title = "";
  }

  function restore(context) {
    const entry = context.entries[context.index];
    const button = entry.link?.closest("details")?.open ? entry.link : entry.button;
    setTool(context.activity || context.usage ? "usage" : "find");
    const workspace = area();
    workspace.scrollTop = context.scroll;
    button.focus({ preventScroll: true });
    const box = button.getBoundingClientRect();
    const bounds = workspace.getBoundingClientRect();
    if (box.top < bounds.top || box.bottom > bounds.bottom)
      button.scrollIntoView({ block: "center" });
  }

  function back(view) {
    if (view && view !== (current?.activity || current?.usage ? "usage" : "find")) return false;
    if (!current || state.busy || document.querySelector("dialog[open]")) return false;
    restore(current);
    return true;
  }

  function display(context) {
    current = context;
    const { entries, index, term } = context;
    const label = context.usage ? txt("返回用量", "Back to usage")
      : context.activity ? txt("返回热力图", "Back to heatmap") : txt("返回搜索结果", "Back to results");
    backButton.replaceChildren(icon("back"), label);
    backButton.title = label + (/Mac/.test(navigator.platform) ? " (⌘ [)" : " (Alt ←)");
    $("results-term").title = $("results-term").textContent = term || txt("最近会话", "Recent chats");
    const total = context.paging?.total ?? entries.length;
    $("results-count").hidden = total < 2;
    $("results-count").textContent = ((context.paging?.offset || 0) + index + 1) + " / " + total;
    for (const [button, symbol, title] of [
      [prev, "back", txt("上一条结果", "Previous result")],
      [next, "right", txt("下一条结果", "Next result")],
    ]) {
      button.replaceChildren(icon(symbol));
      button.hidden = total < 2;
      button.setAttribute("aria-label", title);
      button.title = title;
    }
    $("desk-caption").hidden = true;
    bar.hidden = false;
  }

  async function open(context) {
    if (state.busy || document.querySelector("dialog[open]")) return;
    bar.removeAttribute("aria-busy");
    const { button, hit } = context.entries[context.index];
    const { key, project, app } = hit.row;
    const id = ++generation, request = toolRequest, epoch = state.epoch;
    const valid = () => id === generation && request === toolRequest && epoch === state.epoch &&
      (context.mount ? context.paging.list : button).isConnected && !state.busy && !document.querySelector("dialog[open]");
    const matches = (row) => row.key === key && row.project === project && row.app === app;
    // A jump within the current preview needs no disk I/O. On entry or
    // crossing chats, read a fresh preview before replacing the previous view.
    const same = current && state.plan?.key === key && !$("reader").hidden;
    const source = same ? state.plan : null;
    let plan, catalog;
    area().querySelector(".stale-search")?.remove();
    button.setAttribute("aria-busy", "true");
    try {
      plan = source || await invoke("preview", { key });
      if (!valid()) return;
      if (!state.catalog.some(matches)) catalog = await invoke("sessions");
    } catch {
      plan = null;
    } finally {
      button.removeAttribute("aria-busy");
    }
    if (!valid()) return;
    if (context.mount) {
      context.mount();
      delete context.mount;
    }
    // Activity has no excerpts or tool arguments. Bind the index to the
    // exact version read during the scan before jumping into a transcript.
    const parts = context.activity
      ? (hit.version && plan?.version === hit.version &&
          (hit.index == null || plan.chat.messages[hit.index]?.detail?.kind === "call") ? [] : null)
      : hit.index == null ? [] : searchHitParts(plan?.chat.messages[hit.index], hit);
    if (!parts || plan?.key !== key || plan.chat.project !== project ||
        !(catalog?.sessions || state.catalog).some(matches)) {
      restore(context);
      const warning = el("div", "stale-search");
      const text = el("span", "", txt("原文已变化或无法读取。", "The source changed or is unavailable."));
      text.setAttribute("role", "alert");
      warning.append(text, action(context.activity || context.usage ? t("refresh") : txt("重新搜索", "Search again"), "", () => refreshPage()));
      (button.closest(".hit-row, .heat-chat, .usage-chat") || button).after(warning);
      warning.scrollIntoView({ block: "nearest" });
      return;
    }
    if (!same) {
      if (toolPage) setTool(null);
      // A late background scan must not replace the validated result.
      ++state.scan;
      ++state.epoch;
      $("reload").disabled = false;
      if (catalog) setCatalog(catalog);
      state.archived = !!metadata.get(key)?.archived;
      state.filter = "all";
      state.folder = null;
      batchMode = false;
      $("search").value = "";
      refreshLibrary();
      state.key = key;
      state.plan = plan;
      renderReader(state.rows.find(matches), plan, hit.index);
      renderList(key);
      $("list").querySelector('[aria-current="true"]')?.scrollIntoView({ block: "nearest" });
    } else {
      renderStream(plan.chat.messages, app, hit.index);
    }
    display(context);
    if (parts.length) readerFind.highlight(parts);
    if (!bar.contains(document.activeElement)) $("stream").focus({ preventScroll: true });
  }

  async function move(by) {
    if (!current || state.busy || document.querySelector("dialog[open]")) return;
    const { entries, paging } = current;
    const index = current.index + by;
    if (!paging || paging.pages < 2 || (index >= 0 && index < entries.length)) {
      return open({ ...current, index: (index + entries.length) % entries.length });
    }
    // Build the next list off screen. Back must still restore the current
    // result if the user leaves before the new page and preview are ready.
    const id = ++generation, request = toolRequest, epoch = state.epoch;
    const valid = () => id === generation && request === toolRequest && epoch === state.epoch &&
      paging.list.isConnected && !state.busy && !document.querySelector("dialog[open]");
    const target = (paging.page - 1 + by + paging.pages) % paging.pages + 1;
    bar.setAttribute("aria-busy", "true");
    try {
      const loaded = await paging.load(target);
      if (!valid()) return;
      return open({ ...loaded, index: by < 0 ? loaded.entries.length - 1 : 0, scroll: 0 });
    } catch (error) {
      if (!valid()) return;
      restore(current);
      searchPageError(paging.list, error);
    } finally {
      if (id === generation || !current) bar.removeAttribute("aria-busy");
    }
  }
  function bind(entries, term, paging) {
    const group = { entries, term, paging };
    entries.forEach(({ button }, index) => {
      button.onclick = () => open({ ...group, index, scroll: area().scrollTop });
    });
    return group;
  }

  prev.onclick = () => move(-1);
  next.onclick = () => move(1);
  backButton.onclick = () => back();
  document.addEventListener("keydown", (event) => {
    if (!current || event.defaultPrevented || event.isComposing || event.shiftKey ||
        event.target.closest?.("input,textarea,[contenteditable]")) return;
    if (((event.metaKey && event.key === "[") ||
         (event.altKey && event.key === "ArrowLeft")) && back()) event.preventDefault();
  });
  function activity(entries, index, term) {
    return open({ entries, index, term, activity: true, scroll: area().scrollTop });
  }
  function usage(entries, index) {
    return open({ entries, index, term: t("usageTitle"), usage: true, scroll: area().scrollTop });
  }
  return { back, bind, clear, activity, usage };
}

if (typeof module !== "undefined") module.exports = { searchHitParts };
