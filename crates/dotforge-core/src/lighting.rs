use crate::canvas::IndexedCanvas;
use crate::color::{Oklab, Rgba8};
use crate::dither::OrderedMatrix;
use crate::palette::Palette;
use serde::{Deserialize, Serialize};
use std::f32::consts::TAU;

/// Blending math used before palette-locked Oklab + ordered dither quantization.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum LightBlendMode {
    /// Linear RGB additive light (`base + light * weight`).
    Additive,
    /// Soft screen blend (`1 - (1 - base) * (1 - light * weight)`), avoids harsh clipping.
    Screen,
    /// Lerps base toward light tint (`lerp(base, light, weight)`).
    Tint,
}

impl Default for LightBlendMode {
    fn default() -> Self {
        Self::Screen
    }
}

/// Configuration for a dynamic 2D point light with optional raycast shadows, orbit, and flicker/pulse.
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct PointLightSpec {
    pub x: f32,
    pub y: f32,
    pub radius: f32,
    /// Light color in `#RRGGBB` format.
    pub color: String,
    #[serde(default = "default_intensity")]
    pub intensity: f32,
    #[serde(default = "default_falloff")]
    pub falloff: f32,
    #[serde(default)]
    pub blend: LightBlendMode,
    #[serde(default = "default_matrix")]
    pub matrix: OrderedMatrix,
    /// Optional circular orbit radius around `(x, y)` over one seamless loop.
    #[serde(default)]
    pub orbit_radius: f32,
    #[serde(default)]
    pub orbit_phase_offset: f32,
    #[serde(default = "default_one")]
    pub orbit_cycles: f32,
    /// Subtle intensity pulsing (e.g. torch flicker or crystal breathing).
    #[serde(default)]
    pub pulse_amp: f32,
    #[serde(default = "default_two")]
    pub pulse_cycles: f32,
    /// Cast 2D Bresenham raycast shadows against `casts_shadow` layers and/or `occluder_indices`.
    #[serde(default)]
    pub cast_shadows: bool,
    /// Extra palette indices treated as shadow casters (in addition to `casts_shadow` layer mask).
    #[serde(default)]
    pub occluder_indices: Vec<u8>,
    /// Light disk radius in pixels for multi-ray soft penumbra (`0.0` = crisp hard pixel shadow).
    #[serde(default)]
    pub soft_radius: f32,
    /// Fraction of light that leaks onto the front-facing edge of an occluder (`0.0..=1.0`).
    #[serde(default = "default_front_lit")]
    pub occluder_front_lit: f32,
    /// Optional palette indices that receive no light modification (e.g., pure emissive cores).
    #[serde(default)]
    pub exclude_indices: Vec<u8>,
    /// Optional subset of palette indices this light is allowed to map into (prevents warm/cool
    /// cross-hue dot contamination on tight palettes; empty = full palette).
    #[serde(default)]
    pub palette_subset: Vec<u8>,
}

fn default_intensity() -> f32 {
    1.0
}
fn default_falloff() -> f32 {
    1.5
}
fn default_matrix() -> OrderedMatrix {
    OrderedMatrix::Bayer4x4
}
fn default_one() -> f32 {
    1.0
}
fn default_two() -> f32 {
    2.0
}
fn default_front_lit() -> f32 {
    0.85
}

impl PointLightSpec {
    /// Evaluate dynamic `(x, y, effective_intensity)` at loop `phase ∈ [0, 1)`.
    pub fn eval_at(&self, phase: f32) -> (f32, f32, f32) {
        let p = phase.rem_euclid(1.0);
        let (lx, ly) = if self.orbit_radius.abs() > 1e-4 {
            let theta = TAU * (p * self.orbit_cycles.round().max(1.0) + self.orbit_phase_offset);
            (
                self.x + theta.cos() * self.orbit_radius,
                self.y + theta.sin() * self.orbit_radius,
            )
        } else {
            (self.x, self.y)
        };

        let pulse = if self.pulse_amp.abs() > 1e-4 {
            let cyc = self.pulse_cycles.round().max(1.0);
            let s1 = (TAU * (p * cyc + self.orbit_phase_offset)).sin();
            let s2 = (TAU * (p * cyc * 2.0 + 0.37)).sin() * 0.35;
            1.0 + self.pulse_amp * (s1 * 0.74 + s2)
        } else {
            1.0
        };

        (lx, ly, (self.intensity * pulse).max(0.0))
    }
}

