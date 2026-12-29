"use strict";

// Route entries are exact member IDs or +client for a new invitation.
// The Rust bridge validates the same order before any member can start.
const TeamRoute = (() => {
  const limit = 4;
  const invited = id => id.startsWith("+");
  const base = id => invited(id) ? id.slice(1) : id;
  const name = id => (invited(id) ? txt("邀请 ", "Invite ") : "") + instanceName(base(id));
  const countNew = route => route.filter(invited).length;

  function issue(route, members, available, slots) {
    if (route.length > limit) return txt("每条消息最多指派四次。", "Choose up to four assignments per message.");
    for (const id of route) {
      if (!available.includes(teamClient(base(id))) || (!invited(id) && !members.includes(id)))
        return name(id) + txt(" 已不可用，请重新选择。", " is unavailable. Update your selection.");
    }
    if (countNew(route) > slots)
      return txt("子 Agent 名额不足，请减少邀请或移出已有成员。",
        "Remove a subagent or request fewer new helpers.");
    return "";
  }

  function summary(route, progress = "") {
    const line = el("div", "team-route-summary");
    line.append(el("small", "", txt("指派顺序", "Assignment order")));
    route.forEach((id, i) => {
      if (i) line.append(icon("arrow"));
      const label = el("span");
      label.append(icon(teamClient(base(id))), name(id));
      line.append(label);
    });
    if (progress) line.append(el("small", "", progress));
    return line;
  }

  // Reassignments retry a single step. Count only actual reports as done,
  // even when the lead chooses to ask a question instead of delegating.
  function progress(events, index) {
    const route = events[index].route;
    let reports = 0;
    for (let i = index + 1; i < events.length && events[i].type !== "user"; i++)
      if (events[i].type === "report") reports++;
    return summary(route, txt("已回报 ", "Reported ") + reports + "/" + route.length);
  }

  function create(team, job, clients, box) {
    const guests = job?.chat?.guests || {};
    const members = [...team.members, ...Object.keys(guests)];
    const available = clients.filter(c => c.path).map(c => c.agent);
    const slots = limit - Object.keys(guests).length;
    const problem = route => issue(route, members, available, slots);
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
      const route = [...box.teamRoute];
      const title = txt("请 " + instanceName(team.lead) + " 安排任务", "Ask " + instanceName(team.lead) + " to assign a task");
      const d = sheet(title);
      d.d.setAttribute("aria-label", title);
      d.d.classList.add("team-recipients");
      const ordered = el("ol", "team-route-order");
      ordered.setAttribute("aria-label", txt("指派顺序", "Assignment order"));
      const status = el("div", "team-route-count");
      status.setAttribute("role", "status");
      const choices = [];
      d.body.append(status, ordered);
      const add = (id, description) => {
        const option = action("", "team-recipient", () => {
          route.push(id);
          draw();
          if (option.disabled) ordered.lastChild.lastChild.focus();
        });
        option.dataset[invited(id) ? "invite" : "member"] = base(id);
        option.append(instanceBadge(base(id)), el("small", "", description), icon("add"));
        choices.push({ id, option });
        d.body.append(option);
      };
      if (members.length) {
        d.body.append(el("h3", "", txt("指派给现有成员", "Assign to a member")));
        for (const id of members) {
          const write = guests[id]?.write ?? team.writers.includes(id);
          add(id, available.includes(teamClient(id))
            ? [guests[id]?.role || team.roles?.[id],
              write ? txt("可写", "Write") : txt("只读", "Read only")].filter(Boolean).join(" · ")
            : txt("未找到客户端", "CLI unavailable"));
        }
      }
      if (available.length) {
        d.body.append(el("h3", "", txt("邀请子 Agent", "Invite a subagent")));
        if (!slots) d.body.append(el("p", "team-note", problem(["+" + available[0]])));
        else for (const id of available) add("+" + id, txt("新实例", "New instance"));
      }
      if (!choices.length && !route.length) {
        d.body.append(el("p", "team-note", txt("没有可用的客户端，请安装后刷新。", "Install a supported CLI, then refresh Teams.")));
        return;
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
      function adjust(index, move) {
        const [id] = route.splice(index, 1);
        if (move) route.splice(index + move, 0, id);
        draw();
        const row = ordered.children[Math.min(index + move, route.length - 1)];
        if (row) (row.querySelector('[data-move="' + move + '"]:enabled') || row.querySelector("button:enabled")).focus();
        else (choices.find(c => !c.option.disabled)?.option || apply).focus();
      }
      function draw() {
        status.textContent = txt("指派顺序", "Assignment order") + " · " + route.length + " / " + limit;
        d.error.textContent = problem(route);
        apply.disabled = !!d.error.textContent || (!route.length && !box.teamRoute.length);
        apply.textContent = route.length || !box.teamRoute.length
          ? txt("应用顺序", "Apply order") : txt("清除点名", "Clear order");
        ordered.replaceChildren();
        for (const [index, id] of route.entries()) {
          const row = el("li");
          row.append(el("span", "", index + 1), icon(teamClient(base(id))), el("b", "", name(id)));
          for (const [move, verb] of [[-1, txt("上移", "Move up")], [1, txt("下移", "Move down")], [0, txt("移除", "Remove")]]) {
            const b = action("", "icon", () => adjust(index, move));
            b.dataset.move = move;
            b.disabled = index + move < 0 || index + move >= route.length;
            b.title = verb + " · " + (index + 1) + " · " + name(id);
            b.setAttribute("aria-label", b.title);
            b.append(icon(move ? "chevron" : "remove"));
            row.append(b);
          }
          ordered.append(row);
        }
        for (const {id, option} of choices)
          option.disabled = route.length >= limit || !available.includes(teamClient(base(id))) ||
            (invited(id) && countNew(route) >= slots);
      }
      draw();
      (d.body.querySelector("button:enabled") || apply).focus();
    }
    return { strip, trigger, refresh };
  }
  return {create, progress, summary, issue};
})();
if (typeof module !== "undefined") module.exports = TeamRoute;
