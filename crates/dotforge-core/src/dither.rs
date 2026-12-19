use crate::canvas::IndexedCanvas;
use crate::color::Rgba8;
use serde::{Deserialize, Serialize};

/// Stateless ordered dithering matrices & pattern masks.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum OrderedMatrix {
    None,
    Checkerboard,
    Bayer2x2,
    Bayer4x4,
    Bayer8x8,
    BlueNoise,
    HorizontalScanline,
    VerticalScanline,
    CrossHatch,
    Ign,
}

const BAYER_2X2: [[u8; 2]; 2] = [[0, 2], [3, 1]];

const BAYER_4X4: [[u8; 4]; 4] = [
    [0, 8, 2, 10],
    [12, 4, 14, 6],
    [3, 11, 1, 9],
    [15, 7, 13, 5],
];

const BAYER_8X8: [[u8; 8]; 8] = [
    [0, 32, 8, 40, 2, 34, 10, 42],
    [48, 16, 56, 24, 50, 18, 58, 26],
    [12, 44, 4, 36, 14, 46, 6, 38],
    [60, 28, 52, 20, 62, 30, 54, 22],
    [3, 35, 11, 43, 1, 33, 9, 41],
    [51, 19, 59, 27, 49, 17, 57, 25],
    [15, 47, 7, 39, 13, 45, 5, 37],
    [63, 31, 55, 23, 61, 29, 53, 21],
];

/// 16x16 tileable blue-noise threshold matrix (high-frequency dispersed rank map 0..255).
const BLUE_NOISE_16X16: [[u8; 16]; 16] = [
    [131, 187, 8, 78, 50, 18, 134, 89, 155, 102, 29, 95, 184, 73, 22, 162],
    [22, 232, 165, 220, 114, 240, 203, 175, 41, 211, 146, 238, 118, 200, 140, 48],
    [108, 63, 45, 143, 35, 67, 11, 127, 83, 15, 181, 61, 33, 171, 86, 224],
    [194, 151, 209, 178, 229, 159, 191, 246, 217, 137, 250, 105, 214, 12, 149, 69],
    [54, 19, 92, 5, 100, 56, 75, 27, 98, 52, 71, 168, 43, 197, 235, 111],
    [243, 173, 254, 139, 189, 213, 145, 166, 227, 186, 121, 24, 133, 81, 30, 161],
    [77, 124, 38, 66, 16, 116, 47, 85, 9, 64, 241, 153, 205, 248, 177, 94],
    [157, 201, 183, 223, 150, 237, 196, 252, 132, 179, 103, 36, 58, 113, 14, 219],
    [28, 88, 10, 106, 59, 25, 79, 40, 110, 20, 225, 142, 192, 164, 231, 68],
    [215, 147, 245, 169, 207, 129, 233, 160, 210, 156, 87, 4, 74, 46, 101, 188],
    [62, 44, 120, 72, 3, 93, 51, 118, 65, 31, 244, 174, 251, 126, 212, 34],
    [193, 228, 176, 198, 144, 247, 185, 13, 199, 138, 107, 55, 91, 17, 152, 239],
    [104, 17, 84, 37, 112, 60, 26, 222, 76, 234, 42, 182, 221, 135, 80, 115],
    [253, 154, 218, 130, 236, 163, 148, 96, 170, 122, 158, 70, 6, 195, 249, 49],
    [7, 90, 53, 180, 21, 70, 204, 39, 1, 208, 242, 23, 141, 109, 60, 167],
    [172, 226, 125, 242, 136, 190, 117, 230, 128, 82, 119, 167, 202, 32, 216, 97],
];

impl OrderedMatrix {
    /// Returns threshold in `[0.0, 1.0)`.
    #[inline]
    pub fn threshold(self, x: u32, y: u32) -> f32 {
        match self {
            OrderedMatrix::None => 0.5,
            OrderedMatrix::Checkerboard => {
                if (x + y) & 1 == 0 {
                    0.25
                } else {
                    0.75
                }
            }
            OrderedMatrix::Bayer2x2 => {
                (BAYER_2X2[(y & 1) as usize][(x & 1) as usize] as f32 + 0.5) / 4.0
            }
            OrderedMatrix::Bayer4x4 => {
                (BAYER_4X4[(y & 3) as usize][(x & 3) as usize] as f32 + 0.5) / 16.0
            }
            OrderedMatrix::Bayer8x8 => {
                (BAYER_8X8[(y & 7) as usize][(x & 7) as usize] as f32 + 0.5) / 64.0
            }
            OrderedMatrix::BlueNoise => {
                (BLUE_NOISE_16X16[(y & 15) as usize][(x & 15) as usize] as f32 + 0.5) / 256.0
            }
            OrderedMatrix::HorizontalScanline => {
                if y & 1 == 0 {
                    0.25
                } else {
                    0.75
                }
            }
            OrderedMatrix::VerticalScanline => {
                if x & 1 == 0 {
                    0.25
                } else {
                    0.75
                }
            }
            OrderedMatrix::CrossHatch => {
                let a = (x + y) & 3;
                let b = (x.wrapping_sub(y)) & 3;
                match (a == 0, b == 0) {
                    (true, true) => 0.15,
                    (true, false) | (false, true) => 0.45,
                    (false, false) => 0.80,
                }
            }
            OrderedMatrix::Ign => {
                let inner = (0.06711056 * x as f32 + 0.00583715 * y as f32).fract();
                (52.9829189 * inner).fract()
            }
        }
    }
}

