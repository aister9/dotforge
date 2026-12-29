"""Long hanging ears, both arms, a tail and a lantern that swing on their own: one script for all eight views, driven by the table below.
Usage: python walk.py <project> <out> <view>

Where short-robe-chibi bends the whole body, this one peels layers front to back and continues the body underneath. Each layer bends
through a field that is zero at its root, so no cut edge ever turns. Legs are drawn first and the body covers them down to the hem.
Her right hand holds the lantern. e, ne and se are described in mirrored space (facing left). The art went through scripts/thicken.py.

actions.py next to this file adds a run and an attack on the same layers.
To reuse: read new outlines for T, then the numbers marked CHARACTER (rows of hem, collar, shoulder and wrist, face, clip shapes)."""
import sys
from pathlib import Path
sys.path.insert(0, str(Path(__file__).resolve().parents[2]/'scripts'))
from dir8 import *

d = sys.argv[3]
G = Gait(stride=8.5, lift=5., hip=(0., 92.), ankle=(0., 110.), thigh=10., shin=10.)
V = View(sys.argv[1], d, mirror=d in ('e', 'ne', 'se'), gait=G)
A0, H, W, X, Y, P, ti, pal, lab = V.A0, V.H, V.W, V.X, V.Y, V.P, V.ti, V.pal, V.lab
N, BOB = G.N, G.BOB; CAM = .27
flip = lambda p, s: [(s-x, y) for x, y in p]
ring = lambda x, y, r: [(x+r*np.cos(a), y+r*np.sin(a)) for a in np.linspace(0, 6.283, 24)]
VIEW = {'sw': 'front', 'se': 'front', 'nw': 'back', 'ne': 'back', 'w': 'side', 'e': 'side'}.get(d, d)      # s and n stay themselves

