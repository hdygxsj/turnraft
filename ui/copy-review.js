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

async function showCredentialHit(row, plan, index) {
  $("confirm").close("cancel");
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
      showCredentialHit(row, plan, hit.index),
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
function privacyOption(batch, enabled, onChange) {
  const option = tick(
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

function singleCopyReview(row, plan, refresh) {
  const modal = $("confirm"),
    records = $("copy-records"),
    write = $("write");
  let token = null;
  let hiding = false;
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
    });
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
    if (!repeat && !sensitive) {
      write.disabled = false;
      return;
    }
    records.hidden = false;
    if (review.original) records.append(related(to, review.original, true));
    if (review.previous) records.append(related(to, review.previous, false));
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
        write.disabled = false;
        return;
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

function copyReviewError(error) {
  const raw = String(error);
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
