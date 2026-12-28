"use strict";

function recordImages(message) {
  const d = message.detail;
  if (!d) return 0;
  return d.kind === "image" ? 1 : resultImages(d);
}

// Project plans carry counts only. Avoid fetching any conversation or image
// when building this button, including for a batch with thousands of records.
function addImageReview(parent, plans, to = null, {record, batch, edits} = {}) {
  const sources = [];
  let total = 0;
  for (const plan of plans) {
    const report = plan.preservation?.[to];
    const count = report
      ? report.images + report.omitted_images + (report.excluded_images || 0)
      : plan.chat?.messages.reduce((n, m) => n + recordImages(m), 0);
    if (!count) continue;
    sources.push({ key: plan.key, version: plan.version, offset: total, imageOffset: plan.imageOffset || 0, count, selection: batch?.get(plan.key) });
    total += count;
  }
  if (!total) return;
  const label = txt("查看图片", "View images");
  const open = action(label, "inspect-images", () => {
    let start = 0;
    if (record) {
      for (const m of plans[0].chat.messages) {
        if (m === record) break;
        start += recordImages(m);
      }
    }
    showImages(sources, total, start, to, edits);
  });
  open.setAttribute("aria-haspopup", "dialog");
  open.title = label;
  open.prepend(icon("photo"));
  parent.append(open);
}

// Choices live only for this confirmation, across destination changes.
function imageEdits(changed) {
  const removed = new Map();
  return {
    numbers: (key) => [...(removed.get(key) || [])].sort((a,b) => a-b),
    has: (key, number) => !!removed.get(key)?.has(number),
    toggle(key, number) {
      const set = removed.get(key) || new Set();
      if (set.has(number)) set.delete(number);
      else set.add(number);
      if (set.size) removed.set(key, set);
      else removed.delete(key);
    },
    changed,
  };
}

