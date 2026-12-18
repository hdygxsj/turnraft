// Agent selection defines the project catalog as well as the session list.
const sessionFilters = (() => {
  const parent = (path) =>
    path ? path.slice(0, path.lastIndexOf("/")) || "/" : "";
  const scoped = (rows, agent, search = "") => {
    const q = search.toLowerCase().trim();
    return rows.filter(
      (r) =>
        (agent === "all" || r.app === agent) &&
        (!q || [r.title, r.project, r.key].join(" ").toLowerCase().includes(q)),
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
  return { scoped, matches, projects };
})();
if (typeof module !== "undefined") module.exports = sessionFilters;
