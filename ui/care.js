"use strict";
// Only the main window writes. Keep the v1 ledger intact for rollback.
const PetCare = (() => {
  const key = "turnraft-care-v2";
  const cap = 16;
  const tiers = [
    100_000, 500_000, 2_000_000, 5_000_000, 15_000_000, 40_000_000, 100_000_000,
    200_000_000,
  ];
  const goods = {
    snack: { cost: 1, food: 18, mood: 4 },
    meal: { cost: 3, food: 60, mood: 8 },
    wash: { cost: 2, clean: 50, mood: 6 },
    play: { cost: 0, mood: 15 },
  };
  const toys = { bubbles: 6, stars: 10 };
  const milestones = { plane: 3, fireworks: 9 };
  const traits = ["vitality", "agility", "spirit"];
  const traitCap = 5,
    percentPerPoint = 6;
  const maxLevel = 1 + traits.length * traitCap;
  const dailyGames = 3,
    careXP = 10,
    gameXP = 5;
  const costFor = (level) => 30 + 10 * (level - 1);
  const xpCap = Array.from({ length: maxLevel - 1 }, (_, i) =>
    costFor(i + 1),
  ).reduce((a, b) => a + b, 0);
  function progress(pet) {
    let level = 1,
      current = pet.xp;
    while (level < maxLevel && current >= costFor(level)) {
      current -= costFor(level);
      level++;
    }
    return {
      level,
      current,
      next: level === maxLevel ? 0 : costFor(level),
      available: level - 1 - traits.reduce((n, k) => n + pet.stats[k], 0),
    };
  }
  function allocate(book, id, stats, now = Date.now()) {
    // Apply elapsed decay at the old rates before changing attributes.
    const pet = status(book, id, now);
    for (const k of traits) {
      if (!Number.isInteger(stats[k]) || stats[k] < 0 || stats[k] > traitCap)
        throw Error("Invalid attribute");
      pet.stats[k] = stats[k];
    }
    if (progress(pet).available < 0) throw Error("Not enough attribute points");
    return { ...book, pets: { ...book.pets, [id]: pet } };
  }
  function migrate(old) {
    const prior = old
      ? 5 + Math.floor((old.high || 0) / 10000) - (old.spent || 0)
      : 4;
    return {
      points: Math.max(0, Math.min(4, prior)),
      pets: old?.pets || {},
      toys: [],
    };
  }
  function read() {
    const data = localStorage.getItem(key);
    return data
      ? JSON.parse(data)
      : migrate(JSON.parse(localStorage.getItem("turnraft-care-v1")));
  }
  function day(now) {
    const d = new Date(now);
    return [
      d.getFullYear(),
      String(d.getMonth() + 1).padStart(2, "0"),
      String(d.getDate()).padStart(2, "0"),
    ].join("-");
  }
  const balance = (book) => book.points;
  // The highest tier seen today is consumed even if the wallet was full.
  // A later spend, rescan or deleted session must not mint it again.
  function credit(book, rows, now = Date.now()) {
    const today = day(now);
    if (!Array.isArray(rows) || book.day > today) return book;
    let total = 0;
    for (const row of rows)
      if (row.day === today && Number.isSafeInteger(row.total) && row.total > 0)
        total += row.total;
    const same = book.day === today;
    if (same && book.tokens >= total) return book;
    const reached = tiers.filter((n) => n <= total).length;
    const add = Math.min(
      cap - book.points,
      reached - (same ? book.reached : 0),
    );
    return {
      ...book,
      day: today,
      tokens: total,
      reached,
      earned: (same ? book.earned : 0) + add,
      points: book.points + add,
    };
  }
  function status(book, id, now) {
    const p = book.pets[id] || { food: 65, clean: 72, mood: 80, at: now };
    const at = Math.max(now, p.at);
    const hours = (at - p.at) / 3600000;
    const today = day(at);
    const stats = Object.fromEntries(traits.map((k) => [k, p.stats?.[k] ?? 0]));
    const bond = p.bond || 0;
    return {
      at,
      day: today,
      food: Math.max(
        0,
        p.food - 4 * hours * (1 - (stats.vitality * percentPerPoint) / 100),
      ),
      clean: Math.max(0, p.clean - 2 * hours),
      mood: Math.max(
        0,
        p.mood - 3 * hours * (1 - (stats.spirit * percentPerPoint) / 100),
      ),
      bond,
      stats,
      xp: Math.min(xpCap, p.xp ?? bond * careXP),
      games: p.day === today ? p.games || [] : [],
      done: p.day === today ? p.done || [] : [],
    };
  }
  function price(book, pet, item) {
    const cost = goods[item].cost;
    const rescue =
      (item === "snack" && pet.food < 20) ||
      (item === "wash" && pet.clean < 20);
    return rescue && book.points < cost ? 0 : cost;
  }
  function use(book, id, item, now, game) {
    const pet = status(book, id, now);
    if (!Object.hasOwn(goods, item)) throw Error("Unknown pet action");
    if (game && (item !== "play" || !activities(book, id, now).includes(game)))
      throw Error("Unavailable pet activity");
    const product = goods[item];
    const target = product.food ? "food" : product.clean ? "clean" : "mood";
    if (target !== "mood" && Math.round(pet[target]) >= 100)
      return { error: target };
    // Never make it necessary to generate tokens just to care for a pet.
    const cost = price(book, pet, item);
    if (book.points < cost) return { error: "points" };
    for (const k of ["food", "clean", "mood"])
      pet[k] = Math.min(100, pet[k] + (product[k] || 0));
    const gain = !pet.done.includes(target);
    if (gain) {
      pet.done = [...pet.done, target];
      pet.bond++;
    }
    const before = progress(pet);
    let reward = gain ? careXP : 0;
    if (game && pet.games.length < dailyGames && !pet.games.includes(game)) {
      pet.games = [...pet.games, game];
      reward += gameXP;
    }
    const earnedXP = Math.min(reward, xpCap - pet.xp);
    pet.xp += earnedXP;
    const next = {
      ...book,
      points: book.points - cost,
      pets: { ...book.pets, [id]: pet },
    };
    const after = progress(pet);
    const wish = recordWish(next, id, pet, game, false);
    const levelUp = after.level > before.level ? after.level : null;
    const find = remember(
      next,
      id,
      pet.at,
      {
        kind: item,
        game,
        earnedXP,
        levelUp,
        cost,
        stamped: wish.stamped,
      },
      item === "play" ? "garden" : null,
    );
    return { earnedXP, levelUp, ...wish, book: next, gain, find };
  }
  function buy(book, toy) {
    if (!Object.hasOwn(toys, toy)) throw Error("Unknown toy");
    if (book.toys.includes(toy)) return { book };
    if (book.points < toys[toy]) return { error: "points" };
    return {
      book: {
        ...book,
        points: book.points - toys[toy],
        toys: [...book.toys, toy],
      },
    };
  }
  function activities(book, id, now = Date.now()) {
    const pet = status(book, id, now);
    return [
      "ball",
      "butterfly",
      "music",
      "book",
      "nap",
      ...book.toys,
      ...Object.keys(milestones).filter((k) => pet.bond >= milestones[k]),
    ];
  }
  // Times are wall-clock deadlines. Only a claim writes rewards, even after a restart.
  const routines = {
    chart: { kind: "study", seconds: 60, energy: 15, xp: 6, prop: "book" },
    nature: { kind: "study", seconds: 90, energy: 15, xp: 6, prop: "book" },
    rhythm: { kind: "study", seconds: 120, energy: 15, xp: 6, prop: "music" },
    dock: {
      kind: "job",
      seconds: 90,
      energy: 20,
      xp: 4,
      prop: "shift",
      pay: 1,
    },
    lighthouse: {
      kind: "job",
      seconds: 120,
      energy: 20,
      xp: 8,
      prop: "shift",
      pay: 1,
      course: "chart",
    },
    greenhouse: {
      kind: "job",
      seconds: 150,
      energy: 20,
      xp: 8,
      prop: "sprout",
      pay: 1,
      course: "nature",
    },
    concert: {
      kind: "job",
      seconds: 180,
      energy: 20,
      xp: 8,
      prop: "music",
      pay: 1,
      course: "rhythm",
    },
    cape: {
      kind: "trip",
      seconds: 120,
      energy: 10,
      xp: 4,
      prop: "plane",
      mood: 15,
      course: "chart",
    },
    grove: {
      kind: "trip",
      seconds: 120,
      energy: 10,
      xp: 4,
      prop: "butterfly",
      mood: 15,
      course: "nature",
    },
    festival: {
      kind: "trip",
      seconds: 120,
      energy: 10,
      xp: 4,
      prop: "fireworks",
      mood: 15,
      course: "rhythm",
    },
    snooze: { kind: "rest", seconds: 30, energy: -30, xp: 0, prop: "nap" },
    sleep: {
      kind: "rest",
      seconds: 90,
      energy: -80,
      xp: 0,
      prop: "nap",
      mood: 10,
    },
  };
  const dailyPay = 3,
    dailyXP = 24;
  function routineStatus(book, id, now = Date.now()) {
    const prev = book.routines?.[id] || {};
    const at = Math.max(now, prev.at ?? now);
    const today = day(at);
    const energy = Math.min(
      100,
      (prev.energy ?? 100) + (at - (prev.at ?? at)) / 720000,
    );
    const task = prev.task || null;
    return {
      at,
      day: today,
      energy,
      task,
      done: prev.done || {},
      xp: today === prev.day ? prev.xp : 0,
      paid: book.wages?.day >= today ? book.wages.amount : 0,
      ready: !!task && at >= task.end,
    };
  }
  // Packs are validated by the same Rust loader as the CLI. A stable namespace
  // keeps progress separate even when two packs use identical activity IDs.
  const packKey = (pack, action) => "pack:" + pack + ":" + action;
  function changePack(book, id, operation, pack) {
    const packs = book.packs || [];
    const old = packs.find((p) => p.id === id);
    if (
      Object.values(book.routines || {}).some((r) =>
        r.task?.key.startsWith(packKey(id, "")),
      )
    )
      return { error: "active" };
    let next;
    if (operation === "install") {
      if (pack.id !== id || pack.schema !== "turnraft/gameplay/v1")
        throw Error("Invalid gameplay pack");
      if (old && old.version >= pack.version) return { error: "version" };
      next = { ...pack, enabled: true };
    } else {
      if (!old) return { error: "missing" };
      if (operation === "toggle") next = { ...old, enabled: !old.enabled };
      else if (operation !== "remove") throw Error("Unknown pack operation");
    }
    const updated = packs.filter((p) => p.id !== id);
    if (next) updated.push(next);
    return { book: { ...book, packs: updated } };
  }
  function routine(book, key) {
    if (Object.hasOwn(routines, key)) return routines[key];
    const [p, id, name] = key.split(":");
    if (p !== "pack" || key !== packKey(id, name)) return;
    const pack = book.packs?.find((x) => x.enabled && x.id === id);
    const action = pack?.actions.find((x) => x.id === name);
    if (!action) return;
    return {
      ...action,
      pack: id,
      pay: action.kind === "job" ? 1 : 0,
      prerequisite: action.requires ? packKey(id, action.requires) : null,
    };
  }
  function occupation(book, id, now = Date.now()) {
    const task = book.routines?.[id]?.task;
    return task && task.end > now ? routine(book, task.key)?.prop : null;
  }
  function shiftRank(count) {
    return count >= 9 ? 2 : count >= 3 ? 1 : 0;
  }
  function routineCost(life, key, job = routines[key]) {
    return job.energy - (job.pay ? 5 * shiftRank(life.done[key] || 0) : 0);
  }
  function routineLock(book, life, key) {
    const job = routine(book, key);
    if (!job) return "missing";
    if (job.prerequisite && (life.done[job.prerequisite] || 0) < job.count)
      return "requires";
    if (
      job.course &&
      (life.done[job.course] || 0) < (job.kind === "trip" ? 3 : 1)
    )
      return "course";
    if (job.pay && (life.paid >= dailyPay || book.wages?.day > life.day))
      return "limit";
    if (job.pay && book.points >= cap) return "wallet";
    if (routineCost(life, key, job) > life.energy) return "tired";
    if (job.energy < 0 && life.energy >= 100) return "rested";
    return null;
  }
  function saveRoutine(book, id, { day, at, energy, task, done, xp }) {
    return {
      ...book,
      routines: { ...book.routines, [id]: { day, at, energy, task, done, xp } },
    };
  }
  function begin(book, id, key, now = Date.now()) {
    const job = routine(book, key);
    if (!job) throw Error("Unknown routine");
    const life = routineStatus(book, id, now);
    if (life.task) return { error: "busy" };
    const error = routineLock(book, life, key);
    if (error) return { error };
    life.task = {
      key,
      start: life.at,
      end: life.at + job.seconds * 1000,
    };
    return { book: saveRoutine(book, id, life) };
  }
  function finish(book, id, claim, now = Date.now()) {
    const life = routineStatus(book, id, now);
    if (!life.task) return { error: "idle" };
    if (!claim) {
      life.task = null;
      return { book: saveRoutine(book, id, life) };
    }
    if (!life.ready) return { error: "early" };
    const { key } = life.task;
    const job = routine(book, key);
    if (!job) return { error: "missing" };
    // Another pet may have collected the last wage. Keep this shift pending.
    if (job.pay) {
      const error = routineLock(book, life, key);
      if (error) return { error };
    }
    const pet = status(book, id, life.at);
    const before = progress(pet);
    const earnedXP = Math.min(job.xp, dailyXP - life.xp, xpCap - pet.xp);
    const count = (life.done[key] || 0) + 1;
    const mood = Math.min(100 - pet.mood, job.mood || 0);
    pet.mood += mood;
    pet.xp += earnedXP;
    life.xp += earnedXP;
    const energy = Math.min(100, life.energy - routineCost(life, key, job));
    life.done = { ...life.done, [key]: count };
    const change = energy - life.energy;
    life.energy = energy;
    life.task = null;
    const next = saveRoutine(book, id, life);
    next.pets = { ...book.pets, [id]: pet };
    if (job.pay) {
      next.points += job.pay;
      next.wages = { day: life.day, amount: life.paid + job.pay };
    }
    const level = progress(pet).level;
    const levelUp = level > before.level ? level : null;
    const wish = recordWish(next, id, pet, null, true);
    const find = remember(
      next,
      id,
      life.at,
      {
        kind: "routine",
        key,
        earnedXP,
        levelUp,
        pay: job.pay,
        stamped: wish.stamped,
      },
      "pier",
    );
    return {
      ...wish,
      find,
      book: next,
      count,
      earnedXP,
      mood,
      change,
      pay: job.pay || 0,
      levelUp,
    };
  }
  // A wish uses free games only, independent of the daily XP allowance.
  // Keep the actual dates for the past week and a lifetime total per pet.
  const charms = { star: 1, blossom: 3, moon: 7 };
  function wishes(book, id, now = Date.now()) {
    const pet = status(book, id, now);
    const saved = book.wishes?.[id] || {};
    const date = saved.date > pet.day ? saved.date : pet.day;
    const today = saved.date === date ? saved : {};
    const ordinal = Math.floor(Date.parse(date + "T00:00:00Z") / 86400000);
    const free = ["ball", "music", "butterfly", "book", "nap"];
    const offset = Array.from(id).reduce((sum, c) => sum + c.codePointAt(0), 0);
    const favorite = free[(ordinal + offset) % free.length];
    const stamps = saved.stamps || 0;
    return {
      date,
      favorite,
      stamps,
      charm: saved.charm ?? "",
      dates: saved.dates || [],
      played: !!today.played || pet.games.includes(favorite),
      variety:
        !!today.variety ||
        pet.done.includes("food") ||
        pet.done.includes("clean") ||
        pet.games.length >= 2,
      routine: !!today.routine,
    };
  }
  function recordWish(next, id, pet, game, routine) {
    const entry = wishes(next, id, pet.at);
    if (entry.date !== pet.day) return {};
    entry.played ||= game === entry.favorite;
    entry.routine ||= routine;
    const stamped =
      entry.played &&
      entry.variety &&
      entry.routine &&
      !entry.dates.includes(entry.date);
    let unlock;
    if (stamped) {
      entry.stamps++;
      entry.dates = [entry.date, ...entry.dates].slice(0, 7);
      unlock = Object.keys(charms).find((k) => charms[k] === entry.stamps);
      if (unlock) entry.charm = unlock;
    }
    next.wishes = { ...next.wishes, [id]: entry };
    return { stamped, unlock };
  }
  function decorate(book, id, charm, now = Date.now()) {
    const entry = wishes(book, id, now);
    if (
      charm !== "" &&
      (!Object.hasOwn(charms, charm) || charms[charm] > entry.stamps)
    )
      throw Error("Locked charm");
    return { ...book, wishes: { ...book.wishes, [id]: { ...entry, charm } } };
  }
  // Each pet keeps its own bounded history. This lives in the same ledger as
  // the care action, so a single storage write commits both or neither.
  const trails = {
    beach: ["shell", "crab", "starfish"],
    garden: ["daisy", "cone", "ladybug"],
    pier: ["bottle", "boat", "lighthouse"],
  };
  const oddities = [
    "nuke",
    "hole",
    "ufo",
    "duck",
    "ghost",
    "clock",
    "egg",
    "glove",
    "toast",
  ];
  const isSpecial = (key) => oddities.includes(key);
  const regular = Object.values(trails).flat();
  // Each route brings back a different column of the oddities sheet.
  function oddityFor(key) {
    const i = regular.indexOf(key);
    if (i >= 0) return oddities[(i % 3) * 3 + Math.floor(i / 3)];
  }
  function ownsFind(book, id, key) {
    return (
      (isSpecial(key) || regular.includes(key)) &&
      !!book.journals?.[id]?.items?.[key]
    );
  }
  const journalLimit = 40;
  function journal(book, id, now = Date.now()) {
    const saved = book.journals?.[id] || {};
    const date = day(now);
    return {
      items: saved.items || {},
      pinned: saved.pinned || "",
      recent: saved.recent || [],
      unread: saved.unread || false,
      today: saved.date >= date ? saved.today : {},
    };
  }
  function canScout(book, id, now = Date.now()) {
    return (
      !(book.journals?.[id]?.date > day(now)) &&
      !journal(book, id, now).today.beach &&
      !book.routines?.[id]?.task
    );
  }
  function saveJournal(book, id, updated) {
    book.journals = { ...book.journals, [id]: updated };
  }
  // Called on a newly allocated book only. Rotate through each location's
  // three items before awarding any repeats. Turning the clock back cannot
  // unlock a second daily reward.
  function remember(next, id, at, event, trail) {
    const previous = next.journals?.[id] || {};
    const date = day(at);
    const entry = journal(next, id, at);
    let find;
    if (trail && !entry.today[trail] && !(previous.date > date)) {
      const pool = trails[trail];
      const count = pool.reduce(
        (sum, k) => sum + (entry.items[k]?.count || 0),
        0,
      );
      find = pool[count % pool.length];
      entry.items = { ...entry.items };
      for (const item of [find, oddityFor(find)]) {
        const prior = entry.items[item];
        entry.items[item] = {
          first: prior?.first ?? at,
          count: (prior?.count || 0) + 1,
        };
      }
      entry.today = { ...entry.today, [trail]: find };
      entry.unread = true;
    }
    const recent = [
      { ...event, at, find, oddity: oddityFor(find) },
      ...entry.recent,
    ].slice(0, journalLimit);
    saveJournal(next, id, {
      ...entry,
      date: previous.date > date ? previous.date : date,
      recent,
    });
    return find;
  }
  function scout(book, id, now = Date.now()) {
    if (!canScout(book, id, now)) return { book };
    const next = { ...book };
    const find = remember(next, id, now, { kind: "scout" }, "beach");
    return find ? { book: next, find } : { book };
  }
  function setPinned(book, id, pinned) {
    const saved = book.journals?.[id];
    if (pinned !== "" && !ownsFind(book, id, pinned))
      throw Error("Find not collected");
    if (!saved) return book;
    const next = { ...book };
    saveJournal(next, id, { ...saved, pinned, unread: false });
    return next;
  }
  // A completed round can fill today's favorite play slot once. Both
  // modes share the same daily wish, bond and experience limits.
  const starCount = 9,
    starGoal = 6;
  function catchStars(book, id, mode, results, now = Date.now()) {
    if (
      !["timed", "relaxed"].includes(mode) ||
      !Array.isArray(results) ||
      results.length !== starCount ||
      Array.from(results).some((hit) => typeof hit !== "boolean")
    )
      throw Error("Invalid star round");
    if (routineStatus(book, id, now).task) return { error: "busy" };
    const score = results.filter(Boolean).length;
    const records = book.starRecords?.[id] || {};
    const improved = score > (records[mode] ?? 0);
    const wish = wishes(book, id, now);
    const game = score >= starGoal && !wish.played ? wish.favorite : null;
    const reward = game ? use(book, id, "play", now, game) : { book };
    if (improved) {
      reward.book = {
        ...reward.book,
        starRecords: {
          ...book.starRecords,
          [id]: { ...records, [mode]: score },
        },
      };
      remember(reward.book, id, now, { kind: "record", mode, score });
    }
    return { ...reward, game, score, improved };
  }
  function reminders(book, active, options, now = Date.now()) {
    const events = [];
    let next = book;
    if (options.routineAlerts !== false) {
      for (const [id, life] of Object.entries(book.routines || {})) {
        const task = life.task;
        if (!task || task.notified || task.end > now) continue;
        next = saveRoutine(next, id, {
          ...life,
          task: { ...task, notified: true },
        });
        events.push({ id, kind: "ready", key: task.key });
      }
    }
    if (options.lowAlerts && active && book.pets[active]) {
      const pet = status(book, active, now);
      const low = ["food", "clean", "mood"].filter((k) => pet[k] < 20);
      if (low.length && !(book.lowDays?.[active] >= pet.day)) {
        next = { ...next, lowDays: { ...next.lowDays, [active]: pet.day } };
        events.push({ id: active, kind: "low", low });
      }
    }
    return { book: next, events };
  }
  return {
    trails,
    oddities,
    oddityFor,
    isSpecial,
    ownsFind,
    journalLimit,
    journal,
    canScout,
    scout,
    setPinned,
    starCount,
    starGoal,
    catchStars,
    wishes,
    charms,
    decorate,
    reminders,
    packKey,
    changePack,
    routine,
    routines,
    dailyPay,
    dailyXP,
    routineStatus,
    occupation,
    routineLock,
    routineCost,
    shiftRank,
    begin,
    finish,
    traits,
    traitCap,
    percentPerPoint,
    maxLevel,
    dailyGames,
    careXP,
    gameXP,
    progress,
    allocate,
    key,
    read,
    day,
    cap,
    tiers,
    goods,
    price,
    toys,
    milestones,
    activities,
    buy,
    balance,
    migrate,
    credit,
    status,
    use,
  };
})();
if (typeof module !== "undefined") module.exports = PetCare;
