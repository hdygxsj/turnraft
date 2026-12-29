"use strict";
const ledger = PetCare.read;
const careItems = {
  snack: ["小鱼干", "Fish", "饱腹 +18", "Food +18", "好吃！", "Yum!"],
  meal: ["饭团", "Rice ball", "饱腹 +60", "Food +60", "吃饱啦！", "Delicious!"],
  wash: [
    "洗澡",
    "Bath",
    "清洁 +50",
    "Clean +50",
    "香喷喷的！",
    "Squeaky clean!",
  ],
  play: ["陪玩", "Play", "心情 +15", "Mood +15", "再玩一会儿！", "Let's play!"],
};
const careErrors = {
  food: ["已经吃饱啦", "Already full"],
  clean: ["已经很干净啦", "Already clean"],
  mood: ["心情满分！", "Already happy!"],
  points: ["积分不够啦", "Not enough points"],
};
function writeLedger(book) {
  localStorage.setItem(PetCare.key, JSON.stringify(book));
  window.dispatchEvent(new Event("pet-care"));
}
function collectPoints(rows) {
  const book = ledger();
  const next = PetCare.credit(book, rows);
  if (next !== book) writeLedger(next);
}
function meetPet(id) {
  const book = ledger();
  if (!book.pets?.[id] || !localStorage.getItem(PetCare.key))
    writeLedger({
      ...book,
      pets: { ...book.pets, [id]: PetCare.status(book, id, Date.now()) },
    });
}
function treatPet(id, key, game) {
  const book = ledger(),
    now = Date.now();
  if (key === "play" && !game) {
    const games = PetCare.activities(book, id, now);
    const pet = PetCare.status(book, id, now);
    const pool =
      pet.games.length < PetCare.dailyGames
        ? games.filter((g) => !pet.games.includes(g))
        : games;
    game = pool[Math.floor(Math.random() * pool.length)];
  }
  const result = PetCare.use(book, id, key, now, game);
  if (result.book) writeLedger(result.book);
  const text = result.error
    ? txt(...careErrors[result.error])
    : txt(...careItems[key].slice(4));

  const state = result.error ? "reply" : game || key;
  const gain = result.earnedXP ? " +" + result.earnedXP + " XP" : "";
  const notice =
    (result.levelUp
      ? txt("升级啦！", "Level up! ") +
        "Lv. " +
        result.levelUp +
        txt(" · 属性点 +1", " · +1 point")
      : text + gain) + wishReward(result);
  if (preferences.pet && id === installedPet()) petNotice(notice, state);
  return {
    text: result.levelUp
      ? notice + gain
      : notice + (result.gain ? txt(" 亲密度 +1", " Bond +1") : ""),
    state,
  };
}
window.quickCare = (key) => {
  if (!preferences.pet || !Object.hasOwn(careItems, key)) return;
  try {
    const result = treatPet(installedPet(), key);
    const panel = document.querySelector(".pet-care");
    if (panel && petSelection === installedPet())
      panel.dispatchEvent(new CustomEvent("care-result", { detail: result }));
  } catch (e) {
    feedback(String(e));
  }
};
let earning;
function syncPoints() {
  if (!earning)
    earning = invoke("usage").finally(() => {
      earning = null;
    });
  return earning;
}
const traitLabels = {
  vitality: ["体质", "Vitality", "饱腹消耗", "Hunger rate", "−"],
  agility: ["灵巧", "Agility", "步行速度", "Walk speed", "+"],
  spirit: ["乐观", "Spirit", "心情消耗", "Mood decay", "−"],
};
function levelLine() {
  const level = el("strong"),
    xp = el("progress"),
    count = el("span");
  xp.setAttribute("aria-label", txt("升级经验", "Level progress"));
  const line = group(level, xp, count);
  line.classList.add("care-level");
  function update(growth) {
    level.textContent = "Lv. " + growth.level;
    xp.max = growth.next || 1;
    xp.value = growth.next ? growth.current : 1;
    count.textContent = growth.next
      ? growth.current + " / " + growth.next + " XP"
      : txt("已满级", "MAX");
  }
  return { line, update };
}
function petAttributes(id, petName) {
  const panel = el("section", "pet-attributes");
  panel.setAttribute("aria-label", txt("成长属性", "Attributes"));
  const level = levelLine();
  const available = el("strong", "care-spare");
  available.setAttribute("aria-live", "polite");
  const reset = action(txt("重置", "Reset"), "trait-reset", () => {
    const empty = Object.fromEntries(PetCare.traits.map((key) => [key, 0]));
    writeLedger(PetCare.allocate(ledger(), id, empty));
  });
  reset.title = txt(
    "免费收回全部属性点",
    "Refund all attribute points for free",
  );
  const heading = el("h2", "", petName);
  heading.title = petName;
  const header = group(heading, available, reset);
  header.classList.add("trait-head");
  const rows = el("div", "trait-rows");
  panel.append(header, level.line, rows);
  const controls = PetCare.traits.map((key) => {
    const labels = traitLabels[key];
    const title = txt(...labels);
    const name = el("strong", "", title);
    const desc = el("span");
    const segments = el("div", "trait-pips");
    segments.setAttribute("aria-hidden", "true");
    for (let i = 0; i < PetCare.traitCap; i++) segments.append(el("i"));
    const value = el("strong", "trait-value");
    function adjust(delta) {
      const step = action("", "trait-step", () => {
        const book = ledger();
        const now = Date.now();
        const { stats } = PetCare.status(book, id, now);
        writeLedger(
          PetCare.allocate(
            book,
            id,
            { ...stats, [key]: stats[key] + delta },
            now,
          ),
        );
      });
      step.append(icon(delta > 0 ? "add" : "subtract"));
      step.title =
        (delta > 0 ? txt("增加 ", "Increase ") : txt("减少 ", "Decrease ")) +
        title;
      step.setAttribute("aria-label", step.title);
      return step;
    }
    const minus = adjust(-1),
      plus = adjust(1);
    const steps = group(minus, value, plus);
    steps.classList.add("trait-steps");
    const line = group(icon(key), group(name, desc), segments, steps);
    line.classList.add("trait-row");
    line.dataset.trait = key;
    rows.append(line);
    return { key, labels, desc, minus, plus, value, segments };
  });
  function update(pet, growth) {
    reset.disabled = growth.available === growth.level - 1;
    available.classList.toggle("pending", growth.available > 0);
    level.update(growth);
    available.textContent =
      txt("可用属性点 ", "Available points ") + growth.available;
    for (const {
      key,
      labels,
      desc,
      minus,
      plus,
      value,
      segments,
    } of controls) {
      const n = pet.stats[key];
      value.textContent = n;
      desc.textContent =
        txt(...labels.slice(2, 4)) +
        " " +
        labels[4] +
        (n || 1) * PetCare.percentPerPoint +
        "%" +
        (n ? "" : txt(" / 点", " / pt"));
      Array.from(segments.children).forEach((part, i) =>
        part.classList.toggle("filled", i < n),
      );
      minus.disabled = n === 0;
      plus.disabled = n >= PetCare.traitCap || !growth.available;
    }
  }
  return { panel, update };
}
function carePanel(item, play, stage) {
  const { id } = item;
  meetPet(id);
  const box = el("section", "pet-care");
  const wishes = wishPanel(id, box, stage);
  const attributes = petAttributes(id, item.name);
  const balance = el("strong", "care-balance");
  const points = el("span", "care-rate");
  const message = el("span", "care-receipt");
  message.setAttribute("role", "status");
  const refresh = button("", async () => {
    await syncPoints();
    draw();
  });
  refresh.title = txt("刷新 Token 用量", "Refresh token usage");
  refresh.setAttribute("aria-label", refresh.title);
  refresh.append(icon("refresh"));
  const top = group(icon("coin"), balance, points, refresh);
  top.classList.add("care-top");
  const gauges = el("div", "care-gauges");
  const meters = Object.entries({
    food: ["饱腹", "Food"],
    clean: ["清洁", "Clean"],
    mood: ["心情", "Mood"],
  }).map(([key, label]) => {
    const line = el("div", "care-meter");
    const value = el("strong");
    const meter = el("progress", key);
    meter.max = 100;
    meter.setAttribute("aria-label", txt(...label));
    line.dataset.need = key;
    line.append(icon(key), el("span", "", txt(...label)), value, meter);
    gauges.append(line);
    return { meter, value, key };
  });
  const actions = el("div", "care-actions");
  const bond = el("strong", "care-balance");
  const daily = el("span", "care-rate");
  const games = el("div", "care-games");
  const toyHeading = group(icon("play"), bond, daily);
  toyHeading.classList.add("care-top");
  const rules = el("div", "care-rules");
  rules.hidden = true;
  rules.id = "care-rules";
  const info = action(
    txt("养成规则", "Care guide"),
    "secondary care-info",
    () => {
      rules.hidden = !rules.hidden;
      info.setAttribute("aria-expanded", String(!rules.hidden));
    },
  );
  info.setAttribute("aria-expanded", "false");
  info.setAttribute("aria-controls", rules.id);
  rules.append(
    el(
      "p",
      "",
      txt(
        "每天首次喂食、洗澡、陪玩各得 10 XP。当天手动陪玩的前 3 种不同游戏各得 5 XP。学习、工作和旅行每天合计另得最多 24 XP。每升一级获得 1 个属性点，最高 16 级。每点加成 6%，调整后自动保存，可免费重分。",
        "Earn 10 XP each for the first feed, bath and play of the day, plus 5 XP for each of the first three different games you start. Study, work and trips share another 24 XP per day. Earn one point per level up to Lv. 16. Each point adds 6%. Changes save instantly and can be reassigned for free.",
      ),
    ),
    el(
      "p",
      "",
      txt(
        "按本地日期统计当天用量。每到一档自动加 1 分，Token 每天最多 8 分，工作另计，每天所有角色合计最多 3 分。余额最多 16 分。满额时已跨过的档位不补发。",
        "Each daily usage tier adds one point. Earn up to 8 from tokens and 3 from jobs across all pets per local day. Hold up to 16. Tiers passed at capacity expire.",
      ),
    ),
    el(
      "p",
      "desk-code",
      PetCare.tiers.map((n) => n.toLocaleString()).join("  ·  ") + " tokens",
    ),
    el(
      "p",
      "",
      txt(
        "新用户有 4 分。旧版最多带入 4 分，原账本单独保留。余额不足且饱腹或清洁低于 20 时，小鱼干或洗澡可免费应急。",
        "New wallets get 4 points. Up to 4 carry over from the previous wallet, kept separately. Emergency fish or baths are free below 20 if you cannot afford them.",
      ),
    ),
    el(
      "p",
      "",
      txt(
        "每天首次喂食、清洁和陪玩各加 1 点亲密度。3 点解锁纸飞机，9 点解锁烟花。积分玩具买一次，全体角色都能玩。自由散步和原地玩耍都不会自动消费。",
        "The first feed, bath and play each day give one bond each. Unlock a plane at 3 and fireworks at 9. Toy purchases are permanent and shared. Autonomous play never spends points.",
      ),
    ),
  );
  top.append(info);
  let reset;
  function interact(key, game) {
    showResult(treatPet(id, key, game));
  }
  box.addEventListener("care-result", (event) => showResult(event.detail));
  function showResult(result) {
    message.textContent = result.text;
    play(result.state, ["reply", "success"].includes(result.state) ? 2300 : undefined);
    clearTimeout(reset);
    reset = setTimeout(
      () => {
        if (!box.isConnected) return;
        message.textContent = "";
      },
      ["reply", "success"].includes(result.state) ? 2300 : Pastimes.duration(result.state),
    );
  }
  for (const [key, labels] of Object.entries(careItems)) {
    const b = button("", () => interact(key));
    b.dataset.item = key;
    b.title = txt(...labels.slice(2, 4));
    const art = el("i", "item-art");
    art.setAttribute("aria-hidden", "true");
    b.append(art, el("span", "", txt(...labels)), el("small"));
    actions.append(b);
  }
  for (const [name, labels] of Object.entries(Pastimes.games)) {
    const b = button("", () => {
      const book = ledger();
      if (!PetCare.activities(book, id).includes(name)) {
        if (!PetCare.toys[name]) return;
        const purchase = PetCare.buy(book, name);
        if (purchase.error) {
          showResult({
            state: "reply",
            text: txt(...careErrors[purchase.error]),
          });
          return;
        }
        writeLedger(purchase.book);
      }
      interact("play", name);
    });
    b.dataset.game = name;
    const art = el("i", "toy-art");
    art.setAttribute("aria-hidden", "true");
    b.append(art, el("span", "", txt(...labels)), el("small"));
    games.append(b);
  }
  function draw() {
    const book = ledger(),
      pet = PetCare.status(book, id, Date.now());
    const growth = PetCare.progress(pet);
    attributes.update(pet, growth);
    wishes.draw(book, Date.now());
    refreshFinds(stage, book, id);
    balance.textContent =
      txt("积分 ", "Points ") + PetCare.balance(book).toLocaleString();
    const today = book.day === PetCare.day(Date.now());
    const earned = today ? book.earned : 0;
    const next = PetCare.tiers[today ? book.reached : 0];
    const left = next - (today ? book.tokens : 0);
    balance.textContent += " / " + PetCare.cap;
    const goal =
      book.points === PetCare.cap
        ? txt("余额已满", "Wallet full")
        : !next
          ? txt("今日已达上限", "Daily tiers complete")
          : txt("距下一分 ", "Next point in ") +
            left.toLocaleString() +
            " tokens";
    points.textContent =
      txt("今日 +", "Today +") +
      earned +
      " / " +
      PetCare.tiers.length +
      " · " +
      goal;
    bond.textContent = txt("亲密度 ", "Bond ") + pet.bond;
    daily.textContent =
      txt("今日照顾 ", "Daily care ") +
      pet.done.length +
      " / 3 · " +
      txt("今日游戏 ", "Daily games ") +
      pet.games.length +
      " / " +
      PetCare.dailyGames;
    for (const b of actions.children) {
      const key = b.dataset.item;
      const cost = PetCare.price(book, pet, key);
      b.lastChild.textContent = cost ? "−" + cost : txt("免费", "Free");
    }
    const pool = PetCare.activities(book, id);
    for (const b of games.children) {
      const name = b.dataset.game;
      const owned = pool.includes(name);
      const cost = PetCare.toys[name];
      b.disabled = !owned && !cost;
      b.lastChild.textContent = owned
        ? ""
        : cost
          ? txt("购入 −", "Buy −") + cost
          : txt("亲密度 ", "Bond ") + PetCare.milestones[name];
      const bonus =
        owned &&
        growth.next &&
        !pet.games.includes(name) &&
        pet.games.length < PetCare.dailyGames;
      b.title = b.textContent + (bonus ? " +" + PetCare.gameXP + " XP" : "");
    }
    for (const { meter, value, key } of meters) {
      meter.value = Math.round(pet[key]);
      value.textContent = meter.value;
    }
  }
  attributes.panel.querySelector(".care-level").after(gauges);
  box.append(wishes.root, top, rules, actions, toyHeading, games);
  draw();
  const redraw = () => {
    if (!box.isConnected) {
      clearInterval(timer);
      window.removeEventListener("pet-care", redraw);
    } else draw();
  };
  const timer = setInterval(redraw, 60000);
  window.addEventListener("pet-care", redraw);
  return { box, attributes: attributes.panel, message };
}
