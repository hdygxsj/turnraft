"use strict";

// Keep the choice on this approval only. Drafts, saved orders and refreshes
// must not preselect a grant or send it to the lead.
const TeamAccess = (() => {
  const once = () => txt("仅本次可写", "Write for this task");
  const ongoing = () => txt("本对话可写", "Write for this chat");
  const readonly = () => txt("只读", "Read only");
  const history = () => txt(
    "这次指派的写权限已结束。可以查看历史，或在群聊里重新指派。",
    "Write access ended with this task. View its history here or assign a new task in the group.",
  );
  function review(mode) {
    if (mode === "once") return txt(
      "仅本次指派可修改工作区文件。再次指派时恢复只读。",
      "Edits are allowed for this assignment only. The next assignment starts read-only.",
    );
    if (mode === "chat") return txt(
      "本对话中，这位成员后续接到的任务和单独追问也可修改工作区文件。",
      "This member can also edit files on later assignments and private follow-ups in this chat.",
    );
    return txt(
      "成员可读取工作区文件。任务和文件内容可能发给模型服务商并产生费用。",
      "The member can read workspace files. Its provider may receive the task and files and charge for usage.",
    );
  }

  function chooser(box, job, event, invitation, scope) {
    const guest = job.chat.guests?.[event.to];
    if (!invitation && guest?.write) {
      box.append(el("p", "team-note", review("chat")));
      return () => "existing";
    }
    const line = el("div", "team-access");
    const label = txt("文件权限", "File access");
    const choices = el("div", "team-access-choices");
    choices.setAttribute("role", "radiogroup");
    choices.setAttribute("aria-label", label);
    const note = el("p", "team-note", review("read"));
    note.id = "team-access-note-" + event.call;
    note.setAttribute("aria-live", "polite");
    const options = [["read", readonly()], ["once", once()]];
    if (invitation) options.push(["chat", ongoing()]);
    const role = invitation?.role || guest?.role;
    for (const [key, caption] of options) {
      const item = el("label");
      const input = el("input");
      input.type = "radio";
      input.name = "team-access-" + job.id + "-" + event.call;
      input.value = key;
      input.checked = key === "read";
      input.setAttribute("aria-describedby", note.id);
      input.onchange = () => {
        if (!input.checked) return;
        note.textContent = review(key);
        scope.textContent = [role, caption].filter(Boolean).join(" · ");
      };
      if (input.checked) input.onchange();
      item.append(input, el("span", "", caption));
      choices.append(item);
    }
    line.append(el("span", "", label), choices);
    box.append(line, note);
    return () => choices.querySelector("input:checked")?.value || "read";
  }

  function reset(detail) {
    const read = detail.querySelector('.team-access input[value="read"]');
    if (read && !read.checked) {
      read.checked = true;
      read.dispatchEvent(new Event("change"));
    }
  }

  return { chooser, reset, once, ongoing, readonly, review, history };
})();
