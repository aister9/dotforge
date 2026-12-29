"""python finish_sheet.py <project>   after: dotforge cycle <project>/dirs.cycle.json --out-dir <project>/cycle [--lock-palette]
Writes sheet.png, directions.json, a turntable GIF and an enlarged view."""
import json, shutil, sys
from pathlib import Path
import numpy as np
from PIL import Image
from dir8 import BACKDROP, save_gif

O = Path(sys.argv[1]); D = ['s', 'sw', 'w', 'nw', 'n', 'ne', 'e', 'se']; c = json.loads((O/'cell.json').read_text()); W, H = c['cell_size']
shutil.copy(O/'cycle/composite_1x.png', O/'sheet.png'); im = Image.open(O/'sheet.png'); a = np.array(im); ti = im.info['transparency']; ti = ti if isinstance(ti, int) else ti.index(0)
assert a.max() <= ti, 'the transparent index must be the last palette entry'
F = [a[i//4*H:i//4*H+H, i % 4*W:i % 4*W+W] for i in range(8)]
print('lowest row', {d: int(np.where((f != ti).any(1))[0][-1]) for d, f in zip(D, F)}, 'touches edge', [d for d, f in zip(D, F) if (f[0] != ti).any() or (f[-1] != ti).any() or (f[:, 0] != ti).any() or (f[:, -1] != ti).any()])
(O/'directions.json').write_text(json.dumps(dict(sheet='sheet.png', cell_size=[W, H], columns=4, pivot=[W//2, H-c['margin']], transparent_index=ti, directions=[dict(name=d, frame=i, screen_angle_deg=(90+45*i) % 360) for i, d in enumerate(D)]), indent=1))
pal = np.array(im.getpalette()[:(ti+1)*3]).reshape(-1, 3); pal[ti] = BACKDROP
save_gif(F, pal, ti, O/'turn_1x.gif', 1, 180); save_gif(F, pal, ti, O/'turn_3x.gif', 3, 180)
Image.fromarray(pal[a].astype(np.uint8)).resize((im.width*3, im.height*3), 0).save(O/'sheet_3x.png')
