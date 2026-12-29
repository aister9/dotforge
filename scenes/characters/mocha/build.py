"""모카 (capybara bathhouse keeper): split the converted sprite into complete parts, retouch, rig, animate.
Source illustration: gpt-image (assets/raw, gitignored). Run at repository root; needs numpy + Pillow."""
import json, sys
from pathlib import Path
import numpy as np
from PIL import Image, ImageDraw
sys.path.insert(0, str(Path(__file__).parent))
from convert import CELL, N, PAL, RGB, index, load, vote

L, T, R, B = 8, 22, 46, 4                       # canvas padding around the 128 grid
W, H = N + L + R, N + T + B
C = {c: i + 1 for i, c in enumerate(PAL)}
INK = (1, 2)
HERE = Path("scenes/characters/mocha")

# Back to front, polygons in source-illustration pixels. Unclaimed pixels belong to the body.
MASK = dict(
    ribbon_low=[[(30, 660), (120, 650), (250, 660), (332, 637), (331, 650), (336, 700), (250, 745), (50, 820), (30, 820)]],
    ribbon_top=[[(30, 660), (30, 535), (250, 535), (334, 598), (332, 637), (250, 660), (120, 650)]],
    legs=[[(380, 784), (545, 814), (595, 814), (700, 790), (725, 1024), (335, 1024)]],
    body=[],
    ladle=[[(832, 148), (995, 148), (995, 290), (897, 296), (870, 416), (838, 416), (858, 290), (836, 285)],
           [(850, 482), (832, 590), (817, 705), (783, 705), (788, 640), (820, 486)]],
    arm=[[(703, 440), (790, 430), (806, 436), (812, 408), (890, 402), (890, 486), (806, 510), (795, 600), (750, 668), (687, 652), (684, 594), (683, 535), (702, 520)]],
    ear_l=[[(325, 78), (446, 78), (446, 122), (402, 150), (374, 188), (325, 184)]],
    ear_r=[[(588, 58), (684, 58), (684, 132), (660, 122), (592, 102)]],
    head=[[(260, 60), (790, 60), (790, 350), (760, 418), (724, 462), (690, 458), (640, 440), (612, 440), (606, 452), (556, 440), (551, 496), (532, 484),
           (515, 470), (480, 474), (470, 482), (430, 492), (340, 484), (262, 420)]],
    yuzu=[[(396, 0), (532, 0), (578, 45), (578, 100), (560, 106), (510, 108), (455, 114), (442, 110), (442, 62), (396, 56)]])

KEY = dict(L="270a18", d="461e1e", b="8a4a1e", o="e6962f", y="fabf0e", Y="ffe04a", H="fffaf0", w="c9b4c0", W="e8dfe6", m="7a1c22",
           p="f5a98a", P="e0796b", s="f9caa4", h="8f4634")
HEM = (45, 90, 90, 101)                                                  # seigaiha print, native cells
EYES = [(65, 40, ["....LLLLLLL", ".LLLLLLLLLL", "LLLwddLHHdL", "..LwddLHHd.", "...WboLLob.", "...WooyyyoW", "....oyYYo..", ".....bbb..."]),
        (82, 39, ["LLLLLL.", ".LLLLLL", ".WdLHHL", ".WdLHHL", ".WoLobW", ".WoyyoW", "..oYYo.", "...bb.."]),
        (79, 47, ["m....m", ".mmmm."])]
SHUT = [(66, 43, ["...LLLLL..", ".LLL...LL.", "LL......L."]), (82, 42, [".LLLL..", "LL..LL.", "L....L."]), EYES[2]]


def art(g, specs):
    for x, y, rows in specs:
        for j, r in enumerate(rows):
            for i, ch in enumerate(r):
                if ch != ".": g[y + j, x + i] = C[KEY[ch]]
    return g


def near(g):
    p = np.pad(g, 1); return np.stack([p[:-2, 1:-1], p[2:, 1:-1], p[1:-1, :-2], p[1:-1, 2:]])


def owners():
    """Cell ownership by polygon coverage; later parts win ties."""
    best, own = np.full((N, N), .5), np.full((N, N), list(MASK).index("body"))
    names = list(MASK)
    for n in sorted(names, key=lambda n: n.startswith("ear")):              # ears sit behind the hood but claim their own pixels
        i, polys = names.index(n), MASK[n]
        if not polys: continue
        im = Image.new("L", (1024, 1024)); d = ImageDraw.Draw(im)
        for p in polys: d.polygon(p, fill=255)
        cov = np.asarray(im, float).reshape(N, CELL, N, CELL).mean((1, 3)) / 255
        own = np.where(cov >= best, i, own); best = np.maximum(best, np.where(cov >= best, cov, 0))
    return own


