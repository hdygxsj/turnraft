"use strict";

// Only an explicit save writes unsent text. Scope by the actual recipient,
// even when a team or a conversation keeps its ID after an edit.
const TeamDrafts = (() => {
  const pending = new Map();
  const saved = new Map();
  const bindings = new WeakMap();
  const conversations = new WeakMap();
  const target = (team, job = null, call = null, member = null, thread = null) => ({
    team: team.id,
    workspace: team.workspace,
    lead: team.lead,
    run: job?.id ?? null,
    call,
    member,
    thread,
  });
  const key = (t) =>
    JSON.stringify([t.team, t.workspace, t.lead, t.run, t.call, t.member, t.thread]);
  const label = (t) =>
    instanceName(t.member || t.lead) +
    " · " +
    (t.call
      ? txt("指派 #", "Assignment #") + t.call
      : t.run
        ? txt("主对话", "Lead chat")
        : txt("新对话", "New chat"));
  const list = () => teamRequest("drafts", { text: true });
  const drop = (item) => teamRequest("remove-draft", { id: item.id, version: item.version });
  const current = (t) => pending.get(key(t));
  const changed = () =>
    txt("草稿或接收方已变化，请重新打开草稿箱。", "Draft or recipient changed. Reopen Drafts.");
  const unavailable = () =>
    txt(
      "原会话或成员不可用，仍可在草稿箱复制文字。",
      "Original chat or member unavailable. You can still copy the text here.",
    );

  const sameRoute = (a, b) => JSON.stringify(a || []) === JSON.stringify(b || []);
  const identical = (a, b) => !!a && !!b && a.text === b.text && sameRoute(a.route, b.route);

  function update(t, name, text, route) {
    if (text || route.length) pending.set(key(t), { target: t, name, text, route: [...route], updated: Date.now() });
    else pending.delete(key(t));
  }

  // A successful send can only remove the exact snapshot that was saved
  // or restored in this window. Never delete an unseen or edited version.
  async function sent(t, text, route) {
    const k = key(t);
    const item = pending.get(k);
    if (item?.text.trim() !== text || !sameRoute(item.route, route)) return;
    pending.delete(k);
    const snapshot = saved.get(k);
    if (!identical(snapshot, item)) return;
    try {
      await drop(snapshot);
      if (saved.get(k) === snapshot) saved.delete(k);
    } catch {
      feedback(txt("消息已发送，本机草稿未删除。", "Sent. The saved draft could not be removed."));
    }
  }

  function preview(item) {
    const value = el("pre", "draft-text", item.text);
    value.tabIndex = 0;
    if (!item.route?.length) return value;
    const wrap = el("div");
    wrap.append(TeamRoute.summary(item.route), value);
    return wrap;
  }

  async function save(item, done) {
    if (!item?.text.trim()) return;
    const t = item.target;
    const d = sheet(txt("保存草稿到本机", "Save draft locally"));
    d.d.classList.add("draft-save");
    d.body.append(row(label(t), t.workspace), preview(item));
    if (new TextEncoder().encode(item.text).length > 32768) {
      d.error.textContent = txt(
        "请先将草稿缩短到 32 KiB 以内。",
        "Shorten this draft to 32 KiB or less.",
      );
      return;
    }
    let existing;
    try {
      existing = (await list()).drafts.find((s) => key(s.target) === key(t));
    } catch {
      d.error.textContent = txt("无法读取本机草稿。", "Cannot read local drafts.");
      return;
    }
    if (!d.d.open) return;
    if (existing && !identical(existing, item)) {
      const details = el("details");
      details.append(
        el("summary", "", txt("即将替换的已保存内容", "Saved text that will be replaced")),
        preview(existing),
      );
      d.body.append(details);
    }
    d.body.append(
      el(
        "p",
        "team-note",
        txt(
          "草稿以明文保存在本机。只保存这次内容，后续编辑需再次保存。请勿保存密钥。",
          "Stored as plain text on this device. Save again after edits. Keep secrets out of drafts.",
        ),
      ),
    );
    d.actions(
      existing ? txt("替换已保存草稿", "Replace saved draft") : txt("保存草稿", "Save draft"),
      async () => {
        try {
          if (current(t) !== item) throw Error("changed");
          const result = await teamRequest("save-draft", {
            id: t.team,
            run: t.run,
            call: t.call,
            target: t,
            text: item.text,
            ...(item.route?.length ? { route: item.route } : {}),
            version: existing?.version,
          });
          saved.set(key(t), { ...result, text: item.text, route: item.route });
          d.close();
          await done();
        } catch (err) {
          d.error.textContent = /changed|Invalid team|No assignment/i.test(String(err))
            ? changed()
            : txt(
                "无法保存。请检查本机目录权限和可用空间。",
                "Could not save. Check folder permissions and free space.",
              );
        }
      },
    );
  }

  function bind(box, team, t) {
    bindings.set(box, key(t));
    box.value = current(t)?.text ?? "";
    box.teamRoute = [...(current(t)?.route || [])];
    const control = button("", () => save(current(t), refresh));
    control.classList.add("draft-button");
    function refresh() {
      const same = identical(saved.get(key(t)), {text: box.value, route: box.teamRoute});
      control.disabled = !box.value.trim() || same;
      control.replaceChildren(icon(same ? "check" : "draft"));
      control.title = same
        ? txt("已保存到本机", "Saved locally")
        : txt("保存草稿到本机", "Save draft locally") + " · ⌘ / Ctrl + S";
      control.setAttribute("aria-label", control.title);
    }
    box.addEventListener("input", () => {
      update(t, team.name, box.value, box.teamRoute);
      refresh();
    });
    box.addEventListener("keydown", (e) => {
      if (!e.isComposing && (e.metaKey || e.ctrlKey) && e.key.toLowerCase() === "s") {
        e.preventDefault();
        if (!e.repeat) control.click();
      }
    });
    refresh();
    return control;
  }

  async function resume(item, drawer) {
    const t = item.target;
    if (item.version) {
      const latest = (await list()).drafts.find((s) => s.id === item.id);
      if (latest?.version !== item.version) throw Error(changed());
    }
    const data = await teamRequest("list");
    const team = data.teams.find((v) => v.id === t.team);
    if (
      !team ||
      team.workspace !== t.workspace ||
      team.lead !== t.lead
    )
      throw Error(unavailable());
    if (!drawer.d.open) return;
    await selectTeam(t.team, t.run);
    if (!drawer.d.open || toolPage !== "teams" || teamPage.id !== t.team || teamPage.run !== t.run)
      return;
    let box = area().querySelector(".team-input");
    let member;
    if (t.member) {
      const job = conversations.get(area().querySelector(".team-chat"));
      const e = job?.chat.events.find((v) => v.type === "delegate" && v.call === t.call);
      if (!e || e.to !== t.member || job.id !== t.run ||
          (!team.members.includes(t.member) && !job.chat.guests?.[t.member]))
        throw Error(unavailable());
      const thread =
        job.chat.codex_threads?.[t.call] ||
        job.chat.claude_threads?.[t.call]?.id ||
        job.chat.opencode_threads?.[t.call]?.id;
      if (thread !== t.thread || job.team.workspace !== t.workspace || job.team.lead !== t.lead)
        throw Error(unavailable());
      member = await viewMemberHistory(job, t.call, t.thread, t.member);
      box = member.d.querySelector(".member-input");
    }
    if (
      !drawer.d.open ||
      !box ||
      bindings.get(box) !== key(t) ||
      box.readOnly ||
      !box.getClientRects().length
    ) {
      member?.close();
      throw Error(unavailable());
    }
    if (item.version) saved.set(key(t), item);
    box.teamRoute = [...(item.route || [])];
    box.value = item.text;
    box.dispatchEvent(new Event("input", { bubbles: true }));
    const auto = area().querySelector(".team-compose input[type=checkbox]");
    if (auto) auto.checked = false;
    drawer.close();
    box.focus();
    box.setSelectionRange(box.value.length, box.value.length);
  }

  function confirmAction(title, item, actionLabel, fn) {
    const d = sheet(title);
    d.body.append(row(label(item.target), item.target.workspace), preview(item));
    d.actions(actionLabel, async () => {
      try {
        await fn();
        d.close();
      } catch (err) {
        d.error.textContent = String(err).includes(unavailable()) ? unavailable() : changed();
      }
    });
  }

  async function open() {
    const drawer = sheet(txt("草稿箱", "Drafts"));
    drawer.d.classList.add("team-drafts");
    async function render() {
      drawer.error.textContent = "";
      const items = new Map([...pending].filter(([, item]) => item.text.trim()));
      let disk = [];
      try {
        const data = await list();
        disk = data.drafts;
        if (data.unreadable)
          drawer.error.textContent = txt("部分草稿无法读取。", "Some drafts could not be read.");
      } catch {
        drawer.error.textContent = txt(
          "本机草稿不可用，仅显示本次打开的内容。",
          "Local drafts unavailable. Showing this session only.",
        );
      }
      if (!drawer.d.open) return;
      for (const item of disk) {
        if (identical(items.get(key(item.target)), item)) items.delete(key(item.target));
      }
      const rows = disk.concat([...items.values()]).sort((a, b) => b.updated - a.updated);
      drawer.body.replaceChildren();
      if (!rows.length)
        drawer.body.append(
          el(
            "p",
            "team-note",
            txt(
              "还没有草稿。输入消息后按 ⌘ / Ctrl + S 可保存到本机。",
              "No drafts yet. Type a message and press ⌘ / Ctrl + S to save it locally.",
            ),
          ),
        );
      for (const item of rows) {
        const t = item.target;
        const article = el("article", "team-draft");
        const title = el("strong", "", label(t));
        title.prepend(icon(teamClient(t.member || t.lead)));
        const state = item.version ? txt("已保存", "Saved") : txt("仅本次", "In memory");
        const time = el(
          "span",
          "desk-meta",
          state + " · " + date(item.updated) + " " + clock(item.updated),
        );
        const head = group(title, time);
        const hint = [item.name, t.workspace, t.run?.slice(0, 8)].filter(Boolean).join(" · ");
        const info = el("div", "draft-project", hint);
        info.title = hint;
        const text = preview(item);
        const edit = button(txt("继续编辑", "Continue editing"), async () => {
          const other = current(t);
          if (other && !identical(other, item))
            return confirmAction(
              txt("替换输入框里的内容？", "Replace the current text?"),
              other,
              txt("替换", "Replace"),
              () => resume(item, drawer),
            );
          await resume(item, drawer);
        });
        edit.classList.add("draft-resume");
        const copy = button(txt("复制", "Copy"), async () => {
          try {
            await navigator.clipboard.writeText(item.text);
            copy.textContent = txt("已复制", "Copied");
          } catch {
            const range = document.createRange();
            range.selectNodeContents(text.querySelector(".draft-text") || text);
            window.getSelection().removeAllRanges();
            window.getSelection().addRange(range);
            drawer.error.textContent = txt(
              "文字已选中，请按 ⌘ / Ctrl + C 复制。",
              "Text selected. Press ⌘ / Ctrl + C to copy.",
            );
          }
        });
        const remove = button(item.version ? txt("删除", "Delete") : txt("丢弃", "Discard"), () => {
          const same = identical(current(t), item);
          const title = !item.version
            ? txt("丢弃未保存的草稿？", "Discard unsaved draft?")
            : same
              ? txt(
                  "删除本机草稿并清空相同的输入？",
                  "Delete saved draft and clear matching input?",
                )
              : txt("删除本机草稿？", "Delete saved draft?");
          confirmAction(title, item, remove.textContent, async () => {
            if (item.version) {
              await drop(item);
              saved.delete(key(t));
            }
            if (same && identical(current(t), item)) {
              pending.delete(key(t));
              const active = area().querySelector(".team-input");
              if (active && bindings.get(active) === key(t) &&
                  identical({text: active.value, route: active.teamRoute}, item)) {
                active.teamRoute = [];
                active.value = "";
                active.dispatchEvent(new Event("input", { bubbles: true }));
                const auto = area().querySelector(".team-compose input[type=checkbox]");
                if (auto) auto.checked = false;
              }
            }
            await render();
          });
        });
        const tools = group(remove, copy);
        if (!item.version)
          tools.append(button(txt("保存到本机", "Save locally"), () => save(item, render)));
        tools.append(edit);
        article.append(head, info, text, tools);
        drawer.body.append(article);
      }
    }
    await render();
  }
  return { target, bind, sent, open, conversations };
})();
