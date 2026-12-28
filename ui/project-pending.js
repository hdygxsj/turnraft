"use strict";

// Only remember outcomes returned by a finished job. Neither a selection nor a
// review token is permission to publish anything after a restart.
function pendingStore() {
  const prefix = "turnraft.pending.v1.";
  const memory = new Map();
  const digest = /^[0-9a-f]{64}$/;
  async function fingerprint(parts) {
    const data = new TextEncoder().encode(JSON.stringify(parts));
    const bytes = new Uint8Array(await crypto.subtle.digest("SHA-256", data));
    return Array.from(bytes, (n) => n.toString(16).padStart(2, "0")).join("");
  }
  function decode(raw) {
    const entries = new Map();
    for (const { to, id, version, numbers, hiding } of JSON.parse(raw)) {
      if (
        typeof to !== "string" ||
        !Object.hasOwn(names, to) ||
        typeof id !== "string" ||
        !digest.test(id) ||
        typeof version !== "string" ||
        !digest.test(version) ||
        typeof hiding !== "boolean" ||
        !Array.isArray(numbers) ||
        !numbers.every((n, i) => Number.isSafeInteger(n) && n > 0 && (!i || n > numbers[i - 1]))
      )
        throw Error("Invalid pending copy");
      entries.set(to + ":" + id, { to, id, version, numbers, hiding });
    }
    return entries;
  }

  async function open(project) {
    const fallback = memory.get(project);
    if (fallback) return fallback;
    let storageKey;
    try {
      storageKey = prefix + (await fingerprint([project]));
      const raw = localStorage.getItem(storageKey);
      return { storageKey, entries: raw === null ? new Map() : decode(raw) };
    } catch {
      // Never serialize raw keys if Web Crypto or local storage is unavailable.
      return { entries: new Map(), unavailable: true, storageKey };
    }
  }
  async function ids(project, keys, data) {
    if (!data.storageKey) return keys;
    return Promise.all(keys.map((key) => fingerprint([project, key])));
  }
  function commit(project, data) {
    const { entries, storageKey } = data;
    if (storageKey && !data.unavailable) {
      try {
        if (entries.size) localStorage.setItem(storageKey, JSON.stringify([...entries.values()]));
        else localStorage.removeItem(storageKey);
        memory.delete(project);
        return true;
      } catch {
        /* Keep the returned outcomes usable until the app closes. */
      }
    }
    memory.set(project, data);
    return false;
  }

  async function record(project, to, results, remaining) {
    const data = await open(project);
    if (!remaining.size && !data.entries.size) return !data.unavailable;
    const refs = await ids(
      project,
      results.map((r) => r.key),
      data,
    );
    results.forEach(({ key, receipt, previous }, i) => {
      const id = refs[i],
        index = to + ":" + id,
        old = remaining.get(key);
      if (old) {
        const { version, numbers, hiding } = old;
        data.entries.set(index, { to, id, version, numbers, hiding });
      } else if (receipt || previous) data.entries.delete(index);
    });
    return commit(project, data);
  }

  async function read(project, keys) {
    const data = await open(project);
    const groups = new Map();
    if (data.entries.size) {
      const refs = await ids(project, keys, data);
      const lookup = new Map(refs.map((id, i) => [id, keys[i]]));
      for (const item of data.entries.values()) {
        if (!groups.has(item.to))
          groups.set(item.to, { total: 0, images: new Map(), hiding: false });
        const group = groups.get(item.to);
        group.total++;
        const key = lookup.get(item.id);
        if (!key) continue;
        group.images.set(key, item);
        group.hiding ||= item.hiding;
      }
    }
    return { groups, unavailable: data.unavailable || memory.has(project) };
  }

  async function forget(project, to) {
    const data = await open(project);
    for (const [index, item] of data.entries) if (item.to === to) data.entries.delete(index);
    return commit(project, data);
  }
  return { record, read, forget };
}
const pendingCopies = pendingStore();

// For a new batch the user can still change destinations. Retain all prior
// exclusions, and require inspection if even one version disagrees.
function pendingFilters(groups) {
  const images = new Map();
  let hiding = false;
  for (const group of groups.values()) {
    hiding ||= group.hiding;
    for (const [key, item] of group.images) {
      const old = images.get(key);
      if (!old) images.set(key, item);
      else
        images.set(key, {
          version: old.version === item.version ? item.version : null,
          numbers: [...new Set([...old.numbers, ...item.numbers])],
        });
    }
  }
  return { images, hiding };
}

async function showPendingCopies(project, rows) {
  const panel = $("pending-copies");
  panel.replaceChildren();
  const current = () => batchMode && activeProject === project && projectRows === rows;
  const { groups, unavailable } = await pendingCopies.read(
    project,
    rows.map((r) => r.key),
  );
  if (!current()) return;
  const targets = new Map();
  for (const [to, { images }] of groups) {
    for (const key of images.keys()) {
      if (!targets.has(key)) targets.set(key, []);
      targets.get(key).push(names[to]);
    }
  }
  for (const row of $("project-items").children) {
    row.querySelector(".pending-label")?.remove();
    const agents = targets.get(row.querySelector("input").value);
    if (!agents) continue;
    const label = el("span", "pending-label", txt("待处理", "Pending"));
    label.title = agents.join(" · ");
    label.setAttribute("aria-label", label.textContent + " · " + label.title);
    row.querySelector(".session-title").prepend(label);
  }
  if (unavailable)
    panel.append(
      el(
        "p",
        "",
        txt(
          "待处理记录无法读取或保存，请核对图片选择。",
          "Pending changes may not persist. Check image choices.",
        ),
      ),
    );
  for (const [to, group] of groups) {
    const n = group.images.size;
    const line = el("div", "pending-copy");
    const label = txt("待处理 " + group.total + " 条", group.total + " pending");
    const summary = el("span", "", label);
    const review = action(txt("重新核对", "Review"), "review-pending", () => {
      if (!current() || state.busy || !n) return;
      checkedKeys = new Set(group.images.keys());
      syncSelection();
      reviewProject({ ...group, to });
    });
    review.disabled = !n;
    const clear = action(txt("清除", "Clear"), "clear-pending", () => {
      const x = sheet(txt("清除待处理记录？", "Clear pending copies?"));
      x.body.append(
        badge(to),
        el(
          "p",
          "",
          txt(
            "清除本项目的 " +
              group.total +
              " 条待处理记录和图片排除选择，包括当前列表外的记录。原会话和副本都会保留。",
            "Clear all " +
              group.total +
              " pending entries and image choices for this project, including hidden entries. Sessions and copies are kept.",
          ),
        ),
      );
      x.actions(txt("清除记录", "Clear entries"), async () => {
        const saved = await pendingCopies.forget(project, to);
        x.close();
        if (current()) await showPendingCopies(project, rows);
        if (!saved) feedback(t("localError"));
      });
    });
    for (const b of [review, clear]) {
      b.setAttribute("aria-label", b.textContent + " · " + names[to] + " · " + label);
      b.setAttribute("aria-haspopup", "dialog");
    }
    line.append(badge(to), summary, review, clear);
    if (n !== group.total)
      line.append(
        el(
          "small",
          "",
          txt(
            "仅能核对列表中的 " + n + " 条。请检查 Agent、归档筛选和来源文件。",
            "Only " + n + " available. Check agent and archive filters or source files.",
          ),
        ),
      );
    panel.append(line);
  }
}

if (typeof module !== "undefined") module.exports = { pendingStore, pendingFilters };