/// Ramp-aware ordered dithering: interpolates smoothly along an explicit palette index ramp
/// without ever introducing stray off-ramp colors.
#[inline]
pub fn dither_ramp_pixel(x: u32, y: u32, t: f32, ramp: &[u8], matrix: OrderedMatrix) -> u8 {
    debug_assert!(!ramp.is_empty());
    if ramp.len() == 1 {
        return ramp[0];
    }
    let clamped = t.clamp(0.0, 1.0);
    let scaled = clamped * (ramp.len() - 1) as f32;
    let lo = (scaled.floor() as usize).min(ramp.len() - 1);
    let hi = (lo + 1).min(ramp.len() - 1);
    let frac = scaled - lo as f32;
    if frac > matrix.threshold(x, y) {
        ramp[hi]
    } else {
        ramp[lo]
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum GradientDir {
    Horizontal,
    Vertical,
    Diagonal,
    Radial,
}

/// Fill a rectangular region with a ramp-aware dithered gradient, one pixel at a time.
pub fn fill_gradient_dithered(
    canvas: &mut IndexedCanvas,
    x: i32,
    y: i32,
    w: i32,
    h: i32,
    dir: GradientDir,
    ramp: &[u8],
    matrix: OrderedMatrix,
) {
    if w <= 0 || h <= 0 || ramp.is_empty() {
        return;
    }
    let fw = (w - 1).max(1) as f32;
    let fh = (h - 1).max(1) as f32;
    let cx = (w as f32 - 1.0) * 0.5;
    let cy = (h as f32 - 1.0) * 0.5;
    let max_r = (cx * cx + cy * cy).sqrt().max(1.0);

    for dy in 0..h {
        for dx in 0..w {
            let t = match dir {
                GradientDir::Horizontal => dx as f32 / fw,
                GradientDir::Vertical => dy as f32 / fh,
                GradientDir::Diagonal => (dx as f32 / fw + dy as f32 / fh) * 0.5,
                GradientDir::Radial => {
                    let rx = dx as f32 - cx;
                    let ry = dy as f32 - cy;
                    1.0 - ((rx * rx + ry * ry).sqrt() / max_r).clamp(0.0, 1.0)
                }
            };
            let px = x + dx;
            let py = y + dy;
            if px >= 0 && py >= 0 {
                let idx = dither_ramp_pixel(px as u32, py as u32, t, ramp, matrix);
                canvas.set_pixel(px, py, idx);
            }
        }
    }
}

/// Error diffusion dithering kernels.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum ErrorDiffusionKernel {
    FloydSteinberg,
    Atkinson,
    Burkes,
    Sierra,
    SierraTwoRow,
    SierraLite,
    Stucki,
    JarvisJudiceNinke,
}

impl ErrorDiffusionKernel {
    /// Returns `(dx, dy, weight)` offsets for left-to-right scan.
    pub fn taps(self) -> &'static [(i32, i32, f32)] {
        match self {
            ErrorDiffusionKernel::FloydSteinberg => &[
                (1, 0, 7.0 / 16.0),
                (-1, 1, 3.0 / 16.0),
                (0, 1, 5.0 / 16.0),
                (1, 1, 1.0 / 16.0),
            ],
            ErrorDiffusionKernel::Atkinson => &[
                (1, 0, 1.0 / 8.0),
                (2, 0, 1.0 / 8.0),
                (-1, 1, 1.0 / 8.0),
                (0, 1, 1.0 / 8.0),
                (1, 1, 1.0 / 8.0),
                (0, 2, 1.0 / 8.0),
            ],
            ErrorDiffusionKernel::Burkes => &[
                (1, 0, 8.0 / 32.0),
                (2, 0, 4.0 / 32.0),
                (-2, 1, 2.0 / 32.0),
                (-1, 1, 4.0 / 32.0),
                (0, 1, 8.0 / 32.0),
                (1, 1, 4.0 / 32.0),
                (2, 1, 2.0 / 32.0),
            ],
            ErrorDiffusionKernel::Sierra => &[
                (1, 0, 5.0 / 32.0),
                (2, 0, 3.0 / 32.0),
                (-2, 1, 2.0 / 32.0),
                (-1, 1, 4.0 / 32.0),
                (0, 1, 5.0 / 32.0),
                (1, 1, 4.0 / 32.0),
                (2, 1, 2.0 / 32.0),
                (-1, 2, 2.0 / 32.0),
                (0, 2, 3.0 / 32.0),
                (1, 2, 2.0 / 32.0),
            ],
            ErrorDiffusionKernel::SierraTwoRow => &[
                (1, 0, 4.0 / 16.0),
                (2, 0, 3.0 / 16.0),
                (-2, 1, 1.0 / 16.0),
                (-1, 1, 2.0 / 16.0),
                (0, 1, 3.0 / 16.0),
                (1, 1, 2.0 / 16.0),
                (2, 1, 1.0 / 16.0),
            ],
            ErrorDiffusionKernel::SierraLite => &[
                (1, 0, 2.0 / 4.0),
                (-1, 1, 1.0 / 4.0),
                (0, 1, 1.0 / 4.0),
            ],
            ErrorDiffusionKernel::Stucki => &[
                (1, 0, 8.0 / 42.0),
                (2, 0, 4.0 / 42.0),
                (-2, 1, 2.0 / 42.0),
                (-1, 1, 4.0 / 42.0),
                (0, 1, 8.0 / 42.0),
                (1, 1, 4.0 / 42.0),
                (2, 1, 2.0 / 42.0),
                (-2, 2, 1.0 / 42.0),
                (-1, 2, 2.0 / 42.0),
                (0, 2, 4.0 / 42.0),
                (1, 2, 2.0 / 42.0),
                (2, 2, 1.0 / 42.0),
            ],
            ErrorDiffusionKernel::JarvisJudiceNinke => &[
                (1, 0, 7.0 / 48.0),
                (2, 0, 5.0 / 48.0),
                (-2, 1, 3.0 / 48.0),
                (-1, 1, 5.0 / 48.0),
                (0, 1, 7.0 / 48.0),
                (1, 1, 5.0 / 48.0),
                (2, 1, 3.0 / 48.0),
                (-2, 2, 1.0 / 48.0),
                (-1, 2, 3.0 / 48.0),
                (0, 2, 5.0 / 48.0),
                (1, 2, 3.0 / 48.0),
                (2, 2, 1.0 / 48.0),
            ],
        }
    }
}

