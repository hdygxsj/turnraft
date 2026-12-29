"use strict";
let skillScope = null,
  extensionScope = null,
  extensionApp = "codex",
  extensionKind = "api",
  ruleFile = null;
function scopeMenu(value, change) {
  const options = [
    ["", txt("用户目录", "User scope")],
    ...[...new Set(state.catalog.map((r) => r.project).filter(Boolean))]
      .sort()
      .map((p) => [p, p]),
  ];
  const x = picker(options, value || "", (v) => {
    ruleFile = null;
    change(v || null);
  });
  x.setAttribute("aria-label", t("project"));
  x.classList.add("scope-menu");
  return x;
}
function skillExtras(tools, catalog) {
  tools.append(
    button(t("heatmap"), () => openActivity("skill")),
    button(txt("安装技能", "Install"), () => installDialog(catalog), true),
  );
}
function installDialog(catalog, skill, update) {
  const x = sheet(
    update
      ? t("upstream")
      : skill
        ? t("syncSkill")
        : txt("安装技能", "Install skill"),
  );
  const location = input(
      txt(
        "本机目录或公开的 HTTPS Git 地址",
        "Local folder or public HTTPS Git URL",
      ),
    ),
    subdir = input(txt("仓库内子目录，可选", "Optional subdirectory"));
  if (update) {
    const origin = JSON.parse(
      localStorage.getItem("skill-source:" + update.path),
    );
    location.value = origin.location;
    subdir.value = origin.subdir;
  }
  const pick = button(txt("选目录", "Browse"), async () => {
    const path = await invoke("pick_skill");
    if (path) location.value = path;
  });
  const targets = new Set(),
    options = group();
  options.classList.add("desk-options");
  for (const root of catalog.roots.filter(
    (r) => !r.builtin && r.app !== skill?.key.app,
  )) {
    if (update?.key.app === root.app) targets.add(root.app);
    options.append(
      tick(skillName(root.app), targets.has(root.app), (v) =>
        v ? targets.add(root.app) : targets.delete(root.app),
      ),
    );
  }
  if (skill) x.body.append(row(skill.name, skill.path));
  else x.body.append(group(location, pick), subdir);
  x.body.append(
    options,
    el(
      "p",
      "desk-meta",
      txt(
        "只安装信任的脚本。更新会替换整个目录，并保留原目录备份。",
        "Trust the scripts before installing. Updates keep a backup and replace the folder.",
      ),
    ),
  );
  x.actions(txt("检查版本与差异", "Compare versions"), async () => {
    if (!targets.size) throw txt("请选择目标", "Choose a destination");
    const plans = [],
      results = el("div");
    for (const to of targets) {
      const req = {
        op: "install",
        project: skillScope,
        key: skill?.key,
        location: location.value.trim(),
        subdir: subdir.value.trim(),
        to,
      };
      try {
        const p = await desk(req);
        const title = p.same
          ? txt("相同", "Identical")
          : p.update
            ? txt("将替换", "Replace")
            : txt("新安装", "New install");
        const desc = [
          p.path,
          p.target_hash?.slice(0, 10),
          "→",
          p.source_hash.slice(0, 10),
        ]
          .filter(Boolean)
          .join(" ");
        results.append(
          row(skillName(to) + " · " + title, desc),
          fileList(p.files),
        );
        if (p.changes?.length)
          results.append(el("pre", "desk-code", p.changes.join("\n")));
        if (!p.same) plans.push({ ...req, version: p.version });
      } catch (e) {
        results.append(row(skillName(to), String(e)));
      }
    }
    x.body.replaceChildren(results);
    x.actions(
      plans.length ? txt("确认写入", "Confirm") + " · " + plans.length : null,
      async () => {
        const lines = [];
        await oneReport(t("skills"), async () => {
          for (const req of plans) {
            try {
              const p = await desk(req);
              if (req.location)
                localStorage.setItem(
                  "skill-source:" + p.path,
                  JSON.stringify({
                    location: req.location,
                    subdir: req.subdir,
                  }),
                );
              else localStorage.removeItem("skill-source:" + p.path);
              lines.push(
                row(
                  skillName(req.to) + " ✓",
                  p.backup ? txt("备份 ", "Backup ") + p.backup : p.path,
                ),
              );
            } catch (e) {
              lines.push(row(skillName(req.to), String(e)));
            }
          }
        });
        x.body.replaceChildren(...lines);
        x.actions();
        await refreshPage();
      },
    );
  });
}
function fileList(files) {
  const f = el("details", "skill-files");
  f.append(
    el("summary", "", t("skillFiles") + " · " + files.length),
    el("pre", "", files.join("\n")),
  );
  return f;
}
const filesFor = (kind, scope) =>
  kind === "notes"
    ? Object.keys(names)
    : kind === "api"
      ? Object.keys(protocols)
      : kind === "mcp"
        ? ["codex", "claude", "cursor", "opencode"]
        : scope ? ["codex", "claude", "cursor"]
        : ["codex", "claude", "opencode"];
