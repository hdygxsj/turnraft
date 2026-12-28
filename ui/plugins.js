"use strict";
const pluginView = {
  open: false,
  archived: false,
  name: "",
  release: "",
  search: "",
  to: "codex",
};

function skillTabs() {
  const tabs = el("div", "segments usage-tabs");
  for (const [open, label] of [
    [false, "skills"],
    [true, "plugins"],
  ]) {
    tabs.append(
      choice(t(label), pluginView.open === open, () => {
        if (pluginView.open === open) return;
        pluginView.open = open;
        refreshPage();
      }),
    );
  }
  return tabs;
}
function pluginRef(p) {
  return { name: p.name, release: p.release, archived: p.archived };
}
function pluginMembers(root, members, sources = []) {
  for (const [i, m] of members.entries()) {
    const section = el("div", "plugin-member"),
      title = el("strong", "", m.name);
    section.append(title, skillFiles(m));
    if (!sources.length) {
      const state = el("small", "plugin-state");
      state.dataset.dir = m.dir;
      title.append(state);
    }
    if (sources[i]) section.append(el("small", "desk-path", sources[i]));
    root.append(section);
  }
}

async function pluginPreview(req, label, after) {
  const plan = await desk(req);
  const d = sheet(label + " · " + req.name + " @ " + req.release);
  if (req.action === "pack") {
    d.body.append(
      el(
        "p",
        "",
        txt(
          "整份技能目录都会打包。请检查脚本、隐藏文件及凭据。原技能保持不变。",
          "Includes entire skill folders. Check scripts, hidden files and credentials. Originals stay in place.",
        ),
      ),
    );
    pluginMembers(d.body, plan.package.members, plan.sources);
    d.body.append(el("div", "desk-path", plan.path));
  } else if (plan.changes) {
    d.body.append(
      el(
        "p",
        "",
        txt(
          "操作作用于目标的技能目录，包括内容一致的已有技能。请核对路径。",
          "Changes apply to the selected skills folder, including matching existing skills. Review the paths.",
        ),
      ),
    );
    for (const change of plan.changes)
      d.body.append(el("div", "desk-code", change.from + "\n→ " + change.to));
    if (plan.unchanged.length)
      d.body.append(
        el(
          "p",
          "",
          txt("无需变更 · ", "Unchanged · ") + plan.unchanged.join(", "),
        ),
      );
    if (!plan.changes.length) return;
  } else {
    d.body.append(
      el(
        "p",
        "",
        txt(
          "仅移动本地插件包，已复制的技能保持不变。已注册此路径的插件市场需要重新指向新位置。",
          "Moves the local package only. Copied skills stay in place. Repoint any marketplaces registered at this path.",
        ),
      ),
      el("div", "desk-path", plan.path),
    );
  }
  d.actions(label, async () => {
    await desk({ ...req, version: plan.version });
    d.close();
    after?.();
    await refreshPage();
  });
}
function packPlugin(selected) {
  const d = sheet(t("packPlugin"));
  const name = input("review-kit"),
    release = input("1.0.0", "1.0.0"),
    desc = input(txt("用途和适用范围", "What this plugin does")),
    author = input(txt("可选", "Optional"));
  const field = (text, control) => {
    const label = el("label", "plugin-field", text);
    label.append(control);
    return label;
  };
  const fields = el("div", "plugin-form");
  fields.append(
    field(txt("插件名", "Plugin name"), name),
    field(txt("版本", "Version"), release),
    field(txt("描述", "Description"), desc),
    field(txt("作者", "Author"), author),
  );
  const list = el("div", "plugin-picks");
  const choices = selected.map((s) => {
    const check = tick(s.name, true);
    check.append(el("small", "", skillName(s.key.app)));
    check.title = s.path;
    list.append(check);
    return check.querySelector("input");
  });
  d.body.append(fields, list);
  d.actions(txt("预览文件", "Review files"), async () => {
    const id = name.value.trim(),
      tag = release.value.trim();
    if (!/^[a-z0-9]+(-[a-z0-9]+)*$/.test(id) || id.length > 64)
      throw Error(
        txt(
          "插件名请用小写字母、数字和连字符，如 review-kit。",
          "Use lowercase letters, numbers and hyphens, e.g. review-kit.",
        ),
      );
    const keys = selected
      .filter((_, i) => choices[i].checked)
      .map((s) => s.key);
    if (!keys.length)
      throw Error(txt("请至少选择一个技能", "Choose at least one skill"));
    const req = {
      op: "plugins",
      action: "pack",
      project: skillScope,
      name: id,
      release: tag,
      description: desc.value,
      author: author.value,
      keys,
    };
    await pluginPreview(req, t("packPlugin"), () => {
      d.close();
      Object.assign(pluginView, {
        open: true,
        archived: false,
        name: id,
        release: tag,
        search: "",
      });
    });
  });
  name.focus();
}