/// Quantize a continuous RGBA buffer into `canvas` using serpentine error diffusion + Oklab matching.
pub fn quantize_error_diffusion(
    canvas: &mut IndexedCanvas,
    rgba: &[Rgba8],
    kernel: ErrorDiffusionKernel,
    strength: f32,
    serpentine: bool,
) -> Result<(), String> {
    let w = canvas.width() as usize;
    let h = canvas.height() as usize;
    if rgba.len() != w * h {
        return Err(format!(
            "rgba buffer length {} != canvas size {}",
            rgba.len(),
            w * h
        ));
    }

    let mut buf: Vec<[f32; 3]> = rgba
        .iter()
        .map(|c| [c.r as f32, c.g as f32, c.b as f32])
        .collect();
    let taps = kernel.taps();
    let strength = strength.clamp(0.0, 1.0);

    for y in 0..h {
        let reverse = serpentine && (y & 1 == 1);
        for step in 0..w {
            let x = if reverse { w - 1 - step } else { step };
            let i = y * w + x;
            let orig_a = rgba[i].a;
            let cur = Rgba8::rgba(
                buf[i][0].round().clamp(0.0, 255.0) as u8,
                buf[i][1].round().clamp(0.0, 255.0) as u8,
                buf[i][2].round().clamp(0.0, 255.0) as u8,
                orig_a,
            );

            let pal_idx = canvas.palette().nearest_opaque(cur);
            canvas.set_pixel(x as i32, y as i32, pal_idx);

            if orig_a < 128 {
                continue;
            }
            let chosen = canvas.palette().get(pal_idx).unwrap_or(cur);
            let er = (buf[i][0] - chosen.r as f32) * strength;
            let eg = (buf[i][1] - chosen.g as f32) * strength;
            let eb = (buf[i][2] - chosen.b as f32) * strength;

            let dir = if reverse { -1 } else { 1 };
            for &(dx, dy, weight) in taps {
                let nx = x as i32 + dx * dir;
                let ny = y as i32 + dy;
                if nx >= 0 && (nx as usize) < w && ny >= 0 && (ny as usize) < h {
                    let ni = ny as usize * w + nx as usize;
                    buf[ni][0] += er * weight;
                    buf[ni][1] += eg * weight;
                    buf[ni][2] += eb * weight;
                }
            }
        }
    }
    Ok(())
}

