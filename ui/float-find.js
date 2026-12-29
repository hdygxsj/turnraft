"use strict";
// React to a new local discovery without interrupting an alert, an activity,
// a climb, or the position selected by the user. Never write from this view.
window.addEventListener("storage", (e) => {
  if (e.key !== PetCare.key || !e.newValue || document.hidden) return;
  const prefs = JSON.parse(localStorage.getItem("desk-options") || "{}");
  if (!prefs.pet || ["menu", "notch", "badge"].includes(prefs.petMode)) return;
  const id = prefs.petId || "cat";
  const next = PetCare.journal(JSON.parse(e.newValue), id);
  const prev = PetCare.journal(JSON.parse(e.oldValue || "{}"), id);
  const found = Object.keys(next.items).find(
    (k) => next.items[k].count > (prev.items[k]?.count || 0),
  );
  if (!found) return;
  document.querySelector(".floating-find")?.remove();
  const art = document.createElement("i");
  art.className = "find-art floating-find";
  art.dataset.find = found;
  art.setAttribute("aria-hidden", "true");
  document.body.append(art);
  setTimeout(() => art.remove(), 2600);
});
