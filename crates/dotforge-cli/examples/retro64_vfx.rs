use dotforge_core::{
    anim::{save_frames_gif, save_sprite_sheet_png, ColorCycle, CycleMode},
    color::Rgba8,
    export::{save_indexed_png, save_upscaled_png},
    raster::{draw_circle, draw_line, fill_circle, fill_polygon, fill_rect},
    validate::{validate_canvas, validate_gif_file, validate_png_file},
    IndexedCanvas, Palette,
};
use serde_json::json;
use std::f32::consts::{PI, TAU};
use std::fs;
use std::path::Path;

const OUT_DIR: &str = "output/retro64_vfx";
const MAX_COLORS: usize = 64;
const B64_ALPH: &[u8; 64] = b"0123456789ABCDEFGHIJKLMNOPQRSTUVWXYZabcdefghijklmnopqrstuvwxyz-_";

// ===========================================================================
// Core Deterministic Math, Noise, SDF, Raster & 64-Color Indexed LUT Engine
// ===========================================================================

#[inline]
fn hash_u32(mut x: u32) -> u32 {
    x ^= x >> 16;
    x = x.wrapping_mul(0x7feb_352d);
    x ^= x >> 15;
    x = x.wrapping_mul(0x846c_a68b);
    x ^= x >> 16;
    x
}

#[inline]
fn hash2(x: i32, y: i32, seed: u32) -> f32 {
    let h = hash_u32(
        (x as u32)
            .wrapping_mul(374_761_393)
            .wrapping_add((y as u32).wrapping_mul(668_265_263))
            .wrapping_add(seed.wrapping_mul(2_246_822_519)),
    );
    (h & 0x00ff_ffff) as f32 / 16_777_215.0
}

#[inline]
fn smooth_noise(x: f32, y: f32, seed: u32) -> f32 {
    let ix = x.floor() as i32;
    let iy = y.floor() as i32;
    let fx = x - ix as f32;
    let fy = y - iy as f32;
    let ux = fx * fx * (3.0 - 2.0 * fx);
    let uy = fy * fy * (3.0 - 2.0 * fy);
    let a = hash2(ix, iy, seed);
    let b = hash2(ix + 1, iy, seed);
    let c = hash2(ix, iy + 1, seed);
    let d = hash2(ix + 1, iy + 1, seed);
    let top = a + (b - a) * ux;
    let bot = c + (d - c) * ux;
    top + (bot - top) * uy
}

#[inline]
fn fbm2(x: f32, y: f32, seed: u32) -> f32 {
    smooth_noise(x, y, seed) * 0.60
        + smooth_noise(x * 2.03 + 7.1, y * 2.01 - 3.7, seed + 17) * 0.27
        + smooth_noise(x * 4.11 - 2.3, y * 4.07 + 5.9, seed + 41) * 0.13
}

#[inline]
fn bayer4(x: i32, y: i32) -> f32 {
    const M: [u8; 16] = [0, 8, 2, 10, 12, 4, 14, 6, 3, 11, 1, 9, 15, 7, 13, 5];
    let ix = x.rem_euclid(4) as usize;
    let iy = y.rem_euclid(4) as usize;
    M[iy * 4 + ix] as f32 / 16.0
}

#[inline]
fn smin(a: f32, b: f32, k: f32) -> f32 {
    if k <= 1e-4 {
        return a.min(b);
    }
    let h = ((k - (a - b).abs()).max(0.0)) / k;
    a.min(b) - h * h * k * 0.25
}

#[inline]
fn lerp(a: f32, b: f32, t: f32) -> f32 {
    a + (b - a) * t
}

#[inline]
fn clamp01(v: f32) -> f32 {
    v.clamp(0.0, 1.0)
}

#[inline]
fn srgb_to_lin(c: u8) -> f32 {
    let v = c as f32 / 255.0;
    if v <= 0.04045 {
        v / 12.92
    } else {
        ((v + 0.055) / 1.055).powf(2.4)
    }
}

#[inline]
fn lin_to_srgb(v: f32) -> u8 {
    let c = v.clamp(0.0, 1.0);
    let s = if c <= 0.0031308 {
        c * 12.92
    } else {
        1.055 * c.powf(1.0 / 2.4) - 0.055
    };
    (s * 255.0).round().clamp(0.0, 255.0) as u8
}

/// Build a 64x64 additive blending lookup table strictly within `pal`.
/// `lut[bg * 64 + fx]` returns the Oklab-nearest opaque index for `bg + fx * strength`.
fn build_lut_add(pal: &Palette, strength: f32) -> Vec<u8> {
    let n = pal.len();
    let mut lut = vec![0u8; 64 * 64];
    for bg in 0..n {
        let cb = pal.colors()[bg];
        let br = srgb_to_lin(cb.r);
        let bg_g = srgb_to_lin(cb.g);
        let bb = srgb_to_lin(cb.b);
        for fx in 0..n {
            if fx == 0 {
                lut[bg * 64 + fx] = bg as u8;
                continue;
            }
            let cf = pal.colors()[fx];
            let target = Rgba8::rgb(
                lin_to_srgb(br + srgb_to_lin(cf.r) * strength),
                lin_to_srgb(bg_g + srgb_to_lin(cf.g) * strength),
                lin_to_srgb(bb + srgb_to_lin(cf.b) * strength),
            );
            lut[bg * 64 + fx] = pal.nearest_opaque(target);
        }
    }
    lut
}

/// Build a 64x64 screen/tint lookup table strictly within `pal`.
/// `lut[bg * 64 + fx]` returns the Oklab-nearest opaque index for `lerp(bg, fx, alpha)`.
fn build_lut_tint(pal: &Palette, alpha: f32) -> Vec<u8> {
    let n = pal.len();
    let mut lut = vec![0u8; 64 * 64];
    for bg in 0..n {
        let cb = pal.colors()[bg];
        let br = srgb_to_lin(cb.r);
        let bg_g = srgb_to_lin(cb.g);
        let bb = srgb_to_lin(cb.b);
        for fx in 0..n {
            if fx == 0 {
                lut[bg * 64 + fx] = bg as u8;
                continue;
            }
            let cf = pal.colors()[fx];
            let target = Rgba8::rgb(
                lin_to_srgb(lerp(br, srgb_to_lin(cf.r), alpha)),
                lin_to_srgb(lerp(bg_g, srgb_to_lin(cf.g), alpha)),
                lin_to_srgb(lerp(bb, srgb_to_lin(cf.b), alpha)),
            );
            lut[bg * 64 + fx] = pal.nearest_opaque(target);
        }
    }
    lut
}

fn composite_opaque(dst: &mut IndexedCanvas, src: &IndexedCanvas, transparent: u8) {
    let dp = dst.pixels_mut();
    let sp = src.pixels();
    for (d, &s) in dp.iter_mut().zip(sp.iter()) {
        if s != transparent {
            *d = s;
        }
    }
}

fn composite_lut(dst: &mut IndexedCanvas, fx: &IndexedCanvas, lut: &[u8], transparent: u8) {
    let dp = dst.pixels_mut();
    let fp = fx.pixels();
    for (d, &f) in dp.iter_mut().zip(fp.iter()) {
        if f != transparent {
            *d = lut[(*d as usize) * 64 + (f as usize)];
        }
    }
}

fn make_pal64(name: &str, hexes: &[&str; 64], transparent: Option<u8>) -> Result<Palette, String> {
    Palette::from_hex(name, hexes, MAX_COLORS, transparent)
}

fn palette_hex_list(pal: &Palette) -> Vec<String> {
    pal.colors()
        .iter()
        .map(|c| {
            if c.a == 0 {
                "transparent".to_string()
            } else {
                format!("#{:02x}{:02x}{:02x}", c.r, c.g, c.b)
            }
        })
        .collect()
}

/// Encode indexed pixels (`0..=63`) with compact 64-symbol RLE: `<sym>` or `<sym><count>`.
fn encode_rle64(pixels: &[u8]) -> String {
    let mut out = String::with_capacity(pixels.len() / 2);
    let mut i = 0;
    while i < pixels.len() {
        let v = pixels[i].min(63);
        let mut run = 1usize;
        while i + run < pixels.len() && pixels[i + run].min(63) == v {
            run += 1;
        }
        if !out.is_empty() {
            out.push(',');
        }
        out.push(B64_ALPH[v as usize] as char);
        if run > 1 {
            out.push_str(&run.to_string());
        }
        i += run;
    }
    out
}

/// Encode a raw 4096-byte LUT (`0..=63`) into a 4096-char 64-symbol string.
fn encode_lut64(lut: &[u8]) -> String {
    let mut s = String::with_capacity(lut.len());
    for &v in lut {
        s.push(B64_ALPH[(v.min(63)) as usize] as char);
    }
    s
}

fn expand_by_holds(frames: &[IndexedCanvas], holds: &[usize]) -> Vec<IndexedCanvas> {
    let mut out = Vec::new();
    for (f, &h) in frames.iter().zip(holds.iter()) {
        for _ in 0..h.max(1) {
            out.push(f.clone());
        }
    }
    out
}

fn active_px_union(a: &IndexedCanvas, b: &IndexedCanvas, transparent: u8) -> usize {
    a.pixels()
        .iter()
        .zip(b.pixels().iter())
        .filter(|(&x, &y)| x != transparent || y != transparent)
        .count()
}

/// Fused multi-lobe billowing smoke plume via `smin` metaball SDF + global top-left lighting
/// + under-lit bounce reflection + internal fold crease + asymmetric fbm/Bayer erosion.
/// Eliminates isolated "round ball / meatball" shading completely.
#[allow(clippy::too_many_arguments)]
fn render_smin_smoke_plume(
    canvas: &mut IndexedCanvas,
    lobes: &[(f32, f32, f32)],
    k_smooth: f32,
    ramp: &[u8; 6], // [bright_crest, lit, mid_lit, mid, shadow, deep_crevice]
    bounce_hi: Option<u8>,
    bounce_lo: Option<u8>,
    bounce_y_limit: f32,
    erosion: f32,
    seed: u32,
    anim_t: f32,
) {
    if lobes.is_empty() {
        return;
    }
    let w = canvas.width() as i32;
    let h = canvas.height() as i32;
    let mut min_x = f32::INFINITY;
    let mut max_x = f32::NEG_INFINITY;
    let mut min_y = f32::INFINITY;
    let mut max_y = f32::NEG_INFINITY;
    for &(lx, ly, lr) in lobes {
        min_x = min_x.min(lx - lr - 6.0);
        max_x = max_x.max(lx + lr + 6.0);
        min_y = min_y.min(ly - lr - 6.0);
        max_y = max_y.max(ly + lr + 6.0);
    }
    let gcx = (min_x + max_x) * 0.5;
    let gcy = (min_y + max_y) * 0.5;
    let gr = ((max_x - min_x).max(max_y - min_y) * 0.5).max(8.0);

    let x0 = (min_x.floor() as i32).max(0);
    let x1 = (max_x.ceil() as i32).min(w - 1);
    let y0 = (min_y.floor() as i32).max(0);
    let y1 = (max_y.ceil() as i32).min(h - 1);

    for y in y0..=y1 {
        for x in x0..=x1 {
            let px = x as f32 + 0.5;
            let py = y as f32 + 0.5;
            let n_lo = fbm2(px * 0.085 + anim_t * 0.25, py * 0.085 - anim_t * 0.18, seed);
            let n_hi = fbm2(px * 0.19 - anim_t * 0.3, py * 0.19 + 5.7, seed + 37);

            // Track combined SDF + nearest 2 lobes to detect overlapping crease folds!
            let mut d = f32::INFINITY;
            let mut best1 = f32::INFINITY;
            let mut best2 = f32::INFINITY;
            for &(lx, ly, lr) in lobes {
                let dx = px - lx;
                let dy = py - ly;
                let dl = (dx * dx + dy * dy).sqrt() - lr;
                d = smin(d, dl, k_smooth);
                if dl < best1 {
                    best2 = best1;
                    best1 = dl;
                } else if dl < best2 {
                    best2 = dl;
                }
            }
            let warp_d = d + (n_lo - 0.5) * 6.4 + (n_hi - 0.5) * 2.4;
            if warp_d > 0.0 {
                continue;
            }

            // Asymmetric ribbon erosion: tear outer drifting wisps irregularly!
            if erosion > 0.02 {
                let edge_bias = clamp01(1.0 + warp_d / 11.0);
                let er = erosion * (0.45 + edge_bias * 0.72) + (n_lo - 0.46) * 0.55 + (n_hi - 0.5) * 0.22;
                if er > 0.70 + (bayer4(x, y) - 0.5) * 0.16 {
                    continue;
                }
            }

            // Global plume illumination (top-left bright, bottom-right deep) — NO bubble shading!
            let gx = (px - gcx) / gr;
            let gy = (py - gcy) / gr;
            let global_lit = (-gx * 0.50 - gy * 0.62) + (n_lo - 0.5) * 0.40 + (n_hi - 0.5) * 0.16;
            // Subtle fold crease only strictly where two puffs overlap deeply
            let crease = (best2 - best1).abs() < 1.3 && warp_d < -2.2 && n_hi > 0.46 && gy > -0.25;
            // Rim thickness bias gives crisp arcade matte cloud shelves
            let shelf = clamp01(-warp_d / 7.5);
            let tone = global_lit + shelf * 0.22 - erosion * 0.34;

            // Optional fire/magma under-lit bounce on the bottom face of the plume!
            if let (Some(bh), Some(bl)) = (bounce_hi, bounce_lo) {
                if py > bounce_y_limit && warp_d > -5.5 && gy > 0.08 && n_lo > 0.32 {
                    canvas.set_pixel(x, y, if warp_d > -2.3 && n_hi > 0.44 { bh } else { bl });
                    continue;
                }
            }

            let col = if crease {
                ramp[5]
            } else if tone > 0.56 {
                ramp[0]
            } else if tone > 0.34 {
                ramp[1]
            } else if tone > 0.12 {
                ramp[2]
            } else if tone > -0.10 {
                ramp[3]
            } else if tone > -0.34 {
                ramp[4]
            } else {
                ramp[5]
            };
            canvas.set_pixel(x, y, col);
        }
    }
}

/// Save a tiled contact sheet with exact palette lock and optional upscale.
fn save_stage_sheet(
    frames: &[IndexedCanvas],
    cols: u32,
    pal: &Palette,
    bg_fill: u8,
    path_1x: &str,
    path_2x: &str,
) -> Result<(), String> {
    let count = frames.len() as u32;
    let cols = cols.max(1).min(count);
    let rows = count.div_ceil(cols);
    let fw = frames[0].width();
    let fh = frames[0].height();
    let mut sheet = IndexedCanvas::new(fw * cols, fh * rows, pal.clone(), bg_fill)?;
    for (i, f) in frames.iter().enumerate() {
        let ox = (i as u32 % cols) * fw;
        let oy = (i as u32 / cols) * fh;
        for y in 0..fh as i32 {
            for x in 0..fw as i32 {
                if let Some(p) = f.get_pixel(x, y) {
                    sheet.set_pixel(ox as i32 + x, oy as i32 + y, p);
                }
            }
        }
    }
    save_indexed_png(&sheet, path_1x)?;
    save_upscaled_png(&sheet, path_2x, 2)?;
    Ok(())
}

// ---------------------------------------------------------------------------
// Raster Drawing Helpers (1x integer grid)
// ---------------------------------------------------------------------------

fn fill_ellipse_idx(canvas: &mut IndexedCanvas, cx: f32, cy: f32, rx: f32, ry: f32, color: u8) {
    if rx <= 0.25 || ry <= 0.25 {
        return;
    }
    let min_x = (cx - rx - 1.0).floor() as i32;
    let max_x = (cx + rx + 1.0).ceil() as i32;
    let min_y = (cy - ry - 1.0).floor() as i32;
    let max_y = (cy + ry + 1.0).ceil() as i32;
    for y in min_y..=max_y {
        for x in min_x..=max_x {
            let dx = (x as f32 + 0.5 - cx) / rx;
            let dy = (y as f32 + 0.5 - cy) / ry;
            if dx * dx + dy * dy <= 1.0 {
                canvas.set_pixel(x, y, color);
            }
        }
    }
}

fn fill_ellipse_dither(
    canvas: &mut IndexedCanvas,
    cx: f32,
    cy: f32,
    rx: f32,
    ry: f32,
    color: u8,
    alpha_inner: f32,
) {
    if rx <= 0.5 || ry <= 0.5 {
        return;
    }
    let min_x = (cx - rx - 1.0).floor() as i32;
    let max_x = (cx + rx + 1.0).ceil() as i32;
    let min_y = (cy - ry - 1.0).floor() as i32;
    let max_y = (cy + ry + 1.0).ceil() as i32;
    for y in min_y..=max_y {
        for x in min_x..=max_x {
            let dx = (x as f32 + 0.5 - cx) / rx;
            let dy = (y as f32 + 0.5 - cy) / ry;
            let r = (dx * dx + dy * dy).sqrt();
            if r <= 1.0 {
                let d = (1.0 - r).powf(0.8) * alpha_inner;
                if d > bayer4(x, y) {
                    canvas.set_pixel(x, y, color);
                }
            }
        }
    }
}

fn stroke_ellipse_band(
    canvas: &mut IndexedCanvas,
    cx: f32,
    cy: f32,
    rx: f32,
    ry: f32,
    thick: f32,
    color: u8,
    dither_thresh: f32,
    phase: i32,
) {
    if rx <= 0.5 || ry <= 0.5 || thick <= 0.1 {
        return;
    }
    let pad = thick + 2.0;
    let min_x = (cx - rx - pad).floor() as i32;
    let max_x = (cx + rx + pad).ceil() as i32;
    let min_y = (cy - ry - pad).floor() as i32;
    let max_y = (cy + ry + pad).ceil() as i32;
    for y in min_y..=max_y {
        for x in min_x..=max_x {
            if dither_thresh < 0.99 && bayer4(x + phase, y) >= dither_thresh {
                continue;
            }
            let dx = (x as f32 + 0.5 - cx) / rx;
            let dy = (y as f32 + 0.5 - cy) / ry;
            let r = (dx * dx + dy * dy).sqrt();
            let approx_dist = (r - 1.0).abs() * ((rx * rx * dy * dy + ry * ry * dx * dx).sqrt() / (rx * ry / ((rx + ry) * 0.5))).max(0.1) * ((rx + ry) * 0.5);
            // Better uniform thickness approximation for ellipse
            let nx = dx / rx;
            let ny = dy / ry;
            let grad = (nx * nx + ny * ny).sqrt().max(1e-5);
            let sd = (dx * dx + dy * dy - 1.0) / (2.0 * grad);
            let _ = approx_dist;
            if sd.abs() <= thick * 0.5 {
                canvas.set_pixel(x, y, color);
            }
        }
    }
}

/// Draw a rotated elliptical ring arc (for skewed 3D parry rings & magic orbits).
#[allow(clippy::too_many_arguments)]
fn stroke_rot_ellipse_arc(
    canvas: &mut IndexedCanvas,
    cx: f32,
    cy: f32,
    rx: f32,
    ry: f32,
    rot: f32,
    a0: f32,
    a1: f32,
    thick: f32,
    color: u8,
    checker_gap: bool,
    phase: i32,
) {
    let steps = (((rx.max(ry)) * (a1 - a0).abs()).ceil() as usize * 3).max(24);
    let cr = rot.cos();
    let sr = rot.sin();
    let r_dot = (thick * 0.5).floor() as i32;
    for i in 0..=steps {
        let t = i as f32 / steps as f32;
        let a = lerp(a0, a1, t);
        let lx = a.cos() * rx;
        let ly = a.sin() * ry;
        let wx = (cx + lx * cr - ly * sr).round() as i32;
        let wy = (cy + lx * sr + ly * cr).round() as i32;
        if checker_gap && (wx + wy + phase).rem_euclid(2) != 0 {
            continue;
        }
        if r_dot <= 0 {
            canvas.set_pixel(wx, wy, color);
        } else {
            fill_circle(canvas, wx, wy, r_dot, color);
        }
    }
}

fn draw_streak(
    canvas: &mut IndexedCanvas,
    x0: f32,
    y0: f32,
    x1: f32,
    y1: f32,
    w0: f32,
    w1: f32,
    color: u8,
) {
    let dx = x1 - x0;
    let dy = y1 - y0;
    let len = (dx * dx + dy * dy).sqrt();
    if len < 0.4 {
        return;
    }
    if w0 <= 0.6 && w1 <= 0.6 {
        draw_line(
            canvas,
            x0.round() as i32,
            y0.round() as i32,
            x1.round() as i32,
            y1.round() as i32,
            color,
        );
        return;
    }
    let px = -dy / len;
    let py = dx / len;
    let verts = [
        ((x0 + px * w0).round() as i32, (y0 + py * w0).round() as i32),
        ((x1 + px * w1).round() as i32, (y1 + py * w1).round() as i32),
        ((x1 - px * w1).round() as i32, (y1 - py * w1).round() as i32),
        ((x0 - px * w0).round() as i32, (y0 - py * w0).round() as i32),
    ];
    fill_polygon(canvas, &verts, color);
}

fn draw_spike(
    canvas: &mut IndexedCanvas,
    ox: f32,
    oy: f32,
    ang: f32,
    len: f32,
    hw: f32,
    back: f32,
    color: u8,
) {
    let ca = ang.cos();
    let sa = ang.sin();
    let px = -sa;
    let py = ca;
    let verts = [
        ((ox + ca * len).round() as i32, (oy + sa * len).round() as i32),
        ((ox + px * hw).round() as i32, (oy + py * hw).round() as i32),
        ((ox - ca * back).round() as i32, (oy - sa * back).round() as i32),
        ((ox - px * hw).round() as i32, (oy - py * hw).round() as i32),
    ];
    fill_polygon(canvas, &verts, color);
}

fn draw_spark_cross(
    canvas: &mut IndexedCanvas,
    cx: i32,
    cy: i32,
    arm: i32,
    diag: i32,
    core_idx: u8,
    rim_idx: u8,
) {
    if arm >= 1 {
        draw_line(canvas, cx - arm, cy, cx + arm, cy, rim_idx);
        draw_line(canvas, cx, cy - arm, cx, cy + arm, rim_idx);
    }
    if diag >= 1 {
        draw_line(canvas, cx - diag, cy - diag, cx + diag, cy + diag, rim_idx);
        draw_line(canvas, cx - diag, cy + diag, cx + diag, cy - diag, rim_idx);
    }
    canvas.set_pixel(cx, cy, core_idx);
    if arm >= 2 {
        canvas.set_pixel(cx - 1, cy, core_idx);
        canvas.set_pixel(cx + 1, cy, core_idx);
        canvas.set_pixel(cx, cy - 1, core_idx);
        canvas.set_pixel(cx, cy + 1, core_idx);
    }
}

fn draw_jagged_bolt(
    canvas: &mut IndexedCanvas,
    x0: f32,
    y0: f32,
    x1: f32,
    y1: f32,
    segs: usize,
    amp: f32,
    seed: u32,
    core_idx: u8,
    glow_idx: u8,
) {
    let dx = x1 - x0;
    let dy = y1 - y0;
    let len = (dx * dx + dy * dy).sqrt().max(1.0);
    let nx = -dy / len;
    let ny = dx / len;
    let mut pts = Vec::with_capacity(segs + 1);
    for i in 0..=segs {
        let t = i as f32 / segs as f32;
        let env = (t * PI).sin();
        let off = if i == 0 || i == segs {
            0.0
        } else {
            (hash2(i as i32, seed as i32, 913) * 2.0 - 1.0) * amp * env
        };
        pts.push((x0 + dx * t + nx * off, y0 + dy * t + ny * off));
    }
    for w in pts.windows(2) {
        draw_streak(canvas, w[0].0, w[0].1, w[1].0, w[1].1, 1.35, 1.35, glow_idx);
    }
    for w in pts.windows(2) {
        draw_line(
            canvas,
            w[0].0.round() as i32,
            w[0].1.round() as i32,
            w[1].0.round() as i32,
            w[1].1.round() as i32,
            core_idx,
        );
    }
}

