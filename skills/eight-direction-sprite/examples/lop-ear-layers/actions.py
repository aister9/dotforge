"""Run (8 frames) and a basic attack (10 frames) on the layers that walk.py peels: one script for all eight views.
Usage: python actions.py <project> <out> <view>   writes run_* and attack_* beside idle_* and walk_*

run:    both feet leave the ground once per step, the upper body leans from the waist, ears and lantern trail.
attack: hand, lantern and light trail lie on one circle on the ground around her waist (ground), so all eight views show the same swing.
The lantern arm is the drawn sleeve posed by limb(); a far arm borrows the sleeve of a view that shows it.

To reuse: read ARM, SH and rest_hand anew, tune ATK (one row per frame), then PHI and TRAIL for views where head or body hides the prop."""
from walk import *

MIR = -1 if V.mirror else 1
RX, RY = -FY*MIR, FX*MIR                         # her right hand side on the ground (x right, y toward the viewer)
PROF = ((95-Y)/38).clip(0, 1)                    # waist 0, collar and head 1
FARK = T.get('far')

def legs(out, bob, feet):
    L = []
    for k in 'LR':
        a = LEG[k]; far = FARK == k; t, up, pitch = feet[k]
        L.append((-t*FY+(a[4]-122)-6*far, k, a, t, up, pitch*abs(FX), far))
    for z, k, a, t, up, pitch, far in sorted(L, key=lambda q: q[0]):
        hipx, xt, xc, xs, s0, _, _ = a; sc = 1+.007*(-t*FY); off = np.array([-5., 0.]) if pitch > 0 else np.array([4.5, 0.]) if pitch < 0 else np.zeros(2)
        c0 = np.array([xs, s0]); c = np.array([xs+t*abs(FX), s0+CAM*(-t*FY)-1.6*far+up])
        cuff0 = np.array([xc, 110.]); cuff = c+off+turn((cuff0-c0-off)*sc, -pitch); hip = np.array([hipx, 92.+bob]); sh = .86 if far else 1.
        V.draw(out, SKIN[k], bone((xt, 92.), cuff0, hip, cuff, sc, tmin=5.8), Y >= 86+bob, sh); V.draw(out, BOOT[k], box(c0+off, c+off, sc, sc, -pitch), None, sh)

def armless():
    """The body where the lantern arm was peeled from behind it: no leftover hairs, closed outline."""
    m = grow(cover(T['armR'][0]), 7) & (Y > 57) & (Y < 88); a = body.copy(); k = cv2.getStructuringElement(cv2.MORPH_ELLIPSE, (7, 7))
    a[m & ~(cv2.morphologyEx((a != ti).astype(np.uint8), cv2.MORPH_OPEN, k) > 0)] = ti
    return V.drop_specks(outline(a, m), 30)
ARMLESS = armless() if T.get('armR') else body