# ---- shared outlines (left-facing pairs are near mirror images, so sw/se and nw/ne share all but the hands)
EAR_S = [(55.5,19),(54,24),(51.5,29),(48,32.5),(51,33.5),(51,40),(50,45),(50.2,50),(52.6,51),(51,57),(46,64),(40,67),(36.5,63),(36.5,54),(41,46),(47.5,31),(50,22.5)]
EAR_N = [(56.5,20),(53.5,27),(52.8,36),(49.3,43),(49.3,48),(52,52.5),(53.5,51),(52,59),(46,65),(40,67.5),(37,62),(37,54),(42,46),(49,30),(51,23)]
EAR_D = [(86,20),(90,20),(93.5,24),(96,30),(98,38),(101.6,48),(104.8,57),(104,64),(101,66.5),(94,62),(89.6,55),(88.8,48),(87.6,34),(91,33.5),(88,27)]
FAR_D = [(54,39),(52,46),(54,49),(57,50),(59.2,51),(57.4,58),(53,64),(49,65.8),(45,60),(45,54),(49,46),(52,38.5)]
EAR_U = [(64,19.6),(68.4,22),(69,27),(68.6,36),(69,48),(67.8,55),(64,62.4),(58,67.4),(55,68.2),(51.6,64),(51,57),(53.6,48),(57,38),(58.6,27),(61,22)]
FAR_U = [(92.5,21),(95.6,28),(99,38),(103.4,48),(105.2,56),(104.4,63.4),(101,64.8),(96,61.4),(91.6,54),(93,51),(96,50.3),(98,45),(97.5,41),(94,34),(93,28)]
EAR_W = [(77,20.4),(80,19.6),(84.4,23),(86.6,30),(88.6,38),(91,46),(94.4,53),(95.2,60),(92.4,67.2),(89,67.4),(84,62.4),(80.6,55),(78.8,45),(77.8,35),(80,33.8),(77,28),(76,24)]
TAIL_W = [(85,74.6),(88,74),(94.4,77),(94.4,84),(90,87.8),(86,87.4),(85,82)]
TAIL_D = [(92,73.5),(97,76),(97,83.5),(93,86.4),(91.6,82)]
SL_D = [(84,58.2),(79,62),(80,70),(80.2,78),(82.5,82.4)]; SL_D2 = [(92.8,84),(93.2,80),(93.4,75),(90.4,70),(87.4,62)]
FA_D = [(62,59),(60.5,68),(57.5,75),(59.5,79)]; FA_D2 = [(52,81.6),(51.6,74),(56.6,66)]
SL_U = [(66,59.5),(68,64),(67,70),(65.7,78),(64.2,82)]; SL_U2 = [(51.6,82),(51.6,77),(52.6,73),(57.6,66),(62,61)]
FA_U = [(86,58),(85,66),(87,75),(87.5,80),(88.5,83)]; FA_U2 = [(94.6,82),(94,80),(94.4,74),(90.4,67)]
# legs: (hip x, axis top x, axis cuff x, sole x, sole y, skin, boot)
SW_N = (78.5,78.5,80,79,124,[(73,96.5),(84,96.5),(85,110),(75,110)],[(74,108),(76,107.4),(87,106),(87.4,113),(85.3,115),(85.3,124.8),(71.6,124.8),(71.6,118),(76,114),(74,112)])
SW_F = (66,66,67.5,66,122,[(61.5,95.5),(71.2,95.5),(71.5,108),(63.5,108)],[(61,106),(73,105.5),(73,111.5),(72,113),(72,120),(66,123),(58.2,123),(58.2,117),(63,113),(61,111)])
NW_N = (67.3,67.3,68,67,124,[(61.8,97),(73,97),(72.6,110),(64,110)],[(61.4,107),(74.6,108),(74.6,113),(73,115),(73,124.8),(58.2,124.8),(58.2,118),(63,114.5),(61.4,112)])
NW_F = (79,79,80.8,79.5,122,[(74.3,95.5),(84.3,95.5),(85.5,108),(76.5,108)],[(74.8,107),(87,105.4),(87.2,112),(85.6,113),(85.6,122.6),(73.4,121.4),(73.4,116),(76,113),(74.8,111)])
SIDE = (73.8,73.6,75.2,73,124,[(68.8,96.5),(79.2,96.5),(79.6,110),(71,110)],[(70,108.5),(71,107.8),(81.8,107.2),(81.8,113),(80.3,114.5),(80.3,124.8),(64,124.8),(64,119.4),(70.2,116.6),(70,113)])
# ears: (outline, side, in front of the body); arms and tail: (outline, in front); an arm outline includes whatever the hand holds
# lan: (box, cord x, handle end y, cap top y, in front)
T = dict(
    s=dict(fwd=(0,1), L=(80,80,81,81,124,[(74.6,96.5),(85,96.5),(86,109.5),(76,109.5)],[(75.3,107),(88.5,106.4),(88.5,113),(87,114),(87,124.8),(74.3,124.8),(74.3,118),(77,114),(75.3,113)]),
           R=(64.3,64.3,63,63,124,[(59,96.5),(69.4,96.5),(68,109.5),(58,109.5)],[(55.8,106.4),(68.7,107),(68.7,113),(67,114),(69.9,118),(69.9,124.8),(57,124.8),(57,114),(55.8,113)]),
           ears=[(EAR_S,-1,0),(flip(EAR_S,144),1,0)], armR=([(60,57.5),(59.8,68),(56,75),(58,78),(52.5,83),(50.5,86.4),(47,89),(38,90.4),(38,87),(43.6,84),(44.6,80),(44.6,74),(52,65.6)],0), armL=([(84,57.5),(84.2,68),(88,75),(86,78),(91.5,83),(94,88.4),(97,88.4),(102.4,87),(102.4,84),(98.6,81),(99,74),(92,65.6)],0), lan=((33,91,48,108),41,89,92,0)),
    n=dict(fwd=(0,-1), L=(64.3,64.3,63.5,63.3,124,[(59.4,97),(69.4,97),(68.3,110),(59.3,110)],[(56.8,107),(69.6,107),(69.6,113),(68.4,114.5),(68.4,124.8),(58.2,124.8),(58.2,114),(56.8,113)]),
           R=(80,80,81,81.2,124,[(75,97),(85,97),(86,110),(76,110)],[(75,107),(87.9,107),(87.9,113),(86.4,114.5),(86.4,124.8),(76,124.8),(76,114),(75,113)]),
           ears=[(EAR_N,-1,0),(flip(EAR_N,144.7),1,0)], armR=([(85,57),(84.5,66),(87.5,75),(86,78),(90,83),(92,87.4),(96,90),(105,91),(105,88),(99.6,85),(98.8,80),(98.8,73),(91,64.6)],0), armL=([(60,57),(60.5,66),(57.5,75),(59,78),(54,83),(51,88.6),(47,89),(42,89),(42,85),(46.6,81),(46,73),(54,64.6)],0), lan=((96,92,110,109),103,90,92,0), tail=(ring(72.3,81.2,7.3),1)),
    sw=dict(fwd=(-.7071,.7071), L=SW_N, R=SW_F, ears=[(EAR_D,1,1),(FAR_D,-1,0)], armL=(SL_D+[(84.4,84),(84.4,88),(87,90.6),(91,90.6),(93.6,87)]+SL_D2,1), armR=(FA_D+[(58,83),(57.5,86.4),(52,88),(45,90),(44,88),(50,84)]+FA_D2,0), lan=((39.5,90.4,53.6,107),46,89,91,0), tail=(TAIL_D,0)),
    se=dict(fwd=(-.7071,.7071), R=SW_N, L=SW_F, ears=[(EAR_D,1,1),(FAR_D,-1,0)], armR=(SL_D+[(82,86),(86,90),(90,91.4),(93.5,92.6),(96,92.4),(95.4,90),(92.8,87.4)]+SL_D2,1), armL=(FA_D+[(57,83),(54,89),(47.6,88),(47.6,84.4)]+FA_D2,0), lan=((85.6,92.6,100,110),92,91,93,1), tail=(TAIL_D,0)),
    w=dict(fwd=(-1,0), L=SIDE, R=SIDE, far='R', ears=[(EAR_W,1,1)], armL=([(75,57.8),(70.4,62),(70.2,72),(68.6,79),(70.4,82),(69.6,88),(73,92),(77,92),(79.4,87),(80,83),(82.4,80),(82,74),(80.6,64),(79,59)],1), armR=([(55,86.4),(62.4,85),(62.4,88.4),(55,89.6)],0), lan=((50,91,64.4,107),57,88,91,0), tail=(TAIL_W,0)),
    e=dict(fwd=(-1,0), R=SIDE, L=SIDE, far='L', ears=[(EAR_W,1,1)], armR=([(75.5,57.6),(70,62),(69.6,72),(68,79),(69.4,82.4),(69.2,86.4),(65,87.6),(57.4,89.6),(57.4,92.8),(62,92.6),(70.5,90.6),(73,92),(77,91),(79,89),(81,88),(81,84.4),(79.4,84.6),(80,83),(83,80),(82.6,74),(81.4,64),(80,60)],1), armL=None, lan=((52,93.4,67,110),59,91,94,1), tail=(TAIL_W,0)),
    nw=dict(fwd=(-.7071,-.7071), L=NW_N, R=NW_F, ears=[(EAR_U,-1,1),(FAR_U,1,0)], armL=(SL_U+[(60.4,84.6),(57.8,86),(56,90.8),(51,91),(49,87)]+SL_U2,1), armR=(FA_U+[(92,87.4),(97,89),(99,88.4),(98,86),(95,84)]+FA_U2,0), lan=((90,90,104,106),96,88,90,0), tail=(ring(81.2,81,7),1)),
    ne=dict(fwd=(-.7071,-.7071), R=NW_N, L=NW_F, ears=[(EAR_U,-1,1),(FAR_U,1,0)], armR=(SL_U+[(61,84.4),(61.8,87.8),(57,91),(51,91.4),(43.8,91),(43.4,88),(50,86)]+SL_U2,1), armL=(FA_U+[(90,88.6),(98,88.4),(98,85)]+FA_U2,0), lan=((38.2,92,52.6,109),45,90,92,1), tail=(ring(81,81,7),1)))[d]
