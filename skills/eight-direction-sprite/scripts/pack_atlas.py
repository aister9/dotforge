"""python pack_atlas.py <project> <motions> <out>   <motions>/<view>/{idle,walk[,run,attack]}_sheet.png for all eight views -> atlas.png + atlas.json
Rows: idle s,sw,w,nw,n,ne,e,se, then walk, and run and attack where they exist, in the same order. One column per frame, blank cells after the last."""
import argparse, json
from pathlib import Path
import numpy as np
from PIL import Image

ap = argparse.ArgumentParser(); ap.add_argument('project'); ap.add_argument('motions'); ap.add_argument('out'); ap.add_argument('--idle-ms', type=int, default=80); ap.add_argument('--walk-ms', type=int, default=70); ap.add_argument('--stride', type=float, default=13., help='Gait stride used by the motion scripts'); ap.add_argument('--shadow', type=int, default=30, help='half width of the demo shadow; about the width of the hem or stance')
o = ap.parse_args(); J = json.loads((Path(o.project)/'directions.json').read_text()); W, H = J['cell_size']; D = [d['name'] for d in J['directions']]; rows = []; pal = None; O = Path(o.out); O.mkdir(parents=True, exist_ok=True)
M = Path(o.motions); info = {}; acts = ['idle', 'walk']+[a for a in ('run', 'attack') if (M/D[0]/f'{a}_sheet.png').exists()]
for a in acts:                                       # <action>.json holds frame count and times; older idle and walk folders have none
    p = M/D[0]/f'{a}.json'; info[a] = json.loads(p.read_text()) if p.exists() else dict(frames=12, ms=getattr(o, a+'_ms')); n = info[a]['frames']
    for d in D:
        i = Image.open(M/d/f'{a}_sheet.png'); p = i.getpalette(); pal = pal or p; assert p == pal, f'{d} {a}: palette differs, rebuild it from the same sheet'; q = np.array(i); assert q.shape == (-(-n//4)*H, 4*W), f'{d} {a}: expected {n} frames'
        rows.append([q[f//4*H:f//4*H+H, f % 4*W:f % 4*W+W] for f in range(n)])
ti = J['transparent_index']; C = max(map(len, rows)); blank = np.full((H, W), ti, np.uint8); im = Image.fromarray(np.vstack([np.hstack(r+[blank]*(C-len(r))) for r in rows])); im.putpalette(pal); im.save(O/'atlas.png', transparency=ti, bits=8)
extra = dict(run_px=info['run']['cycle_px']) if 'run' in info else {}
(O/'atlas.json').write_text(json.dumps(dict(cell=[W, H], pivot=J['pivot'], columns=C, directions=D, rows={a: 8*k for k, a in enumerate(acts)}, frames={a: info[a]['frames'] for a in acts}, frame_ms={a: info[a]['ms'] for a in acts}, stride_px=o.stride*4, **extra, shadow=o.shadow, transparent_index=ti), indent=1)); print(im.size, *acts)
