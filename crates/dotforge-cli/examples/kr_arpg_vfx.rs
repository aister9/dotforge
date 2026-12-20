use dotforge_core::{
    anim::{save_frames_gif, save_sprite_sheet_png},
    color::Rgba8,
    complement::ChromaticAberration,
    dither::OrderedMatrix,
    export::{save_indexed_png, save_rgb_png, save_upscaled_png},
    lighting::{
        apply_dynamic_rim_light, apply_emissive_bloom, apply_point_light, LightBlendMode,
        PointLightSpec,
    },
    raster::{draw_line, fill_circle, fill_polygon, fill_rect},
    validate::{validate_canvas, validate_gif_file, validate_png_file},
    warp::render_wet_floor_reflection_masked,
    IndexedCanvas, Palette,
};
use serde_json::json;
use std::f32::consts::{PI, TAU};
use std::fs;
use std::path::Path;

const OUT_DIR: &str = "output/kr_arpg_vfx";
const SHOWCASE_DIR: &str = "docs/showcase";
const MAX_COLORS: usize = 64;
const B64_ALPH: &[u8; 64] = b"0123456789ABCDEFGHIJKLMNOPQRSTUVWXYZabcdefghijklmnopqrstuvwxyz-_";

// Shared 64-color slot semantics across all 4 stages:
//   0      : transparent (VFX sprite) / deepest abyss (opaque stage)
//   1..=10 : background sky & architectural dark ramp
//  11..=12 : protected distant landmark (moon / rosette / brazier)
//  13..=24 : primary VFX 3-tier additive pyramid ramp (13..16 outer, 17..20 mid, 21..24 core)
//  25..=34 : secondary / complementary VFX ramp (afterimages, chroma split, counter accent)
//  35..=44 : ground floor / crack cavity (35) / wet sheen / rock rubble ramp
//  45..=52 : actor / target silhouette (45 outline, 51 scarf accent, 52 hit-flash rim)
//  53..=60 : matte dust / smoke / floor reflection ramp
//  61..=63 : telegraph / foreground framing accents (63 = pure white #ffffff)

// ===========================================================================
// Deterministic Math, Noise, Primitives, 2.5D Ellipses & Palette LUT Helpers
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
        + smooth_noise(x * 2.07 + 5.3, y * 2.03 - 2.9, seed + 17) * 0.28
        + smooth_noise(x * 4.13 - 1.7, y * 4.09 + 7.1, seed + 41) * 0.12
}

#[inline]
fn lerp(a: f32, b: f32, t: f32) -> f32 {
    a + (b - a) * t
}

#[inline]
fn clamp01(t: f32) -> f32 {
    t.clamp(0.0, 1.0)
}

