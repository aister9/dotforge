use dotforge_core::{
    anim::{save_frames_gif, save_sprite_sheet_png},
    color::Rgba8,
    complement::ChromaticAberration,
    dither::OrderedMatrix,
    export::{save_indexed_png, save_upscaled_png},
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

const OUT_DIR: &str = "output/sakura_metsu";
const MAX_COLORS: usize = 64;
const W: u32 = 192;
const H: u32 = 120;
const BAR: i32 = 8;
const FLOOR_Y: i32 = 98;
const B64_ALPH: &[u8; 64] = b"0123456789ABCDEFGHIJKLMNOPQRSTUVWXYZabcdefghijklmnopqrstuvwxyz-_";

// ===========================================================================
// Shared Deterministic Helpers, Calligraphic Ribbons, Blossoms & Glyphs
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
    (a + (b - a) * ux) + ((c + (d - c) * ux) - (a + (b - a) * ux)) * uy
}

#[inline]
fn fbm2(x: f32, y: f32, seed: u32) -> f32 {
    smooth_noise(x, y, seed) * 0.60
        + smooth_noise(x * 2.07 + 4.9, y * 2.03 - 3.1, seed + 17) * 0.28
        + smooth_noise(x * 4.11 - 1.9, y * 4.07 + 6.3, seed + 41) * 0.12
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
        .map(|c| if c.a == 0 { "transparent".into() } else { format!("#{:02x}{:02x}{:02x}", c.r, c.g, c.b) })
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

fn draw_tapered_ribbon(canvas: &mut IndexedCanvas, nodes: &[(f32, f32, f32)], color: u8) {
    if nodes.len() < 2 { return; }
    let n = nodes.len();
    let mut lp = Vec::with_capacity(n);
    let mut rp = Vec::with_capacity(n);
    for i in 0..n {
        let (ax, ay, _) = nodes[i.saturating_sub(1)];
        let (bx, by, _) = nodes[(i + 1).min(n - 1)];
        let dx = bx - ax;
        let dy = by - ay;
        let len = (dx * dx + dy * dy).sqrt().max(1e-4);
        let nx = -dy / len;
        let ny = dx / len;
        let (px, py, hw) = nodes[i];
        lp.push((px + nx * hw, py + ny * hw));
        rp.push((px - nx * hw, py - ny * hw));
    }
    for i in 0..(n - 1) {
        if nodes[i].2.max(nodes[i + 1].2) < 0.55 {
            draw_line(canvas, nodes[i].0.round() as i32, nodes[i].1.round() as i32, nodes[i + 1].0.round() as i32, nodes[i + 1].1.round() as i32, color);
        } else {
            fill_polygon(
                canvas,
                &[
                    (lp[i].0.round() as i32, lp[i].1.round() as i32),
                    (lp[i + 1].0.round() as i32, lp[i + 1].1.round() as i32),
                    (rp[i + 1].0.round() as i32, rp[i + 1].1.round() as i32),
                    (rp[i].0.round() as i32, rp[i].1.round() as i32),
                ],
                color,
            );
        }
    }
}

fn draw_spike(canvas: &mut IndexedCanvas, ox: f32, oy: f32, ang: f32, len: f32, hw: f32, back: f32, color: u8) {
    let ca = ang.cos();
    let sa = ang.sin();
    let (px, py) = (-sa, ca);
    fill_polygon(
        canvas,
        &[
            ((ox + ca * len).round() as i32, (oy + sa * len).round() as i32),
            ((ox + px * hw).round() as i32, (oy + py * hw).round() as i32),
            ((ox - ca * back).round() as i32, (oy - sa * back).round() as i32),
            ((ox - px * hw).round() as i32, (oy - py * hw).round() as i32),
        ],
        color,
    );
}

#[allow(clippy::too_many_arguments)]
fn draw_star_flare(canvas: &mut IndexedCanvas, cx: i32, cy: i32, arm: i32, diag: i32, core_idx: u8, rim_idx: u8, glow_idx: Option<u8>) {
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
        draw_spike(canvas, cx as f32, cy as f32, 0.0, arm as f32 * 0.65, 1.25, arm as f32 * 0.65, core_idx);
        draw_spike(canvas, cx as f32, cy as f32, PI * 0.5, arm as f32 * 0.65, 1.25, arm as f32 * 0.65, core_idx);
    }
    canvas.set_pixel(cx, cy, core_idx);
    if arm >= 2 {
        canvas.set_pixel(cx - 1, cy, core_idx);
        canvas.set_pixel(cx + 1, cy, core_idx);
        canvas.set_pixel(cx, cy - 1, core_idx);
        canvas.set_pixel(cx, cy + 1, core_idx);
    }
}

fn draw_needle_slash(canvas: &mut IndexedCanvas, x0: f32, y0: f32, x1: f32, y1: f32, hw: f32, rim_col: u8, core_col: u8) {
    let mx = (x0 + x1) * 0.5;
    let my = (y0 + y1) * 0.5;
    draw_tapered_ribbon(canvas, &[(x0, y0, 0.15), (lerp(x0, mx, 0.45), lerp(y0, my, 0.45), hw * 0.72 + 1.0), (mx, my, hw + 1.2), (lerp(mx, x1, 0.55), lerp(my, y1, 0.55), hw * 0.72 + 1.0), (x1, y1, 0.15)], rim_col);
    draw_tapered_ribbon(canvas, &[(x0, y0, 0.1), (mx, my, hw), (x1, y1, 0.1)], core_col);
}

