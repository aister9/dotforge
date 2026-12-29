"""N (back) walk: walking away, so the forward foot is higher on screen; only boots show below the hem.
Usage: python n.py <project> <out>"""
import sys
from pathlib import Path
sys.path.insert(0, str(Path(__file__).resolve().parents[2]/'scripts'))
from dir8 import *

V = View(sys.argv[1], 'n')
A0, H, W, X, Y, P, ti, pal, lab = V.A0, V.H, V.W, V.X, V.Y, V.P, V.ti, V.pal, V.lab
poly, clean, dark, sample, C = V.poly, V.clean, V.dark, V.sample, centre
G = V.gait
N, HIP, ANK, BOB, foot, knee = G.N, G.HIP, G.ANK, G.BOB, G.foot, G.knee
# --- clean base: sword arm, slit leg and boots come off, the slit is closed with its own folds
A = A0.copy(); n = label(A != ti, E8)[0]; A[n != np.bincount(n.ravel())[1:].argmax()+1] = ti; op = A != ti
sarm = op & poly([(82,39),(88,39),(91,48),(99,71),(124,122),(118,123),(93,76),(89,66),(85,52),(84,46),(82,43)])
keep = poly([(59,4),(84,4),(80,20),(65,20)]) | (sarm & (Y > 60)); A = clean(A, op & ~keep, 2); rgb = pal[A.clip(0,P-1)].astype(int)
legs = op & (poly([(81,101),(85,101),(86,108),(88,117),(93,124),(81,124)]) | poly([(49,124),(49,122),(53,118),(54,114),(59,115),(60,124)])) & ((Y > 113) | (X > 70))
rest = A.copy(); rest[sarm] = ti
for y in range(100, 124):
    for x in np.where(legs[y])[0]: rest[y,x] = ti if y >= 114 or x < 70 else A[y, 2*80-x+1]
rest = clean(rest, (rest != ti) & ~keep, 2); body = rest != ti; rr = pal[rest.clip(0,P-1)].astype(int); gold_px = (rr[...,1] > rr[...,0]*.5) & (rr[...,0] > 110)
R = {}; R['hair'] = body & (rr[...,0]-rr[...,1] > 60) & poly([(66,20),(78,20),(80,27),(79,36),(77,46),(66,51),(57,46),(56,37),(60,26)])
capeP = poly([(55,36),(82,36),(82,99),(76,95),(63,93),(60,98),(52,100),(46,98),(42,91),(28,96),(27,88),(45,65),(52,50)]) & body; R['cape'] = capeP & ~R['hair'] & ~gold_px
R['skirt'] = body & poly([(81,50),(86,60),(90,84),(97,109),(92,115),(66,119),(40,117),(33,109),(44,97),(60,96),(82,96)]) & ~capeP
LV = lab[:,0][rest.clip(0,P-1)]
tone = V.tones(rest, R)
def cloth(img, w, amp, legs=()):
    s = np.hypot(X-68, Y-36); u = (s/50).clip(0,1); a = amp*4.4*u*np.sin(w-s*.12); tone(img, 'cape', -.45*a, .85*a, .055*amp*u*np.sin(w-s*.12+1.2))
    s = (Y-62).clip(0,None); u = (s/45).clip(0,1); a = amp*2.6*u*np.sin(w-s*.10-np.abs(X-70)*.05-.8); add = .035*amp*u*np.cos(w-s*.10)
    for kx, ky, k in legs: add = add + k*.12*np.exp(-((X-kx)/6)**2-((Y-ky)/9)**2)       # the trailing leg presses the cloth toward the viewer
    tone(img, 'skirt', a*np.tanh((X-70)/6), 0, add); s = (Y-20).clip(0,None); u = (s/26).clip(0,1); a = amp*3.2*u*np.sin(w-s*.17-1.); tone(img, 'hair', .35*a, a, .055*amp*u*np.sin(w-s*.17))
