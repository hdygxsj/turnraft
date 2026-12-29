"use strict";

const managementLabels = {
  moreActions: ["更多操作", "More actions"],
  renameSession: ["重命名会话", "Rename session"],
  resetName: ["恢复原标题", "Reset title"],
  nameHint: ["仅在 Turnraft 中显示，原会话不变。", "Only the title in Turnraft changes."],
  pinItem: ["置顶", "Pin"],
  unpinItem: ["取消置顶", "Unpin"],
  archiveItem: ["归档", "Archive"],
  restoreItem: ["取消归档", "Unarchive"],
  archiveSelected: ["归档所选", "Archive selected"],
  restoreSelected: ["取消归档", "Unarchive"],
  archives: ["已归档", "Archived"],
  backToList: ["返回列表", "Back to list"],
  emptyArchive: ["没有已归档的会话", "No archived sessions"],
  allArchived: ["全部会话已归档", "All sessions are archived"],
  verifyCopies: ["核对副本", "Verify copies"],
  copyPath: ["复制项目路径", "Copy project path"],
  copyId: ["复制会话 ID", "Copy session ID"],
  localError: ["无法保存本地整理记录", "Could not save local library changes"],
  localArchive: ["已在 Turnraft 中归档", "Archived in Turnraft"],
  localRestore: ["已恢复到会话列表", "Restored to the session list"],
};

const libraryKey = "turnraft.library.v1";
let metadata = new Map();
let statusTimer;
let previousScope;
let libraryReadable = true;

function feedback(message) {
  clearTimeout(statusTimer);
  $("item-status").textContent = message;
  statusTimer = setTimeout(() => ($("item-status").textContent = ""), 2200);
}

function rememberLibraryScope() {
  previousScope = {
    filter: state.filter, folder: state.folder, query: $("search").value,
    key: state.key, scroll: $("list").scrollTop,
  };
}
function refreshLibrary(validateScope = true) {
  refreshPendingList();
  const { rows, archiveCount } = sessionFilters.library(state.catalog, metadata, state.archived);
  state.rows = rows;
  const toggle = $("archives");
  toggle.setAttribute("aria-pressed", String(state.archived));
  toggle.replaceChildren(
    icon(state.archived ? "back" : "archive"),
    state.archived ? t("backToList") : t("archives") + (archiveCount ? " " + archiveCount : ""),
  );
  if (!validateScope) return;
  if (state.filter !== "all" && !rows.some((r) => r.app === state.filter)) {
    batchMode = false;
    state.filter = "all";
  }
  const scope = sessionFilters.scoped(rows, state.filter);
  if (state.folder && !scope.some((r) => sessionFilters.matches(r.project, state.folder)))
    state.folder = null;
  renderFilters();
}

function manageItems(keys, field, value) {
  if (state.busy) return;
  if (!libraryReadable) return feedback(t("localError"));
  const next = sessionFilters.update(metadata, keys, field, value);
  try {
    localStorage.setItem(libraryKey, JSON.stringify([...next]));
  } catch {
    feedback(t("localError"));
    return;
  }
  metadata = next;
  if (field === "archived") {
    feedback(t(value ? "localArchive" : "localRestore") + " · " + keys.length);
    // Never reselect the remainder after archiving an explicit batch.
    batchMode = false;
    selectionScope = null;
  }
  refreshLibrary(false);
  renderList();
}

function renameSession(row) {
  const dialog = $("name-dialog"), input = $("item-name");
  input.value = row.title;
  input.placeholder = row.originalTitle || t("untitled");
  $("reset-name").hidden = !metadata.get(row.key)?.title;
  $("reset-name").onclick = () => {
    dialog.close();
    manageItems([row.key], "title", "");
  };
  $("name-form").onsubmit = (e) => {
    e.preventDefault();
    dialog.close();
    const title = input.value.trim();
    manageItems([row.key], "title", title === row.originalTitle ? "" : title);
  };
  dialog.showModal();
  input.select();
}

async function copyValue(value, onCopied = () => feedback(t("copied"))) {
  try {
    await navigator.clipboard.writeText(value);
    onCopied();
  } catch {
    const dialog = $("manual-copy"), input = dialog.querySelector("input");
    input.value = value;
    dialog.showModal();
    input.select();
  }
}

async function copySession(row) {
  if (state.key !== row.key || !state.plan) await openSession(row);
  const plan = state.plan;
  if (toolPage || state.busy || !plan || plan.key !== row.key) return;
  if (plan.targets.length) review(row, plan);
  else feedback(projectHelp(projectRequirements([plan])) || t(plan.blocked || "unavailable"));
}

let menuTrigger;
function dismissItemMenu(restore = false) {
  if (!menuTrigger) return;
  const trigger = menuTrigger;
  menuTrigger = null;
  trigger.setAttribute("aria-expanded", "false");
  const popup = $("item-menu");
  popup.hidden = true;
  popup.replaceChildren();
  if (restore) trigger.focus({ preventScroll: true });
}

