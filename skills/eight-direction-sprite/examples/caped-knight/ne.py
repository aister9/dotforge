"""NE (three-quarter back) walk in mirrored space, half a cycle later than NW; the sword arm is nearest the viewer.
Usage: python ne.py <project> <out>"""
import sys
from pathlib import Path
sys.path.insert(0, str(Path(__file__).resolve().parents[2]/'scripts'))
from dir8 import *

V = View(sys.argv[1], 'ne', mirror=True)
A0, H, W, X, Y, P, ti, pal, lab = V.A0, V.H, V.W, V.X, V.Y, V.P, V.ti, V.pal, V.lab
poly, clean, dark, sample, C = V.poly, V.clean, V.dark, V.sample, centre
G = V.gait
N, HIP, ANK, BOB, foot, knee = G.N, G.HIP, G.ANK, G.BOB, G.foot, G.knee
# --- clean base: bare arm, slit leg, boots and the visible sword tip come off; what they hid is filled from its neighbours
A = A0.copy(); n = label(A != ti, E8)[0]; A[n != np.bincount(n.ravel())[1:].argmax()+1] = ti; op = A != ti
blade = op & poly([(55,74),(51,71),(46,79),(18,121),(20,124),(26,118),(42,97),(53,78)])
keep = poly([(63,3),(70,3),(76,11),(86,4),(86,8),(79,19),(67,21),(66,26),(63,24)]) | blade; A = clean(A, op & ~keep, 2); rgb = pal[A.clip(0,P-1)].astype(int)
sarm = op & poly([(60,39),(65,39),(65,43),(65,51),(62,55),(59,59),(58,61),(61,62),(61,65),(58,67),(58,71),(55,75),(50,74),(50,70),(53,68),(53,61),(56,55),(58,48),(59,43)]) & ~blade
legL = op & poly([(64,113),(70,113),(71,125),(54,125),(54,121),(62,118)]) & ((Y > 115) | (rgb[...,0]-rgb[...,2] > 55)); legR = op & poly([(84,117),(91,117),(91,125),(81,125),(81,120)]); legs = legL | legR
rest = A.copy(); rest[blade] = ti
for y, x in np.argwhere(legs): rest[y,x] = A[y,x+8] if y < 116 else ti
for y in range(38, 77):
    xs = np.where(sarm[y])[0]
    if not len(xs): continue
    e = 63.5 if y < 54 else 63.5-(y-54)*.21; xr = xs.max()                      # flank silhouette behind the arm
    for x in xs: rest[y,x] = A[y, min(2*xr+1-x, xr+4)] if x >= e else ti
    for x in range(int(e)): rest[y,x] = ti
rest = clean(rest, (rest != ti) & ~keep, 2); body = rest != ti; rr = pal[rest.clip(0,P-1)].astype(int); gold_px = (rr[...,1] > rr[...,0]*.5) & (rr[...,0] > 110)
R = {}; R['hair'] = body & (rr[...,0]-rr[...,1] > 60) & poly([(68,21),(77,18),(88,22),(98,29),(103,42),(100,51),(90,49),(82,49),(75,44),(74,34),(69,28)])
capeP = poly([(68,34),(74,42),(92,47),(101,62),(112,70),(123,81),(119,92),(111,96),(108,93),(103,100),(96,100),(92,93),(86,93),(78,99),(76,86),(74,68),(72,52)]) & body; R['cape'] = capeP & ~R['hair'] & ~gold_px
R['skirt'] = body & poly([(62,64),(73,62),(76,86),(78,99),(88,94),(98,100),(107,109),(100,118),(56,118),(53,110),(57,98),(59,84)]) & ~capeP & (rr[...,0]-rr[...,2] < 110)
LV = lab[:,0][rest.clip(0,P-1)]
tone = V.tones(rest, R)
def cloth(img, w, amp, legs=()):
    s = np.hypot(X-68, Y-36); u = (s/54).clip(0,1); a = amp*4.4*u*np.sin(w-s*.12); tone(img, 'cape', .7*a, -.6*a, .055*amp*u*np.sin(w-s*.12+1.2))
    s = (Y-66).clip(0,None); u = (s/42).clip(0,1); a = amp*2.6*u*np.sin(w-s*.10-(X-64)*.05-.8); add = .035*amp*u*np.cos(w-s*.10)
    for kx, ky, k in legs: add = add + k*.12*np.exp(-((X-kx)/6)**2-((Y-ky)/11)**2)
    tone(img, 'skirt', a, 0, add); s = (X-76).clip(0,None); u = (s/22).clip(0,1); a = amp*3.2*u*np.sin(w-s*.2-1.4); tone(img, 'hair', .4*a, -.9*a, .055*amp*u*np.sin(w-s*.2))
