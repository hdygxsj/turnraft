"use strict";

// The original member thread is private. A helper's report only enters its
// composer on an explicit click, and follows the normal review before sending.
const TeamReturn = (() => {
  function recipient(chat, requester) {
    if (!requester || chat.dismissed?.includes(requester.member) || chat.write_once?.includes(requester.call)) return null;
    const {call, member} = requester;
    const client = member.split(":")[0];
    const link = client === "codex" ? {id: chat.codex_threads?.[call], write: chat.codex_permissions?.[call]}
      : client === "claude" ? chat.claude_threads?.[call]
      : client === "opencode" ? chat.opencode_threads?.[call] : null;
    return link?.id ? link : null;
  }

  function combine(existing, text) {
    if (existing === text || existing.endsWith("\n\n" + text)) return {duplicate: true};
    const next = existing ? existing + "\n\n" + text : text;
    return new TextEncoder().encode(next).length > 32768 ? {over: true} : {next};
  }

  function insert(panel, draft, current) {
    const box = panel.d.querySelector(".member-input");
    const available = () => panel.d.open && box && !box.closest(".member-compose").hidden
      && !panel.d.dataset.busy && current();
    if (!available()) return;
    const existing = box.value;
    const {duplicate, over, next} = combine(existing, draft.text);
    const source = txt("来自指派 #", "From assignment #") + draft.report_call + " · " +
      instanceName(draft.from) + (draft.excerpt ? txt(" · 节选", " · Excerpt") : "");
    const note = panel.body.querySelector(".team-note");
    if (over) {
      panel.error.textContent = txt(
        "追加后超过 32 KiB，已保留原草稿。请返回群聊选取较短的片段。",
        "Adding this exceeds 32 KiB. Your draft is unchanged. Select a shorter excerpt in Teams.",
      );
      return;
    }
    function fill() {
      if (!available() || box.value !== existing)
        throw Error(txt("草稿或接收方已更新，请重新核对。", "Draft or recipient changed. Review again."));
      if (!duplicate) {
        box.value = next;
        box.dispatchEvent(new Event("input", {bubbles: true}));
      }
      panel.d.classList.add("member-return");
      note.textContent = source + txt(" · 仅加入私聊草稿，尚未发送", " · Private draft only. Not sent.");
      note.setAttribute("role", "status");
      box.focus();
      const start = duplicate ? existing.length - draft.text.length : next.length - draft.text.length;
      box.setSelectionRange(start, start);
      if (!start) box.scrollTop = 0;
      box.scrollIntoView({block: "nearest"});
      const clear = () => {
        if (box.value) return;
        box.removeEventListener("input", clear);
        panel.d.classList.remove("member-return");
        note.textContent = "";
      };
      box.addEventListener("input", clear);
    }
    if (!existing || duplicate) return fill();
    const confirm = sheet(txt("保留已有私聊草稿", "Keep the existing private draft"));
    confirm.d.classList.add("member-return-append");
    confirm.body.append(
      group(instanceBadge(draft.member), el("small", "", "#" + draft.call)),
      el("p", "team-task-copy", existing),
      el("strong", "", source),
      el("p", "team-task-copy", draft.text),
    );
    confirm.actions(txt("追加到草稿", "Append to draft"), () => {
      fill();
      confirm.close();
    });
    confirm.bar.querySelector(".secondary").focus();
  }

  function render(detail, job, event, requester, report) {
    const link = recipient(job.chat, requester);
    if (!link) return;
    const label = txt("交回 ", "Return to ") + instanceName(requester.member);
    const button = action(label, "team-path team-return", async () => {
      const current = () => detail.isConnected && !!teamComposer(job);
      if (button.disabled || !current()) return;
      const selection = window.getSelection();
      const partial = selection && !selection.isCollapsed;
      if (partial && (!report.contains(selection.anchorNode) || !report.contains(selection.focusNode) ||
          selection.rangeCount !== 1 || !selection.toString().trim()))
        return feedback(txt("请只选中这份报告里的内容，或清除选择后交回全文。", "Select text in this report only, or clear your selection for the full report."));
      const options = {id: job.id, call: event.call, version: job.version, language: zh ? "zh" : "en"};
      if (partial) options.excerpt = selection.toString();
      button.disabled = true;
      try {
        const draft = await teamRequest("return-report", options);
        if (!current() || document.querySelector("dialog[open]")) return;
        if (draft.member !== requester.member || draft.call !== requester.call ||
            draft.report_call !== event.call || draft.from !== event.to ||
            draft.thread_id !== link.id || (link.write != null && draft.write !== link.write) ||
            draft.excerpt !== !!partial || typeof draft.text !== "string" || !draft.text.trim())
          throw Error("Report changed");
        const panel = await viewMemberHistory(job, draft.call, draft.thread_id, draft.member);
        insert(panel, draft, current);
      } catch (error) {
        if (!current()) return;
        feedback(String(error).includes("Report draft too long")
          ? txt("草稿超过 32 KiB，请先在报告中选取需要的片段。", "Draft exceeds 32 KiB. Select a shorter excerpt in the report.")
          : txt("无法交回这份报告。请刷新并检查原成员会话、权限和选中的内容。", "Could not prepare a draft. Refresh and check the original thread, permissions and selection."));
      } finally {
        button.disabled = false;
      }
    });
    button.onmousedown = e => e.preventDefault();
    button.setAttribute("aria-haspopup", "dialog");
    button.title = txt("将报告或选中片段放进求助者的原会话草稿", "Draft the report or selected excerpt in the requester's original thread");
    button.append(icon("arrow"));
    detail.append(button);
  }
  return {render, recipient, combine};
})();

if (typeof module !== "undefined") module.exports = TeamReturn;
