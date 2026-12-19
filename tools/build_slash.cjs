const fs=require('node:fs');
const cross=process.argv.includes('--cross');
const triple=process.argv.includes('--triple');
const dir=triple?'output/mv_triple/':cross?'output/mv_cross/':'output/mv_slash/';
const data=JSON.parse(fs.readFileSync(dir+'actor.json'));
const keys=require(triple?'./triple_keys.json':cross?'./cross_keys.json':'./slash_keys.json');
const {swordRig,edgeTrail}=require('./mv_blade');
data.parts=require('./blade_parts.cjs')(fs.readFileSync(dir+'reference.raw'));
const src=fs.readFileSync(dir+'body.raw');
const manifest=[];
// Wrist roll in degrees. The same contact pose must keep its edge alignment.
const rolls=triple?[
  0,19,40,55,55,36,16,35,74,74,87,111,
  136,148,148,138,121,113,103,103,120,145,156,140,
  119,100,89,81,94,90,90,75,56,37,19,0
]:cross?[
  0,27,54,71,79,81,85,88,91,93,90,90,82,69,56,36,20,0,
  0,30,56,77,103,123,125,118,108,104,111,111,102,80,64,45,21,0
]:[
  0,23,39,55,55,38,16,35,74,74,85,98,
  115,137,141,153,137,119,108,108,127,144,151,159,
  152,133,115,94,75,62,62,76,65,44,25,0
];
const flashes=cross?[[6,10],[24,28]]:[[5,8],[15,18],[25,29]];
const clamp=x=>Math.max(0,Math.min(1,x));
for(const scale of [1,8/3]){
 const w=192*scale,h=144*scale,ox=Math.round(80*scale),oy=Math.round(134*scale);
 const layers={echo:[],arc:[],actor:[],spark:[]};
 const put=(b,x,y,c)=>{
   x=Math.round(x);y=Math.round(y);
   if(x>=0&&x<w&&y>=0&&y<h)b[y*w+x]=c;
 };
 const track=keys.map(([duration,x,lift,,,,,,,,upper,lower,pitch],i)=>{
   const r=swordRig(data,{pose:i,roll:rolls[i],turning:triple,cross,angles:[upper,lower,pitch,keys[i][13]||0]},38,scale);
   // Pan across the lunge, holding the camera still during each contact.
   const cameraX=triple?[-12,-12,-12,-12,-12,-11,-10,-9,-8,-8,-7,-6,
     -5,-4,-4,-3,-2,-1,0,0,1,2,3,4,4,5,6,7,8,9,9,10,11,12,12,12][i]:0;
   const dx=ox+Math.round((x-cameraX)*scale),dy=oy-Math.round(lift*scale);
   const world=([u,v])=>[dx+u,dy+v];
   const b=Buffer.alloc(w*h,63);
   const draw=([u,v,c])=>put(b,dx+u,dy+v,c);
   r.bg.forEach(draw);
   for(let v=-Math.floor(235*scale*.375);v<=Math.floor(20*scale*.375);v++){
     for(let u=-Math.floor(133*scale*.375);u<=Math.floor(122*scale*.375);u++){
       const c=src[i*65536+(235+Math.round(v/(scale*.375)))*256+133+Math.round(u/(scale*.375))];
       if(c!==63)put(b,dx+u,dy+v,c);
     }
   }
   r.fg.forEach(draw);
   layers.actor.push(flashes.some(([,hit])=>i===hit+1)?layers.actor[i-1]:b);
   const tip=world(r.tip),grip=world(r.grip);
   if(scale===1)manifest.push({frame:i,ticks:duration,root:[dx,dy],grip,tip,pitch,roll:r.roll,face:r.face,yaw:keys[i][13],triple:triple||undefined,cameraX:triple?cameraX:undefined});
   if(tip[1]>oy+1||tip[1]<1)throw Error('blade outside stage '+i);
   return {tip,grip,pitch};
 });
 const tone=data.palette.map(({r,g,b})=>.3*r+.6*g+.1*b);
 for(let i=0;i<keys.length;i++){
   const [begin,hit]=flashes[Math.floor(i/(cross?18:12))];
   const arc=Buffer.alloc(w*h,63),echo=Buffer.alloc(w*h,63),spark=Buffer.alloc(w*h,63);
   layers.arc.push(arc);layers.echo.push(echo);layers.spark.push(spark);
   if(i<begin||i>hit+3)continue;
   const fade=Math.max(0,i-hit);
   if(fade<2)for(const lag of [2,1]){
     const old=layers.actor[i-lag-fade];
     for(let k=0;k<old.length;k++)if(old[k]!==63){
       const v=tone[old[k]];
       const ramp=lag+fade>=2?[16,19,23,32]:[19,27,38,50];
       echo[k]=ramp[v<43?0:v<80?1:v<145?2:3];
     }
   }
   if(triple||cross){
     const kind=cross?(i<18?'flat':'rise'):['down','rise','spin'][Math.floor(i/12)];
     const path=track.slice(begin-1,hit+1).map(p=>p.tip.map(v=>v/scale));
     const plot=(x,y,c)=>put(arc,x,y,c);
     edgeTrail(path,kind,i-begin+1,fade,scale,plot,(x,y,c)=>put(spark,x,y,c));
     if(triple&&i>=hit)echo.fill(63);
     continue;
   }
   // Interpolate the previous blade samples in polar coordinates about the shoulder.
   const head=Math.min(i,hit),tail=Math.max(begin-1,head-4)+fade*.86;
   const cx=ox+scale*[10,8,15][Math.floor(i/12)],cy=oy-scale*[40,42,53][Math.floor(i/12)];
   const point=k=>{
     const [x,y]=track[k].tip;
     return [Math.atan2(y-cy,x-cx),Math.hypot(y-cy,x-cx)];
   };
   const count=Math.ceil((head-tail)*145*scale);
   for(let j=0;j<count;j++){
     const t=j/count,at=tail+t*(head-tail),n=Math.floor(at),f=at-n;
     const [a,r]=point(n),[b,s]=point(n+1);
     const angle=a+Math.atan2(Math.sin(b-a),Math.cos(b-a))*f;
     const before=point(Math.max(begin-1,n-1))[1],after=point(Math.min(head,n+2))[1];
     const m=(s-before)*.5, z=(after-r)*.5;
     const radius=r+f*(m+f*(3*(s-r)-2*m-z+f*(2*(r-s)+m+z)));
     const outer=radius+scale*(2+Math.sin(t*Math.PI)*3);
     const thick=scale*(.8+Math.pow(Math.sin(t*Math.PI*.88),1.25)*Math.min(19,6*(head-begin+1)))*[1,.57,.27,.12][fade];
     const dot=(d,c)=>{
       const y=cy+Math.sin(angle)*d;
       if(y<=oy)put(arc,cx+Math.cos(angle)*d,y,c);
     };
     if(fade===3&&Math.floor(t*19)%3===0)continue;
     for(let d=0;d<thick;d+=.42){
       const q=d/thick;
       dot(outer-d,fade>=2?56:q>.93?50:q>.73?56:q<.08?62:6);
     }
     if(t>.09&&t<.83&&fade<2)for(let d=0;d<scale*.95;d+=.4)dot(outer+scale*2.5+d,62);
   }
   if(fade<=3&&i>=hit){
     const [x,y]=track[hit].tip;
     for(let m=0;m<11;m++){
       const angle=(m*.63+.31),len=scale*(4+(m*7)%12),offset=(fade*.56+.2)*len;
       for(let d=0;d<len*(1-.24*fade);d+=.35){
         const px=x+Math.cos(angle)*(offset+d),py=y+Math.sin(angle)*(offset+d);
         if(py<oy)put(spark,px,py,d<2*scale?6:m%2?4:59);
       }
     }
   }
 }
 for(const [name,list] of Object.entries(layers))fs.writeFileSync(dir+name+w+'.raw',Buffer.concat(list));
}
fs.writeFileSync(dir+'timing.json',JSON.stringify({hz:60,cell:[192,144],columns:6,frames:manifest},null,2));
fs.writeFileSync(dir+'index.html',fs.readFileSync('tools/slash.html','utf8').replace('__FRAMES__',JSON.stringify(manifest)));
