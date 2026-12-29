"""Short robe, bare legs, one prop per hand: one script for all eight views, driven by the table below.
Usage: python walk.py <project> <out> <view>

Unlike caped-knight nothing has to be rebuilt inside the skirt: legs sit wholly below the hem, so they are drawn wherever the
body leaves the cell empty. Her left hand holds a ladle, her right arm hugs a bucket, two sash ends trail from the back.
e, ne and se are described in mirrored space (facing left)."""
import sys
from pathlib import Path
sys.path.insert(0, str(Path(__file__).resolve().parents[2]/'scripts'))
from dir8 import *

d = sys.argv[3]
G = Gait(stride=9., lift=5., hip=(0., 92.), ankle=(0., 114.5), thigh=13., shin=10.)
V = View(sys.argv[1], d, mirror=d in ('e', 'ne', 'se'), gait=G)
A0, H, W, X, Y, P, ti, pal, lab = V.A0, V.H, V.W, V.X, V.Y, V.P, V.ti, V.pal, V.lab
N, BOB = G.N, G.BOB
move = lambda p, dx, dy=0.: [(x+dx, y+dy) for x, y in p]

# fwd: screen direction of one unit of forward travel (CAM lowers or raises a foot by depth). Legs: L/R = (centre x, art, depth order).
# art = (axis top x, axis ankle x, foot anchor, leg polygon, foot polygon)
CAM = .27
LAD_S = [(102.5,19.5),(120.8,19.5),(120.8,36),(111.5,40.5),(109.5,58.5),(109.8,66),(106.5,68),(103.8,94.3),(99.8,94.3),(103,68),(97.5,70.5),(97,64),(102.5,60),(106.5,41),(102.5,37)]
LAD_NW = [(24.5,20.5),(42,20.5),(42.3,34),(38,39),(38.2,43),(40.3,59),(43.8,63.5),(44.6,69),(41.5,68),(45,93.8),(41,93.8),(38.6,68),(36,66),(35.8,59.5),(37,59),(34,43),(33,38.8),(24.5,36)]
def leg(x0, x1, ax, sole, x2, x3, hw=5.):       # straight-on leg art: axis x0 (hem) to x1 (ankle), foot anchor, foot from x2 to x3
    return (x0, x1, (ax, sole), [(x0-hw,100.5),(x0+hw,100.5),(x1+hw,108),(x1+hw,116),(x1-hw,116),(x1-hw,108)], [(x1-hw,111.6),(x1+hw,111.6),(x3,sole-7),(x3,sole+.8),(x2,sole+.8),(x2,sole-7)])
