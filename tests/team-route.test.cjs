"use strict";
const test = require("node:test");
const assert = require("node:assert/strict");
const { issue, reorder } = require("../ui/team-route.js");

global.txt = (_, en) => en;
global.instanceName = (id) => id;
global.teamClient = (id) => id.split(":")[0];

const members = ["codex:2", "claude", "claude:sub1"];
const clients = ["codex", "claude"];

test("an earlier invitation can be used again within its one seat", () => {
  const route = ["+codex", "claude", "@1", "@1"];
  assert.equal(issue(route, members, clients, 1), "");
  assert.match(issue(route, members, clients, 0), /fewer/);
  assert.match(issue(route, members, ["claude"], 1), /unavailable/);
  for (const invalid of [["@1"], ["@2", "+claude"], ["claude", "@1"],
    ["+codex", "@1", "@2"], ...["@0", "@2", "@01", "@+1", "@1 ", "@100"].map(s => ["+codex", s])])
    assert.match(issue(invalid, members, clients, 2), /Invite/);
});

test("editing an order preserves each specific invitation and keeps it first", () => {
  const route = ["+codex", "+codex", "@1", "@2"];
  const swapped = ["+codex", "+codex", "@2", "@1"];
  assert.deepEqual(reorder(route, 0, 1), swapped);
  assert.deepEqual(reorder(route, 3, -1), swapped);
  assert.deepEqual(reorder(route, 1, 1), ["+codex", "@1", "+codex", "@3"]);
  assert.equal(reorder(route, 0, 0), null);
  assert.equal(reorder(swapped, 1, 1), null);
  assert.equal(reorder(swapped, 2, -1), null);
  assert.deepEqual(reorder(reorder(route, 2, 0), 0, 0), ["+codex", "@1"]);
  assert.deepEqual(reorder(["claude", "+codex", "@2", "@2"], 0, 0), ["+codex", "@1", "@1"]);
});

test("check the exact member and installed CLI when restoring a route", () => {
  for (const target of ["claude", "claude:sub1", "+claude"]) {
    assert.match(issue([target], members, ["codex"], 1), /unavailable/);
    assert.equal(issue([target], members, clients, 1), "");
  }
  for (const target of ["codex", "codex:3", "claude:sub2"]) {
    assert.match(issue([target], members, clients, 1), /unavailable/);
  }
});

test("only new invitations need slots, and repeat assignments still use steps", () => {
  assert.equal(issue([], members, [], 0), "");
  const steps = ["codex:2", "claude:sub1", "codex:2", "claude:sub1"];
  assert.equal(issue(steps, members, clients, 0), "");
  assert.match(issue([...steps, "claude"], members, clients, 0), /four/);
  const repeat = ["+claude", "claude:sub1", "+claude"];
  assert.match(issue(repeat, members, clients, 1), /fewer/);
  assert.equal(issue(repeat, members, clients, 2), "");
});
