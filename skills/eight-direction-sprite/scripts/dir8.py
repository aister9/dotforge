"""Shared toolkit for eight-direction sprites animated from drawn art.

A project folder holds what build_sheet.py / finish_sheet.py wrote:
  sheet.png         indexed sheet of still views, transparent index = last palette entry
  directions.json   cell_size, columns, pivot, directions
  source/<d>.png    RGBA art, an exact integer multiple of the cell

A motion script opens one view, cuts it into regions, and defines render(frame, walk).
Pixel masks use integer cell pixels; art polygons use continuous cell units (pixel i covers i..i+1).
"""
import json
from pathlib import Path

import cv2
import numpy as np
from PIL import Image, GifImagePlugin
from scipy.ndimage import distance_transform_edt as edt, gaussian_filter as blur, label, map_coordinates as mc

E8 = np.ones((3, 3))
BACKDROP = (58, 62, 74)
_M1 = np.array([[.4122, .2119, .0883], [.5363, .6807, .2817], [.0514, .1074, .6300]])
_M2 = np.array([[.2105, 1.978, .0259], [.7936, -2.4286, .7828], [-.0041, .4506, -.8087]])


def oklab(rgb):
    """0..1 sRGB to Oklab."""
    c = np.where(rgb <= .04045, rgb/12.92, ((np.clip(rgb, 0, None)+.055)/1.055)**2.4)
    return np.cbrt(c @ _M1) @ _M2


def turn(v, a):
    return np.array([v[0]*np.cos(a)-v[1]*np.sin(a), v[0]*np.sin(a)+v[1]*np.cos(a)])


def centre(v):
    """Pixel index to continuous cell units."""
    return np.array(v, float)+.5


