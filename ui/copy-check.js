"use strict";

// Only agents that accept new copies have destination receipts.
function canCheckCopy(row) {
  return ["codex", "claude", "qoder-cli", "new-qoder", "opencode"].includes(row.app);
}

function bindCopyChecks(button, rows) {
  const targets = rows.filter(canCheckCopy);
  button.hidden = !targets.length;
  button.onclick = null;
  if (!targets.length) return;
  const single = button.id === "verify-copy";
  const label = single
    ? txt("核对副本", "Verify copy")
    : t("verifyCopies") + " · " + targets.length;
  button.replaceChildren(icon("batch"), label);
  button.onclick = () => verifyCopies(targets);
}

function copyCheckInfo(status) {
  return {
    match: [txt("与写入时一致", "Matches the saved copy"), "intact"],
    extended: [txt("副本完整，有新增记录", "Intact with new records"), "intact"],
    shorter: [txt("记录变少", "Fewer records"), "different"],
    changed: [txt("原有记录有变化", "Copied records differ"), "different"],
    no_receipt: [txt("无匹配的复制记录", "No matching receipt"), "unknown"],
    unavailable: [txt("无法读取", "Unavailable"), "unknown"],
  }[status];
}

function projectFolderNotice(status, copy = false) {
  if (status === "misplaced") return copy
    ? txt(
        "副本不在当前项目对应的目录，客户端可能找不到它。核对项目后，可从原会话另建副本。旧副本和其中的续聊会保留。",
        "The client may miss this copy because it is outside the expected project folder. Check the project before copying from the source again. The old copy and its follow-ups will stay in place.",
      )
    : txt(
        "会话不在当前项目对应的目录，客户端可能找不到它。请核对项目和配置。",
        "This chat is outside the expected project folder. The client may not find it. Check the project and profile.",
      );
  if (status === "unverified") return txt(
    "无法核对会话目录，请检查项目路径和客户端配置。",
    "Cannot verify the session folder. Check the workspace and client profile.",
  );
  return "";
}

function copyCheckDetail(check, row) {
  const detail = el("div", "copy-comparison");
  const notice = projectFolderNotice(check.project_folder, !!check.saved);
  if (notice) detail.append(el("p", "folder-warning", notice));
  const notes = {
    no_receipt: txt(
      "未找到匹配的本机记录。原会话、移过项目的副本或已续聊的旧版副本都可能出现此情况。",
      "No local receipt matched. This can happen for an original chat, a moved copy or an older copy with new turns.",
    ),
    unavailable: txt(
      "会话或核对记录无法读取。请确认会话仍在原项目中，再试一次。",
      "Could not read the chat or its receipt. Check the original project and try again.",
    ),
  };
  if (!check.saved) {
    detail.append(el("p", "", notes[check.status]));
    return detail;
  }
  const table = el("table");
  const fields = {
    messages: txt("消息", "Messages"),
    calls: txt("调用", "Calls"),
    results: txt("结果", "Results"),
    images: txt("图片", "Images"),
  };
  const header = table.createTHead().insertRow();
  header.append(el("th", "", txt("内容", "Content")));
  for (const name of Object.values(fields)) header.append(el("th", "", name));
  const body = table.createTBody();
  function counts(name, data) {
    const line = body.insertRow();
    const label = el("th", "", name);
    label.scope = "row";
    line.append(label);
    for (const key of Object.keys(fields)) {
      line.append(el("td", check.differences.includes(key) ? "copy-diff" : "", data[key]));
    }
  }
  counts(txt("写入时", "Saved"), check.saved);
  if (check.added) counts(txt("后来新增", "Added"), check.added);
  else if (check.status !== "match") counts(txt("当前", "Current"), check.current);
  detail.append(table);
  if (check.status === "extended" && check.added) {
    const view = action(txt("查看新增记录", "View additions"), "view-additions", () => showCopyAdditions(row));
    view.setAttribute("aria-haspopup", "dialog");
    view.append(icon("right"));
    detail.append(view);
  }
  if (check.differences.length) {
    const list = check.differences.map((key) => fields[key]).join(txt("、", ", "));
    detail.append(
      el(
        "p",
        "copy-diff",
        txt(
          list + "的内容或位置发生了变化。",
          "Content or position differs for " + list.toLowerCase() + ".",
        ),
      ),
    );
  } else if (check.status === "shorter") {
    const missing = check.saved.records - check.current.records;
    detail.append(
      el(
        "p",
        "copy-diff",
        txt(
          "比写入时少 " + missing + " 条记录，无法确认完整性。",
          missing +
            (missing === 1 ? " fewer record" : " fewer records") +
            " than saved. Cannot confirm completeness.",
        ),
      ),
    );
  } else if (check.legacy) {
    detail.append(el("p", "", txt("通过旧版复制记录核实。", "Verified using an older receipt.")));
  }
  return detail;
}

