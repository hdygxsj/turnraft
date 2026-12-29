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
    ["skills", "skills", "skills"],
    ...deskViews,
    ["usage", "usage", "usage"],
    ["api", "api", "api"],
  ]) {
    const b = $("view-" + view);
    b.replaceChildren(navigationIcon(view, symbol), t(label));
    b.setAttribute("aria-pressed", String((toolPage || "projects") === view));
  }
  renderDeskNav();
  $("back-project").replaceChildren(icon("batch"), t("batch"));
  $("search").placeholder = t("search");
  $("search").setAttribute("aria-label", t("search"));
}
function initProjects() {
  $("pending-list").onclick = showPendingList;
  window.addEventListener("storage", (event) => {
    if (event.key === null || event.key.startsWith("turnraft.pending.v1.")) refreshPendingList();
  });
  $("view-projects").onclick = () => {
    if (!state.busy && toolPage) setTool(null);
  };
  $("back-project").onclick = () => openBatch(activeProject);
  $("exit-batch").onclick = () => {
    const row =
      currentMatches.find((r) => r.key === lastPreview) || currentMatches[0];
    if (row) openSession(row);
  };
  batchList.init();
  batchFilters.init();
  $("move-project").onclick = () => reviewProject();
}
let lastPreview = null;
function openSession(row, verified = null) {
  batchMode = false;
  lastPreview = row.key;
  activeProject = row.project;
  currentMatches = visibleProjects.get(activeProject) || [row];
  $("back-project").hidden = !row.project;
  for (const b of document.querySelectorAll(".project-row"))
    b.classList.toggle("active-folder", b.dataset.path === activeProject);
  return select(row, verified);
}
function openBatch(path) {
  if (state.busy || !path) return;
  batchMode = true;
  currentMatches = visibleProjects.get(path) || [];
  const all = sessionFilters
    .scoped(state.rows, state.filter)
    .filter((r) => r.project === path)
    .sort(sessionFilters.pinnedFirst);
  // A refresh can change the catalog without changing the user's selection.
  // Explicit search, filter and archive navigation reset selectionScope.
  const scope = JSON.stringify([path, state.filter, state.archived]);
  checkedKeys = new Set(
    (scope === selectionScope ? all.filter((r) => checkedKeys.has(r.key)) : currentMatches)
      .map((r) => r.key),
  );
  const keep = scope === selectionScope;
  if (!keep) batchFilters.reset($("search").value);
  selectionScope = scope;
  showProject(path, all, keep);
}
function sessionCount(n) {
  return !zh && n === 1 ? "1 session" : n + t("total");
}
function projectList(rows, preferred = state.key) {
  dismissItemMenu();
  const projects = new Map();
  for (const row of rows) {
    if (!projects.has(row.project)) projects.set(row.project, []);
    projects.get(row.project).push(row);
  }
  for (const items of projects.values()) items.sort(sessionFilters.pinnedFirst);
  visibleProjects = projects;
  $("total").textContent =
    (state.archived
      ? t("archives")
      : !zh && projects.size === 1
        ? "1 project"
        : projects.size + t("projectCount")) +
    " · " +
    sessionCount(rows.length);
  const list = $("list");
  const scroll = list.scrollTop;
  list.replaceChildren();
  if (!projects.size) {
    ++state.epoch;
    state.key = null;
    state.plan = null;
    batchMode = false;
    $("back-project").hidden = true;
    emptyProjects();
    return;
  }
  const first =
    rows.find((r) => r.key === preferred) ||
    projects.get(activeProject)?.[0] ||
    projects.values().next().value[0];
  const query = $("search").value.trim();
  // A project disappearing during refresh must not put another folder into
  // batch mode with all of its sessions selected.
  if (batchMode && !projects.has(activeProject)) batchMode = false;
  if (!batchMode) activeProject = first.project;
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
    // A preview or deep link can land thousands of rows into this folder.
    // Keep the first page and the active row's neighbours available, with
    // each intervening range reachable in keyboard-friendly chunks.
    function sessionRow(r) {
      const row = el("button", "row session-row");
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
      return itemActions(row, r);
    }
    function gap(start, end) {
      if (start >= end) return;
      const more = el("button", "show-more");
      const update = () => {
        more.textContent = zh
          ? "显示更多会话（剩余 " + (end - start) + "）"
          : "Show more (" + (end - start) + " left)";
      };
      more.onclick = () => {
        const chunk = items.slice(start, Math.min(start + 40, end)).map(sessionRow);
        start += chunk.length;
        more.before(...chunk);
        if (start === end) more.remove();
        else update();
        chunk[0].querySelector(".session-row").focus();
      };
      update();
      branch.append(more);
    }
    function toggle(open) {
      b.setAttribute("aria-expanded", String(open));
      branch.hidden = !open;
      if (!open || branch.childElementCount) return;
      const current = items.indexOf(first);
      const initial = current < 40 ? Math.max(8, current + 1) : 8;
      branch.append(...items.slice(0, initial).map(sessionRow));
      if (current >= initial) {
        gap(initial, current - 4);
        branch.append(...items.slice(current - 4, current + 4).map(sessionRow));
        gap(current + 4, items.length);
      } else gap(initial, items.length);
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
        else branch.querySelector(".session-row")?.focus();
      }
      if (e.key === "ArrowLeft" && !branch.hidden) {
        e.preventDefault();
        b.click();
      }
    };
    toggle(!!query || expanded.has(path));
    const head = path
      ? itemActions(b, null, () => {
          expanded.add(path);
          toggle(true);
          openBatch(path);
        })
      : b;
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
  searchResults.clear();
  readerFind.close();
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
  batchList.setPending(new Map());
  batchFilters.mount(keep);
  showPendingCopies(path, rows);
}
function batchEntry(row) {
  const line = el("div", "session-entry");
  const check = el("input");
  check.type = "checkbox";
  check.value = row.key;
  check.setAttribute(
    "aria-label",
    t("include") + " · " + (row.title || t("untitled")),
  );
  check.onclick = (e) => batchFilters.change(check, e.shiftKey);
  const open = el("button");
  open.title = row.title;
  const info = el("span", "session-info");
  info.append(
    el("span", "session-title", row.title || t("untitled")),
    badge(row.app),
  );
  open.append(info, el("time", "", date(row.updated)), icon("right"));
  open.onclick = () => {
    if (!currentMatches.includes(row)) $("search").value = "";
    const item = $("list").querySelector(`.session-row[data-key="${CSS.escape(row.key)}"]`);
    if (item) openSession(row);
    else {
      batchMode = false;
      renderList(row.key);
    }
    $("list").querySelector('[aria-current="true"]')?.scrollIntoView({ block: "nearest" });
  };
  line.append(check, open);
  return line;
}
function syncSelection() {
  const n = checkedKeys.size,
    total = projectRows.length;
  batchFilters.sync();
  for (const input of $("project-items").querySelectorAll("input"))
    input.checked = checkedKeys.has(input.value);
  bindCopyChecks($("verify-project"), projectRows.filter((r) => checkedKeys.has(r.key)));
  const selectedCodex = projectRows.filter(
    (r) => r.app === "codex" && checkedKeys.has(r.key),
  );
  codexBatchButton($("check-project"), selectedCodex, activeProject);
  const archive = $("archive-selection");
  archive.textContent = t(
    state.archived ? "restoreSelected" : "archiveSelected",
  );
  archive.disabled = !n;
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
async function reviewProject(retry = null) {
  if (state.busy || !checkedKeys.size || !activeProject) return;
  const project = activeProject;
  const rows = projectRows.filter((r) => checkedKeys.has(r.key));
  const keys = rows.map((r) => r.key);
  const byKey = new Map(rows.map((r) => [r.key, r]));
  let plans;
  lockProject(true, "checking");
  try {
    plans = await runProjectPreview(project, keys);
    if (plans === null) {
      feedback(txt("已取消预览，未创建副本", "Preview cancelled. No copies created."));
      return;
    }
    // Never let an incomplete or duplicated reply become a new selection.
    const remaining = new Set(keys);
    if (!Array.isArray(plans) || plans.length !== keys.length ||
        plans.some(p => !remaining.delete(p?.key))) {
      projectError(txt(
        "预览与勾选的会话不一致。请重新检查，未创建副本。",
        "The preview does not match the selection. Check again. No copies were created.",
      ));
      return;
    }
    if (!retry?.current) {
      const { groups, incomplete, current } = await pendingCopies.read(project, keys);
      // The result sheet may be the only surviving record after a failed save.
      if (retry) groups.set(null, retry);
      retry = { ...pendingFilters(groups), incomplete, current };
    }
    if (!retry.current()) return projectError(pendingChanged());
  } catch (e) {
    projectError(e);
    return;
  } finally {
    lockProject(false);
    if (plans === null) $("move-project").focus({ preventScroll: true });
  }
  const targets = Array.from(new Set(plans.flatMap((p) => p.targets)))
    .filter((to) => !retry?.to || retry.to === to);
  const issue = (item, to) =>
    item.duplicates[to]
      ? txt("同一来源版本，已选用 ", "Same version, using ") +
        names[byKey.get(item.duplicates[to]).app]
      : byKey.get(item.key).app === to
        ? t("sameAgent")
        : labels[item.issue]
          ? t(item.issue)
          : item.issue || t("unavailable");
  const required = projectRequirements(plans, retry?.to);
  if (!targets.length) {
    if (required.length) {
      projectError(projectHelp(required));
      return;
    }
    projectError(
      [t("noneReady"), ...new Set(plans.map((p) => issue(p, null)))].join(" "),
    );
    return;
  }
  $("confirm-title").textContent = t("confirm");
  $("description").textContent =
    basename(project) + " · " + sessionCount(rows.length) +
    (batchFilters.outside() ? " · " + $("outside-selection").textContent : "");
  $("description").title = project;
  projectScanIssues(state.filter);
  const excluded = $("excluded");
  const selected = new Set();
  const imageChoices = new Map();
  const eligible = (to) =>
    plans.filter((p) => p.targets.includes(to) && selected.has(p.key));
  const initial = plans;
  let repeatsReview;
  let hiding = retry?.hiding || false;
  const edits = imageEdits((to) => choose(to, true));
  const changed = new Map();
  if (retry) {
    for (const p of plans) {
      const old = retry.images.get(p.key);
      if (retry.incomplete) changed.set(p.key, txt("需核对", "Check first"));
      if (!old) continue;
      // An image number is only meaningful in the exact reviewed source.
      if (old.version !== p.version) changed.set(p.key, txt("已变化", "Changed"));
      else for (const number of old.numbers) edits.toggle(p.key, number);
    }
    if (retry.images.size) $("description").textContent += txt(
      " · 待处理 " + retry.images.size + " 条", " · " + retry.images.size + " pending",
    );
    if (retry.incomplete) $("description").textContent += txt(
      "。无法读取原有图片选择，请检查图片并逐条勾选。",
      ". Saved exclusions could not be read. Review images and select each chat individually.",
    );
    else if (changed.size) $("description").textContent += txt(
      "。部分会话已变化，已取消勾选，请重新检查图片。",
      ". Changed chats were deselected. Review their images again.",
    );
  }
  async function choose(to, editing = false) {
    const modal = $("confirm");
    const task = Symbol();
    modal.copyRequest = task;
    const previousSelection = new Set(selected);
    const prior = new Map(plans.map((p) => [p.key, p]));
    const revised = [];
    const records = $("copy-records");
    records.replaceChildren();
    records.hidden = true;
    $("write").disabled = true;
    $("excluded").hidden = true;
    const option = () => privacyOption(true, hiding, (on) => {
      if (!modal.open || modal.copyRequest !== task) return;
      hiding = on;
      choose(to, true);
    });
    for (const p of initial) {
      const hideSensitive = !!(hiding && p.privacy?.records);
      const excludedImages = hideSensitive ? [] : edits.numbers(p.key);
      if (!to || (!hideSensitive && !excludedImages.length) || !p.targets.includes(to) || p.duplicates[to]) {
        revised.push(p);
        continue;
      }
      $("losses").hidden = false;
      $("losses").textContent = txt("正在核对…", "Checking…");
      try {
        const review = await invoke("copy_review", {
          key: p.key, version: p.version, to, excludedImages, hideSensitive,
        });
        if (!modal.open || modal.copyRequest !== task) return;
        verifyFilter(review, hideSensitive, excludedImages);
        const old = review.previous;
        revised.push({
          ...p,
          filterToken: review.token,
          filterReview: review,
          improvements: {},
          misplaced: old?.folder_issue ? { [to]: old.folder_issue } : {},
          hideSensitive,
          count: review.count ?? p.count,
          preservation: { ...p.preservation, [to]: review.preservation },
          copies: old ? { [to]: old.id } : {},
          originals: review.original ? { [to]: review.original.id } : {},
          listed: { [to]: (old || review.original)?.status !== "not_listed" },
        });
      } catch (error) {
        if (modal.open && modal.copyRequest === task) {
          $("write").textContent = t("write");
          $("losses").textContent = copyReviewError(error);
          if (hiding) {
            records.hidden = false;
            records.append(option());
          }
          if (!hideSensitive) addImageReview($("losses"), [p], to, {edits});
        }
        return;
      }
    }
    plans = revised;
    repeatsReview = projectRepeatReview(project, to, task, imageChoices);
    selected.clear();
    imageChoices.clear();
    const options = plans.filter(
      (p) => p.targets.includes(to) && !p.duplicates[to],
    );
    const original = options.filter((p) => Object.hasOwn(p.originals, to));
    const previous = options.filter((p) => p.copies[to]);
    const fresh = options.filter(
      (p) => !p.copies[to] && !Object.hasOwn(p.originals, to),
    );
    const flagged = options.filter((p) => p.privacy?.records);
    if (editing) {
      for (const p of options) {
        if (!previousSelection.has(p.key)) continue;
        // A different review may require fresh approval for a repeat,
        // a return to the original, or a credential-bearing transcript.
        if (prior.get(p.key)?.filterToken !== p.filterToken &&
            (p.copies[to] || Object.hasOwn(p.originals, to) || p.privacy?.records)) continue;
        selected.add(p.key);
      }
    } else {
      for (const p of fresh) if (!p.privacy?.records && !changed.has(p.key)) selected.add(p.key);
    }
    const hasImages = options.some((p) => {
      const report = p.preservation?.[to];
      return report?.images || report?.omitted_images || report?.excluded_images;
    });
    records.hidden = !previous.length && !original.length && !flagged.length && !hasImages && !changed.size;
    if (!records.hidden) {
      if (flagged.length) records.append(option());
      const groups = [];
      const eligible = previous.filter((p) => !p.privacy?.records && !changed.has(p.key));
      function offerSelection(rows, label, className, selector) {
        if (!rows.length) return;
        records.append(action(label, className, () => {
          selected.clear();
          for (const p of rows) selected.add(p.key);
          for (const sync of groups) sync();
          update(to);
          const first = records.querySelector(selector);
          if (first) {
            first.closest("details").open = true;
            first.scrollIntoView({ block: "nearest" });
          }
        }));
      }
      const misplaced = eligible.filter((p) => p.misplaced?.[to] === "recreate");
      offerSelection(
        misplaced,
        txt("仅选目录不符的 " + misplaced.length + " 条", "Select only misplaced copies (" + misplaced.length + ")"),
        "select-misplaced",
        '.copy-record[data-folder="recreate"]:has(input:checked)',
      );
      const better = eligible.filter((p) => p.improvements?.[to]?.gain);
      offerSelection(
        better,
        txt("仅选可多保留内容的 " + better.length + " 条", "Select only improved copies (" + better.length + ")"),
        "select-improved",
        ".copy-record:has(input:checked) + .copy-gain",
      );
      // Keep flagged sessions outside every ordinary Select all control.
      for (const sensitive of [false, true]) {
        for (const [rows, repeat, returning] of [
          [fresh, false, false],
          [previous, true, false],
          [original, true, true],
        ]) {
          const items = rows.filter(
            (p) => Boolean(p.privacy?.records) === sensitive,
          );
          if (!items.length) continue;
          records.append(
            copySelectionGroup({
              groups,
              items,
              repeat,
              returning,
              sensitive,
              changed,
              to,
              project,
              byKey,
              selected,
              imageChoices,
              edits,
              onChange: () => update(to),
            }),
          );
        }
      }
    }
    update(to);
  }
  function update(to) {
    const ready = eligible(to);
    $("write").disabled = !ready.length;
    const dropped = to ? plans.filter((p) => !p.targets.includes(to) || p.duplicates[to]) : [];
    const count = ready.reduce((sum, p) => sum + p.count, 0);
    $("write").textContent = !to
      ? t("write")
      : !ready.length
        ? txt("未选择会话", "No sessions selected")
        : zh
          ? `创建 ${ready.length} 份副本`
          : ready.length === 1
            ? "Create 1 copy"
            : `Create ${ready.length} copies`;
    excluded.hidden = !to || !dropped.length;
    excluded.open = false;
    excluded.querySelector("summary").textContent =
      t("omitted") + " · " + sessionCount(dropped.length);
    excluded.querySelector("div").replaceChildren(
      ...dropped.map((item) => {
        const r = byKey.get(item.key);
        return el(
          "p",
          "",
          names[r.app] +
            " · " +
            copyItemTitle(r, item) +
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
    const sensitiveCount = ready.filter((p) => p.privacy?.records && !p.hideSensitive).length;
    const warning = cache
      ? zh
        ? "部分来源为本地缓存，历史可能不完整。"
        : "Some local histories may be incomplete."
      : "";
    $("losses").hidden = !!to && !ready.length;
    $("losses").textContent = to
      ? [
          messageCount(count),
          transferSummary(ready, to),
          skips({ key: "", chat: { skipped } }),
          warning,
          sensitiveCount
            ? txt(
                "将原样复制 " + sensitiveCount + " 条可能含凭据的会话",
                "Including " +
                  sensitiveCount +
                  " potentially sensitive chats unchanged",
              )
            : "",
        ]
          .filter(Boolean)
          .join("\n")
      : t("copies");
    if (to) {
      addToolReview($("losses"), ready, to);
      addImageReview($("losses"), ready.filter((p) => !p.hideSensitive), to, {batch: imageChoices, edits});
      repeatsReview.check(ready);
    }
  }
  destinationPicker(targets, required, choose, async (to, route) => {
    if (!retry.current()) return projectError(pendingChanged());
    const ready = eligible(to);
    const items = ready.map((p) => ({
      key: p.key,
      version: repeatsReview.version(p),
    }));
    if (items.some((item) => !item.version))
      return projectError(copyReviewError("Copy preview expired"));
    const excludedImages = Object.fromEntries(ready.filter((p) => p.filterToken && !p.hideSensitive)
      .map((p) => [p.key, edits.numbers(p.key)]));
    const selectedPlans = new Map(ready.map((p) => [p.key, p]));
    const repeats = Object.fromEntries(
      ready
        .filter((p) => p.copies[to] || Object.hasOwn(p.originals, to))
        .map((p) => [p.key, p.copies[to] || "@origin"]),
    );
    if (!items.length) return;
    lockProject(true, "writing");
    try {
      const results = await runProjectCopy({
        ...codexChoice(route),
        project,
        to,
        items,
        repeats,
        excludedImages,
        hideSensitive: ready.filter((p) => p.hideSensitive).map((p) => p.key),
      });
      const successful = results.filter((r) => r.receipt);
      const errors = results.filter((r) => r.error);
      const pending = results.filter((r) => r.not_started);
      const retryKeys = new Set([...errors, ...pending].map((r) => r.key));
      const images = new Map();
      for (const key of retryKeys) images.set(key, {
        version: selectedPlans.get(key).version,
        numbers: edits.numbers(key),
        hiding,
      });
      // A storage failure must never replace the native result report.
      const saved = await pendingCopies.record(project, to, results, images, retry.current).catch(() => false);
      refreshPendingList();
      const dropped = plans.length - successful.length - retryKeys.size;
      batchFilters.reviewKeys(retryKeys);
      $("report-title").textContent = pending.length
        ? txt("复制已停止", "Copying stopped") : t("projectResult");
      $("report-info").textContent = [
        names[to],
        route?.profile ? route.profile + ".config.toml · " + route.provider : "",
        t("created") + " " + successful.length,
        dropped ? t("omitted") + " " + dropped : "",
        errors.length ? t("failed") + " " + errors.length : "",
        pending.length ? txt("未开始 ", "Not started ") + pending.length : "",
      ].filter(Boolean).join(" · ");
      $("retry-project").hidden = !retryKeys.size;
      $("retry-note").hidden = !retryKeys.size && saved;
      $("retry-project").textContent = txt(
        "重新核对 " + retryKeys.size + " 条",
        "Review remaining (" + retryKeys.size + ")",
      );
      $("retry-project").className = successful.length === 1 ? "secondary" : "primary";
      $("retry-note").textContent = saved ? txt(
        "待处理项已保存在本机，稍后可在项目的「批量复制」中重新核对。",
        "Saved locally. Review pending sessions later in this project’s batch view.",
      ) : txt(
        "未能保存待处理记录。请在关闭前核对结果和图片选择。",
        "Could not save pending changes. Check results and image choices before closing.",
      );
      const report = $("report");
      bindCopyChecks($("verify-report"), successful.map((r) => ({
        key: r.receipt.app + ":" + r.receipt.id,
        app: r.receipt.app,
        title: copyItemTitle(byKey.get(r.key), selectedPlans.get(r.key)),
      })));
      codexBatchButton(
        $("check-copies"),
        successful
          .filter((r) => r.receipt.app === "codex")
          .map((r) => ({
            key: "codex:" + r.receipt.id,
            title: copyItemTitle(byKey.get(r.key), selectedPlans.get(r.key)),
          })),
        project,
      );
      let destination;
      $("report-rows").replaceChildren(
        ...results.map((r) => {
          const line = el("div", r.not_started ? "result-row pending" : "result-row");
          const row = byKey.get(r.key);
          line.append(
            el("strong", "", copyItemTitle(row, selectedPlans.get(r.key))),
            r.error
              ? el("code", "", copyReviewError(r.error))
              : el(
                  "span",
                  "",
                  r.not_started
                    ? txt("未开始", "Not started")
                    : r.previous
                      ? txt("已有复制记录", "Previous copy")
                      : messageCount(r.receipt.count),
                ),
          );
          if (r.receipt && successful.length > 1) {
            const open = action(t("open"), "", () => {
              destination = r.receipt;
              report.close("view");
            });
            open.setAttribute(
              "aria-label",
              t("open") + " · " + copyItemTitle(row, selectedPlans.get(r.key)),
            );
            line.append(open);
          }
          return line;
        }),
      );
      $("view-copies").hidden = successful.length !== 1;
      $("view-copies").textContent = t("open");
      report.returnValue = "";
      report.onclose = async () => {
        const view = report.returnValue === "view";
        if (view) {
          await viewCopy(destination || successful[0].receipt);
        } else {
          const retrying = report.returnValue === "retry";
          const nextScan = state.scan + 1;
          await scan();
          if (state.scan !== nextScan || !batchMode || activeProject !== project) return;
          batchFilters.reviewKeys(projectRows.filter((r) => retryKeys.has(r.key)).map((r) => r.key));
          if (!retrying || state.busy || toolPage || document.querySelector("dialog[open]")) return;
          if (checkedKeys.size !== retryKeys.size)
            return feedback(txt("部分会话已不在列表中，请检查选择。", "Some sessions are no longer listed. Check your selection."));
          await reviewProject({images, hiding});
        }
      };
      report.showModal();
    } catch (e) {
      projectError(copyReviewError(e));
    } finally {
      lockProject(false);
    }
  });
}

// Keep new and repeated copies independent. Only an explicit selection
// authorizes replacing the last receipt for an existing version.
function copySelectionGroup({
  groups,
  items,
  repeat,
  returning,
  sensitive,
  changed,
  to,
  project,
  byKey,
  selected,
  imageChoices,
  edits,
  onChange,
}) {
  const detail = el(
    "details",
    returning ? "origin-group" : repeat ? "repeat-group" : "fresh-group",
  );
  const summary = el("summary");
  const listed = (p) => p.listed[to] === true;
  const missing = repeat ? items.filter((p) => !listed(p)).length : 0;
  if (missing) items.sort((a, b) => Number(listed(a)) - Number(listed(b)));
  if (sensitive) detail.classList.add("sensitive-group");
  detail.open = sensitive
    ? items.length <= 3
    : repeat
      ? missing > 0 || items.length <= 3
      : items.length === 1;
  detail.append(summary);
  const boxes = new Map();
  groups.push(() => {
    for (const [key, input] of boxes) input.checked = selected.has(key);
    sync();
  });
  const all = tick(
    repeat ? txt("全部再复制", "Copy all again") : txt("全选", "Select all"),
    !repeat,
    (on) => {
      for (const [key, input] of boxes) {
        input.checked = on;
        toggle(key, on);
      }
      sync();
      onChange();
    },
  );
  all.classList.add(repeat ? "repeat-all" : "fresh-all");
  if (items.length > 1 && !sensitive && !items.some((p) => changed.has(p.key))) detail.append(all);
  function toggle(key, on) {
    if (on) selected.add(key);
    else selected.delete(key);
  }
  function sync() {
    const n = items.filter((p) => selected.has(p.key)).length;
    const master = all.querySelector("input");
    master.checked = n === items.length;
    master.indeterminate = n > 0 && !master.checked;
    const label = returning
      ? txt("来自 " + names[to] + " 的副本", "Copies from " + names[to])
      : repeat
        ? txt("再复制", "Copy again")
        : txt("首次复制", "First copy");
    summary.textContent =
      (sensitive ? txt("可能含凭据 · ", "Possible credentials · ") : "") +
      label +
      " · " +
      n +
      " / " +
      items.length +
      (missing ? " · " + missing + txt(" 条未列出", " not listed") : "");
  }
  for (const p of items) {
    const row = byKey.get(p.key);
    const line = el("div", repeat ? "copy-record" : "fresh-record");
    const name = el("span", "", copyItemTitle(row, p));
    name.title = names[row.app] + " · " + name.textContent + " · " + row.key;
    if (changed.has(p.key)) {
      detail.open = true;
      name.prepend(el("strong", "source-changed", changed.get(p.key)));
    }
    const gain = p.improvements?.[to]?.gain;
    const label = tick(name, selected.has(p.key), (on) => {
      toggle(p.key, on);
      sync();
      onChange();
    });
    const input = label.querySelector("input");
    input.setAttribute(
      "aria-label",
      (repeat ? txt("再复制", "Copy again") : t("include")) +
        " · " +
        name.title + (gain ? " · " + copyGainText(gain) : ""),
    );
    input.after(icon(row.app));
    boxes.set(p.key, input);
    line.append(label);
    imageChoices.set(p.key, { title: name.textContent, input });
    if (!p.hideSensitive) addImageReview(line, [p], to, {batch: imageChoices, edits});
    if (sensitive) {
      const inspect = action(txt("查看原文", "Inspect"), "inspect-hit", () =>
        showCopyRecord(row, p, p.privacy.hits[0].index),
      );
      inspect.title = credentialCount(p.privacy.records);
      line.append(inspect);
    }
    detail.append(line);
    if (gain) {
      detail.open = true;
      detail.append(el("div", "copy-gain", copyGainText(gain)));
    }
    if (!repeat) continue;
    const folderIssue = p.misplaced?.[to];
    if (folderIssue) {
      line.dataset.folder = folderIssue;
      const warning = folderIssue === "changed"
        ? txt("目录不符，副本有变化", "Wrong folder, copy changed")
        : txt("目录不符", "Wrong folder");
      line.append(el("small", "folder-label", warning));
      input.setAttribute("aria-label", input.getAttribute("aria-label") + " · " + warning);
    }
    const id = returning ? p.originals[to] : p.copies[to];
    if (listed(p)) {
      const archived = metadata.get(to + ":" + id)?.archived;
      const open = action(
        archived
          ? txt("查看归档", "View archived")
          : returning
            ? txt("查看原会话", "View original")
            : t("open"),
        "",
        () => {
          $("confirm").close("cancel");
          viewCopy({ app: to, id, project });
        },
      );
      open.title = names[to] + " · " + id;
      open.setAttribute(
        "aria-label",
        open.textContent + " · " + name.textContent,
      );
      line.append(open);
    } else {
      const note = el("small", "", txt("未列出", "Not listed"));
      note.title = id ? names[to] + " · " + id : names[to];
      line.append(note);
    }
  }
  if (sensitive)
    detail.append(
      el(
        "p",
        "",
        items[0].hideSensitive ? txt(
          "逐条勾选后，命中记录及关联工具将替换为占位符。检查可能漏报。",
          "Select chats individually. Matches and linked tools become placeholders. Checks can miss secrets.",
        ) : txt(
          "逐条勾选后将按原文复制，包含疑似凭据。",
          "Selected chats will include any credentials in the original text.",
        ),
      ),
    );
  if (repeat)
    detail.append(
      el(
        "p",
        "",
        missing
          ? txt(
              "请先在目标端核对未列出的会话。勾选后会新建副本。",
              "Check unlisted chats in the destination before copying again.",
            )
          : returning
            ? txt(
                "副本没有变化。勾选后会在 " + names[to] + " 另建会话。",
                "These copies are unchanged. Check a row to create a separate session in the original project.",
              )
            : txt(
                "勾选要再复制的会话，原副本会保留。",
                "Check sessions to copy again. Existing copies stay intact.",
              ),
      ),
    );
  sync();
  return detail;
}
