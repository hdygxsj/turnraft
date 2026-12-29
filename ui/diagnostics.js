"use strict";

function diagnosticTable(agents) {
  const table = el("table", "diagnostic-table");
  const header = table.createTHead().insertRow();
  for (const label of [
    "Agent",
    txt("会话存储", "Session storage"),
    txt("位置来源", "Location source"),
    txt("协作 CLI", "Team CLI"),
  ]) {
    const th = el("th", "", label);
    th.scope = "col";
    header.append(th);
  }
  const status = {
    present: txt("已找到", "Found"),
    missing: txt("未找到", "Not found"),
    symlink: txt("已跳过符号链接", "Symlink skipped"),
    relative: txt("已跳过相对路径", "Relative path skipped"),
    wrong_type: txt("路径类型不符", "Wrong path type"),
    inaccessible: txt("无法访问", "Inaccessible"),
    unsupported: txt("不适用", "N/A"),
  };
  const body = table.createTBody();
  for (const { agent, storage, storage_env, cli } of agents) {
    const row = body.insertRow();
    const th = el("th");
    th.scope = "row";
    th.append(badge(agent));
    row.append(th);
    function addStatus(key) {
      row
        .insertCell()
        .append(el("span", "diagnostic-status " + key, status[key]));
    }
    addStatus(storage);
    row.insertCell().append(storage_env
      ? el("code", "diagnostic-env", storage_env)
      : el("span", "diagnostic-status", txt("默认", "Default")));
    addStatus(cli === null ? "unsupported" : cli ? "present" : "missing");
  }
  return table;
}

// The local path belongs only in this disclosure. Never merge it into the
// shareable report or run anything automatically when the dialog opens.
function bundledCliDemo(command) {
  const details = el("details", "diagnostic-cli");
  const summary = el("summary", "", txt("在终端试用 Turnraft CLI", "Try Turnraft CLI in Terminal"));
  const copy = messageCopy(command, txt("复制命令", "Copy command"));
  const line = el("div");
  line.append(el("code", "", command), copy);
  details.append(summary, line, el("div", "diagnostic-note", txt(
    "粘贴到终端，离线复制并校验示例对话。命令含应用路径，仅供本机使用。",
    "Paste into Terminal to copy and verify an offline example. The command includes your local app path.",
  )));
  details.addEventListener("toggle", () => {
    if (details.open) details.scrollIntoView({ block: "nearest" });
  });
  return details;
}