/// Precomputed palette Oklab lookup for fast palette-locked dithering during lighting passes.
struct PaletteLut {
    indices: Vec<u8>,
    oklabs: Vec<Oklab>,
}

impl PaletteLut {
    fn from_palette(pal: &Palette, subset: &[u8]) -> Self {
        let mut indices = Vec::with_capacity(pal.len());
        let mut oklabs = Vec::with_capacity(pal.len());
        for i in 0..pal.len() {
            let idx = i as u8;
            if Some(idx) == pal.transparent_index {
                continue;
            }
            if !subset.is_empty() && !subset.contains(&idx) {
                continue;
            }
            if let Some(c) = pal.get(idx) {
                if c.a > 0 {
                    indices.push(idx);
                    oklabs.push(c.to_oklab());
                }
            }
        }
        Self { indices, oklabs }
    }

    /// Map a target RGB color strictly into the fixed palette using Oklab nearest + 2nd-color
    /// segment projection with ordered dithering (fast O(N) per pixel, zero off-palette colors).
    #[inline]
    fn dither_to_palette(&self, target: Rgba8, x: u32, y: u32, matrix: OrderedMatrix) -> u8 {
        if self.indices.is_empty() {
            return 0;
        }
        let t_ok = target.to_oklab();

        // 1. Find nearest palette color `a`.
        let mut best_a = 0usize;
        let mut best_da = f32::INFINITY;
        for (i, &c) in self.oklabs.iter().enumerate() {
            let d = t_ok.dist_sq(c);
            if d < best_da {
                best_da = d;
                best_a = i;
            }
        }

        // When a tight 32-64 color palette already matches closely, keep clean solid clusters
        // instead of adding unnecessary sparse dithering specks.
        let clean_snap_thresh = if self.indices.len() >= 32 { 0.00055 } else { 0.00008 };
        if matrix == OrderedMatrix::None || best_da < clean_snap_thresh {
            return self.indices[best_a];
        }

        // 2. Find optimal partner color `b` so `(1 - r) * a + r * b` best approximates `target`
        // without creating jarring high-contrast checkerboards.
        let ca = self.oklabs[best_a];
        let mut best_b = best_a;
        let mut best_r = 0.0f32;
        let mut best_err = best_da;
        let max_pair_dist = if self.indices.len() >= 32 { 0.09 } else { 0.22 };

        for (ib, &cb) in self.oklabs.iter().enumerate() {
            if ib == best_a {
                continue;
            }
            let dl = cb.l - ca.l;
            let da = cb.a - ca.a;
            let db = cb.b - ca.b;
            let pair_len_sq = dl * dl + da * da + db * db;
            if pair_len_sq < 1e-6 || pair_len_sq > max_pair_dist {
                // Reject wildly distant pairs that would look grainy instead of smooth.
                continue;
            }
            let proj = ((t_ok.l - ca.l) * dl + (t_ok.a - ca.a) * da + (t_ok.b - ca.b) * db)
                / pair_len_sq;
            if proj <= 0.02 || proj >= 0.98 {
                continue;
            }
            let mix = Oklab {
                l: ca.l + dl * proj,
                a: ca.a + da * proj,
                b: ca.b + db * proj,
            };
            let err = t_ok.dist_sq(mix) + 0.06 * pair_len_sq * proj * (1.0 - proj);
            if err < best_err {
                best_err = err;
                best_b = ib;
                best_r = proj;
            }
        }

        if best_b != best_a && best_r > matrix.threshold(x, y) {
            self.indices[best_b]
        } else {
            self.indices[best_a]
        }
    }
}

