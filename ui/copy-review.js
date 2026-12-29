"use strict";

// Copy summaries contain positions and categories only. Open the existing
// reader explicitly to see a record, without repeating its text in the dialog.
function credentialCount(n) {
  return txt(
    n + " 条记录可能含凭据",
    n === 1
      ? "1 record may contain credentials"
      : n + " records may contain credentials",
  );
}

function copyItemTitle(row, plan) {
  return plan.privacy?.records
    ? txt("会话 ", "Chat ") + row.key.split(":").at(-1).slice(0, 8)
    : row.title || t("untitled");
}

async function showCopyRecord(row, plan, index) {
  $("confirm").close("cancel");
  if (row.app === "team") return TeamTransfer.open(row, index);
  if (state.plan?.key !== row.key || $("reader").hidden) await openSession(row);
  if (state.plan?.key !== row.key || state.plan.version !== plan.version)
    return feedback(
      txt(
        "会话已变化，请刷新后重新核对",
        "The chat changed. Refresh and review it again.",
      ),
    );
  renderStream(state.plan.chat.messages, row.app, index);
  $("stream").focus({ preventScroll: true });
}

// Use only the selected, filtered plans. The first example for each reason
// keeps its original chat and position even when reviewing a whole project.
function toolGroups(plans, to, field) {
  const groups = new Map();
  for (const [position, plan] of plans.entries()) {
    const issues = plan.preservation?.[to]?.[field];
    if (!issues) continue;
    for (const [reason, issue] of Object.entries(issues)) {
      if (!groups.has(reason)) groups.set(reason, { examples: [], count: 0 });
      const group = groups.get(reason);
      group.examples.push({ plan, position, index: issue.first_index, count: issue.count });
      group.count += issue.count;
    }
  }
  return groups;
}

function addToolReview(parent, plans, to) {
  const changes = toolGroups(plans, to, "tool_id_changes");
  const fallback = toolGroups(plans, to, "tool_text_reasons");
  const projected = toolGroups(plans, to, "structured_results");
  const failures = toolGroups(plans, to, "tool_failures");
  const details = changes.size || projected.size || failures.size;
  if (!details && !fallback.size) return;
  const title = details
    ? txt("工具记录的变化", "Tool record changes")
    : txt("工具记录转为文本的原因", "Why tool records become text");
  const label = details
    ? txt("查看工具记录变化", "Review tool changes")
    : txt("查看转换原因", "Why text?");
  const open = action(label, "inspect-tools", () => {
    const reasons = {
      flag: txt("保留工具的失败状态", "Keep the failed status"),
      codex_marker: txt("Codex 显示 [Tool error] 标记", "Codex shows a [Tool error] label"),
      history_text: txt("在历史文本中标明失败", "Mark the failure in history text"),
      reused: txt("不同轮次使用了相同 ID", "ID reused across turns"),
      non_portable: txt("原 ID 超长或含特殊字符", "Long ID or special characters"),
      mcp: txt("MCP · 文字与支持的图片", "MCP · text and supported images"),
      tool_search: txt("工具搜索 · 匹配的名称", "Tool search · matching names"),
      tool_reference: txt("工具引用 · 名称", "Tool references · names"),
      web_search: txt("网页搜索 · 标题和链接", "Web search · titles and links"),
      web_fetch: txt("网页读取 · 链接与可用的纯文本", "Web fetch · links and available plain text"),
      code_execution: txt("代码执行 · 退出码与输出", "Code execution · exit code and output"),
      mismatched_type: txt("调用和结果的工具类型不一致", "Call and result types differ"),
      missing_id: txt("缺少调用 ID", "Missing call ID"),
      duplicate_id: txt("调用 ID 重复", "Duplicate call ID"),
      missing_call: txt("找不到对应的调用", "Missing call"),
      missing_result: txt("找不到对应的结果", "Missing result"),
      invalid_id: txt("调用 ID 格式不兼容", "Unsupported call ID"),
      invalid_name: txt("工具名称格式不兼容", "Unsupported tool name"),
      invalid_arguments: txt("参数不是 JSON 对象", "Arguments must be a JSON object"),
      reversed: txt("结果出现在调用之前", "Result appears before its call"),
      outside_turn: txt("调用出现在首次提问之前", "Call precedes the first prompt"),
      different_turns: txt("调用和结果跨越了用户提问", "Call and result span different turns"),
      interrupted: txt("调用与结果之间夹有其他记录", "Other records interrupt the tool batch"),
    };
    const panel = sheet(title);
    panel.d.classList.add("tool-reasons");
    const note = failures.size
      ? txt(
          "这些调用在原会话中已失败。复制只保留记录，不会重新执行工具。查看原文会退出预览。",
          "These calls failed in the original chat. Copying keeps their history without running the tools. Opening a record closes this preview.",
        )
      : projected.size
      ? txt(
          "同一结果可同时列在配对和内容变化中。查看原文会退出预览。",
          "A result can appear under both pairing and content changes. Opening a record closes this preview.",
        )
      : changes.size ? txt(
          "仅副本会使用新 ID，调用和结果仍成对保留。查看原文会退出本次预览。",
          "New IDs apply only to the copy. Calls stay paired with their results. Opening a record closes this preview.",
        )
      : txt(
          "调用和结果分别计数，按原顺序保留为历史文本。查看原文会退出本次预览。",
          "Calls and results count separately and stay in order as text. Opening a record closes this preview.",
        );
    panel.body.append(el("p", "", note));
    if (failures.size) {
      panel.body.append(el("h3", "", txt("原会话中的失败记录", "Failures in the original chat")));
      appendToolRows(panel, reasons, failures, false);
    }
    if (changes.size) {
      panel.body.append(el("h3", "", txt("更换调用 ID", "New call IDs")));
      appendToolRows(panel, reasons, changes, true);
    }
    if (projected.size) {
      panel.body.append(el("h3", "", txt("结构化结果保留的内容", "Fields kept from structured results")));
      appendToolRows(panel, reasons, projected, false);
    }
    if (details && fallback.size)
      panel.body.append(el("h3", "", txt("转为历史文本，调用和结果分别计数", "As text, counting calls and results separately")));
    appendToolRows(panel, reasons, fallback, false);
  });
  open.setAttribute("aria-haspopup", "dialog");
  parent.append(open);
}