def compose(bob, lx, ly, feet, ear, hand, tail, tone, lamp=None, arm=None, back=None, front=None, far=None):
    """bob: whole figure; lx, ly: upper body over the waist. lamp: (sway, rise) when the lantern hangs from the resting arm.
    arm: painter pair (behind, before) replacing the lantern arm. back, front: effect painters."""
    out = np.full((H, W), ti, A0.dtype); img = []
    if back: back(out)
    if far: far(out)
    for kind, side, fr, a in LAY:
        if kind == 'armR' and arm: continue
        if far and kind == 'armR' and d == 'w': continue
        if kind == 'ear': dx, dy = ear(side); q = bend(a, dx, dy, lx, bob+ly)
        elif kind == 'tail': q = np.roll(a, (bob+tail[1], tail[0]), (0, 1))
        else: hx, hy = hand[kind]; q = bend(a, AW*hx, AW*hy, r(lx*.85), bob+ly)
        img.append((kind, fr, q))
    x0, yh, yc, lf = T['lan'][1:]
    if not arm:
        hx, hy = hand['armR']; hx += r(lx*.85)-lx; sw, rise = lamp; ax, ay = x0+hx+lx, hy+bob+ly
        lp = np.roll(lan, (ay+rise, hx+lx+sw), (0, 1)); y1 = yc+ay+rise
        for t in np.linspace(0, 1, 40):
            y, x = r(yh+ay-1+(y1-yh-ay+1)*t), r(ax+sw*t)
            if lp[y, x] == ti: lp[y, x] = CORD
        if not lf: out[:] = put(out, lp)
    for k, fr, q in img:
        if not fr: out[:] = put(out, q)
    if arm: arm[0](out)
    legs(out, bob, feet)
    b = (body if not arm or T['armR'][1] else ARMLESS).copy(); hair_tone(b, 'hair', *tone)
    k = ((Y-84)/10).clip(0, 1); left_is_L = LEG['L'][0] < LEG['R'][0]; tl, tr = (feet[c][0]/9 for c in ('LR' if left_is_L else 'RL')); mix = ((X-72)/6).clip(-1, 1)*.5+.5
    s = (tl*(1-mix)+tr*mix).clip(-1.3, 1.3)
    dx = k*s*1.4*abs(FX) if abs(FX) < 1 else k*((X-73.5)/9).clip(-1, 1)*1.6*abs(feet['L'][0]-feet['R'][0])/18
    out[:] = put(out, bend(b, dx+lx*PROF, k*(-s*FY*1.1)+ly*PROF, 0, bob))
    for kind in ('tail', 'armL', 'armR'):
        for k_, fr, q in img:
            if fr and k_ == kind: out[:] = put(out, q)
    if not arm and lf: out[:] = put(out, lp)
    for k_, fr, q in img:
        if fr and k_ == 'ear': out[:] = put(out, q)
    if arm: arm[1](out)
    out = V.drop_specks(out, 12); out = V.clean(out, (out != ti) & (Y > 60) & ~grow(LAMP_AT[0], 3), 1)
    if front: front(out)
    return out
LAMP_AT = [np.zeros((H, W), bool)]              # pixels of the swung lantern, kept out of the clean-up

ARM = dict(     # view the art comes from, outline without the handle, shoulder, wrist
    s=('s', [(60,57.5),(59.8,68),(56,75),(58,78),(52.5,83),(50.5,86.4),(47,88.4),(44,87),(43.6,84),(44.6,80),(44.6,74),(52,65.6)], (57,62), (49.5,81)),
    n=('n', [(85,57),(84.5,66),(87.5,75),(86,78),(90,83),(92,87.4),(96,89),(99.6,87),(99.6,85),(98.8,80),(98.8,73),(91,64.6)], (87.5,62), (94,81)),
    se=('se', SL_D+[(82,86),(86,90),(90,91.4),(92.8,90),(92.8,87.4)]+SL_D2, (86,63), (87.4,83)),
    e=('e', [(75.5,57.6),(70,62),(69.6,72),(68,79),(69.4,82.4),(69.6,87),(71,91),(73,92),(77,91),(79,89),(79.4,84.6),(80,83),(83,80),(82.6,74),(81.4,64),(80,60)], (75.5,62), (75,83)),
    ne=('ne', SL_U+[(61,84.4),(61.8,87.8),(57,91),(52,91),(51,87)]+SL_U2, (62.5,63), (58,83)))
AV = {'sw': 's', 'nw': 'n', 'w': 'e'}.get(d, d); src, apoly, a0, w0 = ARM[AV]
SH = dict(sw=(61.5,63), nw=(86.5,63), w=(74,63)).get(d, a0)
ART = V.art(src, apoly, mirror=src in ('e', 'ne', 'se'))
FARM = ARM['e'] if d == 'w' else ('w', [(75,57.8),(70.4,62),(70.2,72),(68.6,79),(70.4,82),(69.6,88),(73,92),(77,92),(79.4,87),(80,83),(82.4,80),(82,74),(80.6,64),(79,59)], (75.5,62), (75.5,83))
FART = V.art(FARM[0], FARM[1], mirror=FARM[0] == 'e') if abs(FX) == 1 else None
def limb(o, art, a0_, w0_, sh, hp, shade=1., keep=13., cap=5.5):
    """A drawn sleeve and hand from shoulder sh to hand centre hp, with a round shoulder end and its own outline."""
    v = hp-sh; n = max(np.hypot(*v), keep); u = v/max(np.hypot(*v), .1); wr = sh+u*(n-3.5); tmp = np.full((H, W), ti, A0.dtype)
    t = (X+.5-sh[0])*u[0]+(Y+.5-sh[1])*u[1]; clip = (t >= 0) | (np.hypot(X+.5-sh[0], Y+.5-sh[1]) < cap)
    V.draw(tmp, art, bone(a0_, w0_, sh, wr, 1., tmin=6.), clip, shade)
    q = outline(tmp, t > 4.5); tmp = np.where(lab[tmp.clip(0, P-1), 1] < -.02, q, tmp)
    o[:] = put(o, V.drop_specks(tmp, 6))
