'use strict';
function platformModel(jump,stride){
 const half=11, height=56, eps=1e-7;
 const blocks=t=>[
   {id:'floor',x:0,y:0,w:768,d:32},
   {id:'A',x:132,y:64,w:116,d:12,one:true},
   {id:'B',x:296+32*Math.sin(t*Math.PI/120),y:128,w:96,d:12,one:true},
   {id:'C',x:464,y:192,w:96,d:12,one:true},
   {id:'roof',x:660,y:128,w:108,d:32},
   {id:'wall',x:736,y:96,w:32,d:96}
 ];
 const overlap=(x,b)=>x+half>b.x+eps&&x-half<b.x+b.w-eps;
 function start(mode){
   const [x,support]=({climb:[78,'floor'],edge:[206,'A'],drop:[512,'C'],ride:[343,'B'],tunnel:[678,'floor']})[mode];
   const h=blocks(0).find(b=>b.id===support).y;
   return {...jump.start(),x,h,support,t:0,grace:0,drift:0,event:'',peak:h,impact:0,depth:0};
 }
 function update(p,axis,stop,held,cfg,pressed=held&&!p.held,drive=null){
   const t=p.t+1, terrain=blocks(t), base=terrain.find(b=>b.id===p.support);
   const carry=base?base.x-blocks(t-1).find(b=>b.id===base.id).x:0;
   const late=!base && p.grace>0 && pressed;
   const input=late?{...p,support:'grace'}:p;
   // A horizontal burst still goes through support, edge and wall resolution.
   const s=drive?{...p,x:p.x+drive.dx,v:drive.dx*60,vy:0,axis,stop,held,
     state:base?'idle':'fall',pose:base?0:40,landing:0,buffer:0}
     :jump.update(input,axis,stop,held,cfg,stride,pressed,true);
   Object.assign(s,{t,event:'',grace:Math.max(0,p.grace-1),support:null});
   s.x+=base?carry:p.drift;
   for(const b of terrain){
     if(b.one||p.h>=b.y-eps||p.h+height<=b.y-b.d+eps)continue;
     if(p.x+half<=b.x+eps && s.x+half>b.x)s.x=b.x-half;
     if(p.x-half>=b.x+b.w-eps && s.x-half<b.x+b.w)s.x=b.x+b.w+half;
   }
   s.x=Math.max(half,Math.min(768-half,s.x));
   if(Math.abs(s.x-(p.x+s.v/60+(base?carry:p.drift)))>eps){
     s.v=0;s.drift=0;s.event='wall';
     if(base&&s.state!=='takeoff'){s.state='idle';s.pose=0}
   }
   if(s.state==='takeoff'){
     s.event=late?'late':p.buffer&&!pressed?'buffer':'jump';
     s.grace=0;s.peak=s.h;
     if(base)s.drift=carry;
     return s;
   }
   if(base){
     if(overlap(s.x,base)){s.support=base.id;return s}
     return {...s,state:'fall',pose:40,age:0,event:'edge',peak:p.h,grace:5,drift:carry,landing:0};
   }
   // Resolve X first. Sweep the full vertical displacement against the nearest face.
   const under=terrain.filter(b=>overlap(s.x,b));
   if(s.h>p.h){
     const ceiling=Math.min(...under.filter(b=>!b.one&&b.y-b.d>=p.h+height-eps).map(b=>b.y-b.d));
     if(s.h+height>=ceiling){
       s.h=ceiling-height;s.vy=0;s.event='ceiling';s.pose=40;s.state='fall';
     }
   }
   s.peak=Math.max(p.peak,s.h);
   if(s.vy<0){
     const floor=under.filter(b=>p.h>=b.y-eps).sort((a,b)=>b.y-a.y)[0];
     if(floor&&s.h<=floor.y+eps){
       const depth=s.peak-floor.y, hard=depth>=160, soft=depth<80;
       return {...s,h:floor.y,vy:0,support:floor.id,drift:0,grace:0,state:'land',age:0,
         landing:hard?6:soft?2:4,pose:hard?45:44,depth,impact:Math.abs(s.vy)*60,event:'land'};
     }
     if(floor&&s.h-floor.y<24)s.pose=43;
     if(p.state==='fall'&&s.state==='apex'){s.state='fall';s.pose=40}
   }
   return s;
 }
 function trial(mode,cfg){
   const a=[start(mode)];
   for(let t=1;t<=150;t++){
     const prev=a.at(-1);
     let axis=0, held=false;
     if(mode==='climb'){axis=t<=63?1:0;held=t>=17&&t<=46}
     if(mode==='edge'){axis=t<=71?1:0;held=prev.grace===3||prev.held&&prev.t<62}
     if(mode==='drop')axis=t<=32?1:0;
     if(mode==='ride'){axis=t>=21&&t<=73?1:0;held=t>=21&&t<=50}
     if(mode==='tunnel'){axis=t<=65?1:0;held=t>=7&&t<=25}
     a.push(update(prev,axis,false,held,cfg));
   }
   return a;
 }
 return {blocks,start,update,trial,half,height,overlap};
}
if(typeof module!=='undefined')module.exports=platformModel;


