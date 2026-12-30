"use strict";
const teamPage = { id: null, run: null };
async function teamRequest(action, options = {}) {
  try {
    return await desk({ op: "teams", action, ...options });
  } catch (error) {
    if (String(error).includes("Team is busy."))
      throw txt(
        "协作组正在执行任务，请等待完成或先停止任务再修改。",
        "This team is busy. Wait for the task to finish or stop it before making changes.",
      );
    throw error;
  }
}
const teamBusy = (s) => ["planning", "working", "summarizing"].includes(s);
const teamClient = (id) => id.split(":")[0];
const instanceName = (id) => {
  const [client, n] = id.split(":");
  if (n && /^sub\d+$/.test(n))
    return names[client] + txt(" 子 Agent ", " subagent ") + n.slice(3);
  return names[client] + (n ? " " + n : "");
};
function instanceBadge(id) {
  const b = badge(teamClient(id));
  if (id.includes(":")) b.lastChild.textContent = instanceName(id);
  return b;
}
function teamStatus(s, chat = false) {
  if (chat && (s === "planning" || s === "summarizing"))
    return txt("主 Agent 思考中", "Thinking");
  if (chat && s === "review") return txt("待确认指派", "Review delegation");
  if (chat && s === "done") return txt("已回复", "Replied");
  const labels = {
    planning: ["制定分工", "Planning"],
    review: ["待确认", "Review plan"],
    working: ["执行中", "Running"],
    summarizing: ["主 Agent 汇总", "Integrating"],
    done: ["已完成", "Complete"],
    cancelled: ["已取消", "Cancelled"],
    failed: ["执行失败", "Failed"],
    interrupted: ["已中断", "Interrupted"],
  };
  return txt(...labels[s]);
}
function selectTeam(id, run = null) {
  teamPage.id = id;
  teamPage.run = run;
  if (toolPage !== "teams") setTool("teams");
  return refreshPage();
}
async function teamForProject(path) {
  try {
    editTeam((await teamRequest("list")).clients, null, path);
  } catch (e) {
    feedback(String(e));
  }
}
function editTeam(clients, team = null, folder = "") {
  const d = sheet(team ? txt("编辑协作组", "Edit team") : t("newTeam"));
  d.d.classList.add("team-editor");
  const name = input(txt("协作组名称", "Team name"), team?.name || "");
  const path = input(
    txt("工作区路径", "Workspace path"),
    team?.workspace || folder || activeProject || "",
  );
  const browse = button(txt("选择目录", "Browse"), async () => {
    const picked = await invoke("pick_skill");
    if (picked) path.value = picked;
  });
  const field = (text, node) => {
    const label = el("label", "team-field", text);
    label.append(node);
    return label;
  };
  const ready = clients.filter((c) => c.path);
  let lead = team?.lead || ready[0]?.agent;
  const members = new Set(team?.members || []);
  const writers = new Set(team?.writers || []);
  const roles = { ...team?.roles };
  const count = el("span");
  count.setAttribute("role", "status");
  const roster = group(
    el("strong", "", txt("固定成员", "Permanent agents")),
    count,
  );
  roster.classList.add("team-capacity");
  const rows = el("div", "team-options");
  const selectedIds = () => [lead, ...members].filter(Boolean);
  const missing = () => selectedIds().filter(
    (id) => !ready.some((c) => c.agent === teamClient(id)),
  );
  function removeInstance(id) {
    if (lead === id) lead = null;
    members.delete(id);
    writers.delete(id);
    delete roles[id];
  }
  function controls() {
    rows.replaceChildren();
    const selected = selectedIds();
    count.textContent = txt("已选 ", "Selected ") + selected.length + " / 4";
    const absent = [];
    for (const c of clients) {
      const instances = [
        c.agent,
        ...selected.filter((a) => a.startsWith(c.agent + ":")).sort(),
      ];
      for (const a of instances) {
        if (!c.path && !selected.includes(a)) {
          if (!selected.some((id) => teamClient(id) === c.agent))
            absent.push(instanceName(c.agent));
          continue;
        }
        const role = picker(
          [
            ["off", txt("未加入", "Not included")],
            ["lead", txt("主 Agent", "Lead")],
            ["member", txt("成员", "Member")],
          ],
          a === lead ? "lead" : members.has(a) ? "member" : "off",
          (v) => {
            if (v !== "off" && !selected.includes(a) && selected.length >= 4) {
              d.error.textContent = txt(
                "最多四个固定成员。还可以在对话中邀请子 Agent。",
                "Up to four permanent agents. Invite subagents in the chat.",
              );
              return controls();
            }
            d.error.textContent = "";
            if (v === "lead") {
              // Switching a solo lead should not add an unrequested second client.
              if (lead && !members.size) removeInstance(lead);
              else if (lead) members.add(lead);
              lead = a;
              members.delete(a);
            } else {
              if (lead === a) lead = null;
              if (v === "off") {
                removeInstance(a);
              } else members.add(a);
            }
            controls();
          },
        );
        const write = tick(txt("可写", "Write"), writers.has(a), (enabled) =>
          enabled ? writers.add(a) : writers.delete(a),
        );
        const checkbox = write.querySelector("input");
        checkbox.setAttribute("aria-label", instanceName(a) + txt(" 可写", " write access"));
        checkbox.disabled = !c.path || role.value === "off";
        role.id = "team-role-" + a;
        role.setAttribute(
          "aria-label",
          instanceName(a) + txt(" 角色", " role"),
        );
        const duty = input(
          txt("职责（可选）", "Responsibility"),
          roles[a] || "",
        );
        duty.setAttribute(
          "aria-label",
          instanceName(a) + txt(" 职责", " responsibility"),
        );
        duty.maxLength = 120;
        duty.disabled = !c.path || role.value === "off";
        duty.oninput = () => {
          roles[a] = duty.value;
        };
        const line = group(instanceBadge(a), role);
        if (role.value !== "off") line.append(duty, write);
        if (!c.path) {
          role.disabled = true;
          const remove = button("", () => {
            removeInstance(a);
            d.error.textContent = "";
            controls();
            (rows.querySelector(".desk-picker:enabled") || name).focus();
          });
          remove.title = txt("移除 ", "Remove ") + instanceName(a);
          remove.setAttribute("aria-label", remove.title);
          remove.append(icon("remove"));
          line.append(remove, el("span", "team-missing problem", txt(
            "未找到命令行工具。请安装后重新打开，或移除该实例。",
            "CLI unavailable. Install it and reopen this editor, or remove this instance.",
          )));
          rows.append(line);
          continue;
        }
        const duplicate = button("", () => {
          const next = [2, 3, 4]
            .map((n) => c.agent + ":" + n)
            .find((id) => !selected.includes(id));
          if (next && selected.length < 4) {
            members.add(next);
            d.error.textContent = "";
            controls();
            $("team-role-" + next)?.focus();
          }
        });
        duplicate.append(icon("add"));
        duplicate.title =
          txt("添加另一个 ", "Add another ") + instanceName(c.agent);
        duplicate.setAttribute("aria-label", duplicate.title);
        duplicate.disabled = selected.length >= 4 || !selected.includes(a);
        line.append(duplicate);
        line.title = c.path;
        rows.append(line);
      }
    }
    if (absent.length)
      rows.append(el("div", "team-absent", txt("未检测到 ", "CLI not found for ") +
        absent.join(txt("、", ", "))));
  }
  controls();
  d.body.append(
    field(txt("组名", "Team name"), name),
    field(txt("共享工作区", "Shared workspace"), group(path, browse)),
    roster,
    rows,
    el(
      "p",
      "team-note",
      txt(
        "只选主 Agent 就能开始。点 ＋ 添加同款成员，也可以在对话中邀请子 Agent。可写成员能直接修改共享目录里的文件。",
        "Start with just the lead. Use + for another instance or invite subagents in chat. Writers can edit files in the shared directory.",
      ),
    ),
  );
  d.actions(t("save"), async () => {
    if (!name.value.trim() || !path.value.trim())
      throw Error(txt("请填写组名并选择工作区", "Enter a name and workspace"));
    const unavailable = missing().map(instanceName).join(", ");
    if (unavailable)
      throw txt(
        "请先安装或移除 " + unavailable,
        "Install or remove " + unavailable + " first",
      );
    if (!ready.length)
      throw txt(
        "请先安装并登录一种支持的命令行工具，再重新打开协作组。",
        "Install and sign in to a supported CLI, then reopen the team editor.",
      );
    if (!lead) throw Error(txt("请选择一位主 Agent", "Choose a lead"));
    const data = {
      name: name.value.trim(),
      workspace: path.value.trim(),
      lead,
      members: [...members],
      roles: Object.fromEntries(
        Object.entries(roles).filter(
          ([a, v]) => (a === lead || members.has(a)) && v.trim(),
        ),
      ),
      writers: [...writers].filter((a) => a === lead || members.has(a)),
    };
    if (team) data.id = team.id;
    const saved = await teamRequest("save", { team: data });
    d.close();
    await selectTeam(saved.id);
  });
  name.focus();
}
function removeTeam(team) {
  const d = sheet(txt("删除协作组", "Delete team"));
  d.body.append(
    el("strong", "", team.name),
    el(
      "p",
      "",
      txt(
        "保留任务记录、已保存草稿及工作区文件。",
        "Keep task history, saved drafts and workspace files.",
      ),
    ),
  );
  d.actions(t("remove"), async () => {
    await teamRequest("remove", { id: team.id });
    d.close();
    await selectTeam(null);
  });
}

// Only use IDs explicitly recorded by this run. Members may no longer
// be in the current roster, or may have been assigned more than once.
function teamCodexRows(job) {
  const rows = [];
  if (job.codex?.id && teamClient(job.team.lead) === "codex") {
    rows.push({
      key: "codex:" + job.codex.id,
      call: null,
      title: instanceName(job.team.lead) + " · " + txt("主会话", "Lead thread"),
    });
  }
  for (const event of job.chat?.events || []) {
    if (event.type !== "delegate" || teamClient(event.to) !== "codex") continue;
    const id = job.chat.codex_threads?.[event.call];
    if (!id) continue;
    rows.push({
      key: "codex:" + id,
      call: event.call,
      viewOnly: job.chat.write_once?.includes(event.call),
      title: instanceName(event.to) + " · " + txt("指派 #", "Assignment #") + event.call +
        (event.task ? " · " + event.task.trim().replace(/\s+/g, " ").slice(0, 100) : ""),
    });
  }
  return rows;
}