def far_arm(sh, hp): return (lambda o: limb(o, FART, FARM[2], FARM[3], np.array(sh, float), np.array(hp, float), .94)) if FART is not None else None

# ---------------------------------------------------------------- run: 8 frames, one airborne frame in each step
RN, DUTY, RS = 8, .36, 11.
def run_foot(p):
    p %= 1
    if p < DUTY:
        q = p/DUTY; return -RS+2*RS*q, 0., -.22 if q < .1 else .45*max(0, (q-.55)/.45)
    t = (p-DUTY)/(1-DUTY); e = t*t*(3-2*t)
    return RS*(1-2*e)+2.5*np.sin(np.pi*min(t*2, 1)), -9.5*np.sin(np.pi*t**.8)**.85, .95*np.sin(np.pi*min(t*1.3+.2, 1))-.22*max(0, (t-.75)/.25)

def run(f):
    p = f/RN; w = 2*np.pi*p; bob = [1, 2, -1, -4][f % 4]
    feet = {'L': run_foot(p), 'R': run_foot(p+.5)}
    feet = {k: (t, u+(-2 if f % 4 == 3 else 0), a) for k, (t, u, a) in feet.items()}
    lx, ly = r(-6*abs(FX)), r(1+1.5*abs(FY))
    s2, c2 = np.sin(2*w-.5), np.cos(2*w-.5)
    if FX: ear = lambda s: (EW*(6.5+2.2*s2), EW*(-5.5-3.2*c2))
    else: ear = lambda s: (EW*s*(4.5+2.5*s2), EW*(-5.-4*c2))
    zl = -np.cos(w-.2); amp = 10. if abs(FX) == 1 else 7.
    hand = {k: (r(amp*z*FX), r(amp*z*FY*.55-3.-1.5*abs(z))) for k, z in (('armL', zl), ('armR', -zl*.75))}
    sw = (r(4.+1.8*np.sin(2*w-1.2)) if FX else r(2.2*np.sin(w-.8)))
    return compose(bob, lx, ly, feet, ear, hand, (r(lx*.4), r(-1.5*c2)), (1.4*s2, .8*c2), (sw, -(abs(sw) > 1)-(abs(sw) > 4)),
                   far=far_arm((74+lx*.85, 62+bob+ly), (T['lan'][1]+7+hand['armR'][0]+lx*.85, 87+hand['armR'][1]+bob+ly) if d == 'w' else (74+lx*.85+13*zl*FX, 84+bob+ly-4*abs(zl))))

# ---------------------------------------------------------------- attack: the lantern sweeps from her right to her left on a circle around the waist
rest_hand = np.array(dict(s=(47,85), n=(96,86), sw=(50,86), se=(88,88), w=(60,87), e=(75,88), nw=(95,87), ne=(56,88))[d], float)
op_l = lan != ti; gc = np.array([X[op_l].mean(), Y[op_l].mean()])
near = lambda c: min((i for i in range(P) if i != ti), key=lambda i: ((lab[i]-oklab(np.array(c)/255.))**2).sum())
CORE, GLOW, DEEP = near((255,250,215)), near((255,236,140)), near((236,176,96))
WOOD, WOOD2 = near((92,52,48)), near((150,96,62))

def ground(phi, rad, h):
    """Point at angle phi (0 = ahead, + = her right) on a circle around the body, h above the waist. Also its depth toward the viewer."""
    x, y = np.cos(phi)*FX+np.sin(phi)*RX, np.cos(phi)*FY+np.sin(phi)*RY
    return np.array([C0[0]+rad*x, C0[1]+rad*.42*y-h]), y
