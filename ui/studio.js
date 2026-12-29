"use strict";
let petSelection = null,
  trayQueue = Promise.resolve(),
  idleTray,
  studioTimer;
const installedPet = () => preferences.petId || "cat";
const petPlacement = () => preferences.petMode || "floor";
const menuAvatar = () =>
  preferences.pet &&
  (preferences.petTray ||
    petPlacement() === "menu" ||
    petPlacement() === "badge");
function updateAvatar(state = "idle", reset = false) {
  if (!menuAvatar() && !reset) return Promise.resolve();
  const req = {
    op: "tray",
    motion: !matchMedia("(prefers-reduced-motion: reduce)").matches,
    id: menuAvatar() ? installedPet() : "",
    state,
    unread: alerts.some((a) => a.unread),
  };
  trayQueue = trayQueue.catch(() => {}).then(() => companionRequest(req));
  return trayQueue;
}
setInterval(() => {
  if (preferences.pet && ["notch", "badge"].includes(petPlacement()))
    native("align", petPlacement()).catch(() => {});
}, 3000);
function petNotice(text, state, route, reply) {
  route =
    petReplyRoute(
      preferences.pet && petPlacement() !== "menu" ? reply : null,
    ) || route;
  if (!preferences.pet) return;
  clearTimeout(idleTray);
  if (petPlacement() !== "menu")
    native("say", JSON.stringify({ text, state, route })).catch(() => {});
  updateAvatar(Pastimes.poses[state] || state).catch(() => {});
  idleTray = setTimeout(
    () => updateAvatar().catch(() => {}),
    state === "work" ? 30000 : 4800,
  );
}
async function applyPet(
  on,
  id = installedPet(),
  mode = petPlacement(),
  tray = preferences.petTray,
) {
  const old = { ...preferences };
  petReplyRoute(null);
  Object.assign(preferences, {
    pet: on,
    petId: id,
    petMode: mode,
    petTray: !!tray,
  });
  savePrefs();
  clearTimeout(idleTray);
  try {
    if (on) meetPet(id);
    await updateAvatar("idle", true);
    await native(on && mode !== "menu" ? "show" : "hide", mode);
  } catch (e) {
    Object.assign(preferences, {
      pet: old.pet,
      petId: old.petId,
      petMode: old.petMode,
      petTray: old.petTray,
    });
    savePrefs();
    updateAvatar("idle", true).catch(() => {});
    throw e;
  }
}
function setPet(on) {
  return applyPet(on)
    .catch((e) => feedback(String(e)))
    .finally(() => {
      if (toolPage === "inbox") drawInbox();
      if (toolPage === "pets") refreshPage();
    });
}
window.petPosition = (x, y) =>
  localStorage.setItem("pet-spot", JSON.stringify([x, y]));
