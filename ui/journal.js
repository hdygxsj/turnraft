"use strict";

// Only the main window writes the ledger. A displaced or hidden companion
// cannot collect for the newly selected pet with a late completion.
window.scoutPet = (id) => {
  if (!preferences.pet || installedPet() !== id || petPlacement() === "menu") return;
  const result = PetCare.scout(ledger(), id);
  if (!result.find) return;
  try {
    writeLedger(result.book);
  } catch {
    feedback(t("localError"));
  }
};

const trailLabels = {
  beach: ["沙滩", "Beach", "去寻宝", "Explore"],
  garden: ["花园", "Garden", "陪玩", "Play"],
  pier: ["港口", "Harbor", "去活动", "Activities"],
};
const findName = (key) => txt(...findLabels[key]);
const journalTitle = () => txt("寻宝手册", "Field journal");
function findArt(key) {
  const art = el("i", "find-art");
  art.dataset.find = key;
  art.setAttribute("aria-hidden", "true");
  return art;
}
function refreshFinds(stage, book, id) {
  const trigger = stage.querySelector(".journal-launch");
  if (!trigger) return;
  const album = PetCare.journal(book, id);
  trigger.dataset.unread = String(album.unread);
  trigger.setAttribute(
    "aria-label",
    journalTitle() + (album.unread ? txt("，有新收藏", ", new finds") : ""),
  );
  const pin = stage.querySelector(".pet-character .find-art");
  pin.dataset.find = album.pinned;
  pin.hidden = !album.pinned;
  const last = album.recent.find((e) => e.find);
  const stamp = last ? last.at + last.find : "";
  if (
    last &&
    trigger.dataset.last !== undefined &&
    stamp !== trigger.dataset.last &&
    last.at >= Date.now() - 2000
  ) {
    const found = el("span", "find-pop", findName(last.oddity || last.find));
    found.prepend(findArt(last.oddity || last.find));
    found.setAttribute("role", "status");
    stage.querySelector(".find-pop")?.remove();
    stage.append(found);
    setTimeout(() => found.remove(), 2800);
  }
  trigger.dataset.last = stamp;
}
function journalButton(item, stage) {
  const trigger = action(journalTitle(), "journal-launch", () => openJournal(item, stage));
  trigger.setAttribute("aria-haspopup", "dialog");
  trigger.prepend(icon("compass"));
  stage.querySelector(".pet-character").append(findArt(""));
  return trigger;
}

