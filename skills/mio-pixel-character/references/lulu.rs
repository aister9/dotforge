use dotforge_core::{
    anim::save_frames_gif, export::save_indexed_png as save, quantize::RgbaImage,
    IndexedCanvas as C, Palette, Rgba8,
};
use std::fs;
const DIR: &str = "output/lulu";
const N: u32 = 96;
const COUNT: usize = 12;
const PARTS: [(&str, i32, i32); COUNT] = [
    ("scarf", 38, 51),
    ("ear_far", 53, 27),
    ("ear_near", 37, 30),
    ("hair_back", 42, 36),
    ("boots", 44, 77),
    ("arm_far", 54, 52),
    ("letter", 67, 48),
    ("coat", 45, 54),
    ("satchel", 35, 64),
    ("arm_near", 38, 54),
    ("face", 47, 43),
    ("fringe", 46, 33),
];
fn palette() -> Palette {
    let mut v = vec![Rgba8::TRANSPARENT];
    for h in "211126 431c36 69324a 9b5663 c58080 ffafa4 ffd4bc ffebdc fff9ee ffffff edced2 d5afc9 af85b3 835b91 513665 241835 342054 493170 644592 8966b2 730f30 a81135 d81b39 ff4550 ff7986 743323 ae4b1e e7601e ff8834 ffba53 ffdf80 34421b 658329 acc541 422334 673639 915044 c4784c f5976e".split_whitespace(){v.push(Rgba8::from_hex(&format!("#{h}")).unwrap())}
    Palette::new("Lulu", v, 40, Some(0)).unwrap()
}
fn blank(p: &Palette) -> C {
    C::new(N, N, p.clone(), 0).unwrap()
}
fn over(dst: &mut C, src: &C, u: i32, v: i32) {
    for y in 0..N as i32 {
        for x in 0..N as i32 {
            let k = src.get_pixel(x, y).unwrap();
            if k != 0 {
                assert!(
                    (0..dst.width() as i32).contains(&(x + u))
                        && (0..dst.height() as i32).contains(&(y + v))
                );
                dst.set_pixel(x + u, y + v, k)
            }
        }
    }
}
fn snap(p: &Palette, src: &RgbaImage) -> C {
    let mut c = blank(p);
    for y in 0..85 {
        for x in 0..72 {
            let mut votes = [0u8; 40];
            for j in [4, 8, 12] {
                for i in [4, 8, 12] {
                    let a = src.get(x * 16 + i, y * 16 + j);
                    let k = if a.a < 135 { 0 } else { p.nearest_opaque(a) };
                    votes[k as usize] += 1;
                }
            }
            let k = (0..40).max_by_key(|&i| votes[i]).unwrap() as u8;
            c.set_pixel(12 + x as i32, 5 + y as i32, k);
        }
    }
    let tmp = c.clone();
    for y in 1..95 {
        for x in 1..95 {
            if tmp.get_pixel(x, y) == Some(0)
                && [(0, -1), (0, 1), (-1, 0), (1, 0)]
                    .iter()
                    .any(|&(i, j)| tmp.get_pixel(x + i, y + j).unwrap() > 2)
            {
                c.set_pixel(x, y, 1)
            }
        }
    }
    c
}
fn part(x: i32, y: i32, k: u8) -> usize {
    if y < 27 && x >= 41 + y.saturating_sub(21).max(0) / 2 {
        return 1;
    }
    if y <= 36 && x <= (if y <= 24 { 32 } else { 31 - (y - 24) * 2 }) {
        return 2;
    }
    if y >= 38 && y < 54 && x <= 29 && matches!(k,1..=4|21..=25) {
        return 0;
    }
    if x >= 59 && y >= 36 && y <= 46 && !(x <= 60 && y >= 42 && y <= 44) {
        return 6;
    }
    if x >= 46 && y >= 41 && y < 51 && x >= 48 - (y - 44).max(0) / 3 {
        return 5;
    }
    if y >= 70
        || (y >= 67
            && ((26..=30).contains(&x) || (40..=44).contains(&x))
            && matches!(k, 5..=8 | 25))
    {
        return 4;
    }
    if y >= 52 && x <= 28 && ((x <= 23 && y <= 58) || (y >= 56 && x <= (29 - (y - 59).max(0)))) {
        return 8;
    }
    if (49..=56).contains(&y) && x >= 24 && x <= 35 - (y - 51).max(0) / 2 {
        return 9;
    }
    if y <= 43
        && x >= 18
        && x <= 52
        && !(y >= 39 && x < 25)
        && !(y >= 42 && x > 35 && x < 44 && matches!(k, 21..=24))
    {
        if x < 31 && y >= 28 || x >= 47 && y >= 33 {
            return 3;
        }
        if y >= 26 && y <= 35 && x >= 30 && x <= 46 && matches!(k, 9..=15 | 20) {
            return 11;
        }
        return 10;
    }
    7
}
fn main() -> Result<(), String> {
    fs::create_dir_all(DIR).map_err(|e| e.to_string())?;
    let p = palette();
    let src = RgbaImage::load_png("assets/raw/lulu_mail.png")?;
    assert_eq!((src.width, src.height), (1154, 1363));
    let mut base = snap(&p, &src);
    // Pin the expression and tiny postal emblems at the native resolution.
    for (x, y, k) in [
        (48, 40, 11),
        (49, 40, 2),
        (50, 40, 10),
        (51, 40, 2),
        (47, 41, 9),
        (48, 41, 9),
        (49, 41, 21),
        (50, 41, 1),
        (51, 41, 21),
        (47, 42, 9),
        (48, 42, 10),
        (49, 42, 23),
        (50, 42, 22),
        (51, 42, 23),
        (49, 43, 24),
        (50, 43, 25),
        (51, 43, 24),
        (56, 39, 2),
        (57, 39, 1),
        (55, 40, 9),
        (56, 40, 10),
        (57, 40, 2),
        (55, 41, 10),
        (56, 41, 22),
        (57, 41, 21),
        (56, 42, 24),
        (57, 42, 25),
        (54, 43, 7),
        (54, 44, 2),
        (55, 44, 2),
        (53, 44, 2),
        (53, 45, 23),
        (54, 45, 24),
        (55, 45, 4),
        (53, 46, 25),
        (54, 46, 25),
        (48, 44, 6),
        (49, 44, 25),
        (57, 43, 6),
    ] {
        base.set_pixel(x, y, k);
    }
    for (x, y) in [(36, 79), (55, 79)] {
        for (dx, dy, k) in [
            (0, 0, 31),
            (1, 0, 30),
            (2, 0, 30),
            (0, 1, 30),
            (2, 1, 29),
            (0, 2, 29),
            (1, 2, 29),
            (2, 2, 29),
        ] {
            base.set_pixel(x + dx, y + dy, k);
        }
    }
    for (x, y, k) in [
        (73, 46, 11),
        (74, 47, 13),
        (79, 46, 13),
        (80, 45, 11),
        (75, 46, 23),
        (76, 46, 9),
        (77, 46, 23),
        (75, 47, 22),
        (76, 47, 24),
        (77, 47, 22),
        (76, 48, 21),
        (75, 48, 8),
        (78, 48, 12),
        (79, 49, 11),
        (74, 49, 11),
    ] {
        base.set_pixel(x, y, k);
    }

    let mut sheets: Vec<C> = (0..COUNT)
        .map(|_| C::new(4 * N, 4 * N, p.clone(), 0).unwrap())
        .collect();
    let mut sheet = C::new(4 * N, 4 * N, p.clone(), 0)?;
    let mut frames = vec![];
    let mut info = vec![];
    let motion = [0, 0, 0, -1, -1, -1, -1, -1, 0, 0, 1, 1, 0, 0, 0, 0];
    for f in 0..16 {
        let mut layers: Vec<C> = (0..COUNT).map(|_| blank(&p)).collect();
        let body = motion[f];
        let head = motion[(f + 15) % 16];
        let ear = motion[(f + 13) % 16];
        let far = motion[(f + 14) % 16];
        let tail = motion[(f + 12) % 16];
        for y in -1i32..86 {
            for x in -1i32..73 {
                let k = base.get_pixel(x + 12, y + 5).unwrap();
                if k == 0 {
                    continue;
                }
                let z = part(x, y, k);
                let (dx, dy) = match z {
                    0 => (0, body + tail * (29 - x).clamp(0, 26) / 9),
                    1 => (far * (22 - y).max(0) / 10, head),
                    2 => (0, head + ear * (30 - x).max(0) / 9),
                    3 | 10 | 11 => (0, head),
                    4 => (0, 0),
                    5 | 6 => (0, body + far * (x - 49).clamp(0, 20) / 17),
                    _ => (0, body),
                };
                let c = &mut layers[z];
                c.set_pixel(x + 12 + dx, y + 5 + dy, k);
            }
        }
        // Backfill exposed seams in the shadow plane, leaving the visible rest pose intact.
        if head != body {
            for i in 40..56 {
                layers[0].set_pixel(i, 48 + body.min(head) + 1, 21);
            }
        }
        if body < 0 {
            for i in (38..42).chain(53..56) {
                if layers[4].get_pixel(i, 74) == Some(0) {
                    layers[4].set_pixel(i, 74, 7);
                }
            }
        }
        let blink = f == 10;
        if blink {
            for (a, b) in [(46, 51), (55, 57)] {
                for j in 39..=43 {
                    for i in a..=b {
                        layers[10].set_pixel(
                            i,
                            j + head,
                            if j == 42 && i > a || j == 41 && i == a {
                                1
                            } else {
                                7
                            },
                        );
                        layers[11].set_pixel(i, j + head, 0);
                    }
                }
            }
        }
        let mut result = blank(&p);
        let (u, v) = (f as i32 % 4 * 96, f as i32 / 4 * 96);
        for (z, c) in layers.iter().enumerate() {
            c.validate_palette_lock()?;
            over(&mut result, c, 0, 0);
            over(&mut sheets[z], c, u, v);
            if f == 0 {
                save(c, format!("{DIR}/{}.png", PARTS[z].0))?;
            }
        }
        if f == 0 {
            assert_eq!(result.pixels(), base.pixels());
        }
        for y in 35..42 {
            for x in 35..46 {
                if blink && y <= 38 {
                    continue;
                }
                assert_eq!(
                    result.get_pixel(x + 12, y + 5 + head),
                    base.get_pixel(x + 12, y + 5)
                );
            }
        }
        result.validate_palette_lock()?;
        over(&mut sheet, &result, u, v);
        frames.push(result);
        info.push(serde_json::json!({"frame":f,"blink":blink,"body_y":body,"head_y":head,"ears":[ear,far],"scarf":tail}));
    }
    for (z, c) in sheets.iter().enumerate() {
        save(c, format!("{DIR}/{}_sheet.png", PARTS[z].0))?;
    }
    save(&base, format!("{DIR}/lulu.png"))?;
    save(&base.upscale_nearest(6)?, format!("{DIR}/lulu_6x.png"))?;
    save(&sheet, format!("{DIR}/idle.png"))?;
    save(&sheet.upscale_nearest(2)?, format!("{DIR}/review.png"))?;
    save_frames_gif(&frames, &[], 8, 4, format!("{DIR}/idle.gif"))?;
    fs::write(format!("{DIR}/rig.json"),serde_json::to_vec_pretty(&serde_json::json!({"layers_back_to_front":PARTS,"coordinates":"name, pivot x, pivot y on rest canvas","size":[96,96],"columns":4,"fps":12.5,"frames":info})).unwrap()).map_err(|e|e.to_string())
}