fn draw_rot_poly(
    canvas: &mut IndexedCanvas,
    cx: f32,
    cy: f32,
    pts: &[(f32, f32)],
    ang: f32,
    scale: f32,
    color: u8,
) {
    let ca = ang.cos() * scale;
    let sa = ang.sin() * scale;
    let verts: Vec<(i32, i32)> = pts
        .iter()
        .map(|&(px, py)| {
            (
                (cx + px * ca - py * sa).round() as i32,
                (cy + px * sa + py * ca).round() as i32,
            )
        })
        .collect();
    fill_polygon(canvas, &verts, color);
}

/// Apply selective 4-connected ink outline only adjacent to pixels matching `should_outline`.
fn apply_sel_out_if(
    canvas: &mut IndexedCanvas,
    outline_idx: u8,
    skip_transparent: u8,
    should_outline: impl Fn(u8) -> bool,
) {
    let w = canvas.width() as i32;
    let h = canvas.height() as i32;
    let src = canvas.pixels().to_vec();
    let idx_at = |x: i32, y: i32| -> u8 {
        if x < 0 || y < 0 || x >= w || y >= h {
            skip_transparent
        } else {
            src[(y * w + x) as usize]
        }
    };
    for y in 0..h {
        for x in 0..w {
            if idx_at(x, y) != skip_transparent {
                continue;
            }
            let n = [
                idx_at(x - 1, y),
                idx_at(x + 1, y),
                idx_at(x, y - 1),
                idx_at(x, y + 1),
            ];
            if n.iter().any(|&v| v != skip_transparent && should_outline(v)) {
                canvas.set_pixel(x, y, outline_idx);
            }
        }
    }
}

/// Draw a classic crisp specular underwater bubble with optional rim outline.
fn draw_bubble(
    canvas: &mut IndexedCanvas,
    cx: i32,
    cy: i32,
    r: i32,
    rim: u8,
    body: u8,
    hi: u8,
    spec: u8,
) {
    if r <= 1 {
        canvas.set_pixel(cx, cy, spec);
        if r == 1 {
            canvas.set_pixel(cx + 1, cy + 1, rim);
        }
        return;
    }
    fill_circle(canvas, cx, cy, r, body);
    draw_circle(canvas, cx, cy, r, rim);
    // Top-left bright specular crescent + tiny opposite bounce dot
    canvas.set_pixel(cx - r / 2, cy - r / 2, spec);
    if r >= 3 {
        canvas.set_pixel(cx - r / 2 + 1, cy - r / 2, hi);
        canvas.set_pixel(cx - r / 2, cy - r / 2 + 1, hi);
        canvas.set_pixel(cx + r / 2, cy + r / 2, hi);
    }
    if r >= 5 {
        canvas.set_pixel(cx - r / 2 + 1, cy - r / 2 - 1, hi);
        canvas.set_pixel(cx - r / 2 - 1, cy - r / 2 + 1, hi);
        canvas.set_pixel(cx - r / 2 + 1, cy - r / 2 + 1, spec);
    }
}

/// Compute a simple stone masonry / arch tile backdrop helper.
fn draw_flagstone_floor(
    canvas: &mut IndexedCanvas,
    y_top: i32,
    h_end: i32,
    c_hi: u8,
    c_mid: u8,
    c_sh: u8,
    c_grout: u8,
) {
    let w = canvas.width() as i32;
    fill_rect(canvas, 0, y_top, w, (h_end - y_top).max(0), c_mid);
    let mut y = y_top;
    let mut row = 0;
    while y < h_end {
        let rh = 4 + (row * 2).min(8);
        draw_line(canvas, 0, y, w - 1, y, c_grout);
        if y + 1 < h_end {
            draw_line(canvas, 0, y + 1, w - 1, y + 1, c_hi);
        }
        let step_x = 14 + row * 4;
        let off = if row % 2 == 0 { 0 } else { step_x / 2 };
        let mut x = off - step_x;
        while x < w {
            if x >= 0 {
                draw_line(canvas, x, y, x, (y + rh - 1).min(h_end - 1), c_grout);
            }
            for yy in (y + 2)..(y + rh).min(h_end) {
                for xx in (x + 1).max(0)..(x + step_x).min(w) {
                    let n = hash2(xx / 2, yy / 2, 101 + row as u32);
                    if n < 0.20 {
                        canvas.set_pixel(xx, yy, c_sh);
                    } else if n > 0.88 && yy == y + 2 {
                        canvas.set_pixel(xx, yy, c_hi);
                    }
                }
            }
            x += step_x;
        }
        y += rh;
        row += 1;
    }
}

// ===========================================================================
// STAGE 1: Soul Flame & Distortion Smear (Darkstalkers / Vampire Savior, CPS-2)
// 128x112, 14 keyframes, 64 colors (Multi-Hue Flame + Chromatic Fringe + Impact Flash)
// ===========================================================================

const SF_W: u32 = 128;
const SF_H: u32 = 112;
const SF_GROUND_Y: f32 = 94.0;

// Slot map:
//  0      bg/trans
//  1..=8  dark gothic stone/indigo arena (low-sat cool)
//  9..=18 primary flame core -> mid (10-step hue-shifted ramp)
// 19..=26 secondary chromatic fringe / lick (8-step complementary)
// 27..=34 cool billowing smoke ramp (8-step)
// 35..=40 floor bounce reflection hues (6-step)
// 41..=48 spark/soul wisp glow (8-step)
// 49..=55 impact flash band (7-step high-key)
// 56..=63 ink & accent dust/debris
const SF_CYAN_HEX: [&str; 64] = [
    // 0: deep midnight
    "#0a0913",
    // 1..=8: gothic stone arena
    "#121121", "#1a182d", "#24213b", "#2f2a4a", "#3d375c", "#4e4770", "#625a85", "#14101f",
    // 9..=18: Soul Cyan -> Cobalt -> Indigo flame
    "#f9fffe", "#d8fff8", "#96ffec", "#47f0e0", "#1ac6dc", "#0f94cc", "#1263b5", "#1f3e96", "#312475", "#22154a",
    // 19..=26: Magenta/Orchid chromatic fringe
    "#fff0fa", "#ffb0e6", "#f062cc", "#c731a6", "#911e7d", "#5f1357", "#3a0c38", "#220722",
    // 27..=34: Cool plum-slate smoke
    "#dcd6e8", "#b9b0ca", "#9085a6", "#6a5f82", "#4b4162", "#342c47", "#231c33", "#151021",
    // 35..=40: Ground bounce glow tints (for LUT / floor)
    "#1c384a", "#265569", "#2f788a", "#3a4572", "#522f68", "#70307e",
    // 41..=48: Soul wisp / spark motes
    "#ffffff", "#c4fff6", "#6ff5ea", "#35c6f0", "#ff9be8", "#d957d6", "#6f44b8", "#3a2570",
    // 49..=55: Theatrical impact flash ramp
    "#ffffff", "#f5edff", "#dfd1ff", "#b89bff", "#895cf0", "#f58be2", "#5d2e9e",
    // 56..=63: Ink & stone rim/debris
    "#090611", "#2b2538", "#433a54", "#635875", "#867b99", "#171324", "#271c36", "#a8f7f0",
];

const SF_HELL_HEX: [&str; 64] = [
    "#0c080f",
    "#150e19", "#1f1524", "#2b1e30", "#3a293f", "#4b3650", "#614764", "#785a78", "#160d17",
    // Hellfire Gold -> Vermilion -> Deep Crimson -> Wine
    "#fffdf2", "#fff2b3", "#ffda5c", "#ffa924", "#f56c18", "#d9361a", "#a31926", "#6e112d", "#450d2b", "#29081c",
    // Violet-Amber complementary fringe
    "#fff2d9", "#ffb885", "#f06896", "#c22b7d", "#871760", "#540f40", "#330a29", "#1d0618",
    // Warm-cool ash smoke
    "#ded5d9", "#baadb5", "#91818e", "#6b5a69", "#4c3e4c", "#342936", "#221a26", "#140e18",
    // Floor bounce
    "#3d2224", "#5c2a24", "#823821", "#522536", "#63223b", "#8a2944",
    // Sparks
    "#ffffff", "#fff2b0", "#ffbd4a", "#f56a2b", "#ff8ab8", "#d43d7f", "#7d2969", "#42153d",
    // Flash
    "#ffffff", "#fff0dc", "#ffd2c2", "#ffa196", "#e8546d", "#ffdb70", "#91204c",
    // Ink & debris
    "#0b050b", "#2d2029", "#45333e", "#634c59", "#876e7b", "#170e15", "#291822", "#ffd68a",
];

const SF_JADE_HEX: [&str; 64] = [
    "#080e0e",
    "#0f171a", "#162226", "#1f2e33", "#293c42", "#374f56", "#49656c", "#5e7d82", "#0f191c",
    // Venom Chartreuse -> Emerald -> Deep Teal -> Indigo
    "#fcffe8", "#e1ff9e", "#aaff5c", "#56e85b", "#1bc96c", "#0e9b6b", "#0d6e66", "#14485c", "#1d2c4d", "#141a33",
    // Electric Indigo-Violet fringe
    "#eef0ff", "#b8baff", "#7c72f0", "#5542cc", "#3a2999", "#271b6b", "#191245", "#100b2b",
    // Cool teal-ash smoke
    "#d4e0dc", "#adbfb9", "#849994", "#5e7370", "#425252", "#2c383b", "#1d2629", "#11171a",
    // Floor bounce
    "#18382c", "#22573e", "#2d7a4f", "#273b52", "#333463", "#463985",
    // Sparks
    "#ffffff", "#e0ffad", "#7ff56e", "#2fd48c", "#a3a8ff", "#6f5cf0", "#4234a8", "#231c63",
    // Flash
    "#ffffff", "#f0ffe8", "#ccffd4", "#8ff5bc", "#47d4a6", "#a89cff", "#2b5e73",
    // Ink & debris
    "#060a0c", "#1e2a2e", "#314247", "#4a6166", "#688287", "#0f181a", "#1a282e", "#c9ff94",
];

fn build_soul_flame_bg(pal: &Palette) -> Result<IndexedCanvas, String> {
    let mut c = IndexedCanvas::new(SF_W, SF_H, pal.clone(), 0)?;
    // Layered gothic vault arches behind the flame
    for y in 0..SF_GROUND_Y as i32 {
        let t = y as f32 / SF_GROUND_Y;
        for x in 0..SF_W as i32 {
            let b = bayer4(x, y);
            let idx = if t < 0.25 - b * 0.08 {
                0
            } else if t < 0.56 - b * 0.10 {
                1
            } else if t < 0.85 - b * 0.08 {
                2
            } else {
                3
            };
            c.set_pixel(x, y, idx);
        }
    }
    // Back pilasters & recessed arches
    for &px in &[14i32, 46, 82, 114] {
        fill_rect(&mut c, px - 4, 8, 9, (SF_GROUND_Y as i32) - 8, 3);
        fill_rect(&mut c, px - 2, 8, 5, (SF_GROUND_Y as i32) - 8, 4);
        draw_line(&mut c, px - 4, 8, px - 4, SF_GROUND_Y as i32 - 1, 8);
        draw_line(&mut c, px + 4, 8, px + 4, SF_GROUND_Y as i32 - 1, 2);
        // Arch capital
        fill_rect(&mut c, px - 6, 18, 13, 3, 5);
        draw_line(&mut c, px - 6, 18, px + 6, 18, 6);
    }
    // Top pointed cornice
    fill_rect(&mut c, 0, 0, SF_W as i32, 9, 2);
    fill_rect(&mut c, 0, 8, SF_W as i32, 3, 4);
    draw_line(&mut c, 0, 11, SF_W as i32 - 1, 11, 8);
    // Faint moonlit lancet window dead-center
    fill_ellipse_idx(&mut c, 64.0, 42.0, 11.0, 22.0, 4);
    fill_rect(&mut c, 53, 42, 22, 34, 4);
    fill_ellipse_idx(&mut c, 64.0, 42.0, 8.0, 18.0, 5);
    fill_rect(&mut c, 56, 42, 16, 30, 5);
    draw_line(&mut c, 64, 22, 64, 72, 2);
    draw_line(&mut c, 55, 48, 73, 48, 2);
    // Flagstone ground
    draw_flagstone_floor(&mut c, SF_GROUND_Y as i32, SF_H as i32, 5, 3, 2, 8);
    Ok(c)
}

fn render_soul_flame_frame(pal: &Palette, fi: usize) -> Result<(IndexedCanvas, IndexedCanvas), String> {
    let mut vfx = IndexedCanvas::new(SF_W, SF_H, pal.clone(), 0)?;
    let mut glow = IndexedCanvas::new(SF_W, SF_H, pal.clone(), 0)?;
    let w = SF_W as i32;
    let h = SF_H as i32;
    let cx = 64.0f32;
    let base_y = SF_GROUND_Y + 1.0;

    // 14-frame theatrical Darkstalkers motion curve
    let phase = fi as f32 / 14.0;
    let impact_flash = fi == 3;
    let height_curve = [
        24.0, 29.0, 21.0, 68.0, 74.0, 68.0, 58.0, 49.0, 42.0, 36.0, 30.0, 25.0, 22.0, 21.0,
    ][fi];
    let width_curve = [
        20.0, 23.0, 28.0, 34.0, 28.0, 25.0, 24.0, 22.0, 20.0, 18.0, 17.0, 17.0, 18.0, 19.0,
    ][fi];
    let sway_amp = [
        3.5, -4.5, 2.0, -9.0, 12.0, -10.5, 9.5, -6.5, 6.0, -4.5, 3.0, -2.5, 2.0, -2.0,
    ][fi];
    let erosion = match fi {
        0..=2 => 0.0,
        3..=5 => 0.03,
        6..=8 => 0.14 + (fi - 6) as f32 * 0.08,
        9..=13 => 0.34 + (fi - 9) as f32 * 0.09,
        _ => 0.0,
    };

    // Floor bounce & atmospheric glow halo (LUT layer)
    let glow_rx = width_curve * 1.9 + if impact_flash { 22.0 } else { 6.0 };
    let glow_ry = 9.0 + if impact_flash { 6.0 } else { 2.0 };
    fill_ellipse_dither(&mut glow, cx, base_y + 2.0, glow_rx, glow_ry, 14, 0.78);
    fill_ellipse_dither(&mut glow, cx, base_y + 1.0, glow_rx * 0.55, glow_ry * 0.65, 11, 0.92);
    fill_ellipse_dither(
        &mut glow,
        cx + sway_amp * 0.25,
        base_y - height_curve * 0.42,
        width_curve * 1.65,
        height_curve * 0.72,
        if impact_flash { 52 } else { 15 },
        if impact_flash { 0.85 } else { 0.50 },
    );

    // Impact frame F04: Capcom theatrical jagged flare + cyan lightning veins (not a flat white triangle!)
    if impact_flash {
        for k in 0..10 {
            let ang = -PI * 0.96 + k as f32 * (PI * 0.92 / 9.0) + (hash2(k, 4, 71) - 0.5) * 0.14;
            let len = 38.0 + hash2(k, 9, 31) * 34.0;
            draw_spike(&mut vfx, cx, base_y - 26.0, ang, len, if k % 2 == 0 { 3.8 } else { 2.0 }, 5.0, if k % 2 == 0 { 53 } else { 51 });
            draw_spike(&mut vfx, cx, base_y - 26.0, ang, len * 0.72, 1.5, 2.0, 49);
        }
        draw_jagged_bolt(&mut vfx, cx - 22.0, base_y - 16.0, cx + 18.0, base_y - 68.0, 7, 7.0, 411, 49, 13);
        draw_jagged_bolt(&mut vfx, cx + 20.0, base_y - 18.0, cx - 12.0, base_y - 62.0, 6, 6.0, 419, 49, 21);
    }

    // Back billowing cool smoke plume fused via `smin` metaball SDF + cyan/magenta bounce!
    if fi >= 4 {
        let smoke_life = clamp01((fi as f32 - 3.5) / 10.0);
        let top_y = (base_y - height_curve * 0.86 - smoke_life * 14.0).max(18.0);
        let lobes = [
            (cx - 17.0 - smoke_life * 11.0, top_y + 8.0, 12.0 + smoke_life * 4.5),
            (cx + 16.0 + smoke_life * 10.0, top_y + 5.0, 13.0 + smoke_life * 4.0),
            (cx + sway_amp * 0.65, top_y - 4.0, 14.5 + smoke_life * 3.0),
            (cx - 7.0 + smoke_life * 2.0, top_y - 11.0, 10.5 + smoke_life * 2.5),
            (cx + 9.0, top_y + 11.0, 10.5 + smoke_life * 2.0),
        ];
        render_smin_smoke_plume(
            &mut vfx,
            &lobes,
            9.0,
            &[27, 28, 29, 30, 31, 32],
            Some(22),
            Some(16),
            top_y + 4.0,
            (smoke_life * 0.90).clamp(0.0, 0.88),
            44,
            fi as f32 * 0.5,
        );
    }

    // Core multi-hue SDF flame field (distorted S-curve tongues + chromatic magenta fringe!)
    let t_anim = phase * TAU;
    for y in 4..(base_y as i32 + 3).min(h) {
        let h_rel = (base_y - y as f32) / height_curve.max(1.0);
        if h_rel < -0.15 || h_rel > 1.25 {
            continue;
        }
        let h_cl = clamp01(h_rel);
        // Whipping S-curve distortion
        let spine_x = cx
            + sway_amp * (h_cl * 1.15).powf(1.3) * (h_cl * 4.2 - t_anim * 0.3).sin()
            + (h_cl * 6.5 - t_anim).sin() * (2.5 + if fi >= 3 && fi <= 7 { 5.5 } else { 1.5 });
        let env_w = width_curve * (1.0 - h_cl.powf(1.18)) * (0.65 + (h_cl * PI).sin() * 0.58)
            + (1.0 - h_cl) * 6.0;

        for x in 10..(w - 10) {
            let fx = x as f32 + 0.5;
            let fy = y as f32 + 0.5;
            let n1 = fbm2(fx * 0.085, fy * 0.075 + t_anim * 0.65, 91);
            let n2 = fbm2(fx * 0.17 - t_anim * 0.4, fy * 0.14 + 4.3, 137);

            // Main sculpted teardrop + whipped spine
            let dx = fx - spine_x;
            let d_main = dx.abs() - env_w + (n1 - 0.5) * (9.5 + h_cl * 7.0);

            // Two asymmetrical side lick tendrils
            let l_x = cx - width_curve * 0.68 - (h_cl * 5.0 - t_anim).cos() * 4.5 - h_cl * 6.0;
            let l_w = (width_curve * 0.34) * (1.0 - (h_cl * 1.35).clamp(0.0, 1.0));
            let d_left = ((fx - l_x).abs() - l_w) + ((h_rel - 0.35).max(0.0) * 18.0) + (n2 - 0.5) * 4.5;

            let r_x = cx + width_curve * 0.72 + (h_cl * 4.8 + t_anim).sin() * 5.0 + h_cl * 7.0;
            let r_w = (width_curve * 0.38) * (1.0 - (h_cl * 1.25).clamp(0.0, 1.0));
            let d_right = ((fx - r_x).abs() - r_w) + ((h_rel - 0.42).max(0.0) * 16.0) + (n2 - 0.5) * 4.5;

            let mut d = smin(d_main, smin(d_left, d_right, 5.0), 6.0);
            // Flatten cleanly on stone contact
            let d_bot = fy - (base_y + 1.5 - (n1 - 0.5) * 2.0);
            let d_top = (base_y - height_curve * 1.05) - fy;
            d = d.max(d_bot).max(d_top);

            if d > 2.2 {
                continue;
            }

            // Asymmetric flame temperature (0 = cold outer edge, 1 = blazing white core)
            let depth = clamp01(-d / (width_curve * 0.78).max(4.0));
            let temp = depth * (1.05 - h_cl * 0.52)
                + (1.0 - h_cl) * 0.25
                + (n1 - 0.5) * 0.28
                + if impact_flash { 0.36 } else { 0.0 };

            // Cut crisp hollow flame eye holes in mid-decay (Darkstalkers comic cutout!)
            if fi >= 5 && fi <= 11 && h_cl > 0.22 && h_cl < 0.78 && d < -1.5 {
                let hole = n2 - erosion * 0.85;
                if hole > 0.57 && depth < 0.58 {
                    continue;
                }
            }
            if d > 0.0 {
                // Chromatic magenta licking fringe around the outer silhouette!
                if n2 + (1.0 - h_cl) * 0.2 > 0.56 - if impact_flash { 0.22 } else { 0.0 } {
                    let fcol = if d < 0.9 { 21 } else if d < 1.6 { 22 } else { 23 };
                    vfx.set_pixel(x, y, fcol);
                }
                continue;
            }

            // Erosion tail at end of burst
            if erosion > 0.15 && h_cl > 0.55 && temp < erosion * 0.92 + (bayer4(x, y) - 0.5) * 0.15 {
                continue;
            }

            // Iconic Darkstalkers 10-step hue-shifted core -> chromatic violet rim!
            let col = if impact_flash && temp > 0.46 {
                if temp > 0.88 && n2 < 0.62 { 49 } else if temp > 0.70 { 11 } else if temp > 0.56 { 52 } else { 54 }
            } else if temp > 0.93 {
                9
            } else if temp > 0.82 {
                10
            } else if temp > 0.70 {
                11
            } else if temp > 0.58 {
                12
            } else if temp > 0.47 {
                13
            } else if temp > 0.36 {
                14
            } else if temp > 0.26 {
                15
            } else if temp > 0.18 {
                16
            } else if temp > 0.11 {
                if n1 > 0.54 { 21 } else { 17 }
            } else if n2 > 0.48 {
                22
            } else {
                18
            };
            vfx.set_pixel(x, y, col);
        }
    }

    // Stylized rising soul sparks & orbiting wisp beads
    for i in 0..10 {
        let seed = 311 + i as u32 * 19;
        let life = (fi as f32 * 0.11 + hash2(i, 1, seed)) % 1.0;
        let sx = cx + (hash2(i, 2, seed) * 2.0 - 1.0) * (18.0 + life * 26.0)
            + (life * TAU + i as f32).sin() * 5.0;
        let sy = base_y - 8.0 - life * (height_curve * 0.95 + 24.0);
        let xi = sx.round() as i32;
        let yi = sy.round() as i32;
        if i % 3 == 0 && life < 0.75 {
            let col_rim = if i % 2 == 0 { 44 } else { 42 };
            draw_spark_cross(&mut vfx, xi, yi, if life < 0.35 { 2 } else { 1 }, 0, 41, col_rim);
            fill_ellipse_idx(&mut glow, sx, sy, 3.5, 3.5, 43);
        } else {
            let col = if life < 0.35 { 41 } else if life < 0.65 { 43 } else { 45 };
            vfx.set_pixel(xi, yi, col);
            if life < 0.5 {
                vfx.set_pixel(xi, yi + 1, if i % 2 == 0 { 44 } else { 42 });
            }
        }
    }

    // Selective dark ink outline strictly on cool smoke & deepest violet edges (glow stays lineless!)
    apply_sel_out_if(&mut vfx, 56, 0, |p| (28..=33).contains(&p) || p == 18 || p == 24);

    // Ground scorch band right underneath
    for x in (cx as i32 - 22)..=(cx as i32 + 22) {
        let d = (x as f32 - cx).abs() / 22.0;
        if d < 1.0 && bayer4(x, base_y as i32) < (1.0 - d) * 0.85 {
            vfx.set_pixel(x, base_y as i32 + 1, if d < 0.45 { 13 } else { 56 });
        }
    }

    Ok((vfx, glow))
}

