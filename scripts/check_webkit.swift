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
window.__TAURI__ = {core: {invoke: async (cmd, args) => {
  if (cmd === "desk_request" && args.req.op === "search")
    return {items: [1375, 1400].map(index => ({
      row, index, kind: index === 1375 ? "result" : "assistant",
      snippet: messages[index].text, matched: "receipt", has_more: false,
      in_id: false, offset_utf16: messages[index].text.indexOf("receipt")
    }))};
  if (cmd === "sessions") return {sessions: [row], unreadable: 0};
  if (cmd === "preview") return {key: row.key, targets: [], chat: {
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
  const hits = document.querySelectorAll(".desk-hit");
  require(hits.length === 2, "Global result list");
  hits[0].click();
  await wait();
  require(document.querySelector(".activity-record[open] pre mark"), "Global tool result");
  get("results-next").click();
  require(document.querySelector("#stream article strong mark"), "Next global result");
  key(get("stream"), "[", true);
  require(!get("workspace").hidden && document.activeElement === hits[1], "Return to result");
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
DispatchQueue.main.asyncAfter(deadline: .now() + 20) {
    print("WKWebView timed out")
    exit(1)
}
application.run()
