const fs=require('node:fs');
const out=__dirname+'/../output/';
const cross=require(out+'mv_cross/timing.json').frames.slice(0,18);
const turn=require(out+'mv_cross/actor.json').turn;
const spin=require(out+'mv_blade/motion.json').spin;
const clips=[cross.map((f,i)=>[f.ticks,...turn[i]]),spin.map(f=>[1,...f.turn])];
const images=['mv_cross/actor','mv_cross/arc','mv_cross/spark','mv_turn/spin_body','mv_turn/spin_light','mv_turn/torso'];
const src=images.map(p=>'data:image/png;base64,'+fs.readFileSync(out+p+'.png').toString('base64'));
fs.writeFileSync(out+'mv_turn/index.html',fs.readFileSync(__dirname+'/mv_turn.html','utf8')
 .replace('/*clips*/',JSON.stringify(clips)).replace('/*images*/',JSON.stringify(src)));