// ===========================================================================
// STAGE 2: Charge Convergence + Blocking/Parry Rings (SF3 3rd Strike + Mega Man Zero)
// 120x120, 14 keyframes, 64 colors (CPS-3 6bpp concentric ripples + inward charge + BG dim)
// ===========================================================================

const PR_W: u32 = 120;
const PR_H: u32 = 120;
const PR_CX: f32 = 64.0;
const PR_CY: f32 = 58.0;

const PR_AZURE_HEX: [&str; 64] = [
    "#080c16",
    // 1..=12: Dojo arena (4 tones x 3 dim levels: Lv0=1..4, Lv1=5..8, Lv2=9..12)
    "#182136", "#23304d", "#33456b", "#485d8a",
    "#111726", "#182136", "#212e4a", "#2e3f63",
    "#0a0e18", "#0f1422", "#141b2e", "#1c253d",
    // 13..=24: Parry core & Azure energy ramp
    "#ffffff", "#e5ffff", "#b0f4ff", "#66e2ff", "#2ac2ff", "#1792f2", "#1962d4", "#1f3da6", "#222773", "#1b184d", "#131033", "#0b091e",
    // 25..=34: Gold-Amber blocking burst ramp
    "#fffef0", "#fff1a1", "#ffd747", "#ffae1f", "#ed7a12", "#c24b17", "#872a1c", "#54181a", "#320e14", "#1a070d",
    // 35..=42: Chromatic magenta dispersion arc
    "#fff0fa", "#ffa6e8", "#f052c8", "#c2249c", "#8c1573", "#590e4b", "#36082f", "#1f041b",
    // 43..=50: Mega Man Zero saber/charge cyan-mint ribbon
    "#f2ffff", "#bffff8", "#6ef2ea", "#29cfd4", "#1599b5", "#13658a", "#123f63", "#0d2540",
    // 51..=58: Guard silhouette & steel blade
    "#dce8f7", "#a2b5d1", "#6c7fa3", "#445273", "#2b354f", "#1b2236", "#111624", "#0a0c14",
    // 59..=63: Ink & spark dust
    "#060810", "#fff7d1", "#8cf5ff", "#ffd46b", "#c48aff",
];

const PR_GOLD_HEX: [&str; 64] = [
    "#0a0912",
    "#211c2b", "#2f283d", "#453957", "#5c4d73",
    "#17131f", "#211b2b", "#2e253b", "#3f3252",
    "#0d0b14", "#13101c", "#1a1526", "#231d33",
    // Core Gold/Amber
    "#ffffff", "#fffbe0", "#fff09e", "#ffd94d", "#ffb31f", "#f08214", "#cc5116", "#992c1a", "#66181c", "#400e18", "#260812", "#14040a",
    // Secondary Mint-White Saber Flash
    "#f7fffd", "#ccfff4", "#7affdf", "#2ee8bd", "#16b39b", "#127d79", "#104e54", "#0c2f36", "#081c21", "#051114",
    // Crimson dispersion
    "#fff0f0", "#ff9ea8", "#f04c6f", "#bd2052", "#85133e", "#540c29", "#330719", "#1c040e",
    // Charge ribbon
    "#fffef5", "#fff0b5", "#ffd15c", "#f59d22", "#c76416", "#8c3b15", "#592212", "#33120a",
    // Guard steel
    "#f5efe6", "#c4b6a8", "#8a7a6e", "#594c46", "#382f2d", "#241d1e", "#161114", "#0c090a",
    // Ink & sparks
    "#080508", "#ffffff", "#ffe27a", "#7effdf", "#ff8ab8",
];

const PR_CRIMSON_HEX: [&str; 64] = [
    "#0b0810",
    "#1f1624", "#2e1f33", "#422d47", "#593d5e",
    "#150f19", "#1f1624", "#2c1e33", "#3b2845",
    "#0c080f", "#120c17", "#18101f", "#21162b",
    // Crimson EX Parry Core
    "#ffffff", "#ffecf0", "#ffb8c7", "#ff6e8e", "#f52c5b", "#cc1647", "#99123b", "#6b0e30", "#450924", "#2b0618", "#1a0410", "#0e0209",
    // Electric Cyan Counter Ring
    "#f0ffff", "#b3ffff", "#59efff", "#1ec4f2", "#128bd1", "#125ca3", "#123873", "#0e214d", "#0a1430", "#060b1c",
    // Violet-Gold dispersion
    "#fff7e0", "#ffe08a", "#f5b841", "#cc7e21", "#944c19", "#612c14", "#3b180e", "#210c08",
    // Charge ribbon
    "#fff0f5", "#ffb5cd", "#f56796", "#c92c68", "#8f1b4d", "#5c1134", "#380a21", "#1f0513",
    // Steel
    "#e6dde8", "#b3a4b8", "#7a6b82", "#4f4257", "#312838", "#1f1824", "#130f17", "#0a070d",
    // Ink & sparks
    "#080408", "#fff0a8", "#ff6691", "#6ef2ff", "#ffba52",
];

fn build_parry_bg(pal: &Palette, dim: u8) -> Result<IndexedCanvas, String> {
    let base = 1u8; // Always start from Lv.0 base so dimming uses progressive radial vignette (<45% delta!)
    let mut c = IndexedCanvas::new(PR_W, PR_H, pal.clone(), base)?;
    let w = PR_W as i32;
    let h = PR_H as i32;
    let floor_y = 92i32;

    // Sky/dojo backdrop gradient
    for y in 0..floor_y {
        let t = y as f32 / floor_y as f32;
        for x in 0..w {
            let b = bayer4(x, y);
            let idx = if t < 0.25 - b * 0.08 {
                base
            } else if t < 0.60 - b * 0.1 {
                base + 1
            } else {
                base + 2
            };
            c.set_pixel(x, y, idx);
        }
    }
    // Dojo wooden pillars & sliding screen ribs
    for x in (10..w).step_by(22) {
        fill_rect(&mut c, x, 8, 3, floor_y - 8, base);
        draw_line(&mut c, x + 3, 8, x + 3, floor_y - 1, base + 3);
    }
    for y in [22i32, 44, 66] {
        draw_line(&mut c, 0, y, w - 1, y, base);
    }
    // Floor deck
    fill_rect(&mut c, 0, floor_y, PR_W as i32, PR_H as i32 - floor_y, base + 1);
    draw_line(&mut c, 0, floor_y, w - 1, floor_y, base + 3);
    for row in 0..5 {
        let ry = floor_y + 4 + row * 6;
        draw_line(&mut c, 0, ry, w - 1, ry, base);
    }
    // Radial halftone spotlight dim strictly outside center (smooth dramatic arcade vignette, <=45% step delta!)
    if dim > 0 {
        let (inner_r, outer_r, step_amt) = match dim {
            1 => (50.0, 64.0, 4u8),
            _ => (44.0, 58.0, 8u8),
        };
        for y in 0..h {
            for x in 0..w {
                let d = ((x as f32 - PR_CX).powi(2) + (y as f32 - PR_CY).powi(2)).sqrt();
                if d <= inner_r {
                    continue;
                }
                let cur = c.get_pixel(x, y).unwrap_or(base);
                let step = if d > outer_r {
                    step_amt
                } else {
                    let frac = (d - inner_r) / (outer_r - inner_r);
                    if frac > bayer4(x, y) {
                        step_amt
                    } else if dim == 2 {
                        4
                    } else {
                        0
                    }
                };
                c.set_pixel(x, y, (cur + step).min(12));
            }
        }
    }
    Ok(c)
}

fn render_parry_actor(pal: &Palette, fi: usize) -> Result<IndexedCanvas, String> {
    let mut a = IndexedCanvas::new(PR_W, PR_H, pal.clone(), 0)?;
    let flash = fi == 5;
    let body_d = if flash { 14 } else { 56 };
    let body_m = if flash { 13 } else { 54 };
    let rim = if flash { 13 } else if fi >= 6 && fi <= 9 { 15 } else { 52 };
    let scarf = if flash { 13 } else { 27 };
    let gx = 40i32;
    let gy = 92i32;

    // Sleek martial-arts / reploid guard stance with flowing scarf tails!
    let recoil = if fi == 6 { -3 } else if fi == 7 { -2 } else if fi == 8 { -1 } else { 0 };
    let ox = gx + recoil;
    // Flowing scarf / headband fluttering left
    let flutter = ((fi as f32 * 0.9).sin() * 2.5).round() as i32;
    fill_polygon(&mut a, &[(ox - 2, gy - 43), (ox - 16, gy - 41 + flutter), (ox - 22, gy - 36 + flutter), (ox - 9, gy - 37)], scarf);
    fill_polygon(&mut a, &[(ox - 2, gy - 41), (ox - 14, gy - 34 + flutter), (ox - 18, gy - 29 + flutter), (ox - 6, gy - 35)], body_m);
    // Wide crouched legs + armored greaves
    fill_polygon(&mut a, &[(ox - 12, gy), (ox - 6, gy), (ox - 2, gy - 14), (ox - 5, gy - 22), (ox - 10, gy - 15)], body_d);
    fill_polygon(&mut a, &[(ox + 5, gy), (ox + 12, gy), (ox + 10, gy - 14), (ox + 4, gy - 22), (ox + 1, gy - 14)], body_d);
    // Tapered athletic torso & flared pauldron
    fill_polygon(&mut a, &[(ox - 6, gy - 21), (ox + 6, gy - 21), (ox + 10, gy - 38), (ox - 8, gy - 40)], body_m);
    fill_polygon(&mut a, &[(ox - 11, gy - 39), (ox - 2, gy - 42), (ox - 3, gy - 33), (ox - 11, gy - 34)], body_d);
    // Sleek angled head + visor crest
    fill_circle(&mut a, ox + 2, gy - 46, 5, body_m);
    draw_line(&mut a, ox - 3, gy - 48, ox + 7, gy - 48, scarf);
    draw_line(&mut a, ox + 4, gy - 47, ox + 7, gy - 46, 13);
    // Raised forward guard arm + angled hilt
    fill_polygon(&mut a, &[(ox + 6, gy - 37), (ox + 19, gy - 40), (ox + 21, gy - 35), (ox + 8, gy - 31)], body_m);
    draw_line(&mut a, ox + 10, gy - 38, ox + 6, gy - 21, rim);
    draw_line(&mut a, ox + 10, gy - 14, ox + 12, gy, rim);
    // Upright tapered parry energy saber right at PR_CX/PR_CY!
    let bx = (PR_CX as i32) - 1 + recoil / 2;
    fill_rect(&mut a, bx - 4, gy - 22, 6, 3, body_d);
    draw_streak(&mut a, (bx - 2) as f32, (gy - 22) as f32, (bx + 2) as f32, 30.0, 2.4, 0.8, if flash { 13 } else { 44 });
    draw_line(&mut a, bx - 1, gy - 22, bx + 1, 30, 13);
    apply_sel_out_if(&mut a, 59, 0, |p| (53..=57).contains(&p) || p == 27);
    Ok(a)
}

fn render_parry_frame(pal: &Palette, fi: usize) -> Result<(IndexedCanvas, IndexedCanvas), String> {
    let mut vfx = IndexedCanvas::new(PR_W, PR_H, pal.clone(), 0)?;
    let mut glow = IndexedCanvas::new(PR_W, PR_H, pal.clone(), 0)?;

    // Phase A (F01..=F05): Mega Man Zero inward charge convergence!
    if fi <= 4 {
        let t = fi as f32 / 4.0;
        let aura_r = lerp(34.0, 9.0, t);
        fill_ellipse_dither(&mut glow, PR_CX, PR_CY, aura_r * 1.15, aura_r * 1.15, 45, 0.42 + t * 0.35);
        stroke_ellipse_band(&mut vfx, PR_CX, PR_CY, aura_r, aura_r, 1.8, 45, 0.72, fi as i32);
        // 8 spiraling converging energy ribbons + flying beads!
        for k in 0..8 {
            let base_ang = k as f32 * (TAU / 8.0) + t * 2.4;
            let r_head = lerp(42.0, 6.0, (t * 0.9 + (k % 2) as f32 * 0.14).clamp(0.0, 1.0));
            let r_tail = (r_head + lerp(16.0, 8.0, t)).min(52.0);
            let a_tail = base_ang - 0.52;
            let hx = PR_CX + base_ang.cos() * r_head;
            let hy = PR_CY + base_ang.sin() * r_head;
            let tx = PR_CX + a_tail.cos() * r_tail;
            let ty = PR_CY + a_tail.sin() * r_tail;
            draw_streak(&mut vfx, tx, ty, hx, hy, 0.3, 1.9, if k % 2 == 0 { 44 } else { 16 });
            draw_line(&mut vfx, tx.round() as i32, ty.round() as i32, hx.round() as i32, hy.round() as i32, 43);
            fill_circle(&mut glow, hx.round() as i32, hy.round() as i32, 3, 46);
        }
        // Tight pulsing white core
        let core_r = lerp(3.0, 7.5, t);
        fill_ellipse_idx(&mut vfx, PR_CX, PR_CY, core_r, core_r, 15);
        fill_ellipse_idx(&mut vfx, PR_CX, PR_CY, core_r * 0.58, core_r * 0.58, 13);
        if fi == 4 {
            draw_spark_cross(&mut vfx, PR_CX as i32, PR_CY as i32, 16, 8, 13, 14);
        }
        return Ok((vfx, glow));
    }

    // Phase B (F06..=F14): SF3 3rd Strike Just Parry concentric ring burst!
    let k = fi - 5; // 0..=8
    let kt = k as f32 / 8.0;

    // Thin additive ring-focused parry halo (keeps center clearly hollow!)
    let halo_r = lerp(24.0, 56.0, kt.powf(0.55));
    stroke_ellipse_band(
        &mut glow,
        PR_CX,
        PR_CY,
        halo_r * 0.90,
        halo_r * 0.90,
        lerp(12.0, 6.0, kt),
        if k <= 1 { 26 } else { 18 },
        lerp(0.82, 0.22, kt),
        k as i32,
    );

    if k == 0 {
        // 1-tick blinding flash + crisp golden X-cross flare!
        fill_ellipse_idx(&mut vfx, PR_CX, PR_CY, 24.0, 24.0, 26);
        fill_ellipse_idx(&mut vfx, PR_CX, PR_CY, 18.0, 18.0, 14);
        fill_ellipse_idx(&mut vfx, PR_CX, PR_CY, 11.0, 11.0, 13);
        for s in 0..8 {
            let ang = s as f32 * (TAU / 8.0) + 0.18;
            let len = if s % 2 == 0 { 48.0 } else { 29.0 };
            draw_spike(&mut vfx, PR_CX, PR_CY, ang, len, if s % 2 == 0 { 3.5 } else { 2.0 }, 2.0, if s % 2 == 0 { 26 } else { 15 });
            draw_spike(&mut vfx, PR_CX, PR_CY, ang, len * 0.72, 1.4, 1.0, 13);
        }
        stroke_ellipse_band(&mut vfx, PR_CX, PR_CY, 28.0, 28.0, 2.8, 36, 1.0, 0);
        return Ok((vfx, glow));
    }

    // Hollowed concentric primary parry ring (signature 3rd Strike crispness!)
    let r1 = lerp(18.0, 50.0, kt.powf(0.62));
    let th1 = lerp(6.8, 1.4, kt);
    let fade1 = if k >= 6 { lerp(0.85, 0.25, (k - 5) as f32 / 3.0) } else { 1.0 };
    stroke_ellipse_band(&mut vfx, PR_CX, PR_CY, r1 + 1.8, r1 + 1.8, th1 * 0.55, 36, fade1 * 0.8, k as i32);
    stroke_ellipse_band(&mut vfx, PR_CX, PR_CY, r1, r1, th1, if k <= 2 { 26 } else { 16 }, fade1, k as i32);
    if k <= 5 {
        stroke_ellipse_band(&mut vfx, PR_CX, PR_CY, r1 - th1 * 0.22, r1 - th1 * 0.22, (th1 * 0.42).max(1.0), 13, fade1, k as i32);
    }

    // Secondary skewed 3D perspective ring (tilted +40 deg)
    let r2_x = lerp(14.0, 48.0, kt.powf(0.7));
    let r2_y = r2_x * 0.34;
    if k <= 6 {
        stroke_rot_ellipse_arc(&mut vfx, PR_CX, PR_CY, r2_x, r2_y, -0.58, 0.0, TAU, lerp(3.4, 1.0, kt), 27, k >= 4, k as i32);
        stroke_rot_ellipse_arc(&mut vfx, PR_CX, PR_CY, r2_x, r2_y, -0.58, 0.0, TAU, lerp(1.6, 0.8, kt), 13, k >= 5, k as i32);
    }

    // Lagging inner echo ring (starts F08!)
    if k >= 2 && k <= 7 {
        let et = (k - 2) as f32 / 5.0;
        let er = lerp(9.0, 34.0, et.powf(0.72));
        stroke_ellipse_band(&mut vfx, PR_CX, PR_CY, er, er, lerp(3.5, 1.0, et), 15, lerp(0.95, 0.3, et), k as i32 + 1);
    }

    // Radial crisp parry shards & 4-point sparkle glints
    for s in 0..12 {
        let ang = s as f32 * (TAU / 12.0) + 0.14 + (hash2(s, 3, 701) - 0.5) * 0.2;
        let sp = 0.72 + hash2(s, 8, 701) * 0.52;
        let d0 = lerp(12.0, 42.0, kt.powf(0.75)) * sp;
        let len = lerp(14.0, 3.0, kt);
        if d0 > 55.0 {
            continue;
        }
        let x0 = PR_CX + ang.cos() * d0;
        let y0 = PR_CY + ang.sin() * d0;
        let x1 = PR_CX + ang.cos() * (d0 + len);
        let y1 = PR_CY + ang.sin() * (d0 + len);
        let c_shard = if s % 3 == 0 { 26 } else if s % 3 == 1 { 36 } else { 14 };
        draw_streak(&mut vfx, x0, y0, x1, y1, lerp(1.8, 0.5, kt), 0.2, c_shard);
        if k >= 3 && s % 3 == 0 && (s + k as i32) % 2 == 0 {
            draw_spark_cross(&mut vfx, x1.round() as i32, y1.round() as i32, 2, 1, 13, 61);
        }
    }

    // Floating parry diamond cross lingering briefly at center (F07–F09)
    if k <= 3 {
        let arm = 22 - k as i32 * 5;
        draw_spark_cross(&mut vfx, PR_CX as i32, PR_CY as i32, arm, arm / 3, 13, 26);
    }

    Ok((vfx, glow))
}

// ===========================================================================
// STAGE 3: Gothic Sigil, Light Pillar & Ghost Afterimages
// (Castlevania: SotN + Valkyrie Profile + Aria of Sorrow + Legend of Mana swap)
// 160x128, 16 keyframes, 64 colors (True Indexed LUT Translucent Beams & Ghosts!)
// ===========================================================================

const GS_W: u32 = 160;
const GS_H: u32 = 128;
const GS_FLOOR_Y: f32 = 104.0;
const GS_CX: f32 = 88.0;

const GS_HOLY_HEX: [&str; 64] = [
    "#07070f",
    // 1..=14: Gothic cathedral masonry, arches & moonlit window
    "#0f101d", "#16182b", "#1f2238", "#2a2e4a", "#383d5e", "#4a5175", "#60688f",
    "#181624", "#242133", "#332e45", "#47415c", "#5e5775", "#7a7294", "#0c0b14",
    // 15..=26: Sacred pillar & floor sigil gold ramp
    "#ffffff", "#fffbe3", "#fff0ad", "#ffd866", "#f5b038", "#d98229", "#b05823", "#803720", "#54211b", "#331314", "#1f0b0e", "#110608",
    // 27..=36: Translucent LUT-tuned warm-over-slate midtones
    "#3a343b", "#4d4342", "#66564b", "#826b54", "#a1835e", "#c4a370", "#e3c894", "#554c66", "#786c82", "#a898a8",
    // 37..=44: Ghost afterimage ramp (silver-violet-cyan)
    "#e6f0ff", "#b3ccff", "#7fa2f0", "#5473c9", "#374c99", "#24316b", "#182047", "#10142e",
    // 45..=52: Valkyrie diagonal light streaks & feathers
    "#ffffff", "#fff6d1", "#ffe38f", "#ffd4fa", "#d9a6ff", "#a180ff", "#ffe5b5", "#a8f0ff",
    // 53..=59: Candle & ember accents
    "#fffef0", "#ffd954", "#ff9124", "#d94518", "#8f2214", "#4a1714", "#261012",
    // 60..=63: Ink & shadow occlusion
    "#06050b", "#110d17", "#362b42", "#f5ead6",
];

const GS_BLOOD_HEX: [&str; 64] = [
    "#08050b",
    "#120b17", "#1c1221", "#28192e", "#36223d", "#472e50", "#5c3e66", "#755280",
    "#1a0f18", "#261622", "#361f30", "#4a2c40", "#613d54", "#7d546d", "#0e080d",
    // Blood Moon crimson-rose pillar
    "#fff5f7", "#ffd1dc", "#ff8ca8", "#f5426f", "#cc1b4c", "#99123b", "#6e0f32", "#4a0c28", "#2e081c", "#1d0513", "#12030c", "#0a0207",
    // LUT warm-rose over plum
    "#3d222e", "#542a3a", "#6e3345", "#8f3f53", "#b05265", "#d47285", "#f099aa", "#4f2e47", "#734263", "#a36388",
    // Ghost afterimages (crimson-ash)
    "#ffe0e8", "#f0a3ba", "#c76186", "#943b62", "#632445", "#40162f", "#290e21", "#180814",
    // Streaks & petals
    "#ffffff", "#ffd6e3", "#ff8cb3", "#ffe6b3", "#f0a875", "#d95b7a", "#ffb8d1", "#ffd29e",
    // Candle flames
    "#fffef0", "#ffd966", "#ff9436", "#d94524", "#8a1c1c", "#471116", "#240a0e",
    // Ink
    "#060307", "#120912", "#3b2236", "#f2dbe2",
];

// Legend of Mana pastel watercolor tribute palette!
const GS_MANA_HEX: [&str; 64] = [
    "#141024",
    "#1d1933", "#272342", "#332f54", "#423e69", "#545080", "#696699", "#8382b5",
    "#211c30", "#2e2840", "#3d3652", "#504766", "#665c7d", "#807596", "#161224",
    // Iridescent Peach -> Cream -> Mint -> Lilac pillar
    "#fffef7", "#fff5db", "#ffe3c2", "#ffc9bd", "#ffaed1", "#d99ef5", "#a898f2", "#78a4e8", "#5eb8d9", "#4f8fa6", "#355d75", "#22394f",
    // Watercolor LUT blends
    "#473f5e", "#5e5070", "#7a6685", "#997f96", "#b89da6", "#d9beb8", "#f2ded6", "#5b6285", "#7a85a8", "#a6b5cc",
    // Soft pastel ghosts (mint/aqua)
    "#f2fffb", "#c9ffee", "#94f2de", "#64d9cb", "#47b5b5", "#388a99", "#2a6275", "#1e4152",
    // Rainbow petals & streaks
    "#ffffff", "#fff7cc", "#ffd6f0", "#c9f5ff", "#d4ffdb", "#e8c9ff", "#ffd1b3", "#a8e6ff",
    // Warm lanterns
    "#fffef2", "#ffe680", "#ffba5c", "#f07e6e", "#a84a66", "#612c47", "#361a2d",
    // Ink
    "#100c1f", "#1e1830", "#4f466b", "#faf2eb",
];