function showDiagnostics() {
  const { d, body, error, close } = sheet(t("diagnostics"));
  d.setAttribute("aria-label", t("diagnostics"));
  d.classList.add("diagnostics");
  const bar = d.querySelector(".desk-group");
  const copy = button(
    txt("复制诊断报告", "Copy report"),
    async () => {
      await copyValue(JSON.stringify(report, null, 2), () => {
        copy.textContent = t("copied");
      });
    },
    true,
  );
  const refresh = button(txt("重新检查", "Check again"), check);
  bar.replaceChildren(button(t("close"), close), group(demoButton(), refresh, copy));
  let report;
  async function check() {
    refresh.disabled = copy.disabled = true;
    copy.textContent = txt("复制诊断报告", "Copy report");
    error.textContent = "";
    body.setAttribute("aria-busy", "true");
    body.replaceChildren(el("span", "", txt("正在检查…", "Checking…")));
    try {
      const [result, command] = await Promise.all([
        invoke("diagnostics"),
        invoke("bundled_cli_demo", { chinese: zh }).catch(() => null),
      ]);
      report = result;
      if (!d.open) return;
      const version = el(
        "div",
        "diagnostic-version",
        "Turnraft " + report.version,
      );
      version.append(el("span", "", report.os + " · " + report.arch));
      const mode = el(
        "div",
        "diagnostic-mode",
        txt("新建 Codex 协作对话", "New Codex team chats"),
      );
      mode.append(el("code", "", report.codex_chat));
      body.replaceChildren(version);
      body.scrollTop = 0;
      if (report.agents.some((a) => a.storage === "relative"))
        body.append(el("div", "diagnostic-warning", txt(
          "请将标出的环境变量改为绝对路径，再重启 Turnraft。已跳过的来源不会改用默认目录。",
          "Set the highlighted variables to absolute paths and restart Turnraft. Skipped sources do not fall back to default locations.",
        )));
      body.append(diagnosticTable(report.agents), mode);
      if (typeof command === "string" && command)
        body.append(bundledCliDemo(command));
      const note = (cn, en) =>
        body.append(el("div", "diagnostic-note", txt(cn, en)));
      if (report.custom_codex_home && !report.agents.some((a) => a.agent === "codex" && a.storage === "relative"))
        note(
          "已自定义 CODEX_HOME。若找不到协作对话，请确认 Codex 与 Turnraft 使用同一目录。",
          "Custom CODEX_HOME. For missing chats, check that Codex and Turnraft use the same directory.",
        );
      if (
        report.agents.some((a) => !["present", "missing", "relative"].includes(a.storage))
      )
        note(
          "请核对会话路径的类型和访问权限。Turnraft 会跳过指向其他位置的会话根目录。",
          "Check storage types and permissions. Turnraft skips symlinked session roots.",
        );
      if (report.agents.some((a) => a.storage === "missing" || a.cli === false))
        note(
          "只需安装要用的 Agent。找不到会话时，先在对应客户端完成一次对话。参与协作还需安装其 CLI。",
          "Only install the agents you use. Start a chat in the native app to create storage. Team members also need their CLI.",
        );
      note(
        "仅检查路径和程序是否存在。报告不含路径、对话或密钥。",
        "Checks presence only. The report omits paths, chats and credentials.",
      );
      copy.disabled = false;
    } catch {
      body.replaceChildren();
      error.textContent = txt(
        "无法检查本机环境，请重试。",
        "Could not inspect this environment. Try again.",
      );
    } finally {
      refresh.disabled = false;
      body.removeAttribute("aria-busy");
    }
  }
  check();
}

// Use the catalog snapshot that produced the visible list. The metadata-only
// diagnostics command must never open a transcript or a database.
function setCatalog(catalog) {
  state.catalog = catalog.sessions;
  state.unreadable = catalog.unreadable || 0;
  state.issues = catalog.issues || {};
}

function renderScanHealth() {
  const control = $("scan-issues");
  $("health").textContent = t("local");
  $("health").hidden = state.unreadable > 0;
  control.hidden = !state.unreadable;
  control.textContent = t("scanIssues") + " · " + state.unreadable;
  control.onclick = showScanIssues;
}

function scanError(error) {
  notice(t("readingError"), String(error));
  $("notice-actions").append(
    button(t("diagnostics"), showDiagnostics),
    button(t("reload"), refreshPage, true),
  );
}

function emptyProjects() {
  const actions = $("notice-actions");
  if (state.rows.length) {
    notice(t("noMatch"));
    const query = $("search");
    if (query.value.trim())
      actions.append(button(txt("清空搜索", "Clear search"), () => {
        query.value = "";
        filterList();
        query.focus();
      }, true));
    if (state.folder || state.filter !== "all")
      actions.append(button(txt("清除筛选", "Clear filters"), () => {
        chooseFilter("all", null);
        query.focus();
      }, !query.value.trim()));
  } else if (state.archived || state.catalog.length) {
    notice(t(state.archived ? "emptyArchive" : "allArchived"));
    actions.append(button(
      state.archived ? t("backToList") : txt("查看已归档会话", "View archived sessions"),
      () => $("archives").click(), true,
    ));
  } else if (state.unreadable) {
    notice(txt("未读到可用会话", "No readable sessions"),
      txt("部分记录或存储位置无法读取。", "Some records or storage locations could not be read."));
    actions.append(button(t("reload"), refreshPage), button(t("reviewIssues"), showScanIssues, true));
  } else {
    notice(t("empty"), t("setup"));
    actions.append(button(t("diagnostics"), showDiagnostics), button(t("reload"), refreshPage), demoButton(true));
  }
}

