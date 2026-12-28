// Agent selection defines the project catalog as well as the session list.
const sessionFilters = (() => {
  const parent = (path) =>
    path ? path.slice(0, path.lastIndexOf("/")) || "/" : "";
  const scoped = (rows, agent, search = "") => {
    const q = search.toLowerCase().trim();
    return rows.filter(
      (r) =>
        (agent === "all" || r.app === agent) &&
        (!q || [r.title, r.originalTitle, r.project, r.key].join(" ").toLowerCase().includes(q)),
    );
  };
  const matches = (project, folder) =>
    !folder || (folder.workspace ? parent(project) : project) === folder.path;
  function projects(rows, search = "") {
    const q = search.toLowerCase().trim();
    const groups = new Map();
    for (const { project } of rows) {
      if (!project.toLowerCase().includes(q)) continue;
      const root = parent(project);
      if (!groups.has(root)) groups.set(root, new Map());
      const entries = groups.get(root);
      entries.set(project, (entries.get(project) || 0) + 1);
    }
    return groups;
  }
  // Preserve catalog order within each pin group. Pinning a session must
  // never reorder unrelated folders or change its identity in the client.
  function library(catalog, metadata, archived) {
    const rows = [];
    let archiveCount = 0;
    for (const row of catalog) {
      const saved = metadata.get(row.key);
      const hidden = saved?.archived === true;
      if (hidden) archiveCount++;
      if (hidden !== archived) continue;
      rows.push({
        ...row,
        originalTitle: row.title,
        title: saved?.title || row.title,
        pinned: saved?.pinned === true,
        projectPinned: metadata.get("folder:" + row.project)?.pinned === true,
      });
    }
    rows.sort((a, b) => Number(b.projectPinned) - Number(a.projectPinned));
    return { rows, archiveCount };
  }
  const pinnedFirst = (a, b) => Number(!!b.pinned) - Number(!!a.pinned);

  // Range endpoints are session keys in the current visible order. A missing
  // anchor after a filter change must never extend a click to another row.
  function checkRange(keys, rows, checked, end, anchor) {
    let start = 0, stop = rows.length - 1;
    if (end !== undefined) {
      const index = rows.findIndex((row) => row.key === end);
      if (index < 0) return;
      const from = rows.findIndex((row) => row.key === anchor);
      start = from < 0 ? index : Math.min(index, from);
      stop = Math.max(index, from);
    }
    for (let i = start; i <= stop; i++) {
      if (checked) keys.add(rows[i].key);
      else keys.delete(rows[i].key);
    }
  }

  function update(metadata, keys, field, value) {
    const next = new Map(metadata);
    for (const key of keys) {
      const entry = { ...next.get(key) };
      if (value) entry[field] = value;
      else delete entry[field];
      if (Object.keys(entry).length) next.set(key, entry);
      else next.delete(key);
    }
    return next;
  }
  return { scoped, matches, projects, library, pinnedFirst, update, checkRange };
})();
if (typeof module !== "undefined") module.exports = sessionFilters;
