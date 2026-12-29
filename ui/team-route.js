"use strict";

// Entries are member IDs, +client for an invitation, or @N for its guest.
// The Rust bridge validates the same order before any member can start.
const TeamRoute = (() => {
  const limit = 4;
  const invited = id => id.startsWith("+");
  const base = id => invited(id) ? id.slice(1) : id;
  const countNew = route => route.filter(invited).length;
  const source = id => /^@[1-4]$/.test(id) ? Number(id[1]) - 1 : -1;
  const invalidReference = () => txt("请先邀请子 Agent，再指派给它。", "Invite the subagent before assigning it another task.");

  function describe(route, index, seated = []) {
    const id = route[index], ref = source(id);
    if (id.startsWith("@")) {
      if (ref < 0 || ref >= index || !invited(route[ref])) return {label: invalidReference(), client: "inviteAgent"};
      const client = base(route[ref]), name = instanceName(client);
      return {client, label: seated[ref]
        ? txt("再请 ", "Reassign to ") + instanceName(seated[ref])
        : txt("再请第 " + (ref + 1) + " 步的 " + name, name + " from step " + (ref + 1))};
    }
    return {client: teamClient(base(id)), label: (invited(id) ? txt("邀请 ", "Invite ") : "") + instanceName(seated[index] || base(id))};
  }

  // Keep each reference attached to the original row, even across two
  // identical invitations. Never delete an invitation still in use.
  function reorder(route, index, move) {
    const order = route.map((_, i) => i);
    if (index + move < 0 || index + move >= order.length) return null;
    order.splice(index, 1);
    if (move) order.splice(index + move, 0, index);
    const result = [];
    for (const i of order) {
      const ref = source(route[i]);
      if (ref < 0) result.push(route[i]);
      else {
        const at = order.indexOf(ref);
        if (at < 0 || at >= result.length || !invited(route[ref])) return null;
        result.push("@" + (at + 1));
      }
    }
    return result;
  }

  function issue(route, members, available, slots) {
    if (route.length > limit) return txt("每条消息最多指派四次。", "Choose up to four assignments per message.");
    for (const [index, id] of route.entries()) {
      if (id.startsWith("@")) {
        const ref = source(id);
        if (ref < 0 || ref >= index || !invited(route[ref])) return invalidReference();
        continue;
      }
      if (!available.includes(teamClient(base(id))) || (!invited(id) && !members.includes(id)))
        return describe(route, index).label + txt(" 已不可用，请重新选择。", " is unavailable. Update your selection.");
    }
    if (countNew(route) > slots)
      return txt("子 Agent 名额不足，请减少邀请或移出已有成员。",
        "Remove a subagent or request fewer new helpers.");
    return "";
  }

  function summary(route, progress = "", seated = [], roster) {
    const line = el("div", "team-route-summary");
    if (!roster) line.append(el("small", "", txt("指派顺序", "Assignment order")));
    route.forEach((id, i) => {
      if (i) line.append(icon("arrow"));
      const label = el("span");
      const step = describe(route, i, seated);
      label.append(icon(step.client), step.label);
      if (roster?.members.includes(id))
        label.append(el("small", "", roster.writers.includes(id) ? txt("可写", "Write") : txt("只读", "Read only")));
      line.append(label);
    });
    if (progress) line.append(el("small", "", progress));
    return line;
  }

  // Reassignments retry a single step. Count only actual reports as done,
  // even when the lead chooses to ask a question instead of delegating.
  function progress(events, index, chat) {
    const route = events[index].route, seated = [];
    let reports = 0, step = 0;
    for (let i = index + 1; i < events.length && events[i].type !== "user"; i++) {
      const e = events[i];
      if (e.type === "report") reports++;
      if (e.type !== "delegate" || e.retry_of) continue;
      const invite = chat.invites?.[e.call];
      if (invite && route[step] === "+" + invite.agent && teamClient(e.to) === invite.agent &&
          (chat.guests?.[e.to] || chat.dismissed?.includes(e.to))) seated[step] = e.to;
      step++;
    }
    return summary(route, txt("已回报 ", "Reported ") + reports + "/" + route.length, seated);
  }

  function create(team, job, clients, box, autoInvite) {
    const guests = job?.chat?.guests || {};
    const members = [...team.members, ...Object.keys(guests)];
    const available = clients.filter(c => c.path).map(c => c.agent);
    const slots = limit - Object.keys(guests).length;
    const problem = route => issue(route, members, available, slots);
    const role = id => guests[id]?.role || team.roles?.[id] || "";
    const writable = id => guests[id]?.write ?? team.writers.includes(id);
    const permission = id => writable(id) ? txt("可写", "Write") : txt("只读", "Read only");
    const offline = () => txt("未找到客户端", "CLI unavailable");
    function candidates(route) {
      const choices = members.map(id => ({
        id, name: instanceName(id), client: teamClient(id), role: role(id),
        detail: permission(id), unavailable: !available.includes(teamClient(id)),
      }));
      for (const [i, id] of route.entries()) {
        if (!invited(id)) continue;
        const client = base(id);
        choices.push({id: "@" + (i + 1), name: instanceName(client), client,
          detail: txt("再请第 " + (i + 1) + " 步", "Reuse step " + (i + 1)), role: "",
          unavailable: !available.includes(client)});
      }
      for (const client of available)
        choices.push({id: "+" + client, name: instanceName(client), client,
          detail: txt("邀请新实例", "Invite new"), role: ""});
      for (const item of choices) {
        item.disabled = !!problem([...route, item.id]);
        if (item.unavailable) item.detail = offline();
        else if (invited(item.id) && countNew(route) >= slots)
          item.detail = txt("名额已满", "No seats left");
      }
      return {choices, limit, warning: problem(route) ||
        (route.length >= limit ? txt("本条消息已排满 4 步", "All 4 steps assigned") : "")};
    }
    if (job?.state !== "review")
      TeamMentions.bind(box, candidates, id => {
        if (!box.isConnected || box.readOnly || problem([...box.teamRoute, id])) return false;
        box.teamRoute = [...box.teamRoute, id];
        return true;
      });
    const label = members.length
      ? txt("指派或邀请子 Agent", "Assign or invite a subagent")
      : txt("邀请子 Agent", "Invite subagent");
    const trigger = action("", "team-request-draft", edit);
    trigger.title = label;
    trigger.setAttribute("aria-label", label);
    trigger.setAttribute("aria-haspopup", "dialog");
    trigger.append(icon("inviteAgent"));
    if (!team.members.length) trigger.append(members.length ? txt("安排任务", "Assign a task") : label);
    const strip = el("div", "team-route-strip");
    strip.setAttribute("aria-live", "polite");
    let previous;
    function refresh() {
      const route = box.teamRoute;
      const error = problem(route);
      if (previous === route) return error;
      previous = route;
      strip.replaceChildren();
      strip.hidden = !route.length;
      if (route.length) {
        const change = action(txt("编辑", "Edit"), "team-path", edit);
        change.setAttribute("aria-label", txt("编辑指派顺序", "Edit assignment order"));
        strip.append(summary(route), change);
        if (error) strip.append(el("div", "problem", error));
      }
      return error;
    }
    function edit() {
      if (box.readOnly) return;
      let route = [...box.teamRoute];
      const title = txt("请 " + instanceName(team.lead) + " 安排任务", "Ask " + instanceName(team.lead) + " to assign a task");
      const d = sheet(title);
      d.d.setAttribute("aria-label", title);
      d.d.classList.add("team-recipients");
      const ordered = el("ol", "team-route-order");
      ordered.setAttribute("aria-label", txt("指派顺序", "Assignment order"));
      const status = el("div", "team-route-count");
      status.setAttribute("role", "status");
      const choices = [];
      const saved = TeamOrders.controls(team, box, guests, problem, () => route, next => {
        route = next;
        draw();
        d.body.scrollTop = 0;
        (ordered.querySelector("button:enabled") || apply).focus({preventScroll:true});
      });
      const heading = el("div", "team-order-actions");
      heading.append(status, saved.save, saved.browse);
      d.body.append(heading, ordered);
      const add = (id, description) => {
        const option = action("", "team-recipient", () => {
          route.push(id);
          draw();
          if (option.disabled || invited(id)) focusLast();
        });
        option.dataset[invited(id) ? "invite" : "member"] = base(id);
        option.append(instanceBadge(base(id)), el("small", "", description), icon("add"));
        choices.push({ id, option });
        d.body.append(option);
      };
      if (members.length) {
        d.body.append(el("h3", "", txt("指派给现有成员", "Assign to a member")));
        for (const id of members) {
          add(id, available.includes(teamClient(id))
            ? [role(id), permission(id)].filter(Boolean).join(" · ")
            : offline());
        }
      }
      if (available.length) {
        d.body.append(el("h3", "", txt("邀请子 Agent", "Invite a subagent")));
        if (!slots) d.body.append(el("p", "team-note", problem(["+" + available[0]])));
        else for (const id of available) add("+" + id, txt("新实例", "New instance"));
      }
      if (!choices.length && !route.length) {
        d.body.append(el("p", "team-note", txt("没有可用的客户端，请安装后刷新。", "Install a supported CLI, then refresh Teams.")));
      }
      d.actions(txt("应用顺序", "Apply order"), async () => {
        if (!box.isConnected || box.readOnly) throw Error(txt("对话已更新，请重新选择。", "The chat changed. Reopen the chooser."));
        if (problem(route)) throw Error(problem(route));
        box.teamRoute = [...route];
        box.dispatchEvent(new Event("input", {bubbles:true}));
        d.close();
        box.focus();
      });
      const apply = d.bar.querySelector(".primary");
      const hint = el("small", "", txt("仅更新草稿，每一步都需确认。", "Updates the draft. Each step needs approval."));
      d.bar.prepend(hint);
      function focusLast() {
        const row = ordered.lastChild;
        row.tabIndex = -1;
        (row.querySelector(".team-route-reuse:enabled") || row).focus();
        row.scrollIntoView({block: "nearest"});
      }
      function adjust(index, move, next) {
        route = next;
        draw();
        const row = ordered.children[Math.min(index + move, route.length - 1)];
        (row?.querySelector('[data-move="' + move + '"]:enabled') || row?.querySelector("button:enabled") ||
          choices.find(c => !c.option.disabled)?.option || apply).focus();
      }
      const syncModes = available.length && autoInvite
        ? TeamAutoInvite.install(d, team, box, available, slots, autoInvite, candidates([]).choices.filter(c => !invited(c.id))) : null;
      function draw() {
        saved.refresh();
        status.textContent = txt("指派顺序", "Assignment order") + " · " + route.length + " / " + limit;
        d.error.textContent = problem(route);
        apply.disabled = !!d.error.textContent || (!route.length && !box.teamRoute.length);
        apply.textContent = route.length || !box.teamRoute.length
          ? txt("应用顺序", "Apply order") : txt("清除点名", "Clear order");
        ordered.replaceChildren();
        for (const [index, id] of route.entries()) {
          const row = el("li"), step = describe(route, index);
          row.append(el("span", "", index + 1), icon(step.client), el("b", "", step.label));
          if (invited(id)) {
            const reuse = action(txt("再指派", "Use again"), "team-route-reuse", () => {
              route.push("@" + (index + 1));
              draw();
              focusLast();
            });
            reuse.disabled = route.length >= limit || !available.includes(step.client);
            reuse.title = txt("交给同一位子 Agent，另开任务，不自动共享报告。",
              "Start a separate task with this subagent. Reports are not shared automatically.");
            reuse.setAttribute("aria-label", describe([...route, "@" + (index + 1)], route.length).label);
            row.append(reuse);
          }
          for (const [move, verb] of [[-1, txt("上移", "Move up")], [1, txt("下移", "Move down")], [0, txt("移除", "Remove")]]) {
            const next = reorder(route, index, move);
            const b = action("", "icon", () => adjust(index, move, next));
            b.dataset.move = move;
            b.disabled = !next;
            b.title = !move && !next ? txt("请先移除给它的后续指派", "Remove this guest’s later assignments first")
              : verb + " · " + (index + 1) + " · " + step.label;
            b.setAttribute("aria-label", b.title);
            b.append(icon(move ? "chevron" : "remove"));
            row.append(b);
          }
          ordered.append(row);
        }
        for (const {id, option} of choices)
          option.disabled = route.length >= limit || !available.includes(teamClient(base(id))) ||
            (invited(id) && countNew(route) >= slots);
        syncModes?.(route.length > 0 || box.teamRoute.length > 0);
      }
      draw();
      (d.body.querySelector(".team-recipient:enabled") || saved.browse).focus({preventScroll:true});
    }
    return { strip, trigger, refresh };
  }
  return {create, progress, summary, issue, reorder};
})();
if (typeof module !== "undefined") module.exports = TeamRoute;