SIDE_W = (74., 74.5, (73.,124.), [(70,100.5),(77.6,100.5),(78.2,108),(78,116),(70.8,116),(70.6,110),(70.6,105)], [(70.8,111.6),(78,111.6),(79.6,119),(79.6,124.8),(64.4,124.8),(64.4,118),(70,114.6)])
SIDE_E = (74., 75., (73.,124.), [(70.4,100.5),(77.8,100.5),(78.8,108),(78.8,116),(71.6,116),(72,110),(71.2,105)], [(71.7,111.6),(78.8,111.6),(80.2,119),(80.2,124.8),(65.2,124.8),(65.2,118),(70.4,115)])
C3 = dict(
    s=dict(fwd=(0,1), L=(80.3, leg(80.5,81.3,81.5,124,76.4,86.6)), R=(64.2, leg(64.,63.5,63.,124,58.,68.2)), lad=LAD_S, hand=(104,63), sleeve=[(86,63),(98,62),(102,70),(98,91),(92,90),(86,80)], u=(86,97), sash=[(20,66),(46,70),(43,100),(20,102)], root=(45,-1), front=False, bucket=[(38,68),(65,70),(65,92),(38,94)]),
    sw=dict(fwd=(-.7071,.7071), L=(78.6, leg(79.,82.,81.5,124,75.6,87.8)), R=(66.4, leg(65.5,67.2,63.5,123.4,56.6,70.4)), lad=move(LAD_S,-3.5), hand=(100.5,63), sleeve=[(82,63),(94,62),(98,70),(95,91),(88,90),(82,80)], u=(82,94), sash=[(98.5,70),(126,66),(126,104),(98.5,92)], root=(97,1), front=False, bucket=[(38,68),(62,70),(62,92),(38,94)]),
    w=dict(fwd=(-1,0), L=(74., SIDE_W), R=(72.5, SIDE_W), far='R', lad=[(71,27),(73,21),(80,21.5),(84.3,24),(84.3,37),(80,40),(79,42.5),(78.2,59),(80.4,61),(80,73.5),(77.3,72),(76.9,95.3),(73,95.3),(74.1,67),(72,66),(72,60),(74.8,58.5),(75.6,42),(71,38)], hand=(76,63),
           sleeve=[(74,69),(80,69),(83,78),(81,91),(76,89)], u=None, swing=2.2, split=81, sash=[(86,70),(126,66),(126,104),(100,102),(84,82)], root=(85,1), front=False, bucket=[(47,70),(59,70),(59,91),(47,91)]),
    nw=dict(fwd=(-.7071,-.7071), L=(65.8, leg(65.5,66.5,65.,124,56.8,71.6)), R=(78., leg(79.5,81.8,80.,122,73.4,86.4)), lad=LAD_NW, hand=(39,63.5), sleeve=[(44,63),(60,67),(60,82),(50,91),(43,80)], u=(60,47), sash=[(83,72),(126,68),(126,110),(84,110),(74,84),(80,80)], root=(82,1), front=True, bucket=None, edge=[(80,62),(91,66),(94.5,78),(94,84),(91,91),(86,91),(88,99),(80,101)]),
    n=dict(fwd=(0,-1), L=(64.2, leg(63.5,63.5,63.,124,58.,68.)), R=(79.8, leg(79.8,80.,80.4,124,75.6,85.4)), lad=move(LAD_NW,-1,.7), hand=(38,64), sleeve=[(43,63),(59,67),(59,82),(49,92),(42,80)], u=(59,46), sash=[(78,74),(122,70),(122,108),(100,106),(78,88)], root=(78,1), front=True, bucket=None, edge=[(78,62),(92,66),(101,74),(101,80),(98,90),(88,88),(90.5,99),(78,102)]),
    ne=dict(fwd=(-.7071,-.7071), R=(65.8, leg(65.5,66.8,65.,124,57.4,71.8)), L=(78., leg(80.,81.8,80.,122,73.,86.6)), lad=[(96.6,30),(97.4,21),(111.8,21),(111.8,37),(102.8,39.8),(102.4,43),(100.4,59),(100.6,66),(97.5,68),(96.2,92.4),(91.3,92.4),(94,68),(93.4,61),(97,58.5),(99.4,43),(98,38.5)], hand=(97.5,63), behind=True, bias=-1., junk=[(92.4,20),(112,20),(112,41),(99.8,41),(97.6,36),(95.6,30.5)],
            sleeve=[(89,62),(97,64),(97,81),(89,79)], u=(89,95), sash=[(83,72),(126,68),(126,110),(84,110),(74,84),(80,80)], root=(82,1), front=True, bucket=[(37,68),(57,68),(57,92),(37,92)], edge=[(80,62),(92,66),(97,68),(96,82),(92,86),(87,88),(89,98),(80,101)]),
    e=dict(fwd=(-1,0), R=(74., SIDE_E), L=(72.5, SIDE_E), far='L', lad=None, sash=[(88,70),(126,66),(126,106),(100,104),(87,84)], root=(88,1), front=False, bucket=[(52,69),(80,71),(80,91),(52,91)]),
    se=dict(fwd=(-.7071,.7071), L=(66.4, leg(65.,67.2,63.5,123.4,56.6,70.4)), R=(78.6, leg(79.5,82.,81.,124,74.6,87.6)), lad=[(25.5,20.5),(43.5,20.5),(43.5,36),(39.5,40),(41.3,59),(47,62.5),(48.6,70),(42.8,68),(45.5,94.3),(41.3,94.3),(38.8,67.5),(36,66),(36,59.5),(38,59),(35.5,41),(26,37.5)], hand=(40,63),
            sleeve=[(45,62),(58,66),(58,80),(50,91),(44,86)], u=(58,47), sash=[(99,70),(126,66),(126,104),(99,92)], root=(98,1), front=False, bucket=[(72,70),(100,70),(100,94),(72,92)]))[d]
