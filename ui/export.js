"use strict";

function exportReason(reason) {
  return {
    credential: txt("疑似凭据", "Possible credential"),
    private_key: txt("私钥区段", "Private key block"),
    manual: txt("手动隐藏", "Selected manually"),
    linked_tool: txt("关联工具记录", "Linked tool record"),
  }[reason];
}

function exportKind(kind) {
  const kinds = {
    User: "用户", Assistant: "助手", "Tool call": "工具调用", "Tool result": "工具结果",
    "Tool error": "工具错误", Summary: "摘要", Attachment: "附件", "Image metadata": "图片信息",
  };
  return txt(kinds[kind] ?? kind, kind);
}

function exportDialog(r, added = null, showAdded = null) {
  const team = r.app === "team";
  const scope = added ? { addedVersion: added.version } : {};
  const x = sheet(added ? txt("导出新增记录", "Export additions") : t("exportChat"));
  x.d.classList.add("export-review");
  const format = picker([
    ["md", "Markdown"],
    ["html", "HTML"],
    ["json", "JSON"],
  ], "md", refresh, { label: txt("导出格式", "Export format") });
  const options = group(team ? group(icon("teams"), el("strong", "", txt("群聊", "Team chat"))) : badge(r.app), format);
  const summary = el("div", "export-counts");
  summary.setAttribute("aria-live", "polite");
  const notice = el("p", "export-warning");
  const masking = tick(
    team ? txt("隐藏敏感记录和主目录路径", "Mask sensitive records and home paths")
      : txt("隐藏敏感记录、关联工具和主目录路径", "Mask sensitive records, linked tools and home paths"),
    true,
    refresh,
  );
  const consent = tick(
    txt("我确认导出未经脱敏的原文", "Include the original, unmasked content"),
    false,
    sync,
  );
  consent.classList.add("export-consent");
  const confirmed = consent.querySelector("input");
  x.body.append(options, masking, summary, notice, consent);
  let task, review, selection = null;
  const inspect = action(txt("检查并隐藏…", "Review records…"), "secondary export-inspect", inspectRecords);
  inspect.setAttribute("aria-haspopup", "dialog");
  const clear = action(txt("清除手动选择", "Clear selection"), "secondary export-clear", () => {
    selection = null;
    refresh();
  });
  x.body.append(clear);
  const masked = masking.querySelector("input");
  function saveButton() {
    x.actions(txt("选择保存位置…", "Save as…"), saveAs);
    x.bar.firstChild.after(inspect);
    return x.bar.querySelector(".primary");
  }
  let save = saveButton();
  async function saveAs() {
    if (!review || (!masked.checked && !confirmed.checked)) return;
    try {
      const saved = await invoke("export_session", {
        key: r.key,
        format: review.format,
        mask: review.masked,
        token: review.token, selection,
        ...scope,
      });
      if (saved) x.close();
    } catch (error) {
      if ((added || team) && /Export preview expired|Added records changed|Cannot verify|No added records|Destination unavailable|Team chat unavailable|Finish the team chat/i.test(String(error))) {
        save = saveButton();
        invalidate();
      } else if (/Export preview expired/i.test(String(error))) {
        // Retire the button for the expired review before its busy state clears.
        save = saveButton();
        await refresh();
        if (review) x.error.textContent = txt(
          "会话已变化，未写入文件。请重新核对。",
          "The chat changed. Nothing was saved. Check the updated review.",
        );
      } else throw error;
    }
  }
  function invalidate() {
    review = null;
    sync();
    summary.replaceChildren();
    clear.hidden = true;
    x.error.textContent = team ? TeamTransfer.expired() :
      txt("无法确认新增记录，请关闭窗口后重新核对副本。", "Close this window and verify the copy again.");
  }
  function sync() {
    clear.hidden = !selection;
    masked.disabled = !!selection;
    inspect.hidden = !masked.checked;
    inspect.disabled = !review?.source_version;
    save.disabled = !review || (!masked.checked && !confirmed.checked);
  }
  function stat(label, value) {
    const line = el("div");
    line.append(el("span", "", label), el("strong", "", value));
    summary.append(line);
  }
  async function inspectRecords() {
    const expected = review;
    if (!expected?.masked || !expected.source_version || !x.d.open) return;
    const panel = sheet(txt("检查导出记录", "Review export records"));
    panel.d.classList.add("export-records");
    panel.body.textContent = txt("正在核对…", "Checking…");
    try {
      const rows = await invoke("inspect_export", {
        key: r.key, format: expected.format, token: expected.token, selection, ...scope,
      });
      if (!panel.d.open || !x.d.open || review !== expected) return;
      if (!Array.isArray(rows) || rows.length !== expected.records ||
          rows.some((item, i) => item.record !== (expected.first_record ?? 1) + i))
        throw new Error("Export preview expired");
      chooseExportRecords(panel, rows, selection?.records ?? [], (records) => {
        if (!x.d.open || review !== expected) return;
        selection = records.length ? {version: expected.source_version, records} : null;
        refresh();
      });
    } catch {
      if (!panel.d.open || !x.d.open || review !== expected) return;
      panel.close();
      if (added) return invalidate();
      await refresh();
      if (review) x.error.textContent = txt(
        "无法核对原预览，请检查更新后的记录。",
        "Could not verify the previous review. Check the updated records.",
      );
    }
  }
  async function showOriginal(expected, record) {
    if (!expected?.masked || expected !== review || !x.d.open) return;
    const index = record - (expected.first_record ?? 1);
    if (!Number.isSafeInteger(index) || index < 0 || index >= expected.records) return;
    if (team) {
      x.close();
      return TeamTransfer.open(r, index);
    }
    if (added) {
      // Only the verified suffix is available in the parent reader.
      let latest;
      try {
        latest = await invoke("review_export", {
          key: r.key, format: expected.format, mask: true, selection, ...scope,
        });
      } catch {
        return invalidate();
      }
      if (!x.d.open || review !== expected) return;
      if (latest?.token !== expected.token) return invalidate();
      x.close();
      showAdded(index);
      return;
    }
    let plan;
    try {
      plan = await invoke("preview", { key: r.key });
    } catch {
      if (x.d.open && review === expected) await refresh();
      return;
    }
    if (!x.d.open || review !== expected) return;
    if (!expected.source_version || plan?.key !== r.key ||
        plan.version !== expected.source_version || !plan.chat?.messages?.[index]) {
      await refresh();
      if (review) x.error.textContent = txt(
        "会话已变化，请重新核对后再查看原文。",
        "The chat changed. Check the updated review before opening the original.",
      );
      return;
    }
    x.close();
    await openSession(r, { plan, index });
    $("stream").focus({ preventScroll: true });
  }
  function explain(expected) {
    if (!expected.masked || !expected.withheld?.length) return;
    const details = el("details", "export-withheld");
    details.append(el("summary", "", txt("查看隐藏原因", "Why records are hidden")));
    for (const { record, reason, kind } of expected.withheld) {
      const item = el("div");
      const label = "#" + record + " · " + exportKind(kind);
      const info = el("span", "", label);
      info.append(el("small", "", exportReason(reason)));
      const jump = button(txt("查看原文", "View original"), () => x.run(() => showOriginal(expected, record)));
      jump.setAttribute("aria-label", jump.textContent + " · " + label);
      item.append(info, jump);
      details.append(item);
    }
    const extra = expected.hidden_records - expected.withheld.length;
    if (extra > 0) details.append(el("small", "", txt(
      "另有 " + extra + " 条记录也会被隐藏", extra + " more records will also be hidden",
    )));
    summary.append(details);
  }
  async function refresh() {
    const current = task = Symbol();
    const mask = masked.checked;
    review = null;
    confirmed.checked = false;
    consent.hidden = mask;
    x.error.textContent = "";
    sync();
    notice.textContent = mask
      ? txt("规则可能漏报，分享前请检查文件。", "Checks may miss secrets. Review the file before sharing.")
      : txt("原文可能包含密钥、文件路径和工具输出。", "Original text can include secrets, file paths and tool output.");
    notice.classList.toggle("raw", !mask);
    summary.textContent = txt("正在核对…", "Checking…");
    try {
      const result = await invoke("review_export", {key: r.key, format: format.value, mask, selection, ...scope});
      if (!x.d.open || current !== task) return;
      if (team && result?.source_version !== r.teamSource) return invalidate();
      if (added
        ? result?.first_record !== added.first_record || result?.records !== added.messages.length
        : result?.first_record != null)
        return invalidate();
      if (!result?.token || result.format !== format.value || result.masked !== mask ||
          (selection && selection.version !== result.source_version))
        throw new Error(txt("预览已过期", "Export review expired"));
      review = result;
      summary.replaceChildren();
      stat(txt("记录总数", "Total records"), review.records);
      if (mask) stat(txt("替换为占位符", "Records withheld"), review.hidden_records);
      if (selection) stat(txt("手动选择", "Selected manually"), selection.records.length);
      if (review.images) stat(txt("图片（仅保留描述）", "Images (metadata only)"), review.images);
      stat(txt("文件大小", "File size"), backupSize(review.bytes));
      explain(review);
      sync();
    } catch (error) {
      if (!x.d.open || current !== task) return;
      review = null;
      sync();
      if (added || team) return invalidate();
      summary.replaceChildren(button(txt("重新核对", "Retry"), refresh));
      x.error.textContent = selection
        ? txt("无法确认原会话。请清除手动选择后重新核对。", "Could not verify this session. Clear the selection and review it again.")
        : String(error);
    }
  }
  refresh();
  format.focus();
}

