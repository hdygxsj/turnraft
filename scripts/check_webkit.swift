// Run from the repository root on macOS. Use the same rendering engine as
// Tauri with an ephemeral data store and a deterministic, in-memory bridge.
import AppKit
import WebKit

let bridge = #"""
window.addEventListener("error", e => window.webkit.messageHandlers.result.postMessage(
  String(e.message) + " " + String(e.filename) + ":" + String(e.lineno)));
(() => {
const row = {
  title: "Workspace notes", key: "codex:example", app: "codex",
  project: "/example/workspace", updated: 1700000000000,
};
const messages = Array.from({length: 900}, (_, i) => ({
  role: "assistant", text: "Message " + i
}));
for (let i = 0; i < 500; i++)
  messages.push({role: "assistant", detail: {kind: "result", id: "job-" + i},
    text: i === 475 ? "A **receipt**" : "Output " + i});
messages.push({role: "assistant", text: "Last **receipt**"});
const memberReport = "🧾 复核 · The receipt is correct.";
const replies = Array.from({length:250}, (_,i) => ({
  type:"reply", text:"Later reply " + i + (i < 10 ? " · 复核" : ""),
}));
let finishPreview;
window.__TAURI__ = {core: {Channel: class {}, invoke: async (cmd, args) => {
  if (cmd === "preview_project") {
    args.progress.onmessage({ job: 42, checked: 137, total: args.keys.length });
    return new Promise(resolve => { finishPreview = resolve; });
  }
  if (cmd === "stop_project_copy" && args.job === 42) {
    finishPreview(null);
    return true;
  }
  if (cmd === "migrate_project") throw new Error("Unexpected write");
  if (cmd === "desk_request" && args.req.op === "teams") {
    const team = { id:"group", lead:"codex", members:["claude"], writers:[], name:"Review", workspace:row.project };
    const clients = ["codex","claude","qoder-cli","opencode"].map(agent => ({agent,path:"/fixture/"+agent}));
    if (args.req.action === "list") return {teams:[team], clients, jobs:[
      {id:"review", name:team.name, team:team.id, state:"done", chat:true, task:row.title},
      {id:"partial", name:team.name, team:team.id, state:"failed", chat:true, task:"Partial case"},
      {id:"guest", name:team.name, team:team.id, state:"review", chat:true, task:"Invite reviewer"}
    ]};
    if (args.req.action === "search") {
      const {query, team:group} = args.req;
      if (query !== "复核" || group !== team.id) throw new Error("Wrong team or search text");
      const hit = (event, field, text) => {
        const start = text.indexOf(query);
        return {id:"review", team:group, name:team.name, title:row.title, updated:row.updated,
          lead:team.lead, event, field, start, before:text.slice(0, start), matched:query,
          after:text.slice(start + query.length)};
      };
      const hits = replies.slice(0, 10).map(({text}, i) => hit(i + 3, "reply", text)).reverse();
      hits.push({...hit(1, "report", memberReport), member:"claude", call:1});
      return {hits,total:hits.length,unreadable:0};
    }
    if (args.req.action === "orders" && args.req.id === team.id)
      return {unreadable:0, orders:Array.from({length:6}, (_, i) => ({
        id:"order-" + i, version:"1", missing_members:[],
        name:i === 5 ? "Audit-" + "x".repeat(54) : "Sample " + i,
        route:i === 5 ? ["claude","+opencode","@2","claude"] : ["claude"],
      }))};
    if (args.req.action === "usage" && args.req.id === "review")
      return {total:1200, cost_usd:null, unpriced_tokens:1200, threads:[
        {agent:"codex",call:null,status:"unlinked",total:0,cost_usd:null,unpriced_tokens:0},
        {agent:"claude",call:1,status:"ok",input:800,output:400,read:0,write:0,other:0,
         total:1200,cost_usd:null,unpriced_tokens:1200},
      ]};
    if (args.req.action !== "show") throw new Error("Unexpected team command");
    if (args.req.id==="guest") return {
      id:"guest", team, version:"3", current:"codex", state:"review", chat:{
        events:[{type:"user",text:"Invite reviewer"},
          {type:"delegate",call:1,to:"codex:sub1",task:"Check totals"}],
        invites:{1:{agent:"codex",role:"Reviewer"}}
      }
    };
    if (args.req.id==="partial") return {
      id:"partial", team, version:"2", current:"claude", state:"failed",
      reassign_clients:["codex","claude","qoder-cli","opencode"],
      summary_reports:1, summary_missing_call:2, reassignable_call:2, chat:{events:[
        {type:"user",text:"Review receipts and refunds"},
        {type:"delegate",call:1,to:"claude",task:"Check totals"},
        {type:"report",call:1,from:"claude",text:"Receipt checked. ".repeat(200)},
        {type:"delegate",call:2,to:"claude",task:"Review refunds"},
        {type:"stopped",reason:"failed"}
      ]}
    };
    return { id:"review", team, version:"1.external", state:"done", chat:{events:[
      {type:"user",text:row.title},
      {type:"delegate",call:1,to:"claude",task:"Check totals"},
      {type:"report",call:1,from:"claude",text:memberReport},
      ...replies
    ]}};
  }
  if (cmd === "preview" && args.key === "team:review") {
    const history = (label,text) => ({role:"assistant",text:"[Turnraft history · " + label + "]\n" + text});
    return {key:args.key, version:"team-source", team_version:"1", team_name:"Review",
      targets:["claude","codex"], privacy:{records:0}, preservation:{claude:{},codex:{}},
      team_records:[{kind:"user"}, {kind:"task",agent:"claude",call:1}, {kind:"report",agent:"claude",call:1},
        ...replies.map(() => ({kind:"lead",agent:"codex"}))],
      chat:{project:row.project, skipped:{}, messages:[
        {role:"user",text:row.title},
        history("Task #1 · claude","Archived assignment. Do not execute.\nCheck totals"),
        history("Report #1 · claude",memberReport),
        ...replies.map(reply => history("Lead codex",reply.text))
      ]}};
  }
  if (cmd === "copy_review" && args.key === "team:review" && args.version === "team-source")
    return {token:"team-review", count:replies.length + 3, preservation:{}};
  if (cmd === "review_export" && args.key === "team:review")
    return {token:"team-export", source_version:"team-source", masked:true, records:replies.length + 3,
      hidden_records:0, bytes:20000, format:args.format};
  if (cmd === "desk_request" && args.req.op === "search") {
    const {page = 1, kind = null, snapshot} = args.req;
    if (page > 1 && snapshot !== "fixture") throw new Error("Missing search snapshot");
    const indexes = [1375, 1400].filter(i => !kind || kind === (i === 1375 ? "result" : "assistant"));
    return {page, pages:indexes.length, page_size:1, chats:1, total:indexes.length, kind, snapshot:"fixture",
      counts:{assistant:1, result:1}, items: indexes.slice(page - 1, page).map(index => ({
      row, index, kind: index === 1375 ? "result" : "assistant",
      snippet: messages[index].text, matched: "receipt", has_more: false,
      in_id: false, offset_utf16: messages[index].text.indexOf("receipt")
    }))};
  }
  if (cmd === "review_export") {
    const hidden = args.selection?.records.length ?? 0;
    return {token:"fixture", source_version:"one", masked:true, records:messages.length,
      hidden_records:hidden, bytes:5000, format:args.format};
  }
  if (cmd === "inspect_export") return messages.map((m,i) =>
    ({record:i+1, kind:"Assistant", text:m.text}));
  if (cmd === "desk_request" && args.req.op === "activity") return {
    sessions: [{row, version:"fixture", hits:[{kind:"mcp",name:"docs",tool:"get",ts:Date.now(),index:null,copied:true},
      {kind:"mcp",name:"docs",tool:"list",ts:Date.now(),index:null}]}],
  };
  if (cmd === "usage") return {rows:[{
    session:args.bySession?row.key:undefined, app:row.app, project:row.project, day:localDay(new Date()),
    source:"standard", model:"fixture", provider:"example", input:10, output:6, read:4, write:0, other:0,
    total:20, cost_usd:0.00025, unpriced_tokens:0
  }, {
    session:"codex:archive", app:"codex", project:row.project, day:localDay(new Date()),
    source:"archived", model:"archive-model", provider:"example", input:3, output:2, read:0, write:0,
    other:0, total:5, cost_usd:null, unpriced_tokens:5
  }],unreadable:0,pricing:{models:[]}};
  if (cmd === "sessions") return {sessions: [row, ...Array.from({length: 500}, (_, i) =>
    ({...row, key:"codex:sample"+i, title:"Sample "+i}))], unreadable: 2, issues:{codex:{duplicate_id:2}}};
  if (cmd === "preview") return {key: row.key, version:"fixture", targets: [], chat: {
    project: row.project, messages, skipped: {}
  }};
  return {};
}}};
})();
"""#

let check = #"""
(() => {
const report = message => window.webkit.messageHandlers.result.postMessage(message);
const require = (ok, reason) => { if (!ok) throw new Error(reason); };
const get = id => document.getElementById(id);
const key = (el, name, metaKey = false) => el.dispatchEvent(new KeyboardEvent("keydown",
  {key: name, metaKey, bubbles: true, cancelable: true}));
const wait = () => new Promise(resolve => setTimeout(resolve, 50));
(async () => {
  for (let i = 0; i < 80 && !document.querySelector("#stream article"); i++) await wait();
  require(document.querySelector("#stream article"), "Reader unavailable");
  const nav = document.querySelector(".views");
  require(nav.scrollHeight <= nav.clientHeight + 1, "Navigation clipped");
  get("back-project").click();
  const entry = () => document.querySelector("#project-track input");
  require(entry() && get("project-track").childElementCount < 40, "Batch window size");
  key(entry(), "End");
  require(document.activeElement.value === "codex:sample499", "Last project row");
  key(document.activeElement, "Home");
  require(document.activeElement.value === "codex:example", "First project row");
  key(get("project-panel"), "f", true);
  const filter = get("batch-search");
  require(document.activeElement === filter, "Project filter shortcut");
  filter.value = "not-in-catalog";
  filter.dispatchEvent(new Event("input"));
  require(get("check-all").disabled && !get("outside-selection").hidden, "Hidden batch selection");
  get("selection").click();
  require(get("check-all").checked && !get("back-filters").hidden, "Review batch selection");
  get("back-filters").click();
  key(filter, "Escape");
  require(!filter.value && get("check-all").checked, "Restore batch filter");
  get("move-project").click();
  const preview = () => document.querySelector(".project-progress[open]");
  for (let i = 0; i < 30 && !preview(); i++) await wait();
  require(preview()?.querySelector("strong").textContent === "137 / 501", "Batch preview counts");
  const cancelPreview = preview().querySelector("button");
  require(cancelPreview.getBoundingClientRect().bottom <= innerHeight, "Preview cancel offscreen");
  cancelPreview.click();
  await wait();
  require(!preview() && document.activeElement === get("move-project") && get("check-all").checked &&
    !get("confirm").open && !get("error").open, "Batch preview cancellation");
  get("exit-batch").click();
  await wait();
  get("scan-issues").click();
  const scanSheet = document.querySelector(".scan-report[open]");
  require(scanSheet.querySelector(".scan-reason span").textContent === "× 2", "Issue count");
  require(scanSheet.querySelector("button.primary").getBoundingClientRect().bottom <= innerHeight,
    "Rescan action offscreen");
  scanSheet.querySelector("button.secondary").click();
  exportDialog({key:"codex:example",app:"codex"});
  await wait();
  const review = document.querySelector(".export-review[open]");
  review.querySelector(".export-inspect").click();
  await wait();
  const records = document.querySelector(".export-records[open]");
  const lookup = records.querySelector("input[type=search]");
  require(lookup === document.activeElement, "Export search focus");
  lookup.value = "receipt";
  lookup.dispatchEvent(new Event("input"));
  for (let i = 0; i < 20 && !records.querySelector("mark"); i++) await wait();
  require(records.querySelectorAll("mark").length === 2, "Masked export search");
  records.querySelector(".export-bulk").click();
  require(records.querySelectorAll("input:checked").length === 2, "Bulk selection");
  const apply = records.querySelector("button.primary");
  require(apply.getBoundingClientRect().bottom <= innerHeight &&
    records.scrollWidth <= records.clientWidth + 1, "Export controls clipped");
  apply.click();
  await wait();
  require(review.querySelectorAll(".export-counts strong")[1].textContent === "2" &&
    review.querySelector("input").disabled, "Manual masks not applied");
  review.close();
  get("reader-last").click();
  require(get("stream").textContent.includes("Last receipt"), "End jump");
  get("reader-first").click();
  require(!get("stream").textContent.includes("Last receipt"), "Start jump");
  key(document, "f", true);
  const input = get("reader-query");
  require(!get("reader-find").hidden, "Find shortcut");
  input.value = "Receipt";
  input.dispatchEvent(new Event("input"));
  key(input, "Enter");
  await wait();
  const mark = document.querySelector(".activity-record[open] pre mark");
  require(mark && mark.textContent === "receipt", "Collapsed tool output");
  const rect = mark.getBoundingClientRect();
  for (const parent of [mark.closest(".activity-list"), get("stream")]) {
    const box = parent.getBoundingClientRect();
    require(rect.top >= box.top && rect.bottom <= box.bottom, "Match offscreen");
  }
  key(input, "Enter");
  require(document.querySelector("article strong mark"), "Markdown match");
  key(input, "Escape");
  require(get("reader-find").hidden && !get("stream").querySelector("mark"), "Close find");
  get("view-find").click();
  await wait();
  const search = get("chat-search");
  search.value = "receipt";
  key(search, "Enter");
  await wait();
  const hits = () => document.querySelectorAll(".desk-hit");
  require(hits().length === 1 && document.querySelector(".search-pager .next:enabled"), "Global result list");
  document.querySelector(".search-kinds [data-kind=assistant]").click();
  await wait();
  require(hits().length === 1 && hits()[0].textContent.includes("Last") &&
    !document.querySelector(".search-pager"), "Filter by reply");
  document.querySelector(".search-kinds [data-kind=all]").click();
  await wait();
  hits()[0].click();
  await wait();
  require(document.querySelector(".activity-record[open] pre mark"), "Global tool result");
  get("results-next").click();
  await wait();
  require(document.querySelector("#stream article strong mark"), "Next global result");
  key(get("stream"), "[", true);
  require(!get("workspace").hidden && document.activeElement === hits()[0] && document.querySelector(".search-pager input").value === "2", "Return to result");
  get("view-teams").click();
  await wait();
  document.querySelector(".team-task").click();
  await wait();
  const draft = document.querySelector(".team-input");
  draft.value = "Check again";
  const auto = document.querySelector(".team-compose input");
  // A mention only edits the draft. Test the same editable element and
  // selection offsets used by a physical keyboard in the desktop WebView.
  draft.focus();
  draft.setSelectionRange(6, 6);
  const insertMention = text => {
    for (const c of text) {
      draft.setRangeText(c, draft.selectionStart, draft.selectionEnd, "end");
      draft.dispatchEvent(new InputEvent("input", {bubbles:true,inputType:"insertText",data:c}));
    }
  };
  auto.checked = true;
  insertMention("＠+co");
  const mentionItem = get(draft.getAttribute("aria-activedescendant"));
  require(mentionItem?.dataset.id === "+codex", "Missing invitation suggestion");
  const mr = mentionItem.getBoundingClientRect();
  require(mr.top >= 0 && mr.bottom <= innerHeight &&
    mentionItem.contains(document.elementFromPoint(mr.x + 12, mr.y + mr.height / 2)), "Mention menu clipped");
  require(!key(draft, "Enter", true) && !draft.teamRoute.length && !draft.readOnly, "Premature mention send");
  key(draft, "Enter");
  require(draft.value === "Check again" && draft.selectionStart === 6 && draft.teamRoute[0] === "+codex" &&
    !auto.checked && auto.disabled && !document.querySelector(".team-mentions"), "Mention changed text or authority");
  insertMention("@#1");
  key(draft, "Enter");
  require(draft.teamRoute.join(",") === "+codex,@1" && draft.value === "Check again", "Mention reference");
  draft.teamRoute = [];
  draft.dispatchEvent(new Event("input", {bubbles:true}));
  auto.checked = true;
  const inviteMenu = document.querySelector(".team-request-draft");
  inviteMenu.click();
  require(document.querySelector(".team-invite-modes button:last-child").disabled, "Competing auto approvals");
  document.querySelector(".team-recipients[open] button.secondary").click();
  auto.checked = false;
  inviteMenu.click();
  const limitDialog = document.querySelector(".team-recipients[open]");
  limitDialog.querySelector(".team-invite-modes button:last-child").click();
  const sendWithLimit = limitDialog.querySelector("button.primary");
  require(sendWithLimit.disabled, "Empty auto invitation");
  limitDialog.querySelector("[data-client=codex] [data-step='1']").click();
  const boundsLimit = sendWithLimit.getBoundingClientRect();
  require(!sendWithLimit.disabled && boundsLimit.bottom <= innerHeight &&
    limitDialog.querySelector(".team-invite-warning").getBoundingClientRect().bottom <= boundsLimit.top &&
    limitDialog.scrollWidth <= limitDialog.clientWidth + 1, "Auto invite clipping");
  limitDialog.querySelector("button.secondary").click();
  require(!limitDialog.open && !auto.checked && draft.value === "Check again" && !draft.teamRoute.length,
    "Cancel retained permission");
  inviteMenu.click();
  const parallel = document.querySelector(".team-recipients[open]");
  parallel.querySelector(".team-parallel-mode").click();
  const start = parallel.querySelector("button.primary");
  const reviewer = parallel.querySelector(".team-parallel-member");
  reviewer.click();
  require(start.disabled && reviewer.getAttribute("aria-pressed")==="true", "Need two reviewers");
  parallel.querySelector("[data-client=codex] [data-step='1']").click();
  require(!start.disabled && start.getBoundingClientRect().bottom <= innerHeight &&
    parallel.scrollWidth <= parallel.clientWidth + 1, "Parallel review clipping");
  parallel.querySelector(".team-lead-mode").click();
  const chosen = parallel.querySelector("button.primary");
  require(chosen.disabled, "No inherited candidates");
  parallel.querySelector("[data-maximum='1']").click();
  parallel.querySelector(".team-parallel-member").click();
  require(!chosen.disabled && chosen.getBoundingClientRect().bottom <= innerHeight &&
    parallel.querySelector("[data-maximum='1']").getAttribute("aria-pressed") === "true" &&
    parallel.scrollWidth <= parallel.clientWidth + 1 &&
    parallel.querySelector(".team-invite-warning").getBoundingClientRect().bottom <= chosen.getBoundingClientRect().top,
    "Lead selection controls or limit");
  parallel.querySelector("button.secondary").click();
  require(!parallel.open && draft.value==="Check again" && !draft.teamRoute.length && !auto.checked,
    "Parallel permission survived cancellation");
  // At minimum size the order library opens inside another modal. Verify
  // hit testing, including a long unbroken name and a four-step order.
  const reachable = button => {
    if (!button) return false;
    const rect = button.getBoundingClientRect();
    return rect.width > 0 && rect.height > 0 && rect.top >= 0 && rect.bottom <= innerHeight &&
      rect.left >= 0 && rect.right <= innerWidth &&
      button.contains(document.elementFromPoint(rect.x + rect.width / 2, rect.y + rect.height / 2));
  };
  inviteMenu.click();
  const editor = document.querySelector(".team-recipients[open]");
  const browse = editor.querySelector(".team-order-browse");
  require(reachable(browse), "Saved orders shortcut clipped");
  browse.click();
  const library = document.querySelector(".team-orders[open]");
  for (let i=0; i<12 && !library.querySelector(".team-order-row"); i++) await Promise.resolve();
  const orderSearch = library.querySelector(".team-order-search");
  require(reachable(orderSearch) && library.querySelectorAll(".team-order-row").length === 6, "Saved order list");
  orderSearch.value = "Audit";
  orderSearch.dispatchEvent(new Event("input"));
  const load = library.querySelector(".team-order-load");
  require(library.querySelectorAll(".team-order-row").length === 1 && reachable(load) &&
    library.scrollWidth <= library.clientWidth + 1 && library.querySelector(".team-order-note")
      .getBoundingClientRect().bottom <= innerHeight, "Saved order load clipped");
  load.click();
  for (let i=0; i<12 && library.open; i++) await Promise.resolve();
  const applyOrder = editor.querySelector("button.primary");
  require(!library.open && !draft.teamRoute.length && editor.querySelectorAll(".team-route-order li").length === 4 &&
    reachable(applyOrder) && reachable(editor.querySelector(".team-order-save")), "Saved order preview");
  applyOrder.click();
  require(!editor.open && draft.teamRoute.join(",") === "claude,+opencode,@2,claude" &&
    draft.value === "Check again" && !auto.checked && auto.disabled, "Saved order changed message or authority");
  draft.teamRoute = [];
  draft.dispatchEvent(new Event("input", {bubbles:true}));
  auto.checked = true;
  const stats = document.querySelector(".team-usage-toggle");
  const point = stats.getBoundingClientRect();
  require(stats.contains(document.elementFromPoint(point.x+point.width/2, point.y+point.height/2)), "Usage shortcut");
  stats.click();
  const usage = document.querySelector(".team-usage[open]");
  // This bridge returns an in-memory fixture. Drain the promise chain
  // without relying on background WebKit timer scheduling.
  for (let i=0; i<12 && !usage.querySelector("summary"); i++) await Promise.resolve();
  usage.querySelector('[data-agent="claude"] summary').click();
  const usageLink = usage.querySelector(".team-usage-jump");
  require(usage.innerText.includes("1,200") && usageLink.getBoundingClientRect().height > 0 &&
    usage.scrollWidth <= usage.clientWidth + 1 && usage.querySelector(".desk-body").scrollWidth <= usage.clientWidth,
    "Usage panel clipped or miscounted");
  usage.querySelector(".secondary").click();
  require(draft.value==="Check again" && auto.checked, "Usage changed composer settings");
  const assignments = document.querySelector(".team-assignments-toggle");
  const trigger = assignments.getBoundingClientRect();
  require(trigger.top >= get("workspace").getBoundingClientRect().top - 1 &&
    assignments.contains(document.elementFromPoint(trigger.x + trigger.width / 2, trigger.y + trigger.height / 2)),
    "Assignments unavailable at the end of a long chat");
  assignments.click();
  const pane = document.querySelector(".team-assignments[open]");
  const query = pane.querySelector(".assignment-query");
  require(query === document.activeElement && pane.scrollWidth <= pane.clientWidth + 1, "Assignment filter layout");
  query.value = "#1";
  key(query, "Enter");
  await wait();
  const detail = document.querySelector('.team-call[open][data-call="1"] summary');
  require(detail && detail === document.activeElement, "Jump to assignment");
  const detailBounds = detail.getBoundingClientRect();
  require(detail.contains(document.elementFromPoint(detailBounds.left + 12, detailBounds.top + 8)), "Assignment behind toolbar");
  document.querySelector(".team-history-nav button:last-child").click();
  require(draft.value === "Check again" && auto.checked, "Assignment jump changed pending message");
  key(draft, "f", true);
  const term = document.querySelector(".team-find[open] input");
  require(term, "Team shortcut");
  term.value = "receipt";
  key(term, "Enter");
  await wait();
  const found = document.querySelector(".team-call[open] .team-report mark");
  require(found && found.textContent === "receipt", "Team report");
  const bounds = get("workspace").getBoundingClientRect();
  const hit = found.getBoundingClientRect();
  require(hit.top >= bounds.top && hit.bottom <= bounds.bottom, "Report offscreen");
  const selection = getSelection();
  selection.removeAllRanges();
  const range = document.createRange();
  range.selectNodeContents(found);
  selection.addRange(range);
  document.querySelector(".team-call .member-quote").click();
  require(draft.value.startsWith("Check again") && draft.value.endsWith("> receipt") && !auto.checked,
    "Team quote or auto-approve");
  document.querySelector(".team-history-nav button:last-child").click();
  require(get("workspace").textContent.includes("Later reply 249"), "Return to latest");
  document.querySelectorAll(".team-task")[1].click();
  await wait();
  document.querySelector(".team-summary-recovery button").click();
  const dialog = document.querySelector(".team-summary-review[open]");
  require(dialog.querySelector(".team-unreported").innerText.includes("Review refunds"), "Unreported task");
  dialog.querySelector("summary").click();
  const cost = dialog.querySelector(".caution").getBoundingClientRect();
  const confirm = dialog.querySelector("button.primary");
  const boundsConfirm = confirm.getBoundingClientRect();
  require(cost.top > 0 && cost.bottom <= boundsConfirm.top && boundsConfirm.bottom <= innerHeight &&
    confirm.innerText.includes("#2"), "Partial summary confirmation offscreen");
  dialog.querySelector("button.secondary").click();
  require(document.querySelector(".team-reassign"), "Cannot reassign after dismissing summary");
  document.querySelector(".team-invite-replacement").click();
  const swap = document.querySelector(".team-replacement[open]");
  const role = swap.querySelector(".team-field input");
  require(swap.querySelector("button.primary").disabled, "Replacement approved by default");
  swap.querySelector("input[value=codex]").click();
  role.value = "Second reviewer";
  role.dispatchEvent(new Event("input"));
  const next = swap.querySelector("button.primary");
  require(!next.disabled && next.getBoundingClientRect().bottom <= innerHeight &&
    swap.querySelector(".desk-body").scrollWidth <= swap.querySelector(".desk-body").clientWidth + 1 &&
    swap.querySelector(".team-task-copy").textContent === "Review refunds", "Replacement review offscreen");
  swap.querySelector("button.secondary").click();
  const clipDetail = document.createElement("section");
  get("workspace").append(clipDetail);
  const attachmentSelection = [];
  TeamReports.render(clipDetail, {events:[
    {type:"user", text:"Check coupons"},
    {type:"delegate", call:1, to:"claude", task:"Review"},
    {type:"report", call:1, from:"claude", text:"🛶\r\n复核🔍\r\n已通过"},
    {type:"delegate", call:2, to:"codex:2", task:"Verify"},
  ]}, 3, attachmentSelection);
  clipDetail.querySelector("button").click();
  const sources = document.querySelector(".team-reports[open]");
  sources.querySelector(".team-report-pick").click();
  const excerptSheet = document.querySelector(".team-excerpt[open]");
  const clipArea = excerptSheet.querySelector("textarea");
  const useClip = excerptSheet.querySelector("button.primary");
  require(clipArea.readOnly && useClip.disabled && clipArea.selectionStart === 0, "Original report or selection");
  clipArea.setSelectionRange(3, 7);
  clipArea.dispatchEvent(new Event("select"));
  require(!useClip.disabled && useClip.getBoundingClientRect().bottom <= innerHeight &&
    excerptSheet.scrollWidth <= excerptSheet.clientWidth + 1, "Excerpt review offscreen");
  useClip.click();
  await wait();
  require(sources.querySelector(".team-report-body").textContent === "复核🔍" &&
    sources.querySelector("input").checked && !attachmentSelection.length, "Preview before attaching");
  sources.querySelector("button.primary").click();
  await wait();
  require(attachmentSelection.length === 1 && attachmentSelection[0].call === 1 &&
    attachmentSelection[0].start === 3 && attachmentSelection[0].end === 6, "Original Unicode offsets");
  clipDetail.remove();
  get("view-usage").click();
  await wait();
  document.querySelector(".usage-drill").click();
  document.querySelector(".usage-expand").click();
  require(document.querySelector(".usage-detail dd").textContent === "10" &&
    get("workspace").scrollWidth <= get("workspace").clientWidth + 1, "Usage details");
  document.querySelector(".usage-open").click();
  await wait();
  require(!get("search-context").hidden, "Open chat from usage");
  get("results-back").click();
  require(document.querySelector(".usage-detail") && document.querySelector(".usage-scope").textContent==="fixture",
    "Preserve usage scope and expanded details");
  document.querySelector(".usage-scope").click();
  document.querySelector(".breakdown button:last-child").click();
  Array.from(document.querySelectorAll(".usage-drill")).find(b => b.textContent.includes("Codex")).click();
  require(!document.querySelector(".usage-open") && document.querySelector(".usage-missing") &&
    get("workspace").scrollWidth <= get("workspace").clientWidth + 1, "Archived usage is read-only");
  document.querySelector(".usage-tabs button:last-child").click();
  await wait();
  require(get("heat-exclude").getAttribute("aria-pressed")==="true" &&
    get("heat-only").querySelector("span").textContent==="1", "Copy history filter");
  get("heat-all").click();
  document.querySelector(".heat-jump").click();
  await wait();
  require(!get("search-context").hidden && get("results-count").textContent==="1 / 2", "Activity navigation");
  get("results-back").click();
  require(!get("workspace").hidden && get("heat-all").getAttribute("aria-pressed")==="true" &&
    get("workspace").scrollWidth <= get("workspace").clientWidth + 1, "Back to heatmap");
  // Search the group archive in both languages. The oldest hit is a
  // report outside the initial transcript window, after a two-unit emoji.
  for (const action of ["view-teams", "language"]) {
    get(action).click();
    await wait();
    const open = document.querySelector(".team-search-open");
    require(reachable(open), "Team search shortcut offscreen");
    open.click();
    const sheet = () => document.querySelector(".team-search[open]");
    const panel = sheet();
    const query = panel.querySelector(".team-search-query");
    const filters = [...panel.querySelectorAll(".team-search-filters .desk-picker")];
    require(document.activeElement === query && filters.length === 3 && filters.every(reachable),
      "Team search focus or filters");
    for (const filter of filters) {
      filter.click();
      key(filter, "End");
      require(reachable(get(filter.getAttribute("aria-activedescendant"))), "Team search menu clipped");
      key(filter, filter === filters[0] ? "Enter" : "Escape");
    }
    query.value = "复核";
    query.dispatchEvent(new Event("input", {bubbles:true}));
    const submit = panel.querySelector(".team-search-submit");
    require(reachable(submit) && !submit.disabled, "Team search inaccessible");
    submit.click();
    const results = () => sheet().querySelectorAll(".team-search-row");
    for (let i=0; i<16 && !results().length; i++) await Promise.resolve();
    require(results().length === 11 && panel.scrollWidth <= panel.clientWidth + 1, "Team search results");
    const oldest = results()[10];
    const list = panel.querySelector(".team-search-results");
    list.scrollTop = list.scrollHeight;
    require(["auto","scroll"].includes(getComputedStyle(list).overflowY) && list.scrollTop > 0 &&
      reachable(oldest) && reachable(submit), "Cannot scroll to oldest team result");
    oldest.click();
    await wait();
    const match = document.querySelector(".team-call[open] .team-report .reader-match");
    const back = document.querySelector(".team-history-nav .team-path");
    require(match?.textContent === "复核" && reachable(match) && reachable(back), "Team report jump clipped");
    // Opening either preview must leave the selected report and return link intact.
    const transfer = document.querySelector(".team-transfer-toggle");
    for (const exporting of [false, true]) {
      require(reachable(transfer), "Team copy shortcut clipped");
      transfer.click();
      const preview = document.querySelector(".team-transfer[open]");
      for (let i=0; i<12 && !preview.querySelector(".team-transfer-record"); i++) await Promise.resolve();
      const records = preview.querySelectorAll(".team-transfer-record");
      const copy = preview.querySelector(".primary");
      const save = preview.querySelector(".team-transfer-export");
      const body = preview.querySelector(".desk-body");
      require(records[1]?.textContent.includes("Check totals") && records[2]?.textContent.includes("复核") &&
        body.scrollWidth <= body.clientWidth + 1 && reachable(copy) && reachable(save), "Team copy preview");
      body.scrollTop = body.scrollHeight;
      require(body.scrollTop > 0 && reachable(copy) && reachable(save), "Team copy actions scrolled away");
      if (exporting) {
        save.click();
        const review = document.querySelector(".export-review[open]");
        for (let i=0; i<12 && !review.querySelector(".export-counts strong"); i++) await Promise.resolve();
        require(review.querySelector(".export-counts strong")?.textContent === "253" &&
          reachable(review.querySelector(".primary")), "Team export review");
        review.querySelector(".desk-group > button.secondary").click();
      } else {
        copy.click();
        const target = get("targets").querySelector('input[value="claude"]');
        require(get("confirm").open && get("write").disabled && reachable(target.parentElement), "Team copy target");
        target.click();
        for (let i=0; i<12 && get("write").disabled; i++) await Promise.resolve();
        require(!get("write").disabled && reachable(get("write")), "Team copy confirmation clipped");
        get("confirm").querySelector('[value="cancel"]').click();
      }
      require(!document.querySelector("dialog[open]") && reachable(match) && reachable(back), "Lost team report");
    }
    back.click();
    await wait();
    require(sheet()?.querySelector(".team-search-query").value === "复核" &&
      sheet().querySelector(".desk-picker").value === "group" && reachable(results()[10]),
      "Team search lost filters or scroll position");
    sheet().close();
    document.querySelectorAll(".team-task")[2].click();
    await wait();
    const access = document.querySelector(".team-access");
    access.scrollIntoView({block:"center"});
    await wait();
    const modes = [...access.querySelectorAll("input")];
    require(modes.length === 3 && modes[0].checked && modes.every(reachable) &&
      access.scrollWidth <= access.clientWidth + 1, "Guest permission control not reachable");
    modes[1].click();
    require(modes[1].checked && !modes[0].checked && !modes[2].checked &&
      document.querySelector(".team-guest-pending .team-call-scope").textContent.includes(modes[1].nextSibling.textContent)
      && reachable(document.querySelector(".team-guest-review .primary")), "Write once scope or approval");
    get("reload").click();
    await wait();
    require(document.querySelector('.team-access input[value="read"]').checked, "Refresh retained guest write permission");
  }
  report("OK");
})().catch(e => report(String(e)));
})();
"""#

final class Reporter: NSObject, WKScriptMessageHandler {
    func userContentController(_ controller: WKUserContentController, didReceive message: WKScriptMessage) {
        let result = message.body as? String ?? "Unexpected response"
        print("WKWebView 820 × 540 — " + result)
        exit(result == "OK" ? 0 : 1)
    }
}

let application = NSApplication.shared
application.setActivationPolicy(.prohibited)
let config = WKWebViewConfiguration()
config.websiteDataStore = .nonPersistent()
if #available(macOS 14.0, *) { config.preferences.inactiveSchedulingPolicy = .none }
let scripts = config.userContentController
scripts.add(Reporter(), name: "result")
scripts.addUserScript(WKUserScript(source: bridge, injectionTime: .atDocumentStart, forMainFrameOnly: true))
scripts.addUserScript(WKUserScript(source: check, injectionTime: .atDocumentEnd, forMainFrameOnly: true))
let web = WKWebView(frame: CGRect(x: 0, y: 0, width: 820, height: 540), configuration: config)
let url = URL(fileURLWithPath: "ui/index.html").absoluteURL
web.loadFileURL(url, allowingReadAccessTo: url.deletingLastPathComponent())
// Offscreen WebKit may coalesce the asynchronous UI checks to one per second.
DispatchQueue.main.asyncAfter(deadline: .now() + 40) {
    print("WKWebView timed out")
    exit(1)
}
application.run()