function renderCopyChecks(panel, rows, checks) {
  const list = el("div", "copy-check-list");
  const single = rows.length === 1;
  const groups = { intact: 0, different: 0, unknown: 0, misplaced: 0 };
  for (const [i, check] of checks.entries()) {
    const row = rows[i];
    const [label, group] = copyCheckInfo(check.status);
    groups[group]++;
    const block = el(single ? "section" : "details", "copy-check-entry");
    block.dataset.group = group;
    block.dataset.status = check.status;
    if (check.project_folder) block.dataset.folder = check.project_folder;
    if (check.project_folder === "misplaced") groups.misplaced++;
    const line = el(single ? "div" : "summary", "copy-check-label");
    const title = single ? names[row.app] : row.title || t("untitled");
    const name = el("strong", "", title);
    name.title = title;
    line.append(icon(row.app), name);
    if (check.project_folder === "misplaced") {
      line.append(el("span", "folder-label", txt("目录不符", "Wrong folder")));
    }
    line.append(el("span", "", label));
    block.append(line);
    if (single) block.append(copyCheckDetail(check, row));
    else {
      line.append(icon("right"));
      block.ontoggle = () => {
        if (block.open && block.childElementCount === 1) block.append(copyCheckDetail(check, row));
      };
    }
    list.append(block);
  }
  panel.body.replaceChildren();
  if (!single) {
    const tabs = el("div", "copy-check-filters");
    for (const [group, title, count] of [
      ["all", txt("全部", "All"), rows.length],
      ["intact", txt("完整", "Intact"), groups.intact],
      ["different", txt("有变化", "Different"), groups.different],
      ["unknown", txt("未核实", "Unverified"), groups.unknown],
      ["misplaced", txt("目录不符", "Wrong folder"), groups.misplaced],
    ]) {
      if (!count && group !== "all") continue;
      const filter = action(title + " " + count, "", () => {
        for (const b of tabs.children) b.setAttribute("aria-pressed", String(b === filter));
        for (const item of list.children) {
          item.hidden = group === "misplaced"
            ? item.dataset.folder !== group
            : group !== "all" && item.dataset.group !== group;
        }
        panel.body.scrollTop = 0;
      });
      filter.setAttribute("aria-pressed", String(group === "all"));
      tabs.append(filter);
    }
    panel.body.append(tabs);
  }
  panel.body.append(list);
  if (groups.intact || groups.different)
    panel.body.append(
      el(
        "p",
        "copy-check-note",
        txt(
          "按写入时保留的内容核对。复制时排除的图片和隐藏的原文不参与比较。",
          "Compared with the saved copy. Excluded images and withheld originals are outside this check.",
        ),
      ),
    );
}

function verifyCopies(rows) {
  const panel = sheet(rows.length === 1 ? txt("核对副本", "Verify copy") : t("verifyCopies"));
  panel.d.classList.add("copy-check");
  const retry = button(txt("重新核对", "Check again"), load);
  panel.bar.prepend(retry);
  async function load() {
    retry.disabled = true;
    const progress = el("p", "copy-check-progress");
    progress.setAttribute("role", "status");
    panel.body.replaceChildren(progress);
    const checks = [];
    try {
      while (checks.length < rows.length) {
        progress.textContent = txt("正在核对 ", "Checking ") + checks.length + " / " + rows.length;
        const keys = rows.slice(checks.length, checks.length + 32).map((row) => row.key);
        const next = await invoke("check_copies", { keys });
        if (!panel.d.open) return;
        if (!Array.isArray(next) || next.length !== keys.length) throw new Error();
        checks.push(...next);
      }
      renderCopyChecks(panel, rows, checks);
    } catch {
      if (panel.d.open)
        panel.body.replaceChildren(
          el(
            "p",
            "problem",
            txt(
              "无法读取本机复制记录，请稍后重试。",
              "Could not read local copy history. Try again later.",
            ),
          ),
        );
    } finally {
      retry.disabled = false;
    }
  }
  load();
}
