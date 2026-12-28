"use strict";
const providerLabels = {
  recoverApi: ["仅恢复 API 配置", "Restore API fields"],
  lastApplied: ["上次切换", "Last applied"],
  recoveryFields: ["恢复字段", "Fields to restore"],
  recoveryWarning: [
    "会先备份当前文件，再把这些字段恢复到首次切换前的状态。其他设置将保留。恢复后请重启客户端。",
    "Turnraft will back up the current file and restore these fields to their values before the first switch. Other settings will stay intact. Restart the client afterwards.",
  ],
  staleSettings: [
    "预览后配置已变化。请关闭此窗口，刷新后重新预览。",
    "Settings changed after preview. Close this dialog, refresh and preview again.",
  ],
  duplicate: ["复制供应商", "Duplicate provider"],
  reorder: [
    "拖动排序，或用上下方向键移动",
    "Drag or use arrow keys to reorder",
  ],
  custom: ["自定义", "Custom"],
  notes: ["备注", "Notes"],
  optional: ["选填", "Optional"],
  defaultModel: ["默认模型", "Default model"],
  mapping: ["模型映射", "Model mappings"],
  extra: ["其他模型", "Other models"],
  moreModels: ["其他模型（用逗号分隔）", "Other models (comma-separated)"],
  effort: ["推理强度", "Reasoning effort"],
  inherit: ["沿用原配置", "Inherit"],
  saveSwitch: ["保存并切换", "Save & switch"],
  fetchModels: ["获取模型", "Fetch models"],
  fetchHint: [
    "向填写的地址发送密钥，请求模型列表",
    "Send the key to this endpoint to list models",
  ],
  showKey: ["显示密钥", "Show key"],
  hideKey: ["隐藏密钥", "Hide key"],
  apply: ["应用更改", "Apply changes"],
  pending: ["待应用", "Pending"],
  saved: ["已保存", "Saved"],
  findProvider: ["搜索供应商、地址或模型", "Find provider, endpoint or model"],
  changedKey: [
    "地址已变更，请重新输入密钥",
    "Endpoint changed. Enter the API key again.",
  ],
  manualModel: ["手动输入或获取模型", "Enter or fetch a model"],
  noModel: ["没有匹配的模型", "No matching models"],
  connection: ["连接中…", "Connecting…"],
  pickPreset: ["从预设添加", "Add from preset"],
  noProvider: ["没有匹配的供应商", "No matching providers"],
};
function protocolTitle(id) {
  if (apiApp === "opencode" && id === "openai-responses") return "Responses · OpenCode 2";
  return apiApp === "claude" && id === "anthropic"
    ? "API Key"
    : protocolNames[id] || id;
}
function presets() {
  const cc = apiApp === "claude",
    cx = apiApp === "codex";
  const chat = cx ? "openai-responses" : "openai";
  const all = [];
  function add(name, file, endpoint, protocol, model = "", local = false) {
    all.push({ name, file, endpoint, protocol, model, local });
  }
  if (!cc)
    add("OpenAI", "openai", "https://api.openai.com/v1", chat, "gpt-5.4");
  if (!cx)
    add(
      "Anthropic",
      "claude-color",
      "https://api.anthropic.com" + (apiApp === "opencode" ? "/v1" : ""),
      "anthropic",
      "claude-sonnet-4-6",
    );
  if (!cx)
    add(
      "DeepSeek",
      "deepseek-color",
      "https://api.deepseek.com" + (cc ? "/anthropic" : ""),
      cc ? "bearer" : "openai",
      "deepseek-flash",
    );
  add(
    "OpenRouter",
    "openrouter-color",
    "https://openrouter.ai/api" + (cc ? "" : "/v1"),
    cc ? "bearer" : chat,
    cc ? "anthropic/claude-sonnet-4.6" : "openai/gpt-5.4",
  );
  if (!cc) {
    add("Ollama", "ollama", "http://localhost:11434/v1", chat, "", true);
    add("LM Studio", "lmstudio", "http://localhost:1234/v1", chat, "", true);
  }
  return all;
}
function providerIcon(preset) {
  if (!preset) return icon("plug");
  const img = el("img", "provider-logo " + preset.file);
  img.src = "icons/" + preset.file + ".svg";
  img.alt = "";
  img.draggable = false;
  return img;
}
function toolButton(symbol, label, fn) {
  const b = action("", "icon", fn);
  b.title = t(label);
  b.setAttribute("aria-label", b.title);
  b.append(icon(symbol));
  return b;
}
function recoveryNotice(data) {
  const notice = el("section", "api-recovery");
  notice.setAttribute("role", "status");
  const available = data.recovery === "available";
  const moved = data.recovery === "path_changed";
  const reasons = {
    available: txt("其他设置已更改", "Other settings changed"),
    managed_changed: txt(
      "API 配置已在外部修改",
      "API fields were edited externally",
    ),
    missing: txt("找不到原配置文件", "Settings file is missing"),
    path_changed: txt("配置文件路径已更改", "Settings path changed"),
    unverified: txt("无法核实 API 配置", "API settings could not be verified"),
  };
  const info = el("div");
  info.append(
    el("strong", "", reasons[data.recovery] || reasons.unverified),
    el(
      "p",
      "",
      available
        ? txt(
            "恢复 API 配置时会保留 MCP、权限等改动。",
            "Keep your changes to MCP servers, permissions and other settings.",
          )
        : moved
          ? txt(
              "请切回原路径后刷新。本机备份位于 ",
              "Switch back to the original path and refresh. Local backup at ",
            ) + data.storage
          : txt(
              "切换和自动恢复已暂停，请先核对备份。",
              "Switching and automatic restore are paused. Review your backups first.",
            ),
    ),
  );
  notice.append(info);
  const actions = el("div", "api-recovery-actions");
  if (!moved) {
    const history = action(txt("查看备份", "View backups"), "secondary", () => {
      extensionApp = apiApp;
      extensionKind = "api";
      setTool("history");
      refreshPage();
    });
    history.id = "api-history";
    actions.append(history);
    notice.append(actions);
  }
  if (available) {
    const restore = action(t("recoverApi"), "primary", () =>
      previewChange(data, null, "recover"),
    );
    restore.id = "recover-api";
    actions.append(restore);
  }
  return notice;
}

