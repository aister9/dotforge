"""W (side) walk: the reference gait. Near leg and bare arm in front, sword arm behind the body.
Usage: python w.py <project> <out>"""
import sys
from pathlib import Path
sys.path.insert(0, str(Path(__file__).resolve().parents[2]/'scripts'))
from dir8 import *

V = View(sys.argv[1], 'w')
A0, H, W, X, Y, P, ti, pal, lab = V.A0, V.H, V.W, V.X, V.Y, V.P, V.ti, V.pal, V.lab
poly, clean, dark, sample, C = V.poly, V.clean, V.dark, V.sample, centre
G = V.gait
N, HIP, ANK, BOB, foot, knee = G.N, G.HIP, G.ANK, G.BOB, G.foot, G.knee
# --- base clean-up
A = A0.copy(); n, k = label(A != ti, E8)[0], None; big = np.bincount(n.ravel())[1:].argmax()+1; A[n != big] = ti
op = A != ti; blade = op & (X < 60) & (Y > 70)
keep = poly([(64,5),(86,5),(86,14),(78,30),(64,30)]) | blade            # helmet, face and blade are never touched
A = clean(A, op & ~keep, 2)
rgb = pal[A.clip(0,P-1)].astype(int); LV = lab[:,0][A.clip(0,P-1)]; red = rgb[...,0]-rgb[...,1] > 70
legm = op & poly([(69,80),(77,80),(79,96),(79,113),(70,113),(71,98)]); arm = op & poly([(78,49),(83,50),(81,60),(80,74),(75,73),(76,62),(78,55)])
R = {}; R['hair'] = op & red & poly([(77,17),(84,18),(107,28),(108,50),(93,50),(89,38),(85,28),(74,26),(73,22)])
R['cape'] = op & poly([(72,34),(88,34),(93,48),(124,84),(110,99),(97,97),(90,90),(82,80),(77,74),(77,60),(74,48)]) & ~R['hair']
R['skirt'] = op & poly([(62,56),(72,58),(80,78),(92,88),(107,110),(104,120),(80,117),(62,116)]) & ~R['cape'] & ~legm & ~arm & (rgb[...,0]-rgb[...,2] < 110)
boot = (op & (Y >= 113) & (X < 80) & (X >= 61) & ~R['skirt']) | (op & poly([(70,113),(79,113),(79,124),(62,124),(62,119)])); R['skirt'] &= ~boot
sarm = op & (((X >= 60) & (X <= 63) & (Y >= 61) & (Y <= 75)) | ((X >= 58) & (X < 60) & (Y >= 70) & (Y <= 76)))
# arm lifted off; the cape lining behind it is continued from its right-hand side
rest = A.copy(); rest[sarm | blade] = ti; armg = arm | (cv2.dilate(arm.astype(np.uint8), np.ones((1,3)))>0) & R['cape'] & (X < 85) & (rgb[...,0] > 120)
for y in range(49, 76):
    xs = np.where(armg[y])[0]
    if len(xs):
        b = xs.max()+1
        run = sorted(A[y,b:b+7], key=lambda i: lab[i,0]); rest[y,xs] = run[2]        # plain lining, no mirrored ornament
R['cape'] |= armg; LV0 = LV; LV = lab[:,0][rest.clip(0,P-1)]
tone = V.tones(rest, R, least=8)
def cloth(img, w, amp, knee=None):
    s = np.hypot(X-82, Y-46); u = (s/50).clip(0,1); a = amp*4.2*u*np.sin(w-s*.13); tone(img, 'cape', .83*a, -.55*a, .05*amp*u*np.sin(w-s*.13+1.2))
    s = (Y-62).clip(0,None); u = (s/45).clip(0,1); a = amp*3.*u*np.sin(w-s*.10-(X-64)*.05-.8); add = .035*amp*u*np.cos(w-s*.10)
    if knee is not None: kx, ky, p = knee; add = add + p*(.14*np.exp(-((X-kx)/4)**2-((Y-ky)/11)**2)-.10*np.exp(-((X-kx-9)/5)**2-((Y-ky-8)/14)**2))
    tone(img, 'skirt', a, 0, add); s = (X-76).clip(0,None); u = (s/22).clip(0,1); a = amp*3.*u*np.sin(w-s*.22-1.6); tone(img, 'hair', .4*a, -.9*a, .06*amp*u*np.sin(w-s*.22))
