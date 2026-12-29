"use strict";

// Aggregate only counters the bridge attributed to this run. Never look up
// a private conversation to fill in a missing thread or to render a label.
const TeamUsage = (() => {
  const title = () => txt("群聊用量", "Team chat usage");

  function toggle(show) {
    const b = action("", "team-usage-toggle", show);
    b.append(icon("usage"), el("span", "", t("usage")));
    b.title = title();
    b.setAttribute("aria-label", title());
    b.setAttribute("aria-haspopup", "dialog");
    return b;
  }

  function status(code) {
    switch (code) {
      case "ok": return "";
      case "partial": return txt("仅读到部分记录", "Incomplete log");
      case "unlinked": return txt("未关联原生会话", "No linked thread");
      case "empty": return txt("无用量记录", "No token records");
      default: return txt("会话不可用", "Thread unavailable");
    }
  }

  function amount(data) {
    const cell = el("span", "team-usage-price", data.total ? money(data) : "—");
    if (data.total && data.cost_usd == null) cell.classList.add("unpriced");
    if (data.unpriced_tokens && data.cost_usd != null)
      cell.append(el("small", "", t("partial")));
    return cell;
  }

  function overview(data) {
    const head = el("div", "team-usage-total");
    const complete = data.threads.filter(row => row.status === "ok").length;
    const metric = (label, value) => {
      const col = el("div");
      col.append(el("span", "", label), value);
      head.append(col);
    };
    metric(txt("已记录 Token", "Recorded tokens"), el("strong", "", data.total ? number(data.total) : "—"));
    metric(t("cost"), amount(data));
    metric(txt("完整记录", "Complete logs"), el("strong", "", complete + " / " + data.threads.length));
    head.lastChild.title = txt("主会话和已执行的指派中，读到完整用量的数量", "Lead and executed assignments with readable usage records");
    return head;
  }

  function counters(data) {
    const list = el("dl", "team-usage-counts");
    for (const key of measures) {
      if (key === "other" && !data.other) continue;
      const pair = el("div");
      const label = {write: "writeCache", other: "otherTokens"}[key] || key;
      pair.append(el("dt", "", t(label)), el("dd", "", number(data[key])));
      list.append(pair);
    }
    return list;
  }

  function member(id, sum, rows, total, go) {
    const block = el("details", "team-usage-member");
    block.dataset.agent = id;
    const label = el("summary", "team-usage-grid");
    const who = el("span", "team-usage-name");
    const lead = rows[0].call == null;
    who.append(instanceBadge(id));
    const gaps = rows.filter(row => row.status !== "ok");
    let note = lead ? txt("主 Agent", "Lead") : txt(rows.length + " 次指派", rows.length === 1 ? "1 assignment" : rows.length + " assignments");
    if (gaps.length)
      note += " · " + (rows.length === 1 ? status(rows[0].status)
        : txt(gaps.length + " 项记录不全", gaps.length + " incomplete"));
    who.append(el("small", gaps.length ? "team-usage-gap" : "", note));
    const share = el("span", "team-usage-share");
    if (sum.total) {
      const meter = el("progress");
      meter.max = total;
      meter.value = sum.total;
      meter.setAttribute("aria-hidden", "true");
      const ratio = sum.total / total;
      const value = ratio < .001 ? "<0.1%" : ratio > .999 && ratio < 1 ? ">99.9%" : number(Math.round(ratio * 1000) / 10) + "%";
      share.append(meter, el("span", "", value));
    }
    label.append(who, share, el("span", "", sum.total ? number(sum.total) : "—"), amount(sum), icon("chevron"));
    block.append(label);
    const detail = el("div", "team-usage-detail");
    if (sum.total) detail.append(counters(sum));
    if (sum.unpriced_tokens) detail.append(el("p", "team-usage-gap", number(sum.unpriced_tokens) + txt(" Token 未计价", " unpriced tokens")));
    if (!lead) {
      for (const row of rows) {
        const link = action("", "team-usage-grid team-usage-jump", () => go(row));
        link.dataset.call = row.call;
        link.append(el("span", "", txt("查看指派 #", "View assignment #") + row.call),
          el("small", "team-usage-gap", status(row.status)),
          el("span", "", row.total ? number(row.total) : "—"), amount(row), icon("right"));
        detail.append(link);
      }
    } else if (!sum.total) {
      detail.append(el("p", "", txt("主 Agent 需有关联的原生 Codex 会话和本机用量记录。", "The lead needs a linked native Codex thread with local token records.")));
    }
    block.append(detail);
    return block;
  }

  function open(job, main, entries, jump) {
    const panel = sheet(title());
    const {d, body, error, bar} = panel;
    d.classList.add("team-usage");
    d.setAttribute("aria-label", title());
    const close = bar.querySelector("button");
    const refresh = action("", "icon", load);
    refresh.title = t("refresh");
    refresh.setAttribute("aria-label", refresh.title);
    refresh.append(icon("refresh"));
    const heading = d.querySelector("h2");
    const notice = el("span", "team-usage-notice");
    notice.setAttribute("role", "status");
    bar.replaceChildren(heading, notice, refresh, close);
    d.prepend(bar);
    const scope = el("p", "team-usage-scope");
    body.after(scope);
    let view = main.usageView, changed = false;
    function save() {
      return {expanded: new Set([...body.querySelectorAll("details[open]")].map(node => node.dataset.agent)), top: body.scrollTop};
    }
    function go(row) {
      const pos = entries.findIndex(({event}) =>
        event.type === "delegate" && event.call === row.call && event.to === row.agent);
      if (pos < 0 || !main.isConnected || toolPage !== "teams" || teamPage.run !== job.id) {
        error.textContent = txt("指派已变更，请重新打开用量。", "Assignments changed. Reopen usage.");
        return;
      }
      main.usageView = save();
      panel.close();
      jump(pos);
    }
    function render(data) {
      const head = el("div", "team-usage-grid team-usage-labels");
      head.append(el("span", "", txt("成员", "Member")), el("span", "", txt("用量占比", "Token share")),
        el("span", "", txt("Token", "Tokens")), el("span", "", t("cost")));
      const members = new Map();
      for (const row of data.threads) {
        if (!members.has(row.agent)) members.set(row.agent, []);
        members.get(row.agent).push(row);
      }
      const list = document.createDocumentFragment();
      for (const [id, sum] of aggregate(data.threads, "agent")) {
        const node = member(id, sum, members.get(id), data.total, go);
        node.open = !!view?.expanded.has(id);
        list.append(node);
      }
      body.replaceChildren(overview(data), head, list);
      scope.textContent = txt(
        "按关联会话全程统计，含私聊追问和外部续聊。费用按本地价表估算。",
        "Includes follow-ups and external turns in linked threads. Estimates use local rates.",
      );
      if (data.unpriced_tokens)
        scope.prepend(el("strong", "team-usage-gap", number(data.unpriced_tokens) + txt(" Token 未计价。", " unpriced tokens. ")));
      body.scrollTop = view?.top || 0;
    }
    async function load() {
      if (refresh.disabled) return;
      refresh.disabled = true;
      changed = false;
      error.textContent = "";
      if (body.childElementCount) view = save();
      notice.textContent = t("loading");
      body.setAttribute("aria-busy", "true");
      try {
        const data = await teamRequest("usage", {id:job.id});
        if (!d.open) return;
        render(data);
        notice.textContent = changed ? txt("群聊已更新，请刷新", "Chat changed. Refresh usage.") : "";
      } catch {
        notice.textContent = "";
        body.replaceChildren();
        scope.textContent = "";
        error.textContent = txt("无法读取群聊用量，请刷新重试。", "Could not read chat usage. Refresh to try again.");
      } finally {
        refresh.disabled = false;
        body.removeAttribute("aria-busy");
      }
    }
    // The transcript may be rebuilt by polling. Never navigate via a stale
    // DOM node or trigger repeated local scans on a busy conversation.
    d.updateUsage = (next, host, history, navigate) => {
      if (next.id !== job.id) return panel.close();
      if (next.version !== job.version || next.desktop_stamp !== job.desktop_stamp) {
        changed = true;
        notice.textContent = txt("群聊已更新，请刷新", "Chat changed. Refresh usage.");
      }
      job = next;
      main = host;
      entries = history;
      jump = navigate;
    };
    load();
  }
  return {open, toggle};
})();
