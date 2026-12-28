"use strict";

function diagnosticTable(agents) {
  const table = el("table", "diagnostic-table");
  const header = table.createTHead().insertRow();
  for (const label of [
    "Agent",
    txt("会话存储", "Session storage"),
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
    wrong_type: txt("路径类型不符", "Wrong path type"),
    inaccessible: txt("无法访问", "Inaccessible"),
    unsupported: txt("不适用", "N/A"),
  };
  const body = table.createTBody();
  for (const { agent, storage, cli } of agents) {
    const row = body.insertRow();
    const th = el("th");
    th.scope = "row";
    th.append(badge(agent));
    row.append(th);
    for (const key of [
      storage,
      cli === null ? "unsupported" : cli ? "present" : "missing",
    ]) {
      row
        .insertCell()
        .append(el("span", "diagnostic-status " + key, status[key]));
    }
  }
  return table;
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
  bar.replaceChildren(button(t("close"), close), group(refresh, copy));
  let report;
  async function check() {
    refresh.disabled = copy.disabled = true;
    copy.textContent = txt("复制诊断报告", "Copy report");
    error.textContent = "";
    body.setAttribute("aria-busy", "true");
    body.replaceChildren(el("span", "", txt("正在检查…", "Checking…")));
    try {
      report = await invoke("diagnostics");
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
      body.replaceChildren(version, diagnosticTable(report.agents), mode);
      const note = (cn, en) =>
        body.append(el("div", "diagnostic-note", txt(cn, en)));
      if (report.custom_codex_home)
        note(
          "已自定义 CODEX_HOME。若找不到协作对话，请确认 Codex 与 Turnraft 使用同一目录。",
          "Custom CODEX_HOME. For missing chats, check that Codex and Turnraft use the same directory.",
        );
      if (
        report.agents.some((a) => !["present", "missing"].includes(a.storage))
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