#[allow(clippy::too_many_arguments)]
fn draw_plum_blossom(canvas: &mut IndexedCanvas, cx: f32, cy: f32, radius: f32, rot: f32, outer: u8, inner: u8, core: u8, tip: u8) {
    if radius < 1.8 {
        let (ix, iy) = (cx.round() as i32, cy.round() as i32);
        canvas.set_pixel(ix, iy, inner);
        if radius > 1.1 { canvas.set_pixel(ix + 1, iy, outer); }
        return;
    }
    for k in 0..5 {
        let a = rot + (k as f32) * (TAU / 5.0);
        let pr = radius * 0.58;
        let p_rad = (radius * 0.44).max(1.0);
        fill_circle(canvas, (cx + a.cos() * pr).round() as i32, (cy + a.sin() * pr).round() as i32, p_rad.round() as i32, outer);
        if radius >= 3.0 {
            fill_circle(canvas, (cx + a.cos() * pr * 0.85).round() as i32, (cy + a.sin() * pr * 0.85).round() as i32, (p_rad * 0.6).round().max(1.0) as i32, inner);
            canvas.set_pixel((cx + a.cos() * radius * 0.88).round() as i32, (cy + a.sin() * radius * 0.88).round() as i32, tip);
        }
    }
    canvas.set_pixel(cx.round() as i32, cy.round() as i32, core);
}

fn draw_petal(canvas: &mut IndexedCanvas, cx: f32, cy: f32, ang: f32, len: f32, col: u8, hi: u8) {
    let (ca, sa) = (ang.cos(), ang.sin());
    let (px, py) = (-sa, ca);
    let hw = (len * 0.42).max(0.55);
    fill_polygon(
        canvas,
        &[
            ((cx + ca * len).round() as i32, (cy + sa * len).round() as i32),
            ((cx + px * hw).round() as i32, (cy + py * hw).round() as i32),
            ((cx - ca * len * 0.65).round() as i32, (cy - sa * len * 0.65).round() as i32),
            ((cx - px * hw * 0.6).round() as i32, (cy - py * hw * 0.6).round() as i32),
        ],
        col,
    );
    canvas.set_pixel((cx + ca * len * 0.6).round() as i32, (cy + sa * len * 0.6).round() as i32, hi);
}

/// Draw calligraphic brush kanji `滅` (Destroy / Metsu) into a `mask` canvas (`0` or `1`)
/// using canonical brush strokes: `氵` + `厂` + `一` + `火` + `戈`!
fn build_kanji_metsu_mask(ox: f32, oy: f32, scale: f32) -> IndexedCanvas {
    let pal = Palette::from_hex("mask", &["#000000", "#ffffff"], 2, Some(0)).unwrap();
    let mut m = IndexedCanvas::new(W, H, pal, 0).unwrap();
    let s = |pts: &[(f32, f32, f32)]| -> Vec<(f32, f32, f32)> {
        pts.iter().map(|&(x, y, w)| (ox + x * scale, oy + y * scale, w * scale)).collect()
    };

    // 1. Left radical 氵 (3 water drops + sweeping upward tail)
    draw_tapered_ribbon(&mut m, &s(&[(4.0, 8.0, 1.8), (9.0, 12.5, 2.5), (10.5, 14.0, 0.7)]), 1);
    draw_tapered_ribbon(&mut m, &s(&[(1.5, 20.0, 1.7), (6.5, 24.0, 2.4), (8.0, 25.5, 0.6)]), 1);
    draw_tapered_ribbon(&mut m, &s(&[(2.5, 43.0, 2.5), (6.5, 36.0, 1.9), (10.5, 29.0, 0.6)]), 1);

    // 2. Top crossbar & left cliff drape 厂
    draw_tapered_ribbon(&mut m, &s(&[(14.0, 14.5, 1.9), (29.0, 13.0, 2.1), (46.0, 11.2, 2.4), (48.0, 11.0, 0.9)]), 1);
    draw_tapered_ribbon(&mut m, &s(&[(15.5, 14.0, 2.2), (14.5, 28.0, 1.8), (11.5, 41.0, 1.2), (8.5, 46.5, 0.4)]), 1);

    // 3. Inner horizontal bar 一
    draw_tapered_ribbon(&mut m, &s(&[(18.0, 22.0, 1.4), (24.0, 21.3, 1.6), (30.5, 20.6, 1.4)]), 1);

    // 4. Inner 火 (Fire radical tucked cleanly beneath 一)
    draw_tapered_ribbon(&mut m, &s(&[(18.5, 27.5, 1.3), (19.5, 32.0, 1.8), (19.0, 34.0, 0.6)]), 1);
    draw_tapered_ribbon(&mut m, &s(&[(31.0, 26.5, 1.6), (28.0, 30.8, 1.2), (26.5, 32.5, 0.5)]), 1);
    draw_tapered_ribbon(&mut m, &s(&[(24.5, 24.5, 1.8), (24.0, 33.0, 1.7), (20.5, 41.0, 1.1), (16.5, 45.5, 0.35)]), 1);
    draw_tapered_ribbon(&mut m, &s(&[(24.5, 32.5, 1.3), (28.5, 37.5, 1.8), (32.5, 42.0, 0.7)]), 1);

    // 5. Right halberd 戈 (sweeping diagonal spear + hook + crossing sweep + top dot)
    draw_tapered_ribbon(&mut m, &s(&[(33.5, 3.0, 2.6), (35.5, 16.0, 2.1), (39.5, 31.0, 2.1), (45.0, 44.0, 2.3), (48.0, 46.5, 1.7), (49.5, 37.0, 0.5)]), 1);
    draw_tapered_ribbon(&mut m, &s(&[(43.5, 21.5, 1.7), (38.0, 31.5, 1.4), (31.5, 40.5, 0.9), (26.5, 45.0, 0.35)]), 1);
    draw_tapered_ribbon(&mut m, &s(&[(40.5, 4.5, 1.5), (44.0, 8.0, 2.0), (45.5, 9.5, 0.7)]), 1);
    m
}

/// Crisp 13×13 vermilion hanko seal stamp `斬` (Cut / Zan)!
fn draw_seal_zan(canvas: &mut IndexedCanvas, x0: i32, y0: i32, red_idx: u8, white_idx: u8) {
    // Slightly distressed ink stamp border
    fill_rect(canvas, x0, y0, 13, 13, red_idx);
    // Crisp white carved glyph `車` (left) + `斤` (right)
    const GLYPH: [&str; 11] = [
        "..#.#..###.",
        ".####.#....",
        "..#.#.#.##.",
        ".####.##.#.",
        ".#.##.##.#.",
        ".####.#..#.",
        ".#.##.#..#.",
        ".####.#..#.",
        "..#.#.#..#.",
        ".####.#..#.",
        "..#...#..#.",
    ];
    for (ry, row) in GLYPH.iter().enumerate() {
        for (rx, ch) in row.chars().enumerate() {
            if ch == '#' {
                canvas.set_pixel(x0 + 1 + rx as i32, y0 + 1 + ry as i32, white_idx);
            }
        }
    }
}

