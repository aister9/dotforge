const fs=require('node:fs');
const path=require('node:path');
const root=path.resolve(__dirname,'..');
const out=path.join(root,'output/mv_platform');
const read=name=>fs.readFileSync(path.join(__dirname,name),'utf8');
const asset=name=>path.join(root,'output/mv_jump',name);
fs.mkdirSync(out,{recursive:true});
for(const name of ['sheet.png','actor.json'])fs.copyFileSync(asset(name),path.join(out,name));
const page=read('mv_platform.html').replace('__MODEL__',()=>read('mv_control.js'))
 .replace('__JUMP__',()=>read('mv_jump.js')).replace('__PLATFORM__',()=>read('mv_platform.js'))
 .replace('__ACTOR__',()=>fs.readFileSync(asset('actor.json'),'utf8'));
fs.writeFileSync(path.join(out,'index.html'),page);
