const test = require("node:test");
const assert = require("node:assert/strict");
const {skillRows, skillPlan} = require("../ui/skills.js");
const row = (app, dir, disabled=false) => ({
  key:{app,dir,disabled},name:dir,description:"Review code",builtin:app.endsWith("-system")
});
const items = [row("codex","review"),row("claude","review"),row("claude","deploy",true),row("codex-system","docs")];
test("skills filter combines source, status and search",()=>{
  assert.deepEqual(skillRows(items,{status:"skillActive",search:"CODE",app:"codex"}),[items[0]]);
  assert.deepEqual(skillRows(items,{status:"skillDisabled",search:"dep",app:""}),[items[2]]);
  assert.deepEqual(skillRows(items,{status:"skillBuiltin",search:"",app:"codex"}),[items[3]]);
});
test("do not choose a winner for conflicting copies in the same batch",()=>{
  const plans = items.map(skill=>({skill,targets:["codex","claude","cursor"].filter(app=>app!==skill.key.app)}));
  assert.deepEqual(skillPlan(plans,"cursor"),plans.slice(2));
  assert.deepEqual(skillPlan(plans,"claude"),[plans[0],plans[3]]);
  assert.deepEqual(skillPlan(plans,"opencode"),[]);
});
