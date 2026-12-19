use crate::canvas::IndexedCanvas;
use crate::dither::{dither_ramp_pixel, OrderedMatrix};
use crate::noise::fbm_2d_periodic_x;
use serde::{Deserialize, Serialize};
use std::f32::consts::TAU;

/// Horizontally seamless drifting clouds with top-lit volume shading (no flat noise blotches).
#[allow(clippy::too_many_arguments)]
pub fn render_drifting_clouds(
    canvas: &mut IndexedCanvas,
    x: i32,
    y: i32,
    w: i32,
    h: i32,
    scale: f32,
    seed: u32,
    octaves: u32,
    threshold: f32,
    drift_cycles: f32,
    phase: f32,
    ramp: &[u8],
    matrix: OrderedMatrix,
) {
    if w <= 0 || h <= 0 || ramp.is_empty() {
        return;
    }
    let scale = scale.max(4.0);
    // Choose integer grid period so the wrap aligns cleanly with canvas width.
    let base_period = ((w as f32 / scale).round() as i32).max(4);
    let scroll_x = phase.rem_euclid(1.0) * base_period as f32 * drift_cycles.round().max(1.0);
    let thresh = threshold.clamp(0.05, 0.95);

    for dy in 0..h {
        // Soft vertical envelope so clouds naturally taper at top and bottom of cloud band.
        let v_norm = (dy as f32 + 0.5) / (h as f32);
        let v_env = (v_norm * std::f32::consts::PI).sin().max(0.0).powf(0.55);

        for dx in 0..w {
            let px = x + dx;
            let py = y + dy;
            if px < 0 || py < 0 {
                continue;
            }
            let nx = (dx as f32 / w as f32) * base_period as f32 - scroll_x;
            let ny = dy as f32 / (scale * 0.65);
            let density = fbm_2d_periodic_x(nx, ny, base_period, seed, octaves) * v_env;
            if density < thresh {
                continue;
            }
            // Compute top-lit cloud volume by sampling slightly above current pixel.
            let density_above =
                fbm_2d_periodic_x(nx, ny - 0.22, base_period, seed, octaves) * v_env;
            let core = ((density - thresh) / (1.0 - thresh)).clamp(0.0, 1.0);
            let top_light = ((density - density_above) * 2.4 + 0.55 - v_norm * 0.35).clamp(0.0, 1.0);
            let shade = (core * 0.45 + top_light * 0.55).clamp(0.0, 1.0);

            let idx = dither_ramp_pixel(px as u32, py as u32, shade, ramp, matrix);
            canvas.set_pixel(px, py, idx);
        }
    }
}

/// Sub-pixel twinkling starfield: each star smoothly cycles between dim dot, bright dot, and 1px cross glint.
#[allow(clippy::too_many_arguments)]
pub fn render_twinkling_stars(
    canvas: &mut IndexedCanvas,
    x: i32,
    y: i32,
    w: i32,
    h: i32,
    count: usize,
    seed: u32,
    phase: f32,
    ramp: &[u8],
    only_on: Option<&[u8]>,
) {
    if w <= 0 || h <= 0 || ramp.is_empty() {
        return;
    }
    let mut state = (seed as u64).wrapping_add(0x9E37_79B9_7F4A_7C15);
    let mut next_u32 = || -> u32 {
        state ^= state >> 12;
        state ^= state << 25;
        state ^= state >> 27;
        (state.wrapping_mul(0x2545_F491_4F6C_DD1D) >> 32) as u32
    };

    let dim_idx = ramp[0];
    let mid_idx = ramp[ramp.len() / 2];
    let bright_idx = *ramp.last().unwrap();

    for i in 0..count {
        let px = x + (next_u32() % (w as u32)) as i32;
        let py = y + (next_u32() % (h as u32)) as i32;
        let star_phase = (next_u32() % 1000) as f32 / 1000.0;
        let speed = if i % 4 == 0 { 2.0 } else { 1.0 };

        if let Some(mask) = only_on {
            match canvas.get_pixel(px, py) {
                Some(cur) if mask.contains(&cur) => {}
                _ => continue,
            }
        }

        let lum = 0.5 + 0.5 * (TAU * (phase * speed + star_phase)).sin();
        if lum < 0.28 {
            canvas.set_pixel(px, py, dim_idx);
        } else if lum < 0.72 {
            canvas.set_pixel(px, py, mid_idx);
        } else {
            canvas.set_pixel(px, py, bright_idx);
            // Subtle 1px cross glint only at peak brightness on selected hero stars.
            if i % 3 == 0 && lum > 0.86 {
                for (ox, oy) in [(-1, 0), (1, 0), (0, -1), (0, 1)] {
                    let nx = px + ox;
                    let ny = py + oy;
                    let allowed = match only_on {
                        Some(mask) => canvas.get_pixel(nx, ny).map(|c| mask.contains(&c)).unwrap_or(false),
                        None => true,
                    };
                    if allowed {
                        canvas.set_pixel(nx, ny, dim_idx);
                    }
                }
            }
        }
    }
}

