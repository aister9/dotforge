//! Isolated, opt-in experimental pixel-art beauty techniques.
//!
//! This module is intentionally **not** wired into `dotforge` CLI commands, MCP tools,
//! JSON/DSL scene schemas, or `skills/pixel-art/SKILL.md` so the active production
//! pipeline and skill behavior remain completely unchanged.
//!
//! Status labels:
//! - `[Ready]` — Cleanly validated in `beauty_lab` V2; safe to promote when desired.
//! - `[Needs Tuning]` — Working reference implementation with documented caveats
//!   (see `docs/references/10-experimental-beauty-techniques.md`).

use crate::canvas::IndexedCanvas;
use crate::color::{Oklab, Rgba8};
use crate::noise::value_noise_2d;
use crate::palette::Palette;
use crate::quantize::RgbaImage;
use std::f32::consts::{PI, TAU};

#[inline]
fn oklab_lerp(a: Oklab, b: Oklab, t: f32) -> Oklab {
    Oklab {
        l: a.l + (b.l - a.l) * t,
        a: a.a + (b.a - a.a) * t,
        b: a.b + (b.b - a.b) * t,
    }
}

fn nearest_opaque_index(pal: &Palette, target: Oklab) -> u8 {
    let ti = pal.transparent_index;
    let mut best = 0u8;
    let mut best_d = f32::INFINITY;
    for i in 0..pal.len() {
        let idx = i as u8;
        if Some(idx) == ti {
            continue;
        }
        if let Some(c) = pal.get(idx) {
            if c.a == 0 {
                continue;
            }
            let d = target.dist_sq(c.to_oklab());
            if d < best_d {
                best_d = d;
                best = idx;
            }
        }
    }
    best
}

// ============================================================================
// [Ready] 1. Morphological Internal Auto-AA & Broken Sel-Out Outline
// ============================================================================

/// `[Ready]` Apply strictly **interior** morphological stair-step Anti-Aliasing.
///
/// Scans horizontal and vertical runs of length `>= 2` along interior color transitions,
/// picks an Oklab midpoint strictly within `canvas.palette()`, and never touches pixels
/// adjacent to `bg_index` (zero outer sprite halo). Returns the number of edited pixels.
pub fn apply_internal_auto_aa(canvas: &mut IndexedCanvas, bg_index: u8) -> usize {
    let w = canvas.width() as i32;
    let h = canvas.height() as i32;
    let pal = canvas.palette().clone();
    let snap = canvas.pixels().to_vec();
    let idx = |x: i32, y: i32| -> Option<u8> {
        if x < 0 || y < 0 || x >= w || y >= h {
            None
        } else {
            Some(snap[(y * w + x) as usize])
        }
    };

    let mut edits: Vec<(i32, i32, u8)> = Vec::new();
    let mut try_corner = |x: i32, y: i32, fg: u8, bg_c: u8| {
        if fg == bg_index || bg_c == bg_index || fg == bg_c {
            return;
        }
        for (dx, dy) in [(1, 0), (-1, 0), (0, 1), (0, -1)] {
            if idx(x + dx, y + dy).is_none_or(|v| v == bg_index) {
                return;
            }
        }
        let (Some(cf), Some(cb)) = (pal.get(fg), pal.get(bg_c)) else {
            return;
        };
        let ok_f = cf.to_oklab();
        let ok_b = cb.to_oklab();
        let dl = (ok_f.l - ok_b.l).abs();
        if !(0.14..=0.78).contains(&dl) {
            return;
        }
        let mid = oklab_lerp(ok_f, ok_b, 0.36);
        let cand = nearest_opaque_index(&pal, mid);
        if cand != fg && cand != bg_c && cand != bg_index {
            if let Some(cm) = pal.get(cand) {
                let ok_m = cm.to_oklab();
                let lo = ok_f.l.min(ok_b.l);
                let hi = ok_f.l.max(ok_b.l);
                if ok_m.l > lo + 0.02 && ok_m.l < hi - 0.02 && ok_m.dist_sq(mid) < 0.020 {
                    edits.push((x, y, cand));
                }
            }
        }
    };

    for y in 1..(h - 1) {
        let mut x = 1;
        while x < w - 1 {
            let cur = idx(x, y).unwrap();
            let above = idx(x, y - 1).unwrap();
            if cur == bg_index || above == bg_index || cur == above {
                x += 1;
                continue;
            }
            let x0 = x;
            while x < w - 1 && idx(x, y).unwrap() == cur && idx(x, y - 1).unwrap() == above {
                x += 1;
            }
            if x - x0 >= 2 {
                if idx(x0 - 1, y).unwrap() == above {
                    try_corner(x0, y, cur, above);
                }
                if idx(x, y).unwrap() == above {
                    try_corner(x - 1, y, cur, above);
                }
            }
        }
    }

    for x in 1..(w - 1) {
        let mut y = 1;
        while y < h - 1 {
            let cur = idx(x, y).unwrap();
            let left = idx(x - 1, y).unwrap();
            if cur == bg_index || left == bg_index || cur == left {
                y += 1;
                continue;
            }
            let y0 = y;
            while y < h - 1 && idx(x, y).unwrap() == cur && idx(x - 1, y).unwrap() == left {
                y += 1;
            }
            if y - y0 >= 2 {
                if idx(x, y0 - 1).unwrap() == left {
                    try_corner(x, y0, cur, left);
                }
                if idx(x, y).unwrap() == left {
                    try_corner(x, y - 1, cur, left);
                }
            }
        }
    }

    edits.sort_by_key(|&(x, y, _)| (y, x));
    edits.dedup_by_key(|(x, y, _)| (*x, *y));
    let count = edits.len();
    for (x, y, c) in edits {
        canvas.set_pixel(x, y, c);
    }
    count
}

