"use strict";

async function showCopyAdditions(row) {
  const title = txt("新增记录", "Added records");
  const panel = sheet(title);
  panel.d.setAttribute("aria-label", title);
  panel.d.classList.add("copy-additions");
  panel.body.textContent = txt("正在核对…", "Verifying…");
  let added;
  try {
    added = await invoke("copy_additions", { key: row.key });
    if (
      !added?.version ||
      !Array.isArray(added.messages) ||
      !added.messages.length ||
      !Number.isSafeInteger(added.first_record) ||
      added.first_record < 1 ||
      !Number.isSafeInteger(added.image_offset) ||
      added.image_offset < 0
    )
      throw new Error();
  } catch {
    panel.body.replaceChildren();
    panel.error.textContent = txt(
      "无法确认新增记录，请关闭窗口后重新核对副本。",
      "Could not verify additions. Close this window and verify the copy again.",
    );
    return;
  }
  if (!panel.d.open) return;
  const { messages, first_record: first } = added;
  const plan = {
    key: row.key,
    version: added.version,
    imageOffset: added.image_offset,
    chat: { messages },
  };
  const last = first + messages.length - 1;
  const range = el("span", "added-range", "#" + first + (last > first ? " – #" + last : ""));
  const header = group(badge(row.app), range);
  addImageReview(header, [plan]);
  const heading = panel.d.querySelector("h2");
  const top = el("div", "added-heading");
  heading.replaceWith(top);
  top.append(heading, header);
  const stream = el("div", "added-stream");
  stream.tabIndex = 0;
  stream.setAttribute("role", "region");
  stream.setAttribute("aria-label", title);
  const find = el("div", "added-find");
  find.setAttribute("role", "search");
  const query = el("input");
  query.type = "search";
  query.maxLength = 2048;
  query.autocomplete = "off";
  query.placeholder = txt("在新增记录中查找", "Find in added records");
  query.setAttribute("aria-label", query.placeholder);
  const count = el("output");
  const nav = (label) => {
    const control = action("", "icon");
    control.title = label;
    control.setAttribute("aria-label", label);
    control.append(icon("chevron"));
    return control;
  };
  const prev = nav(txt("上一个匹配项", "Previous match"));
  const next = nav(txt("下一个匹配项", "Next match"));
  find.append(icon("find"), query, count, prev, next);
  panel.body.replaceChildren(find, stream);
  const renderHit = (index) => renderStreamPage(messages, row.app, index, stream, plan);
  const { reset, move } = bindReaderSearch({
    query,
    count,
    prev,
    next,
    stream,
    getMessages: () => messages,
    renderHit,
  });
  reset();
  renderHit();
  panel.d.addEventListener("close", reset);
  panel.d.onkeydown = (event) => {
    if (event.isComposing || event.defaultPrevented) return;
    if ((event.ctrlKey || event.metaKey) && event.key.toLowerCase() === "f") {
      event.preventDefault();
      query.focus();
      query.select();
    } else if (event.target === query && event.key === "Enter") {
      event.preventDefault();
      move(event.shiftKey ? -1 : 1);
    } else if (event.key === "Escape" && query.value) {
      event.preventDefault();
      query.value = "";
      reset();
    }
  };
  panel.bar.append(
    button(txt("导出新增记录", "Export additions"), () => exportDialog(row, added, (index) => {
      query.value = "";
      reset();
      renderHit(index);
      stream.focus({ preventScroll: true });
    }), true),
  );
  stream.focus({ preventScroll: true });
}
