"use strict";

// The footer count includes archived and unavailable sources. Resolve paths
// against the complete catalog only when the user opens the list.
function refreshPendingList() {
  const lists = pendingCopies.inventory();
  const button = $("pending-list");
  button.hidden = !lists.length;
  if (!lists.length) return;
  const count = lists.reduce((n, data) => n + (data.entries?.size || 0), 0);
  const issue = lists.some((data) => data.damaged || data.volatile);
  const label = txt("待处理", "Pending") + (count ? " " + count : "") + (issue ? " !" : "");
  button.replaceChildren(icon("batch"), label);
  button.title = txt("所有项目的待处理复制", "Pending copies across all projects");
  button.setAttribute("aria-label", button.title + " · " + label);
}

function confirmPendingClear(title, to, total, clear) {
  const x = sheet(txt("清除待处理记录？", "Clear pending copies?"));
  if (to) x.body.append(badge(to));
  x.body.append(
    el("span", "desk-path", title),
    el(
      "p",
      "",
      to
        ? txt(
            "清除该目标下的 " +
              total +
              " 条待处理记录和图片选择，包括当前列表外的记录。原会话和副本都会保留。",
            "Clear all " +
              total +
              " pending entries and image choices for this destination, including hidden entries. Sessions and copies are kept.",
          )
        : txt(
            "这份记录无法读取。清除后，所有目标的待处理记录和图片选择都会丢失。原会话和副本都会保留。",
            "This list could not be read. Clearing it removes pending entries and image choices for all destinations. Sessions and copies are kept.",
          ),
    ),
  );
  x.actions(txt("清除记录", "Clear entries"), async () => {
    const saved = await clear();
    refreshPendingList();
    if (batchMode) await showPendingCopies(activeProject, projectRows);
    if (!saved) {
      x.error.textContent = txt(
        "无法清除，记录可能已变化。请刷新后重试。",
        "Unable to clear. The list may have changed. Refresh and try again.",
      );
      return;
    }
    x.close();
  });
}

async function showPendingList() {
  if (state.busy || toolPage || $("reload").disabled) return;
  closeMenu();
  const x = sheet(txt("待处理的复制", "Pending copies"));
  x.d.classList.add("pending-overview");
  const catalog = state.catalog;
  const stale = () => catalog !== state.catalog || state.busy || $("reload").disabled;
  const warning = () => {
    x.error.textContent = txt(
      "列表已变化，请重新打开。",
      "The list has changed. Reopen it to refresh.",
    );
  };
  async function reviewScope(project, to, group, keys, archived) {
    // A second window or scan can change a list while it is open.
    const latest = (await pendingCopies.read(project, keys)).groups.get(to);
    if (!x.d.open) return;
    if (
      stale() ||
      latest?.images.size !== keys.length ||
      keys.some(
        (key) =>
          (metadata.get(key)?.archived === true) !== archived ||
          JSON.stringify(latest.images.get(key)) !== JSON.stringify(group.images.get(key)),
      )
    )
      return warning();
    x.close();
    if (archived && !state.archived) rememberLibraryScope();
    state.archived = archived;
    state.filter = "all";
    state.folder = { path: project, workspace: false };
    $("search").value = "";
    refreshLibrary();
    activeProject = project;
    batchMode = true;
    renderList(null);
    checkedKeys = new Set(keys);
    syncSelection();
    $("project-items").querySelector("input:checked")?.scrollIntoView({ block: "nearest" });
    await reviewProject({ ...latest, to });
  }
  async function draw() {
    const lists = pendingCopies.inventory();
    if (!lists.length) {
      x.close();
      return;
    }
    x.body.replaceChildren(el("p", "", txt("正在核对…", "Checking…")));
    let found;
    try {
      found = await pendingCopies.locate(catalog, lists);
    } catch {
      x.body.replaceChildren(el("p", "", t("localError")));
      return;
    }
    if (!x.d.open) return;
    x.body.replaceChildren();
    if (stale()) return warning();
    found.sort(
      (a, b) =>
        Number(!a.project) - Number(!b.project) || (a.project || "").localeCompare(b.project || ""),
    );
    for (const { data, project, groups } of found) {
      const section = el("section", "pending-folder");
      const title =
        project || txt("未找到项目", "Project not found") + " · " + data.storageKey.slice(-8);
      const head = el("h3");
      head.append(icon("folder"), el("span", "", project ? basename(project) : title));
      section.append(head);
      if (project) section.append(el("div", "pending-path", project));
      if (data.volatile)
        section.append(el("p", "", txt("仅本次运行可用", "Available until you quit")));
      function clearButton(to, total) {
        const clear = action(txt("清除", "Clear"), "clear-pending", () => {
          confirmPendingClear(title, to, total, async () => {
            const saved = data.volatile
              ? await pendingCopies.forget(project, to)
              : pendingCopies.discardStored(data, to);
            if (saved && x.d.open) await draw();
            return saved;
          });
        });
        clear.setAttribute(
          "aria-label",
          [clear.textContent, names[to], title].filter(Boolean).join(" · "),
        );
        clear.setAttribute("aria-haspopup", "dialog");
        return clear;
      }
      if (data.damaged) {
        const line = el("div", "pending-route");
        line.append(el("span", "", txt("记录无法读取", "Unreadable list")), clearButton());
        section.append(line);
      }
      for (const [to, group] of groups) {
        const line = el("div", "pending-route");
        line.append(badge(to));
        for (const archived of [false, true]) {
          const keys = [...group.images.keys()].filter(
            (key) => (metadata.get(key)?.archived === true) === archived,
          );
          if (!keys.length) continue;
          const label = archived ? txt("核对归档", "Review archived") : txt("重新核对", "Review");
          const review = action(
            label + " · " + keys.length,
            archived ? "review-archived" : "review-active",
            () =>
              x.run(async () => {
                try {
                  await reviewScope(project, to, group, keys, archived);
                } catch {
                  x.error.textContent = t("localError");
                }
              }),
          );
          review.setAttribute("aria-label", [review.textContent, names[to], title].join(" · "));
          review.setAttribute("aria-haspopup", "dialog");
          line.append(review);
        }
        const missing = group.total - group.images.size;
        if (missing)
          line.append(
            el("span", "pending-missing", txt("未找到 " + missing + " 条", missing + " missing")),
          );
        line.append(clearButton(to, group.total));
        section.append(line);
      }
      x.body.append(section);
    }
    x.body.querySelector(".review-active, .review-archived")?.focus({ preventScroll: true });
  }
  await draw();
}