function journalEntryLabel(event, book) {
  switch (event.kind) {
    case "scout":
      return txt("在沙滩寻宝", "Explored the beach");
    case "routine": {
      const name = routineNames[event.key];
      const label = name
        ? txt(...name)
        : PetCare.routine(book, event.key)?.name || txt("扩展活动", "Custom activity");
      return txt("完成了", "Finished ") + label;
    }
    case "record":
      return (
        txt("接星星新纪录", "New star record") +
        " · " +
        (event.mode === "timed" ? txt("挑战", "Timed") : txt("悠闲", "Untimed")) +
        " " +
        event.score +
        "/" +
        PetCare.starCount
      );
    case "play":
      return event.game ? txt(...Pastimes.games[event.game]) : txt("陪玩", "Play");
    default:
      return txt(...careItems[event.kind]);
  }
}
function journalHistory(history, book, album, takeOut, busy) {
  const before = history.scrollTop;
  history.replaceChildren();
  if (!album.recent.length) {
    const empty = el(
      "div",
      "journal-empty",
      txt("陪它玩一次，记下第一件小事。", "Play together to make your first entry."),
    );
    empty.prepend(findArt("boat"));
    history.append(empty);
    return;
  }
  let day, lines;
  for (const e of album.recent) {
    const date = new Date(e.at),
      key = PetCare.day(e.at);
    if (key !== day) {
      day = key;
      lines = el("ol");
      history.append(
        el(
          "h3",
          "",
          key === PetCare.day(Date.now())
            ? txt("今天", "Today")
            : date.toLocaleDateString(zh ? "zh-CN" : "en-US", {
                month: "short",
                day: "numeric",
                year: "numeric",
              }),
        ),
        lines,
      );
    }
    const line = el("li"),
      time = el(
        "time",
        "",
        date.toLocaleTimeString(zh ? "zh-CN" : "en-GB", {
          hour: "2-digit",
          minute: "2-digit",
          hour12: false,
        }),
      );
    time.dateTime = date.toISOString();
    const info = el("div");
    info.append(el("strong", "", journalEntryLabel(e, book)));
    const notes = [];
    if (e.find)
      notes.push(
        txt("找到", "Found ") +
          [e.find, e.oddity].filter(Boolean).map(findName).join(txt("和", " & ")),
      );
    if (e.cost) notes.push(txt("积分 −", "Points −") + e.cost);
    if (e.pay) notes.push(txt("积分 +", "Points +") + e.pay);
    if (e.earnedXP) notes.push("+" + e.earnedXP + " XP");
    if (e.stamped) notes.push(txt("心愿章 +1", "Stamp +1"));
    if (e.levelUp) notes.push("Lv. " + e.levelUp);
    if (notes.length) info.append(el("span", "", notes.join(" · ")));
    line.append(
      time,
      e.find
        ? findArt(e.oddity || e.find)
        : icon(e.kind === "routine" ? "school" : e.kind === "record" ? "compass" : e.kind),
      info,
    );
    if (e.find) {
      const toy = e.oddity || e.find;
      const take = action(txt("拿出来玩", "Play"), "trail-go journal-replay", () => takeOut(toy));
      take.disabled = busy;
      take.title = busy
        ? txt("先领取或取消当前活动", "Collect or cancel the current activity first")
        : findName(toy);
      take.setAttribute("aria-label", take.textContent + " · " + findName(toy));
      line.append(take);
    }
    lines.append(line);
  }
  history.scrollTop = before;
}

