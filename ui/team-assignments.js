"use strict";

// The transcript and the assignment index must agree even after retries,
// external turns, roster changes and partially successful summaries.
const TeamAssignments = (() => {
  function info(job, {event: e, index, report, help}) {
    const chat = job.chat, next = chat.events[index + 1], id = e.call;
    const invitation = chat.invites?.[id];
    const client = e.to.split(":")[0];
    const threadId = client === "claude" ? chat.claude_threads?.[id]?.id
      : client === "opencode" ? chat.opencode_threads?.[id]?.id
      : client === "codex" ? chat.codex_threads?.[id] : null;
    const pending = !next && job.state === "review";
    const reason = next?.type === "stopped" && next.reason;
    const declined = !!invitation && (reason === "user replaced pending instructions" ||
      (reason === "cancelled" && !threadId && !chat.guests?.[e.to] && !chat.dismissed?.includes(e.to)));
    const state = declined ? "declined"
      : report ? help ? "help" : "reported"
      : pending ? invitation ? "invited" : "review"
      : next?.type === "running" && job.state === "working" ? "working"
      : reason === "failed" ? "failed"
      : reason === "user replaced pending instructions" ? "replaced"
      : reason === "interrupted" || (!next && job.state === "interrupted") ? "interrupted"
      : reason === "cancelled" ? "cancelled"
      : !next && job.state === "working" && job.current === e.to ? "working"
      : "stopped";
    const unused = pending || declined || state === "replaced";
    return {invitation, pending, declined, state, threadId: unused ? null : threadId};
  }

  function label(state) {
    switch (state) {
      case "declined": return txt("未加入", "Not added");
      case "invited": return txt("待确认邀请", "Review invitation");
      case "reported": return txt("已返回", "Reported");
      case "help": return txt("请求协助", "Help requested");
      case "replaced": return txt("未执行", "Not run");
      case "stopped": return txt("已停止", "Stopped");
      default: return teamStatus(state, true);
    }
  }

  function collect(job, entries) {
    const items = [], members = new Map(), byCall = new Map();
    const grants = new Set(job.chat.write_once), picked = new Set(job.chat.lead_selected);
    for (let pos = 0; pos < entries.length; pos++) {
      const entry = entries[pos], e = entry.event;
      if (e.type !== "delegate") continue;
      const item = {...info(job, entry), entry, pos};
      item.byLead = picked.has(e.call);
      item.parallel = !item.byLead && !!job.chat.parallel?.[e.call];
      item.writeOnce = grants.has(e.call) && !item.pending && !item.declined && item.state !== "replaced";
      if (!members.has(e.to)) members.set(e.to, []);
      members.get(e.to).push(item);
      const original = byCall.get(e.retry_of);
      if (original) original.retry = e.call;
      items.push(item);
      byCall.set(e.call, item);
    }
    return {items: items.reverse(), members};
  }

  function literal(term) {
    return term && !/^#\d+$/.test(term) && new RegExp(term.replace(/[.*+?^$()|[\]{}\\]/g, "\\$&"), "iu");
  }

  function filter(items, member, state, term, name = id => id) {
    const pattern = literal(term);
    return items.filter(({entry: {event: e, role, report, help}, pending, state: status, writeOnce, parallel, byLead}) => {
      if (member && e.to !== member) return false;
      if (state === "review" && !pending) return false;
      if (state === "reported" && !report) return false;
      if (state === "help" && !help) return false;
      if (state === "working" && status !== "working") return false;
      if (state === "lead" && !byLead) return false;
      if (state === "parallel" && !parallel) return false;
      if (state === "write_once" && !writeOnce) return false;
      if (state === "unfinished" && (pending || report || status === "working")) return false;
      if (term && !pattern) return "#" + e.call === term;
      return !pattern || [e.task, role, report, help?.role, help?.task, e.to, name(e.to)]
        .some(value => value && pattern.test(value));
    });
  }

  function open(job, main, entries, jump, initialMember) {
    let {items, members} = collect(job, entries);
    const saved = initialMember ? {member: initialMember} : main.assignmentView || {};
    let member = members.has(saved.member) ? saved.member : "";
    const title = txt("指派记录", "Assignments");
    const panel = sheet(title);
    const {d, body, bar} = panel;
    d.classList.add("team-assignments");
    d.setAttribute("aria-label", title);
    const heading = d.querySelector("h2");
    const close = bar.querySelector("button");
    const total = el("span", "assignment-total");
    total.setAttribute("role", "status");
    bar.classList.add("assignment-heading");
    d.prepend(bar);
    bar.replaceChildren(heading, total, close);

    const query = input(txt("搜索任务、报告或 #编号", "Search tasks, reports or #number"), saved.term);
    query.classList.add("assignment-query");
    query.maxLength = 512;
    const options = [
      ["", txt("全部状态", "All statuses")],
      ["review", txt("待确认", "Needs review")],
      ["working", txt("执行中", "Running")],
      ["reported", label("reported")],
      ["help", label("help")],
      ["unfinished", txt("未完成", "Unfinished")],
    ];
    if (items.some(item => item.parallel))
      options.push(["parallel", txt("并行复核", "Parallel review")]);
    if (items.some(item => item.byLead))
      options.push(["lead", txt("主 Agent 选人", "Lead picks")]);
    if (items.some(item => item.writeOnce))
      options.push(["write_once", TeamAccess.once()]);
    const scope = picker(options, saved.state, () => refresh(), {label: txt("指派状态", "Assignment status")});
    const filters = group(query, scope);
    filters.classList.add("assignment-filters");
    const people = el("nav", "assignment-members");
    people.setAttribute("aria-label", txt("按成员筛选", "Filter by member"));
    const list = el("div", "assignment-list");
    const grid = el("div", "assignment-grid");
    grid.append(people, list);
    body.append(filters, grid);
    let removed = new Set(job.chat.dismissed);
    const buttons = new Map();
    let matches = [], shown = 0, timer, pattern;
    function save() {
      main.assignmentView = {member, term: query.value, state: scope.value, shown,
        top: list.scrollTop, side: people.scrollTop};
    }
    function valid() {
      if (main.isConnected && toolPage === "teams" && teamPage.run === job.id) return true;
      panel.error.textContent = txt("指派记录已更新，请重新打开。", "Assignments changed. Reopen this list.");
      return false;
    }
    function addPerson(id, rows) {
      const button = choice("", id === member, () => {
        member = id;
        refresh();
      });
      button.dataset.member = id;
      const name = id ? instanceBadge(id) : el("span", "", txt("全部成员", "All members"));
      button.append(name, el("span", "assignment-count"));
      if (id) {
        const latest = rows.at(-1);
        const note = removed.has(id) ? txt("已移出", "Removed")
          : latest.declined || latest.state === "invited" ? label(latest.state) : "";
        if (note) button.append(el("small", "", note));
      }
      people.append(button);
      buttons.set(id, button);
    }
    function roster() {
      buttons.clear();
      people.replaceChildren();
      addPerson("", items);
      // Active members follow the roster. A declined invitation or an old
      // assignment remains discoverable without implying current membership.
      const order = new Set([...job.team.members, ...Object.keys(job.chat.guests || {}), ...members.keys()]);
      for (const id of order) if (members.has(id)) addPerson(id, members.get(id));
    }
    function snippet(cls, text) {
      const value = el("span", cls);
      const match = pattern && pattern.exec(text);
      if (match) {
        const from = Math.max(0, match.index - 16);
        const end = match.index + match[0].length;
        value.append((from ? "…" : "") + text.slice(from, match.index),
          el("mark", "reader-match", match[0]), text.slice(end, end + 140) + (text.length > end + 140 ? "…" : ""));
      } else value.textContent = text.length > 256 ? text.slice(0, 256) + "…" : text;
      return value;
    }
    function render(item) {
      const {entry, state, invitation, pending, declined, threadId, pos} = item;
      const {event: e, report, help, requester} = entry;
      const row = el("article", "assignment-item");
      row.dataset.call = e.call;
      row.dataset.state = state;
      const go = action("", "assignment-jump", () => {
        if (!valid()) return;
        save();
        panel.close();
        jump(pos);
      });
      const top = el("span", "assignment-meta");
      const number = "#" + e.call;
      const status = label(state);
      top.append(el("span", "assignment-number", number), instanceBadge(e.to),
        el("span", "assignment-status", status), icon("right"));
      go.title = txt("查看原指派 ", "Show assignment ") + number;
      go.append(top, snippet("assignment-task", e.task));
      if (report) go.append(snippet("assignment-report", report));
      if (help && pattern && pattern.test(help.task)) go.append(snippet("assignment-report", help.task));
      row.append(go);
      const scope = (pending || declined) && invitation ? invitation.role : assignmentScope(job.chat, e);
      const details = [scope];
      if (item.byLead) details.push(txt("主 Agent 选人", "Lead picks"));
      if (item.parallel) details.push(txt("并行复核", "Parallel review"));
      if (requester) details.push(txt("回应求助 #", "Helping #") + requester.call);
      if (help) details.push(txt("需要", "Needs ") + help.role);
      if (e.retry_of) details.push(txt("重新指派自 #", "Retry of #") + e.retry_of);
      if (item.retry) details.push(txt("重派至 #", "Reassigned to #") + item.retry);
      const context = details.filter(Boolean).join(" · ");
      const foot = el("div", "assignment-foot");
      if (context) {
        const meta = snippet("", context);
        meta.title = context;
        foot.append(meta);
      }
      if (threadId && state !== "working" && (job.chat.events[entry.index + 1] || !teamBusy(job.state))) {
        const viewOnly = removed.has(e.to) || item.writeOnce;
        const caption = viewOnly ? txt("查看历史", "View history") : txt("成员会话", "Member thread");
        const thread = action(caption, "team-path assignment-thread", () => {
          if (!valid()) return;
          save();
          panel.close();
          viewMemberHistory(job, e.call, threadId, e.to);
        });
        thread.setAttribute("aria-label", caption + " · " + instanceName(e.to) + " " + number);
        thread.setAttribute("aria-haspopup", "dialog");
        thread.prepend(icon("sessions"));
        foot.append(thread);
      }
      if (foot.childElementCount) row.append(foot);
      return row;
    }
    function append(limit) {
      const batch = document.createDocumentFragment();
      while (shown < Math.min(limit, matches.length)) batch.append(render(matches[shown++]));
      if (shown < matches.length) {
        const more = action(txt("加载更多", "Load more"), "assignment-more more-messages", () => {
          more.remove();
          const start = shown;
          append(shown + 40);
          list.children[start].querySelector(".assignment-jump").focus({preventScroll:true});
        });
        batch.append(more);
      }
      list.append(batch);
    }
    function refresh(restore) {
      clearTimeout(timer);
      const term = query.value.trim();
      pattern = literal(term);
      const candidates = filter(items, "", scope.value, term, instanceName);
      const counts = new Map([["", candidates.length]]);
      for (const {entry: {event: {to}}} of candidates) counts.set(to, (counts.get(to) || 0) + 1);
      for (const [id, button] of buttons) {
        const count = counts.get(id) || 0;
        button.setAttribute("aria-pressed", String(id === member));
        button.querySelector(".assignment-count").textContent = count;
        button.title = txt(count + " 次指派", count + (count === 1 ? " assignment" : " assignments"));
      }
      matches = member ? candidates.filter(item => item.entry.event.to === member) : candidates;
      total.textContent = txt(matches.length + " 条", matches.length + (matches.length === 1 ? " result" : " results"));
      shown = 0;
      list.replaceChildren();
      append(restore?.shown || 40);
      if (!matches.length) {
        const empty = el("div", "team-find-empty");
        const reset = action(txt("清除筛选", "Clear filters"), "team-path", () => {
          member = query.value = "";
          scope.setOptions(options, "");
          people.scrollTop = 0;
          refresh();
          query.focus();
        });
        empty.append(icon("find"), txt("没有匹配的指派", "No matching assignments"), reset);
        list.append(empty);
      }
      list.scrollTop = restore?.top || 0;
    }
    const delay = () => {
      clearTimeout(timer);
      list.replaceChildren();
      timer = setTimeout(refresh, 100);
    };
    query.oninput = event => {
      clearTimeout(timer);
      if (!event.isComposing) delay();
    };
    query.oncompositionend = delay;
    query.onkeydown = e => {
      if (e.isComposing || !["ArrowDown", "Enter"].includes(e.key)) return;
      e.preventDefault();
      refresh();
      const first = list.querySelector(".assignment-jump");
      if (e.key === "Enter") first?.click();
      else first?.focus();
    };
    // A live assignment may finish while the dialog is open. Rebind its
    // links to the new transcript without replacing the input or the picker.
    function update(nextJob, nextMain, nextEntries, nextJump) {
      if (!d.open || job.id !== nextJob.id) return;
      const focused = document.activeElement;
      const call = focused.closest(".assignment-item")?.dataset.call;
      const person = focused.dataset.member;
      const side = people.scrollTop;
      const top = list.scrollTop;
      const listTop = list.getBoundingClientRect().top;
      const anchor = top && Array.from(list.children).find(n =>
        n.dataset.call && n.getBoundingClientRect().bottom > listTop);
      const y = anchor && anchor.getBoundingClientRect().top;
      job = nextJob;
      main = nextMain;
      jump = nextJump;
      ({items, members} = collect(job, nextEntries));
      removed = new Set(job.chat.dismissed);
      if (!members.has(member)) member = "";
      roster();
      people.scrollTop = side;
      refresh({shown, top});
      const row = number => Array.from(list.children).find(n => n.dataset.call === number);
      const reference = anchor && row(anchor.dataset.call);
      if (reference) list.scrollTop += reference.getBoundingClientRect().top - y;
      if (!focused.isConnected) {
        const kind = focused.classList.contains("assignment-thread") ? ".assignment-thread" : ".assignment-jump";
        const target = call ? row(call)?.querySelector(kind) : buttons.get(person);
        (target || query).focus({preventScroll: true});
      }
    }
    d.updateAssignments = update;
    d.addEventListener("close", () => {
      clearTimeout(timer);
      if (document.activeElement === document.body && main.isConnected)
        area().querySelector(".team-assignments-toggle")?.focus({preventScroll: true});
    });
    roster();
    refresh(saved);
    people.scrollTop = saved.side || 0;
    buttons.get(member).scrollIntoView({block: "nearest"});
    query.focus();
    query.select();
  }
  return {info, label, collect, filter, open};
})();

if (typeof module !== "undefined") module.exports = TeamAssignments;