FX, FY = C3['fwd']

# --- layers: body without legs, ladle and sash; what they covered is continued from both sides of the same row
def cover(p):
    m = np.zeros((H*8, W*8), np.uint8); cv2.fillPoly(m, [np.int32(np.array(p)*8)], 1)
    return m.reshape(H, 8, W, 8).mean((1, 3)) >= .5
op = A0 != ti; rgb = pal.astype(int)[A0]; red = (rgb[..., 0]-rgb[..., 1] > 85) & (rgb[..., 1] < 110)
legs = op & (Y >= 100) & (X > 52) & (X < 92) & ~(red & (Y < 108))
hemline = np.array([np.where(op[90:101, x] & (lab[A0[90:101, x], 0] < .33))[0].max(initial=0)+90 for x in range(W)])
sash = op & cover(C3['sash']); sash = sash if not C3['front'] else sash & (red | (cv2.dilate((sash & red).astype(np.uint8), np.ones((3, 3))) > 0) & (lab[A0, 0] < .42) & ~cover([(50, 60), (90, 60), (90, 92), (50, 99)]))
ladle = op & cover(C3['lad']) & ~(sash & C3['front']) if C3['lad'] else np.zeros_like(op); sash &= ~ladle
if C3.get('behind'): ladle &= ~cover([(88, 36), (97, 36), (98.6, 50), (96, 57), (93.6, 61), (93.6, 70), (91.5, 92), (88, 92)])
def refill(a, hole, split=None, one_side=False):
    """Continue each row into the hole from both sides, mirrored; split moves the meeting point away from the middle."""
    a = a.copy(); src = a.copy()
    for y in range(H):
        xs = np.where(hole[y])[0]
        for run in np.split(xs, np.where(np.diff(xs) > 1)[0]+1) if len(xs) else []:
            l, r = max(run[0]-1, 0), min(run[-1]+1, W-1); okl, okr = src[y, l] != ti, src[y, r] != ti
            if not (okl and okr) and not one_side: a[y, run] = ti; continue
            for x in run:
                left = okl and (not okr or x < (split if split and y < 34 and l < split < r else (l+r)/2)); q = 2*l+1-x if left else 2*r-1-x
                a[y, x] = ti if not (okl or okr) else src[y, q] if 0 <= q < W and not hole[y, q] and src[y, q] != ti else src[y, l if left else r]
    return a
rest = A0.copy(); rest[legs] = ti
rest = refill(rest, sash, one_side=True) if C3['front'] else np.where(sash, ti, rest)
if C3['front']:                                  # the body outline the sash was covering
    e = cover(C3['edge']); cut = (X >= min(x for x, _ in C3['edge'])) & (Y >= 68) & ~e; rest[cut] = ti
    navy = np.bincount(rest[e & (lab[rest.clip(0, P-1), 2] < -.02)]).argmax(); fix = e & (sash | (rest == ti)) & (lab[rest.clip(0, P-1), 1] > .06); rest[fix] = navy
    near = cv2.dilate(sash.astype(np.uint8), np.ones((5, 5))) > 0; rest[near & e & (X > 82) & (Y > 75) & (Y < 90) & (lab[rest.clip(0, P-1), 1] > .03)] = navy
