const fs=require('node:fs');
const path=require('node:path');
const dir=path.resolve(__dirname,'../output/mv_blade');
const write=(name,data)=>fs.writeFileSync(path.join(dir,name),data);
const read=name=>fs.readFileSync(path.join(__dirname,name),'utf8');
const actor=require(path.join(dir,'base.json'));
actor.parts=require('./blade_parts.cjs')(fs.readFileSync(path.join(dir,'reference.raw')));write('actor.json',JSON.stringify(actor));
const body=fs.readFileSync(path.join(dir,'body.raw'));
const ground=require('./mv_control');
const world=require('./mv_platform')(require('./mv_jump')(ground),actor.stride);
const {bladeModel,swordRig,bladeLight}=require('./mv_blade');
const model=bladeModel(world,actor);
let page=read('mv_blade.html');
for(const [key,file] of Object.entries({MODEL:'control',JUMP:'jump',PLATFORM:'platform',BLADE:'blade'}))
 page=page.replace('__'+key+'__',()=>read('mv_'+file+'.js'));
write('index.html',page.replace('__ACTOR__',()=>JSON.stringify(actor)));
const originals=fs.readFileSync(path.join(dir,'originals.raw'));
const previews=[],masters=[],manifest={},atlas=[],spinFX=[];
function master(s,light){
 const r=swordRig(actor,s,38,8/3);
 const buf=Buffer.alloc(400*296,12);
 for(let y=270;y<296;y++)buf.fill(y===270?43:16,y*400,(y+1)*400);
 const put=(x,y,c)=>{
   if(x< -200||x>=200||y< -269||y>=27)throw Error('clipped part');
   buf[(269+y)*400+x+200]=c;
 };
 r.bg.forEach(p=>put(...p));
 for(let y=0;y<256;y++)for(let x=0;x<256;x++){
   const c=originals[s.pose*65536+y*256+x];
   if(c!==63)put((x-133)*r.flip,y-235,c);
 }
 r.fg.forEach(p=>put(...p));
 light.forEach(p=>put(...p));
 return buf;
}
for(const mode of ['cut','spin','dash','air','dodge']){
 const seq=model.trial(mode,ground.profiles.normal);
 manifest[mode]=[];
 for(const s of seq.filter(s=>s.action===mode)){
   const {bg,fg,flip,...joints}=swordRig(actor,s);
   manifest[mode].push({cell:atlas.length,tick:s.k,pose:s.pose,flip,turn:actor.turn[s.pose-64],...joints,active:s.active,safe:s.safe});
   const layer=Buffer.alloc(160*112,63);
   const put=(x,y,c)=>{
     if(x< -80||x>=80||y< -102||y>=10)throw Error('clipped game sprite');
     layer[(102+y)*160+x+80]=c;
   };
   bg.forEach(p=>put(...p));
   for(let y=0;y<96;y++)for(let x=0;x<96;x++){
     const c=body[s.pose*9216+y*96+x];if(c!==63)put((x-48)*flip,y-88,c);
   }
   fg.forEach(p=>put(...p));
   atlas.push(layer);
   if(mode==='spin'){
     const lights=Buffer.alloc(160*112,63);
     for(const [x,y,c] of bladeLight(actor,seq,s.t))lights[(102+y)*160+80+x]=c;
     spinFX.push(lights);
   }
 }
 if(!['cut','spin'].includes(mode))continue;
 for(const s of seq.slice(9,12+model.duration[mode]+2)){
   masters.push(master(s,bladeLight(actor,seq,s.t,38,8/3)));
   const r=swordRig(actor,s);
   const buf=Buffer.alloc(160*112,12);
   for(let y=0;y<112;y++)for(let x=0;x<160;x++)
     buf[y*160+x]=y===103?43:y>103?19:x%16===0||y%16===0?16:12;
   const put=(x,y,c)=>{if(x>=-80&&x<80&&y>=-102&&y<10)buf[(102+y)*160+x+80]=c};
   r.bg.forEach(p=>put(...p));
   for(let y=0;y<96;y++)for(let x=0;x<96;x++){
     const c=body[s.pose*9216+y*96+x];if(c!==63)put((x-48)*r.flip,y-88,c);
   }
   r.fg.forEach(p=>put(...p));
   bladeLight(actor,seq,s.t).forEach(p=>put(...p));
   previews.push(buf);
 }
}
write('preview.raw',Buffer.concat(previews));
write('actions.raw',Buffer.concat(atlas));
write('spinFX.raw',Buffer.concat(spinFX));
write('master.raw',Buffer.concat(masters));
write('motion.json',JSON.stringify(manifest,null,2));
// Same locked pose, including the downward angle used at first contact.
const samples=[0,32,57,75,90,105,123,148,180].map(roll=>{
 const r=swordRig(actor,{pose:60,roll,angles:[26,14,26,0]},38,8/3);
 const frame=Buffer.alloc(160*84,12);
 for(const [x,y,c] of [...r.bg,...r.fg]){
   const u=x-r.grip[0]+36,v=y-r.grip[1]+19;
   if(u>=0&&u<160&&v>=0&&v<84)frame[v*160+u]=c;
 }
 return frame;
});
write('roll.raw',Buffer.concat(samples));


