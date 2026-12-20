use dotforge_core::{
    anim::{save_frames_gif, save_sprite_sheet_png},
    color::Rgba8,
    complement::ChromaticAberration,
    dither::OrderedMatrix,
    export::{save_indexed_png, save_upscaled_png},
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

const OUT_DIR: &str = "output/modern_vfx";
const MAX_COLORS: usize = 64;
const B64_ALPH: &[u8; 64] = b"0123456789ABCDEFGHIJKLMNOPQRSTUVWXYZabcdefghijklmnopqrstuvwxyz-_";

// ===========================================================================
// Shared Deterministic Math, Noise, Tapered Primitives & Indexed LUT Helpers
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
    scanline_cut: Option<i32>,
    color: u8,
) {
    let steps = (((rx.max(ry)) * (a1 - a0).abs()).ceil() as usize).clamp(16, 80);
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
        let wx = cx + lx * cr - ly * sr;
        let wy = cy + lx * sr + ly * cr;
        nodes.push((wx, wy, max_hw * w));
    }
    if let Some(stride) = scanline_cut {
        let mut tmp = IndexedCanvas::new(canvas.width(), canvas.height(), canvas.palette().clone(), 0)
            .expect("tmp crescent canvas");
        draw_tapered_ribbon(&mut tmp, &nodes, color);
        let w = canvas.width() as i32;
        let h = canvas.height() as i32;
        for y in 0..h {
            if y % stride == 0 {
                continue;
            }
            for x in 0..w {
                if let Some(p) = tmp.get_pixel(x, y) {
                    if p != 0 {
                        canvas.set_pixel(x, y, p);
                    }
                }
            }
        }
    } else {
        draw_tapered_ribbon(canvas, &nodes, color);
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

#[allow(clippy::too_many_arguments)]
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

#[allow(clippy::too_many_arguments)]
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
        draw_spike(
            canvas,
            cx as f32,
            cy as f32,
            0.0,
            arm as f32 * 0.65,
            1.2,
            arm as f32 * 0.65,
            core_idx,
        );
        draw_spike(
            canvas,
            cx as f32,
            cy as f32,
            PI * 0.5,
            arm as f32 * 0.65,
            1.2,
            arm as f32 * 0.65,
            core_idx,
        );
    }
    canvas.set_pixel(cx, cy, core_idx);
    if arm >= 2 {
        canvas.set_pixel(cx - 1, cy, core_idx);
        canvas.set_pixel(cx + 1, cy, core_idx);
        canvas.set_pixel(cx, cy - 1, core_idx);
        canvas.set_pixel(cx, cy + 1, core_idx);
    }
}

fn draw_diamond(canvas: &mut IndexedCanvas, cx: i32, cy: i32, r: i32, color: u8) {
    let verts = [(cx, cy - r), (cx + r, cy), (cx, cy + r), (cx - r, cy)];
    fill_polygon(canvas, &verts, color);
}

// ===========================================================================
// STAGE 1: Blade Chimera-Style Neon Blade Slash + Holographic Afterimages
// ===========================================================================

const BC_W: u32 = 160;
const BC_H: u32 = 104;
const BC_FLOOR_Y: i32 = 80;

// 0:void/trans, 1..12:night bridge bg, 13..24:primary neon, 25..34:counter neon,
// 35..44:holo afterimages, 45..52:cyber ronin & drone, 53..60:lit asphalt/rail, 61..63:accents
const BC_CYAN_HEX: [&str; 64] = [
    "#060711", "#070914", "#0a0e1d", "#0e1529", "#131c36", "#1a2545", "#111420", "#181c2c",
    "#20283d", "#2c3650", "#1b1430", "#2f1b47", "#48265f", // 0..12
    "#ffffff", "#e2ffff", "#9efbff", "#45ecff", "#13c8f5", "#0aa2df", "#0d74b8", "#104c8a",
    "#0d3263", "#0a2042", "#275e96", "#428ec7", // 13..24 primary cyan neon
    "#fff2fb", "#ffc2ed", "#ff7cd4", "#ff3ba8", "#df1b85", "#a81067", "#6f0c4c", "#420933",
    "#732a63", "#aa3d8c", // 25..34 counter magenta neon
    "#b8fff8", "#6cf2ec", "#34cdd6", "#1c9eb5", "#187092", "#164d72", "#353f7f", "#5b4ca8",
    "#8f5cd4", "#242c57", // 35..44 hologram afterimages
    "#0a0c15", "#141a2b", "#202b44", "#314264", "#4d648f", "#738eb8", "#e8d2c6", "#ff66be",
    // 45..52 ronin & drone
    "#182438", "#1e324d", "#264366", "#2f5780", "#3a6fa0", "#2d2244", "#452d5c", "#5e3c78",
    // 53..60 lit asphalt/rail transitions
    "#fff29c", "#ffbb3d", "#05060c", // 61..63 spark & deep shadow
];

const BC_CRIMSON_HEX: [&str; 64] = [
    "#09050b", "#0b060d", "#120a14", "#1b0f1e", "#241528", "#301d35", "#1a111a", "#261822",
    "#36212e", "#4a2e3c", "#221319", "#3c1a24", "#5c2432", // 0..12
    "#ffffff", "#fff2e0", "#ffd19e", "#ff944d", "#ff5c26", "#e6351c", "#b81d18", "#851218",
    "#570b14", "#360710", "#8e2d2d", "#c74c3e", // 13..24 primary crimson/amber
    "#f2fbff", "#b8eeff", "#6cd4ff", "#2ea8ff", "#1a7ce0", "#1352b0", "#0e367a", "#09214f",
    "#2c4e8c", "#4273bd", // 25..34 counter ice-blue
    "#ffe8b8", "#ffbb73", "#f08646", "#c95830", "#963626", "#66201f", "#5e2b54", "#8a3668",
    "#ba4882", "#3a1e38", // 35..44 hologram afterimages
    "#0d0a10", "#1a1421", "#2b2136", "#423250", "#614b73", "#8c729e", "#f0d4c4", "#58e8ff",
    // 45..52
    "#2b1a22", "#3d2228", "#542a2e", "#6e3332", "#8f3f38", "#20223b", "#2a3154", "#3a4575",
    // 53..60
    "#d8ffff", "#68e6ff", "#060408", // 61..63
];

const BC_BIO_HEX: [&str; 64] = [
    "#06090e", "#070c11", "#0b141a", "#101e26", "#162a34", "#1d3844", "#121a1e", "#1a262b",
    "#24353c", "#314750", "#1d142c", "#311e47", "#4a2e66", // 0..12
    "#ffffff", "#effff0", "#beff9e", "#7cff4d", "#3de02d", "#1ab828", "#12872b", "#0e5e29",
    "#0b3e22", "#082819", "#2c7344", "#4aa662", // 13..24 primary bio-lime
    "#fbf0ff", "#e8b8ff", "#cb7aff", "#a442ff", "#7d1ee0", "#5914a8", "#3a0e73", "#220847",
    "#532b85", "#7a42bd", // 25..34 counter violet
    "#d8ffe8", "#94f5bd", "#52d99a", "#26ad7f", "#187d63", "#12544a", "#3d2c6e", "#5f3ea3",
    "#8e58d9", "#261c4a", // 35..44 hologram afterimages
    "#0a0d12", "#141c24", "#202e3a", "#304657", "#48677d", "#6a91ab", "#e6d2c8", "#c86dff",
    // 45..52
    "#182924", "#1f3a2e", "#28503b", "#33694a", "#41875c", "#261e3e", "#3a285c", "#52357d",
    // 53..60
    "#fff49c", "#ff9cd6", "#040609", // 61..63
];

fn build_blade_chimera_bg(pal: &Palette) -> Result<IndexedCanvas, String> {
    let mut bg = IndexedCanvas::new(BC_W, BC_H, pal.clone(), 1)?;
    // Sleek dark sky with subtle Bayer8x8 banding
    for y in 0..BC_FLOOR_Y {
        let t = y as f32 / BC_FLOOR_Y as f32;
        for x in 0..BC_W as i32 {
            let v = t * 3.8 + (bayer8(x, y) - 0.5) * 0.55;
            let idx = (1.0 + v).round().clamp(1.0, 5.0) as u8;
            bg.set_pixel(x, y, idx);
        }
    }
    // Distant minimal neo-Tokyo skyline silhouettes (low contrast so neon slashes pop!)
    let towers: [(i32, i32, i32, u8); 9] = [
        (4, 24, 16, 2),
        (22, 16, 14, 3),
        (38, 34, 18, 2),
        (58, 20, 12, 3),
        (74, 10, 18, 2),
        (96, 28, 16, 3),
        (114, 14, 15, 2),
        (132, 26, 18, 3),
        (150, 32, 12, 2),
    ];
    for &(tx, ty, tw, col) in &towers {
        fill_rect(&mut bg, tx, ty, tw, BC_FLOOR_Y - ty, col);
        // Subtle vertical signage strip (muted)
        if tx == 22 || tx == 114 {
            fill_rect(&mut bg, tx + 3, ty + 6, 3, 18, 11);
            fill_rect(&mut bg, tx + 4, ty + 8, 1, 14, 12);
        }
        if tx == 74 {
            fill_rect(&mut bg, tx + 11, ty + 8, 3, 24, 21);
        }
        // Tiny sparse window specks
        for wy in (ty + 5..BC_FLOOR_Y - 12).step_by(6) {
            for wx in (tx + 2..tx + tw - 2).step_by(4) {
                if hash2(wx, wy, 91) > 0.72 {
                    bg.set_pixel(wx, wy, 5);
                }
            }
        }
    }
    // Bridge parapet wall & crisp horizontal safety rail behind combatants
    fill_rect(&mut bg, 0, BC_FLOOR_Y - 13, BC_W as i32, 13, 6);
    draw_line(&mut bg, 0, BC_FLOOR_Y - 13, BC_W as i32 - 1, BC_FLOOR_Y - 13, 8);
    draw_line(&mut bg, 0, BC_FLOOR_Y - 21, BC_W as i32 - 1, BC_FLOOR_Y - 21, 7);
    draw_line(&mut bg, 0, BC_FLOOR_Y - 20, BC_W as i32 - 1, BC_FLOOR_Y - 20, 9);
    for px in (8..BC_W as i32).step_by(24) {
        fill_rect(&mut bg, px, BC_FLOOR_Y - 23, 3, 23, 6);
        draw_line(&mut bg, px, BC_FLOOR_Y - 23, px, BC_FLOOR_Y - 1, 8);
        // Small recessed muted marker LED
        bg.set_pixel(px + 1, BC_FLOOR_Y - 16, 20);
    }
    // Rain-slicked asphalt deck with subtle Bayer8x8 texture + panel seam lines
    for y in BC_FLOOR_Y..BC_H as i32 {
        let t = (y - BC_FLOOR_Y) as f32 / (BC_H as i32 - BC_FLOOR_Y) as f32;
        for x in 0..BC_W as i32 {
            let seam = (y == BC_FLOOR_Y) || ((x + (y - BC_FLOOR_Y) / 2) % 36 == 0);
            let idx = if y == BC_FLOOR_Y {
                9
            } else if seam {
                6
            } else {
                let d = t * 1.4 + (bayer8(x, y) - 0.5) * 0.45;
                if d < 0.7 { 7 } else { 8 }
            };
            bg.set_pixel(x, y, idx);
        }
    }
    bg.set_pixel(15, BC_FLOOR_Y + 6, 6);
    Ok(bg)
}