/// Render `滅` with luminous glowing outline, smokey interior, and diagonal split shift!
#[allow(clippy::too_many_arguments)]
fn draw_metsu_styled(
    canvas: &mut IndexedCanvas,
    mask: &IndexedCanvas,
    mode: u8,        // 0 = pure white flash, 1 = smoky dark + glowing rim, 2 = fading embers
    split_dx: i32,   // upper-left/lower-right diagonal kanji split offset!
    split_dy: i32,
    flash_alpha: f32,
) {
    let mpx = mask.pixels();
    let iw = W as i32;
    let ih = H as i32;
    let sample_shifted = |x: i32, y: i32| -> bool {
        // Split plane `(20, 86) -> (176, 30)` slicing cleanly through `滅`!
        let line_y = lerp(86.0, 30.0, x as f32 / W as f32);
        let (sx, sy) = if (y as f32) < line_y { (x - split_dx, y + split_dy) } else { (x, y) };
        if sx < 0 || sy < 0 || sx >= iw || sy >= ih { return false; }
        mpx[(sy * iw + sx) as usize] != 0
    };

    for y in BAR..(ih - BAR) {
        for x in 0..iw {
            let inside = sample_shifted(x, y);
            if inside {
                let is_edge = !sample_shifted(x - 1, y)
                    || !sample_shifted(x + 1, y)
                    || !sample_shifted(x, y - 1)
                    || !sample_shifted(x, y + 1);
                let col = match mode {
                    0 => if is_edge { 19 } else { 17 },
                    1 => {
                        if is_edge {
                            19
                        } else {
                            let n = fbm2(x as f32 * 0.14, y as f32 * 0.14, 909);
                            if n > 0.62 { 24 } else if n > 0.42 { 25 } else { 26 }
                        }
                    }
                    _ => {
                        let n = fbm2(x as f32 * 0.18, y as f32 * 0.18, 909);
                        if n < flash_alpha {
                            continue;
                        }
                        if is_edge { 21 } else { 25 }
                    }
                };
                canvas.set_pixel(x, y, col);
            } else if mode == 1 {
                // Soft outer crimson glow rim strictly 1px around kanji silhouette!
                let near = sample_shifted(x - 1, y)
                    || sample_shifted(x + 1, y)
                    || sample_shifted(x, y - 1)
                    || sample_shifted(x, y + 1);
                if near {
                    canvas.set_pixel(x, y, 22);
                }
            }
        }
    }
}

// ===========================================================================
// 3 Palettes (Same Index Instant Swap, Strict 64 Colors)
// ===========================================================================

// 0:void/trans, 1..10:night sky/moon/floor, 11..16:tree bark & shrine gate,
// 17..26:sakura/crimson ramp, 27..34:jade-cyan complement, 35..40:gold sparks,
// 41..48:glowing shard & crack tints, 49..59:lit stone/reflection, 60..63:cut-in/seal
const SM_CRIMSON_HEX: [&str; 64] = [
    "#05040a", "#070610", "#0c0a18", "#131126", "#1c1836", "#272247", "#36305c", "#4d4575",
    "#736a99", "#b2accf", "#edeaff", // 0..10
    "#120b12", "#1f131c", "#2e1c26", "#422732", "#5c3642", "#7d4b58", // 11..16 plum bark
    "#ffffff", "#fff0f5", "#ffc4d8", "#ff82ad", "#ff3b76", "#e61755", "#b80d40", "#82092e",
    "#4f061d", "#290310", // 17..26 sakura -> crimson -> wine
    "#e6fffd", "#94f5ed", "#42d9d4", "#1ba6b3", "#16758f", "#174d6b", "#16304f", "#2b3b73",
    // 27..34 jade complement
    "#fffbe0", "#ffe680", "#ffbd38", "#e0871d", "#9e5311", "#5e2d0a", // 35..40 gold sparks
    "#140b18", "#221226", "#351b38", "#4d244b", "#6b2e5e", "#8e3a73", "#1a1429", "#282140",
    // 41..48 fractured shard tints
    "#1f121e", "#301626", "#4a1e34", "#662843", "#8a3454", "#b34466", "#331a2b", "#452339",
    "#592c47", "#211524", "#170e1a", // 49..59 lit courtyard transitions
    "#030206", "#d90d3c", "#a3082d", "#ff2638", // 60..63 bars, kill-cam, seal red
];

const SM_FROST_HEX: [&str; 64] = [
    "#04060d", "#050914", "#091124", "#0f1c38", "#172a4f", "#213a69", "#2f4e82", "#45689c",
    "#688bb8", "#a8c7e6", "#ebf6ff",
    "#0c111a", "#141c2b", "#1f2b3d", "#2e3f57", "#425875", "#5c7796",
    "#ffffff", "#f0fcff", "#b8f2ff", "#66dcff", "#24beff", "#1291eb", "#0e64bd", "#0c428a",
    "#0a2857", "#071733",
    "#fff0f8", "#ffc2e6", "#ff78c4", "#e03898", "#ad1d72", "#781252", "#4d0e3b", "#3a1e59",
    "#fffbe8", "#ffe89e", "#ffd15c", "#e09d28", "#9c6216", "#5c340b",
    "#0b1224", "#121f38", "#1b2e4d", "#274166", "#365682", "#4970a0", "#111b30", "#1a2947",
    "#111c2b", "#182a42", "#223b5c", "#2e4f78", "#3d6896", "#5285b5", "#1c2c45", "#263b5c",
    "#334f78", "#142030", "#0d1624",
    "#020408", "#0c82e6", "#0857a8", "#ff3b74",
];

