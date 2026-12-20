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

const OUT_DIR: &str = "output/plum_iaijutsu";
const MAX_COLORS: usize = 64;
const W: u32 = 192;
const H: u32 = 120;
const BAR: i32 = 8;
const FLOOR_Y: i32 = 92;
const TARGET_X: i32 = 124;
const CUT_Y0: f32 = 82.0; // at x = 0
const CUT_Y1: f32 = 30.0; // at x = 192
const B64_ALPH: &[u8; 64] = b"0123456789ABCDEFGHIJKLMNOPQRSTUVWXYZabcdefghijklmnopqrstuvwxyz-_";

#[inline]
fn cut_y_at(x: f32) -> f32 {
    lerp(CUT_Y0, CUT_Y1, x / W as f32)
}

// ===========================================================================
// Deterministic Noise, Math, Tapered Ribbons, Plum Blossoms & SNK Dust Puffs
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

/// SNK selective 4-connected dark outline ONLY next to dust/cloud indices (never emissive!).
fn apply_sel_out_dust(canvas: &mut IndexedCanvas, outline_idx: u8) {
    let w = canvas.width() as i32;
    let h = canvas.height() as i32;
    let src = canvas.pixels().to_vec();
    let at = |x: i32, y: i32| -> u8 {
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
            let hits_dust = [at(x - 1, y), at(x + 1, y), at(x, y - 1), at(x, y + 1)]
                .iter()
                .any(|&v| (48..=52).contains(&v));
            if hits_dust {
                canvas.set_pixel(x, y, outline_idx);
            }
        }
    }
}

