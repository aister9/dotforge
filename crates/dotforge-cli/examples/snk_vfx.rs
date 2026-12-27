use dotforge_core::{
    anim::{save_frames_gif, save_sprite_sheet_png},
    export::{save_indexed_png, save_upscaled_png},
    raster::{draw_circle, draw_line, fill_circle, fill_polygon, fill_rect},
    validate::{validate_canvas, validate_gif_file, validate_png_file},
    IndexedCanvas, Palette,
};
use serde_json::json;
use std::f32::consts::PI;
use std::fs;
use std::path::Path;

const OUT_DIR: &str = "output/snk_vfx";

// ---------------------------------------------------------------------------
// Deterministic integer PRNG & Neo Geo raster helpers
// ---------------------------------------------------------------------------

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

/// 4x4 Bayer matrix normalized to [0, 1).
#[inline]
fn bayer4(x: i32, y: i32) -> f32 {
    const M: [u8; 16] = [0, 8, 2, 10, 12, 4, 14, 6, 3, 11, 1, 9, 15, 7, 13, 5];
    let ix = x.rem_euclid(4) as usize;
    let iy = y.rem_euclid(4) as usize;
    M[iy * 4 + ix] as f32 / 16.0
}

#[inline]
fn smin(a: f32, b: f32, k: f32) -> f32 {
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
fn smoothstep(e0: f32, e1: f32, x: f32) -> f32 {
    let t = clamp01((x - e0) / (e1 - e0));
    t * t * (3.0 - 2.0 * t)
}

fn fill_ellipse_idx(canvas: &mut IndexedCanvas, cx: f32, cy: f32, rx: f32, ry: f32, color: u8) {
    if rx <= 0.2 || ry <= 0.2 {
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

fn stroke_ellipse_checker(
    canvas: &mut IndexedCanvas,
    cx: f32,
    cy: f32,
    rx: f32,
    ry: f32,
    thickness: f32,
    color: u8,
    phase: i32,
    checker: bool,
) {
    if rx <= 0.5 || ry <= 0.5 {
        return;
    }
    let min_x = (cx - rx - thickness - 2.0).floor() as i32;
    let max_x = (cx + rx + thickness + 2.0).ceil() as i32;
    let min_y = (cy - ry - thickness - 2.0).floor() as i32;
    let max_y = (cy + ry + thickness + 2.0).ceil() as i32;
    let inner = (1.0 - thickness / rx.max(ry)).max(0.15);
    for y in min_y..=max_y {
        for x in min_x..=max_x {
            if checker && (x + y + phase).rem_euclid(2) != 0 {
                continue;
            }
            let dx = (x as f32 + 0.5 - cx) / rx;
            let dy = (y as f32 + 0.5 - cy) / ry;
            let r = (dx * dx + dy * dy).sqrt();
            if r <= 1.0 && r >= inner {
                canvas.set_pixel(x, y, color);
            }
        }
    }
}

/// Draw a tapering diamond/spike wedge from `origin` along angle `ang` with length `len` and base half-width `hw`.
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
        (
            (ox - ca * back).round() as i32,
            (oy - sa * back).round() as i32,
        ),
        ((ox - px * hw).round() as i32, (oy - py * hw).round() as i32),
    ];
    fill_polygon(canvas, &verts, color);
}

/// Draw a tapered quadrilateral needle/streak from (x0, y0) to (x1, y1).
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
    if len < 0.5 {
        return;
    }
    if w0 <= 0.65 && w1 <= 0.65 {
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

/// Draw a classic Neo Geo 4-point sparkle cross.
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

/// Apply selective 4-connected dark outline only next to specified mask indices.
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

/// Encode indexed pixels (`0..=15`) using compact RLE hex tokens: `<hex>` or `<hex>x<count>`.
fn encode_rle_hex(pixels: &[u8]) -> String {
    let mut out = String::new();
    let mut i = 0;
    while i < pixels.len() {
        let v = pixels[i];
        let mut run = 1usize;
        while i + run < pixels.len() && pixels[i + run] == v {
            run += 1;
        }
        if !out.is_empty() {
            out.push(',');
        }
        let ch = char::from_digit((v & 0x0f) as u32, 16).unwrap_or('0');
        if run == 1 {
            out.push(ch);
        } else {
            out.push(ch);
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

fn composite_onto(bg: &IndexedCanvas, sprite: &IndexedCanvas, transparent: u8) -> IndexedCanvas {
    let mut out = bg.clone();
    let w = sprite.width() as i32;
    let h = sprite.height() as i32;
    for y in 0..h {
        for x in 0..w {
            if let Some(p) = sprite.get_pixel(x, y) {
                if p != transparent {
                    out.set_pixel(x, y, p);
                }
            }
        }
    }
    out
}

fn active_pixel_count(canvas: &IndexedCanvas, transparent: u8) -> usize {
    canvas.pixels().iter().filter(|&&p| p != transparent).count()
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

fn make_palette(name: &str, hexes: &[&str; 16], transparent: Option<u8>) -> Result<Palette, String> {
    Palette::from_hex(name, hexes, 16, transparent)
}

// ===========================================================================
// STAGE 1: Metal Slug-Style Complex Explosion & Layered Smoke (112x104, 16 frames, 15+1 colors)
// ===========================================================================

const EXP_W: u32 = 112;
const EXP_H: u32 = 104;
const EXP_GROUND_Y: f32 = 88.0;

// Upgraded Neo Geo 15+1 palette: 4 hot fire + 2 fire-bounce soot + 5 cool smoke tones + 1 ink + 3 dust/earth!
const EXP_SPRITE_HEX: [&str; 16] = [
    "#000000", // 0: transparent
    "#fffdf0", // 1: flash white core
    "#ffea52", // 2: hot lemon yellow
    "#ffa51a", // 3: Metal Slug gold-orange
    "#e64816", // 4: fierce vermilion
    "#a81d25", // 5: deep crimson / hot underside fire-bounce
    "#631f2e", // 6: warm ember maroon smoke reflection
    "#c8a57a", // 7: bright sandstone dust puff / warm lit rim
    "#b8b0c4", // 8: crisp ash dome highlight
    "#7e748a", // 9: lit smoke mauve-slate
    "#524a5e", // 10: mid smoke shadow slate
    "#2f2838", // 11: deep smoke crevice (clearly separated from #141724 sky!)
    "#110c17", // 12: comic selective ink outline & overlap fold crease
    "#8f6d4d", // 13: mid warm dust / earth debris
    "#573c2a", // 14: dark dust shadow / scorch / shrapnel
    "#e0d9ea", // 15: peak cool smoke specular crest
];

// Stage preview palette (16 opaque colors — deep midnight sky #141724 boosts smoke shadow separation!)
const EXP_STAGE_HEX: [&str; 16] = [
    "#141724", // 0: deep midnight arcade sky
    "#fffdf0", // 1
    "#ffea52", // 2
    "#ffa51a", // 3
    "#e64816", // 4
    "#a81d25", // 5
    "#631f2e", // 6
    "#c8a57a", // 7
    "#b8b0c4", // 8
    "#7e748a", // 9
    "#524a5e", // 10
    "#2f2838", // 11
    "#110c17", // 12
    "#8f6d4d", // 13
    "#573c2a", // 14
    "#e0d9ea", // 15
];

#[derive(Clone, Copy)]
struct FirePocket {
    x0: f32,
    y0: f32,
    vx: f32,
    vy: f32,
    r_max: f32,
    delay: f32,
    life: f32,
    squash_y: f32,
    heat_bias: f32,
    seed: u32,
}

#[derive(Clone, Copy)]
struct SmokePuff {
    /// 0 = rear silhouette column, 1 = mid shoulder/body, 2 = foreground rolling billow, 3 = ground dust vortex
    layer: u8,
    x0: f32,
    y0: f32,
    vx: f32,
    vy: f32,
    /// Upward buoyancy drift acceleration (separates upper curls from heavy belly!)
    curl_x: f32,
    curl_y: f32,
    r_max: f32,
    delay: f32,
    life: f32,
    squash_y: f32,
    /// Angle (radians) toward which C-shaped vortex hollow cutout opens during erosion!
    hollow_ang: f32,
    /// Swirl rotation rate for highlight crest
    spin: f32,
    seed: u32,
}

fn explosion_fire_pockets() -> Vec<FirePocket> {
    vec![
        // Violent asymmetric blast core — surges WIDE & TALL fast!
        FirePocket { x0: 55.0, y0: 79.0, vx:   2.0, vy: -23.0, r_max: 24.5, delay: 0.00, life: 0.62, squash_y: 0.86, heat_bias:  0.25, seed: 11 },
        // Soaring upper-left geyser (tucked back into column smoke after F05!)
        FirePocket { x0: 49.0, y0: 69.0, vx: -13.0, vy: -42.0, r_max: 19.5, delay: 0.02, life: 0.56, squash_y: 1.12, heat_bias:  0.14, seed: 22 },
        // Huge diagonal right eruption wing
        FirePocket { x0: 64.0, y0: 73.0, vx:  24.0, vy: -30.0, r_max: 19.0, delay: 0.03, life: 0.56, squash_y: 0.90, heat_bias:  0.12, seed: 33 },
        // Fast mid-left lateral flare
        FirePocket { x0: 40.0, y0: 75.0, vx: -22.0, vy: -20.0, r_max: 16.0, delay: 0.03, life: 0.50, squash_y: 0.82, heat_bias:  0.10, seed: 44 },
        // Wide ground-skimming LEFT fire crawl
        FirePocket { x0: 46.0, y0: 84.0, vx: -32.0, vy:  -4.0, r_max: 14.0, delay: 0.01, life: 0.42, squash_y: 0.46, heat_bias:  0.16, seed: 88 },
        // Wide ground-skimming RIGHT fire crawl (farther reach for asymmetry!)
        FirePocket { x0: 66.0, y0: 84.0, vx:  36.0, vy:  -5.0, r_max: 15.0, delay: 0.01, life: 0.44, squash_y: 0.46, heat_bias:  0.16, seed: 99 },
        // Central crackling flame pocket peeking between billows F05–F09!
        FirePocket { x0: 57.0, y0: 60.0, vx:   5.0, vy: -26.0, r_max: 15.5, delay: 0.12, life: 0.50, squash_y: 1.08, heat_bias:  0.08, seed: 55 },
        FirePocket { x0: 57.0, y0: 81.0, vx:   4.0, vy:  -8.0, r_max: 17.5, delay: 0.02, life: 0.52, squash_y: 0.64, heat_bias:  0.26, seed: 77 },
    ]
}

/// Evaluate the signed distance to one swept curved flame tongue (so jets fuse seamlessly
/// with `FirePocket`s by TEMPERATURE BAND — ZERO ugly tentacle outlines slicing across the core!).
fn flame_tongue_sdf(
    px: f32,
    py: f32,
    x0: f32,
    y0: f32,
    base_ang: f32,
    max_len: f32,
    base_w: f32,
    curl_up: f32,
    u: f32,
    frame_idx: usize,
) -> (f32, f32) {
    // Explosive overshoot extension!
    let reach = if u < 0.28 {
        (u / 0.28).powf(0.42)
    } else {
        lerp(1.06, 0.72, (u - 0.28) / 0.72)
    };
    let len = max_len * reach;
    let width_s = if u < 0.24 { 1.08 } else { lerp(1.08, 0.42, (u - 0.24) / 0.76) };
    let mut min_d = 999.0f32;
    let mut best_heat = 0.0f32;

    for k in 0..10 {
        let s = k as f32 / 9.0;
        let ang = base_ang + curl_up * s * s * (0.45 + u * 0.70)
            + (s * 4.8 - u * 5.0 + frame_idx as f32 * 0.7).sin() * 0.07 * s;
        let cx = x0 + ang.cos() * len * s;
        let cy = y0 + ang.sin() * len * s;
        // Bold sweeping base tapering sharply to hooked flame crest!
        let taper = (1.0 - s * 0.88).powf(0.70) * (0.62 + 0.38 * (s * PI).sin().max(0.15));
        let rad = (base_w * width_s * taper).max(1.2);
        let d = ((px - cx).powi(2) + (py - cy).powi(2)).sqrt() - rad;
        if d < min_d {
            min_d = d;
            // Base is blazing hot, tip cools smoothly into vermilion/crimson licks!
            let core = clamp01(1.0 - ((px - cx).powi(2) + (py - cy).powi(2)).sqrt() / rad);
            best_heat = core * (1.0 - s * 0.56) * (1.0 - u * 0.42);
        }
    }
    (min_d, best_heat)
}

struct LiveJet {
    x0: f32,
    y0: f32,
    ang: f32,
    len: f32,
    base_w: f32,
    curl: f32,
    u: f32,
}

fn live_flame_jets(frame_idx: usize) -> Vec<LiveJet> {
    // 5 bold ASYMMETRIC roaring surges (NOT 7 uniform radial fingers!)
    let specs: [(f32, f32, f32, f32, f32, f32, usize, usize); 5] = [
        // Towering upper-left whip flare
        (49.0, 69.0, -PI * 0.67, 42.0, 11.2,  0.46, 1, 5),
        // Dominant surging diagonal-right blast wave!
        (63.0, 70.0, -PI * 0.25, 49.0, 12.6, -0.52, 1, 5),
        // Fast left ground-skimming flame blowout
        (48.0, 82.0, -PI * 0.94, 41.0,  8.6,  0.34, 1, 4),
        // Longer right ground-skimming flame blowout
        (64.0, 82.0, -PI * 0.05, 46.0,  9.2, -0.38, 1, 4),
        // Center-right soaring crown lick
        (58.0, 64.0, -PI * 0.43, 38.0, 10.0, -0.28, 1, 5),
    ];
    let mut out = Vec::new();
    for &(x0, y0, ang, len, base_w, curl, fs, fe) in &specs {
        if frame_idx >= fs && frame_idx <= fe {
            let u = ((frame_idx - fs) as f32 / (fe - fs + 1) as f32 + 0.16).clamp(0.0, 0.99);
            out.push(LiveJet { x0, y0, ang, len, base_w, curl, u });
        }
    }
    out
}

fn explosion_smoke_puffs() -> Vec<SmokePuff> {
    vec![
        // ── Layer 0: Lean Asymmetric Rear Column (deliberate sky notches, never a solid wall!) ──
        SmokePuff { layer: 0, x0: 54.0, y0: 58.0, vx:  -3.0, vy: -44.0, curl_x: -3.0, curl_y: -11.0, r_max: 15.5, delay: 0.16, life: 0.80, squash_y: 0.96, hollow_ang:  2.20, spin: -0.7, seed: 101 },
        SmokePuff { layer: 0, x0: 71.0, y0: 60.0, vx:  20.0, vy: -37.0, curl_x:  8.0, curl_y:  -8.0, r_max: 13.5, delay: 0.19, life: 0.76, squash_y: 0.92, hollow_ang:  0.75, spin:  0.8, seed: 102 },
        SmokePuff { layer: 0, x0: 36.0, y0: 66.0, vx: -20.0, vy: -28.0, curl_x: -8.0, curl_y:  -6.0, r_max: 12.0, delay: 0.20, life: 0.72, squash_y: 0.88, hollow_ang:  2.40, spin: -0.9, seed: 103 },
        SmokePuff { layer: 0, x0: 61.0, y0: 42.0, vx:  12.0, vy: -35.0, curl_x:  7.0, curl_y: -12.0, r_max: 12.0, delay: 0.28, life: 0.68, squash_y: 0.98, hollow_ang:  1.30, spin:  0.8, seed: 104 },

        // ── Layer 1: Sculpted Midground Billows (frame fire gaps instead of burying them!) ──
        SmokePuff { layer: 1, x0: 45.0, y0: 62.0, vx: -15.0, vy: -33.0, curl_x: -6.0, curl_y:  -8.0, r_max: 12.5, delay: 0.30, life: 0.68, squash_y: 0.92, hollow_ang:  2.15, spin: -0.9, seed: 201 },
        SmokePuff { layer: 1, x0: 67.0, y0: 66.0, vx:  17.0, vy: -28.0, curl_x:  6.0, curl_y:  -6.0, r_max: 12.0, delay: 0.32, life: 0.66, squash_y: 0.88, hollow_ang:  1.05, spin:  0.9, seed: 202 },
        SmokePuff { layer: 1, x0: 55.0, y0: 48.0, vx:   2.0, vy: -33.0, curl_x:  4.0, curl_y: -11.0, r_max: 11.5, delay: 0.36, life: 0.62, squash_y: 0.92, hollow_ang:  1.65, spin:  0.7, seed: 203 },
        // Detached drifting upper-right crown wisp
        SmokePuff { layer: 1, x0: 72.0, y0: 41.0, vx:  21.0, vy: -30.0, curl_x: 10.0, curl_y: -10.0, r_max:  7.8, delay: 0.38, life: 0.50, squash_y: 0.94, hollow_ang:  0.95, spin:  1.3, seed: 206 },

        // ── Layer 2: Compact Foreground Curls (carve crisp depth without bloating silhouette!) ──
        SmokePuff { layer: 2, x0: 49.0, y0: 73.0, vx:  -8.0, vy: -20.0, curl_x: -3.0, curl_y:  -6.0, r_max: 10.5, delay: 0.36, life: 0.62, squash_y: 0.84, hollow_ang:  1.95, spin: -0.9, seed: 301 },
        SmokePuff { layer: 2, x0: 63.0, y0: 74.0, vx:  11.0, vy: -18.0, curl_x:  4.0, curl_y:  -4.0, r_max:  9.8, delay: 0.39, life: 0.58, squash_y: 0.84, hollow_ang:  1.20, spin:  1.0, seed: 302 },
        // Small detached side wisps peeling into open sky
        SmokePuff { layer: 2, x0: 26.0, y0: 53.0, vx: -17.0, vy: -24.0, curl_x: -6.0, curl_y:  -8.0, r_max:  5.8, delay: 0.40, life: 0.44, squash_y: 0.92, hollow_ang:  2.70, spin: -1.4, seed: 304 },

        // ── Layer 3: Trim Ground-Hugging Sandstone Dust Skirt ──
        SmokePuff { layer: 3, x0: 36.0, y0: 86.0, vx: -22.0, vy:  -2.5, curl_x: -5.0, curl_y: -2.0, r_max:  9.8, delay: 0.09, life: 0.72, squash_y: 0.52, hollow_ang:  2.60, spin: -0.9, seed: 401 },
        SmokePuff { layer: 3, x0: 73.0, y0: 86.0, vx:  24.0, vy:  -3.0, curl_x:  5.0, curl_y: -2.0, r_max: 10.6, delay: 0.10, life: 0.74, squash_y: 0.50, hollow_ang:  0.55, spin:  0.9, seed: 403 },
        SmokePuff { layer: 3, x0: 82.0, y0: 85.0, vx:  31.0, vy:  -7.5, curl_x:  6.0, curl_y: -5.5, r_max:  7.2, delay: 0.18, life: 0.64, squash_y: 0.62, hollow_ang:  0.85, spin:  1.2, seed: 404 },
    ]
}

struct LiveFire {
    cx: f32,
    cy: f32,
    r: f32,
    heat_bias: f32,
    seed: u32,
    squash_y: f32,
}

/// Paint one depth-sorted **matte, fluffy** Metal Slug smoke or dust puff.
/// Global plume lighting keeps overlapping clouds cohesive (zero shiny marble/eyeball artifacts!),
/// while low-frequency fbm tearing dissolves late frames into asymmetric billowing smoke ribbons.
fn paint_smoke_puff(
    canvas: &mut IndexedCanvas,
    puff: &SmokePuff,
    t: f32,
    frame_idx: usize,
    live_fires: &[LiveFire],
    fire_heat: f32,
) {
    let lt = (t - puff.delay) / puff.life;
    if lt < 0.0 || lt > 1.04 {
        return;
    }
    let u = lt.clamp(0.0, 1.0);
    let move_e = 1.0 - (1.0 - u).powf(2.05);
    let r_scale = if u < 0.22 {
        (u / 0.22).powf(0.45)
    } else if u < 0.66 {
        1.0 + 0.15 * ((u - 0.22) / 0.44)
    } else {
        lerp(1.15, 0.94, (u - 0.66) / 0.34)
    };
    let r = puff.r_max * r_scale;
    if r < 2.2 {
        return;
    }
    let cx = puff.x0 + puff.vx * move_e + puff.curl_x * u * u;
    let max_y = if puff.layer == 3 { EXP_GROUND_Y - 1.0 } else { EXP_GROUND_Y - 3.0 };
    let cy = (puff.y0 + puff.vy * move_e + puff.curl_y * u * u).min(max_y);

    // Organic per-puff tearing begins once puff ages past 50% (staggered widely across puffs!)
    let erode = smoothstep(0.48, 0.99, u);

    // Fixed global upper-left light + slight billowing swirl
    let lx_dir = -0.56f32;
    let ly_dir = -0.83f32;

    // Global plume centroid so the top-left of the ENTIRE cloud mass stays brightest & lower-right deepest!
    let plume_cx = 56.0f32;
    let plume_cy = lerp(66.0, 48.0, t);

    let min_x = (cx - r * 1.25 - 2.0).floor() as i32;
    let max_x = (cx + r * 1.25 + 2.0).ceil() as i32;
    let min_y = (cy - r * puff.squash_y * 1.25 - 2.0).floor() as i32;
    let max_y_px = (cy + r * puff.squash_y * 1.25 + 2.0).ceil().min(EXP_GROUND_Y + 1.0) as i32;

    // Closest live fire center for warm crimson/maroon underside reflection
    let mut best_f_dist = 999.0f32;
    let mut fx_dir = 0.0f32;
    let mut fy_dir = 1.0f32;
    for fp in live_fires {
        let dfx = fp.cx - cx;
        let dfy = fp.cy - cy;
        let d = (dfx * dfx + dfy * dfy).sqrt();
        if d < best_f_dist {
            best_f_dist = d;
            if d > 0.1 {
                fx_dir = dfx / d;
                fy_dir = dfy / d;
            }
        }
    }

    for y in min_y..=max_y_px {
        for x in min_x..=max_x {
            let fx = x as f32 + 0.5;
            let fy = y as f32 + 0.5;
            let dx = fx - cx;
            let dy = (fy - cy) / puff.squash_y;
            let raw_r = (dx * dx + dy * dy).sqrt();
            let ang = dy.atan2(dx);

            // Chunky low-frequency billowing contour unique per puff
            let scallop = (ang * 4.0 + puff.seed as f32 * 0.7 + u * puff.spin * 1.5).sin() * 0.10
                + (ang * 3.0 - puff.seed as f32 * 0.4).cos() * 0.07;
            let r_eff = r * (1.0 + scallop);
            if raw_r > r_eff {
                continue;
            }

            let nr = raw_r / r_eff.max(1.0);
            let nx = dx / raw_r.max(0.1);
            let ny = dy / raw_r.max(0.1);
            let b = bayer4(x, y);
            // Global coherent domain-warped turbulence (unifies tearing across overlapping clouds!)
            let n_global = fbm2(fx * 0.068 + t * 0.7, fy * 0.068 + t * 1.35, 707);
            let n_local = fbm2(fx * 0.10 - u * 0.6, fy * 0.10 - u * 0.9, puff.seed);
            let n = n_global * 0.68 + n_local * 0.32;

            // Asymmetric organic ribbon erosion (NOT uniform bubble donuts!)
            if erode > 0.02 {
                // Bias tear slightly along the puff's outward drift direction so clouds shred into curved wisps
                let tear_bias = (nx * puff.hollow_ang.cos() + ny * puff.hollow_ang.sin()) * 0.22;
                let keep = n * 0.86 + (1.0 - nr) * 0.34 - tear_bias;
                let thresh = erode * 1.10 - 0.10;
                if keep < thresh {
                    continue;
                }
                if keep < thresh + 0.09 && b > 0.50 {
                    continue;
                }
                if u > 0.82 && (x + y + frame_idx as i32).rem_euclid(2) != 0 && nr > 0.42 {
                    continue;
                }
            }

            // Ground dust vortex: smooth unified warm sandstone skirt (NO harsh internal dot creases!)
            if puff.layer == 3 {
                let d_light = (nx * lx_dir + ny * ly_dir) * 0.38
                    + (1.0 - (fy - (EXP_GROUND_Y - 11.0)) / 12.0).clamp(0.0, 1.0) * 0.42
                    + (n - 0.48) * 0.24;
                let col = if d_light > 0.56 && u < 0.72 {
                    7 // sunlit sandstone crest
                } else if d_light > 0.28 {
                    13 // broad warm dust body
                } else {
                    14 // soft earth underside
                };
                canvas.set_pixel(x, y, col);
                continue;
            }

            // Global plume illumination vector (makes 15 puffs read as ONE monumental billowing cloud!)
            let gdx = (fx - plume_cx) / 44.0;
            let gdy = (fy - plume_cy) / 38.0;
            let global_lit = clamp01((-gdx * 0.48 - gdy * 0.72) * 0.52 + 0.48);

            // Soft local puff dome shaping (MATTE gas — NO chrome specular dots!)
            let local_lit = (nx * lx_dir + ny * ly_dir) * 0.32 + (1.0 - nr) * 0.24;
            let cool_fade = smoothstep(0.68, 0.96, u) * 0.28;
            let lit = global_lit * 0.62 + local_lit + (n - 0.5) * 0.20 + (puff.layer as f32 * 0.05) - cool_fade;

            // Warm fire-bounce reflection strictly on cloud bellies facing active fire!
            let f_prox = clamp01(1.0 - (best_f_dist - r * 0.55) / 28.0);
            let f_face = clamp01((nx * fx_dir + ny * fy_dir) * 0.60 + 0.40);
            let bounce = f_prox * f_face * fire_heat;

            // Subtle slate fold (`11`, NEVER harsh black `12`!) strictly on bottom-right edge of big puffs
            let shadow_edge = nx * (-lx_dir) + ny * (-ly_dir);
            if puff.layer >= 1 && r >= 11.5 && erode < 0.42 && nr > 0.89 && shadow_edge > 0.42 && bounce < 0.28 {
                canvas.set_pixel(x, y, 11);
                continue;
            }

            let col = if bounce > 0.54 && fire_heat > 0.24 {
                5 // blazing crimson reflection under cloud!
            } else if bounce > 0.36 && fire_heat > 0.16 {
                6 // warm maroon bounce on underside
            } else if bounce > 0.28 && fire_heat > 0.14 && nr > 0.60 && ny > 0.25 {
                4 // hot vermilion kiss right above flames!
            } else if lit > 0.90 && puff.layer >= 1 && erode < 0.45 && global_lit > 0.68 {
                15 // RARE bright ash crest strictly at the sunlit top-left crown of the whole plume!
            } else if lit > 0.66 {
                8 // sunlit ash mass (broad matte highlight)
            } else if lit > 0.44 {
                9 // main mauve-slate billowing body
            } else if lit > 0.22 {
                10 // mid slate shadow
            } else {
                11 // deep crevice shadow
            };
            canvas.set_pixel(x, y, col);
        }
    }
}

fn render_explosion_frame(pal: &Palette, frame_idx: usize, total: usize) -> Result<IndexedCanvas, String> {
    let mut c = IndexedCanvas::new(EXP_W, EXP_H, pal.clone(), 0)?;
    let t = frame_idx as f32 / (total - 1) as f32; // 0..=1 across 16 key frames
    let cx0 = 56.0;

    // Persistent ground scorch mark
    if frame_idx >= 1 {
        let scorch_w = lerp(14.0, 34.0, smoothstep(0.0, 0.30, t));
        let scorch_h = if frame_idx <= 4 { 3.6 } else { 2.4 };
        if frame_idx <= 13 {
            fill_ellipse_idx(&mut c, cx0, EXP_GROUND_Y + 1.0, scorch_w, scorch_h, 14);
            fill_ellipse_idx(&mut c, cx0, EXP_GROUND_Y + 1.0, scorch_w * 0.62, scorch_h * 0.6, 12);
        } else {
            stroke_ellipse_checker(&mut c, cx0, EXP_GROUND_Y + 1.0, scorch_w * 0.85, 2.0, 2.0, 14, frame_idx as i32, true);
            fill_ellipse_idx(&mut c, cx0, EXP_GROUND_Y + 1.0, scorch_w * 0.42, 1.3, 12);
        }
    }

    // F01: Blinding Ignition Flash — razor arcade snap!
    if frame_idx == 0 {
        let cy = 80.0;
        fill_ellipse_idx(&mut c, cx0, EXP_GROUND_Y, 26.0, 3.2, 3);
        fill_ellipse_idx(&mut c, cx0, EXP_GROUND_Y, 17.0, 2.1, 2);
        let spikes = [
            (-PI * 0.50, 31.0, 5.0),
            (-PI * 0.72, 24.0, 4.0),
            (-PI * 0.28, 28.0, 4.4),
            (-PI * 0.90, 21.0, 3.2),
            (-PI * 0.10, 23.0, 3.5),
            (-PI * 0.61, 20.0, 3.2),
            (-PI * 0.39, 21.0, 3.2),
        ];
        for &(ang, len, hw) in &spikes {
            draw_spike(&mut c, cx0, cy, ang, len + 2.5, hw + 1.2, 5.0, 4);
            draw_spike(&mut c, cx0, cy, ang, len, hw, 4.0, 2);
        }
        fill_ellipse_idx(&mut c, cx0, cy, 14.5, 11.5, 2);
        fill_ellipse_idx(&mut c, cx0, cy, 10.0, 8.2, 1);
        draw_line(&mut c, 24, 80, 88, 80, 1);
        draw_line(&mut c, 56, 44, 56, 89, 1);
        for &(dx, dy, col) in &[(-20, -16, 13), (23, -19, 14), (-28, -5, 7), (27, -9, 13), (12, -33, 2), (-11, -30, 3)] {
            fill_rect(&mut c, (cx0 as i32) + dx, (cy as i32) + dy, 2, 2, col);
        }
        return Ok(c);
    }

    // Ground shockwave ellipse ring (F02–F05, checkerboard Neo Geo flicker!)
    if (1..=4).contains(&frame_idx) {
        let rt = (frame_idx - 1) as f32 / 3.0;
        let rx = lerp(26.0, 50.0, rt);
        let ry = lerp(4.2, 8.0, rt);
        let col = if frame_idx <= 2 { 2 } else { 7 };
        stroke_ellipse_checker(&mut c, cx0, EXP_GROUND_Y, rx, ry, 2.3 - rt * 0.8, col, frame_idx as i32, frame_idx >= 2);
    }

    // Evaluate live fire pockets
    let pockets = explosion_fire_pockets();
    let mut live_fires = Vec::new();
    for fp in &pockets {
        let lt = (t - fp.delay) / fp.life;
        if lt < 0.0 || lt > 1.0 {
            continue;
        }
        let u = lt.clamp(0.0, 1.0);
        let move_e = 1.0 - (1.0 - u).powf(2.65);
        let r_e = if u < 0.16 {
            (u / 0.16).powf(0.40)
        } else {
            lerp(1.08, 0.22, ((u - 0.16) / 0.84).powf(1.22))
        };
        live_fires.push(LiveFire {
            cx: fp.x0 + fp.vx * move_e,
            cy: (fp.y0 + fp.vy * move_e).min(EXP_GROUND_Y - 3.5),
            r: fp.r_max * r_e,
            heat_bias: fp.heat_bias,
            seed: fp.seed,
            squash_y: fp.squash_y,
        });
    }
    let global_fire_heat = 1.0 - smoothstep(0.08, 0.62, t);
    let puffs = explosion_smoke_puffs();

    // ── Pass 1: Layer 0 rear smoke column (establishes dramatic notched silhouette!) ──
    for pf in puffs.iter().filter(|p| p.layer == 0) {
        paint_smoke_puff(&mut c, pf, t, frame_idx, &live_fires, global_fire_heat);
    }

    // ── Pass 2: UNIFIED temperature-banded fire pockets + swept curved jets (ZERO tentacle seams!) ──
    if global_fire_heat > 0.04 && !live_fires.is_empty() {
        let core_x = 55.0;
        let core_y = lerp(77.0, 62.0, t);
        let jets = live_flame_jets(frame_idx);
        for y in 0..EXP_GROUND_Y as i32 + 1 {
            for x in 0..EXP_W as i32 {
                let fx = x as f32 + 0.5;
                let fy = y as f32 + 0.5;
                let mut d_fire = 999.0f32;
                let mut local_heat = 0.0f32;
                for lf in &live_fires {
                    let dx = fx - lf.cx;
                    let dy = (fy - lf.cy) / lf.squash_y;
                    let raw_r = (dx * dx + dy * dy).sqrt();
                    let ang = dy.atan2(dx);
                    let scallop = (ang * 5.0 + lf.seed as f32 * 0.6 + t * 2.4).sin() * 0.12
                        + (ang * 3.0 - lf.seed as f32 * 0.4).cos() * 0.07;
                    let r_eff = lf.r * (1.0 + scallop);
                    let d = raw_r - r_eff;
                    if d < d_fire {
                        let rad = clamp01(1.0 - raw_r / r_eff.max(1.0));
                        local_heat = (rad * 0.92 + lf.heat_bias).max(local_heat * 0.72);
                    }
                    d_fire = smin(d_fire, d, 3.6);
                }
                // Merge swept curved directional jets seamlessly into the exact same SDF + heat field!
                for jt in &jets {
                    let (dj, hj) = flame_tongue_sdf(
                        fx, fy, jt.x0, jt.y0, jt.ang, jt.len, jt.base_w, jt.curl, jt.u, frame_idx,
                    );
                    if dj < 4.5 {
                        d_fire = smin(d_fire, dj, 4.2);
                        local_heat = local_heat.max(hj * 0.98);
                    }
                }
                if d_fire > 0.0 {
                    continue;
                }
                let n = fbm2(fx * 0.09 + t * 1.1, fy * 0.09 + t * 1.8, 555);
                let dist_c = ((fx - core_x).powi(2) + (fy - core_y).powi(2)).sqrt();
                let core_glow = clamp01(1.0 - dist_c / lerp(42.0, 20.0, t));
                let temp = local_heat * 0.62 * (0.46 + global_fire_heat * 0.75)
                    + core_glow * 0.36 * global_fire_heat
                    + (n - 0.5) * 0.24;

                // Solid chunky SNK cel fire bands — unified across core AND directional jets!
                let col = if frame_idx <= 2 && temp > 0.68 {
                    1 // Blinding white flash core + hot jet veins (F02–F03)
                } else if (frame_idx <= 5 && temp > 0.56) || temp > 0.70 {
                    2 // Hot lemon yellow
                } else if temp > 0.43 {
                    3 // Gold-orange
                } else if temp > 0.29 {
                    4 // Fierce vermilion
                } else if temp > 0.18 {
                    5 // Deep crimson
                } else {
                    6 // Dark maroon ember
                };
                c.set_pixel(x, y, col);
            }
        }
    }

    // ── Pass 3: Layer 1 midground rolling shoulders & chimney puffs ──
    for pf in puffs.iter().filter(|p| p.layer == 1) {
        paint_smoke_puff(&mut c, pf, t, frame_idx, &live_fires, global_fire_heat);
    }

    // ── Pass 4: Layer 2 foreground sculpted billows & detached curls (overlap fire cracks!) ──
    for pf in puffs.iter().filter(|p| p.layer == 2) {
        paint_smoke_puff(&mut c, pf, t, frame_idx, &live_fires, global_fire_heat);
    }

    // ── Pass 5: Layer 3 multi-puff sandstone ground dust vortex (sweeps & curls up!) ──
    for pf in puffs.iter().filter(|p| p.layer == 3) {
        paint_smoke_puff(&mut c, pf, t, frame_idx, &live_fires, global_fire_heat);
    }

    // Selective dark comic outline on outer silhouette of cool smoke & dust (NOT on bright fire tips!)
    apply_sel_out_if(&mut c, 12, 0, |v| matches!(v, 6..=11 | 13..=15));

    // Ballistic rock/metal shrapnel + cooling ember arcs with velocity streaks
    let debris: [(f32, f32, f32, f32, u8, bool); 12] = [
        (52.0, 72.0, -34.0, -64.0, 13, false),
        (60.0, 70.0,  38.0, -72.0, 14, false),
        (47.0, 74.0, -45.0, -44.0,  7, false),
        (65.0, 73.0,  47.0, -48.0, 13, false),
        (56.0, 68.0,  11.0, -80.0, 14, false),
        (51.0, 66.0, -18.0, -56.0,  2, true),
        (61.0, 67.0,  26.0, -60.0,  3, true),
        (67.0, 71.0,  34.0, -38.0,  2, true),
        (44.0, 69.0, -28.0, -48.0,  3, true),
        (58.0, 61.0,   4.0, -54.0,  4, true),
        (72.0, 65.0,  39.0, -29.0,  2, true),
        (40.0, 62.0, -33.0, -35.0,  4, true),
    ];
    for (i, &(x0, y0, vx, vy, col, is_ember)) in debris.iter().enumerate() {
        let dt = t * 1.18;
        let gx = x0 + vx * dt;
        let gy = (y0 + vy * dt + 52.0 * dt * dt).min(EXP_GROUND_Y + 2.0);
        if is_ember {
            if frame_idx >= 13 && (i + frame_idx) % 2 == 0 {
                continue;
            }
            if gy >= EXP_GROUND_Y + 1.0 {
                continue;
            }
            let ec = if frame_idx <= 3 {
                1
            } else if frame_idx <= 6 {
                2
            } else if frame_idx <= 9 {
                col.max(3)
            } else {
                5
            };
            let px = gx.round() as i32;
            let py = gy.round() as i32;
            c.set_pixel(px, py, ec);
            if frame_idx <= 8 {
                let tx = (gx - vx * 0.04).round() as i32;
                let ty = (gy - (vy + 104.0 * dt) * 0.04).round() as i32;
                c.set_pixel(tx, ty, ec.saturating_add(1).min(6));
            }
        } else if frame_idx <= 12 {
            let px = gx.round() as i32;
            let py = gy.round() as i32;
            fill_rect(&mut c, px, py, 2, 2, col);
            c.set_pixel(px + 1, py + 1, 12);
        }
    }

    // Late drifting curled ash wisps (F13–F16)
    if frame_idx >= 12 {
        for &(ax, ay, phase) in &[(40, 32, 0), (68, 26, 1), (54, 18, 0), (77, 42, 1), (32, 48, 0), (50, 42, 1)] {
            if (frame_idx + phase) % 2 == 0 {
                let lift = (frame_idx - 11) as i32 * 3;
                c.set_pixel(ax, ay - lift, if frame_idx >= 14 { 10 } else { 8 });
            }
        }
    }

    c.validate_palette_lock()?;
    Ok(c)
}

fn build_explosion_stage_bg(pal: &Palette) -> Result<IndexedCanvas, String> {
    let mut bg = IndexedCanvas::new(EXP_W, EXP_H, pal.clone(), 0)?;
    // Subtle dark arcade floor & perspective grid (reuses #110c17 and #2f2838!)
    fill_rect(&mut bg, 0, EXP_GROUND_Y as i32, EXP_W as i32, (EXP_H as i32) - (EXP_GROUND_Y as i32), 12);
    draw_line(&mut bg, 0, EXP_GROUND_Y as i32, EXP_W as i32 - 1, EXP_GROUND_Y as i32, 11);
    for i in 0..=7 {
        let bx = (i * 16) as i32;
        draw_line(&mut bg, 56 + (bx - 56) / 2, EXP_GROUND_Y as i32 + 1, bx, EXP_H as i32 - 1, 11);
    }
    draw_line(&mut bg, 0, EXP_GROUND_Y as i32 + 7, EXP_W as i32 - 1, EXP_GROUND_Y as i32 + 7, 11);
    Ok(bg)
}

// ===========================================================================
// STAGE 2: KOF / Garou Hitspark & Palette Swap (64x64, 6 key frames, 15+1 colors)
// ===========================================================================

const HS_W: u32 = 64;
const HS_H: u32 = 64;

// Semantic 16-entry palette layout: IDENTICAL pixel indices drive HIT, GUARD, and MAX!
const HS_HIT_HEX: [&str; 16] = [
    "#000000", // 0: transparent
    "#fffef5", // 1: core blinding white
    "#fff36b", // 2: inner flash
    "#ffad21", // 3: primary bright
    "#e84d1a", // 4: primary mid
    "#9c1428", // 5: secondary deep
    "#470a1c", // 6: dark accent / outline
    "#ffe05c", // 7: outer shard hot
    "#c93224", // 8: outer shard dark
    "#fff1a6", // 9: shock ring bright
    "#f27929", // 10: shock ring mid
    "#ffffff", // 11: piercing needle bright
    "#ff8c29", // 12: piercing needle dark
    "#191b26", // 13: dark stage sky (opaque slot used only for stage GIF bg)
    "#2c2838", // 14: dark stage grid line
    "#120d17", // 15: deep ink
];

const HS_GUARD_HEX: [&str; 16] = [
    "#000000", // 0: transparent
    "#ffffff", // 1
    "#d6f9ff", // 2
    "#57d7ff", // 3
    "#227bff", // 4
    "#1c3296", // 5
    "#0f133b", // 6
    "#9eeeff", // 7
    "#2659d9", // 8
    "#e0fbff", // 9
    "#3aa8ff", // 10
    "#ffffff", // 11
    "#47b8ff", // 12
    "#131926", // 13
    "#233044", // 14
    "#0a0e1a", // 15
];

const HS_MAX_HEX: [&str; 16] = [
    "#000000", // 0: transparent
    "#ffffff", // 1
    "#ffddff", // 2
    "#ff52d9", // 3
    "#9e2cff", // 4
    "#47148f", // 5
    "#1e093d", // 6
    "#73fff5", // 7: electric cyan secondary contrast!
    "#b024b5", // 8
    "#ffe0fa", // 9
    "#c93bff", // 10
    "#b8fff9", // 11
    "#d133ff", // 12
    "#1a1224", // 13
    "#2d2140", // 14
    "#0f0917", // 15
];

fn render_hitspark_frame(pal: &Palette, frame_idx: usize) -> Result<IndexedCanvas, String> {
    let mut c = IndexedCanvas::new(HS_W, HS_H, pal.clone(), 0)?;
    let cx = 32.0;
    let cy = 32.0;

    // Asymmetric hand-crafted spike angles (iconic KOF tilted diagonal strike!)
    let spikes: [(f32, f32, f32); 8] = [
        (-0.34, 28.0, 4.6), // main slash axis NE
        (PI - 0.34, 25.0, 4.2), // main slash axis SW
        (1.22, 20.0, 3.4),
        (-1.92, 18.0, 3.1),
        (0.45, 16.0, 2.5),
        (-2.68, 15.0, 2.4),
        (2.10, 13.0, 2.0),
        (-1.05, 14.0, 2.1),
    ];

    match frame_idx {
        // F01: 1-frame ignition cross flash
        0 => {
            stroke_ellipse_checker(&mut c, cx, cy, 8.0, 8.0, 2.0, 10, 0, false);
            for (i, &(ang, len, hw)) in spikes.iter().take(4).enumerate() {
                let s = if i < 2 { 0.80 } else { 0.52 };
                draw_spike(&mut c, cx, cy, ang, len * s, hw * 0.9, 3.0, 4);
                draw_spike(&mut c, cx, cy, ang, len * s * 0.8, hw * 0.65, 2.0, 2);
            }
            fill_ellipse_idx(&mut c, cx, cy, 6.5, 6.5, 2);
            fill_ellipse_idx(&mut c, cx, cy, 4.2, 4.2, 1);
            draw_line(&mut c, 6, 40, 58, 24, 11);
        }
        // F02: Peak explosive star (Hitstop hold frame!)
        1 => {
            // Outer shock ring beginning to swell
            stroke_ellipse_checker(&mut c, cx, cy, 17.5, 14.5, 2.4, 5, 0, false);
            stroke_ellipse_checker(&mut c, cx, cy, 16.0, 13.5, 1.5, 9, 0, false);
            // Outer piercing needles drawn BEHIND blinding white core!
            draw_streak(&mut c, 2.0, 43.0, 62.0, 21.0, 0.6, 0.6, 11);
            draw_streak(&mut c, 12.0, 12.0, 52.0, 52.0, 0.4, 0.4, 12);
            // Outer saturated star body
            for &(ang, len, hw) in &spikes {
                draw_spike(&mut c, cx, cy, ang, len, hw + 1.0, 4.0, 5);
                draw_spike(&mut c, cx, cy, ang, len * 0.92, hw, 3.5, 4);
                draw_spike(&mut c, cx, cy, ang, len * 0.72, hw * 0.68, 2.5, 2);
            }
            fill_ellipse_idx(&mut c, cx, cy, 10.0, 9.0, 3);
            fill_ellipse_idx(&mut c, cx, cy, 7.6, 6.8, 2);
            fill_ellipse_idx(&mut c, cx, cy, 5.2, 4.8, 1);
            apply_sel_out_if(&mut c, 6, 0, |v| v == 4 || v == 5);
        }
        // F03: Iconic hollow-center split! (Center opens up!)
        2 => {
            // Expanding elliptical ring (cracked at top-right & bottom-left)
            for y in 0..HS_H as i32 {
                for x in 0..HS_W as i32 {
                    let dx = (x as f32 + 0.5 - cx) / 23.0;
                    let dy = (y as f32 + 0.5 - cy) / 18.5;
                    let r = (dx * dx + dy * dy).sqrt();
                    let ang = dy.atan2(dx);
                    // Break gap along diagonal so ring bursts into kinetic crescents
                    let gap = ((ang + 0.4).sin()).abs() < 0.22;
                    if !gap && r <= 1.0 && r >= 0.80 {
                        let col = if r > 0.93 {
                            5
                        } else if r > 0.86 {
                            10
                        } else {
                            9
                        };
                        c.set_pixel(x, y, col);
                    }
                }
            }
            // Detached outward-flying sharp wedges
            for (i, &(ang, len, hw)) in spikes.iter().enumerate() {
                let dist = if i < 2 { 13.0 } else { 11.0 };
                let ox = cx + ang.cos() * dist;
                let oy = cy + ang.sin() * dist;
                let l = len * if i < 2 { 0.65 } else { 0.52 };
                draw_spike(&mut c, ox, oy, ang, l, hw * 0.72, 2.5, 4);
                draw_spike(&mut c, ox + ang.cos() * 1.5, oy + ang.sin() * 1.5, ang, l * 0.68, hw * 0.45, 1.5, 2);
            }
            // Hollow inner diamond edge (NOT filled — iconic Garou/KOF punch!)
            for y in 0..HS_H as i32 {
                for x in 0..HS_W as i32 {
                    let dx = (x as f32 + 0.5 - cx).abs();
                    let dy = (y as f32 + 0.5 - cy).abs();
                    let md = dx * 0.82 + dy;
                    if md >= 5.2 && md <= 8.4 {
                        c.set_pixel(x, y, if md < 6.7 { 1 } else { 3 });
                    }
                }
            }
            // Tiny flying corner streaks
            for &(ang, d0, d1) in &[(-0.34f32, 16.0, 29.0), (PI - 0.34, 16.0, 29.0), (1.22, 14.0, 24.0), (-1.92, 14.0, 24.0)] {
                draw_streak(
                    &mut c,
                    cx + ang.cos() * d0,
                    cy + ang.sin() * d0,
                    cx + ang.cos() * d1,
                    cy + ang.sin() * d1,
                    1.1,
                    0.2,
                    11,
                );
            }
        }
        // F04: Ring shatters into boomerang shards + wedges cool down
        3 => {
            for (i, &(ang, len, hw)) in spikes.iter().enumerate() {
                let dist = if i < 2 { 20.0 } else { 17.5 };
                let ox = cx + ang.cos() * dist;
                let oy = cy + ang.sin() * dist;
                let col_outer = if i % 2 == 0 { 8 } else { 5 };
                let col_inner = if i < 2 { 7 } else { 3 };
                draw_spike(&mut c, ox, oy, ang, len * 0.42, hw * 0.5, 1.5, col_outer);
                draw_spike(&mut c, ox, oy, ang, len * 0.28, hw * 0.3, 1.0, col_inner);
            }
            // Clean broken crescent shockwave arcs (solid heads, checkerboard tails!)
            for y in 0..HS_H as i32 {
                for x in 0..HS_W as i32 {
                    let dx = (x as f32 + 0.5 - cx) / 27.0;
                    let dy = (y as f32 + 0.5 - cy) / 22.0;
                    let r = (dx * dx + dy * dy).sqrt();
                    let ang = dy.atan2(dx);
                    let arc_pos = if ang > 0.15 && ang < 1.05 {
                        Some((ang - 0.15) / 0.90)
                    } else if ang > 2.0 && ang < 2.85 {
                        Some((ang - 2.0) / 0.85)
                    } else if ang < -0.6 && ang > -1.45 {
                        Some((ang + 1.45) / 0.85)
                    } else if ang < -2.1 && ang > -2.85 {
                        Some((ang + 2.85) / 0.75)
                    } else {
                        None
                    };
                    if let Some(p) = arc_pos {
                        let solid_head = p > 0.35 && p < 0.78;
                        let checker_tail = (x + y).rem_euclid(2) == 0;
                        if r <= 1.0 && r >= 0.86 && (solid_head || checker_tail) {
                            c.set_pixel(x, y, if p > 0.48 && p < 0.68 { 9 } else { 10 });
                        }
                    }
                }
            }
            // Flickering fading cross inside center
            if (frame_idx % 2) == 1 {
                draw_spark_cross(&mut c, 32, 32, 3, 1, 2, 4);
            }
        }
        // F05: Residual fast streaks & diamond sparks (flicker polarity!)
        4 => {
            for (i, &(ang, _, _)) in spikes.iter().enumerate() {
                if i % 2 == 1 {
                    continue;
                }
                let d0 = 21.0;
                let d1 = 29.0;
                draw_streak(
                    &mut c,
                    cx + ang.cos() * d0,
                    cy + ang.sin() * d0,
                    cx + ang.cos() * d1,
                    cy + ang.sin() * d1,
                    0.8,
                    0.1,
                    if i == 0 { 7 } else { 12 },
                );
            }
            for &(sx, sy, col) in &[(13, 18, 7u8), (51, 14, 11), (12, 47, 8), (50, 46, 12), (32, 7, 10), (31, 56, 5)] {
                draw_spark_cross(&mut c, sx, sy, 2, 0, col, 5);
            }
        }
        // F06: Final Neo Geo flicker flecks
        _ => {
            for &(sx, sy, col) in &[(9, 14, 8u8), (55, 11, 5), (8, 50, 6), (54, 49, 8)] {
                c.set_pixel(sx, sy, col);
                c.set_pixel(sx + 1, sy, 6);
            }
            // Tiny lingering ember dot at center
            c.set_pixel(32, 32, 5);
        }
    }

    c.validate_palette_lock()?;
    Ok(c)
}

fn build_hitspark_stage_bg(pal: &Palette) -> Result<IndexedCanvas, String> {
    // Uses indices 13 (dark slate) and 14 (grid line) inside the exact 16-color palette!
    let mut bg = IndexedCanvas::new(HS_W, HS_H, pal.clone(), 13)?;
    for x in (0..HS_W as i32).step_by(16) {
        draw_line(&mut bg, x, 0, x, HS_H as i32 - 1, 14);
    }
    for y in (0..HS_H as i32).step_by(16) {
        draw_line(&mut bg, 0, y, HS_W as i32 - 1, y, 14);
    }
    // Crosshair contact marker at center
    draw_circle(&mut bg, 32, 32, 1, 14);
    Ok(bg)
}

// ===========================================================================
// STAGE 3: Last Blade / Samurai Shodown Slash Smear & BG Dim (160x112, 12 frames)
// ===========================================================================

const SL_W: u32 = 160;
const SL_H: u32 = 112;

// Moon-Blade Cyan (月華・蒼刃) — strict 16-color palette combining Neo Geo BG Dim + Fighter + Slash VFX!
const SL_CYAN_SCENE_HEX: [&str; 16] = [
    "#181f30", // 0: transparent in sprite sheet / dojo upper sky (normal)
    "#0f1320", // 1: dojo floor & pillar shadow (normal) / dimmed sky
    "#070912", // 2: deep BG dim / night void
    "#29344c", // 3: dojo moonlit wall band (normal)
    "#141b2b", // 4: dojo wall band (dimmed)
    "#0a0d17", // 5: dojo deepest ink / fighter silhouette
    "#2d3952", // 6: fighter cloak rim / lit edge
    "#fffef8", // 7: razor white leading slash core
    "#c9fbff", // 8: icy flash highlight
    "#47d8ff", // 9: primary blade cyan
    "#1c7dff", // 10: deep trailing azure
    "#1c368f", // 11: dark indigo tail / shadow
    "#ffe878", // 12: blade glint & target impact spark core
    "#ff8c2e", // 13: impact spark rim / warm ember contrast
    "#d4e8ff", // 14: speed-line / moon rim accent
    "#0e1326", // 15: slash outer dark ink
];

// Crimson Flame (侍魂・紅蓮) — IDENTICAL pixel indices, instant Neo Geo palette swap!
const SL_CRIMSON_SCENE_HEX: [&str; 16] = [
    "#22151e", // 0
    "#140b12", // 1
    "#08040a", // 2
    "#3a242c", // 3
    "#1f1119", // 4
    "#0d060b", // 5
    "#4a2b35", // 6
    "#fffdf0", // 7
    "#ffea70", // 8
    "#ff5c24", // 9
    "#c91a2e", // 10
    "#5c0d24", // 11
    "#fff9d6", // 12
    "#ffaa2b", // 13
    "#ffd9c4", // 14
    "#17060d", // 15
];

// Build dojo backdrop at dim_level: 0 = normal, 1 = checkerboard dim, 2 = radial Super Dim.
// Using an authentic Neo Geo radial spotlight + halftone shutter dim keeps every single
// GIF frame transition under 50% pixel delta while delivering maximum slash drama!
fn build_slash_bg(pal: &Palette, dim_level: u8) -> Result<IndexedCanvas, String> {
    let mut bg = IndexedCanvas::new(SL_W, SL_H, pal.clone(), 0)?;

    // Horizon misty shoji screen band (y: 58..82)
    fill_rect(&mut bg, 0, 58, SL_W as i32, 24, 3);
    for x in (8..SL_W as i32).step_by(18) {
        draw_line(&mut bg, x, 58, x, 82, 5);
    }
    draw_line(&mut bg, 0, 58, SL_W as i32 - 1, 58, 5);
    draw_line(&mut bg, 0, 70, SL_W as i32 - 1, 70, 5);

    // Classic glowing full moon with mist band slicing across lower third
    fill_circle(&mut bg, 118, 33, 14, 14);
    fill_circle(&mut bg, 118, 33, 12, 8);
    // Thin horizon cloud band drifting across moon
    fill_rect(&mut bg, 101, 38, 36, 2, 0);
    fill_rect(&mut bg, 106, 40, 26, 2, 3);

    // Ground wooden dojo floor (y: 82..112)
    fill_rect(&mut bg, 0, 82, SL_W as i32, 30, 1);
    draw_line(&mut bg, 0, 82, SL_W as i32 - 1, 82, 3);
    for x in (0..SL_W as i32).step_by(24) {
        draw_line(&mut bg, 80 + (x - 80) * 3 / 5, 83, x, 111, 5);
    }
    draw_line(&mut bg, 0, 92, SL_W as i32 - 1, 92, 5);
    draw_line(&mut bg, 0, 103, SL_W as i32 - 1, 103, 5);

    // Authentic Neo Geo radial halftone shutter dim (spotlight stays around swordsman & blade!)
    if dim_level >= 1 {
        for y in 0..82 {
            for x in 0..SL_W as i32 {
                let dx = (x as f32 + 0.5 - 88.0) / 72.0;
                let dy = (y as f32 + 0.5 - 56.0) / 48.0;
                let r = (dx * dx + dy * dy).sqrt();
                let checker = (x + y).rem_euclid(2) == 0;
                if dim_level == 1 {
                    // Checkerboard half-dim over moon & outer sky (~30% delta!)
                    if r > 0.62 && checker {
                        bg.set_pixel(x, y, 2);
                    } else if r > 0.35 && checker && bg.get_pixel(x, y) == Some(8) {
                        bg.set_pixel(x, y, 3);
                    }
                } else {
                    // Deep dramatic outer void + halftone transition halo around slash arc!
                    if r > 0.96 {
                        bg.set_pixel(x, y, 5);
                    } else if r > 0.72 {
                        bg.set_pixel(x, y, 2);
                    } else if r > 0.50 && checker {
                        bg.set_pixel(x, y, 4);
                    }
                }
            }
        }
    }

    Ok(bg)
}

/// Authored Codex 내려베기 (Downward Slash) motion curve from `tools/slash_keys.json` (lines 2–13).
/// `[ticks, dx, lean_deg, drop_px, wind, sword_deg]` — total 32 ticks @ 60Hz (50Hz GIF preview).
const SL_CURVE: [(usize, i32, i32, i32, i32, f32); 12] = [
    (5, -10,   0,  0,   0,  -43.0), // F01: 준비 대기 (5t)
    (3, -11,  -9,  4,  12,  -62.0), // F02: 당김 1 (3t)
    (3, -12, -17,  8,  18, -105.0), // F03: 당김 2 (3t)
    (5, -12, -22, 10,  24, -147.0), // F04: 최고 정점 홀드 (5t 압축!)
    (2, -11, -20, 12,  29, -153.0), // F05: 오버슈트 전환 (2t, 암전 Lv.1)
    (1,  -7,  -3, 10,  47, -126.0), // F06: 가속 1 (1t, +47°/t)
    (1,  -1,  18,  9,  78,  -79.0), // F07: 가속 2 (1t, +62°/t)
    (1,   5,  36, 15, 123,  -17.0), // F08: 가속 3 최고속 (1t, +42°/t)
    (3,   8,  48, 22, 152,   25.0), // F09: 타격 유지 1 (3t, Δ=0° 고정)
    (2,   8,  48, 22, 152,   25.0), // F10: 타격 유지 2 (2t, Δ=0° 고정)
    (3,   8,  50, 24, 120,   29.0), // F11: 잔심 오버슈트 (3t, +4°)
    (3,   6,  41, 20,  81,   28.0), // F12: 회수 정착 (3t)
];

/// Compute swordsman hand/tip coordinates directly from `SL_CURVE` so the glint & arc lock together.
fn slash_actor_geom(frame_idx: usize) -> (i32, i32, i32, i32, f32, f32, f32, f32) {
    let (_t, dx, lean, drop, wind, deg) = SL_CURVE[frame_idx];
    let body_x = 64 + dx;
    let foot_y = 87;
    let lean_dx = (lean as f32 * 0.22).round() as i32;
    let hip_x = body_x + lean_dx / 2;
    let hip_y = foot_y - 11 + (drop as f32 * 0.14).round() as i32;
    let sh_x = hip_x + lean_dx;
    let sh_y = hip_y - 11;
    let ang = deg.to_radians();
    // Arm reaches behind head during coil, drives forward during strike/hold!
    let arm_x = if deg < -90.0 { -5.0 } else if deg < 0.0 { 4.0 } else { 8.0 };
    let arm_y = if deg < -90.0 { -3.0 } else if deg < 0.0 { 1.0 } else { 4.0 };
    let hand_x = sh_x as f32 + arm_x;
    let hand_y = sh_y as f32 + arm_y;
    let blade_len = 29.0 + (wind as f32 / 152.0) * 5.0;
    let tip_x = hand_x + ang.cos() * blade_len;
    let tip_y = hand_y + ang.sin() * blade_len;
    (body_x, hip_x, hip_y, sh_x, hand_x, hand_y, tip_x, tip_y)
}

/// Iconic compact swordsman silhouette driven by the exact Codex `SL_CURVE` motion curve.
/// F09 and F10 render mathematically identical body and blade pixels (locked impact hold!).
fn render_slash_actor(pal: &Palette, frame_idx: usize) -> Result<IndexedCanvas, String> {
    let mut c = IndexedCanvas::new(SL_W, SL_H, pal.clone(), 0)?;
    let (_ticks, _dx, lean, _drop, wind, deg) = SL_CURVE[frame_idx];
    let (body_x, hip_x, hip_y, sh_x, hand_x, hand_y, tip_x, tip_y) = slash_actor_geom(frame_idx);
    let foot_y = 87;
    let sh_y = hip_y - 11;
    // Contact shadow anchored beneath feet
    fill_ellipse_idx(&mut c, body_x as f32 + 2.0, foot_y as f32 + 1.0, 13.0, 2.5, 5);

    // Wide samurai stance locked to ground line
    let back_foot_x = body_x - if lean > 20 { 12 } else { 9 };
    let front_foot_x = body_x + if lean > 20 { 14 } else { 8 };
    fill_polygon(
        &mut c,
        &[
            (hip_x - 5, hip_y),
            (hip_x + 5, hip_y),
            (front_foot_x + 3, foot_y),
            (front_foot_x - 4, foot_y),
            (hip_x, hip_y + 5),
            (back_foot_x + 4, foot_y),
            (back_foot_x - 3, foot_y),
        ],
        5,
    );
    // Haori cloak tail follows `wind` (identical between F09 & F10 since wind=152 on both!)
    let tail_pull = -8 - (wind * 15 / 152);
    fill_polygon(
        &mut c,
        &[
            (hip_x - 4, hip_y - 7),
            (hip_x + 2, hip_y - 4),
            (hip_x + tail_pull + 2, hip_y + 5),
            (hip_x + tail_pull - 4, hip_y + 2),
        ],
        5,
    );
    // Torso
    fill_polygon(
        &mut c,
        &[(hip_x - 5, hip_y), (hip_x + 5, hip_y), (sh_x + 5, sh_y), (sh_x - 5, sh_y)],
        5,
    );
    // Cloak shoulder rim highlight (reads clearly against dark BG!)
    draw_line(&mut c, sh_x - 4, sh_y, sh_x + 4, sh_y, 6);
    draw_line(&mut c, hip_x + tail_pull - 3, hip_y + 2, sh_x - 4, sh_y, 6);
    // Head + ponytail
    fill_circle(&mut c, sh_x + 1, sh_y - 5, 4, 5);
    draw_line(&mut c, sh_x - 2, sh_y - 6, sh_x - 10, sh_y - if lean > 15 { 4 } else { 8 }, 5);
    draw_line(&mut c, sh_x, sh_y - 9, sh_x + 4, sh_y - 7, 6);
    // Headband tail catching slash light during snap & locked impact hold (no flicker between F09/F10!)
    let hb_col = if (5..=9).contains(&frame_idx) { 9 } else { 6 };
    let hb_dy = if (5..=9).contains(&frame_idx) { 0 } else if lean < -10 { -2 } else { 1 };
    draw_line(&mut c, sh_x - 3, sh_y - 6, sh_x - 12, sh_y - 5 + hb_dy, hb_col);

    // Katana blade locked cleanly to `SL_CURVE` sword angle
    draw_streak(&mut c, hand_x, hand_y, tip_x, tip_y, 1.1, 0.3, if deg <= 25.0 && frame_idx >= 4 { 7 } else { 14 });
    c.set_pixel(hand_x.round() as i32, hand_y.round() as i32, 12);

    // Ground lunge dust kick behind front foot during snap/impact hold (static across F09 & F10!)
    if (7..=10).contains(&frame_idx) {
        let off = if frame_idx <= 8 { 0 } else { 4 };
        fill_ellipse_idx(&mut c, (body_x - 16 - off) as f32, foot_y as f32 - 1.0, 5.5, 2.1, 6);
        fill_ellipse_idx(&mut c, (body_x - 11 - off) as f32, foot_y as f32 - 3.0, 2.8, 1.9, 14);
    }

    Ok(c)
}

/// Evaluate sweeping Neo Geo crescent slash smear ribbon synchronized to `SL_CURVE`.
fn render_slash_vfx_frame(pal: &Palette, frame_idx: usize) -> Result<IndexedCanvas, String> {
    let mut c = IndexedCanvas::new(SL_W, SL_H, pal.clone(), 0)?;
    let (_bx, _hx, _hy, _sx, _hand_x, _hand_y, tip_x, tip_y) = slash_actor_geom(frame_idx);

    // Center & elliptical arc path sweeping cleanly across Upper-Left -> Right -> Lower-Right
    let arc_cx = 74.0f32;
    let arc_cy = 58.0f32;
    let arc_rx = 66.0f32;
    let arc_ry = 44.0f32;

    // F01–F03: Subtle coiled anticipation charge sparks at live sword tip
    if frame_idx == 2 {
        draw_spark_cross(&mut c, tip_x.round() as i32, tip_y.round() as i32, 3, 1, 12, 13);
        return Ok(c);
    }
    if frame_idx <= 1 {
        return Ok(c);
    }
    // F04 (5t Anticipation Hold!): Bold SNK glint star frozen at raised blade tip!
    if frame_idx == 3 {
        let gx = tip_x.round() as i32;
        let gy = tip_y.round() as i32;
        draw_spark_cross(&mut c, gx, gy, 9, 4, 12, 13);
        draw_spark_cross(&mut c, gx, gy, 5, 2, 7, 12);
        return Ok(c);
    }
    // F05 (2t Overshoot -153°): Compressed sharp whip glint + trail back toward F04 apex
    if frame_idx == 4 {
        let gx = tip_x.round() as i32;
        let gy = tip_y.round() as i32;
        draw_spark_cross(&mut c, gx, gy, 5, 2, 7, 9);
        draw_streak(&mut c, tip_x, tip_y, tip_x + 13.0, tip_y - 5.0, 1.3, 0.2, 8);
        return Ok(c);
    }

    // F06–F08 (1t, 1t, 1t explosive snap!) -> F09–F10 (locked 5t hold while ribbon splits!) -> F11–F12 (erode & fade!)
    let (a_start, a_end, max_w, erosion, white_ratio, split_ribbons) = match frame_idx {
        5 => (-2.68, -1.35, 11.0, 0.00, 0.58, false), // F06: 1t +47°/t whip launch
        6 => (-2.64, -0.45, 18.0, 0.00, 0.48, false), // F07: 1t +62°/t peak angular velocity!
        7 => (-2.55,  0.40, 23.0, 0.00, 0.42, false), // F08: 1t +42°/t full smear slam
        8 => (-2.38,  0.48, 23.0, 0.02, 0.36, false), // F09: 3t Impact Hold 1 (locked actor!)
        9 => (-2.05,  0.53, 20.0, 0.14, 0.24, true),  // F10: 2t Impact Hold 2 (ribbon split!)
        10 => (-1.35, 0.56, 14.0, 0.38, 0.10, true),  // F11: 3t overshoot & erosion tear
        _ => (0.0,    0.0,   0.0, 1.00, 0.00, false), // F12: 3t recovery cut flicker only
    };

    if max_w > 0.1 {
        let arc_span = a_end - a_start;
        for y in 0..SL_H as i32 {
            for x in 0..SL_W as i32 {
                let dx = x as f32 + 0.5 - arc_cx;
                let dy = y as f32 + 0.5 - arc_cy;
                // Slightly tilt the ellipse diagonally for dynamic action swing!
                let rot = 0.24f32;
                let rx_p = dx * rot.cos() + dy * rot.sin();
                let ry_p = -dx * rot.sin() + dy * rot.cos();

                let ang = (ry_p / arc_ry).atan2(rx_p / arc_rx);
                if ang < a_start || ang > a_end {
                    continue;
                }
                let s = (ang - a_start) / arc_span; // 0 = trailing tail, 1 = leading blade tip
                // Normalized radial distance from arc spine (0 = outer leading edge, >0 = inward trail)
                let norm_r = ((rx_p / arc_rx).powi(2) + (ry_p / arc_ry).powi(2)).sqrt();
                let px_off = (1.0 - norm_r) * arc_rx * 0.85; // positive goes inward behind blade edge

                // Asymmetric tapered brush profile (fat toward front-middle, razor tip at s=1, shredded tail at s=0)
                let tip_taper = if s > 0.78 {
                    ((1.0 - s) / 0.22).powf(0.65)
                } else {
                    1.0
                };
                let tail_taper = s.powf(0.75);
                let local_w = max_w * tail_taper * tip_taper;
                if px_off < -1.5 || px_off > local_w {
                    continue;
                }

                // Position inside ribbon thickness: 0 = outer razor edge, 1 = trailing inside edge
                let v = (px_off + 1.5) / (local_w + 1.5).max(1.0);

                // Iconic SNK calligraphy ribbon splits! Clean negative-space cuts parallel to motion!
                if split_ribbons {
                    let cut1 = (v - 0.44).abs() < 0.055 + erosion * 0.05 && s < 0.82;
                    let cut2 = (v - 0.72).abs() < 0.045 + erosion * 0.06 && s < 0.68;
                    if cut1 || cut2 {
                        continue;
                    }
                }

                // Directional slash-hatch erosion (carves along arc flow, never muddy random dots!)
                let hatch_n = fbm2(s * 9.0 - frame_idx as f32 * 0.7, v * 4.5, 919);
                let tail_erode = (1.0 - s) * 0.65 + v * 0.55 - hatch_n * 0.42;
                if erosion > 0.0 && tail_erode < erosion * 1.15 - 0.10 {
                    continue;
                }
                if erosion > 0.12 && tail_erode < erosion * 1.24 && (x + y + frame_idx as i32).rem_euclid(2) != 0 {
                    continue;
                }

                // Strict color banding along ribbon thickness & tip distance
                let col = if v < white_ratio && s > 0.18 {
                    7 // Pure blinding white razor edge
                } else if v < white_ratio + 0.22 && s > 0.12 {
                    8 // Crisp icy highlight
                } else if v < 0.70 {
                    9 // Primary vivid blade color
                } else if v < 0.88 {
                    10 // Deep trailing azure / crimson
                } else {
                    11 // Dark indigo / wine tail
                };
                c.set_pixel(x, y, col);
            }
        }
        // Subtle dark ink rim along outer trailing edges for graphic SNK pop
        apply_sel_out_if(&mut c, 15, 0, |v| v == 10 || v == 11);
    }

    // Impact cross-flash right at the slash target (x=130, y=66) on F08–F10 (snap + locked hold)!
    if (7..=9).contains(&frame_idx) {
        let sc = if frame_idx == 7 { 0.85 } else if frame_idx == 8 { 1.05 } else { 0.72 };
        draw_spike(&mut c, 130.0, 66.0, -0.55, 22.0 * sc, 3.2 * sc, 8.0 * sc, 13);
        draw_spike(&mut c, 130.0, 66.0, -0.55, 16.0 * sc, 2.0 * sc, 6.0 * sc, 12);
        draw_spike(&mut c, 130.0, 66.0,  1.05, 15.0 * sc, 2.2 * sc, 5.0 * sc, 7);
        fill_ellipse_idx(&mut c, 130.0, 66.0, 4.5 * sc, 4.5 * sc, 7);
    }

    // Dramatic diagonal corner speed lines during the explosive 1t snap & hold (F06–F09)!
    if (5..=8).contains(&frame_idx) {
        let slines: [(i32, i32, i32, i32); 6] = [
            (4, 14, 48, 22),
            (116, 10, 158, 19),
            (2, 92, 38, 86),
            (126, 98, 158, 91),
            (84, 4, 120, 10),
            (36, 105, 76, 99),
        ];
        for (i, &(x0, y0, x1, y1)) in slines.iter().enumerate() {
            if frame_idx == 8 && i % 2 == 0 {
                continue;
            }
            draw_line(&mut c, x0, y0, x1, y1, if i % 2 == 0 { 14 } else { 9 });
        }
    }

    // Iconic Last Blade lingering suspended cut line (F09–F12), slicing through impact cross-flash (130, 66)!
    if (8..=11).contains(&frame_idx) {
        let x0 = 38;
        let y0 = 16;
        let x1 = 148;
        let y1 = 76;
        let col = match frame_idx {
            8 | 9 => 7,
            10 => 8,
            _ => 9,
        };
        let steps = 40;
        for k in 0..=steps {
            let u = k as f32 / steps as f32;
            if frame_idx >= 10 && (k + frame_idx * 3) % 4 < (frame_idx - 9) {
                continue;
            }
            if frame_idx == 11 && (u < 0.20 || u > 0.80) {
                continue;
            }
            let px = lerp(x0 as f32, x1 as f32, u).round() as i32;
            let py = lerp(y0 as f32, y1 as f32, u).round() as i32;
            c.set_pixel(px, py, col);
            if frame_idx <= 9 && u > 0.28 && u < 0.72 {
                c.set_pixel(px, py + 1, 9);
            }
        }
    }

    // Trailing slash embers/droplets peeling off tangent (F08–F12)
    let drops: [(f32, f32, f32, f32, u8); 12] = [
        (46.0, 26.0, -14.0, -8.0, 8),
        (68.0, 20.0,  -4.0, -14.0, 9),
        (98.0, 24.0,  16.0, -10.0, 12),
        (122.0, 38.0, 20.0, -6.0, 13),
        (134.0, 58.0, 18.0,  8.0, 12),
        (128.0, 78.0, 12.0, 14.0, 9),
        (106.0, 88.0, -4.0, 10.0, 8),
        (82.0, 86.0, -16.0,  4.0, 10),
        (58.0, 42.0, -12.0, -6.0, 7),
        (112.0, 54.0, 14.0, -2.0, 7),
        (140.0, 70.0, 16.0, 10.0, 13),
        (88.0, 36.0,   6.0, -12.0, 8),
    ];
    if frame_idx >= 7 {
        let dt = (frame_idx - 7) as f32 / 4.5;
        for (i, &(x0, y0, vx, vy, col)) in drops.iter().enumerate() {
            if frame_idx == 11 && (i + frame_idx) % 2 == 0 {
                continue;
            }
            let px = (x0 + vx * dt * 1.4).round() as i32;
            let py = (y0 + vy * dt * 1.2 + dt * 5.0).round() as i32;
            c.set_pixel(px, py, col);
            if frame_idx <= 9 {
                c.set_pixel(px + 1, py, if col == 7 { 8 } else { col });
            }
        }
    }

    c.validate_palette_lock()?;
    Ok(c)
}

// ===========================================================================
// Interactive Offline HTML Study Viewer (Zero-CORS RLE Index Data!)
// ===========================================================================

fn write_html_viewer(manifest_json: &str) -> Result<(), String> {
    let html = format!(
        r#"<!doctype html>
<html lang="ko">
<head>
<meta charset="utf-8">
<meta name="viewport" content="width=device-width,initial-scale=1">
<title>dotforge · SNK Neo Geo VFX Study</title>
<style>
*{{box-sizing:border-box}}
body{{margin:0;background:#0d1018;color:#eef0f5;font:14px/1.55 system-ui,-apple-system,sans-serif}}
main{{max-width:1040px;margin:0 auto;padding:18px 16px 40px}}
header{{display:flex;justify-content:space-between;align-items:flex-end;gap:12px;flex-wrap:wrap;margin-bottom:12px}}
small{{display:block;font:700 12px monospace;letter-spacing:2px;color:#ffbd59}}
h1{{margin:2px 0 0;font-size:24px;letter-spacing:-.3px}}
.tabs{{display:flex;gap:8px;flex-wrap:wrap}}
button,select{{font:inherit;background:#1e2636;color:#eef0f5;border:1px solid #38445c;border-radius:7px;padding:7px 12px;cursor:pointer}}
button:hover{{border-color:#ffbd59}}
button.active{{background:#ffbd59;color:#111520;border-color:#ffbd59;font-weight:700}}
.card{{background:#141925;border:1px solid #2b354a;border-radius:12px;margin:12px 0;overflow:hidden}}
.bar{{display:flex;justify-content:space-between;align-items:center;gap:10px;flex-wrap:wrap;padding:10px 14px;border-bottom:1px solid #222b3d;background:#101520}}
.bar.foot{{border-bottom:0;border-top:1px solid #222b3d}}
.stage-wrap{{display:flex;justify-content:center;align-items:center;min-height:320px;padding:18px;background:#0b0e15;gap:20px;flex-wrap:wrap}}
canvas.px{{image-rendering:pixelated;image-rendering:crisp-edges;border:1px solid #2b354a;background:#0b0e15}}
.chk{{display:inline-flex;gap:6px;align-items:center;white-space:nowrap;font-size:13px;color:#c9d2e3;cursor:pointer}}
input[type=range]{{flex:1;min-width:140px;accent-color:#ffbd59}}
output,b.mono{{font:700 13px monospace;color:#ffd080}}
.pals{{display:grid;grid-template-columns:repeat(16,1fr);gap:3px;padding:10px 14px}}
.sw{{aspect-ratio:1;border-radius:4px;border:1px solid rgba(255,255,255,.16);position:relative;cursor:help}}
.sw.tr{{background:repeating-conic-gradient(#262d3d 0% 25%,#181d29 0% 50%) 0 0/8px 8px}}
.sw span{{position:absolute;bottom:1px;right:2px;font:700 9px monospace;text-shadow:0 1px 2px #000;color:#fff}}
#strip{{display:flex;gap:4px;padding:10px 14px;overflow-x:auto}}
.th{{flex:0 0 auto;border:2px solid #263046;border-radius:6px;background:#0d1018;cursor:pointer;padding:2px;text-align:center}}
.th.cur{{border-color:#ffbd59}}
.th canvas{{display:block;image-rendering:pixelated}}
.th em{{display:block;font:normal 10px monospace;color:#93a1bc;margin-top:2px}}
.note{{padding:10px 14px;color:#b8c4d9;font-size:13px}}
.badge{{display:inline-block;padding:2px 7px;border-radius:99px;font:700 11px monospace;background:#1f3b2e;color:#7ef0b3;margin-left:6px}}
#curve{{display:block;width:100%;height:96px;cursor:crosshair}}
.controls-row{{display:flex;gap:10px;align-items:center;flex-wrap:wrap}}
</style>
</head>
<body>
<main>
  <header>
    <div>
      <small>DOTFORGE / NEO GEO 15+1 COLORS</small>
      <h1>SNK 스타일 픽셀 이펙트 구현 예제</h1>
    </div>
    <div class="tabs" id="tabs"></div>
  </header>

  <section class="card">
    <div class="bar">
      <div><b class="mono" id="title"></b><span class="badge" id="pass">16색 검증</span></div>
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
          <option value="3">3×</option>
          <option value="4" selected>4×</option>
        </select>
      </div>
      <input type="range" id="seek" min="0" value="0">
      <output id="clock"></output>
    </div>
  </section>

  <section class="card">
    <div class="bar"><b class="mono">팔레트 구조 (인덱스 0..15)</b><output id="palLabel"></output></div>
    <div class="pals" id="pals"></div>
    <div class="note" id="desc"></div>
  </section>

  <section class="card">
    <div class="bar"><b class="mono">활성 픽셀 면적 &amp; 프레임 타이밍 (클릭해 점프)</b><output id="metrics"></output></div>
    <canvas id="curve" width="960" height="96"></canvas>
    <div id="strip"></div>
  </section>
</main>
<script>
const DATA = {manifest_json};
const $ = id => document.getElementById(id);

function decodeRLE(str, len) {{
  const out = new Uint8Array(len);
  let p = 0;
  const parts = str.split(',');
  for (let i = 0; i < parts.length; i++) {{
    const tok = parts[i];
    const v = parseInt(tok[0], 16);
    const cnt = tok.length > 1 ? parseInt(tok.slice(1), 10) : 1;
    out.fill(v, p, p + cnt);
    p += cnt;
  }}
  return out;
}}

function hexToRgb(h) {{
  if (h === 'transparent') return [0,0,0,0];
  return [parseInt(h.slice(1,3),16), parseInt(h.slice(3,5),16), parseInt(h.slice(5,7),16), 255];
}}

// Decode all RLE buffers once
for (const st of DATA.stages) {{
  const len = st.w * st.h;
  st._vfx = st.frames.map(f => decodeRLE(f.vfx, len));
  if (st.bg_levels) st._bgs = st.bg_levels.map(r => decodeRLE(r, len));
  if (st.actor_frames) st._actors = st.actor_frames.map(r => decodeRLE(r, len));
  if (st.bg_static) st._bgStatic = decodeRLE(st.bg_static, len);
  st._starts = [0];
  for (const f of st.frames) st._starts.push(st._starts[st._starts.length - 1] + f.hold);
  st._total = st._starts[st._starts.length - 1];
}}

let stageIdx = 0;
let palIdx = 0;
let compare3 = false;
let showBg = true;
let showActor = true;
let showVfx = true;
let time = 0;
let playing = true;
let lastTs = 0;
let curFrame = 0;
let timingMode = 'accent';

function rebuildStarts(st) {{
  const total = st.frames.reduce((n, f) => n + f.hold, 0);
  st._starts = [0];
  st.frames.forEach((f, i) => {{
    const next = (st.id === 'slash' && timingMode === 'even')
      ? Math.round(total * (i + 1) / st.frames.length)
      : st._starts[i] + f.hold;
    st._starts.push(next);
  }});
  st._total = st._starts[st._starts.length - 1];
}}

function curStage() {{ return DATA.stages[stageIdx]; }}

function drawIndexed(canvas, st, palHexes, frameI, opts) {{
  const ctx = canvas.getContext('2d');
  const img = ctx.createImageData(st.w, st.h);
  const d = img.data;
  const rgb = palHexes.map(hexToRgb);
  const len = st.w * st.h;
  const vfx = st._vfx[frameI];
  const frameMeta = st.frames[frameI];
  const bg = (opts.showBg && st._bgs) ? st._bgs[frameMeta.dim || 0]
           : (opts.showBg && st._bgStatic) ? st._bgStatic : null;
  const actor = (opts.showActor && st._actors) ? st._actors[frameI] : null;
  const tr = st.transparent_index;

  for (let i = 0; i < len; i++) {{
    let px = null;
    if (opts.showVfx && vfx[i] !== tr) px = rgb[vfx[i]];
    else if (actor && actor[i] !== tr) px = rgb[actor[i]];
    else if (bg) px = rgb[bg[i]];
    const o = i * 4;
    if (px && px[3] > 0) {{
      d[o] = px[0]; d[o+1] = px[1]; d[o+2] = px[2]; d[o+3] = 255;
    }} else {{
      // Transparent checkerboard
      const x = i % st.w, y = (i / st.w) | 0;
      const checker = (((x >> 2) + (y >> 2)) & 1) ? 30 : 20;
      d[o] = checker; d[o+1] = checker + 4; d[o+2] = checker + 10; d[o+3] = 255;
    }}
  }}
  ctx.putImageData(img, 0, 0);
}}

function rebuildStage() {{
  const st = curStage();
  palIdx = Math.min(palIdx, st.palettes.length - 1);
  compare3 = st.id === 'hitspark';
  $('tabs').innerHTML = DATA.stages.map((s,i) =>
    `<button class="${{i===stageIdx?'active':''}}" data-i="${{i}}">${{s.label}}</button>`
  ).join('');
  $('tabs').querySelectorAll('button').forEach(b => b.onclick = () => {{
    stageIdx = +b.dataset.i; time = 0; palIdx = 0; rebuildStage(); render();
  }});

  // Options bar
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
  if (st.id === 'hitspark') mkChk('3팔레트 동시비교', compare3, v => {{ compare3 = v; buildCanvases(); }});
  if (st.id === 'slash') {{
    const tsel = document.createElement('select');
    tsel.innerHTML = '<option value="accent">강약 적용 (Codex 커브)</option><option value="even">균일 재생 (비교)</option>';
    tsel.value = timingMode;
    tsel.onchange = () => {{ timingMode = tsel.value; rebuildStarts(st); time = 0; drawCurve(); rebuildStrip(); render(); }};
    optsEl.appendChild(tsel);
  }}
  mkChk('배경', showBg, v => showBg = v);
  if (st.actor_frames) mkChk('실루엣', showActor, v => showActor = v);
  mkChk('VFX', showVfx, v => showVfx = v);

  $('title').textContent = `${{st.label}}  (${{st.w}}×${{st.h}} · ${{st.frames.length}}키프레임 · ${{st._total}}틱)`;
  $('pass').textContent = `${{st.unique_colors}}색 / 상한 16`;
  $('desc').textContent = st.notes;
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
  const list = (st.id === 'hitspark' && compare3) ? st.palettes : [st.palettes[palIdx]];
  for (let i = 0; i < list.length; i++) {{
    const box = document.createElement('div');
    box.style.textAlign = 'center';
    const cv = document.createElement('canvas');
    cv.className = 'px'; cv.width = st.w; cv.height = st.h;
    cv.style.width = (st.w * z) + 'px'; cv.style.height = (st.h * z) + 'px';
    cv.dataset.pal = (st.id === 'hitspark' && compare3) ? i : palIdx;
    box.appendChild(cv);
    if (list.length > 1) {{
      const cap = document.createElement('div');
      cap.style.cssText = 'font:700 12px monospace;color:#ffd080;margin-top:6px';
      cap.textContent = list[i].name;
      box.appendChild(cap);
    }}
    wrap.appendChild(box);
  }}
}}

function rebuildPaletteBar() {{
  const st = curStage();
  const pal = st.palettes[palIdx];
  $('palLabel').textContent = `${{pal.name}}  (동일 인덱스 · 즉시 스왑)`;
  $('pals').innerHTML = pal.colors.map((h, i) =>
    `<div class="sw ${{h==='transparent'?'tr':''}}" title="idx ${{i}}: ${{h}}" style="${{h==='transparent'?'':`background:${{h}}`}}"><span>${{i}}</span></div>`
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
    const sc = Math.min(1, 76 / st.w);
    cv.style.width = Math.round(st.w * sc) + 'px';
    cv.style.height = Math.round(st.h * sc) + 'px';
    drawIndexed(cv, st, pal.colors, i, {{showBg, showActor, showVfx}});
    const em = document.createElement('em');
    em.textContent = `F${{String(i+1).padStart(2,'0')}} · ${{st._starts[i+1]-st._starts[i]}}t`;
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
  const hasAngle = st.frames[0].deg !== undefined;
  const maxPx = Math.max(1, ...st.frames.map(f => f.active_px));
  const maxSpd = hasAngle ? Math.max(1, ...st.frames.map(f => Math.abs(f.spd || 0))) : 1;
  for (let i = 0; i < st.frames.length; i++) {{
    const f = st.frames[i];
    const x0 = st._starts[i] / st._total * W;
    const x1 = st._starts[i+1] / st._total * W;
    if (f.hold_lock) {{
      ctx.fillStyle = 'rgba(255,189,89,.16)';
      ctx.fillRect(x0, 0, x1 - x0, H);
    }} else if (f.dim) {{
      ctx.fillStyle = f.dim === 2 ? 'rgba(130,90,255,.18)' : 'rgba(90,140,255,.10)';
      ctx.fillRect(x0, 0, x1 - x0, H);
    }}
    const bh = hasAngle
      ? (Math.abs(f.spd || 0) / maxSpd) * (H - 24)
      : (f.active_px / maxPx) * (H - 22);
    ctx.fillStyle = i === curFrame ? '#ffbd59' : (hasAngle ? '#ff8b3d' : '#3d8cff');
    ctx.fillRect(x0 + 1, H - 14 - bh, Math.max(2, x1 - x0 - 2), bh);
    ctx.fillStyle = '#9aa8c4'; ctx.font = '10px monospace';
    ctx.fillText('F' + (i+1), x0 + 3, H - 3);
  }}
  if (hasAngle) {{
    ctx.strokeStyle = '#83e1d3'; ctx.lineWidth = 2; ctx.beginPath();
    for (let i = 0; i < st.frames.length; i++) {{
      const x = ((st._starts[i] + st._starts[i+1]) * 0.5 / st._total) * W;
      const y = H - 16 - ((st.frames[i].deg + 160) / 200) * (H - 24);
      if (i === 0) ctx.moveTo(x, y); else ctx.lineTo(x, y);
    }}
    ctx.stroke();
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
    drawIndexed(cv, st, p.colors, fi, {{showBg, showActor, showVfx}});
  }});
  const dur = st._starts[fi+1] - st._starts[fi];
  $('clock').textContent = `F${{String(fi+1).padStart(2,'0')}} (${{f.phase}}) · ${{tInt}}/${{st._total}}T`;
  $('metrics').textContent = f.deg !== undefined
    ? `검 각도 ${{f.deg}}° · 속도 ${{f.spd}}°/t · 유지 ${{dur}}틱 · 활성 ${{f.active_px}}px` + (f.hold_lock ? ' · [타격 자세 고정]' : '')
    : `활성 ${{f.active_px}}px · 유지 ${{dur}}틱` + (f.dim ? ` · BG Dim Lv.${{f.dim}}` : '');
  $('seek').value = tInt;
  $('strip').querySelectorAll('.th').forEach((el,i) => el.classList.toggle('cur', i === fi));
  drawCurve();
}}

$('play').onclick = () => {{ playing = !playing; $('play').textContent = playing ? '일시정지' : '재생'; }};
$('prev').onclick = () => {{
  const st = curStage(); playing = false; $('play').textContent = '재생';
  time = st._starts[(curFrame + st.frames.length - 1) % st.frames.length]; render();
}};
$('next').onclick = () => {{
  const st = curStage(); playing = false; $('play').textContent = '재생';
  time = st._starts[(curFrame + 1) % st.frames.length]; render();
}};
$('zoom').onchange = () => {{ buildCanvases(); render(); }};
$('seek').oninput = e => {{ time = +e.target.value; render(); }};
$('curve').onclick = e => {{
  const st = curStage();
  const r = e.target.getBoundingClientRect();
  time = Math.floor(((e.clientX - r.left) / r.width) * st._total);
  playing = false; $('play').textContent = '재생'; render();
}};
window.onkeydown = e => {{
  if (e.code === 'Space') {{ e.preventDefault(); $('play').click(); }}
  else if (e.code === 'ArrowLeft') $('prev').click();
  else if (e.code === 'ArrowRight') $('next').click();
}};

function loop(ts) {{
  if (lastTs && playing) {{
    const dt = (ts - lastTs) / 1000;
    const st = curStage();
    const hz = st.hz || 25;
    time = (time + dt * hz * +$('rate').value) % st._total;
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
"#,
        manifest_json = manifest_json
    );
    fs::write(Path::new(OUT_DIR).join("index.html"), html).map_err(|e| e.to_string())
}

// ===========================================================================
// Main Entry: Render All 3 Stages + Validate + Manifest + Interactive Viewer
// ===========================================================================

fn main() -> Result<(), Box<dyn std::error::Error>> {
    fs::create_dir_all(OUT_DIR)?;

    // ── Stage 1: Explosion ─────────────────────────────────────────────────
    let exp_sprite_pal = make_palette("neogeo_explosion_15+1", &EXP_SPRITE_HEX, Some(0))?;
    let exp_stage_pal = make_palette("neogeo_explosion_stage16", &EXP_STAGE_HEX, None)?;
    let exp_bg = build_explosion_stage_bg(&exp_stage_pal)?;
    let exp_phases = [
        "Ignition Flash",
        "Rapid Burst",
        "Fire Crown",
        "Rear Billows",
        "Layered Surge",
        "Rolling Plume",
        "Fire Cracks",
        "Under-Lit Mass",
        "Vortex Hollow",
        "Plume Split",
        "Crescent Tear I",
        "Crescent Tear II",
        "Wisp Curl I",
        "Wisp Curl II",
        "Ash Flicker",
        "Scorch Settle",
    ];
    let exp_holds: [usize; 16] = [1, 1, 2, 2, 2, 2, 3, 3, 3, 3, 3, 3, 2, 2, 2, 2];

    let mut exp_sprites = Vec::with_capacity(16);
    let mut exp_scene_frames = Vec::with_capacity(16);
    let mut exp_frame_meta = Vec::with_capacity(16);
    for i in 0..16 {
        let sp = render_explosion_frame(&exp_sprite_pal, i, 16)?;
        let sc = composite_onto(&exp_bg, &sp, 0);
        sc.validate_palette_lock()?;
        exp_frame_meta.push(json!({
            "phase": exp_phases[i],
            "hold": exp_holds[i],
            "dim": 0,
            "active_px": active_pixel_count(&sp, 0),
            "vfx": encode_rle_hex(sp.pixels()),
        }));
        exp_sprites.push(sp);
        exp_scene_frames.push(sc);
    }

    let exp_sheet_path = format!("{OUT_DIR}/explosion_sheet.png");
    save_sprite_sheet_png(&exp_sprites, 8, 1, &exp_sheet_path)?;
    let exp_sheet_2x = format!("{OUT_DIR}/explosion_sheet_2x.png");
    let mut exp_sheet_c = IndexedCanvas::new(EXP_W * 8, EXP_H * 2, exp_stage_pal.clone(), 0)?;
    for (i, sp) in exp_sprites.iter().enumerate() {
        let ox = (i as u32 % 8) * EXP_W;
        let oy = (i as u32 / 8) * EXP_H;
        let sc = composite_onto(&exp_bg, sp, 0);
        for y in 0..EXP_H as i32 {
            for x in 0..EXP_W as i32 {
                if let Some(p) = sc.get_pixel(x, y) {
                    exp_sheet_c.set_pixel(ox as i32 + x, oy as i32 + y, p);
                }
            }
        }
    }
    save_indexed_png(&exp_sheet_c, format!("{OUT_DIR}/explosion_stage_sheet.png"))?;
    save_upscaled_png(&exp_sheet_c, &exp_sheet_2x, 2)?;

    let mut exp_timeline = expand_by_holds(&exp_scene_frames, &exp_holds);
    // Clean arcade loop pause on ground before next detonation
    for _ in 0..6 {
        exp_timeline.push(exp_bg.clone());
    }
    let exp_gif_path = format!("{OUT_DIR}/explosion_anim.gif");
    save_frames_gif(&exp_timeline, &[], 4, 3, &exp_gif_path)?;

    let exp_png_rep = validate_png_file(&exp_sheet_path, 16)?;
    let exp_gif_rep = validate_gif_file(&exp_gif_path, 16)?;
    let exp_peak_rep = validate_canvas(&exp_sprites[2]);

    // ── Stage 2: Hitspark & Palette Swap ───────────────────────────────────
    let hs_hit_pal = make_palette("neogeo_hitspark_hit16", &HS_HIT_HEX, Some(0))?;
    let hs_guard_pal = make_palette("neogeo_hitspark_guard16", &HS_GUARD_HEX, Some(0))?;
    let hs_max_pal = make_palette("neogeo_hitspark_max16", &HS_MAX_HEX, Some(0))?;

    let hs_hit_stage_pal = make_palette("neogeo_hs_hit_stage16", &HS_HIT_HEX, None)?;
    let hs_guard_stage_pal = make_palette("neogeo_hs_guard_stage16", &HS_GUARD_HEX, None)?;
    let hs_max_stage_pal = make_palette("neogeo_hs_max_stage16", &HS_MAX_HEX, None)?;

    let hs_phases = [
        "Flash Star",
        "Peak Burst (Hitstop)",
        "Hollow Split",
        "Ring Shatter",
        "Residual Needles",
        "Flicker Fade",
    ];
    let hs_holds: [usize; 6] = [1, 3, 2, 2, 2, 1];

    // Render pixel indices ONCE — prove pure Neo Geo Palette Swap!
    let mut hs_hit_sprites = Vec::with_capacity(6);
    let mut hs_guard_sprites = Vec::with_capacity(6);
    let mut hs_max_sprites = Vec::with_capacity(6);
    let mut hs_meta = Vec::with_capacity(6);
    for i in 0..6 {
        let base = render_hitspark_frame(&hs_hit_pal, i)?;
        let mut guard = IndexedCanvas::new(HS_W, HS_H, hs_guard_pal.clone(), 0)?;
        guard.pixels_mut().copy_from_slice(base.pixels());
        let mut max_v = IndexedCanvas::new(HS_W, HS_H, hs_max_pal.clone(), 0)?;
        max_v.pixels_mut().copy_from_slice(base.pixels());
        hs_meta.push(json!({
            "phase": hs_phases[i],
            "hold": hs_holds[i],
            "dim": 0,
            "active_px": active_pixel_count(&base, 0),
            "vfx": encode_rle_hex(base.pixels()),
        }));
        hs_hit_sprites.push(base);
        hs_guard_sprites.push(guard);
        hs_max_sprites.push(max_v);
    }

    let hs_hit_sheet = format!("{OUT_DIR}/hitspark_hit_sheet.png");
    let hs_guard_sheet = format!("{OUT_DIR}/hitspark_guard_sheet.png");
    let hs_max_sheet = format!("{OUT_DIR}/hitspark_max_sheet.png");
    save_sprite_sheet_png(&hs_hit_sprites, 6, 1, &hs_hit_sheet)?;
    save_sprite_sheet_png(&hs_guard_sprites, 6, 1, &hs_guard_sheet)?;
    save_sprite_sheet_png(&hs_max_sprites, 6, 1, &hs_max_sheet)?;

    // Stage GIFs for all 3 palette swaps (strict 16-color lock each!)
    let mut hs_reports = Vec::new();
    let hs_stage_bg_sample = build_hitspark_stage_bg(&hs_hit_stage_pal)?;
    for (tag, sprites, stage_pal) in [
        ("hit", &hs_hit_sprites, &hs_hit_stage_pal),
        ("guard", &hs_guard_sprites, &hs_guard_stage_pal),
        ("max", &hs_max_sprites, &hs_max_stage_pal),
    ] {
        let bg = build_hitspark_stage_bg(stage_pal)?;
        let sc_frames: Vec<_> = sprites.iter().map(|s| composite_onto(&bg, s, 0)).collect();
        let mut sheet_c = IndexedCanvas::new(HS_W * 6, HS_H, stage_pal.clone(), 13)?;
        for (i, sc) in sc_frames.iter().enumerate() {
            let ox = (i as u32) * HS_W;
            for y in 0..HS_H as i32 {
                for x in 0..HS_W as i32 {
                    if let Some(p) = sc.get_pixel(x, y) {
                        sheet_c.set_pixel(ox as i32 + x, y, p);
                    }
                }
            }
        }
        save_upscaled_png(&sheet_c, format!("{OUT_DIR}/hitspark_{tag}_stage_sheet_3x.png"), 3)?;
        let mut tl = expand_by_holds(&sc_frames, &hs_holds);
        for _ in 0..7 {
            tl.push(bg.clone());
        }
        let gpath = format!("{OUT_DIR}/hitspark_{tag}_anim.gif");
        save_frames_gif(&tl, &[], 4, 3, &gpath)?;
        let prep = validate_png_file(format!("{OUT_DIR}/hitspark_{tag}_sheet.png"), 16)?;
        let grep = validate_gif_file(&gpath, 16)?;
        hs_reports.push((tag, prep, grep));
    }

    // ── Stage 3: Slash Smear & BG Dim ──────────────────────────────────────
    let sl_cyan_sprite_pal = make_palette("neogeo_slash_cyan_sp16", &SL_CYAN_SCENE_HEX, Some(0))?;
    let sl_cyan_scene_pal = make_palette("neogeo_slash_cyan16", &SL_CYAN_SCENE_HEX, None)?;
    let sl_crimson_scene_pal = make_palette("neogeo_slash_crimson16", &SL_CRIMSON_SCENE_HEX, None)?;

    let sl_bgs = [
        build_slash_bg(&sl_cyan_scene_pal, 0)?,
        build_slash_bg(&sl_cyan_scene_pal, 1)?,
        build_slash_bg(&sl_cyan_scene_pal, 2)?,
    ];
    let sl_phases = [
        "준비 대기",
        "당김 1",
        "당김 2",
        "정점 홀드 (압축)",
        "오버슈트 전환",
        "폭발 가속 1",
        "폭발 가속 2 (최고속)",
        "폭발 가속 3 (스미어)",
        "타격 유지 1 (Δ=0°)",
        "타격 유지 2 (Δ=0°)",
        "잔심 오버슈트",
        "회수 정착",
    ];
    let sl_dims: [u8; 12] = [0, 0, 0, 0, 1, 2, 2, 2, 2, 2, 1, 0];
    let sl_holds: [usize; 12] = std::array::from_fn(|i| SL_CURVE[i].0);

    let mut sl_sprites = Vec::with_capacity(12);
    let mut sl_actors = Vec::with_capacity(12);
    let mut sl_scene_cyan = Vec::with_capacity(12);
    let mut sl_scene_crimson = Vec::with_capacity(12);
    let mut sl_meta = Vec::with_capacity(12);
    for i in 0..12 {
        let sp = render_slash_vfx_frame(&sl_cyan_sprite_pal, i)?;
        let ac = render_slash_actor(&sl_cyan_scene_pal, i)?;
        let bg = &sl_bgs[sl_dims[i] as usize];
        let with_ac = composite_onto(bg, &ac, 0);
        let sc = composite_onto(&with_ac, &sp, 0);
        sc.validate_palette_lock()?;

        let mut sc_crim = IndexedCanvas::new(SL_W, SL_H, sl_crimson_scene_pal.clone(), 0)?;
        sc_crim.pixels_mut().copy_from_slice(sc.pixels());

        let deg = SL_CURVE[i].5;
        let spd = if i == 8 || i == 9 || i + 1 >= 12 {
            0.0
        } else {
            ((SL_CURVE[i + 1].5 - deg) / sl_holds[i] as f32 * 10.0).round() / 10.0
        };
        sl_meta.push(json!({
            "phase": sl_phases[i],
            "hold": sl_holds[i],
            "dim": sl_dims[i],
            "deg": deg,
            "spd": spd,
            "hold_lock": i == 8 || i == 9,
            "active_px": active_pixel_count(&sp, 0),
            "vfx": encode_rle_hex(sp.pixels()),
        }));
        sl_sprites.push(sp);
        sl_actors.push(ac);
        sl_scene_cyan.push(sc);
        sl_scene_crimson.push(sc_crim);
    }

    let sl_vfx_sheet = format!("{OUT_DIR}/slash_vfx_sheet.png");
    let sl_scene_sheet = format!("{OUT_DIR}/slash_scene_sheet.png");
    save_sprite_sheet_png(&sl_sprites, 4, 1, &sl_vfx_sheet)?;
    save_sprite_sheet_png(&sl_scene_cyan, 4, 1, &sl_scene_sheet)?;
    let mut sl_sheet_c = IndexedCanvas::new(SL_W * 4, SL_H * 3, sl_cyan_scene_pal.clone(), 0)?;
    for (i, sc) in sl_scene_cyan.iter().enumerate() {
        let ox = (i as u32 % 4) * SL_W;
        let oy = (i as u32 / 4) * SL_H;
        for y in 0..SL_H as i32 {
            for x in 0..SL_W as i32 {
                if let Some(p) = sc.get_pixel(x, y) {
                    sl_sheet_c.set_pixel(ox as i32 + x, oy as i32 + y, p);
                }
            }
        }
    }
    save_upscaled_png(&sl_sheet_c, format!("{OUT_DIR}/slash_scene_sheet_2x.png"), 2)?;

    let mut sl_cyan_tl = expand_by_holds(&sl_scene_cyan, &sl_holds);
    let mut sl_crim_tl = expand_by_holds(&sl_scene_crimson, &sl_holds);
    let idle_cyan = composite_onto(&sl_bgs[0], &sl_actors[0], 0);
    let mut idle_crim = IndexedCanvas::new(SL_W, SL_H, sl_crimson_scene_pal.clone(), 0)?;
    idle_crim.pixels_mut().copy_from_slice(idle_cyan.pixels());
    for _ in 0..4 {
        sl_cyan_tl.push(idle_cyan.clone());
        sl_crim_tl.push(idle_crim.clone());
    }
    let sl_cyan_gif = format!("{OUT_DIR}/slash_cyan_anim.gif");
    let sl_crim_gif = format!("{OUT_DIR}/slash_crimson_anim.gif");
    // 50Hz (2cs/tick) so 1-tick snap frames (F06–F08) read crisp and explosive!
    save_frames_gif(&sl_cyan_tl, &[], 2, 2, &sl_cyan_gif)?;
    save_frames_gif(&sl_crim_tl, &[], 2, 2, &sl_crim_gif)?;

    let sl_png_rep = validate_png_file(&sl_vfx_sheet, 16)?;
    let sl_scene_rep = validate_png_file(&sl_scene_sheet, 16)?;
    let sl_cyan_gif_rep = validate_gif_file(&sl_cyan_gif, 16)?;
    let sl_crim_gif_rep = validate_gif_file(&sl_crim_gif, 16)?;

    // Build manifest JSON (also embedded directly into offline index.html!)
    let manifest = json!({
        "stages": [
            {
                "id": "explosion",
                "label": "01 · 폭발 (Metal Slug)",
                "w": EXP_W,
                "h": EXP_H,
                "transparent_index": 0,
                "unique_colors": exp_png_rep.unique_colors,
                "notes": "4계층(후면 기둥 → 틈새 화염 포켓 → 중/전면 회전 연기 구름 → 지면 먼지 와류) 깊이 정렬 렌더링! 5단계 쿨 스모그 톤(#e0d9ea~#2f2838) + 겹침 주름선(#110c17) + 화염 하부 반사(crimson/maroon) + C자 와류 침식(crescent erosion)으로 복잡한 Metal Slug 폭발 스모그를 구현했습니다.",
                "palettes": [{ "name": "Neo Geo 화염/연기 15+1", "colors": palette_hex_list(&exp_sprite_pal) }],
                "bg_static": encode_rle_hex(exp_bg.pixels()),
                "frames": exp_frame_meta,
            },
            {
                "id": "hitspark",
                "label": "02 · 히트스파크 (KOF/Garou)",
                "w": HS_W,
                "h": HS_H,
                "transparent_index": 0,
                "unique_colors": hs_reports[0].1.unique_colors,
                "notes": "픽셀 인덱스 배열은 단 하나만 렌더링하고 팔레트 16슬롯만 교체해 강타(HIT)·가드(GUARD)·초필(MAX) 3종을 생성합니다. F03에서 중심이 뚫리는(hollow-center) 구조와 깨진 충격 링, F05~F06 점멸이 핵심입니다.",
                "palettes": [
                    { "name": "HIT (강타 · 황/적)", "colors": palette_hex_list(&hs_hit_pal) },
                    { "name": "GUARD (가드 · 청/백)", "colors": palette_hex_list(&hs_guard_pal) },
                    { "name": "MAX (카운터 · 자/시안)", "colors": palette_hex_list(&hs_max_pal) },
                ],
                "bg_static": encode_rle_hex(hs_stage_bg_sample.pixels()),
                "frames": hs_meta,
            },
            {
                "id": "slash",
                "label": "03 · 검기 & 암전 (월화의 검사/사쇼)",
                "w": SL_W,
                "h": SL_H,
                "hz": 60,
                "transparent_index": 0,
                "unique_colors": sl_scene_rep.unique_colors,
                "notes": "Codex 내려베기 모션 커브(tools/slash_keys.json: 5-3-3-5-2-1-1-1-3-2-3-3틱) 적용! F04(5틱) 압축 홀드 → F06~F08(단 3틱) 178° 폭풍 스냅 → F09~F10(5틱, Δ=0° 고정) 동안 리본 분리·잔존 절단선만 진행합니다. 그래프(민트: 검 각도, 주황: 회전 속도, 음영: 타격 유지)와 '강약 적용 vs 균일 재생'으로 절도감 차이를 바로 비교하세요.",
                "palettes": [
                    { "name": "月華 · 蒼刃 (Cyan)", "colors": palette_hex_list(&sl_cyan_scene_pal) },
                    { "name": "侍魂 · 紅蓮 (Crimson)", "colors": palette_hex_list(&sl_crimson_scene_pal) },
                ],
                "bg_levels": sl_bgs.iter().map(|b| encode_rle_hex(b.pixels())).collect::<Vec<_>>(),
                "actor_frames": sl_actors.iter().map(|a| encode_rle_hex(a.pixels())).collect::<Vec<_>>(),
                "frames": sl_meta,
            }
        ],
        "validation": {
            "explosion_sheet": exp_png_rep,
            "explosion_peak_frame": exp_peak_rep,
            "explosion_gif": exp_gif_rep,
            "hitspark_hit_sheet": hs_reports[0].1,
            "hitspark_hit_gif": hs_reports[0].2,
            "hitspark_guard_sheet": hs_reports[1].1,
            "hitspark_guard_gif": hs_reports[1].2,
            "hitspark_max_sheet": hs_reports[2].1,
            "hitspark_max_gif": hs_reports[2].2,
            "slash_vfx_sheet": sl_png_rep,
            "slash_scene_sheet": sl_scene_rep,
            "slash_cyan_gif": sl_cyan_gif_rep,
            "slash_crimson_gif": sl_crim_gif_rep,
        }
    });

    let manifest_str = serde_json::to_string(&manifest)?;
    fs::write(format!("{OUT_DIR}/manifest.json"), serde_json::to_string_pretty(&manifest)?)?;
    write_html_viewer(&manifest_str)?;

    // Print crisp validation summary
    println!("=== SNK Neo Geo VFX Validation Summary (strict max_colors=16) ===");
    println!(
        "Stage 1 Explosion : sheet={} ({}c, 8-orphan={:.2}%, pass={}), gif=({}f, max_c={}, delta_max={:.1}%, seam={:.2}x, pass={})",
        exp_sheet_path,
        exp_png_rep.unique_colors,
        exp_png_rep.true_orphan_8_ratio * 100.0,
        exp_png_rep.passed,
        exp_gif_rep.frame_count,
        exp_gif_rep.max_frame_colors,
        exp_gif_rep.max_frame_delta_pct,
        exp_gif_rep.seam_smoothness_ratio,
        exp_gif_rep.passed
    );
    for (tag, prep, grep) in &hs_reports {
        println!(
            "Stage 2 Hitspark [{tag}]: sheet=({}c, 8-orphan={:.2}%, pass={}), gif=({}f, max_c={}, delta_max={:.1}%, seam={:.2}x, pass={})",
            prep.unique_colors,
            prep.true_orphan_8_ratio * 100.0,
            prep.passed,
            grep.frame_count,
            grep.max_frame_colors,
            grep.max_frame_delta_pct,
            grep.seam_smoothness_ratio,
            grep.passed
        );
    }
    println!(
        "Stage 3 Slash     : vfx_sheet=({}c, pass={}), scene_sheet=({}c, 8-orphan={:.2}%, pass={}), cyan_gif=({}f, max_c={}, delta_max={:.1}%, seam={:.2}x, pass={}), crim_gif=(pass={})",
        sl_png_rep.unique_colors,
        sl_png_rep.passed,
        sl_scene_rep.unique_colors,
        sl_scene_rep.true_orphan_8_ratio * 100.0,
        sl_scene_rep.passed,
        sl_cyan_gif_rep.frame_count,
        sl_cyan_gif_rep.max_frame_colors,
        sl_cyan_gif_rep.max_frame_delta_pct,
        sl_cyan_gif_rep.seam_smoothness_ratio,
        sl_cyan_gif_rep.passed,
        sl_crim_gif_rep.passed
    );
    Ok(())
}