/// Crisp articulated cyber-ronin silhouette (pose 0=crouch, 1=dash, 2=swing, 3=follow, 4=sheathe).
fn draw_cyber_ronin(
    canvas: &mut IndexedCanvas,
    cx: i32,
    feet_y: i32,
    pose: usize,
    mono_ramp: Option<(u8, u8, u8)>, // None = normal shaded, Some((hi, mid, lo)) = holo ghost
    scanline_stride: Option<i32>,
) {
    let mut tmp = IndexedCanvas::new(canvas.width(), canvas.height(), canvas.palette().clone(), 0)
        .expect("ronin tmp");
    // Sleek cyber-ronin silhouette with crisp steel-cyan rim highlights so she reads clearly!
    let (c_dark, c_mid, c_hi, c_trim, c_skin, c_visor) = match mono_ramp {
        None => (46, 47, 50, 16, 51, 14),
        Some((hi, mid, lo)) => (lo, mid, hi, hi, mid, hi),
    };

    let lean = match pose {
        0 => -2,
        1 => 7,
        2 => 9,
        3 => 6,
        _ => 1,
    };
    let crouch = match pose {
        0 => 4,
        1 => 5,
        2 => 4,
        3 => 2,
        _ => 0,
    };
    let head_x = cx + lean;
    let head_y = feet_y - 24 + crouch;
    let hip_x = cx - (lean / 4);
    let hip_y = feet_y - 10 + crouch / 2;

    // Flowing twin scarf/coat tails trailing left!
    let scarf_nodes = match pose {
        0 => vec![
            (head_x as f32 - 2.0, head_y as f32 + 5.0, 2.0),
            (cx as f32 - 10.0, feet_y as f32 - 15.0, 2.6),
            (cx as f32 - 18.0, feet_y as f32 - 11.0, 1.4),
            (cx as f32 - 22.0, feet_y as f32 - 8.0, 0.4),
        ],
        1 | 2 => vec![
            (head_x as f32 - 2.0, head_y as f32 + 4.0, 2.4),
            (cx as f32 - 12.0, feet_y as f32 - 18.0, 3.0),
            (cx as f32 - 25.0, feet_y as f32 - 20.0, 1.8),
            (cx as f32 - 34.0, feet_y as f32 - 17.0, 0.5),
        ],
        _ => vec![
            (head_x as f32 - 1.0, head_y as f32 + 5.0, 2.2),
            (cx as f32 - 9.0, feet_y as f32 - 17.0, 2.8),
            (cx as f32 - 16.0, feet_y as f32 - 13.0, 1.4),
            (cx as f32 - 20.0, feet_y as f32 - 9.0, 0.4),
        ],
    };
    draw_tapered_ribbon(&mut tmp, &scarf_nodes, c_mid);
    // Bright neon trim line along scarf top edge
    if mono_ramp.is_none() {
        for w in scarf_nodes.windows(2) {
            draw_line(
                &mut tmp,
                w[0].0.round() as i32,
                w[0].1.round() as i32 - 1,
                w[1].0.round() as i32,
                w[1].1.round() as i32 - 1,
                52,
            );
        }
    }

    // Back & front legs (planted cleanly on feet_y)
    let (bx, fx) = match pose {
        0 => (cx - 5, cx + 6),
        1 | 2 => (cx - 9, cx + 10),
        3 => (cx - 6, cx + 8),
        _ => (cx - 3, cx + 4),
    };
    draw_streak(&mut tmp, hip_x as f32, hip_y as f32, bx as f32, feet_y as f32 - 1.0, 2.2, 1.3, c_dark);
    draw_streak(&mut tmp, hip_x as f32 + 1.0, hip_y as f32, fx as f32, feet_y as f32 - 1.0, 2.3, 1.3, c_mid);
    fill_rect(&mut tmp, bx - 1, feet_y - 2, 4, 2, c_hi);
    fill_rect(&mut tmp, fx - 1, feet_y - 2, 4, 2, c_hi);

    // Sleek flaring cyber-haori coat skirt
    let coat = [
        (hip_x - 3, hip_y - 1),
        (hip_x + 4, hip_y - 1),
        (fx + 2, feet_y - 4),
        (bx - 5, feet_y - 5),
    ];
    fill_polygon(&mut tmp, &coat, c_dark);
    draw_line(&mut tmp, hip_x + 4, hip_y - 1, fx + 2, feet_y - 4, c_hi);

    // Torso
    let torso = [
        (head_x - 4, head_y + 4),
        (head_x + 4, head_y + 4),
        (hip_x + 4, hip_y),
        (hip_x - 4, hip_y),
    ];
    fill_polygon(&mut tmp, &torso, c_mid);
    draw_line(&mut tmp, head_x + 4, head_y + 4, hip_x + 4, hip_y, c_trim);

    // Head + bob hair + crisp visor
    fill_circle(&mut tmp, head_x, head_y, 4, c_dark);
    fill_rect(&mut tmp, head_x + 1, head_y - 1, 3, 2, c_skin);
    // Hair fringe sweeping back
    draw_streak(&mut tmp, head_x as f32 - 1.0, head_y as f32 - 3.0, head_x as f32 - 7.0, head_y as f32 + 1.0, 2.5, 0.7, c_mid);
    fill_rect(&mut tmp, head_x + 1, head_y - 1, 3, 1, c_visor);
    tmp.set_pixel(head_x + 3, head_y - 1, c_visor);

    // Weapon blade silhouette (only on solid ronin & lead pose)
    if mono_ramp.is_none() {
        let sx = head_x + 3;
        let sy = head_y + 7;
        match pose {
            0 => draw_streak(&mut tmp, sx as f32, sy as f32, sx as f32 - 17.0, sy as f32 + 5.0, 0.9, 0.4, 15),
            1 => draw_streak(&mut tmp, sx as f32 - 2.0, sy as f32, sx as f32 - 20.0, sy as f32 + 2.0, 0.8, 0.4, 15),
            2 => draw_streak(&mut tmp, sx as f32 + 1.0, sy as f32, sx as f32 + 24.0, sy as f32 - 4.0, 1.0, 0.4, 13),
            3 => draw_streak(&mut tmp, sx as f32 + 1.0, sy as f32, sx as f32 + 20.0, sy as f32 + 6.0, 0.9, 0.4, 15),
            _ => draw_streak(&mut tmp, hip_x as f32 - 1.0, hip_y as f32, hip_x as f32 - 14.0, hip_y as f32 + 3.0, 0.8, 0.4, 49),
        }
    }

    let w = canvas.width() as i32;
    let h = canvas.height() as i32;
    for y in 0..h {
        if let Some(stride) = scanline_stride {
            if y % stride == 0 {
                continue;
            }
        }
        for x in 0..w {
            if let Some(p) = tmp.get_pixel(x, y) {
                if p != 0 {
                    canvas.set_pixel(x, y, p);
                }
            }
        }
    }
}

/// Sleek hover-drone / cyber-sentinel target that splits along a glowing neon cut!
fn draw_cyber_target(canvas: &mut IndexedCanvas, cx: i32, cy: i32, split: f32, flash: bool) {
    let dx = (split * 5.0).round() as i32;
    let dy = (split * 3.5).round() as i32;
    // Stay readable on impact: dark obsidian hull + blazing cyan/white razor rim & seam (no flat white box!)
    let body = if flash { 45 } else { 46 };
    let rim = if flash { 14 } else { 49 };
    let core = if flash { 13 } else { 28 };

    // Upper half (slides up-right when sliced)
    let ux = cx + dx;
    let uy = cy - dy;
    let top_hull = [(ux - 9, uy - 2), (ux - 5, uy - 12), (ux + 7, uy - 12), (ux + 11, uy - 2)];
    fill_polygon(canvas, &top_hull, body);
    draw_line(canvas, ux - 5, uy - 12, ux + 7, uy - 12, rim);
    draw_line(canvas, ux - 9, uy - 2, ux - 5, uy - 12, rim);
    draw_line(canvas, ux + 11, uy - 2, ux + 7, uy - 12, rim);
    draw_line(canvas, ux - 9, uy - 2, ux + 11, uy - 2, if split > 0.05 || flash { 13 } else { 45 });
    fill_rect(canvas, ux - 3, uy - 8, 5, 3, core);

    // Lower half (slides slightly down-left)
    let lx = cx - dx / 2;
    let ly = cy + dy / 2;
    let bot_hull = [(lx - 9, ly - 1), (lx + 11, ly - 1), (lx + 7, ly + 10), (lx - 6, ly + 10)];
    fill_polygon(canvas, &bot_hull, body);
    draw_line(canvas, lx - 9, ly - 1, lx + 11, ly - 1, if split > 0.05 || flash { 26 } else { 45 });
    draw_line(canvas, lx - 6, ly + 10, lx + 7, ly + 10, rim);
    // Hover thruster glow
    fill_rect(canvas, lx - 2, ly + 11, 5, 2, if split > 0.4 { 47 } else { 17 });
}