# --- leg, lining, arm art
leg = np.where((legm | boot) & (Y >= 80), A, ti)
for y in range(56, 84): leg[y] = np.where((X[0] >= 70) & (X[0] <= 77), np.roll(A[99], -1), ti)
gm = (leg != ti) & ((rgb[...,0]-rgb[...,2] > 62) | (LV < .42) | (Y >= 112) | (Y < 84)); iy, ix = edt(~gm, return_indices=True)[1]; leg = np.where((leg != ti) & ~gm, leg[iy,ix], leg)
leg = clean(leg, leg != ti, 3)
far = clean(dark(leg, .60), leg != ti, 3); armart = clean(np.where(arm & (LV0 > .47) & (rgb[...,0]-rgb[...,1] < 95), A, ti), op, 3)
sk = np.bincount(A[R['skirt']], minlength=P); base = int(sk.argmax()); lin = [int(dark(np.array([[base]]), f)[0,0]) for f in (.62,.52,.42,.32)]
lining = np.full_like(A, ti)                 # broad fold bands, darker toward the hip
for y in range(76, 118):
    for x in range(60, 86): v = (y-78)/36.*1.6 + .9*np.sin((x-60)*.9+(y*.05)); lining[y,x] = lin[int(np.clip(2.6-v, 0, 3))]
