const test = require("node:test");
const assert = require("node:assert/strict");
const care = require("../ui/care.js");
const pack = require("../skills/turnraft-pet/assets/gameplay.json");
const start = new Date(2026, 8, 12, 13).getTime();
const key = (a, p = pack.id) => care.packKey(p, a);
const install = (book, p = pack) =>
  care.changePack(book, p.id, "install", p).book;
function run(book, a, id = "bird") {
  const result = care.begin(book, id, key(a), start);
  assert.ok(result.book, result.error);
  const end = result.book.routines[id].task.end;
  return care.finish(JSON.parse(JSON.stringify(result.book)), id, true, end);
}
test("A gameplay chain is per pet and per pack, including after a restart", () => {
  let book = install(care.migrate(null));
  assert.equal(care.begin(book, "bird", key("mail"), start).error, "requires");
  book = run(book, "sky").book;
  book = install(book, { ...pack, id: "other" });
  assert.equal(
    care.begin(book, "bird", key("mail", "other"), start).error,
    "requires",
  );
  assert.equal(care.begin(book, "cat", key("mail"), start).error, "requires");
  book = run(book, "mail").book;
  assert.equal(care.begin(book, "bird", key("comet"), start).error, "requires");
  book = run(book, "mail").book;
  assert.equal(book.points, 6);
  const reward = run(book, "comet");
  assert.equal(reward.count, 1);
  assert.equal(reward.earnedXP, 5);
  assert.equal(reward.mood, 15);
  assert.equal(reward.book.routines.bird.done[key("mail")], 2);
  assert.equal(run(reward.book, "tent").earnedXP, 0);
});
test("Busy packs cannot be changed. Upgrades and reinstall retain progress and wages stay capped", () => {
  let book = install(care.migrate(null));
  const upgrade = { ...pack, version: 2 };
  book = care.begin(book, "bird", key("sky"), start).book;
  assert.equal(care.occupation(book, "bird", start), "book");
  for (const op of ["install", "toggle", "remove"])
    assert.equal(care.changePack(book, pack.id, op, upgrade).error, "active");
  book = care.finish(book, "bird", true, start + 30000).book;
  assert.equal(
    care.changePack(book, pack.id, "install", pack).error,
    "version",
  );
  book = install(book, upgrade);
  assert.equal(book.packs.length, 1);
  book = care.changePack(book, pack.id, "toggle").book;
  assert.throws(() => care.begin(book, "bird", key("mail"), start));
  book = care.changePack(book, pack.id, "remove").book;
  assert.equal(book.packs.length, 0);
  book = install(book);
  for (let i = 0; i < 3; i++) book = run(book, "mail").book;
  assert.equal(care.begin(book, "bird", "dock", start).error, "limit");
  assert.equal(book.points, 7);
  assert.equal(book.routines.bird.xp, 22);
  assert.equal(run(book, "sky").earnedXP, 2);
});