function openTeamThread(job, id, call = null) {
  const project = job.team.workspace;
  const scope = { id: job.id, call };
  const key = "codex:" + id;
  return button(t("openCodex"), async (e) => {
    const control = e.currentTarget;
    const result = await requestCodexOpen(key, project, scope);
    if (!control.isConnected) return;
    if (result?.sent) feedback(txt("已发送打开请求", "Open request sent"));
    else checkCodexList(key, project, scope, result?.report || {status: "unavailable"});
  });
}

function appendThreadLinks(meta, id, label) {
  const thread = action(label, "team-path team-thread", () => copyValue(id));
  thread.append(el("code", "", id.slice(0, 8)), icon("duplicate"));
  thread.title = txt("复制会话 ID", "Copy thread ID") + " · " + id;
  thread.setAttribute("aria-label", label + " · " + thread.title);
  meta.append(thread);
}

function appendTeamCheck(meta, job, rows) {
  if (!rows.length || teamBusy(job.state)) return;
  const project = job.team.workspace;
  const check = action(
    t("checkCodex") + (rows.length > 1 ? " · " + rows.length : ""),
    "team-path check-codex",
    () => rows.length > 1
      ? checkCodexBatch(rows, project, job.id)
      : checkCodexList(rows[0].key, project, {
          id: job.id, call: rows[0].call,
          ...(job.chat?.write_once?.includes(rows[0].call) ? {viewOnly:true} : {}),
        }),
  );
  check.prepend(icon("refresh"));
  meta.append(check);
}

// Only the follow-up panel holds the member draft. This path never calls the
// lead composer or interprets a member response as a delegation.
function memberComposer(x, job, call, member, link, status, reload) {
  const client = teamClient(member);
  const app = names[client];
  const target = instanceName(member);
  const draft = TeamDrafts.target(job.team, job, call, member, link.id);
  const box = el("textarea", "desk-editor team-input member-input");
  box.placeholder = txt("单独追问 ", "Ask ") + target + "…";
  box.setAttribute("aria-label", box.placeholder);
  const saveDraft = TeamDrafts.bind(box, job.team, draft);
  const panel = el("div", "team-compose member-compose");
  const permissions = el("span", "desk-meta");
  const send = action(txt("发送给成员", "Send to member"), "primary", review);
  const toolbar = group(permissions, group(saveDraft, send));
  toolbar.classList.add("team-buttons");
  panel.append(box, toolbar);
  x.body.append(panel);
  panel.hidden = true;
  let page, checking = false;
  const canAsk = data => client === "codex" ? data?.review_revision : data?.member_version;
  const enable = () => {
    send.disabled = checking || !canAsk(page) || !box.value.trim();
  };
  box.oninput = enable;
  box.onkeydown = e => {
    if (!e.isComposing && (e.metaKey || e.ctrlKey) && e.key === "Enter") {
      e.preventDefault();
      if (!e.repeat) send.click();
    }
  };
  async function review() {
    if (send.disabled) return;
    const task = box.value.trim();
    if (new TextEncoder().encode(task).length > 32768) {
      x.error.textContent = txt("消息不能超过 32 KiB。", "Keep the message under 32 KiB.");
      return;
    }
    x.error.textContent = "";
    let reviewed = page;
    if (client === "codex") {
      checking = true;
      enable();
      const baseline = page;
      const previous = status.textContent;
      status.textContent = txt("正在核对 Codex 设置…", "Checking Codex settings…");
      try {
        reviewed = await teamRequest("member-history", { id: job.id, call, review_settings: true });
        if (!x.d.open || page !== baseline || box.value.trim() !== task) return;
        if (!reviewed.member_version || baseline.review_revision !== reviewed.review_revision)
          throw new Error("Refresh first");
      } catch (err) {
        if (!x.d.open || page !== baseline) return;
        await reload();
        x.error.textContent = /Refresh first|Another team/.test(String(err))
          ? txt("会话已变化或工作区正忙。请核对后再试。", "Session changed or workspace busy. Check before retrying.")
          : txt("无法核对 Codex 的模型或服务商。请检查原会话的服务配置。", "Check the model and original provider in Codex settings.");
        return;
      } finally {
        if (page === baseline) status.textContent = previous;
        checking = false;
        enable();
      }
    }
    const reviewedTotal = reviewed.total;
    const pageSettings = reviewed.settings_revision;
    const afterStop = reviewed.after_stop === true;
    const destination = reviewed.member_destination;
    const changed = destination?.state === "changed";
    const reviewSettings = changed || destination?.state === "unknown";
    const args = { id: job.id, call, version: reviewed.member_version };
    const confirm = sheet(txt("单独发送给 ", "Message ") + target);
    confirm.d.classList.add("member-confirm");
    const route = el("dl", "member-route");
    for (const [name, value] of [
      [client === "codex" ? txt("本次模型", "Model for this message") : client === "claude" ? txt("配置中的模型", "Configured model") : destination?.session_model ? txt("会话指定模型", "Session model") : txt("上次使用的模型", "Last model"),
        destination?.configured_model || destination?.session_model || destination?.last_model || txt("无法确定", "Unknown")],
      [destination?.pinned ? txt("原会话的地址", "Thread origin") : txt("配置中的地址", "Configured origin"), destination?.origin || txt("无法确定，请在 " + app + " 中核对", "Unknown. Check " + app + " settings.")],
    ]) route.append(el("dt", "", name), el("dd", "", value));
    confirm.body.append(
      row(permissions.textContent, job.team.workspace),
      route,
      el("p", "team-text", task),
      el("p", "team-note", txt(
        app + " 可能把消息和原会话发给当前服务商并产生费用。主 Agent 不会自动收到消息，但能看到共享文件的改动。",
        app + " may send your message and history to its provider and incur charges. The lead can see shared file changes.",
      )),
    );
    if (reviewSettings) {
      confirm.body.before(el("p", "team-note member-settings-note", changed
        ? txt(app + " 配置或模型已变更。即使域名相同，也请核对服务商和 API 路径。",
          app + " settings or model changed. Check the provider and API path even if the host looks the same.")
        : txt("请先核对 " + app + " 使用的服务商和 API 路径。",
          "Check the " + app + " provider and API path.")));
    }
    if (afterStop) confirm.body.after(el("p", "team-note member-stop-note", txt(
      "上次请求仍在上下文中，成员可能继续执行。请先检查文件改动，并在新消息中说明哪些步骤不要重复。",
      "The interrupted request remains in context. The member may act on it. Check file changes and specify what to skip in your new message.",
    )));
    const label = afterStop || reviewSettings ? txt("已核对，发送新消息", "Reviewed, send new message") : txt("确认发送", "Confirm & send");
    confirm.actions(label, async () => {
      confirm.close();
      x.d.dataset.busy = "1";
      x.body.inert = true;
      x.error.textContent = "";
      status.textContent = txt("成员正在回复…", "Waiting for member…");
      let cancelling = false;
      const cancel = button(txt("停止", "Stop"), async () => {
        if (cancelling) return;
        cancelling = true;
        status.textContent = txt("正在停止…", "Stopping…");
        try {
          await teamRequest("member-cancel", args);
        } catch {
          cancelling = false;
          status.textContent = txt("正在核对执行状态…", "Checking progress…");
        }
      });
      x.bar.replaceChildren(cancel);
      try {
        await teamRequest("member-say", { ...args, task, after_stop: afterStop, confirm_settings: reviewSettings });
        await TeamDrafts.sent(draft, task);
        box.value = "";
        box.dispatchEvent(new Event("input"));
        await reload();
      } catch (err) {
        const latest = await reload();
        const last = latest?.turns.at(-1);
        if (latest?.after_stop && latest.total === reviewedTotal + 1 && last?.aborted &&
            last.messages[0]?.type === "user" && last.messages[0].text === task) {
          box.value = "";
          box.dispatchEvent(new Event("input"));
          enable();
          return;
        }
        if (/Refresh first/.test(String(err)) && latest?.settings_revision && pageSettings !== latest.settings_revision) {
          x.error.textContent = txt(app + " 配置已变化，本次未发送。请重新核对。", app + " settings changed. Nothing sent. Review again.");
          return;
        }
        x.error.textContent = /Refresh first|Another team|version and session/.test(String(err))
          ? txt("会话、权限或客户端版本已变化，或工作区正忙。本次未发送，请核对后再试。", "Session, permissions or client changed, or the workspace is busy. Nothing sent. Check before retrying.")
          : txt("未能确认回复。请先核对会话和文件改动，避免重复发送。", "Reply unconfirmed. Check history and file changes before retrying.");
      } finally {
        delete x.d.dataset.busy;
        x.body.inert = false;
        x.actions();
        if (!panel.hidden) box.focus();
      }
    });
  }
  return (data) => {
    page = data;
    panel.hidden = !canAsk(data) || data.busy;
    permissions.textContent = target + " · " + (data?.write
      ? txt("可编辑文件", "Can edit files") : txt("只读", "Read only"));
    enable();
  };
}

