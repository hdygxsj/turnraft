"use strict";

const skillLabels = {
  skills: ["技能", "Skills"],
  packPlugin: ["打包为插件", "Create plugin"],
  plugins: ["插件", "Plugins"],
  skillFind: ["搜索技能名称或描述", "Search skills"],
  skillActive: ["已安装", "Installed"],
  skillDisabled: ["已停用", "Disabled"],
  skillBuiltin: ["内置", "Built-in"],
  skillShared: ["共享目录", "Shared directory"],
  skillInspect: ["查看技能", "View skill"],
  skillPath: ["复制技能路径", "Copy skill path"],
  skillEnable: ["启用", "Enable"],
  skillDisable: ["停用", "Disable"],
  skillEmpty: ["这里还没有技能", "No skills here"],
  skillFiles: ["文件清单", "Files"],
  skillCaution: [
    "将整个技能文件夹复制到目标目录。技能可能包含脚本，请只复制信任的内容。",
    "The entire folder will be installed. Skills may contain scripts. Only copy trusted content.",
  ],
  skillPause: [
    "技能将移到同级的 skills.turnraft-disabled 文件夹。可在「已停用」中重新启用。",
    "Moves the folder to skills.turnraft-disabled alongside skills. Restore it from Disabled.",
  ],
  skillResume: [
    "将技能放回原来的 skills 目录。",
    "Return the skill to its original skills directory.",
  ],
  skillNoTarget: [
    "没有可用目标。已有同名技能或目录不可用。",
    "No available target. Check for duplicates or unavailable folders.",
  ],
  skillSkipped: [
    "同名、同来源或不可写，已跳过",
    "Skipped duplicate, same source or unavailable folder",
  ],
  skillErrors: ["未读取的目录", "Unreadable directories"],
  skillResult: ["操作结果", "Results"],
  skillReview: ["确认复制", "Confirm copy"],
};
const skillFilter = { app: "", status: "skillActive", search: "" };
const skillSource = (app) => app.replace(/-system$/, "");
function skillName(app) {
  if (app.startsWith("project-"))
    return t("project") + " · " + skillName(app.slice(8));
  if (app === "shared") return t("skillShared");
  if (app === "qoder-cli") return "Qoder CLI / New Qoder";
  return names[skillSource(app)];
}
function skillLogo(app) {
  return icon(
    app === "shared" ? "folder" : skillSource(app).replace(/^project-/, ""),
  );
}
function skillRows(items, filter) {
  const search = filter.search.toLowerCase().trim();
  return items.filter(({ key, name, description, builtin }) => {
    const status = builtin
      ? "skillBuiltin"
      : key.disabled
        ? "skillDisabled"
        : "skillActive";
    return (
      status === filter.status &&
      (!filter.app || skillSource(key.app) === filter.app) &&
      (!search ||
        [name, key.dir, description].join(" ").toLowerCase().includes(search))
    );
  });
}

// A batch may contain the same skill from several agents. Never silently pick
// one source when multiple selected folders would publish the same command.
function skillPlan(plans, to) {
  const eligible = plans.filter((p) => p.targets.includes(to));
  const counts = new Map();
  const ids = (p) =>
    [p.skill.key.dir, p.skill.name].map(
      (id, i) => i + ":" + id.normalize("NFC").toLowerCase(),
    );
  for (const p of eligible)
    for (const id of ids(p)) counts.set(id, (counts.get(id) || 0) + 1);
  return eligible.filter((p) => ids(p).every((id) => counts.get(id) === 1));
}

