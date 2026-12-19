'use strict';
// Height is positive upwards. Vertical velocity and gravity use pixels per tick.
function jumpModel({initial,step,topSpeed}){
 const up=256/24**2, down=256/20**2;
 const start=()=>({...initial(),h:0,vy:0,held:false,buffer:0,landing:0});
 function update(p,axis,stop,held,cfg,stride,pressed=held&&!p.held,world=false){
   const buffer=pressed?5:Math.max(0,p.buffer-1);
   if((world?p.support!==null:!p.h) && p.state!=='takeoff'){
     const s={...step(p,axis,stop,cfg,stride),held,buffer};
     if(buffer){
       return {...s,state:'takeoff',pose:32,age:0,vy:up*24,buffer:0,landing:0};
     }
     if(p.landing && !axis && !stop && !s.v){
       s.landing=p.landing-1;
       s.pose=[47,47,46,46,45,45][s.landing];
       s.state='land';
     }else{
       s.landing=0;
       if(p.state==='land' && !s.v && !axis){s.pose=0;s.state='idle';s.age=0}
     }
     return s;
   }
   // Keep momentum on release. Opposite input has limited air authority.
   const dv=topSpeed/(2*cfg.launch);
   const v=axis?Math.max(-topSpeed,Math.min(topSpeed,p.v+axis*dv)):p.v;
   const before=held?p.vy:Math.min(p.vy,up*10);
   const gravity=before>0?up:down;
   let vy=before-gravity;
   if(Math.abs(vy)<1e-8)vy=0;
   const h=p.h+(before+vy)/2;
   const s={...p,v,x:p.x+v/60,face:Math.sign(v)||p.face,axis,stop,held,buffer,vy,h};
   if(!world && h<1e-7 && vy<0){
     return {...s,h:0,vy:0,state:'land',pose:44,age:0,landing:6};
   }
   const age=p.state==='takeoff'?1:p.age+1;
   if(vy>up*2+1e-8){
     s.state='rise';s.pose=33+Math.min(4,Math.floor((age-1)/4));
   }else if(vy>=-down*2-1e-8){
     s.state='apex';s.pose=vy>=0?38:39;
   }else{
     s.state='fall';s.pose=h<24?43:vy<-8?42:vy<-5?41:40;
   }
   return {...s,age};
 }
 function trial(mode,cfg,stride){
   const a=[start()];
   for(let t=1;t<=112;t++){
     const axis=mode==='still'||t>78?0:mode==='turn'&&t>=37?-1:1;
     const held=t>=17&&t<(mode==='short'?21:46);
     a.push(update(a.at(-1),axis,false,held,cfg,stride));
   }
   return a;
 }
 function stats(a){
   const first=a.findIndex(s=>s.state==='takeoff');
   const end=a.findIndex(s=>s.state==='land');
   const peak=Math.max(...a.map(s=>s.h));
   return {peak,ascent:a.findIndex(s=>s.h===peak)-first,time:end-first,dx:a[end].x-a[first].x};
 }
 return {start,update,trial,stats};
}
if(typeof module!=='undefined')module.exports=jumpModel;
