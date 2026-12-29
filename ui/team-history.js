"use strict";

// Native messages are positioned between Turnraft events. A report belongs
// inside its assignment, even when that pair straddles the page boundary.
function teamHistoryEntries(job) {
  const events = job.chat.events;
  const calls = new Map();
  const desktop = new Map();
  for (const msg of job.desktop?.messages || []) {
    if (msg.type !== "user" && msg.type !== "reply") continue;
    const pos = Math.min(msg.after, events.length);
    if (!desktop.has(pos)) desktop.set(pos, []);
    desktop.get(pos).push(msg);
  }
  const entries = [];
  for (let i = 0; i <= events.length; i++) {
    for (const msg of desktop.get(i) || []) entries.push({ event: msg, index: i, external: true });
    const event = events[i];
    if (
      !event ||
      event.type === "report" || event.type === "running" ||
      (event.type === "stopped" && events[i - 1]?.type === "delegate" &&
        (event.reason === "failed" || job.chat.parallel?.[events[i - 1].call]))
    )
      continue;
    const next = events[i + 1];
    const report =
      event.type === "delegate" &&
      next?.type === "report" &&
      next.call === event.call &&
      next.from === event.to
        ? next.text
        : null;
    const role = event.type === "delegate" &&
      (job.chat.assignment_scopes?.[event.call]?.role || job.chat.invites?.[event.call]?.role);
    const entry = { event, index: i, report, role };
    if (event.type === "user") calls.clear();
    if (event.type === "delegate") {
      const request = report && job.chat.help_requests?.[event.call];
      if (typeof request?.role === "string" && typeof request.task === "string")
        entry.help = { role: request.role, task: request.task, responses: [] };
      const source = calls.get(job.chat.help_for?.[event.call]);
      if (source?.entry.help && source.entry.event.to !== event.to) {
        source.entry.help.responses.push({index: entries.length, call: event.call, member: event.to});
        entry.requester = {index: source.index, call: source.entry.event.call, member: source.entry.event.to};
      }
      calls.set(event.call, {index:entries.length, entry});
    }
    entries.push(entry);
  }
  return entries;
}

// Search the displayed transcript only, independent of the current DOM page.
// One result per message, task or report. Offsets refer to the original text.
function teamHistoryHits(entries, term, scope) {
  const pattern = term && new RegExp(term.replace(/[.*+?^${}()|[\]\\]/g, "\\$&"), "iu");
  const hits = [];
  for (let i = entries.length - 1; i >= 0; i--) {
    const { event, external, report, role, help } = entries[i];
    const assignment = event.type === "delegate";
    if (scope === "external" && !external) continue;
    if (scope === "assignments" && !assignment) continue;
    if (scope === "help" && !help) continue;
    if (scope.startsWith("member:") && (!assignment || scope.slice(7) !== event.to)) continue;
    const fields = scope === "help" && !term ? [["helpTask", help.task]] : assignment
      ? [
          ["report", report],
          ["task", scope !== "help" && event.task],
          ["role", scope !== "help" && term && role],
          ["helpRole", term && help?.role],
          ["helpTask", term && help?.task],
        ]
      : [["text", event.text]];
    for (const [field, value] of fields) {
      if (!value) continue;
      const found = pattern && pattern.exec(value);
      if (term && !found) continue;
      hits.push({ index: i, field, value, offset: found?.index || 0, match: found?.[0] || "" });
    }
  }
  return hits;
}

function teamComposer(job) {
  const root = area().querySelector(".team-chat");
  const box = root?.querySelector(".team-input");
  return toolPage === "teams" &&
    teamPage.run === job.id &&
    root?.dataset.version === job.version &&
    box &&
    !box.readOnly
    ? box
    : null;
}

function teamQuoteText(draft, label, message) {
  const block = message
    .split(/\r\n?|\n/)
    .map((line) => "> " + line)
    .join("\n");
  const next = draft + (draft ? "\n\n" : "") + label + "\n" + block;
  return new TextEncoder().encode(next).length <= 32768 ? next : null;
}