#[inline]
fn blend_rgb(base: Rgba8, light: Rgba8, w: f32, mode: LightBlendMode) -> Rgba8 {
    let br = base.r as f32 / 255.0;
    let bg = base.g as f32 / 255.0;
    let bb = base.b as f32 / 255.0;
    let lr = light.r as f32 / 255.0;
    let lg = light.g as f32 / 255.0;
    let lb = light.b as f32 / 255.0;
    let w = w.clamp(0.0, 2.0);

    let (r, g, b) = match mode {
        LightBlendMode::Additive => (
            (br + lr * w).clamp(0.0, 1.0),
            (bg + lg * w).clamp(0.0, 1.0),
            (bb + lb * w).clamp(0.0, 1.0),
        ),
        LightBlendMode::Screen => {
            let sw = w.clamp(0.0, 1.0);
            (
                1.0 - (1.0 - br) * (1.0 - lr * sw),
                1.0 - (1.0 - bg) * (1.0 - lg * sw),
                1.0 - (1.0 - bb) * (1.0 - lb * sw),
            )
        }
        LightBlendMode::Tint => {
            let tw = w.clamp(0.0, 1.0);
            (
                br + (lr - br) * tw,
                bg + (lg - bg) * tw,
                bb + (lb - bb) * tw,
            )
        }
    };

    Rgba8::rgba(
        (r * 255.0).round().clamp(0.0, 255.0) as u8,
        (g * 255.0).round().clamp(0.0, 255.0) as u8,
        (b * 255.0).round().clamp(0.0, 255.0) as u8,
        base.a,
    )
}

/// Integer Bresenham 2D raycast from `(x0, y0)` to `(x1, y1)`.
/// Checks occluders strictly *before* the destination pixel `(x1, y1)` so the front-facing
/// surface of a pillar/wall receives light while everything behind it falls into shadow.
#[inline]
fn ray_clear(
    x0: i32,
    y0: i32,
    x1: i32,
    y1: i32,
    w: i32,
    h: i32,
    occluders: &[bool],
) -> bool {
    let mut cx = x0;
    let mut cy = y0;
    let dx = (x1 - x0).abs();
    let sx = if x0 < x1 { 1 } else { -1 };
    let dy = -(y1 - y0).abs();
    let sy = if y0 < y1 { 1 } else { -1 };
    let mut err = dx + dy;

    let mut first = true;
    loop {
        if cx == x1 && cy == y1 {
            return true;
        }
        // Skip the very first light origin pixel so a light placed near/on a sconce isn't self-blocked.
        if !first && cx >= 0 && cy >= 0 && cx < w && cy < h && occluders[(cy * w + cx) as usize] {
            return false;
        }
        first = false;

        let e2 = 2 * err;
        if e2 >= dy {
            err += dy;
            cx += sx;
        }
        if e2 <= dx {
            err += dx;
            cy += sy;
        }
    }
}

/// Evaluate shadow visibility in `[0.0, 1.0]` using either 1-ray (crisp hard shadow)
/// or 5-sample light disk (dithered soft penumbra).
#[inline]
fn sample_visibility(
    lx: f32,
    ly: f32,
    tx: i32,
    ty: i32,
    w: i32,
    h: i32,
    occluders: &[bool],
    soft_radius: f32,
) -> f32 {
    let lx0 = lx.round() as i32;
    let ly0 = ly.round() as i32;
    if soft_radius <= 0.4 {
        return if ray_clear(lx0, ly0, tx, ty, w, h, occluders) {
            1.0
        } else {
            0.0
        };
    }

    // 5-tap disk perpendicular/cardinal around light center for soft pixel-art penumbra.
    let r = soft_radius;
    let samples = [
        (lx, ly),
        (lx + r, ly),
        (lx - r, ly),
        (lx, ly + r),
        (lx, ly - r),
    ];
    let mut lit = 0.0f32;
    for (sx, sy) in samples {
        if ray_clear(sx.round() as i32, sy.round() as i32, tx, ty, w, h, occluders) {
            lit += 0.2;
        }
    }
    lit
}

