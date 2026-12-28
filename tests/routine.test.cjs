const test = require("node:test");
const assert = require("node:assert/strict");
const care = require("../ui/care.js");
const start = new Date(2026, 10, 7, 9).getTime();
const tomorrow = start + 86400000;
function run(book, key, now = start, id = "cat") {
  const b = care.begin(book, id, key, now);
  assert.ok(b.book, key + " " + b.error);
  return care.finish(b.book, id, true, b.book.routines[id].task.end);
}
test("Routine deadline survives JSON reload and other care, rewards exactly once", () => {
  const old = care.migrate(null);
  const busy = care.begin(old, "cat", "chart", start).book;
  assert(!old.routines);
  assert.equal(care.begin(busy, "cat", "dock", start).error, "busy");
  const fed = care.use(
    JSON.parse(JSON.stringify(busy)),
    "cat",
    "snack",
    start + 1,
  ).book;
  const end = start + 60000;
  assert.equal(care.occupation(fed, "cat", end - 1), "book");
  assert.equal(care.occupation(fed, "cat", end), null);
  assert.equal(care.finish(fed, "cat", true, end - 1).error, "early");
  const result = care.finish(fed, "cat", true, end);
  assert.equal(result.book.pets.cat.xp, 16);
  assert.equal(result.book.points, 3);
  assert.equal(result.book.routines.cat.energy, 85);
  assert.equal(care.finish(result.book, "cat", true, end).error, "idle");
  assert.equal(
    care.finish(fed, "cat", false, start + 2).book.routines.cat.energy,
    100,
  );
  assert.equal(care.occupation(fed, "bird", start), null);
  assert.throws(() => care.begin(old, "cat", "toString", start));
});
test("Each course opens the matching job then trip and the pet keeps its souvenir", () => {
  for (const [course, job, trip] of [
    ["chart", "lighthouse", "cape"],
    ["nature", "greenhouse", "grove"],
    ["rhythm", "concert", "festival"],
  ]) {
    let book = care.migrate(null);
    assert.equal(care.begin(book, "cat", job, start).error, "course");
    book = run(book, course).book;
    assert.equal(care.begin(book, "bird", job, start).error, "course");
    assert.equal(care.begin(book, "cat", trip, start).error, "course");
    book = run(book, job).book;
    assert.equal(book.points, 5);
    for (let i = 0; i < 2; i++) book = run(book, course).book;
    assert.equal(book.pets.cat.xp, 24);
    const reward = run(book, trip);
    assert.equal(reward.earnedXP, 0);
    assert(reward.mood > 0);
    assert.equal(
      care.routineStatus(reward.book, "cat", tomorrow).done[trip],
      1,
    );
    assert.equal(run(reward.book, course, tomorrow).levelUp, 2);
  }
});
test("Energy recovers offline or by napping, never overflows and can block study", () => {
  let book = care.migrate(null);
  assert.equal(care.begin(book, "cat", "sleep", start).error, "rested");
  for (let i = 0; i < 6; i++) book = run(book, "chart").book;
  const at = book.routines.cat.at;
  assert.equal(care.begin(book, "cat", "chart", at).error, "tired");
  assert.equal(
    care.routineStatus(book, "cat", at + 3600000).energy,
    book.routines.cat.energy + 5,
  );
  book = run(book, "snooze", at).book;
  assert(book.routines.cat.energy > 40);
  assert.equal(run(book, "sleep").book.routines.cat.energy, 100);
});
test("Wages share a daily cap across pets. Pending shifts are safe at midnight and at full balance", () => {
  let book = care.migrate(null);
  for (let i = 0; i < 2; i++) book = run(book, "dock").book;
  book = care.begin(book, "bird", "dock", start).book;
  book = run(book, "dock").book;
  assert.equal(care.finish(book, "bird", true, start + 3600000).error, "limit");
  assert.equal(care.begin(book, "cat", "dock", start + 3600000).error, "limit");
  book = care.finish(book, "bird", true, tomorrow).book;
  assert.equal(book.points, 8);
  assert.equal(book.wages.amount, 1);
  book = care.begin(book, "cat", "dock", tomorrow).book;
  book = care.credit(
    book,
    [{ day: care.day(tomorrow), total: 200000000 }],
    tomorrow,
  );
  assert.equal(book.points, 16);
  assert.equal(
    care.finish(book, "cat", true, tomorrow + 3600000).error,
    "wallet",
  );
  const spent = care.buy(book, "stars").book;
  const reward = care.finish(spent, "cat", true, tomorrow + 3600000);
  assert.equal(reward.book.points, 7);
  assert.equal(reward.book.earned, 8);
  assert.equal(reward.book.wages.amount, 2);
});
test("Promotions reduce energy only on subsequent shifts at that job", () => {
  let book = care.migrate(null);
  for (let i = 0; i < 10; i++) {
    const time = start + Math.floor(i / 3) * 86400000;
    const reward = run(book, "dock", time);
    assert.equal(reward.change, i < 3 ? -20 : i < 9 ? -15 : -10);
    book = reward.book;
  }
  const life = care.routineStatus(book, "cat", start + 3 * 86400000);
  assert.equal(care.routineCost(life, "concert"), 20);
});