function teamQuoteButton(job, member, call, text, {number, panel, help} = {}) {
  const warn = (msg) => {
    if (panel) panel.error.textContent = msg;
    else feedback(msg);
  };
  const caption = help ? txt("引用求助", "Quote request") : txt("引用到草稿", "Quote in draft");
  const add = action(caption, "team-path member-quote", () => {
    const box = teamComposer(job);
    if (!box)
      return warn(txt("主对话已更新，请重新打开。", "The lead chat changed. Reopen this view."));
    const selection = window.getSelection();
    const partial =
      selection &&
      !selection.isCollapsed &&
      text.contains(selection.anchorNode) &&
      text.contains(selection.focusNode);
    if (
      selection?.rangeCount &&
      !selection.isCollapsed &&
      !partial &&
      selection.getRangeAt(0).intersectsNode(text)
    )
      return warn(txt("请只选择一条回复内的文字。", "Select text within a single reply."));
    const message = partial ? selection.toString() : text.textContent;
    const label =
      instanceName(member) +
      txt(" · 指派 #", " · Assignment #") +
      call +
      (help ? txt(" · 求助", " · Help request") : number == null
        ? txt(" · 成员报告", " · Report")
        : txt(" · 后续回复 #", " · Follow-up #") + number) +
      (partial ? txt(" · 节选", " · Excerpt") : "");
    const next = teamQuoteText(box.value, label, message);
    if (next === null)
      return warn(
        txt(
          "加入后草稿超过 32 KiB，请选中较短的片段再引用。",
          "The draft would exceed 32 KiB. Select a shorter excerpt to quote.",
        ),
      );
    box.value = next;
    const auto = box.closest(".team-compose").querySelector("input[type=checkbox]");
    if (auto) auto.checked = false;
    box.dispatchEvent(new Event("input", { bubbles: true }));
    panel?.close();
    box.focus();
    box.setSelectionRange(next.length, next.length);
    box.scrollTop = box.scrollHeight;
    box.scrollIntoView({ block: "nearest" });
  });
  add.title = txt("可先选中需要引用的片段", "Select an excerpt to quote just that part");
  add.onmousedown = (e) => e.preventDefault();
  return add;
}

function teamFindScopes(entries) {
  const members = new Set(
    entries.filter(({ event }) => event.type === "delegate").map(({ event }) => event.to),
  );
  const choices = [["all", txt("全部内容", "All messages")]];
  if (members.size) choices.push(["assignments", txt("指派与报告", "Tasks and reports")]);
  if (entries.some(e => e.help)) choices.push(["help", txt("成员求助", "Help requests")]);
  if (entries.some((e) => e.external)) choices.push(["external", txt("来自 Codex", "From Codex")]);
  for (const member of members) choices.push(["member:" + member, instanceName(member)]);
  return choices;
}

