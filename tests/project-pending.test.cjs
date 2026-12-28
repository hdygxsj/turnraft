const test = require("node:test");
const assert = require("node:assert/strict");
const { pendingStore, pendingFilters } = require("../ui/project-pending.js");

const project = "/test/library";
const keys = ["codex:one", "codex:two"];
const version = "a".repeat(64);
global.names = { claude: "Claude Code", opencode: "OpenCode" };
function storage() {
  const data = new Map();
  global.localStorage = {
    get length() {
      return data.size;
    },
    key: (i) => [...data.keys()][i],
    getItem: (key) => data.get(key) ?? null,
    setItem: (key, value) => data.set(key, value),
    removeItem: (key) => data.delete(key),
  };
  return data;
}
async function stop(store, to = "claude", numbers = [2], hash = version) {
  return store.record(
    project,
    to,
    [
      { key: keys[0], error: "private-error" },
      { key: keys[1], not_started: true },
    ],
    new Map(
      keys.map((key) => [key, { version: hash, numbers, hiding: true, token: "private-token" }]),
    ),
  );
}
test("pending work stays scoped to the project and destination across partial retries", async () => {
  const data = storage();
  const store = pendingStore();
  await stop(store);
  await stop(store, "opencode", [1, 3]);
  assert.equal(data.size, 1);
  assert.doesNotMatch(JSON.stringify([...data]), /private|codex|library/);
  const reloaded = pendingStore();
  assert.equal((await reloaded.read("/other/library", keys)).groups.size, 0);
  const { groups } = await reloaded.read(project, [keys[0], "codex:new"]);
  assert.equal(groups.get("claude").total, 2);
  assert.deepEqual([...groups.get("claude").images.keys()], [keys[0]]);
  assert.equal(pendingFilters(groups).hiding, true);
  assert.deepEqual(pendingFilters(groups).images.get(keys[0]).numbers.sort(), [1, 2, 3]);
  await reloaded.record(project, "claude", [{ key: keys[0], receipt: {} }], new Map());
  const later = (await pendingStore().read(project, keys)).groups;
  assert.deepEqual([...later.get("claude").images.keys()], [keys[1]]);
  assert.equal(later.get("opencode").total, 2);
  await reloaded.record(project, "claude", [{ key: keys[1], previous: "existing" }], new Map());
  assert.equal((await reloaded.read(project, keys)).groups.size, 1);
  assert.equal(await reloaded.forget(project, "opencode"), true);
  assert.equal(data.size, 0);
});
test("different pending versions invalidate image numbers for a mixed selection", async () => {
  storage();
  const store = pendingStore();
  await stop(store);
  await stop(store, "opencode", [3], "b".repeat(64));
  const { groups } = await store.read(project, keys);
  assert.equal(pendingFilters(groups).images.get(keys[0]).version, null);
  assert.equal(groups.get("claude").images.get(keys[0]).version, version);
});
test("failed saves stay available in memory without reporting persistence", async () => {
  const data = storage();
  const store = pendingStore();
  global.localStorage.setItem = () => {
    throw Error("full");
  };
  assert.equal(await stop(store), false);
  assert.equal(data.size, 0);
  const { groups, unavailable } = await store.read(project, keys);
  assert.equal(unavailable, true);
  assert.equal(groups.get("claude").total, 2);
  assert.equal((await pendingStore().read(project, keys)).groups.size, 0);
});
test("corrupt local entries never become selections or get overwritten", async () => {
  const data = storage();
  await stop(pendingStore());
  const [id, raw] = [...data][0];
  const rows = JSON.parse(raw);
  rows[0].numbers = [1, 1];
  const broken = JSON.stringify(rows);
  data.set(id, broken);
  const store = pendingStore();
  const { groups, unavailable } = await store.read(project, keys);
  assert.equal(unavailable, true);
  assert.equal(groups.size, 0);
  assert.equal(await stop(store), false);
  assert.equal(data.get(id), broken);
});

