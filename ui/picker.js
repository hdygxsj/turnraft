"use strict";

// Keep focus on the trigger. Only the open picker owns a list and global listeners.
let closePicker;
function picker(options, val, fn, { id, label, symbol, display } = {}) {
  const field = el("button", "desk-picker desk-input");
  const text = el("span");
  field.type = "button";
  field.setAttribute("role", "combobox");
  field.setAttribute("aria-haspopup", "listbox");
  field.setAttribute("aria-expanded", "false");
  if (id) field.id = id;
  if (label) field.setAttribute("aria-label", label);
  if (symbol) field.append(icon(symbol));
  field.append(text, icon("chevron"));

  let items,
    list,
    anchor,
    selected,
    active,
    prefix = "",
    lastKey = 0;
  function render(index) {
    selected = index;
    field.value = items[index]?.[0] ?? "";
    field.title = items[index]?.[1] ?? "";
    text.textContent = display ? display(field.title) : field.title;
  }
  field.setOptions = (entries, value) => {
    close();
    items = entries.map(([key, name]) => [String(key), String(name)]);
    const index =
      value == null ? -1 : items.findIndex(([key]) => key === String(value));
    field.disabled = !items.length;
    render(index < 0 ? 0 : index);
  };
  field.setOptions(options, val);
  function commit(index) {
    close();
    if (index === selected) return;
    render(index);
    field.dispatchEvent(new Event("change", { bubbles: true }));
    fn?.(field.value);
    // Some filters and role editors rebuild their whole row on change.
    if (
      field.id &&
      !field.isConnected &&
      document.activeElement === document.body
    )
      $(field.id)?.focus({ preventScroll: true });
  }
  function highlight(index, scroll = true) {
    list.children[active]?.removeAttribute("data-active");
    active = index;
    const row = list.children[index];
    row.setAttribute("data-active", "");
    field.setAttribute("aria-activedescendant", row.id);
    if (scroll) {
      const top = row.offsetTop - 5;
      const bottom = row.offsetTop + row.offsetHeight + 5;
      if (top < list.scrollTop) list.scrollTop = top;
      else if (bottom > list.scrollTop + list.clientHeight)
        list.scrollTop = bottom - list.clientHeight;
    }
  }
  function place() {
    const rect = field.getBoundingClientRect();
    anchor = rect;
    const gap = 5,
      edge = 12;
    const below = innerHeight - rect.bottom - gap - edge;
    const above = rect.top - gap - edge;
    const up = below < Math.min(300, list.offsetHeight) && above > below;
    list.style.minWidth = Math.min(rect.width, innerWidth - edge * 2) + "px";
    list.style.maxHeight = Math.min(300, up ? above : below) + "px";
    list.style.left =
      Math.max(
        edge,
        Math.min(rect.left, innerWidth - list.offsetWidth - edge),
      ) + "px";
    list.style.top =
      (up ? rect.top - gap - list.offsetHeight : rect.bottom + gap) + "px";
  }
  function outside(e) {
    if (!field.contains(e.target) && !list.contains(e.target)) close();
  }
  function scrolled(e) {
    // A scroll that brought the trigger into view can be delivered after
    // the click. Dismiss the popup only if its trigger actually moved.
    if (!list || e.target === list) return;
    const rect = field.getBoundingClientRect();
    if (rect.top !== anchor.top || rect.left !== anchor.left) close();
  }
  const observer = new MutationObserver(() => {
    if (
      !field.isConnected ||
      field.disabled ||
      field.closest("dialog:not([open]),[hidden],[inert]")
    )
      close();
  });
  function close() {
    if (!list) return;
    observer.disconnect();
    document.removeEventListener("pointerdown", outside, true);
    document.removeEventListener("scroll", scrolled, true);
    window.removeEventListener("resize", close);
    window.removeEventListener("blur", close);
    field.removeAttribute("aria-activedescendant");
    field.removeAttribute("aria-controls");
    field.setAttribute("aria-expanded", "false");
    list.remove();
    list = null;
    prefix = "";
    closePicker = null;
  }
  function open() {
    if (list || field.disabled) return;
    closePicker?.();
    closePicker = close;
    field.focus({ preventScroll: true });
    list = el("div", "picker-list");
    list.id = "picker-list";
    list.setAttribute("role", "listbox");
    list.setAttribute(
      "aria-label",
      field.getAttribute("aria-label") || field.title,
    );
    const brands = items.some(([key]) => Object.hasOwn(brandFiles, key));
    items.forEach(([key, name], index) => {
      const row = el("div");
      row.id = "picker-item-" + index;
      row.setAttribute("role", "option");
      row.setAttribute("aria-selected", String(selected === index));
      if (brands)
        row.append(
          icon(
            Object.hasOwn(brandFiles, key)
              ? key
              : key === "folder"
                ? "folder"
                : "agents",
          ),
        );
      row.append(el("span", "", name), icon("check"));
      row.onpointermove = () => {
        if (active !== index) highlight(index, false);
      };
      row.onclick = () => commit(index);
      list.append(row);
    });
    list.onmousedown = (e) => e.preventDefault();
    // Inside a modal, siblings of the dialog are inert. Escape scroll clipping
    // by placing the popup directly under the dialog, outside its scroll body.
    (field.closest("dialog") || document.body).append(list);
    field.setAttribute("aria-controls", list.id);
    field.setAttribute("aria-expanded", "true");
    place();
    highlight(selected);
    document.addEventListener("pointerdown", outside, true);
    document.addEventListener("scroll", scrolled, true);
    window.addEventListener("resize", close);
    window.addEventListener("blur", close);
    observer.observe(document.body, {
      childList: true,
      subtree: true,
      attributeFilter: ["open", "hidden", "disabled", "inert"],
    });
  }
  // WebKit can blur an already focused button before a second click.
  field.onmousedown = (e) => {
    if (e.button === 0) e.preventDefault();
  };
  field.onclick = () => (list ? close() : open());
  field.onblur = close;
  field.onkeydown = (e) => {
    if (e.isComposing || e.ctrlKey || e.metaKey || e.altKey) return;
    const key = e.key;
    if (key === "Tab") return close();
    if (key === "Escape" && !list) return;
    if (
      key.length !== 1 &&
      !["ArrowDown", "ArrowUp", "Home", "End", "Enter", "Escape"].includes(key)
    )
      return;
    e.preventDefault();
    e.stopPropagation();
    if (key === "Escape") return close();
    if (key === "Enter" || key === " ") {
      if (!e.repeat) list ? commit(active) : open();
      return;
    }
    const wasOpen = !!list;
    open();
    if (key === "Home") return highlight(0);
    if (key === "End") return highlight(items.length - 1);
    if (key === "ArrowDown" || key === "ArrowUp") {
      if (wasOpen)
        highlight(
          (active + (key === "ArrowDown" ? 1 : -1) + items.length) %
            items.length,
        );
      return;
    }
    const now = Date.now(),
      char = key.toLocaleLowerCase();
    prefix = now - lastKey < 700 && prefix !== char ? prefix + char : char;
    lastKey = now;
    for (let i = 0; i < items.length; i++) {
      const index = (active + i + (prefix.length === 1 ? 1 : 0)) % items.length;
      if (items[index][1].toLocaleLowerCase().startsWith(prefix))
        return highlight(index);
    }
  };
  return field;
}
