"use strict";
const assert = require("node:assert/strict");
const {test} = require("node:test");
const {locate,teamOptions} = require("../ui/team-search.js");
const {teamHistoryEntries} = require("../ui/team-history.js");

const text = "⚓ 🌊 Refund [42].";
test("same-name teams stay separate even with matching ID prefixes",()=>{
  global.txt = zh => zh;
  try {
    const teams = ["abcdefab-1","abcdefab-2","12345678-3"].map(id=>({id,name:"Bookstore"}));
    const jobs = teams.map(({id,name})=>({team:id,name,chat:true}));
    const labels = new Map(teamOptions(teams.slice(0,2),[...jobs,...jobs]));
    assert.equal(labels.size,4);
    assert.notEqual(labels.get(teams[0].id),labels.get(teams[1].id));
    assert.match(labels.get(teams[2].id),/已删除/);
  } finally {
    delete global.txt;
  }
});

const entries = teamHistoryEntries({
  chat:{events:[
    {type:"user",text},
    {type:"delegate",call:9,to:"claude:sub3",task:text},
    {type:"report",call:9,from:"claude:sub3",text},
    {type:"reply",text},
  ],help_requests:{9:{role:text,task:text}}},
  desktop:{messages:[{type:"user",text,after:0},{type:"reply",text,after:1}]},
});
const hit = {event:1,call:9,member:"claude:sub3",field:"report",
  before:"⚓ 🌊 ",matched:"Refund",after:" [42].",start:text.indexOf("Refund")};

test("map saved events past inserted native messages and a grouped report",()=>{
  for (const [field,event,index] of [
    ["user",0,1],["task",1,3],["report",1,3],["helpRole",1,3],["helpTask",1,3],["reply",3,4],
  ]) {
    const result = locate(entries,{...hit,field,event});
    assert.equal(result.index,index);
    assert.equal(result.value.slice(result.offset,result.offset+result.match.length),"Refund");
  }
});
test("reject stale report targets even if a different member repeats the same words",()=>{
  for (const patch of [{event:2},{call:8},{member:"claude:sub1"},{start:4},{after:" [41]."},
    {field:"user"},{matched:""},{field:"private"},{event:10}])
    assert.equal(locate(entries,{...hit,...patch}),null);
});