test("overview joins full project paths and only resolves sessions in their own folder", async () => {
  const data = storage();
  const store = pendingStore();
  await stop(store);
  const other = "/other/library";
  await store.record(
    other,
    "opencode",
    [{ key: keys[0], not_started: true }],
    new Map([[keys[0], { version, numbers: [], hiding: false }]]),
  );
  data.set("turnraft.library.v1", "other entries");
  data.set("turnraft.pending.v1.not-an-id", "ignored");
  const lists = store.inventory();
  assert.equal(lists.length, 2);
  const catalog = [
    { project, key: keys[1] },
    { project: other, key: keys[0] },
  ];
  const [a, b] = await store.locate(catalog, lists);
  assert.equal(a.project, project);
  assert.equal(b.project, other);
  assert.deepEqual([...a.groups.get("claude").images.keys()], [keys[1]]);
  assert.deepEqual([...b.groups.get("opencode").images.keys()], [keys[0]]);
  assert.equal(a.groups.get("claude").total, 2);
  const missing = (await store.locate([], lists))[0];
  assert.equal(missing.project, undefined);
  assert.equal(missing.groups.get("claude").images.size, 0);
  await stop(store, "opencode");
  assert.equal(store.discardStored(missing.data, "claude"), false);
  assert.equal(store.discardStored(store.inventory()[0], "claude"), true);
  assert.deepEqual([...(await store.read(project, keys)).groups.keys()], ["opencode"]);
  assert.equal(data.get("turnraft.library.v1"), "other entries");
  assert.equal(data.get("turnraft.pending.v1.not-an-id"), "ignored");
});
test("a damaged project list can be removed explicitly without touching valid lists", async () => {
  const data = storage();
  const store = pendingStore();
  await stop(store);
  data.set("turnraft.pending.v1." + "a".repeat(64), "{broken");
  const broken = store.inventory().find((d) => d.damaged);
  assert.equal(store.discardStored(broken, "claude"), false);
  assert.equal(store.discardStored(broken), true);
  assert.equal(store.inventory().length, 1);
  assert.equal((await store.read(project, keys)).groups.get("claude").total, 2);
});

test("a failed clear leaves the original pending choices visible", async () => {
  storage();
  const store = pendingStore();
  await stop(store);
  global.localStorage.removeItem = () => {
    throw Error("write blocked");
  };
  assert.equal(await store.forget(project, "claude"), false);
  assert.equal((await store.read(project, keys)).groups.get("claude").total, 2);
});

test("a stale review cannot remove later outcomes on completion or clear", async () => {
  const data = storage();
  const store = pendingStore();
  const initial = await store.read(project, keys);
  await stop(store);
  assert.equal(initial.current(), false);
  const review = await store.read(project, keys);
  assert.equal(review.current(), true);
  await stop(pendingStore(), "claude", [3]);
  assert.equal(review.current(), false);
  const latest = [...data];
  assert.equal(await store.record(project, "claude", [{ key: keys[0], receipt: {} }],
    new Map(), review.current), false);
  assert.equal(await store.forget(project, "claude", review.current), false);
  assert.deepEqual([...data], latest);
});

test("volatile outcomes invalidate old reviews even if nothing reached storage", async () => {
  const disk = storage();
  const store = pendingStore();
  await stop(store);
  const first = await store.read(project, keys);
  const snapshot = store.inventory()[0];
  const save = localStorage.setItem;
  localStorage.setItem = () => { throw Error("full"); };
  await stop(store, "claude", [3]);
  assert.equal(first.current(), false);
  assert.equal(store.discardStored(snapshot, "claude"), false);
  const second = await store.read(project, keys);
  assert.equal(second.current(), true);
  await stop(store, "claude", [4]);
  assert.equal(second.current(), false);
  localStorage.setItem = save;
  await stop(pendingStore(), "claude", [5]);
  const latest = [...disk];
  const conflict = await store.read(project, keys);
  assert.equal(conflict.incomplete, true);
  assert.equal(conflict.current(), true);
  assert.equal(await stop(store), false);
  assert.deepEqual([...disk], latest);
});