const kindTitle = (k) =>
  k === "notes" ? txt("项目记忆", "Project notes") : t(k);
function formatRule(text, from, to) {
  if (from === "cursor")
    text = text.replace(/^---\r?\n[\s\S]*?\r?\n---\r?\n?/, "");
  return to === "cursor"
    ? "---\ndescription: Turnraft\nalwaysApply: false\n---\n" + text
    : text;
}
function changeDetails(plan) {
  const block = el("div");
  block.append(
    row(plan.path, (plan.before || 0) + " B → " + (plan.after || 0) + " B"),
  );
  const impact = historyImpact(plan.codex_history);
  if (impact) block.append(impact);
  if (plan.details?.layout)
    block.append(row("OpenCode", layoutName(plan.details.layout)));
  if (plan.details?.server) {
    block.append(
      el("pre", "desk-code", JSON.stringify(plan.details.server, null, 2)),
    );
    if (plan.details.omitted_env.length)
      block.append(
        row(
          txt("未复制的环境变量", "Omitted variables"),
          plan.details.omitted_env.join(", "),
        ),
      );
  }
  if (plan.diff) block.append(el("pre", "desk-code", plan.diff));
  return block;
}
function layoutName(value) {
  return value === "direct"
    ? "mcp.<name> · enabled"
    : "mcp.servers.<name> · disabled";
}

const mcpFiles = new Map();

async function openCodeFiles(project) {
  const { files, selected } = await desk({ op: "mcp_files", kind: "mcp", app: "opencode", project });
  const remembered = mcpFiles.get(project || "");
  const file = files.some(row => row.file === remembered) ? remembered : selected;
  return { file, files };
}

function fileInfo(row) {
  if (row.invalid) return txt("无法读取", "Unreadable");
  if (!row.exists) return txt("新文件", "New file");
  return [row.count + txt(" 个服务", row.count === 1 ? " service" : " services"), row.layout && layoutName(row.layout)]
    .filter(Boolean).join(" · ");
}

async function chooseOpenCodeFile(project, source = false) {
  const { file, files } = await openCodeFiles(project);
  if (files.length === 1) return file;
  const dialog = sheet(source ? txt("选择 OpenCode 来源文件", "Choose the OpenCode source")
    : txt("选择 OpenCode 目标文件", "Choose the OpenCode destination"));
  dialog.d.classList.add("mcp-layout");
  return new Promise(resolve => {
    for (const row of files) {
      const choice = action("", "mcp-format", () => {
        resolve(row.file);
        dialog.close();
      });
      choice.disabled = !!row.invalid || (source && !row.exists);
      choice.append(el("code", "", row.file), el("span", "", fileInfo(row)), icon("right"));
      dialog.body.append(choice);
    }
    dialog.d.addEventListener("close", () => resolve(null), { once: true });
  });
}

