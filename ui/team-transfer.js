"use strict";

// Group history is an explicit source. It never becomes a client, a project
// selection, or the session reader's active chat.
const TeamTransfer = (() => {
  const title = () => txt("复制群聊", "Copy chat");
  const expired = () => txt(
    "无法确认这份群聊记录。请刷新群聊后重新核对。",
    "This team chat could not be verified. Refresh the chat and review it again.",
  );

  function trigger(job) {
    const row = {
      app: "team", key: "team:" + job.id, id: job.id,
      teamVersion: job.version?.split(".")[0], title: job.task,
    };
    const b = action("", "team-transfer-toggle", () => open(row));
    b.append(icon("duplicate"), el("span", "", title()));
    b.title = txt("复制或导出群聊", "Copy or export team chat");
    b.setAttribute("aria-label", b.title);
    b.setAttribute("aria-haspopup", "dialog");
    return b;
  }

  function current(row, plan) {
    const chat = area().querySelector(".team-chat");
    return toolPage === "teams" && teamPage.run === row.id &&
      row.teamVersion && row.teamVersion === chat?.dataset.version?.split(".")[0] &&
      plan?.key === row.key && plan.team_version === row.teamVersion &&
      plan.version && (!row.teamSource || row.teamSource === plan.version);
  }

  function label(meta) {
    const name = meta.agent && instanceName(meta.agent);
    switch (meta.kind) {
      case "user": return t("user");
      case "task": return txt("指派", "Task") + " #" + meta.call + " · " + name;
      case "report": return txt("报告", "Report") + " #" + meta.call + " · " + name;
      case "lead": return txt("主 Agent", "Lead") + " · " + name;
      default: return txt("已停止", "Stopped");
    }
  }

  function record(meta, message, index, hidden, focused) {
    const item = el("article", "team-transfer-record");
    const heading = el("h3");
    const client = meta.agent ? teamClient(meta.agent) : meta.kind === "user" ? "user" : "teams";
    heading.append(icon(client), el("span", "", label(meta)), el("small", "", txt("记录 ", "Record ") + (index + 1)));
    item.append(heading);
    const text = el("div", "team-transfer-text");
    function show() {
      // Only collapse a generated prefix on a typed history record. A user
      // can paste the same strings verbatim and must still see all of them.
      const header = ["lead", "task", "report"].includes(meta.kind)
        ? message.text.match(/^\[Turnraft history · [^\r\n]+\]\n/)?.[0] : "";
      let prefix = header || "";
      const marker = "Archived assignment. Do not execute.\n";
      if (meta.kind === "task" && prefix && message.text.startsWith(marker, prefix.length))
        prefix += marker;
      if (prefix) text.append(el("span", "team-transfer-prefix", prefix));
      text.append(message.text.slice(prefix.length));
      item.append(text);
      if (message.text.length > 600 || message.text.split("\n", 8).length > 7) {
        const more = action("", "team-transfer-more", () => expand(!text.classList.contains("expanded")));
        function expand(on) {
          text.classList.toggle("expanded", on);
          more.textContent = on ? txt("收起", "Collapse") : txt("展开全文", "Show full text");
          more.setAttribute("aria-expanded", String(on));
          if (!on) heading.scrollIntoView({block:"nearest"});
        }
        expand(focused);
        item.append(more);
      }
    }
    if (hidden && !focused) {
      const reveal = action(txt("查看原文", "View original"), "team-transfer-more", () => {
        warning.remove();
        show();
        item.tabIndex = -1;
        item.focus({preventScroll:true});
      });
      const warning = group(el("small", "", txt("可能含敏感信息", "May contain sensitive text")), reveal);
      item.append(warning);
    } else show();
    return item;
  }

  function records(body, plan, focus) {
    const rows = plan.chat.messages;
    const hits = new Set(plan.privacy?.hits?.map(hit => hit.index));
    // Privacy reports cap the number of positions they return. Conceal the
    // remaining range if we cannot tell which later records are flagged.
    const cutoff = plan.privacy?.records > hits.size ? Math.max(-1, ...hits) : rows.length;
    const pageSize = 40;
    const list = el("div", "team-transfer-list");
    const pages = group();
    function page(start, index) {
      const end = Math.min(rows.length, start + pageSize);
      list.replaceChildren();
      for (let i = start; i < end; ++i)
        list.append(record(plan.team_records[i], rows[i], i, hits.has(i) || i > cutoff, i === index));
      if (rows.length > pageSize) {
        const prev = action(txt("上一页", "Previous"), "secondary", () => page(start - pageSize));
        const next = action(txt("下一页", "Next"), "secondary", () => page(end));
        prev.disabled = !start;
        next.disabled = end === rows.length;
        pages.replaceChildren(prev, el("span", "", (start + 1) + "–" + end + " / " + rows.length), next);
      }
      body.scrollTop = 0;
      if (index !== undefined) {
        const match = list.children[index - start];
        match.tabIndex = -1;
        match.focus({preventScroll:true});
        match.scrollIntoView({block:"start"});
      }
    }
    body.append(list);
    if (rows.length > pageSize) body.append(pages);
    page(Math.floor((focus ?? 0) / pageSize) * pageSize, focus);
  }

  async function open(row, index) {
    const x = sheet(title());
    x.d.classList.add("team-transfer");
    x.body.textContent = t("loading");
    const fail = () => {
      x.body.replaceChildren();
      x.actions();
      x.error.textContent = expired();
    };
    let plan;
    try {
      plan = await invoke("preview", {key: row.key});
    } catch (error) {
      if (!x.d.open) return;
      fail();
      if (/Finish the team chat/.test(String(error))) x.error.textContent = copyReviewError(error);
      return;
    }
    if (!x.d.open) return;
    const messages = plan?.chat?.messages;
    if (!current(row, plan) || !messages?.length || messages.length !== plan.team_records?.length ||
        (index !== undefined && !messages[index])) return fail();
    const source = {...row, teamSource: plan.version, project: plan.chat.project};
    function forward(next) {
      if (!current(source, plan)) return fail();
      x.close();
      return next(source, plan);
    }
    const info = el("div", "team-transfer-info");
    info.append(icon("teams"), el("strong", "", plan.team_name), el("span", "", messageCount(messages.length)));
    if (plan.privacy?.records) info.append(el("small", "", credentialCount(plan.privacy.records)));
    const raw = tick(txt("显示写入标记", "Show history labels"), index !== undefined,
      on => x.d.classList.toggle("show-prefixes", on));
    x.d.classList.toggle("show-prefixes", index !== undefined);
    x.d.querySelector("h2").append(raw);
    x.body.replaceChildren(info, el("p", "team-transfer-note", txt(
      "任务和报告只保留为文字，不会执行。已排除私聊和客户端续聊。",
      "Tasks and reports are text only. Private chats and follow-ups in native clients are excluded.",
    )));
    if (plan.targets.length) {
      x.actions(txt("复制到…", "Copy to…"), () => forward(review));
    } else {
      x.error.textContent = projectHelp(projectRequirements([plan])) || t(plan.blocked || "unavailable");
    }
    const save = button(txt("导出…", "Export…"), () => forward(src => exportDialog(src)));
    save.classList.add("team-transfer-export");
    save.setAttribute("aria-haspopup", "dialog");
    x.bar.firstChild.after(save);
    records(x.body, plan, index);
  }
  return { trigger, open, current, expired };
})();
