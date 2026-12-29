"""NW (three-quarter back) walk: the shared gait projected at 135 degrees; forward is upper-left. Legs stay behind the skirt.
Usage: python nw.py <project> <out>"""
import sys
from pathlib import Path
sys.path.insert(0, str(Path(__file__).resolve().parents[2]/'scripts'))
from dir8 import *

V = View(sys.argv[1], 'nw')
A0, H, W, X, Y, P, ti, pal, lab = V.A0, V.H, V.W, V.X, V.Y, V.P, V.ti, V.pal, V.lab
poly, clean, dark, sample, C = V.poly, V.clean, V.dark, V.sample, centre
G = V.gait
N, HIP, ANK, BOB, foot, knee = G.N, G.HIP, G.ANK, G.BOB, G.foot, G.knee
# --- clean base: bare arm, slit leg, boots and the visible sword tip come off; what they hid is filled from its neighbours
A = A0.copy(); n = label(A != ti, E8)[0]; A[n != np.bincount(n.ravel())[1:].argmax()+1] = ti; op = A != ti
tip = op & poly([(103,113),(105,113),(109,121),(106,121)]) & (Y >= 113)
keep = poly([(66,3),(88,3),(87,12),(81,20),(72,21),(69,27),(66,24)]) | tip; A = clean(A, op & ~keep, 2); rgb = pal[A.clip(0,P-1)].astype(int)
arm = op & poly([(65,47),(69,48),(68,56),(66,61),(64,66),(64,73),(62,75),(58,73),(58,69),(61,62),(63,54)]) & (lab[:,0][A.clip(0,P-1)] > .40); arm |= op & (X < 65) & (Y >= 50) & (Y <= 75) & (X+Y*.36 < 90.5)
legL = op & poly([(60,79),(63,79),(65,88),(65,103),(66,112),(67,124),(55,124),(55,121),(60,116),(61,100),(60,90)]); legR = op & poly([(81,113),(87,113),(88,124),(80,124)]); legs = legL | legR
rest = A.copy(); rest[tip | legL] = ti
for y, x in np.argwhere(legR): rest[y,x] = A[y,x-8] if y < 117 else ti
for y in range(46, 77):
    xs = np.where(arm[y])[0]
    if not len(xs): continue
    e = 65.6 if y < 58 else 65.6-(y-58)*.24; xr = xs.max()                       # flank silhouette behind the arm
    for x in xs: rest[y,x] = A[y, min(2*xr+1-x, xr+4)] if x >= e else ti
    for x in range(int(e)): rest[y,x] = ti
rest = clean(rest, (rest != ti) & ~keep, 2); body = rest != ti; rr = pal[rest.clip(0,P-1)].astype(int); gold_px = (rr[...,1] > rr[...,0]*.5) & (rr[...,0] > 110)
R = {}; R['hair'] = body & (rr[...,0]-rr[...,1] > 60) & poly([(70,24),(80,19),(91,23),(103,29),(107,43),(103,51),(92,47),(84,46),(80,38),(76,30)])
capeP = poly([(65,33),(78,37),(92,46),(101,62),(112,70),(125,83),(119,97),(112,89),(107,93),(105,99),(97,99),(92,92),(79,99),(77,92),(73,68),(69,52)]) & body; R['cape'] = capeP & ~R['hair'] & ~gold_px
R['skirt'] = body & poly([(62,64),(72,70),(77,92),(79,99),(92,92),(98,99),(109,111),(100,118),(64,118),(64,95),(60,78)]) & ~capeP
LV = lab[:,0][rest.clip(0,P-1)]
tone = V.tones(rest, R)
def cloth(img, w, amp, legs=()):
    s = np.hypot(X-68, Y-36); u = (s/54).clip(0,1); a = amp*4.4*u*np.sin(w-s*.12); tone(img, 'cape', .7*a, -.6*a, .055*amp*u*np.sin(w-s*.12+1.2))
    s = (Y-66).clip(0,None); u = (s/42).clip(0,1); a = amp*2.6*u*np.sin(w-s*.10-(X-64)*.05-.8); add = .035*amp*u*np.cos(w-s*.10)
    for kx, ky, k in legs: add = add + k*.12*np.exp(-((X-kx)/6)**2-((Y-ky)/11)**2)
    tone(img, 'skirt', a, 0, add); s = (X-76).clip(0,None); u = (s/22).clip(0,1); a = amp*3.2*u*np.sin(w-s*.2-1.4); tone(img, 'hair', .4*a, -.9*a, .055*amp*u*np.sin(w-s*.2))
