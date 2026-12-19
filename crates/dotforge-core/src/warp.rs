//! Pixel-exact character & environmental animation passes operating strictly on `IndexedCanvas`
//! (zero new colors, zero blur, inverse-mapped integer pixel warps with grounded feet).

use crate::canvas::IndexedCanvas;
use crate::dither::{dither_ramp_pixel, OrderedMatrix};
use crate::raster::{fill_circle, fill_polygon};
use std::f32::consts::TAU;

/// Parameters for animating an extracted pixel-art character sprite cleanly on the integer grid.
#[derive(Debug, Clone)]
pub struct CharacterMotionParams {
    /// Local Y inside the character sprite where the waist begins (breathing affects `y < waist_y`).
    pub waist_y: i32,
    /// Local Y where feet touch the floor (everything `y >= foot_lock_y` stays strictly pinned).
    pub foot_lock_y: i32,
    /// Local X to the left of which flowing hair/coat tails gently ripple (`x < back_wave_x`).
    pub back_wave_x: i32,
    /// Local X to the right of which the extended torch arm/hand shivers (`x >= torch_arm_x`).
    pub torch_arm_x: i32,
    /// Local Y upper bound of the face/head (keeps facial features crystal-crisp without distortion).
    pub face_box: [i32; 4], // [x, y, w, h]
}

/// Animate an `IndexedCanvas` character sprite via inverse integer pixel mapping:
/// - Grounded boots (`y >= foot_lock_y` pinned 0px)
/// - Subtle fearful breathing on upper torso & head (`0` / `-1px`)
/// - Gentle S-wave flutter on flowing back hair & coat tails (`x < back_wave_x`)
/// - Nervous trembling on extended torch arm/hand (`x >= torch_arm_x`)
/// Preserves the exact indexed palette and crisp outlines with zero holes.
pub fn animate_character_sprite(
    src: &IndexedCanvas,
    transparent_idx: u8,
    phase: f32,
    frame_idx: usize,
    params: &CharacterMotionParams,
) -> (IndexedCanvas, i32, i32) {
    let w = src.width() as i32;
    let h = src.height() as i32;
    let mut dst = IndexedCanvas::new(src.width(), src.height(), src.palette().clone(), transparent_idx)
        .expect("valid dst canvas");

    let p = phase.rem_euclid(1.0);
    let breath_y = if (TAU * p).sin() > 0.30 { -1 } else { 0 };
    // Subtle nervous tremble on the extended arm/hand holding the torch
    let arm_dx = ((TAU * p * 3.0).sin() * 1.05).round() as i32;
    let arm_dy = ((TAU * p * 4.0 + 0.8).cos() * 1.15).round() as i32;
    let body_shiver_x = if frame_idx % 7 == 2 { 1 } else { 0 };

    let [fx, fy, fw, fh] = params.face_box;

    for y in 0..h {
        for x in 0..w {
            let mut sx = x;
            let mut sy = y;

            let in_face = x >= fx && x < fx + fw && y >= fy && y < fy + fh;

            if y < params.foot_lock_y {
                // Upper-body breathing lift (smooth step around waist)
                if y < params.waist_y {
                    sy -= breath_y;
                }
                if in_face {
                    // Keep face & eyes 100% undistorted—only translate rigidly with breath/shiver!
                    sx -= body_shiver_x;
                } else if x < params.back_wave_x {
                    // Flowing back hair and trailing crimson coat hem wave organically
                    let dist_left = (params.back_wave_x - x) as f32 / params.back_wave_x.max(1) as f32;
                    let wave = (TAU * (p * 1.0 - y as f32 / 34.0)).sin();
                    let wave_y = (TAU * (p * 2.0 - x as f32 / 28.0)).cos();
                    sx -= (wave * (0.6 + dist_left * 1.6)).round() as i32;
                    sy -= (wave_y * dist_left * 0.9).round() as i32;
                } else if x >= params.torch_arm_x && y < params.waist_y + 14 {
                    // Trembling extended arm & wooden torch
                    let reach = ((x - params.torch_arm_x) as f32 / (w - params.torch_arm_x).max(1) as f32)
                        .clamp(0.0, 1.0);
                    sx -= (arm_dx as f32 * (0.4 + 0.6 * reach)).round() as i32;
                    sy -= (arm_dy as f32 * (0.4 + 0.6 * reach)).round() as i32;
                } else if y < params.waist_y {
                    sx -= body_shiver_x;
                }
            }

            if let Some(col) = src.get_pixel(sx, sy) {
                if col != transparent_idx {
                    dst.set_pixel(x, y, col);
                }
            }
        }
    }

    (dst, arm_dx, arm_dy + breath_y)
}