/// Riemersma dithering: traverses the image along a Hilbert space-filling curve
/// with an exponentially decaying circular error buffer (great for organic texture & low flicker).
pub fn quantize_riemersma(
    canvas: &mut IndexedCanvas,
    rgba: &[Rgba8],
    strength: f32,
) -> Result<(), String> {
    let w = canvas.width() as usize;
    let h = canvas.height() as usize;
    if rgba.len() != w * h {
        return Err(format!(
            "rgba buffer length {} != canvas size {}",
            rgba.len(),
            w * h
        ));
    }

    const Q: usize = 16;
    const RATIO: f32 = 16.0;
    let mut weights = [0.0f32; Q];
    let base = RATIO.powf(1.0 / (Q as f32 - 1.0));
    let mut w_sum = 0.0f32;
    for (i, slot) in weights.iter_mut().enumerate() {
        let v = base.powi(i as i32);
        *slot = v;
        w_sum += v;
    }
    for slot in &mut weights {
        *slot /= w_sum;
    }

    let mut err_buf = [[0.0f32; 3]; Q];
    let mut head = 0usize;
    let strength = strength.clamp(0.0, 1.0);

    let side = w.max(h).next_power_of_two() as u32;
    let total_hilbert = (side as u64) * (side as u64);

    for d in 0..total_hilbert {
        let (hx, hy) = hilbert_d2xy(side, d);
        let (x, y) = (hx as usize, hy as usize);
        if x >= w || y >= h {
            continue;
        }
        let i = y * w + x;
        let orig = rgba[i];

        let mut er = 0.0f32;
        let mut eg = 0.0f32;
        let mut eb = 0.0f32;
        for (k, &wt) in weights.iter().enumerate() {
            let slot = (head + k) % Q;
            er += err_buf[slot][0] * wt;
            eg += err_buf[slot][1] * wt;
            eb += err_buf[slot][2] * wt;
        }

        let adj = Rgba8::rgba(
            (orig.r as f32 + er * strength).round().clamp(0.0, 255.0) as u8,
            (orig.g as f32 + eg * strength).round().clamp(0.0, 255.0) as u8,
            (orig.b as f32 + eb * strength).round().clamp(0.0, 255.0) as u8,
            orig.a,
        );

        let pal_idx = canvas.palette().nearest_opaque(adj);
        canvas.set_pixel(x as i32, y as i32, pal_idx);

        if orig.a < 128 {
            err_buf[head] = [0.0, 0.0, 0.0];
        } else {
            let chosen = canvas.palette().get(pal_idx).unwrap_or(adj);
            err_buf[head] = [
                orig.r as f32 - chosen.r as f32,
                orig.g as f32 - chosen.g as f32,
                orig.b as f32 - chosen.b as f32,
            ];
        }
        head = (head + 1) % Q;
    }

    Ok(())
}

#[inline]
fn hilbert_d2xy(n: u32, mut d: u64) -> (u32, u32) {
    let mut x = 0u32;
    let mut y = 0u32;
    let mut s = 1u32;
    while s < n {
        let rx = 1 & (d / 2) as u32;
        let ry = 1 & ((d as u32) ^ rx);
        if ry == 0 {
            if rx == 1 {
                x = s - 1 - x;
                y = s - 1 - y;
            }
            std::mem::swap(&mut x, &mut y);
        }
        x += s * rx;
        y += s * ry;
        d /= 4;
        s <<= 1;
    }
    (x, y)
}

