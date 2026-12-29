const test = require("node:test");
const assert = require("node:assert/strict");
const vm = require("node:vm");
const fs = require("node:fs");

// Exercise the production scheduler with deterministic time and no window manager.
function fixture(mode, reduced = false) {
  const noop = () => {};
  const walks = [],
    events = [],
    tasks = new Set(),
    listeners = new Map(),
    prefs = { petMode: mode },
    storage = new Map(),
    nodes = new Map();
  const document = {
    addEventListener: noop,
    createElement: () => ({
      dataset: {},
      children: [],
      isConnected: true,
      focus: noop,
      setAttribute(key, value) { this[key] = value; },
      append(child) { this.children.push(child); },
      replaceChildren() { this.children = []; },
      querySelector() { return this.children[0]; },
    }),
    body: {
      dataset: {},
      classList: { contains: () => false, toggle: noop, remove: noop },
    },
    getElementById(id) {
      if (!nodes.has(id))
        nodes.set(id, {
          ...document.createElement(),
          querySelectorAll: () => [],
          matches: () => false,
          setPointerCapture: noop,
          animate: noop,
        });
      return nodes.get(id);
    },
  };
  const window = {
    addEventListener: (type, fn) => listeners.set(type, fn),
    __TAURI__: {
      core: {
        invoke: async (_, { action, text }) => events.push(action + ":" + text),
      },
    },
  };
  const env = vm.createContext({
    document,
    window,
    navigator: { language: "zh" },
    matchMedia: () => ({ matches: reduced }),
    setTimeout(fn, delay) {
      fn.delay = delay;
      tasks.add(fn);
      return fn;
    },
    clearTimeout: (fn) => tasks.delete(fn),
    localStorage: {
      getItem: (key) =>
        key === "desk-options" ? JSON.stringify(prefs) : storage.get(key) ?? null,
    },
    companionRequest: async ({ op, dx, dy }) => {
      if (op === "walk") {
        walks.push({ dx, dy });
        window.gait(false); // The native edge handler selected right.
      }
      events.push(op);
    },
  });
  vm.runInContext(
    fs.readFileSync(require.resolve("../ui/pastimes.js"), "utf8"),
    env,
  );
  vm.runInContext("Pastimes", env).show = (_, key) => {
    events.push(key);
    return noop;
  };
  for (const name of ["care", "pet"])
    vm.runInContext(
      fs.readFileSync(require.resolve("../ui/" + name + ".js"), "utf8"),
      env,
    );
  async function next(fn = tasks.values().next().value) {
    assert.ok(tasks.has(fn), "expected a scheduled action");
    tasks.delete(fn);
    await fn();
  }
  const care = vm.runInContext("PetCare", env);
  function save(book) {
    const key = care.key;
    const oldValue = storage.get(key) ?? null;
    storage.set(key, JSON.stringify(book));
    listeners.get("storage")({ key, oldValue });
  }
  return {
    events, tasks, next, window, walks, pet: nodes.get("sail"), env,
    prefs, care, save, nodes,
  };
}