SH = np.array([80.,50.])
BA = np.array([75.5,115.5])
THI = V.art('w', [(69,80),(71.6,80),(74.6,86),(75.8,90.6),(69,90.6)]); SHI = V.art('w', [(69.2,87),(75.4,88),(77.4,94),(78.4,102),(78.6,117),(72.4,117),(72.6,106),(71.8,99),(70.2,92)])
BOT = V.art('w', [(70.4,113.6),(78.2,113.6),(79.7,118),(79.7,124.6),(62.2,124.6),(62.2,122.6),(66,120.9),(69,118.4)])
ARU = V.art('w', [(77.5,49.8),(84,49.8),(83.4,58),(82.2,61.5),(77.8,61.5)], True); ARF = V.art('w', [(77.8,58.5),(82.6,58.5),(81.4,64),(81.2,72.5),(77,74.8),(75.2,71),(75.4,67),(77.6,64)], True)
FOR = V.art('s', [(51,47),(58.4,47),(58.4,52),(55.5,57),(52,62),(51,66.5),(45.4,66.5),(47,60),(49,52)]); HND = V.art('w', [(60,63),(63.6,63),(63.6,72.4),(62,75),(59,74.6),(58.4,71),(59.6,68)])
SWD = V.art('w', [(58.4,72),(62.2,74.6),(40.5,108),(31.5,122),(29.4,122),(36,110)])
def render(f, walk=True):
    p = f/N; w = 2*np.pi*p; q = rest.copy(); wedge = legm & (Y >= 80) & (np.abs(X-73.5) <= 1+(Y-80)*.5)
    if not walk: cloth(q, w, .8); q = np.where(armg | sarm | blade, A, q); return clean(q, op & ~keep, 2)
    bob = int(BOB[f]); fn, fb = foot(p), foot(p+.5); L0 = np.array([-1.,bob]); hip = HIP+L0
    pose = [(far, fb), (leg, fn)]; an = [ANK+[v[0], v[1]] for _, v in pose]; kn = [knee(hip, a) for a in an]
    lead = int(kn[1][0] < kn[0][0]); front = min(an[0][0], an[1][0])-75; back = max(an[0][0], an[1][0])-75
    cloth(q, 2*w, .8, (kn[lead][0]+1, 86, 1. if lead else .7)); iy, ix = edt(~R['skirt'], return_indices=True)[1]
    low = boot & (Y >= 113); q[low] = ti; sl = legm & (Y >= 80); q[wedge & (Y >= 111+1.6*np.sin(X*1.3))] = ti; sl &= ~(wedge & (Y >= 111+1.6*np.sin(X*1.3))); q[sl] = np.where(wedge, lining, q[iy,ix])[sl]
    # one smooth field for the whole figure: zero on face, chest and sword, growing toward the free ends of cloth and hair
    zl, zr = -np.cos(w+.15), np.cos(w+.15)     # waist (y 50-56) is the pivot: shoulders and pelvis turn against each other
    lean = -np.rint((4+.9*np.cos(2*w-.5))*((58-Y)/26).clip(0,1)); lagb = .5*BOB[(f-1)%N]+.5*BOB[(f-2)%N]-bob
    s = np.hypot(X-84, Y-46); uc = ((X-86)/34).clip(0,1)*((Y-34)/22).clip(0,1); uc = uc*uc*(3-2*uc); ph = 2*w-s*.075-.6
    uh = ((X-84)/20).clip(0,1)*((52-Y)/8).clip(0,1); uk = ((Y-74)/40).clip(0,1)**1.3*(X > 60)
    v = ((X-66)/36).clip(0,1); push = (front*.42+1)*(1-v)+(back*.30-1.5)*v
    dx = uc*(2.6*np.sin(ph+1.1)+2)*(1-uk*.5) + uh*(1.6*np.sin(2*w-(X-84)*.12)+1.5) + uk*push*(1-uc)
    dy = uc*(5.2*np.sin(ph)-3+lagb*.8) + uh*(3.*np.sin(2*w-(X-84)*.12-1.2)-1+lagb*.6) + uk*v*(1-uc)*1.3*np.sin(2*w-1.)
    dx = dx-2.3*zl*((Y-28)/5).clip(0,1)*((52-Y)/7).clip(0,1)*((X-70)/6).clip(0,1) - 1.3*zr*((Y-55)/6).clip(0,1)*((84-Y)/12).clip(0,1)*((X-66)/5).clip(0,1)*(1-uc)
    sx, sy = X-lean, Y-bob
    for _ in range(4): gx = mc(dx, [sy, sx], order=1, mode='nearest'); gy = mc(dy, [sy, sx], order=1, mode='nearest'); sx, sy = X-np.rint(mc(lean,[sy,sx],order=0,mode='nearest'))-gx, Y-bob-gy
    out = sample(q, sx, sy); wm = sample(np.where(wedge & (Y < 111+1.6*np.sin(X*1.3)), 1, ti).astype(A.dtype), sx, sy) == 1
    hem = np.zeros_like(op)
    for x in range(44, 104):
        ys = np.where(out[:,x] != ti)[0]; ys = ys[ys > 96]; hem[(ys.max()+1 if len(ys) else 110):, x] = True
    for (art, ft), a, kk in zip(pose, an, kn):
        clip = wm | hem; sh = .68 if art is far else 1.; k, e = C(kk), C(a); t = (k-C(hip))/max(np.hypot(*(k-C(hip))),1)
        off = np.array([-6.,8.]) if ft[2] > 0 else np.array([3.,8.]) if ft[2] < 0 else np.zeros(2); off = off if ft[1] == 0 else np.zeros(2); ank = e+off+turn(-off, -ft[2])
        V.draw(out, THI, bone((71.8,80),(72.6,88.5), k-t*8.5, k, 1.05, tmin=5.6), wm, sh); V.draw(out, SHI, bone((72.6,88.5),BA, k, ank), clip, sh); V.draw(out, BOT, box(BA+off, e+off, 1, 1, -ft[2]), clip, sh)
    th = .42*np.cos(w+.15); sh = SH+[-1-2.3*zl,bob]; rot = lambda v, t: np.array([v[0]*np.cos(t)-v[1]*np.sin(t), v[0]*np.sin(t)+v[1]*np.cos(t)])
    el = sh+rot(np.array([-.3,9.]), -th*.8); wr = el+rot(np.array([-.6,8.]), -th*.8+.16+.10*np.cos(w+.35)); tip = wr+(wr-el)/8.*5.2; free = np.ones_like(op)
    V.draw(out, ARU, bone((80.9,50.5),(80.2,60), C(sh), C(el)), free); V.draw(out, ARF, bone((80.2,60),(78.2,73.5), C(el), C(tip)+[0,.6]), free)
    out[124:] = ti; prot = sample(np.where(keep, 1, ti).astype(A.dtype), sx, sy) == 1; out = clean(out, ~prot & (Y < 112) & ~((X > 66) & (X < 90) & (Y > 58) & (Y < 80)), 2)
    n = label(out != ti, E8)[0]; cnt = np.bincount(n.ravel()); cnt[0] = 0; out[(cnt[n] < 6)] = ti
    free = out == ti; piv = np.array([67.,38.+bob]); a = .17*zr; el2 = piv+turn(np.array([-1.,17.]), a*.7); hand = piv+turn(np.array([-7.,33.]), a); zb = np.cos(w+.15-.7)   # sword arm, behind the body
    ha = C(hand); tb = ha+turn(np.array([-29.8,49.]), .075*zb); tb = ha+(tb-ha)*min(1, (124-ha[1])/(tb[1]-ha[1])); q0 = np.array([60.4,72.5]); e2 = C(el2); ar = ha-e2
    V.draw(out, SWD, bone(q0, (30.4,121.5), ha, tb), free, thr=.42); V.draw(out, FOR, bone((55,50),(48.4,65.5), e2, ha-ar/np.hypot(*ar)*6.5), free, .92); V.draw(out, HND, box(q0, ha, 1, 1, a), free); return out
V.finish(render, sys.argv[2], rest=rest)