/// `[Ready]` Parameters for directional Sel-Out with optional broken outline on lit crests.
#[derive(Debug, Clone, Copy)]
pub struct BrokenSelOutParams {
    pub bg_index: u8,
    /// Normalized 2D key-light direction in canvas space (e.g. `[-0.67, -0.74]`).
    pub light_dir_xy: [f32; 2],
    /// Outward-normal dot product above which the outline dissolves (breaks open).
    pub break_threshold: f32,
    /// Outward-normal dot product above which the outline takes a warm hue-shifted tone.
    pub lit_threshold: f32,
    /// Palette index used on shadow-facing edges (deep cool indigo/charcoal).
    pub shadow_index: u8,
}

/// `[Ready]` Apply a 4-connected directional Sel-Out outline with optional broken lit crests.
/// Returns the number of outline pixels written.
pub fn apply_broken_selout_outline(
    canvas: &mut IndexedCanvas,
    params: BrokenSelOutParams,
) -> usize {
    let w = canvas.width() as i32;
    let h = canvas.height() as i32;
    let pal = canvas.palette().clone();
    let snap = canvas.pixels().to_vec();
    let l_len = (params.light_dir_xy[0].hypot(params.light_dir_xy[1])).max(1e-5);
    let lx = params.light_dir_xy[0] / l_len;
    let ly = params.light_dir_xy[1] / l_len;
    let mut written = 0usize;

    for y in 0..h {
        for x in 0..w {
            if snap[(y * w + x) as usize] != params.bg_index {
                continue;
            }
            let mut touches = false;
            let mut ox = 0.0f32;
            let mut oy = 0.0f32;
            let mut sample_rgb = Rgba8::rgb(20, 20, 20);
            for (dx, dy) in [(1, 0), (-1, 0), (0, 1), (0, -1)] {
                let nx = x + dx;
                let ny = y + dy;
                if nx >= 0 && ny >= 0 && nx < w && ny < h {
                    let nb = snap[(ny * w + nx) as usize];
                    if nb != params.bg_index {
                        touches = true;
                        ox -= dx as f32;
                        oy -= dy as f32;
                        if let Some(c) = pal.get(nb) {
                            sample_rgb = c;
                        }
                    }
                }
            }
            if !touches {
                continue;
            }
            let o_len = ox.hypot(oy).max(1e-4);
            let dot = (ox / o_len) * lx + (oy / o_len) * ly;
            if dot > params.break_threshold {
                continue;
            }
            let out_idx = if dot > params.lit_threshold {
                let mut ok = sample_rgb.to_oklab();
                ok.l = (ok.l * 0.60).max(0.16);
                ok.a += 0.015;
                ok.b += 0.025;
                nearest_opaque_index(&pal, ok)
            } else {
                params.shadow_index
            };
            canvas.set_pixel(x, y, out_idx);
            written += 1;
        }
    }
    written
}

// ============================================================================
// [Ready] 2. Feature-Guarded Anisotropic Kuwahara Filter
// ============================================================================

/// `[Ready]` Edge-tangent-aligned 8-sector Anisotropic Kuwahara filter with dark-ink and
/// high-gradient feature guarding so eyes and thin linework survive smoothing.
pub fn anisotropic_kuwahara_guarded(src: &RgbaImage, radius: i32) -> RgbaImage {
    let w = src.width as usize;
    let h = src.height as usize;
    let mut out = RgbaImage::new(src.width, src.height, Rgba8::TRANSPARENT);
    let ok: Vec<Oklab> = src.pixels.iter().map(|c| c.to_oklab()).collect();

    let lum_at = |x: i32, y: i32| -> f32 {
        let cx = x.clamp(0, w as i32 - 1) as usize;
        let cy = y.clamp(0, h as i32 - 1) as usize;
        ok[cy * w + cx].l
    };

    let mut tens = vec![[0.0f32; 3]; w * h];
    for y in 0..h as i32 {
        for x in 0..w as i32 {
            let gx = (lum_at(x + 1, y - 1) + 2.0 * lum_at(x + 1, y) + lum_at(x + 1, y + 1))
                - (lum_at(x - 1, y - 1) + 2.0 * lum_at(x - 1, y) + lum_at(x - 1, y + 1));
            let gy = (lum_at(x - 1, y + 1) + 2.0 * lum_at(x, y + 1) + lum_at(x + 1, y + 1))
                - (lum_at(x - 1, y - 1) + 2.0 * lum_at(x, y - 1) + lum_at(x + 1, y - 1));
            tens[y as usize * w + x as usize] = [gx * gx, gy * gy, gx * gy];
        }
    }

    let r = radius.max(2);
    let sectors = 8usize;
    let inv_sec = sectors as f32 / TAU;

    for y in 0..h as i32 {
        for x in 0..w as i32 {
            let cur = src.get(x as u32, y as u32);
            if cur.a < 128 {
                continue;
            }
            let (mut jxx, mut jyy, mut jxy) = (0.0f32, 0.0f32, 0.0f32);
            for dy in -1..=1 {
                for dx in -1..=1 {
                    let cx = (x + dx).clamp(0, w as i32 - 1) as usize;
                    let cy = (y + dy).clamp(0, h as i32 - 1) as usize;
                    let t = tens[cy * w + cx];
                    jxx += t[0];
                    jyy += t[1];
                    jxy += t[2];
                }
            }
            let diff = jxx - jyy;
            let root = (diff * diff + 4.0 * jxy * jxy).sqrt();
            let l1 = 0.5 * (jxx + jyy + root);
            let l2 = 0.5 * (jxx + jyy - root);
            let aniso = if l1 + l2 > 1e-5 {
                ((l1 - l2) / (l1 + l2)).clamp(0.0, 1.0)
            } else {
                0.0
            };
            let theta = 0.5 * (2.0 * jxy).atan2(jxx - jyy) + PI * 0.5;
            let ct = theta.cos();
            let st = theta.sin();
            let sx_scale = 1.0 / (1.0 + aniso * 1.4);
            let sy_scale = 1.0 + aniso * 1.4;

            let mut m = [[0.0f32; 3]; 8];
            let mut s2 = [[0.0f32; 3]; 8];
            let mut wt = [0.0f32; 8];

            for dy in -r..=r {
                for dx in -r..=r {
                    let nx = x + dx;
                    let ny = y + dy;
                    if nx < 0 || ny < 0 || nx >= w as i32 || ny >= h as i32 {
                        continue;
                    }
                    if src.get(nx as u32, ny as u32).a < 128 {
                        continue;
                    }
                    let rx = (dx as f32 * ct + dy as f32 * st) * sx_scale;
                    let ry = (-dx as f32 * st + dy as f32 * ct) * sy_scale;
                    if rx * rx + ry * ry > (r * r) as f32 {
                        continue;
                    }
                    let sec = (ry.atan2(rx).rem_euclid(TAU) * inv_sec) as usize % sectors;
                    let c = ok[ny as usize * w + nx as usize];
                    m[sec][0] += c.l;
                    m[sec][1] += c.a;
                    m[sec][2] += c.b;
                    s2[sec][0] += c.l * c.l;
                    s2[sec][1] += c.a * c.a;
                    s2[sec][2] += c.b * c.b;
                    wt[sec] += 1.0;
                }
            }

            let (mut out_l, mut out_a, mut out_b, mut wsum) = (0.0f32, 0.0f32, 0.0f32, 0.0f32);
            for sec in 0..sectors {
                if wt[sec] < 1.0 {
                    continue;
                }
                let n = wt[sec];
                let ml = m[sec][0] / n;
                let ma = m[sec][1] / n;
                let mb = m[sec][2] / n;
                let var = ((s2[sec][0] / n - ml * ml)
                    + (s2[sec][1] / n - ma * ma)
                    + (s2[sec][2] / n - mb * mb))
                    .max(0.0);
                let wk = 1.0 / (1.0 + (var * 280.0).powi(4));
                out_l += ml * wk;
                out_a += ma * wk;
                out_b += mb * wk;
                wsum += wk;
            }
            if wsum > 0.0 {
                let cur_ok = ok[y as usize * w + x as usize];
                let grad = (lum_at(x + 1, y) - lum_at(x - 1, y))
                    .hypot(lum_at(x, y + 1) - lum_at(x, y - 1));
                let filtered = Oklab {
                    l: out_l / wsum,
                    a: out_a / wsum,
                    b: out_b / wsum,
                };
                let preserve = if cur_ok.l < 0.24 || grad > 0.34 {
                    0.85
                } else {
                    (grad * 1.4).clamp(0.0, 0.55)
                };
                out.set(x as u32, y as u32, oklab_lerp(filtered, cur_ok, preserve).to_rgba8());
            } else {
                out.set(x as u32, y as u32, cur);
            }
        }
    }
    out
}