async function viewMemberHistory(job, call, id, member) {
  const app = names[teamClient(member)];
  const client = teamClient(member);
  const link = client === "codex"
    ? { id, write: job.chat.codex_permissions?.[call] }
    : client === "claude" ? job.chat.claude_threads[call] : job.chat.opencode_threads[call];
  const viewOnly = job.chat.write_once?.includes(call);
  const x = sheet(viewOnly ? txt("指派历史", "Assignment history") : txt("与成员对话", "Chat with member"));
  x.d.classList.add("member-history");
  const meta = group(instanceBadge(member),
    el("span", "desk-meta", txt("指派 #", "Assignment #") + call),
    el("code", "", id.slice(0, 8)));
  const status = el("div", "member-status");
  status.setAttribute("aria-live", "polite");
  const list = el("div", "member-turns");
  list.tabIndex = 0;
  list.setAttribute("role", "region");
  list.setAttribute("aria-label", txt("后续消息", "Follow-up messages"));
  const newer = button(txt("刷新", "Refresh"), () => load());
  const earlier = button(txt("更早的对话", "Earlier turns"), () => load(cursor));
  earlier.hidden = true;
  const nav = group(status, earlier, newer);
  nav.classList.add("member-nav");
  const note = el("p", "team-note");
  x.d.classList.add("direct-member");
  nav.prepend(meta);
  x.body.append(nav, list, note);
  const update = viewOnly ? null : memberComposer(x, job, call, member, link, status, () => load());
  let cursor, task;
  function render(turn) {
    const item = el("article", "member-turn");
    item.dataset.number = turn.number;
    if (turn.aborted) item.append(el("small", "desk-meta", txt("此轮已中止", "Turn interrupted")));
    for (const m of turn.messages) {
      if (m.type === "user") {
        item.append(el("p", "team-text team-user", m.text));
      } else if (m.type === "reply") {
        const answer = el("p", "team-text team-answer", m.text);
        item.append(instanceBadge(member), answer);
        if (!turn.aborted && teamComposer(job)) {
          const add = teamQuoteButton(job, member, call, answer, {number: turn.number, panel: x});
          add.setAttribute("aria-label", add.textContent + " · #" + turn.number);
          item.append(add);
        }
      }
    }
    if (!(turn.aborted && teamClient(member) === "claude") &&
        (turn.omitted || !turn.messages.length)) item.append(el("small", "desk-meta",
      txt("有内容未显示，请在 " + app + " 中查看。", "Some content is omitted. Check " + app + " for details.")));
    return item;
  }
  async function load(before) {
    const request = task = Symbol();
    x.error.textContent = "";
    list.inert = newer.disabled = earlier.disabled = true;
    status.textContent = txt("正在读取…", "Reading…");
    try {
      const data = await teamRequest("member-history", { id: job.id, call, before });
      if (!x.d.open || request !== task) return;
      if (data?.thread_id !== id || data.call !== call || data.member !== member)
        throw new Error("Member changed");
      if (link.write != null && data.write !== link.write && (client !== "codex" || data.review_revision))
        throw new Error("Permissions changed");
      if (!before) {
        update?.(data.write_once ? null : data);
        if (data.busy)
          note.textContent = txt("上轮尚未结束或无法确认已停止。请在 " + app + " 核对后刷新。", "The last turn is unfinished or its stop could not be verified. Check " + app + ", then refresh.");
        else if (viewOnly || data.write_once)
          note.textContent = TeamAccess.history();
        else if (data.project_folder === "misplaced")
          note.textContent = projectFolderNotice(data.project_folder);
        else if (data.member_destination?.state === "unreadable")
          note.textContent = txt("无法核对 " + app + " 配置。请检查客户端安装、配置文件路径、权限和 JSON 格式，然后刷新。", "Can't verify " + app + " settings. Check the installation, file paths, permissions and JSON syntax, then refresh.");
        else if (!data.member_version && !data.review_revision)
          note.textContent = txt("仅可查看。请检查当前组成员、写权限和本机 " + app + " 数据目录。", "Viewing only. Check the current roster, write access and local " + app + " data directory.");
        else if (data.after_stop)
          note.textContent = txt("上轮已中止。请先检查文件改动，再发送新消息。", "Last turn interrupted. Check file changes before sending a new message.");
        else
          note.textContent = txt("仅手动引用的内容会加入主对话草稿。", "Only replies you quote are added to the lead draft.");
      }
      const rows = data.turns.map(render);
      if (!before && !data.total) {
        const index = job.chat.events.findIndex(e => e.type === "delegate" && e.call === call);
        const assignment = job.chat.events[index];
        const report = job.chat.events[index + 1];
        const interrupted = !report && job.state === "interrupted";
        if (assignment && (interrupted || report?.type === "stopped")) {
          const original = el("article", "member-turn original-report");
          original.append(
            el("small", "desk-meta", interrupted || report.reason === "interrupted"
              ? txt("原指派中断，请检查工作区改动", "Assignment interrupted. Check workspace changes.")
              : txt("原指派已停止", "Assignment stopped")),
            el("p", "team-text", assignment.task),
          );
          rows.push(original);
        } else if (assignment && report?.type === "report" && report.call === call) {
          const original = el("article", "member-turn original-report");
          original.append(
            el("small", "desk-meta", txt("原指派", "Original assignment")),
            el("p", "team-text", assignment.task),
            el("small", "desk-meta", txt("成员报告", "Member report")),
            el("p", "team-text", report.text),
          );
          rows.push(original);
        }
      }
      const height = list.scrollHeight;
      const top = list.scrollTop;
      if (!before) list.replaceChildren();
      list.prepend(...rows);
      list.hidden = !list.childElementCount;
      cursor = data.before;
      earlier.hidden = !cursor;
      status.textContent = (data.total
        ? txt(data.total + " 轮后续对话", data.total + (data.total === 1 ? " follow-up" : " follow-ups"))
        : txt("暂无后续对话", "No follow-ups yet")) +
        (data.busy ? txt(" · 未完成", " · Unfinished") : "");
      list.scrollTop = before ? top + list.scrollHeight - height : data.total ? list.scrollHeight : 0;
      return data;
    } catch (error) {
      if (!x.d.open || request !== task) return;
      update?.(null);
      list.replaceChildren();
      list.hidden = earlier.hidden = true;
      status.textContent = txt("无法读取后续对话", "Follow-ups unavailable");
      x.error.textContent = String(error).includes("archived")
        ? txt("本机未找到成员会话，请检查是否已归档。", "The member thread may be archived or unavailable locally.")
        : txt("无法核对本地记录，请在 " + app + " 中查看。", "Could not verify the local thread. Check " + app + ".");
    } finally {
      if (request === task) list.inert = newer.disabled = earlier.disabled = false;
    }
  }
  await load();
  return x;
}

function resumeClaudeMember(job, call, member) {
  const { id, write } = job.chat.claude_threads[call];
  const workspace = job.team.workspace;
  const x = sheet(txt("在终端继续对话", "Continue in Terminal"));
  x.body.append(
    row(instanceName(member) + txt(" · 指派 #", " · Assignment #") + call, workspace),
    el("p", "", write
      ? txt("允许读取和编辑文件，编辑会自动获批。", "File reads and edits are enabled. Edits are approved automatically.")
      : txt("只启用文件读取和搜索。", "Only file reads and searches are enabled.")),
    el("p", "team-note", txt(
      "将在 macOS 终端打开原会话，不会自动发消息。请确认项目可信，并在发送前核对终端中的服务配置。",
      "Opens the original session in macOS Terminal without sending a message. Trust the project and check the provider in Terminal before sending.",
    )),
  );
  x.actions(txt("打开终端", "Open Terminal"), async () => {
    try {
      await invoke("resume_claude_member", { run: job.id, call, session: id, workspace, write });
      x.close();
    } catch (error) {
      x.error.textContent = /active|running/.test(String(error))
        ? txt("会话或工作区正在使用，请稍后重试。", "The session or workspace is busy. Try again later.")
        : txt("无法打开会话，请检查本地记录、成员权限和终端授权。", "Check local history, member permissions and Terminal access.");
    }
  });
}

function memberThreadLinks(job, call, id, member, canOpen) {
  const meta = el("div", "team-meta team-member-links");
  const viewOnly = job.chat?.dismissed?.includes(member) || job.chat?.write_once?.includes(call);
  const codex = teamClient(member) === "codex";
  const opencode = teamClient(member) === "opencode";
  appendThreadLinks(meta, id, txt("成员会话", "Member thread"));
  if (codex) appendTeamCheck(meta, job, [{ key: "codex:" + id, call }]);
  if (canOpen) meta.append(action(
    viewOnly ? txt("查看历史", "View history") : txt("与成员对话", "Chat with member"), "team-path member-followups",
    () => viewMemberHistory(job, call, id, member),
  ));
  if (canOpen && !viewOnly && !opencode && (!codex || !teamBusy(job.state)) && /Mac/.test(navigator.platform)) {
    const open = codex
      ? openTeamThread(job, id, call)
      : button(txt("在终端继续", "Continue in Terminal"), () =>
          resumeClaudeMember(job, call, member));
    open.className = "team-path team-open-member";
    meta.append(open);
  }
  return meta;
}

function dismissGuest(job, id) {
  const d = sheet(txt("移出子 Agent", "Remove subagent"));
  d.body.append(
    instanceBadge(id),
    el("p", "", txt(
      "移出后不能再给它派任务或单独追问。已完成的报告、会话和文件改动都会保留。",
      "This subagent will no longer receive tasks or private follow-ups. Reports, threads and file changes will stay.",
    )),
  );
  d.actions(txt("移出", "Remove"), async () => {
    await teamRequest("dismiss", { id: job.id, version: job.version, member: id });
    d.close();
    if (toolPage === "teams" && teamPage.run === job.id) await refreshPage();
  });
  d.bar.querySelector(".secondary").focus();
}

function guestRoster(job, memberBadge, access) {
  const section = el("div", "team-guests");
  section.setAttribute("aria-label", txt("本次对话的子 Agent", "Subagents in this chat"));
  section.setAttribute("role", "group");
  for (const [id, scope] of Object.entries(job.chat.guests)) {
    const item = group(
      memberBadge(id),
      el("small", "", scope.role + " · " + access(id, scope.write)),
    );
    if (!teamBusy(job.state) && job.state !== "review") {
      const remove = button(txt("移出", "Remove"), () => dismissGuest(job, id));
      remove.setAttribute("aria-label", txt("移出 ", "Remove ") + instanceName(id));
      remove.className = "team-path team-dismiss";
      item.append(remove);
    }
    section.append(item);
  }
  return section;
}

