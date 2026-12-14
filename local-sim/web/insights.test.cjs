const assert = require('node:assert/strict');
const fs = require('node:fs');
const vm = require('node:vm');
const elements = {};
const $ = id => elements[id] ||= {};
const w = { saved: 11, firsts: 1, improvements: 1, trials: 20, found: 4,
  rows: [{key:'station-abc', saved:11, improvements:1,firsts:1}],
  series: [{ time: 86400, saved: 11, firsts: 1, trials: 20, improvements: 1 }] };
const race = { now: 86400, since: 80000, week:w, quarter:w, hours:w, count:5, stations:1,
  examples:[{key:'station-abc', title:'1-arm station', name:'<unsafe>', trials:20,wins:2}],
  predictor:{ samples:32, hits:4, active:true, loss:.07, baseline:.12, curve:[[16,.09,.13],[32,.07,.12]] } };
const data = { race, run:'test', training:null };
const window = { OL: { esc: s => String(s).replaceAll('<','&lt;'), motionGlyph:String, api:async()=>data } };
vm.runInNewContext(fs.readFileSync(__dirname+'/insights.js','utf8'), {window,document:{getElementById:$},setInterval(){},clearInterval(){}});
(async()=>{
  window.OLInsights.visible(true);
  await new Promise(resolve=>setImmediate(resolve));
  assert.match($('ix-rank').innerHTML,/1-arm station/);
  assert.doesNotMatch($('ix-stations').innerHTML,/<unsafe>/);
  assert.match($('ix-model').innerHTML,/Guiding selection/);
  assert.doesNotMatch($('ix-model').innerHTML + $('ix-bars').innerHTML,/NaN|undefined|Infinity/);
  $('ix-source').onchange({target:{value:'training'}});
  assert.equal($('ix-content').hidden,true);
  data.training = {...race, predictor:{samples:0,hits:0,curve:[]}};
  $('ix-period').onchange({target:{value:'hours'}});
  assert.equal($('ix-content').hidden,false);
  assert.match($('ix-note').textContent,/polishing/);
  assert.match($('ix-model').innerHTML,/Waiting for replays/);
  window.OLInsights.visible(false);
})();
