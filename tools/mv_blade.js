'use strict';
function bladeModel(world,actor){
 const duration={dash:12,air:12,dodge:16,cut:23,spin:32};
 const drive=[9,14,17,18,18,18,18,17,15,13,11,8];
 const slip=[0,-2,-4,-6,-8,-9,-9,-8,-6,-5,-3,-2,0,0,0,0];
 const attack=a=>a==='cut'||a==='spin';
 const start=m=>({...world.start(m==='wall'?'tunnel':'climb'),x:m==='wall'?678:m==='dash'||m==='air'?78:204,
   action:'',k:0,cool:0,used:false,safe:false,active:false});
 function update(p,axis,stop,held,cfg,pressed,command=''){
   let a=p.action,k=p.k+1,face=p.face;
   if(k>=duration[a]){a='';k=0}
   // Let a cut pressed during the last five ticks chain on the first free tick.
   let queued=p.queued||'';
   if(a&&attack(command)&&duration[a]-k<=5)queued=command;
   if(!a&&queued){command=command||queued;queued=''}
   if(!a&&command){
     if(command==='dash'&&!p.cool&&(p.support||!p.used))a=p.support?'dash':'air';
     if(command==='dodge'&&p.support&&!p.cool)a='dodge';
     if(attack(command))a=command;
     if(a){k=0;if(axis&&a!=='dodge')face=axis}
   }
   const burst=a&&!attack(a);
   const fast=a==='dash'||a==='air';
   const dx=burst?(fast?drive:slip)[k]*face:0;
   const s=world.update(p,axis,stop,held,cfg,pressed,burst?{dx}:null);
   // Keep the last five ticks of jump input available across burst recovery.
   if(burst)s.buffer=pressed?5:Math.max(0,p.buffer-1);
   Object.assign(s,{action:a,k:a?k:0,queued,used:s.support?false:p.used||a==='air'||a==='dash'&&!s.support,
     cool:burst&&k===0?20:Math.max(0,p.cool-1),
     safe:a==='dodge'&&k>=2&&k<=10,active:a==='cut'?k>=6&&k<=12:a==='spin'&&k>=5&&k<=25});
   if(a)s.face=face;
   if(burst){
     s.v=s.event==='wall'||!fast?0:face*144;
     if(s.event==='wall'){s.pose=s.support?11:42;s.action='';s.safe=false}
     else if(fast)s.pose=(s.support?48:52)+(k<2?0:k<5?1:k<10?2:3);
     else s.pose=56+(k<2?0:k<5?1:k<11?2:3);
   }
   if(attack(a)&&s.support&&s.event!=='land'&&Math.abs(s.v)<1){
     s.pose=60+(k<5?0:k<8?1:k<duration[a]-6?2:3);
   }
   if(a==='spin'&&actor.turn)s.pose=(!s.support?128:Math.abs(s.v)>=1?96:64)+k;
   if(burst&&s.event==='edge')s.grace=0;
   return s;
 }
 function trial(mode,cfg){
   const frames=[start(mode)];
   for(let t=1;t<=150;t++){
     const held=mode==='air'&&t>=12&&t<=44;
     const axis=mode==='air'&&t<36?1:0;
     const cmd=mode==='air'?(t===37?'dash':t===46?'cut':''):
       t===12?(mode==='wall'?'dash':mode):t===21&&mode==='dash'?'cut':t===36&&mode==='dodge'?'spin':'';
     frames.push(update(frames.at(-1),axis,false,held,cfg,t===12&&held,cmd));
   }
   return frames;
 }
 return {start,update,trial,duration};
}

