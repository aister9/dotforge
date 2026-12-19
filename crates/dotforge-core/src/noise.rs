use crate::canvas::IndexedCanvas;
use crate::dither::{dither_ramp_pixel, OrderedMatrix};
use serde::{Deserialize, Serialize};

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum NoiseKind {
    Value,
    Fbm,
    Worley,
}

#[inline]
fn hash2d(x: i32, y: i32, seed: u32) -> f32 {
    let mut h = (x as u32).wrapping_mul(374_761_393)
        ^ (y as u32).wrapping_mul(668_265_263)
        ^ seed.wrapping_mul(2_246_822_519);
    h = (h ^ (h >> 13)).wrapping_mul(1_274_126_177);
    h ^= h >> 16;
    (h & 0x00ff_ffff) as f32 / 16_777_216.0
}

#[inline]
fn smoothstep(t: f32) -> f32 {
    t * t * (3.0 - 2.0 * t)
}

pub fn value_noise_2d(x: f32, y: f32, seed: u32) -> f32 {
    let x0 = x.floor() as i32;
    let y0 = y.floor() as i32;
    let tx = smoothstep(x - x0 as f32);
    let ty = smoothstep(y - y0 as f32);

    let v00 = hash2d(x0, y0, seed);
    let v10 = hash2d(x0 + 1, y0, seed);
    let v01 = hash2d(x0, y0 + 1, seed);
    let v11 = hash2d(x0 + 1, y0 + 1, seed);

    let a = v00 + (v10 - v00) * tx;
    let b = v01 + (v11 - v01) * tx;
    a + (b - a) * ty
}

/// Horizontally tileable value noise with integer grid period `period_x` (seamless drifting clouds/waves).
pub fn value_noise_2d_periodic_x(x: f32, y: f32, period_x: i32, seed: u32) -> f32 {
    let px = period_x.max(1);
    let x0 = x.floor() as i32;
    let y0 = y.floor() as i32;
    let tx = smoothstep(x - x0 as f32);
    let ty = smoothstep(y - y0 as f32);

    let wx0 = x0.rem_euclid(px);
    let wx1 = (x0 + 1).rem_euclid(px);

    let v00 = hash2d(wx0, y0, seed);
    let v10 = hash2d(wx1, y0, seed);
    let v01 = hash2d(wx0, y0 + 1, seed);
    let v11 = hash2d(wx1, y0 + 1, seed);

    let a = v00 + (v10 - v00) * tx;
    let b = v01 + (v11 - v01) * tx;
    a + (b - a) * ty
}

/// Horizontally tileable FBM for seamless scrolling clouds and water surfaces.
pub fn fbm_2d_periodic_x(x: f32, y: f32, base_period_x: i32, seed: u32, octaves: u32) -> f32 {
    let octaves = octaves.clamp(1, 8);
    let mut amp = 0.5;
    let mut freq = 1.0f32;
    let mut period = base_period_x.max(1);
    let mut sum = 0.0;
    let mut norm = 0.0;
    for i in 0..octaves {
        sum += amp
            * value_noise_2d_periodic_x(
                x * freq,
                y * freq,
                period,
                seed.wrapping_add(i * 1013),
            );
        norm += amp;
        amp *= 0.5;
        freq *= 2.0;
        period = period.saturating_mul(2);
    }
    sum / norm
}

pub fn fbm_2d(x: f32, y: f32, seed: u32, octaves: u32) -> f32 {
    let octaves = octaves.clamp(1, 8);
    let mut amp = 0.5;
    let mut freq = 1.0;
    let mut sum = 0.0;
    let mut norm = 0.0;
    for i in 0..octaves {
        sum += amp * value_noise_2d(x * freq, y * freq, seed.wrapping_add(i * 1013));
        norm += amp;
        amp *= 0.5;
        freq *= 2.0;
    }
    sum / norm
}

pub fn worley_2d(x: f32, y: f32, seed: u32) -> f32 {
    let cx = x.floor() as i32;
    let cy = y.floor() as i32;
    let mut min_d2 = f32::INFINITY;
    for dy in -1..=1 {
        for dx in -1..=1 {
            let nx = cx + dx;
            let ny = cy + dy;
            let px = nx as f32 + hash2d(nx, ny, seed);
            let py = ny as f32 + hash2d(nx, ny, seed.wrapping_add(7919));
            let d2 = (px - x) * (px - x) + (py - y) * (py - y);
            if d2 < min_d2 {
                min_d2 = d2;
            }
        }
    }
    min_d2.sqrt().clamp(0.0, 1.0)
}

pub fn sample_noise(kind: NoiseKind, x: f32, y: f32, seed: u32, octaves: u32) -> f32 {
    match kind {
        NoiseKind::Value => value_noise_2d(x, y, seed),
        NoiseKind::Fbm => fbm_2d(x, y, seed, octaves),
        NoiseKind::Worley => 1.0 - worley_2d(x, y, seed),
    }
}

/// Render procedural noise clusters (clouds, foliage, stone, water shimmer) into a region.
/// If `threshold > 0.0`, values below `threshold` are left transparent/untouched so clusters float cleanly.
#[allow(clippy::too_many_arguments)]
pub fn fill_noise_clusters(
    canvas: &mut IndexedCanvas,
    x: i32,
    y: i32,
    w: i32,
    h: i32,
    kind: NoiseKind,
    scale: f32,
    seed: u32,
    octaves: u32,
    threshold: f32,
    ramp: &[u8],
    matrix: OrderedMatrix,
    only_on: Option<&[u8]>,
) {
    if w <= 0 || h <= 0 || ramp.is_empty() {
        return;
    }
    let scale = scale.max(0.5);
    let thresh = threshold.clamp(0.0, 0.99);

    for dy in 0..h {
        for dx in 0..w {
            let px = x + dx;
            let py = y + dy;
            if let Some(mask) = only_on {
                match canvas.get_pixel(px, py) {
                    Some(cur) if mask.contains(&cur) => {}
                    _ => continue,
                }
            }
            let n = sample_noise(kind, px as f32 / scale, py as f32 / scale, seed, octaves);
            if n < thresh {
                continue;
            }
            let t = ((n - thresh) / (1.0 - thresh)).clamp(0.0, 1.0);
            if px >= 0 && py >= 0 {
                let idx = dither_ramp_pixel(px as u32, py as u32, t, ramp, matrix);
                canvas.set_pixel(px, py, idx);
            }
        }
    }
}
