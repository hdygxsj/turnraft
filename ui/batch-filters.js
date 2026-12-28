"use strict";

// The sidebar owns project navigation. These filters only change which rows
// are visible within that project, never the keys passed to copy or archive.
const batchFilters = (() => {
  let agent = "all",
    reviewing = false,
    resultsPosition = null,
    anchor = null,
    visible = [];
  const query = () => $("batch-search");
  function outside() {
    let hidden = checkedKeys.size;
    for (const row of visible) if (checkedKeys.has(row.key)) hidden--;
    return hidden;
  }

  function reset(search = "") {
    query().value = search;
    agent = "all";
    reviewing = false;
    resultsPosition = null;
  }

  function mount(keepScroll) {
    const field = query();
    field.placeholder = txt("筛选项目内会话", "Filter sessions");
    field.setAttribute("aria-label", field.placeholder);
    field.setAttribute("aria-keyshortcuts", "Control+f Meta+f");
    $("only-matches").textContent = txt("只选匹配项", "Select only matches");
    $("back-filters").replaceChildren(icon("back"), txt("返回筛选结果", "Back to results"));
    $("batch-empty").textContent = txt("没有匹配的会话", "No matching sessions");
    const counts = new Map();
    for (const { app } of projectRows) counts.set(app, (counts.get(app) || 0) + 1);
    if (!counts.has(agent)) agent = "all";
    const options = [...counts].map(([app, n]) => [app, names[app] + " · " + n]);
    const distribution = $("distribution");
    if (options.length === 1) {
      const b = badge(options[0][0]);
      b.append(el("small", "", projectRows.length));
      distribution.replaceChildren(b);
    } else {
      distribution.replaceChildren(
        picker(
          [["all", t("agents")], ...options],
          agent,
          (value) => {
            agent = value;
            render();
          },
          { id: "batch-agent", label: txt("按来源 Agent 筛选", "Filter by source agent") },
        ),
      );
    }
    render(keepScroll ? batchList.position() : null);
  }

  function render(position = null) {
    if (reviewing && !checkedKeys.size) {
      reviewing = false;
      position = resultsPosition;
    }
    anchor = null;
    visible = reviewing
      ? projectRows.filter((row) => checkedKeys.has(row.key))
      : sessionFilters.scoped(projectRows, agent, query().value);
    batchList.render(visible, position);
    $("batch-filters").hidden = reviewing;
    $("back-filters").hidden = !reviewing;
    $("only-matches").hidden = !visible.length || visible.length === projectRows.length;
    $("batch-empty").hidden = !!visible.length;
    $("project-total").textContent = sessionCount(visible.length);
    syncSelection();
  }

  function sync() {
    const n = checkedKeys.size,
      hidden = outside();
    const all = $("check-all");
    all.disabled = !visible.length;
    all.checked = !!visible.length && n - hidden === visible.length;
    all.indeterminate = !all.checked && n > hidden;
    all.nextElementSibling.textContent =
      visible.length === projectRows.length || reviewing
        ? t("selectAll")
        : txt("全选匹配项", "Select matches");
    const button = $("selection");
    button.disabled = !n;
    button.setAttribute("aria-pressed", String(reviewing));
    button.title = reviewing
      ? $("back-filters").textContent
      : txt("只看已选会话", "Show selected sessions");
    const total = projectRows.length;
    button.replaceChildren(icon("batch"), txt(`已选 ${n} / ${total}`, `${n} of ${total} selected`));
    button.setAttribute("aria-label", button.title + " · " + button.textContent);
    const note = $("outside-selection");
    note.hidden = !hidden;
    note.textContent = hidden ? txt(hidden + " 条不在当前结果中", hidden + " outside results") : "";
  }

  function change(input, range) {
    sessionFilters.checkRange(
      checkedKeys,
      visible,
      input.checked,
      input.value,
      range ? anchor : null,
    );
    anchor = input.value;
    if (!reviewing) return syncSelection();
    const index = visible.findIndex((r) => r.key === input.value);
    render(batchList.position());
    if (reviewing) batchList.reveal(Math.min(index, visible.length - 1), "input");
    else query().focus();
  }

  function reviewKeys(keys) {
    checkedKeys = new Set(keys);
    reset();
    mount(false);
    batchList.reveal(visible.findIndex(row => checkedKeys.has(row.key)));
  }

  function archive() {
    if (!checkedKeys.size || state.busy) return;
    const keys = projectRows.filter((r) => checkedKeys.has(r.key)).map((r) => r.key);
    const value = !state.archived;
    const hidden = outside();
    if (!hidden) return manageItems(keys, "archived", value);
    const rows = projectRows;
    const label = $("archive-selection").textContent;
    const x = sheet(label + " · " + keys.length);
    x.body.append(
      el(
        "p",
        "",
        txt(
          "已选会话中有 " + hidden + " 条不在当前结果中。仍要处理全部 " + keys.length + " 条吗？",
          hidden + " selected outside the results. Include all " + keys.length + " sessions?",
        ),
      ),
    );
    x.actions(label, () => {
      x.close();
      if (rows === projectRows && batchMode && value === !state.archived)
        manageItems(keys, "archived", value);
    });
  }

  function init() {
    query().oninput = () => render();
    query().onkeydown = (e) => {
      if (e.key !== "Escape" || e.isComposing) return;
      e.preventDefault();
      query().value = "";
      render();
    };
    $("selection").onclick = $("back-filters").onclick = () => {
      if (!reviewing) resultsPosition = batchList.position();
      reviewing = !reviewing;
      render(reviewing ? null : resultsPosition);
      (reviewing ? $("back-filters") : query()).focus();
    };
    $("only-matches").onclick = () => {
      checkedKeys = new Set(visible.map((r) => r.key));
      anchor = null;
      syncSelection();
    };
    $("check-all").onchange = () => {
      sessionFilters.checkRange(checkedKeys, visible, $("check-all").checked);
      anchor = null;
      if (reviewing) render();
      else syncSelection();
    };
    $("archive-selection").onclick = archive;
    document.addEventListener("keydown", (e) => {
      if (
        !batchMode ||
        toolPage ||
        state.busy ||
        $("project-panel").hidden ||
        document.querySelector("dialog[open]") ||
        e.defaultPrevented ||
        e.isComposing ||
        !(e.ctrlKey || e.metaKey) ||
        e.shiftKey ||
        e.altKey ||
        e.key.toLowerCase() !== "f"
      )
        return;
      e.preventDefault();
      if (reviewing) $("back-filters").click();
      query().focus();
      query().select();
    });
  }

  return { init, mount, reset, change, sync, outside, reviewKeys };
})();