const SM_GOLD_HEX: [&str; 64] = [
    "#080605", "#0c0a08", "#14110f", "#1f1a16", "#2e261f", "#40352b", "#57493a", "#75634e",
    "#9c8568", "#cfb997", "#fff5db",
    "#140e0a", "#211812", "#30231b", "#453226", "#5e4434", "#7d5b46",
    "#ffffff", "#fff9e0", "#ffe596", "#ffc845", "#ff9d1c", "#eb720c", "#bd4d08", "#852d06",
    "#521905", "#2e0d03",
    "#f2ecff", "#d4bfff", "#a680ff", "#7845e8", "#5426b8", "#381880", "#220f52", "#3a1e4d",
    "#ffffff", "#fff2b3", "#ffd95c", "#f0a224", "#b06512", "#693409",
    "#17100c", "#261a12", "#38261a", "#4f3422", "#6b452d", "#8c593a", "#211814", "#30221c",
    "#241910", "#382414", "#543318", "#75451d", "#995922", "#bf732c", "#332216", "#452d1c",
    "#5c3c24", "#1f1610", "#140e0a",
    "#040302", "#d97a0d", "#9e5107", "#e6192e",
];

fn build_bg(pal: &Palette) -> Result<IndexedCanvas, String> {
    let mut bg = IndexedCanvas::new(W, H, pal.clone(), 1)?;
    for y in BAR..FLOOR_Y {
        let t = (y - BAR) as f32 / (FLOOR_Y - BAR) as f32;
        for x in 0..W as i32 {
            let v = t * 2.6 + (bayer8(x, y) - 0.5) * 0.45;
            bg.set_pixel(x, y, (1.0 + v).round().clamp(1.0, 4.0) as u8);
        }
    }
    // Serene moon upper-left
    let (mx, my, mr) = (44, 30, 11.5f32);
    for y in (my - 15)..=(my + 15) {
        for x in (mx - 15)..=(mx + 15) {
            let d = (((x - mx) as f32).powi(2) + ((y - my) as f32).powi(2)).sqrt();
            if d <= mr - 1.0 {
                let n = fbm2(x as f32 * 0.16, y as f32 * 0.16, 111);
                bg.set_pixel(x, y, if n > 0.58 { 9 } else { 10 });
            } else if d <= mr {
                bg.set_pixel(x, y, 9);
            }
        }
    }
    // Distant subtle mountain & dark shrine torii silhouette
    for x in 0..W as i32 {
        let r = (78.0 - (x as f32 * 0.045).sin() * 8.0 - fbm2(x as f32 * 0.04, 1.0, 311) * 10.0).round() as i32;
        for y in r.max(BAR)..FLOOR_Y {
            bg.set_pixel(x, y, if y == r { 3 } else { 2 });
        }
    }
    // Minimal wet dark stone floor
    for y in FLOOR_Y..(H as i32 - BAR) {
        for x in 0..W as i32 {
            let seam = y == FLOOR_Y || ((x + (y - FLOOR_Y) * 2) % 36 == 0);
            bg.set_pixel(x, y, if y == FLOOR_Y { 6 } else if seam { 1 } else { 2 });
        }
    }
    Ok(bg)
}

/// Blooming gnarled Sakura/Plum tree emerging from the reality-cut fractures!
fn draw_sakura_tree(canvas: &mut IndexedCanvas, growth: f32, bloom: f32, i: usize) {
    if growth <= 0.05 { return; }
    let g = growth.clamp(0.0, 1.0);
    // Main curving trunk springing from bottom-right `(158, FLOOR_Y)` arching across center-right!
    let trunk_all = [
        (158.0, FLOOR_Y as f32, 4.2),
        (154.0, 74.0, 3.6),
        (146.0, 54.0, 3.0),
        (126.0, 42.0, 2.3),
        (98.0, 36.0, 1.6),
        (72.0, 32.0, 0.9),
        (52.0, 36.0, 0.4),
    ];
    let take_n = ((trunk_all.len() as f32 * g).ceil() as usize).clamp(2, trunk_all.len());
    draw_tapered_ribbon(canvas, &trunk_all[..take_n], 12);
    if g > 0.45 {
        draw_tapered_ribbon(canvas, &[(138.0, 48.0, 2.2), (120.0, 28.0, 1.4), (104.0, 18.0, 0.6)], 12);
        draw_tapered_ribbon(canvas, &[(148.0, 56.0, 1.9), (166.0, 40.0, 1.2), (178.0, 30.0, 0.5)], 11);
    }
    if g > 0.65 {
        draw_tapered_ribbon(canvas, &[(108.0, 38.0, 1.4), (92.0, 50.0, 0.8), (78.0, 54.0, 0.3)], 12);
    }

    if bloom > 0.05 {
        let spots: [(f32, f32, f32); 14] = [
            (130.0, 39.0, 4.6), (112.0, 33.0, 4.0), (96.0, 36.0, 4.5), (76.0, 31.0, 3.8),
            (58.0, 35.0, 3.4), (121.0, 26.0, 3.9), (107.0, 20.0, 3.5), (144.0, 42.0, 3.7),
            (164.0, 39.0, 3.8), (176.0, 31.0, 3.2), (90.0, 48.0, 3.2), (138.0, 30.0, 3.0),
            (84.0, 25.0, 3.1), (154.0, 45.0, 3.3),
        ];
        for (idx, &(sx, sy, mr)) in spots.iter().enumerate() {
            let r = mr * bloom;
            let outer = if idx % 2 == 0 { 21 } else { 20 };
            let inner = if idx % 3 == 0 { 18 } else { 19 };
            draw_plum_blossom(canvas, sx, sy, r, idx as f32 * 0.7 + i as f32 * 0.08, outer, inner, 36, 17);
        }
    }
}