test("Fixed and anchored pets choose different activities without moving the window", async () => {
  for (const mode of ["stay", "notch", "badge"]) {
    const { events, next, tasks, window } = fixture(mode);
    for (let i = 0; i < 9; i++) await next();
    assert.equal(events.length, 5);
    assert(!events.includes("walk"));
    for (let i = 1; i < events.length; i++)
      assert.notEqual(events[i], events[i - 1]);
    window.pausePet();
    assert.equal(tasks.size, 0);
  }
});
test("Roaming alternates play with walks and respects reduced motion", async () => {
  const { events, next } = fixture("free");
  await next();
  await next();
  await next();
  assert.deepEqual(events, ["ball", "walk"]);
  assert.equal(fixture("free", true).tasks.size, 0);
});
test("Floor walks start immediately, follow turns, and stay level between games", async () => {
  const { events, walks, next } = fixture("floor");
  for (let i = 0; i < 4; i++) await next();
  assert.deepEqual(events, ["walk", "ball", "walk"]);
  assert.ok(walks[0].dx < 0 && walks[1].dx > 0);
  assert.ok(walks.every(({ dy }) => dy === 0));
  const still = fixture("floor", true);
  await still.next(); // Check support without starting a walk.
  assert.deepEqual(still.events, ["settle"]);
  assert.equal(still.tasks.size, 0);
});
test("Dragging drops on release, Shift-drag pins instead", async () => {
  for (const shiftKey of [false, true]) {
    const { pet, events } = fixture("stay");
    pet.onpointerdown({ button: 0, screenX: 50, screenY: 50 });
    await pet.onpointermove({ shiftKey, screenX: 150, screenY: 100 });
    assert.deepEqual(
      events,
      shiftKey ? ["drag:stay"] : ["drag:floor", "settle"],
    );
  }
});
test("Losing support during play triggers a fall, landing and a new walk", async () => {
  const { pet, env, window, events, next, tasks } = fixture("floor");
  let supported = true;
  env.companionRequest = async ({ op }) => {
    events.push(op);
    if (op === "settle" && !supported) window.airborne("fall");
    return { perched: supported };
  };
  pet.onpointerdown({ button: 0, screenX: 50, screenY: 50 });
  await pet.onpointermove({ screenX: 120, screenY: 150 });
  await next(); // walk
  await next(); // play
  supported = false;
  await next(); // support check
  await next(); // resume
  assert.deepEqual(events, [
    "drag:floor",
    "settle",
    "walk",
    "ball",
    "settle",
    "walk",
  ]);
  window.pausePet();
  assert.equal(tasks.size, 0);
});
test("Only a manual drop grabs a side, and a slide can be interrupted", async () => {
  const { pet, env, window, events, next, tasks } = fixture("floor");
  env.companionRequest = async ({ op, released }) => {
    events.push([op, !!released]);
    if (released) window.airborne("slide-left");
    return { perched: true };
  };
  pet.onpointerdown({ button: 0, screenX: 50, screenY: 50 });
  await pet.onpointermove({ screenX: 75, screenY: 200 });
  assert.deepEqual(events[1], ["settle", true]);
  assert.equal(env.document.body.dataset.air, undefined);
  await next();
  await next();
  await next();
  assert.deepEqual(events.at(-1), ["settle", false]);
  window.pausePet();
  assert.equal(tasks.size, 0);
  const active = fixture("floor");
  let finish;
  active.env.companionRequest = async ({ op }) => {
    if (op === "walk") {
      active.window.airborne("slide-right");
      return new Promise((resolve) => {
        finish = resolve;
      });
    }
    active.events.push(op);
  };
  const walking = active.next();
  active.pet.onpointerenter();
  assert.equal(active.env.document.body.dataset.air, "slide-right");
  active.pet.onpointerdown({ button: 0, screenX: 1, screenY: 1 });
  assert.deepEqual(active.events, ["halt"]);
  finish({ perched: true });
  await walking;
  assert.equal(active.env.document.body.dataset.air, undefined);
  active.window.pausePet();
  assert.equal(active.tasks.size, 0);
});

test("Care uses dedicated props, never enters the game pool and resumes normal play", async () => {
  for (const key of ["wash", "snack", "meal"]) {
    const { env, window, events, next, tasks } = fixture("stay");
    const effects = vm.runInContext("Pastimes", env);
    assert(!Object.hasOwn(effects.games, key));
    assert.equal(effects.poses[key], key === "wash" ? "wash" : "eat");
    assert(effects.duration(key) > 2600);
    window.speak(JSON.stringify({ state: key, text: "ok" }));
    assert.deepEqual(events, [key]);
    await next();
    await next();
    await next();
    assert.equal(events.length, 2);
    assert(Object.hasOwn(effects.games, events[1]));
    window.pausePet();
    assert.equal(tasks.size, 0);
  }
});

