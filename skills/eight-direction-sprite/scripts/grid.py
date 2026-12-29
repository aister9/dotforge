"""python grid.py <project> <view> <out.png> [--mirror] [--zoom 12]   enlarged source art with cell coordinates, for reading polygons."""
import json, sys
from pathlib import Path
from PIL import Image, ImageDraw, ImageOps

O, view, out = Path(sys.argv[1]), sys.argv[2], sys.argv[3]; Z = int(sys.argv[sys.argv.index('--zoom')+1]) if '--zoom' in sys.argv else 12
W, H = json.loads((O/'directions.json').read_text())['cell_size']; a = Image.open(O/'source'/f'{view}.png').convert('RGBA'); a = ImageOps.mirror(a) if '--mirror' in sys.argv else a
x0, y0, x1, y1 = a.getbbox(); k = a.width//W; x0, y0, x1, y1 = max(x0//k-3, 0), max(y0//k-3, 0), min(x1//k+4, W), min(y1//k+4, H)
v = Image.new('RGBA', a.size, (58, 62, 74, 255)); v.alpha_composite(a); v = v.crop((x0*k, y0*k, x1*k, y1*k)).resize(((x1-x0)*Z, (y1-y0)*Z), 0).convert('RGB'); d = ImageDraw.Draw(v)
for x in range((x0+9)//10*10, x1, 10): d.line([((x-x0)*Z, 0), ((x-x0)*Z, v.height)], fill=(80, 200, 220)); d.text(((x-x0)*Z+2, 0), str(x), fill='white')
for y in range((y0+9)//10*10, y1, 10): d.line([(0, (y-y0)*Z), (v.width, (y-y0)*Z)], fill=(80, 200, 220)); d.text((1, (y-y0)*Z+1), str(y), fill='white')
v.save(out); print(v.size)