// ============================================================================
// [Ready] 3. Dual-Grid Autotiling (Oskar Stålberg / Marching Squares)
// ============================================================================

/// `[Ready]` Evaluate the 4-bit Marching Squares signed distance for a 0.5-tile-shifted
/// dual-grid display pixel (covering all 15 configurations from 5 canonical rounded tiles).
/// Positive values lie inside solid land; negative values lie outside in water/void.
pub fn dual_grid_signed_field(
    grid: &[bool],
    gw: usize,
    gh: usize,
    tile_size: usize,
    px: i32,
    py: i32,
) -> f32 {
    let ts = tile_size.max(2) as i32;
    let half = ts as f32;
    let r = half * 0.5;
    let at = |x: i32, y: i32| -> u8 {
        if x < 0 || y < 0 || x >= gw as i32 || y >= gh as i32 {
            0
        } else {
            u8::from(grid[y as usize * gw + x as usize])
        }
    };

    let sx = px + ts / 2;
    let sy = py + ts / 2;
    let tx = sx.div_euclid(ts) - 1;
    let ty = sy.div_euclid(ts) - 1;
    let lx = sx.rem_euclid(ts) as f32 + 0.5;
    let ly = sy.rem_euclid(ts) as f32 + 0.5;

    let mask = at(tx, ty) | (at(tx + 1, ty) << 1) | (at(tx, ty + 1) << 2) | (at(tx + 1, ty + 1) << 3);
    let d_tl = lx.hypot(ly);
    let d_tr = (half - lx).hypot(ly);
    let d_bl = lx.hypot(half - ly);
    let d_br = (half - lx).hypot(half - ly);

    match mask {
        0 => -half,
        15 => half,
        1 => r - d_tl,
        2 => r - d_tr,
        4 => r - d_bl,
        8 => r - d_br,
        3 => r - ly,
        12 => ly - (half - r),
        5 => r - lx,
        10 => lx - (half - r),
        14 => d_tl - (half - r),
        13 => d_tr - (half - r),
        11 => d_bl - (half - r),
        7 => d_br - (half - r),
        9 => (r - d_tl).max(r - d_br),
        6 => (r - d_tr).max(r - d_bl),
        _ => -half,
    }
}

// ============================================================================
// [Ready] 4. PC-98 Interlocking Palette Pair & Directional Hatching Threshold
// ============================================================================

/// `[Ready]` Select the closest pair of opaque palette colors whose Oklab line segment
/// approximates `target` (for PC-98 / Yliluoma-style interlocking ramp dithering).
/// Returns `(index_a, index_b, mix_t)`.
pub fn pc98_best_palette_pair(pal: &Palette, target: Oklab) -> (u8, u8, f32) {
    let ti = pal.transparent_index;
    let mut entries: Vec<(u8, Oklab)> = Vec::with_capacity(pal.len());
    for i in 0..pal.len() {
        let idx = i as u8;
        if Some(idx) == ti {
            continue;
        }
        if let Some(c) = pal.get(idx) {
            if c.a > 0 {
                entries.push((idx, c.to_oklab()));
            }
        }
    }
    if entries.is_empty() {
        return (0, 0, 0.0);
    }

    let mut best_a = 0usize;
    let mut best_da = f32::INFINITY;
    for (i, &(_, ok)) in entries.iter().enumerate() {
        let d = target.dist_sq(ok);
        if d < best_da {
            best_da = d;
            best_a = i;
        }
    }
    let ca = entries[best_a].1;
    let mut best_b = best_a;
    let mut best_t = 0.0f32;
    let mut best_err = best_da;

    for (ib, &(_, cb)) in entries.iter().enumerate() {
        if ib == best_a {
            continue;
        }
        let dl = cb.l - ca.l;
        let da = cb.a - ca.a;
        let db = cb.b - ca.b;
        let len2 = dl * dl + da * da + db * db;
        if !(1e-5..=0.22).contains(&len2) {
            continue;
        }
        let t = ((target.l - ca.l) * dl + (target.a - ca.a) * da + (target.b - ca.b) * db) / len2;
        if !(0.05..=0.95).contains(&t) {
            continue;
        }
        let mix = Oklab {
            l: ca.l + dl * t,
            a: ca.a + da * t,
            b: ca.b + db * t,
        };
        let err = target.dist_sq(mix) + len2 * 0.035;
        if err < best_err {
            best_err = err;
            best_b = ib;
            best_t = t;
        }
    }
    (entries[best_a].0, entries[best_b].0, best_t)
}

