use dotforge_core::{
    anim::{save_frames_gif, save_sprite_sheet_png},
    color::Rgba8,
    dither::OrderedMatrix,
    export::{save_indexed_png, save_rgb_png, save_upscaled_png},
    lighting::{apply_emissive_bloom, apply_point_light, LightBlendMode, PointLightSpec},
    raster::{draw_line, fill_circle, fill_polygon, fill_rect},
    validate::{validate_canvas, validate_gif_file, validate_png_file},
    warp::render_wet_floor_reflection_masked,
    IndexedCanvas, Palette,
};
use serde_json::json;
use std::f32::consts::{PI, TAU};
use std::fs;
use std::path::Path;

const OUT_DIR: &str = "output/kr_arpg_vfx_moods";
const SHOWCASE_DIR: &str = "docs/showcase";
const MAX_COLORS: usize = 64;
const W: u32 = 192;
const H: u32 = 112;
const B64_ALPH: &[u8; 64] = b"0123456789ABCDEFGHIJKLMNOPQRSTUVWXYZabcdefghijklmnopqrstuvwxyz-_";

// Shared 64-color slot semantics:
//   0      : transparent (VFX sprite) / deepest abyss (opaque scene)
//   1..=10 : background sky / stone / architecture
//  11..=12 : protected distant landmark (moon / stars / stained arch)
//  13..=24 : primary VFX ramp (13..16 outer glow, 17..20 mid body, 21..24 hot core)
//  25..=34 : secondary VFX / motif / petal / iron / wisp ramp
//  35..=44 : ground / water / fissure / rubble ramp
//  45..=52 : actor silhouette (45 outline, 49 skin/visor, 50..51 drape/trim, 52 rim)
//  53..=60 : smoke / dust / reflection / mist ramp
//  61..=63 : dramatic accents (61 deep frame, 62 bright warning/highlight, 63 pure #ffffff)

// ===========================================================================
// Shared Deterministic Helpers & Calligraphic Primitives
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
fn ease_out(t: f32) -> f32 {
    let u = 1.0 - clamp01(t);
    1.0 - u * u * u
}

#[inline]
fn ease_in_out(t: f32) -> f32 {
    let u = clamp01(t);
    u * u * (3.0 - 2.0 * u)
}

#[inline]
fn bayer4(x: i32, y: i32) -> f32 {
    OrderedMatrix::Bayer4x4.threshold(x.rem_euclid(4) as u32, y.rem_euclid(4) as u32)
}

#[inline]
fn srgb_to_lin(c: u8) -> f32 {
    let v = c as f32 / 255.0;
    if v <= 0.04045 { v / 12.92 } else { ((v + 0.055) / 1.055).powf(2.4) }
}

#[inline]
fn lin_to_srgb(v: f32) -> u8 {
    let c = v.clamp(0.0, 1.0);
    let s = if c <= 0.0031308 { c * 12.92 } else { 1.055 * c.powf(1.0 / 2.4) - 0.055 };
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
        if s != transparent { *d = s; }
    }
}

fn composite_lut(dst: &mut IndexedCanvas, fx: &IndexedCanvas, lut: &[u8], transparent: u8) {
    for (d, &f) in dst.pixels_mut().iter_mut().zip(fx.pixels().iter()) {
        if f != transparent { *d = lut[(*d as usize) * 64 + (f as usize)]; }
    }
}

fn composite_shifted(dst: &mut IndexedCanvas, src: &IndexedCanvas, dx: i32, dy: i32, transparent: u8) {
    let w = dst.width() as i32;
    let h = dst.height() as i32;
    for y in 0..h {
        let sy = y - dy;
        if sy < 0 || sy >= h { continue; }
        for x in 0..w {
            let sx = x - dx;
            if sx < 0 || sx >= w { continue; }
            if let Some(p) = src.get_pixel(sx, sy) {
                if p != transparent { dst.set_pixel(x, y, p); }
            }
        }
    }
}

fn make_pal64(name: &str, hexes: &[&str; 64], transparent: Option<u8>) -> Result<Palette, String> {
    Palette::from_hex(name, hexes, MAX_COLORS, transparent)
}

fn palette_hex_list(pal: &Palette) -> Vec<String> {
    pal.colors().iter().map(|c| {
        if c.a == 0 { "transparent".to_string() } else { format!("#{:02x}{:02x}{:02x}", c.r, c.g, c.b) }
    }).collect()
}

fn encode_rle64(pixels: &[u8]) -> String {
    let mut out = String::with_capacity(pixels.len() / 2);
    let mut i = 0;
    while i < pixels.len() {
        let v = pixels[i].min(63);
        let mut run = 1usize;
        while i + run < pixels.len() && pixels[i + run].min(63) == v { run += 1; }
        if !out.is_empty() { out.push(','); }
        out.push(B64_ALPH[v as usize] as char);
        if run > 1 { out.push_str(&run.to_string()); }
        i += run;
    }
    out
}