function teamOverview(team, actions, job, memberBadge = instanceBadge) {
  const root = el("section", "team-overview");
  const path = action(team.workspace, "team-path", () =>
    copyValue(team.workspace),
  );
  path.prepend(icon("folder"));
  path.title = t("copyPath");
  const lineup = el("div", "team-roster");
  const chat = job?.chat;
  const last = chat?.events?.findLastIndex(e => e.type === "user") ?? -1;
  const parallel = new Set();
  if (last >= 0 && chat.parallel) {
    for (const event of chat.events.slice(last + 1)) {
      if (event.type === "delegate" && chat.parallel[event.call]) parallel.add(event.to);
    }
    if (parallel.size) parallel.add(team.lead);
  }
  const access = (id, write) => {
    if (!write) return txt("只读", "Read only");
    if (!parallel.has(id)) return txt("可写", "Write");
    return teamBusy(job.state)
      ? txt("本轮只读", "Read only this turn")
      : txt("默认可写", "Write by default");
  };
  for (const a of [team.lead, ...team.members]) {
    const item = group(
      memberBadge(a),
      el(
        "small",
        "",
        [
          a === team.lead ? txt("主 Agent", "Lead") : "",
          team.roles?.[a],
          access(a, team.writers.includes(a)),
        ]
          .filter(Boolean)
          .join(" · "),
      ),
    );
    lineup.append(item);
  }
  const meta = el("div", "team-meta");
  meta.append(path);
  if (job?.codex?.id && teamClient(team.lead) === "codex") {
    const id = job.codex.id;
    const label =
      {
        native: txt("Codex 原生会话", "Native Codex thread"),
        copy: txt("Codex 副本", "Codex copy"),
        resumed_copy: txt("Codex 副本已接续", "Resumed Codex copy"),
      }[job.codex_origin] || txt("Codex 会话", "Codex thread");
    appendThreadLinks(meta, id, label);
  }
  if (job) appendTeamCheck(meta, job, teamCodexRows(job));
  root.append(heading(team.name, actions), meta, lineup);
  if (job?.chat?.guests && Object.keys(job.chat.guests).length)
    root.append(guestRoster(job, memberBadge, access));
  return root;
}

function reviewDestination(review, action, {route, auto_invite, parallel, choose_from, max_reviewers, share_reports, task_override, write_once, allow_write} = {}) {
  const approving = action === "approve";
  const summarizing = action === "summarize";
  const profiles = review.temporary_profiles;
  const sameOrigin =
    !review.unknown_previous && review.previous === review.current;
  const title = profiles
    ? txt("仅本次使用已保存的方案", "Use a saved profile once")
    : review.pinned
      ? txt("Codex 会话沿用原供应商", "Codex keeps the original provider")
      : review.unknown_previous
        ? txt("确认 Codex 续聊地址", "Check the Codex destination")
        : sameOrigin
          ? txt("Codex 服务配置已变更", "Codex service settings changed")
          : txt("Codex API 地址已变更", "Codex destination changed");
  const x = sheet(title);
  x.d.classList.add("team-destination");
  x.d.setAttribute("aria-label", title);
  const routes = el("dl");
  const fallback = txt("客户端默认地址", "Client default");
  if (!profiles && !sameOrigin)
    routes.append(
      el("dt", "", txt("上次", "Previous")),
      el(
        "dd",
        "",
        review.unknown_previous
          ? txt("旧会话未记录", "Not recorded")
          : review.previous || fallback,
      ),
    );
  routes.append(
    el(
      "dt",
      "",
      review.pinned
        ? txt("主 Agent", "Lead")
        : sameOrigin
          ? txt("主机", "Host")
          : txt("本次", "Current"),
    ),
    el("dd", "", review.current || fallback),
  );
  if (review.pinned)
    routes.append(
      el("dt", "", txt("当前默认", "Default")),
      el("dd", "", review.default_origin || fallback),
    );
  if (review.expired)
    x.body.append(
      el(
        "p",
        "problem",
        txt(
          "上次确认已失效，本次操作尚未执行。请重新核对。",
          "The previous confirmation expired. Nothing ran. Review the updated details.",
        ),
      ),
    );
  let token = review.token;
  if (profiles) {
    const label = txt("主 Agent 的 API 方案", "Lead API profile");
    const name = (p) => p.name + " · " + p.model;
    const choose = el("div", "team-profile");
    choose.append(el("span", "", label));
    if (profiles.length === 1) {
      choose.append(el("strong", "", name(profiles[0])));
      token = profiles[0].token;
    } else {
      const options = [
        ["", txt("选择方案", "Select a profile")],
        ...profiles.map((p, i) => [String(i), name(p)]),
      ];
      choose.append(
        picker(
          options,
          "",
          (index) => {
            token = profiles[index]?.token;
            x.d.querySelector("button.primary").disabled = !token;
          },
          { id: "team-profile-choice", label },
        ),
      );
    }
    x.body.append(choose);
  }
  x.body.append(routes);
  if (approving && (write_once || allow_write))
    x.body.append(el("p", "team-attachment-notice", TeamAccess.review(write_once ? "once" : "chat")));
  if (route?.length) x.body.append(TeamRoute.summary(route));
  if (choose_from?.length) x.body.append(TeamAutoInvite.parallelSummary(choose_from, max_reviewers));
  if (parallel?.length) x.body.append(TeamAutoInvite.parallelSummary(parallel));
  if (auto_invite?.length) x.body.append(TeamAutoInvite.summary(auto_invite));
  if (share_reports?.length) x.body.append(teamAttachmentNotice(share_reports));
  if (task_override) {
    x.body.append(el("strong", "", txt("修改后的任务", "Edited task")),
      el("p", "team-task-copy", task_override));
  }
  if (profiles)
    x.body.append(
      el(
        "p",
        "team-note",
        txt(
          "已按原会话的完整 API 地址匹配。所选方案只用于主 Agent 本次操作，不改全局配置。独立 Codex 成员仍使用默认服务。",
          "The full API URL matches this thread. Only the lead uses this profile for this action. Global settings and separate Codex members keep the default.",
        ),
      ),
    );
  else if (review.pinned)
    x.body.append(
      el(
        "p",
        "team-note",
        txt(
          "主 Agent 继续使用这条会话绑定的供应商。单独启动的 Codex 成员可能将任务发送给当前默认服务。",
          "The lead keeps this thread’s provider. Separate Codex members may send assignments to the current default service.",
        ),
      ),
    );
  else if (sameOrigin)
    x.body.append(
      el(
        "p",
        "team-note",
        txt(
          "主机相同，但供应商或网址的其他部分发生了变化。请核对 Codex 配置。",
          "The host looks the same, but the provider or another part of the URL changed. Check your Codex settings.",
        ),
      ),
    );
  x.body.append(
    el(
      "p",
      "caution",
      summarizing
        ? txt(
            "确认后会将已保存的报告和会话历史发送至主 Agent 的服务。不会重新执行成员任务。",
            "This sends saved reports and conversation history to the lead’s service. Members will not run again.",
          )
        : approving
        ? txt(
            "确认后会执行指派。成员报告和会话历史可能发送至主 Agent 的服务。",
            "Approval runs the delegation. Reports and earlier messages may be sent to the lead’s service.",
          )
        : txt(
            "继续对话可能将历史消息、工具调用和结果发送至主 Agent 的服务。取消会保留草稿。",
            "Continuing may send earlier messages, tool calls and results to the lead’s service. Cancel to keep your draft.",
          ),
    ),
  );
  return new Promise((resolve) => {
    let confirmed = false;
    x.d.addEventListener("close", () => resolve(confirmed), { once: true });
    x.actions(
      summarizing
        ? txt("确认并汇总", "Confirm summary")
        : approving
        ? txt("确认并指派", "Approve delegation")
        : txt("确认并发送", "Confirm and send"),
      () => {
        if (!token) return;
        confirmed = token;
        x.close();
      },
    );
    x.d.querySelector("button.primary").disabled = !token;
    x.d.querySelector("button.secondary").focus();
  });
}

async function refreshChangedThread(id) {
  if (toolPage !== "teams" || teamPage.run !== id) return;
  await refreshPage();
  if (toolPage === "teams" && teamPage.run === id)
    feedback(txt(
      "Codex 对话已更新，操作未执行。请核对最新消息。",
      "Codex has new activity. Nothing ran. Review the latest messages.",
    ));
}