/// `[Ready]` Directional hatching threshold in `[0.0, 1.0]` aligned to `tangent`.
/// Keeps clean un-dithered cores when callers clamp `t < 0.10` or `t > 0.90`.
pub fn hatch_threshold_etf(x: u32, y: u32, tangent: [f32; 2]) -> f32 {
    let tlen = tangent[0].hypot(tangent[1]).max(1e-5);
    let tx = tangent[0] / tlen;
    let ty = tangent[1] / tlen;
    let u = x as f32 * tx + y as f32 * ty;
    let v = -(x as f32) * ty + y as f32 * tx;
    ((v.rem_euclid(2.5) / 2.5) * 0.78 + (u.rem_euclid(5.0) / 5.0) * 0.22).clamp(0.10, 0.90)
}

// ============================================================================
// [Ready] 5. CRT / NTSC Optical Blending Inspection Preview (Preview-Only)
// ============================================================================

/// `[Ready]` Render a display-only RGB buffer simulating CRT scanlines, phosphor aperture
/// grille, and gentle NTSC horizontal chroma bleed from a strict 1× `IndexedCanvas`.
/// Never replace the strict 1× indexed PNG export with this preview.
pub fn render_crt_ntsc_preview_rgb(canvas: &IndexedCanvas, scale: usize) -> (u32, u32, Vec<u8>) {
    let sc = scale.max(2);
    let w1 = canvas.width() as usize;
    let h1 = canvas.height() as usize;
    let pal = canvas.palette();
    let mut lin = vec![[0.0f32; 3]; w1 * h1];
    for y in 0..h1 {
        for x in 0..w1 {
            let ci = canvas.get_pixel(x as i32, y as i32).unwrap_or(0);
            let c = pal.get(ci).unwrap_or(Rgba8::TRANSPARENT);
            lin[y * w1 + x] = [c.r as f32 / 255.0, c.g as f32 / 255.0, c.b as f32 / 255.0];
        }
    }

    let ow = w1 * sc;
    let oh = h1 * sc;
    let mut out = vec![0u8; ow * oh * 3];
    for y in 0..oh {
        let sy = y / sc;
        let sub_y = y % sc;
        let scanline = if sub_y == 0 {
            0.72
        } else if sub_y == sc - 1 {
            0.52
        } else {
            1.12
        };
        for x in 0..ow {
            let sx = x / sc;
            let sub_x = x % sc;
            let c = lin[sy * w1 + sx];
            let c_l = lin[sy * w1 + sx.saturating_sub(1)];
            let c_r = lin[sy * w1 + (sx + 1).min(w1 - 1)];
            let ble = [
                c[0] * 0.56 + (c_l[0] + c_r[0]) * 0.22,
                c[1] * 0.58 + (c_l[1] + c_r[1]) * 0.21,
                c[2] * 0.54 + (c_l[2] + c_r[2]) * 0.23,
            ];
            let grille = match sub_x % 3 {
                0 => [1.08, 0.92, 0.92],
                1 => [0.92, 1.08, 0.92],
                _ => [0.92, 0.92, 1.08],
            };
            let i = (y * ow + x) * 3;
            out[i] = ((ble[0] * scanline * grille[0]).clamp(0.0, 1.0) * 255.0) as u8;
            out[i + 1] = ((ble[1] * scanline * grille[1]).clamp(0.0, 1.0) * 255.0) as u8;
            out[i + 2] = ((ble[2] * scanline * grille[2]).clamp(0.0, 1.0) * 255.0) as u8;
        }
    }
    (ow as u32, oh as u32, out)
}

// ============================================================================
// [Needs Tuning] 6. 2D Radiance Cascades GI (JFA-SDF + 4-Cascade Merge)
// ============================================================================

/// `[Needs Tuning]` Build an exact Euclidean distance field (in pixels) via Jump Flooding (JFA).
pub fn build_sdf_jfa(solid: &[bool], w: usize, h: usize) -> Vec<f32> {
    let inf = i16::MAX / 2;
    let mut seeds = vec![(inf, inf); w * h];
    for y in 0..h {
        for x in 0..w {
            if solid[y * w + x] {
                seeds[y * w + x] = (x as i16, y as i16);
            }
        }
    }
    let mut step = w.max(h).next_power_of_two() / 2;
    while step >= 1 {
        let mut next = seeds.clone();
        let s = step as i32;
        for y in 0..h as i32 {
            for x in 0..w as i32 {
                let mut best = seeds[y as usize * w + x as usize];
                let mut best_d = if best.0 >= inf {
                    f32::INFINITY
                } else {
                    ((x - best.0 as i32).pow(2) + (y - best.1 as i32).pow(2)) as f32
                };
                for dy in [-s, 0, s] {
                    for dx in [-s, 0, s] {
                        if dx == 0 && dy == 0 {
                            continue;
                        }
                        let nx = x + dx;
                        let ny = y + dy;
                        if nx >= 0 && ny >= 0 && nx < w as i32 && ny < h as i32 {
                            let cand = seeds[ny as usize * w + nx as usize];
                            if cand.0 < inf {
                                let d = ((x - cand.0 as i32).pow(2) + (y - cand.1 as i32).pow(2))
                                    as f32;
                                if d < best_d {
                                    best_d = d;
                                    best = cand;
                                }
                            }
                        }
                    }
                }
                next[y as usize * w + x as usize] = best;
            }
        }
        seeds = next;
        step /= 2;
    }

    let mut sdf = vec![0.0f32; w * h];
    for y in 0..h as i32 {
        for x in 0..w as i32 {
            let i = y as usize * w + x as usize;
            let s = seeds[i];
            let d = if s.0 >= inf {
                99.0
            } else {
                (((x - s.0 as i32).pow(2) + (y - s.1 as i32).pow(2)) as f32).sqrt()
            };
            sdf[i] = if solid[i] { 0.0 } else { d };
        }
    }
    sdf
}

