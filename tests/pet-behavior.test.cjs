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
    nodes = new Map();
  const document = {
    addEventListener: noop,
    body: {
      dataset: {},
      classList: { contains: () => false, toggle: noop, remove: noop },
    },
    getElementById(id) {
      if (!nodes.has(id))
        nodes.set(id, {
          querySelector: noop,
          replaceChildren: noop,
          setAttribute: noop,
          matches: () => false,
          setPointerCapture: noop,
          animate: noop,
        });
      return nodes.get(id);
    },
  };
  const window = {
    addEventListener: noop,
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
    setTimeout(fn) {
      tasks.add(fn);
      return fn;
    },
    clearTimeout: (fn) => tasks.delete(fn),
    localStorage: {
      getItem: (key) =>
        key === "desk-options" ? JSON.stringify({ petMode: mode }) : null,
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
  async function next() {
    const [fn] = tasks;
    assert.ok(fn, "expected a scheduled action");
    tasks.delete(fn);
    await fn();
  }
  return { events, tasks, next, window, walks, pet: nodes.get("sail"), env };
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
  assert.equal(fixture("floor", true).tasks.size, 0);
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
  assert.equal(tasks.size, 1);
  window.pausePet();
  assert.equal(tasks.size, 0);
});

test("Study takes priority over walks until the deadline, then roaming resumes", async () => {
  const { env, next, events } = fixture("floor");
  const care = vm.runInContext("PetCare", env);
  const book = care.begin(care.migrate(null), "cat", "chart").book;
  env.localStorage.getItem = (k) =>
    k === care.key ? JSON.stringify(book) : null;
  await next();
  assert.deepEqual(events, ["book"]);
  book.routines.cat.task.end = Date.now() - 1;
  await next();
  await next();
  assert.deepEqual(events, ["book", "walk"]);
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