fn render_blade_chimera_frame(sp_pal: &Palette, i: usize) -> Result<(IndexedCanvas, IndexedCanvas, IndexedCanvas), String> {
    let mut actor = IndexedCanvas::new(BC_W, BC_H, sp_pal.clone(), 0)?;
    let mut glow = IndexedCanvas::new(BC_W, BC_H, sp_pal.clone(), 0)?;
    let mut vfx = IndexedCanvas::new(BC_W, BC_H, sp_pal.clone(), 0)?;

    // Trajectory of cyber-ronin across the rooftop bridge (dash left -> right!)
    let (rx, pose, ghosts) = match i {
        0 => (34, 0, vec![]),
        1 => (32, 0, vec![]),
        2 => (42, 1, vec![(30, 0)]),
        3 => (60, 1, vec![(44, 1), (28, 0)]),
        4 => (72, 2, vec![(54, 1), (38, 1), (26, 0)]),
        5 => (78, 2, vec![(62, 1), (46, 1), (34, 0)]),
        6 => (82, 2, vec![(66, 2), (50, 1), (38, 1)]),
        7 => (85, 3, vec![(70, 2), (54, 1)]),
        8 => (87, 3, vec![(74, 2), (59, 1)]),
        9 => (88, 3, vec![(77, 3)]),
        10 => (88, 3, vec![]),
        11 => (88, 4, vec![]),
        12 => (88, 4, vec![]),
        13 => (88, 4, vec![]),
        14 => (88, 4, vec![]),
        _ => (88, 4, vec![]),
    };

    // Draw stepped Team-Ladybug holographic scanline afterimages (bright mint -> teal -> violet!)
    for (g_idx, &(gx, gp)) in ghosts.iter().enumerate() {
        let ramp = match g_idx {
            0 => (35, 36, 38),
            1 => (37, 39, 43),
            _ => (42, 41, 43),
        };
        let stride = if g_idx == 0 { 3 } else { 2 };
        draw_cyber_ronin(&mut glow, gx, BC_FLOOR_Y, gp, Some(ramp), Some(stride));
    }

    // Target cyber-sentinel
    let t_split = match i {
        0..=4 => 0.0,
        5 => 0.15,
        6 => 0.35,
        7 => 0.60,
        8 => 0.90,
        9..=13 => 1.25 + (i - 9) as f32 * 0.18,
        _ => 0.0,
    };
    if i <= 12 {
        draw_cyber_target(&mut actor, 118, BC_FLOOR_Y - 22, t_split, i == 4 || i == 5);
    } else if i == 15 {
        draw_cyber_target(&mut actor, 118, BC_FLOOR_Y - 22, 0.0, false);
    }
    draw_cyber_ronin(&mut actor, rx, BC_FLOOR_Y, pose, None, None);

    // Visor & anticipation blade glint
    if i == 1 || i == 2 {
        let glint = if i == 1 { 4 } else { 7 };
        draw_star_flare(&mut vfx, rx - 11, BC_FLOOR_Y - 14, glint, glint / 2, 13, 15, Some(27));
    }

    // Primary Neon Blade Crescent Slash + Counter-Magenta Echo!
    if i >= 3 && i <= 10 {
        let prog = (i - 3) as f32 / 7.0;
        let sc_x = 94.0;
        let sc_y = BC_FLOOR_Y as f32 - 22.0;
        let scan = if i >= 7 { Some(2) } else { None };
        let a_start = lerp(-2.45, -1.72, prog);
        let a_end = lerp(-0.32, 0.88, (prog * 1.48).min(1.0));
        let outer_hw = match i {
            3 => 3.5,
            4 => 7.2,
            5 => 8.0,
            6 => 6.4,
            7 => 4.6,
            8 => 3.0,
            _ => 1.5,
        };
        // Wide soft additive glow crescent behind blade (cleanly swept, no giant sphere!)
        draw_crescent_arc(&mut glow, sc_x, sc_y, 56.0, 25.0, -0.15, a_start - 0.12, a_end + 0.08, outer_hw + 3.2, 0.74, Some(2), 20);
        draw_crescent_arc(&mut glow, sc_x, sc_y + 1.5, 51.0, 22.0, 0.08, a_start + 0.05, a_end - 0.06, outer_hw * 0.58, 0.68, Some(2), 30);

        // Crisp opaque cyan neon outer blade
        draw_crescent_arc(&mut vfx, sc_x, sc_y, 55.0, 24.0, -0.15, a_start, a_end, outer_hw, 0.77, scan, 16);
        draw_crescent_arc(&mut vfx, sc_x, sc_y, 55.0, 24.0, -0.15, a_start + 0.08, a_end - 0.03, outer_hw * 0.58, 0.79, scan, 14);
        // Blazing pure white razor leading core
        if i >= 4 && i <= 8 {
            draw_crescent_arc(&mut vfx, sc_x + 1.0, sc_y - 0.5, 56.0, 24.5, -0.15, a_start + 0.20, a_end - 0.02, (outer_hw * 0.30).max(0.7), 0.82, None, 13);
        }
        // Sleek counter-magenta secondary ribbon trailing behind edge!
        if i >= 4 && i <= 9 {
            draw_crescent_arc(&mut vfx, sc_x + 1.5, sc_y + 1.5, 49.0, 19.0, 0.12, a_start + 0.16, a_end + 0.02, (outer_hw * 0.32).max(0.6), 0.70, if i >= 7 { Some(2) } else { None }, 27);
            if i <= 7 {
                draw_crescent_arc(&mut vfx, sc_x + 1.5, sc_y + 1.5, 49.0, 19.0, 0.12, a_start + 0.28, a_end - 0.02, (outer_hw * 0.14).max(0.4), 0.72, None, 25);
            }
        }
    }

    // Horizontal cyber-cut needle piercing the drone (tapered both ends!)
    if i >= 4 && i <= 9 {
        let len = match i {
            4 => 58.0,
            5 => 72.0,
            6 => 64.0,
            7 => 48.0,
            _ => 32.0,
        };
        let hw = if i <= 5 { 1.3 } else { 0.55 };
        let cy = BC_FLOOR_Y as f32 - 22.0;
        let nodes_g = [
            (118.0 - len * 0.65, cy + 5.0, 0.2),
            (118.0, cy - 0.2, hw + 1.8),
            (118.0 + len * 0.55, cy - 5.5, 0.2),
        ];
        draw_tapered_ribbon(&mut glow, &nodes_g, 29);
        let nodes_v = [
            (118.0 - len * 0.65, cy + 5.0, 0.1),
            (118.0, cy - 0.2, hw),
            (118.0 + len * 0.55, cy - 5.5, 0.1),
        ];
        draw_tapered_ribbon(&mut vfx, &nodes_v, 13);
        if i == 4 || i == 5 {
            let arm = if i == 4 { 14 } else { 10 };
            draw_star_flare(&mut vfx, 118, BC_FLOOR_Y - 22, arm, arm / 2, 13, 15, Some(26));
        }
    }

    // Crisp horizontal speed lines during peak dash
    if i >= 3 && i <= 7 {
        for s in 0..5 {
            let sy = BC_FLOOR_Y - 36 + s * 7 + (hash2(s, i as i32, 31) * 3.0) as i32;
            let sx0 = rx - 46 + (hash2(i as i32, s, 44) * 14.0) as i32;
            let slen = 18 + (hash2(s, 3, 77) * 20.0) as i32;
            let col = if s % 2 == 0 { 16 } else { 27 };
            draw_line(&mut glow, sx0, sy, sx0 + slen, sy, col);
        }
    }

    // Crisp holographic diamond & triangle spark burst from sliced drone!
    if i >= 5 && i <= 14 {
        let dt = (i - 4) as f32;
        for k in 0..16 {
            let ang = hash2(k, 1, 501) * TAU;
            let spd = 2.8 + hash2(k, 2, 501) * 5.2;
            let px = 118.0 + ang.cos() * spd * dt * (1.0 - dt * 0.032);
            let py = (BC_FLOOR_Y as f32 - 22.0) + ang.sin() * spd * dt * 0.68 + dt * dt * 0.14;
            if py >= BC_FLOOR_Y as f32 {
                continue;
            }
            let ix = px.round() as i32;
            let iy = py.round() as i32;
            let col = match k % 4 {
                0 => 13,
                1 => 15,
                2 => 27,
                _ => 61,
            };
            if dt < 4.5 && k % 3 == 0 {
                draw_diamond(&mut vfx, ix, iy, 2, col);
            } else if dt < 8.5 {
                vfx.set_pixel(ix, iy, col);
                if k % 2 == 0 {
                    vfx.set_pixel(ix + 1, iy, if col == 13 { 15 } else { col });
                }
            } else if hash2(k, i as i32, 99) > 0.35 {
                vfx.set_pixel(ix, iy, if col == 27 { 29 } else { 17 });
            }
        }
    }

    // Sheathing glint star!
    if i == 12 || i == 13 {
        let arm = if i == 12 { 6 } else { 3 };
        draw_star_flare(&mut vfx, rx - 5, BC_FLOOR_Y - 11, arm, 2, 13, 61, Some(16));
    }

    Ok((actor, glow, vfx))
}

// ===========================================================================
// STAGE 2: Animal Well-Style Dynamic Raycast Light, Fog & Water Splash
// ===========================================================================

const AW_W: u32 = 160;
const AW_H: u32 = 112;
const AW_WATER_Y: i32 = 82;
const AW_DRIP_X: i32 = 82;

// 0..10: cavern dark->lit stone, 11..20: moss dark->lit, 21..30: warm amber lantern glow,
// 31..40: deep cistern water & ripples, 41..48: pixel fog / dust motes,
// 49..56: splash seafoam/white/aqua, 57..63: warm stone transitions
const AW_AMBER_HEX: [&str; 64] = [
    "#010205", "#03050a", "#070b14", "#0d1320", "#161f30", "#222f44", "#32435b", "#475a75",
    "#60748f", "#7d90aa", "#a0b0c6", // 0..10 cavern stone
    "#040b09", "#081712", "#0e291f", "#17402f", "#24593d", "#377549", "#519453", "#73b560",
    "#9ed470", "#cde88b", // 11..20 moss
    "#331e08", "#54320d", "#7d4c14", "#a86b1d", "#d49128", "#f2b83a", "#ffdc64", "#fff09c",
    "#fffbe0", "#ffffff", // 21..30 lantern & gold core
    "#02060b", "#050d17", "#081726", "#0e2538", "#16384d", "#224e66", "#316880",
    "#47869c", "#66a7b8", "#8fc8d4", // 31..40 deep water -> lit cyan
    "#0f1824", "#1b2836", "#2a3b4a", "#3f525c", "#596a69", "#7c897a", "#a6ad92", "#d4d4b2",
    // 41..48 lantern-lit drifting fog & dust
    "#3d737f", "#5e9ea8", "#87c9cf", "#b5ebec", "#defafa", "#ffffff", "#2c4c57", "#1a303b",
    // 49..56 water splash & crown
    "#3b2a1f", "#593e28", "#785532", "#996f3e", "#b88d4e", "#2b1f1a", "#4a3322",
    // 57..63 stone lit by warm amber torch!
];

const AW_CYAN_HEX: [&str; 64] = [
    "#010206", "#02050c", "#060b18", "#0b1426", "#122038", "#1c304f", "#2a4369", "#3c5a82",
    "#53759e", "#7093ba", "#95b5d6", // 0..10
    "#030a0c", "#06161a", "#0b282d", "#134044", "#1f5b5d", "#317a78", "#489c94", "#66bfb2",
    "#8edec8", "#c2f5df", // 11..20
    "#081c2e", "#0c2d4a", "#11436b", "#175e91", "#207eb8", "#30a6de", "#52d1f7", "#8cf0ff",
    "#c9fbff", "#ffffff", // 21..30 bioluminescent cyan orb
    "#01050c", "#040c1a", "#07162b", "#0c2440", "#133657", "#1d4c73", "#2b678f",
    "#3f86ad", "#5ca8c9", "#85cce3", // 31..40
    "#0d1929", "#172b40", "#244059", "#365873", "#4c7490", "#6995b0", "#90bad1", "#c0e2ed",
    // 41..48
    "#2f6c85", "#4c94ad", "#73bdd4", "#a3e0ed", "#d4f6fa", "#ffffff", "#204759", "#122b38",
    // 49..56
    "#19314a", "#244566", "#315b82", "#4174a0", "#558fbf", "#264e66", "#346a85",
    // 57..63
];

const AW_CRIMSON_HEX: [&str; 64] = [
    "#020105", "#05030a", "#0c0713", "#150e20", "#211630", "#302142", "#443059", "#5b4273",
    "#75588f", "#9173ab", "#b396cc", // 0..10
    "#09040b", "#160917", "#260f26", "#3b1736", "#542248", "#70305a", "#8f426b", "#b05a7d",
    "#d17a93", "#eda6b4", // 11..20
    "#2e0814", "#4d0d20", "#73132d", "#9c1a3a", "#c72848", "#ed425c", "#ff707c", "#ffa6aa",
    "#ffd8d6", "#ffffff", // 21..30 crimson candle orb
    "#050208", "#0b0612", "#130b20", "#1e1230", "#2d1c42", "#402957", "#57396e",
    "#714d87", "#9066a3", "#b585bf", // 31..40
    "#180f21", "#281833", "#3d2447", "#57315c", "#754270", "#965985", "#ba779c", "#de9eb8",
    // 41..48
    "#633b5c", "#8c577e", "#b87ba2", "#deabc8", "#f7dbe8", "#ffffff", "#422740", "#261526",
    // 49..56
    "#331929", "#4f2439", "#6e3048", "#913f59", "#b5526b", "#4f2447", "#703160",
    // 57..63
];

struct WellSceneData {
    bg: IndexedCanvas,
    occluders: Vec<bool>,
    vines: Vec<(i32, i32)>,
}

fn build_animal_well_cavern(pal: &Palette) -> Result<WellSceneData, String> {
    let mut bg = IndexedCanvas::new(AW_W, AW_H, pal.clone(), 0)?;
    let w = AW_W as usize;
    let h = AW_H as usize;
    let mut occluders = vec![false; w * h];

    // Deep dark textured cavern background wall (brickwork hints + subtle cavern rock!)
    for y in 0..AW_WATER_Y {
        for x in 0..AW_W as i32 {
            let n = fbm2(x as f32 * 0.08, y as f32 * 0.08, 701);
            // Very subtle ancient cistern masonry blocks
            let row = y / 10;
            let brick_x = (x + (row % 2) * 8) % 16;
            let mortar = y % 10 == 0 || brick_x == 0;
            let idx = if mortar && n > 0.35 {
                1
            } else if n > 0.62 {
                3
            } else if n > 0.42 {
                2
            } else {
                1
            };
            bg.set_pixel(x, y, idx);
        }
    }

    // Overhanging ceiling rock + jagged stalactites (the center one at AW_DRIP_X drips water!)
    let mut mark_occ = |canvas: &mut IndexedCanvas, x: i32, y: i32, idx: u8| {
        if x >= 0 && y >= 0 && x < AW_W as i32 && y < AW_H as i32 {
            canvas.set_pixel(x, y, idx);
            occluders[(y as usize) * w + (x as usize)] = true;
        }
    };

    for x in 0..AW_W as i32 {
        let base_ceil = 9.0 + fbm2(x as f32 * 0.09, 2.1, 303) * 9.0;
        let spike_c = (1.0 - ((x - AW_DRIP_X) as f32).abs() / 5.5).max(0.0) * 18.0;
        let spike_l = (1.0 - ((x - 42) as f32).abs() / 6.0).max(0.0) * 14.0;
        let spike_r = (1.0 - ((x - 122) as f32).abs() / 6.5).max(0.0) * 16.0;
        let ceil_y = (base_ceil + spike_c + spike_l + spike_r).round() as i32;
        for y in 0..ceil_y {
            let edge = y >= ceil_y - 2;
            let idx = if edge && hash2(x, y, 55) > 0.45 { 13 } else { 4 };
            mark_occ(&mut bg, x, y, idx);
        }
    }

    // Left stepped shadow-casting ruin pillar (casts dramatic Animal Well raycast shadows!)
    for y in 42..AW_WATER_Y + 2 {
        let half_w = if y < 48 || y > 74 { 10 } else { 8 };
        for x in (40 - half_w)..=(40 + half_w) {
            let shade = if (x - 40i32).abs() >= half_w - 1 { 3 } else { 4 };
            let moss = y <= 46 && hash2(x, y, 12) > 0.35;
            mark_occ(&mut bg, x, y, if moss { 14 } else { shade });
        }
    }

    // Right carved monolith archway column
    for y in 34..AW_WATER_Y + 2 {
        let half_w = if y < 40 || y > 74 { 11 } else { 9 };
        for x in (122 - half_w)..=(122 + half_w) {
            let carved = (y == 48 || y == 54 || y == 60) && (x - 122i32).abs() < 6;
            let shade = if carved { 2 } else { 4 };
            let moss = y <= 38 && hash2(x, y, 88) > 0.30;
            mark_occ(&mut bg, x, y, if moss { 14 } else { shade });
        }
    }

    // Hanging moss vine strands (sway in animation, NOT shadow-occluders so light peeks through!)
    let vines = vec![(22, 26), (29, 35), (56, 22), (65, 31), (98, 28), (108, 20), (140, 32), (147, 25)];

    // Side mossy ledges flanking the deep cistern pool
    for y in (AW_WATER_Y - 6)..AW_H as i32 {
        for x in 0..16 {
            if x < 12 + (y - AW_WATER_Y).max(0) / 4 {
                mark_occ(&mut bg, x, y, if y < AW_WATER_Y { 14 } else { 3 });
            }
        }
        for x in 144..AW_W as i32 {
            if x > 147 - (y - AW_WATER_Y).max(0) / 4 {
                mark_occ(&mut bg, x, y, if y < AW_WATER_Y { 14 } else { 3 });
            }
        }
    }

    // Cistern dark water surface & submerged rocks
    for y in AW_WATER_Y..AW_H as i32 {
        let t = (y - AW_WATER_Y) as f32 / (AW_H as i32 - AW_WATER_Y) as f32;
        for x in 0..AW_W as i32 {
            if occluders[(y as usize) * w + (x as usize)] {
                continue;
            }
            let idx = if y == AW_WATER_Y {
                34
            } else {
                let d = t * 2.2 + (bayer8(x, y) - 0.5) * 0.4;
                (33.0 - d).round().clamp(31.0, 34.0) as u8
            };
            bg.set_pixel(x, y, idx);
        }
    }

    Ok(WellSceneData { bg, occluders, vines })
}