fn render_frame(
    bg: &IndexedCanvas,
    pal: &Palette,
    sp_pal: &Palette,
    lut_add: &[u8],
    metsu_mask: &IndexedCanvas,
    i: usize,
) -> Result<(IndexedCanvas, IndexedCanvas), String> {
    let mut c = bg.clone();
    let mut glow = IndexedCanvas::new(W, H, sp_pal.clone(), 0)?;
    let mut vfx = IndexedCanvas::new(W, H, sp_pal.clone(), 0)?;

    // 7 iconic Judgment-Cut criss-cross seams (from Sakura_Metsu_Shards.mp4!)
    let cuts: [(f32, f32, f32, f32, usize); 7] = [
        (24.0, 62.0, 168.0, 36.0, 2),  // 1st hero slash
        (54.0, 22.0, 118.0, 92.0, 4),
        (138.0, 18.0, 64.0, 88.0, 5),
        (28.0, 38.0, 156.0, 74.0, 6),
        (106.0, 16.0, 158.0, 82.0, 7),
        (40.0, 84.0, 150.0, 24.0, 8),
        (78.0, 90.0, 134.0, 16.0, 9),
    ];

    // Phase 1: Anticipation glint (F00..F01)
    if i == 0 || i == 1 {
        let arm = if i == 1 { 12 } else { 6 };
        draw_star_flare(&mut vfx, 32, 60, arm, arm / 2, 17, 19, Some(28));
    }

    // Phase 2: Reality Shards + Criss-Crossing Judgment Cuts (F02..F10)
    if i >= 4 && i <= 10 {
        // Dark fractured reality polygon panes shifted subtly inside the slash cage!
        let sh = if i <= 7 { 2 } else { 1 };
        let pane_a = [(62 + sh, 40), (118 + sh, 32), (108 + sh, 66), (56 + sh, 68)];
        fill_polygon(&mut c, &pane_a, 42);
        let pane_b = [(94 - sh, 50), (144 - sh, 38), (138 - sh, 78), (88 - sh, 82)];
        fill_polygon(&mut c, &pane_b, 48);
    }
    for (ci, &(x0, y0, x1, y1, start_f)) in cuts.iter().enumerate() {
        if i >= start_f && i <= 11 {
            let age = i - start_f;
            if age <= 6 {
                let hw = match age { 0 => 2.2, 1 => 1.5, 2 => 1.0, _ => 0.55 };
                let rim = if ci == 0 || age <= 1 { 21 } else { 22 };
                let core = if age <= 1 { 17 } else if age <= 3 { 18 } else { 20 };
                draw_needle_slash(&mut glow, x0, y0, x1, y1, hw + 1.5, 29, 21);
                draw_needle_slash(&mut vfx, x0, y0, x1, y1, hw, rim, core);
                if age == 0 {
                    draw_star_flare(&mut vfx, x1.round() as i32, y1.round() as i32, 9, 4, 17, 20, Some(28));
                }
            }
        }
    }

    // Phase 3: Shattered Reality → Blooming Plum/Sakura Tree + Spark Shower (F09..F14)
    if i >= 8 && i <= 14 {
        let g = ((i - 7) as f32 / 3.5).min(1.0);
        let bloom = if i >= 10 { ((i - 9) as f32 / 3.0).min(1.0) } else { 0.0 };
        draw_sakura_tree(&mut vfx, g, bloom, i);
        // Golden ember/katana sparks erupting off the tree branches!
        if i >= 11 && i <= 14 {
            let st = (i - 10) as f32;
            for k in 0..16 {
                let ang = hash2(k, 1, 707) * TAU;
                let spd = 2.0 + hash2(k, 2, 707) * 5.2;
                let px = 114.0 + ang.cos() * spd * st;
                let py = 44.0 + ang.sin() * spd * st * 0.6 + st * st * 0.16;
                if py < FLOOR_Y as f32 {
                    draw_line(&mut vfx, px as i32, py as i32, (px + ang.cos() * 3.0) as i32, (py + ang.sin() * 3.0) as i32, if k % 3 == 0 { 36 } else { 19 });
                }
            }
        }
    }
    // Gently lingering petals drifting across F10..F23
    if i >= 9 {
        let pt = (i - 8) as f32;
        for k in 0..18 {
            let bx = (hash2(k, 1, 444) * W as f32 - pt * 4.2).rem_euclid(W as f32);
            let by = BAR as f32 + (hash2(k, 2, 444) * 82.0 + pt * 3.1).rem_euclid((FLOOR_Y - BAR) as f32);
            if i >= 21 && k % 2 == 0 { continue; }
            draw_petal(&mut vfx, bx, by, pt * 0.4 + k as f32, if k % 4 == 0 { 2.6 } else { 1.8 }, if k % 2 == 0 { 20 } else { 21 }, 18);
        }
    }

    // Phase 4: Katana Zero Cut-In Band Behind Calligraphic `滅` Kanji Finale (F15..F23)!
    if i == 15 || i == 16 {
        let hw = if i == 15 { 8.5 } else { 10.0 };
        for y in BAR..(H as i32 - BAR) {
            for x in 0..W as i32 {
                let ly = lerp(84.0, 32.0, x as f32 / W as f32);
                let d = (y as f32 - ly).abs();
                if d < hw {
                    let wedge = d > hw * 0.56 && d < hw * 0.72 && (x > 16 && x < 72 || x > 122 && x < 176);
                    c.set_pixel(x, y, if wedge { 60 } else if i == 15 { 61 } else { 62 });
                }
            }
        }
    }

    composite_lut(&mut c, &glow, lut_add, 0);
    composite_opaque(&mut c, &vfx, 0);

    // Kanji `滅` + diagonal split + hanko seal `斬`!
    if i >= 15 {
        let (mode, sdx, sdy, alpha) = match i {
            15 => (0u8, 0, 0, 0.0),
            16 => (0, 0, 0, 0.0),
            17 => (1, 0, 0, 0.0),
            18 => (1, 2, 1, 0.0),
            19 => (1, 3, 2, 0.0),
            20 => (1, 4, 2, 0.0),
            21 => (1, 4, 2, 0.0),
            22 => (2, 4, 2, 0.42),
            _ => (2, 4, 2, 0.76),
        };
        draw_metsu_styled(&mut c, metsu_mask, mode, sdx, sdy, alpha);
        // Final sweeping slash slicing `滅` in half!
        if i >= 17 && i <= 21 {
            let hw = match i { 17 => 2.2, 18 => 1.5, 19 => 1.0, _ => 0.55 };
            draw_needle_slash(&mut c, 12.0, 88.0, 182.0, 28.0, hw, 21, 17);
            if i == 17 {
                draw_star_flare(&mut c, 172, 32, 10, 5, 17, 20, Some(28));
            }
        }
        // Vermilion seal stamp `斬` sits cleanly right of `滅`'s hook!
        if i >= 19 && i <= 22 {
            draw_seal_zan(&mut c, 139, 73, 63, 18);
        }
    }

    // Modern radial ChromaticAberration on `滅` split!
    if i == 18 || i == 19 {
        let ab = ChromaticAberration {
            offset_a: [-2, 0],
            offset_b: None,
            tint_a: if pal.name.contains("frost") { "#24beff".into() } else if pal.name.contains("gold") { "#ff9d1c".into() } else { "#ff2a6d".into() },
            tint_b: if pal.name.contains("frost") { "#ff78c4".into() } else if pal.name.contains("gold") { "#8e58ff".into() } else { "#42d9d4".into() },
            radial_center: Some([96.0, 58.0]),
            mix: if i == 18 { 0.72 } else { 0.45 },
            edge_only: true,
            threshold: 0.25,
            pulse_amp: 0.0,
            pulse_cycles: 1.0,
            matrix: OrderedMatrix::None,
            only_on: None,
            palette_subset: vec![],
            region: Some([62, 18, 86, 80]),
        };
        ab.apply(&mut c, 0.0)?;
    }

    // Dynamic rose/blossom point light washing the stone courtyard (moon 9, 10 protected!)
    if i >= 4 && i <= 21 && i != 15 && i != 16 {
        let li = if i >= 11 && i <= 14 { 0.34 } else if i >= 17 && i <= 19 { 0.30 } else { 0.24 };
        let l_hex = match pal.name.as_str() {
            "sm_frost64" => "#4ad4ff",
            "sm_gold64" => "#ffb038",
            _ => "#ff5288",
        };
        let light = PointLightSpec {
            x: 102.0,
            y: 56.0,
            radius: 56.0,
            color: l_hex.to_string(),
            intensity: li,
            falloff: 2.0,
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
            exclude_indices: vec![9, 10, 17, 18, 19, 20, 21, 22, 27, 28, 35, 36, 60, 63],
            palette_subset: vec![1, 2, 3, 4, 5, 6, 49, 50, 51, 52, 53],
        };
        apply_point_light(&mut c, &light, None, i as f32 / 24.0)?;
    }

    // Wet mirror courtyard reflection + soft emissive bloom on white slash cores
    if i >= 2 && i <= 20 {
        render_wet_floor_reflection_masked(&mut c, FLOOR_Y + 1, 98.0, 52.0, i as f32 / 24.0, &[50, 51, 20, 18], None, None);
    }
    if i >= 2 && i <= 19 {
        let b_hex = match pal.name.as_str() {
            "sm_frost64" => "#66dcff",
            "sm_gold64" => "#ffbe48",
            _ => "#ff6b96",
        };
        apply_emissive_bloom(&mut c, &[17], 3, 0.24, Some(b_hex), OrderedMatrix::Bayer8x8)?;
    }

    // Pristine letterbox bars
    fill_rect(&mut c, 0, 0, W as i32, BAR, 60);
    fill_rect(&mut c, 0, H as i32 - BAR, W as i32, BAR, 60);

    let mut sp = glow;
    composite_opaque(&mut sp, &vfx, 0);
    Ok((c, sp))
}