function showPlugins(catalog, data) {
  const f = pluginView;
  const search = input(
    txt("搜索插件或技能", "Find plugins or skills"),
    f.search,
    "search",
  );
  search.id = "skill-search";
  const filter = el("label", "search");
  filter.append(icon("find"), search);
  const list = el("div", "plugin-list"),
    status = el("div", "segments usage-tabs");
  side().replaceChildren(skillTabs(), filter, status, list);
  for (const warning of data.warnings)
    side().append(el("p", "problem", warning));
  const selectSkills = () => {
    f.open = false;
    refreshPage();
  };
  function draw() {
    status.replaceChildren();
    for (const [archived, label] of [
      [false, txt("插件库", "Library")],
      [true, t("archives")],
    ]) {
      status.append(
        choice(label, f.archived === archived, () => {
          Object.assign(f, { archived, release: "", name: "", search: "" });
          search.value = "";
          draw();
        }),
      );
    }
    const visible = data.items.filter(
      (p) =>
        p.archived === f.archived &&
        [p.name, p.description, ...p.members]
          .join(" ")
          .toLowerCase()
          .includes(f.search.trim().toLowerCase()),
    );
    const names = [...new Set(visible.map((p) => p.name))];
    if (!names.includes(f.name)) f.name = names[0] || "";
    list.replaceChildren();
    for (const name of names) {
      const link = choice("", f.name === name, () => {
        f.name = name;
        f.release = "";
        draw();
      });
      link.title = name;
      link.append(icon("skills"), el("span", "", name));
      list.append(link);
    }
    const versions = visible.filter((p) => p.name === f.name);
    const p = versions.find((p) => p.release === f.release) || versions[0];
    area().scrollTop = 0;
    if (!p) {
      area().replaceChildren(
        heading(
          t("plugins"),
          button(txt("选择技能", "Select skills"), selectSkills),
        ),
        el(
          "p",
          "blank",
          f.search
            ? t("noMatch")
            : f.archived
              ? txt("没有已归档的版本", "No archived versions")
              : txt(
                  "在技能列表中勾选一个或多个技能，点击「打包为插件」。",
                  "Select one or more skills and click Create plugin.",
                ),
        ),
      );
      return;
    }
    f.release = p.release;
    const version = picker(
      versions.map((v) => [v.release, "v" + v.release]),
      p.release,
      (v) => {
        f.release = v;
        draw();
      },
    );
    version.setAttribute("aria-label", txt("版本", "Version"));
    const archive = txt(
      p.archived ? "恢复版本" : "归档版本",
      p.archived ? "Restore" : "Archive",
    );
    const controls = group(
      version,
      button(archive, () =>
        pluginPreview(
          {
            op: "plugins",
            ...pluginRef(p),
            action: p.archived ? "restore" : "archive",
          },
          archive,
          () => {
            f.archived = !p.archived;
          },
        ),
      ),
      button(
        txt("导出 ZIP", "Export ZIP"),
        async () => {
          const path = await invoke("export_plugin", pluginRef(p));
          if (path) feedback(path);
        },
        true,
      ),
    );
    const head = heading(p.name, controls);
    head.classList.add("plugin-heading");
    const path = action(p.path, "skill-location plugin-path", () =>
      copyValue(p.path),
    );
    path.title = t("copyPath");
    path.prepend(icon("folder"));
    const details = el("div", "plugin-details");
    area().replaceChildren(head);
    if (p.description !== p.name || p.author)
      area().append(
        el(
          "p",
          "desk-meta",
          [p.description !== p.name ? p.description : "", p.author]
            .filter(Boolean)
            .join(" · "),
        ),
      );
    area().append(path, details);
    const token = ++toolRequest;
    desk({ op: "plugins", action: "show", ...pluginRef(p) })
      .then((plan) => {
        if (token !== toolRequest) return;
        const members = plan.package.members;

        details.append(el("h2", "", t("skills") + " · " + members.length));
        pluginMembers(details, members);
        if (!p.archived)
          details.prepend(
            pluginTarget(p, catalog, details.querySelectorAll(".plugin-state")),
          );
      })
      .catch((e) => {
        if (token === toolRequest)
          details.append(el("p", "problem", String(e)));
      });
  }
  search.oninput = () => {
    f.search = search.value;
    draw();
  };
  draw();
}
function pluginTarget(p, catalog, labels) {
  const section = el("section", "plugin-target");
  const roots = catalog.roots.filter(
    (r) => !r.builtin && r.app.startsWith("project-") === !!skillScope,
  );
  const preferred =
    (skillScope ? "project-" : "") + pluginView.to.replace(/^project-/, "");
  const target = picker(
    roots.map((r) => [r.app, skillName(r.app)]),
    preferred,
    update,
  );
  target.setAttribute("aria-label", txt("目标 Agent", "Target agent"));
  const project = scopeMenu(skillScope, (v) => {
    skillScope = v;
    refreshPage();
  });
  const status = el("p", "desk-path"),
    actions = group();
  section.append(
    el("h2", "", txt("整包管理", "Manage as a group")),
    group(project, target),
    status,
    actions,
  );
  let current = 0;
  async function update() {
    const id = ++current;
    const to = (pluginView.to = target.value);
    const root = roots.find((r) => r.app === to);
    actions.replaceChildren();
    if (!root) {
      status.textContent = t("skillNoTarget");
      return;
    }
    for (const label of labels) label.textContent = "";
    status.textContent = t("loading");
    let state;
    try {
      state = await desk({
        op: "plugins",
        action: "status",
        ...pluginRef(p),
        to,
        project: skillScope,
      });
    } catch (e) {
      if (id === current) status.textContent = String(e);
      return;
    }
    if (id !== current) return;
    const { active, disabled, missing, conflicts } = state;
    const states = new Map();
    for (const [key, dirs] of Object.entries(state)) {
      for (const dir of dirs) states.set(dir, key);
    }
    const titles = {
      active: txt("已启用", "Active"),
      disabled: txt("已停用", "Disabled"),
      missing: txt("未复制", "Missing"),
      conflicts: txt("有冲突", "Conflict"),
    };
    for (const label of labels) {
      const key = states.get(label.dataset.dir);
      label.dataset.state = key;
      label.textContent = titles[key];
    }
    status.textContent =
      root.path +
      " · " +
      txt(
        active.length +
          " 已启用，" +
          disabled.length +
          " 已停用，" +
          missing.length +
          " 未复制",
        active.length +
          " active, " +
          disabled.length +
          " disabled, " +
          missing.length +
          " missing",
      );
    if (conflicts.length) {
      actions.append(
        el(
          "p",
          "problem",
          txt(
            "本地文件有冲突，请先检查 ",
            "Review conflicting local skills · ",
          ) + conflicts.join(", "),
        ),
      );
      return;
    }
    const add = (op, label) =>
      actions.append(
        button(label, () =>
          pluginPreview(
            {
              op: "plugins",
              action: op,
              ...pluginRef(p),
              to,
              project: skillScope,
            },
            label,
          ),
        ),
      );
    if (missing.length)
      return add("install", txt("复制整包技能", "Copy all skills"));
    if (disabled.length) add("enable", txt("整包启用", "Enable all"));
    if (active.length) add("disable", txt("整包停用", "Disable all"));
  }
  update();
  return section;
}
