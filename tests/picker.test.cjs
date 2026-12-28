const test = require("node:test");
const assert = require("node:assert/strict");
const { readdirSync, readFileSync } = require("node:fs");
const { join } = require("node:path");

test("Desktop views and dialogs use custom menus, even for dynamically created fields", () => {
  const ui = join(__dirname, "../ui");
  const native =
    /<(?:select|option|datalist)\b|\b(?:el|createElement)\s*\(\s*["'`](?:select|option|datalist)["'`]|\bnew\s+Option\s*\(/i;
  for (const file of readdirSync(ui, { recursive: true })) {
    if (!/\.(?:html|js)$/i.test(file)) continue;
    const lines = readFileSync(join(ui, file), "utf8").split("\n");
    lines.forEach((line, i) =>
      assert.doesNotMatch(
        line,
        native,
        `${file}:${i + 1} use picker() in ui/picker.js`,
      ),
    );
  }
});