test("Another action or an alert clears care props without a second scheduler", () => {
  const { env, window, tasks, events } = fixture("floor");
  const effects = vm.runInContext("Pastimes", env);
  effects.show = (_, key) => () => events.push("cleared:" + key);
  window.speak(JSON.stringify({ state: "wash", text: "bath" }));
  window.speak(JSON.stringify({ state: "snack", text: "fish" }));
  window.speak("alert");
  assert.deepEqual(events, ["cleared:wash", "cleared:snack"]);
  assert.deepEqual([...tasks].map((fn) => fn.delay), [220, 4800]);
  window.pausePet();
  assert.equal(tasks.size, 0);
});

test("Study takes priority over walks until the deadline, then roaming resumes", async () => {
  const { env, next, events, save, care } = fixture("floor");
  const book = care.begin(care.migrate(null), "cat", "chart").book;
  save(book);
  assert.deepEqual(events, ["book"]);
  await next(); // Check floor support during study.
  env.Date = class extends Date {
    static now() {
      return book.routines.cat.task.end;
    }
  };
  await next();
  await next();
  assert.deepEqual(events, ["book", "settle", "walk"]);
});

test("A resumed lesson keeps its deadline and follows a rising window before any walk", async () => {
  const { env, window, events, next, tasks, care, save } = fixture("floor");
  let now = Date.now();
  env.Date = class extends Date {
    static now() {
      return now;
    }
  };
  const book = care.begin(care.migrate(null), "cat", "chart").book;
  save(book);
  assert.equal(vm.runInContext("activityTimer.delay", env), 60000);
  window.pausePet();
  assert.equal(tasks.size, 0);
  now += 24000;
  await window.refreshPet();
  assert.equal(vm.runInContext("activityTimer.delay", env), 36000);
  env.companionRequest = async ({ op }) => {
    events.push(op);
    return { watchFloor: true, perched: true, lifted: true };
  };
  await next(vm.runInContext("supportTimer", env));
  assert.deepEqual(events, ["book", "book", "settle"]);
  assert.equal(vm.runInContext("perched && !!clearFun", env), true);
  assert.equal(vm.runInContext("supportTimer.delay", env), 28);
  window.pausePet();
  assert.equal(tasks.size, 0);
});

test("A fixed pet returns to its lesson after care and stops when the lesson is cancelled", async () => {
  const { care, save, env, events, tasks, window, next } = fixture("stay");
  const book = care.begin(care.migrate(null), "cat", "chart").book;
  save(book);
  window.speak(JSON.stringify({ state: "wash", text: "Bath" }));
  const after = care.use(book, "cat", "wash", Date.now()).book;
  save(after);
  assert.deepEqual(events, ["book", "wash"]);
  await next(vm.runInContext("activityTimer", env));
  assert.deepEqual(events, ["book", "wash", "book"]);
  assert.equal(vm.runInContext("taskEnd", env), book.routines.cat.task.end);
  const lesson = vm.runInContext("activityTimer", env);
  save(care.finish(after, "cat", false).book);
  assert(!tasks.has(lesson));
  assert.equal(vm.runInContext("!!clearFun", env), false);
  window.pausePet();
  assert.equal(tasks.size, 0);
});

test("Only a completed autonomous game can scout, with the original pet ID", async () => {
  const { next, events, prefs, care, save, nodes, env, pet, window } =
    fixture("stay");
  prefs.pet = true;
  await next();
  assert.deepEqual(events, ["ball"]);
  await next();
  assert.deepEqual(events, ["ball", "scout:cat"]);
  const { book, find } = care.scout(care.migrate(null), "cat");
  save(care.setPinned(book, "cat", find));
  assert.equal(nodes.get("pet-charm")["data-find"], find);
  await next();
  await next();
  assert.equal(events.filter((op) => op.startsWith("scout:")).length, 1);
  pet.oncontextmenu({ preventDefault() {} });
  save({ ...book, points: 12 });
  assert.equal(nodes.get("pet-charm")["data-find"], "");
  assert.equal(nodes.get("wallet").textContent, "积分 12");
  assert.equal(vm.runInContext("menu.hidden", env), false);
  window.pausePet();
});