function showProfiles(data) {
  const area = $("workspace"),
    add = action(t("addProfile"), "primary", () => editor(data));
  add.prepend(icon("add"));
  const controls = el("div", "provider-controls");
  const search = el("input");
  search.type = "search";
  search.placeholder = txt("搜索供应商", "Find provider");
  search.title = t("findProvider");
  search.setAttribute("aria-label", search.title);
  if (data.profiles.length) {
    const field = el("label", "search");
    field.append(search);
    controls.append(field);
  }
  controls.append(add);
  area.replaceChildren(heading(names[apiApp], controls));
  const native = el("div", "native"),
    path = el("code", "", data.path);
  path.title = data.path;
  native.append(icon("folder"), path);
  if (apiApp === "opencode" && data.opencode_format)
    native.append(el("span", "desk-meta", data.opencode_format === "v2" ? "OpenCode 2" : "OpenCode 1"));
  if (data.active && !data.conflict) {
    const restore = action(t("restore"), "secondary", () =>
      previewChange(data, null),
    );
    native.append(restore);
  }
  area.append(native);
  if (data.conflict) area.append(recoveryNotice(data));
  const options = presets();
  if (!data.profiles.length) {
    area.append(el("h3", "preset-heading", t("pickPreset")));
    for (const preset of options) {
      const b = action("", "preset-entry", () =>
        editor(data, null, false, preset),
      );
      b.append(
        providerIcon(preset),
        el("strong", "", preset.name),
        el("span", "", preset.endpoint),
        icon("add"),
      );
      area.append(b);
    }
    return;
  }
  const list = el("div", "provider-list");
  area.append(list);
  let dragging = null;
  async function move(from, to) {
    if (from === to || to < 0 || to >= data.profiles.length || state.busy)
      return;
    const ids = data.profiles.map((p) => p.id);
    ids.splice(to, 0, ids.splice(from, 1)[0]);
    state.busy = true;
    try {
      await invoke("reorder_profiles", { app: apiApp, ids });
      state.busy = false;
      await refreshPage();
      document.querySelectorAll(".drag-handle")[to]?.focus();
    } catch (e) {
      area.prepend(el("p", "problem", String(e)));
    } finally {
      state.busy = false;
    }
  }
  function render() {
    const q = search.value.toLowerCase().trim();
    list.replaceChildren();
    data.profiles.forEach((p, i) => {
      if (
        q &&
        ![p.name, p.model, p.endpoint, p.notes, ...(p.models || [])]
          .join(" ")
          .toLowerCase()
          .includes(q)
      )
        return;
      const active = data.active === p.id,
        modified = active && data.modified;
      const row = el(
        "div",
        "provider-row" + (active ? " current-provider" : ""),
      );
      const grip = toolButton("grip", "reorder", () => {});
      grip.classList.add("drag-handle");
      grip.disabled = !!q || data.profiles.length < 2;
      grip.draggable = !grip.disabled;
      grip.onkeydown = (e) => {
        if (["ArrowUp", "ArrowDown"].includes(e.key)) {
          e.preventDefault();
          move(i, i + (e.key === "ArrowUp" ? -1 : 1));
        }
      };
      grip.ondragstart = (e) => {
        dragging = i;
        e.dataTransfer.setData("text/plain", String(i));
        e.dataTransfer.effectAllowed = "move";
        e.dataTransfer.setDragImage(row, 15, 15);
      };
      grip.ondragend = () => {
        dragging = null;
        list
          .querySelectorAll(".drop-target")
          .forEach((r) => r.classList.remove("drop-target"));
      };
      row.ondragover = (e) => {
        if (dragging !== null) {
          e.preventDefault();
          row.classList.add("drop-target");
        }
      };
      row.ondragleave = (e) => {
        if (!row.contains(e.relatedTarget)) row.classList.remove("drop-target");
      };
      row.ondrop = (e) => {
        e.preventDefault();
        if (dragging !== null) move(dragging, i);
      };
      const brand = options.find(
        (x) => x.endpoint === p.endpoint.replace(/\/$/, ""),
      );
      const provider = action("", "provider-name", () => editor(data, p));
      provider.title = p.notes ? p.name + " · " + p.notes : p.name;
      provider.append(providerIcon(brand), el("strong", "", p.name));
      const model = el("code", "provider-model", p.model);
      model.title = [p.model, ...(p.models || [])].join(", ");
      const endpoint = el(
        "span",
        "provider-url",
        p.endpoint.replace(/^https?:\/\//, ""),
      );
      endpoint.title = p.endpoint;
      const ops = el("div", "provider-actions");
      ops.append(
        toolButton("edit", "editProfile", () => editor(data, p)),
        toolButton("duplicate", "duplicate", () => editor(data, p, true)),
      );
      if (!active)
        ops.append(
          toolButton("remove", "removeProfile", () =>
            previewChange(data, p, "delete"),
          ),
        );
      const status = el("div", "provider-status");
      if (active && data.conflict) {
        status.append(el("span", "last-applied", t("lastApplied")));
      } else if (active && !modified) {
        const tag = el("span", "applied", t("active"));
        tag.prepend(icon("check"));
        status.append(tag);
      } else if (!data.conflict) {
        status.append(
          action(t(modified ? "apply" : "switch"), "secondary", () =>
            previewChange(data, p),
          ),
        );
      }
      row.append(grip, provider, model, endpoint, ops, status);
      list.append(row);
    });
    if (!list.children.length) list.append(el("p", "blank", t("noProvider")));
  }
  search.oninput = render;
  render();
}

function editor(data, p = null, copy = false, initial = null) {
  const dialog = $("editor"),
    form = $("profile-form"),
    fields = form.elements;
  const input = (name) => fields.namedItem(name);
  const error = dialog.querySelector(".problem"),
    fetchButton = $("fetch-models"),
    results = $("model-options");
  const isClaude = apiApp === "claude",
    isCodex = apiApp === "codex",
    hasExtras = !isClaude && !isCodex;
  const templates = presets();
  let protocol = p?.protocol || protocols[apiApp][0],
    effort = p?.effort || "";
  let models = [],
    revision = 0;
  form.reset();
  error.textContent = "";
  $("editor-title").textContent = t(
    copy ? "duplicate" : p ? "editProfile" : "addProfile",
  );
  $("editor-agent").replaceChildren(badge(apiApp));
  $("save-switch").disabled = data.conflict;
  $("reasoning").hidden = !isCodex;
  $("aliases").hidden = !isClaude;
  $("aliases").open = !!Object.keys(p?.aliases || {}).length;
  $("extra-models").hidden = !hasExtras;
  $("protocols").parentElement.hidden = protocols[apiApp].length === 1;
  for (const field of ["name", "endpoint", "model", "notes"])
    input(field).value = p?.[field] || "";
  if (copy) {
    const stem = p.name + (zh ? " 副本" : " copy");
    let name = stem,
      n = 2;
    while (data.profiles.some((x) => x.name === name)) name = stem + " " + n++;
    input("name").value = name;
    input("notes").value = "";
  }
  input("models").value = p?.models?.join(", ") || "";
  for (const id of ["haiku", "sonnet", "opus"])
    input(id).value = p?.aliases?.[id] || "";
  input("model").placeholder = t("manualModel");
  input("notes").placeholder = t("optional");
  const secret = input("secret"),
    endpoint = input("endpoint");
  function mask(show) {
    secret.type = show ? "text" : "password";
    const b = $("reveal");
    b.replaceChildren(icon(show ? "hideKey" : "eye"));
    b.title = t(show ? "hideKey" : "showKey");
    b.setAttribute("aria-label", b.title);
  }
  mask(false);
  $("reveal").onclick = () => mask(secret.type === "password");
  function resetFetch() {
    revision++;
    models = [];
    results.hidden = true;
    results.replaceChildren();
    fetchButton.disabled = false;
    fetchButton.textContent = t("fetchModels");
    fetchButton.title = t("fetchHint");
    fetchButton.setAttribute("aria-description", t("fetchHint"));
    $("fetch-state").textContent = "";
    const reuse = p && p.endpoint === endpoint.value.trim();
    secret.required = !reuse;
    secret.placeholder = reuse ? t("keepKey") : p ? t("changedKey") : "";
  }
  function options() {
    $("protocols").replaceChildren(
      ...protocols[apiApp].map((k) =>
        choice(protocolTitle(k), k === protocol, () => {
          protocol = k;
          resetFetch();
          options();
          $("protocols").querySelector("[aria-pressed=true]").focus();
        }),
      ),
    );
    $("reasoning")
      .querySelector(".segments")
      .replaceChildren(
        ...["", "low", "medium", "high", "xhigh"].map((k) =>
          choice(k || t("inherit"), effort === k, () => {
            effort = k;
            options();
            $("reasoning").querySelector("[aria-pressed=true]").focus();
          }),
        ),
      );
  }
  function drawPresets() {
    const selected = templates.find(
      (x) => x.endpoint === endpoint.value.trim(),
    );
    const buttons = [...templates, null].map((x) => {
      const b = choice("", (selected || null) === x, () => useTemplate(x));
      b.append(providerIcon(x), x?.name || t("custom"));
      return b;
    });
    $("templates").replaceChildren(...buttons);
  }
  function useTemplate(x) {
    if (endpoint.value !== x?.endpoint) {
      secret.value = x?.local ? "turnraft-local" : "";
      mask(false);
    }
    endpoint.value = x?.endpoint || "";
    input("name").value = x?.name || "";
    input("model").value = x?.model || "";
    input("models").value = "";
    for (const id of ["haiku", "sonnet", "opus"]) input(id).value = "";
    protocol = x?.protocol || protocols[apiApp][0];
    error.textContent = "";
    options();
    drawPresets();
    resetFetch();
  }
  endpoint.oninput = () => {
    secret.value = "";
    mask(false);
    resetFetch();
    drawPresets();
  };
  secret.oninput = resetFetch;
  if (initial) useTemplate(initial);
  else {
    options();
    drawPresets();
    resetFetch();
  }
  function draft() {
    const d = {
      id: copy ? "" : p?.id || "",
      copy_from: copy ? p.id : "",
      protocol,
      effort,
      aliases: {},
      models: [],
    };
    for (const k of ["name", "model", "secret", "endpoint", "notes"])
      d[k] = input(k).value.trim();
    if (isClaude)
      for (const k of ["haiku", "sonnet", "opus"]) {
        const id = input(k).value.trim();
        if (id) d.aliases[k] = id;
      }
    if (hasExtras)
      d.models = Array.from(
        new Set(
          input("models")
            .value.split(/[,，]/)
            .map((x) => x.trim())
            .filter((x) => x && x !== d.model),
        ),
      );
    return d;
  }
  function displayMatches(q = "") {
    const filtered = models.filter((m) =>
      m.toLowerCase().includes(q.toLowerCase()),
    );
    results.hidden = false;
    results.replaceChildren();
    for (const model of filtered) {
      const b = action(model, "model-option", () => {
        input("model").value = model;
        results.hidden = true;
        input("model").focus();
      });
      b.title = model;
      results.append(b);
    }
    if (!filtered.length) results.append(el("span", "", t("noModel")));
  }
  input("model").oninput = () => {
    if (models.length) displayMatches(input("model").value);
  };
  input("model").onkeydown = (e) => {
    if (e.key === "ArrowDown" && models.length) {
      e.preventDefault();
      if (results.hidden) displayMatches();
      results.querySelector("button")?.focus();
    }
  };
  results.onkeydown = (e) => {
    if (["ArrowDown", "ArrowUp"].includes(e.key)) {
      e.preventDefault();
      (e.key === "ArrowDown"
        ? e.target.nextElementSibling
        : e.target.previousElementSibling
      )?.focus();
    }
  };
  dialog.onkeydown = (e) => {
    if (e.key === "Escape" && !results.hidden) {
      e.preventDefault();
      results.hidden = true;
      input("model").focus();
    }
  };
  const session = Symbol();
  dialog.editorSession = session;
  fetchButton.onclick = async () => {
    if (!endpoint.reportValidity() || !secret.reportValidity()) return;
    error.textContent = "";
    const serial = ++revision;
    fetchButton.disabled = true;
    fetchButton.textContent = t("connection");
    const valid = () =>
      dialog.open && serial === revision && dialog.editorSession === session;
    try {
      const started = performance.now();
      const ids = await invoke("fetch_models", { app: apiApp, draft: draft() });
      if (!valid()) return;
      models = ids;
      displayMatches();
      $("fetch-state").textContent = zh
        ? "已获取 " + models.length + " 个模型"
        : models.length + " models returned";
      $("fetch-state").textContent +=
        " · " + Math.round(performance.now() - started) + " ms · HTTP 2xx";
      input("model").focus();
      input("model").select();
    } catch (e) {
      if (valid()) error.textContent = String(e);
    } finally {
      if (valid()) {
        fetchButton.disabled = false;
        fetchButton.textContent = t("fetchModels");
      }
    }
  };
  form.onsubmit = async (e) => {
    e.preventDefault();
    if (state.busy) return;
    const change = e.submitter === $("save-switch"),
      value = draft();
    resetFetch();
    error.textContent = "";
    state.busy = true;
    const buttons = Array.from(form.querySelectorAll("button"));
    buttons.forEach((b) => (b.disabled = true));
    let id;
    try {
      id = await invoke("save_profile", { app: apiApp, draft: value });
    } catch (err) {
      error.textContent = String(err);
      return;
    } finally {
      state.busy = false;
      buttons.forEach((b) => (b.disabled = false));
      $("save-switch").disabled = data.conflict;
    }
    secret.value = "";
    dialog.close();
    if (change) {
      const { secret: ignored, ...profile } = value;
      profile.id = id;
      previewChange(data, profile);
    }
    refreshPage();
  };
  dialog.showModal();
  input(initial && !initial.local ? "secret" : "name").focus();
}

// Reuse the same estimate for profile changes and full snapshot restores.
function historyImpact(info) {
  if (!info) return null;
  const endpoint = info.mode === "endpoint_changed";
  const unknown = info.mode === "unknown";
  const counts = ({ leaving, returning, rerouted }) =>
    [
      leaving && txt(`${leaving} 条可能隐藏`, `${leaving} may be hidden`),
      returning && txt(`${returning} 条可能重新显示`, `${returning} may reappear`),
      rerouted && txt(`${rerouted} 条相关会话`, `${rerouted} affected chats`),
    ].filter(Boolean).join(" · ");
  const total = counts(info);
  if (!unknown && !endpoint && !total && !info.unchecked) return null;
  const box = el("section", "history-impact");
  box.dataset.mode = info.mode;
  const title = unknown
    ? txt("无法预估 Codex 会话列表变化", "Codex history impact unknown")
    : endpoint
      ? txt("API 地址将变更", "API endpoint change")
      : txt("Codex 会话列表", "Codex history");
  box.append(el("strong", "", title));
  if (total) box.append(el("span", "impact-total", total));
  const description = unknown
    ? txt("请先核对 Codex 启动配置中的供应商和 API 地址。", "Check the provider and endpoint in your Codex startup profile.")
    : endpoint
      ? txt("供应商标识不变。继续对话时，历史内容可能发送到新地址。", "The provider ID stays the same. Resuming may send earlier messages to the new endpoint.")
      : txt("Codex 按供应商筛选会话。文件仍在本机，切回原供应商可再查看。", "Codex filters by provider. Files stay on this device. Switch back to see hidden chats.");
  box.append(el("p", "", description));
  if (info.unchecked)
    box.append(el("p", "impact-unknown", txt(`另有 ${info.unchecked} 项无法核实`, `${info.unchecked} additional entries could not be verified`)));
  if (info.projects?.length) {
    const details = el("details");
    const n = info.projects.length;
    details.append(el("summary", "", txt(`查看 ${n} 个项目`, `View ${n} project${n === 1 ? "" : "s"}`)));
    const list = el("ul");
    for (const project of info.projects) {
      const item = el("li");
      const path = el("bdi", "", project.path);
      path.dir = "ltr";
      item.append(path, el("span", "", counts(project)));
      list.append(item);
    }
    details.append(list);
    box.append(details);
  }
  return box;
}
