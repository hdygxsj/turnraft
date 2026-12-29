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

  function install(d, team, box, available, slots, {automatic, send}) {
    const modes = el("div", "segments team-invite-modes");
    modes.setAttribute("role", "group");
    modes.setAttribute("aria-label", txt("分工方式", "Assignment mode"));
    const ordered = choice(txt("按顺序指派", "Set order"), true, () => switchMode(false));
    const automaticMode = choice(txt("自动邀请", "Auto-invite"), false, () => switchMode(true));
    modes.append(ordered, automaticMode);
    d.body.before(modes);
    const orderBody = [...d.body.childNodes], orderBar = [...d.bar.childNodes];
    const originalHint = orderBar[0].textContent;
    let active = false;

    function switchMode(next) {
      if (active === next || (next && automaticMode.disabled)) return;
      active = next;
      ordered.setAttribute("aria-pressed", String(!active));
      automaticMode.setAttribute("aria-pressed", String(active));
      d.d.classList.toggle("team-auto-invite", active);
      d.error.textContent = "";
      d.body.scrollTop = 0;
      if (!active) {
        d.d.querySelector(".team-invite-warning")?.remove();
        d.body.replaceChildren(...orderBody);
        d.bar.replaceChildren(...orderBar);
        return;
      }
      d.body.replaceChildren();
      show(d, team, box, available, slots, automatic, send);
    }

    return hasOrder => {
      const reason = hasOrder
        ? txt("自动邀请前请先清除点名。", "Clear the order to use auto-invite.")
        : automatic.checked
          ? txt("自动邀请前请先取消「本轮自动执行指派」。", "Uncheck auto-approval to use auto-invite.")
          : "";
      automaticMode.disabled = !!reason;
      automaticMode.title = reason;
      orderBar[0].textContent = automatic.checked && !hasOrder ? reason : originalHint;
    };
  }

  function show(d, team, box, available, slots, automatic, send) {
    const message = el("textarea", "desk-editor team-invite-message");
    message.value = box.value;
    message.placeholder = txt("告诉主 Agent 要完成什么…", "What should the lead get done?");
    message.setAttribute("aria-label", txt("发给 ", "Message ") + instanceName(team.lead));
    const workspace = el("div", "team-invite-workspace");
    workspace.append(icon("folder"), el("span", "", team.workspace));
    const count = el("strong");
    count.setAttribute("role", "status");
    const head = el("div", "team-invite-head");
    head.append(el("span", "", txt("只读子 Agent", "Read-only subagents")), count);
    d.body.append(workspace, message, head);
    const rows = [];
    const selected = () => rows.flatMap(r => Array(r.n).fill(r.id));
    for (const id of available) {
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

    const note = el("p", "team-invite-warning", txt(
      "仅本条消息有效。主 Agent 按需邀请，每位新成员自动执行一项只读任务。模型服务商可能收到任务和文件内容并收费。",
      "For this message, the lead can invite helpers for one read-only task each. Providers may receive tasks and files and charge for usage.",
    ));
    d.error.before(note);
    const current = () => d.d.open && d.body.contains(message) && box.isConnected && !box.readOnly && !box.teamRoute.length &&
      !automatic.checked && box.value === message.value;
    const tooLong = () => new TextEncoder().encode(message.value.trim()).length > 32768;
    d.actions(txt("允许并发送", "Allow and send"), async () => {
      if (!current()) throw Error(txt("对话已更新，请重新选择。", "The chat changed. Reopen the chooser."));
      const clients = selected();
      if (!message.value.trim() || tooLong() || !clients.length || clients.length > slots) return;
      d.close();
      try { await send(clients); }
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
      const used = selected().length;
      count.textContent = txt("邀请上限 ", "Invite limit ") + used + " / " + slots;
      for (const row of rows) {
        row.value.textContent = String(row.n);
        row.line.classList.toggle("has-invites", row.n > 0);
        row.less.disabled = !row.n;
        row.more.disabled = used >= slots;
      }
      const over = tooLong();
      d.error.textContent = over ? txt("请将消息缩短到 32 KiB 以内。", "Shorten the message to 32 KiB or less.") : "";
      submit.disabled = !used || !message.value.trim() || over || !current();
    }
    draw();
    if (!message.value.trim()) message.focus();
  }
  return {install, summary};
})();
