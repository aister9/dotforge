"""SE (three-quarter front) walk in mirrored space, half a cycle later than SW; the blade crosses in front of the skirt.
Usage: python se.py <project> <out>"""
import sys
from pathlib import Path
sys.path.insert(0, str(Path(__file__).resolve().parents[2]/'scripts'))
from dir8 import *

V = View(sys.argv[1], 'se', mirror=True)
A0, H, W, X, Y, P, ti, pal, lab = V.A0, V.H, V.W, V.X, V.Y, V.P, V.ti, V.pal, V.lab
poly, clean, dark, sample, C = V.poly, V.clean, V.dark, V.sample, centre
G = V.gait
N, HIP, ANK, BOB, foot, knee = G.N, G.HIP, G.ANK, G.BOB, G.foot, G.knee
# --- clean base
A = A0.copy(); n = label(A != ti, E8)[0]; A[n != np.bincount(n.ravel())[1:].argmax()+1] = ti; op = A != ti
blade = op & poly([(84,74),(80,74),(71,87),(66,100),(62,111),(59,120),(61,122),(65,113),(72,100),(77,88),(83,77)])
keep = poly([(61,4),(84,4),(82,18),(76,22),(76,29),(67,28),(64,20)]) | blade; A = clean(A, op & ~keep, 2)
rgb = pal[A.clip(0,P-1)].astype(int); red = rgb[...,0]-rgb[...,1] > 70
# --- take the wide-stance legs out and close the lining behind them
DK = [int(dark(np.array([[int(np.bincount(A[op & (Y > 95) & (Y < 112) & (X > 66) & (X < 80)]).argmax())]]), f)[0,0]) for f in (.36,.44,.54,.64)]
NS = A.copy()                               # the cloth without the sword lying across it
for y in range(73, 123):
    xs = np.where(blade[y])[0]
    if len(xs): a, b = xs.min(), xs.max(); m = (a+b+1)//2; NS[y,a:b+1] = [A[y,2*a-1-x] if x < m else A[y,2*b+1-x] for x in range(a,b+1)]