/// Render animated dancing torch flame & rising ember sparks strictly using `fire_ramp`
/// (ordered dark-orange -> amber -> gold -> lemon -> cream -> pure white core).
pub fn render_torch_flame(
    canvas: &mut IndexedCanvas,
    cx: i32,
    cy: i32,
    phase: f32,
    fire_ramp: &[u8],
    scale: f32,
) {
    if fire_ramp.len() < 4 {
        return;
    }
    let p = phase.rem_euclid(1.0);
    let s = scale.clamp(0.6, 2.0);
    let sway1 = ((TAU * p * 3.0).sin() * 2.6 * s).round() as i32;
    let sway2 = ((TAU * p * 5.0 + 0.9).cos() * 1.6 * s).round() as i32;
    let tall = ((TAU * p * 4.0 + 0.4).sin() * 2.5 * s).round() as i32;

    let c_outer = fire_ramp[0];
    let c_mid = fire_ramp[fire_ramp.len() / 3];
    let c_gold = fire_ramp[(fire_ramp.len() * 2) / 3];
    let c_bright = fire_ramp[fire_ramp.len() - 2];
    let c_core = fire_ramp[fire_ramp.len() - 1];

    // Outer licking flame body
    fill_circle(canvas, cx, cy, (5.5 * s).round() as i32, c_outer);
    fill_polygon(
        canvas,
        &[
            (cx - (5.0 * s) as i32, cy - 1),
            (cx + sway1 + sway2, cy - (15.0 * s) as i32 - tall),
            (cx + (5.0 * s) as i32, cy - 1),
        ],
        c_outer,
    );
    // Secondary side flame tongue
    fill_polygon(
        canvas,
        &[
            (cx - (4.0 * s) as i32, cy - 2),
            (cx - (3.0 * s) as i32 + sway2, cy - (10.0 * s) as i32),
            (cx + (1.0 * s) as i32, cy - 2),
        ],
        c_mid,
    );
    // Mid bright orange-gold core
    fill_circle(canvas, cx, cy + 1, (4.0 * s).round() as i32, c_mid);
    fill_polygon(
        canvas,
        &[
            (cx - (3.5 * s) as i32, cy),
            (cx + sway1 / 2, cy - (11.0 * s) as i32 - tall / 2),
            (cx + (3.5 * s) as i32, cy),
        ],
        c_gold,
    );
    // Inner cream-gold & incandescent white core
    fill_circle(canvas, cx, cy + 1, (2.6 * s).round() as i32, c_bright);
    fill_circle(canvas, cx, cy + 1, (1.5 * s).round() as i32, c_core);
    canvas.set_pixel(cx, cy - 1, c_core);

    // 6 seamless looping ember sparks drifting upward & slightly left/right
    for i in 0..6 {
        let ep = (p + i as f32 / 6.0).rem_euclid(1.0);
        let ey = cy - (7.0 * s) as i32 - (ep * 38.0 * s).round() as i32;
        let drift = ((TAU * (ep * 1.5 + i as f32 * 0.37)).sin() * (5.5 + ep * 4.5)).round() as i32;
        let ex = cx + drift + (i as i32 % 3 - 1) * 2;
        let col = if ep < 0.28 {
            c_bright
        } else if ep < 0.62 {
            c_gold
        } else {
            c_outer
        };
        canvas.set_pixel(ex, ey, col);
    }
}

/// Fast Bresenham line-of-sight check between two integer coordinates against a flat `w * h` mask.
fn has_line_of_sight(x0: i32, y0: i32, x1: i32, y1: i32, w: i32, h: i32, occluders: &[bool]) -> bool {
    let mut cx = x0;
    let mut cy = y0;
    let dx = (x1 - x0).abs();
    let dy = -(y1 - y0).abs();
    let sx = if x0 < x1 { 1 } else { -1 };
    let sy = if y0 < y1 { 1 } else { -1 };
    let mut err = dx + dy;

    loop {
        if cx == x1 && cy == y1 {
            return true;
        }
        // Skip the very first pixel (light origin itself) when checking occluders.
        if (cx != x0 || cy != y0) && cx >= 0 && cy >= 0 && cx < w && cy < h {
            if occluders[(cy * w + cx) as usize] {
                return false;
            }
        }
        let e2 = 2 * err;
        if e2 >= dy {
            if cx == x1 {
                return true;
            }
            err += dy;
            cx += sx;
        }
        if e2 <= dx {
            if cy == y1 {
                return true;
            }
            err += dx;
            cy += sy;
        }
    }
}

/// Render shimmering animated torchlight reflections across wet dungeon cobblestones (`y >= floor_y`).
/// Reflects selectively on dark/wet stone puddles & cracks with horizontal scanline water breaks.
pub fn render_wet_floor_reflection(
    canvas: &mut IndexedCanvas,
    floor_y: i32,
    torch_x: f32,
    radius_x: f32,
    phase: f32,
    warm_ramp: &[u8],
) {
    render_wet_floor_reflection_masked(
        canvas,
        floor_y,
        torch_x,
        radius_x,
        phase,
        warm_ramp,
        None,
        None,
    );
}