CAM = .23                                    # how far depth moves a foot up or down on screen
ARU = V.art('nw', [(65.4,47.6),(69.6,48.4),(69,55),(67.4,62),(61.8,62),(63.2,54.6)], True); ARF = V.art('nw', [(62,58.4),(67.2,58.4),(64.6,64),(63.7,68),(63.8,72),(63,74.6),(59,74),(59,69),(60.8,63)], True)
THI = V.art('nw', [(61.2,81),(64.4,81),(66.2,89.4),(66,92.4),(61.6,92.4),(61.2,88)]); SHI = V.art('nw', [(61.6,88.6),(66,88.6),(66.2,100),(66.6,112),(67.2,119),(61.4,119),(62,108)])
BT = {1: (V.art('nw', [(61.6,113.4),(66.6,113.4),(67.4,118),(67.8,124.4),(55.6,124.4),(55.6,122),(61,117.6)]), np.array([64.6,124.2])), -1: (V.art('nw', [(81.8,114.6),(86.8,114.6),(87.6,124.2),(80,124.2),(80,122),(82,119.6)]), np.array([84.8,123.8]))}
TIP = V.art('nw', [(102.8,113),(104.4,112.6),(108,119.6),(106.6,120)]); D45 = .7071
DK = [min((j for j in range(P) if j != ti), key=lambda j: ((lab[j]-t)**2).sum()) for t in ([.24,.03,.02],[.33,.035,.025])]
def render(f, walk=True):
    p = f/N; w = 2*np.pi*p
    if not walk: q = rest.copy(); cloth(q, w, .8); q = np.where(legs | arm | tip, A, q); return clean(q, op & ~keep & ~legs, 2)
    q = rest.copy(); bob = int(BOB[f]); hip = HIP+[-1.,bob]; L = []
    for side, ph in ((1, p), (-1, p+.5)):    # +1 = left leg: screen-left and nearer the viewer
        fx, fy, ft = foot(ph); a = ANK+[fx,fy]; k = knee(hip, a); zk = hip[0]-k[0]; dep = (fx+side*5.6)*D45
        L.append(dict(side=side, z=dep, zk=zk, lift=fy, ft=ft, hip=np.array([72.-side*3.2, hip[1]]), knee=np.array([72.-side*3.2-zk*.55, k[1]-CAM*D45*zk]), ax=73.-side*4.+fx*D45, sole=122.+CAM*dep+fy))
    zl, zr = -np.cos(w+.15), np.cos(w+.15); cloth(q, 2*w, .8, [(l['ax'], 104, np.clip(l['z']/13,-.5,1)) for l in L])
    lean = -np.rint((2.2+.6*np.cos(2*w-.5))*((60-Y)/28).clip(0,1)); rows = ((Y-28)/5).clip(0,1)*((56-Y)/8).clip(0,1)            # waist y 52-60 stays put
    tilt = np.rint(.9*zl*np.sign(X-75)*((np.abs(X-75)-3)/7).clip(0,1)*((Y-27)/5).clip(0,1)*((62-Y)/14).clip(0,1)*np.where(X > 75, .6, 1))
    lag = .5*BOB[(f-1)%N]+.5*BOB[(f-2)%N]-bob; s = np.hypot(X-68, Y-36); ph = 2*w-s*.075-.6
    uc = ((X-86)/30).clip(0,1)*((Y-44)/34).clip(0,1); uc = uc*uc*(3-2*uc); ue = ((Y-58)/38).clip(0,1)**1.4*((X-72)/6).clip(0,1)*(1-uc)*((104-Y)/7).clip(0,1)     # loose tail, near edge
    uh = ((X-80)/20).clip(0,1)*((54-Y)/8).clip(0,1)*(Y > 20); us = ((Y-82)/34).clip(0,1)**1.3*(1-uc)*(1-ue); v = ((X-62)/42).clip(0,1); front, back = min(l['ax'] for l in L)-73, max(l['ax'] for l in L)-73
    dx = uc*(2.8*np.sin(ph+1.1)+1.5) + ue*(1.1*np.sin(2*w-1.6)+.4) + uh*(1.7*np.sin(2*w-(X-80)*.12)+1.2) + us*((front*.12+.6)*(1-v)+(back*.18-1.4)*v) - .22*max(L[0]['zk'],0)*np.exp(-((Y-88)/14)**2)*((72-X)/9).clip(0,1) - 1.4*zl*rows*((74-X)/6).clip(0,1)
    dy = uc*(4.4*np.sin(ph)-2.2+lag*.8) + ue*(1.2*np.sin(2*w-1.9)+lag*.6) + uh*(2.8*np.sin(2*w-(X-80)*.12-1.2)-.5+lag*.6) + us*(lag*.6+v*1.1*np.sin(2*w-1.))
    sx, sy = X-lean, Y-bob-tilt
    for _ in range(4): gx = mc(dx, [sy, sx], order=1, mode='nearest'); gy = mc(dy, [sy, sx], order=1, mode='nearest'); sx, sy = X-lean-gx, Y-bob-tilt-gy
    out = sample(q, sx, sy); prot = sample(np.where(keep, 1, ti).astype(A.dtype), sx, sy) == 1; out = clean(out, ~prot, 2); cw = sample(np.where(capeP, 1, ti).astype(A.dtype), sx, sy) == 1
    under = (out == ti) & (Y > 78) & (X < 98)                                # legs stay behind the skirt: slit on the left, boots below the hem
    for l in sorted(L, key=lambda l: -l['z']):                               # nearer leg first: later parts never paint over it
        sc = 1+.007*l['z']; sh = 1-.016*max(0., 3-l['z']); ft = l['ft']*.75; a, c0 = BT[l['side']]; fc = np.array([l['ax']+.5, l['sole']+1.]); kn, hp = C(l['knee']), C(l['hip'])
        off = np.array([0.,-8.5]) if l['lift'] else np.array([-8.,0.]) if ft > 0 else np.array([2.,0.]) if ft < 0 else np.zeros(2); an = fc+off+turn((np.array([-.6,-9.4])-off)*sc, -ft); th = (kn-hp)/max(np.hypot(*(kn-hp)),1)
        for a, g in ((a, box(c0+off, fc+off, sc, sc, -ft)), (SHI, bone((63.7,89.6),(64.2,115), kn, an, sc)), (THI, bone((62.9,82),(63.7,89.6), kn-th*7.7, kn, 1.05*sc, tmin=.4))): under &= ~V.draw(out, a, g, under, sh)
    skirt0 = sample(q, sx, sy) != ti                                         # inside of the skirt closes the slit between leg and cloth
    for y in range(80, 116):
        e = np.where(skirt0[y])[0]; g = np.where((out[y] != ti) & ~skirt0[y])[0]
        if len(e) and len(g) and g.min() < e.min():
            for x in range(g.min(), e.min()):
                if out[y,x] == ti: out[y,x] = DK[0] if e.min()-x > 1 or y < 96 else DK[1]
    zb = np.cos(w+.15-.7); d = np.array([-1.6*zb, .6*bob]); V.draw(out, TIP, bone((103.4,113),(107.2,119.8), np.array([103.4,113])+d, np.array([107.2,119.8])+d+[-.5*zb,0], tmin=.5), (out == ti) & (Y > 104) & (X < 112), thr=.36)
    z = .25*zl-.10; sw = lambda b, t: b+np.array([-D45*b[1]*np.sin(t), b[1]*(np.cos(t)-1)-CAM*D45*b[1]*np.sin(t)])                   # bare left arm, swinging under the cape edge
    sa = np.array([67.4-2.-1.4*zl, 48.+bob-np.rint(.9*zl)]); el = sa+sw(np.array([-2.3,12.]), z); tp = el+sw(np.array([-3.,14.4]), z+.08+.08*zl)
    V.draw(out, ARU, bone((67.4,48),(65.1,60), sa, el), ~cw); V.draw(out, ARF, bone((65.1,60),(62.1,74.4), el, tp), ~cw)
    n = label(out != ti, E8)[0]; cnt = np.bincount(n.ravel()); keepn = cnt >= 12; keepn |= np.bincount(n[(Y > 110) & (X > 95)], minlength=len(cnt)) > 3; keepn[0] = True; out[~keepn[n]] = ti; return out
V.finish(render, sys.argv[2], rest=rest)
