"use strict";

function runProjectCopy(request) {
  return trackProjectJob(request.items.length, request.to, (progress) =>
    invoke("migrate_project", { request, progress }),
  );
}

function runProjectPreview(project, keys) {
  return trackProjectJob(keys.length, null, (progress) =>
    invoke("preview_project", { project, keys, progress }),
  );
}

// A cancelled preview never authorizes a smaller batch. During writing the
// final receipts remain authoritative even when Stop races the last write.
async function trackProjectJob(total, to, run) {
  const preview = to === null;
  const title = t(preview ? "checking" : "writing");
  const progress = new window.__TAURI__.core.Channel();
  const dialog = el("dialog", "project-progress");
  const heading = el("h2", "", title);
  heading.id = "copy-progress-title";
  heading.tabIndex = -1;
  dialog.setAttribute("aria-labelledby", heading.id);
  const meter = el("progress");
  meter.max = total;
  meter.value = 0;
  meter.setAttribute("aria-label", txt("已处理的会话", "Sessions processed"));
  const line = el("div", "progress-line");
  const counter = el("strong", "", "0 / " + total);
  line.append(preview ? txt("已检查", "Checked") : badge(to), counter);
  const counts = el("div", "progress-counts");
  counts.hidden = preview;
  const note = el(
    "p",
    "",
    preview
      ? txt(
          "取消后保留当前勾选，不会创建副本。",
          "Cancelling keeps your selection. No copies will be created.",
        )
      : txt(
          "停止时会完成当前会话，保留已创建的副本。",
          "Stopping finishes the current session and keeps all completed copies.",
        ),
  );
  note.setAttribute("role", "status");
  const bar = el("div", "buttons");
  let job,
    stopping = false,
    cancelled = false,
    finished = false;
  const label = preview ? txt("取消预览", "Cancel preview") : txt("停止复制", "Stop copying");
  const stop = action(label, "secondary", () => {
    if (stopping || finished) return;
    cancelled = preview;
    stopping = stop.disabled = true;
    heading.textContent = preview ? txt("正在取消…", "Cancelling…") : txt("正在停止…", "Stopping…");
    note.textContent = txt("正在等待当前会话完成。", "Waiting for the current session to finish.");
    if (job) requestStop();
  });
  async function requestStop() {
    try {
      const accepted = await invoke("stop_project_copy", { job });
      if (!finished && !accepted) note.textContent = txt("正在汇总结果…", "Collecting results…");
    } catch {
      if (finished) return;
      stopping = stop.disabled = false;
      heading.textContent = title;
      note.textContent = txt("停止请求未送达，请重试。", "Could not request a stop. Try again.");
    }
  }
  stop.disabled = !preview;
  bar.append(stop);
  dialog.append(heading, line, meter, counts, note, bar);
  dialog.oncancel = (event) => {
    event.preventDefault();
    if (preview) stop.click();
    else if (!stop.disabled) stop.focus();
  };
  const show = () => {
    if (finished || dialog.open) return;
    document.body.append(dialog);
    dialog.showModal();
    heading.focus({ preventScroll: true });
  };
  const delay = setTimeout(show, 180);
  window.batchCloseRequested = () => {
    show();
    if (!stopping) {
      note.textContent = preview
        ? txt(
            "请先取消预览或等待检查完成，再关闭窗口。",
            "Cancel the preview or wait for it to finish before closing.",
          )
        : txt(
            "复制仍在进行。请先停止复制或等待完成，再关闭窗口。",
            "Copying is still in progress. Stop the copy or wait for it to finish before closing.",
          );
      if (!stop.disabled) stop.focus();
    }
  };
  progress.onmessage = (update) => {
    if (finished || update.total !== total || (job && update.job !== job)) return;
    const { created, previous, failed } = update;
    const done = preview ? update.checked : created + previous + failed;
    if (
      !Number.isSafeInteger(update.job) ||
      update.job <= 0 ||
      !Number.isSafeInteger(done) ||
      done < meter.value ||
      done > total
    )
      return;
    const queued = stopping && !job;
    job = update.job;
    if (queued) requestStop();
    stop.disabled = stopping || (!preview && done === total);
    meter.value = done;
    counter.textContent = done + " / " + total;
    if (preview) return;
    counts.textContent = [
      t("created") + " " + created,
      txt("已有副本", "Already copied") + " " + previous,
      t("failed") + " " + failed,
    ].join(" · ");
  };
  try {
    const result = await run(progress);
    return cancelled ? null : result;
  } finally {
    finished = true;
    clearTimeout(delay);
    delete window.batchCloseRequested;
    if (dialog.open) dialog.close();
    dialog.remove();
  }
}
