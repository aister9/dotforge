use dotforge_core::{
    anim::{save_frames_gif, save_sprite_sheet_png, ColorCycle, CycleMode},
    color::Rgba8,
    dither::{dither_ramp_pixel, OrderedMatrix},
    export::{save_indexed_png, save_upscaled_png},
    lighting::{apply_emissive_bloom, apply_point_light, LightBlendMode, PointLightSpec},
    raster::{draw_circle, draw_line, fill_circle, fill_polygon, fill_rect},
    validate::{validate_canvas, validate_gif_file, validate_png_file},
    warp::render_wet_floor_reflection_masked,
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
// Core Deterministic Math, Noise, Tapered Calligraphic Primitives & LUT Engine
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
    smooth_noise(x, y, seed) * 0.62
        + smooth_noise(x * 2.03 + 7.1, y * 2.01 - 3.7, seed + 17) * 0.27
        + smooth_noise(x * 4.11 - 2.3, y * 4.07 + 5.9, seed + 41) * 0.11
}

#[inline]
fn bayer4(x: i32, y: i32) -> f32 {
    const M: [u8; 16] = [0, 8, 2, 10, 12, 4, 14, 6, 3, 11, 1, 9, 15, 7, 13, 5];
    let ix = x.rem_euclid(4) as usize;
    let iy = y.rem_euclid(4) as usize;
    M[iy * 4 + ix] as f32 / 16.0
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
fn smoothstep(e0: f32, e1: f32, x: f32) -> f32 {
    let t = clamp01((x - e0) / (e1 - e0));
    t * t * (3.0 - 2.0 * t)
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

/// Precompute a 64x64 additive blending LUT strictly inside `pal` using Oklab distance.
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

/// Precompute a 64x64 translucent tint LUT strictly inside `pal` using Oklab distance.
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
// Crisp Sculpted 1x Pixel-Art Primitives (ZERO Bayer-soup on peak frames!)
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

/// Crisp solid-edged uniform-thickness elliptical band (no halftone noise unless dissolving!).
fn stroke_ellipse_solid(
    canvas: &mut IndexedCanvas,
    cx: f32,
    cy: f32,
    rx: f32,
    ry: f32,
    thick: f32,
    color: u8,
) {
    if rx <= 0.4 || ry <= 0.4 || thick <= 0.1 {
        return;
    }
    let pad = thick + 2.0;
    let min_x = (cx - rx - pad).floor() as i32;
    let max_x = (cx + rx + pad).ceil() as i32;
    let min_y = (cy - ry - pad).floor() as i32;
    let max_y = (cy + ry + pad).ceil() as i32;
    for y in min_y..=max_y {
        for x in min_x..=max_x {
            let dx = (x as f32 + 0.5 - cx) / rx;
            let dy = (y as f32 + 0.5 - cy) / ry;
            let nx = dx / rx;
            let ny = dy / ry;
            let grad = (nx * nx + ny * ny).sqrt().max(1e-5);
            let sd = (dx * dx + dy * dy - 1.0) / (2.0 * grad);
            if sd.abs() <= thick * 0.5 {
                canvas.set_pixel(x, y, color);
            }
        }
    }
}

/// Draw a continuous tapered ribbon along `(x, y, half_width)` nodes using solid quads.
/// The secret weapon behind clean classic Capcom/SNK/Vanillaware ribbons & helixes!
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
                (left_pts[i + 1].0.round() as i32, left_pts[i + 1].1.round() as i32),
                (right_pts[i + 1].0.round() as i32, right_pts[i + 1].1.round() as i32),
                (right_pts[i].0.round() as i32, right_pts[i].1.round() as i32),
            ];
            fill_polygon(canvas, &quad, color);
        }
    }
}