hgt = lambda deg: np.interp(deg, [-65, -30, 30, 118], [-3, -2, 3, 17] if FY > -.1 and d != 'w' else [-5, -8, -4, 9])     # a falling diagonal
#        phi, reach, fling, trail from, waist push, crouch, foot step, blend from rest
ATK = [( 85, .85, .3, None, -1, 0, 0., .5), (108, .95, .7, None, -3, 1, -.3, 1), (118, 1., .85, None, -4, 2, -.5, 1),
       ( 45, 1., 1., 118,   3, 3, .8, 1), (-38, 1., 1., 105,  6, 4, 1., 1), (-56, 1., 1., 40,  6, 4, 1., 1),
       (-62, .97, .85, -10, 5, 3, 1., 1), (-48, .9, .5, None, 3, 2, .8, 1), (-5, .82, .15, None, 1, 1, .45, .8), (50, .8, .0, None, 0, 0, .1, .3)]
ATK_MS = [60, 60, 110, 40, 50, 80, 80, 70, 70, 60]
RH, RL = 21., 39. if FY > -.1 else 43.
#            0    1    2    3    4    5    6    7   8   9
PHI = dict(sw=[80, 84, 84, 38, -38, -56, -62, -48, -5, 50], w=[95, 140, 155, 25, -38, -56, -62, -48, -5, 40], n=[85, 105, 112, 66, -78, -92, -96, -86, 60, 75],
           nw=[90, 108, 118, 82, -30, -44, -50, -40, 85, 80], ne=[80, 98, 106, 40, -8, -20, -24, -12, 25, 55])
TRAIL = dict(sw=[84, 82, 40, -15], w=[110, 95, 35, -10], n=[112, 90, 20, -45], nw=[118, 105, 40, 0], ne=[104, 95, 55, 15])
C0 = np.array([72., 66.])*.5+np.array(SH, float)*.5+[0, 5]

