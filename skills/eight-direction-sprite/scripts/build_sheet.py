"""Key a 4x2 magenta sheet of eight drawn views and lay them out for `dotforge cycle`.

python build_sheet.py <sheet.png> <project> [--axis x0,...,x7] [--cell 144x128] [--zoom 3] [--colors 64] [--name NAME]

View order: s sw w nw / n ne e se. --axis gives the body axis (spine) of each view in sheet pixels; without it the centre of the
head is used, which is wrong for a leaning head or a helmet crest, so look at the printed values and the result.
"""
import argparse, json
from pathlib import Path
import cv2, numpy as np

D = ['s', 'sw', 'w', 'nw', 'n', 'ne', 'e', 'se']
ap = argparse.ArgumentParser(); ap.add_argument('sheet'); ap.add_argument('project'); ap.add_argument('--axis'); ap.add_argument('--cell', default='144x128')
ap.add_argument('--zoom', type=int, default=3); ap.add_argument('--colors', type=int, default=64); ap.add_argument('--name'); ap.add_argument('--margin', type=int, default=4, help='rows left free under the sole')
o = ap.parse_args(); cw, ch = map(int, o.cell.split('x')); CW, CH = cw*o.zoom, ch*o.zoom; SOLE = (ch-o.margin)*o.zoom; O = Path(o.project); (O/'source').mkdir(parents=True, exist_ok=True)
im = cv2.imread(o.sheet).astype(np.float32); H, W = im.shape[:2]; b, g, r = im[..., 0], im[..., 1], im[..., 2]
m = (~((np.minimum(r, b)-g >= 52) & (b >= 102))).astype(np.uint8)
rim = (m > 0) & (cv2.erode(m, np.ones((7, 7))) == 0); k = np.where(rim, np.clip(np.minimum(r, b)-g-4, 0, 200)/255, 0)      # key colour mixed into rim pixels
for c, key in ((0, 255.), (1, 0.), (2, 255.)): im[..., c] = ((im[..., c]-k*key)/(1-k)).clip(0, 255)
n, lab, st, _ = cv2.connectedComponentsWithStats(m, connectivity=8); big = []
for i in range(8):                                   # the figure of a cell is its biggest component, by centre
    x0, y0 = W//4*(i % 4), H//2*(i//4); cx, cy = st[:, 0]+st[:, 2]//2, st[:, 1]+st[:, 3]//2
    big.append(max(range(1, n), key=lambda j: st[j, 4] if x0 <= cx[j] < x0+W//4 and y0 <= cy[j] < y0+H//2 else 0))
assert len(set(big)) == 8, 'figures overlap or are missing: regenerate the sheet with wider margins'
if o.axis: AX = list(map(int, o.axis.split(',')))
else:
    AX = []
    for j in big: y, h = st[j, 1], st[j, 3]; AX.append(int(np.median(np.where(lab[y+h//14:y+h//8] == j)[1])))
print('axis', ','.join(map(str, AX))); assert len(AX) == 8
for i, (ax, j) in enumerate(zip(AX, big)):
    x, y, w, h, _ = st[j]; keep = lab == j
    for q in range(1, n):                            # nearby loose scraps such as a sword tip
        if q not in big and st[q, 4] >= 12 and x-6 <= st[q, 0] and st[q, 0]+st[q, 2] <= x+w+6 and y-6 <= st[q, 1] and st[q, 1]+st[q, 3] <= y+h+6: keep |= lab == q
    sole = np.where(keep[:, max(ax-h//6, 0):ax+h//6].any(1))[0][-1]; src = np.dstack([im, keep*255.]).astype(np.float32); src[~keep] = 0
    q = cv2.warpAffine(src, np.float32([[1, 0, CW//2-ax], [0, 1, SOLE-sole]]), (CW, CH), flags=cv2.INTER_NEAREST).clip(0, 255).astype(np.uint8); t = q[..., 3] > 0; ys, xs = np.where(t)
    print(f'{D[i]:3} height {sole-y+1} left {xs.min()} right {CW-1-xs.max()} top {ys.min()} bottom {CH-1-ys.max()}'); assert t.sum() == keep.sum(), f'{D[i]} does not fit the cell: use a smaller sheet, a larger --cell, or another --axis'
    cv2.imwrite(str(O/'source'/f'{D[i]}.png'), q)
ch_ = [dict(name=d, source=f'source/{d}.png', chroma_key=dict(enabled=False), trim=False, target_width=cw, target_height=ch, anchor_x=cw//2+cw*(i % 4), anchor_y=ch*(i//4+1), dither_matrix='none', dither_strength=0, preserve_dark_lines=True) for i, d in enumerate(D)]
(O/'dirs.cycle.json').write_text(json.dumps(dict(name=o.name or O.name, width=cw*4, height=ch*2, max_colors=o.colors, reserve_transparent=True, characters=ch_), indent=1))
(O/'cell.json').write_text(json.dumps(dict(cell_size=[cw, ch], margin=o.margin)))