fn render_animal_well_frame(
    data: &WellSceneData,
    pal: &Palette,
    i: usize,
    total_frames: usize,
) -> Result<IndexedCanvas, String> {
    let p = i as f32 / total_frames as f32;
    let theta = p * TAU;
    let mut c = data.bg.clone();

    // Orbiting luminous spirit/lantern orb sweeping smoothly between pillars (never swallowed!)
    // so raycast shadows visibly sweep behind stalactites & pillar edges on EVERY frame!
    let lx = 80.0 + theta.sin() * 26.0;
    let ly = 48.0 + (theta * 2.0 + 0.4).cos() * 11.0;

    // Gentle swaying hanging vines (drawn BEFORE lighting so the orb truly lights them!)
    for (vi, &(vx, vlen)) in data.vines.iter().enumerate() {
        for dy in 0..vlen {
            let sway = ((theta + dy as f32 * 0.16 + vi as f32 * 1.1).sin() * (dy as f32 * 0.085))
                .round() as i32;
            let px = vx + sway;
            let py = 10 + dy;
            if py < AW_WATER_Y {
                c.set_pixel(px, py, if dy % 4 == 0 { 14 } else { 13 });
                if dy % 5 == 2 {
                    c.set_pixel(px + 1, py, 12);
                }
            }
        }
    }

    // Subtle multi-layer drifting pixel fog hugging the water surface (revealed cleanly by the light!)
    for y in (AW_WATER_Y - 22)..AW_WATER_Y {
        let band = 1.0 - ((y - (AW_WATER_Y - 8)).abs() as f32 / 14.0).clamp(0.0, 1.0);
        for x in 0..AW_W as i32 {
            let idx_lin = (y as usize) * (AW_W as usize) + (x as usize);
            if data.occluders[idx_lin] {
                continue;
            }
            let drift = fbm2(x as f32 * 0.055 + p * 6.0, y as f32 * 0.14, 909);
            if drift * band > 0.36 + (bayer8(x, y) - 0.5) * 0.14 {
                c.set_pixel(x, y, 43);
            }
        }
    }

    // 1. REAL 2D Bresenham raycast dynamic light + hue-locked passes (zero green freckles on stone!)
    let lantern_hex = match pal.name.as_str() {
        "aw_cyan64" => "#56e6ff",
        "aw_crimson64" => "#ff5c72",
        _ => "#ffa838",
    };
    let stone_water_fog_exclude: Vec<u8> = (11..=20).collect();
    let spec_stone = PointLightSpec {
        x: lx,
        y: ly,
        radius: 78.0,
        color: lantern_hex.to_string(),
        intensity: 0.80,
        falloff: 1.75,
        blend: LightBlendMode::Screen,
        matrix: OrderedMatrix::Bayer8x8,
        orbit_radius: 0.0,
        orbit_phase_offset: 0.0,
        orbit_cycles: 1.0,
        pulse_amp: 0.04,
        pulse_cycles: 2.0,
        cast_shadows: true,
        occluder_indices: vec![],
        soft_radius: 1.6,
        occluder_front_lit: 0.90,
        exclude_indices: stone_water_fog_exclude,
        palette_subset: vec![
            1, 2, 3, 4, 5, 6, 7, 8, 9,
            21, 22, 23, 24, 25,
            31, 32, 33, 34, 35, 36, 37, 38, 39,
            41, 42, 43, 44, 45, 46, 47,
            57, 58, 59, 60, 61, 62, 63,
        ],
    };
    apply_point_light(&mut c, &spec_stone, Some(&data.occluders), p)?;
    // Separate hue-locked moss lighting pass so ONLY moss/vines shift into sunlit emerald!
    let non_moss_exclude: Vec<u8> = (0u8..=63).filter(|idx| !(11..=20).contains(idx)).collect();
    let spec_moss = PointLightSpec {
        exclude_indices: non_moss_exclude,
        palette_subset: (11..=20).collect(),
        ..spec_stone.clone()
    };
    apply_point_light(&mut c, &spec_moss, Some(&data.occluders), p)?;
    // Facing 1px bright rim edge on mossy pillars & stalactites!
    apply_dynamic_rim_light(&mut c, &spec_stone, &data.occluders, 19, p);

    // 2. Inverted cistern water reflection (mirrors lit pillars & lantern orb with smooth concentric ripples!)
    let impact_phase = if i >= 5 { (i - 5) as f32 / (total_frames - 5) as f32 } else { 0.0 };
    let ripple_amp = if i >= 5 { (1.0 - impact_phase).powf(1.25) * 2.2 } else { 0.45 };
    let snap = c.pixels().to_vec();
    for y in (AW_WATER_Y + 1)..AW_H as i32 {
        let depth = (y - AW_WATER_Y) as f32;
        let mirror_y = (AW_WATER_Y - 1 - (depth * 1.15).round() as i32).clamp(0, AW_WATER_Y - 1);
        for x in 0..AW_W as i32 {
            let lin = (y as usize) * (AW_W as usize) + (x as usize);
            if data.occluders[lin] {
                continue;
            }
            let dist_drip = (x - AW_DRIP_X).abs() as f32;
            let wave = ((dist_drip * 0.42 - impact_phase * 18.0 + depth * 0.45).sin() * ripple_amp)
                .round() as i32;
            let sx = (x + wave).clamp(0, AW_W as i32 - 1);
            let m_idx = snap[(mirror_y as usize) * (AW_W as usize) + (sx as usize)];
            // Subtle organic shimmer fade with depth (no harsh uniform % 4 stripes!)
            let shimmer = (depth * 0.85 + (x as f32 * 0.17)).sin();
            if depth > 14.0 && shimmer < -0.35 && bayer8(x, y) > 0.52 {
                continue;
            }
            if m_idx >= 5 && m_idx <= 10 || m_idx >= 57 {
                c.set_pixel(x, y, if depth < 10.0 { 36 } else if depth < 20.0 { 34 } else { 33 });
            } else if m_idx >= 15 && m_idx <= 20 {
                c.set_pixel(x, y, if depth < 9.0 { 35 } else { 33 });
            } else if m_idx >= 43 && m_idx <= 48 {
                c.set_pixel(x, y, if depth < 10.0 { 37 } else { 34 });
            }
        }
    }
    // Orb shimmer column directly on water surface (clamped smoothly to center gap)
    render_wet_floor_reflection_masked(
        &mut c,
        AW_WATER_Y + 1,
        lx,
        16.0,
        p,
        &[22, 23, 24, 26],
        Some(&data.occluders),
        Some((lx, ly)),
    );

    // 3. Falling droplet from stalactite (F0..F5) -> Splash Crown + Ballistic Droplets (F5..F15)!
    if i <= 4 {
        let dt = i as f32 / 4.0;
        let dy = lerp(31.0, AW_WATER_Y as f32 - 1.0, dt * dt);
        let diy = dy.round() as i32;
        if i == 0 {
            // Hanging bead swelling on stalactite tip
            c.set_pixel(AW_DRIP_X, 31, 52);
            c.set_pixel(AW_DRIP_X, 32, 54);
        } else {
            draw_line(&mut c, AW_DRIP_X, diy - 3, AW_DRIP_X, diy, 51);
            c.set_pixel(AW_DRIP_X, diy, 54);
            c.set_pixel(AW_DRIP_X - 1, diy - 1, 49);
        }
    }

    if i >= 5 && i <= 13 {
        let st = (i - 5) as f32;
        // Expanding crisp concentric elliptical surface ripples fading cleanly before loop seam!
        for r_k in 0..3 {
            let rr = (st * 4.8 - r_k as f32 * 8.5).max(0.0);
            if rr > 1.5 && rr < 40.0 {
                let col = if r_k == 0 && st < 4.5 {
                    52
                } else if rr < 24.0 {
                    50
                } else {
                    37
                };
                if i == 13 && r_k == 0 {
                    continue;
                }
                let rx = rr;
                let ry = (rr * 0.22).max(1.2);
                let steps = (rx * 2.8) as usize;
                for s in 0..steps {
                    let a = (s as f32 / steps as f32) * TAU;
                    let px = (AW_DRIP_X as f32 + a.cos() * rx).round() as i32;
                    let py = (AW_WATER_Y as f32 + 1.5 + a.sin() * ry).round() as i32;
                    if px >= 16 && px < 144 && py >= AW_WATER_Y && py < AW_H as i32 {
                        c.set_pixel(px, py, col);
                    }
                }
            }
        }
        // Organic curling scalloped water splash crown & teardrop plume (F5..F9)
        if i <= 9 {
            let t_sp = (i - 5) as f32 / 4.0;
            let crown_h = match i {
                5 => 6.0,
                6 => 13.0,
                7 => 15.0,
                8 => 10.0,
                _ => 4.5,
            };
            let spread = 5.5 + t_sp * 9.5;
            // Curved outward-curling splash ribbons (Bezier arcs!) instead of straight sticks
            for (side, scale_h, scale_w) in [(-1.0f32, 0.92, 1.0), (1.0, 1.05, 1.08), (-0.55, 0.62, 0.58), (0.55, 0.72, 0.64)] {
                let mut nodes = Vec::with_capacity(11);
                for k in 0..=10 {
                    let u = k as f32 / 10.0;
                    // Outward curve that arches up and slightly curls outward/down at tip!
                    let bx = AW_DRIP_X as f32 + side * (1.5 + spread * scale_w * u.powf(0.82));
                    let arch = (u * PI * 0.78).sin();
                    let by = AW_WATER_Y as f32 - crown_h * scale_h * arch + u * u * t_sp * 3.0;
                    let hw = (1.0 - u * 0.85) * (if i <= 7 { 1.75 } else { 1.15 });
                    nodes.push((bx, by, hw));
                }
                draw_tapered_ribbon(&mut c, &nodes, 50);
                // Crisp sunlit aqua-white inner crest lip
                let bright_nodes: Vec<(f32, f32, f32)> = nodes
                    .iter()
                    .take(8)
                    .map(|&(x, y, hw)| (x, y - 0.5, (hw * 0.55).max(0.35)))
                    .collect();
                draw_tapered_ribbon(&mut c, &bright_nodes, if i <= 7 { 53 } else { 52 });
                // Detached curling tip bead
                if let Some(&(tx, ty, _)) = nodes.last() {
                    c.set_pixel(tx.round() as i32, ty.round() as i32 - 1, 54);
                }
            }
            // Soft central rounded swell & narrow bouncing droplet column
            if i == 5 || i == 6 {
                fill_circle(&mut c, AW_DRIP_X, AW_WATER_Y - 1, 3, 51);
                fill_circle(&mut c, AW_DRIP_X, AW_WATER_Y - 2, 2, 53);
            }
            if i == 6 || i == 7 || i == 8 {
                let top_y = AW_WATER_Y as f32 - match i { 6 => 11.0, 7 => 18.0, _ => 13.0 };
                let mid_nodes = [
                    (AW_DRIP_X as f32, AW_WATER_Y as f32, 2.1),
                    (AW_DRIP_X as f32 - 0.4, lerp(AW_WATER_Y as f32, top_y, 0.5), 1.1),
                    (AW_DRIP_X as f32 + 0.3, top_y + 2.5, 0.7),
                    (AW_DRIP_X as f32, top_y, 1.3),
                ];
                draw_tapered_ribbon(&mut c, &mid_nodes, 51);
                c.set_pixel(AW_DRIP_X, top_y.round() as i32, 54);
            }
        }
        // Ballistic pixel water droplets arcing cleanly out & falling back in!
        for d in 0..14 {
            let side = if d % 2 == 0 { 1.0 } else { -1.0 };
            let vx = side * (1.2 + hash2(d, 1, 211) * 3.8);
            let vy0 = -(3.4 + hash2(d, 2, 211) * 3.6);
            let px = AW_DRIP_X as f32 + vx * st;
            let py = AW_WATER_Y as f32 + vy0 * st + 0.58 * st * st;
            if py > AW_WATER_Y as f32 + 1.0 || px < 16.0 || px >= 144.0 {
                continue;
            }
            let dist_light = ((px - lx).powi(2) + (py - ly).powi(2)).sqrt();
            let col = if dist_light < 42.0 { 54 } else if dist_light < 68.0 { 52 } else { 50 };
            c.set_pixel(px.round() as i32, py.round() as i32, col);
            if d % 3 == 0 && st < 5.0 {
                c.set_pixel(px.round() as i32, py.round() as i32 + 1, 50);
            }
        }
    }

    // 4. Floating dust motes that sparkle ONLY inside the lantern's illumination sphere!
    for m in 0..22 {
        let bx = 18.0 + hash2(m, 1, 808) * 124.0;
        let by = 18.0 + hash2(m, 2, 808) * 60.0;
        let mx = bx + (theta + m as f32 * 0.9).sin() * 6.0;
        let my = by + (theta * 2.0 + m as f32 * 1.4).cos() * 4.0;
        let d = ((mx - lx).powi(2) + (my - ly).powi(2)).sqrt();
        if d < 54.0 {
            let ix = mx.round() as i32;
            let iy = my.round() as i32;
            if ix >= 0 && iy >= 0 && ix < AW_W as i32 && iy < AW_WATER_Y {
                if !data.occluders[(iy as usize) * (AW_W as usize) + (ix as usize)] {
                    c.set_pixel(ix, iy, if d < 28.0 { 27 } else { 47 });
                }
            }
        }
    }

    // 5. Render luminous floating lantern/spirit orb core + silky Bayer8x8 emissive bloom!
    let lix = lx.round() as i32;
    let liy = ly.round() as i32;
    fill_circle(&mut c, lix, liy, 3, 25);
    fill_circle(&mut c, lix, liy, 2, 27);
    c.set_pixel(lix, liy, 30);
    c.set_pixel(lix + 1, liy, 28);
    c.set_pixel(lix, liy - 1, 28);
    apply_emissive_bloom(&mut c, &[28, 30], 5, 0.28, Some(lantern_hex), OrderedMatrix::Bayer8x8)?;
    // Re-stamp ultra crisp pure white lantern heart
    c.set_pixel(lix, liy, 30);
    c.set_pixel(lix - 1, liy, 28);
    c.set_pixel(lix + 1, liy, 28);

    Ok(c)
}