#[inline]
fn bayer4(x: i32, y: i32) -> f32 {
    OrderedMatrix::Bayer4x4.threshold(x.rem_euclid(4) as u32, y.rem_euclid(4) as u32)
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

fn build_lut_dim(pal: &Palette, factor: f32) -> [u8; 64] {
    let mut out = [0u8; 64];
    for i in 0..pal.len().min(64) {
        let c = pal.colors()[i];
        let target = Rgba8::rgb(
            lin_to_srgb(srgb_to_lin(c.r) * factor),
            lin_to_srgb(srgb_to_lin(c.g) * factor),
            lin_to_srgb(srgb_to_lin(c.b) * factor),
        );
        out[i] = pal.nearest_opaque(target);
    }
    out
}

fn composite_opaque(dst: &mut IndexedCanvas, src: &IndexedCanvas, transparent: u8) {
    for (d, &s) in dst.pixels_mut().iter_mut().zip(src.pixels().iter()) {
        if s != transparent {
            *d = s;
        }
    }
}

fn composite_lut(dst: &mut IndexedCanvas, fx: &IndexedCanvas, lut: &[u8], transparent: u8) {
    for (d, &f) in dst.pixels_mut().iter_mut().zip(fx.pixels().iter()) {
        if f != transparent {
            *d = lut[(*d as usize) * 64 + (f as usize)];
        }
    }
}

fn composite_shifted(
    dst: &mut IndexedCanvas,
    src: &IndexedCanvas,
    dx: i32,
    dy: i32,
    transparent: u8,
) {
    let w = dst.width() as i32;
    let h = dst.height() as i32;
    for y in 0..h {
        let sy = y - dy;
        if sy < 0 || sy >= h {
            continue;
        }
        for x in 0..w {
            let sx = x - dx;
            if sx < 0 || sx >= w {
                continue;
            }
            if let Some(p) = src.get_pixel(sx, sy) {
                if p != transparent {
                    dst.set_pixel(x, y, p);
                }
            }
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

fn expand_by_holds(frames: &[IndexedCanvas], holds: &[usize]) -> Vec<IndexedCanvas> {
    let mut out = Vec::new();
    for (f, &h) in frames.iter().zip(holds.iter()) {
        for _ in 0..h.max(1) {
            out.push(f.clone());
        }
    }
    out
}

fn swap_clone(src: &IndexedCanvas, pal: &Palette) -> Result<IndexedCanvas, String> {
    let mut out = IndexedCanvas::new(src.width(), src.height(), pal.clone(), 0)?;
    out.pixels_mut().copy_from_slice(src.pixels());
    Ok(out)
}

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

/// Progressive radial vignette dimming (strength `0.0..=1.0`).
/// Continuous stepping keeps GIF per-frame delta <= 40% while focusing eyes on center action.
fn apply_bg_vignette(
    canvas: &mut IndexedCanvas,
    dim_lut: &[u8; 64],
    strength: f32,
    fx: f32,
    fy: f32,
    inner_rx: f32,
    inner_ry: f32,
) {
    if strength <= 0.02 {
        return;
    }
    let w = canvas.width() as i32;
    let h = canvas.height() as i32;
    let s = strength.clamp(0.0, 1.0);
    // Gradually pull the vignette edge inward instead of snapping the entire wall at once.
    let edge_scale = lerp(2.05, 0.92, s);
    let rx = inner_rx * edge_scale;
    let ry = inner_ry * edge_scale;
    for y in 0..h {
        for x in 0..w {
            let p = match canvas.get_pixel(x, y) {
                Some(v) => v,
                None => continue,
            };
            if p >= 11 && p <= 34 || p >= 45 && p <= 52 || p >= 61 {
                continue;
            }
            let nx = (x as f32 - fx) / rx.max(1.0);
            let ny = (y as f32 - fy) / ry.max(1.0);
            let d = (nx * nx + ny * ny).sqrt();
            if d < 0.78 {
                continue;
            }
            if d > 1.15 || bayer4(x, y) < (d - 0.78) / 0.37 {
                canvas.set_pixel(x, y, dim_lut[p as usize]);
            }
        }
    }
}

/// Continuous integer tapered quad ribbon.
fn draw_tapered_ribbon(canvas: &mut IndexedCanvas, nodes: &[(f32, f32, f32)], color: u8) {
    if nodes.len() < 2 {
        return;
    }
    let n = nodes.len();
    let mut left_pts = Vec::with_capacity(n);
    let mut right_pts = Vec::with_capacity(n);
    for i in 0..n {
        let (ax, ay, _) = nodes[i.saturating_sub(1)];
        let (bx, by, _) = nodes[(i + 1).min(n - 1)];
        let dx = bx - ax;
        let dy = by - ay;
        let len = (dx * dx + dy * dy).sqrt().max(1e-4);
        let nx = -dy / len;
        let ny = dx / len;
        let (px, py, hw) = nodes[i];
        left_pts.push((px + nx * hw, py + ny * hw));
        right_pts.push((px - nx * hw, py - ny * hw));
    }
    for i in 0..(n - 1) {
        let hw_max = nodes[i].2.max(nodes[i + 1].2);
        if hw_max < 0.55 {
            draw_line(
                canvas,
                nodes[i].0.round() as i32,
                nodes[i].1.round() as i32,
                nodes[i + 1].0.round() as i32,
                nodes[i + 1].1.round() as i32,
                color,
            );
        } else {
            let quad = [
                (left_pts[i].0.round() as i32, left_pts[i].1.round() as i32),
                (
                    left_pts[i + 1].0.round() as i32,
                    left_pts[i + 1].1.round() as i32,
                ),
                (
                    right_pts[i + 1].0.round() as i32,
                    right_pts[i + 1].1.round() as i32,
                ),
                (right_pts[i].0.round() as i32, right_pts[i].1.round() as i32),
            ];
            fill_polygon(canvas, &quad, color);
        }
    }
}

/// Asymmetric calligraphic crescent arc tapering 0 -> `max_hw` at `peak_pos` -> 0.
#[allow(clippy::too_many_arguments)]
fn draw_crescent_arc(
    canvas: &mut IndexedCanvas,
    cx: f32,
    cy: f32,
    rx: f32,
    ry: f32,
    rot: f32,
    a0: f32,
    a1: f32,
    max_hw: f32,
    peak_pos: f32,
    color: u8,
) {
    let steps = (((rx.max(ry)) * (a1 - a0).abs()).ceil() as usize).clamp(16, 84);
    let cr = rot.cos();
    let sr = rot.sin();
    let mut nodes = Vec::with_capacity(steps + 1);
    for i in 0..=steps {
        let t = i as f32 / steps as f32;
        let a = lerp(a0, a1, t);
        let w = if t < peak_pos {
            (t / peak_pos.max(0.05)).max(0.0).powf(0.85)
        } else {
            ((1.0 - t) / (1.0 - peak_pos).max(0.05)).max(0.0).powf(0.55)
        };
        let lx = a.cos() * rx;
        let ly = a.sin() * ry;
        nodes.push((cx + lx * cr - ly * sr, cy + lx * sr + ly * cr, max_hw * w));
    }
    draw_tapered_ribbon(canvas, &nodes, color);
}

/// 2.5D perspective flat ground ellipse stroke, optionally clipped to back (`-1`) or front (`1`).
#[allow(clippy::too_many_arguments)]
fn draw_ellipse_ring_split(
    canvas: &mut IndexedCanvas,
    cx: f32,
    cy: f32,
    rx: f32,
    ry: f32,
    thickness: f32,
    side: i32,
    dash_period: i32,
    phase: f32,
    color: u8,
) {
    if rx < 1.0 || ry < 0.8 {
        return;
    }
    let half = (thickness * 0.5).max(0.5);
    let outer_rx = rx + half;
    let outer_ry = ry + half * (ry / rx).max(0.28);
    let inner_rx = (rx - half).max(0.0);
    let inner_ry = (ry - half * (ry / rx).max(0.28)).max(0.0);
    let x0 = (cx - outer_rx - 1.0).floor() as i32;
    let x1 = (cx + outer_rx + 1.0).ceil() as i32;
    let y0 = (cy - outer_ry - 1.0).floor() as i32;
    let y1 = (cy + outer_ry + 1.0).ceil() as i32;
    for y in y0..=y1 {
        let dy = y as f32 - cy;
        if side < 0 && dy >= 0.0 {
            continue;
        }
        if side > 0 && dy < 0.0 {
            continue;
        }
        for x in x0..=x1 {
            let dx = x as f32 - cx;
            let d_out = (dx * dx) / (outer_rx * outer_rx) + (dy * dy) / (outer_ry * outer_ry);
            if d_out > 1.0 {
                continue;
            }
            if inner_rx > 0.5 && inner_ry > 0.5 {
                let d_in = (dx * dx) / (inner_rx * inner_rx) + (dy * dy) / (inner_ry * inner_ry);
                if d_in < 1.0 {
                    continue;
                }
            }
            if dash_period > 0 {
                let ang = (dy / ry).atan2(dx / rx) + phase;
                let seg = ((ang / TAU).rem_euclid(1.0) * dash_period as f32) as i32;
                if seg % 2 == 1 {
                    continue;
                }
            }
            canvas.set_pixel(x, y, color);
        }
    }
}

/// Filled 2.5D perspective flat ground disk (with optional radial Bayer feather).
#[allow(clippy::too_many_arguments)]
fn fill_ellipse_disk(
    canvas: &mut IndexedCanvas,
    cx: f32,
    cy: f32,
    rx: f32,
    ry: f32,
    color: u8,
    bayer_margin: f32,
) {
    if rx < 0.5 || ry < 0.4 {
        return;
    }
    let x0 = (cx - rx - 1.0).floor() as i32;
    let x1 = (cx + rx + 1.0).ceil() as i32;
    let y0 = (cy - ry - 1.0).floor() as i32;
    let y1 = (cy + ry + 1.0).ceil() as i32;
    for y in y0..=y1 {
        let dy = (y as f32 - cy) / ry;
        for x in x0..=x1 {
            let dx = (x as f32 - cx) / rx;
            let r = (dx * dx + dy * dy).sqrt();
            if r > 1.0 {
                continue;
            }
            if bayer_margin > 0.0 && r > 1.0 - bayer_margin {
                let frac = (1.0 - r) / bayer_margin;
                if bayer4(x, y) > frac {
                    continue;
                }
            }
            canvas.set_pixel(x, y, color);
        }
    }
}

/// Soft concentric ring glow (replaces flat sticker circles on magic seals!).
fn draw_soft_halo_ring(
    canvas: &mut IndexedCanvas,
    cx: f32,
    cy: f32,
    r_inner: f32,
    r_outer: f32,
    y_squash: f32,
    col_inner: u8,
    col_outer: u8,
) {
    let x0 = (cx - r_outer - 1.0).floor() as i32;
    let x1 = (cx + r_outer + 1.0).ceil() as i32;
    let y0 = (cy - r_outer * y_squash - 1.0).floor() as i32;
    let y1 = (cy + r_outer * y_squash + 1.0).ceil() as i32;
    let span = (r_outer - r_inner).max(1.0);
    for y in y0..=y1 {
        let dy = (y as f32 - cy) / y_squash.max(0.2);
        for x in x0..=x1 {
            let dx = x as f32 - cx;
            let r = (dx * dx + dy * dy).sqrt();
            if r < r_inner || r > r_outer {
                continue;
            }
            let t = (r - r_inner) / span;
            if t < 0.38 {
                canvas.set_pixel(x, y, col_inner);
            } else if t < 0.72 {
                if bayer4(x, y) < (0.72 - t) / 0.34 {
                    canvas.set_pixel(x, y, col_inner);
                } else {
                    canvas.set_pixel(x, y, col_outer);
                }
            } else if bayer4(x, y) < (1.0 - t) / 0.28 {
                canvas.set_pixel(x, y, col_outer);
            }
        }
    }
}

/// Crisp 4-point or 8-point calligraphic star/sigil (reusable motif primitive).
#[allow(clippy::too_many_arguments)]
fn draw_star_sigil(
    canvas: &mut IndexedCanvas,
    cx: f32,
    cy: f32,
    outer_r: f32,
    inner_r: f32,
    points: usize,
    rot: f32,
    y_squash: f32,
    outer_col: u8,
    core_col: u8,
) {
    let n = points * 2;
    let mut poly = Vec::with_capacity(n);
    for i in 0..n {
        let a = rot + (i as f32 / n as f32) * TAU;
        let r = if i % 2 == 0 { outer_r } else { inner_r };
        poly.push((
            (cx + a.cos() * r).round() as i32,
            (cy + a.sin() * r * y_squash).round() as i32,
        ));
    }
    fill_polygon(canvas, &poly, outer_col);
    if core_col != outer_col && outer_r >= 4.0 {
        let mut inner = Vec::with_capacity(n);
        for i in 0..n {
            let a = rot + (i as f32 / n as f32) * TAU;
            let r = (if i % 2 == 0 { outer_r } else { inner_r }) * 0.56;
            inner.push((
                (cx + a.cos() * r).round() as i32,
                (cy + a.sin() * r * y_squash).round() as i32,
            ));
        }
        fill_polygon(canvas, &inner, core_col);
    }
}

/// Four-facet crystal / diamond motif (rotatable integer polygon).
#[allow(clippy::too_many_arguments)]
fn draw_diamond_shard(
    canvas: &mut IndexedCanvas,
    cx: f32,
    cy: f32,
    len: f32,
    wid: f32,
    angle: f32,
    outline: u8,
    dark_col: u8,
    light_col: u8,
) {
    let ca = angle.cos();
    let sa = angle.sin();
    let tip = (cx + ca * len, cy + sa * len);
    let tail = (cx - ca * len * 0.85, cy - sa * len * 0.85);
    let left = (cx - sa * wid, cy + ca * wid);
    let right = (cx + sa * wid, cy - ca * wid);
    let p_tip = (tip.0.round() as i32, tip.1.round() as i32);
    let p_tail = (tail.0.round() as i32, tail.1.round() as i32);
    let p_left = (left.0.round() as i32, left.1.round() as i32);
    let p_right = (right.0.round() as i32, right.1.round() as i32);
    let p_mid = (cx.round() as i32, cy.round() as i32);
    fill_polygon(canvas, &[p_tip, p_right, p_mid], light_col);
    fill_polygon(canvas, &[p_tip, p_mid, p_left], light_col);
    fill_polygon(canvas, &[p_tail, p_left, p_mid], dark_col);
    fill_polygon(canvas, &[p_tail, p_mid, p_right], dark_col);
    if outline != 0 {
        draw_line(canvas, p_tip.0, p_tip.1, p_right.0, p_right.1, outline);
        draw_line(canvas, p_right.0, p_right.1, p_tail.0, p_tail.1, outline);
        draw_line(canvas, p_tail.0, p_tail.1, p_left.0, p_left.1, outline);
        draw_line(canvas, p_left.0, p_left.1, p_tip.0, p_tip.1, outline);
    }
}

/// Connected forged sealing chains along a quadratic Bezier curve.
/// Draws continuous dark spine + overlapping alternating wide/narrow iron-gold links!
#[allow(clippy::too_many_arguments)]
fn draw_chain_bezier(
    canvas: &mut IndexedCanvas,
    p0: (f32, f32),
    p1: (f32, f32),
    p2: (f32, f32),
    taut_flash: bool,
    outline: u8,
    dark_col: u8,
    mid_col: u8,
    hi_col: u8,
) {
    let chord = ((p2.0 - p0.0).powi(2) + (p2.1 - p0.1).powi(2)).sqrt();
    let links = ((chord / 4.2).ceil() as usize).clamp(3, 28);
    // 1. Continuous thin outline spine so links never look disconnected!
    let mut prev = p0;
    for s in 1..=links {
        let t = s as f32 / links as f32;
        let inv = 1.0 - t;
        let pt = (
            inv * inv * p0.0 + 2.0 * inv * t * p1.0 + t * t * p2.0,
            inv * inv * p0.1 + 2.0 * inv * t * p1.1 + t * t * p2.1,
        );
        draw_line(
            canvas,
            prev.0.round() as i32,
            prev.1.round() as i32,
            pt.0.round() as i32,
            pt.1.round() as i32,
            if taut_flash { 24 } else { outline },
        );
        prev = pt;
    }
    // 2. Overlapping interlocking links (even = broad flat oval with hollow slot, odd = narrow bar!)
    for i in 0..links {
        let t = (i as f32 + 0.5) / links as f32;
        let inv = 1.0 - t;
        let x = inv * inv * p0.0 + 2.0 * inv * t * p1.0 + t * t * p2.0;
        let y = inv * inv * p0.1 + 2.0 * inv * t * p1.1 + t * t * p2.1;
        let tx = 2.0 * inv * (p1.0 - p0.0) + 2.0 * t * (p2.0 - p1.0);
        let ty = 2.0 * inv * (p1.1 - p0.1) + 2.0 * t * (p2.1 - p1.1);
        let len = (tx * tx + ty * ty).sqrt().max(1e-4);
        let ux = tx / len;
        let uy = ty / len;
        let nx = -uy;
        let ny = ux;
        if i % 2 == 0 {
            let hw = 2.4;
            let hl = 2.9;
            let poly = [
                ((x - ux * hl + nx * hw).round() as i32, (y - uy * hl + ny * hw).round() as i32),
                ((x + ux * hl + nx * hw).round() as i32, (y + uy * hl + ny * hw).round() as i32),
                ((x + ux * hl - nx * hw).round() as i32, (y + uy * hl - ny * hw).round() as i32),
                ((x - ux * hl - nx * hw).round() as i32, (y - uy * hl - ny * hw).round() as i32),
            ];
            fill_polygon(canvas, &poly, if taut_flash { 32 } else { outline });
            let p_a = ((x - ux * 1.8 + nx * 1.2).round() as i32, (y - uy * 1.8 + ny * 1.2).round() as i32);
            let p_b = ((x + ux * 1.8 + nx * 1.2).round() as i32, (y + uy * 1.8 + ny * 1.2).round() as i32);
            let p_c = ((x - ux * 1.8 - nx * 1.2).round() as i32, (y - uy * 1.8 - ny * 1.2).round() as i32);
            let p_d = ((x + ux * 1.8 - nx * 1.2).round() as i32, (y + uy * 1.8 - ny * 1.2).round() as i32);
            draw_line(canvas, p_a.0, p_a.1, p_b.0, p_b.1, if taut_flash { 63 } else { hi_col });
            draw_line(canvas, p_c.0, p_c.1, p_d.0, p_d.1, if taut_flash { 63 } else { mid_col });
        } else {
            let hl = 2.6;
            let p0i = ((x - ux * hl).round() as i32, (y - uy * hl).round() as i32);
            let p1i = ((x + ux * hl).round() as i32, (y + uy * hl).round() as i32);
            draw_line(canvas, p0i.0, p0i.1 + 1, p1i.0, p1i.1 + 1, if taut_flash { 24 } else { outline });
            draw_line(canvas, p0i.0, p0i.1, p1i.0, p1i.1, if taut_flash { 63 } else { dark_col });
            canvas.set_pixel(x.round() as i32, y.round() as i32, if taut_flash { 63 } else { hi_col });
        }
    }
}

/// Chunky layered matte dust puff with dark Sel-Out contour on bottom & bounce rim on top.
#[allow(clippy::too_many_arguments)]
fn draw_dust_puff(
    canvas: &mut IndexedCanvas,
    cx: f32,
    cy: f32,
    r: f32,
    squash_y: f32,
    outline: u8,
    dark: u8,
    mid: u8,
    lit: u8,
    bounce_rim: u8,
) {
    if r < 1.2 {
        return;
    }
    let rx = r;
    let ry = (r * squash_y).max(1.0);
    let x0 = (cx - rx - 1.5).floor() as i32;
    let x1 = (cx + rx + 1.5).ceil() as i32;
    let y0 = (cy - ry - 1.5).floor() as i32;
    let y1 = (cy + ry + 1.5).ceil() as i32;
    for y in y0..=y1 {
        let dy = (y as f32 - cy) / ry;
        for x in x0..=x1 {
            let dx = (x as f32 - cx) / rx;
            let wobble = (fbm2(x as f32 * 0.25, y as f32 * 0.25, 91) - 0.5) * 0.24;
            let d = (dx * dx + dy * dy).sqrt() + wobble;
            if d > 1.08 {
                continue;
            }
            if d > 0.88 {
                canvas.set_pixel(x, y, if dy < -0.25 { bounce_rim } else { outline });
            } else if dy < -0.25 {
                canvas.set_pixel(x, y, lit);
            } else if dy < 0.25 {
                canvas.set_pixel(x, y, mid);
            } else {
                canvas.set_pixel(x, y, dark);
            }
        }
    }
}

/// Deterministic branching perspective stone floor crack with optional glowing core.
#[allow(clippy::too_many_arguments)]
fn draw_floor_crack(
    canvas: &mut IndexedCanvas,
    ox: f32,
    oy: f32,
    floor_y: i32,
    reach: f32,
    seed: u32,
    glow_strength: f32,
    core_col: u8,
    glow_col: u8,
) {
    let branches: [(f32, f32, f32); 6] = [
        (-1.0, 0.08, 1.0),
        (-0.82, 0.28, 0.72),
        (-0.52, -0.14, 0.45),
        (1.0, 0.06, 0.95),
        (0.78, 0.26, 0.68),
        (0.45, -0.12, 0.42),
    ];
    let h = canvas.height() as i32;
    let w = canvas.width() as i32;
    for (bi, &(dx_dir, dy_dir, len_scale)) in branches.iter().enumerate() {
        let blen = reach * len_scale;
        let segs = 5;
        let mut px = ox;
        let mut py = oy;
        for s in 1..=segs {
            let t = s as f32 / segs as f32;
            let jitter_y = (hash2(bi as i32, s, seed) - 0.5) * 4.5 * (0.4 + t * 0.6);
            let nx = (ox + dx_dir * blen * t).clamp(2.0, (w - 3) as f32);
            let ny = (oy + dy_dir * blen * 0.42 * t + jitter_y).clamp(floor_y as f32 + 1.0, (h - 2) as f32);
            draw_line(
                canvas,
                px.round() as i32,
                py.round() as i32 + 1,
                nx.round() as i32,
                ny.round() as i32 + 1,
                40,
            );
            let c = if glow_strength > 0.6 && s <= 3 {
                core_col
            } else if glow_strength > 0.22 && s <= 4 {
                glow_col
            } else {
                35
            };
            draw_line(canvas, px.round() as i32, py.round() as i32, nx.round() as i32, ny.round() as i32, c);
            if s <= 2 && glow_strength > 0.45 {
                draw_line(canvas, px.round() as i32, py.round() as i32 - 1, nx.round() as i32, ny.round() as i32 - 1, glow_col);
            }
            px = nx;
            py = ny;
        }
    }
}

/// MapleStory-style corner framing brackets sliding gently into the frame.
fn draw_framing_corners(
    canvas: &mut IndexedCanvas,
    slide: f32,
    dark_col: u8,
    accent_col: u8,
    hi_col: u8,
) {
    if slide <= 0.02 {
        return;
    }
    let w = canvas.width() as i32;
    let h = canvas.height() as i32;
    let reach = (24.0 * slide).round() as i32;
    for &(sx, sy) in &[(-1, -1), (1, -1), (-1, 1), (1, 1)] {
        let cx = if sx < 0 { 0 } else { w - 1 };
        let cy = if sy < 0 { 0 } else { h - 1 };
        let ex = cx - sx * reach;
        let ey = cy - sy * (reach * 2 / 3);
        fill_polygon(canvas, &[(cx, cy), (ex, cy), (cx, ey)], dark_col);
        draw_line(canvas, ex, cy - sy * 2, cx - sx * 2, ey, accent_col);
        draw_line(canvas, cx - sx * 2, cy - sy * 2, cx - sx * (reach / 2), cy - sy * 2, hi_col);
        draw_line(canvas, cx - sx * 2, cy - sy * 2, cx - sx * 2, cy - sy * (reach / 3), hi_col);
    }
    let bar = (4.0 * slide).round() as i32;
    if bar > 0 {
        fill_rect(canvas, 0, 0, w, bar, dark_col);
        fill_rect(canvas, 0, h - bar, w, bar, dark_col);
        draw_line(canvas, 0, bar, w - 1, bar, accent_col);
        draw_line(canvas, 0, h - bar - 1, w - 1, h - bar - 1, accent_col);
    }
}

#[derive(Clone, Copy)]
enum ActorPose {
    Idle,
    Crouch,
    Dash,
    Punch,
    Uppercut,
    Slam,
    FloatCast,
}

/// Crisp martial hero silhouette (facing +1 right or -1 left) with flowing cloak for `FloatCast`.
#[allow(clippy::too_many_arguments)]
fn draw_actor_fighter(
    canvas: &mut IndexedCanvas,
    foot_x: i32,
    foot_y: i32,
    facing: i32,
    pose: ActorPose,
    tick: f32,
    tint_override: Option<u8>,
) {
    let f = facing;
    let out = tint_override.unwrap_or(45);
    let body = tint_override.unwrap_or(46);
    let mid = tint_override.unwrap_or(47);
    let lit = tint_override.unwrap_or(48);
    let skin = tint_override.unwrap_or(49);
    let scarf_d = tint_override.unwrap_or(50);
    let scarf_l = tint_override.unwrap_or(51);

    let bob = match pose {
        ActorPose::Idle => ((tick * TAU * 0.5).sin() * 1.0).round() as i32,
        ActorPose::FloatCast => -8 + ((tick * TAU).sin() * 1.8).round() as i32,
        _ => 0,
    };
    let lean = match pose {
        ActorPose::Dash => 4 * f,
        ActorPose::Punch => 3 * f,
        ActorPose::Slam => 5 * f,
        ActorPose::Crouch => 2 * f,
        ActorPose::Uppercut => 1 * f,
        _ => 0,
    };
    let torso_h = match pose {
        ActorPose::Crouch => 8,
        ActorPose::Slam => 7,
        _ => 10,
    };
    let hip_y = foot_y - match pose {
        ActorPose::Crouch => 7,
        ActorPose::Slam => 6,
        _ => 10,
    } + bob;
    let sh_y = hip_y - torso_h;
    let sh_x = foot_x + lean;

    if tint_override.is_none() {
        let shadow_rx = if matches!(pose, ActorPose::FloatCast) { 8.0 } else { 9.0 };
        fill_ellipse_disk(canvas, foot_x as f32, foot_y as f32 + 1.0, shadow_rx, 2.4, 35, 0.0);
    }

    // Flowing scarf / cape
    let wave = (tick * TAU).sin() * 2.5;
    let scarf_nodes = [
        (sh_x as f32 - f as f32 * 2.0, sh_y as f32 + 1.0, 2.2),
        (sh_x as f32 - f as f32 * 10.0, sh_y as f32 + 2.5 + wave * 0.6, 2.0),
        (sh_x as f32 - f as f32 * 18.0, sh_y as f32 + 5.0 - wave * 0.9, 1.2),
        (sh_x as f32 - f as f32 * 23.0, sh_y as f32 + 3.5 + wave * 0.4, 0.5),
    ];
    draw_tapered_ribbon(canvas, &scarf_nodes, scarf_d);
    draw_tapered_ribbon(
        canvas,
        &[
            (scarf_nodes[0].0, scarf_nodes[0].1 - 0.5, 0.9),
            (scarf_nodes[1].0, scarf_nodes[1].1 - 0.6, 0.7),
            (scarf_nodes[2].0, scarf_nodes[2].1 - 0.4, 0.5),
        ],
        scarf_l,
    );

    if matches!(pose, ActorPose::FloatCast) {
        // Tapered levitating mage mantle/robe instead of stiff rectangular legs!
        let sw = ((tick * TAU).cos() * 2.2).round() as i32;
        let robe_out = [
            (sh_x - 6, sh_y - 1),
            (sh_x + 6, sh_y - 1),
            (foot_x + 8 + sw, foot_y - 2 + bob),
            (foot_x + 2 + sw, foot_y + 2 + bob),
            (foot_x - 4 + sw, foot_y - 1 + bob),
            (foot_x - 9 + sw, foot_y + 1 + bob),
        ];
        fill_polygon(canvas, &robe_out, out);
        let robe_in = [
            (sh_x - 5, sh_y),
            (sh_x + 5, sh_y),
            (foot_x + 7 + sw, foot_y - 3 + bob),
            (foot_x + 2 + sw, foot_y + 1 + bob),
            (foot_x - 4 + sw, foot_y - 2 + bob),
            (foot_x - 8 + sw, foot_y + bob),
        ];
        fill_polygon(canvas, &robe_in, body);
        fill_polygon(
            canvas,
            &[(sh_x, sh_y), (sh_x + 5, sh_y), (foot_x + 6 + sw, foot_y - 3 + bob), (foot_x + 1 + sw, foot_y - 1 + bob)],
            mid,
        );
        draw_line(canvas, sh_x - 4, hip_y, sh_x + 4, hip_y, scarf_l);
    } else {
        let (lfoot, rfoot) = match pose {
            ActorPose::Dash => ((foot_x - 8 * f, foot_y), (foot_x + 6 * f, foot_y - 2)),
            ActorPose::Punch | ActorPose::Slam => ((foot_x - 7 * f, foot_y), (foot_x + 8 * f, foot_y)),
            ActorPose::Crouch => ((foot_x - 6 * f, foot_y), (foot_x + 6 * f, foot_y)),
            _ => ((foot_x - 4 * f, foot_y), (foot_x + 5 * f, foot_y)),
        };
        let draw_limb = |c: &mut IndexedCanvas, x0: i32, y0: i32, x1: i32, y1: i32, hw: f32, col: u8| {
            draw_tapered_ribbon(c, &[(x0 as f32, y0 as f32, hw + 0.9), (x1 as f32, y1 as f32, hw + 0.6)], out);
            draw_tapered_ribbon(c, &[(x0 as f32, y0 as f32, hw), (x1 as f32, y1 as f32, hw - 0.2)], col);
        };
        draw_limb(canvas, foot_x - 2 * f, hip_y, lfoot.0, lfoot.1, 1.5, body);
        draw_limb(canvas, foot_x + 2 * f, hip_y, rfoot.0, rfoot.1, 1.5, mid);

        let hip_w = 4;
        let sh_w = 5;
        fill_polygon(
            canvas,
            &[(foot_x - hip_w - 1, hip_y + 2), (foot_x + hip_w + 1, hip_y + 2), (sh_x + sh_w + 1, sh_y - 1), (sh_x - sh_w - 1, sh_y - 1)],
            out,
        );
        fill_polygon(
            canvas,
            &[(foot_x - hip_w, hip_y + 1), (foot_x + hip_w, hip_y + 1), (sh_x + sh_w, sh_y), (sh_x - sh_w, sh_y)],
            body,
        );
        fill_polygon(
            canvas,
            &[(sh_x, sh_y), (sh_x + sh_w * f.max(0) - sh_w * (-f).max(0), sh_y), (foot_x + (hip_w - 1) * f, hip_y), (foot_x, hip_y)],
            mid,
        );
        draw_line(canvas, foot_x - hip_w, hip_y - 1, foot_x + hip_w, hip_y - 1, scarf_l);
    }

    // Front arm / gauntlet / spell hand
    let (hand_x, hand_y) = match pose {
        ActorPose::Punch => (sh_x + 14 * f, sh_y + 2),
        ActorPose::Uppercut => (sh_x + 7 * f, sh_y - 12),
        ActorPose::Slam => (sh_x + 14 * f, foot_y - 1),
        ActorPose::Dash => (sh_x - 7 * f, sh_y + 5),
        ActorPose::Crouch => (sh_x + 6 * f, sh_y + 6),
        ActorPose::FloatCast => (sh_x + 10 * f, sh_y - 4),
        ActorPose::Idle => (sh_x + 6 * f, sh_y + 4),
    };
    draw_tapered_ribbon(canvas, &[(sh_x as f32 + 2.0 * f as f32, sh_y as f32 + 1.0, 2.3), (hand_x as f32, hand_y as f32, 2.0)], out);
    draw_tapered_ribbon(canvas, &[(sh_x as f32 + 2.0 * f as f32, sh_y as f32 + 1.0, 1.4), (hand_x as f32, hand_y as f32, 1.2)], lit);
    fill_circle(canvas, hand_x, hand_y, 2, out);
    fill_circle(
        canvas,
        hand_x,
        hand_y,
        1,
        if matches!(pose, ActorPose::Punch | ActorPose::Slam | ActorPose::Uppercut) { scarf_l } else { skin },
    );

    // Head + hair crest + crisp eye slit
    let hx = sh_x + f;
    let hy = sh_y - 5;
    fill_circle(canvas, hx, hy, 4, out);
    fill_circle(canvas, hx, hy, 3, body);
    fill_rect(canvas, hx + (if f > 0 { 0 } else { -2 }), hy - 1, 2, 2, skin);
    draw_line(canvas, hx - 2 * f, hy - 3, hx - 5 * f, hy - 5, out);
    draw_line(canvas, hx - 1 * f, hy - 3, hx - 4 * f, hy - 4, lit);
    if tint_override.is_none() {
        canvas.set_pixel(hx + 2 * f, hy - 1, 63);
    }
}

/// Horned armored rune sentinel / stone knight (replaces blocky box dummy!).
fn draw_actor_golem(
    canvas: &mut IndexedCanvas,
    foot_x: i32,
    foot_y: i32,
    recoil_x: i32,
    tilt_px: i32,
    hit_flash: bool,
) {
    let out = if hit_flash { 63 } else { 45 };
    let body = if hit_flash { 63 } else { 46 };
    let mid = if hit_flash { 24 } else { 47 };
    let hi = if hit_flash { 63 } else { 48 };
    let eye = if hit_flash { 63 } else { 62 };

    let bx = foot_x + recoil_x;
    let tx = bx + tilt_px;
    if !hit_flash {
        fill_ellipse_disk(canvas, bx as f32, foot_y as f32 + 1.0, 13.0, 2.8, 35, 0.0);
    }

    // Greaved boots planted firmly
    fill_polygon(canvas, &[(bx - 8, foot_y + 1), (bx - 2, foot_y + 1), (bx - 3, foot_y - 10), (bx - 7, foot_y - 10)], out);
    fill_polygon(canvas, &[(bx - 7, foot_y), (bx - 3, foot_y), (bx - 4, foot_y - 9), (bx - 6, foot_y - 9)], body);
    fill_polygon(canvas, &[(bx + 2, foot_y + 1), (bx + 8, foot_y + 1), (bx + 7, foot_y - 10), (bx + 3, foot_y - 10)], out);
    fill_polygon(canvas, &[(bx + 3, foot_y), (bx + 7, foot_y), (bx + 6, foot_y - 9), (bx + 4, foot_y - 9)], mid);

    // Tapered chest cuirass + waist fauld
    fill_polygon(canvas, &[(bx - 7, foot_y - 9), (bx + 7, foot_y - 9), (tx + 12, foot_y - 25), (tx - 11, foot_y - 25)], out);
    fill_polygon(canvas, &[(bx - 6, foot_y - 10), (bx + 6, foot_y - 10), (tx + 10, foot_y - 24), (tx - 9, foot_y - 24)], body);
    fill_polygon(canvas, &[(tx - 9, foot_y - 24), (tx + 2, foot_y - 24), (bx, foot_y - 10), (bx - 6, foot_y - 10)], mid);
    draw_line(canvas, tx - 9, foot_y - 24, tx + 9, foot_y - 24, hi);

    // Chunky shoulder pauldrons
    fill_polygon(canvas, &[(tx - 14, foot_y - 20), (tx - 7, foot_y - 26), (tx - 4, foot_y - 22), (tx - 10, foot_y - 17)], out);
    fill_polygon(canvas, &[(tx - 13, foot_y - 20), (tx - 7, foot_y - 25), (tx - 6, foot_y - 22), (tx - 10, foot_y - 18)], mid);
    fill_polygon(canvas, &[(tx + 14, foot_y - 20), (tx + 8, foot_y - 26), (tx + 5, foot_y - 22), (tx + 11, foot_y - 17)], out);
    fill_polygon(canvas, &[(tx + 13, foot_y - 20), (tx + 8, foot_y - 25), (tx + 6, foot_y - 22), (tx + 11, foot_y - 18)], body);
    draw_line(canvas, tx - 12, foot_y - 21, tx - 7, foot_y - 25, hi);

    // Diamond chest rune core
    draw_diamond_shard(canvas, tx as f32, foot_y as f32 - 17.0, 4.0, 3.0, PI * 0.5, out, body, eye);

    // Horned sentinel helm
    fill_polygon(canvas, &[(tx - 5, foot_y - 24), (tx + 5, foot_y - 24), (tx + 6, foot_y - 31), (tx, foot_y - 34), (tx - 6, foot_y - 31)], out);
    fill_polygon(canvas, &[(tx - 4, foot_y - 25), (tx + 4, foot_y - 25), (tx + 5, foot_y - 30), (tx, foot_y - 33), (tx - 5, foot_y - 30)], mid);
    draw_line(canvas, tx - 4, foot_y - 31, tx - 8, foot_y - 36, out);
    draw_line(canvas, tx - 4, foot_y - 30, tx - 7, foot_y - 35, hi);
    draw_line(canvas, tx + 4, foot_y - 31, tx + 8, foot_y - 36, out);
    draw_line(canvas, tx + 4, foot_y - 30, tx + 7, foot_y - 35, body);
    draw_line(canvas, tx - 3, foot_y - 28, tx + 2, foot_y - 28, eye);
}

// ===========================================================================
// Stage 1 Palettes & Renderer — Boss Telegraph & Celestial Pillar (MapleStory)
// ===========================================================================

const S1_W: u32 = 192;
const S1_H: u32 = 112;
const S1_FLOOR_Y: i32 = 82;
const S1_PILLAR_X: f32 = 112.0;

const S1_ASTRAL_HEX: [&str; 64] = [
    "#06050d",
    "#090814", "#0e0c1f", "#141129", "#1b1736", "#231e45",
    "#2c2654", "#362f66", "#423978", "#50468c", "#6257a1",
    "#9da8d4", "#d9e2ff",
    "#2b1b0a", "#4d2f0c", "#78490f", "#a86812", "#d48a14", "#f2ad1b",
    "#ffcb33", "#ffe166", "#fff09e", "#fff8cc", "#fffde8", "#ffffff",
    "#18163b", "#262359", "#3b3880", "#5554ad", "#7376d9",
    "#949bff", "#b6bdff", "#d4d9ff", "#e8ebff", "#f7f8ff",
    "#05040a", "#11101d", "#181728", "#201e33", "#2b2842",
    "#3a3657", "#4d476e", "#635c87", "#7d74a1", "#9b91b8",
    "#08060e", "#181524", "#2e2a42", "#4b4666", "#e6c3a8",
    "#574616", "#f2b82e", "#fff4c9",
    "#161321", "#282338", "#3e3752", "#595070", "#7d6847",
    "#322c4a", "#524670", "#82708f",
    "#7a1e38", "#ff5278", "#ffffff",
];

const S1_CRIMSON_HEX: [&str; 64] = [
    "#080409",
    "#0d070f", "#140b17", "#1c1020", "#26162b", "#321d38",
    "#402647", "#4f3057", "#613c6b", "#754b80", "#8c5d96",
    "#d49eb3", "#ffdde8",
    "#26080f", "#4a0e1a", "#751427", "#a61c36", "#d62947", "#f5425f",
    "#ff667e", "#ff8fa0", "#ffb8c3", "#ffdbe0", "#fff0f2", "#ffffff",
    "#2e1b0a", "#4d2f0e", "#734712", "#a16618", "#cc8822",
    "#eda934", "#ffc85c", "#ffde8f", "#fff0c2", "#fff9e6",
    "#060308", "#130d17", "#1b1321", "#251a2c", "#32243b",
    "#42314d", "#564063", "#6d537a", "#876b94", "#a58ab0",
    "#09050b", "#1c1421", "#33263b", "#54415e", "#e8c4b0",
    "#591624", "#ff4769", "#ffe0e6",
    "#1a121f", "#2e2136", "#45334f", "#61496e", "#8a5260",
    "#3a263b", "#5c3b59", "#8f5f82",
    "#733c0a", "#ffbe3b", "#ffffff",
];

const S1_CYAN_HEX: [&str; 64] = [
    "#04080d",
    "#070e16", "#0b1621", "#101f2e", "#162a3d", "#1e374f",
    "#274663", "#315678", "#3e698f", "#4d7da6", "#6094bd",
    "#9ed0e0", "#dcf4ff",
    "#062026", "#0a3942", "#0f5b66", "#14828f", "#1aadba", "#28d4de",
    "#4ceaf0", "#7df5f7", "#b0faf9", "#d9fdfc", "#f0fffe", "#ffffff",
    "#141b3d", "#202b5c", "#304182", "#455dad", "#607bd6",
    "#809af5", "#a6bafb", "#cbd7ff", "#e6ecff", "#f5f8ff",
    "#04070a", "#0d141c", "#141f2b", "#1d2c3d", "#273b52",
    "#354e69", "#466482", "#5a7c9e", "#7396b8", "#91b3d1",
    "#050a0f", "#141f2b", "#26384a", "#3f5870", "#e6ccb8",
    "#144f59", "#34e0ea", "#d9ffff",
    "#111a24", "#202e3d", "#314459", "#465f7a", "#477c85",
    "#243b4f", "#3d5e78", "#6590ad",
    "#6e280f", "#ff9d3b", "#ffffff",
];

const S1_DARK_HEX: [&str; 64] = [
    "#060507",
    // 1..=10 Char-obsidian gothic cathedral
    "#08070a", "#0d0b10", "#131016", "#1a161d", "#221d26",
    "#2b252e", "#352e38", "#403842", "#4d434d", "#5c5059",
    // 11..=12 Pale bone rosette
    "#756b65", "#a89d94",
    // 13..=24 Dark Fantasy: blood-rust -> scorched amber -> pale bone-ivory core
    "#240c0a", "#471611", "#702216", "#9e341b", "#c94d22", "#e36e30",
    "#f09348", "#f7b86e", "#fad8a0", "#fceccf", "#fff6e6", "#ffffff",
    // 25..=34 Tarnished antique iron / ash silver
    "#1c1a21", "#2b2833", "#3d3947", "#524d5c", "#6b6473",
    "#877f8c", "#a69ea8", "#c4bdc4", "#e0dbe0", "#f5f2f5",
    // 35..=44 Charred basalt floor
    "#050406", "#0f0d10", "#161418", "#1f1c21", "#29252b",
    "#363038", "#453e47", "#574e57", "#6b6169", "#857980",
    // 45..=52 Hero dark hunter
    "#050406", "#141114", "#292328", "#423a40", "#cca994",
    "#47151a", "#c93b3b", "#f0d5cf",
    // 53..=60 Ash smoke & warm ember rim
    "#120f12", "#241e21", "#383033", "#4f4445", "#824e3b",
    "#262026", "#3d3138", "#614c52",
    // 61..=63 Dried blood telegraph
    "#5e111a", "#cf303e", "#ffffff",
];

const S1_PASTEL_HEX: [&str; 64] = [
    "#191b33",
    // 1..=10 Dreamy periwinkle twilight sanctuary (keeps pure-white core popping!)
    "#1d1f38", "#242745", "#2c3054", "#363b66", "#424878",
    "#50578c", "#6068a1", "#737bb5", "#8991c7", "#a1a9d9",
    // 11..=12 Warm pearl rose window
    "#e6c8d8", "#fff5f9",
    // 13..=24 Pastel Sacred Light: lilac-rose -> peach -> champagne gold -> pearl white
    "#422a40", "#693e59", "#965870", "#c27684", "#e09899", "#f2b8a5",
    "#fad1b4", "#ffe4c9", "#fff0db", "#fff7eb", "#fffcf5", "#ffffff",
    // 25..=34 Pastel sky-hydrangea chevrons
    "#2f426e", "#435d94", "#5c7cb8", "#7b9fd6", "#9ec0eb",
    "#bdd9f5", "#d4e8fa", "#e6f2fc", "#f2f8ff", "#fafcff",
    // 35..=44 Silky dusk-lavender marble
    "#17172b", "#21213b", "#2c2c4d", "#393961", "#484875",
    "#5a5a8c", "#6f6ea3", "#8786ba", "#a1a0cc", "#bfbede",
    // 45..=52 Light paladin silhouette
    "#1c1930", "#322e4f", "#504a75", "#766f9e", "#f2d6c4",
    "#8f4e73", "#ff9ec2", "#fff0f6",
    // 53..=60 Soft lavender cloud & warm sheen
    "#2a2640", "#403b59", "#5c5578", "#7d7599", "#bd95a3",
    "#3a385c", "#595580", "#827da8",
    // 61..=63 Soft rose-coral telegraph
    "#964262", "#ffa8c2", "#ffffff",
];

fn build_stage1_bg(pal: &Palette) -> Result<IndexedCanvas, String> {
    let mut c = IndexedCanvas::new(S1_W, S1_H, pal.clone(), 1)?;
    for y in 0..S1_FLOOR_Y {
        let t = y as f32 / S1_FLOOR_Y as f32;
        draw_line(&mut c, 0, y, S1_W as i32 - 1, y, (1.0 + t * 4.2).clamp(1.0, 5.0) as u8);
    }
    for &px in &[14, 48, 152, 178] {
        fill_rect(&mut c, px - 6, 0, 12, S1_FLOOR_Y, 2);
        draw_line(&mut c, px - 6, 0, px - 6, S1_FLOOR_Y - 1, 3);
        draw_line(&mut c, px + 5, 0, px + 5, S1_FLOOR_Y - 1, 4);
        fill_rect(&mut c, px - 8, 22, 16, 4, 4);
        fill_rect(&mut c, px - 9, S1_FLOOR_Y - 6, 18, 6, 3);
        draw_line(&mut c, px - 9, S1_FLOOR_Y - 6, px + 8, S1_FLOOR_Y - 6, 5);
    }
    // Rosette stained-glass window offset cleanly left of the pillar (protected 11-12)
    fill_circle(&mut c, 82, 28, 16, 4);
    fill_circle(&mut c, 82, 28, 13, 2);
    for k in 0..8 {
        let a = k as f32 * PI / 4.0;
        draw_line(&mut c, 82, 28, 82 + (a.cos() * 12.0).round() as i32, 28 + (a.sin() * 12.0).round() as i32, 6);
    }
    fill_circle(&mut c, 82, 28, 5, 11);
    fill_circle(&mut c, 82, 28, 2, 12);
    fill_rect(&mut c, 0, 0, S1_W as i32, 6, 1);
    draw_line(&mut c, 0, 6, S1_W as i32 - 1, 6, 3);

    for y in S1_FLOOR_Y..S1_H as i32 {
        let t = (y - S1_FLOOR_Y) as f32 / (S1_H as i32 - S1_FLOOR_Y) as f32;
        draw_line(&mut c, 0, y, S1_W as i32 - 1, y, if t < 0.14 { 39 } else if t < 0.45 { 37 } else { 36 });
    }
    draw_line(&mut c, 0, S1_FLOOR_Y, S1_W as i32 - 1, S1_FLOOR_Y, 40);
    for k in -4..=4 {
        draw_line(&mut c, 96 + k * 14, S1_FLOOR_Y + 1, 96 + k * 28, S1_H as i32 - 1, 35);
    }
    draw_line(&mut c, 0, S1_FLOOR_Y + 9, S1_W as i32 - 1, S1_FLOOR_Y + 9, 38);
    draw_line(&mut c, 0, S1_FLOOR_Y + 20, S1_W as i32 - 1, S1_FLOOR_Y + 20, 38);
    Ok(c)
}

fn render_stage1_frame(
    sp_pal: &Palette,
    i: usize,
) -> Result<(IndexedCanvas, IndexedCanvas, IndexedCanvas, f32), String> {
    let mut glow = IndexedCanvas::new(S1_W, S1_H, sp_pal.clone(), 0)?;
    let mut vfx = IndexedCanvas::new(S1_W, S1_H, sp_pal.clone(), 0)?;
    let mut actor = IndexedCanvas::new(S1_W, S1_H, sp_pal.clone(), 0)?;

    let cy = S1_FLOOR_Y as f32 + 10.0;
    let max_rx = 34.0;
    let max_ry = 10.0;
    let tick = i as f32 / 16.0;

    let hero_pose = match i {
        0..=1 => ActorPose::Idle,
        2..=5 => ActorPose::Crouch,
        6..=9 => ActorPose::Dash,
        _ => ActorPose::Idle,
    };
    let hero_x = match i { 6 => 39, 7..=8 => 37, 9 => 40, _ => 42 };
    draw_actor_fighter(&mut actor, hero_x, S1_FLOOR_Y + 10, 1, hero_pose, tick * 2.0, None);

    let dim_strength = match i {
        0..=2 => 0.0,
        3 => 0.22,
        4 => 0.44,
        5 => 0.62,
        6..=7 => 0.78,
        8 => 0.60,
        9 => 0.40,
        10 => 0.20,
        _ => 0.0,
    };
    let frame_slide = match i {
        4 => 0.35,
        5 => 0.70,
        6 => 1.0,
        7 => 0.85,
        8 => 0.55,
        9 => 0.25,
        _ => 0.0,
    };

    // 1. Telegraph phase (F01..F06): readable rim + expanding fill-up + concentric star rune!
    if i <= 5 {
        let fill_t = clamp01((i as f32 + 0.8) / 5.0);
        let is_lock = i == 5;
        let rim_col = if is_lock { 63 } else { 62 };
        let fill_col = if is_lock { 18 } else { 61 };
        fill_ellipse_disk(&mut glow, S1_PILLAR_X, cy, max_rx + 5.0, max_ry + 2.0, 14, 0.38);
        fill_ellipse_disk(&mut vfx, S1_PILLAR_X, cy, max_rx * fill_t, max_ry * fill_t, fill_col, 0.0);
        if fill_t > 0.25 {
            fill_ellipse_disk(&mut vfx, S1_PILLAR_X, cy, max_rx * fill_t * 0.74, max_ry * fill_t * 0.74, if is_lock { 21 } else { 17 }, 0.0);
        }
        draw_ellipse_ring_split(&mut vfx, S1_PILLAR_X, cy, max_rx, max_ry, 2.0, 0, 0, 0.0, rim_col);
        draw_ellipse_ring_split(&mut vfx, S1_PILLAR_X, cy, max_rx * 0.74, max_ry * 0.74, 1.3, 0, 12, i as f32 * 0.35, if is_lock { 63 } else { 22 });
        // Keep the 4-point star motif crisp even on Lock Flash (no solid white pancake!)
        draw_star_sigil(&mut vfx, S1_PILLAR_X, cy, max_rx * 0.56 * fill_t.max(0.4), max_rx * 0.14 * fill_t.max(0.4), 4, i as f32 * 0.2, 0.29, if is_lock { 63 } else { 22 }, 63);
        if i >= 2 {
            let line_col = if is_lock { 63 } else if i >= 4 { 23 } else { 62 };
            for y in 4..(cy as i32 - 2) {
                if is_lock || (y + i as i32) % 3 != 0 {
                    vfx.set_pixel(S1_PILLAR_X as i32, y, line_col);
                }
            }
            draw_star_sigil(&mut vfx, S1_PILLAR_X, 11.0, 4.0 + i as f32 * 1.4, 1.5, 4, i as f32 * 0.25, 1.0, 29, 63);
        }
    }

    // 2. Strike & Organic Tapered 3-Tier Additive Pyramid Pillar (NO hard rectangular glow box!)
    if (6..=10).contains(&i) {
        let power: f32 = match i { 6 => 1.0, 7 => 0.90, 8 => 0.70, 9 => 0.42, _ => 0.18 };
        let core_hw = (6.5 * power).max(1.0);
        let mid_hw = (15.0 * power).max(2.0);
        let outer_hw = (27.0 * power).max(4.0);
        let px = S1_PILLAR_X;
        let top_y = 0;
        let bot_y = cy as i32 + 1;

        // Soft feathered wavy outer glow (tier 1 on `glow` -> `lut_add`)
        for y in top_y..bot_y {
            let flare = 1.0 + ((y as f32 / bot_y as f32).powf(2.6) * 0.35);
            let wave = ((y as f32 * 0.16) + i as f32 * 1.3).sin() * 2.5 * power;
            let hw = (outer_hw * flare + wave).round() as i32;
            let inner = (mid_hw * flare).round() as i32;
            for x in (px as i32 - hw)..=(px as i32 + hw) {
                let d = (x - px as i32).abs();
                if d <= inner {
                    glow.set_pixel(x, y, 16);
                } else {
                    let frac = 1.0 - (d - inner) as f32 / (hw - inner).max(1) as f32;
                    if bayer4(x, y) < frac * 0.85 {
                        glow.set_pixel(x, y, 14);
                    }
                }
            }
        }
        draw_soft_halo_ring(&mut glow, px, cy, 8.0, max_rx * 1.45, 0.30, 16, 14);

        // Tier 2 (rich amber/gold mid body) & Tier 3 (razor ivory-white core)
        for y in top_y..bot_y {
            let flow = ((y as f32 * 0.22) + (i as f32 * 1.5)).sin();
            let wobble = (flow * 1.4 * power).round() as i32;
            let flare = 1.0 + ((y as f32 / bot_y as f32).powf(3.0) * 0.28);
            let mw = ((mid_hw * flare) + flow * 2.0 * power).max(1.0).round() as i32;
            draw_line(&mut vfx, px as i32 - mw + wobble, y, px as i32 + mw + wobble, y, 18);
            let m2 = (mw as f32 * 0.72).max(1.0) as i32;
            draw_line(&mut vfx, px as i32 - m2, y, px as i32 + m2, y, 21);
            let cw = (core_hw * flare).round() as i32;
            if cw >= 1 {
                draw_line(&mut vfx, px as i32 - cw, y, px as i32 + cw, y, if i == 6 { 63 } else { 24 });
            }
        }
        // Upward-scrolling celestial aura rings hugging the pillar
        if power > 0.35 {
            for k in 0..3 {
                let cy_band = (bot_y as f32 - 14.0 - ((i as f32 * 10.0 + k as f32 * 25.0) % 70.0)).max(8.0);
                let bw = mid_hw * 1.38;
                draw_crescent_arc(&mut vfx, px, cy_band, bw, bw * 0.22, 0.0, 0.12, PI - 0.12, 1.8 * power, 0.5, 31);
                draw_crescent_arc(&mut vfx, px, cy_band - 1.0, bw * 0.88, bw * 0.18, 0.0, 0.2, PI - 0.2, 0.9 * power, 0.5, 63);
            }
        }
        let ring_r = lerp(24.0, 62.0, (i - 6) as f32 / 4.0);
        draw_ellipse_ring_split(&mut vfx, px, cy, ring_r, ring_r * 0.29, (3.2 * power).max(1.0), 0, 0, 0.0, 22);
        draw_ellipse_ring_split(&mut vfx, px, cy, ring_r * 0.72, ring_r * 0.21, 1.4, 0, 10, i as f32 * 0.3, 63);
        draw_star_sigil(&mut vfx, px, cy, 18.0 * power + 4.0, 4.0 * power, 8, i as f32 * 0.18, 0.36, 22, 63);
        draw_star_sigil(&mut vfx, px, 10.0, 14.0 * power + 3.0, 3.0 * power, 4, 0.0, 0.7, 30, 63);
        for k in 0..8 {
            let seed = k as u32 + 101;
            let dir = if k % 2 == 0 { 1.0 } else { -1.0 };
            let prog = (i - 6) as f32 / 4.0;
            let sx = px + dir * (10.0 + prog * (22.0 + hash2(k, 1, seed) * 28.0));
            let sy = cy - 6.0 - hash2(k, 2, seed) * 44.0 - prog * 14.0 + prog * prog * 18.0;
            draw_star_sigil(&mut vfx, sx, sy, 3.2 * power + 1.0, 0.8, 4, 0.0, 1.0, 21, 63);
        }
        let d_off = 16.0 + (i - 6) as f32 * 9.0;
        draw_dust_puff(&mut vfx, px - d_off, cy - 2.0, 6.5 * power + 2.5, 0.65, 53, 54, 55, 56, 57);
        draw_dust_puff(&mut vfx, px + d_off, cy - 2.0, 6.5 * power + 2.5, 0.65, 53, 54, 55, 56, 57);
    }

    // 3. Lingering residual floor rune & fading thread (F11..F15)
    if i >= 11 {
        let fade = 1.0 - (i - 10) as f32 / 6.0;
        if i <= 12 {
            for y in 4..(cy as i32) {
                if i == 11 || y % 2 == 0 {
                    vfx.set_pixel(S1_PILLAR_X as i32, y, if i == 11 { 23 } else { 19 });
                }
            }
        }
        let rune_rx = max_rx * (0.96 + (1.0 - fade) * 0.12);
        draw_ellipse_ring_split(&mut glow, S1_PILLAR_X, cy, rune_rx, rune_rx * 0.29, 1.5, 0, if i >= 14 { 10 } else { 0 }, 0.15, if i <= 12 { 19 } else { 15 });
        draw_star_sigil(&mut vfx, S1_PILLAR_X, cy, rune_rx * 0.45 * fade, rune_rx * 0.12 * fade, 4, 0.15, 0.29, if i <= 12 { 20 } else { 16 }, 22);
        for k in 0..5 {
            let ex = S1_PILLAR_X + (hash2(k, 9, 44) - 0.5) * 44.0;
            let ey = cy - 4.0 - (i - 10) as f32 * 5.0 - hash2(k, 3, 44) * 18.0;
            if ey > 8.0 && i <= 14 {
                vfx.set_pixel(ex.round() as i32, ey.round() as i32, 22);
                vfx.set_pixel(ex.round() as i32 + 1, ey.round() as i32, 20);
            }
        }
    }

    if frame_slide > 0.02 {
        draw_framing_corners(&mut vfx, frame_slide, 1, 61, if i == 6 { 63 } else { 22 });
    }

    Ok((actor, glow, vfx, dim_strength))
}

// ===========================================================================
// Stage 2 Palettes & Renderer — 2.5D Dual Aura & Ground Breaker (DNF)
// ===========================================================================

const S2_W: u32 = 192;
const S2_H: u32 = 112;
const S2_FLOOR_Y: i32 = 84;
const S2_HERO_X: i32 = 78;
const S2_HIT_X: f32 = 104.0;
const S2_GOLEM_X: i32 = 138;

const S2_AMBER_HEX: [&str; 64] = [
    "#06070c",
    "#0b0c14", "#111320", "#171a2b", "#1e2238", "#262b45",
    "#303654", "#3b4263", "#485075", "#566087", "#68739c",
    "#f28d24", "#ffe178",
    "#261006", "#4a1f0a", "#78320d", "#ad4a10", "#de6814", "#f58c1e",
    "#ffaf36", "#ffcf5e", "#ffe68f", "#fff4c2", "#fffce3", "#ffffff",
    "#12243b", "#1c3c63", "#26588c", "#3478b5", "#4899d9",
    "#66b8f2", "#8fd1ff", "#bae5ff", "#dcf2ff", "#f2faff",
    "#050408", "#13131c", "#1c1c29", "#262636", "#333347",
    "#44445c", "#585873", "#70708f", "#8a8aab", "#a8a8c7",
    "#08070d", "#1a1826", "#302d42", "#4e4966", "#e6c1a5",
    "#5c280e", "#ff9d2e", "#fff0c2",
    "#18141c", "#2e2633", "#453a4a", "#635366", "#996845",
    "#302d45", "#4d4666", "#7a6d8f",
    "#8f2b14", "#ff6830", "#ffffff",
];

const S2_VIOLET_HEX: [&str; 64] = [
    "#07050c",
    "#0c0914", "#120d1f", "#19122b", "#221938", "#2c2047",
    "#372957", "#443369", "#523f7d", "#634c91", "#765ca8",
    "#e04d72", "#ffb3c6",
    "#210626", "#400a47", "#66116e", "#911a99", "#bf2bc2", "#e34be0",
    "#f573f0", "#ff9efa", "#ffc4fc", "#ffe3fe", "#fff5ff", "#ffffff",
    "#360812", "#590d1f", "#851430", "#b51e43", "#e02f58",
    "#f75478", "#ff809a", "#ffadb9", "#ffd6dc", "#fff0f2",
    "#060408", "#15111c", "#1e1929", "#292236", "#372e47",
    "#493d5c", "#5e4f73", "#76648f", "#917dab", "#b09bc7",
    "#09060d", "#1d1626", "#362a42", "#574566", "#e6c3b0",
    "#4a1152", "#ee59eb", "#ffd9ff",
    "#1a131f", "#302438", "#483752", "#664f73", "#8f547a",
    "#342447", "#52386e", "#825aa3",
    "#8f1436", "#ff3b6b", "#ffffff",
];

const S2_AZURE_HEX: [&str; 64] = [
    "#04080c",
    "#080f14", "#0c171f", "#11202b", "#172b38", "#1f3847",
    "#284659", "#32566b", "#3e6980", "#4d7d96", "#5f93ad",
    "#30c9d4", "#bafaff",
    "#061b2e", "#0a3154", "#0f4e82", "#1770b5", "#2496de", "#3ab8f5",
    "#61d2ff", "#8fe2ff", "#bdeeff", "#dcf6ff", "#f2fcff", "#ffffff",
    "#2e2008", "#4f370c", "#785310", "#a67516", "#d49b20",
    "#f2be38", "#ffda66", "#ffe99e", "#fff4c9", "#fffae8",
    "#04070a", "#0f151c", "#172029", "#202b36", "#2b3947",
    "#3a4c5c", "#4b6173", "#60798f", "#7894ab", "#96b3c7",
    "#050a0f", "#142029", "#263a47", "#405c6e", "#e6c6b2",
    "#104870", "#47c2ff", "#d9f7ff",
    "#121921", "#222e3b", "#344454", "#4a5f73", "#4c788a",
    "#22394a", "#385b73", "#5f8aa6",
    "#734c0a", "#ffbe3b", "#ffffff",
];

const S2_DARK_HEX: [&str; 64] = [
    "#050607",
    // 1..=10 Wet catacomb stone
    "#070a09", "#0c100f", "#111715", "#18201d", "#202925",
    "#29332e", "#334039", "#3f4d45", "#4c5c52", "#5c6e62",
    // 11..=12 Dim tallow brazier
    "#b86c2a", "#e8c484",
    // 13..=24 Dark Fantasy: Abyssal Blight (moss-black -> eldritch emerald -> pale verdigris bone)
    "#08140f", "#0f261c", "#183d2c", "#245940", "#327855", "#46996c",
    "#63ba86", "#8cd4a5", "#bae8c7", "#dff5e4", "#f2fcf4", "#ffffff",
    // 25..=34 Oxidized tarnished brass / rust sparks
    "#291a0f", "#452c19", "#694224", "#8f5c32", "#b87c44",
    "#d49e5e", "#e6bf85", "#f0d9af", "#f7ebd2", "#fcf7ec",
    // 35..=44 Charcoal slate & bone rubble
    "#040505", "#0e100f", "#161918", "#1f2422", "#2a302d",
    "#38403c", "#48524d", "#5b6660", "#707d75", "#8a998f",
    // 45..=52 Worn iron knight & blight fighter
    "#060708", "#151817", "#282e2b", "#424a45", "#ccb09d",
    "#1e4a35", "#5cb882", "#daf2e0",
    // 53..=60 Cold tomb ash & pale green bounce rim
    "#111413", "#212624", "#343b38", "#4a544f", "#5e7d6c",
    "#1d2925", "#31423c", "#4f695e",
    // 61..=63 Dried rust accent
    "#662614", "#c95b34", "#ffffff",
];

const S2_PASTEL_HEX: [&str; 64] = [
    "#181930",
    // 1..=10 Serene indigo-lavender courtyard
    "#1c1d33", "#232540", "#2b2d4f", "#353861", "#414473",
    "#4f5287", "#5f629c", "#7275b0", "#878ac4", "#9fa2d6",
    // 11..=12 Warm peach lantern brazier
    "#f2a68d", "#ffede0",
    // 13..=24 Pastel Sacred Light: Celestial Blossom (wisteria -> sakura -> apricot -> pearl)
    "#382240", "#5e3666", "#8c5087", "#ba6fa3", "#db93bb", "#f0b4cf",
    "#f7cce0", "#fce0ea", "#ffedf2", "#fff5f8", "#fffafc", "#ffffff",
    // 25..=34 Soft mint-aqua dew sparks
    "#234a4d", "#366e70", "#4f9491", "#70b8b2", "#94d4cd",
    "#b8e6e0", "#d4f2ee", "#e6f7f5", "#f2fcfb", "#fafefe",
    // 35..=44 Muted lilac stone & cream rubble
    "#161529", "#211f38", "#2d2a4a", "#3a375e", "#4a4673",
    "#5e598a", "#746fa1", "#8d87b8", "#a8a2cc", "#c7c2de",
    // 45..=52 Blossom monk silhouette
    "#1e1830", "#342c4d", "#524773", "#786c9c", "#f5d8c8",
    "#994c78", "#ff9ec4", "#fff0f6",
    // 53..=60 Warm cream-lilac dust puffs
    "#2c2438", "#423752", "#5e5070", "#7f6e91", "#c795ad",
    "#3d3559", "#5c527d", "#877ba8",
    // 61..=63 Soft sakura accent
    "#99426c", "#ff99bf", "#ffffff",
];

fn build_stage2_bg(pal: &Palette) -> Result<IndexedCanvas, String> {
    let mut c = IndexedCanvas::new(S2_W, S2_H, pal.clone(), 1)?;
    for y in 0..S2_FLOOR_Y {
        let t = y as f32 / S2_FLOOR_Y as f32;
        draw_line(&mut c, 0, y, S2_W as i32 - 1, y, (1.0 + t * 3.8).clamp(1.0, 5.0) as u8);
    }
    fill_rect(&mut c, 0, S2_FLOOR_Y - 14, S2_W as i32, 14, 3);
    draw_line(&mut c, 0, S2_FLOOR_Y - 14, S2_W as i32 - 1, S2_FLOOR_Y - 14, 5);
    for &ax in &[20, 66, 114, 162] {
        fill_rect(&mut c, ax - 8, 12, 16, S2_FLOOR_Y - 12, 2);
        draw_line(&mut c, ax - 8, 12, ax - 8, S2_FLOOR_Y - 1, 4);
        draw_line(&mut c, ax + 7, 12, ax + 7, S2_FLOOR_Y - 1, 3);
        fill_rect(&mut c, ax - 10, 8, 20, 5, 4);
        draw_line(&mut c, ax - 10, 8, ax + 9, 8, 6);
    }
    fill_rect(&mut c, 28, S2_FLOOR_Y - 12, 6, 12, 45);
    fill_rect(&mut c, 26, S2_FLOOR_Y - 15, 10, 3, 4);
    fill_circle(&mut c, 31, S2_FLOOR_Y - 17, 2, 11);
    c.set_pixel(31, S2_FLOOR_Y - 18, 12);

    for y in S2_FLOOR_Y..S2_H as i32 {
        let t = (y - S2_FLOOR_Y) as f32 / (S2_H as i32 - S2_FLOOR_Y) as f32;
        draw_line(&mut c, 0, y, S2_W as i32 - 1, y, if t < 0.12 { 39 } else if t < 0.55 { 37 } else { 36 });
    }
    draw_line(&mut c, 0, S2_FLOOR_Y, S2_W as i32 - 1, S2_FLOOR_Y, 40);
    for row_y in [S2_FLOOR_Y + 7, S2_FLOOR_Y + 16, S2_FLOOR_Y + 25] {
        if row_y < S2_H as i32 {
            draw_line(&mut c, 0, row_y, S2_W as i32 - 1, row_y, 35);
            draw_line(&mut c, 0, row_y + 1, S2_W as i32 - 1, row_y + 1, 38);
        }
    }
    for k in 0..8 {
        let x0 = k * 28 + 8;
        draw_line(&mut c, x0, S2_FLOOR_Y, x0 + 6, S2_FLOOR_Y + 7, 35);
        draw_line(&mut c, x0 + 16, S2_FLOOR_Y + 7, x0 + 22, S2_FLOOR_Y + 16, 35);
        draw_line(&mut c, x0 + 2, S2_FLOOR_Y + 16, x0 + 10, S2_H as i32 - 1, 35);
    }
    Ok(c)
}

fn render_stage2_frame(
    bg: &IndexedCanvas,
    pal: &Palette,
    sp_pal: &Palette,
    lut_add: &[u8],
    dim_lut: &[u8; 64],
    i: usize,
) -> Result<(IndexedCanvas, IndexedCanvas), String> {
    let mut c = bg.clone();
    let mut vfx_only = IndexedCanvas::new(S2_W, S2_H, sp_pal.clone(), 0)?;
    let mut back_glow = IndexedCanvas::new(S2_W, S2_H, sp_pal.clone(), 0)?;
    let mut front_vfx = IndexedCanvas::new(S2_W, S2_H, sp_pal.clone(), 0)?;
    let mut back_vfx = IndexedCanvas::new(S2_W, S2_H, sp_pal.clone(), 0)?;
    let mut actors = IndexedCanvas::new(S2_W, S2_H, sp_pal.clone(), 0)?;

    let ground_cy = S2_FLOOR_Y as f32 + 10.0;
    let tick = i as f32 / 16.0;

    let aura_power = match i {
        0 | 15 => 0.25,
        1 => 0.44,
        2 => 0.64,
        3 => 0.82,
        4..=6 => 1.0,
        7 => 0.90,
        8 => 0.74,
        9 => 0.56,
        10 => 0.40,
        _ => 0.28,
    };
    let h_x = match i {
        0 | 15 => S2_HERO_X,
        1..=3 => S2_HERO_X - 2,
        4..=5 => S2_HERO_X,
        6..=8 => S2_HERO_X + 10,
        9..=11 => S2_HERO_X + 8,
        _ => S2_HERO_X + 3,
    };
    let pose = match i {
        0 | 15 | 13 | 14 => ActorPose::Idle,
        1..=4 => ActorPose::Crouch,
        5 => ActorPose::Uppercut,
        6..=8 => ActorPose::Slam,
        _ => ActorPose::Idle,
    };

    // 1. DEPTH-ORDERED BACKGROUND LIGHTING *BEFORE* VFX & Actors! (ZERO grey circle!)
    let dim_strength = match i {
        3 => 0.25,
        4 => 0.50,
        5 => 0.70,
        6..=7 => 0.88,
        8 => 0.65,
        9 => 0.40,
        10 => 0.18,
        _ => 0.0,
    };
    apply_bg_vignette(&mut c, dim_lut, dim_strength, S2_HIT_X, ground_cy - 14.0, 62.0, 42.0);
    let l_int = match i { 6 => 0.44, 7 => 0.36, 8 => 0.26, 5 => 0.22, _ => 0.14 };
    let l_col = match pal.name.as_str() {
        "s2_violet64" => "#ea4fe8",
        "s2_azure64" => "#47c4ff",
        _ => "#ff9e2b",
    };
    let light = PointLightSpec {
        x: if i >= 6 && i <= 10 { S2_HIT_X } else { h_x as f32 },
        y: ground_cy - 10.0,
        radius: 50.0 + l_int * 28.0,
        color: l_col.into(),
        intensity: l_int,
        falloff: 1.8,
        blend: LightBlendMode::Screen,
        matrix: OrderedMatrix::Bayer8x8,
        orbit_radius: 0.0,
        orbit_phase_offset: 0.0,
        orbit_cycles: 1.0,
        pulse_amp: 0.0,
        pulse_cycles: 1.0,
        cast_shadows: false,
        occluder_indices: vec![],
        soft_radius: 0.0,
        occluder_front_lit: 0.0,
        exclude_indices: vec![11, 12, 35],
        palette_subset: vec![2, 3, 4, 5, 36, 37, 38, 39, 40, 44],
    };
    apply_point_light(&mut c, &light, None, tick)?;

    // 2. Persistent perspective floor cracks
    if (6..=14).contains(&i) {
        let reach = match i { 6 => 24.0, 7 => 44.0, _ => 52.0 };
        let glow_s = match i { 6..=7 => 0.95, 8 => 0.72, 9..=10 => 0.45, 11..=12 => 0.28, _ => 0.08 };
        draw_floor_crack(&mut c, S2_HIT_X, ground_cy, S2_FLOOR_Y, reach, 777, glow_s, 24, 19);
    }

    // 3. Back-Half Perspective Shockwave Rings (behind BOTH fighter & golem!)
    let shock_t = if i >= 6 && i <= 12 { Some((i - 6) as f32 / 6.0) } else { None };
    if let Some(st) = shock_t {
        let rx1 = lerp(16.0, 68.0, st.powf(0.65));
        let ry1 = rx1 * 0.27;
        let thick = lerp(4.2, 1.0, st);
        draw_ellipse_ring_split(&mut back_glow, S2_HIT_X, ground_cy, rx1 + 4.0, ry1 + 1.5, thick + 3.0, -1, 0, 0.0, 15);
        draw_ellipse_ring_split(&mut back_vfx, S2_HIT_X, ground_cy, rx1, ry1, thick, -1, if st > 0.65 { 14 } else { 0 }, st * 0.3, if st < 0.35 { 24 } else { 20 });
        if st < 0.75 {
            let rx2 = lerp(8.0, 44.0, st.powf(0.8));
            draw_ellipse_ring_split(&mut back_vfx, S2_HIT_X, ground_cy, rx2, rx2 * 0.27, lerp(2.6, 0.9, st), -1, 0, 0.0, 31);
        }
    }

    // 4. BLAZING WAVY S-CURVE BACK AURA (behind fighter silhouette — pure amber/violet/azure!)
    let aura_h = 26.0 * aura_power + 8.0;
    draw_soft_halo_ring(&mut back_glow, h_x as f32, ground_cy - 12.0, 4.0, 18.0 * aura_power + 6.0, 1.15, 16, 14);
    for k in 0..5 {
        let off = (k as f32 - 2.0) * (4.6 + aura_power * 2.0);
        let dir = if k < 2 { -1.0 } else if k > 2 { 1.0 } else { 0.0 };
        let sway = ((i as f32 * 0.85 + k as f32 * 1.35).sin()) * 3.8;
        let h_mult = if k == 2 { 1.15 } else if k == 1 || k == 3 { 0.92 } else { 0.70 };
        let nodes = [
            (h_x as f32 + off * 0.85, ground_cy + 1.0, 3.2 * aura_power + 0.8),
            (h_x as f32 + off * 1.25 + sway * 0.6, ground_cy - aura_h * 0.34 * h_mult, 2.8 * aura_power + 0.5),
            (h_x as f32 + off * 0.9 - sway * 0.8 + dir * 2.5, ground_cy - aura_h * 0.72 * h_mult, 1.5 * aura_power + 0.2),
            (h_x as f32 + off * 0.65 + sway * 0.4, ground_cy - aura_h * h_mult, 0.3),
        ];
        draw_tapered_ribbon(&mut back_vfx, &nodes, 16);
        if aura_power > 0.48 {
            draw_tapered_ribbon(
                &mut back_vfx,
                &[
                    (nodes[0].0, nodes[0].1, 1.8 * aura_power),
                    (nodes[1].0, nodes[1].1, 1.4 * aura_power),
                    (nodes[2].0, nodes[2].1 + 2.0, 0.6 * aura_power),
                ],
                19,
            );
            draw_tapered_ribbon(
                &mut back_vfx,
                &[
                    (nodes[0].0, nodes[0].1, 0.9 * aura_power),
                    (nodes[1].0, nodes[1].1, 0.6 * aura_power),
                ],
                23,
            );
        }
    }

    // 5. Actors (Fighter + Horned Sentinel Knight!)
    draw_actor_fighter(&mut actors, h_x, ground_cy as i32, 1, pose, tick * 2.0, None);
    let golem_recoil = match i { 6 => 2, 7 => 5, 8 => 6, 9 => 5, 10 => 3, 11 => 1, _ => 0 };
    let golem_tilt = match i { 6 => 1, 7 => 4, 8 => 4, 9 => 2, 10 => 1, _ => 0 };
    draw_actor_golem(&mut actors, S2_GOLEM_X, ground_cy as i32, golem_recoil, golem_tilt, i == 6);

    // 6. FRONT AURA (wrapping IN FRONT of torso/legs — genuine 2.5D depth sandwich!)
    if aura_power > 0.42 {
        let spin = i as f32 * 0.65;
        draw_crescent_arc(&mut front_vfx, h_x as f32, ground_cy - 6.0, 14.0 * aura_power + 3.0, 4.4, 0.08, 0.12 + spin.sin() * 0.12, PI - 0.1, 2.2 * aura_power, 0.52, 19);
        draw_crescent_arc(&mut front_vfx, h_x as f32, ground_cy - 6.0, 13.5 * aura_power + 2.8, 4.0, 0.08, 0.25, PI - 0.25, 1.0 * aura_power, 0.52, 24);
        draw_crescent_arc(&mut front_vfx, h_x as f32, ground_cy - 15.0, 12.0 * aura_power + 2.0, 3.2, -0.14, 0.3, PI - 0.3, 1.6 * aura_power, 0.45, 22);
    }

    // 7. Front-Half Perspective Shockwave + 5-Element Simultaneous Impact!
    if let Some(st) = shock_t {
        let rx1 = lerp(16.0, 68.0, st.powf(0.65));
        let ry1 = rx1 * 0.27;
        let thick = lerp(4.2, 1.0, st);
        draw_ellipse_ring_split(&mut front_vfx, S2_HIT_X, ground_cy, rx1, ry1, thick, 1, if st > 0.65 { 14 } else { 0 }, st * 0.3, if st < 0.35 { 24 } else { 20 });
        if st < 0.75 {
            let rx2 = lerp(8.0, 44.0, st.powf(0.8));
            draw_ellipse_ring_split(&mut front_vfx, S2_HIT_X, ground_cy, rx2, rx2 * 0.27, lerp(2.6, 0.9, st), 1, 0, 0.0, 31);
        }
    }

    if (6..=12).contains(&i) {
        let dt = (i - 6) as f32;
        let imp = clamp01(1.0 - dt / 6.0);
        if i <= 8 {
            let sr = lerp(22.0, 9.0, (i - 6) as f32 / 2.0);
            draw_star_sigil(&mut front_vfx, S2_HIT_X, ground_cy - 2.0, sr, sr * 0.22, 8, dt * 0.22, 0.72, 20, 63);
        }
        if i <= 9 {
            for k in 0..5 {
                let ang = -PI * 0.85 + k as f32 * 0.42;
                let reach = lerp(18.0, 42.0, dt / 3.0) * (if k == 2 { 1.15 } else { 0.85 });
                draw_tapered_ribbon(&mut front_vfx, &[(S2_HIT_X, ground_cy - 2.0, 3.0 * imp + 0.6), (S2_HIT_X + ang.cos() * reach, ground_cy - 2.0 + ang.sin() * reach, 0.3)], if k % 2 == 0 { 19 } else { 31 });
                draw_tapered_ribbon(&mut front_vfx, &[(S2_HIT_X, ground_cy - 2.0, 1.3 * imp), (S2_HIT_X + ang.cos() * reach * 0.85, ground_cy - 2.0 + ang.sin() * reach * 0.85, 0.2)], 63);
            }
        }
        for k in 0..9 {
            let seed = k as u32 + 303;
            let vx = (hash2(k, 1, seed) - 0.42) * 18.0;
            let v0 = 9.0 + hash2(k, 2, seed) * 10.0;
            let g = 3.2;
            let px = S2_HIT_X + vx * dt;
            let mut y_rel = v0 * dt - 0.5 * g * dt * dt;
            if y_rel < 0.0 {
                let t_hit = 2.0 * v0 / g;
                let dt2 = (dt - t_hit).max(0.0);
                y_rel = ((v0 * 0.38) * dt2 - 0.5 * g * dt2 * dt2).max(0.0);
            }
            let py = ground_cy - y_rel;
            let len = 2.5 + hash2(k, 3, seed) * 2.2;
            draw_diamond_shard(&mut front_vfx, px, py, len, len * 0.62, dt * (0.7 + k as f32 * 0.2), 45, 41, 43);
        }
        let d_spread = 14.0 + dt * 7.5;
        let dr = (7.2 * imp + 2.0).max(2.0);
        draw_dust_puff(&mut front_vfx, S2_HIT_X - d_spread, ground_cy - 2.0, dr, 0.52, 53, 54, 55, 56, 57);
        draw_dust_puff(&mut front_vfx, S2_HIT_X - d_spread - dr * 0.85, ground_cy - 1.0, dr * 0.58, 0.56, 53, 54, 55, 56, 57);
        draw_dust_puff(&mut front_vfx, S2_HIT_X + d_spread, ground_cy - 2.0, dr * 0.92, 0.52, 53, 54, 55, 56, 57);
        draw_dust_puff(&mut front_vfx, S2_HIT_X + d_spread + dr * 0.8, ground_cy - 1.0, dr * 0.54, 0.56, 53, 54, 55, 56, 57);
        if i <= 9 {
            for k in 0..4 {
                let sx = S2_GOLEM_X as f32 + 4.0 + dt * (5.0 + k as f32 * 2.0);
                let sy = ground_cy - 18.0 + (k as f32 - 1.5) * 6.0;
                draw_line(&mut front_vfx, sx as i32, sy as i32, (sx + 4.0) as i32, (sy - 2.0) as i32, 63);
            }
        }
    }

    if (1..=5).contains(&i) {
        let ct = 1.0 - (i as f32 - 1.0) / 5.0;
        draw_ellipse_ring_split(&mut back_vfx, h_x as f32, ground_cy, 12.0 + ct * 24.0, (12.0 + ct * 24.0) * 0.28, 1.3, -1, 10, i as f32 * 0.5, 22);
        draw_ellipse_ring_split(&mut front_vfx, h_x as f32, ground_cy, 12.0 + ct * 24.0, (12.0 + ct * 24.0) * 0.28, 1.3, 1, 10, i as f32 * 0.5, 22);
    }

    // VFX-only sprite sheet capture
    composite_opaque(&mut vfx_only, &back_glow, 0);
    composite_opaque(&mut vfx_only, &back_vfx, 0);
    composite_opaque(&mut vfx_only, &front_vfx, 0);

    // Focal micro-shake shifts ACTORS + VFX together while keeping far BG wall rock-steady (GIF Δ ≤ 40%!)
    let (sdx, sdy) = match i { 6 => (1, -2), 7 => (-1, 1), _ => (0, 0) };
    composite_lut(&mut c, &back_glow, lut_add, 0);
    composite_shifted(&mut c, &back_vfx, sdx, sdy, 0);
    composite_shifted(&mut c, &actors, sdx, sdy, 0);
    composite_shifted(&mut c, &front_vfx, sdx, sdy, 0);
    apply_emissive_bloom(&mut c, &[24], 2, 0.20, Some(l_col), OrderedMatrix::Bayer8x8)?;

    Ok((c, vfx_only))
}

// ===========================================================================
// Stage 3 Palettes & Renderer — Asymmetric Combo -> Finisher (DNF × Maple)
// ===========================================================================

const S3_W: u32 = 192;
const S3_H: u32 = 108;
const S3_FLOOR_Y: i32 = 82;

const S3_CRIMSON_HEX: [&str; 64] = [
    "#06050a",
    "#0a0812", "#100c1c", "#171226", "#1f1833", "#292042",
    "#352a54", "#423466", "#50407a", "#604e8f", "#735ea6",
    "#c28ea3", "#fae0e8",
    "#26070d", "#4a0c19", "#751226", "#a61935", "#d92546", "#f54260",
    "#ff6b81", "#ff94a3", "#ffbdc6", "#ffe0e4", "#fff5f6", "#ffffff",
    "#0c212b", "#143847", "#1d5369", "#28738f", "#3696b8",
    "#4eb9db", "#78d4f0", "#a8e6f7", "#d4f5fc", "#f0fcff",
    "#050408", "#12101a", "#1a1726", "#231f33", "#2e2942",
    "#3d3757", "#4f476e", "#645b87", "#7d72a1", "#998eb8",
    "#08060c", "#191524", "#2e2740", "#4b4163", "#e6c1ad",
    "#571626", "#ff4766", "#ffe6ea",
    "#18121f", "#2b2136", "#42344f", "#5c4a6b", "#824e62",
    "#30233d", "#4d3861", "#7a5b8f",
    "#6b1328", "#ff3b60", "#ffffff",
];

const S3_SOLAR_HEX: [&str; 64] = [
    "#07060b",
    "#0c0a14", "#12101f", "#1a162b", "#241f38", "#2f2947",
    "#3b3457", "#494069", "#584e7d", "#695e91", "#7d71a8",
    "#d9ba85", "#fff0c9",
    "#261905", "#4a3008", "#754c0c", "#a66d11", "#d69218", "#f5b52a",
    "#ffd04d", "#ffe07d", "#ffedab", "#fff6d4", "#fffceb", "#ffffff",
    "#1a1030", "#2d1a52", "#442878", "#5f3aa1", "#7d52c9",
    "#9c70eb", "#bd99ff", "#d9c2ff", "#efe6ff", "#faf7ff",
    "#060508", "#13111c", "#1c1929", "#262236", "#332e47",
    "#443d5c", "#584f73", "#6e648f", "#887dab", "#a69bc7",
    "#09070d", "#1c1826", "#332d42", "#524966", "#e6c6ad",
    "#5c4210", "#ffc43b", "#fff5d4",
    "#1a161c", "#302833", "#473c4a", "#665666", "#997a4a",
    "#362e45", "#544869", "#827399",
    "#6e4b0a", "#ffbe30", "#ffffff",
];

const S3_JADE_HEX: [&str; 64] = [
    "#040908",
    "#07100e", "#0b1916", "#102420", "#16302b", "#1e3d37",
    "#274d45", "#325e55", "#3f7066", "#4e8579", "#609c8f",
    "#8ac9b4", "#d9faf0",
    "#06241b", "#0a4232", "#10694f", "#18946f", "#24bd8f", "#38deb0",
    "#5cf0c6", "#8af7d8", "#b8fce8", "#dcfff4", "#f2fffb", "#ffffff",
    "#331112", "#571d1e", "#822c2e", "#b03d3f", "#de5456",
    "#f57577", "#ff9e9e", "#ffc4c4", "#ffe3e3", "#fff5f5",
    "#040807", "#0f1715", "#172421", "#20332e", "#2b423c",
    "#3a574f", "#4b6e64", "#60877b", "#78a194", "#96b8ad",
    "#050a09", "#14211e", "#263b36", "#405c55", "#e6c9b8",
    "#12523f", "#3fe0ae", "#d9fff2",
    "#111c19", "#20332e", "#314c45", "#466b61", "#4e8573",
    "#233d36", "#395e54", "#5f8f82",
    "#732022", "#ff5e60", "#ffffff",
];

const S3_DARK_HEX: [&str; 64] = [
    "#050407",
    // 1..=10 Desolate ash-black coliseum
    "#08060a", "#0e0b12", "#15111a", "#1d1724", "#261e2e",
    "#302638", "#3b2f45", "#473952", "#544561", "#635270",
    // 11..=12 Muted blood-rust eclipse moon (pulled back behind slash!)
    "#6e2d31", "#b05c56",
    // 13..=24 Dark Fantasy: arterial wine crimson -> scorched bone white
    "#210509", "#420911", "#6b101b", "#991a26", "#c42934", "#e0444a",
    "#f06969", "#f79592", "#ffc2bd", "#ffe3df", "#fff5f2", "#ffffff",
    // 25..=34 Cold sepulchral slate-blue afterimages & chroma split
    "#101521", "#1d2638", "#2d3b54", "#405475", "#587299",
    "#7592ba", "#96b1d4", "#b8cde6", "#d9e6f2", "#f0f5fa",
    // 35..=44 Wet ash floor
    "#040305", "#0e0c12", "#16131c", "#201b26", "#2b2533",
    "#383042", "#473d52", "#594c63", "#6e5f78", "#87768f",
    // 45..=52 Blood-hunter & dark knight
    "#060408", "#16121a", "#2b2330", "#45394a", "#cca999",
    "#4f1119", "#d63842", "#f2d8d5",
    // 53..=60 Soot dust & blood-ash sheen
    "#120e12", "#241b21", "#382b33", "#4f3f47", "#7d454c",
    "#241d2e", "#3b2e47", "#5c4969",
    // 61..=63 Deep clot cut-in band
    "#4d0a16", "#d62839", "#ffffff",
];

const S3_PASTEL_HEX: [&str; 64] = [
    "#171c33",
    // 1..=10 Twilight slate-blue heaven
    "#1b2138", "#222a45", "#2a3354", "#343f66", "#404d7a",
    "#4e5d8f", "#5e6fa3", "#7082b8", "#8597cc", "#9eaee0",
    // 11..=12 Soft muted cream-apricot moon
    "#bfa9a3", "#f0e3dc",
    // 13..=24 Pastel Sacred Light: lavender-rose -> peach coral -> butter gold -> pure white
    "#3b2342", "#633863", "#915080", "#bd6d94", "#db8ea5", "#f0aeb6",
    "#fac7c5", "#ffe0d6", "#ffefe6", "#fff7f0", "#fffcfa", "#ffffff",
    // 25..=34 Dreamy baby-sky cyan afterimages & chroma split
    "#243d5c", "#355882", "#4d78ab", "#6b99cc", "#8fb8e3",
    "#b0d2f2", "#cfe6fa", "#e3f2fc", "#f0f8ff", "#fafdff",
    // 35..=44 Dusk sky-slate floor
    "#14182b", "#1e243b", "#28304d", "#343e61", "#424f75",
    "#54628c", "#6978a3", "#8190ba", "#9daacc", "#bcc7de",
    // 45..=52 Seraph fencer silhouette
    "#1a1d36", "#2f3454", "#4b527a", "#717aa3", "#f5d7c6",
    "#8f476c", "#ff9cba", "#fff0f5",
    // 53..=60 Soft pearl-rose dust
    "#29253b", "#3f3954", "#595273", "#786e94", "#bd8fa3",
    "#363d5e", "#525b85", "#7a85b0",
    // 61..=63 Soft royal rose cut-in band
    "#73365a", "#ff9cb8", "#ffffff",
];

fn build_stage3_bg(pal: &Palette) -> Result<IndexedCanvas, String> {
    let mut c = IndexedCanvas::new(S3_W, S3_H, pal.clone(), 1)?;
    for y in 0..S3_FLOOR_Y {
        let t = y as f32 / S3_FLOOR_Y as f32;
        draw_line(&mut c, 0, y, S3_W as i32 - 1, y, (1.0 + t * 4.2).clamp(1.0, 5.0) as u8);
    }
    // Offset smaller cinematic dusk moon (protected 11-12) so arena strike stays front & center!
    fill_circle(&mut c, 74, 30, 15, 11);
    fill_circle(&mut c, 74, 30, 12, 12);
    // Thin atmospheric cloud band across moon
    draw_line(&mut c, 52, 34, 96, 34, 4);
    draw_line(&mut c, 56, 35, 92, 35, 3);
    // Side pagoda silhouettes
    fill_rect(&mut c, 0, 58, 34, S3_FLOOR_Y - 58, 2);
    fill_polygon(&mut c, &[(0, 58), (38, 58), (28, 52), (0, 52)], 3);
    fill_rect(&mut c, 158, 58, 34, S3_FLOOR_Y - 58, 2);
    fill_polygon(&mut c, &[(154, 58), (191, 58), (191, 52), (164, 52)], 3);
    fill_rect(&mut c, 0, S3_FLOOR_Y - 5, S3_W as i32, 5, 3);
    draw_line(&mut c, 0, S3_FLOOR_Y - 5, S3_W as i32 - 1, S3_FLOOR_Y - 5, 5);
    for y in S3_FLOOR_Y..S3_H as i32 {
        let t = (y - S3_FLOOR_Y) as f32 / (S3_H as i32 - S3_FLOOR_Y) as f32;
        draw_line(&mut c, 0, y, S3_W as i32 - 1, y, if t < 0.14 { 39 } else if t < 0.5 { 37 } else { 36 });
    }
    draw_line(&mut c, 0, S3_FLOOR_Y, S3_W as i32 - 1, S3_FLOOR_Y, 40);
    for k in -4..=4 {
        draw_line(&mut c, 96 + k * 16, S3_FLOOR_Y + 1, 96 + k * 34, S3_H as i32 - 1, 35);
    }
    Ok(c)
}

fn render_stage3_frame(
    bg: &IndexedCanvas,
    pal: &Palette,
    dim_lut: &[u8; 64],
    i: usize,
) -> Result<IndexedCanvas, String> {
    let mut c = bg.clone();
    let fy = S3_FLOOR_Y + 8;
    let tick = i as f32 / 18.0;

    let (hx, gx, hpose, g_rec, g_tilt, g_flash, dim_strength) = match i {
        0 => (48, 128, ActorPose::Idle, 0, 0, false, 0.0),
        1 => (54, 128, ActorPose::Crouch, 0, 0, false, 0.0),
        2 => (88, 128, ActorPose::Dash, 0, 0, false, 0.0),
        3 => (98, 128, ActorPose::Punch, 2, 1, true, 0.0),
        4 => (100, 130, ActorPose::Crouch, 1, 1, false, 0.0),
        5 => (106, 130, ActorPose::Punch, 3, 2, true, 0.0),
        6 => (104, 132, ActorPose::Dash, 2, 1, false, 0.15),
        7 => (108, 132, ActorPose::Uppercut, 4, 2, true, 0.35),
        8 => (66, 134, ActorPose::Crouch, 2, 1, false, 0.60),
        9 => (62, 134, ActorPose::Crouch, 1, 0, false, 0.85),
        10 => (124, 134, ActorPose::Punch, 4, 3, true, 0.92),
        11 => (148, 134, ActorPose::Punch, 12, 4, true, 0.92),
        12 => (148, 134, ActorPose::Punch, 12, 4, false, 0.85),
        13 => (144, 134, ActorPose::Idle, 9, 2, false, 0.55),
        14 => (128, 134, ActorPose::Dash, 6, 1, false, 0.30),
        15 => (96, 132, ActorPose::Dash, 3, 0, false, 0.12),
        16 => (68, 129, ActorPose::Dash, 1, 0, false, 0.0),
        _ => (52, 128, ActorPose::Idle, 0, 0, false, 0.0),
    };

    // 1. DEPTH-ORDERED BG VIGNETTE + LIGHTING *BEFORE* VFX & Actors! (Blazing crimson slash preserved!)
    apply_bg_vignette(&mut c, dim_lut, dim_strength, 118.0, fy as f32 - 18.0, 60.0, 36.0);
    if (3..=13).contains(&i) && i != 10 {
        let l_col = match pal.name.as_str() {
            "s3_solar64" => "#ffc438",
            "s3_jade64" => "#38deb0",
            _ => "#ff385c",
        };
        let l_int = match i { 11 => 0.36, 12 => 0.30, 3 | 5 | 7 => 0.22, _ => 0.12 };
        let light = PointLightSpec {
            x: if i >= 11 { 128.0 } else { 114.0 },
            y: fy as f32 - 14.0,
            radius: 44.0,
            color: l_col.into(),
            intensity: l_int,
            falloff: 1.8,
            blend: LightBlendMode::Screen,
            matrix: OrderedMatrix::Bayer8x8,
            orbit_radius: 0.0,
            orbit_phase_offset: 0.0,
            orbit_cycles: 1.0,
            pulse_amp: 0.0,
            pulse_cycles: 1.0,
            cast_shadows: false,
            occluder_indices: vec![],
            soft_radius: 0.0,
            occluder_front_lit: 0.0,
            exclude_indices: vec![11, 12],
            palette_subset: vec![2, 3, 4, 5, 36, 37, 38, 39, 40],
        };
        apply_point_light(&mut c, &light, None, tick)?;
        render_wet_floor_reflection_masked(&mut c, S3_FLOOR_Y + 1, if i >= 11 { 128.0 } else { 114.0 }, 30.0, tick, &[36, 37, 38, 17], None, None);
    }

    // 2. Render Actors + VFX onto transparent overlay for clean focal micro-shake!
    let mut fg = IndexedCanvas::new(S3_W, S3_H, pal.clone(), 0)?;

    // Focal horizontal cut-in band on F10 (tapered ribbon + stepped cyan/red/black afterimages!)
    if i == 10 {
        let band_cy = fy as f32 - 18.0;
        let top_band = [
            (0, (band_cy - 16.0) as i32),
            (S3_W as i32 - 1, (band_cy - 11.0) as i32),
            (S3_W as i32 - 1, (band_cy + 13.0) as i32),
            (0, (band_cy + 15.0) as i32),
        ];
        fill_polygon(&mut fg, &top_band, 61);
        draw_tapered_ribbon(&mut fg, &[(0.0, band_cy + 2.0, 2.0), (112.0, band_cy - 1.0, 6.2), (191.0, band_cy - 4.0, 1.5)], 63);
        for k in 0..6 {
            let sy = (band_cy - 14.0 + k as f32 * 5.2).round() as i32;
            let sx = ((k * 37) % 100) as i32;
            draw_line(&mut fg, sx, sy, sx + 44, sy, 22);
        }
    }

    // Stepped Afterimages (`고채도 → 보색 → 암부`)
    if matches!(i, 2 | 3 | 5 | 7) {
        draw_actor_fighter(&mut fg, hx - 22, fy, 1, ActorPose::Dash, tick, Some(25));
        draw_actor_fighter(&mut fg, hx - 11, fy, 1, ActorPose::Dash, tick, Some(29));
    }
    if matches!(i, 10 | 11 | 12) {
        draw_actor_fighter(&mut fg, 66, fy, 1, ActorPose::Dash, tick, Some(25));
        draw_actor_fighter(&mut fg, 94, fy, 1, ActorPose::Dash, tick, Some(29));
        draw_actor_fighter(&mut fg, 120, fy, 1, ActorPose::Punch, tick, Some(18));
    }
    if matches!(i, 14 | 15 | 16) {
        draw_actor_fighter(&mut fg, hx + 16, fy, -1, ActorPose::Dash, tick, Some(26));
    }

    draw_actor_golem(&mut fg, gx, fy, g_rec, g_tilt, g_flash);
    draw_actor_fighter(&mut fg, hx, fy, if i >= 14 && i <= 16 { -1 } else { 1 }, hpose, tick * 2.0, if i == 10 { Some(45) } else { None });

    if i == 3 {
        draw_crescent_arc(&mut fg, 122.0, fy as f32 - 20.0, 20.0, 14.0, -0.5, -1.8, 0.8, 2.2, 0.6, 19);
        draw_crescent_arc(&mut fg, 122.0, fy as f32 - 20.0, 18.0, 12.0, -0.5, -1.5, 0.6, 1.0, 0.6, 63);
        draw_star_sigil(&mut fg, 124.0, fy as f32 - 20.0, 8.0, 1.8, 4, 0.1, 1.0, 21, 63);
    } else if i == 5 {
        draw_tapered_ribbon(&mut fg, &[(94.0, fy as f32 - 14.0, 0.4), (138.0, fy as f32 - 14.0, 2.6), (156.0, fy as f32 - 14.0, 0.4)], 19);
        draw_tapered_ribbon(&mut fg, &[(104.0, fy as f32 - 14.0, 0.3), (144.0, fy as f32 - 14.0, 1.2)], 63);
        draw_star_sigil(&mut fg, 128.0, fy as f32 - 14.0, 9.0, 1.8, 4, 0.0, 1.0, 30, 63);
    } else if i == 7 {
        draw_crescent_arc(&mut fg, 124.0, fy as f32 - 16.0, 22.0, 24.0, 0.2, -2.4, 0.4, 3.0, 0.5, 19);
        draw_crescent_arc(&mut fg, 124.0, fy as f32 - 16.0, 20.0, 21.0, 0.2, -2.2, 0.2, 1.3, 0.5, 63);
        draw_ellipse_ring_split(&mut fg, 128.0, fy as f32 - 14.0, 18.0, 5.5, 1.5, 0, 0, 0.0, 31);
    }
    if i == 8 || i == 9 {
        let p_r = if i == 9 { 11.0 } else { 6.5 };
        draw_star_sigil(&mut fg, hx as f32 + 10.0, fy as f32 - 12.0, p_r, 1.5, 4, i as f32 * 0.4, 1.0, 21, 63);
        draw_framing_corners(&mut fg, if i == 9 { 0.85 } else { 0.45 }, 1, 61, 22);
    }
    if i == 11 || i == 12 {
        let dt = (i - 11) as f32;
        let imp = 1.0 - dt * 0.35;
        draw_tapered_ribbon(&mut fg, &[(22.0, fy as f32 - 14.0, 0.5), (120.0, fy as f32 - 16.0, 5.2 * imp), (186.0, fy as f32 - 18.0, 0.6)], 18);
        draw_tapered_ribbon(&mut fg, &[(38.0, fy as f32 - 14.0, 0.4), (124.0, fy as f32 - 16.0, 2.3 * imp), (182.0, fy as f32 - 18.0, 0.4)], 63);
        draw_crescent_arc(&mut fg, 126.0, fy as f32 - 16.0, 42.0 + dt * 6.0, 26.0, -0.18, -2.5, 0.7, 5.6 * imp, 0.55, 18);
        draw_crescent_arc(&mut fg, 126.0, fy as f32 - 16.0, 39.0 + dt * 6.0, 23.0, -0.18, -2.3, 0.5, 2.2 * imp, 0.55, 63);
        let rx = 38.0 + dt * 16.0;
        draw_ellipse_ring_split(&mut fg, 134.0, fy as f32 + 1.0, rx, rx * 0.26, 2.8 * imp, 0, if i == 12 { 12 } else { 0 }, 0.0, 22);
        draw_star_sigil(&mut fg, 132.0, fy as f32 - 16.0, 20.0 * imp, 3.8 * imp, 8, dt * 0.2, 0.85, 20, 63);
        draw_dust_puff(&mut fg, 118.0 - dt * 6.0, fy as f32 - 2.0, 7.5 * imp + 2.0, 0.65, 53, 54, 55, 56, 57);
        draw_dust_puff(&mut fg, 148.0 + dt * 8.0, fy as f32 - 2.0, 8.5 * imp + 2.0, 0.65, 53, 54, 55, 56, 57);
        for k in 0..8 {
            let sx = 132.0 + (k as f32 * 7.5 + dt * 11.0);
            let sy = fy as f32 - 16.0 + ((k as f32 - 3.5) * 6.0);
            draw_line(&mut fg, sx as i32, sy as i32, (sx + 6.0) as i32, (sy - 1.0) as i32, if k % 2 == 0 { 63 } else { 31 });
        }
        draw_floor_crack(&mut fg, 136.0, fy as f32 + 2.0, S3_FLOOR_Y, 34.0, 912, 0.8 - dt * 0.3, 24, 19);
        draw_framing_corners(&mut fg, 0.72 - dt * 0.25, 1, 61, 63);
    }
    if i == 13 || i == 14 {
        let ffade = if i == 13 { 0.65 } else { 0.32 };
        draw_floor_crack(&mut fg, 136.0, fy as f32 + 2.0, S3_FLOOR_Y, 34.0, 912, ffade * 0.4, 21, 16);
        draw_dust_puff(&mut fg, 156.0, fy as f32 - 2.0, 6.0 * ffade + 1.0, 0.6, 53, 54, 55, 56, 57);
    }

    let (sdx, sdy) = match i { 3 | 7 => (-1, 0), 5 => (1, 0), 11 => (1, -2), _ => (0, 0) };
    composite_shifted(&mut c, &fg, sdx, sdy, 0);

    // Real `dotforge_core` Palette-Locked Radial Chromatic Aberration focused on Finisher ROI!
    if i == 11 || i == 12 {
        let (ta, tb) = match pal.name.as_str() {
            "s3_solar64" => ("#ffbe26", "#9c70ff"),
            "s3_jade64" => ("#38deb0", "#ff6868"),
            _ => ("#ff1f4c", "#2ee6ff"),
        };
        let ab = ChromaticAberration {
            offset_a: [-2, 0],
            offset_b: None,
            tint_a: ta.into(),
            tint_b: tb.into(),
            radial_center: Some([128.0, fy as f32 - 16.0]),
            mix: if i == 11 { 0.72 } else { 0.44 },
            edge_only: true,
            threshold: 0.24,
            pulse_amp: 0.0,
            pulse_cycles: 1.0,
            matrix: OrderedMatrix::None,
            only_on: None,
            palette_subset: vec![],
            region: Some([92, 34, 96, 54]),
        };
        ab.apply(&mut c, 0.0)?;
    }
    Ok(c)
}

// ===========================================================================
// Stage 4 Palettes & Renderer — Visual Motif Reuse: Octagram & Chains
// ===========================================================================

const S4_W: u32 = 192;
const S4_H: u32 = 112;
const S4_FLOOR_Y: i32 = 84;
const S4_CX: f32 = 96.0;
const S4_CY: f32 = 46.0;

const S4_AMETHYST_HEX: [&str; 64] = [
    "#06050d",
    "#0a0814", "#100d21", "#17132e", "#201a3d", "#2a224d",
    "#352b5e", "#423670", "#504285", "#61519c", "#7462b3",
    "#b8a8e6", "#ebe3ff",
    "#1a0929", "#33124d", "#521d78", "#752aa8", "#9c3dd6", "#bf5af2",
    "#d680ff", "#e6abff", "#f2ccff", "#f9e6ff", "#fdf5ff", "#ffffff",
    "#2e1d08", "#4f320d", "#784c12", "#a66c19", "#d49224",
    "#f2b738", "#ffd466", "#ffe69e", "#fff2c9", "#fffae8",
    "#05040a", "#12101d", "#1a172b", "#242038", "#2f2a4a",
    "#3f385e", "#514875", "#675c8f", "#8073ab", "#9d90c7",
    "#08060f", "#191526", "#2f2845", "#4c426b", "#e6c7b5",
    "#47206b", "#d982ff", "#ffe8ff",
    "#151221", "#272138", "#3b3252", "#554970", "#7d698f",
    "#2c2647", "#483d70", "#705fa1",
    "#4a1c78", "#ffd054", "#ffffff",
];

const S4_SAPPHIRE_HEX: [&str; 64] = [
    "#04070d",
    "#070d17", "#0b1524", "#101e33", "#162842", "#1e3454",
    "#274266", "#31517a", "#3d6291", "#4b75a8", "#5c8abf",
    "#a8ccf0", "#e3f2ff",
    "#06182e", "#0b2c52", "#124680", "#1b66b3", "#2b8ce0", "#4db2ff",
    "#78caff", "#a3dcff", "#c7ecff", "#e0f4ff", "#f2faff", "#ffffff",
    "#242b38", "#3b4659", "#55647d", "#7485a1", "#96a8c4",
    "#b8c8e0", "#d4e0f2", "#e6eef9", "#f2f6fc", "#ffffff",
    "#04060a", "#0d131c", "#141e2b", "#1d2b3d", "#27394f",
    "#354c66", "#466280", "#5a799c", "#7393b5", "#91b0cf",
    "#05090f", "#141d2b", "#26364d", "#405675", "#e6ccb8",
    "#153e70", "#61c0ff", "#e3f5ff",
    "#111824", "#202c3d", "#314259", "#465c7a", "#6682a3",
    "#20354f", "#36567a", "#5c81a8",
    "#173f78", "#b8e6ff", "#ffffff",
];

const S4_RUBY_HEX: [&str; 64] = [
    "#0a0406",
    "#12070b", "#1a0b11", "#241018", "#301620", "#3d1d29",
    "#4d2534", "#5e2f41", "#703a4e", "#85475e", "#9c5771",
    "#e0a8b8", "#ffe6ed",
    "#26060b", "#4a0c15", "#751220", "#a61b2f", "#d62940", "#f5455a",
    "#ff6e7e", "#ff96a3", "#ffbfc6", "#ffe0e4", "#fff2f4", "#ffffff",
    "#2e1908", "#4f2b0c", "#784212", "#a65e18", "#d47f22",
    "#f2a336", "#ffc35e", "#ffdc94", "#fff0c4", "#fffae8",
    "#080405", "#170f12", "#21161a", "#2e1f24", "#3d2930",
    "#523740", "#694752", "#825967", "#9c6f7e", "#b88999",
    "#0a0507", "#211419", "#3b242c", "#5e3b47", "#e6c4b5",
    "#5c1420", "#ff596c", "#ffe6ea",
    "#1c1115", "#331f26", "#4d303a", "#6b4552", "#945f6d",
    "#3d222c", "#613646", "#8f5569",
    "#731522", "#ffaa3b", "#ffffff",
];

const S4_DARK_HEX: [&str; 64] = [
    "#060507",
    // 1..=10 Soot-black gothic nave
    "#09070a", "#0f0c11", "#161219", "#1e1921", "#28212b",
    "#332a36", "#3f3442", "#4c3f4f", "#5c4c5e", "#6e5c70",
    // 11..=12 Faint tarnished silver crest
    "#8a818f", "#c9c0cc",
    // 13..=24 Dark Fantasy: blackened plum-iron -> bruised amethyst -> spectral pale lilac
    "#140d1a", "#261830", "#3f264a", "#5c3966", "#7d5285", "#9e70a3",
    "#bd92bf", "#d6b5d6", "#ebd4eb", "#f5e8f5", "#fcf5fc", "#ffffff",
    // 25..=34 Weathered antique brass/iron chains
    "#241b11", "#3d2e1c", "#5c4529", "#7d5f39", "#a17d4d",
    "#c29e69", "#dbbe8c", "#ebd6ad", "#f5e8cc", "#fcf5e6",
    // 35..=44 Soot marble floor
    "#050406", "#0f0c10", "#17131a", "#211b24", "#2c2430",
    "#3b3040", "#4b3e52", "#5e4e66", "#73617a", "#8c7894",
    // 45..=52 Inquisitor silhouette
    "#060408", "#17131a", "#2c2430", "#473b4c", "#cca999",
    "#3e2047", "#b070b8", "#f0dcf2",
    // 53..=60 Cold ash reflection
    "#120e14", "#241d26", "#382e3b", "#4f4252", "#7a5e78",
    "#241d2b", "#3b3045", "#5c4c6b",
    // 61..=63 Iron plum framing
    "#36192e", "#d4a862", "#ffffff",
];

const S4_PASTEL_HEX: [&str; 64] = [
    "#171930",
    // 1..=10 Calm dusk-iris temple
    "#1b1d36", "#222542", "#2a2e52", "#343963", "#404675",
    "#4e558a", "#5e669e", "#7079b3", "#858ec7", "#9da7d9",
    // 11..=12 Pale ivory ceiling star
    "#dbdaf0", "#f7f7ff",
    // 13..=24 Pastel Sacred Light: Astral Pearl (periwinkle -> sky azure -> powder lavender -> white)
    "#22264d", "#333d73", "#495ba1", "#657dc9", "#85a1e6", "#a8c1f5",
    "#c7d9fa", "#dce8fc", "#ebf2ff", "#f5f8ff", "#fafcff", "#ffffff",
    // 25..=34 Pastel honey-champagne chains & octagram
    "#4d3929", "#73563c", "#9c7852", "#c49c6e", "#e0be8c",
    "#f2d6a7", "#fae5bf", "#fff0d6", "#fff7e8", "#fffcf5",
    // 35..=44 Iris-pearl marble floor
    "#141629", "#1e213b", "#282c4d", "#343961", "#424875",
    "#545b8c", "#6971a3", "#8189ba", "#9da5cc", "#bcc2de",
    // 45..=52 Celestial oracle silhouette
    "#1a1830", "#302d4f", "#4c4775", "#726c9e", "#f5d7c8",
    "#575fa8", "#a6bfff", "#f0f5ff",
    // 53..=60 Pearl mist reflection
    "#262640", "#3b3b59", "#545478", "#737399", "#9e9ec7",
    "#333659", "#4f5480", "#767ca8",
    // 61..=63 Muted iris framing
    "#454a85", "#ffe09e", "#ffffff",
];

fn build_stage4_bg(pal: &Palette) -> Result<IndexedCanvas, String> {
    let mut c = IndexedCanvas::new(S4_W, S4_H, pal.clone(), 1)?;
    for y in 0..S4_FLOOR_Y {
        let t = y as f32 / S4_FLOOR_Y as f32;
        draw_line(&mut c, 0, y, S4_W as i32 - 1, y, (1.0 + t * 4.0).clamp(1.0, 5.0) as u8);
    }
    for &px in &[22, 170] {
        fill_rect(&mut c, px - 6, 0, 12, S4_FLOOR_Y, 2);
        draw_line(&mut c, px - 6, 0, px - 6, S4_FLOOR_Y - 1, 4);
        draw_line(&mut c, px + 5, 0, px + 5, S4_FLOOR_Y - 1, 3);
        fill_rect(&mut c, px - 9, 14, 18, 4, 4);
    }
    draw_star_sigil(&mut c, S4_CX, 14.0, 6.5, 2.0, 8, 0.0, 1.0, 11, 12);

    for y in S4_FLOOR_Y..S4_H as i32 {
        let t = (y - S4_FLOOR_Y) as f32 / (S4_H as i32 - S4_FLOOR_Y) as f32;
        draw_line(&mut c, 0, y, S4_W as i32 - 1, y, if t < 0.14 { 39 } else if t < 0.5 { 37 } else { 36 });
    }
    draw_line(&mut c, 0, S4_FLOOR_Y, S4_W as i32 - 1, S4_FLOOR_Y, 40);
    for k in -4..=4 {
        draw_line(&mut c, 96 + k * 14, S4_FLOOR_Y + 1, 96 + k * 32, S4_H as i32 - 1, 35);
    }
    Ok(c)
}

fn render_stage4_frame(
    sp_pal: &Palette,
    i: usize,
) -> Result<(IndexedCanvas, IndexedCanvas, IndexedCanvas, f32), String> {
    let mut glow = IndexedCanvas::new(S4_W, S4_H, sp_pal.clone(), 0)?;
    let mut vfx = IndexedCanvas::new(S4_W, S4_H, sp_pal.clone(), 0)?;
    let mut actor = IndexedCanvas::new(S4_W, S4_H, sp_pal.clone(), 0)?;

    let ground_cy = S4_FLOOR_Y as f32 + 12.0;
    let tick = i as f32 / 16.0;

    draw_actor_fighter(&mut actor, S4_CX as i32, S4_FLOOR_Y + 6, 1, ActorPose::FloatCast, tick * 2.0, None);

    let dim_strength = match i {
        0..=2 => 0.0,
        3 => 0.20,
        4 => 0.38,
        5 => 0.54,
        6 => 0.66,
        7..=8 => 0.72,
        9 => 0.68,
        10 => 0.56,
        11 => 0.40,
        12 => 0.24,
        13 => 0.10,
        _ => 0.0,
    };
    let frame_slide = match i {
        3 => 0.32,
        4 => 0.52,
        5 => 0.72,
        6 => 0.88,
        7 => 1.0,
        8 => 0.78,
        9 => 0.62,
        10 => 0.42,
        11 => 0.22,
        12 => 0.08,
        _ => 0.0,
    };

    let anchors = [
        ((6.0, S4_H as f32 - 4.0), (42.0, 74.0)),
        ((S4_W as f32 - 6.0, S4_H as f32 - 4.0), (S4_W as f32 - 42.0, 74.0)),
        ((8.0, 6.0), (44.0, 26.0)),
        ((S4_W as f32 - 8.0, 6.0), (S4_W as f32 - 44.0, 26.0)),
    ];

    if i <= 3 {
        let t = (i as f32 + 1.0) / 4.0;
        let r = lerp(8.0, 24.0, t);
        draw_soft_halo_ring(&mut glow, S4_CX, S4_CY, r * 0.55, r * 1.35, 1.0, 16, 14);
        draw_ellipse_ring_split(&mut vfx, S4_CX, S4_CY, r * 1.08, r * 1.08, 1.2, 0, 16, i as f32 * 0.2, 30);
        draw_star_sigil(&mut vfx, S4_CX, S4_CY, r, r * 0.42, 8, i as f32 * 0.14, 1.0, 19, 30);
        draw_star_sigil(&mut vfx, S4_CX, S4_CY, r * 0.65, r * 0.25, 4, -(i as f32) * 0.2, 1.0, 23, 63);
        for &(p0, ctrl) in &anchors {
            let ex = lerp(p0.0, S4_CX, t * 0.72);
            let ey = lerp(p0.1, S4_CY, t * 0.72);
            draw_chain_bezier(&mut vfx, p0, ctrl, (ex, ey), false, 45, 27, 30, 33);
        }
    } else if (4..=6).contains(&i) {
        let t = (i - 4) as f32 / 2.0;
        let orbit_r = lerp(48.0, 18.0, t);
        draw_soft_halo_ring(&mut glow, S4_CX, S4_CY, 12.0, 30.0, 1.0, 16, 14);
        draw_soft_halo_ring(&mut glow, S4_CX, ground_cy, 10.0, 30.0 + t * 14.0, 0.28, 15, 13);
        draw_ellipse_ring_split(&mut vfx, S4_CX, ground_cy, 22.0 + t * 12.0, (22.0 + t * 12.0) * 0.28, 1.2, 0, 12, i as f32 * 0.3, 30);
        draw_ellipse_ring_split(&mut vfx, S4_CX, S4_CY, 28.0 - t * 6.0, 28.0 - t * 6.0, 1.3, 0, 16, i as f32 * 0.28, 30);
        draw_star_sigil(&mut vfx, S4_CX, S4_CY, lerp(22.0, 14.0, t), lerp(9.0, 5.5, t), 8, i as f32 * 0.28, 1.0, 20, 31);
        for &(p0, ctrl) in &anchors {
            draw_chain_bezier(&mut vfx, p0, ctrl, (S4_CX, S4_CY), false, 45, 28, 31, if i == 6 { 63 } else { 33 });
        }
        for k in 0..4 {
            let a = k as f32 * PI * 0.5 + t * 1.45;
            let px = S4_CX + a.cos() * orbit_r;
            let py = S4_CY + a.sin() * orbit_r * 0.65;
            let pa = a - 0.55;
            let tail_x = S4_CX + pa.cos() * (orbit_r + 12.0);
            let tail_y = S4_CY + pa.sin() * (orbit_r + 12.0) * 0.65;
            draw_tapered_ribbon(&mut vfx, &[(tail_x, tail_y, 0.4), (px, py, 2.0)], 21);
            draw_diamond_shard(&mut vfx, px, py, 6.2, 3.0, a + PI * 0.5, 45, 28, 34);
        }
    } else if (7..=10).contains(&i) {
        let dt = (i - 7) as f32;
        let power = 1.0 - dt * 0.24;
        // Intricate glowing magic-circle mandala halo (NOT a solid flat sphere!)
        draw_soft_halo_ring(&mut glow, S4_CX, S4_CY, 16.0 + dt * 2.5, 34.0 + dt * 3.0, 1.0, 17, 14);
        draw_ellipse_ring_split(&mut vfx, S4_CX, S4_CY, 26.0 + dt * 4.5, 26.0 + dt * 4.5, 1.8 * power + 0.6, 0, if i >= 10 { 16 } else { 0 }, dt * 0.25, 19);
        draw_ellipse_ring_split(&mut vfx, S4_CX, S4_CY, 20.0 + dt * 3.5, 20.0 + dt * 3.5, 1.1, 0, 12, -dt * 0.3, 31);
        draw_soft_halo_ring(&mut glow, S4_CX, ground_cy, 12.0, 44.0 + dt * 2.5, 0.28, 16, 14);

        for k in 0..4 {
            let a = k as f32 * PI * 0.5 + PI * 0.25;
            let dist = 14.0 + dt * 15.0;
            let qx = S4_CX + a.cos() * dist;
            let qy = S4_CY + a.sin() * dist * 0.72;
            draw_diamond_shard(&mut vfx, qx, qy, 9.0 * power + 2.0, 4.0 * power + 1.0, a, 45, 30, if i == 7 { 63 } else { 33 });
            if i <= 9 {
                let p0 = anchors[k].0;
                let ctrl = anchors[k].1;
                let ret = if i == 9 { 0.36 } else { 0.68 };
                draw_chain_bezier(&mut vfx, p0, ctrl, (lerp(p0.0, qx, ret), lerp(p0.1, qy, ret)), false, 45, 28, 31, if i == 7 { 63 } else { 33 });
            }
        }
        if i <= 8 {
            draw_star_sigil(&mut vfx, S4_CX, S4_CY, 27.0 + dt * 6.0, 6.5, 8, dt * 0.16, 1.0, 20, if i == 7 { 63 } else { 32 });
        } else {
            draw_star_sigil(&mut vfx, S4_CX, S4_CY, 30.0 * power, 7.5 * power, 8, dt * 0.20, 1.0, 20, 31);
        }
        let rx = lerp(28.0, 56.0, dt / 3.0);
        draw_ellipse_ring_split(&mut vfx, S4_CX, ground_cy, rx, rx * 0.28, 2.2 * power + 0.6, 0, 0, 0.0, 31);
        draw_star_sigil(&mut vfx, S4_CX, ground_cy, rx * 0.76, rx * 0.24, 8, dt * 0.08, 0.28, 20, if i == 7 { 63 } else { 32 });
    } else {
        let t = (i - 11) as f32 / 4.0;
        let fade = (1.0 - t).max(0.0);
        let rx = 56.0 + t * 4.0;
        let dash = if i >= 14 { 12 } else { 0 };
        // Smooth out the mandala dissipation across F12–F13 so there's zero abrupt pop!
        if i == 11 {
            draw_soft_halo_ring(&mut glow, S4_CX, S4_CY, 32.0, 44.0, 1.0, 15, 13);
            draw_ellipse_ring_split(&mut vfx, S4_CX, S4_CY, 42.0, 42.0, 1.0, 0, 16, 0.4, 17);
        } else if i == 12 {
            draw_ellipse_ring_split(&mut glow, S4_CX, S4_CY, 46.0, 46.0, 0.9, 0, 12, 0.6, 15);
        }
        draw_ellipse_ring_split(&mut glow, S4_CX, ground_cy, rx, rx * 0.28, 1.5, 0, dash, t * 0.25, if i <= 12 { 19 } else { 15 });
        if fade > 0.15 {
            draw_star_sigil(&mut vfx, S4_CX, ground_cy, rx * 0.72 * (0.85 + fade * 0.15), rx * 0.22 * fade, 8, 0.24, 0.28, if i <= 12 { 20 } else { 16 }, 30);
            for k in 0..6 {
                let seed = k as u32 + 601;
                let ex = S4_CX + (hash2(k, 1, seed) - 0.5) * 86.0;
                let ey = ground_cy - 6.0 - t * 34.0 - hash2(k, 2, seed) * 20.0;
                if ey > 10.0 {
                    draw_diamond_shard(&mut vfx, ex, ey, 3.0 * fade + 1.0, 1.5 * fade + 0.6, 0.0, 0, 29, 63);
                }
            }
        }
    }

    if frame_slide > 0.02 {
        draw_framing_corners(&mut vfx, frame_slide, 1, 61, if i == 7 { 63 } else { 32 });
    }

    Ok((actor, glow, vfx, dim_strength))
}

// ===========================================================================
// Standalone Offline Interactive HTML Viewer (RLE64 · 3-Palette Side-by-Side)
// ===========================================================================

fn write_html_viewer(manifest_json: &str) -> Result<(), String> {
    let html = format!(
        r##"<!doctype html>
<html lang="ko">
<head>
<meta charset="utf-8"/>
<title>dotforge · KR ARPG VFX Study (MapleStory × DNF Grammar)</title>
<style>
  :root {{ --bg:#080811; --panel:#121323; --line:#282b47; --fg:#e8ecff; --mut:#949ec2; --acc:#ffd04d; --ok:#3ce0a8; --warn:#ffbe55; }}
  * {{ box-sizing:border-box; }}
  body {{ margin:0; padding:18px; background:radial-gradient(circle at top,#181a33,#07070f 70%); color:var(--fg); font:14px/1.45 "Pretendard","Malgun Gothic",system-ui,sans-serif; }}
  h1 {{ margin:0 0 6px; font-size:20px; }}
  .sub {{ color:var(--mut); margin-bottom:14px; font-size:13px; }}
  .tabs {{ display:flex; flex-wrap:wrap; gap:8px; margin-bottom:12px; }}
  .tabs button {{ background:var(--panel); color:var(--fg); border:1px solid var(--line); border-radius:8px; padding:7px 14px; cursor:pointer; font-weight:700; }}
  .tabs button.active {{ background:#282a4f; border-color:var(--acc); color:var(--acc); }}
  .card {{ background:var(--panel); border:1px solid var(--line); border-radius:12px; padding:14px; max-width:1240px; }}
  .head {{ display:flex; justify-content:space-between; align-items:center; gap:10px; flex-wrap:wrap; margin-bottom:10px; }}
  .badge {{ font:700 12px/1 monospace; padding:5px 8px; border-radius:6px; background:#0d2922; color:var(--ok); border:1px solid #1f5c4a; }}
  .badge.warn {{ background:#2e220d; color:var(--warn); border-color:#664917; }}
  .stage-wrap {{ display:flex; flex-wrap:wrap; gap:14px; align-items:center; justify-content:center; background:#05050b; border:1px solid var(--line); border-radius:10px; padding:16px; min-height:240px; }}
  canvas.px {{ image-rendering:pixelated; image-rendering:crisp-edges; background:#05050b; border:1px solid #222640; }}
  .ctrls {{ display:flex; flex-wrap:wrap; gap:8px; align-items:center; margin-top:12px; }}
  .ctrls button, .ctrls select {{ background:#1b1d36; color:var(--fg); border:1px solid var(--line); border-radius:6px; padding:5px 10px; cursor:pointer; }}
  .ctrls input[type=range] {{ flex:1; min-width:180px; accent-color:var(--acc); }}
  .chk {{ display:inline-flex; gap:5px; align-items:center; font-size:12px; color:var(--mut); background:#181a30; border:1px solid var(--line); padding:4px 8px; border-radius:6px; cursor:pointer; }}
  .meta {{ display:flex; justify-content:space-between; gap:10px; flex-wrap:wrap; margin-top:10px; font-size:12px; color:var(--mut); }}
  .pals {{ display:grid; grid-template-columns:repeat(32,1fr); gap:2px; margin-top:6px; }}
  .sw {{ height:18px; border-radius:2px; border:1px solid rgba(255,255,255,.12); position:relative; }}
  .sw span {{ font:700 8px/1 monospace; color:#fff; text-shadow:0 1px 2px #000; position:absolute; left:1px; bottom:1px; }}
  .strip {{ display:flex; gap:6px; overflow-x:auto; padding:10px 0 4px; margin-top:10px; border-top:1px solid var(--line); }}
  .th {{ cursor:pointer; border:2px solid transparent; border-radius:6px; padding:2px; background:#080812; text-align:center; flex:0 0 auto; }}
  .th.cur {{ border-color:var(--acc); }}
  .th em {{ display:block; font:600 10px/1.2 monospace; color:var(--mut); font-style:normal; margin-top:2px; }}
</style>
</head>
<body>
<h1>dotforge · KR ARPG VFX Study (메이플스토리 × 던전앤파이터 연출 문법 · 64색 잠금)</h1>
<div class="sub">1× 정수 격자 · 최대 64색 인덱스 팔레트 · RGBA 알파 블렌딩 없음 · 오프라인 단독 실행 (Space: 재생 / ←→: 프레임)</div>
<div class="tabs" id="tabs"></div>
<div class="card">
  <div class="head">
    <div><strong id="title"></strong> <span id="pass" class="badge"></span></div>
    <div id="opts" style="display:flex;gap:8px;flex-wrap:wrap;align-items:center;"></div>
  </div>
  <div class="stage-wrap" id="stageWrap"></div>
  <div class="ctrls">
    <button id="play">일시정지</button>
    <button id="prev">←</button>
    <button id="next">→</button>
    <select id="zoom"><option value="2">2×</option><option value="3" selected>3×</option><option value="4">4×</option></select>
    <select id="rate"><option value="1">1×</option><option value="0.5">½×</option><option value="0.25">¼×</option></select>
    <input id="seek" type="range" min="0" max="1" value="0"/>
  </div>
  <div class="meta"><span id="clock"></span><span id="metrics"></span></div>
  <div id="desc" style="margin-top:8px;font-size:12.5px;color:#cbd5f5;"></div>
  <div style="margin-top:10px;font-size:11px;color:var(--mut);display:flex;justify-content:space-between;flex-wrap:wrap;gap:6px;">
    <span id="palLabel"></span><span id="palLegend"></span>
  </div>
  <div class="pals" id="pals"></div>
  <div class="strip" id="strip"></div>
</div>
<script>
const DATA = {manifest_json};
const B64 = "0123456789ABCDEFGHIJKLMNOPQRSTUVWXYZabcdefghijklmnopqrstuvwxyz-_";
const BMAP = Object.fromEntries([...B64].map((c,i)=>[c,i]));
const $ = id => document.getElementById(id);

function decodeRle64(s, len) {{
  const out = new Uint8Array(len);
  let p = 0;
  for (const tok of s.split(',')) {{
    const v = BMAP[tok[0]];
    const run = tok.length > 1 ? parseInt(tok.slice(1), 10) : 1;
    out.fill(v, p, p + run);
    p += run;
  }}
  return out;
}}
function hexToRgb(h) {{
  if (!h || h === 'transparent') return [0, 0, 0];
  return [parseInt(h.slice(1, 3), 16), parseInt(h.slice(3, 5), 16), parseInt(h.slice(5, 7), 16)];
}}
for (const st of DATA.stages) {{
  const len = st.w * st.h;
  st._starts = [0];
  for (const f of st.frames) {{
    f._px = decodeRle64(f.scene, len);
    st._starts.push(st._starts[st._starts.length - 1] + f.hold);
  }}
  st._total = st._starts[st._starts.length - 1];
}}

let stageIdx = 0, palIdx = 0, compareSwaps = false, playing = true, time = 0, curFrame = 0, lastTs = 0;
const curStage = () => DATA.stages[stageIdx];

function drawIndexed(cv, st, palHex, fi) {{
  const ctx = cv.getContext('2d');
  const img = ctx.createImageData(st.w, st.h);
  const d = img.data;
  const px = st.frames[fi]._px;
  const rgb = palHex.map(hexToRgb);
  for (let i = 0; i < px.length; i++) {{
    const c = rgb[px[i]];
    const o = i * 4;
    d[o] = c[0]; d[o + 1] = c[1]; d[o + 2] = c[2]; d[o + 3] = 255;
  }}
  ctx.putImageData(img, 0, 0);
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
      cap.style.cssText = 'font:700 12px monospace;color:#ffd04d;margin-top:6px';
      cap.textContent = list[i].name;
      box.appendChild(cap);
    }}
    wrap.appendChild(box);
  }}
}}

function rebuildPaletteBar() {{
  const st = curStage();
  const pal = st.palettes[palIdx];
  $('palLabel').textContent = pal.name + ' · 동일 인덱스 즉시 스왑';
  $('pals').innerHTML = pal.colors.map((h, i) =>
    `<div class="sw" title="idx ${{i}}: ${{h}}" style="background:${{h}}"><span>${{i}}</span></div>`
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
    cv.className = 'px'; cv.width = st.w; cv.height = st.h;
    const sc = Math.min(1, 88 / st.w);
    cv.style.width = Math.round(st.w * sc) + 'px';
    cv.style.height = Math.round(st.h * sc) + 'px';
    drawIndexed(cv, st, pal.colors, i);
    const em = document.createElement('em');
    em.textContent = 'F' + String(i + 1).padStart(2, '0') + '·' + f.hold + 't';
    el.appendChild(cv); el.appendChild(em);
    el.onclick = () => {{ time = st._starts[i]; playing = false; $('play').textContent = '재생'; render(); }};
    strip.appendChild(el);
  }});
}}

function rebuildStage() {{
  const st = curStage();
  palIdx = Math.min(palIdx, st.palettes.length - 1);
  compareSwaps = false;
  $('tabs').innerHTML = DATA.stages.map((s, i) =>
    `<button class="${{i === stageIdx ? 'active' : ''}}" data-i="${{i}}">${{s.short}}</button>`
  ).join('');
  $('tabs').querySelectorAll('button').forEach(b => b.onclick = () => {{
    stageIdx = +b.dataset.i; time = 0; palIdx = 0; rebuildStage(); render();
  }});

  const optsEl = $('opts');
  optsEl.innerHTML = '';
  const sel = document.createElement('select');
  st.palettes.forEach((p, i) => {{
    const o = document.createElement('option');
    o.value = i; o.textContent = p.name; if (i === palIdx) o.selected = true;
    sel.appendChild(o);
  }});
  sel.onchange = () => {{ palIdx = +sel.value; rebuildPaletteBar(); rebuildStrip(); render(); }};
  optsEl.appendChild(sel);

  const l = document.createElement('label'); l.className = 'chk';
  const cb = document.createElement('input'); cb.type = 'checkbox'; cb.checked = compareSwaps;
  cb.onchange = () => {{ compareSwaps = cb.checked; buildCanvases(); render(); }};
  l.appendChild(cb); l.append('전체 팔레트 비교'); optsEl.appendChild(l);

  $('title').textContent = `${{st.label}} (${{st.w}}×${{st.h}} · ${{st.frames.length}}키프레임 · ${{st._total}}틱)`;
  $('pass').textContent = `${{st.unique_colors}}색 / 상한 64 · GIF ${{(st.gif_pass ? 'PASS' : 'CHECK')}}`;
  $('pass').className = st.gif_pass ? 'badge' : 'badge warn';
  $('desc').textContent = st.notes;
  $('palLegend').textContent = st.pal_legend;
  $('seek').max = st._total - 1;
  buildCanvases();
  rebuildPaletteBar();
  rebuildStrip();
}}

function render() {{
  const st = curStage();
  const tInt = Math.floor(time) % st._total;
  let fi = 0;
  for (let i = 0; i < st.frames.length; i++) {{
    if (tInt >= st._starts[i] && tInt < st._starts[i + 1]) {{ fi = i; break; }}
  }}
  curFrame = fi;
  const f = st.frames[fi];
  $('stageWrap').querySelectorAll('canvas').forEach(cv => {{
    drawIndexed(cv, st, st.palettes[+cv.dataset.pal].colors, fi);
  }});
  $('clock').textContent = `F${{String(fi + 1).padStart(2, '0')}} (${{f.phase}}) · ${{tInt}}/${{st._total}}T`;
  $('metrics').textContent = `유지 ${{f.hold}}틱 · GIF Δmax ${{st.delta_max}}% · seam ${{st.seam}}×`;
  $('seek').value = tInt;
  $('strip').querySelectorAll('.th').forEach((el, i) => el.classList.toggle('cur', i === fi));
}}

$('play').onclick = () => {{ playing = !playing; $('play').textContent = playing ? '일시정지' : '재생'; }};
$('prev').onclick = () => {{ const st = curStage(); playing = false; $('play').textContent = '재생'; time = st._starts[(curFrame + st.frames.length - 1) % st.frames.length]; render(); }};
$('next').onclick = () => {{ const st = curStage(); playing = false; $('play').textContent = '재생'; time = st._starts[(curFrame + 1) % st.frames.length]; render(); }};
$('zoom').onchange = () => {{ buildCanvases(); render(); }};
$('seek').oninput = e => {{ time = +e.target.value; render(); }};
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
// Main Entry: Render All 4 KR ARPG VFX Stages + Strict Validation + Showcase
// ===========================================================================

fn main() -> Result<(), Box<dyn std::error::Error>> {
    fs::create_dir_all(OUT_DIR)?;
    fs::create_dir_all(SHOWCASE_DIR)?;

    // ── Stage 1: Boss Telegraph & Celestial Pillar (MapleStory) ────────────
    let s1_sp_pal = make_pal64("s1_astral_sp64", &S1_ASTRAL_HEX, Some(0))?;
    let s1_pals = [
        ("Astral Gold / Abyss", make_pal64("s1_astral64", &S1_ASTRAL_HEX, None)?),
        ("Crimson Eclipse", make_pal64("s1_crimson64", &S1_CRIMSON_HEX, None)?),
        ("Abyssal Cyan / Jade", make_pal64("s1_cyan64", &S1_CYAN_HEX, None)?),
        ("DF · Ashen Soulfire", make_pal64("s1_dark64", &S1_DARK_HEX, None)?),
        ("PS · Seraphim Dawn", make_pal64("s1_pastel64", &S1_PASTEL_HEX, None)?),
    ];
    let s1_lut = build_lut_add(&s1_pals[0].1, 0.72);
    let s1_dim = build_lut_dim(&s1_pals[0].1, 0.56);
    let s1_bg = build_stage1_bg(&s1_pals[0].1)?;
    let s1_holds: [usize; 16] = [2, 2, 2, 2, 2, 2, 2, 2, 2, 2, 2, 2, 2, 2, 2, 2];
    let s1_phases = [
        "Rune Open", "Fill 35%", "Fill 55%", "Fill 75%", "Fill 95%", "Lock Flash",
        "Pillar Peak", "Chevron Surge", "Shock Expand", "Beam Pinch", "Afterglow",
        "Residual Thread", "Rune Cool I", "Rune Cool II", "Ember Fade", "Loop Reset",
    ];
    let mut s1_sprites = Vec::new();
    let mut s1_scenes = Vec::new();
    let mut s1_meta = Vec::new();
    for i in 0..16 {
        let (actor, glow, vfx, dim_strength) = render_stage1_frame(&s1_sp_pal, i)?;
        let mut sp = glow.clone();
        composite_opaque(&mut sp, &vfx, 0);
        // Depth-ordered lighting: BG dim + point light + floor reflection *BEFORE* VFX & actors!
        let mut sc = s1_bg.clone();
        apply_bg_vignette(&mut sc, &s1_dim, dim_strength, S1_PILLAR_X, S1_FLOOR_Y as f32 + 10.0, 58.0, 56.0);
        let p_int = match i { 6 => 0.38, 7 => 0.32, 8 => 0.24, 5 | 9 => 0.18, _ => 0.10 };
        let light = PointLightSpec {
            x: S1_PILLAR_X,
            y: S1_FLOOR_Y as f32 + 8.0,
            radius: 56.0,
            color: "#ffc83d".into(),
            intensity: p_int,
            falloff: 1.7,
            blend: LightBlendMode::Screen,
            matrix: OrderedMatrix::Bayer8x8,
            orbit_radius: 0.0,
            orbit_phase_offset: 0.0,
            orbit_cycles: 1.0,
            pulse_amp: 0.0,
            pulse_cycles: 1.0,
            cast_shadows: false,
            occluder_indices: vec![],
            soft_radius: 0.0,
            occluder_front_lit: 0.0,
            exclude_indices: vec![11, 12, 35],
            palette_subset: vec![2, 3, 4, 5, 36, 37, 38, 39, 40],
        };
        apply_point_light(&mut sc, &light, None, i as f32 / 16.0)?;
        render_wet_floor_reflection_masked(&mut sc, S1_FLOOR_Y + 1, S1_PILLAR_X, 34.0, i as f32 / 16.0, &[36, 37, 38, 17], None, None);
        composite_lut(&mut sc, &glow, &s1_lut, 0);
        composite_opaque(&mut sc, &actor, 0);
        composite_opaque(&mut sc, &vfx, 0);
        apply_emissive_bloom(&mut sc, &[24], 2, 0.20, Some("#ffd659"), OrderedMatrix::Bayer8x8)?;
        sc.validate_palette_lock()?;
        s1_meta.push(json!({ "phase": s1_phases[i], "hold": s1_holds[i], "scene": encode_rle64(sc.pixels()) }));
        s1_sprites.push(sp);
        s1_scenes.push(sc);
    }
    save_upscaled_png(&s1_scenes[4], format!("{OUT_DIR}/boss_telegraph_fill_4x.png"), 4)?;
    save_upscaled_png(&s1_scenes[6], format!("{OUT_DIR}/boss_telegraph_closeup_4x.png"), 4)?;
    save_sprite_sheet_png(&s1_sprites, 8, 1, format!("{OUT_DIR}/boss_telegraph_vfx_sheet.png"))?;
    save_stage_sheet(&s1_scenes, 8, &s1_pals[0].1, 0, &format!("{OUT_DIR}/boss_telegraph_stage_sheet.png"), &format!("{OUT_DIR}/boss_telegraph_stage_sheet_2x.png"))?;
    let mut s1_tl = expand_by_holds(&s1_scenes, &s1_holds);
    s1_tl.push(s1_scenes[0].clone());
    save_frames_gif(&s1_tl, &[], 4, 2, format!("{OUT_DIR}/boss_telegraph_anim.gif"))?;
    save_frames_gif(&s1_tl, &[], 4, 2, format!("{SHOWCASE_DIR}/kr_arpg_boss_telegraph.gif"))?;
    let s1_crim: Vec<_> = s1_tl.iter().map(|f| swap_clone(f, &s1_pals[1].1)).collect::<Result<_, _>>()?;
    save_frames_gif(&s1_crim, &[], 4, 2, format!("{OUT_DIR}/boss_telegraph_crimson_anim.gif"))?;
    let s1_dark: Vec<_> = s1_tl.iter().map(|f| swap_clone(f, &s1_pals[3].1)).collect::<Result<_, _>>()?;
    save_frames_gif(&s1_dark, &[], 4, 2, format!("{OUT_DIR}/boss_telegraph_dark_anim.gif"))?;
    let s1_past: Vec<_> = s1_tl.iter().map(|f| swap_clone(f, &s1_pals[4].1)).collect::<Result<_, _>>()?;
    save_frames_gif(&s1_past, &[], 4, 2, format!("{OUT_DIR}/boss_telegraph_pastel_anim.gif"))?;
    let s1_sc_rep = validate_png_file(format!("{OUT_DIR}/boss_telegraph_stage_sheet.png"), MAX_COLORS)?;
    let s1_gif_rep = validate_gif_file(format!("{OUT_DIR}/boss_telegraph_anim.gif"), MAX_COLORS)?;
    let s1_pk = validate_canvas(&s1_sprites[6]);

    // ── Stage 2: 2.5D Dual Aura & Ground Breaker (DNF) ───────────────────────
    let s2_sp_pal = make_pal64("s2_amber_sp64", &S2_AMBER_HEX, Some(0))?;
    let s2_pals = [
        ("Nen Amber / Obsidian", make_pal64("s2_amber64", &S2_AMBER_HEX, None)?),
        ("Ghost Violet / Blood", make_pal64("s2_violet64", &S2_VIOLET_HEX, None)?),
        ("Storm Azure / Steel", make_pal64("s2_azure64", &S2_AZURE_HEX, None)?),
        ("DF · Abyssal Blight", make_pal64("s2_dark64", &S2_DARK_HEX, None)?),
        ("PS · Celestial Blossom", make_pal64("s2_pastel64", &S2_PASTEL_HEX, None)?),
    ];
    let s2_lut = build_lut_add(&s2_pals[0].1, 0.72);
    let s2_dim = build_lut_dim(&s2_pals[0].1, 0.56);
    let s2_bg = build_stage2_bg(&s2_pals[0].1)?;
    let s2_holds: [usize; 16] = [2, 2, 2, 2, 2, 1, 2, 2, 2, 2, 2, 2, 2, 2, 2, 2];
    let s2_phases = [
        "Guard", "Ki Coil I", "Ki Coil II", "Dual Aura", "Peak Charge", "Upper Lift (1t)",
        "Slam Impact (2t)", "Shockwave I", "Shockwave II", "Rubble Bounce", "Crack Glow",
        "Dust Settle", "Aura Cool", "Recover I", "Recover II", "Loop Stance",
    ];
    let mut s2_sprites = Vec::new();
    let mut s2_scenes = Vec::new();
    let mut s2_meta = Vec::new();
    for i in 0..16 {
        let (sc, sp) = render_stage2_frame(&s2_bg, &s2_pals[0].1, &s2_sp_pal, &s2_lut, &s2_dim, i)?;
        sc.validate_palette_lock()?;
        s2_meta.push(json!({ "phase": s2_phases[i], "hold": s2_holds[i], "scene": encode_rle64(sc.pixels()) }));
        s2_sprites.push(sp);
        s2_scenes.push(sc);
    }
    save_upscaled_png(&s2_scenes[6], format!("{OUT_DIR}/dual_aura_closeup_4x.png"), 4)?;
    save_upscaled_png(&s2_scenes[8], format!("{OUT_DIR}/dual_aura_bounce_4x.png"), 4)?;
    save_sprite_sheet_png(&s2_sprites, 8, 1, format!("{OUT_DIR}/dual_aura_vfx_sheet.png"))?;
    save_stage_sheet(&s2_scenes, 8, &s2_pals[0].1, 0, &format!("{OUT_DIR}/dual_aura_stage_sheet.png"), &format!("{OUT_DIR}/dual_aura_stage_sheet_2x.png"))?;
    let mut s2_tl = expand_by_holds(&s2_scenes, &s2_holds);
    s2_tl.push(s2_scenes[0].clone());
    save_frames_gif(&s2_tl, &[], 4, 2, format!("{OUT_DIR}/dual_aura_anim.gif"))?;
    save_frames_gif(&s2_tl, &[], 4, 2, format!("{SHOWCASE_DIR}/kr_arpg_dual_aura.gif"))?;
    let s2_vio: Vec<_> = s2_tl.iter().map(|f| swap_clone(f, &s2_pals[1].1)).collect::<Result<_, _>>()?;
    save_frames_gif(&s2_vio, &[], 4, 2, format!("{OUT_DIR}/dual_aura_violet_anim.gif"))?;
    let s2_dark: Vec<_> = s2_tl.iter().map(|f| swap_clone(f, &s2_pals[3].1)).collect::<Result<_, _>>()?;
    save_frames_gif(&s2_dark, &[], 4, 2, format!("{OUT_DIR}/dual_aura_dark_anim.gif"))?;
    let s2_past: Vec<_> = s2_tl.iter().map(|f| swap_clone(f, &s2_pals[4].1)).collect::<Result<_, _>>()?;
    save_frames_gif(&s2_past, &[], 4, 2, format!("{OUT_DIR}/dual_aura_pastel_anim.gif"))?;
    let s2_sc_rep = validate_png_file(format!("{OUT_DIR}/dual_aura_stage_sheet.png"), MAX_COLORS)?;
    let s2_gif_rep = validate_gif_file(format!("{OUT_DIR}/dual_aura_anim.gif"), MAX_COLORS)?;
    let s2_pk = validate_canvas(&s2_sprites[6]);

    // ── Stage 3: Asymmetric Combo -> Finisher (DNF × Maple) ────────────────
    let s3_pals = [
        ("Crimson Edge / Cyan", make_pal64("s3_crimson64", &S3_CRIMSON_HEX, None)?),
        ("Solar Gold / Violet", make_pal64("s3_solar64", &S3_SOLAR_HEX, None)?),
        ("Jade Phantom / Coral", make_pal64("s3_jade64", &S3_JADE_HEX, None)?),
        ("DF · Eclipse Bloodmoon", make_pal64("s3_dark64", &S3_DARK_HEX, None)?),
        ("PS · Pastel Halo", make_pal64("s3_pastel64", &S3_PASTEL_HEX, None)?),
    ];
    let s3_dim = build_lut_dim(&s3_pals[0].1, 0.54);
    let s3_bg = build_stage3_bg(&s3_pals[0].1)?;
    let s3_holds: [usize; 18] = [2, 2, 1, 2, 1, 2, 1, 2, 2, 2, 1, 2, 3, 2, 2, 2, 2, 2];
    let s3_phases = [
        "Stance", "Coil", "Dash Ghosts", "Hit 1 · Cut", "Step", "Hit 2 · Thrust",
        "Pivot", "Hit 3 · Rising", "Pullback", "Silence Dim", "Cut-In Band (1t)",
        "Finisher Burst", "Hitstop Hold", "Crack Cool", "Shadow Back I", "Shadow Back II",
        "Slide In", "Loop Stance",
    ];
    let mut s3_scenes = Vec::new();
    let mut s3_meta = Vec::new();
    for i in 0..18 {
        let sc = render_stage3_frame(&s3_bg, &s3_pals[0].1, &s3_dim, i)?;
        sc.validate_palette_lock()?;
        s3_meta.push(json!({ "phase": s3_phases[i], "hold": s3_holds[i], "scene": encode_rle64(sc.pixels()) }));
        s3_scenes.push(sc);
    }
    save_upscaled_png(&s3_scenes[10], format!("{OUT_DIR}/combo_cutin_4x.png"), 4)?;
    save_upscaled_png(&s3_scenes[11], format!("{OUT_DIR}/combo_finisher_closeup_4x.png"), 4)?;
    save_stage_sheet(&s3_scenes, 6, &s3_pals[0].1, 0, &format!("{OUT_DIR}/combo_finisher_stage_sheet.png"), &format!("{OUT_DIR}/combo_finisher_stage_sheet_2x.png"))?;
    let mut s3_tl = expand_by_holds(&s3_scenes, &s3_holds);
    s3_tl.push(s3_scenes[0].clone());
    save_frames_gif(&s3_tl, &[], 3, 2, format!("{OUT_DIR}/combo_finisher_anim.gif"))?;
    save_frames_gif(&s3_tl, &[], 3, 2, format!("{SHOWCASE_DIR}/kr_arpg_combo_finisher.gif"))?;
    let s3_sol: Vec<_> = s3_tl.iter().map(|f| swap_clone(f, &s3_pals[1].1)).collect::<Result<_, _>>()?;
    save_frames_gif(&s3_sol, &[], 3, 2, format!("{OUT_DIR}/combo_finisher_solar_anim.gif"))?;
    let s3_dark: Vec<_> = s3_tl.iter().map(|f| swap_clone(f, &s3_pals[3].1)).collect::<Result<_, _>>()?;
    save_frames_gif(&s3_dark, &[], 3, 2, format!("{OUT_DIR}/combo_finisher_dark_anim.gif"))?;
    let s3_past: Vec<_> = s3_tl.iter().map(|f| swap_clone(f, &s3_pals[4].1)).collect::<Result<_, _>>()?;
    save_frames_gif(&s3_past, &[], 3, 2, format!("{OUT_DIR}/combo_finisher_pastel_anim.gif"))?;
    let s3_sc_rep = validate_png_file(format!("{OUT_DIR}/combo_finisher_stage_sheet.png"), MAX_COLORS)?;
    let s3_gif_rep = validate_gif_file(format!("{OUT_DIR}/combo_finisher_anim.gif"), MAX_COLORS)?;

    // ── Stage 4: Visual Motif Reuse: Octagram & Chains ─────────────────────
    let s4_sp_pal = make_pal64("s4_amethyst_sp64", &S4_AMETHYST_HEX, Some(0))?;
    let s4_pals = [
        ("Royal Amethyst / Gold", make_pal64("s4_amethyst64", &S4_AMETHYST_HEX, None)?),
        ("Frost Sapphire / Pearl", make_pal64("s4_sapphire64", &S4_SAPPHIRE_HEX, None)?),
        ("Ember Obsidian / Ruby", make_pal64("s4_ruby64", &S4_RUBY_HEX, None)?),
        ("DF · Cathedral Reliquary", make_pal64("s4_dark64", &S4_DARK_HEX, None)?),
        ("PS · Astral Pearl", make_pal64("s4_pastel64", &S4_PASTEL_HEX, None)?),
    ];
    let s4_lut = build_lut_add(&s4_pals[0].1, 0.72);
    let s4_dim = build_lut_dim(&s4_pals[0].1, 0.56);
    let s4_bg = build_stage4_bg(&s4_pals[0].1)?;
    let s4_holds: [usize; 16] = [2, 2, 2, 2, 2, 2, 2, 2, 2, 2, 2, 2, 2, 2, 2, 2];
    let s4_phases = [
        "Signet Open", "Chains In I", "Chains In II", "Seal Ready", "Orbit Shards",
        "Converge", "Chains Taut", "Seal Burst!", "Quadrants I", "Quadrants II",
        "Floor Imprint", "Sigil Glow I", "Sigil Glow II", "Ember Rise", "Erode Fade", "Loop Reset",
    ];
    let mut s4_sprites = Vec::new();
    let mut s4_scenes = Vec::new();
    let mut s4_meta = Vec::new();
    for i in 0..16 {
        let (actor, glow, vfx, dim_strength) = render_stage4_frame(&s4_sp_pal, i)?;
        let mut sp = glow.clone();
        composite_opaque(&mut sp, &vfx, 0);
        // Depth-ordered lighting: BG vignette + point light + rim light + floor reflection *BEFORE* VFX!
        let mut sc = s4_bg.clone();
        apply_bg_vignette(&mut sc, &s4_dim, dim_strength, S4_CX, S4_CY, 62.0, 50.0);
        let l_int = match i { 7 => 0.30, 8 => 0.28, 6 | 9 => 0.25, 10 => 0.20, _ => 0.14 };
        let light_t = clamp01((i as f32 - 8.0) / 5.0);
        let light = PointLightSpec {
            x: S4_CX,
            y: lerp(S4_CY + 14.0, S4_FLOOR_Y as f32 + 10.0, light_t),
            radius: 42.0,
            color: "#c864ff".into(),
            intensity: l_int,
            falloff: 1.8,
            blend: LightBlendMode::Screen,
            matrix: OrderedMatrix::Bayer8x8,
            orbit_radius: 0.0,
            orbit_phase_offset: 0.0,
            orbit_cycles: 1.0,
            pulse_amp: 0.0,
            pulse_cycles: 1.0,
            cast_shadows: false,
            occluder_indices: vec![],
            soft_radius: 0.0,
            occluder_front_lit: 0.0,
            exclude_indices: vec![11, 12, 35],
            palette_subset: vec![2, 3, 4, 5, 36, 37, 38, 39, 40],
        };
        apply_point_light(&mut sc, &light, None, i as f32 / 16.0)?;
        apply_dynamic_rim_light(&mut sc, &light, &[], 20, i as f32 / 16.0);
        render_wet_floor_reflection_masked(&mut sc, S4_FLOOR_Y + 1, S4_CX, 38.0, i as f32 / 16.0, &[36, 37, 38, 17], None, None);
        composite_lut(&mut sc, &glow, &s4_lut, 0);
        composite_opaque(&mut sc, &actor, 0);
        composite_opaque(&mut sc, &vfx, 0);
        apply_emissive_bloom(&mut sc, &[24], 2, 0.20, Some("#d982ff"), OrderedMatrix::Bayer8x8)?;
        sc.validate_palette_lock()?;
        s4_meta.push(json!({ "phase": s4_phases[i], "hold": s4_holds[i], "scene": encode_rle64(sc.pixels()) }));
        s4_sprites.push(sp);
        s4_scenes.push(sc);
    }
    save_upscaled_png(&s4_scenes[5], format!("{OUT_DIR}/motif_orbit_4x.png"), 4)?;
    save_upscaled_png(&s4_scenes[7], format!("{OUT_DIR}/motif_burst_closeup_4x.png"), 4)?;
    save_sprite_sheet_png(&s4_sprites, 8, 1, format!("{OUT_DIR}/motif_awakening_vfx_sheet.png"))?;
    save_stage_sheet(&s4_scenes, 8, &s4_pals[0].1, 0, &format!("{OUT_DIR}/motif_awakening_stage_sheet.png"), &format!("{OUT_DIR}/motif_awakening_stage_sheet_2x.png"))?;
    let mut s4_tl = expand_by_holds(&s4_scenes, &s4_holds);
    s4_tl.push(s4_scenes[0].clone());
    save_frames_gif(&s4_tl, &[], 4, 2, format!("{OUT_DIR}/motif_awakening_anim.gif"))?;
    save_frames_gif(&s4_tl, &[], 4, 2, format!("{SHOWCASE_DIR}/kr_arpg_motif_awakening.gif"))?;
    let s4_sap: Vec<_> = s4_tl.iter().map(|f| swap_clone(f, &s4_pals[1].1)).collect::<Result<_, _>>()?;
    save_frames_gif(&s4_sap, &[], 4, 2, format!("{OUT_DIR}/motif_awakening_sapphire_anim.gif"))?;
    let s4_dark: Vec<_> = s4_tl.iter().map(|f| swap_clone(f, &s4_pals[3].1)).collect::<Result<_, _>>()?;
    save_frames_gif(&s4_dark, &[], 4, 2, format!("{OUT_DIR}/motif_awakening_dark_anim.gif"))?;
    let s4_past: Vec<_> = s4_tl.iter().map(|f| swap_clone(f, &s4_pals[4].1)).collect::<Result<_, _>>()?;
    save_frames_gif(&s4_past, &[], 4, 2, format!("{OUT_DIR}/motif_awakening_pastel_anim.gif"))?;
    let s4_sc_rep = validate_png_file(format!("{OUT_DIR}/motif_awakening_stage_sheet.png"), MAX_COLORS)?;
    let s4_gif_rep = validate_gif_file(format!("{OUT_DIR}/motif_awakening_anim.gif"), MAX_COLORS)?;
    let s4_pk = validate_canvas(&s4_sprites[7]);

    // ── Side-by-Side 4×3 Palette Mood Comparison Board (2× NN) ─────────────
    // Columns: [Original | Dark Fantasy | Pastel Sacred Light]
    let scale = 2u32;
    let gap = 6u32;
    let cw = S1_W * scale;
    let ch = S1_H * scale;
    let board_w = cw * 3 + gap * 4;
    let board_h = ch * 4 + gap * 5;
    let mut rgb = vec![10u8; (board_w * board_h * 3) as usize];
    for y in 0..board_h as usize {
        for x in 0..board_w as usize {
            let o = (y * board_w as usize + x) * 3;
            rgb[o] = 10;
            rgb[o + 1] = 10;
            rgb[o + 2] = 18;
        }
    }
    let rows: [(&IndexedCanvas, [&Palette; 3]); 4] = [
        (&s1_scenes[6], [&s1_pals[0].1, &s1_pals[3].1, &s1_pals[4].1]),
        (&s2_scenes[6], [&s2_pals[0].1, &s2_pals[3].1, &s2_pals[4].1]),
        (&s3_scenes[11], [&s3_pals[0].1, &s3_pals[3].1, &s3_pals[4].1]),
        (&s4_scenes[7], [&s4_pals[0].1, &s4_pals[3].1, &s4_pals[4].1]),
    ];
    for (r, (frame, trio)) in rows.iter().enumerate() {
        let oy = gap + r as u32 * (ch + gap);
        let fw = frame.width();
        let fh = frame.height();
        let pad_y = (ch - fh * scale) / 2;
        for (col, pal) in trio.iter().enumerate() {
            let ox = gap + col as u32 * (cw + gap);
            let colors = pal.colors();
            for y in 0..fh {
                for x in 0..fw {
                    let idx = frame.get_pixel(x as i32, y as i32).unwrap_or(0) as usize;
                    let c = colors[idx.min(colors.len() - 1)];
                    for sy in 0..scale {
                        for sx in 0..scale {
                            let dx = ox + x * scale + sx;
                            let dy = oy + pad_y + y * scale + sy;
                            let o = ((dy * board_w + dx) * 3) as usize;
                            rgb[o] = c.r;
                            rgb[o + 1] = c.g;
                            rgb[o + 2] = c.b;
                        }
                    }
                }
            }
        }
    }
    save_rgb_png(board_w, board_h, &rgb, format!("{OUT_DIR}/palette_mood_compare_2x.png"))?;

    // Separate Dark Fantasy & Pastel Sacred Light showcase GIFs for quick preview
    save_frames_gif(&s1_dark, &[], 4, 2, format!("{SHOWCASE_DIR}/kr_arpg_boss_dark.gif"))?;
    save_frames_gif(&s1_past, &[], 4, 2, format!("{SHOWCASE_DIR}/kr_arpg_boss_pastel.gif"))?;
    save_frames_gif(&s4_dark, &[], 4, 2, format!("{SHOWCASE_DIR}/kr_arpg_motif_dark.gif"))?;
    save_frames_gif(&s4_past, &[], 4, 2, format!("{SHOWCASE_DIR}/kr_arpg_motif_pastel.gif"))?;

    let manifest = json!({
        "stages": [
            {
                "id": "boss_telegraph",
                "short": "01·보스 텔레그래프",
                "label": "01 · 보스 패턴 텔레그래프 & 성좌 기둥 (MapleStory)",
                "w": S1_W, "h": S1_H, "hz": 25,
                "unique_colors": s1_sc_rep.unique_colors,
                "gif_pass": s1_gif_rep.passed,
                "delta_max": format!("{:.1}", s1_gif_rep.max_frame_delta_pct),
                "seam": format!("{:.2}", s1_gif_rep.seam_smoothness_ratio),
                "pal_legend": "1–10:성소 암부 · 11–12:장미창 보호 · 13–24:3단 피라미드 주광 · 25–34:보조 성좌 · 35–44:바닥 · 45–52:캐릭터 · 53–60:먼지/반사 · 61–63:경고/프레이밍/순백",
                "notes": "2.5D 원근 바닥 예고선 내부 Fill-Up → 확정 1틱 락 플래시 + 코너 프레이밍/점진 비네트 암전 → 3단 명도 피라미드(좁은 순백 코어 + 치솟는 셰브런 본체 + `lut_add` 물결 외곽광) 성좌 기둥 + 잔존 바닥 룬 소멸.",
                "palettes": s1_pals.iter().map(|(n, p)| json!({"name": n, "colors": palette_hex_list(p)})).collect::<Vec<_>>(),
                "frames": s1_meta,
            },
            {
                "id": "dual_aura",
                "short": "02·이중 오라&균열",
                "label": "02 · 2.5D 앞/뒤 이중 오라 & 지면 파쇄 (DNF)",
                "w": S2_W, "h": S2_H, "hz": 25,
                "unique_colors": s2_sc_rep.unique_colors,
                "gif_pass": s2_gif_rep.passed,
                "delta_max": format!("{:.1}", s2_gif_rep.max_frame_delta_pct),
                "seam": format!("{:.2}", s2_gif_rep.seam_smoothness_ratio),
                "pal_legend": "1–10:석조 회랑 · 11–12:화로 보호 · 13–24:기/오라 주광 · 25–34:대조 스파크 · 35–44:바닥/균열/돌파편 · 45–52:격투가/뿔투구 골렘 · 53–60:먼지/반사 · 61–63:강조/순백",
                "notes": "캐릭터 뒤(S커브 Back Aura) → 실루엣 → 앞(Front Aura) 3층 깊이 샌드위치와 앞/뒤로 분할된 납작한 타원 충격파(`ry=0.27rx`). 배경 조명을 VFX 이전 패스로 분리해 색 오염을 제거하고, 타격 순간 5요소 동시 합성 + 국소 마이크로 셰이크.",
                "palettes": s2_pals.iter().map(|(n, p)| json!({"name": n, "colors": palette_hex_list(p)})).collect::<Vec<_>>(),
                "frames": s2_meta,
            },
            {
                "id": "combo_finisher",
                "short": "03·연타→막타",
                "label": "03 · 연타→막타 비대칭 콤보 & 반전 피니시 (DNF×Maple)",
                "w": S3_W, "h": S3_H, "hz": 30,
                "unique_colors": s3_sc_rep.unique_colors,
                "gif_pass": s3_gif_rep.passed,
                "delta_max": format!("{:.1}", s3_gif_rep.max_frame_delta_pct),
                "seam": format!("{:.2}", s3_gif_rep.seam_smoothness_ratio),
                "pal_legend": "1–10:황혼 투기장 · 11–12:보름달 보호 · 13–24:주 검기/섬광 · 25–34:보색 색수차/잔상 · 35–44:바닥 · 45–52:인물/골렘 · 53–60:먼지/반사 · 61–63:컷인 밴드/순백",
                "notes": "3연타 마이크로 셰이크 & 고채도→보색→암부 잔상 계단 → 침묵 웅크림·비네트 암전 → 부분 영역 고대비 컷인 반전 밴드 → `ChromaticAberration` 방사형 색수차 피니시 & 3틱 히트스톱 정지.",
                "palettes": s3_pals.iter().map(|(n, p)| json!({"name": n, "colors": palette_hex_list(p)})).collect::<Vec<_>>(),
                "frames": s3_meta,
            },
            {
                "id": "motif_awakening",
                "short": "04·단일 모티프",
                "label": "04 · 단일 기하 모티프 4단계 재사용: 8각 별·사슬 봉인술",
                "w": S4_W, "h": S4_H, "hz": 25,
                "unique_colors": s4_sc_rep.unique_colors,
                "gif_pass": s4_gif_rep.passed,
                "delta_max": format!("{:.1}", s4_gif_rep.max_frame_delta_pct),
                "seam": format!("{:.2}", s4_gif_rep.seam_smoothness_ratio),
                "pal_legend": "1–10:성역 암부 · 11–12:천장 문양 · 13–24:자수정 주광 · 25–34:금빛 사슬/모티프 · 35–44:반사 바닥 · 45–52:로브 술사 · 53–60:사슬 음영/반사 · 61–63:프레이밍/순백",
                "notes": "하나의 기하 키트(`8각 별 + 다이아몬드 + 연속 베지어 사슬`)를 ① 시전 문양·코너 사슬 프레이밍 → ② 공전 수렴 투사체 → ③ 사슬 장력 플래시 & 4분할 파열/마법진 만다라 → ④ 바닥 각인 잔존 소멸까지 4단계 모두 통일 재사용.",
                "palettes": s4_pals.iter().map(|(n, p)| json!({"name": n, "colors": palette_hex_list(p)})).collect::<Vec<_>>(),
                "frames": s4_meta,
            },
        ],
        "validation": {
            "boss_telegraph": { "stage_sheet": s1_sc_rep, "peak_vfx": s1_pk, "gif": s1_gif_rep },
            "dual_aura": { "stage_sheet": s2_sc_rep, "peak_vfx": s2_pk, "gif": s2_gif_rep },
            "combo_finisher": { "stage_sheet": s3_sc_rep, "gif": s3_gif_rep },
            "motif_awakening": { "stage_sheet": s4_sc_rep, "peak_vfx": s4_pk, "gif": s4_gif_rep },
        }
    });

    let manifest_str = serde_json::to_string(&manifest)?;
    fs::write(format!("{OUT_DIR}/manifest.json"), serde_json::to_string_pretty(&manifest)?)?;
    write_html_viewer(&manifest_str)?;

    println!("=== KR ARPG VFX Validation Summary (strict max_colors=64) ===");
    for (name, sc, gf) in [
        ("Stage 1 Boss Telegraph ", &s1_sc_rep, &s1_gif_rep),
        ("Stage 2 Dual Aura      ", &s2_sc_rep, &s2_gif_rep),
        ("Stage 3 Combo Finisher ", &s3_sc_rep, &s3_gif_rep),
        ("Stage 4 Motif Awakening", &s4_sc_rep, &s4_gif_rep),
    ] {
        println!(
            "{name}: sheet=({}c, 8-orphan={:.2}%, pass={}) | gif=({}f, max_c={}, delta_max={:.1}%, seam={:.2}x, pass={})",
            sc.unique_colors,
            sc.true_orphan_8_ratio * 100.0,
            sc.passed,
            gf.frame_count,
            gf.max_frame_colors,
            gf.max_frame_delta_pct,
            gf.seam_smoothness_ratio,
            gf.passed
        );
        if !sc.warnings.is_empty() {
            println!("  sheet warnings: {:?}", sc.warnings);
        }
        if !gf.warnings.is_empty() {
            println!("  gif warnings:   {:?}", gf.warnings);
        }
    }
    println!(
        "Peak VFX (no BG): s1={}c/{:.2}% | s2={}c/{:.2}% | s4={}c/{:.2}%",
        s1_pk.unique_colors, s1_pk.true_orphan_8_ratio * 100.0,
        s2_pk.unique_colors, s2_pk.true_orphan_8_ratio * 100.0,
        s4_pk.unique_colors, s4_pk.true_orphan_8_ratio * 100.0,
    );

    Ok(())
}
