"use strict";
const findLabels = {
  nuke: ["迷你核弹", "Mini nuke"],
  hole: ["袖珍黑洞", "Black hole"],
  ufo: ["小飞碟", "UFO"],
  duck: ["发条小鸭", "Wind-up duck"],
  ghost: ["幽灵罐头", "Canned ghost"],
  clock: ["逃跑闹钟", "Runaway clock"],
  egg: ["泡泡龙蛋", "Dragon egg"],
  glove: ["弹簧拳套", "Spring glove"],
  toast: ["彩虹吐司机", "Rainbow toast"],
  shell: ["贝壳", "Seashell"],
  crab: ["小螃蟹", "Crab"],
  starfish: ["海星", "Starfish"],
  daisy: ["雏菊", "Daisy"],
  cone: ["松果", "Pine cone"],
  ladybug: ["瓢虫", "Ladybug"],
  bottle: ["漂流瓶", "Bottle"],
  boat: ["小船", "Sailboat"],
  lighthouse: ["灯塔", "Lighthouse"],
};

// A toy stays inside the current room or the floating pet's own window.
// One animation owner per pet. No score, payment or care events are emitted.
function playFind(pet, key, { auto, react, done }) {
  const floating = pet.id === "sail",
    host = pet.parentElement;
  const reduce = matchMedia("(prefers-reduced-motion: reduce)");
  const chinese = (localStorage.getItem("language") || navigator.language).startsWith("zh");
  const label = chinese ? "点击、拖动或抛出" : "Click, drag or toss";
  const toy = document.createElement("button"),
    art = document.createElement("i");
  toy.type = "button";
  toy.className = "find-toy";
  toy.dataset.toy = key;
  toy.setAttribute("aria-label", findLabels[key][chinese ? 0 : 1] + " · " + label);
  toy.title = label;
  art.className = "find-art";
  art.dataset.find = key;
  toy.append(art);
  host.append(toy);
  if (!floating) {
    host.dataset.toy = key;
    host.dataset.autoplay = String(auto);
  }
  let frame,
    finishTimer,
    burstTimer,
    roundTimer,
    hand = null,
    release = false,
    closed = false;
  let effect, pose, spin, lift, rest, controls;
  let x,
    y,
    vx = 0,
    vy = 0,
    angle = 0,
    previous = 0;
  let width, height, size, floor, top, left, right;
  const bound = (v, a, b) => Math.min(b, Math.max(a, v));
  function measure() {
    width = host.clientWidth;
    height = floating ? window.innerHeight : host.clientHeight;
    size = toy.offsetWidth;
    left = size * 0.54;
    right = width - left;
    top = size * 0.52 + (floating ? 1 : 35);
    floor = Math.max(top, height - size * 0.53 - (floating ? 4 : 43));
    x = bound(x ?? Math.min(width * 0.73, width - size * 1.58), left, right);
    y = bound(y ?? floor, top, floor);
    paint();
  }
  function paint() {
    toy.style.transform = "translate3d(" + (x - size / 2) + "px," + (y - size / 2) + "px,0)";
    art.style.rotate = angle + "deg";
  }
  function clearEffect() {
    clearTimeout(burstTimer);
    effect?.();
    pose?.cancel();
    spin?.cancel();
    lift?.cancel();
    effect = null;
    delete toy.dataset.active;
  }
  function stop() {
    if (closed) return;
    closed = true;
    clearTimeout(finishTimer);
    clearTimeout(roundTimer);
    clearTimeout(rest);
    clearEffect();
    cancelAnimationFrame(frame);
    observer.disconnect();
    resize.disconnect();
    document.removeEventListener("keydown", onKey);
    document.removeEventListener("visibilitychange", onHidden);
    window.removeEventListener("blur", cancelDrag);
    toy.remove();
    controls?.remove();
    if (!floating) {
      delete host.dataset.toy;
      delete host.dataset.autoplay;
    }
  }
  function finish() {
    if (closed) return;
    stop();
    done();
  }
  function onHidden() {
    if (!floating && document.hidden) finish();
  }
  function onKey(e) {
    if (e.key === "Escape" && !document.querySelector("dialog[open]")) finish();
  }
  function putAwayLater() {
    clearTimeout(finishTimer);
    finishTimer = setTimeout(finish, auto ? 7500 : 24000);
  }
  function takeOver() {
    auto = false;
    if (!floating) host.dataset.autoplay = "false";
    clearTimeout(roundTimer);
    putAwayLater();
  }
  function burst() {
    if (closed) return;
    clearEffect();
    toy.dataset.active = "true";
    const layer = document.createElement("div");
    layer.className = "toy-burst";
    toy.append(layer);
    const cancel = findEffect(layer, key);
    effect = () => {
      cancel?.();
      layer.remove();
    };
    react(["nuke", "ufo", "ghost", "hole"].includes(key) ? "reply" : "success");
    const actor = pet.querySelector("canvas,svg");
    if (!reduce.matches) {
      const dx = bound(x - width / 2, -width * 0.23, width * 0.23);
      let move =
        "translate(" + dx * 0.22 + "px,-" + size * 0.3 + "px) rotate(" + (dx < 0 ? -9 : 9) + "deg)";
      if (key === "hole")
        move = "translate(" + dx * 0.83 + "px," + size * 0.35 + "px) rotate(35deg) scale(.54)";
      if (key === "ufo") move = "translateY(-" + size * 0.28 + "px) rotate(7deg) scale(.74)";
      if (key === "nuke" || key === "glove")
        move =
          "translate(" +
          -dx * 0.28 +
          "px,-" +
          size * 0.47 +
          "px) rotate(" +
          (dx < 0 ? 15 : -15) +
          "deg)";
      pose = actor?.animate(
        [{ transform: "none" }, { transform: move, offset: 0.38 }, { transform: "none" }],
        { duration: key === "ufo" || key === "hole" ? 1580 : 830, easing: "ease-in-out" },
      );
      spin = art.animate(
        [
          { transform: "scale(1)" },
          { transform: "scale(1.17,.8) rotate(-9deg)" },
          { transform: "scale(.95,1.1) rotate(8deg)" },
          { transform: "none" },
        ],
        { duration: 520, easing: "ease-out" },
      );
      if (key === "ufo") {
        const overhead =
          "translate3d(" + (width - size) / 2 + "px," + (floating ? 10 : 39) + "px,0)";
        lift = toy.animate(
          [
            { transform: toy.style.transform },
            { transform: overhead, offset: 0.24 },
            { transform: overhead, offset: 0.68 },
            { transform: toy.style.transform },
          ],
          { duration: 1640, easing: "ease-in-out" },
        );
      }
    }
    burstTimer = setTimeout(() => {
      clearEffect();
      react("idle");
    }, 1850);
  }
  function step(t) {
    if (closed || hand) return;
    let seconds = Math.min(0.06, Math.max(0, (t - previous) / 1000));
    previous = t;
    const gravity = height * 6.5;
    let impact = false;
    // Keep edge bounces and the first touchdown consistent across frame rates.
    while (seconds > 0) {
      const dt = Math.min(0.008, seconds);
      seconds -= dt;
      x += vx * dt;
      y += vy * dt + (gravity * dt * dt) / 2;
      vy += gravity * dt;
      if (x < left || x > right) {
        x = bound(x, left, right);
        vx *= -0.65;
      }
      if (y < top) {
        y = top;
        vy = Math.abs(vy) * 0.42;
      }
      if (y >= floor) {
        impact = true;
        y = floor;
        vy = Math.abs(vy) > height * 0.42 ? -Math.abs(vy) * 0.4 : 0;
        vx *= Math.pow(0.08, dt);
      }
    }
    if (impact && release) {
      release = false;
      burst();
    }
    angle = bound(vx * 0.055, -32, 32);
    if (y === floor && vy === 0 && Math.abs(vx) < 6) {
      vx = angle = 0;
      paint();
      return;
    }
    paint();
    frame = requestAnimationFrame(step);
  }
  function toss(dx, dy) {
    cancelAnimationFrame(frame);
    clearEffect();
    if (reduce.matches) {
      angle = 0;
      x = bound(x + dx * 0.2, left, right);
      y = floor;
      paint();
      burst();
      return;
    }
    vx = bound(dx, -width * 3, width * 3);
    vy = bound(dy, -height * 3.5, height * 3.5);
    previous = performance.now();
    release = true;
    frame = requestAnimationFrame(step);
  }
  function bat() {
    if (closed || hand) return;
    react("pet");
    toss((x > width / 2 ? -1 : 1) * width * 0.72, -height * 1.8);
  }
  function cancelDrag() {
    if (!hand) return;
    hand = null;
    toy.removeAttribute("data-held");
    putAwayLater();
    toss(0, 0);
  }
  toy.onpointerdown = (e) => {
    if (e.button !== 0 || hand) return;
    takeOver();
    clearTimeout(finishTimer);
    cancelAnimationFrame(frame);
    if (lift) {
      const r = toy.getBoundingClientRect(),
        h = host.getBoundingClientRect();
      x = r.left - h.left + size / 2;
      y = r.top - h.top + size / 2;
    }
    clearEffect();
    toy.setPointerCapture(e.pointerId);
    hand = { id: e.pointerId, cx: e.clientX, cy: e.clientY, x, y, last: e.timeStamp, moved: false };
    toy.dataset.held = "true";
    vx = vy = angle = 0;
    react("pet");
    paint();
  };
  toy.onpointermove = (e) => {
    if (!hand || hand.id !== e.pointerId) return;
    const dx = e.clientX - hand.cx,
      dy = e.clientY - hand.cy;
    if (!hand.moved && Math.hypot(dx, dy) < 4) return;
    hand.moved = true;
    const nowX = bound(hand.x + dx, left, right),
      nowY = bound(hand.y + dy, top, floor);
    const dt = Math.max(0.008, (e.timeStamp - hand.last) / 1000);
    vx = (nowX - x) / dt;
    vy = (nowY - y) / dt;
    hand.last = e.timeStamp;
    x = nowX;
    y = nowY;
    paint();
  };
  toy.onpointerup = (e) => {
    if (!hand || e.pointerId !== hand.id) return;
    const { last, moved } = hand;
    hand = null;
    toy.removeAttribute("data-held");
    putAwayLater();
    if (!moved) {
      burst();
      return;
    }
    if (e.timeStamp - last > 85) vx = vy = 0;
    toss(vx, vy);
  };
  toy.onpointercancel = toy.onlostpointercapture = cancelDrag;
  toy.onclick = (e) => {
    if (e.detail === 0 && !hand) {
      takeOver();
      burst();
    }
  };
  toy.onkeydown = (e) => {
    if (!["ArrowLeft", "ArrowRight", "ArrowUp", "ArrowDown"].includes(e.key)) return;
    e.preventDefault();
    e.stopPropagation();
    takeOver();
    toss(
      e.key === "ArrowRight" ? width * 0.72 : e.key === "ArrowLeft" ? -width * 0.72 : 0,
      e.key === "ArrowDown" ? 0 : -height * 2,
    );
  };
  if (!floating) {
    controls = document.createElement("div");
    controls.className = "find-controls";
    const text = document.createElement("span"),
      close = document.createElement("button");
    text.textContent = findName(key) + " · " + label;
    close.type = "button";
    close.textContent = chinese ? "收好" : "Put away";
    close.onclick = finish;
    controls.append(text, close);
    host.append(controls);
  }
  const observer = new MutationObserver(() => {
    if (!pet.isConnected || !toy.isConnected) stop();
  });
  observer.observe(floating ? host : document.getElementById("workspace"), {
    childList: true,
    subtree: false,
  });
  const resize = new ResizeObserver(measure);
  resize.observe(host);
  document.addEventListener("keydown", onKey);
  document.addEventListener("visibilitychange", onHidden);
  window.addEventListener("blur", cancelDrag);
  measure();
  putAwayLater();
  if (auto) {
    rest = setTimeout(() => {
      if (auto) bat();
    }, 360);
    roundTimer = setTimeout(bat, 3750);
  } else {
    toy.focus({ preventScroll: true });
    burst();
  }
  return stop;
}