/// Occluder- and shadow-aware variant of [`render_wet_floor_reflection`].
///
/// - `occluders`: optional flat `width * height` boolean mask of solid foreground objects
///   (stone pillars, rubble, skull, walls). Marked pixels never receive floor reflections.
/// - `light_origin`: optional `(x, y)` world coordinate of the light source. When combined
///   with `occluders`, pixels hidden behind an occluder along a 2D Bresenham ray are skipped
///   so reflections do not bleed through pillars into cast shadows.
#[allow(clippy::too_many_arguments)]
pub fn render_wet_floor_reflection_masked(
    canvas: &mut IndexedCanvas,
    floor_y: i32,
    torch_x: f32,
    radius_x: f32,
    phase: f32,
    warm_ramp: &[u8],
    occluders: Option<&[bool]>,
    light_origin: Option<(f32, f32)>,
) {
    if warm_ramp.is_empty() {
        return;
    }
    let w = canvas.width() as i32;
    let h = canvas.height() as i32;
    let occ = occluders.filter(|m| m.len() == (w * h) as usize);
    let los_origin = light_origin.map(|(lx, ly)| (lx.round() as i32, ly.round() as i32));
    let p = phase.rem_euclid(1.0);
    let floor_h = (h - floor_y).max(1) as f32;

    for y in floor_y.clamp(0, h - 1)..h {
        let z = (y - floor_y) as f32 / floor_h;
        let wave = (TAU * (z * 6.0 - p * 2.0)).sin();
        // Horizontal water-sheen shimmer breaks cleanly on cobblestone troughs
        if wave < -0.05 {
            continue;
        }
        let sway = ((TAU * (z * 4.0 + p * 1.0)).sin() * (1.8 + z * 2.6)).round() as i32;
        let x0 = ((torch_x - radius_x).floor() as i32).max(0);
        let x1 = ((torch_x + radius_x).ceil() as i32).min(w - 1);

        for x in x0..=x1 {
            // Never paint wet-floor reflections on top of solid pillars, rubble, skull, or walls.
            if let Some(mask) = occ {
                if mask[(y * w + x) as usize] {
                    continue;
                }
            }
            let Some(cur_idx) = canvas.get_pixel(x, y) else {
                continue;
            };
            let Some(cur_rgb) = canvas.palette().get(cur_idx) else {
                continue;
            };
            let ok = cur_rgb.to_oklab();
            // Only wet specular pockets/stone tops catch shimmer (preserves deep dark mortar cracks!)
            if ok.l < 0.14 || ok.l > 0.72 {
                continue;
            }
            let dx = ((x - sway) as f32 - torch_x).abs() / radius_x.max(1.0);
            if dx >= 1.0 {
                continue;
            }
            let horiz_break = (TAU * (x as f32 * 0.08 + z * 5.0 - p * 2.0)).sin();
            if horiz_break < -0.15 + dx * 0.52 {
                continue;
            }
            // Skip floor pixels that lie inside a 2D cast shadow behind an occluder.
            if let (Some(mask), Some((lx, ly))) = (occ, los_origin) {
                if !has_line_of_sight(lx, ly, x, y, w, h, mask) {
                    continue;
                }
            }
            let intensity = ((1.0 - dx).powf(1.5)
                * (0.42 + 0.58 * ((wave + 1.0) * 0.5))
                * (0.50 + 0.50 * ok.l)
                * (0.55 + 0.45 * z.sqrt()))
            .clamp(0.0, 1.0);
            if intensity > OrderedMatrix::HorizontalScanline.threshold(x as u32, y as u32) * 0.98 {
                let col = dither_ramp_pixel(
                    x as u32,
                    y as u32,
                    intensity * 0.85,
                    warm_ramp,
                    OrderedMatrix::Bayer4x4,
                );
                canvas.set_pixel(x, y, col);
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::color::Rgba8;
    use crate::palette::Palette;

    #[test]
    fn wet_floor_reflection_respects_occluders_and_los_shadows() {
        let pal = Palette::new(
            "test",
            vec![
                Rgba8::rgb(80, 90, 100),   // 0: mid wet stone
                Rgba8::rgb(184, 66, 26),   // 1: warm dark
                Rgba8::rgb(224, 109, 34),  // 2: warm mid
                Rgba8::rgb(247, 157, 49),  // 3: warm bright
            ],
            4,
            None,
        )
        .unwrap();
        let w = 64u32;
        let h = 48u32;
        let mut canvas = IndexedCanvas::new(w, h, pal, 0).unwrap();

        // Solid pillar wall spanning x=30..36 from y=0 down to y=47
        let mut occ = vec![false; (w * h) as usize];
        for y in 0..h {
            for x in 30..=36 {
                occ[(y * w + x) as usize] = true;
            }
        }

        render_wet_floor_reflection_masked(
            &mut canvas,
            24,
            16.0,
            40.0,
            0.25,
            &[1, 2, 3],
            Some(&occ),
            Some((16.0, 12.0)),
        );

        let mut lit_left = 0usize;
        for y in 24..h {
            for x in 0..w {
                let p = canvas.get_pixel(x as i32, y as i32).unwrap();
                if x >= 30 && x <= 36 {
                    assert_eq!(p, 0, "reflection painted onto occluder at ({x}, {y})");
                } else if x > 36 {
                    assert_eq!(p, 0, "reflection leaked into pillar shadow at ({x}, {y})");
                } else if p != 0 {
                    lit_left += 1;
                }
            }
        }
        assert!(lit_left > 0, "expected unoccluded floor left of pillar to receive reflections");
    }
}