fn build_gothic_bg(pal: &Palette) -> Result<IndexedCanvas, String> {
    let mut c = IndexedCanvas::new(GS_W, GS_H, pal.clone(), 0)?;
    let w = GS_W as i32;
    let fy = GS_FLOOR_Y as i32;
    // Cathedral stone back wall gradient
    for y in 0..fy {
        let t = y as f32 / fy as f32;
        for x in 0..w {
            let b = bayer4(x, y);
            let idx = if t < 0.25 - b * 0.08 {
                1
            } else if t < 0.58 - b * 0.1 {
                2
            } else {
                3
            };
            c.set_pixel(x, y, idx);
        }
    }
    // Tall pointed gothic lancet windows
    for &wx in &[40i32, 88, 136] {
        fill_rect(&mut c, wx - 11, 28, 22, 62, 4);
        fill_ellipse_idx(&mut c, wx as f32, 28.0, 11.0, 18.0, 4);
        fill_rect(&mut c, wx - 8, 30, 16, 56, 6);
        fill_ellipse_idx(&mut c, wx as f32, 30.0, 8.0, 14.0, 6);
        // Rose tracery mullion
        fill_circle(&mut c, wx, 27, 4, 7);
        fill_circle(&mut c, wx, 27, 2, 4);
        draw_line(&mut c, wx, 18, wx, 86, 2);
        draw_line(&mut c, wx - 9, 52, wx + 9, 52, 2);
        draw_line(&mut c, wx - 9, 70, wx + 9, 70, 2);
    }
    // Heavy stone colonnade columns
    for &px in &[14i32, 64, 112, 154] {
        fill_rect(&mut c, px - 5, 0, 11, fy, 9);
        fill_rect(&mut c, px - 2, 0, 5, fy, 10);
        draw_line(&mut c, px - 5, 0, px - 5, fy - 1, 14);
        draw_line(&mut c, px + 5, 0, px + 5, fy - 1, 8);
        // Capital & base plinth
        fill_rect(&mut c, px - 7, 14, 15, 4, 11);
        draw_line(&mut c, px - 7, 14, px + 7, 14, 12);
        fill_rect(&mut c, px - 7, fy - 6, 15, 6, 10);
        draw_line(&mut c, px - 7, fy - 6, px + 7, fy - 6, 12);
    }
    // Perspective gothic flagstone floor
    draw_flagstone_floor(&mut c, fy, GS_H as i32, 11, 9, 8, 14);
    // Faint candelabra stems (flames animate in vfx layer!)
    for &cx in &[52i32, 124] {
        draw_line(&mut c, cx, fy, cx, fy - 24, 12);
        fill_rect(&mut c, cx - 4, fy - 22, 9, 2, 11);
        fill_rect(&mut c, cx - 4, fy - 26, 2, 4, 63);
        fill_rect(&mut c, cx - 1, fy - 28, 2, 6, 63);
        fill_rect(&mut c, cx + 3, fy - 26, 2, 4, 63);
    }
    Ok(c)
}

fn draw_cloaked_figure(canvas: &mut IndexedCanvas, cx: i32, fy: i32, robe_d: u8, robe_m: u8, rim: u8) {
    // Sweeping gothic castlevania noble silhouette
    fill_polygon(
        canvas,
        &[
            (cx - 12, fy),
            (cx + 8, fy),
            (cx + 5, fy - 18),
            (cx + 1, fy - 31),
            (cx - 6, fy - 30),
            (cx - 15, fy - 10),
        ],
        robe_d,
    );
    fill_polygon(
        canvas,
        &[
            (cx - 4, fy - 3),
            (cx + 5, fy - 3),
            (cx + 3, fy - 26),
            (cx - 4, fy - 26),
        ],
        robe_m,
    );
    fill_circle(canvas, cx - 1, fy - 34, 4, robe_m);
    // High gothic collar & raised arm
    fill_polygon(canvas, &[(cx - 5, fy - 32), (cx - 10, fy - 38), (cx - 3, fy - 33)], rim);
    draw_line(canvas, cx + 3, fy - 26, cx + 10, fy - 32, rim);
    draw_line(canvas, cx + 4, fy - 25, cx + 10, fy - 31, robe_m);
}

fn render_gothic_frame(pal: &Palette, fi: usize) -> Result<(IndexedCanvas, IndexedCanvas), String> {
    let mut vfx = IndexedCanvas::new(GS_W, GS_H, pal.clone(), 0)?;
    let mut glow = IndexedCanvas::new(GS_W, GS_H, pal.clone(), 0)?;
    let fy = GS_FLOOR_Y;

    // Tiny 3-frame Aria-of-Sorrow candle loops on both candelabras
    for (ci, &cx) in [52i32, 124].iter().enumerate() {
        for &(ox, oy) in &[(-4i32, -28i32), (0, -30), (3, -28)] {
            let flick = ((fi + ci + ox.unsigned_abs() as usize) % 3) as i32;
            let fx = cx + ox;
            let fyy = fy as i32 + oy;
            fill_ellipse_dither(&mut glow, fx as f32, fyy as f32, 6.0 + flick as f32, 5.5, 55, 0.45);
            vfx.set_pixel(fx, fyy, 53);
            vfx.set_pixel(fx, fyy - 1, 54);
            if flick != 1 {
                vfx.set_pixel(fx + flick - 1, fyy - 2, 55);
            } else {
                vfx.set_pixel(fx, fyy - 2, 54);
            }
        }
    }

    // Castlevania SotN ghost dash afterimages entering from the left (F01..=F05)
    let hero_x: i32 = match fi {
        0 => 22,
        1 => 36,
        2 => 48,
        3 => 58,
        _ => 60,
    };
    if fi <= 5 {
        for g in 1..=3usize {
            let gx = hero_x - (g as i32) * 11;
            if gx > 4 && fi >= g - 1 {
                let gcol = match g {
                    1 => 39,
                    2 => 40,
                    _ => 41,
                };
                draw_cloaked_figure(&mut glow, gx, fy as i32, gcol + 1, gcol, gcol - 1);
            }
        }
    }
    draw_cloaked_figure(&mut vfx, hero_x, fy as i32, 61, 62, if fi >= 6 && fi <= 11 { 17 } else { 38 });
    apply_sel_out_if(&mut vfx, 60, 0, |p| p == 61 || p == 62);

    // Perspective-foreshortened rotating Magic Sigil on the floor plane (F03..=F15)
    if fi >= 2 {
        let sig_t = clamp01((fi as f32 - 1.5) / 3.0);
        let fade_t = if fi >= 12 { clamp01(1.0 - (fi as f32 - 11.5) / 4.5) } else { 1.0 };
        let rx = 44.0 * sig_t;
        let ry = 10.5 * sig_t;
        let scy = fy + 5.0;
        let rot = fi as f32 * 0.24;

        // Soft glowing disc underneath
        fill_ellipse_dither(&mut glow, GS_CX, scy, rx * 1.18, ry * 1.25, 19, 0.62 * fade_t);

        let sig_col = if fi >= 6 && fi <= 10 { 16 } else { 18 };
        stroke_ellipse_band(&mut vfx, GS_CX, scy, rx, ry, 1.4, sig_col, fade_t, fi as i32);
        stroke_ellipse_band(&mut vfx, GS_CX, scy, rx * 0.72, ry * 0.72, 1.0, 19, fade_t * 0.9, fi as i32);

        // Inscribed rotating octagram (2 foreshortened squares!)
        if sig_t > 0.35 {
            for sq in 0..2 {
                let base_a = rot + sq as f32 * (PI * 0.25);
                for v in 0..4 {
                    let a0 = base_a + v as f32 * (PI * 0.5);
                    let a1 = a0 + PI * 0.5;
                    let x0 = GS_CX + a0.cos() * rx * 0.92;
                    let y0 = scy + a0.sin() * ry * 0.92;
                    let x1 = GS_CX + a1.cos() * rx * 0.92;
                    let y1 = scy + a1.sin() * ry * 0.92;
                    draw_line(&mut vfx, x0.round() as i32, y0.round() as i32, x1.round() as i32, y1.round() as i32, if v % 2 == 0 { 17 } else { 19 });
                }
            }
            // Orbiting glyph nodes
            for v in 0..8 {
                let a = -rot * 1.3 + v as f32 * (TAU / 8.0);
                let nx = (GS_CX + a.cos() * rx * 0.86).round() as i32;
                let ny = (scy + a.sin() * ry * 0.86).round() as i32;
                vfx.set_pixel(nx, ny, 15);
                vfx.set_pixel(nx, ny - 1, 17);
            }
        }
    }

    // Towering Sacred Pillar of Light (LUT additive so masonry shows right through!)
    if fi >= 6 && fi <= 14 {
        let p_t = match fi {
            6 => 1.0,
            7 => 0.95,
            8 => 0.88,
            9 => 0.82,
            10 => 0.72,
            11 => 0.58,
            12 => 0.42,
            13 => 0.25,
            _ => 0.12,
        };
        let p_hw = (28.0 * p_t + (fi as f32 * 1.7).sin() * 2.5).max(3.0);
        let p_bot = (fy + 8.0) as i32;
        for y in 0..p_bot {
            for x in (GS_CX - p_hw - 12.0).max(0.0) as i32..=(GS_CX + p_hw + 12.0).min(GS_W as f32 - 1.0) as i32 {
                let d = (x as f32 + 0.5 - GS_CX).abs();
                let rib = ((x as f32 * 0.55 + y as f32 * 0.15 + fi as f32 * 1.9).sin()) * 0.5 + 0.5;
                if d <= p_hw + 10.0 {
                    let norm = 1.0 - d / (p_hw + 10.0);
                    let intensity = norm * p_t * (0.72 + rib * 0.35);
                    if intensity > bayer4(x, y) * 0.85 {
                        let gcol = if intensity > 0.72 { 16 } else if intensity > 0.48 { 18 } else if intensity > 0.28 { 20 } else { 22 };
                        glow.set_pixel(x, y, gcol);
                    }
                }
                // Razor-bright inner core streaks strictly on peak frames
                if fi <= 11 && d < p_hw * 0.32 && (rib > 0.45 || fi == 6) {
                    if bayer4(x, y + fi as i32) < p_t {
                        vfx.set_pixel(x, y, if d < p_hw * 0.15 { 15 } else { 16 });
                    }
                }
            }
        }
        // Horizontal ground blast ring on pillar ignition (F07)
        if fi == 6 || fi == 7 {
            let er = if fi == 6 { 54.0 } else { 66.0 };
            stroke_ellipse_band(&mut vfx, GS_CX, fy + 5.0, er, 12.0, if fi == 6 { 2.8 } else { 1.4 }, 15, if fi == 6 { 1.0 } else { 0.65 }, fi as i32);
        }
    }

    // Valkyrie Profile diagonal light streaks slashing through pillar (F08..=F13)
    if fi >= 7 && fi <= 12 {
        for s in 0..5 {
            let st = ((fi as f32 - 6.8) * 0.22 + s as f32 * 0.19) % 1.0;
            let x0 = GS_CX - 54.0 + st * 48.0 + s as f32 * 8.0;
            let y0 = 18.0 + s as f32 * 16.0 + st * 22.0;
            let len = 32.0 + (s % 2) as f32 * 18.0;
            let x1 = x0 + len * 0.85;
            let y1 = y0 - len * 0.45;
            let col = if s % 2 == 0 { 45 } else { 49 };
            draw_streak(&mut glow, x0, y0, x1, y1, 0.2, 2.2, col);
            if st > 0.15 && st < 0.82 {
                draw_line(&mut vfx, x0.round() as i32, y0.round() as i32, x1.round() as i32, y1.round() as i32, 45);
            }
        }
    }

    // Drifting glowing feathers & diamond starlight motes (Valkyrie / SotN!)
    if fi >= 5 {
        for m in 0..14 {
            let seed = 557 + m as u32 * 29;
            let mt = clamp01((fi as f32 - 4.5) / 11.0);
            let mx = GS_CX + (hash2(m, 1, seed) * 2.0 - 1.0) * (16.0 + mt * 48.0) + (mt * TAU + m as f32).sin() * 4.0;
            let my = fy - 12.0 - hash2(m, 2, seed) * 70.0 - mt * 28.0;
            let xi = mx.round() as i32;
            let yi = my.round() as i32;
            if m % 3 == 0 {
                // Stylized feather silhouette
                let col = if m % 2 == 0 { 46 } else { 48 };
                draw_streak(&mut vfx, mx - 2.0, my - 1.0, mx + 2.5, my + 2.0, 0.4, 1.1, col);
                vfx.set_pixel(xi, yi, 45);
            } else {
                // 2-frame twinkling starlight cross
                if (fi + m as usize) % 2 == 0 {
                    draw_spark_cross(&mut vfx, xi, yi, 2, 0, 45, if m % 2 == 0 { 47 } else { 51 });
                } else {
                    vfx.set_pixel(xi, yi, 45);
                }
            }
        }
    }

    Ok((vfx, glow))
}

// ===========================================================================
// STAGE 4: Elemental Summon + Palette Color Cycling + Env Lighting Shift
// (Seiken Densetsu 3 + Chrono Trigger SFC + Golden Sun GBA)
// 160x120, 16 keyframes, 64 colors (2 discrete Color Cycle banks + 4-mood BG shift!)
// ===========================================================================

const EL_W: u32 = 160;
const EL_H: u32 = 120;
const EL_CX: f32 = 80.0;
const EL_WATER_Y: f32 = 82.0;

// Slot map:
//  0      deep night sky / transparent
//  1..=16 4-mood lighting shift (4 materials x 4 moods: 0=Night, 1=Arcane, 2=Peak, 3=Afterglow)
// 17..=24 Golden Sun core / shock ring ramp
// 25..=32 COLOR CYCLE BANK A (Water/Energy wave) - rotated discretely!
// 33..=40 COLOR CYCLE BANK B (Rising cyclone rune ribbons) - rotated discretely!
// 41..=48 Orbiting faceted crystal shards
// 49..=56 Seafoam & splash plumes
// 57..=63 Ink & starlight glints
const EL_UNDINE_HEX: [&str; 64] = [
    "#060a14",
    // 1..=16: Night(1..4), Arcane(5..8), Peak(9..12), Afterglow(13..16)
    "#0d1629", "#152440", "#1e365c", "#2d4e7d",
    "#0f1e38", "#183359", "#245285", "#3878b5",
    "#1c3861", "#2c5e96", "#4b91cc", "#85c7f2",
    "#121c33", "#1d3054", "#2e4b7d", "#4c72ab",
    // 17..=24: Core / shock rings
    "#ffffff", "#e5ffff", "#a6f6ff", "#54e0ff", "#21b5f5", "#197cd6", "#1d46a3", "#182461",
    // 25..=32: Cycle Bank A (shimmering water surface waves)
    "#143866", "#1b548a", "#2476b0", "#35a0d4", "#5ccbe8", "#9ef0ff", "#5ccbe8", "#2b82bd",
    // 33..=40: Cycle Bank B (cyclone rune energy ribbon)
    "#162d66", "#1e4fa3", "#2b80db", "#4dbef5", "#94eeff", "#ffffff", "#94eeff", "#3d9ee6",
    // 41..=48: Faceted ice/water crystal shards
    "#ffffff", "#d4fbff", "#87e6fa", "#40b6eb", "#237ac2", "#1b4a8c", "#142c5c", "#0d1a38",
    // 49..=56: Seafoam & mist
    "#f2ffff", "#c9f5ff", "#8fdbf0", "#5ab3d4", "#3b83ad", "#285c82", "#1c3f5e", "#122940",
    // 57..=63: Ink & specular sparks
    "#050812", "#dffaff", "#7ff2ff", "#ffde85", "#4c6b8f", "#243752", "#99b8db",
];

const EL_SYLPH_HEX: [&str; 64] = [
    "#070b0f",
    "#111b24", "#1b2b36", "#273d4a", "#375563",
    "#14262e", "#1e3d42", "#2d615c", "#478c77",
    "#264d42", "#3e7a5c", "#64b078", "#a8e6a3",
    "#15242b", "#213b40", "#335c5c", "#50857a",
    // Core Lightning-Jade
    "#ffffff", "#f5ffde", "#d4ff8a", "#8ff554", "#3cd963", "#1ba368", "#166b5c", "#133b42",
    // Cycle A: Storm sea
    "#143d45", "#1c5e61", "#26857d", "#3db59b", "#70deb4", "#b8ffe0", "#70deb4", "#2c998b",
    // Cycle B: Electric lightning ribbons
    "#1a4033", "#2b6b45", "#48a654", "#8ce05a", "#e1ff8f", "#ffffff", "#e1ff8f", "#64c754",
    // Storm crystals
    "#ffffff", "#f0ffd4", "#bfff7a", "#66db66", "#299e6b", "#1a6659", "#143d40", "#0c2429",
    // Mist/cloud
    "#f2fff5", "#c7f2d4", "#8ad4b0", "#55ab8e", "#367d6f", "#245754", "#183b3d", "#0f2429",
    // Ink & sparks
    "#050a0c", "#faffdb", "#b8ff75", "#ffef85", "#4d7870", "#243d3d", "#94bfb3",
];

const EL_LUMINA_HEX: [&str; 64] = [
    "#0e0914",
    "#1c1429", "#2b1f3d", "#3d2d57", "#544075",
    "#2b1e36", "#452e4a", "#6b445e", "#9c6270",
    "#573647", "#8c5354", "#cc8864", "#ffdb9e",
    "#261930", "#3d2842", "#5e3e57", "#875c6e",
    // Solar Judgement core
    "#ffffff", "#fffbe0", "#ffed94", "#ffd147", "#f5a01f", "#d6691c", "#9e3c21", "#661e21",
    // Cycle A: Golden reflection waves
    "#4f2430", "#783536", "#a85236", "#d97e38", "#f7b54a", "#fff099", "#f7b54a", "#c46837",
    // Cycle B: Radiant rune spiral
    "#5c2238", "#913347", "#cc5847", "#f59642", "#ffde75", "#ffffff", "#ffde75", "#e87843",
    // Sun crystals
    "#ffffff", "#fff4c9", "#ffd966", "#f59f2e", "#c95b24", "#8c3321", "#571e1b", "#331112",
    // Light mist
    "#fffdf5", "#ffecc9", "#f0c8a8", "#cc9588", "#9c676c", "#6e4452", "#472b3b", "#2b1a29",
    // Ink & sparks
    "#0a060f", "#fff9d6", "#ffdc75", "#ffa6d4", "#7a5e78", "#3d2c42", "#c4a3b5",
];

fn build_elemental_bg(pal: &Palette, mood: u8) -> Result<IndexedCanvas, String> {
    let base = 1 + (mood.min(3) as u8) * 4;
    let mut c = IndexedCanvas::new(EL_W, EL_H, pal.clone(), 0)?;
    let w = EL_W as i32;
    let wy = EL_WATER_Y as i32;

    // Sky gradient shifting across all 4 Chrono Trigger lighting moods!
    for y in 0..wy {
        let t = y as f32 / wy as f32;
        for x in 0..w {
            let b = bayer4(x, y);
            let idx = if t < 0.22 - b * 0.08 {
                if mood == 2 { base } else { 0 }
            } else if t < 0.50 - b * 0.10 {
                base
            } else if t < 0.78 - b * 0.08 {
                base + 1
            } else {
                base + 2
            };
            c.set_pixel(x, y, idx);
        }
    }
    // Distant silhouetted cliffs & temple sanctuary ring
    for x in 0..w {
        let ridge = (wy - 18) as f32 - ((x as f32 * 0.06).sin() * 6.0 + (x as f32 * 0.14).cos() * 3.5);
        for y in ridge.round() as i32..wy {
            c.set_pixel(x, y, if y < ridge.round() as i32 + 2 { base + 2 } else { base + 1 });
        }
    }
    // Sanctum stone ring islands on horizon
    fill_ellipse_idx(&mut c, EL_CX, wy as f32 + 12.0, 56.0, 9.0, base + 2);
    fill_ellipse_idx(&mut c, EL_CX, wy as f32 + 11.0, 50.0, 6.5, base + 3);
    fill_ellipse_idx(&mut c, EL_CX, wy as f32 + 11.0, 42.0, 4.5, base + 1);

    // Water plane painted exclusively with COLOR CYCLE BANK A (25..=32)!
    for y in wy..EL_H as i32 {
        let dy = (y - wy) as f32 / (EL_H as i32 - wy) as f32;
        for x in 0..w {
            // Skip stone altar rim
            let ex = (x as f32 - EL_CX) / 52.0;
            let ey = (y as f32 - (wy as f32 + 11.0)) / 7.0;
            if ex * ex + ey * ey < 1.0 && ey > -0.85 {
                continue;
            }
            let wave = ((x as f32 * 0.16) + (y as f32 * 0.65).powf(1.08) * 1.4).sin() * 0.5
                + ((x as f32 * 0.07 - y as f32 * 0.35)).cos() * 0.5;
            let band = (((dy * 5.2 + wave * 1.25).abs()) as usize) % 8;
            c.set_pixel(x, y, 25 + band as u8);
        }
    }
    draw_line(&mut c, 0, wy, w - 1, wy, 29);
    // Scattered crisp stars in sky
    for i in 0..18 {
        let sx = (hash_u32(i * 13 + 7) % EL_W) as i32;
        let sy = (hash_u32(i * 29 + 3) % (wy as u32 - 22)) as i32;
        c.set_pixel(sx, sy, if mood == 2 { 17 } else { 63 });
    }
    Ok(c)
}

