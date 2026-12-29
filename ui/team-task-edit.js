"use strict";

const TeamTaskEdit = (() => {
  // Keep unapproved text in memory only. A native Codex turn changes the
  // revision suffix, while a change to the saved proposal invalidates the edit.
  const drafts = new Map();
  const key = (job, e) => JSON.stringify([job.version.split(".", 1)[0], e.call, e.to, e.task]);
  function preview(job) {
    const events = job.chat.events;
    const last = events.at(-1);
    const draft = drafts.get(job.id);
    const pending = job.state === "review" && last?.type === "delegate";
    if (draft && (!pending || draft.key !== key(job, last))) drafts.delete(job.id);
    if (!pending) return job;
    const copy = {...last, task: drafts.get(job.id)?.task ?? last.task};
    return {...job, chat: {...job.chat, events: [...events.slice(0, -1), copy]}};
  }

  function save(job, task) {
    const last = job.chat.events.at(-1);
    if (last.task === task) drafts.delete(job.id);
    else drafts.set(job.id, {key: key(job, last), task});
  }

  function validate(text) {
    const bytes = new TextEncoder().encode(text).length;
    return {bytes, valid: !!text.trim() && !text.includes("\0") && bytes <= 8192};
  }

  // Show the differing middle of each text, keeping combined emoji intact.
  function changes(before, after) {
    const segmenter = typeof Intl.Segmenter === "function" && new Intl.Segmenter();
    const split = text => segmenter ? Array.from(segmenter.segment(text), x => x.segment) : Array.from(text);
    const a = split(before), b = split(after);
    let start = 0, end = 0;
    const length = Math.min(a.length, b.length);
    while (start < length && a[start] === b[start]) start++;
    while (end < length - start && a.at(-1-end) === b.at(-1-end)) end++;
    return [a, b].map(s => [
      s.slice(0, start).join(""), s.slice(start, s.length - end).join(""), s.slice(s.length - end).join(""),
    ]);
  }

  function open(detail, event, original, apply) {
    const title = apply ? txt("编辑任务", "Edit task") : txt("对照原文", "Compare tasks");
    const panel = sheet(title);
    panel.d.classList.add("team-task-editor");
    panel.d.setAttribute("aria-label", title);
    panel.body.append(group(el("small", "", "#" + event.call), instanceBadge(event.to)));
    const label = el("strong", "", txt("原任务", "Original task"));
    const heading = group(label);
    panel.body.append(heading);
    if (!apply) {
      changes(original, event.task).forEach(([prefix, change, suffix], index) => {
        if (index) panel.body.append(el("strong", "", txt("修改后的任务", "Edited task")));
        const copy = el("p", "team-task-copy");
        copy.tabIndex = 0;
        copy.append(prefix, el("mark", "", change), suffix);
        panel.body.append(copy);
      });
      panel.bar.querySelector("button").focus();
      return;
    }

    const source = el("p", "team-task-copy", original);
    source.tabIndex = 0;
    const editor = el("textarea", "desk-editor");
    const name = txt("待确认的任务", "Task for approval");
    editor.setAttribute("aria-label", name);
    editor.value = event.task;
    const normalize = text => text.replace(/\r\n?/g, "\n");
    const value = () => editor.value === normalize(original) ? original
      : editor.value === normalize(event.task) ? event.task : editor.value;
    const count = el("small");
    panel.error.setAttribute("role", "alert");
    panel.body.append(source, el("strong", "", name), editor, el("p", "team-note", txt(
      "应用后仍需确认指派。成员和主 Agent 都能看到确认后的任务。",
      "Review and approve before sending. Both the member and the lead can see the approved task.",
    )));
    panel.actions(txt("应用修改", "Apply changes"), () => {
      if (!detail.isConnected)
        throw Error(txt("指派已更新，请重新核对。", "Assignment changed. Review the latest task."));
      const task = value();
      if (!validate(task).valid) return;
      apply(task);
      panel.close();
    });
    panel.bar.prepend(count);
    const submit = panel.bar.querySelector(".primary");
    const reset = action(txt("恢复原文", "Restore original"), "team-path", () => {
      editor.value = original;
      update();
      editor.focus();
    });
    heading.append(reset);
    function update() {
      const task = value();
      const {bytes, valid} = validate(task);
      count.textContent = bytes + " / 8192 B";
      submit.disabled = !valid;
      reset.disabled = task === original;
      editor.setAttribute("aria-invalid", String(!valid));
      panel.error.textContent = valid ? "" : bytes > 8192
        ? txt("任务超过 8192 字节，请缩短正文。", "Shorten the task to 8192 UTF-8 bytes.")
        : txt("请输入任务，不能只含空白或包含空字符。", "Enter a nonblank task without NUL characters.");
    }
    editor.oninput = update;
    update();
    editor.focus();
  }

  function render(detail, job, event, text, canApprove) {
    const original = canApprove ? job.chat.events.at(-1).task : job.chat.original_tasks?.[event.call];
    if (!original) return;
    const bar = el("div", "team-task-actions");
    const compare = action(txt("已编辑 · 对照原文", "Edited · Compare"), "team-path team-task-compare",
      () => open(detail, event, original));
    compare.setAttribute("aria-haspopup", "dialog");
    if (canApprove) {
      const edit = action(txt("编辑任务", "Edit task"), "team-path team-edit-task", () =>
        open(detail, event, original, task => {
          if (task !== event.task) TeamAccess.reset(detail);
          save(job, task);
          event.task = task;
          text.textContent = task;
          compare.hidden = task === original;
        }));
      edit.setAttribute("aria-haspopup", "dialog");
      edit.prepend(icon("edit"));
      bar.append(edit);
    }
    compare.hidden = event.task === original;
    bar.append(compare);
    detail.append(bar);
  }
  return {preview, render, save, validate, changes};
})();

if (typeof module !== "undefined") module.exports = TeamTaskEdit;