function teamHistoryDialog(job, main, entries, navigate) {
  const panel = sheet(txt("查找协作记录", "Find in team chat"));
  panel.d.classList.add("team-find");
  const initial = main.teamSearch || {};
  const query = input(
    txt("搜索消息、职责、指派和报告", "Search messages, roles, tasks and reports"),
    initial.term,
  );
  query.maxLength = 512;
  let choices = teamFindScopes(entries);
  const scope = picker(choices, initial.scope, reset, { label: txt("查找范围", "Search scope") });
  const list = el("div", "team-find-list");
  const status = el("span", "desk-meta");
  status.setAttribute("role", "status");
  panel.bar.prepend(status);
  panel.body.append(group(query, scope), list);
  let hits, shown, timer;
  function jump(n) {
    if (!main.isConnected || teamPage.run !== job.id || toolPage !== "teams") {
      panel.error.textContent = txt(
        "协作记录已更新，请重新查找。",
        "The chat changed. Reopen search.",
      );
      return;
    }
    main.teamSearch = { term: query.value, scope: scope.value, shown, scroll: list.scrollTop };
    panel.close();
    navigate(hits[n]);
  }
  function append(limit) {
    const batch = document.createDocumentFragment();
    for (; shown < Math.min(limit, hits.length); shown++) {
      const n = shown;
      const { index, field, value, offset, match } = hits[n];
      const { event, external } = entries[index];
      const row = action("", "team-find-row", () => jump(n));
      const meta = el("span", "team-find-meta");
      if (field !== "text") {
        meta.append(
          instanceBadge(event.to),
          txt("指派 #", "Assignment #") + event.call,
          el("span", "", field === "role" ? txt("职责", "Role")
            : field === "helpRole" ? txt("需要的专长", "Requested role")
            : field === "helpTask" ? txt("求助", "Help request")
            : field === "task" ? txt("任务", "Task") : txt("报告", "Report")),
        );
      } else {
        if (event.type === "user") meta.append(icon("user"), txt("你", "You"));
        else meta.append(instanceBadge(job.team.lead));
        if (external) meta.append(txt("来自 Codex", "From Codex"));
      }
      const excerpt = el("span", "team-find-text");
      const start = Math.max(0, offset - 22),
        end = offset + match.length;
      if (start) excerpt.append("…");
      excerpt.append(value.slice(start, offset));
      if (match) excerpt.append(el("mark", "reader-match", match));
      excerpt.append(value.slice(end, end + 120));
      if (end + 120 < value.length) excerpt.append("…");
      row.append(meta, excerpt);
      batch.append(row);
    }
    if (shown < hits.length) {
      const more = action(txt("加载更多", "Load more"), "more-messages", () => {
        more.remove();
        const first = shown;
        append(first + 40);
        list.children[first].focus({ preventScroll: true });
      });
      batch.append(more);
    }
    list.append(batch);
  }
  function reset() {
    clearTimeout(timer);
    hits = teamHistoryHits(entries, query.value, scope.value);
    shown = 0;
    list.replaceChildren();
    append(40);
    if (!hits.length) {
      const empty = el("div", "team-find-empty");
      empty.append(icon("find"), txt("没有找到匹配的消息", "No matching messages"));
      const clear = action(txt("清除筛选", "Clear filters"), "team-path", () => {
        query.value = "";
        scope.setOptions(choices, "all");
        reset();
        query.focus();
      });
      empty.append(clear);
      list.append(empty);
    }
    list.scrollTop = 0;
    status.textContent = hits.length
      ? txt(hits.length + " 条记录", hits.length + (hits.length === 1 ? " entry" : " entries"))
      : txt("无匹配", "No matches");
  }
  query.oninput = (e) => {
    clearTimeout(timer);
    list.replaceChildren();
    status.textContent = "";
    if (!e.isComposing) timer = setTimeout(reset, 130);
  };
  query.oncompositionend = () => {
    clearTimeout(timer);
    timer = setTimeout(reset, 130);
  };
  query.onkeydown = (e) => {
    if (e.isComposing || !["Enter", "ArrowDown"].includes(e.key)) return;
    e.preventDefault();
    reset();
    if (!hits.length) return;
    if (e.key === "Enter") jump(0);
    else list.firstChild.focus();
  };
  function restore(count, scroll) {
    reset();
    if (count > shown) {
      list.querySelector(".more-messages")?.remove();
      append(count);
    }
    list.scrollTop = scroll || 0;
  }
  panel.d.updateSearch = (nextJob, nextMain, nextEntries, nextNavigate) => {
    if (nextJob.id !== job.id) return;
    const refocus = list.contains(document.activeElement);
    job = nextJob;
    main = nextMain;
    entries = nextEntries;
    navigate = nextNavigate;
    const fresh = teamFindScopes(entries);
    if (JSON.stringify(choices) !== JSON.stringify(fresh)) {
      choices = fresh;
      scope.setOptions(choices, scope.value);
    }
    panel.error.textContent = "";
    restore(shown, list.scrollTop);
    if (refocus) query.focus();
  };
  panel.d.addEventListener("close", () => clearTimeout(timer));
  restore(initial.shown, initial.scroll);
  query.focus();
  query.select();
}