fn render_elemental_frame(pal: &Palette, fi: usize) -> Result<(IndexedCanvas, IndexedCanvas), String> {
    let mut vfx = IndexedCanvas::new(EL_W, EL_H, pal.clone(), 0)?;
    let mut glow = IndexedCanvas::new(EL_W, EL_H, pal.clone(), 0)?;
    let ground_y = EL_WATER_Y + 11.0;

    // F01..=F03: Seed orb & water gather ripples
    if fi <= 4 {
        let t = fi as f32 / 4.0;
        let sy = lerp(52.0, ground_y - 16.0, t * t);
        let r = lerp(4.0, 11.0, t);
        fill_ellipse_dither(&mut glow, EL_CX, sy, r * 2.1, r * 2.1, 20, 0.55 + t * 0.25);
        fill_ellipse_idx(&mut vfx, EL_CX, sy, r, r, 19);
        fill_ellipse_idx(&mut vfx, EL_CX, sy, r * 0.6, r * 0.6, 17);
        // Converging water ripple rings (Cycle Bank B!)
        for k in 0..2 {
            let rr = lerp(48.0, 12.0, (t + k as f32 * 0.35) % 1.0);
            stroke_ellipse_band(&mut vfx, EL_CX, ground_y, rr, rr * 0.22, 1.4, 33 + ((fi + k * 3) % 8) as u8, 0.88, fi as i32);
        }
        return Ok((vfx, glow));
    }

    // F06..=F16: Golden Sun core burst -> Cyclone pillar with cycling rune ribbons & orbiting shards!
    let k = fi - 5; // 0..=10
    let kt = k as f32 / 10.0;

    if k == 0 || k == 1 {
        // Golden Sun radial core flash + saturated concentric shock rings!
        let br = if k == 0 { 24.0 } else { 32.0 };
        fill_ellipse_dither(&mut glow, EL_CX, ground_y - 14.0, br * 1.9, br * 1.5, 19, 0.88);
        fill_ellipse_idx(&mut vfx, EL_CX, ground_y - 14.0, br * 0.9, br * 0.72, 19);
        fill_ellipse_idx(&mut vfx, EL_CX, ground_y - 14.0, br * 0.55, br * 0.45, 17);
        stroke_ellipse_band(&mut vfx, EL_CX, ground_y, br * 1.85, br * 0.36, if k == 0 { 3.5 } else { 2.2 }, 18, 1.0, k as i32);
    }

    // Expanding perspective water shock ring
    let ring_r = lerp(22.0, 74.0, kt.powf(0.65));
    let ring_a = if k >= 7 { lerp(0.85, 0.25, (k - 6) as f32 / 4.0) } else { 1.0 };
    stroke_ellipse_band(&mut vfx, EL_CX, ground_y, ring_r, ring_r * 0.21, lerp(3.4, 1.0, kt), 36, ring_a, k as i32);
    if k <= 7 {
        stroke_ellipse_band(&mut vfx, EL_CX, ground_y, ring_r * 0.68, ring_r * 0.14, 1.6, 50, ring_a * 0.8, k as i32);
    }

    // Cyclone Elemental Pillar with true 3D curved sinusoidal rune ribbons (Cycle Bank B: 33..=40)!
    let p_h = if k <= 6 { lerp(54.0, 88.0, k as f32 / 6.0) } else { lerp(88.0, 42.0, (k - 6) as f32 / 4.0) };
    let p_w = if k <= 6 { lerp(15.0, 26.0, k as f32 / 6.0) } else { lerp(24.0, 6.0, (k - 6) as f32 / 4.0) };
    let fade = if k >= 7 { lerp(0.95, 0.24, (k - 6) as f32 / 4.0) } else { 1.0 };
    let y_start = (ground_y - p_h).max(2.0) as i32;
    let y_end = ground_y as i32 + 2;

    // 1. Rear vortex core glow & back helical arc (drawn behind bright center!)
    for y in y_start..y_end {
        let h_rel = (ground_y - y as f32) / p_h.max(1.0);
        let hw = p_w * (0.58 + h_rel * 0.56);
        for x in (EL_CX - hw - 10.0).max(0.0) as i32..=(EL_CX + hw + 10.0).min(EL_W as f32 - 1.0) as i32 {
            let dx = (x as f32 + 0.5 - EL_CX) / hw.max(1.0);
            if dx.abs() <= 1.22 && bayer4(x, y) < (1.0 - dx.abs() / 1.25) * 0.58 * fade {
                glow.set_pixel(x, y, 21);
            }
            if dx.abs() < 0.28 && k <= 8 && bayer4(x, y) < fade * 0.85 {
                vfx.set_pixel(x, y, if dx.abs() < 0.12 { 17 } else { 19 });
            }
        }
    }
    // 2. Smooth 3D helical energy ribbons wrapping back-to-front around the pillar!
    for arm in 0..2 {
        let arm_off = arm as f32 * PI;
        let samples = (p_h * 1.8) as usize;
        for s in 0..samples {
            let h_rel = s as f32 / samples.max(1) as f32;
            let hw = p_w * (0.62 + h_rel * 0.56);
            let theta = h_rel * 8.4 - fi as f32 * 0.72 + arm_off;
            let z = theta.cos(); // >0 = front arc, <0 = behind core
            if z < -0.15 && (s % 2 == 0) {
                continue;
            }
            let rx = EL_CX + theta.sin() * hw;
            let ry = ground_y - h_rel * p_h;
            let xi = rx.round() as i32;
            let yi = ry.round() as i32;
            if bayer4(xi, yi) >= fade {
                continue;
            }
            let half_t = if z > 0.0 { 2.6 + z * 1.4 } else { 1.4 };
            let b_idx = (((h_rel * 12.0 + if z > 0.0 { 3.0 } else { 0.0 }) as usize) % 8) as u8;
            fill_ellipse_idx(&mut vfx, rx, ry, half_t, half_t * 0.65, 33 + b_idx);
        }
    }

    // Orbiting faceted diamond crystals in front/back depth around pillar!
    let crystal_pts = [(0.0f32, -6.0f32), (3.6, 0.0), (0.0, 6.0), (-3.6, 0.0)];
    for i in 0..6 {
        let ang = fi as f32 * 0.45 + i as f32 * (TAU / 6.0);
        let orb_r = lerp(22.0, 44.0, kt.powf(0.6));
        let cx = EL_CX + ang.cos() * orb_r;
        let cy = ground_y - 26.0 - (i as f32 * 7.5) + ang.sin() * 9.0;
        let depth_scale = 0.72 + (ang.sin() * 0.5 + 0.5) * 0.52;
        if k <= 8 {
            draw_rot_poly(&mut vfx, cx, cy, &crystal_pts, ang * 0.3, depth_scale, if ang.sin() > 0.0 { 42 } else { 44 });
            draw_rot_poly(&mut vfx, cx, cy, &[(0.0, -5.0), (2.2, 0.0), (0.0, 4.0), (-1.0, 0.0)], ang * 0.3, depth_scale, 41);
            fill_ellipse_idx(&mut glow, cx, cy, 4.5 * depth_scale, 4.5 * depth_scale, 43);
        }
    }

    // Seafoam crown splashing cleanly from altar edge!
    for i in 0..10 {
        let side = if i % 2 == 0 { -1.0 } else { 1.0 };
        let sp_t = ((k as f32 * 0.13) + hash2(i, 4, 809) * 0.4).min(1.0);
        let sx = EL_CX + side * (16.0 + sp_t * 32.0 + hash2(i, 2, 809) * 14.0);
        let sy = ground_y - (sp_t * (1.0 - sp_t) * 68.0) + 2.0;
        let sr = (4.5 - sp_t * 3.0).max(1.0);
        fill_ellipse_idx(&mut vfx, sx, sy, sr, sr * 0.85, if sp_t < 0.45 { 49 } else { 51 });
    }
    apply_sel_out_if(&mut vfx, 57, 0, |p| (44..=46).contains(&p) || (52..=54).contains(&p));

    Ok((vfx, glow))
}

// ===========================================================================
// STAGE 5: Ground Breach + Underwater Bubbles + Heavy Soot (3-Tier Value Discipline)
// (Breath of Fire IV + In the Hunt + Battle Garegga + DoDonPachi)
// 144x112, 16 keyframes, 64 colors (Strict Tier 1 / Tier 2 / Tier 3 luminance separation!)
// ===========================================================================

const TB_W: u32 = 144;
const TB_H: u32 = 112;
const TB_SHELF_Y: f32 = 76.0;
const TB_WATER_Y: f32 = 90.0;
const TB_CX: f32 = 74.0;

// Slot map engineered strictly by Oklab luminance:
//  0..=11 Tier 1 BG (dark low-sat coastal ruins / abyssal water)
// 12..=39 Tier 2 Mid-value grit (soot clouds, mud, basalt boulders, steel shrapnel)
// 40..=59 Tier 3 High-value/high-sat pop (breach flash, magma crack, glassy bubbles, DDP glints!)
// 60..=63 Ink & deep fissure void
const TB_HEX: [&str; 64] = [
    // Tier 1 BG (0..=11): dark low-sat slate/navy
    "#0a0e17", "#111724", "#172030", "#1e293b", "#263347", "#2e3d52",
    "#0e1b29", "#132436", "#182e42", "#1f384f", "#264259", "#161b26",
    // Tier 2 Soot Smoke (12..=21): gritty black-brown/warm charcoal!
    "#2e2929", "#3b3433", "#4a423e", "#5c524b", "#6e6258", "#827468", "#948679", "#40393b", "#544c50", "#6b6166",
    // Tier 2 Mud & Basalt Slabs (22..=31)
    "#332822", "#47372c", "#5e4938", "#755c47", "#8c7056", "#3a404a", "#4e5663", "#646e7d", "#7b8594", "#2b2421",
    // Tier 2 Riveted Steel Shrapnel (32..=39)
    "#474e59", "#5c6470", "#737b87", "#8c939e", "#6e5a4f", "#8a7060", "#4f4038", "#383e47",
    // Tier 3 Breach Flash & Magma Crack Seams (40..=47)
    "#fffef2", "#fff2a8", "#ffd447", "#ff9d1f", "#f25b16", "#cf2f18", "#ffea8a", "#ffffff",
    // Tier 3 Specular Underwater Bubbles (48..=53)
    "#f2ffff", "#b8f7ff", "#68e2f5", "#2bb2d6", "#1b78a3", "#124c70",
    // Tier 3 DoDonPachi Readability Pop Glints (54..=59)
    "#fff0fa", "#ff85db", "#ff3db5", "#a8f9ff", "#38e8ff", "#fff9a6",
    // Ink & fissure chasm void (60..=63)
    "#08060a", "#140f12", "#261c1d", "#992416",
];

fn build_terrain_bg(pal: &Palette) -> Result<IndexedCanvas, String> {
    let mut c = IndexedCanvas::new(TB_W, TB_H, pal.clone(), 0)?;
    let w = TB_W as i32;
    let sy = TB_SHELF_Y as i32;
    let wy = TB_WATER_Y as i32;
    // Dusk industrial sky (Tier 1)
    for y in 0..sy {
        let t = y as f32 / sy as f32;
        for x in 0..w {
            let b = bayer4(x, y);
            let idx = if t < 0.30 - b * 0.08 { 0 } else if t < 0.65 - b * 0.1 { 1 } else { 2 };
            c.set_pixel(x, y, idx);
        }
    }
    // Sunken coastal factory silhouettes in far horizon
    for &(bx, bw, bh) in &[(6, 26, 28), (38, 18, 18), (94, 24, 24), (122, 22, 34)] {
        fill_rect(&mut c, bx, sy - bh, bw, bh, 3);
        draw_line(&mut c, bx, sy - bh, bx + bw - 1, sy - bh, 4);
    }
    // Basalt shelf deck (Tier 1 low-value dark stone)
    fill_rect(&mut c, 0, sy, TB_W as i32, wy - sy, 4);
    draw_line(&mut c, 0, sy, w - 1, sy, 5);
    for y in (sy + 2)..wy {
        for x in 0..w {
            if hash2(x / 3, y / 2, 404) < 0.25 {
                c.set_pixel(x, y, 3);
            }
        }
    }
    // Submerged foreground basin (Tier 1 abyssal navy)
    for y in wy..TB_H as i32 {
        let t = (y - wy) as f32 / (TB_H as i32 - wy) as f32;
        for x in 0..w {
            let idx = if y == wy { 10 } else if t < 0.35 { 9 } else if t < 0.72 { 8 } else { 7 };
            c.set_pixel(x, y, idx);
        }
    }
    Ok(c)
}

fn render_terrain_frame(pal: &Palette, fi: usize) -> Result<(IndexedCanvas, IndexedCanvas), String> {
    let mut vfx = IndexedCanvas::new(TB_W, TB_H, pal.clone(), 0)?;
    let mut glow = IndexedCanvas::new(TB_W, TB_H, pal.clone(), 0)?;
    let sy = TB_SHELF_Y;
    let wy = TB_WATER_Y;

    // 1. Breath of Fire IV sharp angular basalt fissure cracks + tilted cracked slab lips!
    let crack_grow = clamp01((fi as f32 + 0.6) / 3.0);
    let crack_cool = clamp01((fi as f32 - 6.0) / 9.0);
    let crack_branches = [
        [(TB_CX, sy + 4.0), (TB_CX - 15.0, sy + 7.0), (TB_CX - 33.0, sy + 3.0), (TB_CX - 49.0, sy + 8.0)],
        [(TB_CX, sy + 4.0), (TB_CX + 11.0, sy + 8.0), (TB_CX + 29.0, sy + 5.0), (TB_CX + 46.0, sy + 11.0)],
        [(TB_CX - 5.0, sy + 5.0), (TB_CX - 18.0, sy + 11.0), (TB_CX - 28.0, sy + 12.0), (TB_CX - 38.0, wy - 1.0)],
    ];
    for (bi, br) in crack_branches.iter().enumerate() {
        let max_seg = (crack_grow * 3.0).ceil() as usize;
        for si in 0..max_seg.min(3) {
            let seg_t = (crack_grow * 3.0 - si as f32).clamp(0.0, 1.0);
            let ax = br[si].0;
            let ay = br[si].1;
            let bx = lerp(ax, br[si + 1].0, seg_t);
            let by = lerp(ay, br[si + 1].1, seg_t);
            // Dark chasm notch
            draw_streak(&mut vfx, ax, ay, bx, by, 1.5 - si as f32 * 0.28, 0.7, 60);
            let magma_c = if crack_cool < 0.35 {
                if bi == 0 && si == 0 { 40 } else { 42 }
            } else if crack_cool < 0.72 {
                44
            } else {
                63
            };
            draw_line(&mut vfx, ax.round() as i32, ay.round() as i32, bx.round() as i32, by.round() as i32, magma_c);
            draw_streak(&mut glow, ax, ay, bx, by, 2.4, 1.4, 44);
        }
    }
    // Tilted basalt lip slabs wedged open at breach mouth (BoF IV pseudo-3D split!)
    if fi >= 2 {
        let lift = clamp01((fi as f32 - 1.5) / 3.0).min(1.0) * (1.0 - clamp01((fi as f32 - 10.0) / 6.0) * 0.45);
        fill_polygon(&mut vfx, &[(TB_CX as i32 - 20, sy as i32 + 5), (TB_CX as i32 - 6, sy as i32 + 5), (TB_CX as i32 - 11, (sy - 5.0 * lift) as i32), (TB_CX as i32 - 23, (sy + 1.0 - 2.0 * lift) as i32)], 28);
        fill_polygon(&mut vfx, &[(TB_CX as i32 + 6, sy as i32 + 5), (TB_CX as i32 + 21, sy as i32 + 5), (TB_CX as i32 + 24, (sy + 1.0 - 2.0 * lift) as i32), (TB_CX as i32 + 12, (sy - 5.0 * lift) as i32)], 29);
        draw_line(&mut vfx, TB_CX as i32 - 11, (sy - 5.0 * lift) as i32, TB_CX as i32 - 6, sy as i32 + 5, 42);
        draw_line(&mut vfx, TB_CX as i32 + 12, (sy - 5.0 * lift) as i32, TB_CX as i32 + 6, sy as i32 + 5, 42);
    }

    // 2. Heavy In the Hunt / Battle Garegga fused `smin` black-brown soot plume + magma bounce!
    if fi >= 2 {
        let st = (fi as f32 - 2.0) / 13.0;
        let spread = 0.85 + st * 1.10;
        let rise = 0.45 + st * 1.25;
        let lobes = [
            (TB_CX, sy - 14.0 * rise, 11.5 + st * 11.0),
            (TB_CX - 18.0 * spread, sy - 7.0 * rise, 9.5 + st * 10.0),
            (TB_CX + 18.0 * spread, sy - 9.0 * rise, 10.0 + st * 9.5),
            (TB_CX - 10.0 * spread, sy - 27.0 * rise, 9.5 + st * 10.5),
            (TB_CX + 12.0 * spread, sy - 29.0 * rise, 9.5 + st * 9.5),
            (TB_CX - 28.0 * spread, sy + 1.0 - 2.0 * rise, 7.5 + st * 7.5),
            (TB_CX + 29.0 * spread, sy - 1.0 * rise, 8.0 + st * 7.5),
        ];
        let er_lvl = if fi >= 10 { (fi as f32 - 9.0) * 0.24 } else { 0.0 };
        render_smin_smoke_plume(
            &mut vfx,
            &lobes,
            8.5,
            &[18, 17, 16, 15, 14, 12],
            if fi <= 9 { Some(43) } else { None },
            if fi <= 10 { Some(45) } else { None },
            sy - 16.0,
            er_lvl,
            613,
            fi as f32 * 0.35,
        );
        // Selective dark soot outline strictly on Tier 2 soot cloud!
        apply_sel_out_if(&mut vfx, 60, 0, |p| (12..=18).contains(&p));
    }

    // 3. BoF IV breach jet & core flash (Tier 3 high-value pop!)
    if fi >= 2 && fi <= 8 {
        let bt = (fi - 2) as f32 / 6.0;
        let jet_h = lerp(42.0, 12.0, bt);
        let jet_w = lerp(18.0, 5.0, bt);
        fill_ellipse_dither(&mut glow, TB_CX, sy - jet_h * 0.22, jet_w * 2.2, jet_h * 0.9, 43, lerp(0.85, 0.25, bt));
        for y in (sy - jet_h).max(4.0) as i32..=(sy + 4.0) as i32 {
            let hr = clamp01((sy + 4.0 - y as f32) / jet_h);
            let hw = jet_w * (1.0 - hr * 0.72) + (hash2(y, fi as i32, 313) - 0.5) * 3.5;
            for x in (TB_CX - hw).round() as i32..=(TB_CX + hw).round() as i32 {
                let d = (x as f32 - TB_CX).abs() / hw.max(1.0);
                let col = if fi <= 3 && d < 0.45 {
                    40
                } else if d < 0.45 && hr < 0.65 {
                    41
                } else if d < 0.75 {
                    42
                } else {
                    44
                };
                if bayer4(x, y) < 1.0 - bt * 0.65 {
                    vfx.set_pixel(x, y, col);
                }
            }
        }
    }

    // 4. Flying basalt rock slabs & tumbling riveted shrapnel (Tier 2!)
    if fi >= 2 {
        let rock_pts = [(-5.0f32, -3.0), (4.0, -4.0), (6.0, 2.0), (-3.0, 4.0)];
        let metal_pts = [(-4.0f32, -1.5), (4.0, -1.5), (4.0, 1.5), (-4.0, 1.5)];
        for i in 0..10 {
            let seed = 919 + i as u32 * 17;
            let dt = (fi as f32 - 2.0) * 0.14;
            let vx = (hash2(i, 1, seed) * 2.0 - 1.0) * 44.0;
            let vy = -38.0 - hash2(i, 2, seed) * 38.0;
            let bx = TB_CX + vx * dt;
            let by = (sy + 1.0) + vy * dt + 0.5 * 82.0 * dt * dt;
            if by > TB_H as f32 - 3.0 {
                continue;
            }
            let rot = dt * (if i % 2 == 0 { 6.5 } else { -7.5 }) + i as f32;
            let sc = 0.55 + hash2(i, 3, seed) * 0.65;
            if i % 3 == 0 {
                draw_rot_poly(&mut vfx, bx, by, &metal_pts, rot, sc, 34);
                draw_rot_poly(&mut vfx, bx, by - 1.0, &[(-2.5, -1.0), (2.5, -1.0), (2.5, 0.2), (-2.5, 0.2)], rot, sc, 35);
            } else {
                draw_rot_poly(&mut vfx, bx, by, &rock_pts, rot, sc, 28);
                draw_rot_poly(&mut vfx, bx - 1.0, by - 1.0, &[(-4.0, -2.5), (3.0, -3.0), (1.0, 0.5), (-2.5, 1.0)], rot, sc, 30);
            }
        }
    }

    // 5. In the Hunt glassy specular underwater bubbles strictly in basin + surface spray!
    let bubble_base = if fi >= 3 { 15 } else { 6 };
    for i in 0..bubble_base {
        let seed = 421 + i as u32 * 23;
        let life = (fi as f32 * 0.13 + hash2(i, 1, seed)) % 1.0;
        let bx = (16.0 + hash2(i, 2, seed) * (TB_W as f32 - 32.0)) + (life * TAU + i as f32).sin() * 2.5;
        let by = (TB_H as f32 - 3.0) - life * 22.0;
        let r = if i % 4 == 0 { 4 } else if i % 3 == 0 { 3 } else if i % 2 == 0 { 2 } else { 1 };
        if by >= wy - 1.0 {
            draw_bubble(&mut vfx, bx.round() as i32, by.round() as i32, r, 53, 51, 49, 48);
        }
    }
    if fi >= 4 && fi <= 10 {
        for i in 0..6 {
            let side = if i % 2 == 0 { -1.0 } else { 1.0 };
            let st = (fi - 4) as f32 / 6.0;
            let sx = TB_CX + side * (22.0 + st * 28.0 + (i as f32) * 3.5);
            let sy = wy - (st * (1.0 - st) * 34.0);
            draw_bubble(&mut vfx, sx.round() as i32, sy.round() as i32, if st < 0.5 { 2 } else { 1 }, 53, 51, 49, 48);
        }
    }

    // 6. DoDonPachi 3-Tier Readability Hazard Bullets popping cleanly over mid-tone soot!
    if fi >= 4 && fi <= 13 {
        let ht = (fi - 4) as f32 / 9.0;
        for i in 0..5 {
            let ang = -PI * 0.88 + i as f32 * (PI * 0.76 / 4.0);
            let dist = lerp(8.0, 44.0, ht);
            let hx = (TB_CX + ang.cos() * dist).round() as i32;
            let hy = (sy - 14.0 + ang.sin() * dist * 0.72).round() as i32;
            let is_pink = i % 2 == 0;
            fill_circle(&mut vfx, hx, hy, 2, if is_pink { 56 } else { 58 });
            vfx.set_pixel(hx, hy, if is_pink { 54 } else { 57 });
            vfx.set_pixel(hx - 1, hy - 1, 47);
            draw_circle(&mut vfx, hx, hy, 3, 60);
        }
    }

    Ok((vfx, glow))
}

// ===========================================================================
// STAGE 6: Warped Laser Beam & Chain Explosions
// (Gunstar Heroes / Alien Soldier Treasure MD + Mega Man Zero)
// 160x96, 14 keyframes, 64 colors (High-contrast neon + sine-warped beam + 1t white boss flash!)
// ===========================================================================

const TL_W: u32 = 160;
const TL_H: u32 = 96;
const TL_BEAM_Y: f32 = 48.0;
const TL_MUZZLE_X: f32 = 24.0;
const TL_TARGET_X: f32 = 128.0;

const TL_NEON_HEX: [&str; 64] = [
    "#060712",
    // 1..=11: Industrial bulkhead (Shadow/Highlight slate)
    "#0d101f", "#14192e", "#1d243f", "#273154", "#35426b", "#465585",
    "#191b2b", "#292c40", "#3d4159", "#575c78", "#757b99",
    // 12..=23: Neon Cyan-White Laser Core
    "#ffffff", "#e5ffff", "#99fbff", "#3deeff", "#0ac7f5", "#098be0", "#1150b8", "#1a2880", "#1b1652", "#120e33", "#0a081f", "#060512",
    // 24..=33: Electric Magenta Warp Envelope & Racing Rings
    "#fff0fb", "#ff99e8", "#ff3dce", "#d4129c", "#940d73", "#630a52", "#400838", "#290624", "#1a0418", "#10030f",
    // 34..=45: Chain Explosion Gold/Orange/Smoke
    "#fffef0", "#fff099", "#ffce38", "#ff8b1c", "#eb461a", "#b81d2b", "#7d1633", "#521233", "#361029", "#240b1f", "#5e4e6e", "#362b42",
    // 46..=53: Boss turret metal & white flash ramp
    "#f0f4ff", "#c4cbe0", "#8e96b0", "#5f6780", "#3e455c", "#262c3d", "#161a26", "#ffffff",
    // 54..=59: High-contrast spark needles
    "#ffffff", "#9efbff", "#ff94e3", "#ffea70", "#59c4ff", "#ff4fc7",
    // 60..=63: Ink & hazard yellow-black
    "#05040a", "#ffd12e", "#1c161f", "#8a6815",
];

const TL_SOLAR_HEX: [&str; 64] = [
    "#0a060e",
    "#140d1c", "#1f1529", "#2b1e38", "#3b2a4a", "#4e3961", "#644b7a",
    "#1f1724", "#302336", "#45344d", "#5e4966", "#7a6282",
    // Solar Gold Core
    "#ffffff", "#fffbe0", "#ffea91", "#ffd038", "#ff9f1a", "#eb6817", "#c2371d", "#8a1b24", "#591022", "#360a1a", "#210612", "#12030b",
    // Crimson-Violet outer warp
    "#fff0f5", "#ff9ec2", "#ff457f", "#d41957", "#961142", "#630d31", "#400923", "#290618", "#1a0411", "#10020a",
    // Chain blast teal/cyan contrast!
    "#f2ffff", "#b5fff6", "#5ef2e6", "#21cad9", "#1291bd", "#125d94", "#143866", "#132245", "#0f172e", "#0a0e1f", "#4c5c70", "#293342",
    // Boss turret
    "#fff7ed", "#d9c9bd", "#a39187", "#70605a", "#473b3a", "#2b2324", "#1a1416", "#ffffff",
    // Sparks
    "#ffffff", "#ffeb8a", "#ff8ab5", "#7af7eb", "#ffa142", "#3bd9ed",
    // Ink & hazard
    "#080408", "#ffd447", "#1f1714", "#8a5a18",
];