function showSkills(catalog) {
  const side = $("tool-side"),
    area = $("workspace");
  const f = skillFilter;
  if (f.app && !catalog.roots.some((r) => skillSource(r.app) === f.app))
    f.app = "";
  const skillSelection = new Set();
  const input = el("input");
  input.type = "search";
  input.id = "skill-search";
  input.value = f.search;
  input.placeholder = t("skillFind");
  input.setAttribute("aria-label", t("skillFind"));
  const find = el("label", "search skill-search");
  find.append(
    $("search").parentElement.querySelector("svg").cloneNode(true),
    input,
  );
  const filters = el("div", "segments");
  const tools = el("div", "skill-controls");
  const actions = el("div", "skill-selection");
  const list = el("div", "skill-list");
  const bar = el("div", "skill-bar");
  tools.append(filters, find);
  skillExtras(tools, catalog);
  const header = heading(t("skills"), tools);
  area.replaceChildren(header, bar, list);
  const all = el("input");
  all.type = "checkbox";
  all.setAttribute("aria-label", t("selectAll"));
  const count = el("span");
  const check = el("label");
  check.append(all, count);
  bar.append(check, actions);
  let rows = [];
  function sync() {
    const selected = [...skillSelection];
    const visible = rows.filter((s) => skillSelection.has(s)).length;
    all.checked = !!rows.length && visible === rows.length;
    all.indeterminate = !!visible && !all.checked;
    all.disabled = !rows.length;
    count.textContent = selected.length
      ? zh
        ? "已选 " + selected.length + " 项"
        : selected.length + " selected"
      : zh
        ? rows.length + " 个技能"
        : rows.length + (rows.length === 1 ? " skill" : " skills");
    actions.replaceChildren();
    if (!selected.length) return;
    if (visible !== selected.length) {
      actions.append(action(txt("清空选择", "Clear selection"), "secondary", () => {
        skillSelection.clear();
        render();
      }));
    }
    actions.append(action(t("packPlugin"), "secondary", () => packPlugin(selected)));
    if (f.status !== "skillBuiltin") {
      const enable = f.status === "skillDisabled";
      actions.append(
        action(t(enable ? "skillEnable" : "skillDisable"), "secondary", () =>
          reviewSkills(selected, enable ? "enable" : "disable", catalog),
        ),
      );
    }
    const copy = action(t("copyTo"), "primary", () =>
      reviewSkills(selected, "copy", catalog),
    );
    copy.prepend(icon("duplicate"));
    actions.append(copy);
  }
  function render() {
    dismissItemMenu();
    filters.replaceChildren();
    for (const status of ["skillActive", "skillDisabled", "skillBuiltin"]) {
      filters.append(
        choice(t(status), f.status === status, () => {
          if (f.status === status) return;
          skillSelection.clear();
          f.status = status;
          f.app = "";
          render();
        }),
      );
    }
    side.replaceChildren(
      skillTabs(),
      scopeMenu(skillScope, (v) => {
        skillScope = v;
        f.app = "";
        f.status = "skillActive";
        refreshPage();
      }),
    );
    const inScope = skillRows(catalog.items, { ...f, app: "" });
    const roots = catalog.roots.filter(
      (r) => r.builtin === (f.status === "skillBuiltin"),
    );
    for (const root of [null, ...roots]) {
      const app = root ? skillSource(root.app) : "";
      const b = choice("", f.app === app, () => {
        if (f.app === app) return;
        f.app = app;
        render();
      });
      const n = app
        ? inScope.filter((s) => skillSource(s.key.app) === app).length
        : inScope.length;
      b.classList.add("skill-source");
      b.append(
        app ? skillLogo(app) : icon("agents"),
        el("span", "", app ? skillName(app) : t("agents")),
        el("small", "", n),
      );
      if (root) b.title = root.path;
      side.append(b);
    }
    rows = skillRows(inScope, f);
    list.replaceChildren();
    if (catalog.warnings.length) {
      const warnings = el("details", "skill-warnings");
      warnings.append(
        el("summary", "", t("skillErrors") + " · " + catalog.warnings.length),
        el("pre", "", catalog.warnings.join("\n")),
      );
      list.append(warnings);
    }
    if (!rows.length)
      list.append(el("p", "blank", t(f.search ? "noMatch" : "skillEmpty")));
    for (const s of rows) {
      const line = el("div", "skill-row");
      const box = el("input");
      box.type = "checkbox";
      box.checked = skillSelection.has(s);
      box.setAttribute("aria-label", t("selection") + " · " + s.name);
      box.onchange = () => {
        if (box.checked) skillSelection.add(s);
        else skillSelection.delete(s);
        sync();
      };
      const inspect = () => reviewSkills([s], "inspect", catalog);
      const copy = () => reviewSkills([s], "copy", catalog);
      const main = action("", "skill-info", inspect);
      main.title = s.path;
      main.append(
        el("strong", "", s.name),
        el("span", "", s.description || s.key.dir + "/SKILL.md"),
      );
      const agent = el("span", "skill-agent");
      agent.title = skillName(s.key.app);
      agent.append(skillLogo(s.key.app), el("span", "", agent.title));
      const more = toolButton("dots", "moreActions", () => {});
      more.setAttribute("aria-label", t("moreActions") + " · " + s.name);
      more.setAttribute("aria-haspopup", "menu");
      more.setAttribute("aria-expanded", "false");
      line.append(
        box,
        main,
        agent,
        toolButton("duplicate", "copyTo", copy),
        more,
      );
      bindItemMenu(line, more, (item, popup) => {
        item("skillInspect", "document", inspect);
        item("packPlugin", "skills", () => packPlugin([s]));
        item("heatmap", "usage", () => openActivity("skill", s.key.dir, s.name));
        item("copyTo", "duplicate", copy);
        if (localStorage.getItem("skill-source:" + s.path))
          item("upstream", "refresh", () => installDialog(catalog, null, s));
        item("syncSkill", "refresh", () => installDialog(catalog, s));
        item("skillPath", "folder", () => copyValue(s.path));
        if (!s.builtin) {
          popup.append(el("hr"));
          const op = s.key.disabled ? "enable" : "disable";
          item(s.key.disabled ? "skillEnable" : "skillDisable", op, () =>
            reviewSkills([s], op, catalog),
          );
        }
      });
      list.append(line);
    }
    sync();
    area.scrollTop = 0;
  }
  all.onchange = () => {
    for (const s of rows) {
      if (all.checked) skillSelection.add(s);
      else skillSelection.delete(s);
    }
    for (const box of list.querySelectorAll("input")) box.checked = all.checked;
    sync();
  };
  input.oninput = () => {
    f.search = input.value;
    render();
  };
  render();
}