// ===========================================================================
// STAGE 3: Katana Zero-Style Slash Impact, Inversion Cut-Band & Chromatic Split
// ===========================================================================

const KZ_W: u32 = 160;
const KZ_H: u32 = 96;
const KZ_BAR: i32 = 9; // Widescreen neo-noir cinema bars (top 0..9, bottom 87..96)
const KZ_FLOOR_Y: i32 = 74;

// 0:trans/bar, 1..12:midnight rain corridor, 13..24:blazing crimson/white slash,
// 25..34:electric cyan complement (chromatic split!), 35..44:samurai/guard/rain,
// 45..52:lit floor/glass transitions, 53..63:deep black/crimson cut-in accents
const KZ_VHS_HEX: [&str; 64] = [
    "#040408", "#070812", "#0c0f20", "#131730", "#1b2142", "#262e59", "#101424", "#182038",
    "#232e4d", "#334269", "#1f1526", "#361c34", "#542240", // 0..12 corridor & glass
    "#ffffff", "#fff0f4", "#ffb8c8", "#ff6485", "#ff1744", "#d90f3b", "#a80a2e", "#730620",
    "#420413", "#26020b", "#ff425e", "#c92045", // 13..24 blazing crimson
    "#e8ffff", "#a6f6ff", "#4de8ff", "#00c8f2", "#0091c7", "#005e91", "#003761", "#001d3b",
    "#366294", "#6698cc", // 25..34 electric cyan complement
    "#050208", "#101322", "#1e253d", "#313c5c", "#4d5c85", "#7688b5", "#adbfe3", "#576f99",
    "#394c70", "#222e47", // 35..44 silhouettes & rain
    "#261626", "#3d182e", "#5e1c38", "#851f40", "#16263d", "#1d3857", "#264e73", "#326891",
    // 45..52 lit wet corridor floor
    "#ff0033", "#cc0029", "#99001f", "#140005", "#29000a", "#ff8fa3", "#fff5a8", "#ffd452",
    "#020104", "#08060c", "#1a0a14", // 53..63 impact cut-in & sparks
];

const KZ_GOLD_HEX: [&str; 64] = [
    "#030505", "#050a0a", "#091414", "#102120", "#18302e", "#22423d", "#0f1c1c", "#172b2a",
    "#223d3b", "#315450", "#1f1d14", "#36311c", "#544822", // 0..12
    "#ffffff", "#fffbe0", "#ffe89e", "#ffcf4d", "#ffae14", "#de8308", "#ad5b05", "#783804",
    "#451f03", "#261002", "#ffc440", "#c98b1e", // 13..24 Chronos gold
    "#f2ecff", "#d4bfff", "#a67eff", "#7842ff", "#5220d9", "#3412a1", "#1d096b", "#0e043d",
    "#4c3399", "#7c5ecc", // 25..34 violet complement
    "#050402", "#121515", "#212726", "#343e3c", "#505f5c", "#788c87", "#afc2bd", "#5b756f",
    "#3c524d", "#24332f", // 35..44
    "#262112", "#3d3315", "#5c4b19", "#82671d", "#23193b", "#342254", "#482e70", "#5f3d91",
    // 45..52
    "#ff9900", "#cc7400", "#995300", "#140c00", "#291a00", "#ffe08f", "#c8fff4", "#7cffde",
    "#020303", "#070a09", "#171408", // 53..63
];

const KZ_INK_HEX: [&str; 64] = [
    "#050505", "#0d0d0f", "#141417", "#1e1e24", "#2a2a30", "#383840", "#1a1a1d", "#26262b",
    "#34343b", "#474750", "#1f1214", "#36181c", "#522026", // 0..12
    "#ffffff", "#fff5f5", "#ffc8c8", "#ff7070", "#e6192e", "#bd1022", "#8f0a18", "#5e050f",
    "#360309", "#1c0104", "#ff4757", "#c41d2e", // 13..24 Sumi-e vermilion
    "#ffffff", "#e0e0e0", "#c0c0c0", "#9e9e9e", "#7a7a7a", "#595959", "#3c3c3c", "#242424",
    "#6b6b6b", "#949494", // 25..34 silver complement
    "#000000", "#161618", "#262629", "#3d3d42", "#5c5c63", "#85858c", "#b8b8bf", "#73737a",
    "#4f4f54", "#2f2f33", // 35..44
    "#241214", "#3b171b", "#591d24", "#7d242d", "#262629", "#36363a", "#4a4a50", "#616169",
    // 45..52
    "#ff0f27", "#cc0018", "#990012", "#140002", "#290005", "#ff99a3", "#f5f5f5", "#d4d4d4",
    "#000000", "#080808", "#1a080a", // 53..63
];

fn build_katana_bg(pal: &Palette) -> Result<IndexedCanvas, String> {
    let mut bg = IndexedCanvas::new(KZ_W, KZ_H, pal.clone(), 0)?;
    // Top & bottom cinema letterbox bars
    fill_rect(&mut bg, 0, 0, KZ_W as i32, KZ_BAR, 61);
    fill_rect(&mut bg, 0, KZ_H as i32 - KZ_BAR, KZ_W as i32, KZ_BAR, 61);

    // Midnight rain-blue glass corridor inside [KZ_BAR..KZ_FLOOR_Y]
    for y in KZ_BAR..KZ_FLOOR_Y {
        let t = (y - KZ_BAR) as f32 / (KZ_FLOOR_Y - KZ_BAR) as f32;
        for x in 0..KZ_W as i32 {
            let v = t * 2.8 + (bayer8(x, y) - 0.5) * 0.45;
            let idx = (1.0 + v).round().clamp(1.0, 4.0) as u8;
            bg.set_pixel(x, y, idx);
        }
    }
    // Tall shoji/glass window mullions
    for mx in (18..KZ_W as i32).step_by(28) {
        fill_rect(&mut bg, mx, KZ_BAR, 3, KZ_FLOOR_Y - KZ_BAR, 6);
        draw_line(&mut bg, mx, KZ_BAR, mx, KZ_FLOOR_Y - 1, 8);
    }
    // Sleek distant neon sign strip along mid horizon
    fill_rect(&mut bg, 0, 46, KZ_W as i32, 3, 11);
    draw_line(&mut bg, 0, 47, KZ_W as i32 - 1, 47, 12);
    fill_rect(&mut bg, 48, 34, 24, 2, 31);
    fill_rect(&mut bg, 108, 38, 18, 2, 31);

    // Wet reflective hallway floor
    for y in KZ_FLOOR_Y..(KZ_H as i32 - KZ_BAR) {
        for x in 0..KZ_W as i32 {
            let seam = y == KZ_FLOOR_Y || (x % 32 == 0);
            bg.set_pixel(x, y, if y == KZ_FLOOR_Y { 9 } else if seam { 6 } else { 7 });
        }
    }
    Ok(bg)
}

