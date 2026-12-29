"use strict";

// These limits live only in the open invitation sheet. A normal send,
// restored draft or later turn cannot reuse them.
const TeamAutoInvite = (() => {
  function summary(clients) {
    const line = el("div", "team-route-summary");
    line.append(el("small", "", txt("本次自动邀请 · 只读", "Read-only invitations for this message")));
    for (const client of new Set(clients)) {
      const entry = el("span");
      entry.append(icon(client), instanceName(client) + " × " + clients.filter(c => c === client).length);
      line.append(entry);
    }
    return line;
  }

  function install(d, team, box, available, slots, {automatic, send}, members) {
    const modes = el("div", "segments team-invite-modes");
    modes.setAttribute("role", "group");
    modes.setAttribute("aria-label", txt("分工方式", "Assignment mode"));
    const ordered = choice(txt("按顺序指派", "Set order"), true, () => switchMode("order"));
    const parallel = choice(txt("并行复核", "Parallel review"), false, () => switchMode("parallel"));
    parallel.classList.add("team-parallel-mode");
    const automaticMode = choice(txt("自动邀请", "Auto-invite"), false, () => switchMode("auto"));
    modes.append(ordered, parallel);
    if (slots) modes.append(automaticMode);
    d.body.before(modes);
    const orderBody = [...d.body.childNodes], orderBar = [...d.bar.childNodes];
    const originalHint = orderBar[0].textContent;
    let active = "order";

    function switchMode(next) {
      if (active === next || (next === "auto" && automaticMode.disabled) ||
          (next === "parallel" && parallel.disabled)) return;
      active = next;
      ordered.setAttribute("aria-pressed", String(next === "order"));
      parallel.setAttribute("aria-pressed", String(next === "parallel"));
      automaticMode.setAttribute("aria-pressed", String(next === "auto"));
      d.d.classList.toggle("team-auto-invite", next !== "order");
      d.d.classList.toggle("team-parallel", next === "parallel");
      d.d.querySelector(".team-invite-warning")?.remove();
      d.error.textContent = "";
      d.body.scrollTop = 0;
      if (next === "order") {
        d.body.replaceChildren(...orderBody);
        d.bar.replaceChildren(...orderBar);
        return;
      }
      d.body.replaceChildren();
      show(d, team, box, available, slots, automatic, send, next === "parallel" ? members : null);
    }

    return hasOrder => {
      const reason = hasOrder
        ? txt("请先清除点名。", "Clear the order first.")
        : automatic.checked
          ? txt("请先取消「本轮自动执行指派」。", "Uncheck auto-approval first.")
          : "";
      parallel.disabled = !!reason || members.filter(item => !item.unavailable).length + slots < 2;
      parallel.title = reason || (parallel.disabled
        ? txt("并行复核至少需要两位成员。", "Parallel review needs two members.") : "");
      automaticMode.disabled = !!reason;
      automaticMode.title = reason;
      orderBar[0].textContent = automatic.checked && !hasOrder ? reason : originalHint;
    };
  }

  function show(d, team, box, available, slots, automatic, send, members) {
    const parallel = !!members;
    const limit = parallel ? 4 : slots;
    const message = el("textarea", "desk-editor team-invite-message");
    message.value = box.value;
    message.placeholder = txt("告诉主 Agent 要完成什么…", "What should the lead get done?");
    message.setAttribute("aria-label", txt("发给 ", "Message ") + instanceName(team.lead));
    const workspace = el("div", "team-invite-workspace");
    workspace.append(icon("folder"), el("span", "", team.workspace));
    const count = el("strong");
    count.setAttribute("role", "status");
    const head = el("div", "team-invite-head");
    head.append(el("span", "", parallel
      ? txt("选择 2–4 位复核员", "Choose 2–4 reviewers")
      : txt("只读子 Agent", "Read-only subagents")), count);
    d.body.append(workspace, message, head);
    const rows = [];
    const selected = () => rows.flatMap(r => Array(r.n).fill(parallel ? "+" + r.id : r.id));
    const picked = new Set(), options = [];
    if (members?.length) {
      const grid = el("div", "team-parallel-members");
      for (const item of members) {
        const option = action("", "team-parallel-member", () => {
          if (!picked.delete(item.id)) picked.add(item.id);
          draw();
        });
        option.dataset.member = item.id;
        const detail = el("span");
        detail.append(instanceBadge(item.id));
        const role = item.unavailable ? item.detail : item.role;
        if (role) detail.append(el("small", "", role));
        option.title = [item.name, role].filter(Boolean).join(" · ");
        option.append(detail, icon("check"));
        grid.append(option);
        options.push({item,option});
      }
      d.body.append(grid);
    }
    if (parallel && slots) d.body.append(el("h3", "", txt("邀请新子 Agent", "Invite new subagents")));
    for (const id of slots ? available : []) {
      const line = el("div", "team-invite-limit");
      line.dataset.client = id;
      const value = el("span");
      const row = {id, n:0, line, value};
      const step = (delta, verb) => {
        const b = action("", "icon", () => {
          row.n += delta;
          draw();
          if (b.disabled) (delta > 0 ? row.less : row.more).focus();
        });
        b.setAttribute("aria-label", verb + " " + instanceName(id));
        b.dataset.step = String(delta);
        b.append(icon(delta === 1 ? "add" : "subtract"));
        return b;
      };
      row.less = step(-1, txt("减少", "Remove"));
      row.more = step(1, txt("增加", "Add"));
      rows.push(row);
      line.append(instanceBadge(id), row.less, value, row.more);
      d.body.append(line);
    }

    const note = el("p", "team-invite-warning", parallel ? txt(
      "主 Agent 为每人分配一项独立任务，再汇总报告。本轮全员只读。各服务商可能收到任务和文件内容并分别收费。",
      "The lead assigns one task per reviewer and compares their reports. Everyone is read-only this turn. Each provider may receive tasks and files and charge for usage.",
    ) : txt(
      "仅本条消息有效。主 Agent 按需邀请，每位新成员自动执行一项只读任务。模型服务商可能收到任务和文件内容并收费。",
      "For this message, the lead can invite helpers for one read-only task each. Providers may receive tasks and files and charge for usage.",
    ));
    d.error.before(note);
    const current = () => d.d.open && d.body.contains(message) && box.isConnected && !box.readOnly && !box.teamRoute.length &&
      !automatic.checked && box.value === message.value;
    const tooLong = () => new TextEncoder().encode(message.value.trim()).length > 32768;
    d.actions(parallel ? txt("开始并行复核", "Start parallel review") : txt("允许并发送", "Allow and send"), async () => {
      if (!current()) throw Error(txt("对话已更新，请重新选择。", "The chat changed. Reopen the chooser."));
      const clients = [...picked, ...selected()];
      if (!message.value.trim() || tooLong() || clients.length < (parallel ? 2 : 1) ||
          clients.length > limit || selected().length > slots) return;
      d.close();
      try { await send(clients, parallel); }
      catch (err) { feedback(String(err)); }
    });
    const submit = d.bar.querySelector(".primary");
    let synced = box.value;
    message.oninput = () => {
      // Keep the text if the user cancels. Only the explicit send action
      // can pass the counts to the bridge.
      if (box.isConnected && !box.readOnly && box.value === synced) {
        synced = box.value = message.value;
        box.dispatchEvent(new Event("input", {bubbles:true}));
      }
      draw();
    };
    function draw() {
      const invited = selected().length;
      const used = invited + picked.size;
      count.textContent = (parallel ? txt("已选 ", "Selected ") : txt("邀请上限 ", "Invite limit ")) + used + " / " + limit;
      for (const {item,option} of options) {
        option.setAttribute("aria-pressed", String(picked.has(item.id)));
        option.disabled = item.unavailable || (used >= limit && !picked.has(item.id));
      }
      for (const row of rows) {
        row.value.textContent = String(row.n);
        row.line.classList.toggle("has-invites", row.n > 0);
        row.less.disabled = !row.n;
        row.more.disabled = used >= limit || invited >= slots;
      }
      const over = tooLong();
      d.error.textContent = over ? txt("请将消息缩短到 32 KiB 以内。", "Shorten the message to 32 KiB or less.") : "";
      submit.disabled = used < (parallel ? 2 : 1) || !message.value.trim() || over || !current();
    }
    draw();
    if (!message.value.trim()) message.focus();
  }
  function parallelSummary(targets) {
    const line = el("div", "team-route-summary");
    line.append(el("small", "", txt("并行复核 · 全员只读", "Parallel review · Read only")));
    for (const id of targets) {
      const invited = id.startsWith("+");
      const member = invited ? id.slice(1) : id;
      const entry = el("span");
      entry.append(icon(teamClient(member)), (invited ? "+ " : "") + instanceName(member));
      line.append(entry);
    }
    return line;
  }

  return {install, summary, parallelSummary};
})();