// Ask once per first write, including a batch. No binary is run to infer a version.
async function openCodeLayout(project, file) {
  const doc = await desk({ kind: "mcp", op: "get", app: "opencode", project, file });
  if (doc.layout) return doc.layout;
  const dialog = sheet(txt("选择 OpenCode 配置格式", "Choose the OpenCode format"));
  dialog.d.classList.add("mcp-layout");
  dialog.body.append(
    el("p", "desk-path", doc.path),
    el("p", "", txt(
      "这个文件还没有 MCP 服务。请选择客户端支持的格式。已有配置不会转换。",
      "This file has no MCP entries. Choose the format your client accepts. Existing settings stay in place.",
    )),
  );
  return new Promise(resolve => {
    for (const [value, label] of [
      ["direct", txt("已在 OpenCode 1.3.3 验证", "Tested with OpenCode 1.3.3")],
      ["servers", txt("已在 OpenCode 2.6.7 验证", "Tested with OpenCode 2.6.7")],
    ]) {
      const choice = action("", "mcp-format", () => {
        resolve(value);
        dialog.close();
      });
      choice.append(el("code", "", layoutName(value)), el("span", "", label), icon("right"));
      dialog.body.append(choice);
    }
    dialog.d.addEventListener("close", () => resolve(null), { once: true });
  });
}