async function launchTeam(action, options, team) {
  const token = toolRequest;
  const waiting = el("p", "team-note", txt("正在启动…", "Starting…"));
  area().append(waiting);
  // Read progress from the same run record that is available in the CLI.
  const watch = setTimeout(async () => {
    try {
      const data = await teamRequest("list");
      if (toolRequest !== token) return;
      const running = data.jobs.find(
        (j) => j.team === team.id && teamBusy(j.state),
      );
      if (running && (!teamPage.run || running.id === teamPage.run))
        await selectTeam(team.id, running.id);
    } catch (e) {
      if (token === toolRequest) feedback(String(e));
    }
  }, 450);
  try {
    const job = await teamRequest(action, options);
    if (job.state === "destination_review") {
      clearTimeout(watch);
      waiting.remove();
      if (token !== toolRequest || teamPage.run !== options.id) return;
      const approved = await reviewDestination(job.destination_review, action, options);
      if (approved && token === toolRequest && teamPage.run === options.id)
        return await launchTeam(
          action,
          { ...options, confirm_destination: approved },
          team,
        );
      return;
    }
    if (options.task && !["failed", "cancelled", "interrupted"].includes(job.state)) {
      const draft = TeamDrafts.target(team, action === "say" ? {id:options.id} : null);
      await TeamDrafts.sent(draft, options.task, options.route);
    }
    logTeamNotice(job);
    if (
      toolPage === "teams" &&
      teamPage.id === team.id &&
      (token === toolRequest || teamPage.run === job.id)
    )
      await selectTeam(team.id, job.id);
  } catch (err) {
    if (String(err).includes("Invalid task edit:")) {
      feedback(txt("无法应用改稿。请核对最新指派，任务正文须为 1 至 8192 字节且不能全为空白。", "Check the latest assignment and enter a nonblank task of up to 8192 UTF-8 bytes."));
    } else if (String(err).includes("Invalid report sharing:")) {
      feedback(txt("无法附带这些报告，请刷新后重新选择。", "Refresh and select available reports again."));
    } else if (String(err).includes("Invalid write once:")) {
      feedback(txt("这次写入授权已不可用。请刷新后核对子 Agent 和任务。", "This write grant is unavailable. Refresh and check the subagent and task."));
    } else if (String(err).includes("Invalid parallel review:")) {
      feedback(txt("复核成员或可用名额已变化。请刷新并重新选择，草稿已保留。",
        "Reviewers or available seats changed. Refresh and select again. Your draft is still here."));
    } else if (String(err).includes("Invalid auto invite:")) {
      feedback(txt(
        "可用客户端或名额已变化，请刷新后重新选择。草稿已保留。",
        "Refresh Teams and check the available clients and seats. Your draft is still here.",
      ));
    } else if (String(err).includes("Invalid route:")) {
      feedback(txt(
        "指派名单已不可用，请刷新后重新选择。草稿已保留。",
        "Check the assignment order after refreshing Teams. Your draft is still here.",
      ));
    } else if (String(err).includes("Codex conversation changed")) {
      await refreshChangedThread(options.id);
    } else if (
      /active writer|Codex session is busy|active Codex thread/.test(
        String(err),
      )
    ) {
      feedback(
        txt(
          "Codex 正占用这条会话。请先在 Codex 关闭该会话，再重试。当前操作未执行。",
          "Codex is using this thread. Close it in Codex, then retry. No action was taken.",
        ),
      );
    } else if (
      /Codex rejected the temporary profile|different model for this temporary profile/.test(
        String(err),
      )
    ) {
      feedback(
        txt(
          "Codex 无法使用该临时方案。请核对模型和客户端版本，或恢复原配置后重试。",
          "Codex could not use this temporary profile. Check the model and client version or restore your original settings.",
        ),
      );
    } else if (String(err).includes("Codex thread provider unavailable")) {
      if (token !== toolRequest) return;
      const x = sheet(
        txt("原 Codex 供应商不可用", "Original Codex provider unavailable"),
      );
      x.d.classList.add("team-provider-missing");
      x.body.append(
        el(
          "p",
          "",
          txt(
            "这条会话绑定的供应商已从 Codex 配置中移除。请恢复原供应商再重试，或新建对话使用当前配置。草稿和待确认的指派会保留。",
            "This thread’s provider is missing from Codex settings. Restore it and retry, or start a new chat with the current provider. Drafts and pending delegations are preserved.",
          ),
        ),
      );
      x.actions(txt("查看 API 配置", "View API settings"), async () => {
        x.close();
        apiApp = "codex";
        setTool("api");
        await refreshPage();
      });
    } else if (
      /Cannot verify the Codex destination|Codex destination (review expired|changed during startup)/.test(
        String(err),
      )
    ) {
      feedback(
        txt(
          "无法确认 Codex 当前地址，操作未执行。请核对配置后重试。",
          "Couldn't verify the Codex destination. No action was taken. Check the settings and retry.",
        ),
      );
    } else throw err;
  } finally {
    clearTimeout(watch);
    waiting.remove();
  }
}

function composer(team, job = null, clients = [], note = null) {
  const panel = el("div", "team-compose");
  const box = el("textarea", "desk-editor team-input");
  const draft = TeamDrafts.target(team, job);
  const lead = instanceName(team.lead);
  const pending = job?.state === "review";
  box.placeholder = pending
    ? txt(
        "发送新指令会替换待确认的指派…",
        "New instructions replace the pending delegation…",
      )
    : txt(
        "给 " + lead + " 发消息，输入 @ 点名或邀请子 Agent…",
        "Message " + lead + ". Type @ to assign or invite a subagent…",
      );
  box.setAttribute("aria-label", txt("发给 ", "Message ") + lead);
  const saveDraft = TeamDrafts.bind(box, team, draft);
  const auto = tick(txt("本轮自动执行指派", "Auto-approve this turn"), false);
  const automatic = auto.querySelector("input");
  auto.title = txt(
    "仅自动执行固定成员的任务。要让主 Agent 自动邀请新成员，请取消勾选后打开邀请菜单。",
    "Auto-approve fixed members only. Uncheck to allow new read-only helpers from the invitation menu.",
  );
  const routing = TeamRoute.create(team, job, clients, box, {
    automatic, send: review => send(job ? "say" : "chat", review),
  });
  const send = async (action, review) => {
    const task = box.value.trim();
    if (!task || box.readOnly || routing.refresh()) return;
    const route = [...box.teamRoute];
    if (route.length && action === "plan") return;
    if (review && (route.length || automatic.checked || action === "plan" || pending)) return;
    box.readOnly = true;
    try {
      await launchTeam(
        action,
        {
          ...(job
            ? { id: job.id, version: job.version, team }
            : { id: team.id, team }),
          task,
          ...(route.length ? {route} : {}),
          ...review,
          auto: !route.length && automatic.checked,
        },
        team,
      );
    } finally {
      box.readOnly = false;
    }
  };
  const submit = button(
    txt("发给 ", "Send to ") + lead,
    () => send(job ? "say" : "chat"),
    true,
  );
  submit.title = txt("发送", "Send") + " · ⌘ / Ctrl + Enter";
  const plan = button(txt("生成分工", "Plan task"), () => send("plan"));
  plan.title = txt(
    "所有成员依次执行，后续成员会收到原始需求和先前的报告",
    "All members run in order and receive the request and earlier reports",
  );
  const fixed = team.members.length > 0;
  const actions = group(saveDraft, submit);
  if (fixed && !job) submit.before(plan);
  const bar = group(actions);
  if (fixed) bar.prepend(auto);
  if (!pending) (fixed ? actions : bar).prepend(routing.trigger);
  bar.classList.add("team-buttons");
  box.oninput = () => {
    const invalid = routing.refresh();
    const ordered = box.teamRoute.length > 0;
    if (ordered) automatic.checked = false;
    automatic.disabled = ordered;
    auto.hidden = plan.hidden = ordered;
    if (note && note.dataset.ordered !== String(ordered)) {
      note.dataset.ordered = String(ordered);
      note.textContent = teamComposeNote(team, ordered);
    }
    plan.disabled = ordered || !box.value.trim();
    submit.disabled = !!invalid || !box.value.trim();
  };
  box.onkeydown = (e) => {
    if (!e.defaultPrevented && !e.isComposing && e.keyCode !== 229 &&
        (e.metaKey || e.ctrlKey) && e.key === "Enter") {
      e.preventDefault();
      submit.click();
    }
  };
  box.oninput();
  panel.append(routing.strip, box, bar);
  return panel;
}
function teamComposeNote(team, ordered) {
  if (ordered) return txt(
    "主 Agent 按顺序指派，每一步都需要确认。任务、文件内容和报告可能发给模型服务商并产生费用。",
    "The lead follows your order. Each step needs approval. Tasks, files and reports may be sent to providers and incur charges.",
  );
  return !team.members.length ? txt(
    "默认逐次确认。可在邀请菜单里允许主 Agent 为这条消息自动邀请只读成员。任务和文件内容可能发给模型服务商并产生费用。",
    "Review each task by default, or allow read-only invitations for one message. Providers may receive tasks and file contents and charge for usage.",
  ) : txt(
    "对话中可选择给成员附带哪些报告。「生成分工」会把原始需求和此前的报告发给后续成员。任务、文件和报告可能发给模型服务商并产生费用。",
    "In chat, you choose which reports to attach. Plan task shares your request and earlier reports with later members. Providers may receive tasks, files and reports and charge for usage.",
  );
}
function composeTeam(team, clients) {
  const edits = group(
    button(txt("编辑组", "Edit team"), () => editTeam(clients, team)),
    button(t("remove"), () => removeTeam(team)),
  );
  const note = el("p", "team-note");
  area().replaceChildren(teamOverview(team, edits), composer(team, null, clients, note), note);
}
function codexControls(job, controls, main) {
  if (teamClient(job.team.lead) !== "codex") return;
  if (
    !job.codex &&
    job.state !== "done" &&
    !(job.chat && ["failed", "cancelled"].includes(job.state))
  )
    return;
  const changed =
    job.codex_error === "Codex session has changed" ||
    job.codex_error === "Codex session diverged";
  if (job.codex_error === "Codex session is busy") {
    main.append(
      el(
        "p",
        "team-note",
        txt(
          "Codex 仍在回复，结束后可点「同步到 Codex」补上本轮。",
          "Codex is still replying. Sync again after it finishes.",
        ),
      ),
    );
  } else if (changed) {
    main.append(
      el(
        "p",
        "team-note",
        txt(
          "已同步的历史有改动，已停止追加。两边记录均保留。",
          "The Codex thread changed. Sync stopped to keep both histories intact.",
        ),
      ),
    );
  } else if (job.codex_error) {
    main.append(
      el(
        "p",
        "problem",
        txt("Codex 同步失败。", "Codex sync failed. ") + job.codex_error,
      ),
    );
  }
  if (!changed && (!job.codex || job.codex_error)) {
    controls.append(
      button(txt("同步到 Codex", "Sync to Codex"), async () => {
        await teamRequest("codex", { id: job.id });
        if (teamPage.run === job.id && toolPage === "teams")
          await refreshPage();
        feedback(txt("已同步到 Codex", "Synced to Codex"));
      }),
    );
  }
  if (job.codex && !teamBusy(job.state) && /Mac/.test(navigator.platform))
    controls.append(openTeamThread(job, job.codex.id));
}

// The latest native user message can change the scope of an older assignment.
// Only show messages since the lead's last Turnraft turn. Never route them.
function recentCodexActivity(job) {
  const count = job.desktop.recent_turns;
  const label = zh
    ? "Codex 中新增 " + count + " 轮对话"
    : count + (count === 1 ? " new turn in Codex" : " new turns in Codex");
  const section = el("section", "team-recent-codex");
  const latest = job.desktop.messages.slice(job.desktop.recent_from)
    .findLast((m) => m.type === "user");
  section.append(el("strong", "", label));
  if (latest) {
    section.append(
      el("small", "", txt("最近一条用户消息", "Latest user message")),
      el("p", "team-text", latest.text),
    );
  } else {
    section.append(el("p", "team-text", txt(
      "请先在 Codex 中核对最新记录。",
      "Check the latest activity in Codex before continuing.",
    )));
  }
  return section;
}

