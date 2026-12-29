const test = require("node:test");
const assert = require("node:assert/strict");
const care = require("../ui/care.js");
const now = new Date(2026, 5, 15, 10).getTime();
const round = (book, score, mode = "timed", id = "cat", time = now) =>
  care.catchStars(
    book,
    id,
    mode,
    Array.from({ length: care.starCount }, (_, i) => i < score),
    time,
  );
test("Stars have per-mode, per-character records, one daily favorite across both modes", () => {
  const first = care.migrate();
  const missed = round(first, 5);
  assert(!missed.game);
  assert(!missed.book.pets.cat);
  assert(!first.starRecords);
  const won = round(missed.book, 6);
  assert.equal(won.game, care.wishes(first, "cat", now).favorite);
  assert.equal(won.earnedXP, care.careXP + care.gameXP);
  assert.equal(won.book.points, first.points);
  const retry = round(JSON.parse(JSON.stringify(won.book)), 9, "relaxed");
  assert(!retry.game);
  assert.deepEqual(retry.book.pets, won.book.pets);
  assert.deepEqual(retry.book.starRecords.cat, { timed: 6, relaxed: 9 });
  assert.equal(round(retry.book, 2).book, retry.book);
  const bird = round(retry.book, 8, "timed", "bird");
  assert.ok(bird.game);
  assert.equal(bird.book.starRecords.bird.timed, 8);
  assert.equal(bird.book.starRecords.cat.timed, 6);
  const tomorrow = round(bird.book, 7, "timed", "cat", now + 86400000);
  assert.ok(tomorrow.game);
  assert.equal(tomorrow.book.starRecords.cat.timed, 7);
});
test("Star rewards respect the XP cap and ordinary play, reject partial or busy rounds", () => {
  let book = care.migrate();
  const wish = care.wishes(book, "cat", now);
  for (const game of care
    .activities(book, "cat", now)
    .filter((k) => k !== wish.favorite)
    .slice(0, 3))
    book = care.use(book, "cat", "play", now, game).book;
  const won = round(book, 9);
  assert.equal(won.earnedXP, 0);
  assert.ok(care.wishes(won.book, "cat", now).played);
  const played = care.use(book, "cat", "play", now, wish.favorite).book;
  assert.equal(round(played, 8).game, null);
  const busy = care.begin(book, "cat", "chart", now).book;
  assert.equal(round(busy, 9).error, "busy");
  assert.equal(round(busy, 9, "timed", "cat", now + 70000).error, "busy");
  for (const args of [
    ["timed", []],
    ["timed", new Array(9)],
    ["timed", Array(9).fill(1)],
    ["other", Array(9).fill(true)],
  ])
    assert.throws(() => care.catchStars(book, "cat", ...args, now));
});
