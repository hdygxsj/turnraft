const { test } = require("node:test");
const assert = require("node:assert/strict");
const care = require("../ui/care.js");
const start = new Date(2026, 11, 20, 10).getTime(),
  tomorrow = start + 86400000;
function tokens(book, total, at = start) {
  return care.credit(book, [{ day: care.day(at), total }], at);
}
test("Migration retains stats and never replays the old lifetime balance", () => {
  const pet = { food: 33, clean: 64, mood: 80, at: start };
  const old = { high: 2_699_999_999, spent: 5, pets: { cat: pet } };
  const book = care.migrate(old);
  assert.equal(book.points, 4);
  assert.equal(care.migrate({ high: 0, spent: 4 }).points, 1);
  assert.equal(care.status(book, "cat", start).food, 33);
  assert.equal(
    care.credit(book, [{ day: "2026-12-19", total: old.high }], start).points,
    4,
  );
  const next = care.use(book, "cat", "meal", start).book;
  assert.equal(next.points, 1);
  assert.equal(old.pets.cat.food, 33);
});
test("Local daily tiers are idempotent, bounded and do not refill after spending", () => {
  let book = care.migrate();
  for (const [i, n] of care.tiers.entries()) {
    book = tokens(book, n - 1);
    assert.equal(book.points, 4 + i);
    book = care.credit(
      book,
      [
        { day: care.day(start), total: 1 },
        { day: care.day(start), total: n - 1 },
      ],
      start,
    );
    assert.equal(book.points, 5 + i);
    assert.equal(book.earned, i + 1);
  }
  book = tokens(book, 1_500_000_000);
  assert.equal(book.points, 12);
  book = tokens(book, 1_500_000_000, tomorrow);
  assert.equal(book.points, 16);
  assert.equal(book.earned, 4);
  book = care.buy(book, "stars").book;
  for (const n of [1, NaN, undefined, -1, 1500000000, 1900000000]) {
    book = tokens(JSON.parse(JSON.stringify(book)), n, tomorrow);
    assert.equal(book.points, 6);
  }
  assert.equal(tokens(book, 1_000_000_000, start).points, 6);
  assert.equal(care.buy(book, "stars").book.points, 6);
  assert.equal(care.buy(care.migrate(), "stars").error, "points");
  assert(care.activities(book, "newPet", tomorrow).includes("stars"));
});
test("Bond is per pet, once per type per day. Games work even at full mood", () => {
  let book = care.migrate();
  for (let i = 0; i < 3; i++) {
    const at = start + i * 86400000;
    book = tokens(book, 2e8, at);
    for (const key of ["snack", "meal", "wash", "play", "play"])
      book = care.use(book, "cat", key, at).book;
    assert.equal(book.pets.cat.bond, 3 * (i + 1));
    assert.equal(book.pets.cat.done.length, 3);
    assert(care.activities(book, "cat", at).includes("plane"));
    assert.equal(
      care.activities(book, "cat", at).includes("fireworks"),
      i === 2,
    );
    assert.equal(care.status(book, "bird", at).bond, 0);
    assert.equal(care.use(book, "cat", "wash", at).error, "clean");
  }
});
test("Emergency care works at zero balance and already full stats cost nothing", () => {
  let book = care.use(care.migrate(), "cat", "meal", start).book;
  assert.equal(care.use(book, "cat", "snack", start).error, "food");
  assert.equal(care.use(book, "cat", "wash", start).error, "points");
  assert.equal(care.status(book, "cat", start + 3600000).food, 96);
  assert.equal(care.status(book, "cat", start - 3600000).food, 100);
  book = care.use(book, "bird", "snack", start).book;
  for (const key of ["snack", "wash"])
    book = care.use(book, "cat", key, start + 48 * 3600000).book;
  assert.equal(book.points, 0);
  assert.equal(book.pets.cat.food, 18);
  assert.equal(book.pets.cat.clean, 50);
  assert.throws(() => care.use(book, "cat", "invalid", start));
});
test("Old bond supplies starting XP once and does not change the wallet", () => {
  let book = care.migrate();
  book.pets.cat = { food: 20, clean: 50, mood: 20, at: start, bond: 2 };
  const old = care.status(book, "cat", start);
  assert.equal(old.xp, 20);
  const result = care.use(book, "cat", "play", start, "ball");
  assert.equal(result.levelUp, 2);
  assert.equal(result.earnedXP, 15);
  const saved = JSON.parse(JSON.stringify(result.book));
  const pet = care.status(saved, "cat", tomorrow);
  assert.equal(pet.xp, 35);
  assert.deepEqual(care.progress(pet), {
    level: 2,
    current: 5,
    next: 40,
    available: 1,
  });
  assert.equal(care.status(saved, "bird", start).xp, 0);
  assert.equal(saved.points, book.points);
  assert.equal(book.pets.cat.bond, 2);
});
test("Only three distinct unlocked games grant extra XP per day", () => {
  let book = care.migrate();
  for (const [game, xp] of [
    ["ball", 15],
    ["ball", 0],
    ["nap", 5],
    ["book", 5],
    ["music", 0],
  ]) {
    const result = care.use(book, "cat", "play", start, game);
    assert.equal(result.earnedXP, xp);
    book = result.book;
  }
  assert.throws(() => care.use(book, "cat", "play", start, "stars"));
  assert.throws(() => care.use(book, "cat", "snack", start, "ball"));
  book = care.use(book, "cat", "wash", start).book;
  book = care.use(book, "cat", "snack", start).book;
  assert.equal(book.pets.cat.xp, 45);
  assert.equal(care.use(book, "cat", "play", tomorrow, "nap").earnedXP, 15);
  assert.equal(
    care.use(book, "cat", "play", start - 86400000, "nap").earnedXP,
    0,
  );
});
test("Allocating and refunding points never reprices elapsed time", () => {
  const hour = 3600000;
  const base = care.migrate();
  base.pets.cat = { at: start, food: 80, clean: 70, mood: 80, bond: 0, xp: 70 };
  const book = care.allocate(
    base,
    "cat",
    { vitality: 1, spirit: 1, agility: 0 },
    start + hour,
  );
  assert.equal(book.pets.cat.food, 76);
  assert.equal(book.pets.cat.mood, 77);
  assert.equal(care.progress(book.pets.cat).available, 0);
  const respec = care.allocate(
    book,
    "cat",
    { vitality: 0, spirit: 0, agility: 2 },
    start + 2 * hour,
  );
  assert.equal(respec.pets.cat.food, 76 - 4 * 0.94);
  assert.equal(respec.pets.cat.mood, 77 - 3 * 0.94);
  assert.equal(
    care.status(respec, "cat", start + 3 * hour).food,
    76 - 4 * 0.94 - 4,
  );
  assert.equal(book.pets.cat.stats.agility, 0);
  assert.equal(respec.points, book.points);
  for (const agility of [3, -1, 0.5, "1", NaN])
    assert.throws(() =>
      care.allocate(book, "cat", { vitality: 0, spirit: 0, agility }, start),
    );
});
test("Max level caps both XP and each trait, care keeps working", () => {
  const base = care.migrate();
  base.pets.cat = { at: start, food: 30, clean: 10, mood: 50, bond: 999 };
  const pet = care.status(base, "cat", start);
  assert.equal(pet.xp, 1500);
  assert.deepEqual(care.progress(pet), {
    level: 16,
    current: 0,
    next: 0,
    available: 15,
  });
  assert.throws(() =>
    care.allocate(base, "cat", { vitality: 6, agility: 0, spirit: 0 }, start),
  );
  const capped = care.allocate(
    base,
    "cat",
    { vitality: 5, agility: 5, spirit: 5 },
    start,
  );
  const result = care.use(capped, "cat", "snack", start);
  assert.equal(result.earnedXP, 0);
  assert.equal(result.book.pets.cat.bond, 1000);
  assert.equal(result.book.pets.cat.food, 48);
  assert.equal(care.progress(result.book.pets.cat).available, 0);
});
