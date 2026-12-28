"use strict";

// Only the renderer has a window. Selection, range endpoints and pending
// receipts always refer to keys in the complete filtered list.
const batchList = (() => {
  const overscan = 10;
  let list, track, height;
  let rows = [],
    pending = new Map();
  const mounted = new Map();

  function markPending(line, key) {
    line.querySelector(".pending-label")?.remove();
    const agents = pending.get(key);
    if (!agents) return;
    const label = el("span", "pending-label", txt("待处理", "Pending"));
    label.title = agents.join(" · ");
    label.setAttribute("aria-label", label.textContent + " · " + label.title);
    line.querySelector(".session-title").prepend(label);
  }

  function setPending(targets) {
    pending = targets;
    for (const [i, line] of mounted) markPending(line, rows[i].key);
  }

  function draw() {
    if (!list.clientHeight) return;
    const start = Math.max(0, Math.floor(list.scrollTop / height) - overscan);
    const end = Math.min(
      rows.length,
      Math.ceil((list.scrollTop + list.clientHeight) / height) + overscan,
    );
    // A wheel scroll must not send keyboard focus back to the document.
    for (const [i, line] of mounted) {
      if ((i < start || i >= end) && !line.contains(document.activeElement)) {
        mounted.delete(i);
        line.remove();
      }
    }
    let next = track.firstElementChild;
    for (let i = start; i < end; i++) {
      while (next && Number(next.dataset.index) < i) next = next.nextElementSibling;
      if (mounted.has(i)) continue;
      const row = rows[i];
      const line = batchEntry(row);
      line.dataset.index = i;
      line.style.top = i * height + "px";
      line.setAttribute("role", "listitem");
      line.setAttribute("aria-posinset", i + 1);
      line.setAttribute("aria-setsize", rows.length);
      line.querySelector("input").checked = checkedKeys.has(row.key);
      markPending(line, row.key);
      track.insertBefore(line, next);
      mounted.set(i, line);
    }
  }

  function position() {
    const first = Math.floor(list.scrollTop / height);
    return { first, key: rows[first]?.key, offset: list.scrollTop % height };
  }

  function render(items, saved) {
    let top = 0;
    // If a rescan inserted newer chats, keep the same session in view.
    if (saved?.key) {
      const index = items.findIndex((r) => r.key === saved.key);
      top = (index < 0 ? saved.first : index) * height + saved.offset;
    }
    rows = items;
    mounted.clear();
    track.replaceChildren();
    track.style.height = rows.length * height + "px";
    list.scrollTop = top;
    draw();
  }

  function reveal(index, control) {
    if (index < 0 || index >= rows.length) return;
    const top = index * height;
    if (top < list.scrollTop) list.scrollTop = top;
    else if (top + height > list.scrollTop + list.clientHeight)
      list.scrollTop = top + height - list.clientHeight;
    draw();
    if (control) mounted.get(index)?.querySelector(control).focus({ preventScroll: true });
  }

  function navigate(event) {
    if (event.defaultPrevented || event.altKey || event.metaKey || event.ctrlKey) return;
    const line = event.target.closest(".session-entry");
    if (!line) return;
    const index = Number(line.dataset.index);
    const page = Math.max(1, Math.floor(list.clientHeight / height));
    const input = event.target.matches("input");
    let control = input ? "input" : "button";
    if (input && event.shiftKey && event.key === " ") {
      event.preventDefault();
      if (event.repeat) return;
      event.target.checked = !event.target.checked;
      batchFilters.change(event.target, true);
      return;
    }
    let destination;
    switch (event.key) {
      case "Home":
        destination = 0;
        break;
      case "End":
        destination = rows.length - 1;
        break;
      case "ArrowUp":
        destination = index - 1;
        break;
      case "ArrowDown":
        destination = index + 1;
        break;
      case "PageUp":
        destination = Math.max(0, index - page);
        break;
      case "PageDown":
        destination = Math.min(rows.length - 1, index + page);
        break;
      case "Tab":
        // If the focused row scrolled out, its neighbour may not be mounted.
        if (event.shiftKey !== input) return;
        destination = index + (input ? -1 : 1);
        control = input ? "button" : "input";
        break;
      default:
        return;
    }
    if (destination < 0 || destination >= rows.length) return;
    event.preventDefault();
    reveal(destination, control);
  }

  function init() {
    list = $("project-items");
    track = $("project-track");
    height = parseFloat(getComputedStyle(track).getPropertyValue("--entry-height"));
    list.addEventListener("scroll", draw, { passive: true });
    new ResizeObserver(draw).observe(list);
    list.addEventListener("keydown", navigate);
  }

  return { init, render, reveal, setPending, position };
})();