test("Manual games, interruptions, switching pets and pending rewards never scout", async () => {
  const cases = ["manual", "alert", "hide", "switch", "disabled", "pending", "lesson"];
  for (const why of cases) {
    const { next, prefs, window, tasks, env, care, save, events } =
      fixture("stay");
    prefs.pet = true;
    if (why === "pending" || why === "lesson") {
      const start = Date.now() - (why === "pending" ? 61000 : 0);
      const book = care.begin(care.migrate(null), "cat", "chart", start).book;
      save(book);
      if (why === "lesson") {
        env.Date = class extends Date {
          static now() {
            return start + 60000;
          }
        };
      }
    }
    if (why === "manual")
      window.speak(JSON.stringify({ state: "ball", text: "Play" }));
    else if (why !== "lesson") await next();
    const finish = vm.runInContext("activityTimer", env);
    if (why === "alert") window.speak("Alert");
    if (why === "hide") window.pausePet();
    if (why === "switch") prefs.petId = "bird";
    if (why === "disabled") prefs.pet = false;
    if (why === "alert" || why === "hide") assert(!tasks.has(finish));
    else await next(finish);
    window.pausePet();
    assert.equal(tasks.size, 0);
    assert(!events.some((op) => op.startsWith("scout:")), why);
  }
});

function collection(f, keys) {
  const items = Object.fromEntries(
    keys.map((key, i) => [key, { count: 1, first: i + 1 }]),
  );
  f.prefs.pet = true;
  f.env.findLabels = Object.fromEntries(
    keys.map((key) => [key, ["玩具 " + key, "Toy " + key]]),
  );
  const book = {
    ...f.care.migrate(null),
    journals: { cat: { items } },
  };
  const plays = [];
  f.env.playFind = (host, key, options) => {
    assert.equal(host, f.pet);
    const play = { ...options, key, cancelled: false };
    plays.push(play);
    options.react("pet");
    const finish = f.env.setTimeout(options.done, 7000);
    return () => {
      play.cancelled = true;
      f.env.clearTimeout(finish);
    };
  };
  f.save(book);
  return { book, plays };
}

test("A fixed pet alternates collections and games, rotating through new special finds first", async () => {
  const f = fixture("stay");
  const [older, newest] = f.care.oddities.slice(-2);
  const { book, plays } = collection(f, [older, newest, "daisy", "ladybug"]);
  const reward = f.care.scout(book, "cat");
  const order = [
    newest, f.care.oddityFor(reward.find), older,
    reward.find, "ladybug", "daisy", newest,
  ];
  for (const [index, key] of order.entries()) {
    await f.next();
    assert.equal(plays.length, index + 1);
    assert.equal(plays[index].key, key);
    assert.equal(plays[index].auto, true);
    await f.next(); // Finished keepsakes never award another find.
    assert.equal(f.events.filter((s) => s === "scout:cat").length, Math.min(1, index));
    await f.next();
    assert(Object.hasOwn(vm.runInContext("Pastimes.games", f.env), f.events.at(-1)));
    await f.next();
    if (index === 0) {
      assert.equal(f.events.at(-1), "scout:cat");
      f.save(reward.book);
    }
  }
  assert.equal(f.walks.length, 0);
  f.window.pausePet();
  assert.equal(f.tasks.size, 0);
});