function showImages(sources, total, start, to, edits) {
  const modal = el("dialog", "image-review");
  modal.setAttribute("aria-label", txt("查看会话图片", "Review conversation images"));
  const toolbar = el("div", "image-toolbar");
  const origin = el("div", "image-origin");
  const counter = el("span", "image-counter");
  counter.setAttribute("aria-live", "polite");
  const main = el("div", "image-stage");
  main.tabIndex = 0;
  const details = el("div", "image-details");
  const size = el("span");
  const stateLabel = el("strong");
  let edited = false, handling = "";
  const selectedSource = () => sources.find((s) => index < s.offset + s.count);
  const toggle = action("", "image-toggle secondary", () => {
    const source = selectedSource();
    edits.toggle(source.key, index - source.offset + 1);
    edited = true;
    describe();
  });
  toggle.hidden = true;
  details.append(size, stateLabel, toggle);
  function describe() {
    const source = selectedSource();
    const skipped = edits?.has(source.key, index - source.offset + 1);
    const status = skipped ? "excluded" : handling;
    const labels = {
      original: txt("仅在本机查看", "Local preview"),
      embedded: txt("保留原图", "Original included"),
      resume_limited: txt("原图保存在副本中，续聊时可能不发送", "Saved in the copy, may be omitted on resume"),
      attached: txt("附在工具结果文字后", "Attached after tool output"),
      omitted: txt("目标不支持此图", "Unsupported image"),
      excluded: txt("本次已排除", "Excluded this time"),
      unknown: txt("无法预览", "No preview"),
    };
    stateLabel.dataset.status = status;
    stateLabel.textContent = (to ? names[to] + " · " : "") + labels[status];
    toggle.hidden = !edits || (!skipped && handling === "omitted");
    if (toggle.hidden && !modal.contains(document.activeElement)) main.focus({preventScroll:true});
    toggle.textContent = skipped ? txt("恢复此图", "Include image") : txt("排除此图", "Exclude image");
  }
  const control = (name, label, fn) => {
    const b = action("", "image-control", fn);
    b.append(icon(name));
    b.title = label;
    b.setAttribute("aria-label", label);
    return b;
  };
  let index = start, current, zoom, generation = 0, pending = false;
  const prev = control("back", txt("上一张", "Previous image"), () => go(index - 1));
  const next = control("right", txt("下一张", "Next image"), () => go(index + 1));
  const close = control("dismissImage", t("close"), () => modal.close());
  const out = control("subtract", txt("缩小", "Zoom out"), () => scale(zoom / 1.5));
  const fit = action("", "image-control image-zoom", () => scale(null));
  fit.title = txt("适应窗口", "Fit to window");
  fit.setAttribute("aria-label", fit.title);
  const plus = control("add", txt("放大", "Zoom in"), () => scale(zoom * 1.5));
  const paging = el("div", "image-paging");
  paging.append(prev, counter, next);
  const tools = el("div", "image-tools");
  tools.append(out, fit, plus, close);
  toolbar.append(origin, paging, tools);
  const selection = el("div", "image-selection");
  selection.hidden = true;
  const chat = el("span");
  let excluded;
  const exclude = action(txt("取消勾选此会话", "Deselect this chat"), "secondary", () => {
    excluded = selectedSource().selection;
    modal.close();
  });
  selection.append(chat, exclude);
  modal.append(toolbar, main, details, selection);
  document.body.append(modal);

  function scale(value) {
    if (!current?.naturalWidth) return;
    const minimum = Math.min(1, (main.clientWidth - 32) / current.naturalWidth,
      (main.clientHeight - 32) / current.naturalHeight);
    const x = (main.scrollLeft + main.clientWidth / 2) / main.scrollWidth;
    const y = (main.scrollTop + main.clientHeight / 2) / main.scrollHeight;
    zoom = Math.max(minimum, Math.min(value ?? minimum, 4));
    current.width = Math.max(1, Math.round(current.naturalWidth * zoom));
    fit.textContent = Math.round(zoom * 100) + "%";
    out.disabled = fit.disabled = zoom <= minimum;
    plus.disabled = zoom >= 4;
    main.scrollLeft = main.scrollWidth * x - main.clientWidth / 2;
    main.scrollTop = main.scrollHeight * y - main.clientHeight / 2;
  }
  function clear() {
    current?.removeAttribute("src");
    current = null;
    main.replaceChildren();
    size.textContent = stateLabel.textContent = "";
    toggle.hidden = true;
    fit.textContent = "—";
    plus.disabled = out.disabled = fit.disabled = true;
  }
  function showError(code) {
    clear();
    const errors = {
      stale_image: txt("会话已变化，请刷新后重新查看。", "This chat changed. Refresh before reviewing it again."),
      invalid_image: txt("无法解码图片，请在来源客户端核对。", "This image cannot be decoded. Check the source app."),
      large_image: txt("图片超过预览大小限制，请在来源客户端核对。", "This image exceeds the preview limit. Check the source app."),
    };
    const status = el("p", "", Object.hasOwn(errors, code) ? errors[code] :
      txt("图片不可用，请刷新会话。", "Image unavailable. Refresh the chat."));
    status.setAttribute("role", "alert");
    main.append(status);
    if (code === "invalid_image" || code === "large_image") {
      handling = "unknown";
      describe();
    }
  }

  // Coalesce navigation while a large session is being read. Never display
  // an earlier response after a new selection or after the dialog closes.
  async function load() {
    if (pending || !modal.open) return;
    pending = true;
    const request = generation;
    const source = selectedSource();
    const valid = () => modal.open && request === generation;
    try {
      const image = await invoke("inspect_image", {
        key: source.key, version: source.version, number: index - source.offset + 1 + source.imageOffset, to,
      });
      if (!valid()) return;
      if (!image?.preview?.startsWith("data:image/png;base64,")) throw "invalid_image";
      const picture = el("img");
      picture.alt = (image.tool ? txt("工具结果", "Tool result") : txt("用户图片", "User image")) + " · #" + image.record;
      picture.draggable = false;
      picture.src = image.preview;
      await picture.decode();
      if (!valid()) return;
      current = picture;
      main.replaceChildren(picture);
      main.scrollTo(0, 0);
      scale(null);
      picture.ondblclick = () => scale(zoom >= 1.5 ? null : 2);
      origin.append(el("span", "", picture.alt));
      const type = image.mime.slice(6).toUpperCase();
      const bytes = image.bytes < 1048576 ? Math.ceil(image.bytes / 1024) + " KiB"
        : (image.bytes / 1048576).toFixed(1) + " MiB";
      size.textContent = [type, image.width + " × " + image.height, bytes,
        txt("静态预览", "Static preview")].join("  ·  ");
      handling = image.resume_limited ? "resume_limited" : image.status;
      describe();
    } catch (error) {
      if (valid()) showError(String(error));
    } finally {
      pending = false;
      if (modal.open && request !== generation) load();
    }
  }
  function go(i) {
    if (i < 0 || i >= total) return;
    // The button used to change an image may disappear or become disabled
    // on the next page. Keep keyboard navigation inside the modal.
    if (modal.open && [toggle, prev, next, plus, out, fit].includes(document.activeElement))
      main.focus({preventScroll:true});
    generation++;
    index = i;
    clear();
    const source = sources.find((s) => i < s.offset + s.count);
    origin.replaceChildren(badge(source.key.split(":")[0]));
    selection.hidden = !source.selection;
    if (source.selection) {
      chat.textContent = source.selection.title;
      exclude.hidden = !source.selection.input.checked;
    }
    counter.textContent = (index + 1) + " / " + total;
    prev.disabled = !index;
    next.disabled = index + 1 === total;
    const status = el("p", "", txt("正在读取图片…", "Loading image…"));
    status.setAttribute("role", "status");
    main.append(status);
    load();
  }
  modal.onkeydown = (event) => {
    if (event.metaKey || event.ctrlKey || event.altKey) return;
    const commands = { ArrowLeft: prev, ArrowRight: next, "+": plus, "=": plus, "-": out, "0": fit };
    if (!Object.hasOwn(commands, event.key)) return;
    event.preventDefault();
    commands[event.key].click();
  };
  // Footer buttons can change the stage height while a picture loads.
  // Apply the fit outside WebKit's resize delivery and skip stale frames.
  let frame;
  const resize = new ResizeObserver(() => {
    cancelAnimationFrame(frame);
    if (!current) return;
    const photo = current;
    frame = requestAnimationFrame(() => {
      if (modal.open && photo === current) scale(null);
    });
  });
  modal.onclose = () => {
    generation++;
    resize.disconnect();
    cancelAnimationFrame(frame);
    clear();
    modal.remove();
    // The original checkbox remains the single source of truth. Only change
    // it after the gallery is gone and the copy dialog is interactive again.
    const box = excluded?.input;
    if (box?.isConnected && box.checked && $("confirm").open) {
      box.closest("details").open = true;
      box.click();
      box.focus();
      box.scrollIntoView({ block: "nearest" });
    }
    if (edited && $("confirm").open) edits.changed(to);
  };
  modal.showModal();
  close.focus();
  resize.observe(main);
  go(start);
}
