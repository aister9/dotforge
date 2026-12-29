"""Widen thin drawn lines by one source pixel, so they survive the reduction to pixels as dark lines.

python thicken.py <project> [--keep y0,y1]

Run exactly once after build_sheet.py and before `dotforge cycle`; a second run widens again. --keep names rows below the top of the head,
in cell pixels (eyes and mouth), where only the silhouette is widened."""
import argparse, json
from pathlib import Path
import cv2, numpy as np

ap = argparse.ArgumentParser(); ap.add_argument('project'); ap.add_argument('--keep', default='0,0'); o = ap.parse_args()
cell = json.loads((Path(o.project)/'cell.json').read_text())['cell_size']; y0, y1 = map(float, o.keep.split(','))
for f in sorted((Path(o.project)/'source').glob('*.png')):
    a = cv2.imread(str(f), -1); al = a[..., 3] > 0; bgr = a[..., :3].copy(); L = bgr.astype(float) @ [.114, .587, .299]; z = a.shape[1]//cell[0]
    mean = cv2.blur(np.where(al, L, 0).astype(np.float32), (11, 11))/np.maximum(cv2.blur(al.astype(np.float32), (11, 11)), .01)
    line = al & (L < 120) & (L < mean-22)                                        # thin and darker than its surroundings
    top = np.where(al.any(1))[0][0]; keep = np.zeros_like(al); keep[top+round(y0*z):top+round(y1*z)] = True
    rim = al & (cv2.erode(al.astype(np.uint8), np.ones((9, 9))) == 0); line &= ~(keep & ~rim)
    grow = (cv2.dilate(line.astype(np.uint8), cv2.getStructuringElement(cv2.MORPH_CROSS, (3, 3))) > 0) & al & ~line
    S = np.stack([np.roll(np.where(line[..., None], bgr, 255).astype(int), s, (0, 1)) for s in ((0, 1), (0, -1), (1, 0), (-1, 0))])
    pick = np.take_along_axis(S, S.sum(-1).argmin(0)[None, ..., None], 0)[0]; bgr[grow] = (.8*pick+.2*bgr)[grow]; a[..., :3] = bgr; cv2.imwrite(str(f), a)
    print(f.stem, 'widened', int(grow.sum()))