# ---------------------------------------------------------------- gait, shared by every direction
class Gait:
    """One walk cycle in the side view. Her left leg uses phase p, the right leg p + .5, in all eight views."""

    def __init__(self, frames=12, stride=13., lift=7., hip=(74., 64.), ankle=(75., 115.), thigh=26., shin=25.1, bob=(1, 2, 1, 0, 0, 0)):
        self.N, self.STR, self.LIFT, self.thigh, self.shin = frames, stride, lift, thigh, shin
        self.HIP, self.ANK = np.array(hip), np.array(ankle)
        assert frames % len(bob) == 0, 'bob must repeat once per step'
        self.BOB = np.array(list(bob)*(frames//len(bob)))

    def foot(self, p):
        """(travel, lift, pitch): contact with raised toe, flat, heel-off, then a fast high swing. Negative travel is forward."""
        p %= 1
        if p < .5:
            q = p/.5
            return -self.STR+2*self.STR*q, 0., (-.30 if q < .1 else 0.) + (.38*(q-.72)/.28 if q > .72 else 0.)
        t = (p-.5)*2
        e = t*t*(3-2*t)
        return self.STR*(1-2*e), -self.LIFT*np.sin(np.pi*t)**.9, .85*np.sin(np.pi*min(t*1.35+.18, 1)) - .30*max(0, (t-.72)/.28)

    def knee(self, h, a):
        """Two-bone solve; the knee always bends forward (-x)."""
        t, s = self.thigh, self.shin
        d = a-h
        n = max(np.hypot(*d), .001)
        q = np.clip((n*n+t*t-s*s)/(2*n), 0, t)
        e = max(t*t-q*q, 0)**.5
        return min((h+(d*q+z*np.array([-d[1], d[0]])*e)/n for z in (1, -1)), key=lambda r: r[0])


# ---------------------------------------------------------------- limbs posed in the drawn art, reduced to pixels once
def bone(a0, b0, a, b, wide=1., tmin=None):
    """Inverse map putting source axis a0->b0 onto a->b. tmin repeats the first drawn cross-section toward a."""
    a0, b0, a, b = [np.array(v, float) for v in (a0, b0, a, b)]
    L0, L = np.hypot(*(b0-a0)), max(np.hypot(*(b-a)), .01)
    e0, e = (b0-a0)/L0, (b-a)/L

    def f(x, y):
        t = ((x-a[0])*e[0]+(y-a[1])*e[1])*L0/L
        u = (-(x-a[0])*e[1]+(y-a[1])*e[0])/wide
        t = t if tmin is None else np.maximum(t, tmin)
        return a0[0]+e0[0]*t-e0[1]*u, a0[1]+e0[1]*t+e0[0]*u
    return f


def box(c0, c, sx, sy, rot=0.):
    """Inverse map that scales and rotates around an anchor (boots, hands)."""
    cs, sn = np.cos(rot), np.sin(rot)

    def f(x, y):
        dx, dy = x-c[0], y-c[1]
        return c0[0]+(dx*cs+dy*sn)/sx, c0[1]+(-dx*sn+dy*cs)/sy
    return f


def _epx(a):
    p = np.pad(a, 1, mode='edge')
    u, d, l, r = p[:-2, 1:-1], p[2:, 1:-1], p[1:-1, :-2], p[1:-1, 2:]
    o = np.repeat(np.repeat(a, 2, 0), 2, 1)
    for (i, j, s, t, v, z) in ((0, 0, l, u, d, r), (0, 1, u, r, l, d), (1, 0, d, l, r, u), (1, 1, r, d, u, l)):
        m = (s == t) & (s != v) & (t != z)
        o[i::2, j::2] = np.where(m, s, a)
    return o


class View:
    """One direction of the sheet. mirror=True flips the cell so a right-facing view reuses left-facing motion code."""
    SUB = 4                                          # sub-samples per pixel when a limb is reduced

    def __init__(self, project, name, mirror=False, gait=None):
        self.project, self.name, self.mirror, self.gait = Path(project), name, mirror, gait or Gait()
        meta = json.loads((self.project/'directions.json').read_text(encoding='utf-8'))
        W, H = meta['cell_size']
        i = [d['name'] for d in meta['directions']].index(name)
        im = Image.open(self.project/'sheet.png')
        ti = im.info['transparency']
        ti = ti if isinstance(ti, int) else ti.index(0)
        pal = np.array(im.getpalette()[:(ti+1)*3]).reshape(-1, 3)
        cx, cy = i % meta['columns']*W, i//meta['columns']*H
        cell = np.array(im)[cy:cy+H, cx:cx+W]
        self.H, self.W, self.ti, self.pal, self.P = H, W, ti, pal, len(pal)
        self.A0 = cell[:, ::-1].copy() if mirror else cell.copy()
        self.Y, self.X = np.mgrid[:H, :W].astype(np.float32)
        self.lab = oklab(pal/255.)
        self.CD = ((self.lab[:, None]-self.lab[None])**2 @ np.array([1, 1.5, 1.5]))**.5
        self.CD[ti] = self.CD[:, ti] = 9
        self._plab = self.lab.copy()
        self._plab[ti] = 99

    # ---- masks and pixel hygiene
    def poly(self, p):
        m = np.zeros((self.H, self.W), np.uint8)
        cv2.fillPoly(m, [np.int32(p)], 1)
        return m > 0

    def shifts(self, a):
        H, W = self.H, self.W
        p = np.pad(a, 1, constant_values=self.ti)
        return np.stack([p[1+dy:H+1+dy, 1+dx:W+1+dx] for dy in (-1, 0, 1) for dx in (-1, 0, 1) if dx or dy])

    def clean(self, a, mask, n=2):
        """A lone pixel joins its most similar neighbour. Checkerboard halves stop pairs from swapping."""
        a = a.copy()
        chk = np.add.outer(np.arange(self.H), np.arange(self.W)) % 2 == 0
        for _ in range(n):
            for h in (chk, ~chk):
                s = self.shifts(a)
                lone = (a != self.ti) & mask & h & ~(s == a).any(0)
                b = s[self.CD[a, s].argmin(0), np.arange(self.H)[:, None], np.arange(self.W)]
                ok = lone & (b != self.ti)
                a[ok] = b[ok]
        return a

    def lonely(self, a):
        return int(((a != self.ti) & ~(self.shifts(a) == a).any(0)).sum())

    def biggest(self, a):
        """Drop everything but the largest connected figure."""
        a = a.copy()
        n = label(a != self.ti, E8)[0]
        a[n != np.bincount(n.ravel())[1:].argmax()+1] = self.ti
        return a

    def drop_specks(self, a, least=12):
        n = label(a != self.ti, E8)[0]
        cnt = np.bincount(n.ravel())
        cnt[0] = 0
        a[cnt[n] < least] = self.ti
        return a

    def dark(self, a, f):
        """Same picture with lightness scaled by f, inside the locked palette."""
        t = np.array([i if i == self.ti else min((j for j in range(self.P) if j != self.ti), key=lambda j: ((self.lab[j]-self.lab[i]*[f, .9, .9])**2 @ [1, 1.5, 1.5])) for i in range(self.P)])
        return t[a]

    # ---- tone flow: shading slides under a fixed outline
    def tones(self, rest, regions, hue=None, least=4):
        """Returns tone(img, region, dx, dy, add): shift the shading of one region, using only that region's own colours."""
        P, ti, lab, X, Y = self.P, self.ti, self.lab, self.X, self.Y
        LV = lab[:, 0][rest.clip(0, P-1)]
        hue = hue or {}

        def table(mask, k):
            n = np.bincount(rest[mask], minlength=P)
            use = np.array([i for i in range(P) if i != ti and n[i] >= max(least, mask.sum()*.006)])
            T = np.zeros((P, 49), np.uint8)
            for i in range(P):
                for q, d in enumerate(np.linspace(-.24, .24, 49)):
                    e = (lab[use, 0]-lab[i, 0]-d)**2 + k*((lab[use, 1:]-lab[i, 1:]*(1+d))**2).sum(1)
                    j = use[e.argmin()]
                    T[i, q] = i if abs(d) < .018 or abs(lab[j, 0]-lab[i, 0]-d) >= abs(d) else j
            return T

        def smooth(m, s):
            w = blur(m.astype(float), s)
            v = blur(np.where(m, LV, 0), s)/np.maximum(w, 1e-6)
            iy, ix = edt(~m, return_indices=True)[1]
            return v[iy, ix]
        T = {k: table(m, hue.get(k, 3.)) for k, m in regions.items()}
        B = {k: smooth(m, 1.1) for k, m in regions.items()}

        def tone(img, name, dx, dy, add=0.):
            m = regions[name]
            d = blur(mc(B[name], [Y-dy, X-dx], order=1, mode='nearest')-B[name], .7) + add
            q = np.rint((d.clip(-.24, .24)+.24)/.01).astype(int)
            img[m] = T[name][rest, q][m]
        return tone

    # ---- one continuous displacement field, sampled without blur
    def sample(self, a, sx, sy):
        """EPX x8 plus a 9-sample majority vote; whole-pixel shifts return the source pixels exactly."""
        H, W, ti = self.H, self.W, self.ti
        b = _epx(_epx(_epx(a)))
        hh, ww = b.shape
        V = []
        for oy in (-.31, 0, .31):
            for ox in (-.31, 0, .31):
                x = np.floor((sx+ox+.5)*8).astype(int)
                y = np.floor((sy+oy+.5)*8).astype(int)
                ok = (x >= 0) & (x < ww) & (y >= 0) & (y < hh)
                V.append(np.where(ok, b[y.clip(0, hh-1), x.clip(0, ww-1)], ti))
        V = np.stack(V)
        cnt = (V[:, None] == V[None]).sum(0)
        cnt[4] += 1
        v = np.take_along_axis(V, cnt.argmax(0)[None], 0)[0]
        xi, yi = np.rint(sx).astype(int), np.rint(sy).astype(int)
        same = (np.abs(sx-xi) < .06) & (np.abs(sy-yi) < .06) & (xi >= 0) & (xi < W) & (yi >= 0) & (yi < H)
        return np.where(same, a[yi.clip(0, H-1), xi.clip(0, W-1)], v)

    # ---- limbs
    def art(self, view, p, skin=False, mirror=None):
        """Cut one part from source/<view>.png as premultiplied RGBA. mirror defaults to the view's own setting."""
        a = np.array(Image.open(self.project/'source'/f'{view}.png').convert('RGBA'))
        if self.mirror if mirror is None else mirror:
            a = a[:, ::-1]
        a = a.astype(np.float32)/255
        assert a.shape[1] % self.W == 0 and a.shape[1]//self.W == a.shape[0]//self.H, 'source must be an integer multiple of the cell'
        self.zoom = a.shape[1]//self.W
        m = np.zeros(a.shape[:2], np.uint8)
        cv2.fillPoly(m, [np.int32(np.round(np.array(p)*self.zoom*16))], 1, shift=4)
        rgb = a[..., :3]
        s = (rgb+.45*(rgb-cv2.GaussianBlur(rgb, (0, 0), 1.6))).clip(0, 1)      # mild unsharp offsets the softening of rotation
        al = a[..., 3]*m
        if skin:
            L = oklab(rgb)
            al = al*((L[..., 0] > .43) & (L[..., 1] > .015))
        return np.dstack([s*al[..., None], al]).astype(np.float32)

    def draw(self, dst, a, f, clip=None, shade=1., thr=.5):
        """Paint a part through inverse map f, reduced to pixels exactly once. Returns the painted mask."""
        H, W, Z, k = self.H, self.W, self.SUB, self.zoom
        g, h = (np.arange(W*Z)+.5)/Z, (np.arange(H*Z)+.5)/Z
        sx, sy = f(*np.meshgrid(g, h))
        v = cv2.remap(a, (sx*k-.5).astype(np.float32), (sy*k-.5).astype(np.float32), cv2.INTER_LINEAR, borderMode=cv2.BORDER_CONSTANT, borderValue=(0, 0, 0, 0))
        v = v.reshape(H, Z, W, Z, 4).mean((1, 3))
        m = v[..., 3] > thr
        m = m if clip is None else m & clip
        L = oklab(v[m][:, :3]/v[m][:, 3:])*[shade, .5+.5*shade, .5+.5*shade]
        dst[m] = ((L[:, None]-self._plab[None])**2 @ np.array([1, 1.5, 1.5])).argmin(1)
        return m

    # ---- output
    def finish(self, render, out, half_cycle=False, idle_ms=80, walk_ms=70, rest=None):
        """Render idle and walk, write indexed sheets, previews and GIFs, and print the hygiene numbers."""
        out = Path(out)
        out.mkdir(parents=True, exist_ok=True)
        N, ti = self.gait.N, self.ti
        g = self.pal.copy()
        g[ti] = BACKDROP
        flip = (lambda a: np.ascontiguousarray(a[:, ::-1])) if self.mirror else (lambda a: a)
        if rest is not None:
            Image.fromarray(g[flip(rest)].astype(np.uint8)).resize((self.W*6, self.H*6), 0).save(out/'legless_view.png')
        k0 = N//2 if half_cycle else 0
        for name, F, ms in (('idle', [render(f, False) for f in range(N)], idle_ms), ('walk', [render((f+k0) % N, True) for f in range(N)], walk_ms)):
            self.write(name, F, ms, out)

    def write(self, name, F, ms, out, **info):
        """Write one action: indexed sheet (four frames to a row), preview, GIFs and <name>.json for pack_atlas. ms: one time, or one per frame."""
        out = Path(out)
        out.mkdir(parents=True, exist_ok=True)
        ti, n = self.ti, len(F)
        g = self.pal.copy()
        g[ti] = BACKDROP
        F = [(np.ascontiguousarray(a[:, ::-1]) if self.mirror else a).astype(np.uint8) for a in F]
        cells = F + [np.full_like(F[0], ti)]*(-n % 4)
        sh = np.vstack([np.hstack(cells[i:i+4]) for i in range(0, len(cells), 4)])
        im = Image.fromarray(sh)
        im.putpalette(self.pal.astype(np.uint8).ravel().tolist())
        im.save(out/f'{name}_sheet.png', transparency=ti, bits=8)
        Image.fromarray(g[sh].astype(np.uint8)).resize((sh.shape[1]*3, sh.shape[0]*3), 0).save(out/f'{name}_view.png')
        save_gif(F, g, ti, out/f'{name}_1x.gif', 1, ms)
        save_gif(F, g, ti, out/f'{name}_4x.gif', 4, ms)
        (out/f'{name}.json').write_text(json.dumps(dict(frames=n, ms=ms, **info)))
        M = [a != ti for a in F]
        loose = [int(m.sum()-np.bincount(label(m, E8)[0].ravel())[1:].max()) for m in M]
        edge = any(m[0].any() or m[-1].any() or m[:, 0].any() or m[:, -1].any() for m in M)
        print(self.name, name, 'lone', [self.lonely(a) for a in F], 'detached', loose, 'lowest', [int(np.where(m.any(1))[0][-1]) for m in M], 'touches edge', edge)


def save_gif(F, pal, ti, path, k, ms):
    """Full-size frames only: dotforge validate-gif does not accept the cropped delta frames Pillow writes by default."""
    ms = [ms]*len(F) if np.isscalar(ms) else ms
    assert len(ms) == len(F), 'one duration per frame'
    H, W = F[0].shape
    bits = max(1, int(np.ceil(np.log2(len(pal)))))
    with open(path, 'wb') as fp:
        fp.write(b'GIF89a'+(W*k).to_bytes(2, 'little')+(H*k).to_bytes(2, 'little')+bytes([0xF0 | (bits-1), ti, 0]))
        fp.write(pal.astype(np.uint8).tobytes().ljust(3*2**bits, b'\0')+b'!\xff\x0bNETSCAPE2.0\x03\x01\0\0\0')
        for a, t in zip(F, ms):
            im = Image.fromarray(np.kron(a, np.ones((k, k), int)).astype(np.uint8))
            im.putpalette(pal.astype(np.uint8).ravel().tolist())
            for ch in GifImagePlugin.getdata(im, duration=t, disposal=1):
                fp.write(ch)
        fp.write(b';')
