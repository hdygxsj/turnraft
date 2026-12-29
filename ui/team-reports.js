"use strict";

// Keep references in the review, never copies of report text. The backend
// resolves the selected calls against the same version again at approval.
const TeamReports = (() => {
  const limit = 32 * 1024;
  const number = id => typeof id === "number" ? id : id.call;
  const numbers = ids => ids.map(id => "#" + number(id) +
    (typeof id === "number" ? "" : txt("（节选）", " (excerpt)"))).join(txt("、", ", "));
  const bytes = list => list.reduce((total, item) =>
    total + new TextEncoder().encode(item.text).length, 0);

  // A textarea uses UTF-16 and normalizes line endings. The bridge indexes
  // Unicode scalar values in the unmodified report, including both CR and LF.
  function fromEditor(text, start, end) {
    if (!Number.isInteger(start) || !Number.isInteger(end) || start < 0 || start >= end) return null;
    let first, point = 0, offset = 0;
    for (let i = 0; i < text.length && offset < end;) {
      if (offset === start) first = point;
      const width = text.codePointAt(i) > 0xffff ? 2 : 1;
      const crlf = text[i] === "\r" && text[i+1] === "\n";
      offset += width;
      i += width + Number(crlf);
      point += 1 + Number(crlf);
    }
    return first !== undefined && offset === end ? {start:first, end:point} : null;
  }

  // Avoid splitting the entire report into an array on each selection change.
  function sourceOffsets(text, range) {
    if (!Number.isInteger(range?.start) || !Number.isInteger(range.end) ||
        range.start < 0 || range.start >= range.end || range.end > text.length) return null;
    let start, offset = 0, point = 0;
    for (const char of text) {
      if (point === range.start) start = offset;
      offset += char.length;
      if (++point === range.end) return [start, offset];
    }
    return null;
  }

  function toEditor(text, range) {
    return sourceOffsets(text, range)?.map(edge => text.slice(0, edge).replace(/\r\n/g, "\n").length);
  }

  function excerpt(text, range) {
    const edges = sourceOffsets(text, range);
    if (!edges) return null;
    const part = text.slice(...edges);
    return part.trim() ? part : null;
  }

  // A damaged receipt must never silently expand an excerpt into a full report.
  function receipt(chat, target, choices) {
    const ids = chat.shared_reports?.[target] ?? [];
    if (!Array.isArray(ids) || new Set(ids).size !== ids.length) return null;
    const record = value => value !== null && typeof value === "object" && !Array.isArray(value);
    const ledger = chat.report_excerpts === undefined ? {} : chat.report_excerpts;
    if (!record(ledger)) return null;
    const ranges = Object.hasOwn(ledger, target) ? ledger[target] : {};
    if (!record(ranges)) return null;
    if (Object.keys(ranges).some(key => !ids.some(id => String(id) === key))) return null;
    const selection = [];
    for (const call of ids) {
      const source = choices.find(r => r.call === call);
      if (!source) return null;
      if (!Object.hasOwn(ranges, call)) selection.push(call);
      else {
        const range = ranges[call];
        if (!record(range) || Object.keys(range).length !== 2 || excerpt(source.text, range) === null) return null;
        selection.push({call, start: range.start, end: range.end});
      }
    }
    return selection;
  }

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

  function pickExcerpt(event, report, range, apply) {
    const title = txt("选取报告片段", "Select a report excerpt");
    const panel = sheet(title);
    panel.d.classList.add("team-excerpt");
    panel.d.setAttribute("aria-label", title);
    const text = el("textarea", "desk-editor");
    text.setAttribute("aria-label", txt("报告原文", "Original report"));
    text.readOnly = true;
    text.spellcheck = false;
    text.dir = "auto";
    text.value = report.text;
    panel.body.append(group(el("small", "", "#" + report.call), instanceBadge(report.from),
      icon("arrow"), instanceBadge(event.to)), text);
    const status = el("small");
    status.setAttribute("role", "status");
    function read() {
      const selected = fromEditor(report.text, text.selectionStart, text.selectionEnd);
      const part = selected && excerpt(report.text, selected);
      const size = part ? bytes([{text: part}]) : 0;
      status.textContent = !size ? txt("在原文中选中要附带的文字", "Select text to attach")
        : txt("已选 ", "Selected ") + size.toLocaleString() + " B / 32 KiB";
      const over = size > limit;
      panel.error.textContent = over ? txt("片段超过 32 KiB，请缩短选择。", "Select a shorter excerpt, up to 32 KiB.") : "";
      panel.bar.querySelector(".primary").disabled = !size || over;
      return size && !over ? selected : null;
    }
    panel.actions(txt("使用片段", "Use excerpt"), () => {
      const selected = read();
      if (!selected) return;
      apply({call: report.call, ...selected});
      panel.close();
    });
    panel.bar.prepend(status);
    for (const type of ["select", "keyup", "pointerup", "selectionchange"]) text.addEventListener(type, read);
    text.focus();
    text.setSelectionRange(...(toEditor(report.text, range) ?? [0, 0]));
    read();
  }

  function show(event, reports, suggested, selected, replies, apply) {
    const title = apply ? txt("附带报告", "Attach reports") : txt("已授权附带的报告", "Approved attachments");
    const panel = sheet(title);
    panel.d.classList.add("team-reports");
    panel.d.setAttribute("aria-label", title);
    const target = group(el("span", "", txt("接收人", "Recipient")), instanceBadge(event.to));
    target.classList.add("team-reports-recipient");
    panel.body.append(target, el("p", "team-reports-task", event.task));
    const picked = new Set(selected.map(number));
    const clips = new Map(selected.filter(id => typeof id !== "number").map(id => [id.call, id]));
    const content = r => clips.has(r.call) ? excerpt(r.text, clips.get(r.call)) : r.text;
    const chosen = () => reports.filter(r => picked.has(r.call));
    const total = () => bytes(chosen().map(r => ({text: content(r)})));
    const status = el("small");
    status.setAttribute("role", "status");

    function update() {
      const count = picked.size;
      const size = total();
      const over = size > limit;
      panel.error.textContent = over
        ? txt("合计超过 32 KiB，请选取片段或减少报告。", "Over 32 KiB. Choose excerpts or fewer reports.")
        : "";
      status.textContent = txt("已选 " + count + " 份", count + " selected") +
        " · " + size.toLocaleString() + " B / 32 KiB";
      const save = panel.bar.querySelector(".primary");
      save.disabled = over;
      save.textContent = count ? txt("应用选择", "Apply selection") : txt("不附带报告", "Attach none");
    }
    for (const report of reports) {
      const {call, from} = report;
      const section = el("section", "team-report-source");
      const heading = group(el("span", "", "#" + call), instanceBadge(from));
      if (replies.has(call))
        heading.append(el("small", "team-return-marker", txt("回应这位成员的求助 #", "Answers this member’s request #") + replies.get(call)));
      if (suggested.includes(call))
        heading.append(el("small", "", txt("主 Agent 建议", "Lead suggestion")));
      const mode = el("small", "team-report-mode");
      heading.append(mode);
      const body = el("p", "team-report-body");
      body.dir = "auto";
      body.tabIndex = 0;
      const actions = group();
      actions.classList.add("team-report-actions");
      function preview() {
        const clipped = clips.has(call);
        mode.textContent = clipped ? txt("节选", "Excerpt") : "";
        mode.hidden = !clipped;
        body.textContent = content(report);
        body.scrollTop = 0;
        section.classList.toggle("team-report-clipped", clipped);
      }
      if (apply) {
        const choose = tick(heading, picked.has(call), checked => {
          if (checked) picked.add(call);
          else picked.delete(call);
          update();
        });
        const checkbox = choose.querySelector("input");
        checkbox.value = String(call);
        const pick = action("", "team-path team-report-pick", () => {
          pickExcerpt(event, report, clips.get(call), range => {
            clips.set(call, range);
            checkbox.checked = true;
            picked.add(call);
            redraw();
            update();
          });
        });
        pick.setAttribute("aria-haspopup", "dialog");
        const whole = action(txt("改回全文", "Use full report"), "team-path team-report-whole", () => {
          clips.delete(call);
          // Expanding the preview never authorizes the full report.
          checkbox.checked = false;
          picked.delete(call);
          redraw();
          update();
          checkbox.focus();
        });
        function redraw() {
          preview();
          whole.hidden = !clips.has(call);
          pick.textContent = clips.has(call) ? txt("调整片段", "Adjust excerpt") : txt("选取片段", "Select excerpt");
          for (const b of [pick, whole]) b.setAttribute("aria-label", b.textContent + " · #" + call);
        }
        actions.append(whole, pick);
        section.append(group(choose, actions), body);
        redraw();
      } else {
        section.append(heading, body);
        preview();
      }
      panel.body.append(section);
    }
    if (!apply) return;
    panel.body.append(el("p", "team-note", txt(
      "确认指派后，勾选的全文或片段会交给这位成员，可能发往其模型服务商。",
      "The member and its provider may receive the selected text after approval.",
    )));
    panel.actions(txt("应用选择", "Apply selection"), () => {
      if (total() > limit) return update();
      apply(chosen().map(r => clips.get(r.call) ?? r.call));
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
    const ids = chat.shared_reports?.[event.call] || [];
    if (!selection && !ids.length && !requested.length) return;
    const choices = prior(chat.events, index);
    if (!choices.length) return;
    const approved = receipt(chat, event.call, choices);
    if (!selection && !approved) {
      detail.append(el("p", "problem", txt("无法核对报告授权范围。", "Could not verify the approved report selection.")));
      return;
    }
    const replies = repliesTo(chat, choices, event.to);
    const bar = el("div", "team-attachments");
    const open = action("", "team-path", () => {
      if (!selection) {
        const sources = ids.map(call => choices.find(r => r.call === call));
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
  return {render, prior, bytes, numbers, repliesTo, fromEditor, toEditor, excerpt, receipt};
})();
if (typeof module !== "undefined") module.exports = TeamReports;
