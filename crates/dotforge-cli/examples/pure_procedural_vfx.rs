use dotforge_core::{
    anim::save_frames_gif,
    color::Rgba8,
    complement::ChromaticAberration,
    dither::{dither_ramp_pixel, OrderedMatrix},
    export::{save_indexed_png, save_upscaled_png},
    lighting::{
        apply_dynamic_rim_light, apply_emissive_bloom, apply_point_light, LightBlendMode,
        PointLightSpec,
    },
    raster::{draw_line, fill_circle, fill_polygon, fill_rect},
    validate::{validate_gif_file, validate_png_file},
    warp::render_wet_floor_reflection_masked,
    IndexedCanvas, Palette,
};
use serde_json::json;
use std::f32::consts::{PI, TAU};
use std::fs;
use std::path::Path;

const OUT_DIR: &str = "output/pure_procedural_vfx";
const MAX_COLORS: usize = 64;
const W: u32 = 192;
const H: u32 = 120;
const BAR: i32 = 8;
const FLOOR_Y: i32 = 96;
const B64_ALPH: &[u8; 64] = b"0123456789ABCDEFGHIJKLMNOPQRSTUVWXYZabcdefghijklmnopqrstuvwxyz-_";

// ===========================================================================
// Shared Deterministic Math, Noise, Tapered Calligraphic & Physics Helpers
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
    let (ix, iy) = (x.floor() as i32, y.floor() as i32);
    let (fx, fy) = (x - ix as f32, y - iy as f32);
    let (ux, uy) = (fx * fx * (3.0 - 2.0 * fx), fy * fy * (3.0 - 2.0 * fy));
    let (a, b, c, d) = (
        hash2(ix, iy, seed),
        hash2(ix + 1, iy, seed),
        hash2(ix, iy + 1, seed),
        hash2(ix + 1, iy + 1, seed),
    );
    (a + (b - a) * ux) + ((c + (d - c) * ux) - (a + (b - a) * ux)) * uy
}

#[inline]
fn fbm2(x: f32, y: f32, seed: u32) -> f32 {
    smooth_noise(x, y, seed) * 0.56
        + smooth_noise(x * 2.07 + 4.9, y * 2.03 - 3.1, seed + 17) * 0.28
        + smooth_noise(x * 4.13 - 1.7, y * 4.09 + 6.3, seed + 41) * 0.16
}

#[inline]
fn lerp(a: f32, b: f32, t: f32) -> f32 {
    a + (b - a) * t
}

#[inline]
fn bayer8(x: i32, y: i32) -> f32 {
    OrderedMatrix::Bayer8x8.threshold(x.rem_euclid(8) as u32, y.rem_euclid(8) as u32)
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

/// Hue-locked additive LUT: only maps additive results into `allowed` palette indices
/// so gold glow never shifts to pink, cyan glow never shifts to brown, and fire never muddies.
fn build_lut_hue_locked(pal: &Palette, strength: f32, allowed: &[u8]) -> Vec<u8> {
    let n = pal.len();
    let mut lut = vec![0u8; 64 * 64];
    for bg in 0..n {
        let cb = pal.colors()[bg];
        let (br, bg_g, bb) = (srgb_to_lin(cb.r), srgb_to_lin(cb.g), srgb_to_lin(cb.b));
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
            )
            .to_oklab();
            let mut best = bg as u8;
            let mut best_d = f32::INFINITY;
            for &idx in allowed {
                let d = target.dist_sq(pal.colors()[idx as usize].to_oklab());
                if d < best_d {
                    best_d = d;
                    best = idx;
                }
            }
            lut[bg * 64 + fx] = best;
        }
    }
    lut
}

fn composite_opaque(dst: &mut IndexedCanvas, src: &IndexedCanvas, tr: u8) {
    for (d, &s) in dst.pixels_mut().iter_mut().zip(src.pixels().iter()) {
        if s != tr {
            *d = s;
        }
    }
}

fn composite_lut(dst: &mut IndexedCanvas, fx: &IndexedCanvas, lut: &[u8], tr: u8) {
    for (d, &f) in dst.pixels_mut().iter_mut().zip(fx.pixels().iter()) {
        if f != tr {
            *d = lut[(*d as usize) * 64 + (f as usize)];
        }
    }
}

fn make_pal64(name: &str, hexes: &[&str; 64], tr: Option<u8>) -> Result<Palette, String> {
    Palette::from_hex(name, hexes, MAX_COLORS, tr)
}

