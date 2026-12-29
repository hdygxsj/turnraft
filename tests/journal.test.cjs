"use strict";
const test = require("node:test");
const assert = require("node:assert/strict");
const care = require("../ui/care.js");
const at = (n, hour = 10) => new Date(2026, 5, n, hour).getTime();
function outing(book, id, n) {
  const now = at(n);
  const beach = care.scout(book, id, now);
  const garden = care.use(beach.book, id, "play", now, "music");
  const start = care.begin(garden.book, id, "chart", now);
  const pier = care.finish(start.book, id, true, start.book.routines[id].task.end);
  return { items: [beach.find, garden.find, pier.find], book: pier.book };
}
test("Personal albums rotate each route independently, then count repeats without farming", () => {
  const before = care.migrate();
  let book = before;
  for (let n = 1; n <= 4; n++) {
    const result = outing(book, "cat", n);
    assert.deepEqual(
      result.items,
      Object.values(care.trails).map((row) => row[(n - 1) % 3]),
    );
    const again = outing(result.book, "cat", n);
    assert.deepEqual(again.items, [undefined, undefined, undefined]);
    book = JSON.parse(JSON.stringify(again.book));
  }
  assert.equal(before.journals, undefined);
  const cat = care.journal(book, "cat", at(4));
  assert.equal(Object.keys(cat.items).length, 18);
  assert.deepEqual(cat.items.shell, { first: at(1), count: 2 });
  assert.equal(cat.recent[0].kind, "routine");
  assert.deepEqual(care.journal(book, "bird", at(4)).items, {});
  assert.equal(care.scout(book, "bird", at(4)).find, "shell");
  assert.equal(care.canScout(book, "cat", at(5)), true);
  assert.equal(care.canScout(book, "cat", at(2)), false);
  assert.equal(care.scout(book, "cat", at(2)).book, book);
});
test("Scouting, pinning and new finds never consume points or grant XP or stamps", () => {
  const start = care.migrate(),
    id = "cat",
    now = at(3);
  const s = care.scout(start, id, now);
  assert.equal(s.book.pets, start.pets);
  assert.equal(s.book.points, start.points);
  assert.equal(s.book.wishes, undefined);
  assert.equal(care.journal(s.book, id, now).unread, true);
  const pinned = care.setPinned(s.book, id, s.find);
  assert.equal(care.journal(pinned, id, now).unread, false);
  assert.equal(care.journal(pinned, id, now).pinned, "shell");
  assert.throws(() => care.setPinned(pinned, id, "crab"));
  assert.throws(() => care.setPinned(pinned, "bird", "shell"));
  assert.equal(care.journal(care.setPinned(pinned, id, ""), id, now).pinned, "");
  assert.equal(care.scout(pinned, id, now).book, pinned);
  const reward = care.catchStars(pinned, id, "relaxed", Array(9).fill(true), now);
  assert.equal(reward.find, "daisy");
  const journal = care.journal(reward.book, id, now);
  assert.equal(journal.pinned, "shell");
  assert.deepEqual(
    journal.recent.map((m) => m.kind),
    ["record", "play", "scout"],
  );
  assert.equal(journal.recent[1].earnedXP, reward.earnedXP);
});
test("Active, unclaimed, cancelled and unpaid activities cannot create a pier entry", () => {
  const id = "bird",
    now = at(2);
  const active = care.begin(care.migrate(), id, "dock", now).book;
  for (const time of [now, at(3)]) {
    assert.equal(care.scout(active, id, time).book, active);
    assert.equal(care.canScout(active, id, time), false);
  }
  assert.equal(care.finish(active, id, true, now).error, "early");
  assert.equal(care.finish({ ...active, points: care.cap }, id, true, at(3)).error, "wallet");
  const cancelled = care.finish(active, id, false, at(3)).book;
  assert.deepEqual(care.journal(cancelled, id, at(3)).recent, []);
  const claimed = care.finish(active, id, true, at(3));
  assert.equal(claimed.find, "bottle");
  assert.equal(care.journal(claimed.book, id, at(3)).recent[0].pay, 1);
});
test("History is bounded and independent from the permanent collection and pin", () => {
  let book = care.scout(care.migrate(), "cat", at(2)).book;
  book = care.setPinned(book, "cat", "shell");
  for (let i = 0; i < 200; i++) book = care.use(book, "cat", "play", at(2) + i, "ball").book;
  const album = care.journal(book, "cat", at(2) + 200);
  assert.equal(album.recent.length, 40);
  assert.equal(album.recent[0].at, at(2) + 199);
  assert.equal(album.pinned, "shell");
  assert.equal(album.items.shell.count, 1);
  assert.equal(album.items.daisy.count, 1);
});

test("Oddities are playable from the first outing and belong to the pet who found them", () => {
  const { book } = outing(care.migrate(), "cat", 3);
  assert.deepEqual(
    care.journal(book, "cat", at(3)).recent.map((e) => e.oddity),
    ["ufo", "hole", "nuke"],
  );
  assert.equal(care.oddities.length, 9);
  for (const key of ["nuke", "hole", "ufo"]) {
    assert.equal(care.isSpecial(key), true);
    assert.equal(care.ownsFind(book, "cat", key), true);
    assert.equal(care.ownsFind(book, "bird", key), false);
    assert.equal(care.journal(care.setPinned(book, "cat", key), "cat").pinned, key);
  }
  assert.equal(care.ownsFind(book, "cat", "toast"), false);
  assert.equal(care.ownsFind(book, "cat", "__proto__"), false);
  assert.equal(care.ownsFind(book, "cat", "shell"), true);
  assert.deepEqual(
    new Set(Object.values(care.trails).flat().map(care.oddityFor)),
    new Set(care.oddities),
  );
});