function openJournal(item, stage) {
  const id = item.id,
    dialog = el("dialog", "pet-journal");
  const close = action("", "journal-close", () => dialog.close());
  close.setAttribute("aria-label", t("close"));
  close.append(icon("dismissImage"));
  const hero = el("header", "journal-hero"),
    tally = el("span", "journal-total");
  const title = el("h2", "", journalTitle());
  dialog.setAttribute("aria-label", item.name + " · " + journalTitle());
  hero.append(el("strong", "", item.name), title, tally, close);
  const nav = el("div", "journal-nav"),
    shelf = el("div", "journal-shelf"),
    history = el("section", "journal-log");
  history.tabIndex = 0;
  history.setAttribute("aria-label", txt("成长记录", "Activity log"));
  const collection = choice(txt("收藏", "Collection"), false, () => switchTab(false, false));
  const unusual = choice(txt("奇物", "Oddities"), true, () => switchTab(false, true));
  unusual.classList.add("journal-oddities");
  const diary = choice(txt("成长记录", "Activity log"), false, () => switchTab(true));
  const hint = el("small");
  nav.append(unusual, collection, diary, hint);
  const detail = el("footer", "journal-detail"),
    selection = el("div", "journal-caption");
  const alert = el("div", "problem");
  alert.setAttribute("role", "alert");
  const selectedName = el("strong"),
    desc = el("span"),
    image = findArt("");
  selection.append(selectedName, desc);
  const pin = action("", "secondary journal-pin", () => {
    const book = ledger(),
      album = PetCare.journal(book, id);
    if (!album.items[selected]) return;
    save(PetCare.setPinned(book, id, album.pinned === selected ? "" : selected));
  });
  selection.setAttribute("aria-live", "polite");
  const use = action(txt("拿出来玩", "Play"), "primary journal-use", () => takeOut(selected));
  function takeOut(key) {
    const book = ledger();
    if (!PetCare.ownsFind(book, id, key) || book.routines?.[id]?.task) return draw();
    dialog.close();
    stage.scrollIntoView({ block: "nearest" });
    stage.dispatchEvent(new CustomEvent("take-out", { detail: key }));
  }
  detail.append(image, selection, pin, use);
  dialog.append(hero, nav, shelf, detail, history, alert);
  let selected,
    log = false,
    special = true,
    lastViewed;
  const cells = new Map(),
    actions = new Map();
  function save(next) {
    try {
      writeLedger(next);
      alert.textContent = "";
    } catch {
      alert.textContent = t("localError");
    }
  }
  function explore(trail) {
    const book = ledger();
    if (PetCare.journal(book, id).today[trail]) return;
    if (trail === "beach") {
      const result = PetCare.scout(book, id);
      if (!result.find) return;
      selected = special ? PetCare.oddityFor(result.find) : result.find;
      save(result.book);
      const tile = cells.get(selected);
      tile.focus({ preventScroll: true });
      if (
        !tile.classList.contains("missing") &&
        !matchMedia("(prefers-reduced-motion: reduce)").matches
      )
        tile
          .querySelector("i")
          .animate(
            [
              { transform: "scale(.5) rotate(-20deg)" },
              { transform: "scale(1.15) rotate(8deg)" },
              { transform: "none" },
            ],
            { duration: 500, easing: "ease-out" },
          );
      return;
    }
    dialog.close();
    if (trail === "garden") {
      document.querySelector('[data-routine="care"]').click();
      const game = PetCare.wishes(book, id).favorite;
      const b = document.querySelector('[data-game="' + game + '"]');
      b.click();
      b.focus({ preventScroll: true });
      return;
    }
    const life = PetCare.routineStatus(book, id);
    if (!life.task)
      document
        .querySelector(life.energy < 15 ? '[data-routine="rest"]' : '[data-routine="study"]')
        .click();
    const target = document.querySelector(life.task ? ".routine-task" : ".routine-body");
    target.scrollIntoView({ block: "nearest" });
    target.querySelector("button:enabled")?.focus({ preventScroll: true });
  }
  for (const [trail, keys] of Object.entries(PetCare.trails)) {
    const row = el("section", "journal-trail"),
      intro = el("div", "journal-origin");
    const label = txt(...trailLabels[trail]);
    row.setAttribute("aria-label", label);
    const go = action("", "trail-go", () => explore(trail));
    go.dataset.trail = trail;
    intro.append(el("strong", "", label), go);
    row.append(intro);
    actions.set(trail, go);
    for (const key of [...keys, ...keys.map(PetCare.oddityFor)]) {
      const cell = choice("", false, () => {
        selected = key;
        draw();
      });
      cell.classList.add("find-cell");
      cell.dataset.key = key;
      cell.append(findArt(key), el("span", "", findName(key)), icon("pin"));
      row.append(cell);
      cells.set(key, cell);
    }
    shelf.append(row);
  }
  function switchTab(openLog, odd = special) {
    if (special !== odd) selected = undefined;
    special = odd;
    log = openLog;
    history.hidden = !log;
    shelf.hidden = detail.hidden = log;
    collection.setAttribute("aria-pressed", String(!log && !special));
    unusual.setAttribute("aria-pressed", String(!log && special));
    diary.setAttribute("aria-pressed", String(log));
    hint.textContent = log
      ? txt("最近 40 条", "Last 40 entries")
      : txt("每天各一组", "One pair per place daily");
    draw();
  }
  function draw() {
    const book = ledger(),
      album = PetCare.journal(book, id);
    const n = Object.keys(album.items).length;
    tally.textContent = txt("已收集 ", "Collected ") + n + " / 18";
    if (log) {
      journalHistory(history, book, album, takeOut, !!book.routines?.[id]?.task);
      return;
    }
    lastViewed = album.recent.find((e) => e.find)?.at;
    const busy = !!book.routines?.[id]?.task;
    for (const [trail, go] of actions) {
      const done = album.today[trail],
        locked = busy && trail === "beach";
      go.disabled = !!done || locked;
      go.textContent = done
        ? txt("已找到", "Found")
        : locked
          ? txt("活动中", "Busy")
          : busy && trail === "pier"
            ? txt("查看活动", "View task")
            : txt(...trailLabels[trail].slice(2));
      if (done) go.prepend(icon("check"));
    }
    const last = album.recent.find((e) => (special ? e.oddity : e.find));
    selected ??=
      (PetCare.isSpecial(album.pinned) === special && album.pinned) ||
      (special ? last?.oddity : last?.find) ||
      (special ? "nuke" : "shell");
    for (const [key, cell] of cells) {
      cell.hidden = PetCare.isSpecial(key) !== special;
      const found = album.items[key];
      cell.setAttribute("aria-pressed", String(selected === key));
      cell.setAttribute(
        "aria-label",
        findName(key) +
          (found ? txt("，已找到", ", found") : txt("，未找到", ", missing")) +
          (album.pinned === key ? txt("，展示中", ", on display") : ""),
      );
      cell.classList.toggle("missing", !found);
      cell.classList.toggle("displayed", album.pinned === key);
    }
    image.dataset.find = selected;
    selectedName.textContent = findName(selected);
    const found = album.items[selected],
      pinned = album.pinned === selected;
    detail.classList.toggle("missing", !found);
    pin.hidden = use.hidden = !found;
    use.disabled = busy;
    use.title = busy
      ? txt("先领取或取消当前活动", "Collect or cancel the current activity first")
      : findName(selected);
    use.textContent = busy ? txt("活动中", "Busy") : txt("拿出来玩", "Play");
    pin.textContent = pinned ? txt("收起来", "Put away") : txt("摆在身旁", "Display");
    pin.prepend(icon("pin"));
    pin.setAttribute("aria-pressed", String(pinned));
    if (found)
      desc.textContent =
        txt("首次找到于 ", "First found ") +
        new Date(found.first).toLocaleDateString(zh ? "zh-CN" : "en-US") +
        " · " +
        txt("共 ", "× ") +
        found.count +
        txt(" 次", "");
    else {
      const trail = Object.keys(PetCare.trails).find((k) =>
        PetCare.trails[k].some((key) => key === selected || PetCare.oddityFor(key) === selected),
      );
      desc.textContent = album.today[trail]
        ? txt("今天已找过，明天再来。", "Come back tomorrow for another find.")
        : trail === "beach"
          ? busy
            ? txt("先领取或取消活动，再去沙滩。", "Collect or cancel the current activity first.")
            : txt(
                "桌宠自己玩耍时会带回来，也可以点「去寻宝」。",
                "Let your pet play on the desktop or choose Explore.",
              )
          : trail === "garden"
            ? txt("陪它玩一个游戏，就有机会找到。", "Play a game together for a garden find.")
            : txt("完成并领取一次活动奖励。", "Collect a completed activity reward.");
    }
  }
  const onCare = () => {
    const current = PetCare.journal(ledger(), id);
    if (current.recent[0]?.find && current.unread && current.recent[0].at !== lastViewed)
      selected = special ? current.recent[0].oddity : current.recent[0].find;
    draw();
  };
  const observer = new MutationObserver(() => {
    if (!stage.isConnected) dialog.close();
  });
  observer.observe(area(), { childList: true });
  dialog.addEventListener(
    "close",
    () => {
      observer.disconnect();
      window.removeEventListener("pet-care", onCare);
      clearInterval(timer);
      const book = ledger(),
        album = PetCare.journal(book, id);
      if (album.unread && album.recent.find((e) => e.find)?.at === lastViewed) {
        try {
          writeLedger(PetCare.setPinned(book, id, album.pinned));
        } catch {
          feedback(t("localError"));
        }
      }
      dialog.remove();
    },
    { once: true },
  );
  const timer = setInterval(() => {
    if (!log) draw();
  }, 60000);
  window.addEventListener("pet-care", onCare);
  switchTab(false);
  document.body.append(dialog);
  dialog.showModal();
}