/// Perspective-foreshortened, seamlessly looping animated ocean surface with sub-pixel scanline wave shimmer.
#[allow(clippy::too_many_arguments)]
pub fn render_water_waves(
    canvas: &mut IndexedCanvas,
    x: i32,
    y: i32,
    w: i32,
    h: i32,
    phase: f32,
    wave_rows: f32,
    speed_cycles: f32,
    ramp: &[u8],
    matrix: OrderedMatrix,
) {
    if w <= 0 || h <= 0 || ramp.is_empty() {
        return;
    }
    let fh = (h - 1).max(1) as f32;
    let fw = w.max(1) as f32;
    let speed = speed_cycles.round().max(1.0);
    let p = phase.rem_euclid(1.0);

    for dy in 0..h {
        // Non-linear perspective depth: dense near horizon (dy=0), wider in foreground.
        let z = dy as f32 / fh;
        let persp = z.powf(0.62);
        let row_base_tone = (0.58 - z * 0.36).clamp(0.0, 1.0);

        for dx in 0..w {
            let px = x + dx;
            let py = y + dy;
            if px < 0 || py < 0 {
                continue;
            }
            let u = dx as f32 / fw;

            // Primary rolling swell moving gently toward viewer, modulated by horizontal wave crests.
            let lateral = (TAU * (u * 3.0 + p * 1.0)).sin() * 0.22
                + (TAU * (u * 7.0 - p * 1.0)).sin() * 0.10;
            let swell = (TAU * (persp * wave_rows - p * speed + lateral)).sin();

            // Secondary gentle cross-chop for organic sparkling crests.
            let chop = (TAU * (u * 11.0 + persp * 4.0 + p * speed)).sin() * 0.28;
            let combined = swell * 0.72 + chop;

            // Emphasize thin crisp wave highlights rather than huge blinking blocks.
            let crest = ((combined + 1.0) * 0.5).powf(1.35);
            let value = (row_base_tone * 0.52 + crest * 0.48).clamp(0.0, 1.0);

            let idx = dither_ramp_pixel(px as u32, py as u32, value, ramp, matrix);
            canvas.set_pixel(px, py, idx);
        }
    }
}