FX, FY = T['fwd']

# ---- peel the layers
def cover(p):
    m = np.zeros((H*8, W*8), np.uint8); cv2.fillPoly(m, [np.int32(np.array(p)*8)], 1)
    return m.reshape(H, 8, W, 8).mean((1, 3)) >= .5
grow = lambda m, k=5: cv2.dilate(m.astype(np.uint8), np.ones((k, k))) > 0
LL = np.where(np.arange(P) == ti, 9, lab[:, 0]); is_dark = lambda a: (a != ti) & (LL[a] < .60)
cream = lambda a: (a != ti) & (LL[a] > .80) & (np.hypot(lab[a][..., 1], lab[a][..., 2]) < .062)
RB = pal[:P, 0].astype(int)-pal[:P, 2]          # hair is the only strongly orange material
pick = lambda c: int(np.argmin(((lab[:P]-oklab(np.array([c])/255.))**2).sum(1)+(np.arange(P) == ti)*9))
LINE_G, LINE_R, CORD = pick([84, 104, 96]), pick([126, 82, 84]), pick([92, 52, 48])

# CHARACTER: silhouette of the body behind a near arm; filled pixels stop here and get a drawn line
CLIP = dict(front=[(60,56),(83,57),(84.2,66),(85,78),(86.5,81),(88.8,86),(88.8,90),(86.5,94),(60,97)], back=[(86,56),(63,59),(61.5,68),(60.8,79),(59.6,82),(57.4,86),(57.4,90),(60,94),(86,97)],
            side=[(61,57),(61,80),(61.4,86),(63,90.5),(66.5,95),(90,97),(90,57)]).get(VIEW)
