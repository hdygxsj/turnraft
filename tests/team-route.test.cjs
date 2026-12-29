"use strict";
const test = require("node:test");
const assert = require("node:assert/strict");
const { issue } = require("../ui/team-route.js");

global.txt = (_, en) => en;
global.instanceName = (id) => id;
global.teamClient = (id) => id.split(":")[0];

const members = ["codex:2", "claude", "claude:sub1"];
const clients = ["codex", "claude"];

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