async function confirmChange(req, parent) {
  if (req.kind === "mcp" && req.app === "opencode" && ["copy","add"].includes(req.op)) {
    const file = req.file || await chooseOpenCodeFile(req.project);
    if (!file) return;
    const layout = await openCodeLayout(req.project, file);
    if (!layout) return;
    req = { ...req, file, layout };
  }
  const plan = await desk(req);
  const x = sheet(
    plan.changed
      ? txt("核对变更", "Review changes")
      : txt("没有变化", "No change"),
  );
  x.body.append(changeDetails(plan));
  if (!plan.changed) return;
  x.body.append(
    el(
      "p",
      "desk-meta",
      req.op === "edit" ? txt("写入前自动备份。上方显示文件原文差异。", "A snapshot is saved first. The diff shows file text.") : txt(
        "写入前自动备份。配置值已隐藏，变更可能影响工具权限或连接地址。",
        "A snapshot is saved first. Hidden settings may change access or endpoints.",
      ),
    ),
  );
  x.actions(txt("确认写入", "Apply"), async () => {
    await desk({ ...req, version: plan.version });
    x.close();
    parent?.close();
    feedback(txt("已保存", "Saved"));
    refreshPage();
  });
}
function configureServer(base, server) {
  const env = !!server,
    x = sheet(
      env
        ? txt("环境变量", "Environment")
        : txt("添加 MCP 服务", "Add MCP server"),
    );
  const name = input(env ? "KEY" : txt("服务名", "Server name"));
  const cmd = input(
    env ? txt("新值", "New value") : "https://…",
    "",
    env ? "password" : "text",
  );
  const args = input(txt("参数 JSON 数组", "Arguments as JSON array"), "[]");
  const type = picker(
    [
      ["http", "HTTP"],
      ["stdio", "stdio"],
    ],
    "http",
    (v) => {
      args.hidden = v === "http";
      cmd.placeholder = args.hidden ? "https://…" : "command";
    },
  );
  type.setAttribute("aria-label", txt("传输方式", "Transport"));
  args.hidden = true;
  if (env) {
    for (const variable of server.env)
      x.body.append(
        row(
          variable,
          "••••••",
          button(txt("移除", "Remove"), () =>
            confirmChange(
              { ...base, op: "env", name: server.name, variable },
              x,
            ),
          ),
        ),
      );
    x.body.append(
      el(
        "p",
        "desk-meta",
        txt(
          "同名变量会被替换。变量值会写入该配置文件。",
          "Matching variables are replaced in this file.",
        ),
      ),
    );
  } else x.body.append(type);
  x.body.append(name, cmd, args);
  x.actions(txt("预览", "Preview"), () => {
    if (!name.value.trim() || !cmd.value)
      throw txt("请填写必填项", "Complete both fields");
    return confirmChange(
      env
        ? {
            ...base,
            op: "env",
            name: server.name,
            variable: name.value.trim(),
            value: cmd.value,
          }
        : {
            ...base,
            op: "add",
            name: name.value.trim(),
            server: args.hidden
              ? { url: cmd.value }
              : { command: cmd.value, args: JSON.parse(args.value) },
          },
      x,
    );
  });
}
async function extensions(request) {
  const history = toolPage === "history",
    kind = history
      ? extensionKind
      : toolPage === "rules" && extensionKind === "notes" && extensionScope
        ? "notes"
        : toolPage;
  const project = kind === "api" ? null : extensionScope;
  const a = area();
  if (kind !== "api")
    side().append(
      scopeMenu(project, (v) => {
        extensionScope = v;
        if (!v && extensionKind === "notes") extensionKind = "rules";
        refreshPage();
      }),
    );
  const apps = filesFor(kind, project);
  if (!apps.includes(extensionApp)) extensionApp = apps[0];
  const app = extensionApp;
  for (const id of apps)
    side().append(
      agentChoice(id, app === id, () => {
        extensionApp = id;
        ruleFile = null;
        refreshPage();
      }),
    );
  const controls = group(),
    base = {
      kind,
      app,
      project,
      file: app === "cursor" && kind === "rules" ? ruleFile : null,
    };
  if (history || (toolPage === "rules" && project)) {
    const kinds = history ? ["api", "mcp", "rules"] : ["rules"];
    if (extensionScope) kinds.push("notes");
    controls.append(
      picker(
        kinds.map((k) => [k, kindTitle(k)]),
        kind,
        (v) => {
          extensionKind = v;
          refreshPage();
        },
        {
          id: "config-kind",
          label: history ? txt("备份类型", "Backup type") : txt("文件类型", "File type"),
          symbol: kind === "notes" ? "document" : kind,
        },
      ),
    );
  }
  if (toolPage === "mcp") controls.append(button(t("heatmap"), () => openActivity("mcp")));
  a.replaceChildren(heading(t(toolPage), controls));
  if (kind === "mcp" && app === "opencode") {
    const { file, files } = await openCodeFiles(project);
    if (request !== toolRequest) return;
    base.file = file;
    if (files.length > 1) {
      side().append(picker(
        files.map(row => [row.file, row.file + " · " + fileInfo(row)]),
        file,
        value => {
          mcpFiles.set(project || "", value);
          refreshPage();
        },
        { id: "mcp-file", label: txt("MCP 配置文件", "MCP configuration file"),
          display: text => text.split(" · ")[0] },
      ));
    }
  }
  // A broken MCP file must not prevent opening its backups. Only the
  // Cursor rules picker needs a directory listing before the catalog.
  if (history && !(app === "cursor" && kind === "rules")) {
    const catalog = await desk({ ...base, op: "backups" });
    if (request !== toolRequest) return;
    a.append(el("p", "desk-path", catalog.path));
    showBackups(base, controls, catalog);
    return;
  }
  const doc = await desk({ ...base, op: "get" });
  if (request !== toolRequest) return;
  if (doc.files.length)
    controls.append(
      picker(
        [...new Set(["turnraft.mdc", ...doc.files])].map((x) => [x, x]),
        ruleFile || "turnraft.mdc",
        (v) => {
          ruleFile = v;
          refreshPage();
        },
        { label: txt("规则文件", "Rule file"), symbol: "document" },
      ),
    );
  a.append(el("p", "desk-path", doc.path));
  if (history) {
    const catalog = await desk({ ...base, op: "backups" });
    if (request === toolRequest) showBackups(base, controls, catalog);
    return;
  }
  if (kind !== "mcp") {
    const text = el("textarea", "desk-editor");
    text.spellcheck = false;
    text.value = doc.body || "";
    text.placeholder =
      kind === "notes"
        ? txt(
            "保存在 Turnraft 本机目录，记录项目决策和待办",
            "Private Turnraft project notes",
          )
        : "Markdown";
    a.append(text);
    controls.append(
      button(t("copyTo"), () => {
        const x = sheet(t("copyTo")),
          dest = picker(
            apps.filter((k) => k !== app).map((k) => [k, names[k]]),
          );
        dest.setAttribute("aria-label", txt("目标 Agent", "Target agent"));
        x.body.append(
          dest,
          el(
            "p",
            "desk-meta",
            txt(
              "复制当前文本。Cursor 规则会转换文件头，原适用范围需重新核对。",
              "Copies current text. Review the scope after Cursor header conversion.",
            ),
          ),
        );
        x.actions(txt("预览", "Preview"), async () => {
          const target = { kind, app: dest.value, project };
          const other = await desk({ ...target, op: "get" });
          await confirmChange(
            {
              ...target,
              op: "edit",
              text: formatRule(text.value, app, dest.value),
              hash: other.hash,
            },
            x,
          );
        });
      }),
      button(
        txt("保存", "Save"),
        () =>
          confirmChange({
            ...base,
            op: "edit",
            hash: doc.hash,
            text: text.value,
          }),
        true,
      ),
    );
    return;
  }
  showMcpServers(request, base, controls, doc);
}