/// `[Needs Tuning]` Single-shot 4-cascade 2D Radiance Cascades global illumination.
///
/// Tuning caveats observed in `beauty_lab`:
/// - `dirs0 = 4` causes visible concentric cascade-interval ringing near small bright emitters.
/// - CPU cost scales quickly above ~160×120 (~424ms at 128×96 in release).
pub fn compute_radiance_cascades_2d(
    solid: &[bool],
    sdf: &[f32],
    emissive: &[[f32; 3]],
    w: usize,
    h: usize,
    c0_range: f32,
) -> Vec<[f32; 3]> {
    let march = |ox: f32, oy: f32, dx: f32, dy: f32, t0: f32, t1: f32| -> ([f32; 3], f32) {
        let mut t = t0;
        for _ in 0..16 {
            if t >= t1 {
                return ([0.0, 0.0, 0.0], 1.0);
            }
            let px = ox + dx * t;
            let py = oy + dy * t;
            if px < 0.0 || py < 0.0 || px >= w as f32 || py >= h as f32 {
                return ([0.0, 0.0, 0.0], 0.0);
            }
            let idx = (py as usize) * w + (px as usize);
            let em = emissive[idx];
            if em[0] > 0.01 || em[1] > 0.01 || em[2] > 0.01 {
                return (em, 0.0);
            }
            if solid[idx] {
                return ([0.0, 0.0, 0.0], 0.0);
            }
            t += sdf[idx].max(0.75);
        }
        ([0.0, 0.0, 0.0], 1.0)
    };

    let mut cascades: Vec<(usize, usize, usize, Vec<[f32; 4]>)> = Vec::with_capacity(4);
    for c in 0..4usize {
        let step = 1usize << c;
        let pw = (w + step - 1) / step;
        let ph = (h + step - 1) / step;
        let dirs = 4usize << (2 * c);
        let t0 = if c == 0 {
            0.0
        } else {
            c0_range * ((1usize << (2 * c)) - 1) as f32 / 3.0
        };
        let t1 = c0_range * ((1usize << (2 * (c + 1))) - 1) as f32 / 3.0;
        let mut data = vec![[0.0f32; 4]; pw * ph * dirs];
        for py in 0..ph {
            for px in 0..pw {
                let ox = (px * step) as f32 + step as f32 * 0.5;
                let oy = (py * step) as f32 + step as f32 * 0.5;
                let base = (py * pw + px) * dirs;
                for d in 0..dirs {
                    let ang = (d as f32 + 0.5) * TAU / dirs as f32;
                    let (rad, trans) = march(ox, oy, ang.cos(), ang.sin(), t0, t1);
                    data[base + d] = [rad[0], rad[1], rad[2], trans];
                }
            }
        }
        cascades.push((pw, ph, dirs, data));
    }

    for c in (0..3usize).rev() {
        let (pw, ph, dirs, mut merged) = {
            let (pw, ph, dirs, ref d) = cascades[c];
            (pw, ph, dirs, d.clone())
        };
        let (fpw, fph, fdirs, ref far) = cascades[c + 1];
        for py in 0..ph {
            for px in 0..pw {
                let fx = (px as f32 + 0.5) * 0.5 - 0.5;
                let fy = (py as f32 + 0.5) * 0.5 - 0.5;
                let x0 = (fx.floor() as isize).clamp(0, fpw as isize - 1) as usize;
                let y0 = (fy.floor() as isize).clamp(0, fph as isize - 1) as usize;
                let x1 = (x0 + 1).min(fpw - 1);
                let y1 = (y0 + 1).min(fph - 1);
                let wx = (fx - fx.floor()).clamp(0.0, 1.0);
                let wy = (fy - fy.floor()).clamp(0.0, 1.0);
                let base = (py * pw + px) * dirs;
                let b00 = (y0 * fpw + x0) * fdirs;
                let b10 = (y0 * fpw + x1) * fdirs;
                let b01 = (y1 * fpw + x0) * fdirs;
                let b11 = (y1 * fpw + x1) * fdirs;
                for d in 0..dirs {
                    let n = merged[base + d];
                    if n[3] > 0.001 {
                        let mut fr = [0.0f32; 4];
                        let sub = d * 4;
                        for s in 0..4 {
                            let fd = sub + s;
                            for k in 0..4 {
                                let top = far[b00 + fd][k] * (1.0 - wx) + far[b10 + fd][k] * wx;
                                let bot = far[b01 + fd][k] * (1.0 - wx) + far[b11 + fd][k] * wx;
                                fr[k] += (top * (1.0 - wy) + bot * wy) * 0.25;
                            }
                        }
                        merged[base + d] = [
                            n[0] + n[3] * fr[0],
                            n[1] + n[3] * fr[1],
                            n[2] + n[3] * fr[2],
                            n[3] * fr[3],
                        ];
                    }
                }
            }
        }
        cascades[c].3 = merged;
    }

    let (_, _, dirs0, ref c0) = cascades[0];
    let mut irr = vec![[0.0f32; 3]; w * h];
    for y in 0..h {
        for x in 0..w {
            let base = (y * w + x) * dirs0;
            let mut sum = [0.0f32; 3];
            for d in 0..dirs0 {
                sum[0] += c0[base + d][0];
                sum[1] += c0[base + d][1];
                sum[2] += c0[base + d][2];
            }
            irr[y * w + x] = [
                sum[0] / dirs0 as f32,
                sum[1] / dirs0 as f32,
                sum[2] / dirs0 as f32,
            ];
        }
    }
    irr
}