fn draw_kz_assassin(canvas: &mut IndexedCanvas, cx: i32, feet_y: i32, pose: usize, col_override: Option<u8>) {
    let body = col_override.unwrap_or(35);
    let mid = col_override.unwrap_or(37);
    let rim = col_override.unwrap_or(40);
    let scarf = col_override.unwrap_or(17);

    let lean = match pose {
        0 => -2,
        1 => 10,
        2 => 7,
        _ => 1,
    };
    let head_x = cx + lean;
    let head_y = feet_y - 23 + if pose == 1 { 4 } else { 2 };
    let hip_x = cx;
    let hip_y = feet_y - 10;

    // Sharp jagged flowing crimson scarf!
    let scarf_pts = match pose {
        1 | 2 => vec![
            (head_x as f32 - 2.0, head_y as f32 + 4.0, 2.0),
            (cx as f32 - 12.0, head_y as f32 + 2.0, 2.4),
            (cx as f32 - 24.0, head_y as f32 + 6.0, 1.3),
            (cx as f32 - 30.0, head_y as f32 + 4.0, 0.3),
        ],
        _ => vec![
            (head_x as f32 - 2.0, head_y as f32 + 4.0, 1.8),
            (cx as f32 - 9.0, head_y as f32 + 7.0, 2.1),
            (cx as f32 - 15.0, head_y as f32 + 12.0, 0.6),
        ],
    };
    draw_tapered_ribbon(canvas, &scarf_pts, scarf);

    // Legs
    draw_streak(canvas, hip_x as f32, hip_y as f32, (cx - 6) as f32, feet_y as f32 - 1.0, 2.1, 1.2, body);
    draw_streak(canvas, hip_x as f32 + 1.0, hip_y as f32, (cx + 7) as f32, feet_y as f32 - 1.0, 2.1, 1.2, mid);
    // Bathrobe / trenchcoat torso
    fill_polygon(
        canvas,
        &[
            (head_x - 3, head_y + 4),
            (head_x + 4, head_y + 4),
            (hip_x + 5, hip_y + 2),
            (hip_x - 5, hip_y + 2),
        ],
        body,
    );
    draw_line(canvas, head_x + 4, head_y + 4, hip_x + 5, hip_y + 2, rim);
    // Head + angular ponytail
    fill_circle(canvas, head_x, head_y, 4, body);
    draw_streak(canvas, head_x as f32 - 2.0, head_y as f32 - 2.0, head_x as f32 - 9.0, head_y as f32 + 2.0, 2.0, 0.4, body);
    if col_override.is_none() {
        canvas.set_pixel(head_x + 2, head_y - 1, 13);
    }
    // Katana silhouette
    match pose {
        0 => draw_streak(canvas, hip_x as f32 + 2.0, hip_y as f32 - 2.0, hip_x as f32 - 15.0, hip_y as f32 + 1.0, 0.8, 0.4, rim),
        1 => draw_streak(canvas, head_x as f32 + 3.0, head_y as f32 + 6.0, head_x as f32 - 20.0, head_y as f32 + 12.0, 0.9, 0.3, 13),
        2 => draw_streak(canvas, head_x as f32 + 3.0, head_y as f32 + 6.0, head_x as f32 + 22.0, head_y as f32 + 1.0, 0.9, 0.3, rim),
        _ => draw_streak(canvas, hip_x as f32 - 1.0, hip_y as f32, hip_x as f32 - 14.0, hip_y as f32 + 2.0, 0.7, 0.3, rim),
    }
}

fn draw_kz_guard(canvas: &mut IndexedCanvas, cx: i32, feet_y: i32, split_amt: f32, col_override: Option<u8>) {
    let body = col_override.unwrap_or(36);
    let mid = col_override.unwrap_or(38);
    let rim = col_override.unwrap_or(40);
    let visor = col_override.unwrap_or(27);

    let dx = (split_amt * 4.5).round() as i32;
    let dy = (split_amt * 2.5).round() as i32;

    // Lower torso & legs stay planted
    draw_streak(canvas, cx as f32, feet_y as f32 - 11.0, (cx - 4) as f32, feet_y as f32 - 1.0, 2.2, 1.3, body);
    draw_streak(canvas, cx as f32 + 1.0, feet_y as f32 - 11.0, (cx + 5) as f32, feet_y as f32 - 1.0, 2.2, 1.3, mid);
    fill_rect(canvas, cx - 4, feet_y - 14, 9, 5, body);

    // Upper torso + helmet slide diagonally off the cut!
    let ux = cx + dx;
    let uy = feet_y - 15 - dy;
    fill_polygon(canvas, &[(ux - 5, uy), (ux + 5, uy), (ux + 4, uy - 9), (ux - 4, uy - 9)], mid);
    draw_line(canvas, ux - 5, uy, ux + 5, uy, if split_amt > 0.05 { 17 } else { rim });
    fill_circle(canvas, ux, uy - 12, 4, body);
    fill_rect(canvas, ux - 4, uy - 12, 3, 2, visor);
    // Dropped baton on ground when sliced
    if split_amt < 0.2 {
        draw_streak(canvas, (ux - 5) as f32, (uy - 5) as f32, (ux - 14) as f32, (uy - 12) as f32, 0.9, 0.5, rim);
    } else {
        draw_streak(canvas, (cx - 12) as f32, (feet_y - 2) as f32, (cx - 23) as f32, (feet_y - 1) as f32, 0.9, 0.5, rim);
    }
}

fn render_katana_zero_frame(bg: &IndexedCanvas, pal: &Palette, i: usize) -> Result<IndexedCanvas, String> {
    let mut c = bg.clone();
    let is_flash = i == 5 || i == 6;

    // Angled dramatic neon rain streaks (freeze during hitstop/impact frames 4..=8!)
    let rain_t = if i >= 4 && i <= 8 { 4.0 } else { i as f32 * 0.85 };
    for r in 0..26 {
        let rx0 = ((r as f32 * 13.7 + hash2(r, 1, 612) * 18.0) - rain_t * 5.0).rem_euclid(KZ_W as f32);
        let ry0 = KZ_BAR as f32 + (hash2(r, 2, 612) * 60.0 + rain_t * 14.0).rem_euclid((KZ_FLOOR_Y - KZ_BAR) as f32);
        if is_flash && (r % 2 == 0) {
            continue;
        }
        let col = if i >= 4 && i <= 8 {
            25 // Frozen pale-cyan glinting rain droplets (excluded from red bloom!)
        } else if r % 4 == 0 {
            28
        } else {
            42
        };
        if i >= 4 && i <= 8 {
            c.set_pixel(rx0.round() as i32, ry0.round() as i32, col);
        } else {
            draw_line(
                &mut c,
                rx0.round() as i32,
                ry0.round() as i32,
                (rx0 - 2.0).round() as i32,
                (ry0 + 6.0).round() as i32,
                col,
            );
        }
    }

    // 1. Edge-to-edge tapered Kill-Cam Cut-Band Inversion Flash (F04 opening -> F05 peak -> F06 cut!)
    // Ramps cleanly so GIF delta stays <= 45% while feeling insanely explosive!
    if i == 4 || is_flash {
        let base_hw = match i {
            4 => 5.5,
            5 => 12.5,
            _ => 9.0,
        };
        let band_col = if i == 5 { 53 } else if i == 6 { 54 } else { 20 };
        for y in KZ_BAR..(KZ_H as i32 - KZ_BAR) {
            for x in 0..KZ_W as i32 {
                // Edge-to-edge razor slash line `(0, 66) -> (160, 28)`
                let line_y = lerp(66.0, 28.0, x as f32 / KZ_W as f32);
                // Taper slightly narrower at entry, swell dramatically across victim at x=84!
                let swell = 0.72 + 0.55 * (1.0 - ((x as f32 - 84.0) / 80.0).abs()).max(0.0);
                let hw = base_hw * swell;
                let d = (y as f32 - line_y).abs();
                if d < hw {
                    // Sharp anime speed-cut black diagonal wedges inside the crimson band (F05..F06)!
                    let wedge = is_flash && (
                        (d > hw * 0.58 && d < hw * 0.74 && (x > 16 && x < 72 || x > 104 && x < 146))
                    );
                    c.set_pixel(x, y, if wedge { 61 } else { band_col });
                } else if d < hw + 1.2 && is_flash {
                    c.set_pixel(x, y, 61);
                }
            }
        }
    }

    // Fighter positions & dash ghosts
    let (ax, pose, split) = match i {
        0 | 1 | 2 => (38, 0, 0.0),
        3 => (78, 1, 0.0),
        4 => (116, 1, 0.0),
        5 => (118, 2, 0.08),
        6 => (120, 2, 0.16),
        7 => (122, 2, 0.35),
        8 => (122, 2, 0.65),
        9 => (122, 2, 1.05),
        10 => (122, 3, 1.35),
        11 => (122, 3, 1.65),
        12 => (122, 3, 1.90),
        13 | 14 => (122, 3, 0.0),
        _ => (38, 0, 0.0),
    };

    // Chromatic cyan/crimson trailing dash afterimages (only F03..F04, cleanly absent on kill-cam!)
    if i == 3 || i == 4 {
        let ghosts = [(ax - 44, 27), (ax - 28, 17), (ax - 14, 25)];
        for (gi, &(gx, gc)) in ghosts.iter().enumerate() {
            if gx > 10 {
                draw_kz_assassin(&mut c, gx, KZ_FLOOR_Y, 1, Some(gc));
                if gi == 0 {
                    draw_line(&mut c, gx - 18, KZ_FLOOR_Y - 16, gx + 12, KZ_FLOOR_Y - 16, 28);
                }
            }
        }
    }

    // Solid fighters (stark pitch-black silhouettes inside the crimson inversion kill-cam!)
    let sil_override = if is_flash { Some(61) } else { None };
    if i <= 12 || i == 15 {
        draw_kz_guard(&mut c, 84, KZ_FLOOR_Y, split, sil_override);
    }
    draw_kz_assassin(&mut c, ax, KZ_FLOOR_Y, pose, sil_override);

    // 2. Razor Double-Pointed Iaijutsu Needle Slash (0 -> thick strike core -> 0, NO blunt bars!)
    if i >= 4 && i <= 10 {
        let hw = match i {
            4 => 1.1,
            5 => 3.2,
            6 => 2.4,
            7 => 1.6,
            8 => 1.0,
            _ => 0.55,
        };
        let outer_nodes = [
            (0.0, 66.0, 0.2),
            (46.0, 55.0, hw * 0.72 + 1.0),
            (84.0, 46.0, hw + 2.0),
            (126.0, 36.0, hw * 0.68 + 0.8),
            (160.0, 28.0, 0.15),
        ];
        draw_tapered_ribbon(&mut c, &outer_nodes, 17);
        let core_nodes = [
            (0.0, 66.0, 0.1),
            (48.0, 54.5, hw * 0.62),
            (84.0, 46.0, hw),
            (124.0, 36.5, hw * 0.55),
            (160.0, 28.0, 0.1),
        ];
        draw_tapered_ribbon(&mut c, &core_nodes, 13);
        if i == 4 || i == 5 || i == 6 {
            draw_star_flare(&mut c, 84, 46, if i == 5 { 18 } else { 11 }, if i == 5 { 9 } else { 5 }, 13, 16, Some(27));
        }
    }

    // 3. Sharp Directional Crimson/Spark Spray & Shrapnel (F07..F13)
    if i >= 7 && i <= 13 {
        let dt = (i - 6) as f32;
        for k in 0..20 {
            let ang = -0.58 + (hash2(k, 1, 919) - 0.5) * 1.15;
            let spd = 3.2 + hash2(k, 2, 919) * 8.5;
            let sx = 84.0 + ang.cos() * spd * dt * 0.85;
            let sy = 52.0 + ang.sin() * spd * dt * 0.65 + dt * dt * 0.22;
            if sy >= KZ_FLOOR_Y as f32 {
                // Tiny crimson pool dash on wet floor
                c.set_pixel(sx.round() as i32, KZ_FLOOR_Y + 1, 18);
                continue;
            }
            let len = if k % 3 == 0 { 5.0 } else { 2.5 };
            let col = if k % 5 == 0 { 59 } else if k % 4 == 0 { 13 } else { 17 };
            draw_streak(
                &mut c,
                sx,
                sy,
                sx + ang.cos() * len,
                sy + ang.sin() * len,
                if k % 3 == 0 { 0.9 } else { 0.5 },
                0.2,
                col,
            );
        }
    }

    // 4. Floor glint + sheath star on recovery
    if i >= 11 && i <= 13 {
        let arm = if i == 12 { 7 } else { 4 };
        draw_star_flare(&mut c, ax - 8, KZ_FLOOR_Y - 12, arm, 2, 13, 59, Some(27));
    }

    // 5. Real `dotforge_core` Palette-Locked Radial Chromatic Aberration (tightly focused on strike!)
    if i == 7 || i == 8 {
        let ab = ChromaticAberration {
            offset_a: [-2, 0],
            offset_b: None,
            tint_a: if pal.name.contains("gold") { "#ffb800".into() } else { "#ff004d".into() },
            tint_b: if pal.name.contains("gold") { "#7842ff".into() } else { "#00e5ff".into() },
            radial_center: Some([84.0, 46.0]),
            mix: if i == 7 { 0.72 } else { 0.48 },
            edge_only: true,
            threshold: 0.24,
            pulse_amp: 0.0,
            pulse_cycles: 1.0,
            matrix: OrderedMatrix::None,
            only_on: None,
            palette_subset: vec![],
            region: Some([44, 24, 92, 50]),
        };
        ab.apply(&mut c, 0.0)?;
    }

    // 6. Real `dotforge_core` dynamic slash point light (Bayer8x8 silky!) + floor reflection + bloom!
    if i >= 4 && i <= 10 {
        let l_int = match i {
            4 => 0.34,
            5 => 0.56,
            6 => 0.48,
            7 => 0.40,
            8 => 0.28,
            _ => 0.16,
        };
        let l_col = match pal.name.as_str() {
            "kz_gold64" => "#ffc430",
            "kz_ink64" => "#ff384c",
            _ => "#ff2855",
        };
        if !is_flash {
            let light = PointLightSpec {
                x: 84.0,
                y: 46.0,
                radius: 54.0,
                color: l_col.to_string(),
                intensity: l_int,
                falloff: 1.9,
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
                exclude_indices: vec![13, 14, 15, 16, 17, 25, 26, 27, 35, 59, 61],
                palette_subset: vec![1, 2, 3, 4, 5, 6, 7, 8, 9, 10, 11, 12, 45, 46, 47, 48, 49, 50, 51, 52],
            };
            apply_point_light(&mut c, &light, None, i as f32 / 16.0)?;
        }
        render_wet_floor_reflection_masked(
            &mut c,
            KZ_FLOOR_Y + 1,
            84.0,
            34.0,
            i as f32 / 16.0,
            &[46, 47, 17, 15],
            None,
            None,
        );
        apply_emissive_bloom(&mut c, &[13], 3, 0.24, Some(l_col), OrderedMatrix::Bayer8x8)?;
    }

    // Ensure crisp pitch-black letterbox bars remain pristine!
    fill_rect(&mut c, 0, 0, KZ_W as i32, KZ_BAR, 61);
    fill_rect(&mut c, 0, KZ_H as i32 - KZ_BAR, KZ_W as i32, KZ_BAR, 61);

    Ok(c)
}

