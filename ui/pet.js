"use strict";
const pet = document.getElementById("sail"),
  bubble = document.getElementById("bubble"),
  cat = pet.querySelector("svg"),
  menu = document.getElementById("pet-menu"),
  toys = document.getElementById("toys"),
  toyBox = document.getElementById("toy-box"),
  toyGrid = document.getElementById("toy-grid");
const send = (action, text = "") =>
  window.__TAURI__.core.invoke("desktop", { action, text });
const reduced = matchMedia("(prefers-reduced-motion: reduce)");
let hide,
  origin,
  player,
  timer,
  mode,
  petId,
  active = false,
  walking = false,
  generation = 0;
const resting = () =>
  document.body.classList.contains("pinned") ? "hang" : "idle";
const cn = () =>
  (localStorage.getItem("language") || navigator.language).startsWith("zh");
function idle() {
  delete document.body.dataset.stride;
  pet.setAttribute(
    "aria-label",
    perched
      ? cn()
        ? "Turnraft · 窗沿"
        : "Turnraft · On a window"
      : "Turnraft",
  );
  if (!document.body.dataset.mood) player?.play(resting());
}
let clearFun,
  activityTimer,
  taskEnd,
  previous = "",
  heading = -1,
  walkNext = false;
function stopPlay() {
  clearTimeout(activityTimer);
  taskEnd = undefined;
  if (clearFun) {
    const stop = clearFun;
    clearFun = null;
    stop();
    idle();
  }
}
// Between walks, sample more often while a window is carrying the pet.
// The native motion loop handles collisions during walks, climbs and falls.
let perched = false,
  watchFloor = false,
  liftFrames = 0,
  supportTimer,
  dragging = false,
  moving = false,
  trip = 0;
