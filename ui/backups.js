"use strict";
function backupSize(bytes) {
  if (bytes < 1024) return bytes + " B";
  const power = Math.min(3, Math.floor(Math.log(bytes) / Math.log(1024)));
  return (
    (bytes / 1024 ** power).toFixed(1) + " " + ["B", "KiB", "MiB", "GiB"][power]
  );
}
function backupTime(h) {
  return new Date(h.time).toLocaleString(zh ? "zh-CN" : "en-GB", {
    year: "numeric",
    month: "short",
    day: "numeric",
    hour: "2-digit",
    minute: "2-digit",
    second: "2-digit",
    hour12: false,
  });
}
function backupReason(h) {
  if (h.reason.startsWith("off:"))
    return txt("暂停 MCP · ", "Pause MCP · ") + h.reason.slice(4);
  const reasons = new Map([
    ["manual", txt("手动快照", "Manual snapshot")],
    ["switch", txt("变更 API 前", "Before API change")],
    ["api-restore", txt("恢复 API 字段前", "Before restoring API fields")],
    ["api-reset", txt("恢复原配置前", "Before restoring original settings")],
    ["restore", txt("恢复快照前", "Before snapshot restore")],
    ["edit", txt("编辑文件前", "Before editing")],
    ["disable", txt("停用 MCP 前", "Before disabling MCP")],
    ["toggle", txt("启用 MCP 前", "Before enabling MCP")],
    ["env", txt("修改环境变量前", "Before editing environment")],
    ["add", txt("添加 MCP 前", "Before adding MCP")],
    ["copy", txt("复制 MCP 前", "Before copying MCP")],
    ["copy_set", txt("批量复制 MCP 前", "Before batch copying MCP")],
  ]);
  return reasons.get(h.reason) || txt("其他快照", "Other snapshot");
}
function backupTitle(h) {
  const line = el("div", "backup-title");
  line.append(el("strong", "", backupReason(h)));
  if (h.bytes === null)
    line.append(el("span", "backup-missing", txt("文件不存在", "File absent")));
  else if (h.matches_current)
    line.append(
      el(
        "span",
        "backup-current",
        txt("与当前文件相同", "Matches current file"),
      ),
    );
  if (h.duplicate) line.append(el("span", "", txt("重复", "Duplicate")));
  return line;
}
function backupInfo(h) {
  const item = el("div", "backup-info");
  item.title = h.id;
  const info = el(
    "small",
    "",
    backupTime(h) + " · " + backupSize(h.stored_bytes) + " · ",
  );
  info.append(el("code", "backup-id", h.id.slice(0, 8)));
  item.append(backupTitle(h), info);
  return item;
}
function showBackups(base, controls, data) {
  const a = area();
  controls.append(
    button(
      txt("创建快照", "Snapshot"),
      async () => {
        await desk({ ...base, op: "snapshot" });
        refreshPage();
      },
      true,
    ),
  );
  if (data.skipped)
    a.append(
      el(
        "p",
        "caution",
        txt("跳过无法读取的条目", "Unreadable entries skipped") +
          " · " +
          data.skipped,
      ),
    );
  if (!data.items.length) {
    a.append(
      el("p", "blank", txt("这个文件还没有备份", "No snapshots of this file")),
    );
    return;
  }
  const stats = el("div", "backup-stats");
  const clean = button(txt("清理快照", "Clean up"), () =>
    cleanupSheet(base, data.path),
  );
  clean.id = "backup-clean";
  stats.append(
    el(
      "strong",
      "",
      data.items.length +
        txt(" 份快照", " snapshots") +
        " · " +
        backupSize(data.bytes),
    ),
    clean,
  );
  const list = el("div", "backup-list");
  a.append(stats, list);
  let count = 0;
  const more = button(txt("显示更多", "Show more"), render);
  function render() {
    for (const h of data.items.slice(count, count + 30)) {
      const line = el("div", "backup-row");
      const compare = button(txt("对比并恢复", "Compare & restore"), () =>
        reviewRestore({ ...base, op: "restore", id: h.id }),
      );
      compare.setAttribute(
        "aria-label",
        compare.textContent +
          " · " +
          backupReason(h) +
          " · " +
          backupTime(h) +
          " · " +
          h.id.slice(0, 8),
      );
      line.append(backupInfo(h), compare);
      list.append(line);
      count++;
    }
    if (count < data.items.length) a.append(more);
    else more.remove();
  }
  render();
}
function cleanupSheet(base, path) {
  const x = sheet(txt("清理快照", "Clean up snapshots"));
  x.d.setAttribute("aria-label", x.d.querySelector("h2").textContent);
  x.d.classList.add("backup-dialog");
  const filters = [
    ["duplicates", txt("重复版本", "Duplicates")],
    ["older-30", txt("30 天前", "Older than 30 days")],
    ["older-90", txt("90 天前", "Older than 90 days")],
  ];
  const choice = picker(filters, filters[0][0], load, {
    id: "backup-policy",
    label: txt("清理范围", "Cleanup policy"),
  });
  const description = el(
    "p",
    "desk-meta",
    txt(
      "保留手动快照、暂停 MCP 所需的快照和最近 5 份自动快照。仅删除勾选的版本，无法撤销。",
      "Manual snapshots, paused MCP records and the five latest automatic snapshots are protected. Deleting selected versions is permanent.",
    ),
  );
  const options = el("div", "backup-options");
  const entries = el("div", "backup-candidates");
  options.append(choice);
  x.body.append(el("div", "desk-path", path), options, description, entries);
  let request = 0;
  async function load(policy) {
    const stamp = ++request;
    x.actions();
    x.error.textContent = "";
    entries.scrollTop = 0;
    entries.replaceChildren(el("p", "", t("loading")));
    options.replaceChildren(choice);
    const req = { ...base, op: "clean_backups", policy };
    let plan;
    try {
      plan = await desk(req);
      if (stamp !== request || !x.d.open) return;
      if (plan.path !== path) throw t("staleSettings");
    } catch (e) {
      if (stamp === request) {
        entries.replaceChildren();
        x.error.textContent = String(e);
      }
      return;
    }
    const records = plan.items;
    entries.replaceChildren();
    if (!records.length) {
      entries.append(
        el(
          "p",
          "backup-empty",
          txt("没有符合条件的快照", "No eligible snapshots"),
        ),
      );
      return;
    }
    const total = el(
      "span",
      "desk-meta",
      records.length +
        txt(" 份可清理", " eligible") +
        " · " +
        backupSize(plan.bytes),
    );
    options.append(total);
    const selected = new Set();
    const all = tick(txt("全选", "Select all"), false, (checked) => {
      for (const box of entries.querySelectorAll(".backup-entry input")) {
        box.checked = checked;
        if (checked) selected.add(box.value);
        else selected.delete(box.value);
      }
      update();
    });
    all.classList.add("backup-all");
    entries.append(all);

    for (const h of records) {
      const entry = tick("", false, (checked) => {
        if (checked) selected.add(h.id);
        else selected.delete(h.id);
        update();
      });
      entry.classList.add("backup-entry");
      const box = entry.querySelector("input");
      box.value = h.id;

      entry.append(backupInfo(h));
      entries.append(entry);
    }
    x.actions(t("remove"), async () => {
      if (!selected.size) return;
      let report;
      try {
        report = await desk({
          ...req,
          version: plan.version,
          ids: [...selected],
        });
      } catch (e) {
        if (!String(e).includes("Snapshot preview expired")) throw e;
        x.actions();
        entries.replaceChildren();
        options.replaceChildren(choice);
        x.error.textContent = txt(
          "配置或快照已变化。请关闭后重新预览。",
          "Settings or snapshots changed. Close and preview again.",
        );
        return;
      }
      x.close();
      const summary =
        txt("已清理 ", "Removed ") +
        report.removed +
        " · " +
        backupSize(report.freed);
      feedback(
        report.failed.length
          ? summary + txt("，未删除 ", ", failed ") + report.failed.length
          : summary,
      );
      refreshPage();
    });
    const remove = x.d.querySelector(".primary");
    remove.id = "backup-remove";
    function update() {
      const master = all.querySelector("input");
      master.indeterminate =
        selected.size > 0 && selected.size < records.length;
      master.checked = selected.size === records.length;
      remove.disabled = !selected.size;
      const bytes = records.reduce(
        (sum, h) => sum + (selected.has(h.id) ? h.stored_bytes : 0),
        0,
      );
      remove.textContent = selected.size
        ? txt(
            "永久删除 " + selected.size + " 份",
            "Delete " + selected.size + " permanently",
          ) +
          " · " +
          backupSize(bytes)
        : txt("永久删除", "Delete permanently");
    }
    update();
  }
  load(choice.value);
}