function skillFiles(p) {
  const details = el("details", "skill-files");
  const size =
    p.bytes < 1024 ? p.bytes + " B" : (p.bytes / 1024).toFixed(1) + " KB";
  details.append(
    el("summary", "", t("skillFiles") + " · " + p.files.length + " · " + size),
    el("pre", "", p.files.join("\n")),
  );
  return details;
}

async function reviewSkills(rows, mode, catalog) {
  const dialog = $("skill-dialog"),
    body = $("skill-body"),
    buttons = $("skill-actions");
  const title = $("skill-title");
  const close = () => dialog.close();
  const cancel = (key = "cancel") => action(t(key), "secondary", close);
  const command = (type) =>
    t(type === "enable" ? "skillEnable" : "skillDisable");
  title.textContent =
    rows.length === 1 ? rows[0].name : t("skills") + " · " + rows.length;
  body.replaceChildren(el("p", "", t("loading")));
  buttons.replaceChildren(cancel());
  dialog.oncancel = (event) => {
    if (state.busy) event.preventDefault();
  };
  dialog.showModal();
  const request = ++toolRequest;
  const current = () => request === toolRequest && dialog.open;
  const plans = [],
    errors = [];
  for (const row of rows) {
    try {
      const plan = await invoke("skill_preview", {
        project: skillScope,
        key: row.key,
      });
      plans.push(plan);
    } catch (e) {
      errors.push(row.name + " · " + String(e));
    }
    if (!current()) return;
  }
  function problem() {
    if (errors.length) body.append(el("pre", "problem", errors.join("\n")));
  }
  async function apply(ready, operation) {
    if (state.busy || !ready.length) return;
    state.busy = true;
    body.inert = true;
    buttons.replaceChildren(el("span", "", t("waiting")));
    let completed = 0;
    try {
      await oneReport(t("skills"), async () => {
        for (const plan of ready) {
          try {
            await invoke("skill_apply", {
              project: skillScope,
              key: plan.skill.key,
              operation,
              version: plan.version,
            });
            completed++;
          } catch (e) {
            errors.push(plan.skill.name + " · " + String(e));
          }
        }
      });
    } finally {
      body.inert = false;
      state.busy = false;
    }
    if (!errors.length && completed === rows.length) {
      close();
      feedback(
        (operation.action === "copy"
          ? t("copied") + " · " + skillName(operation.to)
          : command(operation.action)) +
          " · " +
          completed,
      );
    } else {
      title.textContent = t("skillResult");
      body.replaceChildren(
        el(
          "p",
          "",
          (zh ? "已完成 " : "Completed ") + completed + " / " + rows.length,
        ),
      );
      for (const plan of plans.filter((p) => !ready.includes(p)))
        body.append(el("p", "", plan.skill.name + " · " + t("skillSkipped")));
      problem();
      buttons.replaceChildren(cancel("close"));
    }
    await refreshPage();
  }
  function draw(op) {
    body.scrollTop = 0;
    body.replaceChildren();
    buttons.replaceChildren(cancel());
    if (!plans.length) {
      problem();
      buttons.replaceChildren(cancel("close"));
      return;
    }
    const p = plans[0];
    if (op === "inspect") {
      const path = action(p.skill.path, "skill-location", () =>
        copyValue(p.skill.path),
      );
      path.title = t("skillPath");
      path.prepend(icon("folder"));
      const raw = el("pre", "skill-document", p.markdown);
      body.append(path, skillFiles(p), raw);
      buttons.replaceChildren(cancel("close"));
      if (!p.skill.builtin) {
        const toggle = p.skill.key.disabled ? "enable" : "disable";
        buttons.append(
          action(command(toggle), "secondary", () => draw(toggle)),
        );
      }
      buttons.append(action(t("copyTo"), "primary", () => draw("copy")));
      return;
    }
    title.textContent = op === "copy" ? t("confirm") : command(op);
    const names = el("div", "skill-summary");
    for (const plan of plans) {
      const item = el("div");
      item.append(
        skillLogo(plan.skill.key.app),
        el("strong", "", plan.skill.name),
        skillFiles(plan),
      );
      names.append(item);
    }
    body.append(names);
    problem();
    if (op !== "copy") {
      body.append(
        el("p", "", t(op === "enable" ? "skillResume" : "skillPause")),
      );
      buttons.append(
        action(command(op), "primary", () => apply(plans, { action: op })),
      );
      return;
    }
    const selected = el("div", "skill-targets");
    const destination = el("p", "skill-destination");
    const skippedNote = el("p", "skill-caution");
    skippedNote.hidden = true;
    const submit = action(t("skillReview"), "primary", () => {});
    submit.disabled = true;
    for (const root of catalog.roots.filter((r) => !r.builtin)) {
      const ready = skillPlan(plans, root.app);
      if (!ready.length) continue;
      const b = choice("", false, () => {
        for (const option of selected.children)
          option.setAttribute("aria-pressed", String(option === b));
        destination.textContent = root.path;
        plans.forEach((plan, i) => {
          const skipped = !ready.includes(plan);
          names.children[i].classList.toggle("omitted-skill", skipped);
          names.children[i].title = skipped
            ? t("skillSkipped")
            : plan.skill.path;
        });
        const skippedCount = plans.length - ready.length;
        skippedNote.hidden = skippedCount === 0;
        skippedNote.textContent = t("skillSkipped") + " · " + skippedCount;
        submit.textContent =
          t("skillReview") +
          (rows.length > 1 ? " · " + ready.length + " / " + rows.length : "");
        submit.disabled = false;
        submit.onclick = () => apply(ready, { action: "copy", to: root.app });
      });
      b.title = root.path;
      b.append(skillLogo(root.app), el("span", "", skillName(root.app)));
      if (ready.length !== plans.length)
        b.append(el("small", "", ready.length + "/" + plans.length));
      selected.append(b);
    }
    if (!selected.childElementCount) {
      body.append(el("p", "", t("skillNoTarget")));
      buttons.replaceChildren(cancel("close"));
      return;
    }
    body.append(
      selected,
      destination,
      skippedNote,
      el("p", "skill-caution", t("skillCaution")),
    );
    buttons.append(submit);
  }
  draw(mode);
}

if (typeof module !== "undefined") module.exports = { skillRows, skillPlan };