function teamAttachmentNotice(ids) {
  return el("p", "team-attachment-notice", txt("本次附带报告 ", "Reports to attach ") + TeamReports.numbers(ids));
}

function approveTeamCall(job, event, permission, selection, options = {}) {
  const edit = event.task === job.chat.events.at(-1).task ? {} : {task_override: event.task};
  const reports = selection?.length ? {share_reports: [...selection]} : {};
  const approve = () => launchTeam("approve", {
    id: job.id, version: job.version, ...options, ...reports, ...edit,
  }, job.team);
  if (!job.desktop?.recent_turns) return approve();
  const x = sheet(txt("核对指派", "Review delegation"));
  x.d.classList.add("team-delegation-review");
  const assignment = el("section", "team-original-task");
  assignment.append(
    group(instanceBadge(event.to), el("small", "", permission)),
    el("p", "team-text", event.task),
  );
  if (reports.share_reports) assignment.append(teamAttachmentNotice(reports.share_reports));
  x.body.append(
    recentCodexActivity(job),
    assignment,
    el("p", "team-note", txt(
      "确认后，成员将执行上面的任务。要修改内容，请取消并选择「编辑任务」。",
      "The member will receive the task above. To change it, cancel and choose Edit task.",
    )),
  );
  x.actions(txt("确认指派", "Approve delegation"), async () => {
    x.close();
    if (toolPage === "teams" && teamPage.run === job.id) await approve();
  });
  x.d.querySelector("button.secondary").focus();
}

function guestApproval(job, event, invitation, selection, scope) {
  const box = el("div", "team-guest-review");
  const access = TeamAccess.chooser(box, job, event, invitation, scope);
  const approve = button(
    job.desktop?.recent_turns ? txt("核对指派", "Review delegation")
      : invitation ? txt("邀请并执行", "Invite and run") : txt("确认指派", "Approve delegation"),
    async () => {
      const mode = access();
      const permission = mode === "once" ? TeamAccess.once() :
        mode === "read" ? TeamAccess.readonly() : TeamAccess.ongoing();
      const options = { invite: true, allow_write: mode === "chat" };
      if (mode === "once") options.write_once = true;
      box.inert = true;
      try {
        await approveTeamCall(job, event, permission, selection, options);
      } finally {
        box.inert = false;
        TeamAccess.reset(box);
      }
    }, true,
  );
  const decline = button(invitation ? txt("拒绝邀请", "Decline") : txt("取消指派", "Cancel assignment"), async () => {
    await teamRequest("cancel", { id: job.id, version: job.version });
    if (toolPage === "teams" && teamPage.run === job.id) await refreshPage();
  });
  const buttons = group(decline, approve);
  buttons.classList.add("team-guest-buttons");
  box.append(buttons);
  return box;
}

function savedReports(job) {
  if (!job.chat)
    return job.assignments.map((a, i) => ({ ...a, text: job.results[i] }));
  const reports = [];
  const events = job.chat.events;
  for (let i = events.length - 1; i > 0 && events[i].type !== "user"; i--) {
    const event = events[i];
    if (event.type === "report")
      reports.unshift({ agent: event.from, task: events[i - 1].task, text: event.text });
  }
  return reports;
}

function summaryRecovery(job, team) {
  if (
    !job.summary_reports || job.desktop?.busy || job.desktop_error ||
    !team || JSON.stringify(team) !== JSON.stringify(job.team)
  ) return null;
  const reports = savedReports(job);
  if (reports.length !== job.summary_reports) return null;
  const bar = el("div", "team-summary-recovery");
  const count = reports.length;
  const status = zh
    ? "已保存 " + count + " 份成员报告"
    : count + (count === 1 ? " member report saved" : " member reports saved");
  const calls = job.summary_missing_calls || (job.summary_missing_call ? [job.summary_missing_call] : []);
  const missing = calls.map(n => job.chat?.events.findLast(e => e.type === "delegate" && e.call === n));
  if (missing.some(e => !e)) return null;
  const numbers = calls.map(n => "#" + n).join(zh ? "、" : ", ");
  const label = missing.length
    ? txt("汇总已有报告", "Summarize available reports")
    : txt("仅重新汇总", "Retry summary only");
  const retry = button(label, () => {
    const x = sheet(label);
    x.d.classList.add("team-summary-review");
    x.d.setAttribute("aria-label", label);
    const lead = instanceName(job.team.lead);
    if (job.desktop?.recent_turns) x.body.append(recentCodexActivity(job));
    x.body.append(el("p", "", zh
      ? "仅以只读权限调用 " + lead + "。成员任务不会重跑。"
      : "Only " + lead + " will run, with read-only permissions. Members will not run again."));
    const request = job.chat
      ? job.chat.events.findLast((e) => e.type === "user")?.text
      : job.task;
    const original = el("div", "team-summary-request");
    original.append(el("strong", "", txt("本轮请求", "Request")), el("p", "", request));
    x.body.append(original);
    for (const task of missing) {
      const block = el("section", "team-unreported");
      block.append(
        group(instanceBadge(task.to), el("strong", "", "#" + task.call +
          txt(" · 未收到报告", " · No report"))),
        el("p", "team-text", task.task),
        ...(missing.length > 1 ? [] : [el("p", "", txt(
          "文件可能已改动。主 Agent 会看到这项任务未交回报告。汇总成功后，本轮结束。",
          "Files may have changed. The lead will receive this task marked as unreported. A successful summary ends this turn.",
        ))]),
      );
      x.body.append(block);
    }
    for (const {agent, task, text} of reports) {
      const detail = el("details");
      const summary = el("summary");
      summary.append(instanceBadge(agent), el("span", "", task));
      detail.append(summary, el("p", "team-text", text));
      x.body.append(detail);
    }
    const warning = job.chat && teamClient(job.team.lead) === "codex"
      ? txt(
          "请求和报告会交给主 Agent，可能产生费用。原生 Codex 会沿用原会话历史。",
          "The lead will receive your request and the reports. Model charges may apply. Native Codex keeps the original thread history.",
        )
      : txt(
          "请求和报告会交给主 Agent，可能产生费用。",
          "The lead will receive your request and the reports. Model charges may apply.",
        );
    x.bar.before(el("p", "caution", warning));
    const confirm = missing.length
      ? txt("跳过 " + numbers + " 并汇总", "Skip " + numbers + " and summarize")
      : txt("确认汇总", "Summarize");
    x.actions(confirm, async () => {
      x.close();
      if (toolPage !== "teams" || teamPage.run !== job.id) return;
      try {
        const options = { id: job.id, version: job.version };
        if (calls.length === 1) options.skip_call = calls[0];
        if (calls.length > 1) options.skip_calls = calls;
        await launchTeam("summarize", options, team);
      } catch (err) {
        feedback(String(err));
      }
    });
    x.d.querySelector("button.secondary").focus();
  });
  bar.append(el("span", "", status), retry);
  return bar;
}

function openCodeFailure(error) {
  if (/OpenCode version/.test(error))
    return txt(
      "无法确认 OpenCode 版本。请运行 opencode --version，检查是否为 1.x 或 2.x。本次未发送任务。",
      "Check that opencode --version returns 1.x or 2.x. This task was not sent.",
    );
  if (error.includes("OPENCODE_CONFIG_CONTENT"))
    return txt(
      "请检查 OPENCODE_CONFIG_CONTENT 中的 JSON、Agent 配置和权限策略。本次未发送任务。",
      "Check the JSON, agents and policies in OPENCODE_CONFIG_CONTENT. This task was not sent.",
    );
  if (/OpenCode (failed|reported an error)/.test(error))
    return txt(
      "OpenCode 执行失败。请核对模型、供应商和项目设置，重试前先检查文件改动。",
      "OpenCode failed. Check the model, provider and project settings. Review file changes before retrying.",
    );
  if (error.includes("OpenCode") || error.includes("opencode returned no answer"))
    return txt(
      "没有收到完整的 OpenCode 回复。请先在客户端检查会话和文件改动。",
      "No complete OpenCode reply. Check the session and file changes in the client.",
    );
  return "";
}

function teamFailure(job) {
  const modelIssue =
    /issue with the selected model|model[_ ]not[_ ]found|model .* does not exist/i.test(
      job.error,
    );
  const note = el("div", "team-failure");
  note.setAttribute("role", "alert");
  const invitationErrors = {
    "Choose an available subagent client": txt("请让主 Agent 选择本机已安装的客户端。", "Ask the lead to choose an installed client."),
    "This chat already has four subagents": txt("本次对话已有四个子 Agent。请先移出一位。", "This chat has four subagents. Remove one to make room."),
    "Enter a short subagent role, up to 120 characters": txt("请让主 Agent 用 120 字以内的一行文字说明分工。", "Ask the lead for a single-line role of up to 120 characters."),
  };
  const guidance = job.error.startsWith("Parallel review mismatch:")
    ? txt("主 Agent 的分工与所选成员不符，未启动复核。", "The proposed tasks did not match your selection. No reviewers started.")
    : job.error.startsWith("Parallel assignments failed:")
    ? txt("部分复核任务未完成。展开指派可查看已收到的报告。", "Some reviews did not finish. Expand the assignments to see available reports.")
    : job.error.startsWith("Invalid help reference:")
    ? txt("这次指派没有对应的有效求助，已停止。请核对最近一份成员报告，选择其他成员协助。", "This assignment did not match a valid help request. Check the latest report and choose a different helper.")
    : job.error.startsWith("Invalid report sharing:")
    ? txt("主 Agent 请求的报告不可用，已停止指派。请检查本轮报告。", "The lead requested an unavailable report. Review this turn before continuing.")
    : job.error.startsWith("Routing mismatch: original subagent")
    ? txt("原来的子 Agent 或其权限已变更。已停止指派，请重新选择成员。",
        "The original subagent or its permissions changed. Assignment stopped. Choose a member again.")
    : job.error.startsWith("Routing mismatch")
    ? txt("主 Agent 的分工与点名顺序不符，已拦截这次指派。请核对已收到的报告后再继续。",
        "The lead proposed a different assignment. Turnraft blocked it. Check any existing reports before continuing.")
    : Object.hasOwn(invitationErrors, job.error) ? invitationErrors[job.error] : modelIssue
    ? txt(
        "当前模型不可用，请检查模型名称和访问权限。",
        "Model unavailable. Check the model name and access.",
      )
    : teamClient(job.current) === "opencode" ? openCodeFailure(job.error) : "";
  if (guidance) {
    note.append(el("p", "problem", instanceName(job.current) + " · " + guidance));
    const detail = el("details");
    detail.append(
      el("summary", "", txt("查看原始错误", "Show original error")),
      el("p", "team-text", job.error),
    );
    note.append(detail);
  } else {
    note.append(
      el("p", "problem", instanceName(job.current) + " · " + job.error),
    );
  }
  return note;
}