function restoreTable(sections) {
  const names = {
    model: txt("模型设置", "Model settings"),
    providers: txt("模型供应商", "Providers"),
    mcp: txt("MCP 服务", "MCP servers"),
    environment: txt("环境变量", "Environment variables"),
    permissions: txt("权限设置", "Permission settings"),
    other: txt("其他字段", "Other fields"),
  };
  const table = el("table", "restore-table");
  const header = table.createTHead().insertRow();
  for (const title of [
    txt("变更范围", "Changes"),
    txt("新增", "Added"),
    txt("修改", "Changed"),
    txt("移除", "Removed"),
  ]) {
    const th = el("th", "", title);
    th.scope = "col";
    header.append(th);
  }
  const body = table.createTBody();
  for (const [key, name] of Object.entries(names)) {
    const counts = sections[key];
    if (!counts) continue;
    const tr = body.insertRow();
    const th = el("th", "", name);
    th.scope = "row";
    tr.append(th);
    for (const op of ["added", "modified", "removed"]) {
      const count = counts[op];
      tr.append(el("td", count ? op : "", count ? String(count) : "—"));
    }
  }
  return table;
}

function restoreSummary(body, plan) {
  const review = plan.restore;
  const size = (n) => (n === null ? txt("无文件", "Absent") : backupSize(n));
  const info = el("div", "restore-info");
  const id = el("code", "backup-id", review.id.slice(0, 8));
  id.title = review.id;
  info.append(
    id,
    backupTime(review),
    el("span", "", size(plan.before) + " → " + size(plan.after)),
  );
  body.append(info, el("code", "desk-path", plan.path));
  const warning = {
    invalid_current: txt(
      "无法解析当前配置，不能逐项比较。",
      "Cannot parse current settings to compare fields.",
    ),
    invalid_snapshot: txt(
      "无法解析快照中的配置。恢复后客户端可能无法加载。",
      "Cannot parse the snapshot. The client may fail to load it.",
    ),
    invalid_both: txt(
      "两份配置都无法解析。恢复后客户端可能无法加载。",
      "Neither file can be parsed. The client may fail to load the snapshot.",
    ),
  }[review.comparison];
  if (warning) body.append(el("p", "restore-warning", warning));
  if (review.comparison === "fields") {
    body.append(restoreTable(review.sections));
    const fields = el("details", "restore-fields");
    fields.append(
      el("summary", "", txt("查看顶层字段名", "Show top-level fields")),
      el("pre", "desk-code", plan.diff),
    );
    body.append(fields);
  } else if (review.comparison === "text" && plan.diff) {
    body.append(el("pre", "desk-code", plan.diff));
  } else if (
    review.comparison === "equal_fields" &&
    review.action === "replace"
  ) {
    body.append(
      el(
        "p",
        "",
        txt(
          "解析后的字段相同，文件原文有差异。",
          "Parsed fields match, but the file text differs.",
        ),
      ),
    );
  }
  const profile = {
    clear: txt(
      "将解除当前 API 方案的关联。",
      "This unlinks the active API profile.",
    ),
    activate: txt(
      "将恢复快照关联的 API 方案。",
      "This restores the API profile link saved in the snapshot.",
    ),
    replace: txt(
      "将替换当前 API 方案的恢复记录。",
      "This replaces the current API recovery record.",
    ),
    preserve: txt(
      "API 恢复记录不同。文件内容相同，保留当前关联。",
      "API recovery records differ. The files match, so the current link stays in place.",
    ),
  }[review.profile];
  if (profile) body.append(el("p", "restore-profile", profile));
  const impact = historyImpact(plan.codex_history);
  if (impact) body.append(impact);
  if (!plan.changed) return;
  const note = {
    create: txt(
      "将按快照新建文件。",
      "Creates the missing file from the snapshot.",
    ),
    delete: txt(
      "快照中没有这个文件。将先备份，再删除当前文件。",
      "The file was absent. Turnraft will back up the current file, then delete it.",
    ),
    replace: txt(
      "先备份当前文件，再用快照替换整个文件。",
      "Backs up the current file, then replaces it in full.",
    ),
  }[review.action];
  body.append(el("p", plan.removes ? "restore-warning" : "", note));
}

