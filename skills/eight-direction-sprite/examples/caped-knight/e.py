"""E (side) walk in mirrored space: same gait as W with the E drawing; the sword arm is nearest the viewer.
Usage: python e.py <project> <out>"""
import sys
from pathlib import Path
sys.path.insert(0, str(Path(__file__).resolve().parents[2]/'scripts'))
from dir8 import *

V = View(sys.argv[1], 'e', mirror=True)
A0, H, W, X, Y, P, ti, pal, lab = V.A0, V.H, V.W, V.X, V.Y, V.P, V.ti, V.pal, V.lab
poly, clean, dark, sample, C = V.poly, V.clean, V.dark, V.sample, centre
G = V.gait
N, HIP, ANK, BOB, foot, knee = G.N, G.HIP, G.ANK, G.BOB, G.foot, G.knee
# --- base: polygons are written in E sheet coordinates and mirrored
q_ = lambda p: poly([(143-x, y) for x, y in p]); A = A0.copy(); n = label(A != ti, E8)[0]; A[n != np.bincount(n.ravel())[1:].argmax()+1] = ti; op = A != ti
sarm = op & (q_([(62,39),(70,39),(70,48),(73,53),(77,62),(78,69),(80,72),(78,76),(74,74),(71,67),(68,65),(68,61),(65,55),(62,52),(63,46)]) | q_([(76,73),(80,72),(84,77),(101,106),(110,121),(108,122),(92,98),(79,80)]))
keep = q_([(59,4),(80,12),(80,27),(72,28),(69,20),(60,12)]) | sarm; A = clean(A, op & ~keep, 2); rgb = pal[A.clip(0,P-1)].astype(int); red = rgb[...,0]-rgb[...,1] > 70
legs = op & (q_([(69,103),(71,104),(71,113),(74,118),(80,121),(80,124),(64,124),(65,114),(67,109)]) | (q_([(63,117),(80,117),(81,124),(63,124)])))
rest = A.copy()
for y in range(39, 123):                     # what the arm and blade covered: each side continued inward from its own edge
    xs = np.where(sarm[y])[0]
    if not len(xs): continue
    lo, hi = xs.min(), xs.max(); inner = [x for x in xs if x >= 64]
    for x in xs:
        if y >= 77 and x < 64 or x < 64: rest[y,x] = ti; continue
        left = x-lo < (hi-lo)*.55 and lo > 65; k = max(2*lo-1-x, 64) if left else min(2*hi+1-x, W-1); rest[y,x] = A[y,k] if A[y,k] != ti and not sarm[y,k] else A[y,hi+1]
crim = lambda i: pal[i][0]-pal[i][1] > 45 and pal[i][1] < 60
for y in range(56, 77):                      # no stray sash red repeated across the hip: use the drape beside it
    ok = [A[y,x] for x in range(64, 84) if A[y,x] != ti and not sarm[y,x] and not crim(A[y,x])]
    for j, x in enumerate(np.where(sarm[y] & (X[0] >= 64))[0]):
        if ok and rest[y,x] != ti and crim(rest[y,x]): rest[y,x] = rest[y-1,x] if not crim(rest[y-1,x]) and rest[y-1,x] != ti else ok[j % len(ok)]
for y in range(100, 125):
    for x in np.where(legs[y])[0]: rest[y,x] = ti if y >= 114 else A[y, max(2*71-1-x, 68)]