FACE = dict(s=[(56,33),(90,33),(86,54),(60,54)], front=[(56,33),(81,33),(80,54),(58,54)], side=[(55,33),(68,33),(66,54),(55,54)]).get(VIEW)      # kept free of hair shading
HEM = np.full(W, 97); HEM[(X[0] < 72) & (VIEW == 'front')] = 96; HEM[(X[0] > 73.5) & (VIEW == 'back')] = 96                 # legs start on this row

def near_fill(a, hole):
    """Hole pixels take the nearest light body colour (hair above the collar), or stay empty where empty space is nearer."""
    a = a.copy(); a[hole] = ti; reach = np.where(Y < 52, 99, 2); dist, (iy, ix) = edt(hole, return_indices=True); inside = hole & (a[iy, ix] != ti) & (dist <= reach)
    ok = (a != ti) & ~is_dark(a) & ((Y >= 53) | (RB[a] > 60)); jy, jx = edt(~ok, return_indices=True)[1]; a[inside] = a[jy, jx][inside]
    return a
def outline(a, hole):
    a = a.copy(); solid = a != ti; rim = hole & solid & (cv2.erode(solid.astype(np.uint8), cv2.getStructuringElement(cv2.MORPH_CROSS, (3, 3))) == 0)
    green = lab[a.clip(0, P-1), 1] < -.02; a[rim] = np.where(green, LINE_G, LINE_R)[rim]
    return a
def row_fill(a, hole):
    """Continue each row into the hole from both sides, mirrored."""
    a = a.copy(); a[hole] = ti; src = a.copy()
    for y in range(H):
        xs = np.where(hole[y])[0]
        for run in np.split(xs, np.where(np.diff(xs) > 1)[0]+1) if len(xs) else []:
            l, r = run[0]-1, run[-1]+1; okl, okr = src[y, l] != ti, src[y, r] != ti
            for x in run:
                left = okl and (not okr or x < (l+r)/2); c = l if left else r
                if (okl and okr) or (left and x-l < 16) or (okr and r-x < 16):
                    q = 2*c-x; s = src[y, q]; a[y, x] = s if s != ti and not hole[y, q] else src[y, c]
    return a
