"use strict";
function routinePanel(id, care) {
  const { routines, dailyPay, dailyXP } = PetCare;
  const tabs = {
    care: ["照顾", "Care", "play"],
    study: ["学习", "Study", "school"],
    job: ["工作", "Work", "briefcase"],
    trip: ["旅行", "Trips", "compass"],
    rest: ["休息", "Rest", "moon"],
    packs: ["扩展", "Packs", "skills"],
  };
  const names = {
    chart: ["海图课", "Navigation", "book", "#50aaf1"],
    nature: ["自然课", "Botany", "butterfly", "#54ba83"],
    rhythm: ["音乐课", "Music", "music", "#ab83e8"],
    dock: ["码头帮工", "Dockhand", "plane", "#58afe4"],
    lighthouse: ["灯塔值班", "Keeper", "stars", "#eaba42"],
    greenhouse: ["花房园丁", "Gardener", "butterfly", "#54ba83"],
    concert: ["海岸乐手", "Musician", "music", "#ab83e8"],
    cape: [
      "风帆海角",
      "Sail Cape",
      "plane",
      "#58afe4",
      "贝壳书签",
      "Shell bookmark",
    ],
    grove: [
      "萤火森林",
      "Glow Woods",
      "stars",
      "#54ba83",
      "萤光瓶",
      "Firefly jar",
    ],
    festival: [
      "夏夜花会",
      "Night Fair",
      "fireworks",
      "#ab83e8",
      "花火明信片",
      "Festival postcard",
    ],
    snooze: ["打个盹", "Short nap", "nap", "#ab83e8"],
    sleep: ["睡个好觉", "Deep sleep", "stars", "#58afe4"],
  };
  const errors = {
    missing: ["玩法已移除", "Pack unavailable"],
    tired: ["精力不足", "Low energy"],
    rested: ["精力已满", "Fully rested"],
    limit: ["今日工资已领满", "Daily pay limit"],
    wallet: ["积分钱包已满", "Wallet full"],
  };
  const rankName = (count) =>
    txt(
      ...[
        ["见习", "Trainee"],
        ["熟练", "Skilled"],
        ["资深", "Senior"],
      ][PetCare.shiftRank(count)],
    );
  const title = (k) =>
    names[k] ? txt(...names[k]) : PetCare.routine(ledger(), k)?.name || k;
  const related = (course, kind) =>
    Object.keys(routines).find(
      (k) => routines[k].course === course && routines[k].kind === kind,
    );
  const duration = (s) =>
    Math.floor(s / 60) + ":" + String(s % 60).padStart(2, "0");
  const energyLabel = (n) => txt("精力 ", "Energy ") + (n > 0 ? "+" : "") + n;
  const root = el("section", "routine"),
    nav = el("div", "routine-nav"),
    body = el("div", "routine-body");
  const energy = el("strong", "routine-energy"),
    meter = el("progress"),
    status = el("div", "routine-task");
  meter.max = 100;
  meter.setAttribute("aria-label", txt("精力", "Energy"));
  const initial = PetCare.routineStatus(ledger(), id).task;
  const currentJob = initial && PetCare.routine(ledger(), initial.key);
  if (currentJob?.pack) gameplaySelection = currentJob.pack;
  let tab = currentJob?.pack ? "packs" : currentJob?.kind || "care",
    timer;
  for (const [key, [cn, en, symbol]] of Object.entries(tabs)) {
    const b = choice(txt(cn, en), false, () => {
      tab = key;
      draw();
    });
    b.dataset.routine = key;
    b.prepend(icon(symbol));
    nav.append(b);
  }
  const reserve = el("span", "routine-reserve");
  reserve.append(icon("agility"), energy, meter);
  reserve.title = txt(
    "每小时恢复 5 点，休息可以更快恢复",
    "Regain 5 energy per hour or rest to recover faster",
  );
  nav.append(reserve);
  status.setAttribute("aria-label", txt("当前活动", "Current activity"));
  root.append(nav, status, body);
  function show(text, state) {
    care.dispatchEvent(
      new CustomEvent("care-result", { detail: { text, state } }),
    );
    if (preferences.pet && id === installedPet()) petNotice(text, state);
  }
  function start(key) {
    const result = PetCare.begin(ledger(), id, key);
    if (!result.book) return draw();
    writeLedger(result.book);
    const job = PetCare.routine(result.book, key);
    show(job.start || txt("出发啦 · ", "Starting · ") + title(key), job.prop);
  }
  function finish(task, claim) {
    const book = ledger(),
      current = PetCare.routineStatus(book, id).task;
    if (current?.start !== task.start || current.key !== task.key)
      return draw();
    const result = PetCare.finish(book, id, claim);
    if (!result.book) return draw();
    writeLedger(result.book);
    if (!claim)
      return show(
        txt("取消啦，精力已保留", "Cancelled, energy saved"),
        "reply",
      );
    const { key } = task,
      job = PetCare.routine(book, key);
    const notes = [job.finish || title(key) + txt("完成", " complete")];
    if (job.souvenir) notes.push(job.souvenir + " ×" + result.count);
    if (!job.pack && job.kind === "study" && [1, 3].includes(result.count))
      notes.push(
        txt("解锁 ", "Unlocked ") +
          title(related(key, result.count === 1 ? "job" : "trip")),
      );
    if (!job.pack && job.kind === "trip")
      notes.push(txt(...names[key].slice(4)));
    if (result.pay) {
      notes.push(txt("积分 +", "Points +") + result.pay);
      if (PetCare.shiftRank(result.count) > PetCare.shiftRank(result.count - 1))
        notes.push(txt("晋升", "Promoted to ") + rankName(result.count));
    }
    if (result.change > 0) notes.push(energyLabel(Math.round(result.change)));
    if (result.earnedXP) notes.push("+" + result.earnedXP + " XP");
    if (result.levelUp) notes.push("Lv. " + result.levelUp);
    show(notes.join(" · "), "success");
  }
  function drawTimer(life) {
    const task = life.task;
    status.hidden = !task;
    status.replaceChildren();
    if (!task) return;
    const label = el("strong", "", title(task.key)),
      clock = el("span"),
      bar = el("progress");
    bar.max = task.end - task.start;
    bar.setAttribute("aria-label", title(task.key));
    status.append(label, bar, clock);
    if (life.ready) {
      bar.value = bar.max;
      const book = ledger(),
        job = PetCare.routine(book, task.key);
      const error = !job
        ? "missing"
        : job.pay && PetCare.routineLock(book, life, task.key);
      clock.textContent = error ? txt(...errors[error]) : txt("已完成", "Done");
      const claim = action(txt("领取", "Collect"), "primary", () =>
        finish(task, true),
      );
      claim.disabled = !!error;
      if (error)
        status.append(
          action(txt("放弃本次", "Discard"), "secondary", () =>
            finish(task, false),
          ),
        );
      status.append(claim);
      return;
    }
    const update = () => {
      const now = Date.now();
      bar.value = now - task.start;
      clock.textContent = duration(
        Math.max(0, Math.ceil((task.end - now) / 1000)),
      );
    };
    update();
    status.append(
      action(txt("取消", "Cancel"), "secondary", () => finish(task, false)),
    );
    timer = setInterval(() => {
      if (!root.isConnected) return dispose();
      if (Date.now() >= task.end) {
        draw();
        show(
          title(task.key) +
            txt("完成，来领奖吧！", " done! Collect your reward."),
          "reply",
        );
      } else update();
    }, 1000);
  }
  function card(book, life, key, job, xp) {
    const count = life.done[key] || 0;
    const art = el("i", "toy-art");
    art.dataset.art = job.pack ? gameplayArt(job.prop) : names[key][2];
    const tile = el("article", "routine-card");
    tile.style.setProperty(
      "--tone",
      job.pack
        ? {
            study: "#50aaf1",
            job: "#eabb42",
            trip: "#54ba83",
            rest: "#ab83e8",
            quest: "#ee897e",
          }[job.kind]
        : names[key][3],
    );
    const head = el("div", "routine-head");
    head.append(art, el("strong", "", title(key)));
    const reward = el("div", "routine-reward");
    const lines = [];
    if (job.pay) lines.push(txt("积分 +1", "Point +1"));
    if (job.mood) lines.push(txt("心情 +", "Mood +") + job.mood);
    if (job.xp && xp) lines.push("+" + Math.min(job.xp, xp) + " XP");
    if (job.xp && !xp && !lines.length)
      lines.push(txt("经验已满", "XP limit reached"));
    reward.textContent = lines.join(" · ");
    const details = el("div", "routine-detail");
    if (job.pack) {
      details.append(
        el(
          "span",
          "",
          txt(...gameplayKinds[job.kind]) +
            " · " +
            (job.kind === "job" ? rankName(count) + " · " : "") +
            count +
            txt(" 次", " runs"),
        ),
      );
      if (job.souvenir)
        details.append(
          el("span", count ? "earned" : "", job.souvenir + " ×" + count),
        );
      if (job.prerequisite) {
        const prior = PetCare.routine(book, job.prerequisite);
        const n = life.done[job.prerequisite] || 0;
        details.append(
          el(
            "span",
            n >= job.count ? "earned" : "",
            txt("需要 ", "Requires ") +
              prior.name +
              " " +
              Math.min(n, job.count) +
              "/" +
              job.count,
          ),
        );
      }
    } else if (tab === "study") {
      const rank = el(
        "span",
        "routine-rank",
        count >= 3 ? txt("结业", "Graduate") : count + " / 3",
      );
      head.append(rank);
      for (const [n, kind] of [
        [1, "job"],
        [3, "trip"],
      ]) {
        const row = el(
          "span",
          "",
          n + txt(" 课时 · ", " × ") + title(related(key, kind)),
        );
        if (count >= n) {
          row.className = "earned";
          row.prepend("✓ ");
        }
        details.append(row);
      }
    } else if (tab === "job") {
      const target = count < 3 ? 3 : count < 9 ? 9 : null;
      details.textContent =
        rankName(count) +
        " · " +
        count +
        (target ? " / " + target : "") +
        txt(" 次出勤", " shifts");
      if (target)
        details.title = txt(
          "晋升后每次工作少消耗 5 点精力",
          "Promotion saves 5 energy per shift",
        );
    } else if (tab === "trip") {
      details.textContent =
        (count ? "✓ " : "") +
        txt(...names[key].slice(4)) +
        (count ? " ×" + count : "");
      if (count) details.classList.add("earned");
    }
    const cost = el(
      "div",
      "routine-cost",
      duration(job.seconds) +
        " · " +
        energyLabel(-PetCare.routineCost(life, key, job)),
    );
    const lock = PetCare.routineLock(book, life, key);
    let label = txt(
      ...{
        study: ["去学习", "Study"],
        job: ["去工作", "Work"],
        trip: ["去旅行", "Travel"],
        rest: ["去休息", "Rest"],
        packs: ["开始", "Start"],
      }[tab],
    );
    if (lock === "requires") label = txt("待解锁", "Locked");
    else if (lock === "course")
      label =
        title(job.course) +
        (tab === "trip" ? txt("结业", " diploma") : txt(" 1 课时", " × 1"));
    else if (lock) label = txt(...errors[lock]);
    else if (life.task)
      label =
        life.task.key === key
          ? life.ready
            ? txt("待领取", "Ready")
            : txt("进行中", "In progress")
          : txt("忙碌中", "Busy");
    const b = action(label, "secondary", () => start(key));
    b.disabled = !!(life.task || lock);
    b.dataset.start = key;
    b.setAttribute("aria-label", title(key) + " · " + label);
    tile.append(head, cost, reward, details, b);
    return tile;
  }
  function draw() {
    clearInterval(timer);
    const book = ledger(),
      now = Date.now(),
      life = PetCare.routineStatus(book, id, now);
    energy.textContent = txt("精力 ", "Energy ") + Math.floor(life.energy);
    meter.value = life.energy;
    for (const b of nav.querySelectorAll("button"))
      b.setAttribute("aria-pressed", String(b.dataset.routine === tab));
    care.hidden = tab !== "care";
    body.hidden = !care.hidden;
    drawTimer(life);
    body.replaceChildren();
    if (body.hidden) return;
    const cards = el("div", "routine-cards");
    const maxed = !PetCare.progress(PetCare.status(book, id, now)).next;
    if (tab === "packs") {
      const pack = gameplayControls(body, book, draw);
      if (!pack) return;
      for (const a of pack.actions) {
        const key = PetCare.packKey(pack.id, a.id);
        cards.append(
          card(
            book,
            life,
            key,
            PetCare.routine(book, key),
            maxed ? 0 : dailyXP - life.xp,
          ),
        );
      }
    } else
      for (const [key, job] of Object.entries(routines)) {
        if (job.kind === tab)
          cards.append(
            card(book, life, key, job, maxed ? 0 : dailyXP - life.xp),
          );
      }
    const summary = el("div", "routine-summary");
    if (tab === "job" || tab === "packs")
      summary.append(
        el(
          "strong",
          "",
          txt("积分 ", "Points ") + book.points + " / " + PetCare.cap,
        ),
        el(
          "span",
          "",
          txt("今日工资 ", "Pay today ") + life.paid + " / " + dailyPay,
        ),
      );
    if (tab === "trip") {
      const total = Object.keys(routines).filter(
        (k) => routines[k].kind === "trip" && life.done[k],
      ).length;
      summary.append(
        el("strong", "", txt("纪念品 ", "Souvenirs ") + total + " / 3"),
      );
    }
    if (tab === "study")
      summary.append(
        el(
          "strong",
          "",
          txt("累计课时 ", "Lessons ") +
            Object.keys(routines).reduce(
              (n, k) =>
                n + (routines[k].kind === "study" ? life.done[k] || 0 : 0),
              0,
            ),
        ),
      );
    if (tab === "rest") summary.append(el("span", "", reserve.title));
    else
      summary.append(
        el(
          "span",
          "",
          txt("今日活动经验 ", "Daily activity XP ") +
            life.xp +
            " / " +
            dailyXP,
        ),
      );
    body.append(cards, summary);
  }
  const refresh = () => (root.isConnected ? draw() : dispose());
  const poll = setInterval(refresh, 60000);
  function dispose() {
    clearInterval(timer);
    clearInterval(poll);
    window.removeEventListener("pet-care", refresh);
  }
  window.addEventListener("pet-care", refresh);
  draw();
  return root;
}