// Local x points forward, y down and positive z towards the viewer.
// Each joint is solved once. Both color passes and collision queries use the same grip.
function swordRig(actor,s,length=38,scale=1){
 const a=s.action,t=s.k,rad=Math.PI/180;
 function key(table){
   for(let i=1;i<table.length;i++){
     const [lo,...l]=table[i-1],[hi,...h]=table[i];
     if(t<=hi)return h.map((v,j)=>l[j]+(v-l[j])*Math.max(0,(t-lo)/(hi-lo)));
   }
   return table.at(-1).slice(1);
 }
 let upper=61,lower=-12,pitch=-43,yaw=0;
 if(!a&&s.state==='run'){
   const step=Math.sin((s.pose-16)*Math.PI/8);
   upper=68+step*21;lower=-18+step*14;pitch=-28+step*8;
 }
 if(!a&&['rise','apex','fall'].includes(s.state)){
   upper=55;lower=-32;pitch=-61+Math.max(-14,Math.min(23,-s.vy*2));
 }
 if(a==='cut')[upper,lower,pitch]=key([[0,61,-12,-43],[2,44,-73,-64],
   [5,-42,-110,-144],[6,-45,-105,-149],[8,-41,-38,-90],[10,4,0,-8],
   [12,43,25,30],[14,50,24,32],[17,66,16,19],[20,73,-9,-28],[22,61,-12,-43]]);
 if(a==='spin')[upper,lower,pitch,yaw]=key([[0,61,-12,-43,0],[4,64,-64,-57,-32],
   [6,35,-28,-23,-15],[8,18,-8,-3,31],[9,12,-5,-5,54],[17,14,-5,4,184],[25,24,-4,6,352],
   [28,65,9,-3,365],[31,61,-12,-43,360]]);
 if(a==='dash'||a==='air')[upper,lower,pitch]=key([[0,83,5,-20],[2,137,163,-173],[9,144,171,-168],[11,85,25,12]]);
 if(a==='dodge')[upper,lower,pitch]=key([[0,61,-12,-43],[4,25,-60,-68],[11,12,-48,-58],[15,61,-12,-43]]);
 if(s.angles)[upper,lower,pitch,yaw=0]=s.angles;
 const turning=s.turning||s.pose>=64&&actor.turn;
 const cos=Math.cos(yaw*rad),sin=Math.sin(yaw*rad),flip=!turning&&!s.cross&&cos<0?-1:1;
 const size=scale*0.375;
 const [sx,sy]=actor.sourceShoulder[s.pose];
 const shoulder=[(turning?sx:s.cross?sx-10*(1-cos):sx*cos)*size,sy*size,3*scale];
 const add=(p,n,b)=>[p[0]+n*Math.cos(b*rad)*cos*scale,p[1]+n*Math.sin(b*rad)*scale,p[2]+n*Math.cos(b*rad)*sin*scale];
 const elbow=add(shoulder,7.65,upper),grip=add(elbow,7.85,lower),tip=add(grip,length,pitch);
 const xy=p=>p.map(Math.round);
 const guard=add(grip,5,pitch);
 const bg=[],fg=[];
 const parts=actor.parts;
 // Inverse nearest sampling. First rotate the original joint axis to +X,
 // then shorten that axis alone when it points towards the camera.
 function stamp(layer,part,p,angle,axis=0,stretch=1){
   const {pixels,ox,oy}=part;
   const C=Math.cos(angle),S=Math.sin(angle),u=Math.cos(axis),v=Math.sin(axis);
   const h=pixels.length,w=pixels[0].length;
   const corners=[[0,0],[0,h],[w,0],[w,h]].map(([i,j])=>{
     const l=((i-ox)*u+(j-oy)*v)*stretch,n=(j-oy)*u-(i-ox)*v;
     return [p[0]+size*(C*l-S*n),p[1]+size*(S*l+C*n)];
   });
   const xs=corners.map(a=>a[0]),ys=corners.map(a=>a[1]);
   const xmax=Math.ceil(Math.max(...xs))+2,ymax=Math.ceil(Math.max(...ys))+2;
   for(let y=Math.floor(Math.min(...ys))-2;y<=ymax;y++){
     for(let x=Math.floor(Math.min(...xs))-2;x<=xmax;x++){
       const dx=(x-p[0])/size,dy=(y-p[1])/size;
       const l=(dx*C+dy*S)/stretch,n=dy*C-dx*S;
       const i=Math.round(ox+l*u-n*v),j=Math.round(oy+l*v+n*u);
       const c=pixels[j]?.[i];
       if(c!==undefined&&c!==63)layer.push([x,y,c]);
     }
   }
 }
 const direction=(p,q)=>Math.atan2(q[1]-p[1],q[0]-p[0]);
 const dist=(p,q)=>Math.hypot(q[1]-p[1],q[0]-p[0]);
 const side=(p,q)=>(p[2]+q[2])>=0?fg:bg;
 function joint(part,p,q,x,y){
   stamp(side(p,q),part,p,direction(p,q),Math.atan2(y,x),Math.max(.4,dist(p,q)/(size*Math.hypot(x,y))));
 }
 joint(parts.sleeve,shoulder,elbow,11,17);
 joint(parts.cuff,elbow,grip,20,-6);
 const sword=side(tip,grip);
 const angle=direction(grip,tip),up=-Math.PI/2;
 // Roll around the grip-to-tip axis is independent of tip pitch and yaw.
 let roll=s.roll??0;
 if(s.roll===undefined){
   if(a==='spin')[roll]=key([[0,0],[4,52],[7,81],[11,96],[15,88],[18,78],[22,93],[25,89],[27,64],[31,0]]);
   if(a==='cut')[roll]=key([[0,0],[4,38],[7,14],[10,35],[12,72],[14,72],[18,47],[22,0]]);
   if(a==='dash'||a==='air')[roll]=key([[0,25],[3,82],[9,82],[11,0]]);
   if(a==='dodge')[roll]=key([[0,0],[5,62],[11,62],[15,0]]);
 }
 const face=[19,47,68,84,96,112,133,161,181].findIndex(limit=>roll<limit);
 const {blade,guard:quillons,wrist,hand}=parts.faces[face];
 stamp(side(elbow,grip),wrist,grip,direction(elbow,grip));
 const along=Math.max(.01,dist(guard,tip)/(size*blade.oy));
 // Keep a subpixel cutting edge connected when the pixel grid misses its bevel.
 const steps=Math.ceil(dist(guard,tip));
 for(let i=0;i<=steps;i++){
   const u=i/(steps||1);
   sword.push([Math.round(guard[0]+u*(tip[0]-guard[0])),Math.round(guard[1]+u*(tip[1]-guard[1])),face===4?6:56]);
 }
 stamp(sword,blade,guard,angle,up,along);
 stamp(side(grip,guard),parts.handle,grip,angle,up,Math.max(.48,dist(grip,guard)/(10*size)));
 stamp(side(grip,guard),quillons,guard,angle,up,Math.max(.55,dist(grip,guard)/(13*size)));
 stamp(grip[2]>=0?fg:bg,hand,grip,angle,up);
 return {bg,fg,flip,roll,face,shoulder:xy(shoulder),elbow:xy(elbow),grip:xy(grip),tip:xy(tip),rear:sword===bg};
}
// Test a round practice target against the projected blade. Interpolate
// the two endpoints together to cover the gap between fast swing samples.
function touches(actor,p,s,length,x,y,radius=6){
 if(!s.active)return false;
 function points(f){
   const {grip,tip}=swordRig(actor,f,length);
   return [grip,tip].map(([u,v])=>[f.x+u*f.face,f.h-v]);
 }
 const end=points(s),start=p&&p.active&&p.action===s.action?points(p):end;
 const n=Math.max(1,...end.map(([u,v],i)=>Math.ceil(Math.hypot(u-start[i][0],v-start[i][1]))));
 for(let i=0;i<=n;i++){
   const [[a,b],[c,d]]=end.map((e,j)=>e.map((z,k)=>start[j][k]+(z-start[j][k])*i/n));
   const u=c-a,v=d-b;
   const q=Math.max(5/length,Math.min(1,((x-a)*u+(y-b)*v)/(u*u+v*v||1)));
   if(Math.hypot(x-a-q*u,y-b-q*v)<=radius)return true;
 }
 return false;
}
// The weapon itself can pass behind the body. Its luminous sweep is a final pass.
function bladeLight(actor,seq,i,length=38,scale=1){
 const s=seq[i],out=[];
 if(!s?.active)return out;
 const points=[];
 for(let j=i;j>=0&&i-j<=7;j--){
   const p=seq[j];if(!p.active||p.action!==s.action)break;
   const [x,y,z]=swordRig(actor,p,length,scale).tip;
   points.push([x+(p.x-s.x)*s.face*scale,y+(s.h-p.h)*scale+z*.12*Math.min(1,(i-j)/2)]);
 }
 if(s.action==='spin'){
   const path=points.reverse().map(p=>p.map(v=>v/scale));
   while(path.length>2&&(path[1][0]-path[0][0])*(path.at(-1)[0]-path.at(-2)[0])<0)path.shift();
   const dot=(x,y,c)=>out.push([Math.round(x),Math.round(y),c]);
   if(path.length>1)edgeTrail(path,'live',path.length-1,0,scale,dot,dot);
   return out;
 }
 for(let n=1;n<points.length;n++){
   const [x,y]=points[n-1],[u,v]=points[n];
   const dist=Math.hypot(u-x,v-y)||1;
   const p=points[Math.max(0,n-2)],q=points[Math.min(n+1,points.length-1)];
   for(let j=0;j<dist*3;j++){
     const f=j/(dist*3),t=(n-1+f)/(points.length-1);
     const curve=(a,b,c,d)=>b+.5*f*(c-a+f*(2*a-5*b+4*c-d+f*(-a+3*b-3*c+d)));
     const xx=curve(p[0],x,u,q[0]),yy=curve(p[1],y,v,q[1]);
     const r=scale*(.35+Math.min(3.1,(points.length-1)*.85)*Math.sin(Math.PI*t));
     for(let d=-r;d<=r;d+=.55){
       const col=d/r>.8?50:d/r>.55?56:t>.89?62:6;
       out.push([Math.round(xx-(v-y)*d/dist),Math.round(yy+(u-x)*d/dist),col]);
     }
   }
 }
 return out;
}
if(typeof module!=='undefined')module.exports={bladeModel,swordRig,touches,bladeLight,edgeTrail};