test("Manual keepsakes require the active pet's own find and work under reduced motion", async () => {
  const f = fixture("stay", true);
  const { book, plays } = collection(f, ["shell", "unknown"]);
  const show = f.window.takeOutFind;
  for (const id of ["unknown", "toString", "crab", null]) assert.equal(show(id), false);
  f.prefs.petId = "bird";
  assert.equal(show("shell"), false);
  delete f.prefs.petId;
  f.prefs.pet = false;
  assert.equal(show("shell"), false);
  f.prefs.pet = true;
  assert(show("shell"));
  const job = f.care.begin(book, "cat", "dock").book;
  f.save(job);
  assert(plays[0].cancelled);
  assert.equal(show("shell"), false);
  job.routines.cat.task.end = Date.now() - 1;
  f.save(job); // A completed shift still needs to be claimed.
  assert.equal(show("shell"), false);
  f.save(book);
  assert.equal(f.tasks.size, 0);
  assert.equal(show("shell"), true);
  assert.equal(show("shell"), false);
  assert.equal(plays.length, 2);
  assert.equal(plays[1].auto, false);
  await f.next();
  assert.equal(f.tasks.size, 0);
  assert.deepEqual(f.events, []);
  f.window.pausePet();
  assert.equal(show("shell"), false);
});

test("Lessons and care supersede keepsakes, and a stale completion cannot restart a paused pet", async () => {
  const f = fixture("stay");
  const { book, plays } = collection(f, ["shell"]);
  await f.next();
  f.save(f.care.begin(book, "cat", "chart").book);
  assert(plays[0].cancelled);
  assert.deepEqual(f.events, ["book"]);
  assert.equal(f.window.takeOutFind("shell"), false);
  f.save(book);
  assert(f.window.takeOutFind("shell"));
  f.window.speak(JSON.stringify({ state: "wash", text: "Bath" }));
  assert(plays[1].cancelled);
  assert.equal(f.window.takeOutFind("shell"), false);
  assert.equal(f.events.at(-1), "wash");
  f.window.pausePet();
  await f.window.refreshPet();
  assert(f.window.takeOutFind("shell"));
  f.window.pausePet();
  assert(plays[2].cancelled);
  plays[2].done();
  assert.equal(f.tasks.size, 0);
  assert(!f.events.includes("scout:cat"));
});

test("Keepsakes yield to walking and missing renderers fall back to games", async () => {
  const f = fixture("floor");
  const { plays } = collection(f, ["shell"]);
  let finish;
  f.env.companionRequest = ({ op }) => {
    assert.equal(op, "walk");
    return new Promise((resolve) => { finish = resolve; });
  };
  const walking = f.next();
  assert.equal(f.window.takeOutFind("shell"), false);
  finish({ perched: false });
  await walking;
  await f.next();
  assert.equal(plays[0].key, "shell");
  f.window.pausePet();
  assert(plays[0].cancelled);
  const fallback = fixture("stay");
  collection(fallback, ["shell"]);
  delete fallback.env.playFind;
  assert.equal(fallback.window.takeOutFind("shell"), false);
  await fallback.next();
  assert.deepEqual(fallback.events, ["ball"]);
});

test("The context menu lists only owned toys and starts a manual play after closing", () => {
  const f = fixture("stay");
  const open = () => f.pet.oncontextmenu({ preventDefault() {} });
  open();
  const toys = f.nodes.get("toys");
  assert(toys.hidden);
  const { plays } = collection(f, ["shell", "duck", "unknown"]);
  assert(!toys.hidden);
  toys.onclick();
  const box = f.nodes.get("toy-box"), grid = f.nodes.get("toy-grid");
  assert(!box.hidden);
  assert.equal(grid.children.length, 1);
  assert.equal(grid.children[0]["aria-label"], "玩具 duck");
  f.nodes.get("toy-return").onclick();
  assert(box.hidden);
  toys.onclick();
  f.nodes.get("toy-usual").onclick();
  assert.equal(grid.children.length, 1);
  assert.equal(grid.children[0].children[0].dataset.find, "shell");
  grid.children[0].onclick();
  assert(box.hidden && f.nodes.get("pet-menu").hidden);
  assert.equal(plays.length, 1);
  assert.equal(plays[0].key, "shell");
  assert.equal(plays[0].auto, false);
  f.window.pausePet();
  assert.equal(f.tasks.size, 0);
});

