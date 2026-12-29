"use strict";

// Only the bridge knows how many seats remain after the rest of the
// requested order. A local client list alone cannot authorize a new guest.
function memberRecovery(job, team) {
  const bar = el("div", "team-reassign");
  const chat = job.chat, guests = chat.guests || {};
  const failed = chat.events.find(e => e.type === "delegate" && e.call === job.reassignable_call);
  const source = chat.help_for?.[job.reassignable_call];
  const requester = source && chat.events.find(e => e.type === "report" && e.call === source)?.from;
  const members = [...team.members, ...Object.keys(guests)].filter(id => id !== requester).map(id => [
    id, instanceName(id) + " · " + (team.writers.includes(id) || guests[id]?.write
      ? txt("可写", "Write") : txt("只读", "Read only")),
  ]);

  async function review(target, panel) {
    if (!bar.isConnected || toolPage !== "teams" || teamPage.run !== job.id)
      throw Error(txt("对话已更新，请重新选择。", "The chat changed. Choose a replacement again."));
    try {
      const next = await teamRequest("reassign", {id: job.id, version: job.version, ...target});
      panel?.close();
      logTeamNotice(next);
      if (toolPage === "teams" && teamPage.run === job.id) await refreshPage();
    } catch (err) {
      if (!String(err).includes("Codex conversation changed")) throw err;
      panel?.close();
      await refreshChangedThread(job.id);
    }
  }

  if (members.length) {
    const previous = failed?.to || job.current;
    // Never silently select a different member if the original left.
    if (!members.some(([id]) => id === previous))
      members.unshift(["", txt("请选择替代成员", "Choose a replacement")]);
    const member = picker(members, previous, null, {label: txt("重新指派给", "Reassign to")});
    const prepare = button(txt("重新指派", "Reassign"), async () => {
      member.disabled = true;
      if (invite) invite.disabled = true;
      try {
        await review({to: member.value});
      } finally {
        member.disabled = false;
        if (invite) invite.disabled = false;
      }
    });
    prepare.disabled = !member.value;
    member.addEventListener("change", () => { prepare.disabled = !member.value; });
    bar.append(member, prepare);
  }

  let invite;
  if (failed && job.reassign_clients?.length) {
    invite = action(txt("邀请接手", "Invite a replacement"), "team-path team-invite-replacement",
      () => replacementSheet(job, failed, review));
    invite.setAttribute("aria-haspopup", "dialog");
    invite.prepend(icon("inviteAgent"));
    bar.append(invite);
  }
  return bar;
}

function replacementSheet(job, failed, review) {
  const title = txt("邀请子 Agent 接手", "Invite a replacement");
  const panel = sheet(title);
  panel.d.classList.add("team-replacement");
  panel.d.setAttribute("aria-label", title);
  const task = el("p", "team-task-copy", failed.task);
  task.tabIndex = 0;
  const original = group(el("small", "", txt("原任务 #", "Assignment #") + failed.call), instanceBadge(failed.to));
  const choices = el("fieldset", "team-replacement-clients");
  choices.append(el("legend", "", txt("新成员", "New subagent")));
  for (const client of job.reassign_clients) {
    const radio = el("input");
    radio.type = "radio";
    radio.name = "replacement";
    radio.value = client;
    const item = el("label");
    item.append(instanceBadge(client), radio);
    choices.append(item);
  }
  const duty = txt("职责", "Responsibility");
  const role = input(txt("例如，核对退款计算", "For example, review refund calculations"),
    job.chat.assignment_scopes?.[failed.call]?.role || "");
  role.setAttribute("aria-label", duty);
  role.required = true;
  const label = el("label", "team-field", duty);
  label.append(role);
  panel.body.append(original, task, choices, label);
  const selected = () => choices.querySelector("input:checked")?.value;
  const valid = () => role.value.trim() && [...role.value.trim()].length <= 120 && !/\p{Cc}/u.test(role.value);
  panel.error.setAttribute("role", "alert");
  panel.actions(txt("核对邀请", "Review invitation"), async () => {
    if (!selected() || !valid()) return;
    await review({to: "+" + selected(), role: role.value.trim()}, panel);
  });
  panel.bar.prepend(el("small", "", txt("下一步确认权限和任务", "Review permissions and the task next")));
  const submit = panel.bar.querySelector(".primary");
  function update() {
    const invalid = !!role.value && !valid();
    role.setAttribute("aria-invalid", String(invalid));
    panel.error.textContent = invalid ? txt("职责请用 1–120 个字符。", "Enter a role of 1–120 characters.") : "";
    submit.disabled = !selected() || !valid();
  }
  role.addEventListener("input", update);
  choices.addEventListener("change", update);
  update();
  choices.querySelector("input").focus();
}