/// Yliluoma's Ordered Dithering (Algorithm 1):
/// For arbitrary non-uniform palettes, finds the optimal pair `(P_a, P_b)` and mix ratio `r`
/// in Oklab perceptual space (with a contrast penalty to prevent noisy checkerboard pairs),
/// then selects between `P_a` and `P_b` using `matrix`.
pub fn quantize_yliluoma(
    canvas: &mut IndexedCanvas,
    rgba: &[Rgba8],
    matrix: OrderedMatrix,
) -> Result<(), String> {
    let w = canvas.width() as usize;
    let h = canvas.height() as usize;
    if rgba.len() != w * h {
        return Err(format!(
            "rgba buffer length {} != canvas size {}",
            rgba.len(),
            w * h
        ));
    }

    let pal = canvas.palette();
    let transparent_index = pal.transparent_index;
    let opaque_indices: Vec<u8> = (0..pal.len())
        .filter(|&i| {
            Some(i as u8) != transparent_index && pal.get(i as u8).map(|c| c.a > 0).unwrap_or(false)
        })
        .map(|i| i as u8)
        .collect();

    if opaque_indices.is_empty() {
        return Err("palette has no opaque colors".into());
    }

    let oklabs: Vec<crate::color::Oklab> = opaque_indices
        .iter()
        .map(|&idx| pal.get(idx).unwrap().to_oklab())
        .collect();

    for y in 0..h {
        for x in 0..w {
            let orig = rgba[y * w + x];
            if let Some(ti) = transparent_index {
                if orig.a < 128 {
                    canvas.set_pixel(x as i32, y as i32, ti);
                    continue;
                }
            }
            let target = orig.to_oklab();
            let mut best_a = opaque_indices[0];
            let mut best_b = opaque_indices[0];
            let mut best_ratio = 0.0f32;
            let mut best_err = f32::INFINITY;

            for ia in 0..opaque_indices.len() {
                let ca = oklabs[ia];
                // Single color candidate
                let err_self = target.dist_sq(ca);
                if err_self < best_err {
                    best_err = err_self;
                    best_a = opaque_indices[ia];
                    best_b = opaque_indices[ia];
                    best_ratio = 0.0;
                }
                for ib in (ia + 1)..opaque_indices.len() {
                    let cb = oklabs[ib];
                    let dl = cb.l - ca.l;
                    let da = cb.a - ca.a;
                    let db = cb.b - ca.b;
                    let pair_len_sq = dl * dl + da * da + db * db;
                    if pair_len_sq < 1e-6 {
                        continue;
                    }
                    let proj = ((target.l - ca.l) * dl
                        + (target.a - ca.a) * da
                        + (target.b - ca.b) * db)
                        / pair_len_sq;
                    let r = proj.clamp(0.0, 1.0);
                    let mix = crate::color::Oklab {
                        l: ca.l + dl * r,
                        a: ca.a + da * r,
                        b: ca.b + db * r,
                    };
                    // Small contrast penalty discourages mixing two wildly distant colors.
                    let err = target.dist_sq(mix) + 0.08 * pair_len_sq * r * (1.0 - r);
                    if err < best_err {
                        best_err = err;
                        best_a = opaque_indices[ia];
                        best_b = opaque_indices[ib];
                        best_ratio = r;
                    }
                }
            }

            let chosen = if best_ratio > matrix.threshold(x as u32, y as u32) {
                best_b
            } else {
                best_a
            };
            canvas.set_pixel(x as i32, y as i32, chosen);
        }
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::palette::Palette;

    #[test]
    fn bayer_ramp_stays_within_ramp() {
        let ramp = [0u8, 1, 2, 3];
        for y in 0..8 {
            for x in 0..8 {
                let c = dither_ramp_pixel(x, y, 0.5, &ramp, OrderedMatrix::Bayer4x4);
                assert!(ramp.contains(&c));
            }
        }
    }

    #[test]
    fn floyd_steinberg_preserves_palette_limit() {
        let mut c = IndexedCanvas::new(16, 16, Palette::gameboy_4(), 0).unwrap();
        let mut rgba = Vec::with_capacity(256);
        for y in 0..16 {
            for x in 0..16 {
                let v = ((x + y) * 8).min(255) as u8;
                rgba.push(Rgba8::rgb(v, v, v));
            }
        }
        quantize_error_diffusion(&mut c, &rgba, ErrorDiffusionKernel::FloydSteinberg, 1.0, true)
            .unwrap();
        assert!(c.validate_palette_lock().unwrap() <= 4);
    }

    #[test]
    fn blue_noise_riemersma_and_yliluoma_respect_palette_lock() {
        let mut rgba = Vec::with_capacity(256);
        for y in 0..16 {
            for x in 0..16 {
                rgba.push(Rgba8::rgb((x * 16) as u8, (y * 16) as u8, 128));
            }
        }
        let mut c1 = IndexedCanvas::new(16, 16, Palette::db16(), 0).unwrap();
        quantize_riemersma(&mut c1, &rgba, 0.9).unwrap();
        assert!(c1.validate_palette_lock().unwrap() <= 16);

        let mut c2 = IndexedCanvas::new(16, 16, Palette::db16(), 0).unwrap();
        quantize_yliluoma(&mut c2, &rgba, OrderedMatrix::BlueNoise).unwrap();
        assert!(c2.validate_palette_lock().unwrap() <= 16);
    }
}