def flat_fill(a, hole):
    """Behind the near arm of a side view: plain jacket, its hem, plain shorts."""
    a = row_fill(a, hole); src = A0[~hole & (A0 != ti)]; most = lambda m: np.bincount(m, minlength=P).argmax(); c = lab[src]
    mint = most(src[(c[:, 1] < -.03) & (c[:, 0] > .7)]); mint2 = most(src[(c[:, 1] < -.02) & (c[:, 0] > .66) & (c[:, 0] < .79)]); white = most(A0[(Y > 82) & (Y < 95) & cream(A0) & ~hole]); line = most(A0[(Y > 77) & (Y < 80) & (X > 62) & (X < 69) & is_dark(A0)])
    y0 = 79-((X-80)*.6).clip(0, 3).astype(int); inside = hole & ((a != ti) | (X < 81))
    a[inside & (Y < y0)] = mint; a[inside & (Y < y0) & (X > 78.5)] = mint2; a[inside & (Y == y0)] = line; a[inside & (Y > y0)] = white
    return a

op = A0 != ti; work = A0.copy()
bx = T['lan'][0]; lan = np.where(op & (X >= bx[0]) & (X < bx[2]) & (Y >= bx[1]) & (Y < bx[3]), A0, ti)
n = label(lan != ti, E8)[0]; gx, gy = (bx[0]+bx[2])/2-.5, (T['lan'][3]+bx[3])/2-.5       # one connected globe: nothing else that lies in its box
lan[(n != n[int((bx[1]+bx[3])/2), int((bx[0]+bx[2])/2)]) | (np.hypot(X-gx, (Y-gy)*.86) > 8.6)] = ti
work[lan != ti] = ti
work[(Y >= HEM) | ((Y > 88) & (Y < 97) & (np.abs(X-T['lan'][1]) < 1.6) & (Y >= T['lan'][2]) & (not T['lan'][4]))] = ti
def under(a, m, light=0., reach=6):
    """A layer behind the body continues below it (inside m), so it never comes loose. light < 0 continues its dark pixels."""
    a = a.copy(); mm = a != ti; ok = mm & (is_dark(a) if light < 0 else ~is_dark(a)) & (LL[a] > light); ok = ok if ok.sum() > 5 else mm
    dist = edt(~mm); jy, jx = edt(~ok, return_indices=True)[1]; g = ~mm & m & (dist <= reach); a[g] = a[jy, jx][g]
    return a
LAY = []; FAR_HANDLE = d == 'w'                 # (kind, side, front, image); in w only the handle shows of the lantern arm
items = [('ear', s, f, p) for p, s, f in T['ears']] + [(k, 0, T[k][1], T[k][0]) for k in ('armL', 'armR', 'tail') if T.get(k)]
# a tail behind everything first, then front to back
items.sort(key=lambda i: (not (i[0] == 'tail' and not i[2]), -i[2], {'ear': 0, 'armL': 1, 'armR': 1, 'tail': 2}[i[0]]))
for kind, side, front, p in items:
    m = cover(p) & (work != ti)
    arm = kind[:3] == 'arm'; stub = FAR_HANDLE and kind == 'armR'
    if kind == 'ear' and front: m |= grow(m) & cream(work) & (Y < 50) & (X > dict(front=83.5, side=71.5).get(VIEW, 0))     # its light rim, not the cheek
    if front:
        img = np.where(m, work, ti); work = (near_fill if not arm else flat_fill if VIEW == 'side' else row_fill)(work, m)
        if arm and d == 'e': m2 = is_dark(work) & (Y > 80) & (Y < 93) & (X > 63.5) & (X < 74) & ~m; work[m2] = np.bincount(work[(Y > 82) & (Y < 92) & cream(work)]).argmax()
        if arm: work[m & ~cover(CLIP)] = ti; work = outline(work, m)
        if kind == 'ear' and VIEW == 'side': work[cover([(80.8,52),(91,54),(91,67),(84.6,63),(82.4,58)]) & ~cover(TAIL_W)] = ti
    else:                                       # the line between it and the body belongs to the body
        body = (work != ti) & ~m; touch = grow(body); rim = cv2.erode((work != ti).astype(np.uint8), np.ones((3, 3))) == 0
        m &= ~(is_dark(work) & touch & ~rim) | stub; region = grow(cover(p))
        for _ in range(6):                      # no loose hairs of the layer's own outline left on the body
            b = ((work != ti) & ~m).astype(np.float32); m |= region & (b > 0) & (cv2.filter2D(b, -1, np.ones((3, 3), np.float32), borderType=cv2.BORDER_CONSTANT) <= 3)
        if stub: m &= LL[work] < .66            # wood only
        img = np.where(m, work, ti); work[m] = ti
        where = cover([(55, 86.4), (72, 83), (72, 86), (55, 89.6)]) if stub else Y < 82 if arm else cover(ring(90.2, 80.4, 6.7)) if kind == 'tail' and VIEW == 'front' else True
        img = under(img, (work != ti) & where, -1 if stub else .70 if kind == 'armR' else 0)
    LAY.append((kind, side, front, V.drop_specks(img, 6)))