// A later turn can adopt a different roster. Only use evidence recorded
// for this assignment, including per-client links from older versions.
function assignmentScope(chat, event) {
  const id = event.call;
  const scope = chat.assignment_scopes?.[id];
  const write = scope?.write ?? ({
    codex: chat.codex_permissions?.[id],
    claude: chat.claude_threads?.[id]?.write,
    opencode: chat.opencode_threads?.[id]?.write,
  })[teamClient(event.to)];
  const access = chat.write_once?.includes(id) ? TeamAccess.once() : typeof write === "boolean"
    ? write ? txt("可写", "Write") : txt("只读", "Read only")
    : "";
  return [scope?.role || chat.invites?.[id]?.role, access].filter(Boolean).join(" · ");
}

function helpLink(link, source, jump) {
  const label = source ? txt("查看求助", "View request") : txt("查看指派", "View assignment");
  const button = action("", "team-path team-help-link", () => jump(link.index, source));
  const text = el("span", "", label + " #" + link.call + " · " + instanceName(link.member));
  if (source) button.append(icon("back"), text);
  else button.append(text, icon("arrow"));
  return button;
}

function helpRequest(job, event, help, quotable, jump) {
  const section = el("section", "team-help");
  section.tabIndex = -1;
  const title = txt("请求协助", "Help requested");
  section.setAttribute("aria-label", title + " · #" + event.call);
  const task = el("p", "team-text team-help-task", help.task);
  const links = group(...help.responses.map(link => helpLink(link, false, jump)));
  if (quotable) links.append(teamQuoteButton(job, event.to, event.call, task, {help: true}));
  section.append(
    group(el("strong", "", txt("需要的专长", "Requested role")), el("span", "team-help-role", help.role)),
    task,
  );
  if (links.childElementCount) section.append(links);
  return section;
}

