// The GIF exporter and browser use the same indexed framebuffer.
function arena(layers){
 const W=288,H=152,screen=new Uint8Array(W*H);
 let sx=0,sy=0;
 function dot(x,y,c){
   x=Math.round(x)+sx;y=Math.round(y)+sy;
   if(x>=0&&x<W&&y>=0&&y<H)screen[y*W+x]=c;
 }
 function rect(x,y,w,h,c){
   for(let v=0;v<h;v++)for(let u=0;u<w;u++)dot(x+u,y+v,c);
 }
 function line(x,y,u,v,c){
   const n=Math.ceil(Math.max(Math.abs(x-u),Math.abs(y-v)));
   for(let i=0;i<=n;i++)dot(x+(u-x)*i/(n||1),y+(v-y)*i/(n||1),c);
 }
 function disc(x,y,r,c){
   for(let i=-r;i<=r;i++){const q=Math.floor(Math.sqrt(r*r-i*i));rect(x-q,y+i,q*2+1,1,c)}
 }
 // Ruined arcade, moon and stone causeway.
 screen.fill(19);rect(0,58,W,80,23);
 disc(182,40,31,27);disc(182,40,26,32);disc(182,40,22,56);
 for(let i=0;i<42;i++)rect(i*79%W,5+i*29%64,1,1,i%4?38:61);
 for(let i=0;i<21;i++)rect(i*113%W,37+i*23%53,i*5%42+9,1+i%2,i%2?27:32);
 for(let i=0;i<30;i++){
   const x=i*11,y=71+Math.floor(13*Math.sin(i*3.7));
   rect(x,y,10,70,16);for(let j=0;j<5;j++)rect(x+j,y-3*j,10-j*2,3,16);
   rect(x+3,y+5,2,6,i%4?23:54);
 }
 for(const x of [-7,67,220,294]){
   for(let i=-40;i<=40;i++){
     const h=45-Math.floor(Math.sqrt(1600-i*i));
     rect(x+37+i,0,1,h,12);rect(x+37+i,h,1,2,27);
   }
   rect(x-7,0,14,135,11);rect(x-5,0,3,135,19);rect(x+5,0,2,135,27);
   for(const y of [14,20,104,125]){rect(x-10,y,20,5,11);rect(x-10,y,20,1,32)}
   rect(x-2,37,4,27,14);rect(x-3,49,6,7,41);
 }
 rect(0,114,W,21,11);
 for(let x=0;x<W;x+=16)rect(x,116,12,9,16);
 rect(0,113,W,1,32);rect(0,134,W,18,11);
 for(let i=0;i<16;i++){
   const x=i*19;rect(x,134,18,3,32);rect(x,134,15,1,50);
   rect(x,138,18,5,16);rect(x+7,144,18,7,19);
 }
 const bg=screen.slice();
 const ink={k:0,d:11,b:16,s:23,t:32,a:43,m:50,l:56,w:62,o:41,g:54,h:59,r:21,R:34,f:3,y:5};
 const knight=[
 '.....w..............w.....',
 '.....ml............lm.....',
 '.....tal...kkkk...lat.....',
 '......tagkgtmmagkga.......',
 '.....ktagmlaamlmgatk......',
 '.....klomlamttamlogk......',
 '.....kmlmaasttamllak......',
 '.....kltaasttttaaamk......',
 '.....kgohgggoooggogk......',
 '.....kkyyffkkffyykkk......',
 '.....kmkkktookkkktak......',
 '......kltsogotsstak.......',
 '....kkkmasogosssmkkk......',
 '..kgglkkktogottkkmlggk....',
 '.kolmlmkRkgggkRRklmmlgk...',
 'kgmattamkRRRRRRkmattsmgk..',
 'olttsstakrrRRrkattssstlo..',
 'ghgggggokmghgmkooggggghg..',
 'kddmtkkmlatgtalmtkkmtddk..',
 '.ktlakktmatgtaamtkklatk...',
 '.kgogkktamtgtmatkkkgogk...',
 'kmtatk.kltmgmtalk.ktatmk..',
 'kttssk.koggogggok.kssttk..',
 '.kbbk.kRRkgggkRrk..kbbk...',
 '......kRrtogotrrk.........',
 '.....kRrmtogotmrrk........',
 '.....krmtogkgotmrk........',
 '....kgltogkkkgotlgk.......',
 '....kkkkkk...kkkkkk.......'
 ];
 function enemy(s){
   const e=s.e,x=Math.round(e.x),y=134-Math.round(e.y);
   const facing=e.x>=s.x?1:-1,knock=(e.stun?Math.min(1,e.stun/8):0)*s.dir;
   const fallen=!e.hp&&!e.stun;
   rect(x-16,132,32,2,0);
   if(fallen){for(let i=0;i<23;i++)rect(x-13+i,129+i%4,2,3,i%3?23:43);return}
   const lean=e.clock>14&&e.clock<60?(e.clock<42?3:-4)*facing:0;
   const sway=Math.round(knock*6)+lean,bob=e.stun?2:Math.floor(s.tick/28)%2;
   for(const side of [-1,1]){
     const foot=x+side*10;
     rect(foot-4,y-16,8,15,0);rect(foot-3,y-14,5,10,32);
     rect(foot-5,y-3,10,3,11);rect(foot-4,y-4,8,1,54);
     rect(foot-3,y-11,2,5,50);
   }
   for(let j=0;j<39;j++){
     const dx=Math.round(Math.sin((s.tick+j)*.16)*2);
     rect(x+facing*(8+j*.26)+dx,y-46+j,6,1,j%9?21:30);
   }
   knight.forEach((row,j)=>[...row].forEach((k,i)=>{
     if(k==='.')return;
     const col=s.fx&&!s.fx.kind&&s.fx.age<2&&!'kdbs'.includes(k)?6:ink[k];
     rect(x+facing*(i-12)*2+Math.round(sway*(1-j/29)),y-66+j*2+bob,2,2,col);
   }));
 }
 function enemySword(d){
   const {e}=d.s;
   if(!e.armed||!e.hp)return;
   const [[x,h],[u,v]]=d.weapon(),y=134-h;
   const dx=(u-x)/47,dy=(h-v)/47;
   const pt=(a,b)=>[x+dx*a-dy*b,y+dy*a+dx*b];
   const stroke=(a,b,l,r,c)=>line(...pt(a,b),...pt(l,r),c);
   // Segmented steel vambrace and articulated gauntlet.
   const shoulder=[e.x+e.dir*14,134-e.y-35];
   for(let j=0;j<=16;j++){
     const t=j/16,px=Math.round(shoulder[0]*(1-t)+x*t),py=Math.round(shoulder[1]*(1-t)+y*t+5*Math.sin(t*Math.PI));
     disc(px,py,5,11);disc(px,py,4,j%5?32:41);disc(px,py-2,2,50);
   }
   for(let k=-3;k<=3;k++)stroke(4,k,47-Math.abs(k)*3,k,[11,56,62,43,32,23,11][k+3]);
   stroke(35,-3,47,0,62);stroke(35,3,47,0,11);
   stroke(7,0,34,0,19);stroke(8,-1,19,-1,54);
   for(let i=-1;i<=1;i++)stroke(-10,i,5,i,i?18:54);
   for(let i=3;i<7;i++)stroke(i,-9,i,9,[11,59,41,11][i-3]);
   disc(Math.round(x),Math.round(y),4,11);disc(Math.round(x),Math.round(y),3,43);
   stroke(0,-2,0,2,56);
   if(e.clock>=37&&e.clock<=41){
     const n=3+Math.round(4*Math.sin((e.clock-37)*.78));
     line(u-n,134-v,u+n,134-v,4);line(u,134-v-n,u,134-v+n,6);
   }
 }
 return (d,debug=false)=>{
   const {s}=d;
   [sx,sy]=s.shake;
   screen.set(bg);
   for(let y=113;y<H;y++)for(let x=0;x<W;x++)dot(x,y,bg[y*W+x]);
   for(let j=0;j<22;j++)dot((j*71+s.tick*.25)%W,123-(j*31+s.tick*.36)%78,j%4?41:4);
   enemy(s);
   enemySword(d);
   if(s.guard>=0||s.run>=0){
     for(let i=0;i<160*112;i++){
       const c=s.guard>=0?layers[3][s.guard*160*112+i]:layers[2][s.run*160*112+i];
       if(c!==63)dot(s.x+s.dir*(i%160-80),32+Math.floor(i/160),c);
     }
   }else for(const layer of layers.slice(0,2)){
     const start=s.i*192*144;
     for(let i=0;i<192*144;i++){
       const c=layer[start+i];if(c!==63)dot(s.x+s.dir*(d.origin(s.i)+i%192),Math.floor(i/192),c);
     }
   }
   if(s.fx){
     const {p:[x,h],age,j}=s.fx,y=134-h;
     const parry=s.fx.kind==='parry',block=s.fx.kind==='block';
     if(parry&&age<8){
       const radius=6+age*3;
       for(let i=0;i<240;i++){
         const a=i*Math.PI/120;
         if(Math.sin(a*6+age)>.23*age-1)dot(x+radius*Math.cos(a),y+radius*Math.sin(a),age<3?5:3);
       }
       if(age<4)line(x-34,y+2,x+34,y-2,5);
     }
     for(let k=0;k<(parry?36:block?14:22);k++){
       const a=k*2.4+1.1,l=(6+k*7%15)*(parry?1.65:block?.7:j===2?1.35:1),r=l*age*.21;
       const spark=t=>[x+Math.cos(a)*(r+t),y+Math.sin(a)*(r+t)+age*age*.057];
       line(...spark(0),...spark(l*Math.max(0,1-age*.13)),age<3?k%3?4:6:age<8?3:1);
     }
     if(age<3){line(x-15,y+4,x+15,y-4,6);disc(Math.round(x),Math.round(y),3-age,6)}
   }
   if(debug){
     for(const [x,y,r] of d.hurt())for(let i=0;i<100;i++)dot(x+r*Math.cos(i*.063),134-y+r*Math.sin(i*.063),9);
     for(const [x,y,r] of d.playerHurt())for(let i=0;i<100;i++)dot(x+r*Math.cos(i*.063),134-y+r*Math.sin(i*.063),56);
     const [[x,y],[u,v]]=d.guardLine();line(x,134-y,u,134-v,4);
     if(s.e.armed){const [[a,b],[c,h]]=d.weapon();line(a,134-b,c,134-h,9)}
   }
   sx=sy=0;
   return screen;
 };
}
if(typeof module!=='undefined')module.exports={arena};