const TL_LIME_HEX: [&str; 64] = [
    "#060a0e",
    "#0e161f", "#15212e", "#1d2e40", "#273e54", "#34516b", "#456885",
    "#182124", "#263338", "#394a52", "#50666e", "#6c858f",
    // Plasma Lime Core
    "#ffffff", "#f2ffdb", "#ceff85", "#86f547", "#36db54", "#14ad60", "#107a5c", "#124d4f", "#122f38", "#0d1f26", "#09141a", "#050c10",
    // Electric Cobalt-Cyan outer warp
    "#eef8ff", "#9cd8ff", "#42aaff", "#1676d9", "#134ca6", "#133075", "#112052", "#0c1538", "#080e24", "#050917",
    // Chain blast orange/gold
    "#fffef0", "#ffea99", "#ffc638", "#ff811a", "#e83f1c", "#b01e2f", "#731632", "#4a112b", "#300d21", "#1f0817", "#525866", "#2c313d",
    // Boss turret
    "#edf7f2", "#bad1c9", "#819e96", "#546e69", "#364a48", "#212e2e", "#131c1c", "#ffffff",
    // Sparks
    "#ffffff", "#ccff85", "#70c9ff", "#ffd459", "#4ef295", "#4ca0ff",
    // Ink & hazard
    "#040808", "#a8ff47", "#141c17", "#487a1a",
];

fn build_treasure_bg(pal: &Palette) -> Result<IndexedCanvas, String> {
    let mut c = IndexedCanvas::new(TL_W, TL_H, pal.clone(), 0)?;
    let w = TL_W as i32;
    let h = TL_H as i32;
    // Recessed industrial wall plating
    fill_rect(&mut c, 0, 0, TL_W as i32, TL_H as i32, 1);
    for y in (12..h).step_by(24) {
        fill_rect(&mut c, 0, y, TL_W as i32, 2, 2);
        draw_line(&mut c, 0, y + 2, w - 1, y + 2, 0);
    }
    for x in (16..w).step_by(32) {
        fill_rect(&mut c, x, 0, 2, TL_H as i32, 2);
        draw_line(&mut c, x + 2, 0, x + 2, h - 1, 0);
    }
    // Top & bottom hazard bulkhead girders
    fill_rect(&mut c, 0, 0, TL_W as i32, 10, 7);
    fill_rect(&mut c, 0, h - 10, TL_W as i32, 10, 7);
    draw_line(&mut c, 0, 10, w - 1, 10, 10);
    draw_line(&mut c, 0, h - 11, w - 1, h - 11, 10);
    for x in (0..w).step_by(12) {
        for dx in 0..5 {
            draw_line(&mut c, x + dx, 2, x + dx + 3, 7, 63);
            draw_line(&mut c, x + dx, h - 8, x + dx + 3, h - 3, 63);
        }
    }
    // Left plasma emitter turret base
    fill_rect(&mut c, 0, 28, 16, 40, 8);
    fill_rect(&mut c, 12, 36, 12, 24, 9);
    draw_line(&mut c, 0, 28, 15, 28, 11);
    draw_line(&mut c, 12, 36, 23, 36, 11);
    fill_rect(&mut c, 21, 41, 4, 14, 10);
    Ok(c)
}

fn render_treasure_target(pal: &Palette, fi: usize) -> Result<IndexedCanvas, String> {
    let mut t = IndexedCanvas::new(TL_W, TL_H, pal.clone(), 0)?;
    // 1-tick solid white flash silhouette on impact frames F04, F07, F10!
    let white_flash = fi == 3 || fi == 6 || fi == 9;
    let shake = if fi >= 3 && fi <= 10 {
        if fi % 2 == 0 { 2 } else { -2 }
    } else {
        0
    };
    let bx = TL_TARGET_X as i32 + shake;
    let by = TL_BEAM_Y as i32;
    let c_dark = if white_flash { 53 } else { 51 };
    let c_mid = if white_flash { 53 } else { 49 };
    let c_hi = if white_flash { 53 } else { 47 };
    let c_core = if white_flash { 53 } else { 26 };

    fill_polygon(&mut t, &[(bx, by - 28), (bx + 26, by - 22), (bx + 26, by + 22), (bx, by + 28), (bx - 8, by + 16), (bx - 8, by - 16)], c_mid);
    fill_rect(&mut t, bx + 4, by - 22, 18, 44, c_dark);
    fill_rect(&mut t, bx - 5, by - 12, 12, 24, c_hi);
    // Glowing armor core eye
    fill_circle(&mut t, bx + 4, by, 7, if white_flash { 53 } else { 28 });
    fill_circle(&mut t, bx + 4, by, 4, c_core);
    if !white_flash {
        t.set_pixel(bx + 2, by - 2, 24);
    }
    apply_sel_out_if(&mut t, 60, 0, |p| (46..=53).contains(&p) || p == 26 || p == 28);
    Ok(t)
}

fn render_treasure_frame(pal: &Palette, fi: usize) -> Result<(IndexedCanvas, IndexedCanvas), String> {
    let mut vfx = IndexedCanvas::new(TL_W, TL_H, pal.clone(), 0)?;
    let mut glow = IndexedCanvas::new(TL_W, TL_H, pal.clone(), 0)?;

    // F01..=F03: Charge gather + hairline pilot beam!
    if fi <= 2 {
        let ct = fi as f32 / 2.0;
        let r = lerp(18.0, 7.0, ct);
        fill_ellipse_dither(&mut glow, TL_MUZZLE_X, TL_BEAM_Y, r * 1.9, r * 1.9, 17, 0.7);
        stroke_ellipse_band(&mut vfx, TL_MUZZLE_X, TL_BEAM_Y, r, r, 1.5, 15, 1.0, fi as i32);
        fill_ellipse_idx(&mut vfx, TL_MUZZLE_X, TL_BEAM_Y, lerp(3.0, 8.0, ct), lerp(3.0, 8.0, ct), 12);
        // Pilot laser lock-on dotted beam
        for x in (TL_MUZZLE_X as i32 + 4)..(TL_TARGET_X as i32 - 8) {
            if (x + fi as i32 * 3) % 4 < 2 {
                vfx.set_pixel(x, TL_BEAM_Y as i32, if fi == 2 { 12 } else { 14 });
            }
        }
        return Ok((vfx, glow));
    }

    // F04..=F10: Full Alien Soldier sine-warped beam + racing rings + staggered chain blasts!
    let active = fi <= 9;
    let taper = match fi {
        3 => 1.0,
        4..=6 => 1.15,
        7 => 0.92,
        8 => 0.65,
        9 => 0.36,
        _ => 0.0,
    };

    if active {
        let x_start = TL_MUZZLE_X as i32 - 2;
        let x_end = TL_TARGET_X as i32 - 2;
        for x in x_start..=x_end {
            let xt = (x - x_start) as f32 / (x_end - x_start).max(1) as f32;
            // Dual-sine Treasure plasma warp!
            let warp = (xt * 14.0 - fi as f32 * 2.1).sin() * 3.2 * taper
                + (xt * 27.0 + fi as f32 * 3.4).cos() * 1.4 * taper;
            let hw = (11.0 * taper + warp.abs() * 0.95).max(2.0);
            let outer_hw = hw + 6.0 * taper;
            let cy = TL_BEAM_Y + warp * 0.35;

            for y in (cy - outer_hw - 1.0).max(0.0) as i32..=(cy + outer_hw + 1.0).min(TL_H as f32 - 1.0) as i32 {
                let d = (y as f32 + 0.5 - cy).abs();
                if d <= outer_hw {
                    if bayer4(x, y) < (1.0 - d / outer_hw) * 0.72 * taper.min(1.0) {
                        glow.set_pixel(x, y, if d < hw * 0.6 { 15 } else { 26 });
                    }
                }
                if d <= hw {
                    let frac = d / hw;
                    let col = if fi == 3 && frac < 0.75 {
                        12
                    } else if frac < 0.30 {
                        12
                    } else if frac < 0.50 {
                        13
                    } else if frac < 0.68 {
                        15
                    } else if frac < 0.84 {
                        25
                    } else {
                        26
                    };
                    vfx.set_pixel(x, y, col);
                }
            }
        }

        // Racing diagonal energy rings streaking left -> right along beam axis!
        for r in 0..3 {
            let rt = ((fi as f32 * 0.31) + r as f32 * 0.33) % 1.0;
            let rx_pos = lerp(TL_MUZZLE_X + 6.0, TL_TARGET_X - 8.0, rt);
            stroke_rot_ellipse_arc(&mut vfx, rx_pos, TL_BEAM_Y, 5.5, 16.5 * taper, 0.22, -PI * 0.7, PI * 0.7, 2.0, 24, false, fi as i32);
            stroke_rot_ellipse_arc(&mut vfx, rx_pos, TL_BEAM_Y, 4.0, 14.0 * taper, 0.22, -PI * 0.6, PI * 0.6, 1.2, 12, false, fi as i32);
        }

        // Muzzle flare cone + recoil thruster shock rings behind emitter!
        fill_ellipse_idx(&mut vfx, TL_MUZZLE_X + 1.0, TL_BEAM_Y, 10.0 * taper, 17.0 * taper, 15);
        fill_ellipse_idx(&mut vfx, TL_MUZZLE_X + 2.0, TL_BEAM_Y, 6.0 * taper, 11.0 * taper, 12);
        stroke_rot_ellipse_arc(&mut vfx, TL_MUZZLE_X - 5.0, TL_BEAM_Y, 4.0, 20.0 * taper, 0.0, -PI * 0.7, PI * 0.7, 1.8, 25, false, fi as i32);
    }

    // Beam fracture phase (F11..=F12): hot cracking neon beads!
    if fi == 10 || fi == 11 {
        draw_jagged_bolt(&mut vfx, TL_MUZZLE_X, TL_BEAM_Y, TL_TARGET_X - 6.0, TL_BEAM_Y, 10, 8.0, 901 + fi as u32, 12, 26);
    }

    // Staggered arcade Chain Explosions with jagged multi-lobe `smin` crowns!
    let blasts: [(usize, f32, f32, f32); 4] = [
        (3, TL_TARGET_X - 4.0, TL_BEAM_Y, 20.0),
        (5, TL_TARGET_X + 10.0, TL_BEAM_Y - 14.0, 16.0),
        (7, TL_TARGET_X + 8.0, TL_BEAM_Y + 13.0, 18.0),
        (9, TL_TARGET_X + 14.0, TL_BEAM_Y - 2.0, 21.0),
    ];
    for &(start, bx, by, max_r) in &blasts {
        if fi >= start && fi <= start + 4 {
            let bt = (fi - start) as f32 / 4.0;
            let r = lerp(max_r * 0.50, max_r, bt.powf(0.58));
            fill_ellipse_dither(&mut glow, bx, by, r * 1.45, r * 1.45, 37, lerp(0.85, 0.2, bt));
            if bt <= 0.5 {
                let lobes = [
                    (bx, by, r * 0.62),
                    (bx - r * 0.38, by - r * 0.28, r * 0.48),
                    (bx + r * 0.36, by - r * 0.22, r * 0.45),
                    (bx - r * 0.24, by + r * 0.38, r * 0.44),
                    (bx + r * 0.30, by + r * 0.32, r * 0.46),
                ];
                render_smin_smoke_plume(&mut vfx, &lobes, 5.5, &[34, 35, 36, 37, 38, 39], None, None, 999.0, bt * 0.22, 811 + start as u32, fi as f32 * 0.5);
                draw_spike(&mut vfx, bx, by, 0.4 + fi as f32 * 0.5, r * 1.15, 2.5, r * 0.9, 34);
                draw_spike(&mut vfx, bx, by, 1.9 + fi as f32 * 0.5, r * 1.05, 2.2, r * 0.8, 34);
            } else {
                // Hollowed neon-rimmed blast dissipation ring + drifting smoke puff!
                let fade = lerp(0.95, 0.32, (bt - 0.5) * 2.0);
                stroke_ellipse_band(&mut vfx, bx, by, r, r, lerp(4.0, 1.2, (bt - 0.5) * 2.0), 37, fade, fi as i32);
                stroke_ellipse_band(&mut vfx, bx, by, r * 0.70, r * 0.70, 1.4, 35, fade * 0.85, fi as i32);
            }
        }
    }

    // Backlash spark needles shooting back from target
    if fi >= 3 && fi <= 11 {
        for s in 0..8 {
            let ang = PI + (hash2(s, fi as i32, 307) * 2.0 - 1.0) * 1.15;
            let d0 = 6.0 + hash2(s, fi as i32, 617) * 26.0;
            let len = 5.0 + hash2(s, 3, 419) * 11.0;
            let x0 = TL_TARGET_X - 4.0 + ang.cos() * d0;
            let y0 = TL_BEAM_Y + ang.sin() * d0;
            let x1 = x0 + ang.cos() * len;
            let y1 = y0 + ang.sin() * len;
            draw_streak(&mut vfx, x0, y0, x1, y1, 1.4, 0.2, if s % 2 == 0 { 54 } else { 56 });
        }
    }

    Ok((vfx, glow))
}

// ===========================================================================
// Offline Interactive HTML Viewer Generator (64-color + LUT + Cycling + Heatmap!)
// ===========================================================================

