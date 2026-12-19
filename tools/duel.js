'use strict';
// World coordinates, positive Y up. A clip's preview pan is not game movement.
function duel(frames,distance=56,options={}){
 const s={tick:0,x:94,dir:1,i:0,age:0,run:-1,attack:false,stop:0,hits:0,fx:null,
   e:{x:94+distance,y:0,v:0,vy:0,stun:0,hp:100},shake:[0,0]};
 const e=s.e,landed=new Set(),clamp=x=>Math.max(42,Math.min(246,x));
 const origin=i=>frames[i].cameraX-frames[0].cameraX-frames[0].root[0];
 const pos=(i,p)=>[s.x+s.dir*(origin(i)+p[0]),134-p[1]];
 function blade(i){
   const f=frames[i],a=pos(i,f.grip),b=pos(i,f.tip);
   return [a.map((v,j)=>v+(b[j]-v)*.13),b];
 }
 function hurt(){return [[e.x,e.y+50,9],[e.x,e.y+33,13],[e.x,e.y+16,10]]}
 function contact(){
   const prev=blade(s.i-1),next=blade(s.i);
   const n=Math.ceil(Math.max(...next.map(([x,y],j)=>Math.hypot(x-prev[j][0],y-prev[j][1]))));
   for(let k=0;k<=n;k++){
     const [[x,y],[a,b]]=next.map((p,j)=>p.map((v,l)=>prev[j][l]+(v-prev[j][l])*k/(n||1)));
     const dx=a-x,dy=b-y;
     for(const [u,v,r] of hurt()){
       const t=Math.min(1,Math.max(0,((u-x)*dx+(v-y)*dy)/(dx*dx+dy*dy||1)));
       if(Math.hypot(x+t*dx-u,y+t*dy-v)<=r+1)return [x+t*dx,y+t*dy];
     }
   }
 }
 const armed=!!options.enemy;
 Object.assign(s,{hp:100,guard:-1,held:0,lock:0,reaction:'',recover:0,v:0,parries:0,blocks:0,buffer:0});
 Object.assign(e,{armed,clock:0,dir:-1,deflected:0,caught:false});
 function playerX(){return pos(s.i,frames[s.i].root)[0]}
 function playerHurt(){return [[playerX(),55,9],[playerX(),36,11],[playerX(),17,8]]}
 function weapon(clock=e.clock){
   if(s.fx?.edge&&s.pinned)return s.fx.edge;
   const keys=[[0,308,9,39],[13,308,9,39],[19,247,6,49],[24,175,4,52],[30,121,9,54],
     [39,126,8,55],[42,90,14,53],[45,44,20,45],[48,5,23,36],
     [51,-29,21,31],[60,-32,19,30],[77,-52,9,39]];
   const j=keys.findIndex(k=>k[0]>=clock),a=keys[Math.max(0,j-1)],b=keys[j];
   const t=(clock-a[0])/(b[0]-a[0]||1);
   let [angle,x,y]=a.slice(1).map((v,i)=>v+(b[i+1]-v)*t);
   if(e.deflected){angle=132-Math.max(0,12-e.deflected)*9;x=6;y=49}
   else if(e.bounce){const q=Math.min(1,e.bounce/16);angle=-52+134*q;x=9+6*q;y=39+5*q}
   else if(e.stun){angle=65;x=9;y=34}
   const r=angle*Math.PI/180;
   const point=n=>[e.x+e.dir*(x+n*Math.cos(r)),e.y+y+n*Math.sin(r)];
   return [point(0),point(47)];
 }
 function guardLine(){
   if(s.guard<0)return blade(s.i);
   return frames[0].defense[s.guard].map(([x,y])=>[s.x+s.dir*x,-y]);
 }
 function cross([[x,y],[a,b]],[[u,v],[c,d]]){
   const dx=a-x,dy=b-y,k=c-u,l=d-v,det=dx*l-dy*k;
   if(Math.abs(det)<1e-6)return;
   const t=((u-x)*l-(v-y)*k)/det,q=((u-x)*dy-(v-y)*dx)/det;
   if(t>=.11&&t<=1&&q>=.09&&q<=1)return [x+t*dx,y+t*dy];
 }
 function react(kind,p,edge){
   const parry=kind==='parry',hit=kind==='hurt';
   s.fx={kind,p,edge,j:parry?2:0,age:0};s.pinned=true;s.stop=options.stop===false?0:parry?6:hit?4:3;
   s.reaction=kind;s.recover=parry?10:hit?16:9;
   e.caught=true;
   s.run=-1;
   if(parry){s.parries++;e.deflected=e.stun=44;e.clock=0;e.caught=false}
   else if(hit)s.hp=Math.max(0,s.hp-25);
   else {s.blocks++;e.bounce=20;e.clock=54}
   if(options.recoil!==false){
     s.v=e.dir*(hit?3.4:parry?.25:1.85);
     e.v=-e.dir*(parry?2.6:hit?0:.6);
   }
 }
 function enemyTurn(){
   if(!armed||!e.hp||!s.hp||e.stun||e.deflected)return;
   if(e.clock<14){
     e.dir=playerX()<e.x?-1:1;
     if(Math.abs(playerX()-e.x)>64){e.x=clamp(e.x+e.dir*1.25);return}
   }
   if(++e.clock>77){e.clock=0;e.caught=false;return}
   if(e.caught||e.clock<41||e.clock>51)return;
   const blocking=s.held>0&&s.guard>=0&&!s.recover&&s.dir===-e.dir;
   const striking=[6,7,8,16,17,18,28,29].includes(s.i);
   const prev=weapon(e.clock-1),next=weapon();
   for(let i=0;i<=16;i++){
     const edge=next.map((p,j)=>p.map((v,k)=>prev[j][k]+(v-prev[j][k])*i/16));
     if(blocking||striking){
       const p=cross(edge,guardLine());
       if(p){react(striking?'clash':s.held<=6&&s.ready?'parry':'block',p,edge);return}
     }
     const [[x,y],[a,b]]=edge,dx=a-x,dy=b-y;
     for(const [u,v,r] of playerHurt()){
       const t=Math.min(1,Math.max(.12,((u-x)*dx+(v-y)*dy)/(dx*dx+dy*dy)));
       if(Math.hypot(x+t*dx-u,y+t*dy-v)<r+1){react('hurt',[x+t*dx,y+t*dy],edge);return}
     }
   }
 }

 function step(axis=0,attack=false,guard=false){
   if(attack)s.buffer=12;
   s.tick++;
   if(s.fx&&++s.fx.age>=16)s.fx=null;
   s.shake=[0,0];
   if(s.stop)s.stop--;
   else {
     if(s.pinned){
       s.pinned=false;
       if(s.attack){s.x=clamp(playerX());s.attack=false;s.i=s.age=0}
       s.dir=-e.dir;
     }
     if(e.stun)e.stun--;
     if(e.bounce)e.bounce--;
     if(e.deflected)e.deflected--;
     if(s.lock)s.lock--;
     if(s.recover)s.recover--;
     if(s.buffer)s.buffer--;
     s.x=clamp(s.x+s.v);s.v*=.76;
     if(armed&&!s.attack&&!s.recover&&s.hp){
       if(guard&&!s.held)s.ready=!s.lock;
       if(!guard&&s.held)s.lock=10;
       s.held=guard?s.held+1:0;
     }
     e.x=clamp(e.x+e.v);e.v*=.8;
     e.y=Math.max(0,e.y+e.vy);e.vy=e.y?e.vy-.68:0;
     if(s.recover||!s.hp){
       const t=s.recover;
       s.guard=!s.hp||s.reaction==='hurt'?8:s.reaction==='parry'?(t>8?3:t>5?4:t>2?5:3):(t>6?7:t>3?6:1);
       s.run=-1;
     }else if(armed&&s.held&&!s.attack&&!s.buffer){
       s.dir=e.x<s.x?-1:1;s.run=-1;
       s.guard=s.held<=1?0:s.held<=3?1:2;
     }else if(!s.attack){
       s.guard=-1;
       const old=s.x;
       s.x=clamp(s.x+axis*2);s.dir=axis||s.dir;
       s.run=s.x===old?-1:Math.floor(s.tick/2)%16;
       if(s.buffer&&e.hp){s.held=0;s.buffer=0;s.dir=e.x<s.x?-1:1;s.run=-1;s.attack=true;s.age=0;landed.clear()}
     }else{
       const i=s.i;
       // Remove the baked contact holds in the study clip.
       const ticks=[9,19,29,30].includes(i)?1:frames[i].ticks;
       if(++s.age>=ticks){
         s.age=0;s.i++;
         if(s.i===frames.length){
           s.x=clamp(pos(i,frames[i].root)[0]);s.attack=false;s.i=0;
         }
       }
     }
     enemyTurn();
     const j=[[6,8],[16,18],[28,29]].findIndex(([a,b])=>s.i>=a&&s.i<=b);
     if(!s.pinned&&j>=0&&e.hp&&!landed.has(j)){
       const p=contact();
       if(p){
         e.clock=0;e.caught=false;e.deflected=e.bounce=0;landed.add(j);s.hits++;s.fx={p,j,age:0};
         s.stop=options.stop===false?0:[3,4,6][j];
         e.hp=Math.max(0,e.hp-[22,28,50][j]);
         e.stun=[9,12,22][j];
         if(options.recoil!==false){e.v=s.dir*[.85,1.15,4.6][j];e.vy=[0,2.1,3.6][j]}
       }
     }
   }
   if(s.fx&&s.fx.age<8&&options.shake!==false){
     const k=s.fx.age,m=s.fx.j===2?1.6:1;
     s.shake=[Math.round([2,-2,1,-1,1,0,-1,0][k]*s.dir*m),Math.round([-1,1,0,-1,0,1,0,0][k]*m)];
   }
   return s;
 }
 return {s,step,blade,hurt,origin,weapon,guardLine,playerHurt};
}
function demonstration(game,mode){
 const {s}=game;
 const parry=mode==='parry';
 const counter=parry&&s.e.deflected>0&&!s.recover&&!s.attack;
 const walk=counter&&s.e.x-s.x>53;
 return game.step(walk?1:0,mode==='dummy'&&s.tick===10||counter&&!walk,
   mode==='block'||parry&&s.e.clock>=40&&s.e.clock<50);
}
if(typeof module!=='undefined')module.exports={duel,demonstration};