fn pal_hex(pal: &Palette) -> Vec<String> {
    pal.colors()
        .iter()
        .map(|c| {
            if c.a == 0 {
                "transparent".into()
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

fn swap_clone(src: &IndexedCanvas, pal: &Palette) -> Result<IndexedCanvas, String> {
    let mut out = IndexedCanvas::new(src.width(), src.height(), pal.clone(), 0)?;
    out.pixels_mut().copy_from_slice(src.pixels());
    Ok(out)
}

fn bayer_dissolve(a: &IndexedCanvas, b: &IndexedCanvas, t: f32) -> Result<IndexedCanvas, String> {
    let mut out = a.clone();
    let (w, h) = (a.width() as i32, a.height() as i32);
    let ap = a.pixels();
    let bp = b.pixels();
    let op = out.pixels_mut();
    for y in 0..h {
        for x in 0..w {
            let idx = (y * w + x) as usize;
            if y < BAR || y >= h - BAR || t > bayer8(x, y) {
                op[idx] = bp[idx];
            } else {
                op[idx] = ap[idx];
            }
        }
    }
    Ok(out)
}

fn save_sheet(
    frames: &[IndexedCanvas],
    cols: u32,
    pal: &Palette,
    p1: &str,
    p2: &str,
) -> Result<(), String> {
    let rows = (frames.len() as u32).div_ceil(cols);
    let mut sheet = IndexedCanvas::new(W * cols, H * rows, pal.clone(), 0)?;
    for (i, f) in frames.iter().enumerate() {
        let (ox, oy) = ((i as u32 % cols) * W, (i as u32 / cols) * H);
        for y in 0..H as i32 {
            for x in 0..W as i32 {
                if let Some(p) = f.get_pixel(x, y) {
                    sheet.set_pixel(ox as i32 + x, oy as i32 + y, p);
                }
            }
        }
    }
    save_indexed_png(&sheet, p1)?;
    save_upscaled_png(&sheet, p2, 2)?;
    Ok(())
}

// ===========================================================================
// Crisp Native-Integer Calligraphic & Geometry Primitives
// ===========================================================================

fn draw_tapered_ribbon(canvas: &mut IndexedCanvas, nodes: &[(f32, f32, f32)], col: u8) {
    if nodes.len() < 2 {
        return;
    }
    let n = nodes.len();
    let (mut lp, mut rp) = (Vec::with_capacity(n), Vec::with_capacity(n));
    for i in 0..n {
        let (ax, ay, _) = nodes[i.saturating_sub(1)];
        let (bx, by, _) = nodes[(i + 1).min(n - 1)];
        let (dx, dy) = (bx - ax, by - ay);
        let len = (dx * dx + dy * dy).sqrt().max(1e-4);
        let (nx, ny) = (-dy / len, dx / len);
        lp.push((nodes[i].0 + nx * nodes[i].2, nodes[i].1 + ny * nodes[i].2));
        rp.push((nodes[i].0 - nx * nodes[i].2, nodes[i].1 - ny * nodes[i].2));
    }
    for i in 0..(n - 1) {
        if nodes[i].2.max(nodes[i + 1].2) < 0.55 {
            draw_line(
                canvas,
                nodes[i].0.round() as i32,
                nodes[i].1.round() as i32,
                nodes[i + 1].0.round() as i32,
                nodes[i + 1].1.round() as i32,
                col,
            );
        } else {
            fill_polygon(
                canvas,
                &[
                    (lp[i].0.round() as i32, lp[i].1.round() as i32),
                    (lp[i + 1].0.round() as i32, lp[i + 1].1.round() as i32),
                    (rp[i + 1].0.round() as i32, rp[i + 1].1.round() as i32),
                    (rp[i].0.round() as i32, rp[i].1.round() as i32),
                ],
                col,
            );
        }
    }
}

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
    scan: Option<i32>,
    col: u8,
) {
    let steps = (((rx.max(ry)) * (a1 - a0).abs()).ceil() as usize).clamp(16, 90);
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
        let (lx, ly) = (a.cos() * rx, a.sin() * ry);
        nodes.push((cx + lx * cr - ly * sr, cy + lx * sr + ly * cr, max_hw * w));
    }
    if let Some(st) = scan {
        let mut tmp = IndexedCanvas::new(W, H, canvas.palette().clone(), 0).expect("arc");
        draw_tapered_ribbon(&mut tmp, &nodes, col);
        for y in 0..H as i32 {
            if y % st == 0 {
                continue;
            }
            for x in 0..W as i32 {
                if let Some(p) = tmp.get_pixel(x, y) {
                    if p != 0 {
                        canvas.set_pixel(x, y, p);
                    }
                }
            }
        }
    } else {
        draw_tapered_ribbon(canvas, &nodes, col);
    }
}

fn draw_needle(
    canvas: &mut IndexedCanvas,
    x0: f32,
    y0: f32,
    x1: f32,
    y1: f32,
    hw: f32,
    rim: u8,
    core: u8,
) {
    let (mx, my) = ((x0 + x1) * 0.5, (y0 + y1) * 0.5);
    draw_tapered_ribbon(
        canvas,
        &[
            (x0, y0, 0.12),
            (lerp(x0, mx, 0.5), lerp(y0, my, 0.5), hw * 0.72 + 0.9),
            (mx, my, hw + 1.3),
            (lerp(mx, x1, 0.5), lerp(my, y1, 0.5), hw * 0.72 + 0.9),
            (x1, y1, 0.12),
        ],
        rim,
    );
    draw_tapered_ribbon(canvas, &[(x0, y0, 0.08), (mx, my, hw), (x1, y1, 0.08)], core);
}

fn draw_streak(
    canvas: &mut IndexedCanvas,
    x0: f32,
    y0: f32,
    x1: f32,
    y1: f32,
    w0: f32,
    w1: f32,
    col: u8,
) {
    let (dx, dy) = (x1 - x0, y1 - y0);
    let len = (dx * dx + dy * dy).sqrt();
    if len < 0.4 {
        return;
    }
    let (px, py) = (-dy / len, dx / len);
    fill_polygon(
        canvas,
        &[
            ((x0 + px * w0).round() as i32, (y0 + py * w0).round() as i32),
            ((x1 + px * w1).round() as i32, (y1 + py * w1).round() as i32),
            ((x1 - px * w1).round() as i32, (y1 - py * w1).round() as i32),
            ((x0 - px * w0).round() as i32, (y0 - py * w0).round() as i32),
        ],
        col,
    );
}

fn draw_spike(
    canvas: &mut IndexedCanvas,
    ox: f32,
    oy: f32,
    ang: f32,
    len: f32,
    hw: f32,
    back: f32,
    col: u8,
) {
    let (ca, sa) = (ang.cos(), ang.sin());
    let (px, py) = (-sa, ca);
    fill_polygon(
        canvas,
        &[
            ((ox + ca * len).round() as i32, (oy + sa * len).round() as i32),
            ((ox + px * hw).round() as i32, (oy + py * hw).round() as i32),
            ((ox - ca * back).round() as i32, (oy - sa * back).round() as i32),
            ((ox - px * hw).round() as i32, (oy - py * hw).round() as i32),
        ],
        col,
    );
}

#[allow(clippy::too_many_arguments)]
fn draw_star(
    canvas: &mut IndexedCanvas,
    cx: i32,
    cy: i32,
    arm: i32,
    diag: i32,
    core: u8,
    rim: u8,
    glow: Option<u8>,
) {
    if let Some(g) = glow {
        if diag >= 1 {
            draw_line(canvas, cx - diag, cy - diag, cx + diag, cy + diag, g);
            draw_line(canvas, cx - diag, cy + diag, cx + diag, cy - diag, g);
        }
    }
    if arm >= 1 {
        draw_line(canvas, cx - arm, cy, cx + arm, cy, rim);
        draw_line(canvas, cx, cy - arm, cx, cy + arm, rim);
    }
    if arm >= 4 {
        draw_spike(
            canvas,
            cx as f32,
            cy as f32,
            0.0,
            arm as f32 * 0.65,
            1.25,
            arm as f32 * 0.65,
            core,
        );
        draw_spike(
            canvas,
            cx as f32,
            cy as f32,
            PI * 0.5,
            arm as f32 * 0.65,
            1.25,
            arm as f32 * 0.65,
            core,
        );
    }
    canvas.set_pixel(cx, cy, core);
}

/// Recursive midpoint-displacement fractal lightning polyline with smooth round joints
/// and razor tapering from root to tip (no chunky disconnected rectangles!).
fn build_fractal_bolt(
    x0: f32,
    y0: f32,
    x1: f32,
    y1: f32,
    depth: u32,
    amp: f32,
    seed: u32,
) -> Vec<(f32, f32)> {
    let mut pts = vec![(x0, y0), (x1, y1)];
    let mut cur_amp = amp;
    for d in 0..depth {
        let mut next = Vec::with_capacity(pts.len() * 2 - 1);
        for (idx, w) in pts.windows(2).enumerate() {
            let (ax, ay) = w[0];
            let (bx, by) = w[1];
            next.push((ax, ay));
            let (dx, dy) = (bx - ax, by - ay);
            let len = (dx * dx + dy * dy).sqrt().max(1.0);
            let (nx, ny) = (-dy / len, dx / len);
            let jitter = (hash2(idx as i32, d as i32 * 13 + 7, seed) - 0.5) * 2.0 * cur_amp;
            next.push(((ax + bx) * 0.5 + nx * jitter, (ay + by) * 0.5 + ny * jitter));
        }
        next.push(*pts.last().unwrap());
        pts = next;
        cur_amp *= 0.56;
    }
    pts
}

fn stroke_tapered_polyline(
    canvas: &mut IndexedCanvas,
    pts: &[(f32, f32)],
    w0: f32,
    w1: f32,
    col: u8,
) {
    let n = pts.len();
    if n < 2 {
        return;
    }
    for i in 0..(n - 1) {
        let t0 = i as f32 / (n - 1) as f32;
        let t1 = (i + 1) as f32 / (n - 1) as f32;
        let r0 = lerp(w0, w1, t0);
        let r1 = lerp(w0, w1, t1);
        let (ax, ay) = pts[i];
        let (bx, by) = pts[i + 1];
        if r0.max(r1) < 0.72 {
            draw_line(
                canvas,
                ax.round() as i32,
                ay.round() as i32,
                bx.round() as i32,
                by.round() as i32,
                col,
            );
        } else {
            draw_streak(canvas, ax, ay, bx, by, r0, r1, col);
            let jr = r0.round() as i32;
            if jr >= 1 {
                fill_circle(canvas, ax.round() as i32, ay.round() as i32, jr, col);
            }
        }
    }
    let last = pts[n - 1];
    if w1 >= 0.9 {
        fill_circle(canvas, last.0.round() as i32, last.1.round() as i32, w1.round() as i32, col);
    }
}

fn draw_ellipse_ring(canvas: &mut IndexedCanvas, cx: f32, cy: f32, rx: f32, ry: f32, col: u8) {
    let steps = ((rx.max(ry)) * 6.5).ceil().max(24.0) as usize;
    for s in 0..steps {
        let a = (s as f32 / steps as f32) * TAU;
        canvas.set_pixel(
            (cx + a.cos() * rx).round() as i32,
            (cy + a.sin() * ry).round() as i32,
            col,
        );
    }
}

fn draw_feather(
    canvas: &mut IndexedCanvas,
    ox: f32,
    oy: f32,
    ang: f32,
    len: f32,
    outline: u8,
    body: u8,
    core: u8,
) {
    let (ca, sa) = (ang.cos(), ang.sin());
    let (nx, ny) = (-sa, ca);
    let mut nodes_out = Vec::with_capacity(9);
    let mut nodes_in = Vec::with_capacity(9);
    for s in 0..=8 {
        let t = s as f32 / 8.0;
        let arch = (t * PI).sin().max(0.0);
        let cx = ox + ca * len * t + nx * arch * 1.8;
        let cy = oy + sa * len * t + ny * arch * 1.8;
        nodes_out.push((cx, cy, arch.powf(0.65) * 1.65));
        nodes_in.push((cx, cy, arch.powf(0.75) * 0.95));
    }
    draw_tapered_ribbon(canvas, &nodes_out, outline);
    draw_tapered_ribbon(canvas, &nodes_in[1..8], body);
    draw_line(
        canvas,
        ox.round() as i32,
        oy.round() as i32,
        (ox + ca * len * 0.9).round() as i32,
        (oy + sa * len * 0.9).round() as i32,
        core,
    );
}

#[allow(clippy::too_many_arguments)]
fn draw_plum_blossom(
    canvas: &mut IndexedCanvas,
    cx: f32,
    cy: f32,
    radius: f32,
    rot: f32,
    outer: u8,
    inner: u8,
    core: u8,
    tip: u8,
) {
    if radius < 1.8 {
        canvas.set_pixel(cx.round() as i32, cy.round() as i32, inner);
        return;
    }
    for k in 0..5 {
        let a = rot + (k as f32) * (TAU / 5.0);
        let pr = radius * 0.58;
        let prd = (radius * 0.44).max(1.0);
        fill_circle(
            canvas,
            (cx + a.cos() * pr).round() as i32,
            (cy + a.sin() * pr).round() as i32,
            prd.round() as i32,
            outer,
        );
        if radius >= 3.0 {
            fill_circle(
                canvas,
                (cx + a.cos() * pr * 0.85).round() as i32,
                (cy + a.sin() * pr * 0.85).round() as i32,
                (prd * 0.6).round().max(1.0) as i32,
                inner,
            );
            canvas.set_pixel(
                (cx + a.cos() * radius * 0.88).round() as i32,
                (cy + a.sin() * radius * 0.88).round() as i32,
                tip,
            );
        }
    }
    canvas.set_pixel(cx.round() as i32, cy.round() as i32, core);
}

fn paint_dust(
    canvas: &mut IndexedCanvas,
    base_x: f32,
    base_y: f32,
    width: f32,
    height: f32,
    dir: f32,
    fade: f32,
) {
    if width < 2.5 || height < 1.5 || fade >= 1.0 {
        return;
    }
    let lobes = [
        (0.0, -height * 0.36, width * 0.36, height * 0.48),
        (dir * width * 0.28, -height * 0.25, width * 0.30, height * 0.34),
        (dir * width * 0.52, -height * 0.14, width * 0.22, height * 0.22),
        (-dir * width * 0.18, -height * 0.20, width * 0.24, height * 0.26),
    ];
    for y in (base_y - height - 1.0).floor() as i32..=base_y.round() as i32 {
        for x in (base_x - width).floor() as i32..=(base_x + width).ceil() as i32 {
            let (fx, fy) = (x as f32, y as f32);
            if !lobes
                .iter()
                .any(|&(ox, oy, rx, ry)| ((fx - (base_x + ox)) / rx).powi(2) + ((fy - (base_y + oy)) / ry).powi(2) <= 1.0)
            {
                continue;
            }
            if fade > 0.25 && fbm2(fx * 0.22, fy * 0.26, 613) < fade * 0.65 {
                continue;
            }
            let lum = (1.0 - ((fy - (base_y - height)) / height).clamp(0.0, 1.0)) * 0.72 + 0.22 - fade * 0.30;
            canvas.set_pixel(
                x,
                y,
                if lum > 0.60 {
                    52
                } else if lum > 0.36 {
                    51
                } else if lum > 0.15 {
                    50
                } else {
                    49
                },
            );
        }
    }
}

fn apply_sel_out_dust(canvas: &mut IndexedCanvas, outline_idx: u8) {
    let (w, h) = (canvas.width() as i32, canvas.height() as i32);
    let src = canvas.pixels().to_vec();
    let at = |x: i32, y: i32| {
        if x < 0 || y < 0 || x >= w || y >= h {
            0
        } else {
            src[(y * w + x) as usize]
        }
    };
    for y in 0..h {
        for x in 0..w {
            if at(x, y) != 0 {
                continue;
            }
            if [at(x - 1, y), at(x + 1, y), at(x, y - 1), at(x, y + 1)]
                .iter()
                .any(|&v| (49..=52).contains(&v))
            {
                canvas.set_pixel(x, y, outline_idx);
            }
        }
    }
}

/// High-contrast, curl-warped incandescent fire vortex with forked curling flame licks!
/// Zero muddy brown: outer halo uses deep crimson -> scarlet -> fiery orange -> gold -> white core.
#[allow(clippy::too_many_arguments)]
fn render_fire_vortex(
    canvas: &mut IndexedCanvas,
    cx: f32,
    base_y: f32,
    height: f32,
    base_r: f32,
    time: f32,
    ramp: &[u8],
) {
    let x0 = (cx - base_r * 2.5).floor().max(0.0) as i32;
    let x1 = (cx + base_r * 2.5).ceil().min(W as f32 - 1.0) as i32;
    let y0 = (base_y - height - 10.0).floor().max(BAR as f32) as i32;
    let y1 = base_y.round().min(FLOOR_Y as f32 - 1.0) as i32;

    for y in y0..=y1 {
        let up = ((base_y - y as f32) / height.max(1.0)).clamp(0.0, 1.15);
        // Dramatic corkscrew S-sway rising upward
        let sway = (up * 5.8 - time * 6.2).sin() * (3.5 + up * 8.5);
        // Wider swirling vortex base tapering into fierce curling upper tongues
        let half_w = base_r * (1.0 - up * 0.62).max(0.24) * (1.0 + (up * 3.0 - time * 4.5).cos() * 0.14);
        for x in x0..=x1 {
            let fx = x as f32;
            let fy = y as f32;
            // Two-octave curl-like advection so flames form sharp curling licks instead of a smooth cone!
            let wx1 = (fbm2(fx * 0.085, fy * 0.075 + time * 4.6, 301) - 0.5) * (10.0 + up * 19.0);
            let wx2 = (fbm2(fx * 0.16 + 3.7, fy * 0.12 + time * 7.2, 331) - 0.5) * (4.0 + up * 10.0);
            let wy = (fbm2(fx * 0.10 + 7.1, fy * 0.08 + time * 5.4, 307) - 0.5) * 14.0;
            let dx = (fx + wx1 + wx2 - (cx + sway)) / half_w.max(1.0);
            let dy = (up + wy * 0.018).clamp(0.0, 1.25);

            // Base silhouette + sharp turbulent tongues strictly bounded by radial/top envelope
            let rad_clip = (1.0 - dx * dx).clamp(0.0, 1.0);
            let top_clip = (1.0 - (dy / 1.05).powf(1.8)).clamp(0.0, 1.0);
            let env = rad_clip * (1.0 - dy * 0.78).max(0.0);
            let ridge_src = fbm2(fx * 0.12 + (up * 3.2 - time * 4.8), fy * 0.095 + time * 6.8, 313);
            let lick = (1.0 - (ridge_src * 2.0 - 1.0).abs()).powf(1.3);
            let turb_mask = (rad_clip * 1.35).clamp(0.0, 1.0) * top_clip;
            let core_boost = (-dx * dx * 2.4).exp() * (1.0 - up * 0.76).max(0.0) * 0.34;
            let density = env + (lick - 0.38) * (0.48 + up * 0.36) * turb_mask + core_boost;
            if density > 0.24 {
                let heat = ((density - 0.24) / 0.76).clamp(0.0, 1.0);
                let col = dither_ramp_pixel(x as u32, y as u32, heat, ramp, OrderedMatrix::Bayer4x4);
                canvas.set_pixel(x, y, col);
            }
        }
    }
}

// ===========================================================================
// Tiny Crisp 3×5 Pixel Bitmap Font (for Slot 6 of poster_2x.png)
// ===========================================================================

fn glyph_3x5(ch: char) -> [u8; 5] {
    match ch.to_ascii_uppercase() {
        'A' => [0b010, 0b101, 0b111, 0b101, 0b101],
        'B' => [0b110, 0b101, 0b110, 0b101, 0b110],
        'C' => [0b011, 0b100, 0b100, 0b100, 0b011],
        'D' => [0b110, 0b101, 0b101, 0b101, 0b110],
        'E' => [0b111, 0b100, 0b110, 0b100, 0b111],
        'F' => [0b111, 0b100, 0b110, 0b100, 0b100],
        'G' => [0b011, 0b100, 0b101, 0b101, 0b011],
        'H' => [0b101, 0b101, 0b111, 0b101, 0b101],
        'I' => [0b111, 0b010, 0b010, 0b010, 0b111],
        'L' => [0b100, 0b100, 0b100, 0b100, 0b111],
        'M' => [0b101, 0b111, 0b111, 0b101, 0b101],
        'N' => [0b110, 0b101, 0b101, 0b101, 0b101],
        'O' => [0b010, 0b101, 0b101, 0b101, 0b010],
        'P' => [0b110, 0b101, 0b110, 0b100, 0b100],
        'R' => [0b110, 0b101, 0b110, 0b101, 0b101],
        'S' => [0b011, 0b100, 0b010, 0b001, 0b110],
        'T' => [0b111, 0b010, 0b010, 0b010, 0b010],
        'U' => [0b101, 0b101, 0b101, 0b101, 0b111],
        'V' => [0b101, 0b101, 0b101, 0b101, 0b010],
        'X' => [0b101, 0b101, 0b010, 0b101, 0b101],
        '0' => [0b111, 0b101, 0b101, 0b101, 0b111],
        '1' => [0b010, 0b110, 0b010, 0b010, 0b111],
        '2' => [0b110, 0b001, 0b010, 0b100, 0b111],
        '4' => [0b101, 0b101, 0b111, 0b001, 0b001],
        '5' => [0b111, 0b100, 0b110, 0b001, 0b110],
        '6' => [0b011, 0b100, 0b111, 0b101, 0b111],
        '9' => [0b111, 0b101, 0b111, 0b001, 0b110],
        '.' => [0b000, 0b000, 0b000, 0b000, 0b010],
        '-' => [0b000, 0b000, 0b111, 0b000, 0b000],
        _ => [0; 5],
    }
}

fn draw_pixel_text(canvas: &mut IndexedCanvas, text: &str, x: i32, y: i32, scale: i32, col: u8) {
    let mut cx = x;
    for ch in text.chars() {
        let rows = glyph_3x5(ch);
        for (ry, &bits) in rows.iter().enumerate() {
            for rx in 0..3 {
                if (bits >> (2 - rx)) & 1 == 1 {
                    fill_rect(canvas, cx + rx * scale, y + (ry as i32) * scale, scale, scale, col);
                }
            }
        }
        cx += 4 * scale;
    }
}

fn build_poster_title_card(pal: &Palette) -> Result<IndexedCanvas, String> {
    let mut c = IndexedCanvas::new(W, H, pal.clone(), 1)?;
    for y in BAR..(H as i32 - BAR) {
        let t = (y - BAR) as f32 / (H as i32 - BAR * 2) as f32;
        for x in 0..W as i32 {
            let idx = (1.0 + t * 1.4 + (bayer8(x, y) - 0.5) * 0.4).round().clamp(1.0, 3.0) as u8;
            c.set_pixel(x, y, idx);
        }
    }
    // Decorative double hairline frame
    draw_line(&mut c, 12, 16, W as i32 - 13, 16, 14);
    draw_line(&mut c, 12, H as i32 - 17, W as i32 - 13, H as i32 - 17, 14);
    draw_line(&mut c, 12, 16, 12, H as i32 - 17, 14);
    draw_line(&mut c, W as i32 - 13, 16, W as i32 - 13, H as i32 - 17, 14);
    draw_star(&mut c, 12, 16, 4, 2, 17, 19, None);
    draw_star(&mut c, W as i32 - 13, 16, 4, 2, 17, 19, None);
    draw_star(&mut c, 12, H as i32 - 17, 4, 2, 17, 33, None);
    draw_star(&mut c, W as i32 - 13, H as i32 - 17, 4, 2, 17, 33, None);

    draw_pixel_text(&mut c, "DOTFORGE", 49, 28, 3, 17);
    draw_pixel_text(&mut c, "DOTFORGE", 49, 27, 3, 19);
    draw_pixel_text(&mut c, "PURE PROCEDURAL VFX", 58, 48, 1, 33);
    draw_pixel_text(&mut c, "5 STAGES  64 COLORS  1X", 50, 58, 1, 9);

    // 4 crisp 8-swatch color ramp strips showing the strict 64c palette!
    let ramps: [&[u8]; 4] = [
        &[24, 23, 22, 21, 20, 19, 18, 17],
        &[31, 30, 29, 28, 27, 26, 25, 17],
        &[38, 37, 36, 35, 34, 33, 32, 17],
        &[44, 43, 42, 41, 40, 39, 45, 17],
    ];
    for (ri, ramp) in ramps.iter().enumerate() {
        let ry = 71 + (ri as i32) * 7;
        for (si, &col) in ramp.iter().enumerate() {
            fill_rect(&mut c, 24 + (si as i32) * 18, ry, 16, 5, col);
        }
    }
    fill_rect(&mut c, 0, 0, W as i32, BAR, 60);
    fill_rect(&mut c, 0, H as i32 - BAR, W as i32, BAR, 60);
    Ok(c)
}

// ===========================================================================
// 3 Cohesive 64-Color Palettes (Shared Across All 5 Pure-Procedural Stages!)
// Note: Slots 23..24 upgraded to vivid fiery crimson-vermilion (zero muddy brown!)
// ===========================================================================
const PAL_PRIME_HEX: [&str; 64] = [
    "#06060d", "#070914", "#0c1021", "#131933", "#1c2547", "#28345c", "#394873", "#52638c",
    "#7a8ab0", "#bac6e0", "#f0f4ff",
    "#121017", "#1e1a26", "#2d2738", "#40384d", "#584e66", "#756885",
    "#ffffff", "#fffbe0", "#ffe680", "#ffc238", "#ff8d1a", "#f04e16", "#cf211b", "#8a0e1a",
    "#ffe0eb", "#ff99b8", "#ff4f81", "#e61950", "#b80d3d", "#7d082b", "#450518",
    "#e6ffff", "#9ef5ff", "#48e0ff", "#1ab2e6", "#147fbf", "#13528c", "#12325e",
    "#faf0ff", "#dfb5ff", "#bd78ff", "#9442eb", "#6620b8", "#3d1275",
    "#fff6d6", "#ffdc52", "#ff66aa",
    "#110c14", "#28212b", "#403745", "#615669", "#8d8096",
    "#261614", "#422219", "#693520", "#964e26",
    "#122436", "#1a3852", "#265173",
    "#030205", "#d91642", "#9e0c2e", "#1c040b",
];

const PAL_CELESTIAL_HEX: [&str; 64] = [
    "#04060d", "#050914", "#091124", "#0f1c38", "#172a4f", "#213a69", "#2f4e82", "#45689c",
    "#688bb8", "#a8c7e6", "#ebf6ff",
    "#0e121c", "#171f2e", "#222e42", "#31425c", "#455a78", "#617999",
    "#ffffff", "#e8fffa", "#b0ffea", "#5cf0d4", "#1ed1b8", "#10a193", "#0c7078", "#0a4254",
    "#e0f5ff", "#a6e0ff", "#5cc2ff", "#2494f0", "#1668bd", "#10448a", "#0a2757",
    "#fff0f8", "#ffc2e6", "#ff78c4", "#e03898", "#ad1d72", "#781252", "#4d0e3b",
    "#fffbe8", "#ffe89e", "#ffd15c", "#e09d28", "#9c6216", "#5c340b",
    "#eefaff", "#8cf0ff", "#ff82d4",
    "#0c101a", "#222938", "#384359", "#596882", "#8395b0",
    "#142124", "#1d3336", "#2a4a4a", "#3a6661",
    "#1c1936", "#2d2654", "#423678",
    "#020408", "#0c82e6", "#0857a8", "#051426",
];

const PAL_SOLAR_HEX: [&str; 64] = [
    "#080506", "#0d090a", "#171012", "#24191b", "#332324", "#47302e", "#61423b", "#825a4c",
    "#ab7e65", "#d6b090", "#fff0d6",
    "#140e0d", "#241816", "#362420", "#4d332c", "#69463b", "#875c4d",
    "#ffffff", "#fff9e0", "#ffe894", "#ffc83d", "#ff8a18", "#ed4714", "#c91c18", "#800a14",
    "#fff0e0", "#ffc49e", "#ff8248", "#eb4d1e", "#bd2912", "#82140c", "#470808",
    "#f2ecff", "#d4bfff", "#a680ff", "#7845e8", "#5426b8", "#381880", "#220f52",
    "#fff2d6", "#ffd980", "#ffb338", "#e07e16", "#9e4a0c", "#5e2706",
    "#fff8e0", "#ffe066", "#ff7048",
    "#120d0a", "#29221d", "#423830", "#66584b", "#94816f",
    "#261614", "#422219", "#693520", "#964e26",
    "#241c38", "#3b285c", "#543882",
    "#040302", "#e62619", "#a3140e", "#1f0504",
];

// ===========================================================================
// Stage Builders (All Clean Dark Atmospheric Architecture — Zero Characters!)
// ===========================================================================

fn build_courtyard_bg(pal: &Palette, variant: usize) -> Result<(IndexedCanvas, Vec<bool>), String> {
    let mut bg = IndexedCanvas::new(W, H, pal.clone(), 1)?;
    let mut occ = vec![false; (W * H) as usize];
    for y in BAR..FLOOR_Y {
        let t = (y - BAR) as f32 / (FLOOR_Y - BAR) as f32;
        for x in 0..W as i32 {
            bg.set_pixel(
                x,
                y,
                (1.0 + t * 2.3 + (bayer8(x, y) - 0.5) * 0.4).round().clamp(1.0, 4.0) as u8,
            );
        }
    }
    if variant == 3 {
        // Gothic Cathedral interior with pointed lancet stained glass & carved buttresses
        fill_rect(&mut bg, 0, BAR, W as i32, FLOOR_Y - BAR, 11);
        for x in 0..W as i32 {
            for y in BAR..FLOOR_Y {
                if (y % 10 == 0 || (x + (y / 10) * 12) % 24 == 0) && (x < 64 || x > 128) {
                    bg.set_pixel(x, y, 12);
                }
            }
        }
        // Central arched lancet stained glass window (x=66..126)
        for x in 66i32..=126 {
            let dx = (x - 96).abs() as f32 / 30.0;
            let top_y = (10.0f32 + dx.powf(1.6) * 26.0).round() as i32;
            for y in top_y.max(BAR)..FLOOR_Y - 10 {
                let pane = if x == 66 || x == 126 || y == top_y {
                    15
                } else if x == 96 || x == 81 || x == 111 || (y % 14 == 0 && y > 24) {
                    13
                } else if (x - 96).abs() < 8 && y < 44 {
                    37
                } else if y < 38 {
                    4
                } else {
                    3
                };
                bg.set_pixel(x, y, pane);
            }
        }
        // Decorative rose oculus circle inside upper lancet!
        draw_ellipse_ring(&mut bg, 96.0, 34.0, 10.0, 10.0, 14);
        draw_ellipse_ring(&mut bg, 96.0, 34.0, 5.0, 5.0, 13);
        for k in 0..8 {
            let a = k as f32 * (TAU / 8.0);
            draw_line(
                &mut bg,
                (96.0 + a.cos() * 5.0).round() as i32,
                (34.0 + a.sin() * 5.0).round() as i32,
                (96.0 + a.cos() * 10.0).round() as i32,
                (34.0 + a.sin() * 10.0).round() as i32,
                14,
            );
        }
        draw_line(&mut bg, 64, FLOOR_Y - 10, 128, FLOOR_Y - 10, 15);
        // Carved stone side pillars with capitals & bases
        for &px in &[24i32, 156] {
            fill_rect(&mut bg, px, BAR, 12, FLOOR_Y - BAR, 12);
            fill_rect(&mut bg, px - 2, BAR, 16, 4, 14);
            fill_rect(&mut bg, px - 2, FLOOR_Y - 6, 16, 6, 14);
            draw_line(&mut bg, px, BAR + 4, px, FLOOR_Y - 6, 15);
            draw_line(&mut bg, px + 11, BAR + 4, px + 11, FLOOR_Y - 6, 11);
            for y in BAR..FLOOR_Y {
                for x in px..px + 12 {
                    occ[(y as usize) * (W as usize) + (x as usize)] = true;
                }
            }
        }
    } else {
        // Moonlit distant mountain ridge + optional storm monoliths
        if variant != 2 {
            // Move moon cleanly right/upper for qi_beam (variant 1) so muzzle never touches it!
            let (mx, my, mr) = if variant == 1 { (152, 24, 9.5f32) } else { (34, 26, 10.5f32) };
            for y in (my - 12)..=(my + 12) {
                for x in (mx - 12)..=(mx + 12) {
                    let d = (((x - mx) as f32).powi(2) + ((y - my) as f32).powi(2)).sqrt();
                    if d <= mr - 1.0 {
                        bg.set_pixel(
                            x,
                            y,
                            if fbm2(x as f32 * 0.16, y as f32 * 0.16, 108) > 0.58 { 9 } else { 10 },
                        );
                    } else if d <= mr {
                        bg.set_pixel(x, y, 9);
                    }
                }
            }
        }
        // Starfield speckles away from moon
        for s in 0..22 {
            let sx = (hash2(s, 11, 551) * (W as f32 - 8.0) + 4.0) as i32;
            let sy = (hash2(s, 23, 551) * 40.0 + BAR as f32 + 2.0) as i32;
            if bg.get_pixel(sx, sy).unwrap_or(0) <= 3 {
                bg.set_pixel(sx, sy, if s % 4 == 0 { 8 } else { 6 });
            }
        }
        for x in 0..W as i32 {
            let r = (76.0 - (x as f32 * 0.045).sin() * 9.0 - fbm2(x as f32 * 0.04, 1.0, 212) * 12.0).round() as i32;
            for y in r.max(BAR)..FLOOR_Y {
                bg.set_pixel(x, y, if y == r { 4 } else { 2 });
            }
        }
        if variant == 2 {
            // Closer framing monoliths so cyan lightning casts dramatic raycast shadows!
            for &px in &[44i32, 140] {
                fill_rect(&mut bg, px, 44, 8, FLOOR_Y - 44, 12);
                draw_line(&mut bg, px, 44, px + 7, 44, 15);
                draw_line(&mut bg, px + 3, 48, px + 3, FLOOR_Y - 8, 13);
                for y in 44..FLOOR_Y {
                    for x in px..px + 8 {
                        occ[(y as usize) * (W as usize) + (x as usize)] = true;
                    }
                }
            }
        }
    }
    // Wet reflective flagstones
    for y in FLOOR_Y..(H as i32 - BAR) {
        for x in 0..W as i32 {
            let seam = y == FLOOR_Y || ((x + (y - FLOOR_Y) * 2) % 36 == 0);
            bg.set_pixel(x, y, if y == FLOOR_Y { 6 } else if seam { 1 } else { 2 });
        }
    }
    Ok((bg, occ))
}

struct Luts {
    gold: Vec<u8>,
    cyan: Vec<u8>,
    rose: Vec<u8>,
}

fn render_stage_frame(
    stage: usize,
    bg: &IndexedCanvas,
    occ: &[bool],
    sp_pal: &Palette,
    luts: &Luts,
    i: usize,
) -> Result<IndexedCanvas, String> {
    let mut c = bg.clone();
    let mut glow = IndexedCanvas::new(W, H, sp_pal.clone(), 0)?;
    let mut vfx = IndexedCanvas::new(W, H, sp_pal.clone(), 0)?;

    // Determine dynamic light params + active LUT FIRST so we light `bg` cleanly BEFORE VFX!
    let (lx, ly, li, l_hex, cool, use_chroma, cutin, bloom_idx, active_lut, refl_ramp): (
        f32,
        f32,
        f32,
        &str,
        bool,
        bool,
        bool,
        &[u8],
        &[u8],
        &[u8],
    ) = match stage {
        // ── 0: 금강 기공파 (Golden Braided Energy Beam + Mandala Muzzle) ──
        0 => {
            let cut = i == 4;
            let li = if (3..=11).contains(&i) {
                if i == 4 { 0.44 } else if i <= 9 { 0.36 } else { 0.16 }
            } else if i == 1 || i == 2 {
                0.14
            } else {
                0.0
            };
            (
                104.0,
                58.0,
                li,
                "#ffb838",
                false,
                i == 5 || i == 6,
                cut,
                &[17],
                &luts.gold,
                &[54, 55, 20, 18],
            )
        }
        // ── 1: 뇌전 심판 (Sky-Piercing Fractal Judgment Bolt) ──────────────
        1 => {
            let cut = i == 5;
            let li = if (4..=11).contains(&i) {
                match i {
                    5 => 0.62,
                    6 => 0.52,
                    7 | 8 => 0.40,
                    9 => 0.28,
                    _ => 0.14,
                }
            } else if (1..=3).contains(&i) {
                0.16
            } else {
                0.0
            };
            (
                96.0,
                60.0,
                li,
                "#48e0ff",
                true,
                i == 6 || i == 7,
                cut,
                &[17, 32],
                &luts.cyan,
                &[58, 59, 34, 32],
            )
        }
        // ── 2: 업화 선풍 (Curl-Warped Incandescent Fire Vortex) ────────────
        2 => {
            let p = i as f32 / 16.0;
            let li = 0.28 + (p * TAU).sin().max(0.0) * 0.20;
            (
                96.0,
                66.0,
                li,
                "#ff7a24",
                false,
                false,
                false,
                &[17],
                &luts.gold,
                &[23, 22, 20, 18],
            )
        }
        // ── 3: 천상 성광진 (Gothic Cathedral Light Pillar + Octagram) ──────
        3 => {
            let open = if i < 3 {
                (i + 1) as f32 / 3.0
            } else if i > 12 {
                (16 - i) as f32 / 4.0
            } else {
                1.0
            };
            (
                96.0,
                56.0,
                0.34 * open,
                "#ffe080",
                false,
                false,
                false,
                &[17],
                &luts.gold,
                &[54, 55, 20, 18],
            )
        }
        // ── 4: 무극 검기난무 (Calligraphic Blade Hurricane + Katana Cut-in) ─
        _ => {
            let cut = i == 7;
            let li = if (1..=12).contains(&i) { 0.34 } else { 0.0 };
            (
                96.0,
                56.0,
                li,
                "#ff5c96",
                false,
                i == 8 || i == 9,
                cut,
                &[17],
                &luts.rose,
                &[30, 28, 26, 33],
            )
        }
    };

    // 1. Light the BACKGROUND strictly before any VFX compositing!
    // Zero cross-hue bleed onto cyan ribbons, fire tongues, or SNK dust!
    if li > 0.01 && !cutin {
        let (subset, excl): (Vec<u8>, Vec<u8>) = if cool {
            (vec![1, 2, 3, 4, 5, 6, 11, 12, 13, 14, 57, 58, 59], vec![9, 10, 60])
        } else {
            (vec![1, 2, 3, 4, 5, 6, 11, 12, 13, 14, 53, 54, 55, 56], vec![9, 10, 60])
        };
        let light = PointLightSpec {
            x: lx,
            y: ly,
            radius: 62.0,
            color: l_hex.into(),
            intensity: li,
            falloff: 1.85,
            blend: LightBlendMode::Screen,
            matrix: OrderedMatrix::Bayer8x8,
            orbit_radius: 0.0,
            orbit_phase_offset: 0.0,
            orbit_cycles: 1.0,
            pulse_amp: 0.0,
            pulse_cycles: 1.0,
            cast_shadows: true,
            occluder_indices: vec![],
            soft_radius: 1.4,
            occluder_front_lit: 0.88,
            exclude_indices: excl,
            palette_subset: subset,
        };
        apply_point_light(&mut c, &light, Some(occ), i as f32 / 16.0)?;
        apply_dynamic_rim_light(&mut c, &light, occ, if cool { 33 } else { 19 }, i as f32 / 16.0);
    }

    if li > 0.06 && !cutin {
        render_wet_floor_reflection_masked(&mut c, FLOOR_Y + 1, lx, 52.0, i as f32 / 16.0, refl_ramp, Some(occ), None);
    }

    // 2. Render pure-procedural stage VFX layers onto clean `glow` & `vfx` buffers!
    match stage {
        // ── 0: 금강 기공파 ─────────────────────────────────────────────────
        0 => {
            if cutin {
                // Sleek tapered crimson cut-in ribbon behind beam (no flat slab!)
                for y in BAR..(H as i32 - BAR) {
                    for x in 0..W as i32 {
                        let hw = 8.0 + (x as f32 / W as f32) * 8.0;
                        let d = (y as f32 - 58.0).abs();
                        if d < hw {
                            c.set_pixel(x, y, if d > hw * 0.78 { 60 } else { 61 });
                        }
                    }
                }
            }
            // Flaring muzzle mandala + back helix BEFORE beam core!
            if (1..=12).contains(&i) {
                let mr = match i {
                    1 => 6.0,
                    2 => 12.0,
                    3 => 16.5,
                    4..=9 => 19.5,
                    _ => 11.5,
                };
                draw_ellipse_ring(&mut glow, 30.0, 58.0, mr * 0.42, mr, 21);
                draw_ellipse_ring(&mut vfx, 30.0, 58.0, mr * 0.34, mr * 0.86, 19);
                draw_ellipse_ring(&mut vfx, 30.0, 58.0, mr * 0.20, mr * 0.52, 17);
                for k in 0..6 {
                    let a = k as f32 * (TAU / 6.0) + i as f32 * 0.42;
                    draw_spike(
                        &mut vfx,
                        30.0 + a.cos() * mr * 0.32,
                        58.0 + a.sin() * mr * 0.78,
                        a,
                        5.2,
                        1.1,
                        1.2,
                        19,
                    );
                }
            }
            if (3..=12).contains(&i) {
                let len_f = if i == 3 { 0.48 } else { 1.0 };
                let x_end = lerp(30.0, 176.0, len_f);
                let hw = match i {
                    3 => 3.5,
                    4 => 8.0,
                    5..=8 => 9.2,
                    9 => 6.8,
                    10 => 4.5,
                    _ => 2.2,
                };
                // Back-side helix segments (drawn behind beam body!)
                for strand in [0.0f32, PI] {
                    let mut seg = Vec::new();
                    for k in 0..36 {
                        let t = k as f32 / 35.0;
                        let ph = t * TAU * 2.8 - i as f32 * 0.95 + strand;
                        if ph.cos() < 0.05 {
                            let bx = lerp(34.0, x_end - 8.0, t);
                            let by = 58.0 + ph.sin() * (hw + 4.8);
                            seg.push((bx, by, 1.45 * (1.0 - t * 0.2)));
                        } else if seg.len() >= 2 {
                            draw_tapered_ribbon(&mut vfx, &seg, if strand == 0.0 { 36 } else { 29 });
                            seg.clear();
                        } else {
                            seg.clear();
                        }
                    }
                    if seg.len() >= 2 {
                        draw_tapered_ribbon(&mut vfx, &seg, if strand == 0.0 { 36 } else { 29 });
                    }
                }
                // Flared trumpet cone muzzle -> tapered blazing shaft -> aerodynamic spearhead!
                draw_streak(&mut glow, 30.0, 58.0, 50.0, 58.0, hw * 0.65, hw + 5.2, 22);
                draw_streak(&mut glow, 50.0, 58.0, x_end - 8.0, 58.0, hw + 5.2, hw * 0.75, 22);
                draw_streak(&mut vfx, 30.0, 58.0, 48.0, 58.0, hw * 0.45, hw + 0.5, 22);
                draw_streak(&mut vfx, 48.0, 58.0, x_end - 18.0, 58.0, hw + 0.5, hw * 0.90, 21);
                draw_streak(&mut vfx, x_end - 18.0, 58.0, x_end + 3.0, 58.0, hw * 0.90, 0.8, 21);
                draw_streak(&mut vfx, 30.0, 58.0, x_end - 10.0, 58.0, hw * 0.78, hw * 0.68, 20);
                draw_streak(&mut vfx, 30.0, 58.0, x_end - 5.0, 58.0, hw * 0.56, hw * 0.44, 19);
                draw_streak(&mut vfx, 30.0, 58.0, x_end, 58.0, hw * 0.36, hw * 0.24, 18);
                draw_streak(&mut vfx, 30.0, 58.0, x_end + 4.0, 58.0, hw * 0.20, 0.4, 17);
                // Spearhead nose cone at leading edge
                draw_spike(&mut vfx, x_end - 14.0, 58.0, 0.0, 24.0, hw * 0.9, 6.0, 19);
                draw_spike(&mut vfx, x_end - 10.0, 58.0, 0.0, 18.0, hw * 0.5, 4.0, 17);
                // Traveling Mach shock discs rushing down the beam!
                for k in 0..3 {
                    let rt = ((i as f32 * 0.24) + k as f32 * 0.33).rem_euclid(1.0);
                    let rx = lerp(42.0, x_end - 10.0, rt);
                    draw_ellipse_ring(&mut vfx, rx, 58.0, 2.8, hw + 3.5 + (1.0 - rt) * 1.5, 18);
                }
                // Front-side helix ribbons (vivid bright cyan + sakura rose!)
                for strand in [0.0f32, PI] {
                    let mut seg = Vec::new();
                    for k in 0..36 {
                        let t = k as f32 / 35.0;
                        let ph = t * TAU * 2.8 - i as f32 * 0.95 + strand;
                        if ph.cos() >= -0.05 {
                            let bx = lerp(34.0, x_end - 8.0, t);
                            let by = 58.0 + ph.sin() * (hw + 4.8);
                            seg.push((bx, by, 1.8 * (1.0 - t * 0.2)));
                        } else if seg.len() >= 2 {
                            draw_tapered_ribbon(&mut vfx, &seg, if strand == 0.0 { 33 } else { 26 });
                            seg.clear();
                        } else {
                            seg.clear();
                        }
                    }
                    if seg.len() >= 2 {
                        draw_tapered_ribbon(&mut vfx, &seg, if strand == 0.0 { 33 } else { 26 });
                    }
                }
                // Impact shockflare + flying energy sparks + flat-bottomed SNK dust!
                if (4..=10).contains(&i) {
                    draw_star(&mut vfx, x_end as i32 + 2, 58, if i == 4 { 18 } else { 14 }, 8, 17, 19, Some(33));
                    draw_ellipse_ring(&mut vfx, x_end - 2.0, 58.0, 4.5, hw + 7.5, 19);
                    for s in 0..6 {
                        let ang = -1.2 + s as f32 * 0.48 + (i as f32 * 0.15);
                        let dist = 10.0 + ((i - 4) as f32) * 3.5;
                        let sx = x_end + ang.cos() * dist;
                        let sy = 58.0 + ang.sin() * dist;
                        draw_line(&mut vfx, sx.round() as i32, sy.round() as i32, (sx - ang.cos() * 6.0).round() as i32, (sy - ang.sin() * 6.0).round() as i32, if s % 2 == 0 { 18 } else { 33 });
                    }
                    paint_dust(&mut vfx, 34.0, FLOOR_Y as f32 - 1.0, 22.0, (12.0 - (i - 4) as f32 * 1.1).max(2.0), -1.0, (i - 4) as f32 * 0.12);
                    paint_dust(&mut vfx, 162.0, FLOOR_Y as f32 - 1.0, 20.0, (11.0 - (i - 4) as f32 * 0.9).max(2.0), 1.0, (i - 4) as f32 * 0.14);
                }
            }
        }
        // ── 1: 뇌전 심판 ───────────────────────────────────────────────────
        1 => {
            // Roiling billowing thundercloud bank along top sky (lit naturally along underside!)
            let cloud_top = if (4..=9).contains(&i) { 38 } else { 2 };
            let cloud_mid = if (4..=9).contains(&i) { 37 } else { 3 };
            let cloud_rim = if (4..=9).contains(&i) { 34 } else { 5 };
            for y in BAR..34 {
                for x in 0..W as i32 {
                    let fx = x as f32;
                    let fy = y as f32;
                    let edge_fade = 1.0 - ((fx - 96.0).abs() / 98.0).powf(2.2);
                    let billow = 19.0 + (fbm2(fx * 0.06 + i as f32 * 0.08, fy * 0.08, 412) - 0.35) * 18.0;
                    let bot_y = (BAR as f32) + billow * edge_fade.max(0.0);
                    if fy <= bot_y && edge_fade > 0.05 {
                        let dist_from_bot = bot_y - fy;
                        let near_bolt = (1.0 - ((fx - 96.0).abs() / 62.0)).clamp(0.0, 1.0);
                        let col = if dist_from_bot < 2.2 && near_bolt > 0.25 && (4..=9).contains(&i) {
                            cloud_rim
                        } else if dist_from_bot < 5.5 {
                            cloud_mid
                        } else {
                            cloud_top
                        };
                        vfx.set_pixel(x, y, col);
                    }
                }
            }
            if (1..=4).contains(&i) {
                let rr = 26.0 - i as f32 * 4.5;
                draw_ellipse_ring(&mut glow, 96.0, 20.0, rr.max(6.0) * 1.6, 5.0, 34);
                let arc = build_fractal_bolt(74.0, 14.0, 118.0, 20.0, 3, 5.0, 201 + i as u32);
                stroke_tapered_polyline(&mut vfx, &arc, 0.7, 0.3, 33);
            }
            if (4..=11).contains(&i) {
                let w = match i {
                    4 => 1.1,
                    5 => 2.7,
                    6 => 2.3,
                    7 => 1.7,
                    8 => 1.2,
                    _ => 0.65,
                };
                let seed = 901 + (i as u32 / 2) * 19;
                let main_pts = build_fractal_bolt(96.0, BAR as f32 + 2.0, 96.0, FLOOR_Y as f32 - 2.0, 4, 13.0, seed);
                // Crisp outer corona glow + vivid cyan mid + blazing white core!
                stroke_tapered_polyline(&mut glow, &main_pts, w + 3.4, w + 2.4, 36);
                stroke_tapered_polyline(&mut vfx, &main_pts, w + 1.0, w * 0.85 + 0.5, 34);
                stroke_tapered_polyline(&mut vfx, &main_pts, w * 0.55, w * 0.45, 17);

                // Multi-level tapered fractal branches splitting naturally off main trunk!
                if i <= 9 && main_pts.len() >= 14 {
                    let branch_defs = [
                        (3usize, 50.0f32, 68.0f32, 8.0f32, 411u32),
                        (5, 144.0, 72.0, 9.0, 523),
                        (7, 62.0, FLOOR_Y as f32 - 2.0, 7.0, 631),
                        (9, 130.0, FLOOR_Y as f32 - 2.0, 7.0, 743),
                        (11, 78.0, FLOOR_Y as f32 - 2.0, 4.5, 811),
                    ];
                    for (bi, &(pi, tx, ty, amp, bseed)) in branch_defs.iter().enumerate() {
                        let (bx0, by0) = main_pts[pi];
                        let sub = build_fractal_bolt(bx0, by0, tx, ty, 3, amp, bseed + i as u32);
                        stroke_tapered_polyline(&mut glow, &sub, 1.8, 0.8, 36);
                        stroke_tapered_polyline(&mut vfx, &sub, w * 0.45 + 0.35, 0.25, 34);
                        stroke_tapered_polyline(&mut vfx, &sub, w * 0.22, 0.15, if bi % 2 == 0 { 17 } else { 32 });
                        // Secondary micro-twig fork!
                        if sub.len() >= 5 && i <= 7 {
                            let (mx, my) = sub[3];
                            let twig = build_fractal_bolt(mx, my, mx + if tx < 96.0 { -12.0 } else { 12.0 }, my + 12.0, 2, 4.0, bseed + 77 + i as u32);
                            stroke_tapered_polyline(&mut vfx, &twig, 0.45, 0.1, 33);
                        }
                    }
                }
                // Perspective shock rings + bouncing floor sparks!
                let rt = (i - 4) as f32;
                draw_ellipse_ring(&mut glow, 96.0, FLOOR_Y as f32, 16.0 + rt * 9.0, 4.5 + rt * 0.9, 34);
                draw_ellipse_ring(&mut vfx, 96.0, FLOOR_Y as f32, 11.0 + rt * 7.5, 3.6 + rt * 0.8, 32);
                if i == 5 || i == 6 {
                    draw_star(&mut vfx, 96, FLOOR_Y - 2, 18, 9, 17, 33, Some(40));
                    for s in 0..8 {
                        let a = -PI * 0.9 + s as f32 * (PI * 0.8 / 7.0);
                        let len = 8.0 + (s % 3) as f32 * 5.0;
                        draw_line(&mut vfx, 96, FLOOR_Y - 2, (96.0 + a.cos() * len).round() as i32, (FLOOR_Y as f32 - 2.0 + a.sin() * len * 0.8).round() as i32, if s % 2 == 0 { 17 } else { 33 });
                    }
                }
                paint_dust(&mut vfx, 78.0 - rt * 2.4, FLOOR_Y as f32 - 1.0, 17.0, (10.0 - rt * 0.95).max(1.5), -1.0, rt * 0.14);
                paint_dust(&mut vfx, 114.0 + rt * 2.4, FLOOR_Y as f32 - 1.0, 17.0, (10.0 - rt * 0.95).max(1.5), 1.0, rt * 0.14);
            }
            if cutin {
                // Focused storm-column flash around impact axis (keeps delta_max <= 40%!)
                for y in BAR..(H as i32 - BAR) {
                    for x in 56..136 {
                        let d = ((x as f32 - 96.0).abs() / 40.0).clamp(0.0, 1.0);
                        if (1.0 - d) > bayer8(x, y) && c.get_pixel(x, y).unwrap_or(1) <= 4 {
                            c.set_pixel(x, y, 38);
                        }
                    }
                }
            }
        }
        // ── 2: 업화 선풍 ───────────────────────────────────────────────────
        2 => {
            let p = i as f32 / 16.0;
            let h_env = 0.64 + (p * TAU).sin().max(0.0) * 0.36;
            let height = 80.0 * h_env.min(1.0);
            let base_r = 21.0 + (p * TAU).sin().abs() * 5.0;
            let flame_ramp: &[u8] = &[30, 29, 24, 23, 22, 21, 20, 19, 18, 17];

            // Back-side swirling wind/flame ribbons behind vortex!
            for strand in [0.0f32, PI] {
                let mut seg = Vec::new();
                for k in 0..30 {
                    let t = k as f32 / 29.0;
                    let ph = t * TAU * 2.2 - p * TAU * 2.0 + strand;
                    if ph.cos() < 0.05 {
                        let rx = base_r * (1.28 - t * 0.40);
                        let bx = 96.0 + ph.sin() * rx;
                        let by = FLOOR_Y as f32 - 2.0 - t * height * 0.96;
                        seg.push((bx, by, 1.8 * (1.0 - t * 0.45)));
                    } else if seg.len() >= 2 {
                        draw_tapered_ribbon(&mut vfx, &seg, if strand == 0.0 { 29 } else { 23 });
                        seg.clear();
                    } else {
                        seg.clear();
                    }
                }
                if seg.len() >= 2 {
                    draw_tapered_ribbon(&mut vfx, &seg, if strand == 0.0 { 29 } else { 23 });
                }
            }
            // Incandescent curl-warped fire body (zero muddy brown!)
            render_fire_vortex(&mut vfx, 96.0, FLOOR_Y as f32 - 1.0, height, base_r, p * 4.0, flame_ramp);

            // Front-side glowing flame tongues spiraling upward!
            for strand in [0.0f32, PI] {
                let mut seg = Vec::new();
                for k in 0..30 {
                    let t = k as f32 / 29.0;
                    let ph = t * TAU * 2.2 - p * TAU * 2.0 + strand;
                    if ph.cos() >= -0.05 {
                        let rx = base_r * (1.28 - t * 0.40);
                        let bx = 96.0 + ph.sin() * rx;
                        let by = FLOOR_Y as f32 - 2.0 - t * height * 0.96;
                        seg.push((bx, by, 1.45 * (1.0 - t * 0.50)));
                    } else if seg.len() >= 2 {
                        draw_tapered_ribbon(&mut vfx, &seg, if strand == 0.0 { 20 } else { 21 });
                        seg.clear();
                    } else {
                        seg.clear();
                    }
                }
                if seg.len() >= 2 {
                    draw_tapered_ribbon(&mut vfx, &seg, if strand == 0.0 { 20 } else { 21 });
                }
            }
            // Base scorching ring on wet floor
            draw_ellipse_ring(&mut vfx, 96.0, FLOOR_Y as f32, base_r * 1.35, 4.2, 22);
            draw_ellipse_ring(&mut vfx, 96.0, FLOOR_Y as f32, base_r * 0.95, 2.8, 19);
            // Rising fiery velocity ember streaks!
            for k in 0..18 {
                let ep = (p * 1.5 + hash2(k, 1, 777)).rem_euclid(1.0);
                let ex = 96.0 + (ep * 6.5 + k as f32 * 1.4).sin() * (14.0 + ep * 24.0);
                let ey = FLOOR_Y as f32 - 6.0 - ep * 84.0;
                if ey > BAR as f32 + 4.0 {
                    let ecol = if ep < 0.35 { 18 } else if ep < 0.68 { 20 } else { 22 };
                    draw_line(&mut vfx, ex.round() as i32, ey.round() as i32, (ex + (k % 3 - 1) as f32).round() as i32, (ey + 3.0).round() as i32, ecol);
                }
            }
            paint_dust(&mut vfx, 72.0, FLOOR_Y as f32 - 1.0, 22.0, 9.5, -1.0, 0.22);
            paint_dust(&mut vfx, 120.0, FLOOR_Y as f32 - 1.0, 22.0, 9.5, 1.0, 0.22);
        }
        // ── 3: 천상 성광진 ─────────────────────────────────────────────────
        3 => {
            let p = i as f32 / 16.0;
            let open = if i < 3 {
                (i + 1) as f32 / 3.0
            } else if i > 12 {
                (16 - i) as f32 / 4.0
            } else {
                1.0
            };
            let rx = 46.0 * open;
            let ry = 10.5 * open;
            // Intricate rotating perspective floor octagram sigil!
            draw_ellipse_ring(&mut vfx, 96.0, FLOOR_Y as f32, rx, ry, 19);
            draw_ellipse_ring(&mut vfx, 96.0, FLOOR_Y as f32, rx * 0.88, ry * 0.88, 21);
            draw_ellipse_ring(&mut vfx, 96.0, FLOOR_Y as f32, rx * 0.62, ry * 0.62, 18);
            for k in 0..16 {
                let a = p * TAU * 0.5 + k as f32 * (TAU / 16.0);
                let px = (96.0 + a.cos() * rx * 0.94).round() as i32;
                let py = (FLOOR_Y as f32 + a.sin() * ry * 0.94).round() as i32;
                vfx.set_pixel(px, py, 17);
            }
            for sq in 0..2 {
                let rot = p * TAU * 0.5 + sq as f32 * (PI * 0.25);
                for k in 0..4 {
                    let a0 = rot + k as f32 * (PI * 0.5);
                    let a1 = a0 + PI * 0.5;
                    draw_line(
                        &mut vfx,
                        (96.0 + a0.cos() * rx * 0.88).round() as i32,
                        (FLOOR_Y as f32 + a0.sin() * ry * 0.88).round() as i32,
                        (96.0 + a1.cos() * rx * 0.88).round() as i32,
                        (FLOOR_Y as f32 + a1.sin() * ry * 0.88).round() as i32,
                        if sq == 0 { 18 } else { 20 },
                    );
                }
            }
            if (2..=14).contains(&i) {
                let pw = 25.0 * open;
                // Back-side depth-sorted helices BEHIND translucent pillar!
                for strand in [0.0f32, PI] {
                    let mut seg = Vec::new();
                    for k in 0..34 {
                        let t = k as f32 / 33.0;
                        let ph = t * TAU * 1.9 - p * TAU * 2.0 + strand;
                        if ph.cos() < 0.05 {
                            let bx = 96.0 + ph.sin() * (pw + 5.0);
                            let by = lerp(FLOOR_Y as f32, BAR as f32 + 2.0, t);
                            seg.push((bx, by, 1.5 * (t * PI).sin().max(0.15)));
                        } else if seg.len() >= 2 {
                            draw_tapered_ribbon(&mut vfx, &seg, if strand == 0.0 { 22 } else { 36 });
                            seg.clear();
                        } else {
                            seg.clear();
                        }
                    }
                    if seg.len() >= 2 {
                        draw_tapered_ribbon(&mut vfx, &seg, if strand == 0.0 { 22 } else { 36 });
                    }
                }
                // Translucent volumetric gold god-ray curtain (staggered Bayer8x8 dithering -> zero pink!)
                for y in BAR..FLOOR_Y {
                    let yt = (y - BAR) as f32 / (FLOOR_Y - BAR) as f32;
                    let col_w = pw * (0.94 + yt * 0.14);
                    let x0 = (96.0 - col_w).floor() as i32;
                    let x1 = (96.0 + col_w).ceil() as i32;
                    for x in x0..=x1 {
                        let d = ((x as f32 - 96.0) / col_w.max(1.0)).abs();
                        // Shimmering vertical light shafts + soft edge falloff!
                        let ray = ((x as f32 * 0.55 + p * 8.0).sin() * 0.5 + 0.5) * 0.25;
                        let alpha = if d < 0.28 {
                            1.2
                        } else {
                            (1.0 - d * d) * 0.90 + ray * (1.0 - d)
                        };
                        if alpha > bayer8(x, y) * 0.85 + 0.05 {
                            let col = if d < 0.20 && open > 0.65 {
                                17
                            } else if d < 0.42 {
                                18
                            } else if d < 0.68 {
                                19
                            } else {
                                20
                            };
                            glow.set_pixel(x, y, col);
                        }
                    }
                }
                // Front-side crisp glowing golden & celestial cyan helices!
                for strand in [0.0f32, PI] {
                    let mut seg = Vec::new();
                    for k in 0..34 {
                        let t = k as f32 / 33.0;
                        let ph = t * TAU * 1.9 - p * TAU * 2.0 + strand;
                        if ph.cos() >= -0.05 {
                            let bx = 96.0 + ph.sin() * (pw + 5.0);
                            let by = lerp(FLOOR_Y as f32, BAR as f32 + 2.0, t);
                            seg.push((bx, by, 1.95 * (t * PI).sin().max(0.15)));
                        } else if seg.len() >= 2 {
                            draw_tapered_ribbon(&mut vfx, &seg, if strand == 0.0 { 18 } else { 33 });
                            seg.clear();
                        } else {
                            seg.clear();
                        }
                    }
                    if seg.len() >= 2 {
                        draw_tapered_ribbon(&mut vfx, &seg, if strand == 0.0 { 18 } else { 33 });
                    }
                }
                // Sculpted drifting holy feathers + ascending sparkles
                for k in 0..6 {
                    let fp = (p + k as f32 / 6.0).rem_euclid(1.0);
                    let fx = 96.0 + (k as f32 * 2.1 + fp * TAU).sin() * 44.0;
                    let fy = lerp(BAR as f32 + 8.0, FLOOR_Y as f32 - 8.0, fp);
                    draw_feather(&mut vfx, fx, fy, fp * 1.8 + k as f32, 7.5, 21, 18, 17);
                }
                for k in 0..10 {
                    let mp = (p * 1.5 + hash2(k, 3, 912)).rem_euclid(1.0);
                    let mx = 96.0 + (hash2(k, 7, 912) - 0.5) * pw * 2.2;
                    let my = lerp(FLOOR_Y as f32 - 4.0, BAR as f32 + 8.0, mp);
                    vfx.set_pixel(mx.round() as i32, my.round() as i32, if k % 2 == 0 { 17 } else { 32 });
                }
                // Radiant ground pedestal star
                if open > 0.7 {
                    draw_star(&mut vfx, 96, FLOOR_Y - 1, 10, 5, 17, 19, None);
                }
            }
        }
        // ── 4: 무극 검기난무 ───────────────────────────────────────────────
        _ => {
            if cutin {
                // Sleek tapered Katana Zero diagonal cleave (NO ruler stickers or black dashes!)
                for y in BAR..(H as i32 - BAR) {
                    for x in 0..W as i32 {
                        let t = x as f32 / W as f32;
                        let ly = lerp(84.0, 28.0, t);
                        let hw = 6.5 + (t * PI).sin() * 4.5;
                        let d = (y as f32 - ly).abs();
                        if d < hw {
                            c.set_pixel(x, y, if d > hw * 0.82 { 60 } else { 61 });
                        } else if d < hw + 18.0 && (1.0 - (d - hw) / 18.0) > bayer8(x, y) && c.get_pixel(x, y).unwrap_or(1) <= 4 {
                            c.set_pixel(x, y, 63);
                        }
                    }
                }
            }
            // 5 sweeping calligraphic crescent arcs safely bounded inside letterbox!
            let arcs: [(f32, f32, f32, f32, f32, f32, usize); 5] = [
                (96.0, 58.0, 62.0, 22.0, -0.32, -2.4, 1),
                (96.0, 60.0, 54.0, 24.0, 0.42, -1.8, 3),
                (96.0, 56.0, 64.0, 24.0, -0.82, -2.5, 5),
                (96.0, 58.0, 68.0, 22.0, 0.14, -2.2, 6),
                (96.0, 56.0, 72.0, 25.0, -0.24, -2.5, 9),
            ];
            for (ai, &(cx, cy, rx, ry, rot, a0, sf)) in arcs.iter().enumerate() {
                if i >= sf && i <= sf + 5 {
                    let age = (i - sf) as f32;
                    let hw = if cutin { (4.8 - age * 0.7).max(1.2) } else { (6.6 - age * 1.1).max(1.2) };
                    let scan = if age >= 3.0 || cutin { Some(2) } else { None };
                    draw_crescent_arc(
                        &mut glow,
                        cx,
                        cy,
                        rx + 2.0,
                        ry + 1.0,
                        rot,
                        a0,
                        a0 + 2.5,
                        hw + 2.2,
                        0.74,
                        Some(2),
                        if ai % 2 == 0 { 34 } else { 27 },
                    );
                    draw_crescent_arc(
                        &mut vfx,
                        cx,
                        cy,
                        rx,
                        ry,
                        rot,
                        a0,
                        a0 + 2.5,
                        hw,
                        0.78,
                        scan,
                        if ai % 2 == 0 { 27 } else { 33 },
                    );
                    draw_crescent_arc(
                        &mut vfx,
                        cx,
                        cy,
                        rx,
                        ry,
                        rot,
                        a0 + 0.25,
                        a0 + 2.4,
                        hw * 0.45,
                        0.80,
                        None,
                        17,
                    );
                }
            }
            // Razor diagonal finisher cut needle + ORGANIC scattered plum blossoms!
            if (6..=12).contains(&i) {
                let hw = match i {
                    6 => 1.5,
                    7 => 3.2,
                    8 => 2.5,
                    9 => 1.8,
                    _ => 0.8,
                };
                draw_needle(&mut vfx, 8.0, 84.0, 184.0, 28.0, hw, 27, 17);
                if i == 7 || i == 8 {
                    draw_star(&mut vfx, 96, 56, 19, 9, 17, 26, Some(33));
                }
                let bt = (i - 6) as f32;
                let blossoms: [(f32, f32, f32, f32); 9] = [
                    (0.14, -12.0, 3.6, 0.3),
                    (0.24, 9.0, 5.2, 1.1),
                    (0.35, -7.0, 2.8, 2.4),
                    (0.45, 14.0, 4.4, 0.8),
                    (0.56, -15.0, 5.4, 1.9),
                    (0.67, 7.0, 3.2, 2.9),
                    (0.76, -8.0, 4.8, 0.5),
                    (0.84, 13.0, 3.0, 1.7),
                    (0.92, -4.0, 2.2, 2.2),
                ];
                for (k, &(t, perp, r0, r_off)) in blossoms.iter().enumerate() {
                    let drift = if perp > 0.0 { 1.0 } else { -1.0 };
                    let bx = lerp(14.0, 178.0, t) + (k as f32 * 1.7).cos() * bt * 2.1;
                    let by = lerp(84.0, 28.0, t) + perp + drift * bt * 1.4;
                    draw_plum_blossom(
                        &mut vfx,
                        bx,
                        by,
                        (r0 - bt * 0.4).max(1.3),
                        r_off + bt * 0.25,
                        27,
                        25,
                        46,
                        17,
                    );
                }
            }
        }
    }

    // 3. Hue-locked additive glow + Sel-Out dust + crisp VFX composite!
    composite_lut(&mut c, &glow, active_lut, 0);
    apply_sel_out_dust(&mut vfx, 48);
    composite_opaque(&mut c, &vfx, 0);

    // 4. Optional tight chromatic aberration (kept strictly right of moon!)
    if use_chroma {
        let ab = ChromaticAberration {
            offset_a: [-2, 0],
            offset_b: None,
            tint_a: if cool { "#24beff".into() } else { "#ff3b74".into() },
            tint_b: if cool { "#ff78c4".into() } else { "#48e0ff".into() },
            radial_center: Some([lx, ly]),
            mix: 0.58,
            edge_only: true,
            threshold: 0.26,
            pulse_amp: 0.0,
            pulse_cycles: 1.0,
            matrix: OrderedMatrix::None,
            only_on: None,
            palette_subset: vec![],
            region: Some(if stage == 0 { [48, 38, 134, 42] } else { [56, 16, 128, 78] }),
        };
        ab.apply(&mut c, 0.0)?;
    }

    // 5. Crisp local emissive bloom strictly on peak hot core pixels!
    if !cutin {
        apply_emissive_bloom(&mut c, bloom_idx, 3, 0.22, Some(l_hex), OrderedMatrix::Bayer8x8)?;
    }
    fill_rect(&mut c, 0, 0, W as i32, BAR, 60);
    fill_rect(&mut c, 0, H as i32 - BAR, W as i32, BAR, 60);
    Ok(c)
}

fn write_html_viewer(manifest_json: &str) -> Result<(), String> {
    let html = format!(
        r##"<!DOCTYPE html>
<html lang="ko">
<head>
<meta charset="utf-8">
<title>dotforge — 순수 절차적 64색 VFX 5대 마스터피스</title>
<style>
  :root {{ --bg:#07080f; --panel:#101320; --line:#262d47; --fg:#f2f4ff; --mut:#919cb8; --acc:#48e0ff; }}
  * {{ box-sizing:border-box; }}
  body {{ margin:0; padding:18px; font-family:system-ui,-apple-system,sans-serif; background:var(--bg); color:var(--fg); }}
  h1 {{ font-size:19px; margin:0 0 6px; }}
  .sub {{ color:var(--mut); font-size:12.5px; margin-bottom:12px; }}
  .tabs {{ display:flex; gap:6px; flex-wrap:wrap; margin-bottom:12px; }}
  button, select {{ background:#181e33; color:var(--fg); border:1px solid var(--line); border-radius:6px; padding:6px 11px; font-size:12px; cursor:pointer; }}
  button.active {{ background:var(--acc); border-color:var(--acc); color:#041018; font-weight:700; }}
  .card {{ background:var(--panel); border:1px solid var(--line); border-radius:10px; padding:14px; margin-bottom:12px; }}
  .row {{ display:flex; gap:10px; align-items:center; flex-wrap:wrap; margin-bottom:10px; }}
  .badge {{ font:700 11px monospace; padding:3px 9px; border-radius:99px; background:#0d3b2e; color:#6bffb8; }}
  .stageWrap {{ display:flex; gap:16px; flex-wrap:wrap; justify-content:center; align-items:center; background:#04050a; border:1px solid var(--line); border-radius:8px; padding:14px; min-height:260px; }}
  canvas.px {{ image-rendering:pixelated; image-rendering:crisp-edges; background:#000; border:1px solid #2b3554; }}
  .strip {{ display:flex; gap:5px; overflow-x:auto; padding:6px 0; }}
  .th {{ flex:0 0 auto; cursor:pointer; border:2px solid transparent; border-radius:4px; padding:2px; background:#0a0d17; text-align:center; }}
  .th.cur {{ border-color:#48e0ff; }}
  .th em {{ display:block; font:10px monospace; color:var(--mut); font-style:normal; margin-top:2px; }}
  label.chk {{ display:flex; align-items:center; gap:4px; font-size:12px; color:#d2dcf5; cursor:pointer; }}
</style>
</head>
<body>
<h1>dotforge · 100% 순수 절차적 VFX 5대 쇼케이스 (64색 · 1× 정수 격자 · 원화 0)</h1>
<div class="sub">금강 기공파 · 뇌전 심판 · 업화 선풍 · 천상 성광진 · 무극 검기난무 (+ 연속 릴 디졸브 &amp; 3팔레트 즉시 스왑)</div>
<div class="tabs" id="tabs"></div>
<div class="card">
  <div class="row">
    <strong id="title"></strong>
    <span class="badge" id="pass"></span>
    <span id="clock" style="margin-left:auto;font:700 12px monospace;color:#ffe680"></span>
  </div>
  <div class="row">
    <select id="palSel"></select>
    <label class="chk"><input type="checkbox" id="cmp"> 3팔레트 동시 비교</label>
    <label class="chk">배율
      <select id="zoom"><option value="1">1×</option><option value="2">2×</option><option value="3" selected>3×</option><option value="4">4×</option></select>
    </label>
    <label class="chk">속도
      <select id="rate"><option value="0.25">0.25×</option><option value="0.5">0.5×</option><option value="1" selected>1×</option></select>
    </label>
    <button id="play">일시정지</button><button id="prev">◀</button><button id="next">▶</button>
  </div>
  <div class="stageWrap" id="stageWrap"></div>
  <div class="strip" id="strip"></div>
</div>
<script>
const DATA = {manifest_json};
const ALPH = "0123456789ABCDEFGHIJKLMNOPQRSTUVWXYZabcdefghijklmnopqrstuvwxyz-_";
const B64_MAP = new Uint8Array(128);
for (let i = 0; i < ALPH.length; i++) B64_MAP[ALPH.charCodeAt(i)] = i;
const $ = id => document.getElementById(id);
function decodeRLE(str, len) {{
  const out = new Uint8Array(len); let pos = 0; const parts = str.split(',');
  for (let p = 0; p < parts.length; p++) {{
    const s = parts[p]; const v = B64_MAP[s.charCodeAt(0)];
    const cnt = s.length > 1 ? parseInt(s.slice(1), 10) : 1;
    out.fill(v, pos, pos + cnt); pos += cnt;
  }}
  return out;
}}
function hexToRgb(h) {{ const n = parseInt(h.slice(1), 16); return [(n>>16)&255,(n>>8)&255,n&255]; }}
const LEN = DATA.w * DATA.h;
DATA.stages.forEach(s => s._px = s.frames.map(r => decodeRLE(r, LEN)));
const ALL_PX = [].concat(...DATA.stages.map(s => s._px));
const TABS = DATA.stages.map(s => ({{ name: s.short, label: s.label, frames: s._px, colors: s.colors, pass: s.gif_pass }}));
TABS.push({{ name: '전체 릴 (80f)', label: '5대 순수 절차적 VFX 연속 시연', frames: ALL_PX, colors: DATA.reel_colors, pass: DATA.reel_pass }});
let tabIdx = 0, palIdx = 0, cmp = false, playing = true, fi = 0, acc = 0, lastTs = 0;
DATA.palettes.forEach((p, i) => {{ const o = document.createElement('option'); o.value = i; o.textContent = p.name; $('palSel').appendChild(o); }});
function curTab() {{ return TABS[tabIdx]; }}
function drawIdx(cv, palHex, px) {{
  const ctx = cv.getContext('2d'); const img = ctx.createImageData(DATA.w, DATA.h); const d = img.data;
  const rgb = palHex.map(hexToRgb);
  for (let i = 0; i < px.length; i++) {{ const c = rgb[px[i]]; const o = i * 4; d[o]=c[0]; d[o+1]=c[1]; d[o+2]=c[2]; d[o+3]=255; }}
  ctx.putImageData(img, 0, 0);
}}
function rebuildTabs() {{
  $('tabs').innerHTML = TABS.map((t, i) => `<button class="${{i===tabIdx?'active':''}}" data-i="${{i}}">${{t.name}}</button>`).join('');
  $('tabs').querySelectorAll('button').forEach(b => b.onclick = () => {{ tabIdx = +b.dataset.i; fi = 0; rebuildTabs(); buildCanvases(); rebuildStrip(); render(); }});
}}
function buildCanvases() {{
  const wrap = $('stageWrap'); wrap.innerHTML = ''; const z = +$('zoom').value;
  const list = cmp ? DATA.palettes : [DATA.palettes[palIdx]];
  for (let i = 0; i < list.length; i++) {{
    const box = document.createElement('div'); box.style.textAlign = 'center';
    const cv = document.createElement('canvas'); cv.className = 'px'; cv.width = DATA.w; cv.height = DATA.h;
    const sc = cmp ? Math.min(z, 2) : z; cv.style.width = (DATA.w*sc)+'px'; cv.style.height = (DATA.h*sc)+'px';
    cv.dataset.pal = cmp ? i : palIdx; box.appendChild(cv);
    if (list.length > 1) {{ const cap = document.createElement('div'); cap.style.cssText='font:700 12px monospace;color:#ffe680;margin-top:6px'; cap.textContent = list[i].name; box.appendChild(cap); }}
    wrap.appendChild(box);
  }}
}}
function rebuildStrip() {{
  const t = curTab(); const strip = $('strip'); strip.innerHTML = '';
  const step = t.frames.length > 24 ? 4 : 1;
  for (let i = 0; i < t.frames.length; i += step) {{
    const el = document.createElement('div'); el.className = 'th'+(i===fi?' cur':'');
    const cv = document.createElement('canvas'); cv.className = 'px'; cv.width = DATA.w; cv.height = DATA.h;
    cv.style.width='80px'; cv.style.height='50px'; drawIdx(cv, DATA.palettes[palIdx].colors, t.frames[i]);
    const em = document.createElement('em'); em.textContent = 'F' + String(i+1).padStart(2,'0');
    el.appendChild(cv); el.appendChild(em); el.onclick = () => {{ fi = i; playing = false; $('play').textContent='재생'; render(); }};
    strip.appendChild(el);
  }}
}}
function render() {{
  const t = curTab(); fi = fi % t.frames.length;
  $('title').textContent = `${{t.label}} (${{t.frames.length}}f)`;
  $('pass').textContent = `${{t.colors}}색 / 상한 64 · GIF ${{(t.pass?'PASS':'CHECK')}}`;
  $('clock').textContent = `F${{String(fi+1).padStart(2,'0')}} / ${{t.frames.length}}`;
  $('stageWrap').querySelectorAll('canvas').forEach(cv => drawIdx(cv, DATA.palettes[+cv.dataset.pal].colors, t.frames[fi]));
}}
$('palSel').onchange = e => {{ palIdx=+e.target.value; rebuildStrip(); render(); }};
$('cmp').onchange = e => {{ cmp=e.target.checked; buildCanvases(); render(); }};
$('zoom').onchange = () => {{ buildCanvases(); render(); }};
$('play').onclick = () => {{ playing=!playing; $('play').textContent=playing?'일시정지':'재생'; }};
$('prev').onclick = () => {{ const n=curTab().frames.length; playing=false; $('play').textContent='재생'; fi=(fi+n-1)%n; render(); }};
$('next').onclick = () => {{ const n=curTab().frames.length; playing=false; $('play').textContent='재생'; fi=(fi+1)%n; render(); }};
function loop(ts) {{
  if (lastTs && playing) {{ acc += (ts - lastTs) / 1000 * 14 * +$('rate').value; if (acc >= 1) {{ fi = (fi + Math.floor(acc)) % curTab().frames.length; acc %= 1; render(); }} }}
  lastTs = ts; requestAnimationFrame(loop);
}}
rebuildTabs(); buildCanvases(); rebuildStrip(); render(); requestAnimationFrame(loop);
</script>
</body>
</html>
"##,
        manifest_json = manifest_json
    );
    fs::write(Path::new(OUT_DIR).join("index.html"), html).map_err(|e| e.to_string())
}

fn main() -> Result<(), Box<dyn std::error::Error>> {
    fs::create_dir_all(OUT_DIR)?;
    let sp_pal = make_pal64("pp_sp64", &PAL_PRIME_HEX, Some(0))?;
    let pals = [
        ("Prime · Gold/Crimson/Cyan", make_pal64("pp_prime64", &PAL_PRIME_HEX, None)?),
        ("Celestial · Jade/Ice/Rose", make_pal64("pp_cel64", &PAL_CELESTIAL_HEX, None)?),
        ("Solar · Amber/Vermilion/Violet", make_pal64("pp_solar64", &PAL_SOLAR_HEX, None)?),
    ];
    let luts = Luts {
        gold: build_lut_hue_locked(&pals[0].1, 0.58, &[1, 2, 3, 4, 11, 12, 53, 54, 55, 22, 21, 20, 19, 18, 17]),
        cyan: build_lut_hue_locked(&pals[0].1, 0.58, &[1, 2, 3, 4, 5, 57, 58, 59, 38, 37, 36, 35, 34, 33, 32, 17]),
        rose: build_lut_hue_locked(&pals[0].1, 0.58, &[1, 2, 3, 4, 31, 30, 29, 28, 27, 26, 25, 34, 33, 17]),
    };

    let defs = [
        ("qi_beam", "01·기공파", "01 · 금강 기공파 (Golden Braided Qi Cannon)", 1usize, 5usize),
        ("lightning", "02·뇌전", "02 · 뇌전 심판 (Sky-Piercing Fractal Bolt)", 2, 5),
        ("fire_vortex", "03·업화", "03 · 업화 선풍 (Curl-Warped Fire Vortex)", 0, 6),
        ("holy_pillar", "04·성광진", "04 · 천상 성광진 (Cathedral Pillar & Sigil)", 3, 7),
        ("blade_storm", "05·검기난무", "05 · 무극 검기난무 (Calligraphic Blade Storm)", 0, 7),
    ];

    let mut stage_seqs: Vec<Vec<IndexedCanvas>> = Vec::new();
    let mut poster_tiles = Vec::new();
    let mut stages_json = Vec::new();
    println!("=== Pure Procedural 64-Color VFX Validation ===");
    for (si, &(id, short, label, bg_var, peak)) in defs.iter().enumerate() {
        let (bg, occ) = build_courtyard_bg(&pals[0].1, bg_var)?;
        let mut frames = Vec::new();
        for i in 0..16 {
            let sc = render_stage_frame(si, &bg, &occ, &sp_pal, &luts, i)?;
            sc.validate_palette_lock()?;
            frames.push(sc);
        }
        save_sheet(
            &frames,
            4,
            &pals[0].1,
            &format!("{OUT_DIR}/{id}_sheet.png"),
            &format!("{OUT_DIR}/{id}_sheet_2x.png"),
        )?;
        save_upscaled_png(&frames[peak], format!("{OUT_DIR}/{id}_peak_4x.png"), 4)?;
        poster_tiles.push(frames[peak].clone());
        let mut tl = frames.clone();
        tl.push(frames[0].clone());
        save_frames_gif(&tl, &[], 5, 2, format!("{OUT_DIR}/{id}_anim.gif"))?;
        let sr = validate_png_file(format!("{OUT_DIR}/{id}_sheet.png"), MAX_COLORS)?;
        let gr = validate_gif_file(format!("{OUT_DIR}/{id}_anim.gif"), MAX_COLORS)?;
        println!(
            "  {short}: sheet=({}c, 8-orphan={:.2}%, pass={}) | gif=({}f, max_c={}, delta_max={:.1}%, seam={:.2}x, pass={})",
            sr.unique_colors,
            sr.true_orphan_8_ratio * 100.0,
            sr.passed,
            gr.frame_count,
            gr.max_frame_colors,
            gr.max_frame_delta_pct,
            gr.seam_smoothness_ratio,
            gr.passed
        );
        for w in &gr.warnings {
            println!("    WARN: {w}");
        }
        stages_json.push(json!({
            "id": id,
            "short": short,
            "label": label,
            "colors": sr.unique_colors,
            "gif_pass": gr.passed,
            "frames": frames.iter().map(|f| encode_rle64(f.pixels())).collect::<Vec<_>>(),
        }));
        stage_seqs.push(frames);
    }

    // Poster (3×2 with crisp pixel-art title/swatch card in slot 6!)
    poster_tiles.push(build_poster_title_card(&pals[0].1)?);
    save_sheet(
        &poster_tiles,
        3,
        &pals[0].1,
        &format!("{OUT_DIR}/poster.png"),
        &format!("{OUT_DIR}/poster_2x.png"),
    )?;

    // Build seamless reel with 3-frame Bayer8x8 ordered-dither dissolve transitions!
    let mut reel_tl = Vec::new();
    for si in 0..stage_seqs.len() {
        reel_tl.extend(stage_seqs[si].iter().cloned());
        let next_si = (si + 1) % stage_seqs.len();
        let a = &stage_seqs[si][15];
        let b = &stage_seqs[next_si][0];
        for t in [0.25f32, 0.50, 0.75] {
            reel_tl.push(bayer_dissolve(a, b, t)?);
        }
    }
    reel_tl.push(stage_seqs[0][0].clone());

    save_frames_gif(&reel_tl, &[], 5, 2, format!("{OUT_DIR}/pure_procedural_prime_reel.gif"))?;
    let r_cel: Vec<_> = reel_tl.iter().map(|f| swap_clone(f, &pals[1].1)).collect::<Result<_, _>>()?;
    save_frames_gif(&r_cel, &[], 5, 2, format!("{OUT_DIR}/pure_procedural_celestial_reel.gif"))?;
    let r_sol: Vec<_> = reel_tl.iter().map(|f| swap_clone(f, &pals[2].1)).collect::<Result<_, _>>()?;
    save_frames_gif(&r_sol, &[], 5, 2, format!("{OUT_DIR}/pure_procedural_solar_reel.gif"))?;

    let rr = validate_gif_file(format!("{OUT_DIR}/pure_procedural_prime_reel.gif"), MAX_COLORS)?;
    println!(
        "  REEL ({}f): max_c={}, delta_max={:.1}%, seam={:.2}x, pass={}",
        rr.frame_count, rr.max_frame_colors, rr.max_frame_delta_pct, rr.seam_smoothness_ratio, rr.passed
    );
    for w in &rr.warnings {
        println!("    WARN: {w}");
    }

    let manifest = json!({
        "w": W,
        "h": H,
        "palettes": pals.iter().map(|(n, p)| json!({"name": n, "colors": pal_hex(p)})).collect::<Vec<_>>(),
        "stages": stages_json,
        "reel_colors": rr.max_frame_colors,
        "reel_pass": rr.passed,
    });
    let manifest_str = serde_json::to_string(&manifest)?;
    fs::write(format!("{OUT_DIR}/manifest.json"), serde_json::to_string_pretty(&manifest)?)?;
    write_html_viewer(&manifest_str)?;
    Ok(())
}
