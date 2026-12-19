const fs=require('node:fs'),assert=require('node:assert/strict');
const {duel,demonstration}=require('./duel'),{arena}=require('./arena');
const dir='output/mv_duel/';
fs.mkdirSync(dir,{recursive:true});
const frames=require('../output/mv_triple/timing.json').frames;
const palette=require('../output/mv_triple/actor.json').palette;
const layers=['actor','arc'].map(name=>fs.readFileSync('output/mv_triple/'+name+'192.raw'));
const actor=require('../output/mv_blade/actor.json'),{swordRig}=require('./mv_blade');
const body=fs.readFileSync('output/mv_blade/body.raw');
const run=Buffer.alloc(16*160*112,63);
for(let k=0;k<16;k++){
 const pose=16+k,r=swordRig(actor,{pose,state:'run'});
 const put=([x,y,c])=>{if(c!==63)run[(k*112+102+y)*160+80+x]=c};
 r.bg.forEach(put);
 for(let i=0;i<9216;i++)put([i%96-48,Math.floor(i/96)-88,body[pose*9216+i]]);
 r.fg.forEach(put);
}
layers.push(run);
// Raise, brace, beat outward, recoil, hurt. The collision segment uses the
// exact same wrist and tip samples as the indexed player sprites.
const poses=[
 [60,53,-28,-55,26],[61,44,-48,-64,47],[61,28,-39,-72,63],
 [61,18,-26,-57,75],[62,5,-10,-41,90],[62,-12,-28,-29,106],
 [60,65,-68,-95,34],[60,80,-78,-120,18],[60,67,10,-12,72]
];
const defense=Buffer.alloc(poses.length*160*112,63);
frames[0].defense=poses.map(([pose,u,l,p,roll],i)=>{
 const r=swordRig(actor,{pose,angles:[u,l,p],roll});
 const put=([x,y,c])=>{
   if(c===63)return;
   assert.ok(x>=-80&&x<80&&y>=-102&&y<10);
   defense[(i*112+102+y)*160+80+x]=c;
 };
 r.bg.forEach(put);
 for(let j=0;j<9216;j++)put([j%96-48,Math.floor(j/96)-88,body[pose*9216+j]]);
 r.fg.forEach(put);
 return [r.grip.slice(0,2),r.tip.slice(0,2)];
});
layers.push(defense);
fs.writeFileSync(dir+'guard.raw',defense);
const draw=arena(layers);
const gif=[];
function test(distance,options={},render=false){
 const d=duel(frames,distance,options),hits=[];
 for(let i=0;i<106;i++){
   const prev=JSON.stringify([d.s.i,d.s.age,d.s.e]);
   const frozen=d.s.stop;
   const s=d.step(0,i===0);
   if(frozen)assert.equal(JSON.stringify([s.i,s.age,s.e]),prev);
   if(s.fx?.age===0)hits.push([s.fx.j,s.stop]);
   if(!s.hits||options.shake===false)assert.deepEqual(s.shake,[0,0]);
   if(render){
     const raw=Buffer.from(draw(d));
     const wipe=Math.max(0,Math.max(6-i,i-99)*48);
     for(let y=0;y<152;y++)raw.fill(11,y*288+(i<7?288-wipe:0),y*288+(i<7?288:wipe));
     gif.push(raw);
   }
 }
 assert.equal(d.s.e.y,0);
 if(options.recoil===false)assert.equal(d.s.e.x,94+distance);
 return hits;
}
assert.deepEqual(test(56,{},true),[[0,3],[1,4],[2,6]]);
assert.deepEqual(test(70),[[0,3],[2,6]]);
assert.deepEqual(test(120),[]);
assert.deepEqual(test(56,{shake:false,stop:false,recoil:false}),[[0,0],[1,0],[2,0]]);
console.log('PASS: full, partial, miss, hit latch, freeze, landing and independent effects');
fs.writeFileSync(dir+'fight.raw',Buffer.concat(gif));
for(const mode of ['parry','block','hurt']){
 const game=duel(frames,48,{enemy:true}),movie=[],events=[];
 for(let t=0;t<156;t++){
   const s=demonstration(game,mode);
   if(s.fx?.age===0)events.push([t,s.fx.kind||'cut',s.stop]);
   const raw=Buffer.from(draw(game));
   const wipe=Math.max(0,Math.max(6-t,t-149)*48);
   for(let y=0;y<152;y++)raw.fill(11,y*288+(t<7?288-wipe:0),y*288+(t<7?288:wipe));
   movie.push(raw);
 }
 console.log(mode,events,game.s.hp,game.s.e.hp);
 assert.equal(events[0][1],mode);
 if(mode!=='hurt')assert.equal(game.s.hp,100);
 if(mode==='parry'){
   assert.equal(game.s.parries,1);
   assert.equal(game.s.e.hp,0);
   assert.equal(game.s.hits,3);
 }
 fs.writeFileSync(dir+mode+'.raw',Buffer.concat(movie));
}
function firstExchange(start,attack=-1,reverse=false){
 const d=duel(frames,56,{enemy:true});
 if(reverse)d.s.e.x=d.s.x-56;
 for(let t=1;t<=80;t++){
   const s=d.step(0,t===attack,t>=start);
   if(s.fx){
     if(s.fx.kind!=='hurt'){
       for(const [[x,y],[a,b]] of [d.guardLine(),d.weapon()]){
         const [u,v]=s.fx.p;
         assert.ok(Math.abs((u-x)*(b-y)-(v-y)*(a-x))<.001);
       }
     }
     return s.fx.kind;
   }
 }
}
assert.equal(firstExchange(1),'block');
assert.equal(firstExchange(41),'parry');
assert.equal(firstExchange(41,-1,true),'parry');
assert.equal(firstExchange(50),'hurt');
assert.equal(firstExchange(90,28),'clash');
console.log('PASS: block, parry, mirrored parry, late defense, blade clash and contact coordinates');
const pack=buf=>{
 const out=[];
 for(let i=0;i<buf.length;){
   const v=buf[i];let n=1;
   while(n<255&&buf[i+n]===v)n++;
   out.push(n,v);i+=n;
 }
 return Buffer.from(out).toString('base64');
};
const read=p=>fs.readFileSync('tools/'+p,'utf8');
if(fs.existsSync('tools/duel.html'))fs.writeFileSync(dir+'index.html',read('duel.html')
 .replace('__ENGINE__',()=>read('duel.js')+'\n'+read('arena.js'))
 .replace('__DATA__',()=>JSON.stringify({frames,palette,layers:layers.map(pack)})));