function toolExample(panel, name, { plan, index }) {
  const label = txt("查看原文", "View record") + " · #" + (index + 1);
  const show = action(label, "", () => {
    const row = state.catalog.find((r) => r.key === plan.key);
    panel.close();
    if (!row)
      return feedback(txt("找不到原会话，请刷新", "Chat unavailable. Refresh and try again."));
    showCopyRecord(row, plan, index);
  });
  show.setAttribute("aria-label", name + " · " + label);
  return show;
}

function appendToolRows(panel, reasons, groups, pairs) {
  const total = (n) => n + (pairs
    ? txt(" 对", n === 1 ? " pair" : " pairs")
    : txt(" 条", n === 1 ? " record" : " records"));
  for (const [reason, { examples, count }] of groups) {
    const name = reasons[reason] || txt("格式不兼容", "Incompatible format");
    const line = el("div", "tool-reason");
    line.append(el("strong", "", name), el("span", "", total(count)));
    panel.body.append(line);
    if (examples.length === 1) {
      line.append(toolExample(panel, name, examples[0]));
      continue;
    }

    // Build links only on expansion. Keep chat titles and tool IDs private.
    const list = el("div", "tool-examples");
    list.hidden = true;
    const label = examples.length + txt(" 条会话", " chats");
    const toggle = action(label, "tool-disclosure", () => {
      list.hidden = !list.hidden;
      toggle.setAttribute("aria-expanded", String(!list.hidden));
      if (list.childElementCount) return;
      for (const example of examples) {
        const agent = names[example.plan.key.split(":")[0]];
        const chat = txt("会话 ", "Chat ") + (example.position + 1) + " · " + agent;
        const entry = el("div", "tool-example");
        entry.append(
          el("span", "", chat),
          el("span", "", total(example.count)),
          toolExample(panel, name + " · " + chat, example),
        );
        list.append(entry);
      }
    });
    toggle.prepend(icon("right"));
    toggle.setAttribute("aria-expanded", "false");
    toggle.setAttribute("aria-label", name + " · " + label);
    line.append(toggle, list);
  }
}

