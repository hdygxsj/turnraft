"use strict";
const {test} = require("node:test");
const assert = require("node:assert/strict");
const {portable} = require("../ui/team-orders.js");

test("keep separate instances and preserve exact step numbers when saving an order", () => {
  const a = "codex:sub10", b = "codex:sub1";
  const guests = {[a]:{write:true,role:"private"},[b]:{write:false}};
  const steps = Object.freeze([a,b,b,a]);
  const result = portable(steps, [], guests);
  assert.deepEqual(result.route, ["+codex","+codex","@2","@1"]);
  assert.deepEqual([...result.replacements], [[a,1],[b,2]]);
  assert.deepEqual(portable(["+codex",a,"@1",a],[],guests).route, ["+codex","+codex","@1","@2"]);
  assert.deepEqual(portable(["codex:2",b,b,"codex:2"],["codex:2"],guests).route,
    ["codex:2","+codex","@2","codex:2"]);
});

test("do not substitute a client for a removed member, empty order or missing guest", () => {
  const guests = {"claude:sub2":{}};
  for (const steps of [[],["claude"],["claude:2"],["claude:sub1"],["toString"]])
    assert.equal(portable(steps,["codex"],guests),null);
  assert.deepEqual(portable(["+qoder-cli","@1"],[],{}).route,["+qoder-cli","@1"]);
});
