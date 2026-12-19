const assert=require('node:assert/strict');
const ground=require('./mv_control');
const actor=require('../output/mv_blade/actor.json');
const world=require('./mv_platform')(require('./mv_jump')(ground),actor.stride);
const {bladeModel,swordRig,touches}=require('./mv_blade');
const model=bladeModel(world,actor);
const near=(u,v)=>assert.ok(Math.abs(u-v)<1e-6);
for(const scale of [1,8/3]){
 const samples=[0,32,57,75,90,105,123,148,180].map(roll=>
   swordRig(actor,{pose:60,angles:[26,14,26,0],roll},38,scale));
 samples.forEach((r,i)=>{
   assert.equal(r.face,i);
   assert.deepEqual(r.grip,samples[0].grip);
   assert.deepEqual(r.tip,samples[0].tip);
 });
 assert.ok(samples[4].fg.length<samples[0].fg.length);
}
for(const cfg of Object.values(ground.profiles)){
 const trial=m=>model.trial(m,cfg);
 const dash=trial('dash'),air=trial('air'),dodge=trial('dodge'),wall=trial('wall');
 near(dash[23].x-dash[11].x,176);near(air[48].x-air[36].x,176);
 assert.equal(dash[21].queued,'cut');assert.equal(dash[24].action,'cut');
 assert.equal(air[49].action,'cut');assert.equal(air[49].pose,44);
 assert.equal(air[49].support,'B');assert.equal(air[49].used,false);
 assert.ok(air[48].used);
 near(wall[15].x,725);assert.equal(wall[15].action,'');
 near(dodge[11].x-dodge[27].x,62);
 assert.deepEqual(dodge.filter(p=>p.safe).map(p=>p.t),[14,15,16,17,18,19,20,21,22]);
 assert.ok(Math.abs(dodge[18].x-176)<12);
 const spin=trial('spin'),cut=trial('cut');
 for(const jump of [false,true]){
   let state=model.start('spin');
   for(let k=0;k<32;k++){
     state=model.update(state,1,false,jump,cfg,jump&&k===0,k===0?'spin':'');
     if(k===5)assert.equal(!!state.support,!jump);
     const base=!state.support?128:Math.abs(state.v)>=1?96:64;
     assert.equal(state.pose,base+k);
     assert.deepEqual(actor.turn[state.pose-64],actor.turn[k]);
     assert.equal(swordRig(actor,state).flip,1);
   }
 }
 const hit=(a,x)=>a.some((s,i)=>touches(actor,a[i-1],s,38,x,38));
 assert.ok(hit(spin,155)&&hit(spin,253)&&hit(cut,253)&&!hit(cut,155));
 for(const s of [...spin,...cut,...dash,...air,...dodge]){
   const r=swordRig(actor,s),short=swordRig(actor,s,24);
   assert.deepEqual(short.grip,r.grip);
   assert.ok(Math.abs(Math.hypot(...r.tip.map((c,i)=>c-r.grip[i]))-38)<1.75);
   assert.ok(r.bg.concat(r.fg).every(([x,y,c])=>Number.isInteger(x)&&Number.isInteger(y)&&c>=0&&c<63));
 }
 assert.ok(!swordRig(actor,spin[23]).rear&&swordRig(actor,spin[33]).rear);
 let s=model.start('air');
 for(let i=0;i<41;i++)s=model.update(s,0,false,true,cfg,i===0,i===20?'dash':'');
 assert.ok(s.used&&!s.cool&&!s.support);
 s=model.update(s,0,false,false,cfg,false,'dash');assert.equal(s.action,'');
 for(const mode of ['climb','edge','ride','drop','tunnel']){
   const a=world.trial(mode,cfg);let q={...a[0],action:'',k:0,cool:0,used:false};
   for(const f of a.slice(1)){
     q=model.update(q,f.axis,f.stop,f.held,cfg,f.held&&!q.held);
     for(const key of ['x','h','v','vy','support','pose','state'])assert.equal(q[key],f[key]);
   }
 }
}
console.log('PASS: 3 profiles, locomotion, collision, air limit, dodge, layers, grip and target sweeps.');

// Check eight-connected ink from the grip through both joints and to the tip.
for(const scale of [1,8/3]){
 for(const [action,seq] of Object.entries(require('../output/mv_blade/motion.json'))){
  for(const {tick:k,pose} of seq){
   const rig=swordRig(actor,{pose,action,k},38,scale);
   const index=(x,y)=>x+512*y;
   const ink=new Set([...rig.bg,...rig.fg].map(([x,y])=>index(x,y)));
   const open=[index(...rig.grip)],seen=new Set(open);
   assert.ok(ink.has(open[0]));
   for(const p of open)for(const d of [-513,-512,-511,-1,1,511,512,513]){
     if(ink.has(p+d)&&!seen.has(p+d)){seen.add(p+d);open.push(p+d)}
   }
   for(const [x,y] of [rig.shoulder,rig.elbow,rig.tip]){
     assert.ok(open.some(v=>{
       const row=Math.round(v/512);
       return Math.hypot(v-row*512-x,row-y)<=2;
     }),action+' '+k+' at '+scale);
   }
  }
 }
}
console.log('PASS: attached sleeves, fist and blade across 95 action ticks at both resolutions.');
