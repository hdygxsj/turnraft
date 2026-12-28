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
    const rows = JSON.parse(raw);
    if (!Array.isArray(rows)) throw Error("Invalid pending list");
    for (const { to, id, version, numbers, hiding } of rows) {
      if (
        typeof to !== "string" ||
        !Object.hasOwn(names, to) ||
        typeof id !== "string" ||
        !digest.test(id) ||
        entries.has(to + ":" + id) ||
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
    if (fallback) {
      // If another window edited the disk copy, neither list can safely
      // replace the other. Keep local choices and require manual inspection.
      if (fallback.storageKey) {
        let raw;
        try {
          raw = localStorage.getItem(fallback.storageKey);
        } catch {
          /* A blocked read is also a change from a previously readable list. */
        }
        if (raw !== fallback.raw) {
          const conflict = { ...fallback, raw, unavailable: true };
          memory.set(project, conflict);
          return conflict;
        }
      }
      return fallback;
    }
    let storageKey, raw;
    try {
      storageKey = prefix + (await fingerprint([project]));
      raw = localStorage.getItem(storageKey);
      return { storageKey, raw, entries: raw === null ? new Map() : decode(raw) };
    } catch {
      // Never serialize raw keys if Web Crypto or local storage is unavailable.
      return { entries: new Map(), unavailable: true, storageKey, raw };
    }
  }
  // Compare again after async work. A storage event can arrive after an open
  // dialog has already been confirmed, and this window also has volatile edits.
  function revision(project, data) {
    const volatile = memory.get(project) === data ? data : undefined;
    return () => {
      if (memory.get(project) !== volatile) return false;
      if (!data.storageKey) return true;
      try {
        return localStorage.getItem(data.storageKey) === data.raw;
      } catch {
        return data.raw === undefined;
      }
    };
  }
  // Limit concurrent Web Crypto requests for large session libraries.
  async function hashes(values, parts) {
    const refs = [];
    for (let i = 0; i < values.length; i += 128) {
      refs.push(...(await Promise.all(values.slice(i, i + 128).map((v) => fingerprint(parts(v))))));
    }
    return refs;
  }
  async function ids(project, keys, data) {
    if (!data.storageKey) return keys;
    return hashes(keys, (key) => [project, key]);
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

  async function record(project, to, results, remaining, current) {
    const data = await open(project);
    const unchanged = current || revision(project, data);
    if (!unchanged()) return false;
    if (!remaining.size && !data.entries.size) return !data.unavailable;
    const refs = await ids(
      project,
      results.map((r) => r.key),
      data,
    );
    if (!unchanged()) return false;
    const entries = new Map(data.entries);
    results.forEach(({ key, receipt, previous }, i) => {
      const id = refs[i],
        index = to + ":" + id,
        old = remaining.get(key);
      if (old) {
        const { version, numbers, hiding } = old;
        entries.set(index, { to, id, version, numbers, hiding });
      } else if (receipt || previous) entries.delete(index);
    });
    return commit(project, { ...data, entries });
  }

  async function groupEntries(project, keys, data) {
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
    return groups;
  }
  async function read(project, keys) {
    const data = await open(project);
    const current = revision(project, data);
    const groups = await groupEntries(project, keys, data);
    return {
      groups,
      current,
      incomplete: !!data.unavailable,
      unavailable: data.unavailable || memory.has(project),
    };
  }

  // Enumerate only our namespace. No directory or session ID is added to
  // storage to make an entry discoverable, even for a missing project.
  function inventory() {
    const lists = new Map();
    try {
      for (let i = 0; i < localStorage.length; i++) {
        const storageKey = localStorage.key(i);
        if (!storageKey?.startsWith(prefix) || !digest.test(storageKey.slice(prefix.length)))
          continue;
        const raw = localStorage.getItem(storageKey);
        if (raw === null) continue;
        try {
          lists.set(storageKey, { storageKey, raw, entries: decode(raw) });
        } catch {
          lists.set(storageKey, { storageKey, raw, damaged: true });
        }
      }
    } catch {
      /* Session-only outcomes are still available below. */
    }
    for (const [project, data] of memory) {
      const disk = lists.get(data.storageKey);
      if (disk?.damaged) {
        disk.cached = data;
        continue;
      }
      lists.set(data.storageKey || project, {
        ...data, project, volatile: true, current: revision(project, data),
      });
    }
    return [...lists.values()].filter((data) => data.damaged || data.entries.size);
  }
  async function locate(catalog, lists) {
    const projects = new Map();
    for (const { project, key } of catalog) {
      if (!project) continue;
      if (!projects.has(project)) projects.set(project, []);
      projects.get(project).push(key);
    }
    const paths = [...projects.keys()];
    const lookup = new Map();
    if (lists.some((data) => data.storageKey)) {
      const refs = await hashes(paths, (path) => [path]);
      refs.forEach((ref, i) => lookup.set(prefix + ref, paths[i]));
    }
    const found = [];
    for (const data of lists) {
      const project = data.project || lookup.get(data.storageKey);
      const groups = data.damaged
        ? new Map()
        : await groupEntries(project, projects.get(project) || [], data);
      found.push({ data, project, groups });
    }
    return found;
  }
  // When a folder is gone, the user may still clear its saved selection.
  // The snapshot must match so a stale dialog cannot clear newer outcomes.
  function discardStored(data, to) {
    const { storageKey, raw, damaged } = data;
    if (
      !storageKey ||
      typeof raw !== "string" ||
      !storageKey.startsWith(prefix) ||
      !digest.test(storageKey.slice(prefix.length))
    )
      return false;
    try {
      if (localStorage.getItem(storageKey) !== raw) return false;
      for (const cached of memory.values())
        if (cached.storageKey === storageKey && cached !== data.cached) return false;
      if (damaged) {
        if (to !== undefined) return false;
        localStorage.removeItem(storageKey);
      } else {
        const remaining = [...decode(raw).values()].filter((item) => item.to !== to);
        if (remaining.length) localStorage.setItem(storageKey, JSON.stringify(remaining));
        else localStorage.removeItem(storageKey);
      }
      for (const [path, cached] of memory)
        if (cached.storageKey === storageKey) memory.delete(path);
      return true;
    } catch {
      return false;
    }
  }

  async function forget(project, to, current) {
    const data = await open(project);
    if (current && !current()) return false;
    const entries = new Map(data.entries);
    for (const [index, item] of entries) if (item.to === to) entries.delete(index);
    // A failed clear must not hide entries that will return on restart.
    if (!data.storageKey || data.unavailable) {
      memory.set(project, { ...data, entries });
      return true;
    }
    try {
      if (entries.size)
        localStorage.setItem(data.storageKey, JSON.stringify([...entries.values()]));
      else localStorage.removeItem(data.storageKey);
      memory.delete(project);
      return true;
    } catch {
      return false;
    }
  }
  return { record, read, forget, inventory, locate, discardStored };
}
const pendingCopies = pendingStore();

function pendingChanged() {
  return txt(
    "待处理记录已变化，请重新核对。未创建副本。",
    "Pending copies changed. Review again. No copies were created.",
  );
}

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
  const { groups, unavailable, current: unchanged, incomplete } = await pendingCopies.read(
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
  batchList.setPending(targets);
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
      batchFilters.reviewKeys(group.images.keys());
      reviewProject({ ...group, to, current: unchanged, incomplete });
    });
    review.disabled = !n;
    const clear = action(txt("清除", "Clear"), "clear-pending", () => {
      if (current() && !state.busy)
        confirmPendingClear(project, to, group.total, () => pendingCopies.forget(project, to, unchanged));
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