/// Apply a single dynamic 2D point light (with optional 2D raycast shadows) strictly within the canvas palette.
pub fn apply_point_light(
    canvas: &mut IndexedCanvas,
    spec: &PointLightSpec,
    layer_occluders: Option<&[bool]>,
    phase: f32,
) -> Result<(), String> {
    let light_rgb = Rgba8::from_hex(&spec.color)?;
    let (lx, ly, eff_intensity) = spec.eval_at(phase);
    if eff_intensity <= 0.001 || spec.radius <= 0.5 {
        return Ok(());
    }

    let w = canvas.width() as i32;
    let h = canvas.height() as i32;
    let total = (w * h) as usize;
    let lut = PaletteLut::from_palette(canvas.palette(), &spec.palette_subset);
    let snapshot = canvas.pixels().to_vec();

    // Build combined occluder grid if shadows are enabled.
    let occluder_grid: Option<Vec<bool>> = if spec.cast_shadows {
        let mut grid = vec![false; total];
        if let Some(mask) = layer_occluders {
            if mask.len() == total {
                grid.copy_from_slice(mask);
            }
        }
        if !spec.occluder_indices.is_empty() {
            for (i, &idx) in snapshot.iter().enumerate() {
                if spec.occluder_indices.contains(&idx) {
                    grid[i] = true;
                }
            }
        }
        Some(grid)
    } else {
        None
    };

    let r = spec.radius;
    let r2 = r * r;
    let x_min = ((lx - r).floor() as i32).max(0);
    let x_max = ((lx + r).ceil() as i32).min(w - 1);
    let y_min = ((ly - r).floor() as i32).max(0);
    let y_max = ((ly + r).ceil() as i32).min(h - 1);

    for y in y_min..=y_max {
        for x in x_min..=x_max {
            let dx = x as f32 + 0.5 - lx;
            let dy = y as f32 + 0.5 - ly;
            let d2 = dx * dx + dy * dy;
            if d2 > r2 {
                continue;
            }

            let lin = (y * w + x) as usize;
            let base_idx = snapshot[lin];
            if spec.exclude_indices.contains(&base_idx) {
                continue;
            }
            if Some(base_idx) == canvas.palette().transparent_index {
                continue;
            }

            let mut vis = 1.0f32;
            if let Some(ref grid) = occluder_grid {
                let is_occ = grid[lin];
                vis = sample_visibility(lx, ly, x, y, w, h, grid, spec.soft_radius);
                if is_occ {
                    // Front-facing occluder pixels catch a controlled highlight; deeper interior stays dark.
                    vis *= spec.occluder_front_lit.clamp(0.0, 1.0);
                }
                if vis <= 0.001 {
                    continue;
                }
            }

            let dist_norm = (d2.sqrt() / r).clamp(0.0, 1.0);
            let atten = (1.0 - dist_norm).powf(spec.falloff.max(0.25));
            let weight = atten * eff_intensity * vis;
            if weight <= 0.015 {
                continue;
            }

            let base_rgb = canvas.palette().get(base_idx).unwrap_or(Rgba8::TRANSPARENT);
            let target_rgb = blend_rgb(base_rgb, light_rgb, weight, spec.blend);
            let lit_idx = lut.dither_to_palette(target_rgb, x as u32, y as u32, spec.matrix);
            canvas.set_pixel(x, y, lit_idx);
        }
    }

    Ok(())
}

