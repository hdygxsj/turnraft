const { test } = require("node:test");
const assert = require("node:assert/strict");
const care = require("../ui/care.js");
const now = new Date(2026, 3, 3, 12).getTime();
const day = 86400000;
function wish(book, at) {
  const { favorite } = care.wishes(book, "cat", at);
  const other = favorite === "ball" ? "nap" : "ball";
  for (const key of [favorite, other]) book = care.use(book, "cat", "play", at, key).book;
  const task = care.begin(book, "cat", "chart", at);
  return care.finish(task.book, "cat", true, at + 60000);
}
test("Weekly stamps survive missed days, restarts, replays and free care", () => {
  let book = { ...care.migrate(), points: 0 };
  assert.throws(() => care.decorate(book, "cat", "moon", now));
  for (let i = 0; i < 10; i++) {
    const at = now + i * day * 2;
    const result = wish(book, at);
    assert.equal(result.stamped, true);
    assert.equal(result.unlock, { 1: "star", 3: "blossom", 7: "moon" }[i + 1]);
    book = JSON.parse(JSON.stringify(result.book));
    assert.equal(wish(book, at + 70000).stamped, false);
    const w = care.wishes(book, "cat", at + 80000);
    assert.equal(w.stamps, i + 1);
    assert.equal(w.dates.length, Math.min(7, i + 1));
    assert.equal(care.wishes(book, "bird", at).stamps, 0);
    assert.equal(book.points, 0);
  }
  assert.equal(care.wishes(book, "cat", now + 21 * day).charm, "moon");
  const out = care.decorate(book, "cat", "", now + 21 * day);
  assert.equal(care.wishes(out, "cat", now + 21 * day).charm, "");
});
test("Daily favorite still counts after the game XP cap, cancellation never stamps", () => {
  let book = care.migrate();
  const { favorite } = care.wishes(book, "cat", now);
  for (const game of care
    .activities(book, "cat", now)
    .filter((k) => k !== favorite)
    .slice(0, 3)) {
    book = care.use(book, "cat", "play", now, game).book;
  }
  book = care.finish(care.begin(book, "cat", "chart", now).book, "cat", false, now).book;
  assert.equal(care.wishes(book, "cat", now).routine, false);
  book = care.finish(care.begin(book, "cat", "chart", now).book, "cat", true, now + 60000).book;
  const result = care.use(book, "cat", "play", now + 61000, favorite);
  assert.equal(result.earnedXP, 0);
  assert.equal(result.stamped, true);
  assert.equal(care.wishes(result.book, "cat", now + day).played, false);
});
test("Pet reminders are once per task, opt-in low needs once a day, no automatic rewards", () => {
  let book = care.use(care.migrate(), "cat", "play", now, "book").book;
  book = care.begin(book, "cat", "dock", now).book;
  book = care.begin(book, "bird", "chart", now).book;
  assert.equal(care.reminders(book, "cat", {}, now + 59999).book, book);
  assert.equal(care.reminders(book, "cat", { routineAlerts: false }, now + day).book, book);
  const done = care.reminders(book, "cat", {}, now + day);
  assert.deepEqual(
    done.events.map((e) => e.id),
    ["cat", "bird"],
  );
  assert.equal(done.book.points, book.points);
  assert.equal(
    care.reminders(JSON.parse(JSON.stringify(done.book)), "cat", {}, now + day).events.length,
    0,
  );
  const low = care.reminders(done.book, "cat", { lowAlerts: true }, now + day);
  assert.equal(low.events.length, 1);
  assert.ok(low.events[0].low.includes("food"));
  assert.equal(
    care.reminders(low.book, "cat", { lowAlerts: true }, now + day + 1).events.length,
    0,
  );
  assert.equal(
    care.reminders(low.book, "cat", { lowAlerts: true }, now + day * 2).events.length,
    1,
  );
  const paid = care.finish(low.book, "cat", true, now + day + 2);
  assert.equal(paid.book.points, book.points + 1);
  assert.equal(care.finish(paid.book, "cat", true, now + day + 3).error, "idle");
});