CAM = .23                                    # how far depth moves a foot up or down on screen
UPR = V.art('n', [(81.8,39.2),(88.4,39.2),(89,42.5),(90,47),(90.6,52),(84.8,52),(85,47),(82,42.6)]); FOR = V.art('n', [(85,47),(91.6,48.4),(93.4,55),(96.2,63),(97.8,70),(98.6,72),(96.6,75.2),(93,74.4),(92.3,71),(92,68),(89.8,65),(90,62.6),(92,62.6),(88,56),(85,51.8)])
SWD = V.art('n', [(94.2,73),(98,71.6),(101.4,78),(112.4,101),(123,121),(122.4,122.2),(119,120.4),(106,97),(96,76.5)]); SHI = V.art('n', [(81.4,102),(85.2,102),(86.2,109),(88.2,117),(88.2,119),(82,119),(82,110)])
BT = {1: (V.art('n', [(81.9,117.6),(88.4,117.6),(92.4,123),(92.4,124.4),(82,124.4)]), (85.4,124.)), -1: (V.art('n', [(53.2,117.6),(59,117.6),(59,124.4),(49.8,124.4),(49.8,122.6),(53.4,120)]), (56.2,124.))}
def render(f, walk=True):
    p = f/N; w = 2*np.pi*p
    if not walk: q = rest.copy(); cloth(q, w, .8); q = np.where(legs | sarm, A, q); return clean(q, op & ~keep & ~legs, 2)
    q = rest.copy(); bob = int(BOB[f]); L = []
    for side, ph in ((-1, p), (1, p+.5)): fx, fy, ft = foot(ph); L.append(dict(side=side, z=fx, lift=fy, ft=ft, x=70.5+side*7.2, g=123+CAM*fx))      # z: toward the viewer
    zl, zr = -np.cos(w+.15), np.cos(w+.15); cloth(q, 2*w, .8, [(70+l['side']*9, 104, np.clip(l['z']/13,-.5,1)) for l in L])
    tilt = np.rint(1.2*zl*np.sign(X-71)*((np.abs(X-71)-4)/10).clip(0,1)*((Y-26)/5).clip(0,1)*((70-Y)/22).clip(0,1)); lag = .5*BOB[(f-1)%N]+.5*BOB[(f-2)%N]-bob
    s = np.hypot(X-68, Y-36); down = ((Y-52)/44).clip(0,1); onc = ((X < 83) & (Y < 101)).astype(float); tail = ((62-X)/28).clip(0,1); ph = 2*w-s*.085-.5
    uc = down**1.5*blur(onc, 2.); us = ((Y-90)/26).clip(0,1)**1.2*(1-blur(onc, 2.))*(Y > 60); uh = ((Y-28)/22).clip(0,1)*((54-Y)/6).clip(0,1)*((np.abs(X-67) < 13) & (Y < 54)); g = np.tanh((X-70)/9)
    up = sum((-l['lift']/7*2.2+max(l['z'],0)/13*.8)*np.exp(-((X-l['x'])/8)**2) for l in L)                                                                    # hem rides up over a lifted heel
    dx = uc*(tail*(1.8*np.sin(ph+1.1)-1.)+.5*np.sin(ph+.6)) + us*g*.6*np.sin(2*w-1.2) + uh*.6*np.sin(2*w-(Y-28)*.16-1.)
    dy = uc*((1.+3.2*tail)*np.sin(ph)+lag*.7-1.2*tail) + us*(lag*.6-up+.6*np.sin(2*w-np.abs(X-70)*.09)) + uh*(1.2*np.sin(2*w-(Y-28)*.16)+lag*.6)
    sx, sy = X, Y-bob
    for _ in range(4): gx = mc(dx, [sy, sx], order=1, mode='nearest'); gy = mc(dy, [sy, sx], order=1, mode='nearest'); sx, sy = X-gx, Y-bob-tilt-gy
    out = sample(q, sx, sy); prot = sample(np.where(keep, 1, ti).astype(A.dtype), sx, sy) == 1; out = clean(out, ~prot, 2)
    under = (out == ti) & (Y > 104) & (X > 48) & (X < 94)                    # from behind, the legs only show below the hem
    for l in sorted(L, key=lambda l: -l['z']):                               # nearer foot first: later parts never paint over it
        sc = 1+.009*l['z']; sh = 1-.016*max(0., 4-l['z']); ft = max(l['ft'],0); heel = 8.*np.sin(ft) if l['lift'] == 0 else 3.5*ft; a, c0 = BT[l['side']]; sole = round(l['g']+l['lift'])+1.; ft_c = np.array([l['x']+.5, sole-round(heel)])
        done = V.draw(out, a, box(c0, ft_c, .92*sc, sc*(1-.12*ft)), under, sh); under &= ~done; an = ft_c-[0,5.4*sc]
        done = V.draw(out, SHI, bone((83.6,103),(85.1,118.8), an-[l['side']*.8,16*sc], an, sc, tmin=.5), under, sh); under &= ~done
        if heel >= 1.5: done = V.draw(out, a, box(c0, np.array([l["x"]+.5, sole-1.]), .8*sc, sc), under & (Y >= ft_c[1]-1) & (np.abs(X-l["x"]) < 2.8), .74); under &= ~done    # lifted heel shows the dark sole
    kk = 1-.075*zr; an = .022*zr; sr = np.array([85.3,39.5])+[0, bob-np.rint(1.2*zr)]; el = sr+turn(np.array([2.9,10.2]), an*.7)*[1,kk]; ha = el+turn(np.array([7.8,22.6]), an*1.3)*[1,kk]; zb = np.cos(w+.15-.7); tb = ha+turn(np.array([26.4,49.2])*[1,1-.05*zb], .022*zb); tb = ha+(tb-ha)*min(1, (126.5-ha[1])/(tb[1]-ha[1]))
    free = np.ones_like(op); V.draw(out, SWD, bone((95.8,72.3),(122.2,121.5), ha, tb), out == ti, thr=.42); V.draw(out, UPR, bone((85.3,39.5),(88.2,49.7), sr, el), free); V.draw(out, FOR, bone((88.2,49.7),(96,72.3), el, ha), free)
    n = label(out != ti, E8)[0]; cnt = np.bincount(n.ravel()); cnt[0] = 0; out[cnt[n] < 12] = ti; return out
V.finish(render, sys.argv[2], rest=rest)
