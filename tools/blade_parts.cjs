// Local masks are inclusive scanlines on the original 123 × 168 indexed art.
// Keep the fur on the chest. Reconstruct the edge hidden by the bodice.
module.exports=function parts(raw){
 const cut=(x,y,rows,ox,oy)=>{
   const pixels=rows.map(([a,b],j)=>Array.from({length:Math.max(...rows.map(r=>r[1]))-x+1},
      (_,i)=>x+i>=a&&x+i<=b?raw[(y+j)*123+x+i]:63));
   return {pixels,ox,oy};
 };
 const sleeve=cut(73,39,[
 [76,81],[75,82],[75,83],[75,83],[75,83],[76,83],[77,83],[78,84],
 [78,85],[79,86],[79,86],[79,87],[79,85],[79,85],[79,86],[79,88],
 [78,89],[78,90],[78,90],[78,90],[78,90],[78,90],[79,90],[79,90],
 [79,90],[80,90],[81,90],[84,90]],4,4);
 // Continuation of the folded velvet and diagonal antique-gold binding.
 const repair=[
 '...','...','...','...','...','s','sr','ssr','ssrg','ssrg','srrg','srrg','srrg','srr',
 'ssr','ssr','ss','ss','ss','ss','ss','ss','s','s','s','s'];
 repair.forEach((line,j)=>[...line].forEach((k,i)=>{
   if(k!=='.')sleeve.pixels[j][i+[0,0,0,0,0,2,2,2,2,2,3,3,3,3,3,3,4,4,4,4,4,4,5,5,6,7][j]]={s:14,r:25,g:41}[k];
 }));
 const cuff=cut(83,52,[
 [103,104],[96,105],[90,105],[86,105],[85,105],[84,105],[83,104],[83,103],
 [83,103],[83,103],[83,103],[83,102],[83,102],[83,102],[84,101],[86,101],[92,100],[94,97]],5,8);
 const ink={k:13,b:18,d:22,r:25,R:40,v:14,m:36,o:41,g:54,G:59,h:61,w:6,
   a:32,t:43,s:50,l:56,i:62,j:9,f:47,p:57,n:55,c:60,e:51,u:58,q:46};
 function sprite(rows,ox,oy){
   return {ox,oy,pixels:rows.map(line=>Array.from(line,k=>{
     if(k==='.')return 63;
     if(!(k in ink))throw Error(k);return ink[k];
   }))};
 }
 // Gloved cuff opening, skin, knuckles and curled fingers wrapping the hilt.
 const hand=sprite([
 '....bqqbb....',
 '...bnuccnb...',
 '..bucihhhub..',
 '.bnchhipunqb.',
 'bqchhipqccnb.',
 'bnchcpehhunb.',
 'buhunqpuuqqb.',
 'bnccupqccunb.',
 '.bnuupquunqb.',
 '..bqnnpeqqb..',
 '...bqqepnb...',
 '.....bbbb....'],6,5);
 // Local +Y is towards the pommel. Inlays and quillons stay rigid as reach changes.
 const guard=sprite([
 '..............bb..............',
 '.............bggb.............',
 '............boGhob............',
 '............ogGggo............',
 '...........bohgggob...........',
 '..........boGgrrggob..........',
 '.........bgohRjfvrogb.........',
 '...bb..bogGgrjRfvvgGgob..bb...',
 '..bGgggGhggorRffvrgghGggggGb..',
 '.bGhoggooombgrrvvgbmoooggohGb.',
 '.ogoobbbbbboggvrgobbbbbbboogo.',
 'bgob.......boGGGob.......bogb.',
 'bgob........bggob........bogb.',
 '.ob..........bb..........bo...',
 '..b......................b....'],14,9);
 const handle=sprite([
 '..boGob..','..bggob..','..bdrvb..','..brRdb..','..boovb..','..bgrvb..',
 '..brrdb..','..brvob..','..bvgob..','..borvb..','..brrdb..','..brvob..',
 '..bvgob..','..borvb..','..brrdb..','..bggob..','.boGGgob.','boGrrrgob',
 'bghRjfvgb','borffvrob','.bogvgob.','..bogob..','...bob...','....b....'],4,10);
 // Tip to ricasso. Each row describes the bevel, fuller, reflection and dark edge.
 const rows=[];
 for(const [count,row] of [
 [1,'......i......'],[3,'.....awi.....'],[3,'.....lwa.....'],[4,'....alwta....'],
 [4,'....tiisa....'],[4,'...aliilsa...'],[4,'...aiwltla...'],[5,'..atiwltlsa..'],
 [5,'..aliwstlsa..'],[4,'..aiiltatsa..'],[5,'..awlltatsa..'],[3,'..ailstatsa..'],
 [4,'..aliltatla..'],[4,'..aliwstila..'],[3,'..atiwltilta.'],[4,'.atlilstatla.'],
 [4,'.alilistatla.'],[3,'.aililsaatla.'],[2,'.awllagastla.'],[2,'.aillogostla.'],
 [2,'.ailtogoatla.'],[2,'baligohogtlab'],[2,'baigogrroglaa'],[2,'.boggorrggob.'],
 [2,'..bogorrogb..'],[2,'...bogggob...']])for(let j=0;j<count;j++)rows.push(row);
 const blade=sprite(rows,6,rows.length-1);
 // Cross sections at increasing wrist roll. Keep the same tip and guard pivots.
 function profile(sections,quillons){
   const lines=sections.flatMap(([count,row])=>Array(count).fill(row));
   if(lines.length!==rows.length)throw Error('blade length');
   return {blade:sprite(lines,(lines[0].length-1)/2,blade.oy),
           guard:sprite(quillons,(quillons[0].length-1)/2,9)};
 }
 const oblique=profile([
   [4,'.....i.....'],[6,'....awa....'],[9,'...ailsa...'],[12,'..aiwtsa...'],
   [9,'..awltsta..'],[14,'..ailtsta..'],[9,'..altasta..'],[5,'.ailtastla.'],
   [5,'.awlogosta.'],[4,'.aighogra..'],[rows.length-77,'.boggorgob.']
 ],[
   '...........b...........','..........ogo..........','.........boGgb.........',
   '.........ogGgo.........','........bgGggob........','........oGgrrob........',
   '.......bGgjfvrob.......','..bb.boghjRfvrgob..bb..','bghGGhgogRrvvggggggGgob',
   'bGgoogmobgrvvgboooogGgb','ogbbb...boggob....bbogg','gb.......oGgb........ob',
   'ob........ob.........ob','b.....................b'
 ]);
 const slim=profile([
   [5,'...i...'],[9,'..awa..'],[16,'..ila..'],[10,'.awtsa.'],
   [12,'.ailta.'],[9,'.alsta.'],[7,'aiiltla'],[6,'ailogta'],[rows.length-74,'bogGrob']
 ],[
   '.......b.......','......bgb......','......oGo......','.....boGob.....',
   '.....bgGgb.....','.....ogrog.....','....bghfro.....','...bgGrvrob....',
   '.bgGhogrvogggb.','bgGoobggvoboggb','ogbb.boggo.bbgo','gb....bgo....ob',
   'ob.....b......b','b..............'
 ]);
 const narrow=profile([
   [8,'..i..'],[13,'..w..'],[13,'.iwa.'],[16,'.wla.'],[14,'.ila.'],
   [7,'.lsa.'],[5,'aiota'],[rows.length-76,'bogob']
 ],[
   '....b....','...bgb...','...oGo...','...oGo...','..bgGob..','..bgGob..',
   '..ogrob..','.bGgrogb.','bgGogvggb','oGgbogogo','ggbogobog','ob.bgb.bo','b...b...b'
 ]);
 const edge=profile([
   [11,'.i.'],[21,'.w.'],[14,'.ia'],[15,'.wa'],[10,'.la'],[5,'ait'],[rows.length-76,'ogo']
 ],[
   '...b...','..bgb..','..oGo..','..oGo..','..oGo..','..oGo..','..ogo..',
   '.bgGob.','.oGggb.','boGggob','bogggob','.bogob.','..bbb..'
 ]);
 function reverse(part){
   return {...part,ox:part.pixels[0].length-1-part.ox,pixels:part.pixels.map(row=>row.slice().reverse())};
 }
 const faces=[{blade,guard},oblique,slim,narrow,edge];
 for(const p of faces.slice(0,4).reverse())faces.push({blade:reverse(p.blade),guard:reverse(p.guard)});
 // Grip stays at (6,5). The thumb crosses the fingers and disappears behind
 // the pommel as the back of the hand turns towards the camera.
 const fists=[hand,...[
  ['....bqqbb....','...bnccunb...','..bucihhub...','.bnhhippnqb..','bquhpqccunqb.',
   'bncpuehhunqb.','bucnqpcnuqb..','bnupccunqqb..','.bnnpeunqb...','..bqpuunqb...','...bqqnqb....','.....bbb.....'],
  ['....bqqb.....','...bnucnb....','..buciihub...','..buhhppuqb..','.bncpqccuqb..',
   '.bupuehnnqb..','.bnqccunqqb..','.bpeuunqnb...','..bucuqnnb...','..bnnqnnqb...','...bqqqqb....','....bbbb.....'],
  ['.....bbb.....','....bucnb....','...buhihub...','..bnchpunb...','..bupecunqb..',
   '..bqchunqqb..','..bpccnqnb...','..buuqnunb...','..bnqncunb...','...bnunqqb...','...bqnqqb....','....bbbb.....'],
  ['.....bbb.....','....buchb....','...bnhihub...','...bcupunb...','..bnpchunb...',
   '..bucuqnnb...','..bupncunb...','..bpucuunb...','..bnchcunb...','...buuunqb...','...bqnqqb....','....bbbb.....'],
  ['.....bbb.....','....bcchb....','...bnhihub...','...bcuuunb...','..bpchcunb...',
   '..bccuqnub...','..bupncunqb..','..bucchcunb..','..bnchcuunb..','...buuunnb...','...bqnqqb....','....bbbb.....'],
  ['.....bbb.....','....bcihb....','...bchihub...','..bnucchub...','..bpcuhcunb..',
   '..buhcuunqb..','..bucchcuunb.','.bnuuuhccunb.','.bnucchcuunb.','..bnuuuunnb..','...bnnqqqb...','....bbbbb....'],
  ['.....bbbb....','...bnchihb...','..buuhihcub..','..bnhccuucb..','.bnuchhccunb.',
   '.bcucchucuqb.','bnuuhhcccuunb','bnuuchhccuunb','.bnuucccuunqb','..bnnuuunnqb.','...bqnqqqqb..','....bbbbbb...'],
  ['....bbbbb....','...buhihcb...','..bnchuchhb..','.bnuucuhcunb.','bnuccchccuunb',
   'buhcuchcuuunb','bucuhhccuuunb','bnuuchccuunqb','.bnuuccuunqqb','..bnnuunnqqb.','...bqqqqqbb..','....bbbbb....']
 ].map(rows=>sprite(rows,6,5))];
 const binding=[
  ['...bbbbb...','..bgGhGgb..','.boGgrrgob.','boggrRvrgob','boggrvrggob','.boggGggob.','..bogggob..','...bbbbb...'],
  ['...bbbbb...','..bgGhggb..','.boGgrvgob.','.oggrRvgob.','.bogrvggob.','.bogGggob..','..boggob...','...bbbb....'],
  ['....bbb....','...bGggb...','..bGgrvob..','..oghrogbo.','..oggrgob..','..bogGgob..','...bggob...','....bbb....'],
  ['....bbb....','...bGgob...','...ogvgb...','..bGgrgob..','..bGgggob..','...oggob...','...bggob...','....bbb....'],
  ['....bbb....','...bGgob...','...ohggb...','...oGgob...','...ogggb...','...oggob...','...bggob...','....bbb....']
 ].map(rows=>sprite(rows,9,4));
 faces.forEach((f,i)=>{
   f.hand=fists[i];
   const trim=binding[Math.min(i,8-i)];
   f.wrist=i<5?trim:{...trim,pixels:trim.pixels.map(r=>r.slice().reverse())};
 });
 return {sleeve,cuff,handle,faces};
};