def attack(f):
    phi, reach, fling, tr, push, crouch, step, mixr = ATK[f]
    if d in PHI: phi = PHI[d][f]                 # angles where the head or body would not hide the lantern
    if tr is not None and d in TRAIL: tr = TRAIL[d][f-3]
    rad = np.radians(phi)
    tw = [0, 1, 1.5, -1, -2, -2, -1.5, -1, 0, 0][f]; lx, ly = r(push*FX+tw*RX), r(push*FY*.4); bob = crouch
    feet = {'L': (-10.*step, -3.*(f == 3 or f == 8), 0.), 'R': (7.*max(step, 0)-4*max(-step, 0), 0., .3*max(step, 0))}
    hp, hz = ground(rad, RH*reach, hgt(phi)); hp = hp*mixr+rest_hand*(1-mixr)+[lx, ly+bob]
    v = hp-np.array(SH, float)-[lx, ly+bob]; hp = hp-v*max(0, 1-24/max(np.hypot(*v), 1))
    lp, lz = ground(rad, RL*reach, hgt(phi)-2); lp = lp+[lx, ly+bob]
    hang = hp+[(6*np.cos(rad)*FX+6*np.sin(rad)*RX), 15.]; g = lp*fling+hang*(1-fling); g = np.rint(g-gc).astype(int)
    M = 9; g[0] = np.clip(g[0], M-r(gc[0]), W-1-M-r(gc[0])); g[1] = np.clip(g[1], 11-r(gc[1]), H-11-r(gc[1]))
    lamp = np.roll(lan, (g[1], g[0]), (0, 1)); gp = gc+g; LAMP_AT[0] = lamp != ti
    sh = np.array(SH, float)+[lx, ly+bob]
    def paint_arm(o): limb(o, ART, a0, w0, sh+([0, 1.5] if arm_front else [3*np.sign(72-SH[0]), 1.5]), hp, .92 if d == 'w' else 1., cap=5. if arm_front or (hp[0]-sh[0])*(SH[0]-72) > 0 else 0.)
    def paint_lamp(o):
        a = hp; v = gp-a; n = np.hypot(*v); he = a+v/n*min(8, n*.5) if fling > .5 else a+[np.sign(v[0])*min(6, abs(v[0])), 1.]
        cap = gp-v/n*7 if fling > .5 else gp-[0, 8]
        for p0, p1, two in ((a, he, 1), (he, cap, 0)):
            for t in np.linspace(0, 1, 40):
                x, y = np.rint(p0+(p1-p0)*t).astype(int)
                if 0 <= x < W and 0 <= y < H-1: o[y, x] = WOOD
                if two and 0 <= x < W and 0 < y < H and o[y-1, x] != WOOD: o[y-1, x] = WOOD2
        o[:] = put(o, lamp)
    arm_front = hz*RH+18*RY > -5; lamp_front = lz > -.12
    if d in ('s', 'se', 'sw') and f >= 3: lamp_front = True
    if d in ('n', 'nw') and 3 <= f <= 7: arm_front = lamp_front = False                   # all of it happens in front of her, so behind her back
    def trail(o, want_front):
        if tr is None: return
        e_ = np.full((H, W), ti, A0.dtype)
        S = np.linspace(np.radians(tr), rad, 260); fade = f == 6
        for tier, (wd, col) in enumerate(((9.5, DEEP), (7.4, GLOW), (4.2, CORE))):
            m = np.zeros((H*4, W*4), np.uint8); st = [0, .12, .35][tier]
            if fade and tier == 2: continue
            for i in range(len(S)-1):
                t = i/(len(S)-1)
                if t < st: continue
                q_ = (t-st)/(1-st); h = wd*(q_**.7)*(1-.35*max(0, (q_-.7)/.3))*(.45 if fade else 1)*min(1., .45+abs(S[-1]-S[0])/1.8)
                q = []
                for s_, r_ in ((S[i], h), (S[i+1], h), (S[i+1], -h), (S[i], -h)):
                    c, z = ground(s_, (RL+r_)*reach, hgt(np.degrees(s_))-2); q.append(c+[lx, ly+bob])
                if (z > -.12) != want_front: continue
                cv2.fillPoly(m, [np.int32(np.rint(np.array(q)*4))], 1)
                cv2.line(m, *(tuple(int(v) for v in np.rint((ground(S[i], RL*reach, hgt(np.degrees(S[i]))-2+e)[0]+[lx, ly+bob])*4)) for e in (h*.55, -h*.55)), 1, 4)
            e_[m.reshape(H, 4, W, 4).mean((1, 3)) >= .5] = col
        e_ = V.clean(e_, e_ != ti, 2); u = lambda dx, dy: np.roll(e_, (dy, dx), (0, 1)) == DEEP
        dots = (e_ == DEEP) & ~u(1, 0) & ~u(-1, 0) & ~u(0, 1) & ~u(0, -1); e_[dots] = GLOW; o[:] = put(o, e_)
    def behind(o):
        trail(o, False)
        if not lamp_front: paint_lamp(o)
    def arm_b(o):
        if not arm_front: paint_arm(o)
    def arm_f(o):
        if arm_front: paint_arm(o)
    def before(o):
        trail(o, True)
        if lamp_front: paint_lamp(o)
        if arm_front and lamp_front: paint_arm(o)
    v = [0, -.5, -.3, 1., 1.6, 1.1, .3, -.4, -.5, -.2][f]          # ears lag behind the turn of the shoulders
    ear = lambda s: (EW*(-3.6*v*RX*(-1)*.9 + 2.2*max(v, 0)*(-FX) + (s*1.5*abs(v) if not FX else 0)), EW*(-3.5*abs(v)))
    z = [-.2, -.8, -1., .3, 1., 1.1, .9, .6, .3, .1][f]
    hand = {'armL': (r(-4.5*z*FX-2.*abs(z)*RX*(not FX)), r(-4*z*FY*.5-1.5*abs(z)))}
    return compose(bob, lx, ly, feet, ear, hand, (r(lx*.4), 0), (1.2*v, 0), None, (arm_b, arm_f), behind, before,
                   far=far_arm((74+lx*.9, 62+bob+ly), (74+lx*.9+9*z, 83+bob+ly)) if d == 'e' else None)

if __name__ == '__main__':
    V.write('run', [run(f) for f in range(RN)], 70, sys.argv[2], cycle_px=round(2*RS/DUTY))
    V.write('attack', [attack(f) for f in range(len(ATK))], ATK_MS, sys.argv[2])