if 'junk' in C3: rest[cover(C3['junk'])] = ti
rest = refill(rest, ladle, C3.get('split')) if not C3.get('behind') else np.where(ladle, ti, rest)
sash_img = np.where(sash, A0, ti)
if ladle.any() and not C3['front']:              # sash behind the ladle shaft
    gap = ladle & cover(C3['sash']); sash_img = refill(sash_img, gap, one_side=True)
rest = V.drop_specks(rest, 20); rx, rs = C3['root']
face = cover([(48, 40), (92, 40), (92, 62), (48, 62)]); band = (Y > 88) & (Y < 101)      # eyes and the wave pattern are drawn detail
rest = V.clean(rest, (rest != ti) & ~face & ~band, 2); sash_img = V.clean(sash_img, sash_img != ti, 2)
if not C3['front']:                              # a little hidden root, so the tails never come loose from the back
    for i in (1, 2, 3): m = np.roll(sash_img, -rs*i, 1); sash_img = np.where((sash_img == ti) & ((X-rx)*rs < 1), m, sash_img)
A1 = V.clean(A0, op & ~face & ~band, 2)
sash_tone = V.tones(sash_img, {'sash': sash_img != ti})

art = {k: C3[k][1] for k in 'LR'}
half = lambda poly, lo, hi: [(x, min(max(y, lo), hi)) for x, y in poly]        # each half keeps to its own side of the knee, or the sock shows there
THIGH = {k: V.art(d, half(a[3], 0, 107.5)) for k, a in art.items()}; SHIN = {k: V.art(d, half(a[3], 104.5, 200)) for k, a in art.items()}; FOOT = {k: V.art(d, a[4]) for k, a in art.items()}
LAD = V.art(d, C3['lad']) if C3['lad'] else None
soft = lambda p, s=1.5: blur(cover(p).astype(float), s)
SL = 0 if not C3['lad'] else soft(C3['sleeve'])*(1 if C3['u'] is None else ((X+.5-C3['u'][0])/(C3['u'][1]-C3['u'][0])).clip(0, 1))
BK = soft(C3['bucket'], 1.) if C3['bucket'] else 0
su = ((X-rx)*rs/38).clip(0, 1.2)**1.2; far_s = np.abs(X-rx)

def tails(w, amp, dx0, dy0):
    q = sash_img.copy(); a = np.sin(w-far_s*.16); sash_tone(q, 'sash', 2.5*amp*a, 0, .05*amp*su*np.sin(w-far_s*.16+1.2))
    dy = amp*4.2*su*a+dy0; dx = amp*1.3*su*np.sin(w-far_s*.16+1.3)+dx0; sx, sy = X, Y
    for _ in range(4): sx, sy = X-mc(dx, [sy, sx], order=1, mode='nearest'), Y-mc(dy, [sy, sx], order=1, mode='nearest')
    return sample(q, sx, sy)
sample = V.sample

