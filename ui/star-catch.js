"use strict";

function starButton(item, stage) {
  const label = txt("接星星", "Catch stars");
  const busy = txt(
    "请先完成或取消当前活动",
    "Collect or cancel the current activity first",
  );
  const launch = button(label, async () => {
    if (PetCare.routineStatus(ledger(), item.id).task) return feedback(busy);
    const sprite = await spritePlayer(item.id);
    if (!launch.isConnected || document.querySelector("dialog[open]")) {
      sprite.stop();
      return;
    }
    if (PetCare.routineStatus(ledger(), item.id).task) {
      sprite.stop();
      return feedback(busy);
    }
    const game = el("dialog", "star-catch");
    game.setAttribute("aria-label", label);
    const header = el("header"),
      exit = action("", "star-exit", () => game.close());
    exit.append(icon("dismissImage"));
    exit.title = txt("退出游戏 (Esc)", "Exit game (Esc)");
    exit.setAttribute("aria-label", exit.title);
    const best = el("span", "star-best");
    header.append(
      el("strong", "", label),
      el("span", "star-name", item.name),
      best,
      exit,
    );
    const field = el("div", "star-field"),
      actor = el("div", "star-actor");
    field.dataset.place = stage.dataset.scene;
    actor.append(sprite.canvas);
    const trail = el("div", "star-trail"),
      score = el("strong"),
      marks = el("div");
    marks.setAttribute("aria-hidden", "true");
    for (let i = 0; i < PetCare.starCount; i++) marks.append(el("i"));
    trail.append(marks, score);
    const footer = el("div", "star-footer"),
      status = el("span", "star-status");
    status.setAttribute("role", "status");
    const start = action("", "primary", begin);
    const pause = action(txt("暂停", "Pause"), "secondary", suspend);
    pause.hidden = true;
    const modes = el("div", "segments star-modes");
    const reduced = matchMedia("(prefers-reduced-motion: reduce)");
    let mode = reduced.matches ? "relaxed" : "timed";
    for (const [key, name] of [
      ["timed", txt("挑战", "Timed")],
      ["relaxed", txt("悠闲", "Untimed")],
    ]) {
      const b = choice(name, false, () => {
        mode = key;
        updateMode();
      });
      b.dataset.mode = key;
      modes.append(b);
    }
    footer.append(status, modes, start, pause);
    const lanes = Array.from({ length: 3 }, (_, i) => {
      const lane = action("", "star-lane", () => choose(i));
      lane.dataset.lane = i + 1;
      lane.setAttribute("aria-label", txt("位置 ", "Lane ") + (i + 1));
      lane.append(el("i", "star-drop"), el("kbd", "", i + 1));
      return lane;
    });
    field.append(...lanes, actor, trail);
    game.append(header, field, footer);
    document.body.append(game);
    let step = "ready",
      hits = [],
      target,
      remaining,
      until,
      timer,
      stopProps;
    function updateMode() {
      for (const b of modes.children)
        b.setAttribute("aria-pressed", String(b.dataset.mode === mode));
      best.textContent =
        txt("最佳 ", "Best ") +
        (ledger().starRecords?.[item.id]?.[mode] || 0) +
        " / " +
        PetCare.starCount;
    }
    function updateTrail() {
      score.textContent =
        txt("接住 ", "Caught ") +
        hits.filter(Boolean).length +
        " / " +
        PetCare.starCount;
      Array.from(marks.children).forEach((mark, index) => {
        mark.className =
          index < hits.length ? (hits[index] ? "caught" : "missed") : "";
      });
    }
    function phase(value) {
      game.dataset.step = step = value;
      const active = value === "fall" || value === "settle";
      start.hidden = active;
      pause.hidden = !active;
      modes.hidden = active || value === "paused";
      for (const lane of lanes) {
        lane.tabIndex = active ? 0 : -1;
        lane.setAttribute("aria-disabled", String(value !== "fall"));
      }
    }
    function position(index) {
      actor.style.left = ((index + 0.5) * 100) / 3 + "%";
    }
    function begin() {
      if (step === "paused") {
        fall();
      } else {
        stopProps?.();
        hits = [];
        updateTrail();
        next();
      }
      lanes[1].focus({ preventScroll: true });
    }
    function next() {
      const prev = target;
      target = Math.floor(Math.random() * 3);
      if (target === prev)
        target = (target + 1 + Math.floor(Math.random() * 2)) % 3;
      remaining = 2200 - 140 * hits.length;
      fall();
    }
    function fall() {
      phase("fall");
      actor.removeAttribute("data-result");
      sprite.play("idle");
      status.textContent =
        txt("第 ", "Star ") +
        (hits.length + 1) +
        " / " +
        PetCare.starCount +
        " · " +
        txt("点亮起的位置，或按 ", "Click the lit lane or press ") +
        (target + 1);
      const lane = lanes[target];
      lane.dataset.lit = "true";
      lane.setAttribute(
        "aria-label",
        txt("星星在位置 ", "Star in lane ") + (target + 1),
      );
      if (mode === "timed") {
        lane.style.setProperty("--fall-time", remaining + "ms");
        until = performance.now() + remaining;
        timer = setTimeout(() => choose(-1), remaining);
      }
      game.dataset.pace = mode;
    }
    function clearTarget() {
      clearTimeout(timer);
      delete lanes[target].dataset.lit;
      lanes[target].setAttribute(
        "aria-label",
        txt("位置 ", "Lane ") + (target + 1),
      );
    }
    function suspend() {
      if (step !== "fall" && step !== "settle") return;
      if (step === "settle") {
        clearTimeout(timer);
        next();
      }
      clearTarget();
      remaining = Math.max(300, until - performance.now());
      phase("paused");
      sprite.play("idle");
      start.textContent = txt("继续", "Resume");
      status.textContent = txt("已暂停", "Paused");
      start.focus({ preventScroll: true });
    }
    function choose(index) {
      if (step !== "fall" || !game.open) return;
      clearTarget();
      const hit =
        index === target && (mode === "relaxed" || performance.now() <= until);
      hits.push(hit);
      updateTrail();
      position(index < 0 ? target : index);
      actor.dataset.result = hit ? "hit" : "miss";
      sprite.play(hit ? "success" : "error");
      status.textContent = hit
        ? txt("接住啦！", "Got it!")
        : txt("差一点！", "Almost!");
      if (hits.length === PetCare.starCount) return finish();
      phase("settle");
      timer = setTimeout(next, 420);
    }
    function finish() {
      phase("done");
      start.textContent = txt("再来一局", "Play again");
      start.focus({ preventScroll: true });
      const book = ledger();
      const result = PetCare.catchStars(book, item.id, mode, hits);
      if (result.error) return game.close();
      try {
        if (result.book !== book) writeLedger(result.book);
      } catch {
        status.textContent = t("localError");
        return;
      }
      updateMode();
      const won = result.score >= PetCare.starGoal;
      position(1);
      actor.dataset.result = won ? "hit" : "miss";
      const notes = [
        result.improved
          ? txt("新纪录！", "New best!")
          : won
            ? txt("挑战成功！", "Great catch!")
            : txt("再试一次吧", "Try again"),
      ];
      if (result.game) {
        notes.push(txt(...Pastimes.games[result.game]));
        if (result.earnedXP) notes.push("+" + result.earnedXP + " XP");
        if (result.levelUp) notes.push("Lv. " + result.levelUp);
      }
      status.textContent = notes.join(" · ") + wishReward(result);
      const prop = result.game || (won ? "fireworks" : null);
      sprite.play(won ? "success" : "pet");
      if (prop) stopProps = Pastimes.show(actor, prop);
      if (result.game && preferences.pet && item.id === installedPet())
        petNotice(status.textContent, result.game);
    }
    // Keep the active pet and game mount together if the page is rebuilt.
    const observer = new MutationObserver(() => {
      if (!launch.isConnected) game.close();
    });
    observer.observe(area(), { childList: true });
    game.onkeydown = (e) => {
      if (e.altKey || e.metaKey || e.ctrlKey || e.isComposing) return;
      if (/^[123]$/.test(e.key)) {
        e.preventDefault();
        if (!e.repeat) choose(Number(e.key) - 1);
      }
      if (e.repeat && ["Enter", " "].includes(e.key)) e.preventDefault();
    };
    const background = () => {
      if (document.hidden) suspend();
    };
    window.addEventListener("blur", suspend);
    document.addEventListener("visibilitychange", background);
    game.onclose = () => {
      clearTimeout(timer);
      observer.disconnect();
      window.removeEventListener("blur", suspend);
      document.removeEventListener("visibilitychange", background);
      stopProps?.();
      sprite.stop();
      game.remove();
    };
    start.textContent = txt("开始", "Start");
    status.textContent = PetCare.wishes(ledger(), item.id).played
      ? txt("点击星星，或按 1、2、3", "Click a star or press 1, 2 or 3")
      : txt("接住 6 颗，完成今日陪玩心愿", "Catch 6 to play today’s favorite");
    phase("ready");
    position(1);
    updateMode();
    updateTrail();
    game.showModal();
    start.focus();
  });
  launch.className = "star-launch";
  launch.prepend(el("i"));
  launch.setAttribute("aria-haspopup", "dialog");
  launch.title = label;
  return launch;
}
