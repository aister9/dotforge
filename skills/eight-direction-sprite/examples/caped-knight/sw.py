"""SW (three-quarter front) walk: the shared gait projected at 45 degrees; forward is lower-left.
Usage: python sw.py <project> <out>"""
import sys
from pathlib import Path
sys.path.insert(0, str(Path(__file__).resolve().parents[2]/'scripts'))
from dir8 import *

V = View(sys.argv[1], 'sw')
A0, H, W, X, Y, P, ti, pal, lab = V.A0, V.H, V.W, V.X, V.Y, V.P, V.ti, V.pal, V.lab
poly, clean, dark, sample, C = V.poly, V.clean, V.dark, V.sample, centre
G = V.gait
N, HIP, ANK, BOB, foot, knee = G.N, G.HIP, G.ANK, G.BOB, G.foot, G.knee
# --- clean base
A = A0.copy(); n = label(A != ti, E8)[0]; A[n != np.bincount(n.ravel())[1:].argmax()+1] = ti; op = A != ti
blade = op & poly([(52,75),(47,74),(17,120),(22,122),(38,98),(48,81)])
keep = poly([(61,4),(84,4),(82,18),(76,22),(76,29),(67,28),(64,20)]) | blade; A = clean(A, op & ~keep, 2)
rgb = pal[A.clip(0,P-1)].astype(int); red = rgb[...,0]-rgb[...,1] > 70
# --- take the wide-stance legs out and close the lining behind them
DK = [int(dark(np.array([[int(np.bincount(A[op & (Y > 95) & (Y < 112) & (X > 66) & (X < 80)]).argmax())]]), f)[0,0]) for f in (.36,.44,.54,.64)]
legR = poly([(71,76),(75,77),(79,86),(82,96),(85,108),(88,118),(88,124),(78,124),(82,117),(80,108),(75,96),(72,86),(70,80)]); legL = poly([(61,98),(67,95),(67,103),(64,113),(64,124),(50,124),(50,122),(59,115),(60,108)])
opening = poly([(71,75),(75,77),(79,84),(82,93),(85,103),(87,117),(59,117),(59,104),(64,98),(67,95),(69,88),(70,80)]) & op
rest = A.copy(); boots = op & (Y >= 117) & (((X >= 49) & (X <= 65)) | ((X >= 78) & (X <= 88))); rest[boots] = ti
for y in range(76, 117):
    d = np.where(opening[y])[0]
    if not len(d): continue
    s = d[~(legR[y,d] | legL[y,d])]
    if y < 94: rest[y,d] = [DK[min(3, max(0, (y-84)//4) + (2 < i < len(d)-3))] for i in range(len(d))]; continue
    free = [x for x in range(62, 86) if op[y,x] and not (legR[y,x] or legL[y,x])]; lo = min(free); hi = max(x for x in free if x < np.where(legR[y])[0].min())   # clean folds between the drawn legs
    for x in d:                              # behind a leg: the neighbouring folds mirrored, at their own size
        if legR[y,x] or legL[y,x] or x > hi: rest[y,x] = A[y, min(max(2*hi+1-x if x > hi else 2*lo-1-x, lo), hi)] if not (y >= 114 and x < lo) else ti
arm = op & poly([(84,49),(89,50),(89,60),(90,70),(87,75),(84,72),(86,64),(83,56)]) & (rgb[...,0] > 95)
arm = arm | (cv2.dilate(arm.astype(np.uint8), np.ones((1,3)))>0) & (rgb[...,0] > 95) & (Y > 50) & (Y < 76) & (X > 82) & (X < 92)
for y in range(49, 77):
    xs = np.where(arm[y])[0]
    if len(xs): run = sorted(A[y,xs.max()+1:xs.max()+6], key=lambda i: lab[i,0]); rest[y,xs] = run[1]
sarm = op & poly([(58,39),(62,39),(63,43),(62,47),(62,52),(59,57),(56,62),(57,64),(56,68),(52,76),(47,76),(48,68),(51,60),(54,52),(57,46)]) & ~((rgb[...,0]-rgb[...,1] > 38) & (rgb[...,1] < 62) & (X > 56)) & ~blade
sarm |= op & (Y >= 52) & (Y <= 76) & (X > 42) & (X+.5 < 60-(Y-50)*.13)
sword_art = np.where(sarm, A, ti); base_full = rest.copy(); rest[sarm | blade] = ti
rest[(Y >= 44) & (Y <= 57) & (X < 62-(Y-51).clip(0,None)*.4)] = ti      # last scraps of the old elbow
src0 = rest.copy()
for y, x in np.argwhere(opening & (Y >= 96) & (rest != ti)):             # calm the closed lining: majority along each fold
    v = [i for i in src0[max(y-2,96):y+3, x] if i != ti]; rest[y,x] = sorted(v, key=lambda i: lab[i,0])[len(v)//2]
edge = (cv2.dilate(opening.astype(np.uint8), np.ones((5,5))) > 0) & (Y > 90) & (Y < 100) & (rest != ti) & (lab[:,0][rest.clip(0,P-1)] > .80)
for y, x in np.argwhere(edge): v = [i for i in rest[y-2:y+3, x-2:x+3].ravel() if i != ti and lab[i,0] <= .80]; rest[y,x] = sorted(v, key=lambda i: lab[i,0])[len(v)*2//3] if v else rest[y,x]
rest = clean(rest, (rest != ti) & ~keep, 3); body = rest != ti
R = {}; R['hair'] = body & red & (poly([(77,19),(82,20),(93,23),(101,28),(105,40),(101,51),(92,47),(89,37),(86,28),(78,28)]) | poly([(66,23),(69,23),(70,29),(67,29)]))
R['cape'] = body & poly([(75,35),(89,35),(92,48),(122,82),(117,97),(112,87),(107,94),(100,93),(92,84),(86,72),(81,60),(77,48)]) & ~R['hair']
R['lining'] = body & opening; R['chest'] = body & poly([(62,37),(77,37),(76,48),(64,48)]) & (rgb[...,0]-rgb[...,2] > 50)
R['skirt'] = body & poly([(58,54),(80,54),(88,76),(100,92),(109,108),(105,119),(49,119),(48,108),(55,88),(57,76)]) & ~R['cape'] & ~R['lining'] & (rgb[...,0]-rgb[...,2] < 110)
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
UPR = V.art('sw', [(58,39.6),(62.4,39.6),(63.6,43),(62.4,49),(62,52.4),(55.6,52.4),(56.4,48),(58,44)]); FOR = V.art('sw', [(55,48),(62,48),(61.6,53),(59.6,57.5),(55.4,63),(57.8,64),(56.8,67.5),(54.2,72),(52,76),(48,74.6),(48,71),(49.6,66),(51.4,60),(53,53)])
SWD = V.art('sw', [(47.6,73),(52.4,73.6),(51,78),(41,92),(21,122),(18.6,122),(18.6,119),(39,86)])
ARU = V.art('sw', [(82.8,48.8),(88.8,49.4),(89.2,56),(89.2,62.5),(85,62.5),(83.6,56)], True); ARF = V.art('sw', [(84.6,59.5),(89.2,59.5),(89.2,64),(90.2,70),(89.2,73.6),(86.6,75.2),(84.4,72),(85,66)], True)
THI = V.art('sw', [(70.6,79),(74.6,79),(77.4,86),(78.8,90),(77,91.2),(74.2,90.6),(72.4,86)]); SHI = V.art('sw', [(73.6,87.5),(78.8,87.5),(80.4,92),(82,98),(84,107),(86.4,113.6),(86.8,118),(82.2,118),(80.4,110),(77.2,102),(75.2,95)])
BT = {1: (V.art('sw', [(82,113.2),(86.6,113.2),(88.6,117),(88.6,124.2),(78,124.2),(78,122.4),(81.6,118.2)]), np.array([85.,124.])), -1: (V.art('sw', [(59.4,113.2),(64,114.6),(64.9,118),(64.9,123.6),(49.4,123.6),(49.4,122),(58,116.8)]), np.array([62.,123.4]))}
D45 = .7071
def render(f, walk=True):
    p = f/N; w = 2*np.pi*p
    if not walk:
        q = rest.copy(); cloth(q, w, .8); m = legR & opening | legL | boots | arm | sarm | blade; q = np.where(m, A, q); return clean(q, op & ~keep, 2)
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
        V.draw(out, THI, bone((72.9,81.5),(76,88.5), kn-th*7.7, kn, 1.05*sc, tmin=.4), wm, sh); V.draw(out, SHI, bone((76,88.5),(84.6,115), kn, an, sc), clip, sh); V.draw(out, a, box(c0+off, fc+off, sc, sc, -ft), clip, sh)
    free = np.ones_like(op); z = .42*zl; sw = lambda b, t: b+np.array([-D45*b[1]*np.sin(t), b[1]*(np.cos(t)-1)+CAM*D45*b[1]*np.sin(t)])                                      # swing in the 45-degree plane
    sa = np.array([85.2-1.5*zl, 50.5+bob+np.rint(.9*zl)]); el = sa+sw(np.array([.9,10.5]), z); tp = el+sw(np.array([.7,13.2]), z+.10+.08*zl)
    V.draw(out, ARU, bone((86,50.3),(86.9,61), sa, el), free); V.draw(out, ARF, bone((86.9,61),(87.6,74.2), el, tp), free)
    z = .20*zr; sr = np.array([60.8-2.-1.*zr, 39.5+bob+np.rint(.9*zr)]); el = sr+sw(np.array([-2.2,10.7]), z); ha = el+sw(np.array([-8.2,22.8]), z*1.25); zb = np.cos(w+.15-.7); tb = ha+turn(np.array([-30.8,47.5]), .05*zb); tb = ha+(tb-ha)*min(1, (125.5-ha[1])/(tb[1]-ha[1]))
    V.draw(out, SWD, bone((50.4,73),(19.6,120.5), ha, tb), out == ti, thr=.42); V.draw(out, UPR, bone((60.8,39.5),(58.6,50.2), sr, el), free); V.draw(out, FOR, bone((58.6,50.2),(50.4,73), el, ha), free)
    prot = (sample(np.where(keep, 1, ti).astype(A.dtype), sx, sy) == 1) | (Y > 112) | ((X > 72) & (X < 94) & (Y > 58) & (Y < 82)) | ((X < 62) & (Y > 38) & (X+Y*.6 < 98)); out = clean(out, ~prot, 2); n = label(out != ti, E8)[0]; cnt = np.bincount(n.ravel()); cnt[0] = 0; out[cnt[n] < 12] = ti; return out
V.finish(render, sys.argv[2], rest=rest)