fn write_html_viewer(manifest_json: &str) -> Result<(), String> {
    let html = format!(
        r##"<!DOCTYPE html>
<html lang="ko">
<head>
<meta charset="utf-8">
<meta name="viewport" content="width=device-width,initial-scale=1">
<title>dotforge — 64색 고전 도트 VFX 6대 레퍼런스 학습실</title>
<style>
*{{box-sizing:border-box}}
body{{margin:0;background:#0d1018;color:#e6eaf2;font:14px/1.5 system-ui,-apple-system,"Segoe UI",sans-serif}}
main{{max-width:1180px;margin:0 auto;padding:18px 20px 36px}}
header{{display:flex;justify-content:space-between;align-items:flex-end;gap:14px;flex-wrap:wrap;margin-bottom:14px}}
header small{{color:#6ce5f5;letter-spacing:.12em;font-weight:700;font-size:11px}}
h1{{margin:2px 0 0;font-size:21px}}
.tabs{{display:flex;gap:6px;flex-wrap:wrap}}
button,select{{background:#182032;color:#e6eaf2;border:1px solid #303d59;border-radius:7px;padding:6px 11px;font:inherit;font-size:13px;cursor:pointer}}
button:hover{{border-color:#6ce5f5}}
button.active{{background:#6ce5f5;color:#0b1018;border-color:#6ce5f5;font-weight:700}}
.card{{background:#131926;border:1px solid #29334a;border-radius:12px;margin:12px 0;overflow:hidden}}
.bar{{display:flex;justify-content:space-between;align-items:center;gap:10px;flex-wrap:wrap;padding:10px 14px;border-bottom:1px solid #222b3d;background:#0f1420}}
.bar.foot{{border-bottom:0;border-top:1px solid #222b3d}}
.stage-wrap{{display:flex;justify-content:center;align-items:center;min-height:340px;padding:18px;background:#0a0d14;gap:22px;flex-wrap:wrap}}
canvas.px{{image-rendering:pixelated;image-rendering:crisp-edges;border:1px solid #2b354a;background:#0a0d14}}
.chk{{display:inline-flex;gap:6px;align-items:center;white-space:nowrap;font-size:13px;color:#c9d2e3;cursor:pointer}}
input[type=range]{{flex:1;min-width:140px;accent-color:#6ce5f5}}
output,b.mono{{font:700 13px monospace;color:#8cf2ff}}
.pals{{display:grid;grid-template-columns:repeat(16,1fr);gap:3px;padding:10px 14px}}
.sw{{aspect-ratio:1.35;border-radius:3px;border:1px solid rgba(255,255,255,.15);position:relative;cursor:help}}
.sw.tr{{background:repeating-conic-gradient(#262d3d 0% 25%,#181d29 0% 50%) 0 0/8px 8px}}
.sw.cyc{{outline:2px solid #ffd859;outline-offset:-1px}}
.sw span{{position:absolute;bottom:1px;right:2px;font:700 8px monospace;text-shadow:0 1px 2px #000;color:#fff}}
#strip{{display:flex;gap:4px;padding:10px 14px;overflow-x:auto}}
.th{{flex:0 0 auto;border:2px solid #263046;border-radius:6px;background:#0d1018;cursor:pointer;padding:2px;text-align:center}}
.th.cur{{border-color:#6ce5f5}}
.th canvas{{display:block;image-rendering:pixelated}}
.th em{{display:block;font:normal 10px monospace;color:#93a1bc;margin-top:2px}}
.note{{padding:10px 14px;color:#b8c4d9;font-size:13px}}
.badge{{display:inline-block;padding:2px 8px;border-radius:99px;font:700 11px monospace;background:#1a3d33;color:#7ef0b3;margin-left:6px}}
.badge.warn{{background:#3b321a;color:#ffd866}}
#curve{{display:block;width:100%;height:88px;cursor:crosshair}}
.controls-row{{display:flex;gap:9px;align-items:center;flex-wrap:wrap}}
.legend{{font:11px monospace;color:#9eb0cf;padding:0 14px 10px}}
</style>
</head>
<body>
<main>
  <header>
    <div>
      <small>DOTFORGE / 64-COLOR INDEXED PIPELINE · NO ALPHA BLENDING</small>
      <h1>64색 고전 도트 VFX 6대 레퍼런스 학습실</h1>
    </div>
    <div class="tabs" id="tabs"></div>
  </header>

  <section class="card">
    <div class="bar">
      <div><b class="mono" id="title"></b><span class="badge" id="pass">64색 검증</span></div>
      <div class="controls-row" id="opts"></div>
    </div>
    <div class="stage-wrap" id="stageWrap"></div>
    <div class="bar foot">
      <div class="controls-row">
        <button id="play">일시정지</button>
        <button id="prev">◀</button>
        <button id="next">▶</button>
        <select id="rate">
          <option value="1">1×</option>
          <option value="0.5" selected>½×</option>
          <option value="0.25">¼×</option>
        </select>
        <select id="zoom">
          <option value="2">2×</option>
          <option value="3" selected>3×</option>
          <option value="4">4×</option>
        </select>
      </div>
      <input type="range" id="seek" min="0" value="0">
      <output id="clock"></output>
    </div>
  </section>

  <section class="card">
    <div class="bar"><b class="mono">64색 인덱스 팔레트 구조 (0..63 · 4×16)</b><output id="palLabel"></output></div>
    <div class="pals" id="pals"></div>
    <div class="legend" id="palLegend"></div>
    <div class="note" id="desc"></div>
  </section>

  <section class="card">
    <div class="bar"><b class="mono">활성 픽셀 면적 &amp; 프레임 타이밍 (클릭해 점프)</b><output id="metrics"></output></div>
    <canvas id="curve" width="960" height="88"></canvas>
    <div id="strip"></div>
  </section>
</main>
<script>
const DATA = {manifest_json};
const ALPH = "0123456789ABCDEFGHIJKLMNOPQRSTUVWXYZabcdefghijklmnopqrstuvwxyz-_";
const ALPH_MAP = new Uint8Array(128);
for (let i = 0; i < 64; i++) ALPH_MAP[ALPH.charCodeAt(i)] = i;
const $ = id => document.getElementById(id);

function decodeRLE64(str, len) {{
  const out = new Uint8Array(len);
  let p = 0;
  const parts = str.split(',');
  for (let i = 0; i < parts.length; i++) {{
    const tok = parts[i];
    if (!tok) continue;
    const v = ALPH_MAP[tok.charCodeAt(0)];
    const cnt = tok.length > 1 ? parseInt(tok.slice(1), 10) : 1;
    out.fill(v, p, p + cnt);
    p += cnt;
  }}
  return out;
}}

function decodeLUT(str) {{
  const out = new Uint8Array(str.length);
  for (let i = 0; i < str.length; i++) out[i] = ALPH_MAP[str.charCodeAt(i)];
  return out;
}}

function hexToRgb(h) {{
  if (h === 'transparent') return [0,0,0,0];
  return [parseInt(h.slice(1,3),16), parseInt(h.slice(3,5),16), parseInt(h.slice(5,7),16), 255];
}}

function luma(rgb) {{
  return (0.299 * rgb[0] + 0.587 * rgb[1] + 0.114 * rgb[2]) / 255;
}}

for (const st of DATA.stages) {{
  const len = st.w * st.h;
  st._vfx = st.frames.map(f => decodeRLE64(f.vfx, len));
  st._glow = st.frames.map(f => decodeRLE64(f.glow, len));
  if (st.bg_levels) st._bgs = st.bg_levels.map(r => decodeRLE64(r, len));
  if (st.bg_static) st._bgStatic = decodeRLE64(st.bg_static, len);
  if (st.actor_frames) st._actors = st.actor_frames.map(r => decodeRLE64(r, len));
  st._lut = st.lut_add ? decodeLUT(st.lut_add) : null;
  st._lutTint = st.lut_tint ? decodeLUT(st.lut_tint) : null;
  st._starts = [0];
  for (const f of st.frames) st._starts.push(st._starts[st._starts.length - 1] + f.hold);
  st._total = st._starts[st._starts.length - 1];
}}

let stageIdx = 0;
let palIdx = 0;
let compareSwaps = false;
let showBg = true;
let showActor = true;
let showGlow = true;
let showVfx = true;
let useLut = true;
let enableCycle = true;
let heatmapMode = false;
let time = 0;
let playing = true;
let lastTs = 0;
let curFrame = 0;

function curStage() {{ return DATA.stages[stageIdx]; }}

function applyCycling(st, baseRgb, tickInt) {{
  if (!enableCycle || !st.cycles || !st.cycles.length) return baseRgb;
  const out = baseRgb.slice();
  for (const cyc of st.cycles) {{
    const len = cyc.end - cyc.start + 1;
    const shift = Math.floor(tickInt / cyc.speed) % len;
    for (let i = 0; i < len; i++) {{
      const src = cyc.forward ? (i + len - shift) % len : (i + shift) % len;
      out[cyc.start + i] = baseRgb[cyc.start + src];
    }}
  }}
  return out;
}}

function drawIndexed(canvas, st, palHexes, frameI, tickInt) {{
  const ctx = canvas.getContext('2d');
  const img = ctx.createImageData(st.w, st.h);
  const d = img.data;
  const baseRgb = palHexes.map(hexToRgb);
  const rgb = applyCycling(st, baseRgb, tickInt);
  const len = st.w * st.h;
  const vfx = st._vfx[frameI];
  const glow = st._glow[frameI];
  const fm = st.frames[frameI];
  const bg = (showBg && st._bgs) ? st._bgs[fm.bg_level || 0]
           : (showBg && st._bgStatic) ? st._bgStatic : null;
  const actor = (showActor && st._actors) ? st._actors[frameI] : null;
  const lut = st._lut;
  const lutTint = st._lutTint;

  for (let i = 0; i < len; i++) {{
    let idx = bg ? bg[i] : 0;
    let hasPx = bg !== null;
    if (actor && actor[i] !== 0) {{ idx = actor[i]; hasPx = true; }}
    if (showGlow && glow[i] !== 0) {{
      if (useLut && hasPx && lut) {{
        // Use tint LUT on gothic ghost range (37..44), add LUT elsewhere!
        if (st.id === 'gothic_sigil' && glow[i] >= 37 && glow[i] <= 44 && lutTint) {{
          idx = lutTint[idx * 64 + glow[i]];
        }} else {{
          idx = lut[idx * 64 + glow[i]];
        }}
      }} else {{
        idx = glow[i];
      }}
      hasPx = true;
    }}
    if (showVfx && vfx[i] !== 0) {{ idx = vfx[i]; hasPx = true; }}

    const o = i * 4;
    if (hasPx) {{
      let c = rgb[idx];
      if (heatmapMode) {{
        const y = luma(c);
        c = y < 0.30 ? [28, 48, 108, 255] : y < 0.65 ? [142, 134, 128, 255] : [255, 224, 92, 255];
      }}
      d[o] = c[0]; d[o+1] = c[1]; d[o+2] = c[2]; d[o+3] = 255;
    }} else {{
      const x = i % st.w, y = (i / st.w) | 0;
      const ch = (((x >> 2) + (y >> 2)) & 1) ? 30 : 20;
      d[o] = ch; d[o+1] = ch + 4; d[o+2] = ch + 10; d[o+3] = 255;
    }}
  }}
  ctx.putImageData(img, 0, 0);
}}

function rebuildStage() {{
  const st = curStage();
  palIdx = Math.min(palIdx, st.palettes.length - 1);
  compareSwaps = false;
  $('tabs').innerHTML = DATA.stages.map((s,i) =>
    `<button class="${{i===stageIdx?'active':''}}" data-i="${{i}}">${{s.short}}</button>`
  ).join('');
  $('tabs').querySelectorAll('button').forEach(b => b.onclick = () => {{
    stageIdx = +b.dataset.i; time = 0; palIdx = 0; heatmapMode = false; rebuildStage(); render();
  }});

  const optsEl = $('opts');
  optsEl.innerHTML = '';
  if (st.palettes.length > 1) {{
    const sel = document.createElement('select');
    st.palettes.forEach((p,i) => {{
      const o = document.createElement('option');
      o.value = i; o.textContent = p.name; if (i === palIdx) o.selected = true;
      sel.appendChild(o);
    }});
    sel.onchange = () => {{ palIdx = +sel.value; rebuildPaletteBar(); rebuildStrip(); render(); }};
    optsEl.appendChild(sel);
  }}
  const mkChk = (label, checked, onChange) => {{
    const l = document.createElement('label'); l.className = 'chk';
    const cb = document.createElement('input'); cb.type = 'checkbox'; cb.checked = checked;
    cb.onchange = () => {{ onChange(cb.checked); render(); rebuildStrip(); }};
    l.appendChild(cb); l.append(label); optsEl.appendChild(l);
  }};
  if (st.palettes.length > 1) mkChk('3팔레트 비교', compareSwaps, v => {{ compareSwaps = v; buildCanvases(); }});
  mkChk('배경', showBg, v => showBg = v);
  if (st.actor_frames) mkChk('실루엣', showActor, v => showActor = v);
  mkChk('발광/잔상', showGlow, v => showGlow = v);
  mkChk('LUT 합성', useLut, v => useLut = v);
  mkChk('VFX 코어', showVfx, v => showVfx = v);
  if (st.cycles && st.cycles.length) mkChk('Color Cycling', enableCycle, v => enableCycle = v);
  mkChk('3계층 명도', heatmapMode, v => heatmapMode = v);

  $('title').textContent = `${{st.label}}  (${{st.w}}×${{st.h}} · ${{st.frames.length}}키프레임 · ${{st._total}}틱)`;
  $('pass').textContent = `${{st.unique_colors}}색 / 상한 64 · GIF ${{(st.gif_pass?'PASS':'CHECK')}}`;
  $('pass').className = st.gif_pass ? 'badge' : 'badge warn';
  $('desc').textContent = st.notes;
  $('palLegend').textContent = st.pal_legend;
  $('seek').max = st._total - 1;
  buildCanvases();
  rebuildPaletteBar();
  rebuildStrip();
  drawCurve();
}}

function buildCanvases() {{
  const st = curStage();
  const wrap = $('stageWrap');
  wrap.innerHTML = '';
  const z = +$('zoom').value;
  const list = compareSwaps ? st.palettes : [st.palettes[palIdx]];
  for (let i = 0; i < list.length; i++) {{
    const box = document.createElement('div');
    box.style.textAlign = 'center';
    const cv = document.createElement('canvas');
    cv.className = 'px'; cv.width = st.w; cv.height = st.h;
    const sc = compareSwaps ? Math.min(z, 2) : z;
    cv.style.width = (st.w * sc) + 'px'; cv.style.height = (st.h * sc) + 'px';
    cv.dataset.pal = compareSwaps ? i : palIdx;
    box.appendChild(cv);
    if (list.length > 1) {{
      const cap = document.createElement('div');
      cap.style.cssText = 'font:700 12px monospace;color:#8cf2ff;margin-top:6px';
      cap.textContent = list[i].name;
      box.appendChild(cap);
    }}
    wrap.appendChild(box);
  }}
}}

function rebuildPaletteBar() {{
  const st = curStage();
  const pal = st.palettes[palIdx];
  const cycSet = new Set();
  if (st.cycles) for (const c of st.cycles) for (let k = c.start; k <= c.end; k++) cycSet.add(k);
  $('palLabel').textContent = `${{pal.name}} · 동일 인덱스 즉시 스왑` + (cycSet.size ? ' · 금색 테두리 = Cycling 뱅크' : '');
  $('pals').innerHTML = pal.colors.map((h, i) =>
    `<div class="sw ${{h==='transparent'?'tr':''}} ${{cycSet.has(i)?'cyc':''}}" title="idx ${{i}}: ${{h}}" style="${{h==='transparent'?'':`background:${{h}}`}}"><span>${{i}}</span></div>`
  ).join('');
}}

function rebuildStrip() {{
  const st = curStage();
  const pal = st.palettes[palIdx];
  const strip = $('strip');
  strip.innerHTML = '';
  st.frames.forEach((f, i) => {{
    const el = document.createElement('div');
    el.className = 'th' + (i === curFrame ? ' cur' : '');
    const cv = document.createElement('canvas');
    cv.width = st.w; cv.height = st.h;
    const sc = Math.min(1, 74 / st.w);
    cv.style.width = Math.round(st.w * sc) + 'px';
    cv.style.height = Math.round(st.h * sc) + 'px';
    drawIndexed(cv, st, pal.colors, i, st._starts[i]);
    const em = document.createElement('em');
    em.textContent = `F${{String(i+1).padStart(2,'0')}}·${{f.hold}}t`;
    el.appendChild(cv); el.appendChild(em);
    el.onclick = () => {{ time = st._starts[i]; playing = false; $('play').textContent = '재생'; render(); }};
    strip.appendChild(el);
  }});
}}

function drawCurve() {{
  const st = curStage();
  const cv = $('curve'), ctx = cv.getContext('2d');
  const W = cv.width, H = cv.height;
  ctx.fillStyle = '#0d111a'; ctx.fillRect(0, 0, W, H);
  const maxPx = Math.max(1, ...st.frames.map(f => f.active_px));
  for (let i = 0; i < st.frames.length; i++) {{
    const f = st.frames[i];
    const x0 = st._starts[i] / st._total * W;
    const x1 = st._starts[i+1] / st._total * W;
    if (f.bg_level) {{
      ctx.fillStyle = f.bg_level === 2 ? 'rgba(130,90,255,.18)' : 'rgba(90,170,255,.10)';
      ctx.fillRect(x0, 0, x1 - x0, H);
    }}
    const bh = (f.active_px / maxPx) * (H - 22);
    ctx.fillStyle = i === curFrame ? '#ffd859' : '#32b8e6';
    ctx.fillRect(x0 + 1, H - 14 - bh, Math.max(2, x1 - x0 - 2), bh);
    ctx.fillStyle = '#9aa8c4'; ctx.font = '10px monospace';
    ctx.fillText('F' + (i+1), x0 + 3, H - 3);
  }}
  const px = (Math.floor(time) / st._total) * W;
  ctx.fillStyle = '#fff'; ctx.fillRect(px, 0, 2, H);
}}

function render() {{
  const st = curStage();
  const tInt = Math.floor(time) % st._total;
  let fi = 0;
  for (let i = 0; i < st.frames.length; i++) {{
    if (tInt >= st._starts[i] && tInt < st._starts[i+1]) {{ fi = i; break; }}
  }}
  curFrame = fi;
  const f = st.frames[fi];
  $('stageWrap').querySelectorAll('canvas').forEach(cv => {{
    const p = st.palettes[+cv.dataset.pal];
    drawIndexed(cv, st, p.colors, fi, tInt);
  }});
  $('clock').textContent = `F${{String(fi+1).padStart(2,'0')}} (${{f.phase}}) · ${{tInt}}/${{st._total}}T`;
  $('metrics').textContent = `활성 ${{f.active_px}}px · 유지 ${{f.hold}}틱` + (f.bg_level ? ` · BG Lv.${{f.bg_level}}` : '') + (useLut ? ' · LUT' : ' · OPAQUE');
  $('seek').value = tInt;
  $('strip').querySelectorAll('.th').forEach((el,i) => el.classList.toggle('cur', i === fi));
  drawCurve();
}}

$('play').onclick = () => {{ playing = !playing; $('play').textContent = playing ? '일시정지' : '재생'; }};
$('prev').onclick = () => {{ const st = curStage(); playing = false; $('play').textContent = '재생'; time = st._starts[(curFrame + st.frames.length - 1) % st.frames.length]; render(); }};
$('next').onclick = () => {{ const st = curStage(); playing = false; $('play').textContent = '재생'; time = st._starts[(curFrame + 1) % st.frames.length]; render(); }};
$('zoom').onchange = () => {{ buildCanvases(); render(); }};
$('seek').oninput = e => {{ time = +e.target.value; render(); }};
$('curve').onclick = e => {{ const st = curStage(); const r = e.target.getBoundingClientRect(); time = Math.floor(((e.clientX - r.left) / r.width) * st._total); playing = false; $('play').textContent = '재생'; render(); }};
window.onkeydown = e => {{
  if (e.code === 'Space') {{ e.preventDefault(); $('play').click(); }}
  else if (e.code === 'ArrowLeft') $('prev').click();
  else if (e.code === 'ArrowRight') $('next').click();
}};

function loop(ts) {{
  if (lastTs && playing) {{
    const dt = (ts - lastTs) / 1000;
    const st = curStage();
    time = (time + dt * (st.hz || 25) * +$('rate').value) % st._total;
    render();
  }}
  lastTs = ts;
  requestAnimationFrame(loop);
}}

rebuildStage();
render();
requestAnimationFrame(loop);
</script>
</body>
</html>
"##,
        manifest_json = manifest_json
    );
    fs::write(Path::new(OUT_DIR).join("index.html"), html).map_err(|e| e.to_string())
}

// ===========================================================================
// Main Entry: Render All 6 Stages + Strict 64-Color Validation + Viewer
// ===========================================================================

fn build_composite_frame(
    bg: &IndexedCanvas,
    actor: Option<&IndexedCanvas>,
    glow: &IndexedCanvas,
    vfx: &IndexedCanvas,
    lut_add: &[u8],
    lut_tint: Option<&[u8]>,
    ghost_range: Option<(u8, u8)>,
) -> IndexedCanvas {
    let mut sc = bg.clone();
    if let Some(ac) = actor {
        composite_opaque(&mut sc, ac, 0);
    }
    if let (Some(lt), Some((lo, hi))) = (lut_tint, ghost_range) {
        let dp = sc.pixels_mut();
        let gp = glow.pixels();
        for (d, &g) in dp.iter_mut().zip(gp.iter()) {
            if g != 0 {
                if g >= lo && g <= hi {
                    *d = lt[(*d as usize) * 64 + (g as usize)];
                } else {
                    *d = lut_add[(*d as usize) * 64 + (g as usize)];
                }
            }
        }
    } else {
        composite_lut(&mut sc, glow, lut_add, 0);
    }
    composite_opaque(&mut sc, vfx, 0);
    sc
}

fn swap_clone(src: &IndexedCanvas, pal: &Palette) -> Result<IndexedCanvas, String> {
    let mut out = IndexedCanvas::new(src.width(), src.height(), pal.clone(), 0)?;
    out.pixels_mut().copy_from_slice(src.pixels());
    Ok(out)
}

fn main() -> Result<(), Box<dyn std::error::Error>> {
    fs::create_dir_all(OUT_DIR)?;

    // ── Stage 1: Soul Flame (Darkstalkers / Vampire Savior) ────────────────
    let sf_sp_pal = make_pal64("sf_cyan_sp64", &SF_CYAN_HEX, Some(0))?;
    let sf_pals = [
        ("Soul Cyan (Vampire)", make_pal64("sf_cyan64", &SF_CYAN_HEX, None)?),
        ("Hellfire Crimson", make_pal64("sf_hell64", &SF_HELL_HEX, None)?),
        ("Venom Jade", make_pal64("sf_jade64", &SF_JADE_HEX, None)?),
    ];
    let sf_lut = build_lut_add(&sf_pals[0].1, 0.72);
    let sf_bg = build_soul_flame_bg(&sf_pals[0].1)?;
    let sf_holds: [usize; 14] = [2, 2, 2, 1, 2, 2, 2, 2, 2, 2, 2, 2, 2, 2];
    let sf_phases = [
        "Simmer I", "Simmer II", "Squash Coil", "Impact Flash", "Whip Surge",
        "Twin Lick", "Smoke Peel", "Roll Peak", "Hollow Cut", "Split Curl",
        "Ribbon Fade", "Wisp Drift", "Settle I", "Settle II",
    ];
    let mut sf_sprites = Vec::new();
    let mut sf_scenes = Vec::new();
    let mut sf_meta = Vec::new();
    for i in 0..14 {
        let (vfx, glow) = render_soul_flame_frame(&sf_sp_pal, i)?;
        let mut sp = glow.clone();
        composite_opaque(&mut sp, &vfx, 0);
        let sc = build_composite_frame(&sf_bg, None, &glow, &vfx, &sf_lut, None, None);
        sc.validate_palette_lock()?;
        sf_meta.push(json!({
            "phase": sf_phases[i], "hold": sf_holds[i], "bg_level": 0,
            "active_px": active_px_union(&vfx, &glow, 0),
            "vfx": encode_rle64(vfx.pixels()), "glow": encode_rle64(glow.pixels()),
        }));
        sf_sprites.push(sp);
        sf_scenes.push(sc);
    }
    save_sprite_sheet_png(&sf_sprites, 7, 1, format!("{OUT_DIR}/soul_flame_vfx_sheet.png"))?;
    save_stage_sheet(&sf_scenes, 7, &sf_pals[0].1, 0, &format!("{OUT_DIR}/soul_flame_stage_sheet.png"), &format!("{OUT_DIR}/soul_flame_stage_sheet_2x.png"))?;
    let mut sf_tl = expand_by_holds(&sf_scenes, &sf_holds);
    sf_tl.push(sf_scenes[0].clone());
    save_frames_gif(&sf_tl, &[], 4, 2, format!("{OUT_DIR}/soul_flame_cyan_anim.gif"))?;
    let sf_hell_tl: Vec<_> = sf_tl.iter().map(|f| swap_clone(f, &sf_pals[1].1)).collect::<Result<_, _>>()?;
    save_frames_gif(&sf_hell_tl, &[], 4, 2, format!("{OUT_DIR}/soul_flame_hell_anim.gif"))?;
    let sf_sc_rep = validate_png_file(format!("{OUT_DIR}/soul_flame_stage_sheet.png"), MAX_COLORS)?;
    let sf_gif_rep = validate_gif_file(format!("{OUT_DIR}/soul_flame_cyan_anim.gif"), MAX_COLORS)?;

    // ── Stage 2: Parry Ring & Charge (SF3 3rd Strike + Mega Man Zero) ──────
    let pr_sp_pal = make_pal64("pr_azure_sp64", &PR_AZURE_HEX, Some(0))?;
    let pr_pals = [
        ("3rd Strike · Azure", make_pal64("pr_azure64", &PR_AZURE_HEX, None)?),
        ("Zero · Saber Gold", make_pal64("pr_gold64", &PR_GOLD_HEX, None)?),
        ("EX · Crimson Counter", make_pal64("pr_crim64", &PR_CRIMSON_HEX, None)?),
    ];
    let pr_lut = build_lut_add(&pr_pals[0].1, 0.78);
    let pr_bgs = [
        build_parry_bg(&pr_pals[0].1, 0)?,
        build_parry_bg(&pr_pals[0].1, 1)?,
        build_parry_bg(&pr_pals[0].1, 2)?,
    ];
    let pr_dims: [u8; 14] = [0, 0, 1, 1, 1, 1, 1, 2, 2, 2, 1, 1, 0, 0];
    let pr_holds: [usize; 14] = [2, 2, 2, 2, 1, 1, 2, 2, 2, 2, 2, 2, 2, 2];
    let pr_phases = [
        "Gather I", "Gather II", "Spiral In", "Core Pinch", "Charge Lock",
        "Flash Impact", "Hollow Ring", "Triple Ripple", "Skewed Echo", "Shard Scatter",
        "Arc Break", "Halftone Fade", "Halo Drift", "Resettle",
    ];
    let mut pr_sprites = Vec::new();
    let mut pr_actors = Vec::new();
    let mut pr_scenes = Vec::new();
    let mut pr_meta = Vec::new();
    for i in 0..14 {
        let (vfx, glow) = render_parry_frame(&pr_sp_pal, i)?;
        let ac = render_parry_actor(&pr_pals[0].1, i)?;
        let mut sp = glow.clone();
        composite_opaque(&mut sp, &vfx, 0);
        // Smooth progressive background blend between dim levels (avoids 1-frame full-BG strobe!)
        let mut bg_use = pr_bgs[pr_dims[i] as usize].clone();
        let mix_pr = |dst: &mut IndexedCanvas, prev: &IndexedCanvas, p_new: f32| {
            for y in 0..PR_H as i32 {
                for x in 0..PR_W as i32 {
                    if bayer4(x, y) >= p_new {
                        dst.set_pixel(x, y, prev.get_pixel(x, y).unwrap_or(1));
                    }
                }
            }
        };
        match i {
            2 => mix_pr(&mut bg_use, &pr_bgs[0], 0.45),
            7 => mix_pr(&mut bg_use, &pr_bgs[1], 0.35),
            8 => mix_pr(&mut bg_use, &pr_bgs[1], 0.72),
            10 => mix_pr(&mut bg_use, &pr_bgs[2], 0.40),
            11 => mix_pr(&mut bg_use, &pr_bgs[2], 0.80),
            12 => mix_pr(&mut bg_use, &pr_bgs[1], 0.48),
            _ => {}
        }
        let sc = build_composite_frame(&bg_use, Some(&ac), &glow, &vfx, &pr_lut, None, None);
        sc.validate_palette_lock()?;
        pr_meta.push(json!({
            "phase": pr_phases[i], "hold": pr_holds[i], "bg_level": pr_dims[i],
            "active_px": active_px_union(&vfx, &glow, 0),
            "vfx": encode_rle64(vfx.pixels()), "glow": encode_rle64(glow.pixels()),
        }));
        pr_sprites.push(sp);
        pr_actors.push(ac);
        pr_scenes.push(sc);
    }
    save_sprite_sheet_png(&pr_sprites, 7, 1, format!("{OUT_DIR}/parry_ring_vfx_sheet.png"))?;
    save_stage_sheet(&pr_scenes, 7, &pr_pals[0].1, 0, &format!("{OUT_DIR}/parry_ring_stage_sheet.png"), &format!("{OUT_DIR}/parry_ring_stage_sheet_2x.png"))?;
    let mut pr_tl = expand_by_holds(&pr_scenes, &pr_holds);
    let mut pr_idle = pr_bgs[0].clone();
    composite_opaque(&mut pr_idle, &pr_actors[0], 0);
    for _ in 0..4 { pr_tl.push(pr_idle.clone()); }
    save_frames_gif(&pr_tl, &[], 3, 2, format!("{OUT_DIR}/parry_ring_azure_anim.gif"))?;
    let pr_gold_tl: Vec<_> = pr_tl.iter().map(|f| swap_clone(f, &pr_pals[1].1)).collect::<Result<_, _>>()?;
    save_frames_gif(&pr_gold_tl, &[], 3, 2, format!("{OUT_DIR}/parry_ring_gold_anim.gif"))?;
    let pr_sc_rep = validate_png_file(format!("{OUT_DIR}/parry_ring_stage_sheet.png"), MAX_COLORS)?;
    let pr_gif_rep = validate_gif_file(format!("{OUT_DIR}/parry_ring_azure_anim.gif"), MAX_COLORS)?;

    // ── Stage 3: Gothic Sigil, Pillar & Ghosts (SotN + Valkyrie + Mana) ────
    let gs_sp_pal = make_pal64("gs_holy_sp64", &GS_HOLY_HEX, Some(0))?;
    let gs_pals = [
        ("Holy Cathedral", make_pal64("gs_holy64", &GS_HOLY_HEX, None)?),
        ("Blood Moon", make_pal64("gs_blood64", &GS_BLOOD_HEX, None)?),
        ("Legend of Mana", make_pal64("gs_mana64", &GS_MANA_HEX, None)?),
    ];
    let gs_lut_add = build_lut_add(&gs_pals[0].1, 0.68);
    let gs_lut_tint = build_lut_tint(&gs_pals[0].1, 0.56);
    let gs_bg = build_gothic_bg(&gs_pals[0].1)?;
    let gs_holds: [usize; 16] = [2, 2, 2, 2, 2, 2, 1, 2, 2, 2, 2, 2, 2, 2, 2, 2];
    let gs_phases = [
        "Dash Ghost I", "Dash Ghost II", "Sigil Inscribe", "Octagram Spin", "Rune Charge", "Altar Hold",
        "Pillar Flash", "Pillar Surge", "Streak Slash I", "Streak Slash II", "Feather Drift",
        "Pillar Narrow", "Bayer Fade I", "Bayer Fade II", "Embers Rest", "Silent Nave",
    ];
    let mut gs_sprites = Vec::new();
    let mut gs_scenes = Vec::new();
    let mut gs_meta = Vec::new();
    for i in 0..16 {
        let (vfx, glow) = render_gothic_frame(&gs_sp_pal, i)?;
        let mut sp = glow.clone();
        composite_opaque(&mut sp, &vfx, 0);
        let sc = build_composite_frame(&gs_bg, None, &glow, &vfx, &gs_lut_add, Some(&gs_lut_tint), Some((37, 44)));
        sc.validate_palette_lock()?;
        gs_meta.push(json!({
            "phase": gs_phases[i], "hold": gs_holds[i], "bg_level": 0,
            "active_px": active_px_union(&vfx, &glow, 0),
            "vfx": encode_rle64(vfx.pixels()), "glow": encode_rle64(glow.pixels()),
        }));
        gs_sprites.push(sp);
        gs_scenes.push(sc);
    }
    save_sprite_sheet_png(&gs_sprites, 8, 1, format!("{OUT_DIR}/gothic_sigil_vfx_sheet.png"))?;
    save_stage_sheet(&gs_scenes, 8, &gs_pals[0].1, 0, &format!("{OUT_DIR}/gothic_sigil_stage_sheet.png"), &format!("{OUT_DIR}/gothic_sigil_stage_sheet_2x.png"))?;
    let gs_tl = expand_by_holds(&gs_scenes, &gs_holds);
    save_frames_gif(&gs_tl, &[], 4, 2, format!("{OUT_DIR}/gothic_sigil_holy_anim.gif"))?;
    let gs_mana_tl: Vec<_> = gs_tl.iter().map(|f| swap_clone(f, &gs_pals[2].1)).collect::<Result<_, _>>()?;
    save_frames_gif(&gs_mana_tl, &[], 4, 2, format!("{OUT_DIR}/gothic_sigil_mana_anim.gif"))?;
    let gs_sc_rep = validate_png_file(format!("{OUT_DIR}/gothic_sigil_stage_sheet.png"), MAX_COLORS)?;
    let gs_gif_rep = validate_gif_file(format!("{OUT_DIR}/gothic_sigil_holy_anim.gif"), MAX_COLORS)?;

    // ── Stage 4: Elemental Summon + Discrete Color Cycling + Env Shift ─────
    let el_sp_pal = make_pal64("el_undine_sp64", &EL_UNDINE_HEX, Some(0))?;
    let el_pals = [
        ("Undine (Water)", make_pal64("el_undine64", &EL_UNDINE_HEX, None)?),
        ("Sylphid (Storm)", make_pal64("el_sylph64", &EL_SYLPH_HEX, None)?),
        ("Lumina (Solar)", make_pal64("el_lumina64", &EL_LUMINA_HEX, None)?),
    ];
    let el_lut = build_lut_add(&el_pals[0].1, 0.70);
    let el_bgs = [
        build_elemental_bg(&el_pals[0].1, 0)?,
        build_elemental_bg(&el_pals[0].1, 1)?,
        build_elemental_bg(&el_pals[0].1, 2)?,
        build_elemental_bg(&el_pals[0].1, 3)?,
    ];
    let el_moods: [u8; 16] = [0, 0, 1, 1, 1, 2, 2, 2, 2, 2, 1, 1, 3, 3, 0, 0];
    let el_holds: [usize; 16] = [2, 2, 2, 2, 2, 1, 2, 2, 2, 2, 2, 2, 2, 2, 2, 2];
    let el_phases = [
        "Calm Sea", "Seed Gather", "Arcane Shift", "Ripple Pull", "Seed Pulse",
        "Summon Flash", "Shock Ring", "Cyclone Rise", "Shard Orbit I", "Shard Orbit II",
        "Peak Spire", "Rune Surge", "Mist Disperse", "Afterglow", "Ripple Fade", "Still Water",
    ];
    let mut el_sprites = Vec::new();
    let mut el_scenes = Vec::new();
    let mut el_meta = Vec::new();
    for i in 0..16 {
        let (vfx, glow) = render_elemental_frame(&el_sp_pal, i)?;
        let mut sp = glow.clone();
        composite_opaque(&mut sp, &vfx, 0);
        // Smooth Chrono Trigger radial mood wave so sky lighting blooms outward cleanly (<45% delta!)
        let mut bg_blended = el_bgs[el_moods[i] as usize].clone();
        let mix_bgs = |dst: &mut IndexedCanvas, prev: &IndexedCanvas, r_solid: f32, p_outer: f32| {
            for y in 0..EL_H as i32 {
                for x in 0..EL_W as i32 {
                    let d = ((x as f32 - EL_CX).powi(2) + (y as f32 - 64.0).powi(2)).sqrt();
                    if d > r_solid && bayer4(x, y) >= p_outer {
                        dst.set_pixel(x, y, prev.get_pixel(x, y).unwrap_or(0));
                    }
                }
            }
        };
        match i {
            2 => mix_bgs(&mut bg_blended, &el_bgs[0], 30.0, 0.25),
            3 => mix_bgs(&mut bg_blended, &el_bgs[0], 56.0, 0.62),
            5 => mix_bgs(&mut bg_blended, &el_bgs[1], 24.0, 0.18),
            6 => mix_bgs(&mut bg_blended, &el_bgs[1], 44.0, 0.48),
            7 => mix_bgs(&mut bg_blended, &el_bgs[1], 68.0, 0.78),
            10 => mix_bgs(&mut bg_blended, &el_bgs[2], 34.0, 0.35),
            12 => mix_bgs(&mut bg_blended, &el_bgs[1], 38.0, 0.35),
            14 => mix_bgs(&mut bg_blended, &el_bgs[3], 40.0, 0.40),
            _ => {}
        }
        let sc = build_composite_frame(&bg_blended, None, &glow, &vfx, &el_lut, None, None);
        sc.validate_palette_lock()?;
        el_meta.push(json!({
            "phase": el_phases[i], "hold": el_holds[i], "bg_level": el_moods[i],
            "active_px": active_px_union(&vfx, &glow, 0),
            "vfx": encode_rle64(vfx.pixels()), "glow": encode_rle64(glow.pixels()),
        }));
        el_sprites.push(sp);
        el_scenes.push(sc);
    }
    save_sprite_sheet_png(&el_sprites, 8, 1, format!("{OUT_DIR}/elemental_cycle_vfx_sheet.png"))?;
    save_stage_sheet(&el_scenes, 8, &el_pals[0].1, 0, &format!("{OUT_DIR}/elemental_cycle_stage_sheet.png"), &format!("{OUT_DIR}/elemental_cycle_stage_sheet_2x.png"))?;
    let el_tl = expand_by_holds(&el_scenes, &el_holds);
    // Use SmoothOklab? No, keep Discrete on Bank B only in GIF so water stays calm & delta_max < 50%!
    let el_gif_cycles = [
        ColorCycle { start: 33, end: 40, forward: true, mode: CycleMode::Discrete },
    ];
    save_frames_gif(&el_tl, &el_gif_cycles, 4, 2, format!("{OUT_DIR}/elemental_cycle_undine_anim.gif"))?;
    let el_lum_tl: Vec<_> = el_tl.iter().map(|f| swap_clone(f, &el_pals[2].1)).collect::<Result<_, _>>()?;
    save_frames_gif(&el_lum_tl, &el_gif_cycles, 4, 2, format!("{OUT_DIR}/elemental_cycle_lumina_anim.gif"))?;
    let el_sc_rep = validate_png_file(format!("{OUT_DIR}/elemental_cycle_stage_sheet.png"), MAX_COLORS)?;
    let el_gif_rep = validate_gif_file(format!("{OUT_DIR}/elemental_cycle_undine_anim.gif"), MAX_COLORS)?;

    // ── Stage 5: Terrain Breach, Bubbles & 3-Tier Soot (BoF IV + Irem + Raizing/CAVE) ──
    let tb_sp_pal = make_pal64("tb_sp64", &TB_HEX, Some(0))?;
    let tb_pal = make_pal64("tb_scene64", &TB_HEX, None)?;
    let tb_lut = build_lut_add(&tb_pal, 0.72);
    let tb_bg = build_terrain_bg(&tb_pal)?;
    let tb_holds: [usize; 16] = [2, 2, 1, 2, 2, 2, 2, 2, 2, 2, 2, 2, 2, 2, 2, 2];
    let tb_phases = [
        "Fissure Telegraph", "Magma Split", "Breach Flash", "Slab Erupt", "Soot Surge",
        "Bubble Column", "Hazard Pop I", "Roll Billow", "Shrapnel Arc", "Hazard Pop II",
        "Soot Eroding", "Splash Settle", "Wisp Drift", "Cool Seam", "Bubbles Rise", "Crater Rest",
    ];
    let mut tb_sprites = Vec::new();
    let mut tb_scenes = Vec::new();
    let mut tb_meta = Vec::new();
    for i in 0..16 {
        let (vfx, glow) = render_terrain_frame(&tb_sp_pal, i)?;
        let mut sp = glow.clone();
        composite_opaque(&mut sp, &vfx, 0);
        let sc = build_composite_frame(&tb_bg, None, &glow, &vfx, &tb_lut, None, None);
        sc.validate_palette_lock()?;
        tb_meta.push(json!({
            "phase": tb_phases[i], "hold": tb_holds[i], "bg_level": 0,
            "active_px": active_px_union(&vfx, &glow, 0),
            "vfx": encode_rle64(vfx.pixels()), "glow": encode_rle64(glow.pixels()),
        }));
        tb_sprites.push(sp);
        tb_scenes.push(sc);
    }
    save_sprite_sheet_png(&tb_sprites, 8, 1, format!("{OUT_DIR}/terrain_breach_vfx_sheet.png"))?;
    save_stage_sheet(&tb_scenes, 8, &tb_pal, 0, &format!("{OUT_DIR}/terrain_breach_stage_sheet.png"), &format!("{OUT_DIR}/terrain_breach_stage_sheet_2x.png"))?;
    let mut tb_tl = expand_by_holds(&tb_scenes, &tb_holds);
    // Clean arcade crater rest pause before next breach detonation!
    for _ in 0..4 {
        tb_tl.push(tb_scenes[0].clone());
    }
    save_frames_gif(&tb_tl, &[], 4, 2, format!("{OUT_DIR}/terrain_breach_anim.gif"))?;
    let tb_sc_rep = validate_png_file(format!("{OUT_DIR}/terrain_breach_stage_sheet.png"), MAX_COLORS)?;
    let tb_gif_rep = validate_gif_file(format!("{OUT_DIR}/terrain_breach_anim.gif"), MAX_COLORS)?;

    // ── Stage 6: Treasure Laser & Chain Explosions (Alien Soldier / Gunstar) ──
    let tl_sp_pal = make_pal64("tl_neon_sp64", &TL_NEON_HEX, Some(0))?;
    let tl_pals = [
        ("MD Neon Cyan/Mag", make_pal64("tl_neon64", &TL_NEON_HEX, None)?),
        ("Solar Gold/Crim", make_pal64("tl_solar64", &TL_SOLAR_HEX, None)?),
        ("Plasma Lime/Cobalt", make_pal64("tl_lime64", &TL_LIME_HEX, None)?),
    ];
    let tl_lut = build_lut_add(&tl_pals[0].1, 0.78);
    let tl_bg = build_treasure_bg(&tl_pals[0].1)?;
    let tl_holds: [usize; 14] = [2, 2, 2, 1, 2, 2, 1, 2, 2, 1, 2, 2, 2, 2];
    let tl_phases = [
        "Charge Gather", "Pilot Lock", "Core Pinch", "Blast Flash (1t)", "Sine Warp I",
        "Chain Blast I", "Flash Hit II", "Chain Blast II", "Max Warp", "Flash Hit III",
        "Beam Fracture", "Arc Crack", "Smoke Cool", "Vent Rest",
    ];
    let mut tl_sprites = Vec::new();
    let mut tl_actors = Vec::new();
    let mut tl_scenes = Vec::new();
    let mut tl_meta = Vec::new();
    for i in 0..14 {
        let (vfx, glow) = render_treasure_frame(&tl_sp_pal, i)?;
        let ac = render_treasure_target(&tl_pals[0].1, i)?;
        let mut sp = glow.clone();
        composite_opaque(&mut sp, &vfx, 0);
        let sc = build_composite_frame(&tl_bg, Some(&ac), &glow, &vfx, &tl_lut, None, None);
        sc.validate_palette_lock()?;
        tl_meta.push(json!({
            "phase": tl_phases[i], "hold": tl_holds[i], "bg_level": 0,
            "active_px": active_px_union(&vfx, &glow, 0),
            "vfx": encode_rle64(vfx.pixels()), "glow": encode_rle64(glow.pixels()),
        }));
        tl_sprites.push(sp);
        tl_actors.push(ac);
        tl_scenes.push(sc);
    }
    save_sprite_sheet_png(&tl_sprites, 7, 1, format!("{OUT_DIR}/treasure_laser_vfx_sheet.png"))?;
    save_stage_sheet(&tl_scenes, 7, &tl_pals[0].1, 0, &format!("{OUT_DIR}/treasure_laser_stage_sheet.png"), &format!("{OUT_DIR}/treasure_laser_stage_sheet_2x.png"))?;
    let tl_tl = expand_by_holds(&tl_scenes, &tl_holds);
    save_frames_gif(&tl_tl, &[], 3, 2, format!("{OUT_DIR}/treasure_laser_neon_anim.gif"))?;
    let tl_sol_tl: Vec<_> = tl_tl.iter().map(|f| swap_clone(f, &tl_pals[1].1)).collect::<Result<_, _>>()?;
    save_frames_gif(&tl_sol_tl, &[], 3, 2, format!("{OUT_DIR}/treasure_laser_solar_anim.gif"))?;
    let tl_sc_rep = validate_png_file(format!("{OUT_DIR}/treasure_laser_stage_sheet.png"), MAX_COLORS)?;
    let tl_gif_rep = validate_gif_file(format!("{OUT_DIR}/treasure_laser_neon_anim.gif"), MAX_COLORS)?;

    let sf_peak = validate_canvas(&sf_sprites[4]);
    let pr_peak = validate_canvas(&pr_sprites[6]);
    let gs_peak = validate_canvas(&gs_sprites[7]);
    let el_peak = validate_canvas(&el_sprites[8]);
    let tb_peak = validate_canvas(&tb_sprites[6]);
    let tl_peak = validate_canvas(&tl_sprites[5]);

    // Build Manifest + Offline Viewer
    let manifest = json!({
        "stages": [
            {
                "id": "soul_flame",
                "short": "01·다색화염",
                "label": "01 · 다색 화염 & 왜곡 스미어 (Darkstalkers CPS-2)",
                "w": SF_W, "h": SF_H, "hz": 25,
                "unique_colors": sf_sc_rep.unique_colors,
                "gif_pass": sf_gif_rep.passed,
                "pal_legend": "0:배경 · 1–8:고딕석재 · 9–18:시안-코발트-인디고 코어 · 19–26:마젠타 프린지 · 27–34:쿨 스모그 · 41–48:영혼 불티 · 49–55:임팩트 플래시 · 56–63:잉크/악센트",
                "notes": "뱀파이어 세이비어식 10단계 Hue-Shift(백→시안→코발트→인디고) + 마젠타 보색 프린지 + F04 극단적 스쿼시/임팩트 플래시! 글로우/지면 반사는 알파 없이 64×64 Oklab 인덱스 LUT로 합성되며, 외곽 잉크는 쿨 스모그/보라 경계에만 Sel-Out 적용했습니다.",
                "palettes": sf_pals.iter().map(|(n,p)| json!({"name": n, "colors": palette_hex_list(p)})).collect::<Vec<_>>(),
                "bg_static": encode_rle64(sf_bg.pixels()),
                "lut_add": encode_lut64(&sf_lut),
                "frames": sf_meta,
            },
            {
                "id": "parry_ring",
                "short": "02·패링링",
                "label": "02 · 차징 수렴 + 동심원 블로킹 링 (3rd Strike + Zero)",
                "w": PR_W, "h": PR_H, "hz": 30,
                "unique_colors": pr_sc_rep.unique_colors,
                "gif_pass": pr_gif_rep.passed,
                "pal_legend": "1–12:도장 3단 암전(Lv0/1/2) · 13–24:코어 애저 · 25–34:골드 블로킹 · 35–42:마젠타 색수차 링 · 43–50:제로 차징 리본 · 51–58:방어 실루엣",
                "notes": "F01~F05는 록맨 제로식 안으로 말려드는 수렴 리본, F06은 1틱 백색 임팩트 플래시 + 도장 Lv.2 암전, F07~F14는 SF3 3rd Strike식 공동화 동심원 링 + 기울어진 3D 원근 링 + 지연 에코 링! '3팔레트 비교'로 CPS-3 6bpp 팔레트 스왑을 동시에 볼 수 있습니다.",
                "palettes": pr_pals.iter().map(|(n,p)| json!({"name": n, "colors": palette_hex_list(p)})).collect::<Vec<_>>(),
                "bg_levels": pr_bgs.iter().map(|b| encode_rle64(b.pixels())).collect::<Vec<_>>(),
                "actor_frames": pr_actors.iter().map(|a| encode_rle64(a.pixels())).collect::<Vec<_>>(),
                "lut_add": encode_lut64(&pr_lut),
                "frames": pr_meta,
            },
            {
                "id": "gothic_sigil",
                "short": "03·고딕마법진",
                "label": "03 · 마법진·빛기둥·잔상 (SotN + Valkyrie + Mana)",
                "w": GS_W, "h": GS_H, "hz": 25,
                "unique_colors": gs_sc_rep.unique_colors,
                "gif_pass": gs_gif_rep.passed,
                "pal_legend": "1–14:고딕 성당 아치/창 · 15–26:성광 기둥/마법진 · 27–36:반투명 LUT 중간톤 · 37–44:고스트 잔상(tint LUT) · 45–52:사선 스트릭/깃털 · 53–59:촛불",
                "notes": "월하의 야상곡 3단 색조 잔상(tint LUT), 바닥 원근 회전 옥타그램 마법진, 성당 석재가 그대로 비치는 수직 빛기둥(add LUT), 발키리 프로파일 사선 스트릭·깃털을 '알파 0%' 64색 LUT만으로 구현했습니다. 'LUT 합성' 체크를 껐다 켜면 반투명 차이를 즉시 비교할 수 있고, 3번째 팔레트는 레전드 오브 마나 파스텔풍입니다.",
                "palettes": gs_pals.iter().map(|(n,p)| json!({"name": n, "colors": palette_hex_list(p)})).collect::<Vec<_>>(),
                "bg_static": encode_rle64(gs_bg.pixels()),
                "lut_add": encode_lut64(&gs_lut_add),
                "lut_tint": encode_lut64(&gs_lut_tint),
                "frames": gs_meta,
            },
            {
                "id": "elemental_cycle",
                "short": "04·사이클링",
                "label": "04 · 정령 소환·팔레트 사이클링 (SD3 + CT + Golden Sun)",
                "w": EL_W, "h": EL_H, "hz": 25,
                "unique_colors": el_sc_rep.unique_colors,
                "gif_pass": el_gif_rep.passed,
                "pal_legend": "1–16:4단계 전장 조명(밤/아케인/피크/잔광) · 17–24:골든선 충격 링 · 25–32:Cycling A(수면) · 33–40:Cycling B(소용돌이 룬) · 41–48:공전 수정",
                "notes": "크로노 트리거식 전장 조명 4단계 전환(1–16번 슬롯)과 픽셀을 건드리지 않고 RGB 슬롯만 회전시키는 정통 Discrete Color Cycling(금색 테두리 25–32, 33–40)을 결합! 'Color Cycling' 체크 토글로 수면과 룬 기둥이 숨 쉬는 차이를 직접 확인하세요.",
                "palettes": el_pals.iter().map(|(n,p)| json!({"name": n, "colors": palette_hex_list(p)})).collect::<Vec<_>>(),
                "bg_levels": el_bgs.iter().map(|b| encode_rle64(b.pixels())).collect::<Vec<_>>(),
                "lut_add": encode_lut64(&el_lut),
                "cycles": [
                    { "start": 25, "end": 32, "forward": true, "speed": 2 },
                    { "start": 33, "end": 40, "forward": true, "speed": 1 }
                ],
                "frames": el_meta,
            },
            {
                "id": "terrain_breach",
                "short": "05·3계층환경",
                "label": "05 · 대지 균열·수중 기포·흑연 (BoF IV + Irem + Garegga/DDP)",
                "w": TB_W, "h": TB_H, "hz": 25,
                "unique_colors": tb_sc_rep.unique_colors,
                "gif_pass": tb_gif_rep.passed,
                "pal_legend": "0–11:Tier1 배경(저채도 암부) · 12–39:Tier2 중명도 흑연/진흙/바위/철파편 · 40–59:Tier3 고명도 균열/유리 기포/DDP 해저드 · 60–63:잉크",
                "notes": "배틀 가레가 & 도돈파치의 핵심인 엄격한 3계층 명도 분리 검증 스테이지! '3계층 명도' 체크를 켜면 배경(암청색)·흑연/바위(중회색)·발광/기포/위험탄(황금색) 분리가 한눈에 보입니다. BoF IV식 마그마 지면 균열과 해저대전쟁식 유리 하이라이트 기포를 동시에 배치했습니다.",
                "palettes": [{ "name": "Irem/Garegga 3-Tier 64", "colors": palette_hex_list(&tb_pal) }],
                "bg_static": encode_rle64(tb_bg.pixels()),
                "lut_add": encode_lut64(&tb_lut),
                "frames": tb_meta,
            },
            {
                "id": "treasure_laser",
                "short": "06·레이저폭발",
                "label": "06 · 왜곡 레이저 & 연쇄 폭발 (Gunstar / Alien Soldier MD)",
                "w": TL_W, "h": TL_H, "hz": 30,
                "unique_colors": tl_sc_rep.unique_colors,
                "gif_pass": tl_gif_rep.passed,
                "pal_legend": "1–11:철벽/해저드 · 12–23:네온 시안 코어 · 24–33:마젠타 왜곡 파장/링 · 34–45:연쇄 폭발 · 46–53:보스 코어(1t 백색 플래시) · 54–59:불티",
                "notes": "트레저(에일리언 솔저/건스타 히어로즈)식 난전 속 고대비 가독성! 이중 사인파로 출렁이는 외피, 빔 축을 따라 질주하는 사선 링, 타격점 1틱 백색 실루엣 플래시(F04/F07/F10), 시차를 두고 터지는 4연쇄 폭발이 한 화면에서 겹쳐도 빔 코어·보스·링이 모두 선명히 읽힙니다.",
                "palettes": tl_pals.iter().map(|(n,p)| json!({"name": n, "colors": palette_hex_list(p)})).collect::<Vec<_>>(),
                "bg_static": encode_rle64(tl_bg.pixels()),
                "actor_frames": tl_actors.iter().map(|a| encode_rle64(a.pixels())).collect::<Vec<_>>(),
                "lut_add": encode_lut64(&tl_lut),
                "frames": tl_meta,
            },
        ],
        "validation": {
            "soul_flame": { "stage_sheet": sf_sc_rep, "peak_vfx": sf_peak, "gif": sf_gif_rep },
            "parry_ring": { "stage_sheet": pr_sc_rep, "peak_vfx": pr_peak, "gif": pr_gif_rep },
            "gothic_sigil": { "stage_sheet": gs_sc_rep, "peak_vfx": gs_peak, "gif": gs_gif_rep },
            "elemental_cycle": { "stage_sheet": el_sc_rep, "peak_vfx": el_peak, "gif": el_gif_rep },
            "terrain_breach": { "stage_sheet": tb_sc_rep, "peak_vfx": tb_peak, "gif": tb_gif_rep },
            "treasure_laser": { "stage_sheet": tl_sc_rep, "peak_vfx": tl_peak, "gif": tl_gif_rep },
        }
    });

    let manifest_str = serde_json::to_string(&manifest)?;
    fs::write(format!("{OUT_DIR}/manifest.json"), serde_json::to_string_pretty(&manifest)?)?;
    write_html_viewer(&manifest_str)?;

    println!("=== Retro 64-Color VFX Validation Summary (strict max_colors=64) ===");
    for (name, sc, pk, gf) in [
        ("Stage 1 Soul Flame    ", &sf_sc_rep, &sf_peak, &sf_gif_rep),
        ("Stage 2 Parry Ring    ", &pr_sc_rep, &pr_peak, &pr_gif_rep),
        ("Stage 3 Gothic Sigil  ", &gs_sc_rep, &gs_peak, &gs_gif_rep),
        ("Stage 4 Elemental Cyc ", &el_sc_rep, &el_peak, &el_gif_rep),
        ("Stage 5 Terrain Breach", &tb_sc_rep, &tb_peak, &tb_gif_rep),
        ("Stage 6 Treasure Laser", &tl_sc_rep, &tl_peak, &tl_gif_rep),
    ] {
        println!(
            "{name}: sheet=({}c, 8-orphan={:.2}%, pass={}) | peak_vfx=({}c, 8-orphan={:.2}%) | gif=({}f, max_c={}, delta_max={:.1}%, seam={:.2}x, pass={})",
            sc.unique_colors,
            sc.true_orphan_8_ratio * 100.0,
            sc.passed,
            pk.unique_colors,
            pk.true_orphan_8_ratio * 100.0,
            gf.frame_count,
            gf.max_frame_colors,
            gf.max_frame_delta_pct,
            gf.seam_smoothness_ratio,
            gf.passed
        );
    }

    Ok(())
}