function itemActions(button, row, batch) {
  const path = row ? row.project : button.dataset.path;
  const key = row ? row.key : "folder:" + path;
  const pinned = metadata.get(key)?.pinned === true;
  const wrapper = el("div", "tree-heading");
  const trigger = el("button", "item-trigger");
  trigger.append(icon("dots"));
  trigger.title = t("moreActions");
  trigger.setAttribute("aria-label", t("moreActions") + " · " +
    (row ? row.title || t("untitled") : basename(path)));
  trigger.setAttribute("aria-haspopup", "menu");
  trigger.setAttribute("aria-expanded", "false");
  wrapper.append(button, trigger);
  if (pinned) {
    const pin = icon("pin");
    pin.classList.add("pin-mark");
    button.lastElementChild.before(pin);
    button.title = t("pinItem") + " · " + button.title;
  }

  bindItemMenu(wrapper, trigger, (action, popup) => {
    if (row) {
      if (state.plan?.key !== row.key || state.plan.targets.length)
        action("copyTo", "duplicate", () => copySession(row));
      action("renameSession", "edit", () => renameSession(row));
      action("exportChat","unarchive",()=>exportDialog(row));
      if (canCheckCopy(row)) action("verifyCopies", "batch", () => verifyCopies([row]));
      if (row.app === "codex") action("checkCodex", "refresh", () => checkCodexList(row.key, row.project));
      if(["claude","codex","qoder-cli","opencode"].includes(row.app))action("resumeChat","enable",()=>launchChat(row));
    } else {action("batch","batch",batch);if(path){action("newTeam","teams",()=>teamForProject(path));action("environment","skills",()=>environment(path));}}
    action(pinned ? "unpinItem" : "pinItem", "pin", () => manageItems([key], "pinned", !pinned));
    popup.append(el("hr"));
    if (row) action("copyId", "identifier", () => copyValue(row.key.slice(row.key.indexOf(":") + 1)));
    if (path) action("copyPath", "folder", () => copyValue(path));
    if (row) {
      popup.append(el("hr"));
      action(state.archived ? "restoreItem" : "archiveItem",
        state.archived ? "unarchive" : "archive",
        () => manageItems([key], "archived", !state.archived));
    }
  });
  return wrapper;
}

function bindItemMenu(wrapper, trigger, populate) {
  function show(x, y) {
    if (state.busy) return;
    closeMenu();
    dismissItemMenu();
    const popup = $("item-menu");
    menuTrigger = trigger;
    trigger.setAttribute("aria-expanded", "true");
    popup.setAttribute("aria-label", trigger.getAttribute("aria-label"));
    function action(label, symbol, run) {
      const item = el("button");
      item.setAttribute("role", "menuitem");
      item.tabIndex = -1;
      item.append(icon(symbol), t(label));
      item.onclick = () => {
        dismissItemMenu(true);
        if (!state.busy) run();
      };
      popup.append(item);
    }
    populate(action, popup);
    const anchor = trigger.getBoundingClientRect();
    popup.hidden = false;
    popup.style.left = Math.max(6, Math.min(x ?? anchor.left, innerWidth - popup.offsetWidth - 6)) + "px";
    popup.style.top = Math.max(6, Math.min(y ?? anchor.bottom, innerHeight - popup.offsetHeight - 6)) + "px";
    popup.firstElementChild.focus({ preventScroll: true });
  }
  trigger.onclick = () => menuTrigger === trigger ? dismissItemMenu(true) : show();
  wrapper.oncontextmenu = (event) => {
    event.preventDefault();
    if (event.clientX || event.clientY) show(event.clientX, event.clientY);
    else show();
  };
  wrapper.onkeydown = (event) => {
    if (event.key === "ContextMenu" || (event.key === "F10" && event.shiftKey)) {
      event.preventDefault();
      show();
    }
  };
}

function initManagement() {
  try {
    const stored = new Map(JSON.parse(localStorage.getItem(libraryKey) || "[]"));
    for (const [key, item] of stored) {
      if (typeof key !== "string" || !item || typeof item !== "object" ||
          (item.title !== undefined && typeof item.title !== "string"))
        throw new Error("Invalid library entry");
    }
    metadata = stored;
  } catch {
    libraryReadable = false;
    feedback(t("localError"));
  }
  $("archives").onclick = () => {
    if (state.busy) return;
    if (!state.archived) rememberLibraryScope();
    state.archived = !state.archived;
    const previous = state.archived ? null : previousScope;
    state.filter = previous?.filter || "all";
    state.folder = previous?.folder || null;
    $("search").value = previous?.query || "";
    batchMode = false;
    selectionScope = null;
    refreshLibrary();
    renderList(previous?.key || null);
    $("list").scrollTop = previous?.scroll || 0;
  };
  $("cancel-name").onclick = () => $("name-dialog").close();
  const popup = $("item-menu");
  function outside(e) {
    if (menuTrigger && !popup.contains(e.target) && !menuTrigger.contains(e.target))
      dismissItemMenu();
  }
  document.addEventListener("pointerdown", outside);
  document.addEventListener("focusin", outside);
  window.addEventListener("resize", () => dismissItemMenu());
  window.addEventListener("blur", () => dismissItemMenu());
  $("workspace").addEventListener("scroll", () => dismissItemMenu());
  $("list").addEventListener("scroll", () => dismissItemMenu());
  popup.onkeydown = (e) => {
    const items = [...popup.querySelectorAll("button")];
    const index = items.indexOf(document.activeElement);
    if (e.key === "Escape" || e.key === "Tab") {
      if (e.key === "Escape") e.preventDefault();
      dismissItemMenu(true);
      return;
    }
    const next = {
      Home: 0, End: items.length - 1,
      ArrowDown: (index + 1) % items.length,
      ArrowUp: (index + items.length - 1) % items.length,
    }[e.key];
    if (next !== undefined) {
      e.preventDefault();
      items[next].focus();
    }
  };
}
