"""S (front) walk: stride and arm swing read as depth, almost no sideways travel.
Usage: python s.py <project> <out>"""
import sys
from pathlib import Path
sys.path.insert(0, str(Path(__file__).resolve().parents[2]/'scripts'))
from dir8 import *

V = View(sys.argv[1], 's')
A0, H, W, X, Y, P, ti, pal, lab = V.A0, V.H, V.W, V.X, V.Y, V.P, V.ti, V.pal, V.lab
poly, clean, dark, sample, C = V.poly, V.clean, V.dark, V.sample, centre
G = V.gait
N, HIP, ANK, BOB, foot, knee = G.N, G.HIP, G.ANK, G.BOB, G.foot, G.knee
# --- clean base
A = A0.copy(); n = label(A != ti, E8)[0]; A[n != np.bincount(n.ravel())[1:].argmax()+1] = ti; op = A != ti
blade = op & poly([(49,74),(44,74),(17,119),(23,121),(36,100),(46,80)])
keep = poly([(58,6),(83,6),(80,21),(75,30),(66,30),(63,20)]) | blade; A = clean(A, op & ~keep, 2)
rgb = pal[A.clip(0,P-1)].astype(int); red = rgb[...,0]-rgb[...,1] > 70
# --- take the wide-stance legs out and close the lining behind them
DK = [int(dark(np.array([[int(np.bincount(A[op & (Y > 95) & (Y < 112) & (X > 66) & (X < 80)]).argmax())]]), f)[0,0]) for f in (.36,.44,.54,.64)]
legR = poly([(74,77),(78,77),(82,86),(86,96),(88,108),(89,124),(82,124),(82,108),(78,95),(74,84)]); legL = poly([(60,102),(65,102),(63,108),(62,124),(55,124),(57,111)])
opening = poly([(74,76),(77,76),(80,81),(83,88),(86,96),(88,105),(89,116),(57,116),(58,107),(62,102),(65,100),(69,96),(72,92),(73,84)]) & op
rest = A.copy(); boots = op & (Y >= 117) & (((X >= 49) & (X <= 62)) | ((X >= 84) & (X <= 94))); rest[boots] = ti
for y in range(76, 117):
    d = np.where(opening[y])[0]
    if not len(d): continue
    s = d[~(legR[y,d] | legL[y,d])]
    if y < 94: rest[y,d] = [DK[min(3, max(0, (y-84)//4) + (2 < i < len(d)-3))] for i in range(len(d))]; continue
    free = [x for x in range(62, 86) if op[y,x] and not (legR[y,x] or legL[y,x])]; lo = min(free); hi = max(x for x in free if x < np.where(legR[y])[0].min())   # clean folds between the drawn legs
    for x in d:                              # behind a leg: the neighbouring folds mirrored, at their own size
        if legR[y,x] or legL[y,x] or x > hi: rest[y,x] = A[y, min(max(2*hi+1-x if x > hi else 2*lo-1-x, lo), hi)] if not (y >= 114 and x < lo) else ti
arm = op & poly([(84,51),(89,51),(90,60),(90,70),(88,74),(85,74),(85,62)]) & (rgb[...,0] > 95)
arm = arm | (cv2.dilate(arm.astype(np.uint8), np.ones((1,3)))>0) & (rgb[...,0] > 95) & (Y > 51) & (Y < 75) & (X > 82) & (X < 92)
for y in range(50, 76):
    xs = np.where(arm[y])[0]
    if len(xs): run = sorted(A[y,xs.max()+1:xs.max()+6], key=lambda i: lab[i,0]); rest[y,xs] = run[1]
sarm = op & poly([(55,38),(61,38),(60,48),(57,53),(54,60),(54,74),(49,77),(43,77),(45,64),(48,54),(51,46),(54,40)]) & ~((rgb[...,0]-rgb[...,1] > 38) & (rgb[...,1] < 62) & (X > 52)) & ~blade
sarm |= op & (Y >= 49) & (Y <= 76) & (X > 42) & (X+.5 < 58.6-(Y-50)*.25)
sword_art = np.where(sarm, A, ti); base_full = rest.copy(); rest[sarm | blade] = ti; hole = sarm & (X >= 57) & (Y < 50); rest[hole] = np.bincount(A[42:49, 60:63].ravel()).argmax()
rest = clean(rest, (rest != ti) & ~keep, 2); body = rest != ti
R = {}; R['hair'] = body & red & (poly([(76,20),(80,20),(92,30),(98,38),(95,49),(91,45),(89,36),(85,28),(78,29)]) | poly([(62,22),(67,20),(67,29),(62,28)]))
R['cape'] = body & poly([(77,33),(91,33),(96,50),(116,82),(112,96),(100,93),(94,84),(86,76),(79,62),(77,46)]) & ~R['hair']
R['left'] = body & poly([(57,52),(60,52),(57,68),(51,90),(51,96),(46,95),(46,84),(55,62)]) & (rgb[...,0]-rgb[...,1] > 25)
R['lining'] = body & opening; R['chest'] = body & poly([(63,36),(78,36),(77,48),(64,48)]) & (rgb[...,0]-rgb[...,2] > 50)
R['skirt'] = body & poly([(60,56),(80,56),(88,78),(100,90),(112,110),(104,120),(46,120),(46,104),(56,82)]) & ~R['cape'] & ~R['left'] & ~R['lining'] & (rgb[...,0]-rgb[...,2] < 110)
LV = lab[:,0][rest.clip(0,P-1)]
tone = V.tones(rest, R)
def cloth(img, w, amp, knees=()):
    s = np.hypot(X-82, Y-40); u = (s/50).clip(0,1); a = amp*4.*u*np.sin(w-s*.13); tone(img, 'cape', .85*a, -.5*a, .05*amp*u*np.sin(w-s*.13+1.2))
    s = Y-54; u = (s/36).clip(0,1); tone(img, 'left', -amp*2*u*np.sin(w-s*.13+.8), 0, .06*amp*u*np.sin(w-s*.13))
    s = (Y-62).clip(0,None); u = (s/45).clip(0,1); side = np.tanh((X-74)/6); a = amp*2.8*u*np.sin(w-s*.10-np.abs(X-74)*.05-.8); add = .035*amp*u*np.cos(w-s*.10)
    for kx, ky, k in knees: add = add + k*(.13*np.exp(-((X-kx)/4.5)**2-((Y-ky)/11)**2)) - max(k,0)*.08*np.exp(-((X-kx-7*np.sign(kx-73))/4)**2-((Y-ky-10)/13)**2)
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
UPR = V.art('s', [(54,39.2),(60.6,39.2),(60,44),(58.6,48),(58.4,51.8),(51,51.8),(52,47)]); FOR = V.art('s', [(51,47),(58.4,47),(58.4,52),(55.5,57),(52,62),(54,63),(53.5,66),(51.4,70),(50.6,73),(48.5,75.2),(45.5,74),(44,71),(45.5,66),(47,60),(49,52)])
SWD = V.art('s', [(44.5,72),(49.2,72),(48.6,75.5),(40.5,90),(20.5,122),(18,122),(18,119),(36,90)])
ARU = V.art('s', [(83.8,49.5),(88.6,49.5),(89.4,56),(89.2,62.5),(84.8,62.5),(84,56)], True); ARF = V.art('s', [(84.6,59.5),(89.4,59.5),(89.2,64),(90.2,69),(89.4,73.5),(86.6,74.8),(84.2,72),(84.8,66)], True)
THI = V.art('s', [(74.2,79),(78.2,79),(80.8,86),(81.8,90),(80,91.5),(77.2,90.8),(75.4,86)]); SHI = V.art('s', [(76.6,88),(81.7,88),(83.2,91),(85,98),(87,107),(88.8,114),(88.7,118),(84.9,118),(82.4,110),(79.8,102),(77.8,95)])
BT = {1: (V.art('s', [(84.6,113.4),(88.8,113.4),(89.6,118),(93.8,123),(93.8,124.6),(84.8,124.6)]), (86.9,124.)), -1: (V.art('s', [(57,113.4),(61.4,113.4),(61.8,124.6),(49.8,124.6),(49.8,122.8),(55.4,118.4)]), (59.4,124.))}
def render(f, walk=True):
    p = f/N; w = 2*np.pi*p
    if not walk:
        q = rest.copy(); cloth(q, w, .8); m = legR & opening | legL | boots | arm | sarm | blade; q = np.where(m, A, q); return clean(q, op & ~keep, 2)
    q = rest.copy(); bob, sway = int(BOB[f]), 0; hip = HIP+[-1.,bob]; L = []
    for side, ph in ((1, p), (-1, p+.5)):    # +1 = her left leg, the near leg of the W view
        fx, fy, ft = foot(ph); a = ANK+[fx,fy]; k = knee(hip, a); zk, za = hip[0]-k[0], hip[0]-a[0]    # depth toward the viewer
        L.append(dict(side=side, z=za, zk=zk, fz=-fx, lift=fy, ft=ft, hip=np.array([73+sway+side*4.5, hip[1]]), knee=np.array([73+sway*.6+side*(5.5+.05*zk), k[1]+CAM*zk]), sole=round(123+CAM*-fx+fy)))
    cloth(q, 2*w, .8, [(73+l['side']*9, 88, np.clip(l['zk']/13,-.6,1)) for l in L]); fw = {l['side']: np.clip(l['fz']/13,-1,1) for l in L}
    zl, zr = -np.cos(w+.15), np.cos(w+.15); pel = sway*((Y-56)/8).clip(0,1); sho = -sway*((48-Y)/6).clip(0,1)*((Y-26)/5).clip(0,1); rs = np.rint(pel+sho)
    tilt = np.rint(1.2*zl*np.sign(X-71)*((np.abs(X-71)-4)/10).clip(0,1)*((Y-26)/5).clip(0,1)*np.where(X > 71, (74-Y)/24, (58-Y)/12).clip(0,1))
    tone(q, 'chest', 2.2*zl, 0, .05*zl*np.tanh((X-71)/4))
    lag = .5*BOB[(f-1)%N]+.5*BOB[(f-2)%N]-bob; ls = 0
    s = np.hypot(X-84, Y-40); uc = ((X-88)/24).clip(0,1)*((Y-44)/36).clip(0,1); uc = uc*uc*(3-2*uc); ph = 2*w-s*.075-.6
    ul = ((Y-66)/28).clip(0,1)*(X > 45)*(X < 58)*(Y < 98)*((58-X)/6).clip(0,1); uh = ((X-80)/14).clip(0,1)*((52-Y)/8).clip(0,1)*(Y > 22)
    uk = ((Y-76)/38).clip(0,1)**1.3*(X > 44+0*Y)*((X-(44-(Y-76)*.4)) > 2); g = np.tanh((X-74)/9); r = (1+g)/2; push = fw[1]*r+fw[-1]*(1-r)
    dx = uc*(3.*np.sin(ph+1.1)+1.5+ls) - ul*1.6*np.sin(2*w-1.4) + uh*(1.6*np.sin(2*w-(X-80)*.12)+1+ls*.6) + uk*(1-uc)*(g*(.9*push+.5)+1.3*ls+.5*np.sin(2*w-1.2)*g)
    dy = uc*(4.*np.sin(ph)-2+lag*.8) + uh*(2.6*np.sin(2*w-(X-80)*.12-1.2)+lag*.6) + uk*(1-uc)*(1.6*push*np.abs(g)+lag*.6)
    sx, sy = X-rs, Y-bob-tilt
    for _ in range(4): gx = mc(dx, [sy, sx], order=1, mode='nearest'); gy = mc(dy, [sy, sx], order=1, mode='nearest'); sx, sy = X-rs-gx, Y-bob-tilt-gy
    out = sample(q, sx, sy); wm = sample(np.where(opening, 1, ti).astype(A.dtype), sx, sy) == 1; hem = np.zeros_like(op)
    for x in range(44, 112):
        ys = np.where(out[:,x] != ti)[0]; ys = ys[ys > 96]; hem[(ys.max()+1 if len(ys) else 112):, x] = True
    clip = wm | hem
    for l in sorted(L, key=lambda l: l['fz']):
        z = l['fz']; sc = 1+.009*z; sh = 1-.016*max(0., 4-z); ax = 73+sway*.4+l['side']*(5.6-.03*abs(z)); ft = l['ft']; sy = sc*(1+.30*max(ft,0)+.35*min(ft,0)); kn, hp = C(l['knee']), C(l['hip'])
        foot_c = np.array([ax+.5, l['sole']+1.]); an = foot_c-[0, 9.*sy]; th = (kn-hp)/max(np.hypot(*(kn-hp)),1)
        V.draw(out, THI, bone((76.6,81.5),(79.2,88.7), kn-th*7.7, kn, 1.08*sc, tmin=.4), wm, sh)
        V.draw(out, SHI, bone((79.2,88.7),(86.9,115), kn, an, sc), clip, sh); a, c0 = BT[l['side']]; V.draw(out, a, box(c0, foot_c, .82*sc, sy), clip, sh)
    free = np.ones_like(op); sh = np.array([86.5-sway, 51.+bob+np.rint(1.2*zl)]); z = np.sin(.46*zl); d = np.cos(.46*zl)+CAM*z   # bare arm
    el = sh+[.8-z*.5, 9.5*d]; wr = el+[-.2-z*1.6, 8.5*(d+.16*z)]; tip = wr+[-.3-z*.7, 5.2*(d+.10*z)]
    V.draw(out, ARU, bone((86.4,50.5),(87.1,61), C(sh)-[0,.5], C(el)+[0,.5], 1.), free); V.draw(out, ARF, bone((87.1,61),(87.6,73.5), C(el)+[0,.5], C(tip)+[0,1.], 1+.06*z), free)
    piv = np.array([58.,38.]); np1 = piv+[-sway, bob+np.rint(1.2*zr)]; an = -.022*zr; kk = 1+.075*zr                      # sword arm: opposite beat
    sr = np.array([58.3,39.5])+[-sway, bob+np.rint(1.2*zr)]; el = sr+turn(np.array([-3.3,10.5]), an*.7)*[1,kk]; ha = el+turn(np.array([-7.6,21.5]), an*1.3)*[1,kk]; zb = np.cos(w+.15-.7); tb = ha+turn(np.array([-27.6,48.])*[1,1+.05*zb], -.022*zb)
    tb = ha+(tb-ha)*min(1, (126.5-ha[1])/(tb[1]-ha[1])); V.draw(out, SWD, bone((47.4,72),(19.8,120.5), ha, tb), out == ti, thr=.42)
    V.draw(out, UPR, bone((58.3,39.5),(55,50), sr, el), free); V.draw(out, FOR, bone((55,50),(47.4,71.5), el, ha), free)
    prot = (sample(np.where(keep, 1, ti).astype(A.dtype), sx, sy) == 1) | (Y > 112) | ((X > 80) & (X < 94) & (Y > 60) & (Y < 80)) | ((X < 60) & (Y > 60) & (X+Y*.6 < 97)); out = clean(out, ~prot, 2); n = label(out != ti, E8)[0]; cnt = np.bincount(n.ravel()); cnt[0] = 0; out[cnt[n] < 12] = ti; return out
V.finish(render, sys.argv[2], rest=rest)
