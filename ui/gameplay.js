"use strict";
let gameplaySelection;
const gameplayKinds = {
  study: ["学习", "Study"],
  job: ["工作", "Work"],
  trip: ["旅行", "Travel"],
  quest: ["任务", "Quest"],
  rest: ["休息", "Rest"],
};
const gameplayArt = (prop) =>
  ({ shift: "stars", sprout: "butterfly" })[prop] || prop;
function updateGameplay(id, op, pack) {
  const result = PetCare.changePack(ledger(), id, op, pack);
  if (result.error)
    throw txt(
      ...{
        active: [
          "有角色正在进行此玩法，请先领取或取消。",
          "Collect or cancel this pack’s active tasks first.",
        ],
        version: [
          "同 ID 更新需要更高的版本号。",
          "A newer version is required for this ID.",
        ],
        missing: ["未找到此玩法。", "Pack not found."],
      }[result.error],
    );
  gameplaySelection = id;
  writeLedger(result.book);
}
async function previewGameplay(source) {
  const pack = await companionRequest({
    op: "gameplay",
    source,
    id: source === "workspace" ? preferences.lastGameplay.id : undefined,
  });
  if (!pack) return;
  const old = ledger().packs?.find((p) => p.id === pack.id);
  const dlg = sheet(txt("预览玩法", "Preview pack"));
  dlg.body.append(
    row(
      pack.name,
      pack.id +
        " · " +
        (old ? "v" + old.version + " → " : "") +
        "v" +
        pack.version,
    ),
  );
  for (const a of pack.actions) {
    const info = [
      txt(...gameplayKinds[a.kind]),
      a.seconds + "s",
      txt("精力 ", "Energy ") + (a.energy < 0 ? "+" : "") + -a.energy,
    ];
    if (a.xp) info.push("+" + a.xp + " XP");
    if (a.mood) info.push(txt("心情 +", "Mood +") + a.mood);
    if (a.kind === "job") info.push(txt("积分 +1", "Point +1"));
    if (a.requires)
      info.push(
        txt("需要 ", "Requires ") +
          pack.actions.find((t) => t.id === a.requires).name +
          " ×" +
          a.count,
      );
    if (a.souvenir) info.push(txt("纪念品 ", "Souvenir ") + a.souvenir);
    const art = el("i", "toy-art");
    art.dataset.art = gameplayArt(a.prop);
    const line = row(a.name, info.join(" · "));
    line.prepend(art);
    dlg.body.append(line);
  }
  if (old && old.version >= pack.version) {
    dlg.error.textContent = txt(
      "已安装此版本或更高版本。",
      "This version or newer is already installed.",
    );
    return;
  }
  dlg.body.append(
    el(
      "p",
      "desk-meta",
      txt(
        "对所有角色启用，各自记录进度。积分和经验沿用每日上限。",
        "Available to all pets with separate progress. Daily points and XP limits apply.",
      ),
    ),
  );
  dlg.actions(
    old
      ? txt("更新并启用", "Update and enable")
      : txt("安装并启用", "Install and enable"),
    () => {
      updateGameplay(pack.id, "install", pack);
      dlg.close();
    },
  );
}
function gameplayControls(body, book, redraw) {
  const packs = book.packs || [];
  const tools = group(
    button(txt("用 Agent 扩展", "Create with agent"), () => maker(true), true),
    button(txt("导入玩法", "Import pack"), () => previewGameplay("file")),
    ...(!packs.some((p) => p.id === "star-post")
      ? [button(txt("查看示例", "Example"), () => previewGameplay("example"))]
      : []),
  );
  tools.classList.add("game-tools");
  body.append(tools);
  const job = preferences.lastGameplay;
  if (job)
    body.append(
      row(
        txt("最近的制作目录", "Latest workspace"),
        job.path,
        button(txt("复制目录", "Copy path"), () => copyValue(job.path)),
        button(txt("读取作品", "Load result"), () =>
          previewGameplay("workspace"),
        ),
      ),
    );
  const pack = packs.find((p) => p.id === gameplaySelection) || packs[0];
  if (!pack) {
    const sample = action("", "game-example", () =>
      previewGameplay("example").catch((e) => feedback(String(e))),
    );
    const art = el("i", "toy-art");
    art.dataset.art = "stars";
    sample.append(
      art,
      el("strong", "", txt("星空邮局", "Star Post")),
      el(
        "span",
        "",
        txt(
          "读星图  →  投递星光信  →  追逐彗星",
          "Read the stars  →  Deliver letters  →  Follow a comet",
        ),
      ),
    );
    body.append(sample);
    return;
  }
  const choose = picker(
    packs.map((p) => [p.id, p.name + " · v" + p.version]),
    pack.id,
    (v) => {
      gameplaySelection = v;
      redraw();
    },
    {
      id: "game-pack",
      label: txt("玩法包", "Gameplay pack"),
      symbol: "skills",
    },
  );
  tools.append(
    choose,
    button(txt("用 Agent 修改", "Edit with agent"), () => {
      const { id, schema, version, name, actions } = pack;
      maker(true, { id, schema, version, name, actions });
    }),
    button(pack.enabled ? txt("停用", "Disable") : txt("启用", "Enable"), () =>
      updateGameplay(pack.id, "toggle"),
    ),
    button(txt("移除", "Remove"), () => {
      const dlg = sheet(txt("移除玩法", "Remove pack"));
      dlg.body.append(
        row(
          pack.name,
          txt(
            "保留进度。再次导入同 ID 的玩法可以继续。",
            "Progress is retained for reinstallation with the same ID.",
          ),
        ),
      );
      dlg.actions(txt("移除", "Remove"), () => {
        updateGameplay(pack.id, "remove");
        dlg.close();
      });
    }),
  );

  return pack.enabled ? pack : null;
}