fn draw_tapered_ribbon(canvas: &mut IndexedCanvas, nodes: &[(f32, f32, f32)], color: u8) {
    if nodes.len() < 2 {
        return;
    }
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
                (lp[i].0.round() as i32, lp[i].1.round() as i32),
                (lp[i + 1].0.round() as i32, lp[i + 1].1.round() as i32),
                (rp[i + 1].0.round() as i32, rp[i + 1].1.round() as i32),
                (rp[i].0.round() as i32, rp[i].1.round() as i32),
            ];
            fill_polygon(canvas, &quad, color);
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
    scanline_cut: Option<i32>,
    color: u8,
) {
    let steps = (((rx.max(ry)) * (a1 - a0).abs()).ceil() as usize).clamp(16, 90);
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
    if let Some(stride) = scanline_cut {
        let mut tmp =
            IndexedCanvas::new(canvas.width(), canvas.height(), canvas.palette().clone(), 0)
                .expect("tmp arc");
        draw_tapered_ribbon(&mut tmp, &nodes, color);
        for y in 0..canvas.height() as i32 {
            if y % stride == 0 {
                continue;
            }
            for x in 0..canvas.width() as i32 {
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
    fill_polygon(
        canvas,
        &[
            ((x0 + px * w0).round() as i32, (y0 + py * w0).round() as i32),
            ((x1 + px * w1).round() as i32, (y1 + py * w1).round() as i32),
            ((x1 - px * w1).round() as i32, (y1 - py * w1).round() as i32),
            ((x0 - px * w0).round() as i32, (y0 - py * w0).round() as i32),
        ],
        color,
    );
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

/// SNK jewel-like 4-point & octagonal star flare.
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

/// Sculpted 5-petal Plum Blossom (`매화`) — crisp pixel clusters, NEVER blobby dots!
/// `radius`: 2..=6 px (total blossom diameter ~5..13 px).
fn draw_plum_blossom(
    canvas: &mut IndexedCanvas,
    cx: f32,
    cy: f32,
    radius: f32,
    rot: f32,
    outer_col: u8,
    inner_col: u8,
    core_col: u8,
    tip_hi: u8,
) {
    if radius < 1.8 {
        // Tiny drifting single/double pixel petal
        let ix = cx.round() as i32;
        let iy = cy.round() as i32;
        canvas.set_pixel(ix, iy, inner_col);
        if radius > 1.1 {
            canvas.set_pixel(ix + 1, iy, outer_col);
        }
        return;
    }

    // 5 crisp rounded petals evenly spaced around center
    for k in 0..5 {
        let a = rot + (k as f32) * (TAU / 5.0);
        let pr = radius * 0.58;
        let px = cx + a.cos() * pr;
        let py = cy + a.sin() * pr;
        let p_rad = (radius * 0.44).max(1.0);
        fill_circle(canvas, px.round() as i32, py.round() as i32, p_rad.round() as i32, outer_col);
        // Inner luminous gradient petal heart
        let hx = cx + a.cos() * (pr * 0.85);
        let hy = cy + a.sin() * (pr * 0.85);
        if radius >= 3.2 {
            fill_circle(canvas, hx.round() as i32, hy.round() as i32, (p_rad * 0.62).round().max(1.0) as i32, inner_col);
            // Crisp top-edge tip highlight
            let tx = cx + a.cos() * (radius * 0.88);
            let ty = cy + a.sin() * (radius * 0.88);
            canvas.set_pixel(tx.round() as i32, ty.round() as i32, tip_hi);
        } else {
            canvas.set_pixel(hx.round() as i32, hy.round() as i32, tip_hi);
        }
    }

    // Golden-crimson stamen heart!
    let ix = cx.round() as i32;
    let iy = cy.round() as i32;
    canvas.set_pixel(ix, iy, core_col);
    if radius >= 4.2 {
        for k in 0..5 {
            let a = rot + 0.31 + (k as f32) * (TAU / 5.0);
            let sx = (cx + a.cos() * (radius * 0.32)).round() as i32;
            let sy = (cy + a.sin() * (radius * 0.32)).round() as i32;
            canvas.set_pixel(sx, sy, core_col);
        }
        canvas.set_pixel(ix, iy, 23); // rich crimson center pistil dot
    }
}

/// Tumbling elliptical detached plum petal (sharp calligraphic crescent/teardrop, 2..5 px).
fn draw_petal_leaf(
    canvas: &mut IndexedCanvas,
    cx: f32,
    cy: f32,
    ang: f32,
    len: f32,
    col_main: u8,
    col_hi: u8,
) {
    let ca = ang.cos();
    let sa = ang.sin();
    let px = -sa;
    let py = ca;
    let hw = (len * 0.42).max(0.55);
    fill_polygon(
        canvas,
        &[
            ((cx + ca * len).round() as i32, (cy + sa * len).round() as i32),
            ((cx + px * hw).round() as i32, (cy + py * hw).round() as i32),
            ((cx - ca * len * 0.65).round() as i32, (cy - sa * len * 0.65).round() as i32),
            ((cx - px * hw * 0.6).round() as i32, (cy - py * hw * 0.6).round() as i32),
        ],
        col_main,
    );
    canvas.set_pixel((cx + ca * len * 0.6).round() as i32, (cy + sa * len * 0.6).round() as i32, col_hi);
}

/// SNK Metal Slug / Last Blade wind-sheared flat-bottomed billowing cloud cluster (NOT billiard balls!).
fn paint_dust_cluster(
    canvas: &mut IndexedCanvas,
    base_x: f32,
    base_y: f32,
    width: f32,
    height: f32,
    drift_dir: f32, // -1.0 sweeps left, +1.0 sweeps right
    fade: f32,      // 0.0 fresh, 1.0 fading
) {
    if width < 2.5 || height < 1.5 || fade >= 1.0 {
        return;
    }
    // 5 overlapping asymmetrical flattened lobes hugging base_y!
    let lobes: [(f32, f32, f32, f32); 5] = [
        (0.0, -height * 0.38, width * 0.36, height * 0.48),
        (drift_dir * width * 0.24, -height * 0.28, width * 0.30, height * 0.36),
        (drift_dir * width * 0.48, -height * 0.16, width * 0.24, height * 0.22),
        (-drift_dir * width * 0.18, -height * 0.22, width * 0.26, height * 0.28),
        (drift_dir * width * 0.10, -height * 0.56, width * 0.22, height * 0.30),
    ];
    let min_x = (base_x - width).floor() as i32;
    let max_x = (base_x + width).ceil() as i32;
    let min_y = (base_y - height - 2.0).floor() as i32;
    let max_y = base_y.round() as i32;
    for y in min_y..=max_y {
        for x in min_x..=max_x {
            let fx = x as f32;
            let fy = y as f32;
            let mut inside = false;
            for &(ox, oy, rx, ry) in &lobes {
                let dx = (fx - (base_x + ox)) / rx.max(1.0);
                let dy = (fy - (base_y + oy)) / ry.max(1.0);
                if dx * dx + dy * dy <= 1.0 {
                    inside = true;
                    break;
                }
            }
            if !inside {
                continue;
            }
            // Erosion break-up with fade so clouds shred asymmetrically instead of shrinking as spheres
            let n = fbm2(fx * 0.22, fy * 0.26, 613);
            if fade > 0.25 && n < fade * 0.62 {
                continue;
            }
            // Global directional plume shading (upper-left moonlight -> lower-right cool slate!)
            let rel_y = ((fy - (base_y - height)) / height.max(1.0)).clamp(0.0, 1.0);
            let rel_x = ((fx - (base_x - width * 0.4)) / width.max(1.0)).clamp(0.0, 1.0);
            let lum = (1.0 - rel_y) * 0.72 + (1.0 - rel_x) * 0.28 - fade * 0.35;
            let col = if lum > 0.62 {
                52
            } else if lum > 0.38 {
                51
            } else if lum > 0.16 {
                50
            } else {
                49
            };
            canvas.set_pixel(x, y, col);
        }
    }
}

// ===========================================================================
// 3 Distinct Martial-Arts 64-Color Palettes (Same Index Instant Swap!)
// ===========================================================================

// 0:void/trans, 1..10:moonlit indigo sky & stone, 11..16:plum bark & monolith,
// 17..26:hero plum blossom & crimson slash, 27..34:complementary jade-cyan echo,
// 35..40:stamen gold & hilt spark, 41..46:swordmaster white/indigo robe,
// 47..52:SNK dust puffs (47=Sel-Out), 53..59:rose-lit stone transitions, 60..63:kill-cam
const PLUM_CRIMSON_HEX: [&str; 64] = [
    "#05050d", "#070914", "#0b1021", "#121a33", "#1b2647", "#26335c", "#354570", "#4d5f8a",
    "#7385ad", "#b2c2e0", "#e8f0ff", // 0..10 sky, moon & courtyard base
    "#110f17", "#1c1824", "#292333", "#3c3445", "#54495e", "#73657d", // 11..16 bark & monolith
    "#ffffff", "#fff0f5", "#ffc4d8", "#ff80ab", "#ff3b74", "#e81a54", "#b80e3e", "#820a2e",
    "#50071e", "#2b0412", // 17..26 white -> sakura -> crimson -> wine
    "#e6fffd", "#94f5ed", "#42d9d4", "#1ba6b3", "#16758f", "#174d6b", "#16304f", "#2b3b73",
    // 27..34 complementary jade-cyan echo & chromatic split
    "#fffbe0", "#ffe680", "#ffbd38", "#e0871d", "#9e5311", "#5e2d0a", // 35..40 stamen gold
    "#0c0e17", "#1c2236", "#39445e", "#8c9cb8", "#d8e2f0", "#f2d3c4", // 41..46 swordmaster robe
    "#110c17", "#272233", "#3f384d", "#625873", "#8e82a3", "#c9bfd6", // 47..52 SNK dust puffs
    "#1d1221", "#2e1628", "#471e36", "#662844", "#8a3352", "#b34465", "#331a2c",
    // 53..59 rose-lit stone & reflection transitions
    "#030206", "#d90d3c", "#a3082d", "#1c040b", // 60..63 letterbox/silhouette & kill-cam
];

const PLUM_FROST_HEX: [&str; 64] = [
    "#04060d", "#050914", "#091124", "#0f1c38", "#172a4f", "#213a69", "#2f4e82", "#45689c",
    "#688bb8", "#a8c7e6", "#ebf6ff", // 0..10
    "#0d111a", "#161d2b", "#212c3d", "#314057", "#465975", "#627896", // 11..16
    "#ffffff", "#f0fcff", "#b8f2ff", "#66dcff", "#24beff", "#1291eb", "#0e64bd", "#0c428a",
    "#0a2857", "#071733", // 17..26 ice-cyan & sapphire frost blossoms
    "#fff0f8", "#ffc2e6", "#ff78c4", "#e03898", "#ad1d72", "#781252", "#4d0e3b", "#3a1e59",
    // 27..34 coral-magenta complement
    "#fffbe8", "#ffe89e", "#ffd15c", "#e09d28", "#9c6216", "#5c340b", // 35..40
    "#0a0f1a", "#182438", "#324663", "#829ec2", "#d8eaf7", "#f2d8cc", // 41..46
    "#0c101a", "#222938", "#384359", "#596882", "#8395b0", "#c2d0e0", // 47..52
    "#111c2b", "#182a42", "#223b5c", "#2e4f78", "#3d6896", "#5285b5", "#1c2c45",
    // 53..59
    "#020408", "#0c82e6", "#0857a8", "#051426", // 60..63
];

const PLUM_GOLD_HEX: [&str; 64] = [
    "#080605", "#0c0a08", "#14110f", "#1f1a16", "#2e261f", "#40352b", "#57493a", "#75634e",
    "#9c8568", "#cfb997", "#fff5db", // 0..10 sumi-e parchment night
    "#120e0b", "#1f1914", "#2e251e", "#42362c", "#5c4c3e", "#7a6654", // 11..16
    "#ffffff", "#fff9e0", "#ffe596", "#ffc845", "#ff9d1c", "#eb720c", "#bd4d08", "#852d06",
    "#521905", "#2e0d03", // 17..26 blazing golden-vermilion plum
    "#f2ecff", "#d4bfff", "#a680ff", "#7845e8", "#5426b8", "#381880", "#220f52", "#3a1e4d",
    // 27..34 violet complement
    "#ffffff", "#fff2b3", "#ffd95c", "#f0a224", "#b06512", "#693409", // 35..40
    "#0f0c0a", "#241d18", "#453a30", "#998773", "#e6d8c5", "#f2d3be", // 41..46
    "#120d0a", "#29221d", "#423830", "#66584b", "#94816f", "#cfc0ae", // 47..52
    "#241910", "#382414", "#543318", "#75451d", "#995922", "#bf732c", "#332216",
    // 53..59
    "#040302", "#d97a0d", "#9e5107", "#1f0e02", // 60..63
];

// ===========================================================================
// Background, Occluder Mask, Swordmaster & Monolith Target
// ===========================================================================

struct SceneAssets {
    bg: IndexedCanvas,
    occluders: Vec<bool>,
    branch_buds: Vec<(i32, i32)>,
}

fn build_courtyard(pal: &Palette) -> Result<SceneAssets, String> {
    let mut bg = IndexedCanvas::new(W, H, pal.clone(), 1)?;
    let mut occluders = vec![false; (W * H) as usize];

    // 1. Serene deep indigo Bayer8x8 night sky
    for y in BAR..FLOOR_Y {
        let t = (y - BAR) as f32 / (FLOOR_Y - BAR) as f32;
        for x in 0..W as i32 {
            let v = t * 2.8 + (bayer8(x, y) - 0.5) * 0.45;
            let idx = (1.0 + v).round().clamp(1.0, 4.0) as u8;
            bg.set_pixel(x, y, idx);
        }
    }

    // 2. Large crisp serene Moon upper-left (classic Last Blade negative-space framing!)
    let mx = 56;
    let my = 32;
    let mr = 14.0f32;
    for y in (my - 20)..=(my + 20) {
        for x in (mx - 20)..=(mx + 20) {
            if y < BAR || y >= FLOOR_Y {
                continue;
            }
            let d = (((x - mx) as f32).powi(2) + ((y - my) as f32).powi(2)).sqrt();
            if d <= mr - 1.2 {
                // Subtle organic moon surface maria
                let n = fbm2(x as f32 * 0.14, y as f32 * 0.14, 108);
                bg.set_pixel(x, y, if n > 0.58 { 9 } else { 10 });
            } else if d <= mr {
                bg.set_pixel(x, y, 9);
            } else if d <= mr + 3.2 && bayer8(x, y) < (1.0 - (d - mr) / 3.2) * 0.55 {
                bg.set_pixel(x, y, 5);
            }
        }
    }

    // 3. Distant layered misty mountain ridges (ultra low contrast)
    for x in 0..W as i32 {
        let r1 = (70.0 - (x as f32 * 0.04).sin() * 9.0 - fbm2(x as f32 * 0.035, 1.0, 202) * 14.0)
            .round() as i32;
        for y in r1.max(BAR)..FLOOR_Y {
            bg.set_pixel(x, y, if y == r1 { 3 } else { 2 });
        }
        let r2 = (80.0 - (x as f32 * 0.06 + 1.8).cos() * 6.0 - fbm2(x as f32 * 0.05, 3.0, 303) * 8.0)
            .round() as i32;
        for y in r2.max(BAR)..FLOOR_Y {
            bg.set_pixel(x, y, 1);
        }
    }

    // 4. Low distant courtyard parapet wall (subtle depth)
    fill_rect(&mut bg, 0, FLOOR_Y - 11, W as i32, 11, 2);
    draw_line(&mut bg, 0, FLOOR_Y - 11, W as i32 - 1, FLOOR_Y - 11, 4);

    // 5. Left framing stone courtyard post (shadow-caster + rim light catch!)
    let mut mark_occ = |canvas: &mut IndexedCanvas, x: i32, y: i32, idx: u8| {
        if x >= 0 && y >= 0 && x < W as i32 && y < H as i32 {
            canvas.set_pixel(x, y, idx);
            occluders[(y as usize) * (W as usize) + (x as usize)] = true;
        }
    };
    for y in 52..FLOOR_Y {
        let hw = if y < 56 || y > 86 { 6 } else { 5 };
        for x in (14 - hw)..=(14 + hw) {
            mark_occ(&mut bg, x, y, if x == 14 + hw { 14 } else { 12 });
        }
    }

    // 6. Gnarled ancient Plum Tree (`매화나무`) arching across upper-right frame
    let trunk_nodes = [
        (191.0, 62.0, 4.5),
        (184.0, 42.0, 3.8),
        (174.0, 26.0, 3.0),
        (154.0, 19.0, 2.3),
        (128.0, 22.0, 1.5),
        (106.0, 19.0, 0.9),
        (88.0, 22.0, 0.4),
    ];
    draw_tapered_ribbon(&mut bg, &trunk_nodes, 12);
    let sub_branch = [
        (166.0, 23.0, 1.9),
        (152.0, 31.0, 1.2),
        (138.0, 30.0, 0.5),
    ];
    draw_tapered_ribbon(&mut bg, &sub_branch, 12);
    // Secondary crisp upper limb
    let sub_branch2 = [
        (140.0, 21.0, 1.3),
        (122.0, 13.0, 0.7),
        (104.0, 12.0, 0.3),
    ];
    draw_tapered_ribbon(&mut bg, &sub_branch2, 11);

    // Delicate flowering plum blossom clusters along branch tips (soft sakura clusters, NOT LED dashes!)
    let branch_buds = vec![
        (182, 34), (170, 21), (156, 16), (144, 24), (132, 18), (118, 22),
        (102, 18), (91, 21), (148, 32), (139, 29), (124, 13), (108, 12),
    ];
    for &(bx, by) in &branch_buds {
        bg.set_pixel(bx, by, 20);
        bg.set_pixel(bx + 1, by, 19);
        bg.set_pixel(bx, by - 1, 19);
        bg.set_pixel(bx - 1, by, 21);
        if (bx + by) % 2 == 0 {
            bg.set_pixel(bx + 1, by + 1, 21);
        }
    }

    // 7. Rain-wet dark stone courtyard flagstones & shallow mirror pool (y >= FLOOR_Y)
    for y in FLOOR_Y..(H as i32 - BAR) {
        let t = (y - FLOOR_Y) as f32 / (H as i32 - BAR - FLOOR_Y) as f32;
        for x in 0..W as i32 {
            let seam = y == FLOOR_Y || ((x + (y - FLOOR_Y) * 2) % 38 == 0);
            let idx = if y == FLOOR_Y {
                6
            } else if seam {
                1
            } else {
                let d = t * 1.6 + (bayer8(x, y) - 0.5) * 0.4;
                if d < 0.75 { 2 } else { 3 }
            };
            bg.set_pixel(x, y, idx);
        }
    }

    // Mark base occluder for the right-side target stone lantern pedestal (only base — upper splits!)
    for y in 74..FLOOR_Y {
        for x in (TARGET_X - 7)..=(TARGET_X + 7) {
            occluders[(y as usize) * (W as usize) + (x as usize)] = true;
        }
    }

    Ok(SceneAssets { bg, occluders, branch_buds })
}

/// Tall carved stone courtyard lantern / training monolith (`tameshigiri` / 석등) that splits cleanly diagonally!
fn draw_monolith(canvas: &mut IndexedCanvas, cx: i32, base_y: i32, split_amt: f32, col_override: Option<u8>) {
    let dark = col_override.unwrap_or(12);
    let mid = col_override.unwrap_or(14);
    let hi = col_override.unwrap_or(16);
    let seam_col = col_override.unwrap_or(17);

    let y_cut = cut_y_at(cx as f32).round() as i32; // ~48 at cx=124

    // Lower half stays solidly planted on stone tiles
    fill_rect(canvas, cx - 8, base_y - 6, 17, 6, dark); // pedestal foot
    draw_line(canvas, cx - 8, base_y - 6, cx + 8, base_y - 6, hi);
    fill_polygon(
        canvas,
        &[
            (cx - 6, base_y - 6),
            (cx + 6, base_y - 6),
            (cx + 6, y_cut - 2),
            (cx - 6, y_cut + 2),
        ],
        mid,
    );
    draw_line(canvas, cx + 6, base_y - 6, cx + 6, y_cut - 2, dark);
    draw_line(canvas, cx - 6, base_y - 6, cx - 6, y_cut + 2, hi);
    // Glowing cut surface on top of lower half!
    if split_amt > 0.04 && col_override.is_none() {
        draw_line(canvas, cx - 6, y_cut + 2, cx + 6, y_cut - 2, 21);
        draw_line(canvas, cx - 5, y_cut + 1, cx + 5, y_cut - 3, seam_col);
    }

    // Upper half slides cleanly down-right along the diagonal slash plane (delayed split!)
    let dx = (split_amt * 7.5).round() as i32;
    let dy = (split_amt * 3.8).round() as i32;
    let ux = cx + dx;
    let uy = -dy;
    fill_polygon(
        canvas,
        &[
            (ux - 6, y_cut + uy + 1),
            (ux + 6, y_cut + uy - 3),
            (ux + 6, 36 + uy),
            (ux - 6, 36 + uy),
        ],
        mid,
    );
    // Lantern roof pagoda cap
    fill_polygon(
        canvas,
        &[
            (ux - 11, 37 + uy),
            (ux + 11, 37 + uy),
            (ux + 6, 31 + uy),
            (ux - 6, 31 + uy),
        ],
        dark,
    );
    draw_line(canvas, ux - 6, 31 + uy, ux + 6, 31 + uy, hi);
    // Lantern window recess (small muted warm core before cut)
    if col_override.is_none() {
        fill_rect(canvas, ux - 2, 39 + uy, 5, 4, if split_amt > 0.3 { 12 } else { 37 });
    }
    if split_amt > 0.04 && col_override.is_none() {
        draw_line(canvas, ux - 6, y_cut + uy + 1, ux + 6, y_cut + uy - 3, 17);
    }
}

/// Crisp Mount Hua swordmaster silhouette (pose 0=iaijutsu crouch, 1=blink dash, 2=low follow-through, 3=sheathe stand).
fn draw_swordmaster(
    canvas: &mut IndexedCanvas,
    cx: i32,
    feet_y: i32,
    pose: usize,
    mono_ramp: Option<(u8, u8, u8)>,
    scanline_stride: Option<i32>,
) {
    let mut tmp = IndexedCanvas::new(W, H, canvas.palette().clone(), 0).expect("master tmp");
    let (c_dark, c_mid, c_robe, c_white, c_sash, c_skin) = match mono_ramp {
        None => (41, 42, 43, 44, 22, 45),
        Some((hi, mid, lo)) => (lo, mid, hi, hi, hi, mid),
    };

    let lean = match pose {
        0 => -2,
        1 => 10,
        2 => 8,
        _ => 1,
    };
    let crouch = match pose {
        0 => 5,
        1 => 8,
        2 => 7,
        _ => 0,
    };
    let hx = cx + lean;
    let hy = feet_y - 29 + crouch;
    let wx = cx;
    let wy = feet_y - 13 + crouch / 2;

    // Flowing plum/crimson Mount Hua headband ribbon trailing cleanly BELOW head crest!
    let ribbon_pts = match pose {
        0 => vec![
            (hx as f32 - 3.0, hy as f32, 1.2),
            (cx as f32 - 12.0, hy as f32 + 3.0, 1.6),
            (cx as f32 - 21.0, hy as f32 + 7.0, 0.5),
        ],
        1 | 2 => vec![
            (hx as f32 - 3.0, hy as f32, 1.5),
            (cx as f32 - 14.0, hy as f32 - 1.0, 1.9),
            (cx as f32 - 31.0, hy as f32 + 2.0, 1.1),
            (cx as f32 - 42.0, hy as f32 + 1.0, 0.35),
        ],
        _ => vec![
            (hx as f32 - 3.0, hy as f32, 1.3),
            (cx as f32 - 10.0, hy as f32 + 4.0, 1.5),
            (cx as f32 - 17.0, hy as f32 + 9.0, 0.45),
        ],
    };
    draw_tapered_ribbon(&mut tmp, &ribbon_pts, c_sash);

    // Wide martial hakama trousers (planted firmly on feet_y!)
    let (bx, fx) = match pose {
        0 => (cx - 7, cx + 7),
        1 | 2 => (cx - 12, cx + 13),
        _ => (cx - 5, cx + 5),
    };
    fill_polygon(
        &mut tmp,
        &[(wx - 6, wy), (wx + 6, wy), (fx + 4, feet_y - 1), (bx - 4, feet_y - 1)],
        c_dark,
    );
    draw_line(&mut tmp, wx + 6, wy, fx + 4, feet_y - 1, c_robe);
    // White cloth martial boots
    fill_rect(&mut tmp, bx - 2, feet_y - 2, 5, 2, c_robe);
    fill_rect(&mut tmp, fx - 1, feet_y - 2, 5, 2, c_white);

    // Sweeping Mount Hua white robe & trailing outer sleeve
    fill_polygon(
        &mut tmp,
        &[(hx - 5, hy + 4), (hx + 5, hy + 4), (wx + 6, wy), (wx - 6, wy)],
        c_white,
    );
    // Crisp dark lapel & crimson sash
    draw_line(&mut tmp, hx + 1, hy + 4, wx - 1, wy - 1, c_mid);
    fill_rect(&mut tmp, wx - 6, wy - 1, 12, 2, c_sash);
    draw_line(&mut tmp, hx - 5, hy + 4, wx - 6, wy, c_robe);

    // Distinct crisp head, face profile & sweeping ponytail (never obscured!)
    fill_circle(&mut tmp, hx, hy, 4, c_dark);
    fill_rect(&mut tmp, hx + 1, hy - 1, 3, 3, c_skin);
    draw_streak(&mut tmp, (hx - 2) as f32, (hy - 3) as f32, (hx - 12) as f32, (hy + 1) as f32, 2.3, 0.5, c_dark);
    draw_line(&mut tmp, hx - 4, hy - 2, hx + 3, hy - 2, c_sash);
    if mono_ramp.is_none() {
        tmp.set_pixel(hx + 3, hy, c_dark); // crisp eye silhouette
    }

    // Katana / Plum Sword
    if mono_ramp.is_none() || mono_ramp == Some((60, 60, 60)) {
        match pose {
            0 => {
                draw_streak(&mut tmp, (wx + 3) as f32, (wy - 2) as f32, (wx - 19) as f32, (wy + 3) as f32, 0.9, 0.4, c_mid);
                fill_rect(&mut tmp, wx + 2, wy - 3, 2, 2, 36);
            }
            1 => draw_streak(&mut tmp, (hx + 3) as f32, (hy + 7) as f32, (hx - 25) as f32, (hy + 13) as f32, 0.95, 0.35, 17),
            2 => draw_streak(&mut tmp, (hx + 4) as f32, (hy + 7) as f32, (hx + 27) as f32, (hy - 2) as f32, 1.0, 0.3, 17),
            _ => draw_streak(&mut tmp, (wx + 1) as f32, (wy - 1) as f32, (wx - 18) as f32, (wy + 3) as f32, 0.85, 0.35, c_robe),
        }
    }

    for y in 0..H as i32 {
        if let Some(stride) = scanline_stride {
            if y % stride == 0 {
                continue;
            }
        }
        for x in 0..W as i32 {
            if let Some(p) = tmp.get_pixel(x, y) {
                if p != 0 {
                    canvas.set_pixel(x, y, p);
                }
            }
        }
    }
}

// ===========================================================================
// Single Frame Renderer: 20 Beats of Fused SNK + Retro64 + Modern Cinema!
// ===========================================================================

fn render_plum_frame(
    assets: &SceneAssets,
    pal: &Palette,
    sp_pal: &Palette,
    lut_add: &[u8],
    i: usize,
) -> Result<(IndexedCanvas, IndexedCanvas), String> {
    let mut c = assets.bg.clone();
    let mut glow = IndexedCanvas::new(W, H, sp_pal.clone(), 0)?;
    let mut vfx = IndexedCanvas::new(W, H, sp_pal.clone(), 0)?;
    let is_flash = i == 7 || i == 8;

    // ── 0. Quiet moonlit ground mist (`Animal Well` fbm fog) ───────────────
    if !is_flash {
        for y in (FLOOR_Y - 14)..FLOOR_Y {
            let band = 1.0 - ((y - (FLOOR_Y - 5)).abs() as f32 / 10.0).clamp(0.0, 1.0);
            for x in 0..W as i32 {
                let n = fbm2(x as f32 * 0.045 + i as f32 * 0.12, y as f32 * 0.16, 404);
                if n * band > 0.44 + (bayer8(x, y) - 0.5) * 0.14 {
                    c.set_pixel(x, y, 4);
                }
            }
        }
    }

    // ── 1. Edge-to-edge tapered Sumi-e Crimson Cut-In Band (`Katana Zero`) ─
    if i == 6 || is_flash {
        let base_hw = match i {
            6 => 6.8,
            7 => 12.2,
            _ => 9.5,
        };
        let band_col = if i == 7 { 61 } else if i == 8 { 62 } else { 24 };
        for y in BAR..(H as i32 - BAR) {
            for x in 0..W as i32 {
                let ly = cut_y_at(x as f32);
                let swell = 0.72 + 0.56 * (1.0 - ((x as f32 - TARGET_X as f32) / 96.0).abs()).max(0.0);
                let hw = base_hw * swell;
                let d = (y as f32 - ly).abs();
                if d < hw {
                    // Sharp black anime diagonal speed wedges slicing across the crimson kill-cam!
                    let wedge = is_flash
                        && (d > hw * 0.58 && d < hw * 0.73 && (x > 18 && x < 92 || x > 140 && x < 178));
                    c.set_pixel(x, y, if wedge { 60 } else { band_col });
                } else if is_flash && d < hw + 1.3 {
                    c.set_pixel(x, y, 60);
                }
            }
        }
    }

    // ── 2. Choreography: Swordmaster, Afterimages, Target Split ────────────
    let (mx, pose, split, ghosts): (i32, usize, f32, Vec<(i32, usize, (u8, u8, u8), i32)>) =
        match i {
            0..=3 => (42, 0, 0.0, vec![]),
            4 => (40, 0, 0.0, vec![]), // Anticipation crouch!
            5 => (116, 1, 0.0, vec![(44, 0, (32, 33, 34), 2), (68, 1, (29, 30, 31), 2), (92, 1, (20, 21, 23), 3)]),
            6 => (150, 1, 0.0, vec![(68, 1, (31, 32, 33), 2), (96, 1, (28, 29, 30), 2), (124, 1, (19, 20, 22), 3)]),
            7 => (154, 2, 0.04, vec![]),
            8 => (156, 2, 0.12, vec![]),
            9 => (156, 2, 0.22, vec![(122, 1, (29, 30, 31), 3), (138, 2, (20, 21, 22), 2)]),
            10 => (156, 2, 0.36, vec![(138, 2, (30, 31, 32), 2)]),
            11 => (156, 2, 0.56, vec![]),
            12 => (156, 2, 0.85, vec![]),
            13 => (156, 2, 1.18, vec![]),
            14 => (156, 3, 1.48, vec![]),
            15 => (156, 3, 1.72, vec![]),
            16 => (156, 3, 1.90, vec![]),
            17 | 18 => (156, 3, 0.0, vec![]),
            _ => (42, 0, 0.0, vec![]),
        };

    // Draw Blade-Chimera scanline holographic/ink-echo afterimages on glow layer!
    for &(gx, gp, ramp, stride) in &ghosts {
        draw_swordmaster(&mut glow, gx, FLOOR_Y, gp, Some(ramp), Some(stride));
    }

    // SNK wind-sheared flat-bottomed takeoff dust cloud (`x = 42`) + split stone splinters (`x = 124`)!
    if i >= 5 && i <= 10 {
        let dt = (i - 5) as f32 / 5.0;
        paint_dust_cluster(
            &mut vfx,
            45.0 - dt * 10.0,
            FLOOR_Y as f32 - 1.0,
            18.0 + dt * 6.0,
            11.0 - dt * 3.5,
            -1.0,
            dt * 0.85,
        );
    }
    if i >= 11 && i <= 15 {
        let dt = (i - 11) as f32;
        // Crisp flying stone splinters shooting outward from the severed monolith seam!
        for k in 0..7 {
            let ang = -0.35 + (hash2(k, 1, 881) - 0.5) * 1.4;
            let spd = 2.6 + hash2(k, 2, 881) * 4.2;
            let sx = TARGET_X as f32 + ang.cos() * spd * dt;
            let sy = cut_y_at(TARGET_X as f32) + ang.sin() * spd * dt + dt * dt * 0.42;
            if sy < FLOOR_Y as f32 {
                let ix = sx.round() as i32;
                let iy = sy.round() as i32;
                vfx.set_pixel(ix, iy, 16);
                if k % 2 == 0 {
                    vfx.set_pixel(ix + 1, iy, 14);
                }
            }
        }
    }
    apply_sel_out_dust(&mut vfx, 47);

    // ── 3. Sweeping Mount Hua Calligraphy Crescent Slash (`Retro64` + `Blade Chimera`) ─
    // Suppressed on `is_flash` so kill-cam crimson band stays razor clean without stray blinds above it!
    if !is_flash && i >= 5 && i <= 11 {
        let prog = (i - 5) as f32 / 6.0;
        let sc_x = 114.0;
        let sc_y = FLOOR_Y as f32 - 34.0;
        let scan = if i >= 9 { Some(2) } else { None };
        let a_s = lerp(-2.55, -1.95, prog);
        let a_e = lerp(-0.15, 0.72, (prog * 1.35).min(1.0));
        let hw = match i {
            5 => 3.5,
            6 => 6.0,
            7 => 8.5,
            8 => 7.2,
            9 => 5.5,
            10 => 3.6,
            _ => 1.8,
        };
        // Wide translucent jade-cyan & crimson aura echoes (additive LUT!)
        draw_crescent_arc(&mut glow, sc_x, sc_y, 70.0, 32.0, -0.26, a_s - 0.12, a_e + 0.12, hw + 4.0, 0.72, Some(2), 29);
        draw_crescent_arc(&mut glow, sc_x + 2.0, sc_y + 2.0, 62.0, 26.0, -0.18, a_s + 0.08, a_e - 0.05, hw * 0.65, 0.70, Some(2), 22);
        // Primary sculpted opaque rose -> sakura -> pure white leading crest!
        if !is_flash {
            draw_crescent_arc(&mut vfx, sc_x, sc_y, 68.0, 30.0, -0.26, a_s, a_e, hw, 0.76, scan, 21);
            draw_crescent_arc(&mut vfx, sc_x, sc_y, 68.0, 30.0, -0.26, a_s + 0.10, a_e - 0.03, hw * 0.56, 0.78, scan, 19);
            if i >= 6 && i <= 9 {
                draw_crescent_arc(&mut vfx, sc_x + 1.0, sc_y - 0.5, 69.0, 30.5, -0.26, a_s + 0.22, a_e - 0.02, (hw * 0.28).max(0.7), 0.80, None, 17);
            }
            // Complementary jade inner counter-ribbon (SNK 3-ribbon separation!)
            if i >= 9 {
                draw_crescent_arc(&mut vfx, sc_x - 2.0, sc_y + 3.0, 58.0, 23.0, -0.22, a_s + 0.18, a_e - 0.08, (hw * 0.36).max(0.6), 0.68, Some(2), 28);
            }
        }
    }

    // ── 4. Razor Double-Pointed Iaijutsu Cut Needle (F06..F13) ─────────────
    if i >= 6 && i <= 13 {
        let hw = match i {
            6 => 1.0,
            7 => 3.2,
            8 => 2.5,
            9 => 1.8,
            10 => 1.2,
            11 => 0.8,
            _ => 0.45,
        };
        if i <= 11 {
            let rim = [
                (0.0, CUT_Y0, 0.2),
                (64.0, cut_y_at(64.0), hw * 0.75 + 1.0),
                (TARGET_X as f32, cut_y_at(TARGET_X as f32), hw + 1.8),
                (160.0, cut_y_at(160.0), hw * 0.65 + 0.8),
                (192.0, CUT_Y1, 0.15),
            ];
            draw_tapered_ribbon(&mut vfx, &rim, 21);
            let core = [
                (0.0, CUT_Y0, 0.1),
                (64.0, cut_y_at(64.0), hw * 0.6),
                (TARGET_X as f32, cut_y_at(TARGET_X as f32), hw),
                (160.0, cut_y_at(160.0), hw * 0.52),
                (192.0, CUT_Y1, 0.1),
            ];
            draw_tapered_ribbon(&mut vfx, &core, 17);
        } else {
            // Last Blade residual dashed fading cut line!
            for seg in (12..184).step_by(14) {
                let x0 = seg as f32;
                let x1 = (seg + if i == 12 { 8 } else { 4 }) as f32;
                draw_line(&mut vfx, x0 as i32, cut_y_at(x0).round() as i32, x1 as i32, cut_y_at(x1).round() as i32, if i == 12 { 19 } else { 21 });
            }
        }
    }

    // ── 5. Sculpted 5-Petal Plum Blossoms (`매화만개`) Along Slash + Drift! ─
    // Ambient drifting petals (calm F00..F03, frozen hitstop F06..F08, gentle settle F16..F19)
    let p_t = if i >= 6 && i <= 8 { 6.0 } else { i as f32 };
    for k in 0..8 {
        let bx = (hash2(k, 1, 777) * W as f32 - p_t * 3.8).rem_euclid(W as f32);
        let by = BAR as f32 + (hash2(k, 2, 777) * 76.0 + p_t * 2.9).rem_euclid((FLOOR_Y - BAR) as f32);
        // On F04 anticipation, petals slightly pull inward toward the swordmaster's hilt!
        let (px, py) = if i == 4 {
            (lerp(bx, mx as f32 + 4.0, 0.18), lerp(by, FLOOR_Y as f32 - 14.0, 0.18))
        } else {
            (bx, by)
        };
        if !is_flash {
            draw_petal_leaf(&mut vfx, px, py, p_t * 0.35 + k as f32, 2.2, 20, 18);
        }
    }

    // Hero Plum Blossom Burst carved straight out of the diagonal cut seam (`F07..F16`)!
    if i >= 7 && i <= 16 {
        let bt = (i - 7) as f32;
        let hero_specs: [(f32, f32, f32, f32, f32); 7] = [
            // (seed_x, drift_vx, drift_vy, max_rad, rot_offset)
            (124.0, 0.4, -0.5, 6.0, 0.2),   // Massive hero blossom right on cut vertex!
            (98.0, -1.6, -1.1, 4.9, 1.1),
            (148.0, 1.9, -1.4, 4.6, 2.4),
            (74.0, -2.4, 0.6, 4.0, 0.7),
            (168.0, 2.1, 0.4, 3.6, 1.8),
            (50.0, -2.0, -0.6, 3.3, 2.9),
            (114.0, -0.6, 1.2, 3.8, 0.5),
        ];
        for (idx_b, &(sx, vx, vy, max_r, r0)) in hero_specs.iter().enumerate() {
            let bloom_in = ((bt + 0.8) / 2.2).min(1.0);
            let fade_out = if bt > 5.0 { (1.0 - (bt - 5.0) / 5.0).max(0.0) } else { 1.0 };
            let r = max_r * bloom_in * fade_out;
            let px = sx + vx * bt;
            let py = cut_y_at(sx) + vy * bt + bt * bt * 0.08;
            if py < FLOOR_Y as f32 && r > 1.0 {
                let outer = if idx_b % 2 == 0 { 21 } else { 20 };
                let inner = if i <= 9 { 18 } else { 19 };
                draw_plum_blossom(&mut vfx, px, py, r, r0 + bt * 0.14, outer, inner, 36, 17);
            }
        }
        // 18 orbiting loose sculpted plum petals swirling across the wind!
        for k in 0..18 {
            let frac = k as f32 / 18.0;
            let origin_x = lerp(28.0, 178.0, frac);
            let origin_y = cut_y_at(origin_x);
            let ang = hash2(k, 1, 909) * TAU;
            let spd = 1.6 + hash2(k, 2, 909) * 3.8;
            let px = origin_x + ang.cos() * spd * bt * 0.9;
            let py = origin_y + ang.sin() * spd * bt * 0.6 + bt * bt * 0.12;
            if py >= FLOOR_Y as f32 || px < 2.0 || px >= W as f32 - 2.0 {
                continue;
            }
            if bt > 7.0 && hash2(k, i as i32, 33) < 0.35 {
                continue;
            }
            draw_petal_leaf(
                &mut vfx,
                px,
                py,
                ang + bt * 0.45,
                if k % 3 == 0 { 2.8 } else { 1.9 },
                if k % 2 == 0 { 20 } else { 21 },
                18,
            );
        }
    }

    // ── 6. SNK Jewel Star Flares (Hilt Charge / Cut Peak / Sheathe Snap) ──
    if i == 3 || i == 4 {
        let arm = if i == 4 { 10 } else { 6 };
        draw_star_flare(&mut vfx, mx + 2, FLOOR_Y - 12, arm, arm / 2, 35, 36, Some(28));
    }
    if i == 6 || i == 7 || i == 8 {
        let arm = match i { 6 => 11, 7 => 20, _ => 14 };
        draw_star_flare(&mut vfx, TARGET_X, cut_y_at(TARGET_X as f32).round() as i32, arm, arm / 2, 17, 19, Some(28));
    }
    if i == 17 || i == 18 {
        let arm = if i == 17 { 8 } else { 4 };
        draw_star_flare(&mut vfx, mx + 1, FLOOR_Y - 12, arm, arm / 2, 35, 36, Some(20));
    }

    // ── 7. Composite Glow (Additive LUT), Monolith, Swordmaster & VFX ──────
    composite_lut(&mut c, &glow, lut_add, 0);

    let sil_col = if is_flash { Some(60) } else { None };
    if i <= 16 || i == 19 {
        draw_monolith(&mut c, TARGET_X, FLOOR_Y, split, sil_col);
    } else {
        draw_monolith(&mut c, TARGET_X, FLOOR_Y, 0.0, None);
    }
    draw_swordmaster(&mut c, mx, FLOOR_Y, pose, sil_col.map(|s| (s, s, s)), None);
    composite_opaque(&mut c, &vfx, 0);

    // ── 8. Modern `ChromaticAberration` Focused Strictly Right of Moon (F09..F10) ─
    if i == 9 || i == 10 {
        let ab = ChromaticAberration {
            offset_a: [-2, 0],
            offset_b: None,
            tint_a: if pal.name.contains("frost") { "#24beff".into() } else if pal.name.contains("gold") { "#ff9d1c".into() } else { "#ff2a6d".into() },
            tint_b: if pal.name.contains("frost") { "#ff78c4".into() } else if pal.name.contains("gold") { "#8e58ff".into() } else { "#42d9d4".into() },
            radial_center: Some([TARGET_X as f32, cut_y_at(TARGET_X as f32)]),
            mix: if i == 9 { 0.72 } else { 0.45 },
            edge_only: true,
            threshold: 0.24,
            pulse_amp: 0.0,
            pulse_cycles: 1.0,
            matrix: OrderedMatrix::None,
            only_on: None,
            palette_subset: vec![],
            region: Some([76, 20, 108, 66]),
        };
        ab.apply(&mut c, 0.0)?;
    }

    // ── 9. Modern Raycast Dynamic Light (`Animal Well` Hue-Locked, Moon Protected!) ─
    if !is_flash && i >= 5 && i <= 14 {
        let li = match i {
            5 => 0.22,
            6 => 0.36,
            9 => 0.48,
            10 => 0.40,
            11 => 0.30,
            12 => 0.22,
            _ => 0.14,
        };
        let l_hex = match pal.name.as_str() {
            "plum_frost64" => "#4ad4ff",
            "plum_gold64" => "#ffb038",
            _ => "#ff5c8a",
        };
        let light = PointLightSpec {
            x: TARGET_X as f32,
            y: cut_y_at(TARGET_X as f32),
            radius: 64.0,
            color: l_hex.to_string(),
            intensity: li,
            falloff: 1.95,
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
            occluder_front_lit: 0.90,
            // Explicitly protect moon (9, 10), emissive blossoms, robe highlights & black bars!
            exclude_indices: vec![9, 10, 17, 18, 19, 20, 21, 27, 28, 35, 36, 44, 45, 47, 60],
            palette_subset: vec![1, 2, 3, 4, 5, 6, 11, 12, 13, 14, 15, 53, 54, 55, 56],
        };
        apply_point_light(&mut c, &light, Some(&assets.occluders), i as f32 / 20.0)?;
        apply_dynamic_rim_light(&mut c, &light, &assets.occluders, 19, i as f32 / 20.0);

        // Soften branch blossom pulse (sakura glow instead of harsh white bars!)
        if i >= 6 && i <= 12 {
            for &(bx, by) in &assets.branch_buds {
                c.set_pixel(bx, by, 18);
                c.set_pixel(bx + 1, by, 19);
                c.set_pixel(bx, by - 1, 19);
            }
        }
    }

    // ── 10. Wet Mirror Courtyard Floor Reflection + Emissive Bloom ─────────
    if i >= 5 && i <= 13 {
        render_wet_floor_reflection_masked(
            &mut c,
            FLOOR_Y + 1,
            TARGET_X as f32,
            48.0,
            i as f32 / 20.0,
            &[55, 56, 20, 18],
            Some(&assets.occluders),
            None,
        );
    }
    if i >= 4 && i <= 12 {
        let b_hex = match pal.name.as_str() {
            "plum_frost64" => "#66dcff",
            "plum_gold64" => "#ffbe48",
            _ => "#ff6b96",
        };
        apply_emissive_bloom(&mut c, &[17], 3, 0.25, Some(b_hex), OrderedMatrix::Bayer8x8)?;
    }

    // Re-stamp pitch-black widescreen letterbox bars pristine!
    fill_rect(&mut c, 0, 0, W as i32, BAR, 60);
    fill_rect(&mut c, 0, H as i32 - BAR, W as i32, BAR, 60);

    // Combined transparent VFX sprite sheet frame
    let mut sp = glow;
    composite_opaque(&mut sp, &vfx, 0);
    Ok((c, sp))
}

// ===========================================================================
// Self-Contained Offline HTML Viewer (3-Way Palette Swap + Layer Metrics)
// ===========================================================================

fn write_html_viewer(manifest_json: &str) -> Result<(), String> {
    let html = format!(
        r##"<!DOCTYPE html>
<html lang="ko">
<head>
<meta charset="utf-8">
<title>dotforge — 매화검법 · 발검 일도양단 (Modern + Retro + SNK Fusion)</title>
<style>
  :root {{ --bg:#080912; --panel:#101422; --line:#28314d; --fg:#f0f3ff; --mut:#95a1bd; --acc:#ff4a7e; }}
  * {{ box-sizing:border-box; }}
  body {{ margin:0; padding:18px; font-family:system-ui,-apple-system,sans-serif; background:var(--bg); color:var(--fg); }}
  h1 {{ font-size:19px; margin:0 0 6px; }}
  .sub {{ color:var(--mut); font-size:12.5px; margin-bottom:14px; }}
  button, select {{ background:#192036; color:var(--fg); border:1px solid var(--line); border-radius:6px; padding:6px 12px; font-size:12.5px; cursor:pointer; }}
  .card {{ background:var(--panel); border:1px solid var(--line); border-radius:10px; padding:14px; margin-bottom:12px; }}
  .row {{ display:flex; gap:10px; align-items:center; flex-wrap:wrap; margin-bottom:10px; }}
  .badge {{ font:700 11px monospace; padding:3px 9px; border-radius:99px; background:#0d3b2e; color:#6bffb8; }}
  .badge.warn {{ background:#4a2310; color:#ffba78; }}
  .stageWrap {{ display:flex; gap:16px; flex-wrap:wrap; justify-content:center; align-items:center; background:#05060c; border:1px solid var(--line); border-radius:8px; padding:14px; min-height:260px; }}
  canvas.px {{ image-rendering:pixelated; image-rendering:crisp-edges; background:#000; border:1px solid #2b3554; }}
  .strip {{ display:flex; gap:6px; overflow-x:auto; padding:6px 0; }}
  .th {{ flex:0 0 auto; cursor:pointer; border:2px solid transparent; border-radius:4px; padding:2px; background:#0b0e18; text-align:center; }}
  .th.cur {{ border-color:#ff80ab; }}
  .th em {{ display:block; font:10px monospace; color:var(--mut); font-style:normal; margin-top:2px; }}
  .pals {{ display:flex; flex-wrap:wrap; gap:2px; margin-top:6px; }}
  .sw {{ width:18px; height:18px; border-radius:2px; border:1px solid #2a344c; position:relative; }}
  .sw span {{ position:absolute; inset:0; font:700 7px/16px monospace; text-align:center; color:#fff; text-shadow:0 1px 2px #000; }}
  label.chk {{ display:flex; align-items:center; gap:4px; font-size:12px; color:#d2dcf5; cursor:pointer; }}
  #seek {{ width:240px; }}
  .pillars {{ display:grid; grid-template-columns:repeat(3,minmax(0,1fr)); gap:10px; margin-top:10px; font-size:12px; color:#cbd6f0; }}
  .pill {{ background:#0b0f1b; border:1px solid #222c47; border-radius:6px; padding:8px 10px; }}
  .pill b {{ color:#ff96b8; display:block; margin-bottom:4px; }}
</style>
</head>
<body>
<h1>화산 매화검 · 발검 일도양단 (Modern × Retro64 × SNK 융합 · 64색 고정)</h1>
<div class="sub">192×120 정수 격자 · 20키프레임 · 3문파 팔레트 즉시 스왑 (화산 홍매 / 설산 청매 / 흑야 금매)</div>
<div class="card">
  <div class="row">
    <strong id="title"></strong>
    <span class="badge" id="pass"></span>
    <span id="clock" style="margin-left:auto;font:700 12px monospace;color:#ffe680"></span>
  </div>
  <div class="row">
    <select id="palSel"></select>
    <label class="chk"><input type="checkbox" id="cmp"> 3문파 동시 비교</label>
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
  </div>
  <div class="stageWrap" id="stageWrap"></div>
  <div class="row" style="margin-top:10px;margin-bottom:4px">
    <button id="play">일시정지</button>
    <button id="prev">◀</button>
    <button id="next">▶</button>
    <input type="range" id="seek" min="0" max="10" value="0">
    <span id="metrics" style="margin-left:auto;font:11.5px monospace;color:var(--mut)"></span>
  </div>
  <div class="pillars">
    <div class="pill"><b>SNK (네오지오)</b>1틱 스냅 &amp; 정지 타이밍, 4계층 청키 먼지(`Sel-Out`), 4각·팔각 보석 섬광, 점선 잔존 절단선</div>
    <div class="pill"><b>Retro 64색</b>`64×64 lut_add`, 3갈래 초승달 리본 분리, 5꽃잎 조각 매화(`draw_plum_blossom`), 3문파 인덱스 스왑</div>
    <div class="pill"><b>Modern 인디</b>스캔라인 잔상, 레이캐스트 동적 광원·림 라이트, 전폭 테이퍼 컷인 반전, 방사형 색수차, 수면 반사</div>
  </div>
  <div class="strip" id="strip"></div>
</div>
<div class="card">
  <div style="font-size:12px;color:#cfd9f2"><strong id="palLabel"></strong> — 0–10:달빛 밤하늘/석재 · 11–16:매화나무/석등 · 17–26:백→연분홍→홍매 · 27–34:청록 보색/잔상 · 35–40:꽃술 금빛 · 41–46:화산 도복 · 47–52:SNK 먼지 · 53–59:홍빛 석재 반사 · 60–63:컷인</div>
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

const LEN = DATA.w * DATA.h;
let total = 0;
const STARTS = [0];
DATA.frames.forEach(f => {{
  f._px = decodeRLE(f.scene, LEN);
  total += f.hold;
  STARTS.push(total);
}});

let palIdx = 0, cmp = false, playing = true, time = 0, curFrame = 0, lastTs = 0;

DATA.palettes.forEach((p, i) => {{
  const o = document.createElement('option');
  o.value = i; o.textContent = p.name;
  $('palSel').appendChild(o);
}});
$('title').textContent = `${{DATA.w}}×${{DATA.h}} · ${{DATA.frames.length}}키프레임 · ${{total}}틱`;
$('pass').textContent = `${{DATA.unique_colors}}색 / 상한 64 · GIF ${{(DATA.gif_pass ? 'PASS' : 'CHECK')}}`;
$('pass').className = DATA.gif_pass ? 'badge' : 'badge warn';
$('seek').max = total - 1;

function drawIndexed(cv, palHex, fi) {{
  const ctx = cv.getContext('2d');
  const img = ctx.createImageData(DATA.w, DATA.h);
  const d = img.data;
  const px = DATA.frames[fi]._px;
  const rgb = palHex.map(hexToRgb);
  for (let i = 0; i < px.length; i++) {{
    const c = rgb[px[i]];
    const o = i * 4;
    d[o] = c[0]; d[o + 1] = c[1]; d[o + 2] = c[2]; d[o + 3] = 255;
  }}
  ctx.putImageData(img, 0, 0);
}}

function buildCanvases() {{
  const wrap = $('stageWrap');
  wrap.innerHTML = '';
  const z = +$('zoom').value;
  const list = cmp ? DATA.palettes : [DATA.palettes[palIdx]];
  for (let i = 0; i < list.length; i++) {{
    const box = document.createElement('div');
    box.style.textAlign = 'center';
    const cv = document.createElement('canvas');
    cv.className = 'px'; cv.width = DATA.w; cv.height = DATA.h;
    const sc = cmp ? Math.min(z, 2) : z;
    cv.style.width = (DATA.w * sc) + 'px'; cv.style.height = (DATA.h * sc) + 'px';
    cv.dataset.pal = cmp ? i : palIdx;
    box.appendChild(cv);
    if (list.length > 1) {{
      const cap = document.createElement('div');
      cap.style.cssText = 'font:700 12px monospace;color:#94f5ed;margin-top:6px';
      cap.textContent = list[i].name;
      box.appendChild(cap);
    }}
    wrap.appendChild(box);
  }}
}}

function rebuildPalette() {{
  const pal = DATA.palettes[palIdx];
  $('palLabel').textContent = pal.name;
  $('pals').innerHTML = pal.colors.map((h, i) =>
    `<div class="sw" title="idx ${{i}}: ${{h}}" style="background:${{h}}"><span>${{i}}</span></div>`
  ).join('');
}}

function rebuildStrip() {{
  const strip = $('strip');
  strip.innerHTML = '';
  DATA.frames.forEach((f, i) => {{
    const el = document.createElement('div');
    el.className = 'th' + (i === curFrame ? ' cur' : '');
    const cv = document.createElement('canvas');
    cv.className = 'px'; cv.width = DATA.w; cv.height = DATA.h;
    cv.style.width = '96px'; cv.style.height = '60px';
    drawIndexed(cv, DATA.palettes[palIdx].colors, i);
    const em = document.createElement('em');
    em.textContent = 'F' + String(i + 1).padStart(2, '0') + '·' + f.hold + 't';
    el.appendChild(cv); el.appendChild(em);
    el.onclick = () => {{ time = STARTS[i]; playing = false; $('play').textContent = '재생'; render(); }};
    strip.appendChild(el);
  }});
}}

function render() {{
  const tInt = Math.floor(time) % total;
  let fi = 0;
  for (let i = 0; i < DATA.frames.length; i++) {{
    if (tInt >= STARTS[i] && tInt < STARTS[i + 1]) {{ fi = i; break; }}
  }}
  curFrame = fi;
  const f = DATA.frames[fi];
  $('stageWrap').querySelectorAll('canvas').forEach(cv => {{
    drawIndexed(cv, DATA.palettes[+cv.dataset.pal].colors, fi);
  }});
  $('clock').textContent = `F${{String(fi + 1).padStart(2, '0')}} (${{f.phase}}) · ${{tInt}}/${{total}}T`;
  $('metrics').textContent = `유지 ${{f.hold}}틱 · GIF Δmax ${{DATA.delta_max}}% · seam ${{DATA.seam}}×`;
  $('seek').value = tInt;
  $('strip').querySelectorAll('.th').forEach((el, i) => el.classList.toggle('cur', i === fi));
}}

$('palSel').onchange = e => {{ palIdx = +e.target.value; buildCanvases(); rebuildPalette(); rebuildStrip(); render(); }};
$('cmp').onchange = e => {{ cmp = e.target.checked; buildCanvases(); render(); }};
$('zoom').onchange = () => {{ buildCanvases(); render(); }};
$('play').onclick = () => {{ playing = !playing; $('play').textContent = playing ? '일시정지' : '재생'; }};
$('prev').onclick = () => {{ playing = false; $('play').textContent = '재생'; time = STARTS[(curFrame + DATA.frames.length - 1) % DATA.frames.length]; render(); }};
$('next').onclick = () => {{ playing = false; $('play').textContent = '재생'; time = STARTS[(curFrame + 1) % DATA.frames.length]; render(); }};
$('seek').oninput = e => {{ time = +e.target.value; render(); }};
window.onkeydown = e => {{
  if (e.code === 'Space') {{ e.preventDefault(); $('play').click(); }}
  else if (e.code === 'ArrowLeft') $('prev').click();
  else if (e.code === 'ArrowRight') $('next').click();
}};

function loop(ts) {{
  if (lastTs && playing) {{
    const dt = (ts - lastTs) / 1000;
    time = (time + dt * 25 * +$('rate').value) % total;
    render();
  }}
  lastTs = ts;
  requestAnimationFrame(loop);
}}

buildCanvases();
rebuildPalette();
rebuildStrip();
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
// Main Entry
// ===========================================================================

fn main() -> Result<(), Box<dyn std::error::Error>> {
    fs::create_dir_all(OUT_DIR)?;

    let sp_pal = make_pal64("plum_sp64", &PLUM_CRIMSON_HEX, Some(0))?;
    let pals = [
        ("화산 홍매 · Crimson Blossom", make_pal64("plum_crimson64", &PLUM_CRIMSON_HEX, None)?),
        ("설산 청매 · Frost Jade", make_pal64("plum_frost64", &PLUM_FROST_HEX, None)?),
        ("흑야 금매 · Golden Moon", make_pal64("plum_gold64", &PLUM_GOLD_HEX, None)?),
    ];
    let lut_add = build_lut_add(&pals[0].1, 0.70);
    let assets = build_courtyard(&pals[0].1)?;

    // SNK crisp timing holds (total 36 ticks @ 25Hz ≈ 1.44s cinematic loop!)
    let holds: [usize; 20] = [2, 2, 2, 2, 2, 1, 1, 1, 1, 2, 2, 2, 2, 2, 2, 2, 2, 2, 2, 2];
    let phases = [
        "정중동 I", "정중동 II", "낙화", "칼자루 섬광", "발도 응축",
        "일섬 돌진 (1t)", "발검 일선 (1t)", "일도양단 I (1t)", "일도양단 II (1t)", "매화만개 I",
        "매화만개 II", "잔심 분리", "석등 양단 I", "석등 양단 II", "낙화 비산",
        "여운", "납도 준비", "납도 섬광", "정적 회귀", "루프 대기",
    ];

    let mut scenes = Vec::new();
    let mut sprites = Vec::new();
    let mut meta = Vec::new();
    for i in 0..20 {
        let (sc, sp) = render_plum_frame(&assets, &pals[0].1, &sp_pal, &lut_add, i)?;
        sc.validate_palette_lock()?;
        meta.push(json!({
            "phase": phases[i],
            "hold": holds[i],
            "scene": encode_rle64(sc.pixels()),
        }));
        scenes.push(sc);
        sprites.push(sp);
    }

    // Export sheets, 4x close-ups of peak moments & 3-palette GIFs!
    save_sprite_sheet_png(&sprites, 5, 1, format!("{OUT_DIR}/plum_iaijutsu_vfx_sheet.png"))?;
    save_stage_sheet(
        &scenes,
        5,
        &pals[0].1,
        0,
        &format!("{OUT_DIR}/plum_iaijutsu_stage_sheet.png"),
        &format!("{OUT_DIR}/plum_iaijutsu_stage_sheet_2x.png"),
    )?;
    save_upscaled_png(&scenes[7], format!("{OUT_DIR}/plum_cutin_4x.png"), 4)?;
    save_upscaled_png(&scenes[9], format!("{OUT_DIR}/plum_bloom_4x.png"), 4)?;
    save_upscaled_png(&scenes[12], format!("{OUT_DIR}/plum_split_4x.png"), 4)?;

    let mut tl = expand_by_holds(&scenes, &holds);
    for _ in 0..3 {
        tl.push(scenes[0].clone());
    }
    save_frames_gif(&tl, &[], 4, 2, format!("{OUT_DIR}/plum_crimson_anim.gif"))?;
    let tl_frost: Vec<_> = tl.iter().map(|f| swap_clone(f, &pals[1].1)).collect::<Result<_, _>>()?;
    save_frames_gif(&tl_frost, &[], 4, 2, format!("{OUT_DIR}/plum_frost_anim.gif"))?;
    let tl_gold: Vec<_> = tl.iter().map(|f| swap_clone(f, &pals[2].1)).collect::<Result<_, _>>()?;
    save_frames_gif(&tl_gold, &[], 4, 2, format!("{OUT_DIR}/plum_gold_anim.gif"))?;

    let sc_rep = validate_png_file(format!("{OUT_DIR}/plum_iaijutsu_stage_sheet.png"), MAX_COLORS)?;
    let pk_rep = validate_canvas(&sprites[9]);
    let gif_rep = validate_gif_file(format!("{OUT_DIR}/plum_crimson_anim.gif"), MAX_COLORS)?;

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

    println!("=== Plum Blossom Iaijutsu Fusion Validation (strict max_colors=64) ===");
    println!(
        "sheet=({}c, 8-orphan={:.2}%, pass={}) | peak_vfx=({}c, 8-orphan={:.2}%) | gif=({}f, max_c={}, delta_max={:.1}%, seam={:.2}x, pass={})",
        sc_rep.unique_colors,
        sc_rep.true_orphan_8_ratio * 100.0,
        sc_rep.passed,
        pk_rep.unique_colors,
        pk_rep.true_orphan_8_ratio * 100.0,
        gif_rep.frame_count,
        gif_rep.max_frame_colors,
        gif_rep.max_frame_delta_pct,
        gif_rep.seam_smoothness_ratio,
        gif_rep.passed
    );
    for w in &gif_rep.warnings {
        println!("  WARN: {w}");
    }

    Ok(())
}
