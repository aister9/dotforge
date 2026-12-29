"""python compare.py <project> <view> <motion_dir> <out.png> [frames]   still view first, then walk frames, at the same scale."""
import json, sys
from pathlib import Path
from PIL import Image

O, view, M, out = Path(sys.argv[1]), sys.argv[2], Path(sys.argv[3]), sys.argv[4]; J = json.loads((O/'directions.json').read_text()); W, H = J['cell_size']
fr = [int(v) for v in sys.argv[5].split(',')] if len(sys.argv) > 5 else [0, 1, 3, 5, 6, 8, 10]; i = [d['name'] for d in J['directions']].index(view); s = Image.open(O/'sheet.png').convert('RGBA'); w = Image.open(M/'walk_sheet.png').convert('RGBA')
C = [s.crop((i % 4*W, i//4*H, i % 4*W+W, i//4*H+H))]+[w.crop((f % 4*W, f//4*H, f % 4*W+W, f//4*H+H)) for f in fr]; B = [c.getbbox() for c in C]
bx = (max(min(b[0] for b in B)-3, 0), max(min(b[1] for b in B)-3, 0), min(max(b[2] for b in B)+3, W), min(max(b[3] for b in B)+3, H)); cw, ch = bx[2]-bx[0], bx[3]-bx[1]; rows = -(-len(C)//4)
o = Image.new('RGBA', (cw*4, ch*rows), (58, 62, 74, 255))
for j, c in enumerate(C): o.alpha_composite(c.crop(bx), (j % 4*cw, j//4*ch))
k = max(1, 2000//o.width); o.resize((o.width*k, o.height*k), 0).convert('RGB').save(out)
