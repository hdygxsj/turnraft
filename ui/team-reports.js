"use strict";

// Keep references in the review, never copies of report text. The backend
// resolves the selected calls against the same version again at approval.
const TeamReports = (() => {
  const limit = 32 * 1024;
  const numbers = ids => ids.map(id => "#" + id).join(txt("、", ", "));
  const bytes = list => list.reduce((total, item) =>
    total + new TextEncoder().encode(item.text).length, 0);

  function prior(events, index) {
    const reports = [];
    for (let i = index - 1; i > 0 && events[i].type !== "user"; i--) {
      const report = events[i], task = events[i - 1];
      if (report.type === "report" && task.type === "delegate" && typeof report.text === "string" &&
          task.call === report.call && task.to === report.from && report.text.trim())
        reports.unshift(report);
    }
    return reports;
  }

  function repliesTo(chat, choices, member) {
    const requests = new Set(), replies = new Map();
    for (const {call, from} of choices) {
      const source = chat.help_for?.[call];
      if (from !== member && requests.has(source)) replies.set(call, source);
      if (from === member && chat.help_requests?.[call]) requests.add(call);
    }
    return replies;
  }

  function show(event, reports, suggested, selected, replies, apply) {
    const title = apply ? txt("附带报告", "Attach reports") : txt("已授权附带的报告", "Approved attachments");
    const panel = sheet(title);
    panel.d.classList.add("team-reports");
    panel.d.setAttribute("aria-label", title);
    const target = group(el("span", "", txt("接收人", "Recipient")), instanceBadge(event.to));
    target.classList.add("team-reports-recipient");
    panel.body.append(target, el("p", "team-reports-task", event.task));
    const picked = new Set(selected);
    const status = el("small");
    status.setAttribute("role", "status");

    function update() {
      const count = picked.size;
      const size = bytes(reports.filter(r => picked.has(r.call)));
      const over = size > limit;
      panel.error.textContent = over
        ? txt("报告正文合计超过 32 KiB，请减少选择。", "Reports exceed 32 KiB. Select fewer reports.")
        : "";
      status.textContent = txt("已选 " + count + " 份", count + " selected") +
        " · " + size.toLocaleString() + " B / 32 KiB";
      const save = panel.bar.querySelector(".primary");
      save.disabled = over;
      save.textContent = count ? txt("应用选择", "Apply selection") : txt("不附带报告", "Attach none");
    }
    for (const report of reports) {
      const {call, from, text} = report;
      const section = el("section", "team-report-source");
      const heading = group(el("span", "", "#" + call), instanceBadge(from));
      if (replies.has(call))
        heading.append(el("small", "team-return-marker", txt("回应这位成员的求助 #", "Answers this member’s request #") + replies.get(call)));
      if (suggested.includes(call))
        heading.append(el("small", "", txt("主 Agent 建议", "Suggested by lead")));
      if (apply) {
        const choose = tick(heading, picked.has(call), checked => {
          if (checked) picked.add(call);
          else picked.delete(call);
          update();
        });
        choose.querySelector("input").value = String(call);
        section.append(choose);
      } else section.append(heading);
      const body = el("p", "team-report-body", text);
      body.dir = "auto";
      body.tabIndex = 0;
      section.append(body);
      panel.body.append(section);
    }
    if (!apply) return;
    panel.body.append(el("p", "team-note", txt(
      "确认指派后，勾选的报告全文会交给这位成员，可能发往其模型服务商。",
      "Approving the assignment shares the full selected reports with this member and potentially its provider.",
    )));
    panel.actions(txt("应用选择", "Apply selection"), () => {
      const chosen = reports.filter(r => picked.has(r.call));
      if (bytes(chosen) > limit) return update();
      apply(chosen.map(r => r.call));
      panel.close();
    });
    panel.bar.prepend(status);
    panel.error.setAttribute("role", "alert");
    update();
    panel.body.querySelector("input").focus({preventScroll: true});
  }

  function render(detail, chat, index, selection) {
    const event = chat.events[index];
    const requested = chat.report_requests?.[event.call] || [];
    const approved = chat.shared_reports?.[event.call] || [];
    if (!selection && !approved.length && !requested.length) return;
    const choices = prior(chat.events, index);
    if (!choices.length) return;
    const replies = repliesTo(chat, choices, event.to);
    const bar = el("div", "team-attachments");
    const open = action("", "team-path", () => {
      if (!selection) {
        const sources = approved.map(call => choices.find(r => r.call === call));
        if (sources.some(r => !r)) return feedback(txt("找不到原报告。", "Original report unavailable."));
        return show(event, sources, requested, approved, replies);
      }
      show(event, choices, requested, selection, replies, ids => {
        if (!detail.isConnected) throw Error(txt("指派已更新，请重新选择。", "The assignment changed. Choose reports again."));
        selection.splice(0, selection.length, ...ids);
        draw();
      });
    });
    open.setAttribute("aria-haspopup", "dialog");
    function draw() {
      bar.replaceChildren();
      if (selection || approved.length) {
        const label = !selection ? txt("已授权附带报告 ", "Approved reports ") + numbers(approved)
          : selection.length ? txt("将附带报告 ", "Attaching reports ") + numbers(selection) + txt(" · 编辑", " · Edit")
          : txt("附带报告", "Attach reports");
        open.replaceChildren(icon("paperclip"), label);
        bar.append(open);
      }
      if (requested.length) bar.append(el("small", "",
        txt("主 Agent 建议 ", "Lead suggested ") + numbers(requested) +
        ((selection || approved).length ? "" : selection ? txt(" · 尚未选择", " · None selected") : txt(" · 未附带", " · None attached"))));
    }
    draw();
    detail.append(bar);
  }
  return {render, prior, bytes, numbers, repliesTo};
})();
if (typeof module !== "undefined") module.exports = TeamReports;