function commandStatus(item) {
  const source = {
    path: "PATH", nvm: "nvm",
    user: txt("用户目录", "User directory"),
    system: txt("系统目录", "System directory"),
    absolute: txt("绝对路径", "Absolute path"),
  };
  const problem = {
    relative: txt("请改用绝对路径或命令名", "Use an absolute path or a command name"),
    not_executable: txt("无法执行，请检查文件类型和权限", "Check file type and execute permissions"),
    missing: txt("未找到，请检查安装位置或使用绝对路径", "Not found. Check installation or use an absolute path"),
    invalid: txt("请检查命令和传输类型", "Check the command and transport"),
  };
  if (item.status === "found")
    return txt("已找到", "Found") + " · " + source[item.source];
  return problem[item.status] || problem.invalid;
}

function showMcpServers(request, base, controls, doc) {
  const a = area(), { app, project } = base;
  if (app === "opencode" && doc.layout)
    a.querySelector(".desk-path").append(" · " + layoutName(doc.layout));
  const feedbackLine = el("div", "mcp-notice");
  feedbackLine.setAttribute("role", "status");
  a.append(feedbackLine);
  const statuses = new Map(), tests = [];
  let busy = false, stale = false;

  // Keep a result on its own row. Navigating away discards late responses.
  async function inspect(action) {
    if (busy || stale) return;
    busy = true;
    for (const b of tests) b.disabled = true;
    feedbackLine.textContent = t("loading");
    try {
      const render = await action();
      if (request === toolRequest) render();
    } catch (error) {
      if (request !== toolRequest) return;
      const message = String(error);
      if (message.includes("MCP settings changed")) {
        stale = true;
        for (const status of statuses.values()) status.textContent = "";
        feedbackLine.replaceChildren(
          txt("配置已更改，请刷新后再检查。", "Settings changed. Refresh before checking again."),
          button(t("refresh"), refreshPage),
        );
      } else {
        feedbackLine.textContent = message === "Cancelled" ? txt("已取消", "Cancelled")
          : ["invalid","relative","missing","not_executable"].includes(message)
            ? commandStatus({ status: message }) : message;
      }
    } finally {
      busy = false;
      for (const b of tests) b.disabled = stale;
    }
  }
  function testButton(label, run) {
    const b = action(label, "secondary", () => inspect(run));
    tests.push(b);
    return b;
  }
  function check(name) {
    return async () => {
      const result = await desk({ ...base, op: "check_commands", hash: doc.hash, name });
      return () => {
        let checked = 0;
        for (const item of result.items) {
          const status = statuses.get(item.name);
          if (!status || item.status === "remote" || item.status === "disabled") continue;
          checked++;
          status.dataset.ok = String(item.status === "found");
          status.textContent = commandStatus(item);
        }
        feedbackLine.textContent = txt(
          "已检查 " + checked + " 个命令，" + result.issues + " 个需处理。未启动服务。",
          checked + " checked · " + result.issues + " issues · No servers started.",
        );
      };
    };
  }
  if (doc.items.filter((s) => s.enabled && s.local).length > 1)
    controls.append(testButton(txt("检查全部命令", "Check all binaries"), check()));
  controls.append(
    button(txt("添加服务", "Add server"), () => configureServer(base), true),
  );
  if (!doc.items.length)
    a.append(el("p", "blank", txt("还没有 MCP 服务", "No MCP servers here")));
  for (const s of doc.items) {
    const req = { ...base, name: s.name };
    const actions = group();
    const local = s.local;
    const status = el("span", "mcp-status");
    statuses.set(s.name, status);
    if (s.enabled) {
      if (local) {
        actions.append(
          testButton(txt("检查命令", "Check binary"), check(s.name)),
        );
      }
      actions.append(
        testButton(local ? txt("运行测试", "Run test") : txt("测试连接", "Test"), async () => {
          status.textContent = "";
          const result = local
            ? await invoke("test_stdio", { app, project, file: base.file, name: s.name, hash: doc.hash })
            : await desk({ ...req, op: "probe", hash: doc.hash });
          return () => {
            status.dataset.ok = "true";
            status.textContent = result.protocol + " · " + result.ms + " ms";
            feedbackLine.textContent = "";
          };
        }),
        button(t("copyTo"), () => {
          const x = sheet(t("copyTo"));
          for (const id of filesFor("mcp", project).filter((v) => v !== app))
            x.body.append(
              button(names[id], () =>
                confirmChange({ ...req, op: "copy", from: app, from_file: base.file, app: id, file: null }, x),
              ),
            );
        }),
      );
    }
    const toggle = () => confirmChange({ ...req, op: "toggle", enable: !s.enabled, id: s.id });
    if (s.inherited) actions.append(el("span", "desk-meta", txt("继承配置已停用", "Inherited server disabled")));
    else if (!s.enabled) actions.append(button(t("skillEnable"), toggle));
    const more = toolButton("dots", "moreActions", () => {});
    more.setAttribute("aria-label", t("moreActions") + " · " + s.name);
    more.setAttribute("aria-haspopup", "menu");
    more.setAttribute("aria-expanded", "false");
    actions.append(more);
    const line = row(
      s.name,
      [s.command || s.host, s.env.join(", ")].filter(Boolean).join(" · "),
      actions,
    );
    bindItemMenu(line, more, (item, popup) => {
      item("heatmap", "usage", () => openActivity("mcp", s.name));
      if (local && s.enabled)
        item("mcpEnv", "edit", () => configureServer(base, s));
      if (s.enabled) {
        popup.append(el("hr"));
        item("skillDisable", "disable", () => toggle().catch((err) => feedback(String(err))));
      }
    });
    line.classList.add("mcp-server");
    line.firstChild.append(status);
    a.append(line);
  }
}

