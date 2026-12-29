"use strict";

// Checking the local CLI index is opt-in. Opening the reader and copying
// sessions must still work without running any external client.
function canOpenCodex(report, project) {
  return !!project && /Mac/.test(navigator.platform) &&
    report?.status === "listed" && report.custom_home === false;
}

async function requestCodexOpen(key, project, scope) {
  try {
    return await (scope
      ? teamRequest("open-codex", { ...scope, key, project })
      : desk({ op: "codex_open", key, project }));
  } catch {
    return { report: { status: "unavailable" }, sent: false };
  }
}

function codexLaunchError() {
  return txt(
    "无法打开 Codex。请检查桌面应用是否已安装，也可以复制会话 ID。",
    "Could not open Codex. Check the desktop installation or copy the thread ID.",
  );
}

function codexOpenButton(panel, key, project, update, scope, title) {
  let timer;
  const open = button(title ? "" : t("openCodex"), () =>
    panel.run(async () => {
      const result = await requestCodexOpen(key, project, scope);
      if (!panel.d.open) return;
      if (!canOpenCodex(result?.report, project)) {
        update(result?.report || { status: "unavailable" });
      } else if (!result.sent) {
        panel.error.textContent = codexLaunchError();
      } else {
        const sent = txt("已发送打开请求", "Open request sent");
        open.replaceChildren(title ? "" : sent, icon("check"));
        clearTimeout(timer);
        timer = setTimeout(() => {
          open.replaceChildren(title ? "" : t("openCodex"), icon("external"));
        }, 2200);
      }
    }), !title);
  open.classList.add("codex-open");
  open.setAttribute("aria-live", "polite");
  if (title) {
    open.classList.remove("secondary");
    open.title = t("openCodex") + " · " + title;
    open.setAttribute("aria-label", open.title);
  }
  open.append(icon("external"));
  return open;
}

function checkCodexList(key, project, scope, initial) {
  const panel = sheet(t("checkCodex"));
  panel.d.classList.add("codex-list");
  const id = key.slice("codex:".length);
  const copy = action(id, "thread-key", () => copyValue(id));
  copy.title = txt("复制会话 ID", "Copy thread ID");
  copy.append(icon("duplicate"));
  const status = el("strong");
  status.setAttribute("role", "status");
  const detail = el("p");
  const home = el(
    "p",
    "caution",
    txt(
      "已使用自定义 CODEX_HOME，请核对桌面端是否使用同一目录。",
      "Custom CODEX_HOME in use. Check that the desktop uses the same directory.",
    ),
  );
  home.hidden = true;
  panel.body.append(copy, status, detail, home);
  const states = codexMessages();
  async function inspect(refresh) {
    status.textContent = refresh
      ? txt("正在刷新索引…", "Refreshing index…")
      : txt("正在查询 Codex CLI…", "Checking Codex CLI…");
    detail.textContent = "";
    let report;
    try {
      if (scope) {
        const checks = await teamRequest("codex-check", {
          id: scope.id, keys: [key], project, refresh,
        });
        report = checks[key];
      } else {
        report = await desk({ op: "codex_check", key, project, refresh });
      }
    } catch {
      report = null;
    }
    if (panel.d.open) render(report);
  }
  function render(report) {
    const code = report?.status;
    const retry = code === "unindexed";
    let [heading, hint] = states[code] || states.unavailable;
    if (report?.refresh_attempted) {
      if (code === "listed")
        heading = txt(
          "已刷新索引，列表中已找到这条会话",
          "Index refreshed. Thread found.",
        );
      if (retry) {
        heading = txt("刷新后仍未列出", "Still absent after refresh");
        hint = txt(
          "请核对 Codex CLI 版本和数据目录。无需重复复制。",
          "Check the Codex CLI version and home directory before trying again.",
        );
      }
    }
    status.textContent = heading;
    detail.textContent = hint;
    home.hidden = !report?.custom_home;
    panel.d.dataset.status = code || "unavailable";
    panel.actions(
      retry ? txt("刷新索引", "Refresh index") : txt("重新检查", "Check again"),
      () => inspect(retry),
    );
    panel.bar.firstChild.textContent = t("close");
    if (!scope?.viewOnly && canOpenCodex(report, project)) {
      panel.bar.lastChild.className = "secondary";
      panel.bar.append(codexOpenButton(panel, key, project, render, scope));
    }
  }
  if (initial) {
    render(initial);
    if (canOpenCodex(initial, project)) panel.error.textContent = codexLaunchError();
  } else inspect(false);
}