window.petDetached = (mode) => {
  preferences.petMode = mode === "floor" ? "floor" : "stay";
  savePrefs();
  updateAvatar("idle", true).catch(() => {});
  if (toolPage === "pets") refreshPage();
};
window.petModeRequest = (mode) => {
  if (!preferences.pet || !["floor", "free", "stay"].includes(mode)) return;
  applyPet(true, installedPet(), mode)
    .then(() => {
      if (toolPage === "pets") refreshPage();
    })
    .catch((e) => feedback(String(e)));
};
function maker(gameplay = false, original) {
  const x = sheet(
    gameplay
      ? txt("用 Agent 扩展玩法", "Create gameplay with an agent")
      : txt("用 Agent 制作桌宠", "Create with an agent"),
  );
  x.d.classList.add("maker-sheet");
  const brief = el("textarea", "desk-editor");
  brief.placeholder = gameplay
    ? txt(
        "例如，开一家面包店。先学烘焙，再送两次面包，解锁野餐并收集纪念品。",
        "Open a bakery. Learn to bake and deliver two orders to unlock a picnic and a souvenir.",
      )
    : txt(
        "描述角色、动作和悬挂方式。例如，戴耳机的白色小海豹，工作时敲键盘，挂在顶部时用两只鳍扒住边缘。",
        "Describe the character, its reactions and how it hangs from the top edge.",
      );
  if (original) {
    brief.placeholder = txt(
      "例如，新增一条完成三次投递才能开启的旅行。",
      "Add a trip that unlocks after three deliveries.",
    );
    x.body.append(
      row(
        original.name,
        txt(
          "将当前玩法定义复制到制作目录，不包含角色进度。",
          "Copies this pack into the workspace without pet progress.",
        ),
      ),
    );
  }
  brief.setAttribute(
    "aria-label",
    gameplay
      ? txt("玩法描述", "Gameplay brief")
      : txt("角色描述", "Character brief"),
  );
  brief.maxLength = 3000;
  const agent = picker([
    ["codex", "Codex CLI"],
    ["claude", "Claude Code"],
    ["opencode", "OpenCode"],
    ["folder", txt("只创建工作目录", "Workspace only")],
  ]);
  let reference = false;
  const useImage = tick(
    txt(
      "下一步选择参考图（PNG / WebP）",
      "Choose a reference image next (PNG / WebP)",
    ),
    false,
    (v) => (reference = v),
  );
  const note = el("p", "desk-meta");
  function controls() {
    const folder = agent.value === "folder";
    note.textContent = folder
      ? txt(
          "将生成独立目录，内含需求、制作 Skill 和可运行示例。",
          "Creates a dedicated folder with the brief, skill and runnable example.",
        )
      : gameplay
        ? txt(
            "将在终端打开所选 CLI。需求和制作目录中的玩法内容可能发送给模型服务商并产生费用。",
            "Opens the CLI in Terminal. The brief and pack may be sent to a model provider and incur charges.",
          )
        : txt(
            "将在终端打开所选 CLI。Agent 可能把描述和参考图发送给模型服务商，并产生费用。",
            "Opens the selected CLI in Terminal. The agent may send the brief and reference to its provider and incur charges.",
          );
    x.actions(
      folder
        ? txt("创建目录", "Create folder")
        : txt("启动 Agent", "Launch agent"),
      async () => {
        if (!brief.value.trim())
          throw gameplay
            ? txt("请填写玩法描述", "Enter a gameplay brief")
            : txt("请填写角色描述", "Enter a character brief");
        const job = await companionRequest({
          op: "studio",
          gameplay,
          original,
          brief: brief.value.trim(),
          agent: agent.value,
          reference,
        });
        if (!job) return;
        if (gameplay) preferences.lastGameplay = job;
        else preferences.lastStudio = job;
        savePrefs();
        x.body.replaceChildren(
          row(txt("制作目录", "Workspace"), job.path),
          el(
            "p",
            "",
            gameplay
              ? txt(
                  "制作完成后，在「扩展」里点「读取作品」，预览并启用 gameplay.json。",
                  "After creation, choose Load result under Extensions to review gameplay.json.",
                )
              : txt(
                  "完成后会自动出现在左侧列表中。你也可以把目录和制作指令交给其他 Agent。",
                  "The completed pet appears in the sidebar. You can also give this folder and prompt to another agent.",
                ),
          ),
          group(
            button(t("copyPath"), () => copyValue(job.path)),
            button(txt("复制制作指令", "Copy prompt"), () =>
              copyValue(job.path + "\n" + job.prompt),
            ),
          ),
        );
        if (job.error) x.body.append(el("p", "problem", job.error));
        x.actions();
        if (gameplay) window.dispatchEvent(new Event("pet-care"));
        else refreshPage();
      },
    );
  }
  agent.setAttribute("aria-label", txt("制作方式", "Creator"));
  agent.onchange = controls;
  x.body.append(
    brief,
    ...(gameplay ? [] : [useImage]),
    row(txt("制作方式", "Creator"), "", agent),
    note,
  );
  controls();
  brief.focus();
}
function petControls() {
  const create = button(
    txt("用 Agent 制作", "Create with agent"),
    () => maker(),
    true,
  );
  create.prepend(icon("add"));
  return group(
    button(txt("导出制作 Skill", "Export maker skill"), async () => {
      const path = await companionRequest({ op: "kit" });
      if (path) {
        const x = sheet(txt("已导出制作 Skill", "Maker skill exported"));
        x.body.append(
          row("turnraft-pet", path),
          button(txt("复制路径", "Copy path"), () => copyValue(path)),
        );
      }
    }),
    create,
  );
}
// Decode only visible thumbnails, one atlas at a time. Retain just a still.
function petPortraits(list) {
  let queue = Promise.resolve();
  const observer = new IntersectionObserver(
    (entries) => {
      for (const { target, isIntersecting } of entries) {
        if (!isIntersecting) continue;
        observer.unobserve(target);
        queue = queue
          .then(async () => {
            if (!target.isConnected) return;
            const sprite = await spritePlayer(target.dataset.pet);
            sprite.stop();
            const image = sprite.canvas;
            const scale = 80 / Math.max(image.width, image.height);
            const w = image.width * scale,
              h = image.height * scale;
            target
              .querySelector("canvas")
              .getContext("2d")
              .drawImage(image, (80 - w) / 2, (80 - h) / 2, w, h);
          })
          .catch(() => {}); // Unreadable packages keep their text labels.
      }
    },
    { root: list.parentElement },
  );
  for (const b of list.children) observer.observe(b);
  return () => observer.disconnect();
}
let clearPortraits;
async function showStudio(request) {
  clearInterval(studioTimer);
  syncPoints().catch(() => {});
  const a = area(),
    left = side(),
    controls = petControls();
  const title = heading(txt("桌宠工作室", "Pet studio"), controls);
  a.replaceChildren(title, el("p", "blank", t("loading")));
  const { items, warnings } = await companionRequest({ op: "list" });
  if (request !== toolRequest) return;
  const options = [
    { id: "cat", name: txt("纸船猫", "Paper Cat") },
    { id: "bird", name: txt("小团雀", "Pip") },
    ...items,
  ];
  let drawId = 0;
  const current = () =>
    options.find((i) => i.id === petSelection) ||
    options.find((i) => i.id === installedPet()) ||
    options[0];
  petSelection = current().id;
  const job = preferences.lastStudio;
  if (job && !items.some((i) => i.id === job.id)) {
    left.append(
      button(txt("复制制作目录", "Copy workspace"), () => copyValue(job.path)),
    );
    studioTimer = setInterval(async () => {
      if (request !== toolRequest) {
        clearInterval(studioTimer);
        return;
      }
      try {
        await companionRequest({ op: "load", id: job.id });
        if (request === toolRequest) {
          clearInterval(studioTimer);
          petSelection = job.id;
          refreshPage();
        }
      } catch {}
    }, 4500);
  }
  const list = el("div", "pet-collection");
  left.append(list);
  for (const item of options) {
    const b = choice("", item.id === petSelection, () => {
      petSelection = item.id;
      render().catch((e) => feedback(String(e)));
    });
    b.dataset.pet = item.id;
    const name = el("span", "", item.name);
    const small = el(
      "small",
      "",
      item.id === installedPet() && preferences.pet
        ? txt("使用中", "On")
        : item.id.startsWith("codex:")
          ? "Codex"
          : item.id.startsWith("studio:")
            ? "Agent"
            : item.path
              ? ""
              : txt("内置", "Built-in"),
    );
    const thumb = el("canvas", "pet-portrait");
    thumb.width = thumb.height = 80;
    thumb.setAttribute("aria-hidden", "true");
    b.append(thumb, name, small);
    b.title = item.path || item.name;
    list.append(b);
  }
  clearPortraits?.();
  clearPortraits = petPortraits(list);
  const add = async (op) => {
    const id = await companionRequest({ op });
    if (!id) return;
    petSelection = id;
    await refreshPage();
  };
  const folder = button(txt("导入角色包", "Import folder"), () =>
    add("import"),
  );
  const photo = button(txt("导入单张图片", "Import image"), () => add("image"));
  folder.prepend(icon("folder"));
  photo.prepend(icon("photo"));
  left.append(folder, photo);
  if (warnings.length) {
    const warning = el("details", "skill-warnings");
    warning.append(
      el("summary", "", txt("未加载", "Not loaded") + " · " + warnings.length),
      el("pre", "", warnings.join("\n")),
    );
    left.append(warning);
  }
  const display = el("section", "pet-display");
  left.append(display);
  async function render() {
    const serial = ++drawId,
      item = current();
    for (const b of list.children)
      b.setAttribute("aria-pressed", String(b.dataset.pet === item.id));
    const sprite = await spritePlayer(item.id);
    if (request !== toolRequest || serial !== drawId) return;
    const stage = el("div", "pet-stage"),
      bar = el("div", "pet-menubar"),
      character = action("", "pet-character", () => play("pet", 1300));
    character.title = txt("摸摸头", "Pet");
    character.append(sprite.canvas);
    const mini = el("canvas", "mini-avatar");
    mini.width = mini.height = 64;
    const badge = el("span", "mini-badge");
    badge.append(mini);
    bar.append(
      el("span", "", "Turnraft"),
      badge,
      icon("usage"),
      el("span", "", "09:41"),
    );
    const sceneBar = el("div", "pet-scenes");
    const scene = () => (preferences.petScene === "garden" ? "garden" : "room");
    let desktop = false;
    for (const [key, label] of [
      ["room", txt("小屋", "Room")],
      ["garden", txt("花园", "Garden")],
      ["desktop", txt("桌面预览", "Desktop preview")],
    ]) {
      const b = choice(key === "desktop" ? "" : label, false, () => {
        desktop = key === "desktop" && !desktop;
        if (key !== "desktop") {
          preferences.petScene = key;
          savePrefs();
        }
        layout();
      });
      b.dataset.scene = key;
      b.title = label;
      b.setAttribute("aria-label", label);
      b.prepend(icon(key));
      sceneBar.append(b);
    }
    const air = el("div", "pet-air");
    air.setAttribute("aria-hidden", "true");
    for (let i = 0; i < 5; i++) air.append(el("i"));
    stage.append(bar, air, character, sceneBar);
    const modes = [
      ["floor", txt("贴地散步", "Floor walk")],
      ["free", txt("自由散步", "Roam")],
      ["stay", txt("固定位置", "Stay")],
      ["notch", txt("刘海旁", "By notch")],
      ["badge", txt("角标下方", "Under icon")],
      ["menu", txt("仅菜单栏", "Menu bar only")],
    ];
    let placement = petPlacement(),
      tray = preferences.petTray ?? true;
    const positions = el("div", "segments pet-modes"),
      motion = group(),
      actions = group();
    const trayCheck = tick(
      txt("菜单栏显示角色和未读红点", "Menu bar avatar and unread dot"),
      tray,
      (v) => {
        tray = v;
        desktop = true;
        layout();
        a.scrollTop = 0;
      },
    );
    const stateMap = {
      idle: ["待机", "Idle"],
      work: ["工作", "Working"],
      success: ["完成", "Done"],
      error: ["失败", "Error"],
      reply: ["回复", "Reply"],
      pet: ["互动", "Play"],
      hang: ["悬挂", "Hanging"],
      climb: ["攀爬", "Climbing"],
      walk: ["散步", "Walk"],
      ...Pastimes.care,
    };
    let stopEffect, previewTimer, lastGame, previewLeg;
    // Studio previews share the floating pet's toys but cannot earn new finds.
    const handled = new Set();
    let toyTurn = true;
    const tryToy = (key, auto) => {
      const book = ledger();
      if (
        desktop ||
        !PetCare.ownsFind(book, item.id, key) ||
        book.routines?.[item.id]?.task
      )
        return false;
      clearTimeout(previewTimer);
      previewLeg?.cancel();
      stopEffect?.();
      stage.dataset.action = "play";
      for (const b of motion.children) b.setAttribute("aria-pressed", "false");
      for (const b of box.querySelectorAll("[data-game]"))
        b.classList.remove("playing");
      stopEffect = playFind(character, key, {
        auto,
        react: (pose) => sprite.play(pose),
        done: () => {
          if (character.isConnected) play("idle");
        },
      });
      handled.add(key);
      toyTurn = false;
      return true;
    };
    stage.addEventListener("take-out", (event) => {
      if (!tryToy(event.detail, false)) return;
      if (
        preferences.pet &&
        item.id === installedPet() &&
        petPlacement() !== "menu"
      )
        native("play-find", event.detail).catch(() => {});
    });
    const play = (key, timeout) => {
      clearTimeout(previewTimer);
      previewLeg?.cancel();
      stopEffect?.();
      if (!desktop && key === "idle" && !document.hidden)
        key = PetCare.occupation(ledger(), item.id) || key;
      const fun = Object.hasOwn(Pastimes.poses, key);
      stopEffect = fun ? Pastimes.show(character, key) : null;
      const floorWalk = (!desktop || placement === "floor") && key === "walk";
      sprite.play(
        floorWalk ? "walkLeft" : fun ? Pastimes.poses[key] : key,
        () => {
          const ctx = mini.getContext("2d");
          ctx.clearRect(0, 0, 64, 64);
          ctx.drawImage(sprite.canvas, 0, 0, 64, 64);
        },
      );
      for (const b of motion.children)
        b.setAttribute("aria-pressed", String(key === b.dataset.name));
      stage.dataset.action = key;
      for (const b of box.querySelectorAll("[data-game]"))
        b.classList.toggle("playing", b.dataset.game === key);
      if (fun || timeout) {
        previewTimer = setTimeout(
          () => {
            if (character.isConnected)
              play(
                desktop && ["badge", "notch"].includes(placement)
                  ? "hang"
                  : "idle",
              );
          },
          timeout ?? Pastimes.duration(key),
        );
        return;
      }
      if (
        (desktop && placement === "menu") ||
        matchMedia("(prefers-reduced-motion: reduce)").matches
      )
        return;
      if (floorWalk) {
        previewLeg = character.animate([{ left: "75%" }, { left: "25%" }], {
          duration: 3200,
          fill: "forwards",
        });
        previewLeg.onfinish = () => {
          if (!character.isConnected || document.hidden) return;
          sprite.play("walk");
          previewLeg.reverse();
          previewLeg.onfinish = () => {
            if (character.isConnected) play("idle");
          };
        };
      } else if (key === "idle" || key === "hang") {
        previewTimer = setTimeout(
          () => {
            if (!character.isConnected || document.hidden) return;
            const book = ledger();
            if (
              !desktop &&
              toyTurn &&
              !book.routines?.[item.id]?.task &&
              !document.querySelector("dialog[open]")
            ) {
              const items = PetCare.journal(book, item.id).items;
              const options = Object.keys(items)
                .filter((k) => PetCare.ownsFind(book, item.id, k))
                .sort(
                  (a, b) =>
                    Number(PetCare.isSpecial(b)) -
                      Number(PetCare.isSpecial(a)) ||
                    items[b].first - items[a].first,
                );
              if (options.length) {
                if (options.every((k) => handled.has(k))) handled.clear();
                if (
                  tryToy(
                    options.find((k) => !handled.has(k)),
                    true,
                  )
                )
                  return;
              }
            }
            toyTurn = true;
            const pool = PetCare.activities(book, item.id).filter(
              (k) => k !== lastGame,
            );
            lastGame = pool[Math.floor(Math.random() * pool.length)];
            play(lastGame);
          },
          lastGame ? 5200 : 1800,
        );
      }
    };
    motion.classList.add("pet-actions");
    for (const key of Object.keys(stateMap).filter(
      (k) =>
        sprite.meta.states[k] ||
        k === "pet" ||
        k === "hang" ||
        Object.hasOwn(Pastimes.care, k),
    )) {
      const b = choice(txt(...stateMap[key]), false, () => {
        play(key);
        stage.scrollIntoView({ block: "nearest" });
      });
      b.dataset.name = key;
      if (Object.hasOwn(Pastimes.care, key))
        b.title = txt("仅预览，不消耗积分", "Preview only, no points spent");
      motion.append(b);
    }
    for (const [key, name] of modes) {
      const b = choice(name, false, () => {
        placement = key;
        desktop = true;
        layout();
        a.scrollTop = 0;
      });
      b.dataset.mode = key;
      positions.append(b);
    }
    function layout() {
      const pinned = placement === "notch" || placement === "badge";
      const forced = placement === "menu" || placement === "badge";
      trayCheck.hidden = forced;
      stage.dataset.scene = desktop ? "desktop" : scene();
      stage.dataset.place = desktop ? placement : "home";
      bar.hidden = !desktop;
      for (const b of sceneBar.children)
        b.setAttribute(
          "aria-pressed",
          String(b.dataset.scene === stage.dataset.scene),
        );
      badge.hidden = !tray && !forced;
      for (const b of positions.children)
        b.setAttribute("aria-pressed", String(b.dataset.mode === placement));
      play(
        desktop &&
          placement === "floor" &&
          !matchMedia("(prefers-reduced-motion: reduce)").matches
          ? "walk"
          : desktop && pinned
            ? "hang"
            : "idle",
      );
      const active =
        preferences.pet &&
        installedPet() === item.id &&
        placement === petPlacement() &&
        (forced || tray === !!preferences.petTray);
      actions.replaceChildren();
      if (preferences.pet)
        actions.append(
          button(txt("隐藏桌宠", "Hide pet"), () => setPet(false)),
        );
      if (!active)
        actions.append(
          button(
            preferences.pet
              ? txt("应用更改", "Apply")
              : txt("启用桌宠", "Enable pet"),
            async () => {
              await applyPet(true, item.id, placement, tray);
              await refreshPage();
            },
            true,
          ),
        );
    }
    const profile = el("div", "pet-profile");
    const { box, attributes, message } = carePanel(
      item,
      (key, timeout) => {
        play(key, timeout);
        if (!document.hidden) stage.scrollIntoView({ block: "nearest" });
      },
      stage,
    );
    stage.append(message, journalButton(item, stage), starButton(item, stage));
    refreshFinds(stage, ledger(), item.id);
    profile.append(stage, attributes);
    const line = group(el("strong", "", txt("动作预览", "Preview")), motion);
    line.classList.add("pet-preview-line");
    const footer = group(trayCheck, actions);
    footer.classList.add("pet-footer");
    display.replaceChildren(
      el("strong", "", txt("展示位置", "Position")),
      positions,
      footer,
    );
    a.replaceChildren(title, profile, routinePanel(item.id, box), box, line);
    if (item.path) {
      const path = action(
        txt("复制角色路径", "Copy pet path"),
        "desk-path pet-path",
        () => copyValue(item.path),
      );
      path.prepend(icon("folder"));
      path.title = item.path;
      display.append(path);
    }
    layout();
    a.scrollTop = 0;
  }
  await render();
}