function credentialLocations(row, plan) {
  const report = plan.privacy;
  const panel = el("section", "credential-hits");
  const types = {
    user: txt("提问", "Prompt"),
    assistant: txt("回复", "Reply"),
    call: txt("工具调用", "Tool call"),
    result: txt("工具结果", "Tool result"),
    summary: txt("推理摘要", "Summary"),
    attachment: txt("附件引用", "Attachment"),
  };
  const links = el("div", "credential-links");
  for (const hit of report.hits) {
    const label = types[hit.kind] + " · " + (hit.index + 1);
    const link = action(label, "", () =>
      showCopyRecord(row, plan, hit.index),
    );
    link.title = txt("查看原文", "Show original record");
    link.setAttribute("aria-label", link.title + " · " + label);
    links.append(link);
  }
  panel.append(el("strong", "", credentialCount(report.records)), links);
  if (report.records > report.hits.length)
    panel.append(
      el("small", "", txt("仅列出前 32 条", "Showing the first 32 matches")),
    );
  return panel;
}

// The project picker shares this dialog. Ignore any check that finishes after
// the user closes it, opens another review or chooses a different target.
function privacyOption(batch, enabled, onChange, team = false) {
  const option = tick(team ? txt("隐藏可能含凭据的记录", "Withhold records that may contain credentials") :
    batch
      ? txt("命中会话中隐藏相关记录并排除全部图片", "Withhold matched records and all images in flagged chats")
      : txt("隐藏命中记录和关联工具，排除全部图片", "Withhold matches, linked tools and all images"),
    enabled,
    onChange,
  );
  option.classList.add(batch ? "hide-sensitive-batch" : "hide-sensitive");
  return option;
}

function verifyFilter(review, hidden, excluded) {
  if (!review?.token) throw new Error("Missing copy review");
  const report = review.preservation;
  if (hidden) {
    if (!(report?.hidden_records > 0) || report.images !== 0)
      throw new Error(txt("未能确认隐藏结果，请重新核对。", "Could not verify the filtered copy. Review again."));
  } else if (report?.hidden_records || (excluded.length && report?.excluded_images !== excluded.length)) {
    throw new Error(txt("复制选项已失效，请重新核对。", "Copy options expired. Please review again."));
  }
}

function copyGainText(gain) {
  const parts = [];
  const { native_pairs: pairs, images } = gain;
  if (pairs) parts.push(txt(
    pairs + " 对原生工具调用与结果",
    pairs + (pairs === 1 ? " native tool pair" : " native tool pairs"),
  ));
  if (images) parts.push(txt(
    images + " 张图片",
    images + (images === 1 ? " image" : " images"),
  ));
  return txt("另建副本可多保留 ", "Extra content in a new copy · ") +
    parts.join(txt("、", " and "));
}