def extend(g, over, n):
    """Continue a part n pixels beneath whatever covers it, then close the new edge with ink."""
    g = g.copy(); new = np.zeros_like(g, bool)
    for _ in range(n):
        s = np.where(np.isin(g, INK), 0, g); m = near(s).max(0); add = (g == 0) & over & (m > 0)
        g[add] = m[add]; new |= add
    g[new & (near(g) == 0).any(0)] = 1
    return g


def tidy(g):
    """Merge true single-pixel specks into their most common neighbour."""
    p = np.pad(g, 1); o = g.copy()
    for y, x in zip(*np.nonzero(g)):
        w = p[y:y + 3, x:x + 3].ravel().tolist(); me = w.pop(4)
        if me not in w:
            w = [v for v in w if v > 2] or [v for v in w if v]
            if w: o[y, x] = max(set(w), key=w.count)
    return o


def sprite():
    rgb, al = load(); raw = vote(index(rgb, al, RGB), HEM); g = tidy(raw); own = owners()
    x0, y0, x1, y1 = HEM; g[y0:y1, x0:x1] = raw[y0:y1, x0:x1]
    v = g[17:28, 69:87]; v[np.isin(v, [C["a55c33"], C["6e2f28"]])] = C["8f4634"]          # one flat snout
    # contour repair: grow ink where the painted line fell between cells
    s = np.where(np.isin(g, INK), 0, g); nb = near(s); hole = (g == 0) & (nb > 0).any(0)
    d = (nb > 0).argmax(0); dy, dx = np.array([-1, 1, 0, 0])[d], np.array([0, 0, -1, 1])[d]
    yy, xx = np.mgrid[:N, :N]; own = np.where(hole, own[np.clip(yy + dy, 0, N - 1), np.clip(xx + dx, 0, N - 1)], own); g[hole] = 1
    # orphaned scraps of a polygon go to whichever part surrounds them
    for i in range(len(names := list(MASK))):
        todo = {(int(y), int(x)) for y, x in zip(*np.nonzero((own == i) & (g > 0)))}; comps = []
        while todo:
            st = [todo.pop()]; c = [st[0]]
            while st:
                y, x = st.pop()
                for q in [(y + a, x + b) for a in (-1, 0, 1) for b in (-1, 0, 1)]:
                    if q in todo: todo.remove(q); st.append(q); c.append(q)
            comps.append(c)
        if names[i] in ("body", "ladle"): comps = [c for c in comps if len(c) < 5] + [[]]
        for c in sorted(comps, key=len)[:-1]:
            nb = [own[y + a, x + b] for y, x in c for a in (-1, 0, 1) for b in (-1, 0, 1) if 0 <= y + a < N and 0 <= x + b < N and g[y + a, x + b] and own[y + a, x + b] != i]
            if nb:
                for y, x in c: own[y, x] = max(set(nb), key=nb.count)
    return g, own