/// Darken the canvas (or a region) toward an ambient shadow color before applying lights,
/// creating high-contrast dungeon/night atmospheres while staying strictly within the palette.
#[allow(clippy::too_many_arguments)]
pub fn apply_ambient_darken(
    canvas: &mut IndexedCanvas,
    tint_hex: &str,
    strength: f32,
    matrix: OrderedMatrix,
    exclude_indices: &[u8],
) -> Result<(), String> {
    let tint = Rgba8::from_hex(tint_hex)?;
    let strength = strength.clamp(0.0, 1.0);
    if strength <= 0.001 {
        return Ok(());
    }
    let lut = PaletteLut::from_palette(canvas.palette(), &[]);
    let w = canvas.width();
    let h = canvas.height();
    let snapshot = canvas.pixels().to_vec();

    for y in 0..h {
        for x in 0..w {
            let idx = snapshot[(y * w + x) as usize];
            if exclude_indices.contains(&idx) || Some(idx) == canvas.palette().transparent_index {
                continue;
            }
            let base = canvas.palette().get(idx).unwrap_or(Rgba8::TRANSPARENT);
            let target = blend_rgb(base, tint, strength, LightBlendMode::Tint);
            let mapped = lut.dither_to_palette(target, x, y, matrix);
            canvas.set_pixel(x as i32, y as i32, mapped);
        }
    }
    Ok(())
}

/// Palette-locked emissive bloom: spreads a soft dithered glow halo around pixels whose
/// palette index is listed in `emissive_indices`.
#[allow(clippy::too_many_arguments)]
pub fn apply_emissive_bloom(
    canvas: &mut IndexedCanvas,
    emissive_indices: &[u8],
    radius: i32,
    intensity: f32,
    tint_hex: Option<&str>,
    matrix: OrderedMatrix,
) -> Result<(), String> {
    if emissive_indices.is_empty() || radius <= 0 || intensity <= 0.001 {
        return Ok(());
    }
    let custom_tint = match tint_hex {
        Some(h) => Some(Rgba8::from_hex(h)?),
        None => None,
    };
    let w = canvas.width() as i32;
    let h = canvas.height() as i32;
    let snapshot = canvas.pixels().to_vec();
    let lut = PaletteLut::from_palette(canvas.palette(), &[]);

    // Collect emissive pixel positions (typically sparse: cores, torches, runes, crystals).
    let mut sources: Vec<(i32, i32, Rgba8)> = Vec::new();
    for y in 0..h {
        for x in 0..w {
            let idx = snapshot[(y * w + x) as usize];
            if emissive_indices.contains(&idx) {
                let col = custom_tint
                    .unwrap_or_else(|| canvas.palette().get(idx).unwrap_or(Rgba8::rgb(255, 255, 255)));
                sources.push((x, y, col));
            }
        }
    }
    if sources.is_empty() {
        return Ok(());
    }

    let r = radius as f32;
    let r2 = r * r;
    // Accumulate strongest glow contribution per pixel.
    let mut glow_w = vec![0.0f32; (w * h) as usize];
    let mut glow_col = vec![Rgba8::TRANSPARENT; (w * h) as usize];

    for (sx, sy, col) in sources {
        let x0 = (sx - radius).max(0);
        let x1 = (sx + radius).min(w - 1);
        let y0 = (sy - radius).max(0);
        let y1 = (sy + radius).min(h - 1);
        for y in y0..=y1 {
            for x in x0..=x1 {
                let dx = (x - sx) as f32;
                let dy = (y - sy) as f32;
                let d2 = dx * dx + dy * dy;
                if d2 <= 0.5 || d2 > r2 {
                    continue;
                }
                let fall = (1.0 - d2.sqrt() / r).powf(1.8) * intensity;
                let lin = (y * w + x) as usize;
                if fall > glow_w[lin] {
                    glow_w[lin] = fall;
                    glow_col[lin] = col;
                }
            }
        }
    }

    for y in 0..h {
        for x in 0..w {
            let lin = (y * w + x) as usize;
            let gw = glow_w[lin];
            if gw <= 0.03 {
                continue;
            }
            let base_idx = snapshot[lin];
            if emissive_indices.contains(&base_idx) {
                continue;
            }
            let base = canvas.palette().get(base_idx).unwrap_or(Rgba8::TRANSPARENT);
            let target = blend_rgb(base, glow_col[lin], gw, LightBlendMode::Screen);
            let mapped = lut.dither_to_palette(target, x as u32, y as u32, matrix);
            canvas.set_pixel(x, y, mapped);
        }
    }

    Ok(())
}