body = V.drop_specks(work, 30); face = cover([(48, 33), (98, 33), (98, 53), (48, 53)]) & (d[0] != 'n')
body = V.clean(body, (body != ti) & ~face, 2)
LAY = [(k, s, f, V.clean(a, a != ti, 2)) for k, s, f, a in LAY]
rgb = pal.astype(int)[body]; hair = (body != ti) & (Y < 58) & (rgb[..., 0]-rgb[..., 2] > 60) & (rgb[..., 0] > 170)
if FACE: hair &= ~cover(FACE)
hair_tone = V.tones(body, {'hair': hair})
LEG = {k: T[k] for k in 'LR'}; SKIN = {k: V.art(d, a[5]) for k, a in LEG.items()}; BOOT = {k: V.art(d, a[6]) for k, a in LEG.items()}

def bend(img, dx, dy, lean=0, bob=0):
    sx, sy = X-lean, Y-bob
    for _ in range(4): gx, gy = (mc(q, [sy, sx], order=1, mode='nearest') for q in (dx, dy)); sx, sy = X-lean-gx, Y-bob-gy
    return V.sample(img, sx, sy)
put = lambda out, a: np.where(a != ti, a, out)
r = lambda v: int(np.rint(v))
EW = ((Y-24)/42).clip(0, 1)**1.35; AW = ((Y-60)/21).clip(0, 1); AW = AW*AW*(3-2*AW)      # CHARACTER: ear root to tip, shoulder to wrist
Z = np.zeros((H, W))

