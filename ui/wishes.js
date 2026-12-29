"use strict";
const charmTitles = {
  star: ["星星糖", "Sugar star"],
  blossom: ["小花朵", "Blossom"],
  moon: ["晚安月", "Sleepy moon"],
};
function wishReward(result) {
  if (result.unlock) return txt(" · 解锁", " · Unlocked ") + txt(...charmTitles[result.unlock]);
  return result.stamped ? txt(" · 心愿章 +1", " · Stamp +1") : "";
}
function wishPanel(id, box, stage) {
  const root = el("section", "wish-panel"),
    line = el("div", "wish-line"),
    steps = el("div", "wish-steps");
  const details = el("div", "wish-album");
  details.hidden = true;
  details.id = "wish-album";
  const toggle = action("", "wish-toggle", () => {
    details.hidden = !details.hidden;
    toggle.setAttribute("aria-expanded", String(!details.hidden));
    if (!details.hidden) details.scrollIntoView({ block: "nearest" });
  });
  toggle.setAttribute("aria-controls", details.id);
  toggle.setAttribute("aria-expanded", "false");
  const count = el("strong");
  toggle.append(icon("coin"), count, icon("chevron"));
  const heading = el("strong", "");
  line.append(heading, steps, toggle);
  const calendar = el("div", "wish-calendar"),
    rack = el("div", "wish-charms");
  const tip = el(
    "p",
    "",
    txt(
      "每天集一枚章，不用连续打卡。点挂饰佩戴，再点取下。",
      "One stamp per day, no streak required. Select a charm to wear or remove it.",
    ),
  );
  details.append(calendar, rack, tip);
  root.append(line, details);
  for (const [key, limit] of Object.entries(PetCare.charms)) {
    const b = action("", "wish-charm", () => {
      const book = ledger(),
        current = PetCare.wishes(book, id);
      writeLedger(PetCare.decorate(book, id, current.charm === key ? "" : key));
    });
    b.dataset.itemCharm = key;
    b.append(
      el("i"),
      el("span", "", txt(...charmTitles[key])),
      el("small", "", limit + txt(" 枚", " stamps")),
    );
    rack.append(b);
  }
  function draw(book, now) {
    const wish = PetCare.wishes(book, id, now);
    const life = PetCare.routineStatus(book, id, now);
    const completed = wish.dates.includes(wish.date);
    stage.querySelector(".pet-character").setAttribute("data-charm", wish.charm);
    count.textContent = txt("集章 ", "Stamps ") + wish.stamps;
    heading.textContent = completed
      ? txt("心愿达成", "Wish fulfilled")
      : txt("今日心愿", "Daily wish");
    const game = wish.favorite;
    const played = PetCare.status(book, id, now).games;
    const second = PetCare.activities(book, id, now).find((k) => k !== game && !played.includes(k));
    const goals = [
      [
        txt(...Pastimes.games[game]),
        wish.played,
        () => box.querySelector('[data-game="' + game + '"]').click(),
      ],
      [
        txt("喂食、洗澡或玩两种游戏", "Feed, bathe or play two games"),
        wish.variety,
        () => box.querySelector('[data-game="' + second + '"]').click(),
      ],
      [
        txt("领取活动奖励", "Collect a reward"),
        wish.routine,
        () => {
          const tab = life.task ? null : life.energy < 15 ? "rest" : "study";
          if (tab) document.querySelector('[data-routine="' + tab + '"]').click();
          const target = document.querySelector(tab ? ".routine-body" : ".routine-task");
          target.scrollIntoView({ block: "nearest" });
          target.querySelector("button:enabled")?.focus({ preventScroll: true });
        },
      ],
    ];
    steps.replaceChildren();
    for (const [index, [name, done, go]] of goals.entries()) {
      const b = action(name, "wish-step", go);
      b.disabled = done;
      b.dataset.step = index;
      b.prepend(done ? icon("check") : el("span", "", String(index + 1)));
      b.title = done ? txt("已完成", "Done") : index === 1 ? txt(...Pastimes.games[second]) : name;
      b.setAttribute("aria-label", name + " · " + b.title);
      steps.append(b);
    }
    calendar.replaceChildren();
    const end = Date.parse(wish.date + "T00:00:00Z");
    for (let i = 6; i >= 0; i--) {
      const date = new Date(end - i * 86400000).toISOString().slice(0, 10);
      const marked = wish.dates.includes(date);
      const day = el("span", marked ? "marked" : "");
      day.append(
        marked ? icon("play") : el("i"),
        i === 0 ? txt("今天", "Today") : date.slice(5).replace("-", "/"),
      );
      day.title = date + (marked ? " ✓" : "");
      calendar.append(day);
    }
    for (const b of rack.children) {
      const key = b.dataset.itemCharm;
      b.disabled = wish.stamps < PetCare.charms[key];
      b.setAttribute("aria-pressed", String(wish.charm === key));
      b.lastChild.hidden = !b.disabled;
    }
  }
  return { root, draw };
}
