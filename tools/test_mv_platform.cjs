const assert=require('node:assert/strict');
const ground=require('./mv_control');
const jump=require('./mv_jump')(ground);
const {stride}=require('../output/mv_jump/actor.json');
const w=require('./mv_platform')(jump,stride);
const near=(x,y)=>assert.ok(Math.abs(x-y)<1e-6,x+' != '+y);
for(const cfg of Object.values(ground.profiles)){
 const tick=(p,axis=0,held=false)=>w.update(p,axis,false,held,cfg);
 const seq=m=>w.trial(m,cfg);
 for(const [mode,id] of Object.entries({climb:'A',ride:'C',edge:'B',drop:'floor',tunnel:'floor'})){
  const frames=seq(mode);
  assert.equal(frames.at(-1).support,id);
  assert.equal(frames.filter(p=>p.event==='land').length,1);
  for(const s of frames){
   assert.ok(s.h>=0 && s.x>=11 && s.x<=757);
   const blocks=w.blocks(s.t);
   if(s.support){
     const b=blocks.find(b=>b.id===s.support);
     near(s.h,b.y);assert.ok(w.overlap(s.x,b));
   }
   for(const b of blocks.filter(b=>!b.one&&w.overlap(s.x,b))){
     assert.ok(s.h>=b.y-1e-7||s.h+w.height<=b.y-b.d+1e-7);
   }
  }
 }
 const climb=seq('climb');
 assert.ok(climb.some(p=>p.vy>0&&p.h>64&&w.overlap(p.x,w.blocks(p.t)[1])));
 assert.equal(climb[56].support,'A');
 const drop=seq('drop').find(s=>s.event==='land');
 near(drop.depth,192);assert.equal(drop.pose,45);
 const tunnel=seq('tunnel');near(tunnel[12].h,40);near(tunnel.at(-1).x,725);
 let p=w.start('ride');
 for(let t=1;t<=480;t++){p=tick(p);near(p.x-w.blocks(t)[2].x,47)}
 const ride=seq('ride');
 near(ride[21].drift,w.blocks(21)[2].x-w.blocks(20)[2].x);
 near(ride[22].x-ride[21].x,ride[21].drift+ride[22].v/60);
 near(ride[60].drift,0);
 const edge=seq('edge').find(s=>s.event==='edge');
 for(let delay=1;delay<=6;delay++){
   let s=edge;
   for(let i=1;i<=delay;i++)s=tick(s,1,i===delay);
   assert.equal(s.event==='late',delay<=5);
 }
 for(const press of [52,53,56]){
   let s=climb[51];
   for(let t=52;t<=57;t++)s=tick(s,1,t===press);
   assert.equal(s.event==='buffer',press>=53);
 }
 const fall=(x,h,vy)=>tick({...w.start('climb'),support:null,x,h,peak:h,vy,state:'fall'});
 assert.equal(fall(160,90,-100).support,'A');
 assert.equal(fall(160,63,-5).support,null);
 assert.equal(fall(121,65,-4).support,null);
 assert.equal(fall(121.01,65,-4).support,'A');
 assert.equal(fall(690,133,-12).support,'roof');
 const plain=jump.trial('still',cfg,stride);
 let s={...w.start('climb'),x:40};
 for(const f of plain.slice(1)){
   s=tick(s,0,f.held);
   for(const k of ['x','h','v','vy'])near(s[k],f[k]+(k==='x'?40:0));
 }
}
console.log('Platform scenarios, edge cases and flat jump parity passed for 3 profiles.');