function environment(project) {
  const x = sheet(t("environment"));
  const sessions = state.rows.filter((r) => r.project === project);
  const from = picker(
    [...new Set(sessions.map((r) => r.app))].map((a) => [a, names[a]]),
    null,
    destinations,
    { label: txt("来源 Agent", "Source agent") },
  );
  const to = picker([]);
  to.setAttribute("aria-label", txt("目标 Agent", "Target agent"));
  function destinations() {
    to.setOptions(
      Object.keys(names)
        .filter((id) => id !== from.value)
        .map((id) => [id, names[id]]),
    );
  }
  destinations();
  const selected = new Set(["sessions", "rules", "skills"]);
  const sections = [
    ["sessions", txt("历史会话", "Conversations")],
    ["rules", t("rules")],
    ["skills", txt("项目技能", "Project skills")],
    ["mcp", "MCP"],
    ["notes", kindTitle("notes")],
    ["api", txt("当前 API 方案 · 不含密钥", "Active API profile · no key")],
  ];
  x.body.append(el("p", "desk-path", project), group(from, "→", to));
  for (const [key, label] of sections)
    x.body.append(
      tick(label, selected.has(key), (v) =>
        v ? selected.add(key) : selected.delete(key),
      ),
    );
  x.actions(txt("预览复制", "Preview copy"), async () => {
    const src = from.value,
      target = to.value,
      tasks = [],
      notes = [];
    const queue = (title, run, detail, sensitive = false) =>
      tasks.push({ title, run, detail, sensitive });
    const attempt = async (label, fn) => {
      try {
        await fn();
      } catch (e) {
        notes.push(label + " · " + String(e));
      }
    };
    const prepare = async (label, req) => {
      const plan = await desk(req);
      if (plan.changed) {
        queue(
          label,
          () => desk({ ...req, version: plan.version }),
          changeDetails(plan),
        );
        if (req.kind === "mcp")
          tasks.at(-1).server = {
            name: req.name,
            file: req.file,
            from_file: req.from_file,
            path: plan.path,
            details: plan.details,
            hash: plan.hash,
          };
      } else notes.push(label + " · " + txt("内容相同", "Identical"));
    };
    if (!selected.size) throw txt("请选择要复制的内容", "Select items");
    for (const [kind, label] of sections.filter(([k]) => selected.has(k)))
      await attempt(label, async () => {
        const n = tasks.length;
        if (kind === "sessions") {
          const keys = sessions.filter((r) => r.app === src).map((r) => r.key);
          const plans = await invoke("preview_project", { keys, project });
          for (const p of plans) {
            const row = sessions.find((r) => r.key === p.key);
            const title = row ? copyItemTitle(row, p) : p.key;
            if (p.duplicates[target] || Object.hasOwn(p.originals,target)) {
              notes.push(title + " · " + (p.duplicates[target] ? txt("同一来源版本","Same source version") : txt("从目标复制而来","Originally from destination")));
              continue;
            }
            if (p.copies?.[target]) {
              notes.push(title + " · " + txt("已有复制记录","Previous copy"));
              continue;
            }
            if (!p.targets.includes(target)) {
              notes.push(
                title + " · " + (p.issue || txt("目标不可用", "Unavailable")),
              );
              continue;
            }
            queue(
              label + " · " + title,
              async () => {
                const [result] = await invoke("migrate_project", {
                  project, to: target,
                  items: [{ key:p.key, version:p.version }],
                });
                if (result.error) throw result.error;
                if (result.previous) throw txt("已有复制记录，已跳过","Previous copy, skipped");
              },
              el(
                "p",
                "desk-meta",
                [
                  messageCount(p.count),
                  transferSummary([p], target),
                  p.privacy?.records
                    ? credentialCount(p.privacy.records) +
                      txt("，勾选后保留原文", " · included unchanged if selected")
                    : "",
                ].filter(Boolean).join(" · "),
              ),
              Boolean(p.privacy?.records),
            );
          }
        } else if (kind === "skills") {
          const id = (a) => "project-" + (a === "new-qoder" ? "qoder-cli" : a);
          const data = await invoke("skill_list", { project });
          for (const s of data.items.filter(
            (s) => s.key.app === id(src) && !s.key.disabled,
          ))
            await attempt(s.name, async () => {
              const p = await invoke("skill_preview", { project, key: s.key });
              if (!p.targets.includes(id(target)))
                throw txt("同名或目标不可用", "Duplicate or unavailable");
              queue(
                label + " · " + s.name,
                () =>
                  invoke("skill_apply", {
                    project,
                    key: s.key,
                    operation: { action: "copy", to: id(target) },
                    version: p.version,
                  }),
                fileList(p.files),
              );
            });
        } else if (kind === "api") {
          if (!protocols[src] || !protocols[target])
            throw txt("该 Agent 不支持 API 方案", "Profiles unavailable");
          const status = await invoke("profiles", { app: src });
          const p = status.profiles.find((p) => p.id === status.active);
          if (!p || status.conflict)
            throw txt("没有可用的启用方案", "No active profile");
          if (!protocols[target].includes(p.protocol))
            throw txt("协议不兼容", "Protocol mismatch");
          queue(
            label + " · " + p.name,
            async () => {
              apiApp = target;
              setTool("api");
              await refreshPage();
              editor(await invoke("profiles", { app: target }), null, false, {
                name: p.name,
                model: p.model,
                endpoint: p.endpoint,
                protocol: p.protocol,
              });
            },
            row(
              p.model,
              txt(
                "仅预填，需自行填写密钥并保存",
                "Draft only. Enter a key to save.",
              ),
            ),
          );
        } else {
          const base = { kind, project };
          const selectSource = kind === "mcp" && src === "opencode";
          const fromFile = selectSource ? await chooseOpenCodeFile(project, true) : null;
          if (selectSource && !fromFile) throw txt("已取消选择文件", "File selection cancelled");
          const doc = await desk({ ...base, op: "get", app: src, file: fromFile });
          if (kind === "mcp") {
            const active = doc.items.filter((s) => s.enabled);
            const selectTarget = target === "opencode" && active.length;
            const file = selectTarget ? await chooseOpenCodeFile(project) : null;
            if (selectTarget && !file) throw txt("已取消选择文件", "File selection cancelled");
            const layout = selectTarget ? await openCodeLayout(project, file) : null;
            if (selectTarget && !layout)
              throw txt("已取消选择配置格式", "Format selection cancelled");
            for (const srv of active)
              await attempt(srv.name, () =>
                prepare("MCP · " + srv.name, {
                  ...base,
                  op: "copy",
                  from: src,
                  app: target,
                  name: srv.name,
                  file,
                  from_file: fromFile,
                  layout,
                }),
              );
          } else {
            const docs =
              src === "cursor" && doc.files.length
                ? await Promise.all(
                    doc.files.map((file) =>
                      desk({ ...base, op: "get", app: src, file }),
                    ),
                  )
                : [doc];
            const text = docs
              .filter((d) => d.body)
              .map((d) => formatRule(d.body, src, target))
              .join("\n\n");
            if (text) {
              const other = await desk({ ...base, op: "get", app: target });
              if (other.exists)
                throw txt(
                  "目标已存在，可在规则页对比后复制",
                  "Destination exists. Review in Rules.",
                );
              await prepare(label, {
                ...base,
                op: "edit",
                app: target,
                hash: other.hash,
                text,
              });
            }
          }
        }
        if (n === tasks.length)
          notes.push(label + " · " + txt("没有可复制项", "No eligible items"));
      });
    x.body.replaceChildren(
      el("strong", "", names[src] + " → " + names[target]),
    );
    for (const task of tasks) {
      task.checked = !task.sensitive;
      x.body.append(
        tick(task.title, task.checked, (v) => (task.checked = v)),
        task.detail,
      );
    }
    if (notes.length)
      x.body.append(
        el(
          "pre",
          "desk-code",
          txt("跳过", "Skipped") + "\n" + notes.join("\n"),
        ),
      );
    x.actions(
      tasks.length ? txt("复制所选", "Copy selected") : null,
      async () => {
        const chosen = tasks.filter((t) => t.checked);
        if (!chosen.length) throw txt("请选择内容", "Select items");
        const results = [];
        await oneReport(t("environment"), async () => {
          const servers = chosen.filter((t) => t.server).map((t) => t.server);
          if (servers.length) {
            try {
              const req = {
                kind: "mcp",
                op: "copy_set",
                app: target,
                from: src,
                project,
                names: servers.map((s) => s.name),
                layout: servers[0].details.layout,
                file: servers[0].file,
                from_file: servers[0].from_file,
              };
              const batch = await desk(req);
              if (
                servers.some(
                  (s, i) =>
                    s.path !== batch.path || s.hash !== batch.hash ||
                    JSON.stringify(s.details) !==
                      JSON.stringify(batch.details[i]),
                )
              )
                throw txt("预览已过期", "Preview expired");
              await desk({ ...req, version: batch.version });
              results.push("✓ MCP · " + servers.length);
            } catch (e) {
              results.push("MCP · " + String(e));
            }
          }
          for (const task of chosen.filter((t) => !t.server)) {
            try {
              await task.run();
              results.push("✓ " + task.title);
            } catch (e) {
              results.push(task.title + " · " + String(e));
            }
          }
        });
        x.body.replaceChildren(el("pre", "desk-code", results.join("\n")));
        x.actions();
        await scan(state.key);
      },
    );
  });
}