CAM = .23                                    # how far depth moves a foot up or down on screen
UPR = V.art('ne', [(59.8,38.6),(66.2,38.6),(65,43),(65.2,51.8),(59.4,51.8),(59.4,47),(60,43)]); FOR = V.art('ne', [(59.5,47.4),(57.4,52),(56.4,57),(54,62),(53.8,65),(52.4,70),(50.6,71.2),(51.2,73.2),(54,74.4),(55.6,73),(58.2,71),(58.9,68.5),(58.1,66.4),(61.2,64.6),(61.2,61.6),(58.6,63),(58.4,61),(62,56),(64.4,52),(64.4,47.4)])
SWD = V.art('ne', [(55,73.6),(51.6,72.4),(47.6,78),(33.4,99),(19.4,121.6),(20.4,122.8),(24.4,119),(39.6,97.6),(52,77.6)]); SHI = V.art('ne', [(63.8,112.4),(69.8,112.4),(70,119),(63.8,119)])
BT = {1: (V.art('ne', [(63.8,113.4),(69.7,113.4),(70.2,118),(70.2,124.4),(55.4,124.4),(55.4,122.4),(62.6,118.4)]), np.array([67.,124.2])), -1: (V.art('ne', [(84.4,116.4),(90.4,116.4),(90.4,123.8),(82,123.8),(82,120.8),(84,119)]), np.array([87.6,123.6]))}
D45 = .7071
DK = [min((j for j in range(P) if j != ti), key=lambda j: ((lab[j]-t)**2).sum()) for t in ([.24,.03,.02],[.33,.035,.025])]
def render(f, walk=True):
    p = f/N; w = 2*np.pi*p
    if not walk: q = rest.copy(); cloth(q, w, .8); q = np.where(legs | sarm | blade, A, q); return clean(q, op & ~keep & ~legs, 2)
    q = rest.copy(); bob = int(BOB[f]); hip = HIP+[-1.,bob]; L = []
    for side, ph in ((1, p), (-1, p+.5)):    # +1 = left leg: screen-left and nearer the viewer
        fx, fy, ft = foot(ph); a = ANK+[fx,fy]; k = knee(hip, a); zk = hip[0]-k[0]; dep = (fx+side*5.6)*D45
        L.append(dict(side=side, z=dep, zk=zk, lift=fy, ft=ft, hip=np.array([72.-side*3.2, hip[1]]), knee=np.array([72.-side*3.2-zk*.55, k[1]-CAM*D45*zk]), ax=73.5-side*3.6+fx*D45, sole=122.+CAM*dep+fy))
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
    under = (out == ti) & (Y > 104) & (X < 98)                                # legs stay behind the skirt: slit on the left, boots below the hem
    for l in sorted(L, key=lambda l: -l['z']):                               # nearer leg first: later parts never paint over it
        sc = 1+.007*l['z']; sh = 1-.016*max(0., 3-l['z']); ft = l['ft']*.5; a, c0 = BT[l['side']]; fc = np.array([l['ax']+.5, l['sole']+1.]); kn, hp = C(l['knee']), C(l['hip'])
        off = np.array([0.,-8.5]) if l['lift'] else np.array([-8.,0.]) if ft > 0 else np.array([2.,0.]) if ft < 0 else np.zeros(2); an = fc+off+turn((np.array([-.6,-9.4])-off)*sc, -ft); th = (kn-hp)/max(np.hypot(*(kn-hp)),1)
        for a, g in ((a, box(c0+off, fc+off, sc, sc, -ft)), (SHI, bone((66.7,90),(66.7,115), kn, an, sc, tmin=23.4))): under &= ~V.draw(out, a, g, under, sh)
    z = .16*zl; sw = lambda b, t: b+np.array([-D45*b[1]*np.sin(t), b[1]*(np.cos(t)-1)-CAM*D45*b[1]*np.sin(t)]); zb = -np.cos(w+.15-.7); free = np.ones_like(op)       # sword arm, nearest to the viewer
    sr = np.array([62.6-2.-1.4*zl, 39.+bob-np.rint(.9*zl)]); el = sr+sw(np.array([.2,10.6]), z); ha = el+sw(np.array([-9.2,22.8]), z*1.25); tb = ha+turn(np.array([-33.4,48.4]), .045*zb); tb = ha+(tb-ha)*min(1, (125.5-ha[1])/(tb[1]-ha[1]))
    V.draw(out, SWD, bone((53.6,73),(20,121.8), ha, tb), out == ti, thr=.42); V.draw(out, UPR, bone((62.6,39.4),(62.6,49.8), sr, el), free); V.draw(out, FOR, bone((62.6,49.8),(53.6,72.8), el, ha), free)
    n = label(out != ti, E8)[0]; cnt = np.bincount(n.ravel()); cnt[0] = 0; out[cnt[n] < 12] = ti; return out
V.finish(render, sys.argv[2], rest=rest, half_cycle=True)