/// True calligraphic crescent arc tapering smoothly from 0 -> `max_hw` -> 0 along `[a0, a1]`.
/// `peak_pos` in (0..1) biases the bold crest toward the leading edge (e.g. `0.75`).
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
    let steps = (((rx.max(ry)) * (a1 - a0).abs()).ceil() as usize).clamp(12, 64);
    let cr = rot.cos();
    let sr = rot.sin();
    let mut nodes = Vec::with_capacity(steps + 1);
    for i in 0..=steps {
        let t = i as f32 / steps as f32;
        let a = lerp(a0, a1, t);
        // Asymmetric bell envelope so trailing edge whips thin & leading edge bites thick!
        let w = if t < peak_pos {
            (t / peak_pos.max(0.05)).max(0.0).powf(0.85)
        } else {
            ((1.0 - t) / (1.0 - peak_pos).max(0.05)).max(0.0).powf(0.55)
        };
        let lx = a.cos() * rx;
        let ly = a.sin() * ry;
        let wx = cx + lx * cr - ly * sr;
        let wy = cy + lx * sr + ly * cr;
        nodes.push((wx, wy, max_hw * w));
    }
    draw_tapered_ribbon(canvas, &nodes, color);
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
    if w0 <= 0.55 && w1 <= 0.55 {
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

/// Crisp jewel-like 4-point sparkle flare (SNK/Valkyrie/SotN signature!)
fn draw_star_flare(
    canvas: &mut IndexedCanvas,
    cx: i32,
    cy: i32,
    arm: i32,
    diag: i32,
    core_idx: u8,
    rim_idx: u8,
    glow_idx: Option<u8>,
) {
    if let Some(g) = glow_idx {
        if diag >= 1 {
            draw_line(canvas, cx - diag, cy - diag, cx + diag, cy + diag, g);
            draw_line(canvas, cx - diag, cy + diag, cx + diag, cy - diag, g);
        }
    }
    if arm >= 1 {
        draw_line(canvas, cx - arm, cy, cx + arm, cy, rim_idx);
        draw_line(canvas, cx, cy - arm, cx, cy + arm, rim_idx);
    }
    if arm >= 4 {
        draw_spike(canvas, cx as f32, cy as f32, 0.0, arm as f32 * 0.72, 1.3, arm as f32 * 0.72, core_idx);
        draw_spike(canvas, cx as f32, cy as f32, PI * 0.5, arm as f32 * 0.72, 1.3, arm as f32 * 0.72, core_idx);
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
    rim_idx: u8,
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
        draw_streak(canvas, w[0].0, w[0].1, w[1].0, w[1].1, 1.25, 1.25, rim_idx);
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

/// Draw a sculpted glowing Valkyrie feather with curved quill and soft barbs.
fn draw_feather(
    canvas: &mut IndexedCanvas,
    cx: f32,
    cy: f32,
    ang: f32,
    len: f32,
    c_stem: u8,
    c_hi: u8,
    c_mid: u8,
) {
    let mut nodes = Vec::with_capacity(7);
    let ca = ang.cos();
    let sa = ang.sin();
    let nx = -sa;
    let ny = ca;
    for i in 0..=6 {
        let t = i as f32 / 6.0;
        let curve = (t * PI).sin() * (len * 0.16);
        let px = cx + ca * (t - 0.5) * len + nx * curve;
        let py = cy + sa * (t - 0.5) * len + ny * curve;
        let hw = (t * PI).sin().max(0.0).powf(0.7) * (len * 0.22);
        nodes.push((px, py, hw));
    }
    draw_tapered_ribbon(canvas, &nodes, c_mid);
    let hi_nodes: Vec<_> = nodes
        .iter()
        .map(|&(x, y, w)| (x + nx * (w * 0.25), y + ny * (w * 0.25), w * 0.52))
        .collect();
    draw_tapered_ribbon(canvas, &hi_nodes, c_hi);
    // Crisp curved central quill
    let x0 = cx - ca * len * 0.58;
    let y0 = cy - sa * len * 0.58;
    let x1 = cx + ca * len * 0.50;
    let y1 = cy + sa * len * 0.50;
    draw_line(canvas, x0.round() as i32, y0.round() as i32, x1.round() as i32, y1.round() as i32, c_stem);
}

/// Draw a jewel-crisp 4-facet diamond crystal shard (Golden Sun / Undine!)
#[allow(clippy::too_many_arguments)]
fn draw_faceted_crystal(
    canvas: &mut IndexedCanvas,
    cx: f32,
    cy: f32,
    hw: f32,
    hh: f32,
    ang: f32,
    c_spec: u8,
    c_hi: u8,
    c_mid: u8,
    c_sh: u8,
    c_ink: u8,
) {
    let ca = ang.cos();
    let sa = ang.sin();
    let tr = |x: f32, y: f32| -> (i32, i32) {
        (
            (cx + x * ca - y * sa).round() as i32,
            (cy + x * sa + y * ca).round() as i32,
        )
    };
    let top = tr(0.0, -hh);
    let right = tr(hw, 0.0);
    let bot = tr(0.0, hh);
    let left = tr(-hw, 0.0);
    let mid = tr(-hw * 0.12, -hh * 0.10);
    // Outline slightly bigger or ink perimeter after filling facets
    fill_polygon(canvas, &[top, left, mid], c_spec);
    fill_polygon(canvas, &[top, mid, right], c_hi);
    fill_polygon(canvas, &[left, bot, mid], c_mid);
    fill_polygon(canvas, &[right, mid, bot], c_sh);
    draw_line(canvas, top.0, top.1, left.0, left.1, c_ink);
    draw_line(canvas, left.0, left.1, bot.0, bot.1, c_ink);
    draw_line(canvas, bot.0, bot.1, right.0, right.1, c_ink);
    draw_line(canvas, right.0, right.1, top.0, top.1, c_ink);
}

/// Apply selective 4-connected ink outline strictly around pixels matching `should_outline`.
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

/// Crisp specular underwater bubble (In the Hunt classic glassy bead!)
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
    canvas.set_pixel(cx - r / 2, cy - r / 2, spec);
    if r >= 3 {
        canvas.set_pixel(cx - r / 2 + 1, cy - r / 2, hi);
        canvas.set_pixel(cx - r / 2, cy - r / 2 + 1, hi);
        canvas.set_pixel(cx + r / 2, cy + r / 2, hi);
    }
    if r >= 5 {
        canvas.set_pixel(cx - r / 2 + 1, cy - r / 2 + 1, spec);
        canvas.set_pixel(cx - r / 2 + 2, cy - r / 2, hi);
    }
}

/// Winning `snk_vfx.rs` style chunky depth-sorted rolling smoke/dust puff!
/// Global plume lighting keeps overlapping cloudlets matte & cohesive (NEVER round balls or giant potatoes!).
struct SmokePuff {
    layer: u8,
    x0: f32,
    y0: f32,
    vx: f32,
    vy: f32,
    curl_x: f32,
    curl_y: f32,
    r_max: f32,
    delay: f32,
    life: f32,
    squash_y: f32,
    hollow_ang: f32,
    seed: u32,
}

#[allow(clippy::too_many_arguments)]
fn paint_chunky_smoke_puff(
    canvas: &mut IndexedCanvas,
    puff: &SmokePuff,
    t: f32,
    frame_idx: usize,
    plume_cx: f32,
    plume_cy: f32,
    ground_y: f32,
    ramp: &[u8; 6], // [spec_crest, hi, lit_mid, mid, shadow, deep_crevice]
    ink: u8,
    bounce: Option<(u8, u8, f32, f32, f32)>, // (hi, lo, fx, fy, intensity)
) {
    let lt = (t - puff.delay) / puff.life;
    if lt < 0.0 || lt > 1.04 {
        return;
    }
    let u = lt.clamp(0.0, 1.0);
    let move_e = 1.0 - (1.0 - u).powf(2.05);
    let r_scale = if u < 0.22 {
        (u / 0.22).powf(0.45)
    } else if u < 0.65 {
        1.0 + 0.14 * ((u - 0.22) / 0.43)
    } else {
        lerp(1.14, 0.88, (u - 0.65) / 0.35)
    };
    let r = puff.r_max * r_scale;
    if r < 2.2 {
        return;
    }
    let cx = puff.x0 + puff.vx * move_e + puff.curl_x * u * u;
    let max_y = if puff.layer == 3 { ground_y - 0.5 } else { ground_y - 3.0 };
    let cy = (puff.y0 + puff.vy * move_e + puff.curl_y * u * u).min(max_y);
    let erode = smoothstep(0.46, 0.98, u);

    let min_x = (cx - r * 1.28 - 2.0).floor() as i32;
    let max_x = (cx + r * 1.28 + 2.0).ceil() as i32;
    let min_y = (cy - r * puff.squash_y * 1.28 - 2.0).floor() as i32;
    let max_y_px = (cy + r * puff.squash_y * 1.28 + 2.0).ceil().min(ground_y + 1.0) as i32;
    let w = canvas.width() as i32;
    let h = canvas.height() as i32;

    for y in min_y.max(0)..=max_y_px.min(h - 1) {
        for x in min_x.max(0)..=max_x.min(w - 1) {
            let px = x as f32 + 0.5;
            let py = y as f32 + 0.5;
            let dx = (px - cx) / r;
            let dy = (py - cy) / (r * puff.squash_y);
            let dist = (dx * dx + dy * dy).sqrt();
            let ang = dy.atan2(dx);
            // Scalloped chunky cloud silhouette!
            let lobe_mod = 0.08 * (ang * 3.0 + puff.seed as f32).cos()
                + 0.06 * (ang * 5.0 - u * 1.4 + puff.seed as f32 * 0.7).sin();
            let n = fbm2(px * 0.14 + puff.seed as f32 * 0.3, py * 0.14 - u * 0.8, puff.seed);
            let edge = dist + lobe_mod + (n - 0.5) * 0.28;
            if edge > 1.0 {
                continue;
            }
            // C-shaped vortex hollow cutout during late breakup!
            if erode > 0.05 {
                let da = (ang - puff.hollow_ang).sin().abs();
                let tear = erode * (0.48 + edge * 0.55) + (n - 0.45) * 0.46 + (1.0 - da) * 0.14 * erode;
                if tear > 0.68 + (bayer4(x, y) - 0.5) * 0.16 {
                    continue;
                }
            }
            // Crisp dark rim along outer bottom/right contour
            if edge > 0.86 && (dx * 0.5 + dy * 0.7 > -0.15 || puff.layer < 3) {
                if erode < 0.72 || (x + y + frame_idx as i32) % 2 == 0 {
                    canvas.set_pixel(x, y, ink);
                    continue;
                }
            }
            // Global plume illumination with controlled Bayer4x4 dithering across shade transitions!
            let gdx = (px - plume_cx) / 40.0;
            let gdy = (py - plume_cy) / 36.0;
            let local_lit = -dx * 0.36 - dy * 0.50;
            let global_lit = -gdx * 0.46 - gdy * 0.54;
            let lit = lerp(local_lit, global_lit, 0.54) + (n - 0.5) * 0.30 - u * 0.26;
            let lit_t = clamp01((lit + 0.50) / 1.06);

            // Warm magma/ember underside & side rim bounce right above active fire!
            if let Some((b_hi, b_lo, fx, fy, inten)) = bounce {
                if inten > 0.08 {
                    let fdx = fx - px;
                    let fdy = fy - py;
                    let fdist = (fdx * fdx + fdy * fdy).sqrt();
                    let face_fire = (dx * fdx + dy * fdy) / (fdist.max(1.0) * dist.max(0.25));
                    if face_fire > 0.16 && fdist < 48.0 && edge > 0.38 {
                        let heat = inten * (1.0 - fdist / 50.0) * face_fire;
                        if heat > 0.32 {
                            let c = if heat > 0.52 || bayer4(x, y) < (heat - 0.32) * 4.0 { b_hi } else { b_lo };
                            canvas.set_pixel(x, y, c);
                            continue;
                        } else if heat > 0.14 && bayer4(x, y) < (heat - 0.14) * 5.0 {
                            canvas.set_pixel(x, y, b_lo);
                            continue;
                        }
                    }
                }
            }

            // Ramp order is bright->dark, so reverse to dark->bright for `dither_ramp_pixel`!
            let dither_ramp = [ramp[5], ramp[4], ramp[3], ramp[2], ramp[1], ramp[0]];
            let col = dither_ramp_pixel(x as u32, y as u32, lit_t, &dither_ramp, OrderedMatrix::Bayer4x4);
            canvas.set_pixel(x, y, col);
        }
    }
}

/// Domain-warped upward-advected real pixel-art fire field!
/// Produces a buoyant rounded base, curling S-curve flame tongues, pinched-off organic tips,
/// crisp non-noisy silhouette, dancing teardrop core, and controlled Bayer4x4 interior dithering.
/// Eliminates straight geometric cone/triangle spikes AND beaded circle-chain blobs completely.
#[allow(clippy::too_many_arguments)]
fn render_advected_fire(
    canvas: &mut IndexedCanvas,
    cx: f32,
    base_y: f32,
    radius_x: f32,
    height: f32,
    phase: f32,
    seed: u32,
    ramp: &[u8; 6], // [deep_outer, mid_outer, vivid, inner, bright, white_heart]
    white_scale: f32,
    sway: f32,
) {
    let w = canvas.width() as i32;
    let h = canvas.height() as i32;
    if radius_x < 1.5 || height < 3.0 {
        return;
    }
    let scroll_y = phase * 3.6;
    let pad_x = (radius_x * 1.95).ceil() as i32;
    let x0 = (cx.floor() as i32 - pad_x).max(0);
    let x1 = (cx.ceil() as i32 + pad_x).min(w - 1);
    let y0 = (base_y - height * 1.25).floor().max(0.0) as i32;
    let y1 = (base_y + 1.0).ceil().min((h - 1) as f32) as i32;

    for y in y0..=y1 {
        let py = y as f32 + 0.5;
        let h_t = clamp01((base_y - py) / height);
        // Buoyant rounded teardrop width: lush rounded bowl near bottom, tapering organically upward
        let bowl = if h_t < 0.24 {
            let u = h_t / 0.24;
            0.72 + 0.34 * (u * (2.0 - u))
        } else {
            let u = (h_t - 0.24) / 0.76;
            1.06 * (1.0 - u).max(0.0).powf(0.82)
        };
        let env_w = (radius_x * bowl).max(1.2);
        let sway_off = sway * h_t * h_t;

        for x in x0..=x1 {
            let px = x as f32 + 0.5;

            // Domain warp: upward-scrolling multi-octave FBM twists tongues into curling S-bends!
            let warp_x = (fbm2(px * 0.082, (py + scroll_y * 9.5) * 0.064, seed) - 0.5)
                * (radius_x * 1.65)
                * h_t.powf(0.82)
                + (h_t * 5.8 - phase * 2.4).sin() * (radius_x * 0.28) * h_t;
            let warp_y = (fbm2(px * 0.10 + 11.7, (py + scroll_y * 11.5) * 0.086, seed + 53) - 0.5)
                * (height * 0.16)
                * h_t;

            let qx = px + warp_x - sway_off;
            let qy = py + warp_y;

            let dx = (qx - cx).abs() / env_w;
            if dx > 1.38 {
                continue;
            }
            // Core teardrop density (softly squared so base feels full & warm, not pointy)
            let radial = (1.0 - dx * dx).max(0.0);
            let vert = (1.0 - h_t.powf(1.42)).max(0.0);
            let base_d = radial * vert;

            // Vertically stretched rising turbulence carves authentic licking tongues & pinched-off licks!
            let t_n = fbm2(qx * 0.125 + 4.3, (qy + scroll_y * 14.0) * 0.068, seed + 97);
            let t_detail = smooth_noise(qx * 0.22 - 2.1, (qy + scroll_y * 18.0) * 0.11, seed + 151);
            let lick = (t_n * 0.72 + t_detail * 0.28 - 0.43) * (0.28 + h_t * 1.05);

            // Slight bottom rounded lip so flames nestle snugly into the stone/crater
            let bot_soft = if py > base_y - 1.5 { (base_y + 1.0 - py).clamp(0.0, 1.0) } else { 1.0 };
            let density = (base_d + lick * 0.78 - h_t * 0.12) * bot_soft;

            // Crisp silhouette cutoff (NO fuzzy salt-and-pepper border!)
            if density < 0.17 {
                continue;
            }

            // Controlled Bayer4x4 interior dithering across the 6-step color temperature ramp
            let temp = clamp01(((density - 0.17) / 0.74) * white_scale);
            let col = dither_ramp_pixel(x as u32, y as u32, temp, ramp, OrderedMatrix::Bayer4x4);
            canvas.set_pixel(x, y, col);
        }
    }
}

// ===========================================================================
// STAGE 1: Whipping Soul-Fire Lotus (Darkstalkers / Vampire Savior, CPS-2)
// 128x112, 14 keyframes — Crisp solid jewel-toned flame tongues, ZERO potato smoke!
// ===========================================================================

const SF_W: u32 = 128;
const SF_H: u32 = 112;
const SF_GROUND_Y: f32 = 94.0;

const SF_CYAN_HEX: [&str; 64] = [
    "#080814",
    // 1..=8: Clean moody midnight arena & reflective dark slate floor
    "#0d0d1f", "#14142b", "#1c1c38", "#262547", "#323059", "#171426", "#231f36", "#0b0917",
    // 9..=18: Jewel-bright Soul Cyan -> Cobalt -> Deep Indigo (clean stepped hue shift!)
    "#ffffff", "#e0fff9", "#9effec", "#47f0e0", "#18c8e0", "#0e90d9", "#1757c4", "#28329e", "#381c75", "#24114a",
    // 19..=26: Vivid Orchid/Magenta hooked flame crests!
    "#fff2fa", "#ffb3e8", "#ff66cc", "#e02ba8", "#a81987", "#6e1163", "#400b40", "#210624",
    // 27..=34: Graceful dark-violet detached smoke crescent wisps
    "#b8a8d9", "#8c7ab8", "#655494", "#463770", "#2e234f", "#1e1636", "#140e26", "#0c0817",
    // 35..=40: Solid stepped floor reflection ripples
    "#183a59", "#1f5a7d", "#2487a6", "#44306e", "#6e297d", "#2d204d",
    // 41..=48: Crisp rising sparkles & soul beads
    "#ffffff", "#c4fff6", "#6ff5ea", "#35c6f0", "#ff9be8", "#f04fc7", "#8f4de8", "#472580",
    // 49..=55: F04 Theatrical Impact Flash crown
    "#ffffff", "#f5f0ff", "#d4ffff", "#87f5ff", "#ff87e1", "#9152ff", "#34146b",
    // 56..=63: Ink & clean arena accents
    "#070512", "#1c182e", "#2d2745", "#433b61", "#5e5480", "#0f0d1c", "#1f1933", "#a8fff0",
];

const SF_HELL_HEX: [&str; 64] = [
    "#0c0710",
    "#140c1a", "#1f1224", "#2b192e", "#3b233b", "#4d2f4a", "#1a1019", "#291924", "#0f080e",
    // Hellfire White -> Lemon -> Gold -> Vermilion -> Crimson -> Wine
    "#ffffff", "#fff5c2", "#ffdf59", "#ffaa1f", "#f56816", "#db2e1a", "#a6162e", "#701036", "#470c30", "#29071f",
    // Vivid Violet-Rose hooked tips
    "#fff2e0", "#ffc28a", "#ff6ea1", "#d9277a", "#991563", "#5e0e45", "#36082b", "#1c0417",
    // Ash wisps
    "#cfb8c7", "#a3879c", "#7a5e78", "#574059", "#3b293f", "#261a2b", "#18101c", "#0f0912",
    // Floor bounce
    "#471d29", "#752624", "#a83c1e", "#5e2136", "#801e4a", "#3d1829",
    // Sparks
    "#ffffff", "#fff2a8", "#ffbd47", "#f56422", "#ff85bc", "#e03884", "#992670", "#4d123d",
    // Flash
    "#ffffff", "#fff2db", "#ffd68a", "#ff9e47", "#ff6ea8", "#cc2b6e", "#541136",
    // Ink
    "#08040a", "#21151d", "#33212c", "#4d3442", "#6b4b5c", "#120a10", "#24141d", "#ffe08a",
];

const SF_JADE_HEX: [&str; 64] = [
    "#070e10",
    "#0c171a", "#122126", "#1a2e33", "#233d42", "#2f4f54", "#0e1a1d", "#18292e", "#081012",
    // Venom White -> Chartreuse -> Emerald -> Teal -> Cobalt
    "#ffffff", "#ebffb8", "#b3ff5c", "#52f064", "#18cc75", "#0e9b7a", "#126d82", "#1c4775", "#292a61", "#18173d",
    // Electric Indigo-Violet tips
    "#f2f0ff", "#c4baff", "#8c70ff", "#6640e0", "#4725a8", "#2d1773", "#1b0e47", "#100829",
    // Mist wisps
    "#b8d4cf", "#8ab0ab", "#618a87", "#426666", "#2b474a", "#1c3036", "#122024", "#0a1317",
    // Floor bounce
    "#14382c", "#1e5e44", "#248c5a", "#223b57", "#362b6b", "#18263d",
    // Sparks
    "#ffffff", "#e2ffb0", "#7df56c", "#2cd993", "#a8a3ff", "#7857ff", "#4d30bd", "#261666",
    // Flash
    "#ffffff", "#f2ffdb", "#c2ffa8", "#66f5bc", "#9c8aff", "#4582f0", "#1b285c",
    // Ink
    "#050a0c", "#152124", "#24363b", "#385257", "#507075", "#0b1214", "#152429", "#c7ff99",
];

fn build_soul_flame_bg(pal: &Palette) -> Result<IndexedCanvas, String> {
    let mut c = IndexedCanvas::new(SF_W, SF_H, pal.clone(), 0)?;
    let w = SF_W as i32;
    let fy = SF_GROUND_Y as i32;
    // Smooth Bayer8x8 dithered nocturnal indigo backdrop!
    let sky_ramp = [0u8, 1, 2, 3, 4];
    for y in 0..fy {
        let t = y as f32 / fy as f32;
        for x in 0..w {
            c.set_pixel(x, y, dither_ramp_pixel(x as u32, y as u32, t, &sky_ramp, OrderedMatrix::Bayer8x8));
        }
    }
    // Sculpted flanking dark gothic pilasters (catch real cyan point light later!)
    for &(px, dir) in &[(10i32, 1i32), (w - 17, -1i32)] {
        fill_rect(&mut c, px, 10, 7, fy - 10, 2);
        fill_rect(&mut c, px + if dir > 0 { 4 } else { 0 }, 10, 3, fy - 10, 3);
        fill_rect(&mut c, px - 2, 10, 11, 4, 4);
        fill_rect(&mut c, px - 2, fy - 5, 11, 5, 3);
        draw_line(&mut c, px + if dir > 0 { 6 } else { 0 }, 14, px + if dir > 0 { 6 } else { 0 }, fy - 6, 4);
    }
    // Subtle arched horizon lintel & textured wet flagstone floor (supports shimmering reflections!)
    fill_rect(&mut c, 0, fy, w, SF_H as i32 - fy, 7);
    draw_line(&mut c, 0, fy, w - 1, fy, 4);
    for y in (fy + 1)..SF_H as i32 {
        let ft = (y - fy) as f32 / (SF_H as i32 - fy) as f32;
        for x in 0..w {
            let n = fbm2(x as f32 * 0.16, y as f32 * 0.35, 109);
            let idx = if (y - fy) % 6 == 0 || ((x + (y / 6) * 9) % 18 == 0 && y > fy + 2) {
                8
            } else {
                dither_ramp_pixel(x as u32, y as u32, clamp01(0.28 + n * 0.55 - ft * 0.2), &[8, 6, 7, 4], OrderedMatrix::Bayer4x4)
            };
            c.set_pixel(x, y, idx);
        }
    }
    Ok(c)
}

fn render_soul_flame_frame(pal: &Palette, fi: usize) -> Result<(IndexedCanvas, IndexedCanvas), String> {
    let mut vfx = IndexedCanvas::new(SF_W, SF_H, pal.clone(), 0)?;
    let mut glow = IndexedCanvas::new(SF_W, SF_H, pal.clone(), 0)?;
    let cx = 64.0f32;
    let by = SF_GROUND_Y + 1.0;
    let t = fi as f32 / 14.0;
    let flash = fi == 3;

    // 1. Clean subtle floor reflection ripples (NO hard dark-purple halo behind the fire!)
    let h_scale = [0.68, 0.78, 0.62, 1.18, 1.24, 1.14, 1.02, 0.94, 0.86, 0.80, 0.74, 0.70, 0.66, 0.66][fi];
    let pool_rx = 22.0 + h_scale * 13.0;
    fill_ellipse_idx(&mut glow, cx, by + 2.0, pool_rx, 4.4, 35);
    fill_ellipse_idx(&mut glow, cx, by + 1.0, pool_rx * 0.62, 2.8, 36);
    fill_ellipse_idx(&mut glow, cx, by + 1.0, pool_rx * 0.30, 1.5, 37);

    // 2. Domain-warped upward-advected organic Soul Fire! (ZERO cones, ZERO spikes, ZERO pasted claws!)
    let sway = [1.5, -2.5, 1.0, -3.5, 5.5, -5.0, 4.0, -3.0, 2.5, -1.8, 1.2, -1.0, 0.8, 1.4][fi];
    let rx = 20.0 + h_scale * 7.5;
    let fh = 52.0 * h_scale;
    // Deep violet-magenta outer curls -> royal cobalt -> electric cyan -> mint -> tight white heart!
    let ramp = if flash {
        [54, 53, 52, 51, 50, 49]
    } else {
        [23, 17, 15, 12, 10, 9]
    };
    let white_s = if flash { 1.15 } else { 0.86 };
    render_advected_fire(&mut vfx, cx, by, rx, fh, fi as f32 * 0.52, 217, &ramp, white_s, sway);

    // 3. F04 Capcom theatrical impact flare: sleek crescent slashes + diamond star
    if flash {
        draw_star_flare(&mut vfx, cx as i32, (by - 26.0) as i32, 34, 16, 49, 51, Some(53));
        draw_crescent_arc(&mut vfx, cx, by - 24.0, 34.0, 26.0, -0.35, -PI * 0.88, -PI * 0.14, 2.4, 0.55, 52);
        draw_crescent_arc(&mut vfx, cx, by - 24.0, 34.0, 26.0, -0.35, -PI * 0.84, -PI * 0.18, 1.1, 0.55, 49);
    }

    // 4. Tiny rising soul embers (organic 1–2px sparks instead of pasted floating claws!)
    for k in 0..8 {
        let lt = (t + k as f32 * 0.125) % 1.0;
        let side = if k % 2 == 0 { -1.0 } else { 1.0 };
        let wx = cx + side * lerp(6.0, 28.0, lt) + (lt * TAU * 1.5 + k as f32).sin() * 5.0;
        let wy = by - 22.0 - lt * 58.0;
        let xi = wx.round() as i32;
        let yi = wy.round() as i32;
        let ec = if lt < 0.30 { 10 } else if lt < 0.62 { 22 } else { 23 };
        vfx.set_pixel(xi, yi, ec);
        if lt < 0.40 && k % 2 == 0 {
            vfx.set_pixel(xi, yi + 1, 14);
        }
    }

    // 5. Crisp tiny 4-point soul sparkles twinkling delicately upward
    for i in 0..6 {
        let lt = (t * 1.4 + i as f32 * 0.17) % 1.0;
        let sx = (cx + (hash2(i, 1, 503) * 2.0 - 1.0) * 36.0).round() as i32;
        let sy = (by - 18.0 - lt * 64.0).round() as i32;
        if (fi + i as usize) % 2 == 0 {
            draw_star_flare(&mut vfx, sx, sy, if lt < 0.4 { 3 } else { 2 }, 0, 41, if i % 2 == 0 { 42 } else { 44 }, None);
        } else {
            vfx.set_pixel(sx, sy, 41);
        }
    }

    // 6. Crisp glowing ground contact line (NO heavy black ink outline on luminous fire!)
    draw_line(&mut vfx, cx as i32 - 14, by as i32 + 1, cx as i32 + 14, by as i32 + 1, 14);
    draw_line(&mut vfx, cx as i32 - 7, by as i32 + 1, cx as i32 + 7, by as i32 + 1, 10);

    Ok((vfx, glow))
}

// ===========================================================================
// STAGE 2: Razor Parry Crest & Charge Crescents (SF3 3rd Strike + Mega Man Zero)
// 120x120, 14 keyframes — Clean sleek silhouette, calligraphic crescent arcs, ZERO dot soup!
// ===========================================================================

const PR_W: u32 = 120;
const PR_H: u32 = 120;
const PR_CX: f32 = 66.0;
const PR_CY: f32 = 58.0;
const PR_FLOOR_Y: i32 = 94;

const PR_AZURE_HEX: [&str; 64] = [
    "#070b14",
    // 1..=12: Minimalist dojo (Lv0=1..4, Lv1=5..8, Lv2=9..12)
    "#101726", "#18233b", "#223152", "#2f436e",
    "#0b101c", "#111829", "#182238", "#212e4d",
    "#070a12", "#0b0f1a", "#0f1524", "#151d33",
    // 13..=24: Crisp Azure Parry wave
    "#ffffff", "#e5ffff", "#abf5ff", "#5ce0ff", "#21b8ff", "#1586f0", "#1956c7", "#21338c", "#1e1f61", "#161442", "#0f0d2b", "#09071a",
    // 25..=34: Gold-Amber Blocking crest
    "#fffef0", "#fff19e", "#ffd447", "#ffaa1f", "#ed7312", "#bd4217", "#80231b", "#4f1419", "#2e0b12", "#17050a",
    // 35..=42: Chromatic magenta razor arc
    "#fff0fa", "#ffa6e8", "#f054cc", "#bd209b", "#82136d", "#4f0b45", "#2e0629", "#1a0317",
    // 43..=50: Zero energy saber cyan-mint
    "#f2ffff", "#bffff8", "#6cf2ea", "#24c9d4", "#1492b0", "#115d82", "#0f3859", "#0b2038",
    // 51..=58: Sleek dark silhouette + gleaming steel rim
    "#dbe8f7", "#8ca4c7", "#4c5f82", "#2a354d", "#161d2e", "#0e1320", "#090c14", "#05070d",
    // 59..=63: Ink & crisp spark glints
    "#04060c", "#fff8d6", "#8cf7ff", "#ffd466", "#d98cff",
];

const PR_GOLD_HEX: [&str; 64] = [
    "#0a0812",
    "#1a1524", "#261f33", "#362b47", "#4a3b5e",
    "#120e1a", "#1a1524", "#241d33", "#312745",
    "#0b0912", "#100d1a", "#161224", "#1e1830",
    "#ffffff", "#fffbe0", "#ffee94", "#ffd442", "#ffa81c", "#eb7613", "#bf4616", "#8a231c", "#59131c", "#360b16", "#1f060e", "#120309",
    "#f7fffd", "#ccfff4", "#7affdf", "#2ce6bd", "#14b099", "#107875", "#0e494f", "#0a2b30", "#06181c", "#040e12",
    "#fff0f2", "#ff9ea8", "#f04a72", "#b81c50", "#7d113b", "#4c0a26", "#2c0617", "#18030d",
    "#fffef2", "#fff0ad", "#ffce54", "#f2941f", "#bd5c15", "#823414", "#4f1e10", "#2b1008",
    "#f5efe6", "#b8a898", "#6e5f57", "#3d3330", "#211c1c", "#141114", "#0c0a0d", "#070608",
    "#050408", "#ffffff", "#ffe275", "#7affdf", "#ff8ab8",
];

const PR_CRIMSON_HEX: [&str; 64] = [
    "#0b0710",
    "#1a1121", "#261830", "#362142", "#4a2e57",
    "#120c17", "#1a1121", "#24172e", "#33213d",
    "#0b0810", "#100b17", "#160f21", "#1e152b",
    "#ffffff", "#ffebf0", "#ffb3c5", "#ff638a", "#f02458", "#c21346", "#8f0e39", "#610b2c", "#3d0720", "#240414", "#14020c", "#0b0107",
    "#f0ffff", "#b0ffff", "#54efff", "#1ac0f0", "#1085cc", "#105599", "#10336b", "#0b1e45", "#08122b", "#050a1a",
    "#fff7de", "#ffdf85", "#f5b53d", "#c7781e", "#8c4617", "#592812", "#36160c", "#1c0b07",
    "#fff0f5", "#ffb0ca", "#f26192", "#c42765", "#8a1849", "#540f30", "#33091f", "#1c0512",
    "#e8dce8", "#a898ad", "#61536b", "#382f40", "#1f1926", "#130f1a", "#0c0912", "#07050a",
    "#050308", "#fff0a8", "#ff638f", "#6ef2ff", "#ffba52",
];

fn build_parry_bg(pal: &Palette, dim: u8) -> Result<IndexedCanvas, String> {
    let base = 1u8;
    let mut c = IndexedCanvas::new(PR_W, PR_H, pal.clone(), base)?;
    let w = PR_W as i32;
    let h = PR_H as i32;
    // Ultra-clean moody dojo stage (subtle bands + clean floor line — zero clutter!)
    for y in 0..PR_FLOOR_Y {
        let idx = base + ((y * 2) / PR_FLOOR_Y) as u8;
        draw_line(&mut c, 0, y, w - 1, y, idx);
    }
    fill_rect(&mut c, 12, 0, 5, PR_FLOOR_Y, base);
    fill_rect(&mut c, w - 17, 0, 5, PR_FLOOR_Y, base);
    fill_rect(&mut c, 0, PR_FLOOR_Y, w, h - PR_FLOOR_Y, base);
    draw_line(&mut c, 0, PR_FLOOR_Y, w - 1, PR_FLOOR_Y, base + 3);
    for i in 0..=6 {
        let bx = i * 20;
        draw_line(&mut c, 60 + (bx - 60) / 2, PR_FLOOR_Y + 1, bx, h - 1, base + 1);
    }
    if dim > 0 {
        let (ir, or, amt) = match dim {
            1 => (50.0, 64.0, 4u8),
            _ => (44.0, 58.0, 8u8),
        };
        for y in 0..h {
            for x in 0..w {
                let d = ((x as f32 - PR_CX).powi(2) + (y as f32 - PR_CY).powi(2)).sqrt();
                if d <= ir {
                    continue;
                }
                let cur = c.get_pixel(x, y).unwrap_or(base);
                let step = if d > or {
                    amt
                } else if (d - ir) / (or - ir) > bayer4(x, y) {
                    amt
                } else if dim == 2 {
                    4
                } else {
                    0
                };
                c.set_pixel(x, y, (cur + step).min(12));
            }
        }
    }
    Ok(c)
}

/// Sleek dark samurai/Zero parry silhouette (clean graphic elegance matching `snk_vfx`!).
fn render_parry_actor(pal: &Palette, fi: usize) -> Result<IndexedCanvas, String> {
    let mut a = IndexedCanvas::new(PR_W, PR_H, pal.clone(), 0)?;
    let flash = fi == 5;
    let body = if flash { 13 } else { 56 };
    let mid = if flash { 13 } else { 55 };
    let rim = if flash { 13 } else if fi >= 6 && fi <= 9 { 15 } else { 52 };
    let scarf = if flash { 13 } else { 27 };
    let recoil = if fi == 6 { -3 } else if fi == 7 { -2 } else if fi == 8 { -1 } else { 0 };
    let ox = 38 + recoil;
    let fy = PR_FLOOR_Y;

    // Graceful sweeping wind-blown scarf ribbon behind head!
    let wave = (fi as f32 * 0.72).sin() * 3.0;
    draw_tapered_ribbon(
        &mut a,
        &[
            ((ox + 2) as f32, (fy - 40) as f32, 2.2),
            ((ox - 10) as f32, (fy - 41) as f32 + wave * 0.4, 2.6),
            ((ox - 22) as f32, (fy - 36) as f32 + wave, 1.8),
            ((ox - 30) as f32, (fy - 31) as f32 + wave * 1.2, 0.3),
        ],
        scarf,
    );
    // Low dynamic diagonal martial stance!
    fill_polygon(&mut a, &[(ox - 15, fy), (ox - 10, fy), (ox - 2, fy - 14), (ox - 6, fy - 17)], body);
    fill_polygon(&mut a, &[(ox + 6, fy), (ox + 12, fy), (ox + 9, fy - 13), (ox + 2, fy - 17)], body);
    // Sweeping dark haori/cloak coat
    fill_polygon(&mut a, &[(ox - 13, fy - 14), (ox + 8, fy - 14), (ox + 11, fy - 35), (ox - 5, fy - 38)], body);
    fill_polygon(&mut a, &[(ox - 4, fy - 16), (ox + 7, fy - 16), (ox + 9, fy - 35), (ox - 2, fy - 36)], mid);
    // Sleek tilted head & glowing visor slit
    fill_circle(&mut a, ox + 3, fy - 43, 5, body);
    draw_line(&mut a, ox + 4, fy - 44, ox + 8, fy - 43, 13);
    // Extended forward parry arm gripping gleaming energy blade at PR_CX!
    draw_streak(&mut a, (ox + 7) as f32, (fy - 34) as f32, (ox + 22) as f32, (fy - 32) as f32, 3.0, 2.0, body);
    draw_line(&mut a, ox + 9, fy - 35, ox + 22, fy - 33, rim);
    // Gleaming curved energy saber positioned diagonally at parry contact point
    let bx = PR_CX - 1.0 + recoil as f32 * 0.4;
    draw_crescent_arc(&mut a, bx - 12.0, PR_CY + 2.0, 14.0, 32.0, 0.22, -1.05, 0.85, 2.0, 0.55, if flash { 13 } else { 44 });
    draw_crescent_arc(&mut a, bx - 12.0, PR_CY + 2.0, 14.0, 32.0, 0.22, -1.02, 0.82, 0.9, 0.55, 13);
    // Rim highlight facing energy burst
    draw_line(&mut a, ox + 11, fy - 34, ox + 8, fy - 15, rim);
    Ok(a)
}

fn render_parry_frame(pal: &Palette, fi: usize) -> Result<(IndexedCanvas, IndexedCanvas), String> {
    let mut vfx = IndexedCanvas::new(PR_W, PR_H, pal.clone(), 0)?;
    let mut glow = IndexedCanvas::new(PR_W, PR_H, pal.clone(), 0)?;

    // Phase A (F01..=F05): Mega Man Zero sweeping curved charge crescents converging inward!
    if fi <= 4 {
        let t = fi as f32 / 4.0;
        let r = lerp(38.0, 10.0, t.powf(0.85));
        // Subtle hollow convergence glow ring (NO solid flat blue disc!)
        stroke_ellipse_solid(&mut glow, PR_CX, PR_CY, r, r, 4.0, 21);
        // 4 calligraphic spiraling inward crescents!
        for k in 0..4 {
            let a0 = k as f32 * (PI * 0.5) + t * 2.8;
            let c_col = if k % 2 == 0 { 44 } else { 15 };
            draw_crescent_arc(&mut vfx, PR_CX, PR_CY, r, r, 0.0, a0, a0 + 1.15, lerp(2.2, 3.0, t), 0.82, c_col);
            draw_crescent_arc(&mut vfx, PR_CX, PR_CY, r, r, 0.0, a0 + 0.12, a0 + 1.08, 1.0, 0.82, 43);
        }
        let dr = lerp(11.0, 3.0, t);
        draw_star_flare(&mut vfx, PR_CX as i32, PR_CY as i32, (dr + 5.0) as i32, (dr * 0.5) as i32, 13, 15, Some(45));
        return Ok((vfx, glow));
    }

    // Phase B (F06): 1-tick blazing SF3 Just Parry diamond starburst!
    let k = fi - 5; // 0..=8
    let kt = k as f32 / 8.0;
    if k == 0 {
        fill_ellipse_idx(&mut glow, PR_CX, PR_CY, 36.0, 36.0, 26);
        // Razor-sharp curved parry deflection slash arc!
        draw_crescent_arc(&mut vfx, PR_CX - 6.0, PR_CY, 30.0, 38.0, 0.18, -1.25, 1.25, 5.2, 0.52, 26);
        draw_crescent_arc(&mut vfx, PR_CX - 6.0, PR_CY, 30.0, 38.0, 0.18, -1.18, 1.18, 2.8, 0.52, 13);
        // Huge 8-ray golden-white jewel star!
        draw_star_flare(&mut vfx, PR_CX as i32, PR_CY as i32, 46, 26, 13, 26, Some(36));
        fill_ellipse_idx(&mut vfx, PR_CX, PR_CY, 12.0, 12.0, 13);
        return Ok((vfx, glow));
    }

    // Phase C (F07..=F14): Ultra-crisp SF3 3rd Strike calligraphic kamon ring shatter!
    let r1 = lerp(18.0, 49.0, kt.powf(0.58));
    let arc_span = lerp(1.42, 0.42, kt);
    // Clean solid hollow LUT halo band (fades away cleanly before final frames!)
    if k <= 6 {
        stroke_ellipse_solid(&mut glow, PR_CX, PR_CY, r1, r1, lerp(5.0, 2.0, kt), if k <= 2 { 27 } else { 20 });
    }

    // 4 bold sweeping outer crescent arcs that break cleanly apart as they expand!
    for s in 0..4 {
        let base_a = s as f32 * (PI * 0.5) - 0.35 + kt * 0.25;
        let hw = lerp(4.2, 1.0, kt);
        if k <= 6 {
            draw_crescent_arc(&mut vfx, PR_CX, PR_CY, r1 + 1.5, r1 + 1.5, 0.0, base_a, base_a + arc_span, hw * 0.65, 0.70, 36);
            draw_crescent_arc(&mut vfx, PR_CX, PR_CY, r1, r1, 0.0, base_a, base_a + arc_span, hw, 0.70, if k <= 2 { 26 } else { 16 });
            draw_crescent_arc(&mut vfx, PR_CX, PR_CY, r1, r1, 0.0, base_a + 0.06, base_a + arc_span - 0.06, (hw * 0.48).max(0.7), 0.70, 13);
        } else {
            // Crisp final dashed spark-points fading gently!
            let tip_a = base_a + arc_span * 0.75;
            let px = (PR_CX + tip_a.cos() * r1).round() as i32;
            let py = (PR_CY + tip_a.sin() * r1).round() as i32;
            draw_star_flare(&mut vfx, px, py, if k == 7 { 2 } else { 1 }, 0, 13, 15, None);
        }
    }

    // Tilted 3D perspective golden crest ring breaking cleanly around the curved ends!
    let r2_x = lerp(14.0, 44.0, kt.powf(0.68));
    let r2_y = r2_x * 0.44;
    if k <= 5 {
        for half in 0..2 {
            let a0 = half as f32 * PI - 0.55 + kt * 0.35;
            draw_crescent_arc(&mut vfx, PR_CX, PR_CY, r2_x, r2_y, -0.45, a0, a0 + lerp(2.1, 1.1, kt), lerp(2.6, 0.9, kt), 0.55, 26);
            draw_crescent_arc(&mut vfx, PR_CX, PR_CY, r2_x, r2_y, -0.45, a0 + 0.1, a0 + lerp(2.0, 1.0, kt), lerp(1.2, 0.5, kt), 0.55, 13);
        }
    }

    // Crisp diamond starlight shards radiating cleanly outward (zero noisy dots!)
    if k <= 6 {
        for s in 0..8 {
            let ang = s as f32 * (TAU / 8.0) + 0.20;
            let d = lerp(15.0, 46.0, kt.powf(0.75)) * (if s % 2 == 0 { 1.0 } else { 0.80 });
            let sx = PR_CX + ang.cos() * d;
            let sy = PR_CY + ang.sin() * d;
            let len = lerp(10.0, 2.5, kt);
            draw_spike(&mut vfx, sx, sy, ang, len, lerp(1.8, 0.6, kt), len * 0.35, if s % 2 == 0 { 26 } else { 15 });
            if k <= 3 {
                draw_line(&mut vfx, sx.round() as i32, sy.round() as i32, (sx + ang.cos() * len * 0.7).round() as i32, (sy + ang.sin() * len * 0.7).round() as i32, 13);
            }
        }
    }

    // Ground light reflection strip beneath parry point!
    fill_ellipse_idx(&mut glow, PR_CX, PR_FLOOR_Y as f32 + 2.0, lerp(34.0, 14.0, kt), 2.5, 19);
    Ok((vfx, glow))
}

// ===========================================================================
// STAGE 3: Sacred Gothic Light Pillar, Magic Sigil & Feathers
// (Castlevania: SotN + Valkyrie Profile + Legend of Mana)
// 160x128, 16 keyframes — Crisp curtain ribbons, sculpted feathers, clean LUT glass glow!
// ===========================================================================

const GS_W: u32 = 160;
const GS_H: u32 = 128;
const GS_FLOOR_Y: f32 = 104.0;
const GS_CX: f32 = 90.0;

const GS_HOLY_HEX: [&str; 64] = [
    "#070710",
    "#0d0f1e", "#14172c", "#1d213b", "#282e4d", "#373f66", "#4a5482", "#6671a3",
    "#181624", "#242133", "#332e45", "#48425e", "#61597a", "#7d7499", "#0b0a14",
    // Sacred golden-cream pillar & jewel sigil
    "#ffffff", "#fffbe3", "#ffefab", "#ffd766", "#f5ad33", "#d97b24", "#ad4f1e", "#7d311c", "#521c19", "#331013", "#1e090c", "#110508",
    // Silky LUT warm-over-indigo midtones
    "#3a3440", "#4f4445", "#69584d", "#876d54", "#a8875d", "#cca76e", "#ebd096", "#584f6b", "#7c6e87", "#b09dad",
    // Crisp SotN noble ghost trail (silver-sapphire)
    "#e6f0ff", "#b3ccff", "#7fa2f0", "#5270cc", "#364a9c", "#232f6b", "#171f47", "#10142e",
    // Valkyrie Profile iridescent feathers & crescent streaks
    "#ffffff", "#fff6d6", "#ffe38f", "#ffd6f5", "#dca6ff", "#a380ff", "#ffe5b8", "#a8f2ff",
    // Candle flames
    "#fffef0", "#ffd954", "#ff9124", "#d94518", "#8f2214", "#4a1714", "#261012",
    // Ink & trim
    "#06050c", "#0f0c18", "#2d243b", "#f5ebd8",
];

const GS_BLOOD_HEX: [&str; 64] = [
    "#08040b",
    "#110a17", "#1b1021", "#26162e", "#351f3d", "#472b50", "#5e3b66", "#7a5082",
    "#1a0f18", "#261622", "#361f30", "#4a2c40", "#633d54", "#80546e", "#0e080d",
    "#fff5f7", "#ffd1dc", "#ff8aa8", "#f53b6f", "#cc184b", "#99103b", "#6e0d32", "#4a0a28", "#2e071b", "#1c0412", "#12030b", "#0a0207",
    "#3d2230", "#542a3b", "#703347", "#913f55", "#b55267", "#d97387", "#f29bad", "#522e48", "#754264", "#a66389",
    "#ffe0e8", "#f0a3ba", "#c76186", "#943b62", "#632445", "#40162f", "#290e21", "#180814",
    "#ffffff", "#ffd6e3", "#ff8cb3", "#ffe6b3", "#f0a875", "#d95b7a", "#ffb8d1", "#ffd29e",
    "#fffef0", "#ffd966", "#ff9436", "#d94524", "#8a1c1c", "#471116", "#240a0e",
    "#060307", "#120912", "#382033", "#f2dbe2",
];

const GS_MANA_HEX: [&str; 64] = [
    "#120e21",
    "#1a1630", "#242040", "#302c52", "#3f3b66", "#514d7d", "#686599", "#8382b8",
    "#201b2e", "#2d2740", "#3c3552", "#4f4666", "#665c7d", "#807596", "#161224",
    "#fffef7", "#fff5db", "#ffe3c2", "#ffc7ba", "#ffadd1", "#d99cf5", "#a696f2", "#75a2e8", "#5bb8d9", "#4b8fa6", "#335c75", "#20384f",
    "#453d5c", "#5d4f70", "#7a6685", "#997f96", "#b89da6", "#d9beb8", "#f2ded6", "#596085", "#7a85a8", "#a6b5cc",
    "#f2fffb", "#c9ffee", "#94f2de", "#64d9cb", "#47b5b5", "#388a99", "#2a6275", "#1e4152",
    "#ffffff", "#fff7cc", "#ffd6f0", "#c9f5ff", "#d4ffdb", "#e8c9ff", "#ffd1b3", "#a8e6ff",
    "#fffef2", "#ffe680", "#ffba5c", "#f07e6e", "#a84a66", "#612c47", "#361a2d",
    "#0e0a1c", "#1c162e", "#4c4369", "#faf2eb",
];

fn build_gothic_bg(pal: &Palette) -> Result<IndexedCanvas, String> {
    let mut c = IndexedCanvas::new(GS_W, GS_H, pal.clone(), 0)?;
    let w = GS_W as i32;
    let fy = GS_FLOOR_Y as i32;
    // Clean airy gothic nave framing dark negative space so the sacred beam shines!
    for y in 0..fy {
        let band = (y * 3) / fy;
        draw_line(&mut c, 0, y, w - 1, y, band as u8);
    }
    // Single grand central moonlit lancet window framed gently behind pillar!
    fill_rect(&mut c, 70, 26, 40, 74, 3);
    fill_ellipse_idx(&mut c, GS_CX, 26.0, 20.0, 22.0, 3);
    fill_rect(&mut c, 74, 28, 32, 70, 5);
    fill_ellipse_idx(&mut c, GS_CX, 28.0, 16.0, 18.0, 5);
    // Clean delicate Gothic rose tracery
    draw_circle(&mut c, GS_CX as i32, 24, 9, 2);
    draw_line(&mut c, GS_CX as i32, 12, GS_CX as i32, 98, 2);
    draw_line(&mut c, 74, 52, 106, 52, 2);
    draw_line(&mut c, 74, 76, 106, 76, 2);
    // Wide framing stone columns only at the outer edges (no visual clutter!)
    for &px in &[10i32, 150] {
        fill_rect(&mut c, px - 6, 0, 13, fy, 9);
        fill_rect(&mut c, px - 3, 0, 7, fy, 10);
        draw_line(&mut c, px - 6, 0, px - 6, fy - 1, 14);
        draw_line(&mut c, px + 6, 0, px + 6, fy - 1, 8);
        fill_rect(&mut c, px - 8, 12, 17, 4, 11);
        fill_rect(&mut c, px - 8, fy - 6, 17, 6, 11);
    }
    // Clean minimal flagstone horizon plane
    fill_rect(&mut c, 0, fy, w, GS_H as i32 - fy, 8);
    draw_line(&mut c, 0, fy, w - 1, fy, 12);
    draw_line(&mut c, 0, fy + 8, w - 1, fy + 8, 14);
    draw_line(&mut c, 0, fy + 18, w - 1, fy + 18, 14);
    // Pair of tall graceful brass candlesticks at left/right altar wings
    for &cx in &[42i32, 134] {
        draw_line(&mut c, cx, fy, cx, fy - 24, 12);
        fill_rect(&mut c, cx - 3, fy - 22, 7, 2, 11);
        fill_rect(&mut c, cx - 1, fy - 28, 2, 6, 63);
    }
    Ok(c)
}

fn draw_cloaked_figure(canvas: &mut IndexedCanvas, cx: i32, fy: i32, robe_d: u8, robe_m: u8, rim: u8) {
    // Tall graceful Alucard-style gothic noble cape silhouette
    fill_polygon(canvas, &[(cx - 12, fy), (cx + 7, fy), (cx + 4, fy - 20), (cx + 1, fy - 33), (cx - 5, fy - 32), (cx - 15, fy - 12)], robe_d);
    fill_polygon(canvas, &[(cx - 4, fy - 4), (cx + 5, fy - 4), (cx + 3, fy - 29), (cx - 3, fy - 29)], robe_m);
    fill_circle(canvas, cx - 1, fy - 37, 4, robe_m);
    // Flared high gothic collar + casting outstretched hand!
    fill_polygon(canvas, &[(cx - 5, fy - 34), (cx - 11, fy - 41), (cx - 2, fy - 35)], rim);
    draw_streak(canvas, (cx + 3) as f32, (fy - 28) as f32, (cx + 13) as f32, (fy - 32) as f32, 1.5, 0.8, rim);
}

fn render_gothic_frame(pal: &Palette, fi: usize) -> Result<(IndexedCanvas, IndexedCanvas), String> {
    let mut vfx = IndexedCanvas::new(GS_W, GS_H, pal.clone(), 0)?;
    let mut glow = IndexedCanvas::new(GS_W, GS_H, pal.clone(), 0)?;
    let fy = GS_FLOOR_Y;

    // 1. Clean 3-frame sanctuary candle flames
    for (ci, &cx) in [42i32, 134].iter().enumerate() {
        let flick = ((fi + ci) % 3) as i32;
        fill_ellipse_idx(&mut glow, cx as f32, fy - 30.0, 5.5, 5.5, 55);
        vfx.set_pixel(cx, fy as i32 - 29, 53);
        vfx.set_pixel(cx, fy as i32 - 30, 54);
        vfx.set_pixel(cx + flick - 1, fy as i32 - 31, 55);
    }

    // 2. SotN clean stepped ghost dash afterimages (solid translucent silhouettes!)
    let hero_x: i32 = match fi {
        0 => 22,
        1 => 35,
        2 => 46,
        3 => 54,
        _ => 56,
    };
    if fi <= 5 {
        for g in 1..=3usize {
            let gx = hero_x - (g as i32) * 11;
            if gx > 6 && fi >= g - 1 {
                let gcol = 38 + (g as u8);
                draw_cloaked_figure(&mut glow, gx, fy as i32, gcol + 1, gcol, gcol - 1);
            }
        }
    }
    draw_cloaked_figure(&mut vfx, hero_x, fy as i32, 61, 62, if fi >= 6 && fi <= 12 { 17 } else { 38 });
    apply_sel_out_if(&mut vfx, 60, 0, |p| p == 61 || p == 62);

    // 3. Jewel-crisp floor Magic Sigil (clean ellipses + rotating octagram + orbiting diamond beads!)
    if fi >= 2 {
        let sig_t = clamp01((fi as f32 - 1.5) / 2.8);
        let fade_t = if fi >= 13 { clamp01(1.0 - (fi as f32 - 12.5) / 3.5) } else { 1.0 };
        let rx = 44.0 * sig_t;
        let ry = 10.5 * sig_t;
        let scy = fy + 5.0;
        let rot = fi as f32 * 0.18;

        fill_ellipse_idx(&mut glow, GS_CX, scy, rx * 1.15, ry * 1.18, if fade_t > 0.5 { 20 } else { 22 });
        if fade_t > 0.2 {
            stroke_ellipse_solid(&mut vfx, GS_CX, scy, rx, ry, if fi >= 6 && fi <= 9 { 1.8 } else { 1.2 }, if fi >= 6 && fi <= 8 { 16 } else { 18 });
            stroke_ellipse_solid(&mut vfx, GS_CX, scy, rx * 0.72, ry * 0.72, 1.0, 19);
            if sig_t > 0.45 && fade_t > 0.35 {
                for sq in 0..2 {
                    let base_a = rot + sq as f32 * (PI * 0.25);
                    for v in 0..4 {
                        let a0 = base_a + v as f32 * (PI * 0.5);
                        let a1 = a0 + PI * 0.5;
                        draw_line(
                            &mut vfx,
                            (GS_CX + a0.cos() * rx * 0.92).round() as i32,
                            (scy + a0.sin() * ry * 0.92).round() as i32,
                            (GS_CX + a1.cos() * rx * 0.92).round() as i32,
                            (scy + a1.sin() * ry * 0.92).round() as i32,
                            if fi >= 6 && fi <= 9 { 16 } else { 19 },
                        );
                    }
                }
                for v in 0..8 {
                    let a = -rot * 1.4 + v as f32 * (TAU / 8.0);
                    let nx = (GS_CX + a.cos() * rx * 0.86).round() as i32;
                    let ny = (scy + a.sin() * ry * 0.86).round() as i32;
                    draw_star_flare(&mut vfx, nx, ny, if v % 2 == 0 { 2 } else { 1 }, 0, 15, 17, None);
                }
            }
        }
    }

    // 4. Silky multi-ribbon Vertical Pillar of Light (ZERO ugly Bayer noise!)
    if fi >= 6 && fi <= 14 {
        let p_t: f32 = [1.0, 0.96, 0.88, 0.80, 0.68, 0.54, 0.38, 0.24, 0.12][fi - 6];
        let outer_hw = (28.0 * p_t).round() as i32;
        let mid_hw = (16.0 * p_t).round() as i32;
        let core_hw = (7.0 * p_t).round() as i32;
        let p_bot = (fy + 6.0) as i32;

        // Clean stepped translucent glass curtain bands via `lut_add`!
        if outer_hw >= 2 {
            fill_rect(&mut glow, GS_CX as i32 - outer_hw, 0, outer_hw * 2, p_bot, 35);
        }
        if mid_hw >= 2 {
            fill_rect(&mut glow, GS_CX as i32 - mid_hw, 0, mid_hw * 2, p_bot, 19);
        }
        // Razor-pure inner luminous shaft on peak frames
        if fi <= 12 && core_hw >= 1 {
            fill_rect(&mut vfx, GS_CX as i32 - core_hw, 0, core_hw * 2, p_bot, 16);
            if core_hw >= 3 {
                fill_rect(&mut vfx, GS_CX as i32 - core_hw / 2, 0, core_hw, p_bot, 15);
            }
        }

        // Two ascending calligraphic golden light-helix ribbons spiraling gracefully up the pillar!
        if fi <= 12 {
            for arm in 0..2 {
                let mut nodes = Vec::with_capacity(20);
                for s in 0..20 {
                    let sr = s as f32 / 19.0;
                    let theta = sr * 6.5 - fi as f32 * 0.7 + arm as f32 * PI;
                    let rx = GS_CX + theta.sin() * (22.0 * p_t);
                    let ry = fy + 4.0 - sr * (fy + 4.0);
                    let hw = if theta.cos() > 0.0 { 2.4 * p_t } else { 0.9 * p_t };
                    nodes.push((rx, ry, hw));
                }
                draw_tapered_ribbon(&mut vfx, &nodes, if arm == 0 { 15 } else { 47 });
            }
        }

        // Crisp ground burst halo on ignition (F07)
        if fi == 6 {
            draw_crescent_arc(&mut vfx, GS_CX, fy + 5.0, 56.0, 13.0, 0.0, 0.0, PI * 1.98, 2.8, 0.5, 15);
        }
    }

    // 5. Valkyrie Profile sculpted glowing feathers & sweeping floating arcs (NEVER corner-clipped!)
    if fi >= 6 {
        let mt = clamp01((fi as f32 - 5.5) / 10.0);
        // 3 graceful floating starlight crescent streaks centered neatly around the pillar!
        if fi >= 7 && fi <= 12 {
            for s in 0..3 {
                let cx_s = GS_CX + (s as f32 - 1.0) * 18.0 + (mt * 16.0 - 8.0);
                let cy_s = 32.0 + s as f32 * 22.0 - mt * 10.0;
                draw_crescent_arc(&mut vfx, cx_s, cy_s, 18.0, 9.0, -0.52, -1.05, 1.05, 1.6, 0.55, if s == 1 { 49 } else { 45 });
            }
        }
        // Real sculpted glowing Valkyrie feathers gently ascending!
        let feathers: [(f32, f32, f32, f32); 6] = [
            (-26.0, -18.0, -0.7, 9.0),
            ( 24.0, -26.0,  0.6, 8.5),
            (-16.0, -48.0, -0.3, 10.0),
            ( 28.0, -56.0,  0.8, 8.0),
            (-30.0, -70.0, -0.9, 7.5),
            ( 10.0, -76.0,  0.4, 9.0),
        ];
        for (i, &(ox, oy, ang, len)) in feathers.iter().enumerate() {
            let fx = GS_CX + ox + (mt * TAU + i as f32).sin() * 4.5;
            let fy_p = fy + oy - mt * 24.0;
            if fy_p > 6.0 && fy_p < fy {
                draw_feather(&mut vfx, fx, fy_p, ang + (mt * 3.0).sin() * 0.2, len, 45, 46, if i % 2 == 0 { 48 } else { 47 });
            }
        }
        // Twinkling jewel 4-point starlight motes
        for m in 0..8 {
            let seed = 557 + m as u32 * 29;
            let sx = (GS_CX + (hash2(m, 1, seed) * 2.0 - 1.0) * 44.0).round() as i32;
            let sy = (fy - 14.0 - hash2(m, 2, seed) * 74.0 - mt * 16.0).round() as i32;
            if (fi + m as usize) % 2 == 0 && sy > 4 {
                draw_star_flare(&mut vfx, sx, sy, 2, 0, 45, if m % 2 == 0 { 47 } else { 51 }, None);
            }
        }
    }

    Ok((vfx, glow))
}

// ===========================================================================
// STAGE 4: Undine Crystal Lotus & Continuous Water Helix
// (Seiken Densetsu 3 + Chrono Trigger + Golden Sun)
// 160x120, 16 keyframes — Continuous smooth helical ribbons, faceted crystals, clean sky!
// ===========================================================================

const EL_W: u32 = 160;
const EL_H: u32 = 120;
const EL_CX: f32 = 80.0;
const EL_WATER_Y: f32 = 80.0;

const EL_UNDINE_HEX: [&str; 64] = [
    "#060914",
    // 1..=16: Clean moonlit sanctuary sky (4 moods, smoothly banded horizontally!)
    "#0c1529", "#132240", "#1b335c", "#294a7a",
    "#0f203d", "#183661", "#24548a", "#387ab8",
    "#183863", "#265a96", "#4289c9", "#78bef0",
    "#101b33", "#1a2e52", "#294878", "#426ba3",
    // 17..=24: Golden Sun core / lotus burst ramp
    "#ffffff", "#e5ffff", "#a6f6ff", "#54e0ff", "#21b5f5", "#197cd6", "#1d46a3", "#182461",
    // 25..=32: Discrete Color Cycle Bank A (shimmering water horizon!)
    "#143866", "#1b548a", "#2476b0", "#35a0d4", "#5ccbe8", "#9ef0ff", "#5ccbe8", "#2b82bd",
    // 33..=40: Discrete Color Cycle Bank B (continuous smooth water helix!)
    "#1b4080", "#2162b8", "#2c8de0", "#52c7f7", "#99f0ff", "#ffffff", "#99f0ff", "#47a8eb",
    // 41..=48: Faceted ice-crystal shards
    "#ffffff", "#d9fcff", "#85e6fa", "#3db4eb", "#1f78c2", "#18468a", "#122959", "#0b1736",
    // 49..=56: Seafoam spray arcs
    "#ffffff", "#d1f7ff", "#94def2", "#59b3d4", "#3880ab", "#265880", "#1a3c5c", "#11283d",
    // 57..=63: Ink & moon/star accents
    "#050812", "#e8fbff", "#85f4ff", "#ffe28a", "#4a6c94", "#21334d", "#99b8db",
];

const EL_SYLPH_HEX: [&str; 64] = [
    "#070b10",
    "#101a24", "#192936", "#243b4a", "#335263",
    "#13262e", "#1d3d42", "#2b5e5c", "#458a77",
    "#234a40", "#3a755a", "#5fad75", "#9ce09f",
    "#13232b", "#1e3840", "#2f5959", "#4b8277",
    "#ffffff", "#f5ffde", "#d4ff8a", "#8ff554", "#3cd963", "#1ba368", "#166b5c", "#133b42",
    "#143d45", "#1c5e61", "#26857d", "#3db59b", "#70deb4", "#b8ffe0", "#70deb4", "#2c998b",
    "#1a4033", "#2b6b45", "#48a654", "#8ce05a", "#e1ff8f", "#ffffff", "#e1ff8f", "#64c754",
    "#ffffff", "#f0ffd4", "#bfff7a", "#66db66", "#299e6b", "#1a6659", "#143d40", "#0c2429",
    "#ffffff", "#ccfad9", "#8cd9b5", "#52ad8f", "#347d6e", "#225752", "#173b3c", "#0e2328",
    "#050a0c", "#faffdb", "#b8ff75", "#ffef85", "#4d7870", "#243d3d", "#94bfb3",
];

const EL_LUMINA_HEX: [&str; 64] = [
    "#0e0914",
    "#1a1226", "#291d3b", "#3b2a54", "#523c73",
    "#2b1e36", "#422b4a", "#69405c", "#995c6e",
    "#523245", "#854d52", "#c78061", "#fad196",
    "#24172e", "#3b2640", "#5b3b54", "#85586b",
    "#ffffff", "#fffbe0", "#ffed94", "#ffd147", "#f5a01f", "#d6691c", "#9e3c21", "#661e21",
    "#4f2430", "#783536", "#a85236", "#d97e38", "#f7b54a", "#fff099", "#f7b54a", "#c46837",
    "#5c2238", "#913347", "#cc5847", "#f59642", "#ffde75", "#ffffff", "#ffde75", "#e87843",
    "#ffffff", "#fff4c9", "#ffd966", "#f59f2e", "#c95b24", "#8c3321", "#571e1b", "#331112",
    "#ffffff", "#ffedd1", "#f0caa8", "#cc9588", "#9c676c", "#6e4452", "#472b3b", "#2b1a29",
    "#0a060f", "#fff9d6", "#ffdc75", "#ffa6d4", "#7a5e78", "#3d2c42", "#c4a3b5",
];

fn build_elemental_bg(pal: &Palette, mood: u8) -> Result<IndexedCanvas, String> {
    let base = 1 + (mood.min(3) as u8) * 4;
    let mut c = IndexedCanvas::new(EL_W, EL_H, pal.clone(), 0)?;
    let w = EL_W as i32;
    let wy = EL_WATER_Y as i32;

    // Clean silky horizontal sky bands (NO dotty circles on the sky!)
    for y in 0..wy {
        let band = ((y * 3) / wy).min(2);
        let idx = if y < 14 && mood != 2 { 0 } else { base + band as u8 };
        draw_line(&mut c, 0, y, w - 1, y, idx);
    }
    // Delicate crescent moon reflected smoothly above water
    fill_circle(&mut c, 128, 22, 8, 58);
    fill_circle(&mut c, 131, 20, 7, if mood == 2 { base } else { 0 });
    // Soft distant island ridge
    for x in 0..w {
        let ridge = (wy - 11) as f32 - ((x as f32 * 0.055).sin() * 5.0 + (x as f32 * 0.12).cos() * 2.5);
        for y in ridge.round() as i32..wy {
            c.set_pixel(x, y, base + 1);
        }
    }
    // Clean shimmering horizontal water surface (Color Cycle Bank A: 25..=32!)
    for y in wy..EL_H as i32 {
        let dy = (y - wy) as f32 / (EL_H as i32 - wy) as f32;
        for x in 0..w {
            let ripple = ((x as f32 * 0.12) + y as f32 * 0.52).sin() * 0.85;
            let band = (((dy * 6.0 + ripple).abs()) as usize) % 8;
            c.set_pixel(x, y, 25 + band as u8);
        }
    }
    draw_line(&mut c, 0, wy, w - 1, wy, 30);
    // Clean tiny stars
    for i in 0..14 {
        let sx = (hash_u32(i * 19 + 11) % EL_W) as i32;
        let sy = (hash_u32(i * 29 + 5) % (wy as u32 - 22)) as i32;
        if (sx - 128).abs() > 14 || (sy - 22).abs() > 14 {
            c.set_pixel(sx, sy, if mood == 2 { 17 } else { 63 });
        }
    }
    Ok(c)
}

fn render_elemental_frame(pal: &Palette, fi: usize) -> Result<(IndexedCanvas, IndexedCanvas), String> {
    let mut vfx = IndexedCanvas::new(EL_W, EL_H, pal.clone(), 0)?;
    let mut glow = IndexedCanvas::new(EL_W, EL_H, pal.clone(), 0)?;
    let ground_y = EL_WATER_Y + 13.0;

    // F01..=F05: Floating jeweled water seed descending onto calm ripples!
    if fi <= 4 {
        let t = fi as f32 / 4.0;
        let sy = lerp(42.0, ground_y - 12.0, t * t);
        let r = lerp(4.5, 9.0, t);
        stroke_ellipse_solid(&mut glow, EL_CX, sy, r * 1.35, r * 1.35, 3.0, 21);
        draw_faceted_crystal(&mut vfx, EL_CX, sy, r * 0.72, r * 1.15, 0.0, 41, 42, 43, 44, 57);
        draw_star_flare(&mut vfx, EL_CX as i32, sy as i32, (r + 5.0) as i32, (r * 0.5) as i32, 17, 19, None);
        for k in 0..2 {
            let rr = lerp(42.0, 10.0, (t + k as f32 * 0.45) % 1.0);
            stroke_ellipse_solid(&mut vfx, EL_CX, ground_y, rr, rr * 0.22, 1.3, 34 + ((fi + k * 3) % 8) as u8);
        }
        return Ok((vfx, glow));
    }

    let k = fi - 5; // 0..=10
    let kt = k as f32 / 10.0;

    // Clean concentric perspective water ripples (razor solid lines!)
    let ring_r = lerp(24.0, 70.0, kt.powf(0.62));
    if k <= 8 {
        stroke_ellipse_solid(&mut vfx, EL_CX, ground_y, ring_r, ring_r * 0.21, lerp(2.8, 1.0, kt), if k <= 1 { 17 } else { 37 });
        stroke_ellipse_solid(&mut vfx, EL_CX, ground_y, ring_r * 0.65, ring_r * 0.14, 1.2, 50);
    }

    // Golden Sun blossoming lotus petal crown flash (F06–F07)!
    if k <= 1 {
        let br = if k == 0 { 22.0 } else { 32.0 };
        stroke_ellipse_solid(&mut glow, EL_CX, ground_y - 12.0, br * 1.35, br * 0.85, 4.0, 21);
        for p in 0..6 {
            let ang = -PI * 0.90 + p as f32 * (PI * 0.80 / 5.0);
            draw_crescent_arc(&mut vfx, EL_CX + ang.cos() * 12.0, ground_y - 10.0, br * 0.68, br * 0.95, ang + PI * 0.5, -0.7, 0.7, 4.2, 0.55, 19);
            draw_crescent_arc(&mut vfx, EL_CX + ang.cos() * 12.0, ground_y - 10.0, br * 0.68, br * 0.95, ang + PI * 0.5, -0.6, 0.6, 2.0, 0.55, 17);
        }
        draw_star_flare(&mut vfx, EL_CX as i32, (ground_y - 14.0) as i32, 34, 18, 17, 19, None);
    }

    // Continuous calligraphic 3D DOUBLE-HELIX water vortex ribbons (ZERO disconnected pills!)
    let p_h = if k <= 5 { lerp(46.0, 82.0, k as f32 / 5.0) } else { lerp(82.0, 38.0, (k - 5) as f32 / 5.0) };
    let p_w = if k <= 5 { lerp(14.0, 25.0, k as f32 / 5.0) } else { lerp(24.0, 4.0, (k - 5) as f32 / 5.0) };
    let alpha_ok = k <= 9;

    // 1. Rear-side continuous tapered ribbon segments (darker back-face depth!)
    if alpha_ok {
        let samples = 36usize;
        for arm in 0..2 {
            let arm_off = arm as f32 * PI;
            let mut seg = Vec::new();
            for s in 0..=samples {
                let h_rel = s as f32 / samples as f32;
                let hw = p_w * (0.48 + h_rel * 0.58);
                let theta = h_rel * 7.8 - fi as f32 * 0.78 + arm_off;
                if theta.cos() <= 0.05 {
                    let rx = EL_CX + theta.sin() * hw;
                    let ry = ground_y - h_rel * p_h;
                    let w = (1.6 + 1.8 * (h_rel * PI).sin()).max(0.7);
                    seg.push((rx, ry, w));
                } else if seg.len() >= 2 {
                    draw_tapered_ribbon(&mut vfx, &seg, 34);
                    seg.clear();
                } else {
                    seg.clear();
                }
            }
            if seg.len() >= 2 {
                draw_tapered_ribbon(&mut vfx, &seg, 34);
            }
        }

        // 2. Smooth translucent vertical glowing spire + razor-bright tapered spear core!
        let core_w = (12.0 * (1.0 - kt * 0.65)).max(1.5);
        fill_rect(&mut glow, (EL_CX - core_w * 1.4).round() as i32, (ground_y - p_h).round() as i32, (core_w * 2.8).round() as i32, p_h.round() as i32, 21);
        draw_tapered_ribbon(
            &mut vfx,
            &[
                (EL_CX, ground_y + 1.0, core_w * 0.75),
                (EL_CX, ground_y - p_h * 0.55, core_w * 0.52),
                (EL_CX, ground_y - p_h - 4.0, 0.3),
            ],
            19,
        );
        draw_tapered_ribbon(
            &mut vfx,
            &[
                (EL_CX, ground_y + 1.0, core_w * 0.42),
                (EL_CX, ground_y - p_h * 0.50, core_w * 0.28),
                (EL_CX, ground_y - p_h, 0.2),
            ],
            17,
        );

        // 3. Front-side continuous glowing Cycle Bank B ribbon wrapping cleanly IN FRONT of core!
        for arm in 0..2 {
            let arm_off = arm as f32 * PI;
            let mut seg = Vec::new();
            for s in 0..=samples {
                let h_rel = s as f32 / samples as f32;
                let hw = p_w * (0.48 + h_rel * 0.58);
                let theta = h_rel * 7.8 - fi as f32 * 0.78 + arm_off;
                if theta.cos() >= -0.05 {
                    let rx = EL_CX + theta.sin() * hw;
                    let ry = ground_y - h_rel * p_h;
                    let w = (2.4 + 2.4 * (h_rel * PI).sin()) * (1.0 - kt * 0.45);
                    seg.push((rx, ry, w.max(0.8)));
                } else if seg.len() >= 2 {
                    draw_tapered_ribbon(&mut vfx, &seg, if arm == 0 { 36 } else { 37 });
                    let hi: Vec<_> = seg.iter().map(|&(x, y, w)| (x, y - 0.6, w * 0.45)).collect();
                    draw_tapered_ribbon(&mut vfx, &hi, 38);
                    seg.clear();
                } else {
                    seg.clear();
                }
            }
            if seg.len() >= 2 {
                draw_tapered_ribbon(&mut vfx, &seg, if arm == 0 { 36 } else { 37 });
                let hi: Vec<_> = seg.iter().map(|&(x, y, w)| (x, y - 0.6, w * 0.45)).collect();
                draw_tapered_ribbon(&mut vfx, &hi, 38);
            }
        }
    }

    // 4. Sculpted 4-plane faceted floating ice crystals orbiting smoothly in depth order!
    if k <= 8 {
        for i in 0..5 {
            let ang = fi as f32 * 0.42 + i as f32 * (TAU / 5.0);
            let orb_r = lerp(24.0, 44.0, kt.powf(0.58));
            let cx = EL_CX + ang.cos() * orb_r;
            let cy = ground_y - 24.0 - (i as f32 * 8.5) + ang.sin() * 8.5;
            let sc = 0.78 + (ang.sin() * 0.5 + 0.5) * 0.42;
            draw_faceted_crystal(&mut vfx, cx, cy, 4.2 * sc, 7.2 * sc, ang.cos() * 0.25, 41, 42, 43, 45, 57);
        }
    }

    // 5. Graceful 12-point Bezier seafoam splash wings curving left & right at water contact!
    if k <= 6 {
        let st = k as f32 / 6.0;
        for side in [-1.0f32, 1.0] {
            let p0 = (EL_CX + side * 8.0, ground_y + 1.0);
            let p1 = (EL_CX + side * (22.0 + st * 14.0), ground_y - lerp(28.0, 12.0, st));
            let p2 = (EL_CX + side * (36.0 + st * 22.0), ground_y - 1.0);
            let mut nodes = Vec::with_capacity(12);
            for j in 0..12 {
                let u = j as f32 / 11.0;
                let iu = 1.0 - u;
                let bx = iu * iu * p0.0 + 2.0 * iu * u * p1.0 + u * u * p2.0;
                let by = iu * iu * p0.1 + 2.0 * iu * u * p1.1 + u * u * p2.1;
                let hw = (u * PI).sin().max(0.0).powf(0.65) * lerp(3.2, 0.9, st);
                nodes.push((bx, by, hw.max(0.2)));
            }
            draw_tapered_ribbon(&mut vfx, &nodes, 50);
            let crest: Vec<_> = nodes.iter().map(|&(x, y, w)| (x, y - 0.8, w * 0.5)).collect();
            draw_tapered_ribbon(&mut vfx, &crest, 49);
        }
    }

    // 6. Clean diamond starlight sparkles around the crown!
    for i in 0..5 {
        let sx = (EL_CX + (i as f32 - 2.0) * 16.0 + (fi as f32 * 1.3 + i as f32).sin() * 5.0).round() as i32;
        let sy = (ground_y - 32.0 - (fi as f32 * 3.5 + i as f32 * 11.0) % 44.0).round() as i32;
        if (fi + i) % 2 == 0 {
            draw_star_flare(&mut vfx, sx, sy, 2, 0, 17, 42, None);
        }
    }
    Ok((vfx, glow))
}

// ===========================================================================
// STAGE 5: Volcanic Coastal Breach & Chunky Rolling Soot
// (Breath of Fire IV + In the Hunt + Battle Garegga / DoDonPachi)
// 144x112, 16 keyframes — SNK-grade depth-sorted chunky cloudlets, magma tongues & glassy bubbles!
// ===========================================================================

const TB_W: u32 = 144;
const TB_H: u32 = 112;
const TB_SHELF_Y: f32 = 76.0;
const TB_WATER_Y: f32 = 90.0;
const TB_CX: f32 = 72.0;

const TB_HEX: [&str; 64] = [
    // Tier 1 BG (0..=11): clean dark slate/indigo coast
    "#0a0d17", "#101624", "#172033", "#1f2a42", "#283652", "#344463",
    "#0b1a29", "#102538", "#163147", "#1e3e59", "#284f6e", "#141a29",
    // Tier 2 Cool Rolling Ash & Heavy Soot Cloudlets (12..=21) — SNK-crisp plum-slate!
    "#e0dae8", "#bdb5c9", "#9186a1", "#695f7a", "#473f57", "#2e283b", "#1c1724", "#3d3545", "#574c61", "#756782",
    // Tier 2 Fractured Basalt Slabs & Earth (22..=31)
    "#2e2524", "#453733", "#5e4b42", "#7a6152", "#967966", "#353c4a", "#495263", "#606a7d", "#7a8599", "#241d1c",
    // Tier 2 Steel Shrapnel & Warm-Lit Basalt/Water Transition Tones (32..=39)
    "#3d4554", "#545f70", "#707a8a", "#8d97a8", "#6b4736", "#8c5738", "#b36e3b", "#402c2c",
    // Tier 3 Blazing Volcanic Magma & Fire Tongues (40..=47)
    "#ffffff", "#fff2a3", "#ffd447", "#ff9b1f", "#f04e18", "#bf1f2b", "#75172d", "#ffeb85",
    // Tier 3 Glassy Specular Bubbles & Water Spray (48..=53)
    "#ffffff", "#c4f9ff", "#6de6fa", "#2cb2d9", "#1c78a6", "#11496e",
    // Tier 3 Crisp Molten Plasma Orbs (elegant DDP readability!) (54..=59)
    "#ffffff", "#ffe8a6", "#ff8fd6", "#ff3db0", "#9ef9ff", "#36e6ff",
    // Ink & chasm void (60..=63)
    "#08060c", "#140f17", "#261c24", "#99241b",
];

fn build_terrain_bg(pal: &Palette) -> Result<IndexedCanvas, String> {
    let mut c = IndexedCanvas::new(TB_W, TB_H, pal.clone(), 0)?;
    let w = TB_W as i32;
    let sy = TB_SHELF_Y as i32;
    let wy = TB_WATER_Y as i32;

    // 1. Smooth Bayer8x8 dithered nocturnal sky + horizon haze!
    let sky_ramp = [0u8, 1, 2, 3];
    for y in 0..sy {
        let t = (y as f32 / sy as f32).powf(1.2);
        for x in 0..w {
            c.set_pixel(x, y, dither_ramp_pixel(x as u32, y as u32, t, &sky_ramp, OrderedMatrix::Bayer8x8));
        }
    }
    // Layered distant silhouetted coastal ridge & industrial stacks
    for &(bx, bw, bh) in &[(2, 22, 18), (22, 12, 11), (112, 14, 15), (124, 20, 24)] {
        fill_rect(&mut c, bx, sy - bh, bw, bh, 2);
        draw_line(&mut c, bx, sy - bh, bx + bw - 1, sy - bh, 3);
    }

    // 2. Textured fractured basalt cliff deck (`y=sy..wy`) with beveled top lip & stone strata!
    let stone_ramp = [0u8, 2, 3, 4, 5];
    for y in sy..wy {
        let depth = (y - sy) as f32 / (wy - sy).max(1) as f32;
        for x in 0..w {
            let n = fbm2(x as f32 * 0.14, y as f32 * 0.28, 211);
            if y == sy {
                c.set_pixel(x, y, if n > 0.45 { 5 } else { 4 });
                continue;
            }
            // Subtle vertical rock fissures & horizontal shelf stratification
            let crack = (x + ((n * 6.0) as i32)) % 23 == 0 && y > sy + 1 && y < wy - 2;
            if crack {
                c.set_pixel(x, y, 61);
                continue;
            }
            let strata = if (y - sy) == 6 { -0.22 } else { 0.0 };
            let val = clamp01(0.72 - depth * 0.42 + (n - 0.5) * 0.42 + strata);
            c.set_pixel(x, y, dither_ramp_pixel(x as u32, y as u32, val, &stone_ramp, OrderedMatrix::Bayer4x4));
        }
    }
    // Wet cliff-to-water overhang shadow
    draw_line(&mut c, 0, wy - 1, w - 1, wy - 1, 61);

    // 3. Smooth Bayer8x8 ocean depth gradient + organic surface ripple dashes!
    let water_ramp = [6u8, 7, 8, 9, 10];
    for y in wy..TB_H as i32 {
        let depth = (y - wy) as f32 / (TB_H as i32 - wy).max(1) as f32;
        for x in 0..w {
            let rip = ((x as f32 * 0.19) + y as f32 * 0.85).sin() * 0.5 + 0.5;
            let wave = smooth_noise(x as f32 * 0.11, y as f32 * 0.45, 509);
            let t = clamp01(0.92 - depth * 0.88 + (rip - 0.5) * 0.18 + (wave - 0.5) * 0.18);
            c.set_pixel(x, y, dither_ramp_pixel(x as u32, y as u32, t, &water_ramp, OrderedMatrix::Bayer8x8));
        }
    }
    // Crisp shoreline white-aqua foam shimmer flecks
    for x in 0..w {
        if hash2(x / 3, 1, 709) > 0.42 {
            c.set_pixel(x, wy, if hash2(x, 2, 709) > 0.6 { 50 } else { 10 });
        }
    }
    Ok(c)
}

fn terrain_smoke_puffs() -> Vec<SmokePuff> {
    // Individually choreographed SNK-grade rolling ash/soot cloudlets (NOT a single giant amoeba!)
    vec![
        // Layer 0 rear column
        SmokePuff { layer: 0, x0: 70.0, y0: 54.0, vx:  -3.0, vy: -32.0, curl_x: -4.0, curl_y: -8.0, r_max: 14.0, delay: 0.14, life: 0.78, squash_y: 0.94, hollow_ang:  2.2, seed: 101 },
        SmokePuff { layer: 0, x0: 84.0, y0: 58.0, vx:  18.0, vy: -28.0, curl_x:  7.0, curl_y: -6.0, r_max: 12.5, delay: 0.17, life: 0.74, squash_y: 0.92, hollow_ang:  0.8, seed: 102 },
        SmokePuff { layer: 0, x0: 56.0, y0: 60.0, vx: -18.0, vy: -22.0, curl_x: -7.0, curl_y: -5.0, r_max: 11.5, delay: 0.19, life: 0.70, squash_y: 0.88, hollow_ang:  2.4, seed: 103 },
        // Layer 1 midground rolling billows
        SmokePuff { layer: 1, x0: 62.0, y0: 58.0, vx: -13.0, vy: -26.0, curl_x: -5.0, curl_y: -7.0, r_max: 11.5, delay: 0.25, life: 0.68, squash_y: 0.92, hollow_ang:  2.0, seed: 201 },
        SmokePuff { layer: 1, x0: 82.0, y0: 62.0, vx:  15.0, vy: -22.0, curl_x:  6.0, curl_y: -5.0, r_max: 11.0, delay: 0.27, life: 0.65, squash_y: 0.90, hollow_ang:  1.1, seed: 202 },
        SmokePuff { layer: 1, x0: 74.0, y0: 42.0, vx:   6.0, vy: -24.0, curl_x:  5.0, curl_y: -8.0, r_max: 10.5, delay: 0.30, life: 0.60, squash_y: 0.95, hollow_ang:  1.5, seed: 203 },
        // Layer 2 foreground puffs & detached wisps
        SmokePuff { layer: 2, x0: 65.0, y0: 68.0, vx:  -8.0, vy: -14.0, curl_x: -3.0, curl_y: -4.0, r_max:  9.5, delay: 0.32, life: 0.60, squash_y: 0.84, hollow_ang:  1.9, seed: 301 },
        SmokePuff { layer: 2, x0: 79.0, y0: 68.0, vx:  10.0, vy: -13.0, curl_x:  3.0, curl_y: -4.0, r_max:  9.0, delay: 0.34, life: 0.56, squash_y: 0.84, hollow_ang:  1.2, seed: 302 },
        SmokePuff { layer: 2, x0: 92.0, y0: 40.0, vx:  18.0, vy: -20.0, curl_x:  8.0, curl_y: -6.0, r_max:  6.8, delay: 0.33, life: 0.48, squash_y: 0.94, hollow_ang:  0.9, seed: 303 },
        // Layer 3 trim ground-hugging basalt dust skirt!
        SmokePuff { layer: 3, x0: 50.0, y0: 77.0, vx: -20.0, vy:  -2.0, curl_x: -4.0, curl_y: -2.0, r_max:  9.0, delay: 0.08, life: 0.68, squash_y: 0.48, hollow_ang:  2.6, seed: 401 },
        SmokePuff { layer: 3, x0: 94.0, y0: 77.0, vx:  22.0, vy:  -2.5, curl_x:  5.0, curl_y: -2.0, r_max:  9.6, delay: 0.09, life: 0.70, squash_y: 0.48, hollow_ang:  0.5, seed: 402 },
    ]
}

fn render_terrain_frame(pal: &Palette, fi: usize) -> Result<(IndexedCanvas, IndexedCanvas), String> {
    let mut vfx = IndexedCanvas::new(TB_W, TB_H, pal.clone(), 0)?;
    let glow = IndexedCanvas::new(TB_W, TB_H, pal.clone(), 0)?;
    let sy = TB_SHELF_Y;
    let wy = TB_WATER_Y;
    let t = fi as f32 / 15.0;

    // 1. Chiseled BoF IV basalt fissure canyon (dark recessed trench + beveled rock lip + tapered magma veins!)
    let grow = clamp01((fi as f32 + 0.6) / 2.8);
    let cool = clamp01((fi as f32 - 6.0) / 8.0);
    let branches = [
        [(TB_CX, sy + 3.0), (TB_CX - 14.0, sy + 6.0), (TB_CX - 30.0, sy + 3.0), (TB_CX - 46.0, sy + 7.5)],
        [(TB_CX, sy + 3.0), (TB_CX + 12.0, sy + 7.0), (TB_CX + 28.0, sy + 3.5), (TB_CX + 44.0, sy + 8.5)],
        [(TB_CX - 4.0, sy + 4.0), (TB_CX - 16.0, sy + 10.5), (TB_CX - 28.0, sy + 11.5), (TB_CX - 34.0, wy - 2.0)],
    ];
    for (bi, br) in branches.iter().enumerate() {
        let max_seg = (grow * 3.0).ceil() as usize;
        for si in 0..max_seg.min(3) {
            let st = (grow * 3.0 - si as f32).clamp(0.0, 1.0);
            let ax = br[si].0;
            let ay = br[si].1;
            let bx = lerp(ax, br[si + 1].0, st);
            let by = lerp(ay, br[si + 1].1, st);
            let w_trench = (2.6 - si as f32 * 0.55 - if bi == 2 { 0.4 } else { 0.0 }).max(0.8);
            // Dark recessed chasm + warm-lit beveled rock shelf directly flanking the crack!
            draw_streak(&mut vfx, ax, ay + 1.0, bx, by + 1.0, w_trench + 0.7, (w_trench * 0.7).max(0.6), 28);
            draw_streak(&mut vfx, ax, ay, bx, by, w_trench, (w_trench * 0.65).max(0.5), 60);
            // Tapered glowing magma seam recessed inside the chasm
            let mc_edge = if cool < 0.45 { 44 } else { 63 };
            let mc_core = if cool < 0.30 { 41 } else if cool < 0.62 { 42 } else { 45 };
            draw_streak(&mut vfx, ax, ay, bx, by, (w_trench * 0.55).max(0.5), 0.3, mc_edge);
            if si <= 1 && cool < 0.78 {
                draw_line(&mut vfx, ax.round() as i32, ay.round() as i32, bx.round() as i32, by.round() as i32, mc_core);
            }
        }
    }
    // Glowing molten magma crater throat nestled cleanly at the breach center
    if fi >= 2 {
        let lift = clamp01((fi as f32 - 1.5) / 2.5) * (1.0 - clamp01((fi as f32 - 9.0) / 5.0) * 0.55);
        fill_ellipse_idx(&mut vfx, TB_CX, sy + 2.0, 12.0 * lift + 3.0, 3.0, if cool < 0.5 { 43 } else { 45 });
        fill_ellipse_idx(&mut vfx, TB_CX, sy + 2.0, 7.0 * lift + 1.0, 1.8, if cool < 0.4 { 40 } else { 42 });
        // Shaded beveled basalt slabs pried upward left & right
        fill_polygon(&mut vfx, &[(TB_CX as i32 - 20, sy as i32 + 4), (TB_CX as i32 - 7, sy as i32 + 4), (TB_CX as i32 - 11, (sy - 6.0 * lift) as i32), (TB_CX as i32 - 23, (sy - 1.0 * lift) as i32)], 27);
        fill_polygon(&mut vfx, &[(TB_CX as i32 - 18, sy as i32 + 2), (TB_CX as i32 - 10, sy as i32 + 2), (TB_CX as i32 - 12, (sy - 5.0 * lift) as i32), (TB_CX as i32 - 20, (sy - 1.0 * lift) as i32)], 29);
        fill_polygon(&mut vfx, &[(TB_CX as i32 + 7, sy as i32 + 4), (TB_CX as i32 + 21, sy as i32 + 4), (TB_CX as i32 + 24, (sy - 1.0 * lift) as i32), (TB_CX as i32 + 12, (sy - 6.0 * lift) as i32)], 27);
        fill_polygon(&mut vfx, &[(TB_CX as i32 + 10, sy as i32 + 2), (TB_CX as i32 + 19, sy as i32 + 2), (TB_CX as i32 + 20, (sy - 1.0 * lift) as i32), (TB_CX as i32 + 13, (sy - 5.0 * lift) as i32)], 29);
        draw_line(&mut vfx, TB_CX as i32 - 11, (sy - 6.0 * lift) as i32, TB_CX as i32 - 7, sy as i32 + 4, 43);
        draw_line(&mut vfx, TB_CX as i32 + 12, (sy - 6.0 * lift) as i32, TB_CX as i32 + 7, sy as i32 + 4, 43);
    }

    let fire_heat = if fi >= 2 && fi <= 8 { lerp(1.0, 0.25, (fi - 2) as f32 / 6.0) } else { 0.0 };
    let puffs = terrain_smoke_puffs();

    // 2. Depth-sorted Layer 0 rear smoke cloudlets!
    for p in puffs.iter().filter(|p| p.layer == 0) {
        paint_chunky_smoke_puff(&mut vfx, p, t, fi, TB_CX, 50.0, sy + 2.0, &[12, 13, 14, 15, 16, 17], 60, Some((44, 45, TB_CX, sy - 10.0, fire_heat)));
    }

    // 3. Domain-warped upward-advected roaring volcanic fire! (ZERO triangular laser spikes!)
    if fi >= 2 && fi <= 8 {
        let u = (fi - 2) as f32 / 6.0;
        let reach = if u < 0.25 { lerp(0.62, 1.06, (u / 0.25).max(0.0).powf(0.55)) } else { lerp(1.06, 0.36, (u - 0.25) / 0.75) };
        let rx = lerp(24.0, 14.0, u) * reach.min(1.05);
        let fh = 48.0 * reach;
        let sway = (fi as f32 * 1.1).sin() * 5.0;
        let white_s = lerp(0.95, 0.72, u);
        render_advected_fire(&mut vfx, TB_CX, sy + 2.0, rx, fh, fi as f32 * 0.58, 607, &[45, 44, 43, 42, 41, 40], white_s, sway);
        // Tiny rising hot embers peeling naturally above the roaring flames
        if fi >= 3 {
            for k in 0..5 {
                let side = if k % 2 == 0 { 1.0 } else { -1.0 };
                let ex = (TB_CX + side * (8.0 + u * 20.0) + (k as f32 - 2.0) * 4.5).round() as i32;
                let ey = (sy - (16.0 + u * 34.0 + k as f32 * 6.0)).round() as i32;
                vfx.set_pixel(ex, ey, if k % 2 == 0 { 41 } else { 43 });
            }
        }
    }

    // 4. Depth-sorted Layer 1, 2, 3 rolling cloudlets — ALL catch fiery rim bounce (NO flat brown potatoes!)
    for layer in [1u8, 2, 3] {
        let ramp = if layer == 3 { [26, 25, 24, 23, 22, 31] } else { [12, 13, 14, 15, 16, 17] };
        let bnc = if layer == 3 {
            Some((43, 37, TB_CX, sy - 6.0, fire_heat * 1.15))
        } else {
            Some((44, 45, TB_CX, sy - 10.0, fire_heat))
        };
        for p in puffs.iter().filter(|p| p.layer == layer) {
            paint_chunky_smoke_puff(&mut vfx, p, t, fi, TB_CX, 50.0, sy + 2.0, &ramp, 60, bnc);
        }
    }

    // 5. Tumbling angular basalt rock slabs & tapered hot embers!
    if fi >= 2 && fi <= 13 {
        let rock_pts = [(-4.0f32, -2.5), (3.5, -3.5), (5.0, 2.0), (-2.5, 3.5)];
        for i in 0..8 {
            let seed = 919 + i as u32 * 17;
            let dt = (fi as f32 - 2.0) * 0.13;
            let vx = (hash2(i, 1, seed) * 2.0 - 1.0) * 42.0;
            let vy = -38.0 - hash2(i, 2, seed) * 32.0;
            let bx = TB_CX + vx * dt;
            let by = (sy + 1.0) + vy * dt + 0.5 * 78.0 * dt * dt;
            if by > TB_H as f32 - 3.0 {
                continue;
            }
            if i % 2 == 0 {
                draw_rot_poly(&mut vfx, bx, by, &rock_pts, dt * 6.0 + i as f32, 0.72, 28);
                draw_rot_poly(&mut vfx, bx - 0.8, by - 0.8, &[(-3.0, -2.0), (2.2, -2.4), (0.8, 0.4), (-1.8, 0.8)], dt * 6.0 + i as f32, 0.72, 30);
            } else {
                // Crisp glowing molten ember with tapered trailing streak!
                let ex = bx - vx * 0.05;
                let ey = by - (vy + 78.0 * dt) * 0.05;
                draw_streak(&mut vfx, ex, ey, bx, by, 0.2, 1.3, 43);
                vfx.set_pixel(bx.round() as i32, by.round() as i32, 40);
            }
        }
    }

    // 6. Billowing pixel-art seafoam splash fans & scattered droplets (ZERO stiff 2px wire arcs!)
    if fi >= 3 && fi <= 11 {
        let st = (fi - 3) as f32 / 8.0;
        let fade = 1.0 - st;
        for side in [-1.0f32, 1.0] {
            // Ragged churning white/aqua seafoam crest hugging the waterline seam!
            let base_x = TB_CX + side * (22.0 + st * 14.0);
            for k in 0..5 {
                let fx = base_x + side * (k as f32 - 2.0) * 4.4;
                let fy = wy - (1.0 - (k as f32 - 2.0).abs() * 0.32) * (2.8 * fade + 0.8);
                let fr = (2.6 * fade + 0.8 - (k % 2) as f32 * 0.4).max(0.9);
                let x0 = (fx - fr * 1.4).floor() as i32;
                let x1 = (fx + fr * 1.4).ceil() as i32;
                let y0 = (fy - fr * 0.9).floor() as i32;
                let y1 = (fy + fr * 0.8).ceil().min(wy + 1.0) as i32;
                for yy in y0..=y1 {
                    for xx in x0..=x1 {
                        let dx = (xx as f32 + 0.5 - fx) / (fr * 1.35);
                        let dy = (yy as f32 + 0.5 - fy) / (fr * 0.9);
                        let n = fbm2(xx as f32 * 0.32 + fi as f32 * 0.4, yy as f32 * 0.38, 719);
                        if dx * dx + dy * dy + (n - 0.5) * 0.65 <= 1.0 {
                            let fc = if dy < -0.25 && n > 0.42 {
                                48
                            } else if dy < 0.15 {
                                49
                            } else if bayer4(xx, yy) < 0.55 {
                                50
                            } else {
                                51
                            };
                            vfx.set_pixel(xx, yy, fc);
                        }
                    }
                }
            }
            // Scattered arcing water droplets & spray beads shooting outward organically!
            for d in 0..10 {
                let seed = 881 + d as u32 * 13 + if side > 0.0 { 100 } else { 0 };
                let spd_x = 12.0 + hash2(d, 1, seed) * 28.0;
                let spd_y = -18.0 - hash2(d, 2, seed) * 26.0;
                let dt = st * 1.15;
                let dx = TB_CX + side * (16.0 + spd_x * dt);
                let dy = wy + spd_y * dt + 0.5 * 54.0 * dt * dt;
                if dy <= wy + 1.5 && dy > sy - 16.0 {
                    let c = if d % 3 == 0 { 48 } else if d % 2 == 0 { 49 } else { 50 };
                    let xi = dx.round() as i32;
                    let yi = dy.round() as i32;
                    vfx.set_pixel(xi, yi, c);
                    if d % 4 == 0 && fade > 0.35 {
                        vfx.set_pixel(xi, yi + 1, 51);
                    }
                }
            }
        }
    }
    let bcount = if fi >= 3 && fi <= 12 { 13 } else { 6 };
    for i in 0..bcount {
        let seed = 421 + i as u32 * 23;
        let life = (fi as f32 * 0.12 + hash2(i, 1, seed)) % 1.0;
        let bx = (18.0 + hash2(i, 2, seed) * (TB_W as f32 - 36.0)) + (life * TAU + i as f32).sin() * 2.0;
        let by = (TB_H as f32 - 3.0) - life * 19.0;
        let r = if i % 4 == 0 { 4 } else if i % 3 == 0 { 3 } else { 2 };
        if by >= wy {
            draw_bubble(&mut vfx, bx.round() as i32, by.round() as i32, r, 53, 51, 49, 48);
        }
    }

    // 7. Elegant Tier-3 sparkling starlight hazard flares popping cleanly over cool ash!
    if fi >= 5 && fi <= 11 {
        let ht = (fi - 5) as f32 / 6.0;
        for i in 0..3 {
            let ang = -PI * 0.78 + i as f32 * (PI * 0.56 / 2.0);
            let d = lerp(12.0, 34.0, ht);
            let hx = (TB_CX + ang.cos() * d).round() as i32;
            let hy = (sy - 18.0 + ang.sin() * d * 0.75).round() as i32;
            draw_star_flare(&mut vfx, hx, hy, if fi % 2 == 0 { 4 } else { 3 }, 2, 54, if i % 2 == 0 { 57 } else { 59 }, None);
        }
    }

    Ok((vfx, glow))
}

// ===========================================================================
// STAGE 6: Braided Hyper Plasma Cannon & Impact Cone
// (Gunstar Heroes / Alien Soldier MD + Mega Man Zero)
// 160x96, 14 keyframes — Clean hangar, braided dual-helix beam, sweeping blast cone!
// ===========================================================================

const TL_W: u32 = 160;
const TL_H: u32 = 96;
const TL_BEAM_Y: f32 = 48.0;
const TL_MUZZLE_X: f32 = 24.0;
const TL_TARGET_X: f32 = 128.0;

const TL_NEON_HEX: [&str; 64] = [
    "#060712",
    "#0b0e1e", "#12172e", "#1b2242", "#262f57", "#344070", "#46558c",
    "#191b2b", "#292d42", "#3e435e", "#596080", "#7a82a3",
    // Laser Core Cyan-White
    "#ffffff", "#e5ffff", "#99fbff", "#38eeff", "#0ac7f5", "#098be0", "#1150b8", "#1a2880", "#1b1652", "#120e33", "#0a081f", "#060512",
    // Electric Magenta Braided Ribbon & Impact Cone
    "#fff0fb", "#ff9ee8", "#ff3dce", "#d4129c", "#940d73", "#630a52", "#400838", "#290624", "#1a0418", "#10030f",
    // Arcade Gold/Orange Star Blasts
    "#ffffff", "#fff2a6", "#ffcf38", "#ff8b1c", "#eb461a", "#b81d2b", "#7d1633", "#521233", "#361029", "#240b1f", "#5e4e6e", "#362b42",
    // Boss core plates + 1t white flash
    "#f2f5ff", "#c4cbe0", "#8d96b0", "#5d6580", "#3b4259", "#23293b", "#131724", "#ffffff",
    // Crisp spark needles
    "#ffffff", "#9efbff", "#ff94e3", "#ffea70", "#59c4ff", "#ff4fc7",
    // Ink
    "#04030a", "#ffd12e", "#18141f", "#524121",
];

const TL_SOLAR_HEX: [&str; 64] = [
    "#0a060e",
    "#120b1a", "#1c1226", "#291a36", "#382447", "#4a305c", "#614075",
    "#1f1724", "#302336", "#45344d", "#5e4966", "#7a6282",
    "#ffffff", "#fffbe0", "#ffea91", "#ffd038", "#ff9f1a", "#eb6817", "#c2371d", "#8a1b24", "#591022", "#360a1a", "#210612", "#12030b",
    "#fff0f5", "#ff9ec2", "#ff457f", "#d41957", "#961142", "#630d31", "#400923", "#290618", "#1a0411", "#10020a",
    "#f2ffff", "#b5fff6", "#5ef2e6", "#21cad9", "#1291bd", "#125d94", "#143866", "#132245", "#0f172e", "#0a0e1f", "#4c5c70", "#293342",
    "#fff7ed", "#d9c9bd", "#a39187", "#70605a", "#473b3a", "#2b2324", "#1a1416", "#ffffff",
    "#ffffff", "#ffeb8a", "#ff8ab5", "#7af7eb", "#ffa142", "#3bd9ed",
    "#080408", "#ffd447", "#1f1714", "#6b4715",
];

const TL_LIME_HEX: [&str; 64] = [
    "#060a0e",
    "#0c131c", "#131e2b", "#1b2a3b", "#24394f", "#304b66", "#406180",
    "#182124", "#263338", "#394a52", "#50666e", "#6c858f",
    "#ffffff", "#f2ffdb", "#ceff85", "#86f547", "#36db54", "#14ad60", "#107a5c", "#124d4f", "#122f38", "#0d1f26", "#09141a", "#050c10",
    "#eef8ff", "#9cd8ff", "#42aaff", "#1676d9", "#134ca6", "#133075", "#112052", "#0c1538", "#080e24", "#050917",
    "#fffef0", "#ffea99", "#ffc638", "#ff811a", "#e83f1c", "#b01e2f", "#731632", "#4a112b", "#300d21", "#1f0817", "#525866", "#2c313d",
    "#edf7f2", "#bad1c9", "#819e96", "#546e69", "#364a48", "#212e2e", "#131c1c", "#ffffff",
    "#ffffff", "#ccff85", "#70c9ff", "#ffd459", "#4ef295", "#4ca0ff",
    "#040808", "#a8ff47", "#141c17", "#3c6618",
];

fn build_treasure_bg(pal: &Palette) -> Result<IndexedCanvas, String> {
    let mut c = IndexedCanvas::new(TL_W, TL_H, pal.clone(), 0)?;
    let w = TL_W as i32;
    let h = TL_H as i32;
    // Ultra-clean deep space hangar backdrop (ZERO loud hazard bars crowding the beam!)
    for y in 0..h {
        let idx = if y < 12 || y > h - 12 { 1 } else { 0 };
        draw_line(&mut c, 0, y, w - 1, y, idx);
    }
    draw_line(&mut c, 0, 12, w - 1, 12, 3);
    draw_line(&mut c, 0, h - 13, w - 1, h - 13, 3);
    for x in (20..w).step_by(36) {
        draw_line(&mut c, x, 13, x, h - 14, 1);
    }
    // Sleek armored railgun emitter on left!
    fill_polygon(&mut c, &[(0, 28), (12, 32), (22, 38), (22, 58), (12, 64), (0, 68)], 8);
    fill_polygon(&mut c, &[(0, 34), (11, 36), (20, 41), (20, 47), (0, 47)], 10);
    fill_rect(&mut c, 19, 40, 5, 16, 11);
    draw_line(&mut c, 0, 34, 20, 41, 14);
    fill_rect(&mut c, 5, 44, 10, 8, 15);
    Ok(c)
}

fn render_treasure_target(pal: &Palette, fi: usize) -> Result<IndexedCanvas, String> {
    let mut t = IndexedCanvas::new(TL_W, TL_H, pal.clone(), 0)?;
    let white_flash = fi == 3 || fi == 6 || fi == 9;
    let shake = if fi >= 3 && fi <= 10 { if fi % 2 == 0 { 2 } else { -2 } } else { 0 };
    let bx = TL_TARGET_X as i32 + shake;
    let by = TL_BEAM_Y as i32;
    let c_dark = if white_flash { 53 } else { 51 };
    let c_mid = if white_flash { 53 } else { 49 };
    let c_hi = if white_flash { 53 } else { 47 };
    let c_edge = if white_flash { 53 } else { 46 };
    // Sleek beveled sci-fi armored boss core!
    fill_polygon(&mut t, &[(bx, by - 30), (bx + 24, by - 24), (bx + 28, by - 10), (bx + 28, by + 10), (bx + 24, by + 24), (bx, by + 30), (bx - 9, by + 15), (bx - 9, by - 15)], c_mid);
    fill_polygon(&mut t, &[(bx + 4, by - 24), (bx + 22, by - 18), (bx + 22, by + 18), (bx + 4, by + 24)], c_dark);
    fill_polygon(&mut t, &[(bx - 7, by - 12), (bx + 7, by - 16), (bx + 7, by + 16), (bx - 7, by + 12)], c_hi);
    draw_line(&mut t, bx - 7, by - 12, bx + 7, by - 16, c_edge);
    draw_line(&mut t, bx, by - 30, bx + 24, by - 24, c_edge);
    // Glowing diamond iris core
    draw_faceted_crystal(&mut t, (bx + 4) as f32, by as f32, 6.0, 9.0, 0.0, if white_flash { 53 } else { 24 }, if white_flash { 53 } else { 25 }, if white_flash { 53 } else { 26 }, if white_flash { 53 } else { 28 }, 60);
    apply_sel_out_if(&mut t, 60, 0, |p| (46..=53).contains(&p) || (24..=28).contains(&p));
    Ok(t)
}

fn render_treasure_frame(pal: &Palette, fi: usize) -> Result<(IndexedCanvas, IndexedCanvas), String> {
    let mut vfx = IndexedCanvas::new(TL_W, TL_H, pal.clone(), 0)?;
    let mut glow = IndexedCanvas::new(TL_W, TL_H, pal.clone(), 0)?;

    // F01..=F03: Charge gather with crisp converging crescents & pilot hairline!
    if fi <= 2 {
        let ct = fi as f32 / 2.0;
        let r = lerp(16.0, 6.0, ct);
        fill_ellipse_idx(&mut glow, TL_MUZZLE_X, TL_BEAM_Y, r * 1.4, r * 1.4, 18);
        for k in 0..3 {
            let a = k as f32 * (TAU / 3.0) + fi as f32 * 0.9;
            draw_crescent_arc(&mut vfx, TL_MUZZLE_X, TL_BEAM_Y, r, r, 0.0, a, a + 1.2, 1.8, 0.75, 15);
        }
        draw_star_flare(&mut vfx, TL_MUZZLE_X as i32, TL_BEAM_Y as i32, lerp(6.0, 14.0, ct) as i32, 5, 12, 15, None);
        // Pilot laser lock-on beam
        draw_line(&mut vfx, TL_MUZZLE_X as i32 + 4, TL_BEAM_Y as i32, TL_TARGET_X as i32 - 8, TL_BEAM_Y as i32, if fi == 2 { 12 } else { 14 });
        return Ok((vfx, glow));
    }

    // F04..=F10: Hyper-crisp braided plasma beam (ZERO stiff sausage!)
    let active = fi <= 9;
    let taper = [1.0, 1.18, 1.12, 1.05, 0.88, 0.62, 0.34][fi.saturating_sub(3).min(6)];
    if active {
        let x0 = TL_MUZZLE_X;
        let x1 = TL_TARGET_X - 4.0;
        let core_hw = 7.5 * taper;
        let _env_hw = core_hw + 5.5 * taper;

        // Tight subtle horizontal beam halo (no flat boxy blue slab!)
        fill_rect(&mut glow, x0 as i32, (TL_BEAM_Y - core_hw * 1.35) as i32, (x1 - x0) as i32, (core_hw * 2.7) as i32, 20);

        // Rear braided magenta plasma wave (weaves under the pure white core!)
        let mut back_m = Vec::with_capacity(28);
        let mut front_c = Vec::with_capacity(28);
        for s in 0..28 {
            let st = s as f32 / 27.0;
            let px = lerp(x0, x1, st);
            let ph = st * 12.0 - fi as f32 * 2.1;
            let amp = (8.5 + 3.5 * (st * PI).sin()) * taper;
            back_m.push((px, TL_BEAM_Y - ph.sin() * amp, 3.2 * taper));
            front_c.push((px, TL_BEAM_Y + ph.sin() * amp, 2.8 * taper));
        }
        draw_tapered_ribbon(&mut vfx, &back_m, 26);

        // Crisp blazing trumpet muzzle cone -> laser shaft!
        draw_tapered_ribbon(
            &mut vfx,
            &[
                (x0 - 1.0, TL_BEAM_Y, 15.0 * taper),
                (x0 + 18.0, TL_BEAM_Y, core_hw * 1.15),
                (x1, TL_BEAM_Y, core_hw * 1.32),
            ],
            15,
        );
        draw_tapered_ribbon(
            &mut vfx,
            &[
                (x0, TL_BEAM_Y, 10.0 * taper),
                (x0 + 18.0, TL_BEAM_Y, core_hw * 0.72),
                (x1, TL_BEAM_Y, core_hw * 0.85),
            ],
            13,
        );
        draw_tapered_ribbon(
            &mut vfx,
            &[
                (x0 + 2.0, TL_BEAM_Y, 6.0 * taper),
                (x1, TL_BEAM_Y, core_hw * 0.48),
            ],
            12,
        );

        // Front braided bright cyan/magenta plasma weave OVER the pure white core!
        draw_tapered_ribbon(&mut vfx, &front_c, 25);
        let front_hi: Vec<_> = front_c.iter().map(|&(x, y, w)| (x, y, w * 0.42)).collect();
        draw_tapered_ribbon(&mut vfx, &front_hi, 12);

        // Racing tilted crescent energy rings zipping left -> right along the beam!
        for r in 0..3 {
            let rt = ((fi as f32 * 0.34) + r as f32 * 0.33) % 1.0;
            let rx_p = lerp(x0 + 8.0, x1 - 6.0, rt);
            draw_crescent_arc(&mut vfx, rx_p, TL_BEAM_Y, 5.2, 16.5 * taper, 0.22, -PI * 0.65, PI * 0.65, 2.2, 0.5, 24);
            draw_crescent_arc(&mut vfx, rx_p, TL_BEAM_Y, 3.8, 13.5 * taper, 0.22, -PI * 0.58, PI * 0.58, 1.0, 0.5, 12);
        }

        // Dramatic sweeping Marvel/Alien Soldier impact blast cone fanning backward off target!
        for side in [-1.0f32, 1.0] {
            let ang = if side < 0.0 { -PI * 0.72 } else { PI * 0.72 };
            let cone_len = 28.0 * taper;
            draw_spike(&mut vfx, x1 + 2.0, TL_BEAM_Y, ang, cone_len, 4.5 * taper, 4.0, 26);
            draw_spike(&mut vfx, x1 + 2.0, TL_BEAM_Y, ang, cone_len * 0.75, 2.2 * taper, 2.0, 12);
        }
        draw_crescent_arc(&mut vfx, x0 - 4.0, TL_BEAM_Y, 6.0, 21.0 * taper, 0.0, -1.2, 1.2, 2.0, 0.5, 25);
    }

    // F11..=F12: Cracking residual plasma lightning arcs!
    if fi == 10 || fi == 11 {
        draw_jagged_bolt(&mut vfx, TL_MUZZLE_X, TL_BEAM_Y, TL_TARGET_X - 6.0, TL_BEAM_Y, 9, 7.0, 901 + fi as u32, 12, 26);
    }

    // Choreographed sharp starburst chain explosions across target hull!
    let blasts: [(usize, f32, f32, f32); 4] = [
        (3, TL_TARGET_X - 3.0, TL_BEAM_Y, 17.0),
        (5, TL_TARGET_X + 10.0, TL_BEAM_Y - 14.0, 15.0),
        (7, TL_TARGET_X + 7.0, TL_BEAM_Y + 14.0, 16.0),
        (9, TL_TARGET_X + 13.0, TL_BEAM_Y - 1.0, 18.0),
    ];
    for &(start, bx, by, max_r) in &blasts {
        if fi >= start && fi <= start + 4 {
            let bt = (fi - start) as f32 / 4.0;
            let r = lerp(max_r * 0.55, max_r, bt.powf(0.55));
            if bt <= 0.45 {
                fill_ellipse_idx(&mut glow, bx, by, r * 1.05, r * 1.05, 40);
                // Crisp arcade star burst crown!
                for k in 0..8 {
                    let ang = k as f32 * (TAU / 8.0) + fi as f32 * 0.35;
                    draw_spike(&mut vfx, bx, by, ang, r * (if k % 2 == 0 { 1.15 } else { 0.72 }), 3.0, 2.0, 38);
                    draw_spike(&mut vfx, bx, by, ang, r * (if k % 2 == 0 { 0.85 } else { 0.48 }), 1.8, 1.0, 36);
                }
                fill_ellipse_idx(&mut vfx, bx, by, r * 0.45, r * 0.45, 34);
            } else {
                // Crisp expanding hollow crescent dissipation rings!
                for h in 0..3 {
                    let a0 = h as f32 * (TAU / 3.0) + fi as f32 * 0.4;
                    draw_crescent_arc(&mut vfx, bx, by, r, r, 0.0, a0, a0 + 1.15, lerp(2.8, 0.7, (bt - 0.45) * 1.8), 0.65, if bt < 0.75 { 36 } else { 37 });
                }
            }
        }
    }

    // Crisp radial backlash spark needles
    if fi >= 3 && fi <= 11 {
        for s in 0..6 {
            let ang = PI + (hash2(s, fi as i32, 307) * 2.0 - 1.0) * 1.08;
            let d0 = 8.0 + hash2(s, fi as i32, 617) * 24.0;
            let len = 6.0 + hash2(s, 3, 419) * 10.0;
            let x0 = TL_TARGET_X - 4.0 + ang.cos() * d0;
            let y0 = TL_BEAM_Y + ang.sin() * d0;
            draw_streak(&mut vfx, x0, y0, x0 + ang.cos() * len, y0 + ang.sin() * len, 1.5, 0.2, if s % 2 == 0 { 54 } else { 56 });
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
<title>dotforge — 64색 고전 도트 VFX 6대 레퍼런스 구현 예제 (v2)</title>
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
      <small>DOTFORGE / 64-COLOR CRISP CLUSTER PIPELINE (v2)</small>
      <h1>64색 고전 도트 VFX 6대 레퍼런스 구현 예제</h1>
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
// Main Entry: Render All 6 Crafted Stages + Strict 64-Color Validation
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
        for (d, &g) in sc.pixels_mut().iter_mut().zip(glow.pixels().iter()) {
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

    // ── Stage 1: Whipping Soul-Fire Lotus ──────────────────────────────────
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
        "Lotus Simmer I", "Lotus Simmer II", "Coil Squash", "Impact Star (1t)", "Antler Surge",
        "Whip Left", "Whip Right", "Curl Peak", "Split Crest", "Wisp Trail",
        "Calm Lick", "Ember Rise", "Settle I", "Settle II",
    ];
    let mut sf_sprites = Vec::new();
    let mut sf_scenes = Vec::new();
    let mut sf_meta = Vec::new();
    for i in 0..14 {
        let (vfx, glow) = render_soul_flame_frame(&sf_sp_pal, i)?;
        let mut sp = glow.clone();
        composite_opaque(&mut sp, &vfx, 0);
        let mut sc = build_composite_frame(&sf_bg, None, &glow, &vfx, &sf_lut, None, None);
        // Real `dotforge_core` dynamic point lighting, wet floor reflection & emissive bloom!
        let sf_light_r = if i == 3 { 56.0 } else { 46.0 + (i as f32 * 0.9).sin() * 2.5 };
        let sf_light_i = if i == 3 { 0.64 } else { 0.46 + (i as f32 * 0.7).cos() * 0.05 };
        let sf_light = PointLightSpec {
            x: 64.0,
            y: SF_GROUND_Y - 16.0,
            radius: sf_light_r,
            color: "#36e0f5".to_string(),
            intensity: sf_light_i,
            falloff: 1.85,
            blend: LightBlendMode::Screen,
            matrix: OrderedMatrix::Bayer4x4,
            orbit_radius: 0.0,
            orbit_phase_offset: 0.0,
            orbit_cycles: 1.0,
            pulse_amp: 0.0,
            pulse_cycles: 1.0,
            cast_shadows: false,
            occluder_indices: vec![],
            soft_radius: 0.0,
            occluder_front_lit: 0.0,
            exclude_indices: vec![9, 10, 11, 12, 20, 21, 22, 41, 49, 50, 51, 52],
            palette_subset: vec![0, 1, 2, 3, 4, 5, 6, 7, 8, 15, 16, 17, 35, 36, 37, 38, 39, 40, 57, 58, 59, 60],
        };
        apply_point_light(&mut sc, &sf_light, None, i as f32 / 14.0)?;
        render_wet_floor_reflection_masked(&mut sc, SF_GROUND_Y as i32 + 1, 64.0, 38.0, i as f32 / 14.0, &[35, 36, 37, 11], None, None);
        apply_emissive_bloom(&mut sc, &[9, 10], 4, 0.28, Some("#4ff0ff"), OrderedMatrix::Bayer4x4)?;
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

    // ── Stage 2: Razor Parry Crest & Charge Crescents ──────────────────────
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
        "Crescent In I", "Crescent In II", "Spiral Lock", "Core Pinch", "Blade Glint",
        "Just Parry (1t)", "Kamon Burst", "Triple Crest", "3D Split Ring", "Shard Fan",
        "Arc Break", "Spark Scatter", "Twinkle Fade", "Guard Rest",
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
    // Cleanly drop the residual wide ring before looping so seam <= 1.8x!
    for _ in 0..5 { pr_tl.push(pr_idle.clone()); }
    save_frames_gif(&pr_tl, &[], 3, 2, format!("{OUT_DIR}/parry_ring_azure_anim.gif"))?;
    let pr_gold_tl: Vec<_> = pr_tl.iter().map(|f| swap_clone(f, &pr_pals[1].1)).collect::<Result<_, _>>()?;
    save_frames_gif(&pr_gold_tl, &[], 3, 2, format!("{OUT_DIR}/parry_ring_gold_anim.gif"))?;
    let pr_sc_rep = validate_png_file(format!("{OUT_DIR}/parry_ring_stage_sheet.png"), MAX_COLORS)?;
    let pr_gif_rep = validate_gif_file(format!("{OUT_DIR}/parry_ring_azure_anim.gif"), MAX_COLORS)?;

    // ── Stage 3: Sacred Gothic Light Pillar, Magic Sigil & Feathers ────────
    let gs_sp_pal = make_pal64("gs_holy_sp64", &GS_HOLY_HEX, Some(0))?;
    let gs_pals = [
        ("Holy Cathedral", make_pal64("gs_holy64", &GS_HOLY_HEX, None)?),
        ("Blood Moon", make_pal64("gs_blood64", &GS_BLOOD_HEX, None)?),
        ("Legend of Mana", make_pal64("gs_mana64", &GS_MANA_HEX, None)?),
    ];
    let gs_lut_add = build_lut_add(&gs_pals[0].1, 0.65);
    let gs_lut_tint = build_lut_tint(&gs_pals[0].1, 0.56);
    let gs_bg = build_gothic_bg(&gs_pals[0].1)?;
    let gs_holds: [usize; 16] = [2, 2, 2, 2, 2, 2, 1, 2, 2, 2, 2, 2, 2, 2, 2, 2];
    let gs_phases = [
        "Ghost Dash I", "Ghost Dash II", "Sigil Open", "Octagram Lock", "Rune Pulse", "Altar Hold",
        "Pillar Flash", "Helix Rise", "Ribbon Arc I", "Ribbon Arc II", "Feather Shower",
        "Curtain Thin", "Soft Fade I", "Soft Fade II", "Starlight Drift", "Silent Nave",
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
    let mut gs_tl = expand_by_holds(&gs_scenes, &gs_holds);
    // Cleanly rest on quiet cathedral before ghost dash restarts!
    for _ in 0..4 {
        gs_tl.push(gs_bg.clone());
    }
    save_frames_gif(&gs_tl, &[], 4, 2, format!("{OUT_DIR}/gothic_sigil_holy_anim.gif"))?;
    let gs_mana_tl: Vec<_> = gs_tl.iter().map(|f| swap_clone(f, &gs_pals[2].1)).collect::<Result<_, _>>()?;
    save_frames_gif(&gs_mana_tl, &[], 4, 2, format!("{OUT_DIR}/gothic_sigil_mana_anim.gif"))?;
    let gs_sc_rep = validate_png_file(format!("{OUT_DIR}/gothic_sigil_stage_sheet.png"), MAX_COLORS)?;
    let gs_gif_rep = validate_gif_file(format!("{OUT_DIR}/gothic_sigil_holy_anim.gif"), MAX_COLORS)?;

    // ── Stage 4: Undine Crystal Lotus & Continuous Water Helix ─────────────
    let el_sp_pal = make_pal64("el_undine_sp64", &EL_UNDINE_HEX, Some(0))?;
    let el_pals = [
        ("Undine (Water)", make_pal64("el_undine64", &EL_UNDINE_HEX, None)?),
        ("Sylphid (Storm)", make_pal64("el_sylph64", &EL_SYLPH_HEX, None)?),
        ("Lumina (Solar)", make_pal64("el_lumina64", &EL_LUMINA_HEX, None)?),
    ];
    let el_lut = build_lut_add(&el_pals[0].1, 0.72);
    let el_bgs = [
        build_elemental_bg(&el_pals[0].1, 0)?,
        build_elemental_bg(&el_pals[0].1, 1)?,
        build_elemental_bg(&el_pals[0].1, 2)?,
        build_elemental_bg(&el_pals[0].1, 3)?,
    ];
    // Clean horizontal band lighting shift — ZERO circular checkerboard patches on sky!
    let el_moods: [u8; 16] = [0, 0, 0, 1, 1, 1, 2, 2, 2, 1, 1, 1, 3, 3, 0, 0];
    let el_holds: [usize; 16] = [2, 2, 2, 2, 2, 1, 2, 2, 2, 2, 2, 2, 2, 2, 2, 2];
    let el_phases = [
        "Seed Float", "Crystal Drop", "Ripple Draw", "Arcane Glow", "Surface Kiss",
        "Lotus Flash", "Spray Wings", "Helix Rise", "Shard Orbit I", "Shard Orbit II",
        "Peak Fountain", "Spiral Thin", "Mist Release", "Afterglow", "Ripple Fade", "Still Moon",
    ];
    let mut el_sprites = Vec::new();
    let mut el_scenes = Vec::new();
    let mut el_meta = Vec::new();
    for i in 0..16 {
        let (vfx, glow) = render_elemental_frame(&el_sp_pal, i)?;
        let mut sp = glow.clone();
        composite_opaque(&mut sp, &vfx, 0);
        // Smooth horizontal-only sky mood blend (keeps sky silky clean, zero polka circles!)
        let mut bg_use = el_bgs[el_moods[i] as usize].clone();
        let blend_h = |dst: &mut IndexedCanvas, prev: &IndexedCanvas, y_cut: i32| {
            for y in 0..y_cut.min(EL_WATER_Y as i32) {
                for x in 0..EL_W as i32 {
                    dst.set_pixel(x, y, prev.get_pixel(x, y).unwrap_or(0));
                }
            }
        };
        match i {
            3 => blend_h(&mut bg_use, &el_bgs[0], 34),
            6 => blend_h(&mut bg_use, &el_bgs[1], 44),
            7 => blend_h(&mut bg_use, &el_bgs[1], 20),
            9 => blend_h(&mut bg_use, &el_bgs[2], 36),
            12 => blend_h(&mut bg_use, &el_bgs[1], 34),
            14 => blend_h(&mut bg_use, &el_bgs[3], 38),
            _ => {}
        }
        let sc = build_composite_frame(&bg_use, None, &glow, &vfx, &el_lut, None, None);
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
    let el_gif_cycles = [
        ColorCycle { start: 33, end: 40, forward: true, mode: CycleMode::Discrete },
    ];
    save_frames_gif(&el_tl, &el_gif_cycles, 4, 2, format!("{OUT_DIR}/elemental_cycle_undine_anim.gif"))?;
    let el_lum_tl: Vec<_> = el_tl.iter().map(|f| swap_clone(f, &el_pals[2].1)).collect::<Result<_, _>>()?;
    save_frames_gif(&el_lum_tl, &el_gif_cycles, 4, 2, format!("{OUT_DIR}/elemental_cycle_lumina_anim.gif"))?;
    let el_sc_rep = validate_png_file(format!("{OUT_DIR}/elemental_cycle_stage_sheet.png"), MAX_COLORS)?;
    let el_gif_rep = validate_gif_file(format!("{OUT_DIR}/elemental_cycle_undine_anim.gif"), MAX_COLORS)?;

    // ── Stage 5: Volcanic Coastal Breach & Chunky Rolling Soot ─────────────
    let tb_sp_pal = make_pal64("tb_sp64", &TB_HEX, Some(0))?;
    let tb_pal = make_pal64("tb_scene64", &TB_HEX, None)?;
    let tb_lut = build_lut_add(&tb_pal, 0.72);
    let tb_bg = build_terrain_bg(&tb_pal)?;
    let tb_holds: [usize; 16] = [2, 2, 1, 2, 2, 2, 2, 2, 2, 2, 2, 2, 2, 2, 2, 2];
    let tb_phases = [
        "Fissure Crack", "Magma Split", "Eruption (1t)", "Flame Jets", "Ash Surge",
        "Water Fans", "Flare Orbs I", "Plume Split", "Ember Arcs", "Flare Orbs II",
        "Hollow Tear", "Cloud Drift", "Wisp Curl", "Cool Vein", "Bubbles Rise", "Basalt Rest",
    ];
    let mut tb_sprites = Vec::new();
    let mut tb_scenes = Vec::new();
    let mut tb_meta = Vec::new();
    for i in 0..16 {
        let (vfx, glow) = render_terrain_frame(&tb_sp_pal, i)?;
        let mut sp = glow.clone();
        composite_opaque(&mut sp, &vfx, 0);
        let mut sc = build_composite_frame(&tb_bg, None, &glow, &vfx, &tb_lut, None, None);
        // Real `dotforge_core` magma point light illuminating basalt cliff, dust clouds & ocean!
        let erupt = match i {
            0 => 0.16,
            1 => 0.32,
            2 => 0.58,
            3 => 0.72,
            4 => 0.68,
            5 => 0.58,
            6 => 0.48,
            7 => 0.38,
            8 => 0.30,
            _ => lerp(0.24, 0.10, (i - 9) as f32 / 6.0),
        };
        let tb_light = PointLightSpec {
            x: TB_CX,
            y: TB_SHELF_Y - if i >= 2 && i <= 8 { 12.0 } else { 0.0 },
            radius: 30.0 + erupt * 32.0,
            color: "#ff8c2e".to_string(),
            intensity: erupt,
            falloff: 1.75,
            blend: LightBlendMode::Screen,
            matrix: OrderedMatrix::Bayer4x4,
            orbit_radius: 0.0,
            orbit_phase_offset: 0.0,
            orbit_cycles: 1.0,
            pulse_amp: 0.0,
            pulse_cycles: 1.0,
            cast_shadows: false,
            occluder_indices: vec![],
            soft_radius: 0.0,
            occluder_front_lit: 0.0,
            exclude_indices: vec![40, 41, 42, 43, 44, 45, 48, 49, 50, 51, 52, 53, 54, 57, 59],
            palette_subset: vec![0, 1, 2, 3, 4, 5, 6, 7, 8, 9, 10, 12, 13, 14, 15, 16, 17, 22, 23, 24, 25, 26, 27, 28, 29, 30, 36, 37, 38, 39],
        };
        apply_point_light(&mut sc, &tb_light, None, i as f32 / 16.0)?;
        // Occluder-masked wet ocean reflection so shimmering magma NEVER draws over glassy bubbles!
        if i >= 1 && i <= 11 {
            let occ_bubbles: Vec<bool> = sc
                .pixels()
                .iter()
                .map(|&p| (48..=53).contains(&p))
                .collect();
            render_wet_floor_reflection_masked(&mut sc, TB_WATER_Y as i32, TB_CX, 22.0 + erupt * 28.0, i as f32 / 16.0, &[36, 37, 38, 43], Some(&occ_bubbles), None);
        }
        // Soft screen emissive bloom strictly around incandescent white/gold cores!
        apply_emissive_bloom(&mut sc, &[40, 41], 4, 0.28 * erupt.max(0.35), Some("#ffa838"), OrderedMatrix::Bayer4x4)?;
        sc.validate_palette_lock()?;
        tb_meta.push(json!({
            "phase": tb_phases[i], "hold": tb_holds[i], "bg_level": 0,
            "active_px": active_px_union(&vfx, &glow, 0),
            "vfx": encode_rle64(vfx.pixels()), "glow": encode_rle64(glow.pixels()),
        }));
        tb_sprites.push(sp);
        tb_scenes.push(sc);
    }
    // Also export 4x close-up crop of peak frame `F05` for direct pixel-by-pixel inspection!
    save_upscaled_png(&tb_scenes[4], format!("{OUT_DIR}/terrain_breach_closeup_4x.png"), 4)?;
    save_upscaled_png(&sf_scenes[5], format!("{OUT_DIR}/soul_flame_closeup_4x.png"), 4)?;
    save_sprite_sheet_png(&tb_sprites, 8, 1, format!("{OUT_DIR}/terrain_breach_vfx_sheet.png"))?;
    save_stage_sheet(&tb_scenes, 8, &tb_pal, 0, &format!("{OUT_DIR}/terrain_breach_stage_sheet.png"), &format!("{OUT_DIR}/terrain_breach_stage_sheet_2x.png"))?;
    let mut tb_tl = expand_by_holds(&tb_scenes, &tb_holds);
    for _ in 0..4 {
        tb_tl.push(tb_scenes[0].clone());
    }
    save_frames_gif(&tb_tl, &[], 4, 2, format!("{OUT_DIR}/terrain_breach_anim.gif"))?;
    let tb_sc_rep = validate_png_file(format!("{OUT_DIR}/terrain_breach_stage_sheet.png"), MAX_COLORS)?;
    let tb_gif_rep = validate_gif_file(format!("{OUT_DIR}/terrain_breach_anim.gif"), MAX_COLORS)?;

    // ── Stage 6: Braided Hyper Plasma Cannon & Impact Cone ─────────────────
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
        "Charge Spin", "Pilot Beam", "Core Pinch", "Hyper Fire (1t)", "Braid Surge",
        "Chain Blast I", "Flash Hit II", "Chain Blast II", "Max Braid", "Flash Hit III",
        "Beam Crack", "Arc Decay", "Blast Hollow", "Hangar Rest",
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
    let tb_peak = validate_canvas(&tb_sprites[4]);
    let tl_peak = validate_canvas(&tl_sprites[5]);

    let manifest = json!({
        "stages": [
            {
                "id": "soul_flame",
                "short": "01·소울화염",
                "label": "01 · 소울 파이어 로터스 (Darkstalkers CPS-2)",
                "w": SF_W, "h": SF_H, "hz": 25,
                "unique_colors": sf_sc_rep.unique_colors,
                "gif_pass": sf_gif_rep.passed,
                "pal_legend": "0–8:미니멀 암부 · 9–18:백→시안→코발트→인디고 · 19–26:마젠타 훅 끝단 · 27–34:잔류 위스프 · 35–40:지면 리플 · 41–48:별가루",
                "notes": "v2 리빌드: 무거운 회색 연기 덩어리와 Bayer 안개를 완전히 걷어내고, 8개의 S커브 `flame_tongue_sdf` 혀가 비대칭으로 휘감아 오르는 선명한 클러스터 화염! 마젠타 훅 팁과 분리된 초승달 위스프로 뱀파이어 세이비어 느낌을 살렸습니다.",
                "palettes": sf_pals.iter().map(|(n,p)| json!({"name": n, "colors": palette_hex_list(p)})).collect::<Vec<_>>(),
                "bg_static": encode_rle64(sf_bg.pixels()),
                "lut_add": encode_lut64(&sf_lut),
                "frames": sf_meta,
            },
            {
                "id": "parry_ring",
                "short": "02·패링문장",
                "label": "02 · 초승달 차징 & 가몬 패링 링 (3rd Strike + Zero)",
                "w": PR_W, "h": PR_H, "hz": 30,
                "unique_colors": pr_sc_rep.unique_colors,
                "gif_pass": pr_gif_rep.passed,
                "pal_legend": "1–12:미니멀 도장 암전 · 13–24:애저 크레센트 · 25–34:골드 패링 · 35–42:마젠타 엣지 · 43–50:에너지 검 · 51–58:실루엣",
                "notes": "v2 리빌드: 경직된 로봇 실루엣과 점박이 원 대신, 휘날리는 스카프를 두른 검객 실루엣 + 칼리그래픽 테이퍼 초승달 아크(`draw_crescent_arc`)! 안으로 빨려드는 4갈래 리본 → 1틱 팔각형 별 섬광 → 4분할 가몬 링과 3D 기울임 링이 선명하게 갈라집니다.",
                "palettes": pr_pals.iter().map(|(n,p)| json!({"name": n, "colors": palette_hex_list(p)})).collect::<Vec<_>>(),
                "bg_levels": pr_bgs.iter().map(|b| encode_rle64(b.pixels())).collect::<Vec<_>>(),
                "actor_frames": pr_actors.iter().map(|a| encode_rle64(a.pixels())).collect::<Vec<_>>(),
                "lut_add": encode_lut64(&pr_lut),
                "frames": pr_meta,
            },
            {
                "id": "gothic_sigil",
                "short": "03·고딕성광",
                "label": "03 · 성광 기둥·마법진·깃털 (SotN + Valkyrie + Mana)",
                "w": GS_W, "h": GS_H, "hz": 25,
                "unique_colors": gs_sc_rep.unique_colors,
                "gif_pass": gs_gif_rep.passed,
                "pal_legend": "1–14:중앙 란셋 창과 암부 · 15–26:성광 기둥/마법진 · 27–36:LUT 유리광 중간톤 · 37–44:고스트 잔상 · 45–52:조각 깃털/별빛",
                "notes": "v2 리빌드: 복잡한 기둥과 Bayer 노이즈를 제거해 중앙 란셋 창이 숨 쉬는 구도! 깔끔한 수직 `lut_add` 유리 커튼 빛기둥 + 나선형 이중 금빛 리본 + 곡선 줄기와 깃을 그린 진짜 깃털(`draw_feather`) + 3단 색조 알루카드 고스트 잔상!",
                "palettes": gs_pals.iter().map(|(n,p)| json!({"name": n, "colors": palette_hex_list(p)})).collect::<Vec<_>>(),
                "bg_static": encode_rle64(gs_bg.pixels()),
                "lut_add": encode_lut64(&gs_lut_add),
                "lut_tint": encode_lut64(&gs_lut_tint),
                "frames": gs_meta,
            },
            {
                "id": "elemental_cycle",
                "short": "04·수정나선",
                "label": "04 · 수정 연꽃 & 이중 나선 수류 (SD3 + CT + Golden Sun)",
                "w": EL_W, "h": EL_H, "hz": 25,
                "unique_colors": el_sc_rep.unique_colors,
                "gif_pass": el_gif_rep.passed,
                "pal_legend": "1–16:수평 4모드 밤하늘 · 17–24:연꽃 섬광 · 25–32:Cycling A(수면) · 33–40:Cycling B(연속 나선 리본) · 41–48:4면 컷 수정",
                "notes": "v2 리빌드: 하늘의 원형 디더 자국과 끊긴 알약 리본을 전부 교체! 수평 그라디언트로 매끄럽게 전환되는 밤하늘 위에서 4면 컷 수정(`draw_faceted_crystal`)이 공전하고, 매끄럽게 이어지는 3D 이중 나선 수류 리본과 좌우 물보라 아크가 피어오릅니다.",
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
                "short": "05·화산분출",
                "label": "05 · 해안 화산 분출 & 청키 흑연 (BoF IV + Irem + SNK급 4층)",
                "w": TB_W, "h": TB_H, "hz": 25,
                "unique_colors": tb_sc_rep.unique_colors,
                "gif_pass": tb_gif_rep.passed,
                "pal_legend": "0–11:Tier1 해안 암부 · 12–21:Tier2 청키 쿨 애쉬(4계층) · 22–31:현무암/먼지 · 40–47:용암 혀 · 48–53:물보라/기포 · 54–59:성광 탄",
                "notes": "v2 리빌드: 뭉개진 갈색 감자 연기와 분홍 점박이를 완전히 폐기! SNK 검증작처럼 11개 깊이 정렬 청키 구름(`paint_chunky_smoke_puff`) + 5갈래 비대칭 용암 혀 + 들려 올려진 현무암 균열 + 좌우 물보라 부채꼴과 유리 기포 + 세련된 성광 플레어로 재설계했습니다.",
                "palettes": [{ "name": "Volcanic Coastal 64", "colors": palette_hex_list(&tb_pal) }],
                "bg_static": encode_rle64(tb_bg.pixels()),
                "lut_add": encode_lut64(&tb_lut),
                "frames": tb_meta,
            },
            {
                "id": "treasure_laser",
                "short": "06·트윈브레이드빔",
                "label": "06 · 이중 나선 플라즈마 캐논 (Gunstar / Alien Soldier)",
                "w": TL_W, "h": TL_H, "hz": 30,
                "unique_colors": tl_sc_rep.unique_colors,
                "gif_pass": tl_gif_rep.passed,
                "pal_legend": "1–11:미니멀 격납고/레일건 · 12–23:네온 시안 코어 · 24–33:마젠타 브레이드/임팩트 콘 · 34–45:별폭발 · 46–53:보스 장갑(1t 백색)",
                "notes": "v2 리빌드: 두꺼운 노란 경고 띠와 밋밋한 소시지 빔을 걷어내고, 매끄러운 순백 나팔형 코어를 앞뒤로 휘감는 시안/마젠타 이중 나선 플라즈마 + 보스 주위로 꺾이는 임팩트 콘 + 날카로운 별 왕관 4연쇄 폭발로 재구축했습니다.",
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

    println!("=== Retro 64-Color VFX v2 Validation Summary (strict max_colors=64) ===");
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
