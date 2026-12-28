"use strict";

// One progress channel per invocation. Only the final receipt list determines
// which rows were written, even if Stop races the very last write.
async function runProjectCopy(request) {
  const total = request.items.length;
  const progress = new window.__TAURI__.core.Channel();
  const dialog = el("dialog", "project-progress");
  const heading = el("h2", "", t("writing"));
  heading.id = "copy-progress-title";
  heading.tabIndex = -1;
  dialog.setAttribute("aria-labelledby", heading.id);
  const meter = el("progress");
  meter.max = total;
  meter.value = 0;
  meter.setAttribute("aria-label", txt("已处理的会话", "Sessions processed"));
  const line = el("div", "progress-line");
  const counter = el("strong", "", "0 / " + total);
  line.append(badge(request.to), counter);
  const counts = el("div", "progress-counts");
  const note = el(
    "p",
    "",
    txt(
      "停止时会完成当前会话，保留已创建的副本。",
      "Stopping finishes the current session and keeps all completed copies.",
    ),
  );
  note.setAttribute("role", "status");
  const bar = el("div", "buttons");
  let job,
    stopping = false,
    finished = false;
  const stop = action(txt("停止复制", "Stop copying"), "secondary", async () => {
    if (!job || stopping || finished) return;
    stopping = stop.disabled = true;
    heading.textContent = txt("正在停止…", "Stopping…");
    note.textContent = txt("正在等待当前会话完成。", "Waiting for the current session to finish.");
    try {
      const accepted = await invoke("stop_project_copy", { job });
      if (!finished && !accepted) note.textContent = txt("正在汇总结果…", "Collecting results…");
    } catch {
      if (finished) return;
      stopping = stop.disabled = false;
      heading.textContent = t("writing");
      note.textContent = txt("停止请求未送达，请重试。", "Could not request a stop. Try again.");
    }
  });
  stop.disabled = true;
  bar.append(stop);
  dialog.append(heading, line, meter, counts, note, bar);
  dialog.oncancel = (event) => {
    event.preventDefault();
    if (!stop.disabled) stop.focus();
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
      note.textContent = txt(
        "复制仍在进行。请先停止复制或等待完成，再关闭窗口。",
        "Copying is still in progress. Stop the copy or wait for it to finish before closing.",
      );
      if (!stop.disabled) stop.focus();
    }
  };
  progress.onmessage = (update) => {
    if (finished || update.total !== total || (job && update.job !== job)) return;
    const { created, previous, failed } = update;
    const done = created + previous + failed;
    if (done < meter.value || done > total) return;
    job = update.job;
    stop.disabled = stopping || done === total;
    meter.value = done;
    counter.textContent = done + " / " + total;
    counts.textContent = [
      t("created") + " " + created,
      txt("已有副本", "Already copied") + " " + previous,
      t("failed") + " " + failed,
    ].join(" · ");
  };
  try {
    return await invoke("migrate_project", { request, progress });
  } finally {
    finished = true;
    clearTimeout(delay);
    delete window.batchCloseRequested;
    if (dialog.open) dialog.close();
    dialog.remove();
  }
}