def props(g):
    """Bucket, towel, hand and cord knot redrawn on the native grid after the illustration."""
    im = Image.fromarray(g.astype(np.uint8)); d = ImageDraw.Draw(im); c = lambda k: C[k]
    d.polygon([(53, 72), (72, 72), (70, 87), (52, 87)], fill=c("faac4c"), outline=1)
    for x, k in ((55, "fbd383"), (58, "e6962f"), (61, "e6962f"), (65, "e6962f"), (68, "c06f2c"), (69, "c06f2c"), (70, "c06f2c")):
        d.line([(x, 74), (x - (1 if x < 62 else 0), 86)], fill=c(k))
    for y in (78, 85): d.line([(53, y), (71 if y < 80 else 69, y)], fill=c("8a4a1e")); d.line([(54, y - 1), (60, y - 1)], fill=c("fbd383"))
    d.ellipse([52, 69, 73, 75], fill=c("fbd383"), outline=1); d.ellipse([54, 70, 71, 74], fill=c("8a4a1e")); d.line([(57, 73), (68, 73)], fill=c("c06f2c"))
    d.polygon([(60, 71), (63, 69), (70, 69), (73, 72), (73, 82), (72, 83), (63, 83), (62, 82), (62, 75)], fill=c("fffaf0"), outline=1)
    d.line([(67, 74), (68, 79)], fill=c("c9b4c0")); d.line([(64, 81), (71, 81)], fill=c("e8dfe6")); d.line([(72, 73), (72, 81)], fill=c("e8dfe6"))
    d.polygon([(48, 76), (52, 75), (56, 78), (60, 80), (61, 82), (60, 86), (56, 87), (52, 84), (49, 80)], fill=c("f9caa4"), outline=1)
    d.line([(49, 77), (51, 76)], fill=c("f5a98a")); d.line([(52, 82), (55, 85)], fill=c("f5a98a")); d.line([(52, 77), (55, 79)], fill=c("fde3c8"))
    for y in (82, 84): d.line([(57, y), (59, y)], fill=c("e0796b"))
    g = np.asarray(im).astype(int).copy(); v = g[61:72, 74:83]; o = v.copy()
    bad = np.isin(o, [1, 2] + [C[k] for k in ("7a1c22", "ab3220", "df4a2d", "f47a4a", "ffa65e")]); rows = np.arange(61, 72)[:, None]
    v[bad & (rows < 68)] = C["cb8053"]; v[bad & (rows >= 68)] = C["33305a"]
    K = dict(KEY, R="df4a2d", r="ab3220", O="f47a4a")
    for j, row in enumerate(["LOOLLLOOL", "OLRRORRLR", "LRRROORRL", ".LLRORLL.", ".LRL.LRL.", ".LRL.LRL.", "LORL.LORL", "LRrL.LRrL", ".LL...LL."]):
        for i, ch in enumerate(row):
            if ch != ".": g[62 + j, 74 + i] = C[K[ch]]
    return g


def parts():
    g, own = sprite(); names = list(MASK)
    v = own[:60, 100:]; v[v == names.index("body")] = names.index("ladle")   # nothing of the torso reaches the ladle side
    p = {n: np.where(own == i, g, 0) for i, n in enumerate(names)}
    p["body"] = np.where(own == names.index("body"), props(g), 0)
    front = lambda n: np.isin(own, range(names.index(n) + 1, len(names))) & (g > 0)
    head = p["head"]                                                       # clean skin beneath the eye layer
    for x0, x1, y0, y1 in ((67, 77, 40, 48), (82, 88, 39, 46), (79, 85, 46, 49)):
        v = head[y0:y1 + 1, x0:x1 + 1]; v[~np.isin(v, [C["6e2f28"], C["8f4634"]])] = C["f9caa4"]
    art(head, [(69, 49, ["pPpPpp", ".pPpPp"]), (85, 47, ["pPp", "pPp"])])
    art(head, [(73, 19, ["LL.", ".LL"]), (82, 19, [".LL", "LL."]), (80, 22, ["L", "L", "L", "L", "L"])])       # nostrils and cleft
    art(p["yuzu"], [(64, 7, ["YYHHY", ".YYHY", "..YY."])])
    p["eyes"] = art(np.zeros_like(g), EYES)
    for y in range(51, 62):                                                # shaft continues through the fist
        t = (y - 51) / 10; x = round(107.0 - 2.9 * t)
        for i, c in enumerate(("270a18", "fbd383", "faac4c", "270a18")):
            if p["ladle"][y, x - 1 + i] == 0: p["ladle"][y, x - 1 + i] = C[c]
    for n, k in dict(ribbon_low=6, ribbon_top=6, legs=4, ear_l=4, ear_r=4).items(): p[n] = extend(p[n], front(n), k)
    p["body"] = extend(p["body"], np.isin(own, [names.index("head")]) & (g > 0), 3)
    p["body"] = extend(p["body"], (own == names.index("arm")) & (g > 0) & (np.mgrid[:N, :N][0] > 60), 5)
    p["head"] = extend(p["head"], (own == names.index("yuzu")) & (g > 0), 3)
    for n in ("arm", "head", "ladle", "body"):                             # drop pixels that rotation would leave floating
        nb = np.pad(p[n], 1); lone = [(y, x) for y, x in zip(*np.nonzero(p[n])) if (nb[y:y + 3, x:x + 3] > 0).sum() <= 2]
        for y, x in lone: p[n][y, x] = 0
    return p