function singleCopyReview(row, plan, refresh, { hiding: savedHiding, changed, pending }) {
  const modal = $("confirm"),
    records = $("copy-records"),
    write = $("write");
  let token = null;
  let hiding = !!(savedHiding && plan.privacy?.records);
  function related(to, item, origin) {
    const label = origin
      ? txt("原会话", "Original")
      : txt("上次副本", "Previous copy");
    const status = {
      unchanged: txt("内容未变", "Unchanged"),
      changed: txt("内容已变化", "Content changed"),
      unverified: txt("无法核实版本", "Version unverified"),
      not_listed: txt("项目中未列出", "Not listed in project"),
    };
    const line = el("div", "related-copy");
    line.dataset.status = item.status;
    const info = el("div");
    info.append(el("strong", "", label), el("span", "", status[item.status]));
    if (item.folder_issue)
      info.append(el("span", "folder-label", txt("目录不符", "Wrong folder")));
    if (!origin && item.id && (item.status === "changed" || item.folder_issue)) {
      const check = action(txt("核对副本", "Verify copy"), "verify-previous", () =>
        verifyCopies([{ key: to + ":" + item.id, app: to }]),
      );
      check.setAttribute("aria-haspopup", "dialog");
      info.append(check);
    }
    line.append(info);
    if (item.id) line.title = names[to] + " · " + item.id;
    if (item.id && item.status !== "not_listed") {
      const archived = metadata.get(to + ":" + item.id)?.archived;
      const open = action(
        archived
          ? txt("查看归档", "View archived")
          : origin
            ? txt("查看原会话", "View original")
            : t("open"),
        "secondary",
        () => {
          modal.close("cancel");
          viewCopy({ app: to, id: item.id, project: plan.chat.project });
        },
      );
      open.setAttribute(
        "aria-label",
        open.textContent + " · " + names[to] + " · " + item.id,
      );
      line.append(open);
    }
    return line;
  }
  async function choose(to, excludedImages, summary, edits) {
    const task = Symbol();
    modal.copyRequest = task;
    const current = () => modal.open && modal.copyRequest === task;
    token = null;
    records.hidden = true;
    records.replaceChildren();
    write.disabled = true;
    write.textContent = t("write");
    if (!to) return;
    write.textContent = txt("正在核对…", "Checking…");
    const option = () => privacyOption(false, hiding, (on) => {
      if (!current()) return;
      hiding = on;
      refresh(to);
    }, row.app === "team");
    let review;
    try {
      review = await invoke("copy_review", {
        key: row.key,
        to,
        version: plan.version,
        excludedImages,
        hideSensitive: hiding,
      });
      if (!current()) return;
      verifyFilter(review, hiding, excludedImages);
    } catch (error) {
      if (!current()) return;
      write.textContent = t("write");
      records.hidden = false;
      if (hiding) {
        $("losses").replaceChildren();
        records.append(option());
      } else if (excludedImages.length) {
        $("losses").replaceChildren();
        addImageReview($("losses"), [plan], to, {edits});
      }
      records.append(el("div", "problem", copyReviewError(error)));
      return;
    }
    if (!current()) return;
    if (hiding || excludedImages.length) summary(review.preservation, review.count);
    token = review.token;
    write.textContent = t("write");
    const repeat = !!(review.previous || review.original);
    const sensitive = !!plan.privacy?.records;
    if (changed) {
      records.append(el("div", "pending-warning problem", pending.incomplete
        ? txt("无法完整读取待处理记录，请重新核对内容和图片。",
              "Pending choices could not be fully read. Check the chat and images again.")
        : txt("会话版本已变化，之前排除的图片需要重新选择。",
              "Chat versions differ. Select any images to exclude again.")));
    } else if (pending?.groups.get(to)?.images.has(row.key)) {
      records.append(el("div", "pending-resolution", txt(
        "复制成功后，将从待处理列表中移除这条 " + names[to] + " 记录。",
        "Copying will clear this pending entry for " + names[to] + ".",
      )));
    }
    records.hidden = !records.childElementCount;
    if (!repeat && !sensitive && !changed) {
      write.disabled = false;
      return;
    }
    records.hidden = false;
    if (review.original) records.append(related(to, review.original, true));
    if (review.previous) records.append(related(to, review.previous, false));
    if (review.previous?.folder_issue) records.append(el("div", "repeat-notice", txt(
      "客户端可能找不到上次副本。另建副本会使用当前项目目录，只复制来源内容。",
      "The client may not find the previous copy. A new copy uses the current project folder and includes only the source history.",
    )));
    if (review.gain) records.append(el("div", "copy-gain", copyGainText(review.gain)));
    if (sensitive) records.append(credentialLocations(row, plan), option());
    if (hiding) {
      records.append(el("small", "filter-note", txt(
        "用占位符替换整条记录。检查可能漏报，请核对其余内容。",
        "Whole records become placeholders. Check the rest for missed secrets.",
      )));
      records.querySelector(".hide-sensitive input").focus({ preventScroll: true });
      if (!repeat) {
        write.textContent = txt("复制处理后的会话", "Copy filtered chat");
        if (!changed) {
          write.disabled = false;
          return;
        }
      }
    }
    const label = sensitive && !hiding
      ? repeat
        ? txt(
            "保留已有会话，按原文另建副本（含疑似凭据）",
            "Create another copy including possible credentials",
          )
        : txt(
            "按原文复制，保留疑似凭据",
            "Copy the original text including possible credentials",
          )
      : !repeat ? txt("我已重新核对内容和图片", "I checked the current chat and images")
      : txt(
          "保留已有会话，另建一份副本",
          "Keep existing chats and create a separate copy",
        );
    const allow = tick(label, false, (on) => {
      if (current()) write.disabled = !on;
    });
    allow.classList.add("repeat-single");
    if (sensitive && !hiding) allow.classList.add("sensitive-approval");
    records.append(allow);
    if (repeat) write.textContent = txt("另建副本", "Create another copy");
    records.scrollIntoView({ block: "nearest" });
  }
  return { choose, token: () => token, hiding: () => hiding };
}