function codexMessages() {
  const unlisted = [
    txt(
      "本地文件已找到，索引中还没有这条会话",
      "Local file found, missing from the index",
    ),
    txt(
      "可以让 Codex 读取这条会话的元数据，再检查列表。不会发送消息或创建新副本。",
      "Ask Codex to read this thread’s metadata and recheck the list. No messages are sent or copies created.",
    ),
  ];
  return {
    listed: [
      txt("已在 Codex 列表中找到", "Found in the Codex list"),
      txt(
        "当前项目和账号的 CLI 列表包含这条会话。若桌面端仍未显示，请核对项目目录和账号，再重新打开项目。",
        "The CLI lists this thread for the current project and account. If the desktop does not show it, verify the folder and account and reopen the project.",
      ),
    ],
    unindexed: unlisted,
    archived: [
      txt("已在 Codex 中归档", "Archived in Codex"),
      txt(
        "请在 Codex 的归档列表中恢复这条会话。",
        "Restore this thread from the archive in Codex.",
      ),
    ],
    missing: [
      txt("未找到本地会话文件", "Local session file missing"),
      txt(
        "请核对 Codex 的数据目录，以及会话是否已移动或删除。",
        "Check the Codex home directory and whether the session was moved or deleted.",
      ),
    ],
    account_filtered: [
      txt("当前账号看不到这条会话", "Hidden by the current account filter"),
      txt(
        "请核对创建会话时使用的账号。",
        "Check the account that created the thread.",
      ),
    ],
    provider_filtered: [
      txt("当前模型供应商筛选掉了这条会话", "Hidden by the provider filter"),
      txt(
        "请核对 Codex 当前使用的模型供应商与创建会话时是否一致。",
        "Check which model provider was in use when this thread was created.",
      ),
    ],
    non_interactive: [
      txt("后台会话", "Background thread"),
      txt(
        "Codex 的交互会话列表不包含这条记录。",
        "Codex excludes this thread from its interactive list.",
      ),
    ],
    project_mismatch: [
      txt("项目目录不一致", "Project folders differ"),
      txt(
        "索引与本地文件记录的项目路径不同，请检查项目是否移动过。",
        "The indexed folder differs from the local file. Check whether the project moved.",
      ),
    ],
    conflict: [
      txt("无法确认会话身份", "Cannot verify this thread"),
      txt(
        "请检查是否存在重复 ID、文件路径冲突或损坏的会话头。",
        "Check for duplicate IDs, conflicting paths or invalid session headers.",
      ),
    ],
    cli_missing: [
      txt("找不到 Codex CLI", "Codex CLI not found"),
      txt(
        "请确认已安装 Codex CLI，并能通过 PATH 找到它。",
        "Check the Codex CLI installation and PATH.",
      ),
    ],
    unavailable: [
      txt("暂时无法检查列表", "Cannot check the list"),
      txt(
        "请检查 Codex CLI 版本和本地配置，再重试。",
        "Check your Codex CLI version and configuration and try again.",
      ),
    ],
  };
}

function codexBatchButton(button, rows, project) {
  button.hidden = !rows.length;
  button.onclick = null;
  if (!rows.length) return;
  button.replaceChildren(
    icon("refresh"),
    t("checkCodex") + " · " + rows.length,
  );
  button.onclick = () => checkCodexBatch(rows, project);
}

