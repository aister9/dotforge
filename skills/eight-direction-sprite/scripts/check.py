"""python check.py <motions> --dotforge <binary> [--colors 64]   validate every sheet and GIF, and check what the validator does not."""
import argparse, json, os, re, subprocess, sys
from concurrent.futures import ThreadPoolExecutor
from pathlib import Path
import numpy as np
from PIL import Image

ap = argparse.ArgumentParser(); ap.add_argument('motions'); ap.add_argument('--dotforge', required=True); ap.add_argument('--colors', default='64'); o = ap.parse_args(); M = Path(o.motions); bad = 0
jobs = [(d, f) for d in ('s', 'sw', 'w', 'nw', 'n', 'ne', 'e', 'se') if (M/d).is_dir() for a in ('idle', 'walk', 'run', 'attack') if a in ('idle', 'walk') or any(M.glob(f'*/{a}_sheet.png')) for f in (f'{a}_sheet.png', f'{a}_1x.gif', f'{a}_4x.gif')]
def run(j):
    p = M/j[0]/j[1]; r = subprocess.run([o.dotforge, 'validate' if p.suffix == '.png' else 'validate-gif', str(p), '--max-colors', o.colors], capture_output=True, text=True, encoding='utf-8', errors='replace'); return j, r.returncode, r.stdout+r.stderr
with ThreadPoolExecutor(max(1, min(6, (os.cpu_count() or 2)//2))) as ex: R = list(ex.map(run, jobs))
for (d, f), code, t in R:
    ok = code == 0 and re.search(r'Result\s*:\s*PASS', t); bad += not ok; g = lambda p: (re.search(p, t) or [None, '-'])[1]
    delta, seam, col = g(r'Max Frame Delta\s*:\s*(\S+)'), g(r'ratio (\S+?)\)'), g(r'Unique Colors\s*:\s*(\d+)')
    print('PASS' if ok else 'FAIL', f'{d:2} {f:16}', f'max delta {delta} seam {seam}' if f.endswith('gif') else f'colours {col}', *re.findall(r'\[WARN\][^\n]*', t))
pals = {d: tuple(Image.open(M/d/'walk_sheet.png').getpalette()) for d, f in jobs if f == 'walk_sheet.png'}
if len(set(pals.values())) > 1: bad += 1; print('FAIL palettes differ between views')
for d, f in jobs:                                    # four frames to a row
    if f.endswith('.png'):
        i = Image.open(M/d/f); t = i.info['transparency']; p = M/d/f.replace('_sheet.png', '.json'); n = -(-(json.loads(p.read_text())['frames'] if p.exists() else 12)//4); a = np.array(i) != (t if isinstance(t, int) else t.index(0)); h, w = a.shape[0]//n, a.shape[1]//4; c = a.reshape(n, h, 4, w)
        if c[:, [0, -1]].any() or c[..., [0, -1]].any(): bad += 1; print('FAIL', d, f, 'touches the cell edge')
if len(pals) < 8: print('note: only', len(pals), 'of 8 views present')
print('problems:', bad); sys.exit(bad > 0)