/// Dynamic directional rim lighting: highlights 1px edges of `casts_shadow` occluders that
/// face the light source and are visible via 2D raycast.
#[allow(clippy::too_many_arguments)]
pub fn apply_dynamic_rim_light(
    canvas: &mut IndexedCanvas,
    light: &PointLightSpec,
    layer_occluders: &[bool],
    rim_index: u8,
    phase: f32,
) {
    let w = canvas.width() as i32;
    let h = canvas.height() as i32;
    if layer_occluders.len() != (w * h) as usize {
        return;
    }
    let (lx, ly, eff_intensity) = light.eval_at(phase);
    if eff_intensity <= 0.05 {
        return;
    }

    let r = light.radius;
    let r2 = r * r;
    let lx0 = lx.round() as i32;
    let ly0 = ly.round() as i32;

    for y in 1..(h - 1) {
        for x in 1..(w - 1) {
            let lin = (y * w + x) as usize;
            if !layer_occluders[lin] {
                continue;
            }
            let dx = x as f32 + 0.5 - lx;
            let dy = y as f32 + 0.5 - ly;
            let d2 = dx * dx + dy * dy;
            if d2 > r2 || d2 < 1.0 {
                continue;
            }

            // Estimate outward normal from occluder boundary (points toward non-occluder neighbors).
            let mut nx = 0i32;
            let mut ny = 0i32;
            let mut is_edge = false;
            for (ox, oy) in [(1, 0), (-1, 0), (0, 1), (0, -1)] {
                if !layer_occluders[((y + oy) * w + (x + ox)) as usize] {
                    is_edge = true;
                    nx += ox;
                    ny += oy;
                }
            }
            if !is_edge {
                continue;
            }

            // Outward normal must face toward the light (`dot(normal, to_light) > 0`).
            let to_lx = -dx;
            let to_ly = -dy;
            let dot = nx as f32 * to_lx + ny as f32 * to_ly;
            if dot <= 0.0 {
                continue;
            }

            if ray_clear(lx0, ly0, x, y, w, h, layer_occluders) {
                let atten = (1.0 - d2.sqrt() / r).clamp(0.0, 1.0);
                if atten * eff_intensity > 0.22 {
                    canvas.set_pixel(x, y, rim_index);
                }
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn raycast_blocks_behind_pillar_and_preserves_palette_lock() {
        let pal = Palette::db16();
        let mut c = IndexedCanvas::new(32, 32, pal, 0).unwrap();
        // Place a 4x4 shadow-casting pillar at x=14..18, y=14..18
        let mut occ = vec![false; 32 * 32];
        for y in 14..18 {
            for x in 14..18 {
                occ[y * 32 + x] = true;
                c.set_pixel(x as i32, y as i32, 2);
            }
        }
        let spec = PointLightSpec {
            x: 6.0,
            y: 16.0,
            radius: 26.0,
            color: "#ffdd88".into(),
            intensity: 1.2,
            falloff: 1.2,
            blend: LightBlendMode::Additive,
            matrix: OrderedMatrix::Bayer4x4,
            orbit_radius: 0.0,
            orbit_phase_offset: 0.0,
            orbit_cycles: 1.0,
            pulse_amp: 0.0,
            pulse_cycles: 1.0,
            cast_shadows: true,
            occluder_indices: vec![],
            soft_radius: 0.0,
            occluder_front_lit: 0.9,
            exclude_indices: vec![],
            palette_subset: vec![],
        };
        apply_point_light(&mut c, &spec, Some(&occ), 0.0).unwrap();
        assert!(c.validate_palette_lock().unwrap() <= 16);
        // Pixel directly behind the pillar at (24, 16) must remain unlit (index 0).
        assert_eq!(c.get_pixel(24, 16), Some(0));
        // Pixel in clear line of sight at (10, 16) must be lit (> 0).
        assert_ne!(c.get_pixel(10, 16), Some(0));
    }
}
