// Folders are identified by absolute path, including when names collide.
let activeProject = null;
let projectRows = [];
let checkedKeys = new Set();
let expanded = new Set();
let visibleProjects = new Map();
let batchMode = false;
let selectionScope = null;
let currentMatches = [];

function sourceRows(agent) {
  return sessionFilters.scoped(state.rows, agent, $("search").value);
}
function renderViews() {
  for (const [view, label, symbol] of [
    ["projects", "projects", "folder"],
    ["usage", "usage", "usage"],
    ["api", "api", "api"],
  ]) {
    const b = $("view-" + view);
    b.replaceChildren(icon(symbol), t(label));
    b.setAttribute("aria-pressed", String((toolPage || "projects") === view));
  }
  $("back-project").replaceChildren(icon("batch"), t("batch"));
  $("search").placeholder = t("search");
  $("search").setAttribute("aria-label", t("search"));
}
function initProjects() {
  $("view-projects").onclick = () => {
    if (!state.busy && toolPage) setTool(null);
  };
  $("back-project").onclick = () => openBatch(activeProject);
  $("exit-batch").onclick = () => {
    const row =
      currentMatches.find((r) => r.key === lastPreview) || currentMatches[0];
    if (row) openSession(row);
  };
  $("check-all").onchange = () => {
    checkedKeys = new Set(
      $("check-all").checked ? projectRows.map((r) => r.key) : [],
    );
    syncSelection();
  };
  $("move-project").onclick = reviewProject;
}
let lastPreview = null;
function openSession(row) {
  batchMode = false;
  lastPreview = row.key;
  activeProject = row.project;
  currentMatches = visibleProjects.get(activeProject) || [row];
  $("back-project").hidden = !row.project;
  for (const b of document.querySelectorAll(".project-row"))
    b.classList.toggle("active-folder", b.dataset.path === activeProject);
  return select(row);
}
function openBatch(path) {
  if (state.busy || !path) return;
  batchMode = true;
  currentMatches = visibleProjects.get(path) || [];
  const all = sessionFilters
    .scoped(state.rows, state.filter)
    .filter((r) => r.project === path);
  const scope = JSON.stringify([
    path,
    state.filter,
    currentMatches.map((r) => r.key),
  ]);
  if (scope !== selectionScope)
    checkedKeys = new Set(currentMatches.map((r) => r.key));
  selectionScope = scope;
  showProject(path, all, path === activeProject);
}
function projectList(rows, preferred = state.key) {
  const projects = new Map();
  for (const row of rows) {
    if (!projects.has(row.project)) projects.set(row.project, []);
    projects.get(row.project).push(row);
  }
  visibleProjects = projects;
  $("total").textContent =
    projects.size + t("projectCount") + " · " + rows.length + t("total");
  const list = $("list");
  const scroll = list.scrollTop;
  list.replaceChildren();
  if (!projects.size) {
    ++state.epoch;
    state.key = null;
    state.plan = null;
    batchMode = false;
    $("back-project").hidden = true;
    notice(t(state.rows.length ? "noMatch" : "empty"));
    return;
  }
  const first =
    rows.find((r) => r.key === preferred) ||
    projects.get(activeProject)?.[0] ||
    rows[0];
  const query = $("search").value.trim();
  if (!batchMode || !projects.has(activeProject)) activeProject = first.project;
  expanded.add(activeProject);
  const duplicates = new Map();
  for (const path of projects.keys())
    duplicates.set(basename(path), (duplicates.get(basename(path)) || 0) + 1);
  let index = 0;
  for (const [path, items] of projects) {
    const group = el("div", "tree-group");
    const b = el("button", "project-row");
    b.dataset.path = path;
    b.title = path || t("unknown");
    const id = "branch-" + index++;
    b.setAttribute("aria-controls", id);
    const name = duplicates.get(basename(path)) > 1 ? path : basename(path);
    b.append(
      icon("right"),
      icon("folder"),
      el("span", "tree-name", name),
      el("small", "", items.length),
    );
    const branch = el("div", "branch");
    branch.id = id;
    let shown = 0;
    function reveal(n) {
      branch.querySelector(".show-more")?.remove();
      const end = Math.min(items.length, shown + n);
      for (; shown < end; shown++) {
        const r = items[shown],
          row = el("button", "row session-row");
        row.dataset.key = r.key;
        const logo = icon(r.app);
        logo.alt = names[r.app];
        row.title =
          names[r.app] + " · " + (r.title || t("untitled")) + "\n" + path;
        row.append(
          logo,
          el("span", "tree-title", r.title || t("untitled")),
          el("time", "", fmt(r.updated, { month: "numeric", day: "numeric" })),
        );
        row.onclick = () => openSession(r);
        row.onkeydown = (e) => {
          if (e.key === "ArrowLeft") {
            e.preventDefault();
            b.focus();
          }
        };
        branch.append(row);
      }
      if (shown < items.length) {
        const more = el(
          "button",
          "show-more",
          zh
            ? "显示更多会话（剩余 " + (items.length - shown) + "）"
            : "Show more (" + (items.length - shown) + " left)",
        );
        more.onclick = () => {
          const n = shown;
          reveal(40);
          branch.children[n]?.focus();
        };
        branch.append(more);
      }
    }
    function toggle(open) {
      b.setAttribute("aria-expanded", String(open));
      branch.hidden = !open;
      if (open && !shown) reveal(Math.max(8, items.indexOf(first) + 1));
    }
    b.onclick = () => {
      const open = branch.hidden;
      if (open) expanded.add(path);
      else expanded.delete(path);
      toggle(open);
      if (open)
        openSession(items.find((r) => r.key === lastPreview) || items[0]);
    };
    b.onkeydown = (e) => {
      if (e.key === "ArrowRight") {
        e.preventDefault();
        if (branch.hidden) b.click();
        else branch.firstElementChild?.focus();
      }
      if (e.key === "ArrowLeft" && !branch.hidden) {
        e.preventDefault();
        b.click();
      }
    };
    toggle(!!query || expanded.has(path));
    const head = el("div", "tree-heading");
    head.append(b);
    if (path) {
      const batch = toolButton("batch", "batch", () => {
        expanded.add(path);
        toggle(true);
        openBatch(path);
      });
      batch.classList.add("tree-batch");
      batch.setAttribute("aria-label", t("batch") + " · " + basename(path));
      head.append(batch);
    }
    group.append(head, branch);
    list.append(group);
  }
  list.scrollTop = scroll;
  if (batchMode && projects.has(activeProject) && !preferred) {
    openBatch(activeProject);
    return;
  }
  return openSession(first);
}
function showProject(path, rows, keep = false) {
  ++state.epoch;
  state.key = null;
  state.plan = null;
  $("reader").hidden = true;
  $("empty").hidden = true;
  $("back-project").hidden = true;
  $("project-panel").hidden = false;
  activeProject = path;
  projectRows = rows;
  for (const row of document.querySelectorAll(".project-row"))
    row.classList.toggle("active-folder", row.dataset.path === path);
  for (const b of document.querySelectorAll(".session-row"))
    b.removeAttribute("aria-current");
  $("project-icon").replaceChildren(icon("folder"));
  $("project-name").textContent = basename(path);
  $("project-name").title = path || t("missing_project");
  $("project-total").textContent = rows.length + t("total");
  const distribution = $("distribution");
  distribution.replaceChildren();
  const counts = new Map();
  for (const row of rows) counts.set(row.app, (counts.get(row.app) || 0) + 1);
  for (const [app, count] of counts) {
    const b = badge(app);
    b.append(el("small", "", count));
    distribution.append(b);
  }

  const list = $("project-items");
  const scroll = keep ? list.scrollTop : 0;
  list.replaceChildren();
  for (const row of rows) {
    const line = el("div", "session-entry");
    const check = el("input");
    check.type = "checkbox";
    check.value = row.key;
    check.setAttribute(
      "aria-label",
      t("include") + " · " + (row.title || t("untitled")),
    );
    check.onchange = () => {
      if (check.checked) checkedKeys.add(row.key);
      else checkedKeys.delete(row.key);
      syncSelection();
    };
    const open = el("button");
    open.title = row.title;
    const info = el("span", "session-info");
    info.append(
      el("span", "session-title", row.title || t("untitled")),
      badge(row.app),
    );
    open.append(info, el("time", "", date(row.updated)), icon("right"));
    open.onclick = () => {
      if (!currentMatches.includes(row)) {
        $("search").value = "";
        batchMode = false;
        renderList(row.key);
      } else openSession(row);
    };
    line.append(check, open);
    list.append(line);
  }
  list.scrollTop = scroll;
  syncSelection();
}
function syncSelection() {
  const n = checkedKeys.size,
    total = projectRows.length;
  $("check-all").checked = n === total;
  $("check-all").indeterminate = n > 0 && n < total;
  for (const input of $("project-items").querySelectorAll("input"))
    input.checked = checkedKeys.has(input.value);
  $("selection").textContent = zh
    ? `已选 ${n} / ${total} 条会话`
    : `${n} of ${total} sessions selected`;
  const button = $("move-project");
  button.hidden = !activeProject;
  button.disabled = !n;
  button.replaceChildren(
    t(n === total ? "projectMove" : "selectedMove"),
    icon("arrow"),
  );
}
function lockProject(busy, label) {
  state.busy = busy;
  document.querySelector("aside").inert = busy;
  $("project-panel").inert = busy;
  if (busy) $("move-project").textContent = t(label);
  else syncSelection();
}
function projectError(error) {
  $("error-text").textContent = String(error);
  $("error").showModal();
}
async function reviewProject() {
  if (state.busy || !checkedKeys.size || !activeProject) return;
  const project = activeProject;
  const rows = projectRows.filter((r) => checkedKeys.has(r.key));
  const keys = rows.map((r) => r.key);
  const byKey = new Map(rows.map((r) => [r.key, r]));
  let plans;
  lockProject(true, "checking");
  try {
    plans = await invoke("preview_project", { project, keys });
  } catch (e) {
    projectError(e);
    return;
  } finally {
    lockProject(false);
  }
  const targets = Array.from(new Set(plans.flatMap((p) => p.targets)));
  const issue = (item, to) =>
    byKey.get(item.key).app === to
      ? t("sameAgent")
      : labels[item.issue]
        ? t(item.issue)
        : item.issue || t("unavailable");
  if (!targets.length) {
    projectError(
      [t("noneReady"), ...new Set(plans.map((p) => issue(p, null)))].join(" "),
    );
    return;
  }
  $("confirm-title").textContent = t("confirm");
  $("description").textContent =
    basename(project) + " · " + rows.length + t("total");
  $("description").title = project;
  const excluded = $("excluded");
  function choose(to) {
    const ready = plans.filter((p) => p.targets.includes(to));
    const dropped = plans.filter((p) => !p.targets.includes(to));
    const count = ready.reduce((sum, p) => sum + p.count, 0);
    $("write").textContent = to
      ? zh
        ? `创建 ${ready.length} 份副本`
        : `Create ${ready.length} copies`
      : t("write");
    excluded.hidden = !to || !dropped.length;
    excluded.open = false;
    excluded.querySelector("summary").textContent =
      t("omitted") + " · " + dropped.length + t("total");
    excluded.querySelector("div").replaceChildren(
      ...dropped.map((item) => {
        const r = byKey.get(item.key);
        return el(
          "p",
          "",
          names[r.app] +
            " · " +
            (r.title || t("untitled")) +
            " — " +
            issue(item, to),
        );
      }),
    );
    const skipped = { tools: 0, reasoning: 0, other: 0 };
    for (const p of ready)
      for (const k of Object.keys(skipped)) skipped[k] += p.skipped[k];
    const cache = ready.some((p) =>
      ["cursor", "trae"].includes(byKey.get(p.key).app),
    );
    const warning = cache
      ? zh
        ? "部分来源为本地缓存，历史可能不完整。"
        : "Some local histories may be incomplete."
      : "";
    $("losses").hidden = false;
    $("losses").textContent = to
      ? count +
        t("text") +
        " · " +
        skips({ key: "", chat: { skipped } }) +
        " " +
        warning
      : t("copies");
  }
  destinationPicker(targets, choose, async (to) => {
    const items = plans
      .filter((p) => p.targets.includes(to))
      .map(({ key, version }) => ({ key, version }));
    if (!items.length) return;
    lockProject(true, "writing");
    try {
      const results = await invoke("migrate_project", { project, to, items });
      const successful = results.filter((r) => r.receipt);
      const errors = results.filter((r) => r.error);
      const dropped = plans.length - results.length;
      const ids = new Set(successful.map((r) => r.key));
      checkedKeys = new Set(errors.map((r) => r.key));
      $("report-title").textContent = t("projectResult");
      $("report-info").textContent = [
        names[to],
        t("created") + " " + ids.size,
        t("omitted") + " " + dropped,
        t("failed") + " " + errors.length,
      ].join(" · ");
      $("report-rows").replaceChildren(
        ...results.map((r) => {
          const line = el("div", "result-row");
          const row = byKey.get(r.key);
          line.append(
            el("strong", "", row.title || t("untitled")),
            el("code", "", r.error || r.receipt.resume || r.receipt.id),
          );
          return line;
        }),
      );
      $("view-copies").hidden = !successful.length;
      const report = $("report");
      report.returnValue = "";
      report.onclose = async () => {
        const view = report.returnValue === "view";
        if (view) {
          batchMode = false;
          state.filter = to;
          state.folder = { workspace: false, path: project };
          $("search").value = "";
          renderViews();
          renderFilters();
          await scan(to + ":" + successful[0].receipt.id);
        } else {
          const failed = new Set(errors.map((r) => r.key));
          await scan();
          if (batchMode && activeProject === project) {
            checkedKeys = new Set(
              projectRows.filter((r) => failed.has(r.key)).map((r) => r.key),
            );
            syncSelection();
          }
        }
      };
      report.showModal();
    } catch (e) {
      projectError(e);
    } finally {
      lockProject(false);
    }
  });
}