function renderConversation(job, team, clients) {
  const live = teamBusy(job.state);
  const controls = group();
  if (["done", "failed", "cancelled", "interrupted"].includes(job.state))
    controls.append(TeamTransfer.trigger(job));
  if (live || job.state === "review")
    controls.append(
      button(txt("取消任务", "Cancel task"), async () => {
        await teamRequest("cancel", { id: job.id, version: job.state === "review" ? job.version : undefined });
        await refreshPage();
      }),
    );
  if (team && !live)
    controls.append(
      button(txt("新对话", "New chat"), () => selectTeam(team.id)),
    );
  const main = el("section", "team-run team-chat");
  main.dataset.version = job.version;
  TeamDrafts.conversations.set(main,job);
  const events = job.chat.events;
  const preview = TeamTaskEdit.preview(job);
  const sameTeam = team && JSON.stringify(team) === JSON.stringify(job.team);
  const canContinue =
    team &&
    team.id === job.team.id &&
    team.workspace === job.team.workspace &&
    team.lead === job.team.lead;
  const host = area();
  const priorChat = host.querySelector(".team-chat");
  const previous = TeamDrafts.conversations.get(priorChat)?.id === job.id ? priorChat : null;
  const follow =
    !previous || host.scrollHeight - host.clientHeight - host.scrollTop < 70;
  const expanded = new Map(
    Array.from(previous?.querySelectorAll(".team-call") ?? [], (node) => [
      node.dataset.call,
      node.open,
    ]),
  );
  const quotable = canContinue && !live && !job.desktop?.busy && !job.desktop_error;
  // Search can recreate rows. Keep this one pending choice only for the current render.
  const selectedReports = [];
  function renderEntry(batch, entry, jump) {
    const { event: e, index: i, external, report, help, requester } = entry;
    if (e.type === "user") {
      const line = el("p", "team-text team-user", e.text);
      if (external) line.title = txt("来自 Codex", "From Codex");
      if (!external && e.route?.length) {
        const turn = el("div", "team-route-turn");
        turn.append(line, TeamRoute.progress(events, i, job.chat));
        batch.append(turn);
      } else batch.append(line);
    }
    if (e.type === "reply" && (e.skipped_call || e.skipped_calls?.length)) {
      const numbers = (e.skipped_calls || [e.skipped_call]).map(n => "#" + n).join(zh ? "、" : ", ");
      batch.append(el("small", "team-partial", txt(
        "部分汇总 · 未收到指派 " + numbers + " 的报告",
        "Partial summary · No report for " + numbers,
      )));
    }
    if (e.type === "reply")
      batch.append(
        instanceBadge(job.team.lead),
        el("p", "team-text team-answer", e.text),
      );
    if (e.type === "stopped")
      batch.append(
        el(
          "small",
          "team-note",
          e.reason === "failed"
            ? ["report", "stopped"].includes(events[i - 1]?.type)
              ? txt("主 Agent 汇总失败", "Lead summary failed")
              : teamStatus("failed")
            : txt("已停止本轮", "Turn stopped"),
        ),
      );
    if (e.type !== "delegate") return;
    const next = events[i + 1];
    if (job.chat.parallel?.[e.call] === e.call) {
      const parallel = el("div", "team-parallel-progress");
      const calls = events.slice(i, i + 8).filter(v => v.type === "delegate" && job.chat.parallel[v.call] === e.call);
      const completed = calls.filter((_, j) => events[i + 2 * j + 1]?.type === "report").length;
      const byLead = job.chat.lead_selected?.includes(e.call);
      parallel.append(el("strong", "", byLead ? txt("主 Agent 选人", "Lead picks") : txt("并行复核", "Parallel review")),
        el("span", "", txt("全员只读", "Read only")),
        el("span", "", txt("已返回 ", "Reported ") + completed + " / " + calls.length));
      batch.append(parallel);
    }
    const {pending, invitation, threadId, declined, state} = TeamAssignments.info(job, entry);
    const isGuest = !!invitation || !!job.chat.guests?.[e.to];
    const detail = el("details", "team-call");
    const summary = el("summary");
    const client = teamClient(e.to);
    const stoppedWithSession = client === "claude" && threadId && next?.type === "stopped";
    const label = TeamAssignments.label(state);
    summary.append(
      el("small", "team-call-id", "#" + e.call),
      instanceBadge(job.team.lead),
      el("span", "", !invitation ? "→" : job.chat.auto_invited?.includes(e.call)
        ? txt("自动邀请", "auto-invites") : txt("邀请", "invites")),
      instanceBadge(e.to),
    );
    const scope = (pending || declined) && invitation ? invitation.role : assignmentScope(job.chat, e);
    const scopeLabel = el("small", "team-call-scope", scope);
    if (scope || (pending && isGuest)) summary.append(scopeLabel);
    detail.dataset.call = e.call;
    detail.open =
      expanded.get(String(e.call)) ??
      (!next || job.reassignable_call === e.call ||
        (stoppedWithSession && i + 2 === events.length));
    if (e.retry_of)
      summary.append(
        el("small", "", txt("重新指派", "Reassigned") + " · #" + e.retry_of),
      );
    summary.append(el("small", "team-call-state", label));
    const taskText = el("p", "team-text", e.task);
    detail.append(summary, taskText);
    const canApprove = pending && sameTeam && !job.desktop?.busy && !job.desktop_error;
    if (requester) detail.append(helpLink(requester, true, jump));
    TeamTaskEdit.render(detail, job, e, taskText, canApprove);
    if (!pending || canApprove) TeamReports.render(detail, preview.chat, i, canApprove ? selectedReports : null);
    if (report) {
      const preview = report.trim().replace(/\s+/g, " ");
      summary.append(el("span", "team-call-preview",
        preview.length > 240 ? preview.slice(0, 240) + "…" : preview));
      const text = el("p", "team-text team-report", report);
      detail.append(text);
      if (quotable) detail.append(teamQuoteButton(job, e.to, e.call, text));
      if (quotable && requester && sameTeam) TeamReturn.render(detail, job, e, requester, text);
      if (help) {
        detail.classList.add("team-requesting");
        detail.append(helpRequest(job, e, help, quotable, jump));
      }
    }
    if (stoppedWithSession && !job.chat.dismissed?.includes(e.to) && !job.chat.write_once?.includes(e.call)) {
      detail.append(el("p", "team-resume-note", txt(
        "原会话已保留。继续前请检查文件改动，避免重复执行。",
        "The original session is available. Check file changes before continuing to avoid repeating work.",
      )));
    }
    if (threadId) {
      detail.append(memberThreadLinks(job, e.call, threadId, e.to, state !== "working" && (!!next || !live)));
    }
    if (pending && e.retry_of) {
      detail.append(
        el(
          "p",
          "team-note",
          txt(
            "上次执行可能已改动文件。确认前请检查工作区，避免重复操作。",
            "The earlier attempt may have changed files. Check the workspace before approving.",
          ),
        ),
      );
    }
    if (canApprove) {
      if (isGuest) {
        detail.classList.add("team-guest-pending");
        detail.append(guestApproval(job, e, invitation, selectedReports, scopeLabel));
        batch.append(detail);
        return;
      }
      const permission = job.team.writers.includes(e.to)
        ? txt("可写", "Write")
        : txt("只读", "Read only");
      detail.append(
        group(
          button(
            job.desktop?.recent_turns
              ? txt("核对指派", "Review delegation")
              : txt("确认指派", "Approve delegation"),
            () => approveTeamCall(job, e, permission, selectedReports),
            true,
          ),
          el("small", "", instanceName(e.to) + " · " + permission),
        ),
      );
    }
    batch.append(detail);
  }
  const memberBadge = renderTeamHistory(host, main, preview, previous, follow, renderEntry, controls, expanded);
  if (!live && job.desktop_error)
    main.append(el("p", "problem", job.desktop_error));
  if (!live && job.desktop?.busy)
    main.append(
      el("p", "team-note", txt("Codex 正在回复…", "Codex is replying…")),
    );
  if (live && job.state !== "working")
    main.append(
      el(
        "p",
        "team-note",
        instanceName(job.current) + txt(" 正在思考…", " is thinking…"),
      ),
    );
  if (job.error) main.append(teamFailure(job));
  const recovery = summaryRecovery(job, team);
  if (recovery) main.append(recovery);
  if (
    sameTeam &&
    job.reassignable_call &&
    (team.members.length || Object.keys(job.chat.guests || {}).length || job.reassign_clients?.length) &&
    !job.desktop?.busy &&
    !job.desktop_error
  )
    main.append(memberRecovery(job, team));
  const native = group();
  codexControls(job, native, main);
  if (!canContinue)
    main.append(
      el(
        "p",
        "team-note",
        txt(
          "协作组已删除，或主 Agent、工作区已变更。请新建对话。",
          "Team changed or removed. Start a new chat.",
        ),
      ),
    );
  else if (!live) {
    if (!sameTeam)
      main.append(
        el(
          "p",
          "team-note",
          txt(
            "成员或权限已更新。下一条消息将使用上方配置。",
            "Team settings changed. Your next message will use the configuration above.",
          ),
        ),
      );
    const input = composer(team, job, clients);
    if (job.desktop?.busy || job.desktop_error) {
      input.querySelector(".team-input").readOnly = true;
      input.querySelector("button.primary").disabled = true;
      const pick = input.querySelector(".team-request-draft");
      if (pick) pick.disabled = true;
    }
    main.append(input);
  }
  const top = host.scrollTop;
  const oldBox = previous?.querySelector(".team-input");
  const focused = oldBox && document.activeElement === oldBox;
  const selection = focused && [oldBox.selectionStart, oldBox.selectionEnd];
  const keepAuto =
    previous?.dataset.version === job.version &&
    oldBox && host.querySelector(".team-compose input[type=checkbox]")?.checked;
  const overview = teamOverview(canContinue && !live ? team : job.team, controls, job, memberBadge);
  const header = overview.querySelector(".tool-heading");
  header.classList.add("team-toolbar");
  header.querySelector("h1").title = header.querySelector("h1").textContent;
  if (native.childElementCount) overview.querySelector(".team-meta").append(native);
  host.replaceChildren(header, overview, main);
  const newBox = main.querySelector(".team-input");
  if (oldBox && newBox && focused) {
    newBox.focus({ preventScroll: true });
    newBox.setSelectionRange(...selection);
  }
  const currentAuto = main.querySelector(".team-compose input[type=checkbox]");
  if (keepAuto && currentAuto && !currentAuto.disabled && newBox && oldBox.value === newBox.value && newBox.value)
    currentAuto.checked = true;
  host.scrollTop = follow && !main.dataset.end ? host.scrollHeight : top;
}
function renderTeamJob(job, team, clients) {
  if (job.chat) return renderConversation(job, team, clients);
  const sameTeam = team && JSON.stringify(team) === JSON.stringify(job.team);
  const controls = group(),
    live = teamBusy(job.state);
  if (live || job.state === "review") {
    controls.append(
      button(txt("取消任务", "Cancel task"), async () => {
        await teamRequest("cancel", { id: job.id, version: job.state === "review" ? job.version : undefined });
        await refreshPage();
      }),
    );
  }
  if (job.state === "review" && sameTeam) {
    controls.append(
      button(
        txt("确认并执行", "Approve & run"),
        () =>
          launchTeam("approve", { id: job.id, version: job.version }, job.team),
        true,
      ),
    );
  } else if (!live && team) {
    controls.append(
      button(txt("新任务", "New task"), () => selectTeam(team.id), true),
    );
  }
  const main = el("div", "team-run");
  const meta = group(
    el("strong", "", teamStatus(job.state, job.chat)),
    el(
      "time",
      "",
      new Date(job.created).toLocaleString(zh ? "zh-CN" : "en-US"),
    ),
  );
  main.append(meta, el("p", "team-text", job.task));
  if (job.error) main.append(teamFailure(job));
  const step = (agent, label, text, report, active) => {
    const block = el("section", "team-step");
    if (active) block.classList.add("is-current");
    block.append(group(instanceBadge(agent), el("small", "", label)));
    if (text) block.append(el("p", "team-text", text));
    if (report) {
      const more = el("details");
      more.open = job.state !== "done";
      more.append(
        el("summary", "", txt("查看结果", "View report")),
        el("p", "team-text", report),
      );
      block.append(more);
    }
    main.append(block);
  };
  if (!job.assignments.length)
    step(job.team.lead, txt("主 Agent", "Lead"), "", null, live);
  for (const [i, a] of job.assignments.entries()) {
    const active = live && job.current === a.agent;
    const label = job.results[i]
      ? txt("已完成", "Complete")
      : active
        ? txt("执行中", "Running")
        : txt("分工", "Assignment");
    step(a.agent, i + 1 + " · " + label, a.task, job.results[i], active);
  }
  if (job.summary || job.state === "summarizing")
    step(
      job.team.lead,
      txt("主 Agent 汇总", "Lead response"),
      job.summary,
      null,
      live,
    );
  if (job.state === "review")
    main.append(
      el(
        "p",
        "team-note",
        sameTeam
          ? txt(
              "确认后依次执行。每位成员会收到原始需求和此前的报告，最后由主 Agent 汇总。",
              "Members run in order. Each receives your request and earlier reports. The lead summarizes all results.",
            )
          : txt(
              "协作组已更改或删除。请按最新配置重新生成分工。",
              "This team changed or was removed. Generate a new plan with the current settings.",
            ),
      ),
    );
  const recovery = summaryRecovery(job, team);
  if (recovery) main.append(recovery);
  else if (
    job.state === "interrupted" ||
    job.state === "cancelled" ||
    job.state === "failed"
  )
    main.append(
      el(
        "p",
        "team-note",
        txt(
          "已写入的文件会保留。重试前请检查工作区。",
          "Changes remain in the workspace. Check it before retrying.",
        ),
      ),
    );
  codexControls(job, controls, main);
  const previous = area().scrollTop;
  area().replaceChildren(teamOverview(job.team, controls, job), main);
  area().scrollTop = previous;
}
async function showTeams(token) {
  const data = await teamRequest("list");
  if (token !== toolRequest) return;
  const { teams, jobs, clients } = data;
  const create = () => editTeam(clients);
  const add = button(t("newTeam"), create);
  add.prepend(icon("add"));
  add.classList.add("team-new");
  const drafts = button(txt("草稿箱","Drafts"),TeamDrafts.open);
  drafts.classList.add("team-draft-list");
  drafts.prepend(icon("edit"));
  const tools = group(add,drafts);
  tools.classList.add("team-launch");
  side().replaceChildren(tools);
  if (jobs.some(job => job.chat)) side().append(TeamSearch.trigger(teams, jobs));
  if (!teamPage.run && !teams.some((t) => t.id === teamPage.id))
    teamPage.id = teams[0]?.id || null;
  const team = teams.find((t) => t.id === teamPage.id);
  for (const g of teams) {
    const b = choice("", team?.id === g.id && !teamPage.run, () =>
      selectTeam(g.id),
    );
    b.classList.add("team-side");
    b.append(icon(teamClient(g.lead)), el("span", "", g.name));
    b.title = g.workspace;
    side().append(b);
  }
  if (jobs.length)
    side().append(el("h3", "team-history", txt("协作记录", "History")));
  for (const job of jobs) {
    const b = choice("", job.id === teamPage.run, () =>
      selectTeam(job.team, job.id),
    );
    b.classList.add("team-task");
    b.append(
      el("span", "", job.task),
      el("small", "", job.name + " · " + teamStatus(job.state, job.chat)),
    );
    b.title = job.task;
    side().append(b);
  }
  if (!teamPage.run) {
    if (team) return composeTeam(team, clients);
    const empty = el("div", "team-empty");
    const logos = group(
      ...clients.filter((c) => c.path).map((c) => icon(c.agent)),
    );
    empty.append(
      logos,
      el(
        "h2",
        "",
        txt("选择主 Agent，随时邀请帮手", "Start with a lead and invite help as needed"),
      ),
      button(t("newTeam"), create, true),
    );
    area().replaceChildren(empty);
    return;
  }
  const poll = async (last = "", stamp = null) => {
    if (token !== toolRequest) return;
    try {
      const job = await teamRequest("show", {
        id: teamPage.run,
        version: last,
        desktop_stamp: stamp,
      });
      if (!job) {
        if (token === toolRequest)
          setTimeout(() => poll(last, stamp), stamp ? 2000 : 900);
        return;
      }
      if (token !== toolRequest) return;
      if (last !== job.version || !teamBusy(job.state)) {
        reconcileTeamNotices(job, team ?? null);
        renderTeamJob(job, team, clients);
        const state = side().querySelector(
          ".team-task[aria-pressed=true] small",
        );
        if (state)
          state.textContent =
            job.team.name + " · " + teamStatus(job.state, job.chat);
      }
      if (teamBusy(job.state)) setTimeout(() => poll(job.version), 900);
      else if (job.chat && job.codex && job.desktop_stamp)
        setTimeout(() => poll(job.version, job.desktop_stamp), 2000);
    } catch (e) {
      if (token === toolRequest)
        area().replaceChildren(el("p", "problem", String(e)));
    }
  };
  await poll();
}
