"use strict";

// Guest IDs are local to a chat. A saved order can invite that client again,
// but must never look up the same guest number in the next conversation.
const TeamOrders = (() => {
  function portable(steps, members, guests) {
    const replacements = new Map();
    const route = [];
    for (const id of steps) {
      if (id.startsWith("+") || id.startsWith("@") || members.includes(id)) {
        route.push(id);
      } else if (!Object.hasOwn(guests, id) || !/^[a-z-]+:sub[1-9]\d*$/.test(id)) {
        return null;
      } else if (replacements.has(id)) {
        route.push("@" + replacements.get(id));
      } else {
        replacements.set(id, route.length + 1);
        route.push("+" + id.split(":")[0]);
      }
    }
    return route.length ? {route, replacements} : null;
  }

  const title = () => txt("常用顺序", "Saved orders");
  const changed = () => txt("常用顺序或协作组已变更，请刷新后重试。", "The order or team changed. Refresh and try again.");
  function message(err) {
    const text = String(err);
    if (text.includes("name already in use"))
      return txt("该名称已被使用，请换一个名称。", "That name is in use. Choose another.");
    if (text.includes("协作组正在执行任务") || text.includes("This team is busy.")) return text;
    if (/changed|missing|invalid team|unavailable|not found/i.test(text)) return changed();
    if (/fixed member/i.test(text))
      return txt("固定成员已变更，请重新选择。", "The roster changed. Choose members again.");
    return txt("无法访问本机常用顺序，请重新打开后再试。", "Could not access saved orders. Reopen the list to try again.");
  }
  function panel(caption, cls) {
    const d = sheet(caption);
    d.d.classList.add(cls);
    d.d.setAttribute("aria-label", caption);
    d.error.setAttribute("role", "alert");
    return d;
  }
  function preview(team, route) {
    const steps = el("ol", "team-order-preview");
    for (const [i, id] of route.entries()) {
      const invite = id.startsWith("+"), repeat = id.startsWith("@");
      const target = repeat ? route[Number(id.slice(1)) - 1] : id;
      const row = el("li");
      const detail = repeat ? txt("再请第 " + id.slice(1) + " 步", "Reuse step " + id.slice(1)) :
        invite ? txt("邀请新实例", "Invite new") :
          !team.members.includes(id) ? txt("已移出", "Removed") :
            team.writers.includes(id) ? txt("可写", "Write") : txt("只读", "Read only");
      row.append(el("span", "", i + 1), instanceBadge(target.replace(/^\+/, "")), el("small", "", detail));
      steps.append(row);
    }
    return steps;
  }

  function controls(team, box, guests, problem, current, replace) {
    const currentOrder = () => portable(current(), team.members, guests);
    const ok = () => box.isConnected && !box.readOnly && browse.closest("dialog[open]");
    async function request(action, options) {
      if (!ok()) throw changed();
      try {
        return await teamRequest(action, {id: team.id, team, ...options});
      } catch (err) {
        throw message(err);
      }
    }
    const save = action("", "team-order-save", () => edit());
    const browse = action(title(), "team-order-browse", library);
    const saved = el("span");
    saved.setAttribute("role", "status");
    browse.prepend(icon("bookmark"));
    for (const b of [save, browse]) b.setAttribute("aria-haspopup", "dialog");
    function refresh(didSave = false) {
      saved.textContent = didSave ? txt("已保存", "Saved") : t("save");
      save.replaceChildren(icon(didSave ? "check" : "draft"), saved);
      save.hidden = !current().length;
      save.disabled = !currentOrder();
      save.title = save.disabled ? txt("先移除失效的成员", "Remove missing members first")
        : txt("将当前顺序存为常用", "Save the current order");
    }

    function edit(item, reload) {
      const order = currentOrder();
      if (!ok() || (!item && !order)) return;
      const x = panel(item ? txt("编辑常用顺序", "Edit saved order") : txt("保存常用顺序", "Save order"), "team-order-edit");
      const name = input(txt("顺序名称", "Order name"), item?.name);
      name.classList.add("team-order-name");
      const use = item && order && item.route.join() !== order.route.join()
        ? tick(txt("用当前指派顺序替换已保存的步骤", "Replace saved steps with the current order"), false, draw)
        : null;
      const selection = () => item && !use?.querySelector("input").checked ? item : order;
      const body = el("div", "team-order-selected");
      x.body.append(name);
      if (use) x.body.append(use);
      x.body.append(body);
      x.actions(t("save"), async () => {
        const selectionName = name.value.trim();
        const route = selection().route;
        const result = await request("save-order", {name:selectionName, route,
          ...(item ? {order:item.id, version:item.version} : {})});
        x.close();
        if (reload) await reload(result.id);
        else if (ok()) refresh(true);
      });
      const submit = x.bar.querySelector(".primary");
      function draw() {
        const selected = selection();
        const badName = [...name.value.trim()].length > 60 || /[\u0000-\u001f\u007f-\u009f]/u.test(name.value);
        const removed = selected === item && item.missing_members?.length;
        submit.disabled = !name.value.trim() || badName || !!removed ||
          (item && selected === item && item.name === name.value.trim());
        x.error.textContent = badName ? txt("请使用 1–60 个可见字符。", "Use 1–60 visible characters.")
          : removed ? txt("请载入顺序并替换已移出的成员。", "Load this order and replace removed members.") : "";
        body.replaceChildren(preview(team, selected.route));
        if (selected.replacements?.size) {
          const names = [...selected.replacements.keys()].map(instanceName).join(txt("、", ", "));
          body.append(el("p", "team-order-convert", txt(
            "复用时，" + names + " 会换成新邀请的实例。后续指派会交给对应的新实例，原会话和权限不会带入。",
            "Reusing this order invites fresh instances for " + names + ". Later steps use the new helpers without the original history or permissions.",
          )));
        }
      }
      name.oninput = draw;
      name.onkeydown = e => {
        if (!e.isComposing && e.keyCode !== 229 && e.key === "Enter") {
          e.preventDefault();
          if (!e.repeat) submit.click();
        }
      };
      draw();
      name.focus();
      name.select();
    }

    function remove(item, reload) {
      const x = panel(txt("删除常用顺序？", "Delete saved order?"), "team-order-edit");
      x.body.append(el("strong", "team-order-title", item.name), preview(team, item.route),
        el("p", "", txt("已有草稿和对话会保留。", "Existing drafts and conversations will stay intact.")));
      x.actions(txt("删除", "Delete"), async () => {
        await request("remove-order", {order:item.id, version:item.version});
        x.close();
        await reload();
      });
      x.bar.querySelector(".secondary").focus();
    }

    function library() {
      const x = panel(title(), "team-orders");
      const heading = x.d.querySelector("h2"), close = x.bar.querySelector("button");
      const refresh = button("", () => load());
      refresh.className = "icon";
      refresh.title = t("refresh");
      refresh.setAttribute("aria-label", refresh.title);
      refresh.append(icon("refresh"));
      const label = el("span", "team-order-team", team.name);
      label.title = team.workspace;
      x.bar.replaceChildren(heading, label, refresh, close);
      x.d.prepend(x.bar);
      const query = input(txt("搜索名称或 Agent", "Search orders or agents"));
      query.classList.add("team-order-search");
      const rows = el("div", "team-order-list");
      x.body.append(query, rows);
      let orders = [];
      function draw() {
        const term = query.value.trim().toLowerCase();
        rows.replaceChildren();
        for (const item of orders) {
          const summary = TeamRoute.summary(item.route, "", [], team);
          if (term && ![item.name, summary.textContent, ...item.route].some(s => s.toLowerCase().includes(term))) continue;
          const row = el("article", "team-order-row");
          row.dataset.id = item.id;
          const header = group(el("strong", "team-order-title", item.name));
          for (const [symbol, text, fn] of [["edit", txt("编辑", "Edit"), edit], ["remove", txt("删除", "Delete"), remove]]) {
            const b = action("", "icon", () => fn(item, load));
            b.setAttribute("aria-label", text + " · " + item.name);
            b.setAttribute("aria-haspopup", "dialog");
            b.title = text;
            b.append(icon(symbol));
            b.dataset.action = symbol;
            header.append(b);
          }
          const warning = problem(item.route);
          const copy = button(warning ? txt("载入修改", "Load to edit") : txt("载入", "Load"), async () => {
            await x.run(async () => {
              const result = await request("orders");
              if (!result.orders.some(row => row.id === item.id && row.version === item.version) || !ok()) throw changed();
              x.close();
              replace([...item.route]);
            });
          });
          copy.classList.add("team-order-load");
          copy.setAttribute("aria-label", copy.textContent + " · " + item.name);
          header.append(copy);
          row.append(header, summary);
          if (warning) row.append(el("p", "team-order-gap", warning));
          rows.append(row);
        }
        if (!rows.childElementCount) rows.append(el("p", "team-orders-empty",
          term ? txt("没有匹配的常用顺序", "No matching orders")
            : txt("选好成员后，点指派顺序旁的「保存」。", "Choose members, then select Save next to the order.")));
        rows.scrollTop = 0;
      }
      async function load(focus) {
        if (!x.d.open || x.body.hasAttribute("aria-busy")) return;
        x.body.setAttribute("aria-busy", "true");
        x.error.textContent = "";
        query.hidden = true;
        orders = [];
        rows.replaceChildren(el("p", "", t("loading")));
        try {
          const data = await request("orders");
          if (!x.d.open) return;
          if (!ok()) throw changed();
          orders = data.orders;
          query.value = "";
          query.hidden = orders.length < 5;
          if (data.unreadable) x.error.textContent = txt("部分常用顺序无法读取。", "Some orders could not be read.");
          draw();
          if (focus) [...rows.children].find(r => r.dataset.id === focus)?.querySelector(".team-order-load")?.focus();
        } catch (err) {
          rows.replaceChildren();
          x.error.textContent = String(err);
        } finally {
          x.body.removeAttribute("aria-busy");
        }
      }
      query.oninput = draw;
      x.body.after(el("p", "team-order-note", txt(
        "载入会替换当前排列。点「应用顺序」后才会更新草稿。",
        "Load replaces the order in the editor. Select Apply order to update the draft.",
      )));
      load();
    }
    return {save, browse, refresh};
  }
  return {controls, portable};
})();
if (typeof module !== "undefined") module.exports = TeamOrders;