def render(f, walk=True):
    p = f/N; w = 2*np.pi*p
    if not walk:                                  # breathe: everything above the hem sinks one pixel, legs keep their pixels
        b = 1 if 4 <= f <= 8 else 0; sy = Y-b*(Y < 92); out = sample(rest, X, sy)
        out = np.where((out == ti) & legs, A1, out); t = tails(w, .55, 0, b)
        out = np.where(t != ti, t, out) if C3['front'] else np.where(out == ti, t, out)
        if LAD is not None:
            m = np.roll(ladle, b, 0); out = np.where(m & ((out == ti) | (not C3.get('behind'))), np.roll(A1, b, 0), out)
        return V.drop_specks(out)
    bob, yb = int(BOB[f]), int(BOB[(f-1) % N]); zl, zr = -np.cos(w+.15), np.cos(w+.15); lag = .5*BOB[(f-1) % N]+.5*BOB[(f-2) % N]
    ARM = C3.get('swing', 3.4); hx = ARM*zl*FX + C3.get('bias', 0); hy = ARM*zl*(FY*.45 if FY else 0)   # the free-hanging prop swings; the hugged bucket only follows the shoulder
    spread = abs(np.cos(w)); mid = 72.5
    dx = SL*hx + BK*np.rint(1.1*zr*FX) + ((Y-86)/13).clip(0, 1)*np.where(X < mid, -1, 1)*(.5+1.1*abs(FX))*spread*((np.abs(X-mid)-2)/10).clip(0, 1)*(Y < 104)
    dy = SL*hy + BK*np.rint(1.1*zr*FY*.6) + (yb-bob)*((23-Y)/2).clip(0, 1) + (lag-bob)*((Y-88)/12).clip(0, 1)*.8
    lean = -np.rint(1.3*abs(FX)*((84-Y)/20).clip(0, 1))*(FX != 0); sx, sy = X-lean, Y-bob
    for _ in range(4): gx = mc(dx, [sy, sx], order=1, mode='nearest'); gy = mc(dy, [sy, sx], order=1, mode='nearest'); sx, sy = X-lean-gx, Y-bob-gy
    out = sample(rest, sx, sy); free = (out == ti) & (Y > 95); L = []
    for k, ph in (('L', p), ('R', p+.5)):
        t, up, pitch = G.foot(ph); far = C3.get('far') == k; x, a = C3[k]
        side = 0 if not FX or FX == -1 else (.7071*5.6 if x > mid else -.7071*5.6)*(1 if FY > 0 else -1)
        z = -t*(FY if FY else 0) + side - 6*far                                       # nearer the viewer = larger
        L.append((z, k, x, x-t*FX, 124+CAM*(-t*FY)+(side*.12-.6 if side else 0)-1.6*far+up, pitch*abs(FX), far))
    for z, k, hipx, fx, sole, pitch, far in sorted(L):
        a = art[k]; sc = 1+.008*z*(FY != 0); sh = .84 if far else 1-.012*max(0., -z); c = np.array([fx, sole])
        off = np.array([0., -6.]) if sole < 121.5 and pitch > .4 else np.array([-4.5, 0.]) if pitch > 0 else np.array([4., 0.]) if pitch < 0 else np.zeros(2)
        c0 = np.array(a[2]); an0 = np.array([a[1], 114.]); an = c+off+turn((an0-c0-off)*sc, -pitch); hip = np.array([hipx+(a[0]-hipx)*.0, 92.+bob])
        kn = G.knee(hip, an) if FX else (hip+an)/2; ln = hip+(an-hip)*.56; kn = ln+(kn-ln)*.6*abs(FX)          # short legs: a soft knee
        a0, m0 = np.array([a[0], 92.]), np.array([a[0]+(a[1]-a[0])*.6, 106.])
        V.draw(out, THIGH[k], bone(a0, m0, hip, kn, sc, tmin=9.6), free, sh); V.draw(out, SHIN[k], bone(m0, an0, kn, an, sc), free, sh)
        V.draw(out, FOOT[k], box(c0+off, c+off, sc, sc, -pitch), free, sh)
    t = tails(2*w, 1., float(lean[80, 0]) if FX else 0., lag)
    out = np.where(t != ti, t, out) if C3['front'] else np.where(out == ti, t, out)
    if LAD is not None:
        h0 = np.array(C3['hand'], float); c = h0+[hx+lean[63, 0], hy+bob]; rot = .06*np.cos(w+.15-.7)*(1 if FX else .35)
        V.draw(out, LAD, box(h0, c, 1, 1, rot), out == ti if C3.get('behind') else None)
    prot = (sample(np.where(face | band, 1, ti).astype(A0.dtype), sx, sy) == 1) | (Y > 100)
    return V.drop_specks(V.clean(out, ~prot, 1))

V.finish(render, sys.argv[2], rest=rest)