def render(f, walk=True):
    p = f/N; w = 2*np.pi*p; out = np.full((H, W), ti, A0.dtype)
    bob = int(BOB[f]) if walk else (1 if 4 <= f <= 8 else 0); lean = -r(1.2*abs(FX)) if walk and FX else 0
    if walk:                                    # ears: flung out and up just after the body drops, trailing behind when she moves sideways
        s2 = np.sin(2*w-.9); c2 = np.cos(2*w-.9); alt = np.sin(w-.6)
        ear = lambda s: (EW*((s*(1.5+2.*s2) if not FX else (1.5+1.9*s2)) + (.8*alt if not FX else .5*s*alt)), EW*(-1.1-1.5*c2))
        zl, zr = -np.cos(w+.15), np.cos(w+.15)
    else:
        ear = lambda s: (EW*(s if not FX else 1)*.9*np.sin(w-.8), Z); zl = zr = 0
    amp = {'w': 5.2, 'e': 4.6}.get(d, 3.4)
    hand = {k: (r(amp*z*FX), r(amp*z*FY*.5-.21*abs(z*FX)*amp)) for k, z in (('armL', zl), ('armR', zr))}      # whole pixels at the wrist
    tx, ty = (r(1.1*np.sin(2*w+.6)) if walk else r(.6*np.sin(2*w)), r(-.7*np.cos(2*w-.4)) if walk else 0)
    img = {}
    for kind, side, front, a in LAY:
        if kind == 'ear': dx, dy = ear(side); q = bend(a, dx, dy, lean, bob)
        elif kind == 'tail': q = np.roll(a, (bob+ty, lean+tx), (0, 1))
        else: hx, hy = hand[kind]; q = bend(a, AW*hx, AW*hy, lean, bob)
        img[(kind, side)] = (front, q)
    # lantern: hangs from the handle end, swings late; whole-pixel steps keep the globe round
    hx, hy = hand['armR']; x0, yh, yc, lf = T['lan'][1:]
    sw = (r(1.9*np.cos(w+.15-1.)*(FX if FX else .45)) + (r(.8*np.sin(2*w)) if not FX else 0)) if walk else r(.9*np.sin(w))
    ax, ay = x0+hx+lean, hy+bob; lamp = np.roll(lan, (ay, hx+lean+sw), (0, 1))
    if walk: lamp = np.roll(lamp, -(abs(sw) > 1), 0)
    for y in range(yh+ay-1, yc+ay+1):
        t = (y-(yh+ay-1))/max(yc-yh+1, 1); x = r(ax+sw*t)
        if lamp[y, x] == ti: lamp[y, x] = CORD
    if not lf: out = put(out, lamp)
    for (k, s), (front, q) in img.items():
        if not front: out = put(out, q)
    # legs
    L = []
    for k, ph in (('L', p), ('R', p+.5)):
        a = LEG[k]; far = T.get('far') == k; t, up, pitch = G.foot(ph) if walk else (0., 0., 0.)
        L.append((-t*FY+(a[4]-122)-6*far, k, a, t, up, pitch*(.62 if up else 1.)*abs(FX), far))
    for z, k, a, t, up, pitch, far in sorted(L, key=lambda q: q[0]):
        hipx, xt, xc, xs, s0, _, _ = a; sc = 1+.007*(-t*FY); off = np.array([-5., 0.]) if pitch > 0 else np.array([4.5, 0.]) if pitch < 0 else np.zeros(2)
        c0 = np.array([xs, s0]); c = np.array([xs+t*abs(FX)-3.2*(far and not walk), s0+CAM*(-t*FY)-1.6*far+up])
        cuff0 = np.array([xc, 110.]); cuff = c+off+turn((cuff0-c0-off)*sc, -pitch); hip = np.array([hipx, 92.+bob]); sh = .86 if far else 1.
        V.draw(out, SKIN[k], bone((xt, 92.), cuff0, hip, cuff, sc, tmin=5.8), Y >= 88+bob, sh); V.draw(out, BOOT[k], box(c0+off, c+off, sc, sc, -pitch), None, sh)
    # body: head and jacket move as one, each trouser leg follows its own leg
    b = body.copy(); hair_tone(b, 'hair', .9*np.sin(2*w-.5) if walk else .5*np.sin(w), .6*np.cos(2*w-.5) if walk else 0)
    k = ((Y-84)/10).clip(0, 1); mid = 72.
    if walk:
        tl, tr = G.foot(p)[0]/G.STR, G.foot(p+.5)[0]/G.STR; left_is_L = LEG['L'][0] < LEG['R'][0]; a, c = (tl, tr) if left_is_L else (tr, tl); mix = ((X-mid)/6).clip(-1, 1)*.5+.5
        s = a*(1-mix)+c*mix
        dx = k*s*1.4*abs(FX) if FX != -1 else k*((X-73.5)/9).clip(-1, 1)*1.5*abs(tl); dy = k*(-s*FY*1.1)
        q = bend(b, dx-lean*((Y-80)/12).clip(0, 1), dy, lean, bob)
    else:
        q = bend(b, Z, -bob*((Y-84)/6).clip(0, 1), 0, bob)
    out = put(out, q)
    for kind in ('tail', 'armL', 'armR'):
        for (k_, s_), (front, q) in img.items():
            if front and k_ == kind: out = put(out, q)
    if lf: out = put(out, lamp)
    for (k_, s_), (front, q) in img.items():
        if front and k_ == 'ear': out = put(out, q)
    out = V.drop_specks(out, 12); low = (Y > 60) & ~((Y > 86) & (np.hypot(X-(bx[0]+bx[2])/2, Y-99) < 12))
    return V.clean(out, (out != ti) & low, 1)

if __name__ == '__main__': V.finish(render, sys.argv[2], rest=body)
