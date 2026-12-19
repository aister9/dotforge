'use strict';
const profiles = {
  quick: {launch:5, coast:8, brake:3, pivot:2},
  normal:{launch:8, coast:12, brake:4, pivot:3},
  heavy: {launch:12, coast:18, brake:6, pivot:5}
};
const topSpeed=144;
function initial(){
  return {x:0,v:0,face:1,pose:0,state:'idle',age:0,phase:0,axis:0,stop:false};
}
function step(prev, axis, stop, cfg, stride){
  const s={...prev,axis,stop};
  const sign=Math.sign(s.v);
  const speed=Math.abs(s.v);
  let state;
  if(speed && (stop || !axis || axis!==sign)){
    state=stop?'brake':axis?'pivot':'coast';
    const remain=speed-topSpeed/cfg[state];
    s.v=remain<1e-7?0:sign*remain;
  } else if(axis && !stop){
    s.face=axis;
    state=speed<topSpeed?'launch':'run';
    s.v=axis*Math.min(topSpeed,speed+topSpeed/cfg.launch);
  } else {
    state=['idle','recover'].includes(prev.state) && (prev.state==='idle'||prev.age>=5)?'idle':'recover';
  }
  s.age=state===prev.state?prev.age+1:0;
  s.state=state;
  s.x+=s.v/60;
  const f=Math.abs(s.v)/topSpeed;
  if(state==='run'){
    if(prev.state!=='run')s.phase=8;
    s.pose=16+Math.floor(s.phase);
    s.phase=(s.phase+Math.abs(s.v)/60*16/stride)%16;
  } else if(state==='launch')s.pose=Math.ceil(f*4);
  else if(state==='coast')s.pose=5+Math.min(3,Math.floor((1-f)*4));
  else if(state==='brake')s.pose=f>0.6?9:f>0.25?10:11;
  else if(state==='pivot')s.pose=f>0.25?12:13;
  else s.pose=state==='recover'?14+Math.floor(s.age/3):0;
  return s;
}
function sequence(mode,cfg,stride){
  const frames=[initial()];
  for(let t=1;t<=112;t++){
    const axis=t<=40?1:mode==='pivot'&&t<=80?-1:0;
    frames.push(step(frames.at(-1),axis,mode==='brake'&&t>40&&t<=60,cfg,stride));
  }
  return frames;
}
function measure(frames){
  const zero=frames.findIndex((s,t)=>t>40&&!s.v);
  const reverse=frames.findIndex(s=>s.v<0);
  return {launch:frames.findIndex(s=>s.v===topSpeed),stop:zero-40,
    distance:frames[zero].x-frames[40].x,reverse:reverse<0?null:reverse-40};
}
if(typeof module!=='undefined')module.exports={topSpeed,profiles,initial,step,sequence,measure};