/// `[Needs Tuning]` Smooth dual-wave ridge caustics intensity in `[0.0, 1.0]` for shallow pools.
pub fn sample_water_caustic(x: u32, y: u32, phase: f32) -> f32 {
    let u = x as f32 * 0.11 + phase;
    let v = y as f32 * 0.28;
    let wave_a = (u * 1.8 + (v * 0.9 + phase * TAU).sin() * 1.4).sin().abs();
    let wave_b = (u * 1.1 - v * 1.3 + (phase * TAU).cos() * 0.8).sin().abs();
    let ridge = 1.0 - wave_a.min(wave_b);
    if ridge > 0.82 {
        ((ridge - 0.82) / 0.18).clamp(0.0, 1.0)
    } else {
        0.0
    }
}

// ============================================================================
// [Needs Tuning] 7. Chroma-Guarded Terminator Saturation Bump, SSS & Bounce
// ============================================================================

/// `[Needs Tuning]` Shade `base_rgb` in Oklab with hue shifting, chroma-guarded Shadow
/// Terminator saturation bump, subsurface scattering (`sss_strength`), and ground bounce.
///
/// Includes the neutral-chroma guard (`base_chroma > 0.045`) discovered in `beauty_lab` V2
/// so neutral gray stone and steel do not shift pink during highlight/terminator boosts.
pub fn shade_terminator_sss_bounce(
    base_rgb: Rgba8,
    ndotl: f32,
    terminator_bump: bool,
    sss_strength: f32,
    back_light: f32,
    bounce_strength: f32,
    bounce_rgb: Rgba8,
) -> Oklab {
    let base_ok = base_rgb.to_oklab();
    let base_chroma = base_ok.a.hypot(base_ok.b);
    let (mut l, mut ca, mut cb) = (base_ok.l, base_ok.a, base_ok.b);
    let shade = ndotl.clamp(-1.0, 1.0);
    if shade >= 0.0 {
        l += shade * 0.24;
        // Only warm-shift materials that already carry chromatic hue (protects gray stone).
        if base_chroma > 0.045 {
            ca += shade * 0.015;
            cb += shade * 0.032;
        }
    } else {
        let s = -shade;
        l -= s * 0.30;
        ca += s * 0.010;
        cb -= s * 0.045;
    }

    if terminator_bump && base_chroma > 0.045 {
        let band = (1.0 - ((ndotl - 0.14).abs() / 0.20)).clamp(0.0, 1.0);
        if band > 0.0 {
            let boost = 1.0 + 0.42 * band * band;
            ca *= boost;
            cb *= boost;
            ca += 0.012 * band;
            cb += 0.010 * band;
        }
    }

    if sss_strength > 0.0 {
        let sss = sss_strength * back_light.clamp(0.0, 1.0);
        l += sss * 0.16;
        ca += sss * 0.045;
        cb += sss * 0.095;
    }

    if bounce_strength > 0.0 {
        let bo = bounce_rgb.to_oklab();
        let w = bounce_strength.clamp(0.0, 0.75);
        l += (bo.l - l) * w * 0.55;
        ca += (bo.a - ca) * w;
        cb += (bo.b - cb) * w;
    }

    Oklab {
        l: l.clamp(0.03, 0.99),
        a: ca,
        b: cb,
    }
}

// ============================================================================
// [Needs Tuning] 8. SLIC Pixelated Image Abstraction & Masked Orphan Cleanup
// ============================================================================