function renderTeamHistory(host, main, job, previous, follow, renderEntry, controls, expanded) {
  const entries = teamHistoryEntries(job);
  const size = 80;
  const earlier = action(txt("加载更早消息", "Earlier messages"), "more-messages previous");
  const later = action(txt("加载后续消息", "Later messages"), "more-messages");
  earlier.append(icon("chevron"));
  later.append(icon("chevron"));
  const preserve = previous && (!follow || previous.dataset.paged);
  let end = Math.min(Number(previous?.dataset.end) || entries.length, entries.length);
  let start = preserve ? Math.min(Number(previous.dataset.start), end) : Math.max(0, end - size);
  if (previous?.dataset.paged) main.dataset.paged = "1";
  main.teamSearch = previous?.teamSearch;
  main.assignmentView = previous?.assignmentView;
  main.usageView = previous?.usageView;
  main.historyOrigin = previous?.historyOrigin;
  main.returnToChats = previous?.returnToChats;
  const search = () => teamHistoryDialog(job, main, entries, navigate);
  const toggle = action("", "icon team-find-toggle", search);
  toggle.append(icon("find"));
  toggle.title =
    txt("查找协作记录", "Find in team chat") +
    (/Mac/.test(navigator.platform) ? " (⌘ F)" : " (Ctrl F)");
  toggle.setAttribute("aria-label", toggle.title);
  controls.prepend(toggle);
  const fromPanel = origin => index => {
    main.historyOrigin = origin;
    sync();
    jumpToAssignment(index, false);
  };
  const fromAssignments = fromPanel("assignments");
  const fromUsage = fromPanel("usage");
  const usage = () => TeamUsage.open(job, main, entries, fromUsage);
  controls.prepend(TeamUsage.toggle(usage));
  const assignments = member => TeamAssignments.open(job, main, entries, fromAssignments, member);
  const counts = new Map();
  let count = 0;
  for (const {event} of entries) {
    if (event.type !== "delegate") continue;
    counts.set(event.to, (counts.get(event.to) || 0) + 1);
    count++;
  }
  if (count) {
    const button = action("", "team-assignments-toggle", () => assignments());
    button.setAttribute("aria-haspopup", "dialog");
    button.append(icon("batch"), txt("指派记录", "Assignments"), el("span", "", count));
    controls.prepend(button);
  }
  const back = action("", "team-path", () => {
    if (main.historyOrigin === "chats") return main.returnToChats();
    if (main.historyOrigin === "usage") return usage();
    if (main.historyOrigin === "assignments") return assignments();
    search();
  });
  const latest = action(txt("跳到最新消息", "Jump to latest"), "team-path", () => {
    main.teamSearch = null;
    main.historyOrigin = null;
    main.returnToChats = null;
    delete main.dataset.paged;
    replaceWindow(Math.max(0, entries.length - size));
    host.scrollTop = host.scrollHeight;
    main.querySelector(".team-input")?.focus({ preventScroll: true });
  });
  latest.append(icon("toEnd"));
  const nav = group(back, latest);
  nav.classList.add("team-history-nav");
  function page(from, to) {
    const batch = document.createDocumentFragment();
    for (let i = from; i < to; i++) {
      if (entries[i].external && (i === from || !entries[i - 1].external))
        batch.append(el("div", "team-external-label", txt("来自 Codex", "From Codex")));
      renderEntry(batch, entries[i], jumpToAssignment);
      batch.lastElementChild.dataset.entry = i;
    }
    return batch;
  }
  function sync() {
    earlier.hidden = !start;
    later.hidden = end === entries.length;
    nav.hidden = !main.historyOrigin;
    if (!nav.hidden) back.replaceChildren(icon("back"), main.historyOrigin === "chats"
      ? txt("返回群聊搜索", "Back to chat search") : main.historyOrigin === "usage"
      ? txt("返回用量", "Back to usage") : main.historyOrigin === "assignments"
        ? txt("返回指派记录", "Back to assignments") : txt("返回查找结果", "Back to results"));
    main.dataset.start = start;
    if (later.hidden) delete main.dataset.end;
    else main.dataset.end = end;
  }
  function replaceWindow(from) {
    for (const node of main.querySelectorAll(".team-call"))
      expanded.set(node.dataset.call, node.open);
    while (earlier.nextSibling !== later) earlier.nextSibling.remove();
    start = from;
    end = Math.min(entries.length, start + size);
    earlier.after(page(start, end));
    sync();
  }
  // Following a help link should preserve the recipient's pending choices.
  // Replace the current window only when a page boundary separates the pair.
  function jumpToAssignment(index, source) {
    if (index < start || index >= end) {
      main.dataset.paged = "1";
      replaceWindow(Math.max(0, Math.min(index - size / 2, entries.length - size)));
    }
    const row = main.querySelector('[data-entry="' + index + '"]');
    row.open = true;
    const target = row.querySelector(source ? ".team-help" : "summary");
    target.focus({ preventScroll: true });
    target.scrollIntoView({ block: "center" });
  }
  function navigate(hit, origin = "find") {
    main.historyOrigin = origin;
    main.dataset.paged = "1";
    replaceWindow(Math.max(0, Math.min(hit.index - size / 2, entries.length - size)));
    const row = main.querySelector('[data-entry="' + hit.index + '"]');
    const target =
      hit.field === "helpRole" ? row.querySelector(".team-help-role")
        : hit.field === "helpTask" ? row.querySelector(".team-help-task")
        : hit.field === "report"
        ? row.querySelector(".team-report")
        : hit.field === "task"
          ? row.querySelector(".team-text")
          : hit.field === "role" ? row.querySelector(".team-call-scope")
          : row.matches(".team-route-turn") ? row.querySelector(".team-user") : row;
    if (row.matches("details")) row.open = true;
    const mark = el("mark", "reader-match", hit.match);
    if (hit.match)
      target.replaceChildren(
        hit.value.slice(0, hit.offset),
        mark,
        (hit.field === "role" ? target.textContent : hit.value).slice(hit.offset + hit.match.length),
      );
    else target.classList.add("team-located");
    target.tabIndex = -1;
    target.focus({ preventScroll: true });
    (hit.match ? mark : target).scrollIntoView({ block: "center" });
  }
  main.append(nav, earlier, page(start, end), later);
  // A search result is tied to the saved event, not the rendered row.
  // External turns and grouped reports change the row index.
  main.locateTeamHit = (result, resume) => {
    if (job.id !== result.id || job.team.id !== result.team) return null;
    const hit = TeamSearch.locate(entries, result);
    if (!hit) return null;
    return () => {
      main.returnToChats = resume;
      navigate(hit, "chats");
    };
  };
  sync();
  // launchTeam can replace the whole workspace after its progress poll.
  // Open dialogs outlive that element, so bind jumps to the new transcript.
  document.querySelector(".team-assignments[open]")?.updateAssignments?.(job, main, entries, fromAssignments);
  document.querySelector(".team-usage[open]")?.updateUsage?.(job, main, entries, fromUsage);
  document.querySelector(".team-find[open]")?.updateSearch?.(job, main, entries, navigate);
  earlier.onclick = () => {
    const height = host.scrollHeight;
    const top = host.scrollTop;
    const from = Math.max(0, start - size);
    earlier.after(page(from, start));
    start = from;
    main.dataset.paged = "1";
    sync();
    host.scrollTop = top + (host.scrollHeight - height);
  };
  later.onclick = () => {
    const to = Math.min(entries.length, end + size);
    later.before(page(end, to));
    end = to;
    sync();
  };
  return id => {
    const badge = instanceBadge(id);
    if (!counts.has(id)) return badge;
    const open = action("", "team-records-for", () => assignments(id));
    open.dataset.member = id;
    open.title = instanceName(id) + txt(" · 查看指派记录", " · View assignments") + " (" + counts.get(id) + ")";
    open.setAttribute("aria-label", open.title);
    open.setAttribute("aria-haspopup", "dialog");
    open.append(badge, icon("right"));
    return open;
  };
}

if (typeof document !== "undefined")
  document.addEventListener("keydown", (e) => {
    if (
      e.isComposing ||
      e.defaultPrevented ||
      e.altKey ||
      e.shiftKey ||
      !(e.metaKey || e.ctrlKey) ||
      e.key.toLowerCase() !== "f" ||
      toolPage !== "teams" ||
      state.busy ||
      document.querySelector("dialog[open]")
    )
      return;
    const toggle = area().querySelector(".team-find-toggle") || side().querySelector(".team-search-open");
    if (!toggle) return;
    e.preventDefault();
    toggle.click();
  });

if (typeof module !== "undefined")
  module.exports = { teamHistoryEntries, teamHistoryHits, teamQuoteText };