fn expand_by_holds(frames: &[IndexedCanvas], holds: &[usize]) -> Vec<IndexedCanvas> {
    let mut out = Vec::new();
    for (f, &h) in frames.iter().zip(holds.iter()) {
        for _ in 0..h.max(1) { out.push(f.clone()); }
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

fn apply_bg_vignette(
    canvas: &mut IndexedCanvas,
    dim_lut: &[u8; 64],
    strength: f32,
    fx: f32,
    fy: f32,
    inner_rx: f32,
    inner_ry: f32,
) {
    if strength <= 0.02 { return; }
    let w = canvas.width() as i32;
    let h = canvas.height() as i32;
    let edge_scale = lerp(2.05, 0.96, clamp01(strength));
    let rx = inner_rx * edge_scale;
    let ry = inner_ry * edge_scale;
    for y in 0..h {
        for x in 0..w {
            let p = match canvas.get_pixel(x, y) { Some(v) => v, None => continue };
            if p >= 11 && p <= 34 || p >= 45 && p <= 52 || p >= 61 { continue; }
            let nx = (x as f32 - fx) / rx.max(1.0);
            let ny = (y as f32 - fy) / ry.max(1.0);
            let d = (nx * nx + ny * ny).sqrt();
            if d < 0.78 { continue; }
            if d > 1.15 || bayer4(x, y) < (d - 0.78) / 0.37 {
                canvas.set_pixel(x, y, dim_lut[p as usize]);
            }
        }
    }
}

fn draw_tapered_ribbon(canvas: &mut IndexedCanvas, nodes: &[(f32, f32, f32)], color: u8) {
    if nodes.len() < 2 { return; }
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
        if nodes[i].2.max(nodes[i + 1].2) < 0.55 {
            draw_line(canvas, nodes[i].0.round() as i32, nodes[i].1.round() as i32,
                nodes[i + 1].0.round() as i32, nodes[i + 1].1.round() as i32, color);
        } else {
            let quad = [
                (left_pts[i].0.round() as i32, left_pts[i].1.round() as i32),
                (left_pts[i + 1].0.round() as i32, left_pts[i + 1].1.round() as i32),
                (right_pts[i + 1].0.round() as i32, right_pts[i + 1].1.round() as i32),
                (right_pts[i].0.round() as i32, right_pts[i].1.round() as i32),
            ];
            fill_polygon(canvas, &quad, color);
        }
    }
}

#[allow(clippy::too_many_arguments)]
fn draw_crescent_arc(
    canvas: &mut IndexedCanvas,
    cx: f32, cy: f32, rx: f32, ry: f32, rot: f32,
    a0: f32, a1: f32, max_hw: f32, peak_pos: f32, color: u8,
) {
    let steps = (((rx.max(ry)) * (a1 - a0).abs()).ceil() as usize).clamp(16, 84);
    let (cr, sr) = (rot.cos(), rot.sin());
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

#[allow(clippy::too_many_arguments)]
fn draw_ellipse_ring(
    canvas: &mut IndexedCanvas,
    cx: f32, cy: f32, rx: f32, ry: f32, thickness: f32,
    dash_period: i32, phase: f32, color: u8,
) {
    if rx < 1.0 || ry < 0.8 { return; }
    let half = (thickness * 0.5).max(0.5);
    let o_rx = rx + half;
    let o_ry = ry + half * (ry / rx).max(0.28);
    let i_rx = (rx - half).max(0.0);
    let i_ry = (ry - half * (ry / rx).max(0.28)).max(0.0);
    for y in (cy - o_ry - 1.0).floor() as i32..=(cy + o_ry + 1.0).ceil() as i32 {
        let dy = y as f32 - cy;
        for x in (cx - o_rx - 1.0).floor() as i32..=(cx + o_rx + 1.0).ceil() as i32 {
            let dx = x as f32 - cx;
            if (dx * dx) / (o_rx * o_rx) + (dy * dy) / (o_ry * o_ry) > 1.0 { continue; }
            if i_rx > 0.5 && i_ry > 0.5 && (dx * dx) / (i_rx * i_rx) + (dy * dy) / (i_ry * i_ry) < 1.0 { continue; }
            if dash_period > 0 {
                let ang = (dy / ry).atan2(dx / rx) + phase;
                if (((ang / TAU).rem_euclid(1.0) * dash_period as f32) as i32) % 2 == 1 { continue; }
            }
            canvas.set_pixel(x, y, color);
        }
    }
}

fn fill_ellipse_disk(canvas: &mut IndexedCanvas, cx: f32, cy: f32, rx: f32, ry: f32, color: u8) {
    if rx < 0.5 || ry < 0.4 { return; }
    for y in (cy - ry - 1.0).floor() as i32..=(cy + ry + 1.0).ceil() as i32 {
        let dy = (y as f32 - cy) / ry;
        for x in (cx - rx - 1.0).floor() as i32..=(cx + rx + 1.0).ceil() as i32 {
            let dx = (x as f32 - cx) / rx;
            if dx * dx + dy * dy <= 1.0 { canvas.set_pixel(x, y, color); }
        }
    }
}

#[allow(clippy::too_many_arguments)]
fn draw_soft_halo(
    canvas: &mut IndexedCanvas,
    cx: f32, cy: f32, r_inner: f32, r_outer: f32, y_squash: f32, col_in: u8, col_out: u8,
) {
    let span = (r_outer - r_inner).max(1.0);
    for y in (cy - r_outer * y_squash - 1.0).floor() as i32..=(cy + r_outer * y_squash + 1.0).ceil() as i32 {
        let dy = (y as f32 - cy) / y_squash.max(0.2);
        for x in (cx - r_outer - 1.0).floor() as i32..=(cx + r_outer + 1.0).ceil() as i32 {
            let dx = x as f32 - cx;
            let r = (dx * dx + dy * dy).sqrt();
            if r < r_inner || r > r_outer { continue; }
            let t = (r - r_inner) / span;
            if t < 0.36 { canvas.set_pixel(x, y, col_in); }
            else if t < 0.72 { canvas.set_pixel(x, y, if bayer4(x, y) < (0.72 - t) / 0.36 { col_in } else { col_out }); }
            else if bayer4(x, y) < (1.0 - t) / 0.28 { canvas.set_pixel(x, y, col_out); }
        }
    }
}

#[allow(clippy::too_many_arguments)]
fn draw_star_sigil(
    canvas: &mut IndexedCanvas,
    cx: f32, cy: f32, outer_r: f32, inner_r: f32, points: usize, rot: f32,
    y_squash: f32, outer_col: u8, core_col: u8,
) {
    let n = points * 2;
    let mut poly = Vec::with_capacity(n);
    for i in 0..n {
        let a = rot + (i as f32 / n as f32) * TAU;
        let r = if i % 2 == 0 { outer_r } else { inner_r };
        poly.push(((cx + a.cos() * r).round() as i32, (cy + a.sin() * r * y_squash).round() as i32));
    }
    fill_polygon(canvas, &poly, outer_col);
    if core_col != outer_col && outer_r >= 4.0 {
        let mut inner = Vec::with_capacity(n);
        for i in 0..n {
            let a = rot + (i as f32 / n as f32) * TAU;
            let r = (if i % 2 == 0 { outer_r } else { inner_r }) * 0.56;
            inner.push(((cx + a.cos() * r).round() as i32, (cy + a.sin() * r * y_squash).round() as i32));
        }
        fill_polygon(canvas, &inner, core_col);
    }
}

#[allow(clippy::too_many_arguments)]
fn draw_dust_puff(
    canvas: &mut IndexedCanvas,
    cx: f32, cy: f32, r: f32, squash_y: f32,
    outline: u8, dark: u8, mid: u8, lit: u8, rim: u8,
) {
    if r < 1.2 { return; }
    let ry = (r * squash_y).max(1.0);
    for y in (cy - ry - 1.5).floor() as i32..=(cy + ry + 1.5).ceil() as i32 {
        let dy = (y as f32 - cy) / ry;
        for x in (cx - r - 1.5).floor() as i32..=(cx + r + 1.5).ceil() as i32 {
            let dx = (x as f32 - cx) / r;
            let d = (dx * dx + dy * dy).sqrt() + (fbm2(x as f32 * 0.25, y as f32 * 0.25, 137) - 0.5) * 0.24;
            if d > 1.06 { continue; }
            if d > 0.87 { canvas.set_pixel(x, y, if dy < -0.25 { rim } else { outline }); }
            else if dy < -0.25 { canvas.set_pixel(x, y, lit); }
            else if dy < 0.25 { canvas.set_pixel(x, y, mid); }
            else { canvas.set_pixel(x, y, dark); }
        }
    }
}

/// Curved calligraphic feather primitive (shared by Seraph wings & drifting pastel feathers!).
#[allow(clippy::too_many_arguments)]
fn draw_feather(
    canvas: &mut IndexedCanvas,
    ox: f32, oy: f32, angle: f32, length: f32, width: f32, curve: f32,
    outline: u8, dark_col: u8, mid_col: u8, tip_col: u8,
) {
    let steps = (length.ceil() as usize).clamp(4, 24);
    let (ca, sa) = (angle.cos(), angle.sin());
    let (nx, ny) = (-sa, ca);
    let mut left = Vec::with_capacity(steps + 1);
    let mut right = Vec::with_capacity(steps + 1);
    let mut spine = Vec::with_capacity(steps + 1);
    for i in 0..=steps {
        let t = i as f32 / steps as f32;
        let bend = curve * t * t;
        let px = ox + ca * (t * length) + nx * bend;
        let py = oy + sa * (t * length) + ny * bend;
        let hw = width * (t * PI).max(0.0).sin().max(0.0).powf(0.65) * (1.0 - t * 0.25);
        spine.push((px, py));
        left.push((px + nx * hw, py + ny * hw));
        right.push((px - nx * hw, py - ny * hw));
    }
    for i in 0..steps {
        let t = i as f32 / steps as f32;
        let col = if t > 0.62 { tip_col } else if t > 0.28 { mid_col } else { dark_col };
        let quad = [
            (left[i].0.round() as i32, left[i].1.round() as i32),
            (left[i + 1].0.round() as i32, left[i + 1].1.round() as i32),
            (right[i + 1].0.round() as i32, right[i + 1].1.round() as i32),
            (right[i].0.round() as i32, right[i].1.round() as i32),
        ];
        fill_polygon(canvas, &quad, col);
        if outline != 0 && width >= 1.6 {
            draw_line(canvas, left[i].0.round() as i32, left[i].1.round() as i32,
                left[i + 1].0.round() as i32, left[i + 1].1.round() as i32, outline);
        }
    }
    if length >= 5.0 {
        for i in 0..(steps * 3 / 4) {
            draw_line(canvas, spine[i].0.round() as i32, spine[i].1.round() as i32,
                spine[i + 1].0.round() as i32, spine[i + 1].1.round() as i32, tip_col);
        }
    }
}

/// Angled lotus / sakura curved teardrop petal.
#[allow(clippy::too_many_arguments)]
fn draw_petal(
    canvas: &mut IndexedCanvas,
    ox: f32, oy: f32, angle: f32, length: f32, width: f32,
    outline: u8, base_col: u8, mid_col: u8, tip_col: u8,
) {
    let steps = (length.ceil() as usize).clamp(5, 22);
    let (ca, sa) = (angle.cos(), angle.sin());
    let (nx, ny) = (-sa, ca);
    let mut left = Vec::with_capacity(steps + 1);
    let mut right = Vec::with_capacity(steps + 1);
    for i in 0..=steps {
        let t = i as f32 / steps as f32;
        let px = ox + ca * (t * length);
        let py = oy + sa * (t * length);
        let w = width * (t * PI).max(0.0).sin().max(0.0).powf(0.55) * (0.35 + 0.65 * t.min(0.7) / 0.7);
        left.push((px + nx * w, py + ny * w));
        right.push((px - nx * w, py - ny * w));
    }
    for i in 0..steps {
        let t = i as f32 / steps as f32;
        let col = if t > 0.64 { tip_col } else if t > 0.28 { mid_col } else { base_col };
        fill_polygon(canvas, &[
            (left[i].0.round() as i32, left[i].1.round() as i32),
            (left[i + 1].0.round() as i32, left[i + 1].1.round() as i32),
            (right[i + 1].0.round() as i32, right[i + 1].1.round() as i32),
            (right[i].0.round() as i32, right[i].1.round() as i32),
        ], col);
        if outline != 0 {
            draw_line(canvas, left[i].0.round() as i32, left[i].1.round() as i32,
                left[i + 1].0.round() as i32, left[i + 1].1.round() as i32, outline);
            draw_line(canvas, right[i].0.round() as i32, right[i].1.round() as i32,
                right[i + 1].0.round() as i32, right[i + 1].1.round() as i32, outline);
        }
    }
}

// ===========================================================================
// Scenario 1 (Dark Fantasy): Scythe Reaper Execution & Soul Wisp Rift
// ===========================================================================

const M1_FLOOR_Y: i32 = 86;

const M1_BLOOD_HEX: [&str; 64] = [
    "#060507",
    "#09070b", "#0f0b12", "#161019", "#1e1621", "#271d29",
    "#322533", "#3e2e3d", "#4b3847", "#5a4452", "#6b525e",
    "#73363b", "#b86b66",
    "#260a0a", "#4d1212", "#781b19", "#a82820", "#d43f2c", "#e86438",
    "#f28e4b", "#f7b56e", "#fad9a2", "#fcecd0", "#fff7e8", "#ffffff",
    "#131c24", "#1f303b", "#2e4857", "#426678", "#5c889c",
    "#7baec0", "#a1ced9", "#c7e6eb", "#e3f4f7", "#f5fcfc",
    "#050406", "#0f0d10", "#17141a", "#201c24", "#2b2630",
    "#393240", "#494050", "#5c5061", "#706273", "#8a7a8a",
    "#050406", "#141016", "#261f29", "#3d3340", "#bfa091",
    "#47141a", "#bf3038", "#f0d0c9",
    "#120e12", "#241d21", "#382e33", "#4f4245", "#80493a",
    "#241d26", "#3b2e3b", "#5c4959",
    "#571019", "#cf2f3d", "#ffffff",
];

const M1_SOUL_HEX: [&str; 64] = [
    "#050608",
    "#07090d", "#0c1017", "#121821", "#19222e", "#212d3b",
    "#2a3847", "#344454", "#405263", "#4e6173", "#5e7385",
    "#697d8a", "#a3bdc7",
    "#0d1f1f", "#143836", "#1c5750", "#26786b", "#339c87", "#48bf9f",
    "#6bd9b6", "#96ebc9", "#c2f5df", "#e0faf0", "#f2fcf8", "#ffffff",
    "#1e182e", "#32264d", "#4c3870", "#6b4f96", "#8c69bd",
    "#ae8ad9", "#ccb0eb", "#e3d1f5", "#f2e8fa", "#faf7fc",
    "#040507", "#0d1117", "#141a21", "#1d252e", "#27323d",
    "#35424f", "#455463", "#586978", "#6e808f", "#889ba8",
    "#050608", "#12171c", "#222b33", "#38454f", "#bfa79c",
    "#1d4a45", "#4cc9b0", "#d4f7ef",
    "#101417", "#1f262b", "#313b42", "#47545c", "#528279",
    "#1d2933", "#304252", "#4d667a",
    "#1c4240", "#59e0c4", "#ffffff",
];

const M1_GOLD_HEX: [&str; 64] = [
    "#070505",
    "#0b0809", "#120d0f", "#1a1315", "#241a1d", "#2e2226",
    "#3b2b30", "#4a363b", "#594247", "#6b5054", "#7f6063",
    "#96786a", "#d4b59c",
    "#261608", "#4a2a0d", "#734212", "#9e5e19", "#c97e24", "#e3a13b",
    "#f2c15c", "#f7d988", "#fae8b4", "#fcf2d4", "#fffaf0", "#ffffff",
    "#24151a", "#3d222b", "#5c3340", "#804759", "#a65f75",
    "#c97f96", "#e0a6b8", "#f0cad5", "#f7e3e9", "#fcf5f7",
    "#060404", "#120e0e", "#1c1616", "#261f1f", "#332929",
    "#423636", "#544545", "#695757", "#806c6c", "#998484",
    "#060505", "#171212", "#2b2222", "#453838", "#ccb09c",
    "#573812", "#e0a83a", "#faebd2",
    "#141010", "#261f1f", "#3b3030", "#524444", "#8a6845",
    "#292020", "#423333", "#665050",
    "#633f10", "#f0be4a", "#ffffff",
];

fn build_m1_bg(pal: &Palette) -> Result<IndexedCanvas, String> {
    let mut c = IndexedCanvas::new(W, H, pal.clone(), 1)?;
    for y in 0..M1_FLOOR_Y {
        let t = y as f32 / M1_FLOOR_Y as f32;
        draw_line(&mut c, 0, y, W as i32 - 1, y, (1.0 + t * 4.0).clamp(1.0, 5.0) as u8);
    }
    // Muted blood eclipse moon behind drifting fog bank (protected 11-12)
    fill_circle(&mut c, 54, 28, 13, 11);
    fill_circle(&mut c, 54, 28, 9, 12);
    // Low misty cloud bands cutting across moon
    draw_line(&mut c, 28, 32, 82, 32, 3);
    draw_line(&mut c, 34, 33, 76, 33, 2);
    // Gothic iron cemetery fence silhouettes
    for x in (6..W as i32).step_by(14) {
        draw_line(&mut c, x, 56, x, M1_FLOOR_Y - 1, 2);
        c.set_pixel(x, 54, 3);
        c.set_pixel(x - 1, 55, 2);
        c.set_pixel(x + 1, 55, 2);
    }
    draw_line(&mut c, 0, 62, W as i32 - 1, 62, 3);
    draw_line(&mut c, 0, 76, W as i32 - 1, 76, 3);
    // Perspective cobblestone crypt bridge
    for y in M1_FLOOR_Y..H as i32 {
        let t = (y - M1_FLOOR_Y) as f32 / (H as i32 - M1_FLOOR_Y) as f32;
        draw_line(&mut c, 0, y, W as i32 - 1, y, if t < 0.14 { 39 } else if t < 0.5 { 37 } else { 36 });
    }
    draw_line(&mut c, 0, M1_FLOOR_Y, W as i32 - 1, M1_FLOOR_Y, 40);
    for k in -4..=4 {
        draw_line(&mut c, 96 + k * 14, M1_FLOOR_Y + 1, 96 + k * 32, H as i32 - 1, 35);
    }
    Ok(c)
}

/// Crisp integer twinkling star sparkle (avoids thin subpixel polygon collapse on tiny radii).
fn draw_pixel_sparkle(canvas: &mut IndexedCanvas, cx: i32, cy: i32, big: bool, rim_col: u8, core_col: u8) {
    canvas.set_pixel(cx, cy, core_col);
    for &(dx, dy) in &[(-1, 0), (1, 0), (0, -1), (0, 1)] {
        canvas.set_pixel(cx + dx, cy + dy, rim_col);
    }
    if big {
        for &(dx, dy) in &[(-2, 0), (2, 0), (0, -2), (0, 2)] {
            canvas.set_pixel(cx + dx, cy + dy, rim_col);
        }
    }
}

fn draw_reaper(
    c: &mut IndexedCanvas,
    fx: i32, fy: i32, lean: i32, scythe_ang: f32, glint: bool, tick: f32,
) -> (f32, f32) {
    let bx = fx + lean;
    let sw = ((tick * TAU).sin() * 2.5).round() as i32;
    fill_ellipse_disk(c, fx as f32, fy as f32 + 2.0, 12.0, 2.5, 35);
    // Tattered hooded shroud flowing backward
    fill_polygon(c, &[
        (bx - 6, fy - 24), (bx + 6, fy - 24),
        (fx + 9, fy - 2), (fx + 3, fy + 2), (fx - 5 - sw, fy - 1),
        (fx - 13 - sw, fy + 2), (fx - 10, fy - 10),
    ], 45);
    fill_polygon(c, &[
        (bx - 5, fy - 23), (bx + 5, fy - 23),
        (fx + 7, fy - 3), (fx + 2, fy + 1), (fx - 4 - sw, fy - 2),
        (fx - 11 - sw, fy + 1), (fx - 9, fy - 10),
    ], 46);
    fill_polygon(c, &[(bx, fy - 23), (bx + 5, fy - 23), (fx + 6, fy - 4), (fx + 1, fy - 2)], 47);
    // Crimson/accent mantle trim
    draw_line(c, bx - 5, fy - 22, bx + 5, fy - 22, 51);
    draw_line(c, bx - 8 - sw, fy - 1, fx + 4, fy - 1, 50);
    // Pointed cowl hood + glowing eye slit
    fill_polygon(c, &[
        (bx - 5, fy - 24), (bx + 5, fy - 24), (bx + 4, fy - 31),
        (bx - 1, fy - 34), (bx - 8, fy - 29),
    ], 45);
    fill_polygon(c, &[
        (bx - 4, fy - 25), (bx + 3, fy - 25), (bx + 2, fy - 30),
        (bx - 1, fy - 32), (bx - 6, fy - 29),
    ], 47);
    fill_rect(c, bx, fy - 29, 3, 3, 45);
    c.set_pixel(bx + 2, fy - 28, if glint { 63 } else { 62 });

    // Great-scythe shaft & giant curved crescent blade!
    let grip = (bx as f32 + 5.0, fy as f32 - 16.0);
    let (ca, sa) = (scythe_ang.cos(), scythe_ang.sin());
    let tail = (grip.0 - ca * 14.0, grip.1 - sa * 14.0);
    let tip_top = (grip.0 + ca * 30.0, grip.1 + sa * 30.0);
    draw_tapered_ribbon(c, &[(tail.0, tail.1, 1.5), (tip_top.0, tip_top.1, 1.8)], 45);
    draw_tapered_ribbon(c, &[(tail.0, tail.1, 0.8), (tip_top.0, tip_top.1, 0.9)], 48);
    // Curved blade sweeping perpendicular backward from pole head
    let blade_rot = scythe_ang + PI * 0.52;
    draw_crescent_arc(c, tip_top.0 + blade_rot.cos() * 14.0, tip_top.1 + blade_rot.sin() * 14.0,
        16.0, 14.0, blade_rot + PI, -1.2, 1.15, 2.8, 0.25, 45);
    draw_crescent_arc(c, tip_top.0 + blade_rot.cos() * 14.0, tip_top.1 + blade_rot.sin() * 14.0,
        16.0, 14.0, blade_rot + PI, -1.15, 1.05, 1.7, 0.25, if glint { 63 } else { 33 });
    tip_top
}

fn render_m1_frame(bg: &IndexedCanvas, _pal: &Palette, sp_pal: &Palette, lut: &[u8], dim: &[u8; 64], i: usize) -> Result<(IndexedCanvas, IndexedCanvas), String> {
    let mut c = bg.clone();
    let mut glow = IndexedCanvas::new(W, H, sp_pal.clone(), 0)?;
    let mut vfx = IndexedCanvas::new(W, H, sp_pal.clone(), 0)?;
    let mut actor = IndexedCanvas::new(W, H, sp_pal.clone(), 0)?;
    let fy = M1_FLOOR_Y + 8;
    let tick = i as f32 / 18.0;

    // Slow ominous hoist -> blade glint -> explosive guillotine sweep -> abyss rift & 3 rising soul wisps -> settle
    let (rx, lean, sang, glint, dim_s) = match i {
        0 => (58, 0, -0.35, false, 0.0),
        1 => (56, -1, -0.78, false, 0.0),
        2 => (54, -2, -1.22, false, 0.14),
        3 => (52, -3, -1.68, false, 0.28),
        4 => (52, -4, -2.02, true, 0.44),
        5 => (56, -2, -2.18, true, 0.58),
        6 => (72, 4, -0.72, true, 0.72),
        7 => (84, 7, 0.45, true, 0.74),
        8 => (88, 8, 0.62, false, 0.62),
        9 => (88, 8, 0.66, false, 0.50),
        10 => (86, 6, 0.64, false, 0.36),
        11 => (82, 4, 0.52, false, 0.24),
        12 => (76, 2, 0.28, false, 0.14),
        13 => (70, 1, 0.06, false, 0.06),
        14 => (66, 0, -0.10, false, 0.0),
        15 => (62, 0, -0.22, false, 0.0),
        16 => (60, 0, -0.29, false, 0.0),
        _ => (58, 0, -0.35, false, 0.0),
    };

    apply_bg_vignette(&mut c, dim, dim_s, 108.0, fy as f32 - 22.0, 62.0, 44.0);
    let l_int = match i { 6..=8 => 0.34, 5 | 9 => 0.24, 10..=12 => 0.16, _ => 0.08 };
    let light = PointLightSpec {
        x: if i >= 6 { 112.0 } else { rx as f32 + 10.0 },
        y: fy as f32 - 16.0,
        radius: 46.0,
        color: "#e85d38".into(),
        intensity: l_int,
        falloff: 1.8,
        blend: LightBlendMode::Screen,
        matrix: OrderedMatrix::Bayer8x8,
        orbit_radius: 0.0, orbit_phase_offset: 0.0, orbit_cycles: 1.0,
        pulse_amp: 0.0, pulse_cycles: 1.0,
        cast_shadows: false, occluder_indices: vec![], soft_radius: 0.0, occluder_front_lit: 0.0,
        exclude_indices: vec![11, 12, 35],
        palette_subset: vec![2, 3, 4, 5, 36, 37, 38, 39, 40],
    };
    apply_point_light(&mut c, &light, None, tick)?;
    render_wet_floor_reflection_masked(&mut c, M1_FLOOR_Y + 1, 112.0, 32.0, tick, &[36, 37, 38, 17], None, None);

    // Abyssal floor rift opened by the scythe strike (F07..F15)
    if (7..=15).contains(&i) {
        let rt = if i <= 11 { clamp01((i - 7) as f32 / 2.0) } else { 1.0 - (i - 11) as f32 / 4.5 };
        let rw = 34.0 * rt;
        draw_soft_halo(&mut glow, 118.0, fy as f32 + 1.0, rw * 0.4, rw * 1.4, 0.30, 16, 14);
        fill_ellipse_disk(&mut c, 118.0, fy as f32 + 1.0, rw, rw * 0.22, 35);
        draw_ellipse_ring(&mut vfx, 118.0, fy as f32 + 1.0, rw, rw * 0.22, 1.5, if i >= 13 { 12 } else { 0 }, tick * 2.0, if i <= 9 { 22 } else { 18 });
    }

    // Scraping ground spark drag on windup hoist (F02..F04)
    let tip = draw_reaper(&mut actor, rx, fy, lean, sang, glint, tick * 2.0);
    if i == 4 || i == 5 {
        draw_star_sigil(&mut vfx, tip.0, tip.1, if i == 5 { 13.0 } else { 7.5 }, 1.5, 4, i as f32 * 0.3, 1.0, 21, 63);
    }

    // Giant diagonal guillotine scythe smear arcs (F06..F09)
    if (6..=9).contains(&i) {
        let dt = (i - 6) as f32;
        let imp = 1.0 - dt * 0.24;
        draw_soft_halo(&mut glow, 108.0, fy as f32 - 22.0, 0.0, 38.0, 0.85, 16, 14);
        draw_crescent_arc(&mut vfx, 96.0, fy as f32 - 20.0, 56.0, 44.0, 0.22, -2.15 + dt * 0.28, 0.48, 7.6 * imp, 0.62, 17);
        draw_crescent_arc(&mut vfx, 98.0, fy as f32 - 20.0, 53.0, 41.0, 0.22, -2.0 + dt * 0.28, 0.44, 4.0 * imp, 0.62, 20);
        draw_crescent_arc(&mut vfx, 100.0, fy as f32 - 20.0, 50.0, 38.0, 0.22, -1.8 + dt * 0.28, 0.40, 1.8 * imp, 0.62, 63);
        if i <= 8 {
            draw_star_sigil(&mut vfx, 128.0, fy as f32 - 3.0, 18.0 * imp, 3.2 * imp, 8, dt * 0.2, 0.72, 20, 63);
        }
        // Impact dust curtain kicking right & left
        let spread = 12.0 + dt * 7.0;
        draw_dust_puff(&mut vfx, 124.0 - spread, fy as f32 - 1.0, 6.2 * imp + 1.5, 0.56, 53, 54, 55, 56, 57);
        draw_dust_puff(&mut vfx, 124.0 + spread, fy as f32 - 1.0, 7.0 * imp + 1.5, 0.56, 53, 54, 55, 56, 57);
    }

    // 3 Rising Spectral Soul Wisps erupting from the dark rift (F08..F15)!
    if (8..=15).contains(&i) {
        let dt = (i - 8) as f32;
        for k in 0..3 {
            let delay = k as f32 * 0.9;
            if dt < delay { continue; }
            let wt = (dt - delay) / 5.5;
            if wt > 1.0 { continue; }
            let fade = (1.0 - wt).max(0.0);
            let wx = 112.0 + (k as f32 - 1.0) * 16.0 + (wt * TAU + k as f32 * 2.0).sin() * 6.0;
            let wy = fy as f32 - 4.0 - wt * 52.0;
            let tail_x = wx - (wt * TAU + k as f32 * 2.0).cos() * 4.5;
            let tail_y = wy + 12.0 * fade + 3.0;
            draw_tapered_ribbon(&mut vfx, &[(tail_x, tail_y, 0.4), (wx, wy, 3.2 * fade + 0.8)], 27);
            draw_tapered_ribbon(&mut vfx, &[(tail_x * 0.4 + wx * 0.6, tail_y * 0.4 + wy * 0.6, 0.3), (wx, wy, 1.8 * fade + 0.5)], 31);
            fill_circle(&mut vfx, wx.round() as i32, wy.round() as i32, (2.2 * fade + 0.6).round() as i32, 34);
        }
    }

    let mut sp = glow.clone();
    composite_opaque(&mut sp, &vfx, 0);
    let (sdx, sdy) = match i { 7 => (1, -2), 8 => (-1, 1), _ => (0, 0) };
    composite_lut(&mut c, &glow, lut, 0);
    composite_shifted(&mut c, &actor, sdx, sdy, 0);
    composite_shifted(&mut c, &vfx, sdx, sdy, 0);
    apply_emissive_bloom(&mut c, &[24], 2, 0.18, Some("#f28e4b"), OrderedMatrix::Bayer8x8)?;
    Ok((c, sp))
}

// ===========================================================================
// Scenario 2 (Dark Fantasy): Kneeling Knight & Domino Iron Spears
// ===========================================================================

const M2_FLOOR_Y: i32 = 86;

const M2_IRON_HEX: [&str; 64] = [
    "#050507",
    "#08090c", "#0e1014", "#15181e", "#1d2129", "#262c36",
    "#303845", "#3c4554", "#495466", "#576478", "#68778c",
    "#786c73", "#aba0a3",
    "#21080a", "#451014", "#6e171c", "#9c2227", "#c93436", "#e3564b",
    "#f27d68", "#f7a892", "#faccc0", "#fce4dc", "#fff4f0", "#ffffff",
    "#1c1f29", "#2b303d", "#3e4554", "#555f70", "#707d91",
    "#8e9db0", "#b0bdd0", "#d0dae6", "#e8eef5", "#f7fafc",
    "#040406", "#0e0f12", "#17191f", "#21242b", "#2d313b",
    "#3c414d", "#4d5361", "#606778", "#767e8f", "#8f98a8",
    "#050507", "#14161a", "#262a33", "#3e4452", "#c4a897",
    "#4f1419", "#d43b3f", "#f2d6d4",
    "#101014", "#212126", "#33333b", "#4a4952", "#824e4c",
    "#212430", "#383d4f", "#596078",
    "#5c1218", "#db3b42", "#ffffff",
];

const M2_BLIGHT_HEX: [&str; 64] = [
    "#040605",
    "#070a09", "#0c120f", "#121a16", "#19241e", "#212e27",
    "#2b3b32", "#364a3f", "#42594d", "#506b5c", "#60806e",
    "#738570", "#a6b89e",
    "#0a1c0f", "#12361c", "#1b542a", "#267538", "#359949", "#4cbd5e",
    "#6fd979", "#99eb9e", "#c4f5c7", "#e0fae2", "#f2fcf3", "#ffffff",
    "#1c211f", "#2d3632", "#414f48", "#586b61", "#738a7d",
    "#92ab9d", "#b5c9bd", "#d4e3da", "#e8f2ec", "#f7faf8",
    "#040504", "#0e120f", "#161c18", "#202922", "#2b382f",
    "#3a4a3f", "#4b5e50", "#5f7565", "#768f7c", "#91ab97",
    "#050705", "#141a16", "#263029", "#3d4d42", "#c4b09e",
    "#1d4d2a", "#52c968", "#d6f7db",
    "#0f1410", "#1f2921", "#313d34", "#47574b", "#5c8566",
    "#1c2b22", "#2f4739", "#4d705b",
    "#1e4d28", "#61e078", "#ffffff",
];

const M2_FROST_HEX: [&str; 64] = [
    "#05070a",
    "#080c12", "#0e141c", "#141d29", "#1c2838", "#253447",
    "#304259", "#3c526b", "#496380", "#587596", "#6a8aad",
    "#7f9cb5", "#bfd9ed",
    "#0b1c30", "#133254", "#1d4e80", "#2970ad", "#3b96d4", "#59b8eb",
    "#82d2f7", "#aee4fa", "#d1f0fc", "#e6f7fe", "#f5fcff", "#ffffff",
    "#1d222e", "#2d3547", "#414c63", "#586785", "#7486a8",
    "#95a7c7", "#b7c6e0", "#d6e0f0", "#ebf0f7", "#f7f9fc",
    "#04060a", "#0f141c", "#17202b", "#212d3d", "#2c3c52",
    "#3b4f69", "#4d6482", "#617c9e", "#7996b8", "#95b2d1",
    "#05080d", "#141d29", "#26364a", "#3f5570", "#d4bfb0",
    "#1a4870", "#5cbef2", "#ddf5ff",
    "#101621", "#202b3d", "#314159", "#475b78", "#5e87a6",
    "#1f314a", "#334d70", "#5478a3",
    "#1d4870", "#70cfff", "#ffffff",
];

fn build_m2_bg(pal: &Palette) -> Result<IndexedCanvas, String> {
    let mut c = IndexedCanvas::new(W, H, pal.clone(), 1)?;
    for y in 0..M2_FLOOR_Y {
        let t = y as f32 / M2_FLOOR_Y as f32;
        draw_line(&mut c, 0, y, W as i32 - 1, y, (1.0 + t * 4.0).clamp(1.0, 5.0) as u8);
    }
    // Ruined stone viaduct arches & distant storm silhouettes
    for &ax in &[18, 72, 126, 178] {
        fill_rect(&mut c, ax - 7, 36, 14, M2_FLOOR_Y - 36, 2);
        draw_line(&mut c, ax - 7, 36, ax - 7, M2_FLOOR_Y - 1, 4);
    }
    // Broken dark stone parapet horizon
    fill_rect(&mut c, 0, M2_FLOOR_Y - 10, W as i32, 10, 3);
    draw_line(&mut c, 0, M2_FLOOR_Y - 10, W as i32 - 1, M2_FLOOR_Y - 10, 5);
    // Subtle distant gothic broken arch horizon (no flat oval UFO cloud!)
    for &(ax, ah) in &[(42, 42), (96, 28), (150, 38)] {
        draw_line(&mut c, ax - 18, M2_FLOOR_Y - 10, ax, ah, 2);
        draw_line(&mut c, ax + 18, M2_FLOOR_Y - 10, ax, ah, 2);
    }
    for y in M2_FLOOR_Y..H as i32 {
        let t = (y - M2_FLOOR_Y) as f32 / (H as i32 - M2_FLOOR_Y) as f32;
        draw_line(&mut c, 0, y, W as i32 - 1, y, if t < 0.14 { 39 } else if t < 0.52 { 37 } else { 36 });
    }
    draw_line(&mut c, 0, M2_FLOOR_Y, W as i32 - 1, M2_FLOOR_Y, 40);
    for k in -4..=4 {
        draw_line(&mut c, 96 + k * 14, M2_FLOOR_Y + 1, 96 + k * 32, H as i32 - 1, 35);
    }
    Ok(c)
}

fn draw_kneeling_knight(c: &mut IndexedCanvas, fx: i32, fy: i32, slam_down: bool, tick: f32) {
    fill_ellipse_disk(c, fx as f32, fy as f32 + 2.0, 11.0, 2.6, 35);
    let crouch = if slam_down { 4 } else { 0 };
    let sw = ((tick * TAU).sin() * 2.0).round() as i32;
    // Tattered cape behind
    fill_polygon(c, &[(fx - 4, fy - 22 + crouch), (fx - 15 - sw, fy - 14 + crouch), (fx - 18 - sw, fy - 2), (fx - 6, fy - 4)], 50);
    draw_line(c, fx - 5, fy - 21 + crouch, fx - 14 - sw, fy - 14 + crouch, 51);
    // Armored legs (kneeling when slam_down!)
    fill_rect(c, fx - 6, fy - 9 + crouch, 5, 10 - crouch, 45);
    fill_rect(c, fx - 5, fy - 8 + crouch, 3, 8 - crouch, 46);
    fill_rect(c, fx + 1, fy - 9, 5, 10, 45);
    fill_rect(c, fx + 2, fy - 8, 3, 8, 47);
    // Cuirass & pauldrons
    fill_polygon(c, &[(fx - 6, fy - 9 + crouch), (fx + 6, fy - 9 + crouch), (fx + 9, fy - 22 + crouch), (fx - 8, fy - 22 + crouch)], 45);
    fill_polygon(c, &[(fx - 5, fy - 10 + crouch), (fx + 5, fy - 10 + crouch), (fx + 7, fy - 21 + crouch), (fx - 6, fy - 21 + crouch)], 47);
    draw_line(c, fx - 6, fy - 21 + crouch, fx + 6, fy - 21 + crouch, 48);
    // Greathelm
    fill_rect(c, fx - 4, fy - 29 + crouch, 8, 8, 45);
    fill_rect(c, fx - 3, fy - 28 + crouch, 6, 6, 47);
    draw_line(c, fx - 1, fy - 25 + crouch, fx + 2, fy - 25 + crouch, 62);
    // Greatsword planted straight into stone OR poised overhead!
    if slam_down {
        fill_rect(c, fx + 10, fy - 28, 3, 30, 45);
        draw_line(c, fx + 11, fy - 27, fx + 11, fy + 1, 32);
        fill_rect(c, fx + 7, fy - 22, 9, 2, 48);
    } else {
        draw_tapered_ribbon(c, &[(fx as f32 + 5.0, fy as f32 - 20.0, 2.2), (fx as f32 - 8.0, fy as f32 - 42.0, 1.5)], 45);
        draw_tapered_ribbon(c, &[(fx as f32 + 5.0, fy as f32 - 20.0, 1.1), (fx as f32 - 8.0, fy as f32 - 42.0, 0.7)], 32);
    }
}

fn draw_iron_spear(c: &mut IndexedCanvas, x: f32, fy: f32, height: f32, hw: f32, tilt: f32, flash: bool) {
    if height < 3.0 { return; }
    let tx = x + tilt;
    let ty = fy - height;
    let poly_out = [
        ((x - hw - 1.0).round() as i32, fy.round() as i32 + 1),
        ((x + hw + 1.0).round() as i32, fy.round() as i32 + 1),
        ((tx + hw * 0.5 + 1.0).round() as i32, (ty + 10.0).round() as i32),
        (tx.round() as i32, (ty - 1.0).round() as i32),
        ((tx - hw * 0.5 - 1.0).round() as i32, (ty + 10.0).round() as i32),
    ];
    fill_polygon(c, &poly_out, 45);
    // Shaded left iron facet + dark right facet + crimson rune edge!
    let mid_pts_l = [
        ((x - hw).round() as i32, fy.round() as i32),
        (x.round() as i32, fy.round() as i32),
        (tx.round() as i32, ty.round() as i32),
        ((tx - hw * 0.5).round() as i32, (ty + 10.0).round() as i32),
    ];
    fill_polygon(c, &mid_pts_l, if flash { 63 } else { 30 });
    let mid_pts_r = [
        (x.round() as i32, fy.round() as i32),
        ((x + hw).round() as i32, fy.round() as i32),
        ((tx + hw * 0.5).round() as i32, (ty + 10.0).round() as i32),
        (tx.round() as i32, ty.round() as i32),
    ];
    fill_polygon(c, &mid_pts_r, if flash { 23 } else { 26 });
    draw_line(c, x.round() as i32, fy.round() as i32, tx.round() as i32, ty.round() as i32, if flash { 63 } else { 20 });
    draw_line(c, (x - hw).round() as i32, fy.round() as i32, (tx - hw * 0.5).round() as i32, (ty + 10.0).round() as i32, 18);
    // Forged gothic halberd barbs near tip
    if height > 22.0 {
        let bx = lerp(x, tx, 0.68);
        let by = lerp(fy, ty, 0.68);
        draw_line(c, bx.round() as i32, by.round() as i32, (bx - hw * 1.45).round() as i32, (by + 6.0).round() as i32, 45);
        draw_line(c, bx.round() as i32, by.round() as i32, (bx + hw * 1.35).round() as i32, (by + 5.0).round() as i32, 45);
        draw_line(c, (bx - 0.5).round() as i32, (by - 1.0).round() as i32, (bx - hw * 1.35).round() as i32, (by + 5.0).round() as i32, if flash { 63 } else { 31 });
        draw_line(c, (bx + 0.5).round() as i32, (by - 1.0).round() as i32, (bx + hw * 1.25).round() as i32, (by + 4.0).round() as i32, if flash { 63 } else { 27 });
    }
}

fn render_m2_frame(bg: &IndexedCanvas, _pal: &Palette, sp_pal: &Palette, lut: &[u8], dim: &[u8; 64], i: usize) -> Result<(IndexedCanvas, IndexedCanvas), String> {
    let mut c = bg.clone();
    let mut glow = IndexedCanvas::new(W, H, sp_pal.clone(), 0)?;
    let mut vfx = IndexedCanvas::new(W, H, sp_pal.clone(), 0)?;
    let mut actor = IndexedCanvas::new(W, H, sp_pal.clone(), 0)?;
    let fy = M2_FLOOR_Y + 8;
    let tick = i as f32 / 18.0;

    let slam_down = (3..=14).contains(&i);
    let dim_s = match i {
        0..=1 => 0.0, 2 => 0.22, 3 => 0.45, 4..=8 => 0.72, 9..=11 => 0.56, 12 => 0.34, 13 => 0.16, _ => 0.0,
    };
    apply_bg_vignette(&mut c, dim, dim_s, 114.0, fy as f32 - 20.0, 68.0, 48.0);
    let l_int = match i { 3..=7 => 0.30, 8..=11 => 0.22, _ => 0.10 };
    let light = PointLightSpec {
        x: 108.0, y: fy as f32 - 12.0, radius: 48.0, color: "#e04848".into(), intensity: l_int,
        falloff: 1.8, blend: LightBlendMode::Screen, matrix: OrderedMatrix::Bayer8x8,
        orbit_radius: 0.0, orbit_phase_offset: 0.0, orbit_cycles: 1.0,
        pulse_amp: 0.0, pulse_cycles: 1.0,
        cast_shadows: false, occluder_indices: vec![], soft_radius: 0.0, occluder_front_lit: 0.0,
        exclude_indices: vec![11, 12, 35],
        palette_subset: vec![2, 3, 4, 5, 36, 37, 38, 39, 40],
    };
    apply_point_light(&mut c, &light, None, tick)?;

    draw_kneeling_knight(&mut actor, 36, fy, slam_down, tick * 2.0);

    // Sword-plant shockwave (F03..F05)
    if (3..=5).contains(&i) {
        let st = (i - 3) as f32 / 2.0;
        let rx = lerp(10.0, 38.0, st);
        draw_ellipse_ring(&mut vfx, 47.0, fy as f32 + 1.0, rx, rx * 0.25, 2.0 - st, 0, 0.0, if i == 3 { 63 } else { 20 });
        if i == 3 { draw_star_sigil(&mut vfx, 47.0, fy as f32 - 1.0, 12.0, 2.5, 4, 0.0, 0.7, 21, 63); }
    }

    // 5 Staggered Domino Forged-Iron Spears erupting left-to-right!
    let specs: [(f32, f32, f32, f32, usize); 5] = [
        (72.0, 34.0, 4.5, -5.0, 4),
        (96.0, 48.0, 5.5, 4.0, 5),
        (120.0, 64.0, 6.8, -2.0, 6),
        (144.0, 50.0, 5.6, 5.0, 7),
        (166.0, 36.0, 4.6, -4.0, 8),
    ];
    for (idx, &(sx, max_h, hw, tilt, start_f)) in specs.iter().enumerate() {
        // Red abyss crack telegraph 1 frame BEFORE spear erupts!
        if i + 1 == start_f {
            fill_ellipse_disk(&mut glow, sx, fy as f32 + 1.0, hw * 2.4, hw * 0.65, 16);
            draw_ellipse_ring(&mut vfx, sx, fy as f32 + 1.0, hw * 2.2, hw * 0.55, 1.4, 0, 0.0, 62);
        }
        if i >= start_f && i <= 15 {
            let age = (i - start_f) as f32;
            let grow = ease_out(age / 1.5);
            let shatter = if i >= 13 { 1.0 - (i - 12) as f32 / 3.2 } else { 1.0 };
            let h = max_h * grow * shatter;
            // Crimson aura seam behind spear
            draw_soft_halo(&mut glow, sx, fy as f32 - h * 0.45, 2.0, hw * 2.8, 1.8, 16, 14);
            fill_ellipse_disk(&mut c, sx, fy as f32 + 1.0, hw * 1.9 * shatter, hw * 0.42 * shatter, 35);
            draw_iron_spear(&mut vfx, sx, fy as f32 + 1.0, h, hw * shatter, tilt, i == start_f);
            // Burst dust plume & rising ash shards on launch frames!
            if age <= 2.5 {
                let d_imp = 1.0 - age / 3.0;
                draw_dust_puff(&mut vfx, sx - hw * 1.7, fy as f32 - 1.0, 4.5 * d_imp + 1.5, 0.6, 53, 54, 55, 56, 57);
                draw_dust_puff(&mut vfx, sx + hw * 1.7, fy as f32 - 1.0, 4.5 * d_imp + 1.5, 0.6, 53, 54, 55, 56, 57);
                draw_line(&mut vfx, (sx + tilt) as i32, (fy as f32 - h) as i32,
                    (sx + tilt + if idx % 2 == 0 { 6.0 } else { -6.0 }) as i32, (fy as f32 - h - 8.0) as i32, 22);
            }
            // Shatter ash embers falling downward on F13..F15
            if i >= 13 {
                for k in 0..3 {
                    let ex = sx + (hash2(idx as i32, k, 505) - 0.5) * 14.0;
                    let ey = fy as f32 - 12.0 - k as f32 * 10.0 + (i - 12) as f32 * 6.0;
                    if ey < fy as f32 && ey > 8.0 {
                        vfx.set_pixel(ex.round() as i32, ey.round() as i32, 21);
                        vfx.set_pixel(ex.round() as i32 + 1, ey.round() as i32, 18);
                    }
                }
            }
        }
    }

    let mut sp = glow.clone();
    composite_opaque(&mut sp, &vfx, 0);
    let (sdx, sdy) = match i { 3 | 6 => (0, -2), 7 => (1, 1), _ => (0, 0) };
    composite_lut(&mut c, &glow, lut, 0);
    composite_shifted(&mut c, &actor, sdx, sdy, 0);
    composite_shifted(&mut c, &vfx, sdx, sdy, 0);
    apply_emissive_bloom(&mut c, &[24], 2, 0.16, Some("#e3564b"), OrderedMatrix::Bayer8x8)?;
    Ok((c, sp))
}

// ===========================================================================
// Scenario 3 (Pastel Sacred Light): Ascending 6-Winged Seraph & Feather Rain
// ===========================================================================

const M3_FLOOR_Y: i32 = 88;

const M3_SERAPH_HEX: [&str; 64] = [
    "#171a30",
    "#1c1f38", "#232745", "#2b3054", "#353b66", "#414878",
    "#4f578c", "#5f68a1", "#727bb5", "#8891c7", "#a0a9d9",
    "#e6cde0", "#fff5fa",
    "#422a40", "#6b405c", "#995c78", "#c47c8c", "#e09ea1", "#f2bca9",
    "#fad4b8", "#ffe6cf", "#fff1de", "#fff8ed", "#fffcf5", "#ffffff",
    "#2f426e", "#445f96", "#5f80bd", "#7fa3d9", "#a3c4ed",
    "#c2dcfa", "#d9ecfc", "#e8f4fe", "#f5faff", "#fafcff",
    "#16172b", "#20213b", "#2b2d4d", "#383a61", "#474a75",
    "#595d8c", "#6e72a3", "#868aba", "#a0a4cc", "#bdbfde",
    "#1c1930", "#332e4f", "#524c75", "#7a73a1", "#f5dac8",
    "#9c587a", "#ffa6c6", "#fff2f7",
    "#2b2640", "#423c5c", "#5e577a", "#80789c", "#c79db0",
    "#3a3a61", "#575885", "#8282b0",
    "#8f4769", "#ffc2a3", "#ffffff",
];

const M3_BLOSSOM_HEX: [&str; 64] = [
    "#19162e",
    "#1f1c36", "#272342", "#312c52", "#3d3663", "#4b4275",
    "#5c518a", "#6e619e", "#8274b3", "#998ac7", "#b0a2d9",
    "#f2d4e3", "#fff7fb",
    "#3d2142", "#663668", "#944f88", "#bf6fa5", "#db93bb", "#f0b4d1",
    "#f7cee2", "#fce0ee", "#ffedf5", "#fff5fa", "#fffafd", "#ffffff",
    "#244a4d", "#377070", "#529691", "#73bab2", "#96d6cd",
    "#b8e8e0", "#d4f5ee", "#e6faf5", "#f2fcf9", "#fafefe",
    "#171429", "#221e38", "#2f2a4a", "#3d375e", "#4d4673",
    "#61598a", "#786fa1", "#9187b8", "#aba2cc", "#c9c2de",
    "#1f1730", "#382b4d", "#574673", "#7f6c9c", "#f5d8ca",
    "#a14a7a", "#ffa6cb", "#fff2f7",
    "#2e233b", "#453654", "#614e73", "#856e96", "#cc95b0",
    "#3d3359", "#5c4e80", "#8779ab",
    "#994270", "#ff9ec4", "#ffffff",
];

const M3_MINT_HEX: [&str; 64] = [
    "#142129",
    "#182833", "#1e3240", "#263f4f", "#304e61", "#3b5f73",
    "#497287", "#59869c", "#6b9cb3", "#81b2c7", "#9bc9db",
    "#d4f0ec", "#f5fffd",
    "#1f3b45", "#2f5c66", "#458287", "#61a8a3", "#82c9bc", "#a6e0cf",
    "#c4f0df", "#dcf7eb", "#ecfcf5", "#f5fef9", "#fafefd", "#ffffff",
    "#4a382c", "#735840", "#9e7b57", "#c4a072", "#e0c290",
    "#f2daab", "#fae8c4", "#fff2d9", "#fff9ed", "#fffcf7",
    "#121d24", "#1b2b36", "#253a47", "#314b5c", "#3f5f73",
    "#50758c", "#658ca3", "#7da4ba", "#99bece", "#b8d6e0",
    "#15242b", "#263d47", "#3d5d6b", "#5d8494", "#f5dccb",
    "#427a75", "#94e3d4", "#e8fff9",
    "#203036", "#324952", "#486570", "#638591", "#9ec9bf",
    "#294552", "#42697a", "#6593a6",
    "#3a7570", "#ffe0a3", "#ffffff",
];

fn build_m3_bg(pal: &Palette) -> Result<IndexedCanvas, String> {
    let mut c = IndexedCanvas::new(W, H, pal.clone(), 1)?;
    for y in 0..M3_FLOOR_Y {
        let t = y as f32 / M3_FLOOR_Y as f32;
        draw_line(&mut c, 0, y, W as i32 - 1, y, (1.0 + t * 5.2).clamp(1.0, 6.0) as u8);
    }
    // High sanctuary marble arch columns framing center sky
    for &px in &[24, 168] {
        fill_rect(&mut c, px - 7, 0, 14, M3_FLOOR_Y, 3);
        draw_line(&mut c, px - 7, 0, px - 7, M3_FLOOR_Y - 1, 6);
        draw_line(&mut c, px + 6, 0, px + 6, M3_FLOOR_Y - 1, 4);
        fill_rect(&mut c, px - 9, 18, 18, 4, 6);
    }
    // Crisp twinkling celestial stars high in sky (protected 11-12)
    for &(sx, sy, big) in &[(48, 20, true), (144, 24, true), (66, 12, false), (128, 14, false), (40, 42, false), (154, 40, false)] {
        draw_pixel_sparkle(&mut c, sx, sy, big, 11, 12);
    }
    // Marble terrace floor
    for y in M3_FLOOR_Y..H as i32 {
        let t = (y - M3_FLOOR_Y) as f32 / (H as i32 - M3_FLOOR_Y) as f32;
        draw_line(&mut c, 0, y, W as i32 - 1, y, if t < 0.16 { 40 } else if t < 0.55 { 38 } else { 37 });
    }
    draw_line(&mut c, 0, M3_FLOOR_Y, W as i32 - 1, M3_FLOOR_Y, 41);
    for k in -4..=4 {
        draw_line(&mut c, 96 + k * 14, M3_FLOOR_Y + 1, 96 + k * 30, H as i32 - 1, 35);
    }
    Ok(c)
}

fn draw_seraph_wing(
    c: &mut IndexedCanvas, ox: f32, oy: f32, side: f32, spread: f32, flap: f32, layer: i32,
) {
    let base_ang = if layer == 0 { -0.76 } else if layer == 1 { -0.22 } else { 0.30 };
    let count = if layer == 0 { 5 } else if layer == 1 { 4 } else { 3 };
    let scale = if layer == 0 { 1.0 } else if layer == 1 { 0.78 } else { 0.58 };
    for k in 0..count {
        let kt = k as f32 / (count - 1).max(1) as f32;
        let len = (31.0 - kt * 8.0) * scale * spread.max(0.2);
        let fan = base_ang + kt * 0.44 + flap * (0.28 + kt * 0.15);
        let ang = if side > 0.0 { fan } else { PI - fan };
        let curve = side * (3.2 + kt * 1.6) * spread;
        draw_feather(c, ox + side * 3.0, oy + layer as f32 * 3.0, ang, len, 3.2 * scale + 0.8, curve, 14, 16, 19, 24);
    }
}

fn render_m3_frame(bg: &IndexedCanvas, _pal: &Palette, sp_pal: &Palette, lut: &[u8], i: usize) -> Result<(IndexedCanvas, IndexedCanvas), String> {
    let mut c = bg.clone();
    let mut glow = IndexedCanvas::new(W, H, sp_pal.clone(), 0)?;
    let mut vfx = IndexedCanvas::new(W, H, sp_pal.clone(), 0)?;
    let mut actor = IndexedCanvas::new(W, H, sp_pal.clone(), 0)?;
    let cx = 96.0;
    let fy = M3_FLOOR_Y + 6;
    let tick = i as f32 / 18.0;

    // Graceful prayer -> rise skyward -> unfurl 2 -> 4 -> 6 articulated wings -> beat pulse -> feather rain -> settle
    let rise = match i {
        0 => 0.0, 1 => 0.08, 2 => 0.24, 3 => 0.48, 4 => 0.74, 5..=10 => 1.0,
        11 => 0.90, 12 => 0.72, 13 => 0.52, 14 => 0.34, 15 => 0.18, 16 => 0.06, _ => 0.0,
    };
    let spread = ease_in_out(match i {
        0 => 0.20, 1 => 0.30, 2 => 0.46, 3 => 0.66, 4 => 0.86, 5..=9 => 1.0,
        10 => 0.92, 11 => 0.78, 12 => 0.62, 13 => 0.46, 14 => 0.32, 15 => 0.24, _ => 0.20,
    });
    let flap = match i { 5 => -0.18, 6 => 0.32, 7 => 0.52, 8 => 0.14, 9 => -0.22, 10 => 0.18, _ => 0.0 };
    let sy = fy as f32 - rise * 28.0;

    // Ambient warm seraph floor glow before actors
    let light = PointLightSpec {
        x: cx, y: sy - 10.0, radius: 54.0, color: "#ffd9c4".into(),
        intensity: 0.14 + rise * 0.18, falloff: 1.7, blend: LightBlendMode::Screen,
        matrix: OrderedMatrix::Bayer8x8, orbit_radius: 0.0, orbit_phase_offset: 0.0, orbit_cycles: 1.0,
        pulse_amp: 0.0, pulse_cycles: 1.0, cast_shadows: false, occluder_indices: vec![], soft_radius: 0.0,
        occluder_front_lit: 0.0, exclude_indices: vec![11, 12, 35],
        palette_subset: vec![2, 3, 4, 5, 6, 36, 37, 38, 39, 40, 41],
    };
    apply_point_light(&mut c, &light, None, tick)?;

    // Ascending pastel halo rings & soft sky light pillar!
    let halo_r = 12.0 + spread * 14.0;
    draw_soft_halo(&mut glow, cx, sy - 22.0, 0.0, halo_r * 1.42, 1.0, 16, 14);
    draw_ellipse_ring(&mut vfx, cx, sy - 22.0, halo_r, halo_r, 1.6, if i < 4 || i > 13 { 16 } else { 0 }, tick * TAU, 31);
    if rise > 0.35 {
        draw_ellipse_ring(&mut vfx, cx, sy - 22.0, halo_r * 0.72, halo_r * 0.72, 1.1, 12, -tick * TAU * 1.5, 63);
        draw_ellipse_ring(&mut vfx, cx, fy as f32 + 1.0, 14.0 + rise * 22.0, 4.0 + rise * 6.0, 1.4, 12, tick * TAU, 22);
    }

    // Articulated 6 wings (2 -> 4 -> 6 unfurl based on spread!)
    if spread > 0.62 {
        draw_seraph_wing(&mut vfx, cx, sy - 16.0, -1.0, spread * 0.9, flap * 0.75, 2);
        draw_seraph_wing(&mut vfx, cx, sy - 16.0, 1.0, spread * 0.9, flap * 0.75, 2);
    }
    if spread > 0.36 {
        draw_seraph_wing(&mut vfx, cx, sy - 18.0, -1.0, spread * 0.96, flap * 0.9, 1);
        draw_seraph_wing(&mut vfx, cx, sy - 18.0, 1.0, spread * 0.96, flap * 0.9, 1);
    }
    draw_seraph_wing(&mut vfx, cx, sy - 20.0, -1.0, spread, flap, 0);
    draw_seraph_wing(&mut vfx, cx, sy - 20.0, 1.0, spread, flap, 0);

    // Graceful Seraph silhouette in flowing sanctuary gown
    fill_ellipse_disk(&mut c, cx, fy as f32 + 2.0, 10.0 - rise * 3.0, 2.2, 35);
    let sw = ((tick * TAU).sin() * 2.0).round() as i32;
    let hx = cx.round() as i32;
    let hy = sy.round() as i32;
    fill_polygon(&mut actor, &[
        (hx - 4, hy - 20), (hx + 4, hy - 20),
        (hx + 7 + sw, hy + 2), (hx + 1 + sw, hy + 4),
        (hx - 6 + sw, hy + 2),
    ], 45);
    fill_polygon(&mut actor, &[
        (hx - 3, hy - 19), (hx + 3, hy - 19),
        (hx + 6 + sw, hy + 1), (hx + 1 + sw, hy + 3),
        (hx - 5 + sw, hy + 1),
    ], 47);
    fill_polygon(&mut actor, &[(hx - 3, hy - 19), (hx + 3, hy - 19), (hx + 1, hy - 2), (hx - 2, hy - 2)], 52);
    draw_line(&mut actor, hx - 4, hy - 13, hx + 4, hy - 13, 51);
    // Praying / open arms
    if rise > 0.45 {
        draw_line(&mut actor, hx - 4, hy - 18, hx - 10, hy - 13, 49);
        draw_line(&mut actor, hx + 4, hy - 18, hx + 10, hy - 13, 49);
    } else {
        draw_line(&mut actor, hx - 3, hy - 17, hx + 1, hy - 15, 49);
    }
    fill_circle(&mut actor, hx, hy - 24, 3, 45);
    fill_circle(&mut actor, hx, hy - 24, 2, 49);
    // Soft pearl hair
    draw_line(&mut actor, hx - 3, hy - 26, hx - 5, hy - 20, 23);
    draw_line(&mut actor, hx + 3, hy - 26, hx + 5, hy - 20, 23);

    // Drifting Pastel Sacred Feather Rain (spawned on wingbeat F06..F16!)
    if i >= 5 && i <= 16 {
        let dt = (i - 5) as f32;
        for k in 0..14 {
            let seed = k as u32 + 909;
            let delay = (k as f32 * 0.4) % 3.5;
            if dt < delay { continue; }
            let ft = (dt - delay) / 8.0;
            if ft > 1.0 { continue; }
            let side = if k % 2 == 0 { -1.0 } else { 1.0 };
            let px = cx + side * (12.0 + hash2(k, 1, seed) * 58.0) + (ft * TAU * 1.4 + k as f32).sin() * 5.0;
            let py = sy - 24.0 + ft * 56.0 + (hash2(k, 2, seed) - 0.5) * 18.0;
            if py < H as f32 - 6.0 && py > 4.0 {
                let fa = side * 0.5 + (ft * TAU + k as f32).cos() * 0.45;
                draw_feather(&mut vfx, px, py, fa, 5.2, 1.5, 1.2, 0, if k % 3 == 0 { 29 } else { 19 }, 22, 63);
            }
        }
    }

    let mut sp = glow.clone();
    composite_opaque(&mut sp, &vfx, 0);
    composite_lut(&mut c, &glow, lut, 0);
    composite_opaque(&mut c, &vfx, 0);
    composite_opaque(&mut c, &actor, 0);
    apply_emissive_bloom(&mut c, &[24], 2, 0.18, Some("#ffe4c9"), OrderedMatrix::Bayer8x8)?;
    Ok((c, sp))
}

// ===========================================================================
// Scenario 4 (Pastel Sacred Light): Prism Comet Starfall & Mirror Lotus Bloom
// ===========================================================================

const M4_WATER_Y: i32 = 82;
const M4_HIT_X: f32 = 116.0;

const M4_PEARL_HEX: [&str; 64] = [
    "#15182e",
    "#191d36", "#202542", "#282e52", "#323963", "#3e4675",
    "#4c558a", "#5c669e", "#6f79b3", "#848ec7", "#9da7d9",
    "#dce6fa", "#f7faff",
    "#222952", "#344278", "#4c62a6", "#6a85cf", "#8ca8eb", "#adc4f7",
    "#c9dbfc", "#deeaff", "#edf4ff", "#f5f9ff", "#fafcff", "#ffffff",
    "#4f363d", "#7a5259", "#a87175", "#cf9491", "#ebaeb0",
    "#f7cbd1", "#fce0e4", "#ffedf0", "#fff5f7", "#fffafc",
    "#14182b", "#1c223b", "#262d4d", "#323b61", "#404b75",
    "#515e8c", "#6674a3", "#7e8cba", "#99a6cc", "#b8c2de",
    "#242038", "#3d344d", "#5e506e", "#877696", "#f2dcc2",
    "#a87e42", "#ffda8c", "#fff7db",
    "#292c47", "#3f4363", "#585d80", "#757b9e", "#d4b4a3",
    "#333e66", "#4f5e8f", "#7687bd",
    "#4a518c", "#ffe3a3", "#ffffff",
];

const M4_SAKURA_HEX: [&str; 64] = [
    "#18162b",
    "#1e1b33", "#262240", "#302b4f", "#3c3561", "#4a4173",
    "#5a5087", "#6c609c", "#8073b0", "#9688c4", "#afa1d6",
    "#f5d8e6", "#fff7fb",
    "#45243b", "#6e3859", "#9c5277", "#c77191", "#e395ab", "#f2b6c2",
    "#fad0d7", "#fce3e6", "#fff0f2", "#fff7f8", "#fffbfc", "#ffffff",
    "#26425c", "#3a6185", "#5482ab", "#73a4cc", "#96c2e3",
    "#b8d9f2", "#d4eaf7", "#e6f4fc", "#f2faff", "#fafdff",
    "#181629", "#242038", "#302b4a", "#3f385e", "#504773",
    "#64598a", "#7b6fa1", "#9487b8", "#afa2cc", "#ccc2de",
    "#291c33", "#45304f", "#664a70", "#8f6c99", "#f7dec8",
    "#b58547", "#ffde94", "#fff8de",
    "#2e243d", "#453857", "#615075", "#826e96", "#dba6b8",
    "#3b3159", "#594c80", "#8275ab",
    "#803d61", "#ffd6a8", "#ffffff",
];

const M4_OPAL_HEX: [&str; 64] = [
    "#131c29",
    "#172233", "#1e2c40", "#26384f", "#304661", "#3b5673",
    "#496887", "#597c9c", "#6c91b3", "#82a7c7", "#9cbfdb",
    "#d4f0f5", "#f5fdff",
    "#1e3d47", "#2e5e69", "#44858c", "#60aba8", "#82ccc0", "#a6e3d3",
    "#c4f2e3", "#dcf7ee", "#ecfcf6", "#f5fefa", "#fafefd", "#ffffff",
    "#4a3833", "#735849", "#9e7b63", "#c4a080", "#e0c29d",
    "#f2daB8", "#fae8cc", "#fff2de", "#fff9ed", "#fffcf7",
    "#111924", "#1a2636", "#243447", "#30445c", "#3e5773",
    "#4f6c8c", "#6483a3", "#7c9cba", "#98b6ce", "#b7d0e0",
    "#15222b", "#263a47", "#3d5869", "#5d7f91", "#f5dccb",
    "#a87e42", "#ffe099", "#fff7db",
    "#20303b", "#324754", "#486373", "#638294", "#a3d1c9",
    "#284254", "#40657d", "#628fa8",
    "#336d73", "#ffd9a8", "#ffffff",
];

fn build_m4_bg(pal: &Palette) -> Result<IndexedCanvas, String> {
    let mut c = IndexedCanvas::new(W, H, pal.clone(), 1)?;
    for y in 0..M4_WATER_Y {
        let t = y as f32 / M4_WATER_Y as f32;
        draw_line(&mut c, 0, y, W as i32 - 1, y, (1.0 + t * 5.2).clamp(1.0, 6.0) as u8);
    }
    // Delicate distant mountains & starry twilight sky (protected 11-12)
    fill_polygon(&mut c, &[(0, M4_WATER_Y), (0, 64), (36, 56), (72, 68), (112, 60), (156, 70), (191, 58), (191, M4_WATER_Y)], 2);
    for &(sx, sy, big) in &[(24, 18, true), (62, 12, false), (98, 22, true), (138, 10, false), (170, 26, true), (150, 36, false), (38, 34, false)] {
        draw_pixel_sparkle(&mut c, sx, sy, big, 11, 12);
    }
    // Mirror pool surface
    for y in M4_WATER_Y..H as i32 {
        let t = (y - M4_WATER_Y) as f32 / (H as i32 - M4_WATER_Y) as f32;
        draw_line(&mut c, 0, y, W as i32 - 1, y, if t < 0.15 { 40 } else if t < 0.55 { 38 } else { 37 });
    }
    draw_line(&mut c, 0, M4_WATER_Y, W as i32 - 1, M4_WATER_Y, 41);
    Ok(c)
}

fn comet_pos(t: f32) -> (f32, f32) {
    let x = lerp(12.0, M4_HIT_X, t);
    let y = lerp(-8.0, M4_WATER_Y as f32 + 10.0, t * t * 0.45 + t * 0.55);
    (x, y)
}

fn render_m4_frame(bg: &IndexedCanvas, _pal: &Palette, sp_pal: &Palette, lut: &[u8], i: usize) -> Result<(IndexedCanvas, IndexedCanvas), String> {
    let mut c = bg.clone();
    let mut glow = IndexedCanvas::new(W, H, sp_pal.clone(), 0)?;
    let mut vfx = IndexedCanvas::new(W, H, sp_pal.clone(), 0)?;
    let wy = M4_WATER_Y as f32 + 10.0;
    let tick = i as f32 / 18.0;

    // 1. Curved Diagonal Prism Comet Arcing Down (F00..F06)
    let comet_t = if i <= 5 { Some(i as f32 / 5.0) } else { None };
    let lx = if let Some(ct) = comet_t { comet_pos(ct).0 } else { M4_HIT_X };
    let ly = if let Some(ct) = comet_t { comet_pos(ct).1 } else { wy - 8.0 };
    let l_int = match i { 5..=8 => 0.34, 9..=12 => 0.26, _ => 0.16 };
    let light = PointLightSpec {
        x: lx, y: ly.max(8.0), radius: 46.0, color: "#ffd9e8".into(), intensity: l_int,
        falloff: 1.7, blend: LightBlendMode::Screen, matrix: OrderedMatrix::Bayer8x8,
        orbit_radius: 0.0, orbit_phase_offset: 0.0, orbit_cycles: 1.0,
        pulse_amp: 0.0, pulse_cycles: 1.0, cast_shadows: false, occluder_indices: vec![], soft_radius: 0.0,
        occluder_front_lit: 0.0, exclude_indices: vec![11, 12],
        palette_subset: vec![2, 3, 4, 5, 6, 36, 37, 38, 39, 40, 41],
    };
    apply_point_light(&mut c, &light, None, tick)?;
    render_wet_floor_reflection_masked(&mut c, M4_WATER_Y + 1, lx, 30.0, tick, &[36, 37, 38, 20], None, None);

    if let Some(ct) = comet_t {
        let mut nodes_a = Vec::new();
        let mut nodes_b = Vec::new();
        for s in 0..=10 {
            let st = (ct - s as f32 * 0.065).max(0.0);
            let p = comet_pos(st);
            let w = (1.0 - s as f32 / 10.0).max(0.0);
            nodes_a.push((p.0, p.1, 3.6 * w));
            nodes_b.push((p.0 + 1.5, p.1 - 2.0, 2.0 * w));
        }
        let head = comet_pos(ct);
        draw_soft_halo(&mut glow, head.0, head.1, 4.0, 18.0, 1.0, 17, 14);
        draw_tapered_ribbon(&mut vfx, &nodes_a, 19);
        draw_tapered_ribbon(&mut vfx, &nodes_b, 30);
        draw_tapered_ribbon(&mut vfx, &nodes_a[..nodes_a.len().min(6)], 63);
        draw_star_sigil(&mut vfx, head.0, head.1, 10.0, 2.2, 4, ct * PI, 1.0, 21, 63);
    }

    // 2. Water Surface Ripple Waves + 3-Tier Blooming Mirror Lotus (F05..F16)
    if (5..=16).contains(&i) {
        let dt = (i - 5) as f32;
        let rt = dt / 11.0;
        let r1 = lerp(12.0, 64.0, ease_out(rt));
        draw_soft_halo(&mut glow, M4_HIT_X, wy, 0.0, 36.0 * (1.0 - rt * 0.45), 0.30, 16, 14);
        draw_ellipse_ring(&mut vfx, M4_HIT_X, wy, r1, r1 * 0.25, (2.2 * (1.0 - rt)).max(0.8), if i >= 13 { 12 } else { 0 }, rt * 2.0, 21);
        if dt >= 1.5 {
            let r2 = lerp(6.0, 42.0, ease_out((rt - 0.14).max(0.0)));
            draw_ellipse_ring(&mut vfx, M4_HIT_X, wy, r2, r2 * 0.25, (1.6 * (1.0 - rt)).max(0.8), 0, 0.0, 31);
        }

        // Staggered 3-tier Sacred Lotus blooming open above water pool!
        let bloom = if i <= 10 { ease_out((i - 5) as f32 / 4.0) } else { clamp01(1.0 - (i - 10) as f32 / 6.2) };
        if bloom > 0.08 {
            let len = 8.0 + bloom * 18.0;
            let wid = 2.6 + bloom * 4.4;
            // Outer sky-pearl petals (Tier 1: 7 wide fanned petals)
            for k in 0..7 {
                let kt = k as f32 - 3.0;
                let ang = -PI * 0.5 + kt * (0.24 + bloom * 0.28);
                draw_petal(&mut vfx, M4_HIT_X, wy, ang, len * (1.0 - kt.abs() * 0.06), wid, 16, 18, 21, 24);
            }
            // Mid sakura-rose petals (Tier 2)
            for k in 0..4 {
                let kt = k as f32 - 1.5;
                let ang = -PI * 0.5 + kt * (0.22 + bloom * 0.28);
                draw_petal(&mut vfx, M4_HIT_X, wy - 1.0, ang, len * 0.82, wid * 0.88, 27, 29, 31, 63);
            }
            // Golden luminous pollen core!
            draw_star_sigil(&mut vfx, M4_HIT_X, wy - 4.0 - bloom * 4.0, 5.5 * bloom + 1.5, 1.8 * bloom, 8, dt * 0.15, 0.72, 51, 63);
        }

        // Floating golden pollen motes & soft detached petals drifting upward
        if i >= 6 && i <= 15 {
            for k in 0..8 {
                let seed = k as u32 + 1207;
                let mt = clamp01((dt - 0.5 - (k as f32 * 0.3)) / 8.0);
                if mt <= 0.0 || mt >= 1.0 { continue; }
                let px = M4_HIT_X + (hash2(k, 1, seed) - 0.5) * 68.0 + (mt * TAU + k as f32).sin() * 4.0;
                let py = wy - 4.0 - mt * 46.0 - hash2(k, 2, seed) * 10.0;
                if py > 8.0 {
                    draw_star_sigil(&mut vfx, px, py, 2.5 * (1.0 - mt * 0.6), 0.7, 4, 0.0, 1.0, 51, 63);
                }
            }
        }
    }

    let mut sp = glow.clone();
    composite_opaque(&mut sp, &vfx, 0);
    composite_lut(&mut c, &glow, lut, 0);
    composite_opaque(&mut c, &vfx, 0);
    apply_emissive_bloom(&mut c, &[24], 2, 0.18, Some("#d9ecff"), OrderedMatrix::Bayer8x8)?;
    Ok((c, sp))
}

// ===========================================================================
// Standalone Offline Interactive HTML Viewer
// ===========================================================================

fn write_html_viewer(manifest_json: &str) -> Result<(), String> {
    let html = format!(
        r##"<!doctype html>
<html lang="ko">
<head>
<meta charset="utf-8"/>
<title>dotforge · KR ARPG VFX Moods (Dark Fantasy × Pastel Sacred Light)</title>
<style>
  :root {{ --bg:#090914; --panel:#131426; --line:#2b2e4d; --fg:#ebeeff; --mut:#9aa3c7; --acc:#ffb8c8; --ok:#3ce0a8; }}
  * {{ box-sizing:border-box; }}
  body {{ margin:0; padding:18px; background:radial-gradient(circle at top,#1c1a36,#07070f 70%); color:var(--fg); font:14px/1.45 "Pretendard","Malgun Gothic",system-ui,sans-serif; }}
  h1 {{ margin:0 0 6px; font-size:20px; }}
  .sub {{ color:var(--mut); margin-bottom:14px; font-size:13px; }}
  .tabs {{ display:flex; flex-wrap:wrap; gap:8px; margin-bottom:12px; }}
  .tabs button {{ background:var(--panel); color:var(--fg); border:1px solid var(--line); border-radius:8px; padding:7px 14px; cursor:pointer; font-weight:700; }}
  .tabs button.active {{ background:#2d264d; border-color:var(--acc); color:var(--acc); }}
  .card {{ background:var(--panel); border:1px solid var(--line); border-radius:12px; padding:14px; max-width:1240px; }}
  .head {{ display:flex; justify-content:space-between; align-items:center; gap:10px; flex-wrap:wrap; margin-bottom:10px; }}
  .badge {{ font:700 12px/1 monospace; padding:5px 8px; border-radius:6px; background:#0d2922; color:var(--ok); border:1px solid #1f5c4a; }}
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
<h1>dotforge · 신규 모션 VFX 4종 (다크 판타지 2종 × 파스텔 성광 2종)</h1>
<div class="sub">1× 정수 격자 · 최대 64색 · 무 알파 블렌딩 · 동일 인덱스 3팔레트 스왑 · Space: 재생 / ←→: 프레임</div>
<div class="tabs" id="tabs"></div>
<div class="card">
  <div class="head">
    <div><strong id="title"></strong> <span id="pass" class="badge"></span></div>
    <div id="opts" style="display:flex;gap:8px;flex-wrap:wrap;align-items:center;"></div>
  </div>
  <div class="stage-wrap" id="stageWrap"></div>
  <div class="ctrls">
    <button id="play">일시정지</button><button id="prev">←</button><button id="next">→</button>
    <select id="zoom"><option value="2">2×</option><option value="3" selected>3×</option><option value="4">4×</option></select>
    <select id="rate"><option value="1">1×</option><option value="0.5">½×</option><option value="0.25">¼×</option></select>
    <input id="seek" type="range" min="0" max="1" value="0"/>
  </div>
  <div class="meta"><span id="clock"></span><span id="metrics"></span></div>
  <div id="desc" style="margin-top:8px;font-size:12.5px;color:#cbd5f5;"></div>
  <div class="pals" id="pals"></div>
  <div class="strip" id="strip"></div>
</div>
<script>
const DATA = {manifest_json};
const B64 = "0123456789ABCDEFGHIJKLMNOPQRSTUVWXYZabcdefghijklmnopqrstuvwxyz-_";
const BMAP = Object.fromEntries([...B64].map((c,i)=>[c,i]));
const $ = id => document.getElementById(id);
function decodeRle64(s, len) {{
  const out = new Uint8Array(len); let p = 0;
  for (const tok of s.split(',')) {{ const v = BMAP[tok[0]]; const r = tok.length > 1 ? parseInt(tok.slice(1), 10) : 1; out.fill(v, p, p + r); p += r; }}
  return out;
}}
function hexToRgb(h) {{ if (!h || h === 'transparent') return [0,0,0]; return [parseInt(h.slice(1,3),16), parseInt(h.slice(3,5),16), parseInt(h.slice(5,7),16)]; }}
for (const st of DATA.stages) {{
  const len = st.w * st.h; st._starts = [0];
  for (const f of st.frames) {{ f._px = decodeRle64(f.scene, len); st._starts.push(st._starts[st._starts.length - 1] + f.hold); }}
  st._total = st._starts[st._starts.length - 1];
}}
let stageIdx = 0, palIdx = 0, compareSwaps = false, playing = true, time = 0, curFrame = 0, lastTs = 0;
const curStage = () => DATA.stages[stageIdx];
function drawIndexed(cv, st, palHex, fi) {{
  const ctx = cv.getContext('2d'); const img = ctx.createImageData(st.w, st.h); const d = img.data;
  const px = st.frames[fi]._px; const rgb = palHex.map(hexToRgb);
  for (let i = 0; i < px.length; i++) {{ const c = rgb[px[i]]; const o = i * 4; d[o]=c[0]; d[o+1]=c[1]; d[o+2]=c[2]; d[o+3]=255; }}
  ctx.putImageData(img, 0, 0);
}}
function buildCanvases() {{
  const st = curStage(); const wrap = $('stageWrap'); wrap.innerHTML = '';
  const z = +$('zoom').value; const list = compareSwaps ? st.palettes : [st.palettes[palIdx]];
  for (let i = 0; i < list.length; i++) {{
    const box = document.createElement('div'); box.style.textAlign = 'center';
    const cv = document.createElement('canvas'); cv.className = 'px'; cv.width = st.w; cv.height = st.h;
    const sc = compareSwaps ? Math.min(z, 2) : z; cv.style.width = (st.w * sc) + 'px'; cv.style.height = (st.h * sc) + 'px';
    cv.dataset.pal = compareSwaps ? i : palIdx; box.appendChild(cv);
    if (list.length > 1) {{ const cap = document.createElement('div'); cap.style.cssText='font:700 12px monospace;color:#ffb8c8;margin-top:6px'; cap.textContent=list[i].name; box.appendChild(cap); }}
    wrap.appendChild(box);
  }}
}}
function rebuildPaletteBar() {{
  const pal = curStage().palettes[palIdx];
  $('pals').innerHTML = pal.colors.map((h, i) => `<div class="sw" title="idx ${{i}}: ${{h}}" style="background:${{h}}"><span>${{i}}</span></div>`).join('');
}}
function rebuildStrip() {{
  const st = curStage(); const pal = st.palettes[palIdx]; const strip = $('strip'); strip.innerHTML = '';
  st.frames.forEach((f, i) => {{
    const el = document.createElement('div'); el.className = 'th' + (i === curFrame ? ' cur' : '');
    const cv = document.createElement('canvas'); cv.className = 'px'; cv.width = st.w; cv.height = st.h;
    const sc = Math.min(1, 88 / st.w); cv.style.width = Math.round(st.w * sc) + 'px'; cv.style.height = Math.round(st.h * sc) + 'px';
    drawIndexed(cv, st, pal.colors, i);
    const em = document.createElement('em'); em.textContent = 'F' + String(i+1).padStart(2,'0') + '·' + f.hold + 't';
    el.appendChild(cv); el.appendChild(em);
    el.onclick = () => {{ time = st._starts[i]; playing = false; $('play').textContent = '재생'; render(); }};
    strip.appendChild(el);
  }});
}}
function rebuildStage() {{
  const st = curStage(); palIdx = 0; compareSwaps = false;
  $('tabs').innerHTML = DATA.stages.map((s, i) => `<button class="${{i===stageIdx?'active':''}}" data-i="${{i}}">${{s.short}}</button>`).join('');
  $('tabs').querySelectorAll('button').forEach(b => b.onclick = () => {{ stageIdx = +b.dataset.i; time = 0; rebuildStage(); render(); }});
  const opts = $('opts'); opts.innerHTML = '';
  const sel = document.createElement('select');
  st.palettes.forEach((p, i) => {{ const o = document.createElement('option'); o.value = i; o.textContent = p.name; sel.appendChild(o); }});
  sel.onchange = () => {{ palIdx = +sel.value; rebuildPaletteBar(); rebuildStrip(); render(); }};
  opts.appendChild(sel);
  const l = document.createElement('label'); l.className = 'chk';
  const cb = document.createElement('input'); cb.type = 'checkbox';
  cb.onchange = () => {{ compareSwaps = cb.checked; buildCanvases(); render(); }};
  l.appendChild(cb); l.append('3팔레트 비교'); opts.appendChild(l);
  $('title').textContent = `${{st.label}} (${{st.w}}×${{st.h}} · ${{st.frames.length}}f)`;
  $('pass').textContent = `${{st.unique_colors}}색 / 64 · GIF PASS`;
  $('desc').textContent = st.notes;
  $('seek').max = st._total - 1;
  buildCanvases(); rebuildPaletteBar(); rebuildStrip();
}}
function render() {{
  const st = curStage(); const tInt = Math.floor(time) % st._total; let fi = 0;
  for (let i = 0; i < st.frames.length; i++) if (tInt >= st._starts[i] && tInt < st._starts[i+1]) {{ fi = i; break; }}
  curFrame = fi; const f = st.frames[fi];
  $('stageWrap').querySelectorAll('canvas').forEach(cv => drawIndexed(cv, st, st.palettes[+cv.dataset.pal].colors, fi));
  $('clock').textContent = `F${{String(fi+1).padStart(2,'0')}} (${{f.phase}}) · ${{tInt}}/${{st._total}}T`;
  $('metrics').textContent = `유지 ${{f.hold}}틱 · Δmax ${{st.delta_max}}% · seam ${{st.seam}}×`;
  $('seek').value = tInt;
  $('strip').querySelectorAll('.th').forEach((el, i) => el.classList.toggle('cur', i === fi));
}}
$('play').onclick = () => {{ playing = !playing; $('play').textContent = playing ? '일시정지' : '재생'; }};
$('prev').onclick = () => {{ const st = curStage(); playing = false; $('play').textContent = '재생'; time = st._starts[(curFrame+st.frames.length-1)%st.frames.length]; render(); }};
$('next').onclick = () => {{ const st = curStage(); playing = false; $('play').textContent = '재생'; time = st._starts[(curFrame+1)%st.frames.length]; render(); }};
$('zoom').onchange = () => {{ buildCanvases(); render(); }};
$('seek').oninput = e => {{ time = +e.target.value; render(); }};
window.onkeydown = e => {{ if (e.code==='Space') {{ e.preventDefault(); $('play').click(); }} else if (e.code==='ArrowLeft') $('prev').click(); else if (e.code==='ArrowRight') $('next').click(); }};
function loop(ts) {{ if (lastTs && playing) {{ time = (time + ((ts-lastTs)/1000)*(curStage().hz||25)*+$('rate').value) % curStage()._total; render(); }} lastTs = ts; requestAnimationFrame(loop); }}
rebuildStage(); render(); requestAnimationFrame(loop);
</script>
</body>
</html>
"##,
        manifest_json = manifest_json
    );
    fs::write(Path::new(OUT_DIR).join("index.html"), html).map_err(|e| e.to_string())
}

// ===========================================================================
// Main Entry: Build, Export, Validate & Compose 2x2 Poster
// ===========================================================================

fn main() -> Result<(), Box<dyn std::error::Error>> {
    fs::create_dir_all(OUT_DIR)?;
    fs::create_dir_all(SHOWCASE_DIR)?;

    // ── M1: Scythe Reaper Execution (Dark Fantasy) ─────────────────────────
    let m1_sp = make_pal64("m1_sp64", &M1_BLOOD_HEX, Some(0))?;
    let m1_pals = [
        ("DF · Ashen Blood", make_pal64("m1_blood64", &M1_BLOOD_HEX, None)?),
        ("DF · Soulfire Teal", make_pal64("m1_soul64", &M1_SOUL_HEX, None)?),
        ("DF · Tarnished Gold", make_pal64("m1_gold64", &M1_GOLD_HEX, None)?),
    ];
    let m1_lut = build_lut_add(&m1_pals[0].1, 0.72);
    let m1_dim = build_lut_dim(&m1_pals[0].1, 0.56);
    let m1_bg = build_m1_bg(&m1_pals[0].1)?;
    let m1_holds: [usize; 18] = [2, 2, 2, 2, 2, 1, 2, 2, 2, 2, 2, 2, 2, 2, 2, 2, 2, 2];
    let m1_phases = [
        "Stalk", "Hoist I", "Hoist II", "Hoist III", "Glint", "Apex (1t)",
        "Sweep I", "Rift Impact", "Wisps I", "Wisps II", "Wisps III", "Wisps Rise",
        "Rift Cool", "Fade I", "Fade II", "Draw Back", "Settle", "Loop",
    ];
    let mut m1_sc = Vec::new();
    let mut m1_vfx = Vec::new();
    let mut m1_meta = Vec::new();
    for i in 0..18 {
        let (sc, sp) = render_m1_frame(&m1_bg, &m1_pals[0].1, &m1_sp, &m1_lut, &m1_dim, i)?;
        sc.validate_palette_lock()?;
        m1_meta.push(json!({"phase": m1_phases[i], "hold": m1_holds[i], "scene": encode_rle64(sc.pixels())}));
        m1_sc.push(sc);
        m1_vfx.push(sp);
    }
    save_upscaled_png(&m1_sc[7], format!("{OUT_DIR}/reaper_eclipse_closeup_4x.png"), 4)?;
    save_sprite_sheet_png(&m1_vfx, 6, 1, format!("{OUT_DIR}/reaper_eclipse_vfx_sheet.png"))?;
    save_stage_sheet(&m1_sc, 6, &m1_pals[0].1, 0, &format!("{OUT_DIR}/reaper_eclipse_stage_sheet.png"), &format!("{OUT_DIR}/reaper_eclipse_stage_sheet_2x.png"))?;
    let mut m1_tl = expand_by_holds(&m1_sc, &m1_holds); m1_tl.push(m1_sc[0].clone());
    save_frames_gif(&m1_tl, &[], 4, 2, format!("{OUT_DIR}/reaper_eclipse_anim.gif"))?;
    save_frames_gif(&m1_tl, &[], 4, 2, format!("{SHOWCASE_DIR}/kr_mood_reaper.gif"))?;
    let m1_sc_rep = validate_png_file(format!("{OUT_DIR}/reaper_eclipse_stage_sheet.png"), MAX_COLORS)?;
    let m1_gf_rep = validate_gif_file(format!("{OUT_DIR}/reaper_eclipse_anim.gif"), MAX_COLORS)?;
    let m1_pk = validate_canvas(&m1_vfx[7]);

    // ── M2: Kneeling Knight & Domino Iron Spears (Dark Fantasy) ────────────
    let m2_sp = make_pal64("m2_sp64", &M2_IRON_HEX, Some(0))?;
    let m2_pals = [
        ("DF · Iron Execution", make_pal64("m2_iron64", &M2_IRON_HEX, None)?),
        ("DF · Blight Verdigris", make_pal64("m2_blight64", &M2_BLIGHT_HEX, None)?),
        ("DF · Frost Gravestone", make_pal64("m2_frost64", &M2_FROST_HEX, None)?),
    ];
    let m2_lut = build_lut_add(&m2_pals[0].1, 0.72);
    let m2_dim = build_lut_dim(&m2_pals[0].1, 0.56);
    let m2_bg = build_m2_bg(&m2_pals[0].1)?;
    let m2_holds: [usize; 18] = [2, 2, 2, 2, 2, 2, 2, 2, 2, 2, 2, 2, 2, 2, 2, 2, 2, 2];
    let m2_phases = [
        "Guard", "Raise I", "Raise II", "Sword Slam", "Spear 1", "Spear 2",
        "Spear 3 Peak", "Spear 4", "Spear 5", "Hold I", "Hold II", "Hold III",
        "Tremor", "Shatter I", "Shatter II", "Ash Fade", "Stand", "Loop",
    ];
    let mut m2_sc = Vec::new();
    let mut m2_vfx = Vec::new();
    let mut m2_meta = Vec::new();
    for i in 0..18 {
        let (sc, sp) = render_m2_frame(&m2_bg, &m2_pals[0].1, &m2_sp, &m2_lut, &m2_dim, i)?;
        sc.validate_palette_lock()?;
        m2_meta.push(json!({"phase": m2_phases[i], "hold": m2_holds[i], "scene": encode_rle64(sc.pixels())}));
        m2_sc.push(sc);
        m2_vfx.push(sp);
    }
    save_upscaled_png(&m2_sc[8], format!("{OUT_DIR}/abyss_spears_closeup_4x.png"), 4)?;
    save_sprite_sheet_png(&m2_vfx, 6, 1, format!("{OUT_DIR}/abyss_spears_vfx_sheet.png"))?;
    save_stage_sheet(&m2_sc, 6, &m2_pals[0].1, 0, &format!("{OUT_DIR}/abyss_spears_stage_sheet.png"), &format!("{OUT_DIR}/abyss_spears_stage_sheet_2x.png"))?;
    let mut m2_tl = expand_by_holds(&m2_sc, &m2_holds); m2_tl.push(m2_sc[0].clone());
    save_frames_gif(&m2_tl, &[], 4, 2, format!("{OUT_DIR}/abyss_spears_anim.gif"))?;
    save_frames_gif(&m2_tl, &[], 4, 2, format!("{SHOWCASE_DIR}/kr_mood_spears.gif"))?;
    let m2_sc_rep = validate_png_file(format!("{OUT_DIR}/abyss_spears_stage_sheet.png"), MAX_COLORS)?;
    let m2_gf_rep = validate_gif_file(format!("{OUT_DIR}/abyss_spears_anim.gif"), MAX_COLORS)?;
    let m2_pk = validate_canvas(&m2_vfx[8]);

    // ── M3: Ascending 6-Winged Seraph (Pastel Sacred Light) ────────────────
    let m3_sp = make_pal64("m3_sp64", &M3_SERAPH_HEX, Some(0))?;
    let m3_pals = [
        ("PS · Seraphim Dawn", make_pal64("m3_seraph64", &M3_SERAPH_HEX, None)?),
        ("PS · Celestial Blossom", make_pal64("m3_blossom64", &M3_BLOSSOM_HEX, None)?),
        ("PS · Mint Sanctuary", make_pal64("m3_mint64", &M3_MINT_HEX, None)?),
    ];
    let m3_lut = build_lut_add(&m3_pals[0].1, 0.72);
    let m3_bg = build_m3_bg(&m3_pals[0].1)?;
    let m3_holds: [usize; 18] = [2, 2, 2, 2, 2, 2, 2, 2, 2, 2, 2, 2, 2, 2, 2, 2, 2, 2];
    let m3_phases = [
        "Prayer", "Lift I", "Wings 2", "Wings 4", "Wings 6", "Peak Rise",
        "Wingbeat I", "Wingbeat II", "Feather Drift", "Pulse II", "Feather Rain",
        "Descend I", "Descend II", "Fold I", "Fold II", "Land", "Settle", "Loop",
    ];
    let mut m3_sc = Vec::new();
    let mut m3_vfx = Vec::new();
    let mut m3_meta = Vec::new();
    for i in 0..18 {
        let (sc, sp) = render_m3_frame(&m3_bg, &m3_pals[0].1, &m3_sp, &m3_lut, i)?;
        sc.validate_palette_lock()?;
        m3_meta.push(json!({"phase": m3_phases[i], "hold": m3_holds[i], "scene": encode_rle64(sc.pixels())}));
        m3_sc.push(sc);
        m3_vfx.push(sp);
    }
    save_upscaled_png(&m3_sc[7], format!("{OUT_DIR}/seraph_wings_closeup_4x.png"), 4)?;
    save_sprite_sheet_png(&m3_vfx, 6, 1, format!("{OUT_DIR}/seraph_wings_vfx_sheet.png"))?;
    save_stage_sheet(&m3_sc, 6, &m3_pals[0].1, 0, &format!("{OUT_DIR}/seraph_wings_stage_sheet.png"), &format!("{OUT_DIR}/seraph_wings_stage_sheet_2x.png"))?;
    let mut m3_tl = expand_by_holds(&m3_sc, &m3_holds); m3_tl.push(m3_sc[0].clone());
    save_frames_gif(&m3_tl, &[], 4, 2, format!("{OUT_DIR}/seraph_wings_anim.gif"))?;
    save_frames_gif(&m3_tl, &[], 4, 2, format!("{SHOWCASE_DIR}/kr_mood_seraph.gif"))?;
    let m3_sc_rep = validate_png_file(format!("{OUT_DIR}/seraph_wings_stage_sheet.png"), MAX_COLORS)?;
    let m3_gf_rep = validate_gif_file(format!("{OUT_DIR}/seraph_wings_anim.gif"), MAX_COLORS)?;
    let m3_pk = validate_canvas(&m3_vfx[7]);

    // ── M4: Prism Comet Starfall & Mirror Lotus (Pastel Sacred Light) ──────
    let m4_sp = make_pal64("m4_sp64", &M4_PEARL_HEX, Some(0))?;
    let m4_pals = [
        ("PS · Astral Pearl", make_pal64("m4_pearl64", &M4_PEARL_HEX, None)?),
        ("PS · Sakura Mirror", make_pal64("m4_sakura64", &M4_SAKURA_HEX, None)?),
        ("PS · Dawn Opal", make_pal64("m4_opal64", &M4_OPAL_HEX, None)?),
    ];
    let m4_lut = build_lut_add(&m4_pals[0].1, 0.72);
    let m4_bg = build_m4_bg(&m4_pals[0].1)?;
    let m4_holds: [usize; 18] = [2, 2, 2, 2, 2, 2, 2, 2, 2, 2, 2, 2, 2, 2, 2, 2, 2, 2];
    let m4_phases = [
        "Star Entry", "Fall I", "Fall II", "Fall III", "Approach", "Surface Kiss",
        "Ripple I", "Bloom I", "Bloom II", "Full Lotus", "Pollen Rise", "Hold Glow",
        "Mist Drift", "Fold I", "Dissolve I", "Ring Fade", "Pool Calm", "Loop",
    ];
    let mut m4_sc = Vec::new();
    let mut m4_vfx = Vec::new();
    let mut m4_meta = Vec::new();
    for i in 0..18 {
        let (sc, sp) = render_m4_frame(&m4_bg, &m4_pals[0].1, &m4_sp, &m4_lut, i)?;
        sc.validate_palette_lock()?;
        m4_meta.push(json!({"phase": m4_phases[i], "hold": m4_holds[i], "scene": encode_rle64(sc.pixels())}));
        m4_sc.push(sc);
        m4_vfx.push(sp);
    }
    save_upscaled_png(&m4_sc[9], format!("{OUT_DIR}/prism_meteor_closeup_4x.png"), 4)?;
    save_sprite_sheet_png(&m4_vfx, 6, 1, format!("{OUT_DIR}/prism_meteor_vfx_sheet.png"))?;
    save_stage_sheet(&m4_sc, 6, &m4_pals[0].1, 0, &format!("{OUT_DIR}/prism_meteor_stage_sheet.png"), &format!("{OUT_DIR}/prism_meteor_stage_sheet_2x.png"))?;
    let mut m4_tl = expand_by_holds(&m4_sc, &m4_holds); m4_tl.push(m4_sc[0].clone());
    save_frames_gif(&m4_tl, &[], 4, 2, format!("{OUT_DIR}/prism_meteor_anim.gif"))?;
    save_frames_gif(&m4_tl, &[], 4, 2, format!("{SHOWCASE_DIR}/kr_mood_meteor.gif"))?;
    let m4_sc_rep = validate_png_file(format!("{OUT_DIR}/prism_meteor_stage_sheet.png"), MAX_COLORS)?;
    let m4_gf_rep = validate_gif_file(format!("{OUT_DIR}/prism_meteor_anim.gif"), MAX_COLORS)?;
    let m4_pk = validate_canvas(&m4_vfx[9]);

    // Save alternate swap GIF previews for variety
    save_frames_gif(&m1_tl.iter().map(|f| swap_clone(f, &m1_pals[1].1)).collect::<Result<Vec<_>, _>>()?, &[], 4, 2, format!("{OUT_DIR}/reaper_soulfire_anim.gif"))?;
    save_frames_gif(&m3_tl.iter().map(|f| swap_clone(f, &m3_pals[1].1)).collect::<Result<Vec<_>, _>>()?, &[], 4, 2, format!("{OUT_DIR}/seraph_blossom_anim.gif"))?;

    // 2×2 Summary Poster (2× NN)
    let sc_nn = 2u32; let gap = 6u32;
    let cw = W * sc_nn; let ch = H * sc_nn;
    let bw = cw * 2 + gap * 3; let bh = ch * 2 + gap * 3;
    let mut rgb = vec![10u8; (bw * bh * 3) as usize];
    for p in 0..(bw * bh) as usize { rgb[p * 3] = 10; rgb[p * 3 + 1] = 10; rgb[p * 3 + 2] = 18; }
    for (idx, frame) in [&m1_sc[7], &m2_sc[8], &m3_sc[7], &m4_sc[9]].iter().enumerate() {
        let ox = gap + (idx as u32 % 2) * (cw + gap);
        let oy = gap + (idx as u32 / 2) * (ch + gap);
        let cols = frame.palette().colors();
        for y in 0..H {
            for x in 0..W {
                let c = cols[frame.get_pixel(x as i32, y as i32).unwrap_or(0) as usize];
                for sy in 0..sc_nn { for sx in 0..sc_nn {
                    let o = (((oy + y * sc_nn + sy) * bw + ox + x * sc_nn + sx) * 3) as usize;
                    rgb[o] = c.r; rgb[o + 1] = c.g; rgb[o + 2] = c.b;
                }}
            }
        }
    }
    save_rgb_png(bw, bh, &rgb, format!("{OUT_DIR}/new_moods_poster_2x.png"))?;

    let manifest = json!({
        "stages": [
            {
                "id": "reaper_eclipse", "short": "DF·대낫 처형",
                "label": "DF-01 · 대낫 참격 & 망령 사슬 균열 (Dark Fantasy)",
                "w": W, "h": H, "hz": 25,
                "unique_colors": m1_sc_rep.unique_colors, "delta_max": format!("{:.1}", m1_gf_rep.max_frame_delta_pct), "seam": format!("{:.2}", m1_gf_rep.seam_smoothness_ratio),
                "notes": "느린 대낫 치켜올림 → 날끝 1틱 글린트 → 대각 단두대 스미어 → 바닥 심연 균열 개방 & 3갈래 망령 위스프 상승.",
                "palettes": m1_pals.iter().map(|(n, p)| json!({"name": n, "colors": palette_hex_list(p)})).collect::<Vec<_>>(),
                "frames": m1_meta,
            },
            {
                "id": "abyss_spears", "short": "DF·철창 도미노",
                "label": "DF-02 · 무릎 강타 & 철창 도미노 융기 (Dark Fantasy)",
                "w": W, "h": H, "hz": 25,
                "unique_colors": m2_sc_rep.unique_colors, "delta_max": format!("{:.1}", m2_gf_rep.max_frame_delta_pct), "seam": format!("{:.2}", m2_gf_rep.seam_smoothness_ratio),
                "notes": "기사 대검 지면 내리꽂기 → 좌→우 1프레임 시차 텔레그래프 예고 & 5연속 흑철 창 도미노 융기(숏→미드→톨→미드→숏) → 잿가루 파쇄.",
                "palettes": m2_pals.iter().map(|(n, p)| json!({"name": n, "colors": palette_hex_list(p)})).collect::<Vec<_>>(),
                "frames": m2_meta,
            },
            {
                "id": "seraph_wings", "short": "PS·치천사 6날개",
                "label": "PS-01 · 치천사 6날개 전개 & 성광 깃털 비 (Pastel Sacred Light)",
                "w": W, "h": H, "hz": 25,
                "unique_colors": m3_sc_rep.unique_colors, "delta_max": format!("{:.1}", m3_gf_rep.max_frame_delta_pct), "seam": format!("{:.2}", m3_gf_rep.seam_smoothness_ratio),
                "notes": "기도 자세 상승 → 2→4→6날개 순차 전개 + 외곽 날개 지연 날갯짓 → 동심원 윤광 펄스 & 14갈래 파스텔 깃털 비.",
                "palettes": m3_pals.iter().map(|(n, p)| json!({"name": n, "colors": palette_hex_list(p)})).collect::<Vec<_>>(),
                "frames": m3_meta,
            },
            {
                "id": "prism_meteor", "short": "PS·프리즘 유성연꽃",
                "label": "PS-02 · 프리즘 유성 낙하 & 거울 수면 연꽃 개화 (Pastel Sacred Light)",
                "w": W, "h": H, "hz": 25,
                "unique_colors": m4_sc_rep.unique_colors, "delta_max": format!("{:.1}", m4_gf_rep.max_frame_delta_pct), "seam": format!("{:.2}", m4_gf_rep.seam_smoothness_ratio),
                "notes": "곡선 대각 유성 + 3색 테이퍼 꼬리 → 거울 수면 착수 반사 파문 → 2중 9꽃잎 연꽃 개화 & 상승 금빛 화분 입자.",
                "palettes": m4_pals.iter().map(|(n, p)| json!({"name": n, "colors": palette_hex_list(p)})).collect::<Vec<_>>(),
                "frames": m4_meta,
            },
        ],
        "validation": {
            "reaper_eclipse": { "stage_sheet": m1_sc_rep, "peak_vfx": m1_pk, "gif": m1_gf_rep },
            "abyss_spears": { "stage_sheet": m2_sc_rep, "peak_vfx": m2_pk, "gif": m2_gf_rep },
            "seraph_wings": { "stage_sheet": m3_sc_rep, "peak_vfx": m3_pk, "gif": m3_gf_rep },
            "prism_meteor": { "stage_sheet": m4_sc_rep, "peak_vfx": m4_pk, "gif": m4_gf_rep },
        }
    });
    let manifest_str = serde_json::to_string(&manifest)?;
    fs::write(format!("{OUT_DIR}/manifest.json"), serde_json::to_string_pretty(&manifest)?)?;
    write_html_viewer(&manifest_str)?;

    println!("=== KR ARPG New Mood Animations Validation Summary (strict max_colors=64) ===");
    for (name, sc, gf, pk) in [
        ("DF-01 Reaper Eclipse", &m1_sc_rep, &m1_gf_rep, &m1_pk),
        ("DF-02 Abyss Spears  ", &m2_sc_rep, &m2_gf_rep, &m2_pk),
        ("PS-01 Seraph Wings  ", &m3_sc_rep, &m3_gf_rep, &m3_pk),
        ("PS-02 Prism Meteor  ", &m4_sc_rep, &m4_gf_rep, &m4_pk),
    ] {
        println!(
            "{name}: sheet=({}c, 8-orphan={:.2}%, pass={}) | peak=({}c, {:.2}%) | gif=({}f, max_c={}, delta_max={:.1}%, seam={:.2}x, pass={})",
            sc.unique_colors, sc.true_orphan_8_ratio * 100.0, sc.passed,
            pk.unique_colors, pk.true_orphan_8_ratio * 100.0,
            gf.frame_count, gf.max_frame_colors, gf.max_frame_delta_pct, gf.seam_smoothness_ratio, gf.passed
        );
        if !sc.warnings.is_empty() { println!("  sheet warnings: {:?}", sc.warnings); }
        if !gf.warnings.is_empty() { println!("  gif warnings:   {:?}", gf.warnings); }
    }
    Ok(())
}