fn write_html_viewer(manifest_json: &str) -> Result<(), String> {
    let html = format!(
        r##"<!DOCTYPE html>
<html lang="ko">
<head>
<meta charset="utf-8">
<title>dotforge — 벚꽃 멸(滅)·참(斬) 파편 베기 (64색 리빌드)</title>
<style>
  :root {{ --bg:#08070e; --panel:#11101d; --line:#2c2745; --fg:#f2efff; --mut:#9c96b8; --acc:#ff3b76; }}
  * {{ box-sizing:border-box; }}
  body {{ margin:0; padding:18px; font-family:system-ui,-apple-system,sans-serif; background:var(--bg); color:var(--fg); }}
  h1 {{ font-size:19px; margin:0 0 6px; }}
  .sub {{ color:var(--mut); font-size:12.5px; margin-bottom:14px; }}
  button, select {{ background:#1b182e; color:var(--fg); border:1px solid var(--line); border-radius:6px; padding:6px 12px; font-size:12.5px; cursor:pointer; }}
  .card {{ background:var(--panel); border:1px solid var(--line); border-radius:10px; padding:14px; margin-bottom:12px; }}
  .row {{ display:flex; gap:10px; align-items:center; flex-wrap:wrap; margin-bottom:10px; }}
  .badge {{ font:700 11px monospace; padding:3px 9px; border-radius:99px; background:#0d3b2e; color:#6bffb8; }}
  .stageWrap {{ display:flex; gap:16px; flex-wrap:wrap; justify-content:center; align-items:center; background:#050409; border:1px solid var(--line); border-radius:8px; padding:14px; min-height:260px; }}
  canvas.px {{ image-rendering:pixelated; image-rendering:crisp-edges; background:#000; border:1px solid #322a52; }}
  .strip {{ display:flex; gap:6px; overflow-x:auto; padding:6px 0; }}
  .th {{ flex:0 0 auto; cursor:pointer; border:2px solid transparent; border-radius:4px; padding:2px; background:#0a0912; text-align:center; }}
  .th.cur {{ border-color:#ff82ad; }}
  .th em {{ display:block; font:10px monospace; color:var(--mut); font-style:normal; margin-top:2px; }}
  .pals {{ display:flex; flex-wrap:wrap; gap:2px; margin-top:6px; }}
  .sw {{ width:18px; height:18px; border-radius:2px; border:1px solid #2a2442; position:relative; }}
  .sw span {{ position:absolute; inset:0; font:700 7px/16px monospace; text-align:center; color:#fff; text-shadow:0 1px 2px #000; }}
  label.chk {{ display:flex; align-items:center; gap:4px; font-size:12px; color:#d7d0f0; cursor:pointer; }}
  #seek {{ width:240px; }}
</style>
</head>
<body>
<h1>사쿠라 멸(滅) · 참(斬) 공간 파편 베기 (SNK × Retro64 × Modern 리빌드)</h1>
<div class="sub">192×120 정수 격자 · 24키프레임 · 7연쇄 저지먼트 컷 → 매화/벚나무 만개 → 붓글씨 「滅」 양단 &amp; 「斬」 낙관</div>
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
      <select id="zoom">
        <option value="1">1×</option><option value="2">2×</option><option value="3" selected>3×</option><option value="4">4×</option>
      </select>
    </label>
    <label class="chk">속도
      <select id="rate">
        <option value="0.25">0.25×</option><option value="0.5">0.5×</option><option value="1" selected>1×</option><option value="1.5">1.5×</option>
      </select>
    </label>
  </div>
  <div class="stageWrap" id="stageWrap"></div>
  <div class="row" style="margin-top:10px;margin-bottom:4px">
    <button id="play">일시정지</button><button id="prev">◀</button><button id="next">▶</button>
    <input type="range" id="seek" min="0" max="10" value="0">
    <span id="metrics" style="margin-left:auto;font:11.5px monospace;color:var(--mut)"></span>
  </div>
  <div class="strip" id="strip"></div>
</div>
<div class="card"><div class="pals" id="pals"></div></div>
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
const LEN = DATA.w * DATA.h; let total = 0; const STARTS = [0];
DATA.frames.forEach(f => {{ f._px = decodeRLE(f.scene, LEN); total += f.hold; STARTS.push(total); }});
let palIdx = 0, cmp = false, playing = true, time = 0, curFrame = 0, lastTs = 0;
DATA.palettes.forEach((p, i) => {{ const o = document.createElement('option'); o.value = i; o.textContent = p.name; $('palSel').appendChild(o); }});
$('title').textContent = `${{DATA.w}}×${{DATA.h}} · ${{DATA.frames.length}}키프레임 · ${{total}}틱`;
$('pass').textContent = `${{DATA.unique_colors}}색 / 상한 64 · GIF ${{(DATA.gif_pass ? 'PASS' : 'CHECK')}}`;
$('seek').max = total - 1;
function drawIndexed(cv, palHex, fi) {{
  const ctx = cv.getContext('2d'); const img = ctx.createImageData(DATA.w, DATA.h); const d = img.data;
  const px = DATA.frames[fi]._px; const rgb = palHex.map(hexToRgb);
  for (let i = 0; i < px.length; i++) {{ const c = rgb[px[i]]; const o = i * 4; d[o]=c[0]; d[o+1]=c[1]; d[o+2]=c[2]; d[o+3]=255; }}
  ctx.putImageData(img, 0, 0);
}}
function buildCanvases() {{
  const wrap = $('stageWrap'); wrap.innerHTML = ''; const z = +$('zoom').value;
  const list = cmp ? DATA.palettes : [DATA.palettes[palIdx]];
  for (let i = 0; i < list.length; i++) {{
    const box = document.createElement('div'); box.style.textAlign = 'center';
    const cv = document.createElement('canvas'); cv.className = 'px'; cv.width = DATA.w; cv.height = DATA.h;
    const sc = cmp ? Math.min(z, 2) : z; cv.style.width = (DATA.w*sc)+'px'; cv.style.height = (DATA.h*sc)+'px';
    cv.dataset.pal = cmp ? i : palIdx; box.appendChild(cv);
    if (list.length > 1) {{ const cap = document.createElement('div'); cap.style.cssText='font:700 12px monospace;color:#94f5ed;margin-top:6px'; cap.textContent = list[i].name; box.appendChild(cap); }}
    wrap.appendChild(box);
  }}
}}
function rebuildPalette() {{ $('pals').innerHTML = DATA.palettes[palIdx].colors.map((h,i) => `<div class="sw" title="idx ${{i}}: ${{h}}" style="background:${{h}}"><span>${{i}}</span></div>`).join(''); }}
function rebuildStrip() {{
  const strip = $('strip'); strip.innerHTML = '';
  DATA.frames.forEach((f,i) => {{
    const el = document.createElement('div'); el.className = 'th'+(i===curFrame?' cur':'');
    const cv = document.createElement('canvas'); cv.className = 'px'; cv.width = DATA.w; cv.height = DATA.h;
    cv.style.width='96px'; cv.style.height='60px'; drawIndexed(cv, DATA.palettes[palIdx].colors, i);
    const em = document.createElement('em'); em.textContent = 'F'+String(i+1).padStart(2,'0')+'·'+f.hold+'t';
    el.appendChild(cv); el.appendChild(em); el.onclick = () => {{ time = STARTS[i]; playing = false; $('play').textContent = '재생'; render(); }};
    strip.appendChild(el);
  }});
}}
function render() {{
  const tInt = Math.floor(time) % total; let fi = 0;
  for (let i = 0; i < DATA.frames.length; i++) if (tInt >= STARTS[i] && tInt < STARTS[i+1]) {{ fi = i; break; }}
  curFrame = fi; const f = DATA.frames[fi];
  $('stageWrap').querySelectorAll('canvas').forEach(cv => drawIndexed(cv, DATA.palettes[+cv.dataset.pal].colors, fi));
  $('clock').textContent = `F${{String(fi+1).padStart(2,'0')}} (${{f.phase}}) · ${{tInt}}/${{total}}T`;
  $('metrics').textContent = `유지 ${{f.hold}}틱 · GIF Δmax ${{DATA.delta_max}}% · seam ${{DATA.seam}}×`;
  $('seek').value = tInt; $('strip').querySelectorAll('.th').forEach((el,i)=>el.classList.toggle('cur', i===fi));
}}
$('palSel').onchange = e => {{ palIdx=+e.target.value; buildCanvases(); rebuildPalette(); rebuildStrip(); render(); }};
$('cmp').onchange = e => {{ cmp=e.target.checked; buildCanvases(); render(); }};
$('zoom').onchange = () => {{ buildCanvases(); render(); }};
$('play').onclick = () => {{ playing=!playing; $('play').textContent=playing?'일시정지':'재생'; }};
$('prev').onclick = () => {{ playing=false; $('play').textContent='재생'; time=STARTS[(curFrame+DATA.frames.length-1)%DATA.frames.length]; render(); }};
$('next').onclick = () => {{ playing=false; $('play').textContent='재생'; time=STARTS[(curFrame+1)%DATA.frames.length]; render(); }};
$('seek').oninput = e => {{ time=+e.target.value; render(); }};
function loop(ts) {{ if (lastTs && playing) {{ const dt=(ts-lastTs)/1000; time=(time+dt*25*+$('rate').value)%total; render(); }} lastTs=ts; requestAnimationFrame(loop); }}
buildCanvases(); rebuildPalette(); rebuildStrip(); render(); requestAnimationFrame(loop);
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
    let sp_pal = make_pal64("sm_sp64", &SM_CRIMSON_HEX, Some(0))?;
    let pals = [
        ("홍매 멸(滅) · Crimson", make_pal64("sm_crimson64", &SM_CRIMSON_HEX, None)?),
        ("설매 청(淸) · Frost Jade", make_pal64("sm_frost64", &SM_FROST_HEX, None)?),
        ("흑야 금(金) · Golden Moon", make_pal64("sm_gold64", &SM_GOLD_HEX, None)?),
    ];
    let lut_add = build_lut_add(&pals[0].1, 0.68);
    let bg = build_bg(&pals[0].1)?;
    // Large sculpted brush `滅` centered cleanly inside [BAR..FLOOR_Y]
    let metsu_mask = build_kanji_metsu_mask(64.0, 22.0, 1.38);

    let holds: [usize; 24] = [2, 2, 1, 2, 1, 1, 1, 1, 1, 1, 2, 2, 2, 2, 2, 1, 1, 2, 2, 2, 2, 2, 2, 2];
    let phases = [
        "정적 섬광", "발도 예고", "일섬 균열", "잔광", "파편 II", "파편 III", "파편 IV", "파편 V",
        "파편 VI", "파편 완성", "고목 발아", "벚꽃 만개", "불꽃 비산", "낙화 선회", "여운",
        "컷인 滅 I", "컷인 滅 II", "최종 일섬", "滅 양단 I", "斬 낙관 I", "斬 낙관 II", "잔심", "산화", "회귀",
    ];

    let mut scenes = Vec::new();
    let mut sprites = Vec::new();
    let mut meta = Vec::new();
    for i in 0..24 {
        let (sc, sp) = render_frame(&bg, &pals[0].1, &sp_pal, &lut_add, &metsu_mask, i)?;
        sc.validate_palette_lock()?;
        meta.push(json!({ "phase": phases[i], "hold": holds[i], "scene": encode_rle64(sc.pixels()) }));
        scenes.push(sc);
        sprites.push(sp);
    }

    save_sprite_sheet_png(&sprites, 6, 1, format!("{OUT_DIR}/sakura_metsu_vfx_sheet.png"))?;
    save_stage_sheet(&scenes, 6, &pals[0].1, 0, &format!("{OUT_DIR}/sakura_metsu_stage_sheet.png"), &format!("{OUT_DIR}/sakura_metsu_stage_sheet_2x.png"))?;
    save_upscaled_png(&scenes[9], format!("{OUT_DIR}/sakura_shards_4x.png"), 4)?;
    save_upscaled_png(&scenes[12], format!("{OUT_DIR}/sakura_tree_4x.png"), 4)?;
    save_upscaled_png(&scenes[19], format!("{OUT_DIR}/sakura_metsu_kanji_4x.png"), 4)?;

    let mut tl = expand_by_holds(&scenes, &holds);
    for _ in 0..3 { tl.push(scenes[0].clone()); }
    save_frames_gif(&tl, &[], 4, 2, format!("{OUT_DIR}/sakura_metsu_crimson_anim.gif"))?;
    let tl_f: Vec<_> = tl.iter().map(|f| swap_clone(f, &pals[1].1)).collect::<Result<_, _>>()?;
    save_frames_gif(&tl_f, &[], 4, 2, format!("{OUT_DIR}/sakura_metsu_frost_anim.gif"))?;
    let tl_g: Vec<_> = tl.iter().map(|f| swap_clone(f, &pals[2].1)).collect::<Result<_, _>>()?;
    save_frames_gif(&tl_g, &[], 4, 2, format!("{OUT_DIR}/sakura_metsu_gold_anim.gif"))?;

    let sc_rep = validate_png_file(format!("{OUT_DIR}/sakura_metsu_stage_sheet.png"), MAX_COLORS)?;
    let pk_rep = validate_canvas(&sprites[12]);
    let gif_rep = validate_gif_file(format!("{OUT_DIR}/sakura_metsu_crimson_anim.gif"), MAX_COLORS)?;

    let manifest = json!({
        "w": W, "h": H,
        "unique_colors": sc_rep.unique_colors,
        "gif_pass": gif_rep.passed,
        "delta_max": format!("{:.1}", gif_rep.max_frame_delta_pct),
        "seam": format!("{:.2}", gif_rep.seam_smoothness_ratio),
        "palettes": pals.iter().map(|(n, p)| json!({"name": n, "colors": palette_hex_list(p)})).collect::<Vec<_>>(),
        "frames": meta,
        "validation": { "stage_sheet": sc_rep, "peak_vfx": pk_rep, "gif": gif_rep },
    });
    let manifest_str = serde_json::to_string(&manifest)?;
    fs::write(format!("{OUT_DIR}/manifest.json"), serde_json::to_string_pretty(&manifest)?)?;
    write_html_viewer(&manifest_str)?;

    println!("=== Sakura Metsu Shards Validation (strict max_colors=64) ===");
    println!(
        "sheet=({}c, 8-orphan={:.2}%, pass={}) | peak_vfx=({}c, 8-orphan={:.2}%) | gif=({}f, max_c={}, delta_max={:.1}%, seam={:.2}x, pass={})",
        sc_rep.unique_colors, sc_rep.true_orphan_8_ratio * 100.0, sc_rep.passed,
        pk_rep.unique_colors, pk_rep.true_orphan_8_ratio * 100.0,
        gif_rep.frame_count, gif_rep.max_frame_colors, gif_rep.max_frame_delta_pct, gif_rep.seam_smoothness_ratio, gif_rep.passed
    );
    for w in &gif_rep.warnings { println!("  WARN: {w}"); }
    Ok(())
}