// Bind the selected IDs to the folder shown when the dialog opened.
function checkCodexBatch(rows, project, runId) {
  const panel = sheet(t("checkCodex"));
  panel.d.classList.add("codex-batch");
  const summary = el("p", "index-summary");
  summary.setAttribute("role", "status");
  panel.d.querySelector("h2").after(summary);
  const states = codexMessages();
  const reports = new Map();
  const selection = new Set();
  const names = {
    listed: txt("已收录", "Listed"),
    unindexed: txt("待刷新", "Not indexed"),
    archived: txt("已归档", "Archived"),
    provider_filtered: txt("供应商筛选", "Provider filter"),
    account_filtered: txt("账号筛选", "Account filter"),
    non_interactive: txt("后台会话", "Background"),
    project_mismatch: txt("项目不符", "Project mismatch"),
    conflict: txt("文件冲突", "Conflict"),
    missing: txt("缺少文件", "Missing file"),
    cli_missing: txt("缺少 Codex CLI", "CLI missing"),
    unavailable: txt("无法核实", "Unverified"),
  };
  const ids = rows.map((row) => row.key);
  function render() {
    const groups = new Map();
    for (const row of rows) {
      const code = reports.get(row.key)?.status || "unavailable";
      if (!groups.has(code)) groups.set(code, []);
      groups.get(code).push(row);
    }
    const pending = groups.get("unindexed") || [];
    const listed = groups.get("listed")?.length || 0;
    const other = rows.length - listed - pending.length;
    const total = listed + " / " + rows.length;
    summary.replaceChildren(
      el("strong", "", txt(total + " 条已收录", total + " listed")),
    );
    if (pending.length)
      summary.append(
        el(
          "span",
          "",
          txt(pending.length + " 条待刷新", pending.length + " not indexed"),
        ),
      );
    if (other)
      summary.append(
        el("span", "", txt(other + " 条需核对", other + " to review")),
      );
    panel.body.replaceChildren();
    let master;
    const inputs = new Map();
    const submit = () => panel.d.querySelector(":scope > .desk-group .primary");
    const sync = () => {
      if (!master) return;
      master.checked = selection.size === pending.length;
      master.indeterminate = selection.size > 0 && !master.checked;
      const label = txt("刷新所选索引", "Refresh selected");
      submit().disabled = !selection.size;
      submit().textContent = label + " · " + selection.size;
    };
    if ([...reports.values()].some((r) => r.custom_home))
      panel.body.append(
        el(
          "p",
          "caution",
          txt(
            "使用自定义 CODEX_HOME，请核对桌面端的数据目录。",
            "Custom CODEX_HOME in use. Check the desktop data directory.",
          ),
        ),
      );
    const order = [
      "unindexed",
      ...[...groups.keys()].filter((c) => c !== "listed" && c !== "unindexed"),
      "listed",
    ];
    for (const code of order) {
      const items = groups.get(code);
      if (!items) continue;
      const editable = code === "unindexed";
      const group = el("details", "index-group");
      group.dataset.state = code;
      group.open =
        editable || (!pending.length && (!other || code !== "listed"));
      const head = el("summary");
      head.append(
        icon("chevron"),
        el("strong", "", names[code]),
        el("span", "", items.length),
      );
      group.append(head);
      if (editable) {
        const toggle = tick(
          txt("全选待刷新会话", "Select all unindexed"),
          false,
          (on) => {
            for (const [key, input] of inputs) {
              input.checked = on;
              if (on) selection.add(key);
              else selection.delete(key);
            }
            sync();
          },
        );
        master = toggle.querySelector("input");
        toggle.classList.add("index-all");
        group.append(toggle);
      } else if (code !== "listed") {
        group.append(el("p", "", states[code][1]));
      }
      for (const row of items) {
        const line = el("div", "index-item");
        const id = row.key.slice(6);
        const name = el("span", "", row.title || t("untitled"));
        name.title = name.textContent;
        if (editable) {
          const entry = tick(name, selection.has(row.key), (on) => {
            if (on) selection.add(row.key);
            else selection.delete(row.key);
            sync();
          });
          const box = entry.querySelector("input");
          box.value = row.key;
          inputs.set(row.key, box);
          line.append(entry);
        } else {
          if (code === "listed") line.append(icon("check"));
          line.append(name);
        }
        const copy = action(id.slice(0, 8), "index-key", () =>
          copyValue(id, () => {
            copy.firstChild.textContent = t("copied");
            setTimeout(() => {
              copy.firstChild.textContent = id.slice(0, 8);
            }, 1300);
          }),
        );
        copy.append(icon("duplicate"));
        copy.title = t("copyId") + " · " + id;
        copy.setAttribute("aria-label", copy.title);
        line.append(copy);
        if (!row.viewOnly && canOpenCodex(reports.get(row.key), project)) {
          const update = (report) => {
            reports.set(row.key, report);
            render();
          };
          const scope = runId ? { id: runId, call: row.call } : null;
          line.append(codexOpenButton(panel, row.key, project, update, scope, name.textContent));
        }
        group.append(line);
      }
      panel.body.append(group);
    }
    if (pending.length) {
      const failed = pending.some((r) => reports.get(r.key).refresh_attempted);
      panel.body.append(
        el(
          "p",
          "index-note",
          failed
            ? txt(
                "部分会话刷新后仍未列出，请核对 Codex CLI 和数据目录。",
                "Some threads are still missing after refresh. Check the CLI and home directory.",
              )
            : txt(
                "只让 Codex 读取所选会话的元数据，不发送消息或创建副本。",
                "Codex will read metadata for selected threads. No new messages or copies.",
              ),
        ),
      );
    } else if (listed === rows.length) {
      panel.body.append(
        el(
          "p",
          "index-note",
          txt(
            "当前项目和账号的 Codex CLI 列表已包含全部所选会话。",
            "The Codex CLI lists every selected thread for this project and account.",
          ),
        ),
      );
    }
    panel.actions(txt("重新检查", "Check again"), () =>
      inspect(pending.length ? [...selection] : ids, !!pending.length),
    );
    panel.d.querySelector(":scope > .desk-group button").textContent =
      t("close");
    sync();
    panel.body.scrollTop = 0;
  }
  async function inspect(keys, refresh) {
    if (!keys.length) return;
    summary.textContent = refresh
      ? txt("正在刷新索引…", "Refreshing index…")
      : txt("正在查询 Codex CLI…", "Checking Codex CLI…");
    let data;
    try {
      data = await (runId
        ? teamRequest("codex-check", { id: runId, keys, project, refresh })
        : desk({ op: "codex_check_many", keys, project, refresh }));
    } catch {
      data = null;
    }
    if (!panel.d.open) return;
    for (const key of keys) {
      const result = data?.[key];
      const report = Object.hasOwn(names, result?.status)
        ? result
        : { status: "unavailable" };
      reports.set(key, report);
      if (!refresh && report.status === "unindexed") selection.add(key);
      else selection.delete(key);
    }
    render();
  }
  inspect(ids, false);
}
