const assert=require('node:assert/strict');
const {profiles,initial,step,sequence,measure}=require('./mv_control.js');
const stride=require('../output/mv_control/actor.json').stride;
for(const [name,cfg] of Object.entries(profiles)){
 for(const mode of ['coast','brake','pivot']){
  const seq=sequence(mode,cfg,stride);
  const m=measure(seq);
  console.log(name,mode,m);
  assert.equal(m.launch,cfg.launch);
  assert.equal(m.stop,cfg[mode]);
  assert.ok(Math.abs(m.distance-1.2*(cfg[mode]-1))<1e-6);
  assert.equal(m.reverse,mode==='pivot'?cfg.pivot+1:null);
  let mirror=initial();
  for(const s of seq.slice(1)){
    mirror=step(mirror,-s.axis,s.stop,cfg,stride);
    assert.equal(mirror.pose,s.pose);
    assert.ok(Math.abs(mirror.x+s.x)<1e-6 && mirror.face===-s.face);
    assert.ok(s.pose>=0 && s.pose<32);
  }
  assert.equal(seq.at(-1).state,'idle');
 }
}
let s=initial();
for(const a of [1,-1,1,1,1,0,-1,0,0,1,-1]){
 s=step(s,a,false,profiles.normal,stride);
 assert.ok(!s.v||Math.sign(s.v)===s.face);
}
// Extra reversal and brake return the preview to the initial pixel and facing.
let preview=initial();
const trace=[];
for(let t=1;t<=112;t++){
 preview=step(preview,t<=40?1:t<=84?-1:t<=90?1:0,t>90,profiles.normal,stride);
 trace.push([preview.pose,preview.face,Math.round(preview.x)]);
}
assert.ok(Math.abs(preview.x)<0.5 && preview.face===1 && preview.pose===0);
require('node:fs').writeFileSync('output/mv_control/trace.json',JSON.stringify([[0,1,0],...trace]));