ORDER = ["ribbon_low", "ribbon_top", "ladle", "legs", "body", "arm", "ear_l", "ear_r", "head", "yuzu", "eyes"]
RIG = dict(ribbon_low=((42, 82), "body"), ribbon_top=((42, 78), "body"), legs=((66, 124), None), body=((66, 100), None), ladle=((105, 56), "arm"),
           arm=((88, 60), "body"), ear_l=((52, 21), "head"), ear_r=((79, 14), "head"), head=((72, 56), "body"), yuzu=((63, 9), "head"), eyes=((76, 44), "head"))


def keys(*rows):
    """(frame, angle, dx, dy[, hold])"""
    return [dict(frame=f, angle=a, offset=[x, y], **({"hold": True} if h else {})) for f, a, x, y, *h in rows]


def blink(eyes, *spans):
    s = art(np.zeros_like(eyes), SHUT)
    e = [[int(x) + L, int(y) + T, int(s[y, x])] for y, x in zip(*np.nonzero((eyes > 0) | (s > 0)))]
    return [k for a, b in spans for k in (dict(frame=a, edits=e), dict(frame=b))]


def frame(f, px):
    return dict(frame=f, edits=[[x, y, c] for (x, y), c in sorted(px.items()) if 0 <= x < W and 0 <= y < H])