rest = clean(rest, (rest != ti) & ~(keep & ~sarm), 2); body = rest != ti; rr = pal[rest.clip(0,P-1)].astype(int)
opening = body & q_([(68,104),(74,102),(79,98),(78,112),(74,115),(65,116),(66,109)])
R = {}; R['hair'] = body & (rr[...,0]-rr[...,1] > 70) & q_([(69,18),(62,18),(48,22),(37,29),(36,44),(43,51),(54,47),(58,34),(62,28),(69,26)])
R['cape'] = body & q_([(62,34),(57,34),(52,47),(21,82),(26,92),(36,100),(38,93),(44,96),(50,91),(56,80),(58,68),(60,57),(63,44)]) & ~R['hair']
R['skirt'] = body & q_([(60,60),(80,55),(80,100),(78,113),(56,119),(46,119),(37,107),(49,92),(57,74)]) & ~R['cape'] & (rr[...,0]-rr[...,2] < 110)
LV = lab[:,0][rest.clip(0,P-1)]
tone = V.tones(rest, R, least=8)
def cloth(img, w, amp, knee=None):
    s = np.hypot(X-82, Y-46); u = (s/50).clip(0,1); a = amp*4.2*u*np.sin(w-s*.13); tone(img, 'cape', .83*a, -.55*a, .05*amp*u*np.sin(w-s*.13+1.2))
    s = (Y-62).clip(0,None); u = (s/45).clip(0,1); a = amp*3.*u*np.sin(w-s*.10-(X-64)*.05-.8); add = .035*amp*u*np.cos(w-s*.10)
    if knee is not None: kx, ky, p = knee; add = add + p*(.14*np.exp(-((X-kx)/4)**2-((Y-ky)/11)**2)-.10*np.exp(-((X-kx-9)/5)**2-((Y-ky-8)/14)**2))
    tone(img, 'skirt', a, 0, add); s = (X-76).clip(0,None); u = (s/22).clip(0,1); a = amp*3.*u*np.sin(w-s*.22-1.6); tone(img, 'hair', .4*a, -.9*a, .06*amp*u*np.sin(w-s*.22))