/// Seamless animated water reflection column (moon/sun shimmer broken by rolling ripples).
#[allow(clippy::too_many_arguments)]
pub fn render_water_reflection(
    canvas: &mut IndexedCanvas,
    cx: f32,
    y_start: i32,
    height: i32,
    top_half_width: f32,
    phase: f32,
    ramp: &[u8],
) {
    if height <= 0 || ramp.is_empty() {
        return;
    }
    let p = phase.rem_euclid(1.0);
    let fh = (height - 1).max(1) as f32;

    for dy in 0..height {
        let py = y_start + dy;
        let z = dy as f32 / fh;
        let persp = z.powf(0.68);

        // Wave crest decides whether this row catches bright light or breaks into droplets.
        let crest = (TAU * (persp * 7.0 - p * 2.0)).sin();
        let ripple_mod = (TAU * (persp * 13.0 + p * 1.0)).sin();

        // Skip troughs deeper down for authentic broken water shimmer.
        let gate = -0.35 + z * 0.65;
        if crest + ripple_mod * 0.25 < gate {
            continue;
        }

        // Gentle horizontal sway per scanline.
        let sway = (TAU * (persp * 4.0 - p * 1.0)).sin() * (1.2 + z * 3.8)
            + (TAU * (persp * 9.0 + p * 2.0)).cos() * (0.6 + z * 1.4);

        let taper = (1.0 - z * 0.82).max(0.12);
        let crest_boost = 0.55 + 0.45 * ((crest + 1.0) * 0.5);
        let half_w = (top_half_width * taper * crest_boost).max(1.0);

        let x_min = (cx + sway - half_w).floor() as i32;
        let x_max = (cx + sway + half_w).ceil() as i32;

        for px in x_min..=x_max {
            let dist = ((px as f32 - (cx + sway)).abs() / half_w.max(0.5)).clamp(0.0, 1.0);
            // Break edges into individual sparkling pixels near the bottom.
            let break_wave = (TAU * (px as f32 * 0.09 + persp * 5.0 - p * 2.0)).sin();
            if dist > 0.62 && break_wave < -0.15 + z * 0.4 {
                continue;
            }
            let lum = ((1.0 - dist * 0.85) * (1.0 - z * 0.35) * (0.65 + 0.35 * crest_boost))
                .clamp(0.0, 1.0);
            let idx = dither_ramp_pixel(px as u32, py as u32, lum, ramp, OrderedMatrix::Bayer4x4);
            canvas.set_pixel(px, py, idx);
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum BeamMotion {
    /// True 360-degree rotating lighthouse beacon (sweeps left, flares toward viewer, dims behind).
    Rotating360,
    /// Smooth sinusoidal sweep between two angles on screen.
    Sweep,
}

impl Default for BeamMotion {
    fn default() -> Self {
        Self::Rotating360
    }
}

/// Dithered translucent volumetric lighthouse beam (blends smoothly via Bayer threshold without
/// erasing moons/stars or creating hard opaque triangles).
#[allow(clippy::too_many_arguments)]
pub fn render_volumetric_beam(
    canvas: &mut IndexedCanvas,
    origin_x: f32,
    origin_y: f32,
    length: f32,
    spread_deg: f32,
    motion: BeamMotion,
    phase: f32,
    ramp: &[u8],
    matrix: OrderedMatrix,
    preserve_indices: &[u8],
) {
    if ramp.is_empty() || length <= 1.0 {
        return;
    }
    let p = phase.rem_euclid(1.0);

    // 3D rotation around vertical axis: yaw = 0 points left (-X), yaw = PI/2 points toward viewer (+Z),
    // yaw = PI points right (+X), yaw = 3*PI/2 points away (-Z).
    let (beam_dir_x, beam_dir_y, vis_strength, front_flare) = match motion {
        BeamMotion::Rotating360 => {
            let yaw = p * TAU;
            let bx = -yaw.cos(); // -1 (left) .. +1 (right)
            let bz = yaw.sin();  // +1 (toward viewer), -1 (away)
            // Beam is projected horizontally with slight downward tilt toward sea/horizon.
            let horiz_len = bx.abs();
            let dir_x = if bx >= 0.0 { 1.0 } else { -1.0 };
            let dir_y = -0.10 + bz * 0.08;
            // Beam visibility fades smoothly when pointing behind the tower.
            let vis = (horiz_len.powf(0.65) * (0.45 + 0.55 * ((bz + 1.0) * 0.5))).clamp(0.0, 1.0);
            // Bright front lens-glare smoothly spans ~4-5 frames as beacon sweeps past camera.
            let flare = ((bz - 0.52) / 0.48).clamp(0.0, 1.0).powf(1.65);
            (dir_x, dir_y, vis, flare)
        }
        BeamMotion::Sweep => {
            let angle_deg = 178.0 + (p * TAU).sin() * 14.0;
            let rad = angle_deg.to_radians();
            (rad.cos(), rad.sin(), 0.92, 0.0)
        }
    };

    let d_len = beam_dir_x.hypot(beam_dir_y).max(1e-6);
    let ux = beam_dir_x / d_len;
    let uy = beam_dir_y / d_len;
    let max_half_angle = spread_deg.to_radians().max(0.03);
    let eff_len = length * (0.35 + 0.65 * vis_strength);

    let w = canvas.width();
    let h = canvas.height();

    for y in 0..h {
        for x in 0..w {
            if let Some(cur) = canvas.get_pixel(x as i32, y as i32) {
                if preserve_indices.contains(&cur) {
                    continue;
                }
            }
            let vx = x as f32 + 0.5 - origin_x;
            let vy = y as f32 + 0.5 - origin_y;
            let dist = vx.hypot(vy);

            // 1. Front beacon starburst flare when pointing toward viewer.
            let mut intensity = 0.0f32;
            if front_flare > 0.01 && dist < 34.0 {
                let r_fall = (1.0 - dist / 34.0).powf(1.8);
                let cross = if vx.abs() < 2.2 || vy.abs() < 2.2 {
                    1.0
                } else {
                    0.45
                };
                intensity = intensity.max(front_flare * r_fall * cross * 1.15);
            }

            // 2. Volumetric cone beam (solid glowing core near lantern, dissolving via Bayer at edges/tip).
            if vis_strength > 0.03 && dist >= 4.0 && dist <= eff_len {
                let along = vx * ux + vy * uy;
                if along > 0.0 {
                    let perp = (vx * (-uy) + vy * ux).abs();
                    let angle = perp.atan2(along);
                    if angle < max_half_angle {
                        let ang_fall = (1.0 - angle / max_half_angle).powf(1.15);
                        let dist_fall = (1.0 - dist / eff_len).powf(0.95);
                        let cone = (ang_fall * dist_fall * vis_strength * 1.48).min(1.15);
                        intensity = intensity.max(cone);
                    }
                }
            }

            if intensity <= 0.02 {
                continue;
            }

            // Translucent Bayer dithering: smoothly dissolves into sky instead of hard opaque edges!
            let thresh = matrix.threshold(x, y);
            if intensity > thresh {
                let shade = ((intensity - 0.12) / 0.88).clamp(0.0, 1.0);
                let idx = dither_ramp_pixel(x, y, shade, ramp, matrix);
                canvas.set_pixel(x as i32, y as i32, idx);
            }
        }
    }
}

/// Animated shoreline foam where sea pixels touch solid cliff/rock pixels.
pub fn render_shoreline_foam(
    canvas: &mut IndexedCanvas,
    y_min: i32,
    y_max: i32,
    water_indices: &[u8],
    rock_indices: &[u8],
    foam_ramp: &[u8],
    phase: f32,
) {
    if foam_ramp.is_empty() {
        return;
    }
    let w = canvas.width() as i32;
    let h = canvas.height() as i32;
    let snapshot = canvas.pixels().to_vec();
    let p = phase.rem_euclid(1.0);

    let y0 = y_min.clamp(0, h - 1);
    let y1 = y_max.clamp(0, h - 1);

    for y in y0..=y1 {
        let surge = 0.5 + 0.5 * (TAU * (p * 2.0 - y as f32 * 0.04)).sin();
        let reach = (1.0 + surge * 3.5).round() as i32;

        for x in 0..w {
            let cur = snapshot[(y * w + x) as usize];
            if !water_indices.contains(&cur) {
                continue;
            }
            // Check if rock is within `reach` pixels horizontally or right above.
            let mut min_dist = 99i32;
            for dx in -reach..=reach {
                let nx = x + dx;
                if nx >= 0 && nx < w && rock_indices.contains(&snapshot[(y * w + nx) as usize]) {
                    min_dist = min_dist.min(dx.abs());
                }
            }
            if min_dist <= reach {
                let t = (1.0 - (min_dist as f32 - 1.0) / (reach as f32).max(1.0)).clamp(0.0, 1.0);
                let foam_val = t * (0.45 + 0.55 * surge);
                if foam_val > OrderedMatrix::Bayer4x4.threshold(x as u32, y as u32) {
                    let idx = dither_ramp_pixel(
                        x as u32,
                        y as u32,
                        foam_val,
                        foam_ramp,
                        OrderedMatrix::Bayer4x4,
                    );
                    canvas.set_pixel(x, y, idx);
                }
            }
        }
    }
}