function watchSupport() {
  clearTimeout(supportTimer);
  if (
    !active ||
    mode !== "floor" ||
    (!perched && !watchFloor) ||
    dragging ||
    moving
  )
    return;
  supportTimer = setTimeout(
    () => {
      if (!origin && menu.hidden) return movePet({ op: "settle" }, true);
      else watchSupport();
    },
    liftFrames > 0 ? 28 : perched ? 110 : 220,
  );
}
window.airborne = (phase) => {
  if (!active || !moving || mode !== "floor") return;
  stopPlay();
  clearTimeout(timer);
  delete document.body.dataset.stride;
  document.body.dataset.air = phase;
  const sliding = phase === "slide-left" || phase === "slide-right";
  const climbing = phase === "climb-left" || phase === "climb-right";
  const label =
    phase === "toss"
      ? ["抛起中", "Tossed"]
      : climbing
        ? ["沿窗攀爬", "Climbing a window"]
        : sliding
          ? ["沿窗下滑", "Sliding down a window"]
          : phase === "jump"
            ? ["跳上窗沿", "Jumping"]
            : ["下落中", "Falling"];
  pet.setAttribute("aria-label", "Turnraft · " + label[cn() ? 0 : 1]);
  if (player && !document.body.dataset.mood) {
    const pose =
      climbing && player.meta.states.climb
        ? "climb"
        : (sliding || climbing) && player.meta.states.hang
          ? "hang"
          : phase === "jump" || phase === "toss"
            ? "success"
            : "pet";
    player.play(pose);
  }
};
async function movePet(request, check = false) {
  const token = ++trip;
  clearTimeout(supportTimer);
  moving = true;
  walking = request.op === "walk";
  try {
    const result = await companionRequest({
      ...request,
      instant: reduced.matches,
    });
    if (token !== trip) return;
    perched = !!result?.perched;
    if (!result?.unavailable) watchFloor = !!result?.watchFloor;
    liftFrames = result?.lifted ? 5 : Math.max(0, liftFrames - 1);
    if (result?.lifted && !clearFun && !document.body.dataset.mood) idle();
    if (result?.unavailable) {
      moving = false;
      window.speak(
        cn()
          ? "找不到窗沿，试试把窗口往下移"
          : "Move a window down to make room",
      );
      return;
    }
  } catch (e) {
    console.warn(String(e));
  } finally {
    if (token === trip) {
      const landed = !!document.body.dataset.air;
      moving = walking = false;
      delete document.body.dataset.air;
      if (!check || landed) {
        idle();
        if (landed && !reduced.matches) {
          pet.animate(
            [
              { transform: "scale(1.08,0.88)" },
              { transform: "scale(0.97,1.04)" },
              { transform: "none" },
            ],
            { duration: 240, easing: "ease-out" },
          );
        }
        if (landed || request.op !== "walk") walkNext = true;
        schedule(landed || request.op !== "walk");
      }
      watchSupport();
    }
  }
}
function halt() {
  clearTimeout(timer);
  stopPlay();
  if (moving) {
    trip++;
    if (active && mode === "floor" && (document.body.dataset.air || !walking))
      perched = true;
    delete document.body.dataset.air;
    moving = walking = false;
    companionRequest({ op: "halt" }).catch(() => {});
    idle();
    watchSupport();
  }
}
function available(allowReduced = false) {
  return (
    active &&
    (allowReduced || !reduced.matches) &&
    !dragging &&
    !origin &&
    menu.hidden &&
    !document.body.dataset.mood
  );
}
function showingPet(id) {
  const prefs = JSON.parse(localStorage.getItem("desk-options") || "{}");
  return prefs.pet && prefs.petMode !== "menu" && (prefs.petId || "cat") === id;
}
// Keep the rotation local to the floating pet. Handling a keepsake never
// spends points, records a game or awards another find.
let findTurn = true;
const findHistory = [];
function nextFind(book) {
  if (book.routines?.[petId]?.task) return;
  const items = PetCare.journal(book, petId).items;
  // Unseen finds sort first (-1), then the least recently displayed.
  return Object.keys(items)
    .filter((key) => PetCare.ownsFind(book, petId, key))
    .sort(
      (a, b) =>
        findHistory.indexOf(a) - findHistory.indexOf(b) ||
        Number(PetCare.isSpecial(b)) - Number(PetCare.isSpecial(a)) ||
        items[b].first - items[a].first,
    )[0];
}
function showFind(key, auto) {
  let cancel;
  const stop = () => cancel?.();
  clearFun = stop;
  try {
    cancel = playFind(pet, key, {
      auto,
      react: (pose) => {
        if (clearFun === stop) player?.play(pose);
      },
      done: () => {
        if (clearFun !== stop) return;
        clearFun = null;
        idle();
        schedule();
      },
    });
  } catch (error) {
    console.warn(String(error));
  }
  if (typeof cancel !== "function") {
    if (clearFun === stop) clearFun = null;
    return false;
  }
  if (clearFun === stop) clearTimeout(timer);
  return true;
}
window.takeOutFind = (key) => {
  if (
    typeof playFind !== "function" ||
    typeof key !== "string" ||
    !available(true) ||
    moving ||
    clearFun ||
    !showingPet(petId)
  )
    return false;
  const book = PetCare.read();
  if (book.routines?.[petId]?.task || !PetCare.ownsFind(book, petId, key))
    return false;
  return showFind(key, false);
};
function playHere(key, { end, scoutId } = {}) {
  previous = key;
  taskEnd = end;
  clearFun = Pastimes.show(pet, key);
  player?.play(Pastimes.poses[key]);
  pet.setAttribute(
    "aria-label",
    "Turnraft · " + Pastimes.names[key][cn() ? 0 : 1],
  );
  activityTimer = setTimeout(
    () => {
      stopPlay();
      schedule();
      // Only uninterrupted autonomous games can find a souvenir. The main
      // window owns the ledger and checks the current pet and daily limit again.
      if (!scoutId || !available()) return;
      if (showingPet(scoutId) && PetCare.canScout(PetCare.read(), scoutId))
        send("scout", scoutId).catch(() => {});
    },
    end ? Math.max(0, end - Date.now()) : Pastimes.duration(key),
  );
}
function resumeTask(book, expected) {
  const prop = PetCare.occupation(book, petId);
  if (!prop || (expected && prop !== expected)) return false;
  const end = book.routines[petId].task.end;
  if (end !== taskEnd || previous !== prop) {
    halt();
    playHere(prop, { end });
  }
  return true;
}
const mobile = () => mode === "free" || mode === "floor";
function schedule(soon = false) {
  clearTimeout(timer);
  if (!available() || walking || clearFun) return;
  if (!document.body.dataset.air && resumeTask(PetCare.read())) return;
  timer = setTimeout(
    async () => {
      if (!available() || clearFun) return;
      if (moving) {
        schedule(true);
        return;
      }
      const book = PetCare.read();
      const id = petId;
      if (resumeTask(book)) return;
      if (!mobile() || !walkNext || pet.matches(":hover")) {
        walkNext = true;
        if (findTurn && typeof playFind === "function" && showingPet(id)) {
          const key = nextFind(book);
          if (key && showFind(key, true)) {
            const index = findHistory.indexOf(key);
            if (index >= 0) findHistory.splice(index, 1);
            findHistory.push(key);
            findTurn = false;
            return;
          }
        }
        findTurn = true;
        const pool = PetCare.activities(book, id);
        const status = PetCare.status(book, id, Date.now());
        if (status.food < 30) pool.push("nap", "book");
        if (status.mood < 40) pool.push("music", "ball");
        const choices = pool.filter((key) => key !== previous);
        playHere(
          !previous
            ? "ball"
            : choices[Math.floor(Math.random() * choices.length)],
          { scoutId: id },
        );
        return;
      }
      walkNext = false;
      const floor = mode === "floor";
      const dx = floor
        ? heading * (300 + Math.random() * 120)
        : (Math.random() > 0.5 ? 1 : -1) * (170 + Math.random() * 240);
      const dy = floor ? 0 : (Math.random() - 0.5) * 360;
      const { agility } = PetCare.status(book, id, Date.now()).stats;
      await movePet({
        op: "walk",
        dx,
        dy,
        speedBonus: agility * PetCare.percentPerPoint,
      });
    },
    mode === "floor"
      ? soon
        ? 550
        : 1050 + Math.random() * 1100
      : soon
        ? 1400
        : 3000 + Math.random() * 4000,
  );
}
window.gait = (left, onWindow = false) => {
  if (!walking || !available() || !mobile() || pet.matches(":hover")) {
    halt();
    schedule();
    return;
  }
  pet.setAttribute(
    "aria-label",
    onWindow
      ? cn()
        ? "Turnraft · 窗沿散步"
        : "Turnraft · Walking on a window"
      : cn()
        ? "Turnraft · 散步中"
        : "Turnraft · Walking",
  );
  heading = left ? -1 : 1;
  document.body.dataset.stride = left ? "left" : "right";
  player?.play(left ? "walkLeft" : "walk");
};
function react(state, time) {
  halt();
  clearTimeout(hide);
  player?.play(state);
  document.body.dataset.mood = state;
  hide = setTimeout(() => {
    bubble.hidden = true;
    delete document.body.dataset.mood;
    idle();
    schedule();
  }, time);
}
window.speak = (value) => {
  if (!active) return;
  let message = { text: value, state: "reply" };
  if (typeof value === "string" && value.startsWith("{")) {
    try {
      message = JSON.parse(value);
    } catch {}
  }
  const ticket =
    typeof message.route === "string"
      ? /^reply:([0-9a-f]{32})$/.exec(message.route)?.[1]
      : null;
  const route = ticket
    ? "open-reply"
    : ["focus", "attributes"].includes(message.route)
      ? message.route
      : null;
  bubble.setAttribute("role", route ? "button" : "status");
  bubble.tabIndex = route ? 0 : -1;
  bubble.title = ticket
    ? cn()
      ? "查看会话"
      : "Open chat"
    : route === "attributes"
      ? cn()
        ? "查看桌宠"
        : "Visit pet"
      : route
        ? cn()
          ? "查看消息"
          : "Open inbox"
        : "";
  bubble.setAttribute(
    "aria-label",
    [message.text, bubble.title].filter(Boolean).join(" · "),
  );
  const activate = () => {
    if (bubble.hidden) return;
    if (ticket) bubble.hidden = true;
    send(route, ticket || "").catch(() => {});
  };
  bubble.onclick = route ? activate : null;
  bubble.onkeydown = route
    ? (e) => {
        if (e.key === "Enter" || e.key === " ") {
          e.preventDefault();
          activate();
        }
      }
    : null;
  bubble.textContent = message.text;
  bubble.hidden = !message.text;
  if (Object.hasOwn(Pastimes.names, message.state)) {
    halt();
    clearTimeout(hide);
    delete document.body.dataset.mood;
    bubble.hidden = !message.text;
    if (!resumeTask(PetCare.read(), message.state)) playHere(message.state);
    hide = setTimeout(() => {
      bubble.hidden = true;
    }, 2600);
  } else react(message.state, message.state === "work" ? 30000 : 4800);
};
window.pausePet = () => {
  active = false;
  perched = dragging = watchFloor = false;
  liftFrames = 0;
  clearTimeout(supportTimer);
  generation++;
  halt();
  clearTimeout(hide);
  origin = null;
  toyBox.hidden = menu.hidden = bubble.hidden = true;
  delete document.body.dataset.mood;
  player?.stop();
};
function wearCharm(book = PetCare.read()) {
  const charm = document.getElementById("pet-charm");
  charm.setAttribute("data-charm", PetCare.wishes(book, petId).charm);
  charm.setAttribute("data-find", PetCare.journal(book, petId).pinned || "");
}
window.addEventListener("storage", (e) => {
  if (!active || e.key !== PetCare.key) return;
  const book = PetCare.read();
  wearCharm(book);
  if (!menu.hidden) renderMenu(book);
  // A care update or a different pet's activity must not interrupt a bath.
  const before = e.oldValue && JSON.parse(e.oldValue)?.routines?.[petId]?.task;
  const after = book.routines?.[petId]?.task;
  if (
    before?.start === after?.start &&
    before?.key === after?.key &&
    before?.end === after?.end
  )
    return;
  if ((taskEnd && taskEnd !== after?.end) || (reduced.matches && after))
    stopPlay();
  if (available() && !document.body.dataset.air && !resumeTask(book))
    schedule(true);
});
window.refreshPet = async () => {
  window.pausePet();
  const epoch = generation;
  const prefs = JSON.parse(localStorage.getItem("desk-options") || "{}");
  if (petId !== (prefs.petId || "cat")) {
    petId = prefs.petId || "cat";
    findTurn = true;
    findHistory.length = 0;
  }
  mode = prefs.petMode || "floor";
  heading = -1;
  walkNext = mode === "floor";
  document.body.classList.toggle("grounded", mode === "floor");
  previous = "";
  document.body.classList.toggle("pinned", ["badge", "notch"].includes(mode));
  pet.title = cn()
    ? "向上或斜着甩出，停稳松手自然落下，贴近窗边可滑下，Shift 拖动固定，右键喂养或跳上窗沿"
    : "Flick to toss · Pause to drop · Drag beside an edge to slide · Shift-drag to pin · Right-click for care or jump";
  try {
    const next =
      prefs.petId && prefs.petId !== "cat"
        ? await spritePlayer(prefs.petId)
        : null;
    if (generation !== epoch) {
      next?.stop();
      return;
    }
    player = next;
    pet.replaceChildren(player?.canvas || cat);
    active = true;
    wearCharm();
    idle();
    schedule(true);
    // A pet that is already studying may not walk for several minutes.
    // Probe the floor independently, then follow the native watchFloor flag.
    watchFloor = mode === "floor";
    watchSupport();
  } catch {
    if (epoch === generation) {
      active = true;
      player = null;
      pet.replaceChildren(cat);
      window.speak(cn() ? "角色不可用，请重新选择" : "Reselect your pet");
    }
  }
};
function closeMenu() {
  if (menu.hidden) return;
  toyBox.hidden = menu.hidden = true;
  schedule(true);
}
function openMenu(e) {
  e.preventDefault();
  origin = null;
  if (!taskEnd) halt();
  toyBox.hidden = true;
  renderMenu(PetCare.read());
  menu.hidden = false;
}
let oddPage = true;
function renderToyBox(book) {
  const keys =
    typeof playFind === "function" && typeof findLabels !== "undefined"
      ? Object.keys(findLabels).filter((k) => PetCare.ownsFind(book, petId, k))
      : [];
  toys.hidden = !keys.length;
  toys.disabled = !!book.routines?.[petId]?.task;
  toys.textContent = cn() ? "玩具箱" : "Toys";
  toys.title = toys.disabled
    ? cn()
      ? "活动结束并领取后可玩"
      : "Collect the activity reward first"
    : toys.textContent;
  if (toys.disabled || toys.hidden) toyBox.hidden = true;
  if (toyBox.hidden) return;
  const onPage = (k) => PetCare.isSpecial(k) === oddPage;
  if (!keys.some(onPage)) oddPage = !oddPage;
  toyBox.setAttribute("aria-label", toys.textContent);
  document
    .getElementById("toy-return")
    .setAttribute("aria-label", cn() ? "返回" : "Back");
  for (const [id, odd, label] of [
    ["toy-odd", true, cn() ? "奇物" : "Oddities"],
    ["toy-usual", false, cn() ? "收藏" : "Finds"],
  ]) {
    const tab = document.getElementById(id);
    tab.textContent = label;
    tab.disabled = !keys.some((k) => PetCare.isSpecial(k) === odd);
    tab.setAttribute("aria-pressed", String(oddPage === odd));
    tab.onclick = () => {
      oddPage = odd;
      renderToyBox(PetCare.read());
    };
  }
  toyGrid.replaceChildren();
  for (const key of keys.filter(onPage)) {
    const b = document.createElement("button");
    b.title = findLabels[key][cn() ? 0 : 1];
    b.setAttribute("aria-label", b.title);
    const art = document.createElement("i");
    art.className = "find-art";
    art.dataset.find = key;
    b.append(art);
    b.onclick = () => {
      if (menu.hidden || toyBox.hidden || !b.isConnected) return;
      closeMenu();
      window.takeOutFind(key);
    };
    toyGrid.append(b);
  }
}
toys.onclick = () => {
  if (menu.hidden || toys.disabled || toys.hidden) return;
  oddPage = true;
  toyBox.hidden = false;
  renderToyBox(PetCare.read());
  toyGrid.querySelector("button")?.focus();
};
document.getElementById("toy-return").onclick = () => {
  toyBox.hidden = true;
  toys.focus();
};
function renderMenu(wallet) {
  const primary = mobile() ? "stay" : "floor";
  const secondary = mode === "free" ? "floor" : "free";
  document.getElementById("wallet").textContent =
    (cn() ? "积分 " : "Points ") + PetCare.balance(wallet).toLocaleString();
  const current = PetCare.status(wallet, petId, Date.now());
  const levelButton = document.getElementById("level");
  const growth = PetCare.progress(current);
  levelButton.textContent =
    "Lv. " + growth.level + (growth.available ? " +" + growth.available : "");
  levelButton.title = cn() ? "成长属性" : "Attributes";
  levelButton.onclick = () => {
    closeMenu();
    send("attributes");
  };
  const labels = {
    snack: ["小鱼干", "Fish"],
    meal: ["饭团", "Rice"],
    wash: ["洗澡", "Bath"],
    play: ["陪玩", "Play"],
    stay: ["待在这里", "Stay here"],
    floor: ["贴地散步", "Floor walk"],
    free: ["自由散步", "Roam"],
  };
  for (const button of menu.querySelectorAll("[data-key]")) {
    const key = button.dataset.key;
    const placement =
      key === "place" ? primary : key === "other" ? secondary : null;
    const cost = placement ? 0 : PetCare.price(wallet, current, key);
    button.textContent =
      labels[placement || key][cn() ? 0 : 1] + (cost ? " −" + cost : "");
    button.onclick = () => {
      closeMenu();
      send("quick", placement || key);
    };
  }
  const jump = document.getElementById("jump");
  renderToyBox(wallet);
  jump.hidden = mode !== "floor";
  jump.textContent = cn()
    ? "跳上窗沿"
    : toys.hidden
      ? "Jump onto a window"
      : "Jump up";
  jump.onclick = () => {
    closeMenu();
    halt();
    movePet({ op: "jump" });
  };
}
pet.oncontextmenu = openMenu;
menu.oncontextmenu = (e) => e.preventDefault();
document.getElementById("back").onclick = closeMenu;
window.addEventListener("blur", closeMenu);
document.addEventListener("keydown", (e) => {
  if (e.key === "Escape") closeMenu();
});
reduced.onchange = () => {
  halt();
  idle();
  schedule();
};
pet.onpointerenter = () => {
  if (walking && !document.body.dataset.air) {
    halt();
    schedule();
  }
};
pet.onpointerleave = () => schedule();
pet.onpointerdown = (e) => {
  if (e.button !== 0 || e.ctrlKey) return;
  halt();
  origin = [e.screenX, e.screenY];
  pet.setPointerCapture(e.pointerId);
};
pet.onpointermove = async (e) => {
  if (origin && Math.hypot(e.screenX - origin[0], e.screenY - origin[1]) > 4) {
    origin = null;
    const epoch = generation;
    dragging = true;
    perched = false;
    clearTimeout(supportTimer);
    mode = e.shiftKey ? "stay" : "floor";
    document.body.classList.remove("pinned");
    document.body.classList.toggle("grounded", mode === "floor");
    idle();
    let velocity;
    try {
      const release = await send("drag", mode);
      if (Array.isArray(release)) velocity = release;
    } catch (err) {
      console.warn(String(err));
    } finally {
      if (epoch === generation) {
        dragging = false;
        if (mode === "floor")
          await movePet({ op: "settle", released: true, velocity });
        else schedule(true);
      }
    }
  }
};
pet.onpointerup = () => {
  if (origin) {
    bubble.hidden = true;
    react("pet", 2000);
  }
  origin = null;
  schedule();
};
pet.ondblclick = () => send("focus");
pet.onpointercancel = () => {
  origin = null;
  schedule();
};
pet.onkeydown = (e) => {
  if (e.key === "Enter" || e.key === " ") send("focus");
  if (e.key === "ContextMenu" || (e.key === "F10" && e.shiftKey)) openMenu(e);
};
document.getElementById("dismiss").onclick = () => send("hide");
window.refreshPet();