// A project may have many destinations. Open previous transcripts only
// for rows selected for a repeat. Keep reviews local to this picker choice.
function projectRepeatReview(project, to, task, choices) {
  const modal = $("confirm");
  const records = $("copy-records");
  const write = $("write");
  const checks = new Map();
  const repeat = (p) => p.copies[to] || Object.hasOwn(p.originals, to);
  const reviewed = (p) => p.filterReview || p.improvements?.[to] || checks.get(p.key);
  let generation = 0;
  function version(p) {
    if (p.filterToken) return p.filterToken;
    if (!repeat(p)) return p.version;
    const token = reviewed(p)?.token;
    return token && "review:" + token;
  }
  async function check(ready) {
    const request = ++generation;
    const current = () => modal.open && modal.copyRequest === task && request === generation;
    const rows = ready.filter(repeat);
    const selected = new Set(rows.map((p) => p.key));
    for (const key of checks.keys()) if (!selected.has(key)) checks.delete(key);
    records.querySelectorAll(".repeat-notice").forEach((note) => note.remove());
    if (!rows.length) return;
    const pending = rows.filter((p) => !reviewed(p));
    const label = write.textContent;
    if (pending.length) {
      write.disabled = true;
      write.textContent = txt("正在核对 " + ready.length + " 条…", "Checking " + ready.length + "…");
      try {
        const response = await invoke("review_project_repeats", {
          project,
          to,
          items: pending.map(({ key, version }) => ({ key, version })),
        });
        if (!current()) return;
        for (const p of pending) {
          const review = response?.[p.key];
          const previous = !!p.copies[to];
          const row = previous ? review?.previous : review?.original;
          const id = previous ? p.copies[to] : p.originals[to];
          if (!review?.token || !row || row.id !== id ||
              (!previous && review.previous) ||
              (previous && row.folder_issue !== p.misplaced?.[to]) ||
              (row.status !== "not_listed") !== p.listed[to]) {
            throw new Error("Copy record changed");
          }
          checks.set(p.key, review);
        }
      } catch (error) {
        if (!current()) return;
        write.textContent = label;
        const note = el("div", "repeat-notice problem", copyReviewError(error));
        note.setAttribute("role", "alert");
        records.prepend(note);
        note.scrollIntoView({ block: "nearest" });
        return;
      }
      write.textContent = label;
      write.disabled = false;
    }
    for (const p of rows) {
      const review = reviewed(p);
      const related = review.previous || review.original;
      const warning = {
        changed: txt("目标会话有更新。新副本只包含来源内容。", "The destination changed. Only the source history will be copied."),
        unverified: txt("无法核实目标版本，请先查看已有会话。", "Version unverified. Check the existing chat first."),
      }[related?.status];
      if (!warning) continue;
      const note = el("div", "repeat-notice", warning);
      note.setAttribute("role", "status");
      const line = choices.get(p.key).input.closest(".copy-record");
      line.after(note);
      line.closest("details").open = true;
    }
  }
  return { check, version };
}

function copyReviewError(error) {
  const raw = String(error);
  if (/Finish the team chat|Team chat unavailable/.test(raw))
    return txt("群聊仍在进行或已无法读取。请刷新后再试。", "This team chat is active or unavailable. Refresh and try again.");
  if (/Codex copy settings changed|Codex profile unavailable|Cannot verify Codex settings/.test(raw))
    return txt(
      "Codex 配置已变化或无法读取。请检查配置文件，重新核对服务商。",
      "Codex settings changed or could not be read. Check the files and review the provider again.",
    );
  if (
    /Copy preview expired|source changed|copy record|Session not found|Destination unavailable|Destination not available/i.test(
      raw,
    )
  )
    return txt(
      "会话或复制记录已变化。请刷新后重新选择目标。",
      "The chat or copy record changed. Refresh and choose the destination again.",
    );
  return raw;
}
