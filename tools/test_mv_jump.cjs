const assert=require('node:assert/strict');
const fs=require('node:fs');
const ground=require('./mv_control');
const jump=require('./mv_jump')(ground);
const {stride,anchors}=require('../output/mv_jump/actor.json');
const near=(a,b)=>assert.ok(Math.abs(a-b)<1e-6,a+' vs '+b);
for(const cfg of Object.values(ground.profiles)){
 for(const mode of ['still','short','run','turn']){
   const a=jump.trial(mode,cfg,stride);
   const m=jump.stats(a);
   const small=mode==='short';
   near(m.peak,small?52+2/9:128);
   assert.equal(m.ascent,small?13:24);
   assert.equal(m.time,small?26:44);
   if(mode==='run'||small)near(m.dx,m.time*144/60);
   if(mode==='still')near(m.dx,0);
   if(mode==='turn')assert.ok(a[61].v<0);
   assert.equal(a[17+m.time].pose,44);
   assert.equal(a.at(-1).state,'idle');
   for(const s of a){
     assert.ok(s.h>=0&&anchors[s.pose]);
     if(s.state==='land')assert.equal(anchors[s.pose].bottom,88);
   }
   if(cfg===ground.profiles.normal)console.log(mode,m);
 }
 // With no jump input the ground results must match tick by tick.
 for(const mode of ['brake','coast','pivot']){
   let s=jump.start();
   for(const f of ground.sequence(mode,cfg,stride).slice(1)){
     s=jump.update(s,f.axis,f.stop,false,cfg,stride);
     for(const k of ['x','v','state','pose','face'])assert.equal(s[k],f[k]);
   }
 }
 const run=jump.trial('run',cfg,stride);
 assert.equal(run[62].state,'run');
 assert.equal(jump.update(run[61],0,true,false,cfg,stride).state,'brake');
 assert.equal(jump.update(run[61],-1,false,false,cfg,stride).state,'pivot');
 // Holding through landing cannot repeat. A fresh press can be buffered.
 {
   let s=jump.start(),starts=[];
   for(let t=1;t<90;t++){
     s=jump.update(s,0,false,t>=17,cfg,stride);
     if(s.state==='takeoff')starts.push(t);
   }

   assert.deepEqual(starts,[17]);
 }
 for(const press of [47,57,58,61]){
   let s=run[46];
   for(let t=47;t<=62;t++)s=jump.update(s,1,false,t===press,cfg,stride,t===press);
   assert.equal(s.state==='takeoff',press>=58);
 }
}
const trace=jump.trial('still',ground.profiles.normal,stride).slice(12,74).map(s=>[s.pose,128,Math.round(s.h)]);
fs.writeFileSync('output/mv_jump/trace.json',JSON.stringify(trace));