// Inspect only the reviewed masked stream. The Rust writer owns all pairing
// decisions, including IDs that are reused or changed by home-path shortening.
function chooseExportRecords(panel, rows, previous, apply) {
  const selected = new Set(previous);
  const search = input(txt("搜索正文、工具或 #编号", "Find text, a tool or #number"), "", "search");
  search.setAttribute("aria-label", search.placeholder);
  search.autocomplete = "off";
  search.maxLength = 2048;
  const count = el("output");
  const filter = action("", "secondary", () => {
    selectedOnly = !selectedOnly;
    update();
    find();
  });
  const bulk = action("", "secondary export-bulk", () => {
    const remove = candidates.every((n) => selected.has(n));
    for (const n of candidates) {
      if (remove) selected.delete(n);
      else selected.add(n);
    }
    update();
    page(offset);
  });
  const tools = group(search, bulk, filter);
  const stream = el("div", "export-list");
  stream.tabIndex = 0;
  stream.setAttribute("role", "region");
  stream.setAttribute("aria-label", panel.d.querySelector("h2").textContent);
  const prev = action(txt("上一页", "Previous"), "secondary", () => page(offset - size));
  const next = action(txt("下一页", "Next"), "secondary", () => page(offset + size));
  const pager = group(prev, count, next);
  pager.classList.add("export-pages");
  const note = el("p", "", txt(
    "仅本次导出生效。隐藏工具调用或结果时，会同时隐藏关联记录。",
    "Applies to this export only. Hiding a tool call or result also hides linked records.",
  ));
  panel.body.replaceChildren(tools, stream, pager, note);
  panel.body.scrollTop = 0;
  panel.actions(txt("应用选择", "Apply selection"), () => {
    panel.close();
    apply([...selected].sort((a, b) => a - b));
  });
  let selectedOnly = false, offset = 0, timer, matches, term, candidates = [];
  const size = 30;
  function update() {
    filter.textContent = txt("已选 ", "Selected ") + selected.size;
    filter.setAttribute("aria-pressed", String(selectedOnly));
    filter.disabled = !selectedOnly && !selected.size;
    bulk.hidden = selectedOnly || candidates.length < 2;
    bulk.disabled = !!timer;
    bulk.textContent = candidates.every((n) => selected.has(n))
      ? txt("取消选择匹配项", "Deselect matches")
      : txt("全选匹配项", "Select matches");
    bulk.textContent += " (" + candidates.length + ")";
  }
  function entry(item) {
    const row = el("div", "export-entry");
    const title = group(el("strong", "", "#" + item.record + " · " + exportKind(item.kind)));
    row.append(title);
    if (item.reason && item.reason !== "manual") {
      title.append(el("span", "", exportReason(item.reason)));
      return row;
    }
    const hide = tick(txt("隐藏", "Hide"), selected.has(item.record), (on) => {
      if (on) selected.add(item.record);
      else selected.delete(item.record);
      update();
      if (selectedOnly) find();
    });
    hide.querySelector("input").setAttribute("aria-label", txt("隐藏记录 #", "Hide record #") + item.record);
    title.append(hide);
    if (item.reason === "manual") {
      row.append(el("small", "", txt("取消勾选并应用后可查看", "Uncheck and apply to see this record.")));
      return row;
    }
    const value = [item.name, item.id, item.text].filter(Boolean).join("\n");
    const body = el("pre");
    body.dir = "auto";
    row.append(body);
    // Keep large tool logs cheap to browse. Match against the entire record.
    const hit = term && value.match(term);
    const start = hit ? Math.max(0, hit.index - 90) : 0;
    const end = Math.min(value.length, Math.max(start + 320, hit ? hit.index + hit[0].length + 90 : 0));
    function show(a, b) {
      body.replaceChildren();
      if (a) body.append("…");
      if (hit) body.append(value.slice(a, hit.index), el("mark", "", hit[0]), value.slice(hit.index + hit[0].length, b));
      else body.append(value.slice(a, b));
      if (b < value.length) body.append("…");
    }
    show(start, end);
    if (start || end < value.length) {
      const more = action(txt("展开全文", "Show full text"), "secondary", () => {
        const open = more.getAttribute("aria-expanded") !== "true";
        more.setAttribute("aria-expanded", String(open));
        more.textContent = open ? txt("收起", "Collapse") : txt("展开全文", "Show full text");
        if (open) show(0, value.length);
        else show(start, end);
      });
      more.setAttribute("aria-expanded", "false");
      row.append(more);
    }
    return row;
  }
  function page(index) {
    offset = index;
    const end = Math.min(offset + size, matches.length);
    stream.replaceChildren(...matches.slice(offset, end).map(entry));
    if (!end) stream.append(el("p", "", txt("无匹配记录", "No matching records")));
    stream.scrollTop = 0;
    count.textContent = (end ? (offset + 1) + " – " + end : "0") + " / " + matches.length;
    prev.disabled = !offset;
    next.disabled = end >= matches.length;
    prev.hidden = next.hidden = matches.length <= size;
    pager.hidden = prev.hidden && !search.value && !selectedOnly;
  }
  function find() {
    clearTimeout(timer);
    timer = null;
    const q = search.value.trim();
    const number = /^#[0-9]+$/.test(q) ? Number(q.slice(1)) : null;
    term = q && number === null ? new RegExp(q.replace(/[.*+?^${}()|[\]\\]/g, "\\$&"), "iu") : null;
    matches = rows.filter((row) => {
      if (selectedOnly && !selected.has(row.record)) return false;
      if (number !== null) return row.record === number;
      return !term || [row.name, row.id, row.text, exportKind(row.kind), exportReason(row.reason)]
        .some((value) => value && term.test(value));
    });
    candidates = q ? matches.filter((row) => !row.reason || row.reason === "manual").map((row) => row.record) : [];
    update();
    page(0);
  }
  search.oninput = () => {
    clearTimeout(timer);
    bulk.disabled = true;
    timer = setTimeout(find, 120);
  };
  panel.d.onkeydown = (event) => {
    if (event.isComposing) return;
    if ((event.metaKey || event.ctrlKey) && event.key.toLowerCase() === "f") {
      event.preventDefault();
      search.focus();
      search.select();
    } else if (event.key === "Escape" && search.value) {
      event.preventDefault();
      search.value = "";
      find();
    }
  };
  panel.d.addEventListener("close", () => clearTimeout(timer));
  find();
  search.focus();
}
