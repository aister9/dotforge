"""Illustration -> native indexed grid. One authored 39-colour palette sampled per material, ink-aware 8x8 cell vote."""
from collections import Counter
import numpy as np
from PIL import Image

SRC, CELL, N = "assets/raw/mocha_capybara_1.png", 8, 128
M1 = np.array([[.4122, .2119, .0883], [.5363, .6807, .2817], [.0514, .1074, .63]])
M2 = np.array([[.2105, 1.978, .0259], [.7936, -2.4286, .7828], [-.0041, .4506, -.8087]])


def lab(rgb):
    c = np.asarray(rgb, float) / 255
    c = np.where(c <= .04045, c / 12.92, ((c + .055) / 1.055) ** 2.4)
    return np.cbrt(c @ M1) @ M2


def load():
    a = np.asarray(Image.open(SRC).convert("RGBA")).astype(float)
    return a[..., :3], a[..., 3]


PAL = """270a18 17142e  461e1e 6e2f28 8f4634  a55c33 cb8053 e8a866 fbd383
e0796b f5a98a f9caa4 fde3c8  d9b89a f8e3c0 fffaf0  221f40 33305a 473f72
7a1c22 ab3220 df4a2d f47a4a ffa65e  8a4a1e c06f2c e6962f faac4c
e6820a fabf0e ffe04a  3c4a12 667a1c b3b02a  c9b4c0 e8dfe6  2f8fb0 6fd0dc d4f6f4""".split()
RGB = np.array([[int(c[i:i + 2], 16) for i in (0, 2, 4)] for c in PAL])
WATER = 3                                   # trailing entries reserved for the effect


def index(rgb, al, pal):
    P = lab(pal[:-WATER]); L = lab(rgb); q = np.empty(al.shape, int)
    for y in range(0, len(L), 64): q[y:y + 64] = ((L[y:y + 64, :, None] - P) ** 2).sum(-1).argmin(-1) + 1
    q[al < 128] = 0; return q


def vote(q, hem=None):
    """Mode per cell. Painted ink is kept as a one-cell ridge instead of being out-voted or doubled."""
    cells = q.reshape(N, CELL, N, CELL).transpose(0, 2, 1, 3).reshape(N, N, -1); n = CELL * CELL
    d = np.isin(cells, (1, 2)).mean(-1); p = np.pad(d, 1); u, v, l, r = p[:-2, 1:-1], p[2:, 1:-1], p[1:-1, :-2], p[1:-1, 2:]
    ridge = (d > .55) | (d >= .2) & (((d > u) & (d >= v)) | ((d > l) & (d >= r)))
    g = np.zeros((N, N), int)
    for y in range(N):
        for x in range(N):
            c = Counter(cells[y, x].tolist())
            if c.pop(0, 0) > n / 2: continue
            light = {k: m for k, m in c.items() if k > 2}
            inside = hem and hem[0] <= x < hem[2] and hem[1] <= y < hem[3] and d[y, x] < .5      # fabric print: no ink
            if light and (inside or not ridge[y, x]): g[y, x] = max(light, key=light.get)
            else: g[y, x] = 1 if c[1] >= c[2] else 2
    return g


def show(g, pal, path, k=8, bg=(236, 230, 222), box=None):
    im = np.full((*g.shape, 3), bg, np.uint8); im[g > 0] = pal[g[g > 0] - 1]
    if box: im = im[box[1]:box[3], box[0]:box[2]]
    Image.fromarray(im).resize((im.shape[1] * k, im.shape[0] * k), 0).save(path)