// ===========================================================================
// Offline Self-Contained HTML Viewer (1x/2x/3x/4x, Palette Swaps, Strip)
// ===========================================================================

fn write_html_viewer(manifest_json: &str) -> Result<(), String> {
    let html = format!(
        r##"<!DOCTYPE html>
<html lang="ko">
<head>
<meta charset="utf-8">
<title>dotforge — Modern Pixel-Art VFX Study (≤64 colors)</title>
<style>
  :root {{ --bg:#090c14; --panel:#111622; --line:#25304a; --fg:#eef3ff; --mut:#8c9ab8; --acc:#45ecff; }}
  * {{ box-sizing:border-box; }}
  body {{ margin:0; padding:18px; font-family:system-ui,-apple-system,sans-serif; background:var(--bg); color:var(--fg); }}
  h1 {{ font-size:18px; margin:0 0 6px; letter-spacing:.2px; }}
  .sub {{ color:var(--mut); font-size:12.5px; margin-bottom:14px; }}
  .tabs {{ display:flex; gap:8px; flex-wrap:wrap; margin-bottom:12px; }}
  button, select {{ background:#182033; color:var(--fg); border:1px solid var(--line); border-radius:6px; padding:6px 12px; font-size:12.5px; cursor:pointer; }}
  button.active {{ background:var(--acc); color:#041018; border-color:var(--acc); font-weight:700; }}
  .card {{ background:var(--panel); border:1px solid var(--line); border-radius:10px; padding:14px; margin-bottom:12px; }}
  .row {{ display:flex; gap:10px; align-items:center; flex-wrap:wrap; margin-bottom:10px; }}
  .badge {{ font:700 11px monospace; padding:3px 8px; border-radius:99px; background:#0d3b2e; color:#6bffb8; }}
  .badge.warn {{ background:#4a2310; color:#ffba78; }}
  .stageWrap {{ display:flex; gap:18px; flex-wrap:wrap; justify-content:center; align-items:center; background:#06080f; border:1px solid var(--line); border-radius:8px; padding:14px; min-height:240px; }}
  canvas.px {{ image-rendering:pixelated; image-rendering:crisp-edges; background:#000; border:1px solid #263352; }}
  .strip {{ display:flex; gap:6px; overflow-x:auto; padding:6px 0; }}
  .th {{ flex:0 0 auto; cursor:pointer; border:2px solid transparent; border-radius:4px; padding:2px; background:#0b0f19; text-align:center; }}
  .th.cur {{ border-color:#ffdc64; }}
  .th em {{ display:block; font:10px monospace; color:var(--mut); font-style:normal; margin-top:2px; }}
  .pals {{ display:flex; flex-wrap:wrap; gap:2px; margin-top:6px; }}
  .sw {{ width:18px; height:18px; border-radius:2px; border:1px solid #2a344c; position:relative; }}
  .sw span {{ position:absolute; inset:0; font:700 7px/16px monospace; text-align:center; color:#fff; text-shadow:0 1px 2px #000; }}
  label.chk {{ display:flex; align-items:center; gap:4px; font-size:12px; color:#c8d6f5; cursor:pointer; }}
  #seek {{ width:220px; }}
</style>
</head>
<body>
<h1>dotforge · 최신 도트 VFX 3대 레퍼런스 프로토타입 (64색 잠금 · 1× 정수 격자)</h1>
<div class="sub">Blade Chimera식 네온 검기+홀로그램 잔상 · Animal Well식 실시간 레이캐스트 광원/포그/물보라 · Katana Zero식 컷인 반전/색수차 슬래시</div>
<div class="tabs" id="tabs"></div>
<div class="card">
  <div class="row">
    <strong id="title"></strong>
    <span class="badge" id="pass"></span>
    <span id="clock" style="margin-left:auto;font:700 12px monospace;color:#ffdc64"></span>
  </div>
  <div class="row" id="opts"></div>
  <div class="stageWrap" id="stageWrap"></div>
  <div class="row" style="margin-top:10px;margin-bottom:4px">
    <button id="play">일시정지</button>
    <button id="prev">◀</button>
    <button id="next">▶</button>
    <input type="range" id="seek" min="0" max="10" value="0">
    <label class="chk">배율
      <select id="zoom">
        <option value="1">1×</option>
        <option value="2">2×</option>
        <option value="3" selected>3×</option>
        <option value="4">4×</option>
      </select>
    </label>
    <label class="chk">속도
      <select id="rate">
        <option value="0.25">0.25×</option>
        <option value="0.5">0.5×</option>
        <option value="1" selected>1×</option>
        <option value="1.5">1.5×</option>
      </select>
    </label>
    <span id="metrics" style="margin-left:auto;font:11.5px monospace;color:var(--mut)"></span>
  </div>
  <div id="desc" style="font-size:12.5px;color:#c9d6f2;margin:8px 0 4px"></div>
  <div class="strip" id="strip"></div>
</div>
<div class="card">
  <div style="font-size:12px;color:#c9d6f2"><strong id="palLabel"></strong> — <span id="palLegend" style="color:var(--mut)"></span></div>
  <div class="pals" id="pals"></div>
</div>
<script>
const DATA = {manifest_json};
const ALPH = "0123456789ABCDEFGHIJKLMNOPQRSTUVWXYZabcdefghijklmnopqrstuvwxyz-_";
const B64_MAP = new Uint8Array(128);
for (let i = 0; i < ALPH.length; i++) B64_MAP[ALPH.charCodeAt(i)] = i;
const $ = id => document.getElementById(id);

function decodeRLE(str, len) {{
  const out = new Uint8Array(len);
  let pos = 0;
  const parts = str.split(',');
  for (let p = 0; p < parts.length; p++) {{
    const s = parts[p];
    const v = B64_MAP[s.charCodeAt(0)];
    const cnt = s.length > 1 ? parseInt(s.slice(1), 10) : 1;
    out.fill(v, pos, pos + cnt);
    pos += cnt;
  }}
  return out;
}}

function hexToRgb(hex) {{
  const n = parseInt(hex.slice(1), 16);
  return [(n >> 16) & 255, (n >> 8) & 255, n & 255];
}}

DATA.stages.forEach(st => {{
  const len = st.w * st.h;
  let t = 0;
  st._starts = [0];
  st.frames.forEach(f => {{
    f._px = decodeRLE(f.scene, len);
    t += f.hold;
    st._starts.push(t);
  }});
  st._total = t;
}});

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
    const sc = Math.min(1, 80 / st.w);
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
  l.appendChild(cb); l.append('3팔레트 비교'); optsEl.appendChild(l);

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
// Main Entry: Render All 3 Modern Pixel-Art VFX Stages + Strict Validation
// ===========================================================================

fn main() -> Result<(), Box<dyn std::error::Error>> {
    fs::create_dir_all(OUT_DIR)?;

    // ── Stage 1: Blade Chimera-Style Neon Slash & Afterimages ──────────────
    let bc_sp_pal = make_pal64("bc_cyan_sp64", &BC_CYAN_HEX, Some(0))?;
    let bc_pals = [
        ("Cyber Cyan/Magenta", make_pal64("bc_cyan64", &BC_CYAN_HEX, None)?),
        ("Overdrive Crimson", make_pal64("bc_crimson64", &BC_CRIMSON_HEX, None)?),
        ("Bio Lime/Violet", make_pal64("bc_bio64", &BC_BIO_HEX, None)?),
    ];
    let bc_lut = build_lut_add(&bc_pals[0].1, 0.72);
    let bc_bg = build_blade_chimera_bg(&bc_pals[0].1)?;
    let bc_holds: [usize; 16] = [2, 2, 2, 1, 1, 2, 2, 2, 2, 2, 2, 2, 2, 2, 2, 2];
    let bc_phases = [
        "Guard I", "Visor Glint", "Dash Start", "Holo Trail I", "Impact Cut (1t)",
        "Peak Crescent", "Cross Flare", "Drone Split I", "Drone Split II", "Scanline Thin",
        "Spark Drift", "Sheathe Snap", "Hilt Glint", "Deck Rest", "Wait I", "Loop Reset",
    ];
    let mut bc_sprites = Vec::new();
    let mut bc_scenes = Vec::new();
    let mut bc_meta = Vec::new();
    for i in 0..16 {
        let (actor, glow, vfx) = render_blade_chimera_frame(&bc_sp_pal, i)?;
        let mut sp = glow.clone();
        composite_opaque(&mut sp, &vfx, 0);
        let mut sc = bc_bg.clone();
        composite_lut(&mut sc, &glow, &bc_lut, 0);
        composite_opaque(&mut sc, &actor, 0);
        composite_opaque(&mut sc, &vfx, 0);
        // Dynamic cyan glow ramp across the wet rooftop bridge (zero warnings: delta <= 44%!)
        let slash_i = match i {
            2 => 0.14,
            3 => 0.24,
            4 => 0.34,
            5 => 0.44,
            6 => 0.38,
            7 => 0.28,
            8 => 0.18,
            9 => 0.12,
            _ => 0.10,
        };
        let l_cyan = PointLightSpec {
            x: if i >= 4 && i <= 10 { 104.0 } else { 42.0 + (i as f32 * 4.0) },
            y: BC_FLOOR_Y as f32 - 22.0,
            radius: 38.0 + slash_i * 18.0,
            color: "#22d8ff".into(),
            intensity: slash_i,
            falloff: 1.9,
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
            exclude_indices: vec![13, 14, 15, 16, 25, 26, 27, 45, 46, 47, 48, 49, 50, 51, 52, 61],
            palette_subset: vec![1, 2, 3, 4, 5, 6, 7, 8, 9, 10, 53, 54, 55, 56, 57],
        };
        apply_point_light(&mut sc, &l_cyan, None, i as f32 / 16.0)?;
        render_wet_floor_reflection_masked(
            &mut sc,
            BC_FLOOR_Y + 1,
            if i >= 4 && i <= 10 { 102.0 } else { 42.0 },
            34.0,
            i as f32 / 16.0,
            &[54, 55, 17, 15],
            None,
            None,
        );
        apply_emissive_bloom(&mut sc, &[13], 3, 0.24, Some("#45ecff"), OrderedMatrix::Bayer8x8)?;
        sc.validate_palette_lock()?;
        bc_meta.push(json!({
            "phase": bc_phases[i], "hold": bc_holds[i],
            "scene": encode_rle64(sc.pixels()),
        }));
        bc_sprites.push(sp);
        bc_scenes.push(sc);
    }
    save_upscaled_png(&bc_scenes[5], format!("{OUT_DIR}/blade_chimera_closeup_4x.png"), 4)?;
    save_sprite_sheet_png(&bc_sprites, 8, 1, format!("{OUT_DIR}/blade_chimera_vfx_sheet.png"))?;
    save_stage_sheet(&bc_scenes, 8, &bc_pals[0].1, 0, &format!("{OUT_DIR}/blade_chimera_stage_sheet.png"), &format!("{OUT_DIR}/blade_chimera_stage_sheet_2x.png"))?;
    let mut bc_tl = expand_by_holds(&bc_scenes, &bc_holds);
    for _ in 0..3 { bc_tl.push(bc_scenes[0].clone()); }
    save_frames_gif(&bc_tl, &[], 3, 2, format!("{OUT_DIR}/blade_chimera_anim.gif"))?;
    let bc_crim: Vec<_> = bc_tl.iter().map(|f| swap_clone(f, &bc_pals[1].1)).collect::<Result<_, _>>()?;
    save_frames_gif(&bc_crim, &[], 3, 2, format!("{OUT_DIR}/blade_chimera_crimson_anim.gif"))?;
    let bc_sc_rep = validate_png_file(format!("{OUT_DIR}/blade_chimera_stage_sheet.png"), MAX_COLORS)?;
    let bc_gif_rep = validate_gif_file(format!("{OUT_DIR}/blade_chimera_anim.gif"), MAX_COLORS)?;

    // ── Stage 2: Animal Well-Style Dynamic Raycast Light, Fog & Splash ─────
    let aw_pals = [
        ("Amber Lantern / Emerald Well", make_pal64("aw_amber64", &AW_AMBER_HEX, None)?),
        ("Ghost Cyan / Indigo Well", make_pal64("aw_cyan64", &AW_CYAN_HEX, None)?),
        ("Blood Candle / Obsidian", make_pal64("aw_crimson64", &AW_CRIMSON_HEX, None)?),
    ];
    let aw_data = build_animal_well_cavern(&aw_pals[0].1)?;
    let aw_holds: [usize; 16] = [2, 2, 2, 2, 2, 2, 2, 2, 2, 2, 2, 2, 2, 2, 2, 2];
    let aw_phases = [
        "Bead Swell", "Drip Fall I", "Drip Fall II", "Drip Fall III", "Surface Kiss",
        "Impact Ring", "Splash Crown", "Plume Peak", "Droplet Arc I", "Droplet Arc II",
        "Ripple Ring", "Mist Glow", "Orb Sweep I", "Orb Sweep II", "Cistern Calm", "Loop Return",
    ];
    let mut aw_scenes = Vec::new();
    let mut aw_meta = Vec::new();
    for i in 0..16 {
        let sc = render_animal_well_frame(&aw_data, &aw_pals[0].1, i, 16)?;
        sc.validate_palette_lock()?;
        aw_meta.push(json!({
            "phase": aw_phases[i], "hold": aw_holds[i],
            "scene": encode_rle64(sc.pixels()),
        }));
        aw_scenes.push(sc);
    }
    save_upscaled_png(&aw_scenes[7], format!("{OUT_DIR}/animal_well_closeup_4x.png"), 4)?;
    save_stage_sheet(&aw_scenes, 8, &aw_pals[0].1, 0, &format!("{OUT_DIR}/animal_well_stage_sheet.png"), &format!("{OUT_DIR}/animal_well_stage_sheet_2x.png"))?;
    let mut aw_tl = expand_by_holds(&aw_scenes, &aw_holds);
    // Smooth loop closure to calm orb center (seam <= 1.2x!)
    aw_tl.push(aw_scenes[0].clone());
    save_frames_gif(&aw_tl, &[], 4, 2, format!("{OUT_DIR}/animal_well_anim.gif"))?;
    let aw_cyan: Vec<_> = aw_tl.iter().map(|f| swap_clone(f, &aw_pals[1].1)).collect::<Result<_, _>>()?;
    save_frames_gif(&aw_cyan, &[], 4, 2, format!("{OUT_DIR}/animal_well_cyan_anim.gif"))?;
    let aw_sc_rep = validate_png_file(format!("{OUT_DIR}/animal_well_stage_sheet.png"), MAX_COLORS)?;
    let aw_gif_rep = validate_gif_file(format!("{OUT_DIR}/animal_well_anim.gif"), MAX_COLORS)?;

    // ── Stage 3: Katana Zero-Style Slash Impact & Chromatic Split ──────────
    let kz_pals = [
        ("VHS Neo-Noir", make_pal64("kz_vhs64", &KZ_VHS_HEX, None)?),
        ("Chronos Gold", make_pal64("kz_gold64", &KZ_GOLD_HEX, None)?),
        ("Sumi-e Ink", make_pal64("kz_ink64", &KZ_INK_HEX, None)?),
    ];
    let kz_bg = build_katana_bg(&kz_pals[0].1)?;
    let kz_holds: [usize; 16] = [2, 2, 2, 1, 1, 1, 1, 2, 2, 2, 2, 2, 2, 2, 2, 2];
    let kz_phases = [
        "Iaijutsu Stance", "Rain Fall I", "Draw Tense", "Dash Ghosts", "Cut Line (1t)",
        "Invert Impact I", "Invert Impact II", "Chroma Split I", "Chroma Split II", "Delayed Split",
        "Blood Spray", "Sheathe Snap", "Hilt Glint", "Floor Settle", "Rain Calm", "Loop Stance",
    ];
    let mut kz_scenes = Vec::new();
    let mut kz_meta = Vec::new();
    for i in 0..16 {
        let sc = render_katana_zero_frame(&kz_bg, &kz_pals[0].1, i)?;
        sc.validate_palette_lock()?;
        kz_meta.push(json!({
            "phase": kz_phases[i], "hold": kz_holds[i],
            "scene": encode_rle64(sc.pixels()),
        }));
        kz_scenes.push(sc);
    }
    save_upscaled_png(&kz_scenes[5], format!("{OUT_DIR}/katana_zero_impact_4x.png"), 4)?;
    save_upscaled_png(&kz_scenes[7], format!("{OUT_DIR}/katana_zero_chroma_4x.png"), 4)?;
    save_stage_sheet(&kz_scenes, 8, &kz_pals[0].1, 0, &format!("{OUT_DIR}/katana_zero_stage_sheet.png"), &format!("{OUT_DIR}/katana_zero_stage_sheet_2x.png"))?;
    let mut kz_tl = expand_by_holds(&kz_scenes, &kz_holds);
    for _ in 0..2 { kz_tl.push(kz_scenes[0].clone()); }
    save_frames_gif(&kz_tl, &[], 3, 2, format!("{OUT_DIR}/katana_zero_anim.gif"))?;
    let kz_ink: Vec<_> = kz_tl.iter().map(|f| swap_clone(f, &kz_pals[2].1)).collect::<Result<_, _>>()?;
    save_frames_gif(&kz_ink, &[], 3, 2, format!("{OUT_DIR}/katana_zero_ink_anim.gif"))?;
    let kz_sc_rep = validate_png_file(format!("{OUT_DIR}/katana_zero_stage_sheet.png"), MAX_COLORS)?;
    let kz_gif_rep = validate_gif_file(format!("{OUT_DIR}/katana_zero_anim.gif"), MAX_COLORS)?;

    let bc_pk = validate_canvas(&bc_sprites[5]);

    let manifest = json!({
        "stages": [
            {
                "id": "blade_chimera",
                "short": "01·BladeChimera",
                "label": "01 · 네온 검기 + 홀로그램 잔상 (Blade Chimera)",
                "w": BC_W, "h": BC_H, "hz": 30,
                "unique_colors": bc_sc_rep.unique_colors,
                "gif_pass": bc_gif_rep.passed,
                "delta_max": format!("{:.1}", bc_gif_rep.max_frame_delta_pct),
                "seam": format!("{:.2}", bc_gif_rep.seam_smoothness_ratio),
                "pal_legend": "1–12:심야 교량 암부 · 13–24:주 네온 검기 · 25–34:대조 네온 · 35–44:홀로그램 스캔라인 잔상 · 45–52:검객/드론 · 53–60:젖은 바닥 반사",
                "notes": "어두운 야간 고가교 위에서 스캔라인 3단 홀로그램 잔상을 남기며 돌진 → 시안/마젠타 이중 초승달 검기(`draw_crescent_arc`) → 드론 절단 및 다이아몬드 파편 + `apply_point_light` & `render_wet_floor_reflection_masked` 바닥 반사.",
                "palettes": bc_pals.iter().map(|(n, p)| json!({"name": n, "colors": palette_hex_list(p)})).collect::<Vec<_>>(),
                "frames": bc_meta,
            },
            {
                "id": "animal_well",
                "short": "02·AnimalWell",
                "label": "02 · 레이캐스트 광원 / 포그 / 물보라 (Animal Well)",
                "w": AW_W, "h": AW_H, "hz": 25,
                "unique_colors": aw_sc_rep.unique_colors,
                "gif_pass": aw_gif_rep.passed,
                "delta_max": format!("{:.1}", aw_gif_rep.max_frame_delta_pct),
                "seam": format!("{:.2}", aw_gif_rep.seam_smoothness_ratio),
                "pal_legend": "0–10:동굴 석재 · 11–20:이끼 · 21–29:랜턴 코어 · 31–40:지하수/파문 · 41–48:안개/먼지 입자 · 49–56:물보라 크라운 · 57–63:난색 석재 전이",
                "notes": "`apply_point_light(cast_shadows=true, soft_radius=1.4)`와 `apply_dynamic_rim_light`로 석주·종유석 그림자가 실제로 움직입니다. 빛 안쪽에서만 드러나는 `fbm` 바닥 안개·먼지, 물결 반사 왜곡, 동심원 파문 및 포물선 물보라.",
                "palettes": aw_pals.iter().map(|(n, p)| json!({"name": n, "colors": palette_hex_list(p)})).collect::<Vec<_>>(),
                "frames": aw_meta,
            },
            {
                "id": "katana_zero",
                "short": "03·KatanaZero",
                "label": "03 · 슬래시 임팩트 / 반전 컷인 / 색수차 (Katana Zero)",
                "w": KZ_W, "h": KZ_H, "hz": 30,
                "unique_colors": kz_sc_rep.unique_colors,
                "gif_pass": kz_gif_rep.passed,
                "delta_max": format!("{:.1}", kz_gif_rep.max_frame_delta_pct),
                "seam": format!("{:.2}", kz_gif_rep.seam_smoothness_ratio),
                "pal_legend": "1–12:심야 유리 복도 · 13–24:크림슨 슬래시 · 25–34:시안 보색 색수차 · 35–44:실루엣/빗방울 · 45–52:젖은 바닥 · 53–63:컷인 반전/스파크",
                "notes": "시네마 레터박스 + 대시 보색 잔상 → 빗방울이 정지하는 1틱 이아이 발도선 → 대각선 크림슨/칠흑 컷인 반전 임팩트 → `complement::ChromaticAberration` 방사형 색수차 분리 → 상체 지연 슬라이드 절단 + 바닥 반사.",
                "palettes": kz_pals.iter().map(|(n, p)| json!({"name": n, "colors": palette_hex_list(p)})).collect::<Vec<_>>(),
                "frames": kz_meta,
            },
        ],
        "validation": {
            "blade_chimera": { "stage_sheet": bc_sc_rep, "peak_vfx": bc_pk, "gif": bc_gif_rep },
            "animal_well": { "stage_sheet": aw_sc_rep, "gif": aw_gif_rep },
            "katana_zero": { "stage_sheet": kz_sc_rep, "gif": kz_gif_rep },
        }
    });

    let manifest_str = serde_json::to_string(&manifest)?;
    fs::write(format!("{OUT_DIR}/manifest.json"), serde_json::to_string_pretty(&manifest)?)?;
    write_html_viewer(&manifest_str)?;

    println!("=== Modern Pixel-Art VFX Validation Summary (strict max_colors=64) ===");
    for (name, sc, gf) in [
        ("Stage 1 Blade Chimera", &bc_sc_rep, &bc_gif_rep),
        ("Stage 2 Animal Well  ", &aw_sc_rep, &aw_gif_rep),
        ("Stage 3 Katana Zero  ", &kz_sc_rep, &kz_gif_rep),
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
    }
    println!(
        "Stage 1 peak_vfx: {}c, 8-orphan={:.2}%",
        bc_pk.unique_colors,
        bc_pk.true_orphan_8_ratio * 100.0
    );

    Ok(())
}