SH = np.array([80.,50.])
BA = np.array([75.5,115.5])
ME = lambda p: V.art('e', p, mirror=False)[:, ::-1].copy(); m = lambda x, y: np.array([144.-x, y])
SHI = V.art('w', [(69.2,87),(75.4,88),(77.4,94),(78.4,102),(78.6,117),(72.4,117),(72.6,106),(71.8,99),(70.2,92)], mirror=False); BOT = ME([(65.4,113.6),(71.6,113.6),(73.6,118),(78,121),(80.6,122.6),(80.6,124.6),(64.6,124.6),(64.6,118)])
ARU = V.art('w', [(77.5,49.8),(84,49.8),(83.4,58),(82.2,61.5),(77.8,61.5)], True, mirror=False); ARF = V.art('w', [(77.8,58.5),(82.6,58.5),(81.4,64),(81.2,72.5),(77,74.8),(75.2,71),(75.4,67),(77.6,64)], True, mirror=False)
UPR = ME([(62.2,38.8),(70.2,38.8),(69.8,47),(71,50.6),(66,53.8),(62.2,51.8),(63.4,47)]); FOR = ME([(65.4,49),(70.6,49.2),(73.2,54),(76.7,62),(77.2,66.5),(78,70.4),(80.2,72),(77.6,75),(75,73.8),(74.6,71),(72,67.6),(71.6,64),(69,59.6),(65.2,54.6)])
SWD = ME([(76,73),(80,71.6),(83.2,76),(100.2,106.4),(110,121),(109.6,122.4),(107,120.4),(92,96.4),(79.6,79),(77,75.6)])
def render(f, walk=True):
    p = f/N; w = 2*np.pi*p; q = rest.copy()
    if not walk: cloth(q, w, .8); q = np.where(sarm | legs, A, q); return clean(q, op & ~keep & ~legs, 2)
    bob = int(BOB[f]); fl, fr = foot(p), foot(p+.5); hip = HIP+[-1.,bob]; pose = [('far', fl), ('near', fr)]; an = [ANK+[v[0], v[1]] for _, v in pose]; kn = [knee(hip, a) for a in an]
    lead = int(kn[1][0] < kn[0][0]); front = min(an[0][0], an[1][0])-75; back = max(an[0][0], an[1][0])-75; cloth(q, 2*w, .8, (kn[lead][0]+1, 88, 1. if lead else .6))
    # one smooth field for the whole figure: zero on face, chest and sword, growing toward the free ends of cloth and hair
    zl, zr = -np.cos(w+.15), np.cos(w+.15)     # waist (y 50-56) is the pivot: shoulders and pelvis turn against each other
    lean = -np.rint((4+.9*np.cos(2*w-.5))*((58-Y)/26).clip(0,1)); lagb = .5*BOB[(f-1)%N]+.5*BOB[(f-2)%N]-bob
    s = np.hypot(X-84, Y-46); uc = ((X-86)/34).clip(0,1)*((Y-34)/22).clip(0,1); uc = uc*uc*(3-2*uc); ph = 2*w-s*.075-.6
    uh = ((X-84)/20).clip(0,1)*((52-Y)/8).clip(0,1); uk = ((Y-74)/40).clip(0,1)**1.3*(X > 60)
    v = ((X-66)/36).clip(0,1); push = (front*.42+1)*(1-v)+(back*.30-1.5)*v
    dx = uc*(2.6*np.sin(ph+1.1)+2)*(1-uk*.5) + uh*(1.6*np.sin(2*w-(X-84)*.12)+1.5) + uk*push*(1-uc)
    dy = uc*(5.2*np.sin(ph)-3+lagb*.8) + uh*(3.*np.sin(2*w-(X-84)*.12-1.2)-1+lagb*.6) + uk*v*(1-uc)*1.3*np.sin(2*w-1.)
    dx = dx-2.1*zr*((Y-28)/5).clip(0,1)*((52-Y)/7).clip(0,1)*((X-70)/6).clip(0,1) - 1.3*zl*((Y-55)/6).clip(0,1)*((84-Y)/12).clip(0,1)*((X-66)/5).clip(0,1)*(1-uc)
    sx, sy = X-lean, Y-bob
    for _ in range(4): gx = mc(dx, [sy, sx], order=1, mode='nearest'); gy = mc(dy, [sy, sx], order=1, mode='nearest'); sx, sy = X-np.rint(mc(lean,[sy,sx],order=0,mode='nearest'))-gx, Y-bob-gy
    out = sample(q, sx, sy); wm = sample(np.where(opening, 1, ti).astype(A.dtype), sx, sy) == 1
    hem = np.zeros_like(op)
    for x in range(44, 104):
        ys = np.where(out[:,x] != ti)[0]; ys = ys[ys > 96]; hem[(ys.max()+1 if len(ys) else 110):, x] = True
    for (who, ft), a, kk in zip(pose, an, kn):
        clip = wm | hem; sh = .68 if who == 'far' else 1.; k, e = C(kk), C(a); off = np.array([-6.,8.]) if ft[2] > 0 else np.array([3.,8.]) if ft[2] < 0 else np.zeros(2); off = off if ft[1] == 0 else np.zeros(2); ank = e+off+turn(-off, -ft[2])
        V.draw(out, SHI, bone((72.6,88.5),BA, k, ank), clip, sh); V.draw(out, BOT, box(BA+off, e+off, 1, 1, -ft[2]), clip, sh)
    out[124:] = ti; prot = sample(np.where(keep & ~sarm, 1, ti).astype(A.dtype), sx, sy) == 1; out = clean(out, ~prot & (Y < 112), 2)
    n = label(out != ti, E8)[0]; cnt = np.bincount(n.ravel()); cnt[0] = 0; out[(cnt[n] < 6)] = ti
    free = out == ti; piv = np.array([67.,38.+bob]); a = .20*zl; b = a*1.2+.06; el = piv+turn(np.array([0.,21.]), a)          # bare left arm, behind the body
    V.draw(out, ARF, bone((80.2,60),(78.2,73.5), C(el), C(el+turn(np.array([-1.5,13.8]), b))), free, .86); V.draw(out, ARU, bone((80.9,50.5),(80.2,60), C(piv+turn(np.array([.6,11.5]), a)), C(el)), free, .86)
    a = .20*zr; sr = m(66.6,39)+[-3.-2.1*zr, bob]; el = sr+turn(m(67,50)-m(66.6,39), a*.8); ha = el+turn(m(78,73)-m(67,50), a*1.2-.04); zb = np.cos(w+.15-.7); tb = ha+turn(m(109.4,121.5)-m(78,73), .07*zb); tb = ha+(tb-ha)*min(1, (124-ha[1])/(tb[1]-ha[1]))
    al = np.ones_like(op); V.draw(out, SWD, bone(m(78,73), m(109.4,121.5), ha, tb), al, thr=.42); V.draw(out, UPR, bone(m(66.6,39), m(67,50), sr, el), al); V.draw(out, FOR, bone(m(67,50), m(78,73), el, ha), al)
    n = label(out != ti, E8)[0]; cnt = np.bincount(n.ravel()); cnt[0] = 0; out[cnt[n] < 6] = ti; return out
V.finish(render, sys.argv[2], rest=rest)