/// `[Needs Tuning]` Gerstner et al. (2012) inspired SLIC superpixel abstraction mapped
/// directly onto `(dst_w, dst_h)`. Picks true source pixels closest to each superpixel
/// centroid and preserves dark ink outlines. Pair with [`remove_orphans_masked`].
pub fn slic_pixelate_abstraction(
    src: &RgbaImage,
    dst_w: u32,
    dst_h: u32,
    compact: f32,
    iters: usize,
) -> RgbaImage {
    let sw = src.width as usize;
    let sh = src.height as usize;
    let gw = dst_w as usize;
    let gh = dst_h as usize;
    let step_x = sw as f32 / gw as f32;
    let step_y = sh as f32 / gh as f32;
    let cell_s = step_x.max(step_y);
    let ok: Vec<Oklab> = src.pixels.iter().map(|c| c.to_oklab()).collect();

    let mut cx = vec![0.0f32; gw * gh];
    let mut cy = vec![0.0f32; gw * gh];
    let mut cl = vec![0.0f32; gw * gh];
    let mut ca = vec![0.0f32; gw * gh];
    let mut cb = vec![0.0f32; gw * gh];
    let mut active = vec![false; gw * gh];

    for gy in 0..gh {
        for gx in 0..gw {
            let x0 = (gx as f32 * step_x).floor() as usize;
            let x1 = (((gx + 1) as f32) * step_x).ceil().min(sw as f32) as usize;
            let y0 = (gy as f32 * step_y).floor() as usize;
            let y1 = (((gy + 1) as f32) * step_y).ceil().min(sh as f32) as usize;
            let (mut sl, mut sa, mut sb, mut sx, mut sy, mut cnt, mut tot) =
                (0.0f32, 0.0f32, 0.0f32, 0.0f32, 0.0f32, 0usize, 0usize);
            for y in y0..y1 {
                for x in x0..x1 {
                    tot += 1;
                    let i = y * sw + x;
                    if src.pixels[i].a >= 128 {
                        sl += ok[i].l;
                        sa += ok[i].a;
                        sb += ok[i].b;
                        sx += x as f32 + 0.5;
                        sy += y as f32 + 0.5;
                        cnt += 1;
                    }
                }
            }
            let k = gy * gw + gx;
            if cnt > 0 && cnt * 2 >= tot {
                active[k] = true;
                let inv = 1.0 / cnt as f32;
                cx[k] = sx * inv;
                cy[k] = sy * inv;
                cl[k] = sl * inv;
                ca[k] = sa * inv;
                cb[k] = sb * inv;
            } else {
                cx[k] = (gx as f32 + 0.5) * step_x;
                cy[k] = (gy as f32 + 0.5) * step_y;
            }
        }
    }

    let mut label = vec![u32::MAX; sw * sh];
    let sp_weight = (compact / cell_s).powi(2);

    for _ in 0..iters {
        for y in 0..sh {
            let gy0 = (y as f32 / step_y).floor() as i32;
            for x in 0..sw {
                let i = y * sw + x;
                if src.pixels[i].a < 128 {
                    continue;
                }
                let p = ok[i];
                let mut best_k = u32::MAX;
                let mut best_d = f32::INFINITY;
                let gx0 = (x as f32 / step_x).floor() as i32;
                for dy in -1..=1 {
                    let ny = gy0 + dy;
                    if ny < 0 || ny >= gh as i32 {
                        continue;
                    }
                    for dx in -1..=1 {
                        let nx = gx0 + dx;
                        if nx < 0 || nx >= gw as i32 {
                            continue;
                        }
                        let k = ny as usize * gw + nx as usize;
                        if !active[k] {
                            continue;
                        }
                        let dc2 = (p.l - cl[k]).powi(2)
                            + (p.a - ca[k]).powi(2)
                            + (p.b - cb[k]).powi(2);
                        let ds2 = (x as f32 + 0.5 - cx[k]).powi(2)
                            + (y as f32 + 0.5 - cy[k]).powi(2);
                        let d = dc2 + ds2 * sp_weight;
                        if d < best_d {
                            best_d = d;
                            best_k = k as u32;
                        }
                    }
                }
                label[i] = best_k;
            }
        }

        let mut sx = vec![0.0f32; gw * gh];
        let mut sy = vec![0.0f32; gw * gh];
        let mut sl = vec![0.0f32; gw * gh];
        let mut sa = vec![0.0f32; gw * gh];
        let mut sb = vec![0.0f32; gw * gh];
        let mut cnt = vec![0.0f32; gw * gh];
        for y in 0..sh {
            for x in 0..sw {
                let i = y * sw + x;
                let k = label[i];
                if k == u32::MAX {
                    continue;
                }
                let ku = k as usize;
                sx[ku] += x as f32 + 0.5;
                sy[ku] += y as f32 + 0.5;
                sl[ku] += ok[i].l;
                sa[ku] += ok[i].a;
                sb[ku] += ok[i].b;
                cnt[ku] += 1.0;
            }
        }
        for gy in 0..gh {
            for gx in 0..gw {
                let k = gy * gw + gx;
                if active[k] && cnt[k] > 0.0 {
                    let inv = 1.0 / cnt[k];
                    cx[k] = sx[k] * inv * 0.72 + (gx as f32 + 0.5) * step_x * 0.28;
                    cy[k] = sy[k] * inv * 0.72 + (gy as f32 + 0.5) * step_y * 0.28;
                    cl[k] = sl[k] * inv;
                    ca[k] = sa[k] * inv;
                    cb[k] = sb[k] * inv;
                }
            }
        }
    }

    let mut out = RgbaImage::new(dst_w, dst_h, Rgba8::TRANSPARENT);
    let mut buckets: Vec<Vec<usize>> = vec![Vec::new(); gw * gh];
    for (i, &k) in label.iter().enumerate() {
        if k != u32::MAX {
            buckets[k as usize].push(i);
        }
    }
    for gy in 0..gh {
        for gx in 0..gw {
            let k = gy * gw + gx;
            if !active[k] || buckets[k].is_empty() {
                continue;
            }
            let b = &buckets[k];
            let mean = Oklab {
                l: cl[k],
                a: ca[k],
                b: cb[k],
            };
            let mut dark_cnt = 0usize;
            let mut darkest = src.pixels[b[0]];
            let mut min_l = f32::INFINITY;
            for &pi in b {
                let p = ok[pi];
                if p.l < min_l {
                    min_l = p.l;
                    darkest = src.pixels[pi];
                }
                if p.l < 0.20 {
                    dark_cnt += 1;
                }
            }
            if dark_cnt * 10 >= b.len() * 4 && mean.l > 0.27 {
                out.set(gx as u32, gy as u32, darkest);
            } else {
                let mut best_c = src.pixels[b[0]];
                let mut best_d = f32::INFINITY;
                for &pi in b {
                    let d = ok[pi].dist_sq(mean);
                    if d < best_d {
                        best_d = d;
                        best_c = src.pixels[pi];
                    }
                }
                out.set(gx as u32, gy as u32, Rgba8::rgb(best_c.r, best_c.g, best_c.b));
            }
        }
    }
    out
}

/// `[Needs Tuning]` Remove 4-connected orphan pixels while protecting both palette indices
/// (`protect_indices`) and spatial regions (`protect_mask`, e.g. eyes/facial landmarks).
pub fn remove_orphans_masked(
    canvas: &mut IndexedCanvas,
    protect_indices: &[u8],
    protect_mask: &[bool],
) -> usize {
    let w = canvas.width() as i32;
    let h = canvas.height() as i32;
    let total = (w * h) as usize;
    let use_mask = protect_mask.len() == total;
    let snap = canvas.pixels().to_vec();
    let mut removed = 0usize;

    for y in 0..h {
        for x in 0..w {
            let lin = (y * w + x) as usize;
            if use_mask && protect_mask[lin] {
                continue;
            }
            let cur = snap[lin];
            if protect_indices.contains(&cur) {
                continue;
            }
            let mut nbs = [0u8; 4];
            let mut cnt = 0usize;
            let mut same = false;
            for (dx, dy) in [(1, 0), (-1, 0), (0, 1), (0, -1)] {
                let nx = x + dx;
                let ny = y + dy;
                if nx >= 0 && ny >= 0 && nx < w && ny < h {
                    let nb = snap[(ny * w + nx) as usize];
                    if nb == cur {
                        same = true;
                        break;
                    }
                    nbs[cnt] = nb;
                    cnt += 1;
                }
            }
            if !same && cnt > 0 {
                let mut best = nbs[0];
                let mut best_freq = 0usize;
                for &cand in &nbs[..cnt] {
                    let freq = nbs[..cnt].iter().filter(|&&v| v == cand).count();
                    if freq > best_freq {
                        best_freq = freq;
                        best = cand;
                    }
                }
                canvas.set_pixel(x, y, best);
                removed += 1;
            }
        }
    }
    removed
}