test("A lesson disables the open toy box and reopening the menu keeps the same timer", () => {
  const f = fixture("stay");
  const { book, plays } = collection(f, ["shell"]);
  const open = () => f.pet.oncontextmenu({ preventDefault() {} });
  open();
  f.nodes.get("toys").onclick();
  assert.equal(f.nodes.get("toy-odd").disabled, true);
  const stale = f.nodes.get("toy-grid").children[0];
  f.save(f.care.begin(book, "cat", "chart").book);
  assert(f.nodes.get("toy-box").hidden && f.nodes.get("toys").disabled);
  stale.onclick();
  f.nodes.get("back").onclick();
  const started = vm.runInContext("activityTimer", f.env);
  open();
  f.nodes.get("toys").onclick();
  assert(f.nodes.get("toy-box").hidden);
  f.nodes.get("back").onclick();
  assert.equal(vm.runInContext("activityTimer", f.env), started);
  assert.deepEqual(f.events, ["book"]);
  assert.equal(plays.length, 0);
  f.window.pausePet();
});

test("A rising window can pick up a playing pet from the floor without cancelling its game", async () => {
  const { env, window, events, next, tasks } = fixture("floor");
  env.companionRequest = async ({ op }) => {
    events.push(op);
    return {
      perched: op === "settle",
      watchFloor: true,
      lifted: op === "settle",
    };
  };
  await next();
  await next();
  await next();
  assert.deepEqual(events, ["walk", "ball", "settle"]);
  assert.equal(vm.runInContext("perched", env), true);
  assert.equal(vm.runInContext("!!clearFun", env), true);
  assert.equal(vm.runInContext("liftFrames", env), 5);
  window.pausePet();
  assert.equal(tasks.size, 0);
});
test("Climbing uses the pack pose if present and resists hover, but yields to pointer down", async () => {
  for (const [phase, custom] of [
    ["climb-left", false],
    ["climb-right", true],
  ]) {
    const { env, pet, window, next, tasks, events } = fixture("floor");
    const poses = [];
    env.mockPlayer = {
      meta: { states: { hang: {}, climb: custom ? {} : null } },
      play: (p) => poses.push(p),
      stop: () => {},
    };
    vm.runInContext("player=mockPlayer", env);
    let finish;
    env.companionRequest = async ({ op }) => {
      if (op === "walk") {
        window.gait(false, true);
        window.airborne(phase);
        return new Promise((r) => {
          finish = r;
        });
      }
      events.push(op);
    };
    const walking = next();
    pet.onpointerenter();
    assert.equal(env.document.body.dataset.air, phase);
    assert.equal(poses.at(-1), custom ? "climb" : "hang");
    pet.onpointerdown({ button: 0, screenX: 10, screenY: 10 });
    finish({ perched: true });
    await walking;
    assert.deepEqual(events, ["halt"]);
    assert.equal(env.document.body.dataset.air, undefined);
    window.pausePet();
    assert.equal(tasks.size, 0);
  }
});

test("Release carries native flick velocity through the apex and clears the pose on landing", async () => {
  const { pet, env, window } = fixture("stay");
  const labels = [],
    phases = [];
  pet.setAttribute = (key, value) => {
    if (key === "aria-label") labels.push(value);
  };
  window.__TAURI__.core.invoke = async () => [420, -840];
  let release;
  env.companionRequest = async (req) => {
    release = req;
    for (const phase of ["toss", "fall"]) {
      window.airborne(phase);
      phases.push(env.document.body.dataset.air);
    }
    return { perched: true };
  };
  pet.onpointerdown({ button: 0, screenX: 50, screenY: 180 });
  await pet.onpointermove({ screenX: 120, screenY: 40 });
  assert.deepEqual(release.velocity, [420, -840]);
  assert.equal(release.released, true);
  assert.equal(release.instant, false);
  assert.deepEqual(phases, ["toss", "fall"]);
  assert.match(labels.join(" "), /抛起中.*下落中.*窗沿/);
  assert.equal(env.document.body.dataset.air, undefined);
});