// Local units are native game pixels. Sample a swept edge with a broken inner bevel.
function edgeTrail(path,kind,step,fade,scale,plot,burst){
 const spin=kind==='spin',live=kind==='live',last=path.length-1;
 const end=Math.min(step,last);
 const start=spin?(end>=4?3:1):0;
 const span=end-start;
 if(!span)return;
 const reach=Math.hypot(...path[end].map((v,i)=>v-path[start][i]));
 if(reach<(live?14:6))return;
 if(spin&&end>=4&&fade<2){
   edgeTrail(path,'spin',3,fade+1,scale,plot,burst);
 }
 const curve=t=>{
   if(spin||live){
     const [a,b]=path[start],[c,d]=path[end];
     const lift=live?(a>c?11:-3):end<=3?13:-3;
     return [a+(c-a)*t,b+(d-b)*t+4*t*(1-t)*lift*reach/120];
   }
   if(kind==='rise'&&end===last){
     const [a,b]=path[0],[c,d]=path[end];
     return [a+(c-a)*(1.34*t-.34*t*t),b+(d-b)*(.66*t+.34*t*t)];
   }
   const u=start+span*t,n=Math.min(end-1,Math.floor(u)),f=u-n;
   return [0,1].map(d=>{
     const coord=j=>path[Math.max(start,Math.min(last,j))][d];
     const a=coord(n-1),b=coord(n),c=coord(n+1),e=coord(n+2);
     return b+.5*f*(c-a+f*(2*a-5*b+4*c-e+f*(-a+3*b-3*c+e)));
   });
 };
 const weight=({flat:7,down:15,rise:11,spin:13,live:8})[kind]*Math.min(1,reach/94)*[1,.48,.19,.08][fade];
 const dot=(x,y,c)=>plot(Math.round(x*scale),Math.round(y*scale),c);
 const count=Math.ceil((reach+50)*scale*3);
 for(let j=1;j<count;j++){
   const t=j/count,u=fade*.17+(1-fade*.17)*t;
   if(fade>=2&&Math.sin(44*t+fade)+Math.cos(17*t)<fade-2.4)continue;
   const [x,y]=curve(u),[a,b]=curve(u+.001),len=Math.hypot(a-x,b-y)||1;
   const nx=(y-b)/len,ny=(a-x)/len;
   const mark=(d,c)=>dot(x+d*nx,y+d*ny,c);
   const wave=Math.sin(Math.PI*t),thick=weight*wave**.66*(.26+1.31*t);
   const edge=-thick*.44;
   for(let k=0;k<thick;k+=.43/scale){
     const q=k/thick;
     if(q>.65+.23*t&&t<.47&&q<.81)continue;
     const color=fade>1?(fade===3?36:k<.6?3:1):
       k<.7?4:q>.91?1:q>.79?2:q>.66?4:q>.49||fade?5:6;
     mark(edge+k,color);
   }
   if(fade<2){
     if(t>.09&&t<.86)mark(edge-1.7*wave-.65,t>.32?6:4);
     if(t>.36&&t<.76)mark(edge-4.6*wave,3);
     if(t<.54||t>.68&&t<.83)mark(edge+thick+3*wave,4);
     if(t>.14&&t<.39)mark(edge+thick+5*wave,1);
   }
 }
 if(end!==last||live)return;
 const [hx,hy]=path[end],power=spin?1.25:1;
 const spark=(x,y,c)=>burst(Math.round(x*scale),Math.round(y*scale),c);
 for(let j=0;j<17;j++){
   const theta=j*2.4+.24,dx=Math.cos(theta),dy=Math.sin(theta);
   const size=power*(5+j*13%17),drift=fade*(size*.51+2);
   const length=size*(fade?[0,.38,.15,.06][fade]:1);
   for(let d=0;d<length;d+=.38/scale){
     const x=hx+dx*(drift+d),y=hy+dy*(drift+d)+fade*fade*.7;
     if(y>134||x>190||x<1)continue;
     spark(x,y,fade>=2?j%2?2:4:d<length*.23?6:d<length*.64?4:2);
   }
 }
 if(!fade)for(let x=-15;x<=15;x+=.45/scale){
   const width=4*power/(1+Math.abs(x));
   for(let y=-width;y<width;y+=.42/scale)spark(hx+x,hy+y-x*.23,6);
 }
}