legR = poly([(60,79),(65,79),(66,88),(67,97),(65,104),(64,116),(65,123),(49,123),(49,120),(57,114),(59,104),(59,90)]); legL = poly([(82,105),(88,109),(88,125),(77,125),(77,122),(82,117)])
opening = poly([(64,78),(60,78),(59,90),(58,104),(58,116),(63,117),(72,118),(82,117),(88,117),(88,109),(82,104),(76,101),(68,92),(65,84)]) & op
rest = NS.copy(); boots = op & (Y >= 115) & (((X >= 48) & (X <= 65)) | ((X >= 77) & (X <= 89))); rest[boots & ((Y >= 118) | (X < 59))] = ti
_m = lambda a: int(np.bincount(a[a != ti]).argmax()); _c = _m(NS[100:112, 70:78].ravel()); DK = [int(dark(np.array([[_c]]), f)[0,0]) for f in (.42,.52,.62,.74)]
def fold(y, x, lo, hi): n = hi-lo+1; k = (x-lo) % (2*n); return NS[y, lo+(k if k < n else 2*n-1-k)]      # neighbouring folds, mirrored back and forth
for y in range(76, 118):
    d = np.where(opening[y] & (rest[y] != ti))[0]
    if not len(d): continue
    a = np.where(legR[y])[0]; b = np.where(legL[y])[0]; lo = (a.max()+2) if len(a) else d.min(); hi = min(b.min()-2 if len(b) else 99, np.where(opening[y])[0].max()-1)
    for i, x in enumerate(d):
        if hi-lo < 3 or y < 95: t = (y-80)/6+(.7 if 1 < i < len(d)-2 else 0)+((x*3+y//3) % 4 == 0)*.6; rest[y,x] = DK[int(np.clip(t,0,3))]
        elif legR[y,x] or legL[y,x] or x < lo or x > hi: rest[y,x] = fold(y,x,lo,hi)
arm = op & cv2.dilate(poly([(85,39),(78,39),(78,43),(79,48),(80,54),(81,61),(80,67),(80,70),(79,73),(82,75),(85,73),(87,69),(88,65),(88,62),(86,61),(87,55),(87,49),(85,44)]).astype(np.uint8), np.ones((1,3))).astype(bool) & (Y >= 39) & (Y <= 75)
gm = opening & (rest != ti) & (Y >= 88) & (pal[rest.clip(0,P-1)][...,0].astype(int)-pal[rest.clip(0,P-1)][...,2] > 62)       # scraps of leg or sword gold in the lining
iy, ix = edt(~(opening & (rest != ti) & ~gm & (Y >= 95)), return_indices=True)[1]; rest[gm] = rest[iy, ix][gm]
LD = sorted({int(i) for i in A[52:62, 88:93].ravel() if i != ti}, key=lambda i: lab[i,0]); LD = LD[:3]
for y in range(38, 77):                      # cloak lining outside the hip line, waist and skirt inside it
    xs = np.where(arm[y])[0]
    if not len(xs): continue
    e = 80 if y < 60 else 80+(y-60)*.42
    for x in xs:
        k = x-xs.min()+1; run = [i for i in A[y,xs.max()+1:xs.max()+5] if i != ti and lab[i,0] < .36]
        if x > e: rest[y,x] = run[(x//2) % len(run)] if y > 54 and run else LD[(x//2) % len(LD)]
        elif y < 60: rest[y,x] = A[y, max(2*xs.min()-1-x, xs.min()-6)]
        else: rest[y,x] = rest[y-int(round(.67*k)), x-k]     # follow the diagonal folds
sarm = op & poly([(62,50),(59,50),(56,58),(53,66),(53,72),(56,75),(59,73),(59,66),(60,60),(62,55)]) & (rgb[...,0] > 95) & (rgb[...,0]-rgb[...,1] < 95); sarm |= op & (Y > 50) & (Y < 75) & (X < 60.4-(Y-50)*.12)
sword_art = np.where(sarm, A, ti); base_full = rest.copy(); rest[sarm] = ti
src0 = rest.copy()
for y, x in np.argwhere(opening & (Y >= 96) & (rest != ti)):             # calm the closed lining: majority along each fold
    v = [i for i in src0[max(y-2,96):y+3, x] if i != ti]; rest[y,x] = sorted(v, key=lambda i: lab[i,0])[len(v)//2]
edge = (cv2.dilate(opening.astype(np.uint8), np.ones((5,5))) > 0) & (Y > 90) & (Y < 100) & (rest != ti) & (lab[:,0][rest.clip(0,P-1)] > .80)
for y, x in np.argwhere(edge): v = [i for i in rest[y-2:y+3, x-2:x+3].ravel() if i != ti and lab[i,0] <= .80]; rest[y,x] = sorted(v, key=lambda i: lab[i,0])[len(v)*2//3] if v else rest[y,x]
rest = clean(rest, (rest != ti) & ~keep, 3); body = rest != ti
R = {}; R['hair'] = body & red & (poly([(76,19),(82,20),(93,23),(101,28),(105,40),(101,51),(92,49),(88,42),(88,31),(78,28)]) | poly([(66,22),(69,22),(70,29),(67,29)]))
R['cape'] = body & poly([(79,42),(87,40),(93,48),(122,81),(117,97),(112,87),(107,94),(100,94),(96,90),(90,81),(86,72),(81,60)]) & ~R['hair']
R['lining'] = body & opening; R['chest'] = body & poly([(62,36),(76,36),(76,48),(64,48)]) & (rgb[...,0]-rgb[...,2] > 50)
R['skirt'] = body & poly([(60,58),(80,58),(87,74),(92,82),(98,92),(107,109),(104,119),(43,116),(42,106),(48,92),(56,78)]) & ~R['cape'] & ~R['lining'] & (rgb[...,0]-rgb[...,2] < 110)
LV = lab[:,0][rest.clip(0,P-1)]
tone = V.tones(rest, R, {'cape': 14.})
def cloth(img, w, amp, knees=()):
    s = np.hypot(X-82, Y-40); u = (s/50).clip(0,1); a = amp*4.*u*np.sin(w-s*.13); tone(img, 'cape', .85*a, -.5*a, .05*amp*u*np.sin(w-s*.13+1.2))
    s = (Y-62).clip(0,None); u = (s/45).clip(0,1); side = np.tanh((X-71)/6); a = amp*2.8*u*np.sin(w-s*.10-np.abs(X-71)*.05-.8); add = .035*amp*u*np.cos(w-s*.10)
    for kx, ky, k in knees: add = add + k*(.13*np.exp(-((X-kx)/4.5)**2-((Y-ky)/11)**2)) - max(k,0)*.08*np.exp(-((X-kx-7*np.sign(kx-70))/4)**2-((Y-ky-10)/13)**2)
    tone(img, 'skirt', a*side, 0, add); tone(img, 'lining', .6*a, 0, -.07)
    s = (X-76).clip(0,None); u = (s/20).clip(0,1); a = amp*3.*u*np.sin(w-s*.22-1.6); tone(img, 'hair', .4*a, -.9*a, .06*amp*u*np.sin(w-s*.22))
# --- leg and arm drawing
BOOT = {'flat': ["..2431..","..KKKK..","..2431..",".124431.",".134431.",".244432.",".243321.","..KKKK.."],
        'heel': ["..2431..","..KKKK..",".124421.",".244431.",".244432.",".134421.",".011110.","..KKKK.."],
        'toe':  ["..2431..","..KKKK..","..3431..",".134431.",".134421.",".234421.",".124421.","..2431..","..1321..","...KK..."]}
def boot(dst, kind, cx, sole, rp, out, clip): # out: toes turn slightly outward, by whole pixels
    rows = BOOT[kind]; n = len(rows)
    for r, row in enumerate(rows):
        for q, ch in enumerate(row):
            if ch == '.': continue
            y = int(sole)-n+1+r; x = int(round(cx))-4+q+(out if r >= n-4 else 0)
            if 0 <= y < H and clip[y,x]: dst[y,x] = K if ch == 'K' else rp[int(ch)]
CAM = .23                                    # how far depth moves a foot up or down on screen
UPR = V.art('se', [(85.4,38.4),(78,38.4),(78.6,43),(79.6,48),(79.4,52),(87.8,52),(87,47.6),(85.2,44)]); FOR = V.art('se', [(87.8,47.4),(80,47.4),(80.2,52),(81.2,58),(81.8,63),(80.8,67),(81,70),(79.8,71),(80,73.4),(83,75),(85.4,73),(85,71),(87,69.4),(86.6,66.4),(88.8,65.4),(88.8,62),(86.4,62),(85.8,61),(87.4,55),(88.2,50)])
SWD = V.art('se', [(83.6,73),(80.2,73),(72,88),(66.6,101),(62.2,112),(60.2,120.6),(61.2,121.4),(64.4,113),(71,100),(76.2,88),(83.4,76)])
ARU = V.art('se', [(62.4,50),(58.8,50),(55.4,61.5),(59.8,61.5)], True); ARF = V.art('se', [(59.8,59.5),(56,59.5),(53.4,68),(53.6,72),(56,73.8),(58.6,72),(58.4,66)], True)
THI = V.art('se', [(64.4,79.6),(60,79.6),(60,88.8),(65,88.8)]); SHI = V.art('se', [(66.8,87.6),(60,87.6),(59.6,100),(59,108),(58,114.4),(60.6,114.6),(62.6,109),(65,103),(67,97)])
_b = (V.art('se', [(78.2,124.4),(78.2,122.6),(81.6,118.4),(82,113.8),(87.2,113.8),(88.4,118),(88.4,124.4)]), np.array([85.2,124.])); BT = {1: _b, -1: _b}
D45 = .7071
def render(f, walk=True):
    p = f/N; w = 2*np.pi*p
    if not walk:
        q = rest.copy(); cloth(q, w, .8); m = opening | boots | arm | sarm | blade | legL & op; q = np.where(m, A, q); return clean(q, op & ~keep, 2)
    q = rest.copy(); bob = int(BOB[f]); hip = HIP+[-1.,bob]; L = []
    for side, ph in ((1, p), (-1, p+.5)):    # +1 = left leg: screen-right and nearer the viewer
        fx, fy, ft = foot(ph); a = ANK+[fx,fy]; k = knee(hip, a); zk = hip[0]-k[0]; dep = (-fx+side*5.6)*D45
        L.append(dict(side=side, z=dep, zk=zk, lift=fy, ft=ft, hip=np.array([70.5+side*3.2, hip[1]]), knee=np.array([70.5+side*3.6-zk*D45, k[1]+CAM*D45*zk]), ax=71.5+side*4.+fx*D45, sole=123+CAM*dep+fy))
    cloth(q, 2*w, .8, [(l['knee'][0], 88, np.clip(l['zk']/13,-.4,1)) for l in L]); zl, zr = -np.cos(w+.15), np.cos(w+.15)
    lean = -np.rint((2.6+.6*np.cos(2*w-.5))*((58-Y)/26).clip(0,1)); rows = ((Y-28)/5).clip(0,1)*((54-Y)/8).clip(0,1)                  # waist y 50-56 stays put
    tilt = np.rint(.9*zl*np.sign(X-70)*((np.abs(X-70)-4)/8).clip(0,1)*((Y-26)/5).clip(0,1)*np.where(X > 70, (74-Y)/24, (58-Y)/12).clip(0,1)); tone(q, 'chest', 2.*zl, 0, .05*zl*np.tanh((X-70)/4))
    lag = .5*BOB[(f-1)%N]+.5*BOB[(f-2)%N]-bob; s = np.hypot(X-84, Y-42); uc = ((X-90)/28).clip(0,1)*((Y-42)/32).clip(0,1); uc = uc*uc*(3-2*uc); ph = 2*w-s*.075-.6
    uh = ((X-82)/18).clip(0,1)*((54-Y)/8).clip(0,1)*(Y > 20); uk = ((Y-76)/40).clip(0,1)**1.3*((X-(46-(Y-76)*.4)) > 2); v = ((X-54)/44).clip(0,1); front, back = min(l['ax'] for l in L)-71, max(l['ax'] for l in L)-71
    dx = uc*(3.*np.sin(ph+1.1)+1.5) + uh*(1.7*np.sin(2*w-(X-82)*.12)+1.2) + uk*(1-uc)*((front*.22+1.)*(1-v)+(back*.18-1.4)*v) - 1.5*zl*rows*((X-72)/6).clip(0,1) - 1.*zr*rows*((66-X)/4).clip(0,1)
    dy = uc*(4.8*np.sin(ph)-2.5+lag*.8) + uh*(2.8*np.sin(2*w-(X-82)*.12-1.2)-.5+lag*.6) + uk*(1-uc)*(lag*.6+v*1.1*np.sin(2*w-1.))
    sx, sy = X-lean, Y-bob-tilt
    for _ in range(4): gx = mc(dx, [sy, sx], order=1, mode='nearest'); gy = mc(dy, [sy, sx], order=1, mode='nearest'); sx, sy = X-lean-gx, Y-bob-tilt-gy
    out = sample(q, sx, sy); wm = sample(np.where(opening, 1, ti).astype(A.dtype), sx, sy) == 1; hem = np.zeros_like(op)
    for x in range(40, 112):
        ys = np.where(out[:,x] != ti)[0]; ys = ys[ys > 98]; hem[(ys.max()+1 if len(ys) else 112):, x] = True
    clip = wm | hem
    for l in sorted(L, key=lambda l: l['z']):
        sc = 1+.007*l['z']; sh = 1-.016*max(0., 3-l['z']); ft = l['ft']*.75; a, c0 = BT[l['side']]; fc = np.array([l['ax']+.5, l['sole']+1.]); kn, hp = C(l['knee']), C(l['hip'])
        off = np.array([0.,-8.5]) if l['lift'] else np.array([-5.,0.]) if ft > 0 else np.array([2.5,0.]) if ft < 0 else np.zeros(2); an = fc+off+turn((np.array([0.,-9.4])-off)*sc, -ft); th = (kn-hp)/max(np.hypot(*(kn-hp)),1)
        V.draw(out, THI, bone((62,81.5),(62.6,88.5), kn-th*7.7, kn, 1.05*sc, tmin=.4), wm, sh); V.draw(out, SHI, bone((62.8,88.5),(60.2,114.4), kn, an, sc), clip, sh); V.draw(out, a, box(c0+off, fc+off, sc, sc, -ft), clip, sh)
    free = np.ones_like(op); z = .42*zl; sw = lambda b, t: b+np.array([-D45*b[1]*np.sin(t), b[1]*(np.cos(t)-1)+CAM*D45*b[1]*np.sin(t)])                                      # swing in the 45-degree plane
    sr = np.array([60.4-1.*zr, 48.5+bob+np.rint(.9*zr)]); el = sr+sw(np.array([-2.8,11.5]), .30*zr); tp = el+sw(np.array([-2.4,13.6]), .30*zr+.06); far = out == ti                            # bare far arm passes behind the body
    V.draw(out, ARU, bone((61,49),(57.8,60.5), sr, el), far); V.draw(out, ARF, bone((57.8,60.5),(55.4,73.6), el, tp), far)
    z = .20*zl; sa = np.array([82.-1.8-1.5*zl, 39.+bob+np.rint(.9*zl)]); el = sa+sw(np.array([1.4,11.]), z); ha = el+sw(np.array([-.9,22.6]), z*1.25); zb = -np.cos(w+.15-.7); tb = ha+turn(np.array([-21.2,47.8]), .05*zb); tb = ha+(tb-ha)*min(1, (125.5-ha[1])/(tb[1]-ha[1]))
    V.draw(out, SWD, bone((82.4,73),(61,120.8), ha, tb), free, thr=.42); V.draw(out, UPR, bone((82,38.6),(83.4,49.6), sa, el), free); V.draw(out, FOR, bone((83.4,49.6),(82.5,72.4), el, ha), free)
    prot = (sample(np.where(keep, 1, ti).astype(A.dtype), sx, sy) == 1) | (Y > 112) | ((X > 72) & (X < 94) & (Y > 58) & (Y < 82)) | ((X < 62) & (Y > 48) & (Y < 78)) | ((Y > 72) & (np.abs(X-(ha[0]+(tb[0]-ha[0])*(Y-ha[1])/(tb[1]-ha[1]))) < 3)); out = clean(out, ~prot, 2); n = label(out != ti, E8)[0]; cnt = np.bincount(n.ravel()); cnt[0] = 0; out[cnt[n] < 12] = ti; return out
V.finish(render, sys.argv[2], rest=rest, half_cycle=True)