function showScanIssues() {
  const { d, body, bar, close } = sheet(t("scanIssues"));
  d.classList.add("scan-report");
  d.setAttribute("aria-label", t("scanIssues"));
  appendIssueGroups(body, Object.entries(state.issues));
  if (!body.childElementCount)
    body.append(el("p", "", state.unreadable + t("unreadable")));
  body.append(el("div", "diagnostic-note", txt(
    "上次扫描的全部来源，包含当前筛选以外的记录。", "Last scan across all sources, including entries outside the current filters.",
  )));
  bar.replaceChildren(button(t("close"), close), group(
    button(t("diagnostics"), () => { close(); showDiagnostics(); }),
    button(t("reload"), () => { close(); return refreshPage(); }, true),
  ));
}

function projectScanIssues(filter) {
  const details = $("project-scan-issues");
  details.replaceChildren();
  details.open = false;
  const sources = Object.entries(state.issues).filter(([app]) => filter === "all" || filter === app);
  details.hidden = !sources.length;
  if (details.hidden) return;
  const count = sources.reduce((sum, [, issues]) =>
    sum + Object.values(issues).reduce((n, value) => n + value, 0), 0);
  details.append(
    el("summary", "", txt("来源扫描异常", "Source scan issues") + " · " + count),
    el("p", "", txt(
      "上次扫描跳过了以下内容，可能涉及其他项目。",
      "The last scan skipped these entries, possibly in other projects.",
    )),
  );
  appendIssueGroups(details, sources);
}

function appendIssueGroups(body, sources) {
  const reasons = {
    relative: [
      txt("已跳过相对路径", "Relative path skipped"),
      txt("在「环境诊断」查看变量名，改用绝对路径后重启 Turnraft。", "Find the variable in Diagnostics. Set an absolute path and restart Turnraft."),
    ],
    duplicate_id: [
      txt("ID 重复的记录", "Entries with duplicate IDs"),
      txt("同一 ID 对应多条记录，已全部跳过。先备份，再核对是否有重复的会话文件。", "All conflicting entries were skipped. Back up your data and check for duplicate session files."),
    ],
    symlink: [
      txt("存储位置是符号链接", "Symlinked storage"),
      txt("请让客户端和 Turnraft 使用同一个实际存储位置。", "Point the client and Turnraft at the same real storage location."),
    ],
    wrong_type: [
      txt("存储类型不符", "Unexpected storage type"),
      txt("检查会话目录和数据库文件的路径是否填反。", "Check whether the agent expects a directory or a database file."),
    ],
    store: [
      txt("无法读取会话存储", "Cannot read session storage"),
      txt("检查访问权限和客户端版本。退出客户端后再扫描一次。", "Check permissions and client version. Close the client and rescan."),
    ],
    workspace: [
      txt("无法读取工作区信息", "Cannot read workspace metadata"),
      txt("请检查 workspace.json 的格式和读取权限。", "Check the format and permissions of workspace.json."),
    ],
    cache: [
      txt("无法解析会话缓存", "Cannot parse chat cache"),
      txt("在原客户端确认会话可见，再退出客户端重新扫描。", "Check the chats in the original client, then close it and rescan."),
    ],
    session_meta: [
      txt("会话信息不完整", "Invalid session metadata"),
      txt("请在原客户端核对会话及所属项目，检查客户端版本。", "Check the session and its project in the original client, then verify the client version."),
    ],
    transcript: [
      txt("无法读取会话文件", "Cannot read session file"),
      txt("检查文件权限和 UTF-8 编码，等客户端完成写入后重试。", "Check permissions and UTF-8 encoding. Retry after the client finishes writing."),
    ],
    inaccessible: [
      txt("无法访问会话目录", "Cannot access session directory"),
      txt("请检查目录和上级文件夹的读取权限。", "Check read access to the directory and its parent folders."),
    ],
  };
  for (const [agent, issues] of sources) {
    const block = el("section");
    block.append(badge(agent));
    for (const [code, count] of Object.entries(issues)) {
      const [title, hint] = reasons[code] || reasons.inaccessible;
      const line = el("div", "scan-reason", title);
      line.append(el("span", "", "× " + count));
      block.append(line, el("p", "", hint));
    }
    body.append(block);
  }
}
