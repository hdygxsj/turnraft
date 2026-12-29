"use strict";

function demoButton(primary = false) {
  const open = button(txt("试用示例", "Try a demo"), showCopyDemo, primary);
  open.classList.add("open-demo");
  open.setAttribute("aria-haspopup", "dialog");
  return open;
}

// No session keys or filesystem locations cross this boundary. Both views
// are read from native files in a disposable library, never the user's list.
function showCopyDemo() {
  const title = txt("试着复制一段对话", "Try copying a conversation");
  const x = sheet(title);
  x.d.classList.add("copy-demo");
  x.d.setAttribute("aria-label", title);
  x.error.setAttribute("role", "alert");
  const route = el("div", "demo-route");
  const status = el("div", "demo-status");
  status.setAttribute("role", "status");
  x.body.before(route);
  x.body.after(status);
  const close = button(t("close"), x.close);
  let busy = false;
  async function load(from, dryRun) {
    if (busy) return;
    busy = true;
    x.error.textContent = "";
    route.inert = true;
    x.bar.replaceChildren(close);
    status.classList.remove("verified");
    status.textContent = dryRun ? txt("读取示例…", "Loading example…") : txt("正在复制并校验…", "Copying and verifying…");
    x.body.setAttribute("aria-busy", "true");
    try {
      const result = await invoke("copy_demo", { from, chinese: zh, dryRun });
      if (!x.d.open) return;
      if (result.from !== from || (!dryRun && result.verification?.status !== "match"))
        throw Error("Incomplete demo");
      const swap = action(txt("交换方向", "Reverse"), "demo-swap", () => load(result.to, true));
      route.replaceChildren(badge(from), icon("arrow"), badge(result.to), swap);
      x.body.replaceChildren(demoTranscript(result, dryRun));
      x.body.scrollTop = 0;
      status.classList.toggle("verified", !dryRun);
      if (dryRun) {
        status.textContent = txt(
          "只在临时目录中复制示例，不会运行工具或调用模型。",
          "Uses temporary files only. No tools or models will run.",
        );
        x.bar.append(button(txt("复制并校验", "Copy and verify"), () => load(from, false), true));
      } else {
        status.replaceChildren(icon("check"), txt(
          "校验通过，原会话未变。临时文件已清理。",
          "Verified. Original unchanged. Temporary files removed.",
        ));
        const detail = x.body.querySelector(".demo-tools");
        const compare = txt("对照工具记录", "Compare tool records");
        const toggle = button(compare, () => {
          detail.open = !detail.open;
          if (detail.open) detail.scrollIntoView({ block: "start" });
          else x.body.scrollTop = 0;
        }, true);
        detail.ontoggle = () => {
          toggle.textContent = detail.open ? txt("返回对话", "Back to chat") : compare;
          toggle.setAttribute("aria-expanded", String(detail.open));
        };
        toggle.setAttribute("aria-expanded", "false");
        x.bar.append(toggle);
      }
    } catch {
      if (!x.d.open) return;
      route.replaceChildren();
      x.body.replaceChildren();
      status.replaceChildren();
      x.error.textContent = txt(
        "无法完成示例。请检查临时目录的可用空间与写入权限。",
        "Could not finish the demo. Check free space and access to the temporary folder.",
      );
      x.bar.append(button(txt("重新预览", "Retry preview"), () => load(from, true), true));
    } finally {
      busy = false;
      route.inert = false;
      x.body.removeAttribute("aria-busy");
      if (x.d.open && !x.d.contains(document.activeElement))
        x.bar.querySelector(".primary")?.focus({ preventScroll: true });
    }
  }
  load("codex", true);
}

function demoTranscript(report, preview) {
  const chat = el("div", "demo-chat");
  const current = preview ? report.from : report.to;
  const caption = el("div", "demo-caption");
  caption.append(
    el("strong", "", preview ? txt("原会话", "Original") : txt("副本", "Copy")),
    messageCount(report.text_count) + " · " + report.native_pairs + txt(" 对工具记录", " tool pair"),
  );
  chat.append(caption);
  for (const m of report.messages) {
    if (m.detail?.kind === "call") {
      const detail = el("details", "demo-tools");
      detail.append(el("summary", "", m.detail.name + " · " + JSON.parse(m.text).file_path));
      detail.append(demoTools(report));
      chat.append(detail);
    } else if (!m.detail) {
      const line = el("div", "demo-line " + m.role);
      if (m.role === "assistant") line.append(icon(current));
      line.append(el("span", "", m.text));
      chat.append(line);
    }
  }
  return chat;
}


// Compare the two records as written. Keep the serialized payloads available
// for people who need to see the difference between a string and an object.
function demoTools(report) {
  const table = el("table", "demo-fields");
  const head = table.createTHead().insertRow();
  head.append(el("th", "", txt("工具记录", "Tool records")));
  const raw = el("details", "demo-raw");
  const panes = el("div", "demo-panes");
  raw.append(el("summary", "", txt("查看原始 JSON", "View raw JSON")), panes);
  const tbody = table.createTBody();
  const rows = [
    txt("调用", "Call"), txt("结果", "Result"), txt("配对 ID", "Pair ID"), txt("返回值", "Output"),
  ].map(label => {
    const row = tbody.insertRow();
    const th = el("th", "", label);
    th.scope = "row";
    row.append(th);
    return row;
  });
  for (const [agent, tools] of [[report.from, report.source_tools], [report.to, report.copied_tools]]) {
    if (!tools.length) continue;
    const th = el("th");
    th.scope = "col";
    th.append(badge(agent));
    head.append(th);
    const [call, result] = tools;
    const output = JSON.parse(result.output ?? result.content);
    const fields = [call.type, result.type, call.call_id ?? call.id, output.free_shipping_min + " " + output.currency];
    fields.forEach((value, i) => rows[i].insertCell().textContent = value);
    const pane = el("div");
    pane.append(badge(agent), el("pre", "", tools.map((v) => JSON.stringify(v, null, 2)).join("\n\n")));
    panes.append(pane);
  }
  const section = el("div");
  section.append(table, raw);
  return section;
}
