"use strict";

// Only typing in the lead composer opens this chooser. Text alone is never
// parsed into a route on paste, restore, quote, submit or a bridge refresh.
const TeamMentions = (() => {
  function bind(box, candidates, append) {
    let popup, list, header, listener, observer;
    let active = -1, options = [], fragment, composing = false, start = null;
    const title = txt("点名或邀请子 Agent", "Assign or invite a subagent");
    box.setAttribute("aria-autocomplete", "list");
    box.setAttribute("aria-haspopup", "listbox");
    box.setAttribute("aria-description", txt("输入 @ 选择成员，回车添加到指派顺序。", "Type @ to choose a teammate. Enter adds a step to the order."));

    function close() {
      start = null;
      if (!popup) return;
      listener.abort();
      observer.disconnect();
      box.removeAttribute("aria-controls");
      box.removeAttribute("aria-activedescendant");
      popup.remove();
      popup = list = header = fragment = null;
      options = [];
      active = -1;
    }
    function valid() {
      return box.isConnected && !box.readOnly && !box.disabled && document.activeElement === box &&
        box.selectionStart === box.selectionEnd && !box.closest("[hidden],[inert]");
    }
    function place() {
      const rect = box.getBoundingClientRect();
      const panel = box.closest(".team-compose").getBoundingClientRect();
      const gap = 6, edge = 12;
      const above = panel.top - gap - edge;
      const below = innerHeight - panel.bottom - gap - edge;
      const up = above >= 270 || above >= below;
      const tight = Math.max(above, below) < 185;
      const anchor = tight ? rect : panel;
      const space = up ? anchor.top - gap - edge : innerHeight - anchor.bottom - gap - edge;
      popup.style.maxHeight = Math.min(360, space, innerHeight - edge * 2) + "px";
      popup.style.left = Math.max(edge, Math.min(panel.left, innerWidth - edge - popup.offsetWidth)) + "px";
      const top = up ? anchor.top - gap - popup.offsetHeight : anchor.bottom + gap;
      popup.style.top = Math.max(edge, Math.min(top, innerHeight - edge - popup.offsetHeight)) + "px";
    }
    function fit() {
      const panel = box.closest(".team-compose");
      const rect = panel.getBoundingClientRect();
      if (rect.top < 0 || rect.bottom > innerHeight)
        panel.scrollIntoView({block:"nearest", behavior:"instant"});
      place();
      highlight(active);
    }
    function highlight(index, scroll = true) {
      list.children[active]?.setAttribute("aria-selected", "false");
      active = index;
      const row = list.children[index];
      if (!row) {
        box.removeAttribute("aria-activedescendant");
        return;
      }
      row.setAttribute("aria-selected", "true");
      box.setAttribute("aria-activedescendant", row.id);
      if (!scroll) return;
      const top = row.offsetTop, bottom = top + row.offsetHeight;
      if (top < list.scrollTop) list.scrollTop = top;
      if (bottom > list.scrollTop + list.clientHeight) list.scrollTop = bottom - list.clientHeight;
    }
    function move(by) {
      for (let i = 1; i <= options.length; i++) {
        const index = (active + by * i + options.length) % options.length;
        if (!options[index].disabled) return highlight(index);
      }
    }
    function pick(index) {
      const item = options[index];
      if (composing || !item || item.disabled) return;
      const {start: from, end, term} = fragment;
      const now = valid() && TeamMentionModel.query(box.value, box.selectionStart);
      if (!now || now.start !== from || now.end !== end || now.term !== term || !append(item.id))
        return close();
      close();
      box.setRangeText("", from, end, "end");
      box.dispatchEvent(new Event("input", {bubbles: true}));
      box.focus({preventScroll:true});
      box.closest(".team-compose").scrollIntoView({block:"nearest"});
    }
    function open() {
      popup = el("div", "team-mentions");
      header = el("div", "team-mention-heading");
      header.setAttribute("role", "status");
      list = el("div", "team-mention-list");
      list.id = "team-mention-list";
      list.setAttribute("role", "listbox");
      list.setAttribute("aria-label", title);
      box.setAttribute("aria-controls", list.id);
      popup.append(header, list);
      popup.onmousedown = e => e.preventDefault();
      document.body.append(popup);
      listener = new AbortController();
      const {signal} = listener;
      document.addEventListener("pointerdown", e => {
        if (!popup.contains(e.target)) close();
      }, {signal, capture:true});
      document.addEventListener("scroll", e => {
        if (!popup.contains(e.target) && e.target !== box) {
          const rect = box.getBoundingClientRect();
          if (rect.bottom < 0 || rect.top > innerHeight) close();
          else place();
        }
      }, {signal, capture:true});
      window.addEventListener("resize", fit, {signal});
      window.addEventListener("blur", close, {signal});
      observer = new MutationObserver(() => { if (!valid()) close(); });
      observer.observe(document.body, {subtree:true, childList:true, attributeFilter:["disabled","readonly","hidden","inert"]});
    }
    function show(next) {
      if (!popup) open();
      fragment = next;
      start = next.start;
      const {choices, limit, warning} = candidates(box.teamRoute);
      options = TeamMentionModel.options(next.term, choices);
      active = -1;
      list.replaceChildren();
      const step = box.teamRoute.length + 1;
      const message = warning || (!choices.length ? txt("请安装客户端后刷新协作组", "Install a CLI, then refresh Teams")
        : !options.length ? txt("没有匹配的成员或客户端", "No matching agents")
        : txt("添加第 " + step + " 步", "Add step " + step) + " / " + limit);
      const hint = options.some(item => !item.disabled)
        ? txt("↑↓ 选择　↵ 添加　Esc 取消", "↑↓ Select　↵ Add　Esc Cancel")
        : txt("Esc 保留原文", "Esc Keep text");
      header.replaceChildren(el("span", "", message), el("span", "", hint));
      for (const [index, choice] of options.entries()) {
        const row = el("div", "team-mention-option");
        row.id = "team-mention-option-" + index;
        row.dataset.id = choice.id;
        row.setAttribute("role", "option");
        row.setAttribute("aria-selected", "false");
        row.setAttribute("aria-disabled", String(choice.disabled));
        const detail = el("small", "", choice.detail);
        if (choice.id.startsWith("+")) detail.prepend(icon("inviteAgent"));
        else if (choice.id.startsWith("@")) detail.prepend(icon("back"));
        row.append(icon(choice.client), el("span", "team-mention-name", choice.name),
          el("span", "team-mention-role", choice.role), detail);
        row.title = [choice.name, choice.role, choice.detail].filter(Boolean).join(" · ");
        row.onpointermove = () => {
          if (!choice.disabled && active !== index) highlight(index, false);
        };
        row.onclick = () => {
          if (list?.children[index] === row) pick(index);
        };
        list.append(row);
      }
      list.scrollTop = 0;
      active = options.findIndex(item => !item.disabled);
      fit();
    }

    function update(inserted) {
      if (start == null && !/^[@＠]/u.test(inserted || "")) return;
      if (!valid()) return close();
      const next = TeamMentionModel.query(box.value, box.selectionStart);
      if (!next || (next.start !== start && !/^[@＠]/u.test(inserted || ""))) return close();
      show(next);
    }
    box.addEventListener("compositionstart", () => { composing = true; });
    box.addEventListener("compositionend", e => {
      composing = false;
      update(e.data);
    });
    box.addEventListener("input", e => {
      if (composing || e.isComposing) return;
      if (!["insertText", "insertFromComposition", "deleteContentBackward"].includes(e.inputType))
        return close();
      update(e.data);
    });
    box.addEventListener("blur", () => { composing = false; close(); });
    box.addEventListener("selectionchange", () => {
      if (popup && !composing && (box.selectionStart !== fragment.end || box.selectionEnd !== fragment.end)) close();
    });
    box.addEventListener("keydown", e => {
      if (e.isComposing || e.keyCode === 229 || composing) {
        if ((e.ctrlKey || e.metaKey) && e.key === "Enter") e.preventDefault();
        return;
      }
      if (!popup) return;
      if (e.key === "Escape") {
        e.preventDefault();
        close();
      } else if (e.key === "Enter" && (e.ctrlKey || e.metaKey)) {
        e.preventDefault();
      } else if (e.key === "Enter" && !e.shiftKey && !e.altKey) {
        e.preventDefault();
        if (!e.repeat) pick(active);
      } else if ((e.key === "ArrowDown" || e.key === "ArrowUp") &&
          !e.shiftKey && !e.ctrlKey && !e.metaKey && !e.altKey) {
        e.preventDefault();
        move(e.key === "ArrowDown" ? 1 : -1);
      } else if (["Tab","ArrowLeft","ArrowRight","Home","End","PageDown","PageUp"].includes(e.key)) close();
    });
  }
  return {bind};
})();