async function reviewRestore(req) {
  const initial = await desk(req);
  const x = sheet(txt("恢复快照", "Restore snapshot"));
  x.d.classList.add("restore-review");
  x.d.setAttribute("aria-labelledby", "restore-title");
  const title = x.d.querySelector("h2");
  title.id = "restore-title";
  x.error.setAttribute("role", "alert");
  function render(plan) {
    const review = plan.restore;
    title.textContent = {
      unchanged: txt("与当前文件相同", "Matches current file"),
      create: txt("从快照新建文件", "Create file from snapshot"),
      delete: txt("恢复快照并删除文件", "Restore and delete file"),
      replace: txt("恢复整个文件", "Restore entire file"),
    }[review.action];
    x.body.replaceChildren();
    x.body.scrollTop = 0;
    restoreSummary(x.body, plan);
    if (!plan.changed) return x.actions();
    const label = plan.removes
      ? txt("删除文件", "Delete file")
      : txt("确认恢复", "Restore");
    x.actions(label, async () => {
      try {
        await desk({ ...req, version: plan.version });
      } catch (err) {
        if (!String(err).includes("Preview expired")) throw err;
        x.error.textContent = txt(
          "配置、快照或 API 关联已变更。请重新核对后再恢复。",
          "Settings, snapshot or API link changed. Review again before restoring.",
        );
        x.body.querySelector(".desk-check")?.remove();
        x.actions(txt("重新核对", "Review again"), async () =>
          render(await desk(req)),
        );
        return;
      }
      x.close();
      refreshPage();
    });
    const invalid = ["invalid_snapshot", "invalid_both"].includes(
      review.comparison,
    );
    if (invalid || plan.removes) {
      const submit = x.bar.lastElementChild;
      submit.disabled = true;
      const ack = invalid
        ? txt(
            "我了解风险，仍要恢复无法解析的配置",
            "Restore the unparseable configuration despite the risk",
          )
        : txt(
            "我确认删除当前文件",
            "I understand the current file will be deleted",
          );
      x.body.append(
        tick(ack, false, (ok) => {
          submit.disabled = !ok;
        }),
      );
    }
  }
  render(initial);
}