// ============================================================================
// [Needs Tuning] 9. Object/Texel-Space Stable Bayer4x4 Helper
// ============================================================================

/// `[Needs Tuning]` Centered Bayer 4×4 threshold in `[-0.5, +0.5)` evaluated in
/// object/texel coordinates `(u, v)` rather than screen coordinates `(x, y)` to
/// prevent screen-door dither swimming during camera pans or 3D rotation.
#[inline]
pub fn object_space_bayer4(u: i32, v: i32) -> f32 {
    const M: [u8; 16] = [0, 8, 2, 10, 12, 4, 14, 6, 3, 11, 1, 9, 15, 7, 13, 5];
    let bx = u.rem_euclid(4) as usize;
    let by = v.rem_euclid(4) as usize;
    (M[by * 4 + bx] as f32 + 0.5) / 16.0 - 0.5
}

/// Optional seamless cellular ridge sample used in exploratory texture tests.
pub fn sample_soft_noise_ridge(x: u32, y: u32, seed: u32) -> f32 {
    let n = (value_noise_2d(x as f32 * 0.14, y as f32 * 0.24, seed) - 0.5).abs();
    (1.0 - n * 6.0).clamp(0.0, 1.0)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn internal_auto_aa_never_touches_exterior_and_locks_palette() {
        let mut colors = Palette::endesga64().colors().to_vec();
        colors[0] = Rgba8::TRANSPARENT;
        let pal = Palette::new("e64_test", colors, 64, Some(0)).unwrap();
        let mut c = IndexedCanvas::new(12, 12, pal, 0).unwrap();
        // Interior diagonal step between dark steel (12) and bright white (8)
        for y in 2..10 {
            for x in 2..10 {
                c.set_pixel(x, y, if y * 2 + x > 18 { 12 } else { 8 });
            }
        }
        let edits = apply_internal_auto_aa(&mut c, 0);
        assert!(edits > 0);
        assert_eq!(c.get_pixel(0, 0), Some(0));
        assert_eq!(c.get_pixel(1, 5), Some(0));
        assert!(c.validate_palette_lock().is_ok());
    }

    #[test]
    fn broken_selout_omits_lit_crest_and_outlines_shadow_side() {
        let mut colors = Palette::endesga64().colors().to_vec();
        colors[0] = Rgba8::TRANSPARENT;
        let pal = Palette::new("e64_test", colors, 64, Some(0)).unwrap();
        let mut c = IndexedCanvas::new(10, 10, pal, 0).unwrap();
        for y in 3..7 {
            for x in 3..7 {
                c.set_pixel(x, y, 22);
            }
        }
        let written = apply_broken_selout_outline(
            &mut c,
            BrokenSelOutParams {
                bg_index: 0,
                light_dir_xy: [-0.7, -0.7],
                break_threshold: 0.6,
                lit_threshold: 0.25,
                shadow_index: 14,
            },
        );
        assert!(written > 0);
        assert_eq!(c.get_pixel(7, 5), Some(14)); // shadow side gets deep indigo
        assert_eq!(c.get_pixel(5, 7), Some(14));
        assert!(c.validate_palette_lock().is_ok());
    }

    #[test]
    fn dual_grid_produces_rounded_corners() {
        let grid = [false, false, false, false, true, false, false, false, false];
        let inside_center = dual_grid_signed_field(&grid, 3, 3, 16, 24, 24);
        assert!(inside_center > 0.0);
        let far_outside = dual_grid_signed_field(&grid, 3, 3, 16, 2, 2);
        assert!(far_outside < 0.0);
    }

    #[test]
    fn neutral_stone_does_not_shift_pink_in_terminator_shader() {
        let stone = Rgba8::rgb(138, 144, 152);
        let shaded = shade_terminator_sss_bounce(
            stone,
            0.15,
            true,
            0.0,
            0.0,
            0.0,
            Rgba8::rgb(0, 0, 0),
        );
        // Existing chroma stays neutral instead of shifting toward pink (+a).
        assert!(shaded.a.abs() < 0.02, "unexpected hue shift a={}", shaded.a);
    }

    #[test]
    fn masked_orphan_removal_preserves_eye_landmark() {
        let pal = Palette::endesga64();
        let mut c = IndexedCanvas::new(5, 5, pal, 22).unwrap();
        c.set_pixel(2, 2, 1); // 1px eye pixel
        c.set_pixel(4, 4, 30); // stray orphan corner
        let mut mask = vec![false; 25];
        mask[2 * 5 + 2] = true; // protect eye spatially
        let removed = remove_orphans_masked(&mut c, &[], &mask);
        assert_eq!(c.get_pixel(2, 2), Some(1));
        assert_eq!(c.get_pixel(4, 4), Some(22));
        assert_eq!(removed, 1);
    }

    #[test]
    fn jfa_sdf_and_radiance_cascades_propagate_emissive_light() {
        let w = 16;
        let h = 16;
        let mut solid = vec![false; w * h];
        solid[8 * w + 8] = true;
        let sdf = build_sdf_jfa(&solid, w, h);
        assert_eq!(sdf[8 * w + 8], 0.0);
        assert!((sdf[8 * w + 11] - 3.0).abs() < 1e-3);

        let mut em = vec![[0.0f32; 3]; w * h];
        em[4 * w + 4] = [3.0, 1.5, 0.2];
        let irr = compute_radiance_cascades_2d(&vec![false; w * h], &sdf, &em, w, h, 3.0);
        assert!(irr[4 * w + 6][0] > irr[4 * w + 6][2]);
        assert!(irr[4 * w + 6][0] > 0.0);
    }

    #[test]
    fn crt_preview_returns_expected_dimensions() {
        let pal = Palette::db16();
        let c = IndexedCanvas::new(8, 6, pal, 2).unwrap();
        let (ow, oh, rgb) = render_crt_ntsc_preview_rgb(&c, 4);
        assert_eq!((ow, oh), (32, 24));
        assert_eq!(rgb.len(), 32 * 24 * 3);
    }
}