def water(f0):
    """Bath water: ribbon swept by the cup, thrown crescent, then ballistic drops."""
    deep, mid, foam, white = C["2f8fb0"], C["6fd0dc"], C["d4f6f4"], C["fffaf0"]
    cx, cy, out, rng = 120, 80, [], np.random.default_rng(11)
    drops = [(rng.uniform(-.9, .75), rng.uniform(1.0, 3.0), rng.uniform(-1.7, .5), rng.integers(1, 4)) for _ in range(26)]
    for t in range(18):
        px = {}
        if t < 10:                                                          # a heavy sheet of water: thin tail, fat leading lip
            a1 = np.radians([-48, 4, 44, 58, 62, 62, 61, 58, 54, 50][t]); a0 = np.radians([-92, -90, -82, -68, -54, -42, -32, -22, -12, 0][t])
            r1 = [36, 39, 43, 45, 46, 46, 46, 46, 46, 46][t]; th = [8, 13, 18, 19, 17, 14, 11, 8, 6, 4][t]; sx = [0, 0, 0, 1, 3, 5, 6, 7, 8, 8][t]
            for y in range(H):
                for x in range(100, W):
                    u, v = x - cx - sx, y - cy; r, a = np.hypot(u, v), np.arctan2(v, u)
                    if not a0 <= a <= a1: continue
                    k = (a - a0) / (a1 - a0); lip = min(1, (1 - k) * 5) ** .5
                    e = r1 + (1.6 * np.sin(a * 8 - t * 1.1) + 1.1 * np.sin(a * 17 + t * 1.7)) * (.3 + k)
                    w = th * k ** .8 * lip * (1 + .28 * np.sin(a * 11 + t * .9) + .16 * np.sin(a * 23 - t))
                    if not e - w <= r <= e: continue
                    q = (e - r) / max(w, .1)
                    if t > 3 and np.sin(a * 12 + q * 5 + t) + .5 * np.sin(a * 29 - r) > 1.35 - (t - 3) * .26: continue
                    vein = np.sin(q * 8.5 + a * 7 - t * .8) > .86
                    px[x, y] = white if q < .12 else foam if q < .24 or vein else mid if q < .66 else deep
        if t >= 2:
            s = t - 2
            for a, vx, vy, z in drops:
                x, y = cx + 38 * np.cos(a) + vx * s, cy + 38 * np.sin(a) + vy * s + .13 * s * s
                z = max(1, z - s // 5)
                if y > T + 126: continue
                for i in range(z):
                    for j in range(z + 1): px[round(x) + i, round(y) + j] = foam if i == 0 and j == 0 else mid if j < z else deep
        out.append(frame(f0 + t, px))
    return out + [dict(frame=f0 + 18)]


def clips(eyes):
    n = 32
    idle = dict(frames=n, delay_cs=8, scale=4, columns=8, tracks=dict(
        body=keys((0, 0, 0, 0), (8, 0, 0, 1), (16, 0, 0, 1), (24, 0, 0, 0)), head=keys((3, 0, 0, 0), (12, 0, 0, 1), (18, 0, 0, 1), (27, 0, 0, 0)),
        ribbon_top=keys((0, 0, 0, 0), (7, 7, 0, 0), (16, -5, 0, 0), (25, 3, 0, 0), (31, 0, 0, 0)),
        ribbon_low=keys((0, 0, 0, 0), (9, 8, 0, 0), (18, -5, 0, 0), (27, 3, 0, 0), (31, 0, 0, 0)),
        arm=keys((0, 0, 0, 0), (9, 3, 0, 0), (18, 0, 0, 0)), ladle=keys((0, 0, 0, 0), (10, -5, 0, 0), (21, 3, 0, 0), (31, 0, 0, 0)),
        yuzu=keys((0, 0, 0, 0), (8, -5, 0, 0), (16, 0, 0, 0), (24, 5, 0, 0), (31, 0, 0, 0)),
        ear_l=keys((17, 0, 0, 0), (18, -14, 0, 0), (20, 7, 0, 0), (22, 0, 0, 0)), ear_r=keys((18, 0, 0, 0), (19, 14, 0, 0), (21, -6, 0, 0), (23, 0, 0, 0)),
        eyes=blink(eyes, (12, 14), (26, 29))))
    n = 44
    act = dict(frames=n, delay_cs=5, scale=4, columns=8, tracks=dict(
        body=keys((0, 0, 0, 0), (7, 0, -3, 1), (9, 0, -3, 1), (12, 0, 3, 1), (19, 0, 3, 1), (26, 0, 1, 1), (32, 0, 0, 0)),
        head=keys((0, 0, 0, 0), (8, 0, 0, 1), (10, 0, 0, 1), (13, 0, 1, 0), (20, 0, 1, 0), (24, 0, 0, 1), (30, 0, 0, 0)),
        arm=keys((0, 0, 0, 0), (7, -26, 0, 0), (9, -28, 0, 0), (12, 20, 0, 0), (18, 23, 0, 0), (28, -4, 0, 0), (34, 0, 0, 0)),
        ladle=keys((0, 0, 0, 0), (7, -30, 0, 0), (9, -34, 0, 0), (12, 66, 0, 0), (18, 74, 0, 0), (28, -9, 0, 0), (34, 4, 0, 0), (39, 0, 0, 0)),
        ribbon_top=keys((0, 0, 0, 0), (8, -12, 0, 0), (13, 16, 0, 0), (19, 5, 0, 0), (26, -8, 0, 0), (35, 4, 0, 0), (42, 0, 0, 0)),
        ribbon_low=keys((0, 0, 0, 0), (9, -12, 0, 0), (14, 17, 0, 0), (21, 4, 0, 0), (28, -8, 0, 0), (36, 4, 0, 0), (43, 0, 0, 0)),
        yuzu=keys((0, 0, 0, 0), (8, 7, 0, 0), (10, 9, 0, 0), (13, -13, -1, -5), (16, -5, 0, -3), (18, 6, 0, 0), (22, -5, 0, 0), (27, 3, 0, 0), (32, 0, 0, 0)),
        ear_l=keys((6, 0, 0, 0), (10, 10, 0, 0), (13, -16, 0, 0), (18, 5, 0, 0), (23, 0, 0, 0)), ear_r=keys((6, 0, 0, 0), (10, 8, 0, 0), (13, -12, 0, 0), (18, 5, 0, 0), (23, 0, 0, 0)),
        eyes=blink(eyes, (4, 9), (22, 33)), water=water(10)))
    return dict(idle=idle, splash=act)


def main():
    p = parts(); (HERE / "parts").mkdir(exist_ok=True); recipe = []
    for n in ORDER:
        full = np.zeros((H, W), int); full[T:T + N, L:L + N] = p[n]
        im = np.zeros((H, W, 4), np.uint8); on = full > 0; im[on, :3] = RGB[full[on] - 1]; im[on, 3] = 255
        Image.fromarray(im).save(HERE / "parts" / f"{n}.png")
        (x, y), parent = RIG[n]
        recipe.append(dict(name=n, master=dict(source=f"{(HERE / 'parts' / n).as_posix()}.png"), pivot=[x + L, y + T],
                           **({"parent": parent} if parent else {}), **({"protect": True} if n == "eyes" else {}), **({"fixed": True} if n == "legs" else {})))
        if n == "legs": del recipe[-1]["pivot"]
    recipe.append(dict(name="water", effect=True, pivot=[0, 0]))
    Path("scenes/characters/mocha.json").write_text(json.dumps(dict(palette=["#" + c for c in PAL], max_colors=40, parts=recipe, clips=clips(p["eyes"])), separators=(",", ":")) + "\n")


if __name__ == "__main__":
    main()
