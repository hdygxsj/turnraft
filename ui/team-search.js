"use strict";

// Global chat search reads Turnraft events once per submitted query. Keep
// results local to the open sheet. Only the return link carries a filter
// snapshot, and reopening it rechecks the underlying records.
const TeamSearch = (() => {
  const title = () => txt("搜索群聊", "Search team chats");
  const size = 30;

  function locate(entries, hit) {
    const index = entries.findIndex(entry => !entry.external && entry.index === hit.event);
    if (index < 0 || !hit.matched || !Number.isSafeInteger(hit.start) || hit.start < 0) return null;
    const {event, report, help} = entries[index];
    let field = hit.field, value;
    if (field === "user" || field === "reply") {
      if (field !== event.type) return null;
      field = "text";
      value = event.text;
    } else {
      if (event.type !== "delegate" || event.call !== hit.call || event.to !== hit.member) return null;
      if (field === "task") value = event.task;
      if (field === "report") value = report;
      if (field === "helpRole") value = help?.role;
      if (field === "helpTask") value = help?.task;
    }
    const start = hit.start - hit.before.length;
    if (!value || start < 0 || !value.startsWith(hit.before + hit.matched + hit.after, start)) return null;
    return {index, field, value, offset:hit.start, match:hit.matched};
  }

  function teamOptions(teams, jobs) {
    const groups = new Map();
    for (const job of jobs) {
      if (job.chat && !groups.has(job.team)) groups.set(job.team, job.name);
    }
    const active = new Map(teams.map(team => [team.id, team]));
    const labels = [...groups].map(([id, name]) => [id, active.get(id)?.name || name]);
    const counts = new Map(), prefixes = new Set(), repeated = new Set();
    for (const [id, name] of labels) {
      counts.set(name, (counts.get(name) || 0) + 1);
      const prefix = id.slice(0,8);
      if (prefixes.has(prefix)) repeated.add(prefix);
      prefixes.add(prefix);
    }
    return [["",txt("全部协作组","All teams")], ...labels.map(([id, name]) => {
      const team = active.get(id);
      const prefix = id.slice(0,8);
      if (counts.get(name) > 1) name += " · " + (repeated.has(prefix) ? id : prefix);
      if (!team) name += txt("（已删除）"," (deleted)");
      return [id, name];
    })];
  }

  function trigger(teams, jobs) {
    const options = teamOptions(teams, jobs);
    const open = action("", "team-search-open", () => show(options));
    open.append(icon("find"), title());
    open.setAttribute("aria-haspopup", "dialog");
    return open;
  }

  function resultRow(hit, open, teamLabel) {
    const labels = {
      user:txt("你的消息","You"), reply:txt("主 Agent 回复","Lead reply"),
      report:txt("报告","Report"), task:txt("任务","Task"),
      helpRole:txt("需要的专长","Requested role"), helpTask:txt("求助","Help request"),
    };
    const row = action("", "team-search-row", () => open(hit));
    const meta = el("span","team-search-meta");
    if (hit.field === "user") meta.append(icon("user"));
    else meta.append(instanceBadge(hit.member || hit.lead));
    meta.append(el("span","",labels[hit.field] + (hit.call ? " #" + hit.call : "")));
    const time = el("time","",date(hit.updated));
    time.title = txt("对话更新于 ","Chat updated ") + date(hit.updated) + " " + clock(hit.updated);
    meta.append(time);
    const excerpt = el("span","team-search-excerpt");
    if (hit.start > hit.before.length) excerpt.append("…");
    excerpt.append(hit.before,el("mark","reader-match",hit.matched),hit.after);
    if (hit.has_more) excerpt.append("…");
    const source = el("span","team-search-source");
    source.append(el("b","",teamLabel || hit.name),el("span","",hit.title));
    source.title = [hit.name,hit.title,hit.team].join(" · ");
    row.append(meta,excerpt,source);
    return row;
  }

  function show(options, initial = {}) {
    const panel = sheet(title());
    const labels = new Map(options);
    const {d,body,bar,error} = panel;
    d.classList.add("team-search");
    d.setAttribute("aria-label", title());
    error.setAttribute("role","alert");
    const close = bar.querySelector("button");
    const heading = group(d.querySelector("h2"),close);
    heading.classList.add("team-search-heading");
    d.prepend(heading);
    const query = input(txt("搜索消息、任务、报告和求助","Search messages, tasks, reports and help requests"),initial.query);
    query.classList.add("team-search-query");
    const submit = action(t("find"),"team-search-submit primary",()=>search(0));
    const line = group(query,submit);
    line.classList.add("team-search-line");
    const changed = () => {
      if (ready()) search(0);
    };
    const team = picker(options,initial.team,changed,{label:txt("协作组","Team")});
    const clients = ["codex","claude","qoder-cli","opencode"].map(id=>[id,names[id]]);
    const client = picker([["",txt("全部 Agent","All agents")],...clients],initial.client,changed,
      {label:txt("发言或接收任务的 Agent","Speaker or assignee")});
    const kind = picker([
      ["all",txt("全部内容","All content")],["messages",txt("消息","Messages")],
      ["tasks",txt("任务","Tasks")],["reports",txt("报告","Reports")],["help",txt("求助","Help requests")],
    ],initial.kind,changed,{label:txt("内容类型","Content type")});
    const filters = group(team,client,kind);
    filters.classList.add("team-search-filters");
    const list = el("div","team-search-results");
    const count = el("span","team-search-count");
    count.setAttribute("role","status");
    const previous = action(txt("上一页","Previous"),"secondary",()=>search(Math.max(0,offset-size)));
    const next = action(txt("下一页","Next"),"secondary",()=>search(offset+size));
    body.append(line,filters,list);
    bar.append(count,previous,next);
    let revision = 0, offset = 0;
    function ready() {
      const s = query.value.trim();
      return !!s && [...s].length <= 128;
    }
    function clear() {
      revision++;
      submit.disabled = !ready();
      error.textContent = !ready() && query.value.trim()
        ? txt("关键词不能超过 128 个字符。","Use up to 128 characters.") : "";
      count.textContent = "";
      previous.hidden = next.hidden = true;
      list.removeAttribute("aria-busy");
      list.replaceChildren();
    }
    function snapshot() {
      return {query:query.value.trim(),team:team.value,client:client.value,kind:kind.value,offset,scroll:list.scrollTop};
    }
    async function jump(hit) {
      const saved = snapshot();
      try {
        await panel.run(async () => {
          if (toolPage !== "teams" || !d.open) return;
          // A completed chat can still be edited from another Turnraft
          // window. Keep pending choices only while its revision is current.
          const current = teamPage.run === hit.id && area().querySelector(".team-chat");
          if (current) {
            const snapshot = TeamDrafts.conversations.get(current);
            const update = await teamRequest("show",{id:hit.id,version:current.dataset.version,
              desktop_stamp:snapshot?.desktop_stamp});
            if (!d.open || toolPage !== "teams" || teamPage.run !== hit.id) return;
            if (update && current.dataset.version !== update.version) await selectTeam(hit.team,hit.id);
          } else await selectTeam(hit.team,hit.id);
          if (toolPage !== "teams" || teamPage.run !== hit.id || !d.open) return;
          const go = area().querySelector(".team-chat")?.locateTeamHit?.(hit,()=>show(options,saved));
          if (!go) throw Error();
          panel.close();
          go();
        });
      } catch {
        error.textContent = txt("这条记录已变化或无法打开，请重新搜索。","This entry changed or could not be opened. Search again.");
      }
    }
    async function search(from, scroll = 0) {
      if (!ready()) return;
      clear();
      const token = revision;
      const {query:term,team:groupId,client:agent,kind:field} = snapshot();
      submit.disabled = true;
      list.setAttribute("aria-busy","true");
      count.textContent = t("loading");
      try {
        const data = await teamRequest("search",{query:term,kind:field,limit:size,offset:from,
          ...(groupId ? {team:groupId} : {}),...(agent ? {client:agent} : {})});
        if (!d.open || token !== revision) return;
        if (!data.hits.length && from > 0) return search(0);
        offset = from;
        for (const hit of data.hits) list.append(resultRow(hit,jump,labels.get(hit.team)));
        if (!data.hits.length) {
          count.textContent = txt("没有找到匹配的记录","No matching entries");
        } else {
          const end = from + data.hits.length;
          count.textContent = data.total <= size ? txt(data.total+" 条记录",data.total+(data.total===1?" entry":" entries"))
            : (from+1)+"–"+end+" / "+data.total;
          previous.hidden = next.hidden = data.total <= size;
          previous.disabled = !from;
          next.disabled = end >= data.total;
        }
        if (data.unreadable) error.textContent = txt("有 "+data.unreadable+" 条协作记录无法读取。",
          "Unreadable records · "+data.unreadable);
        list.scrollTop = scroll;
      } catch {
        if (token !== revision || !d.open) return;
        count.textContent = "";
        error.textContent = txt("无法读取群聊，请重新搜索。","Could not read team chats. Search again.");
      } finally {
        if (revision === token) {
          submit.disabled = false;
          list.removeAttribute("aria-busy");
        }
      }
    }
    query.oninput = clear;
    query.onkeydown = e => {
      if (e.isComposing || e.keyCode === 229) return;
      if (e.key === "Enter" && !e.repeat) {
        e.preventDefault();
        submit.click();
      } else if (e.key === "ArrowDown" && list.firstChild) {
        e.preventDefault();
        list.firstChild.focus();
      }
    };
    list.onkeydown = e => {
      if (!["ArrowDown","ArrowUp"].includes(e.key)) return;
      e.preventDefault();
      if (e.key === "ArrowUp") (e.target.previousElementSibling || query).focus();
      else e.target.nextElementSibling?.focus();
    };
    clear();
    query.focus();
    if (initial.query) search(initial.offset, initial.scroll);
  }
  return {trigger,locate,teamOptions};
})();
if (typeof module !== "undefined") module.exports = TeamSearch;
