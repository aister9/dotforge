"""python pack_atlas.py <project> <motions> <out>   <motions>/<view>/{idle,walk}_sheet.png for all eight views -> atlas.png + atlas.json
Rows: idle s,sw,w,nw,n,ne,e,se, then walk in the same order. One column per frame."""
import argparse, json
from pathlib import Path
import numpy as np
from PIL import Image

ap = argparse.ArgumentParser(); ap.add_argument('project'); ap.add_argument('motions'); ap.add_argument('out'); ap.add_argument('--idle-ms', type=int, default=80); ap.add_argument('--walk-ms', type=int, default=70); ap.add_argument('--stride', type=float, default=13., help='Gait stride used by the motion scripts'); ap.add_argument('--shadow', type=int, default=30, help='half width of the demo shadow; about the width of the hem or stance')
o = ap.parse_args(); J = json.loads((Path(o.project)/'directions.json').read_text()); W, H = J['cell_size']; D = [d['name'] for d in J['directions']]; rows = []; pal = None; O = Path(o.out); O.mkdir(parents=True, exist_ok=True)
for a in ('idle', 'walk'):
    for d in D:
        i = Image.open(Path(o.motions)/d/f'{a}_sheet.png'); p = i.getpalette(); pal = pal or p; assert p == pal, f'{d} {a}: palette differs, rebuild it from the same sheet'; q = np.array(i); n = i.width//W*(i.height//H)
        rows.append(np.hstack([q[f//4*H:f//4*H+H, f % 4*W:f % 4*W+W] for f in range(n)]))
ti = J['transparent_index']; im = Image.fromarray(np.vstack(rows)); im.putpalette(pal); im.save(O/'atlas.png', transparency=ti, bits=8)
(O/'atlas.json').write_text(json.dumps(dict(cell=[W, H], pivot=J['pivot'], columns=n, directions=D, rows=dict(idle=0, walk=8), frame_ms=dict(idle=o.idle_ms, walk=o.walk_ms), stride_px=o.stride*4, shadow=o.shadow, transparent_index=ti), indent=1)); print(im.size)
