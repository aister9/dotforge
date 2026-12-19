//! Palette-locked complementary color techniques for native-grid pixel art:
//! 1. `ComplementaryShade` — Hue-shifted complementary shadows, highlights, and rim lights.
//! 2. `ComplementaryDither` — Optical mixing / divisionism dithering using complementary pairs.
//! 3. `ColorVibration` & `ChromaticAberration` — Simultaneous contrast, chromostereopsis, and
//!    palette-locked complementary channel split effects.

use crate::canvas::IndexedCanvas;
use crate::color::{Oklab, Rgba8};
use crate::dither::{dither_ramp_pixel, GradientDir, OrderedMatrix};
use crate::palette::Palette;
use serde::{Deserialize, Serialize};
use std::f32::consts::{PI, TAU};

#[derive(Debug, Clone)]
struct PaletteEntry {
    index: u8,
    ok: Oklab,
    lch: (f32, f32, f32),
}

fn build_entries(
    pal: &Palette,
    subset: &[u8],
    allow_transparent: bool,
) -> Result<Vec<PaletteEntry>, String> {
    if !subset.is_empty() {
        for &idx in subset {
            if idx as usize >= pal.len() {
                return Err(format!("palette subset index {idx} outside palette"));
            }
        }
    }
    let mut entries = Vec::with_capacity(pal.len());
    for i in 0..pal.len() {
        let idx = i as u8;
        if !allow_transparent && Some(idx) == pal.transparent_index {
            continue;
        }
        if !subset.is_empty() && !subset.contains(&idx) {
            continue;
        }
        if let Some(rgb) = pal.get(idx) {
            if !allow_transparent && rgb.a == 0 {
                continue;
            }
            let ok = rgb.to_oklab();
            let lch = ok.to_lch();
            entries.push(PaletteEntry {
                index: idx,
                ok,
                lch,
            });
        }
    }
    if entries.is_empty() {
        return Err("no eligible opaque palette colors available".into());
    }
    Ok(entries)
}

fn validate_mask(pal: &Palette, indices: &[u8], name: &str) -> Result<[bool; 256], String> {
    if indices.is_empty() {
        return Err(format!("{name} requires a nonempty palette index list"));
    }
    let mut table = [false; 256];
    for &idx in indices {
        if idx as usize >= pal.len() {
            return Err(format!("{name} index {idx} outside palette"));
        }
        table[idx as usize] = true;
    }
    Ok(table)
}

fn validate_index(pal: &Palette, idx: u8, name: &str) -> Result<(), String> {
    if idx as usize >= pal.len() {
        return Err(format!("{name} index {idx} outside palette"));
    }
    Ok(())
}

fn region_bounds(canvas: &IndexedCanvas, region: Option<[u32; 4]>) -> [u32; 4] {
    let [x, y, w, h] = region.unwrap_or([0, 0, canvas.width(), canvas.height()]);
    [
        x.min(canvas.width()),
        y.min(canvas.height()),
        x.saturating_add(w).min(canvas.width()),
        y.saturating_add(h).min(canvas.height()),
    ]
}

fn nearest_entry(entries: &[PaletteEntry], target: Oklab) -> &PaletteEntry {
    let mut best = &entries[0];
    let mut best_d = f32::INFINITY;
    for e in entries {
        let d = target.dist_sq(e.ok);
        if d < best_d {
            best_d = d;
            best = e;
        }
    }
    best
}

/// Map `target` strictly into `entries` using optional ordered pair dithering.
fn map_to_palette(
    entries: &[PaletteEntry],
    target: Oklab,
    x: u32,
    y: u32,
    matrix: OrderedMatrix,
) -> u8 {
    let mut best_a = 0usize;
    let mut best_da = f32::INFINITY;
    for (i, e) in entries.iter().enumerate() {
        let d = target.dist_sq(e.ok);
        if d < best_da {
            best_da = d;
            best_a = i;
        }
    }
    if matrix == OrderedMatrix::None || best_da < 0.00015 || entries.len() == 1 {
        return entries[best_a].index;
    }

    let ca = entries[best_a].ok;
    let mut best_b = best_a;
    let mut best_r = 0.0f32;
    let mut best_err = best_da;

    for (ib, eb) in entries.iter().enumerate() {
        if ib == best_a {
            continue;
        }
        let cb = eb.ok;
        let dl = cb.l - ca.l;
        let da = cb.a - ca.a;
        let db = cb.b - ca.b;
        let len_sq = dl * dl + da * da + db * db;
        if len_sq < 1e-6 || len_sq > 0.065 {
            continue;
        }
        let proj = ((target.l - ca.l) * dl + (target.a - ca.a) * da + (target.b - ca.b) * db)
            / len_sq;
        if proj <= 0.04 || proj >= 0.96 {
            continue;
        }
        let mix = Oklab {
            l: ca.l + dl * proj,
            a: ca.a + da * proj,
            b: ca.b + db * proj,
        };
        let err = target.dist_sq(mix) + 0.08 * len_sq * proj * (1.0 - proj);
        if err < best_err {
            best_err = err;
            best_b = ib;
            best_r = proj;
        }
    }

    if best_b != best_a && best_r > matrix.threshold(x, y) {
        entries[best_b].index
    } else {
        entries[best_a].index
    }
}

/// Find the palette color that forms the strongest perceptual complement to `base_idx`
/// (prefers hues near `base_hue + 180°` with healthy chroma and readable lightness).
pub fn find_complementary_index(
    pal: &Palette,
    base_idx: u8,
    subset: &[u8],
) -> Result<u8, String> {
    validate_index(pal, base_idx, "base_color")?;
    let base_ok = pal.get(base_idx).unwrap().to_oklab();
    let (base_l, base_c, base_h) = base_ok.to_lch();
    let entries = build_entries(pal, subset, false)?;
    let target_h = if base_c < 0.025 {
        // Low-chroma neutral falls back to vivid warm/cool split.
        35.0f32.to_radians()
    } else {
        base_h + PI
    };

    let mut best_idx = entries[0].index;
    let mut best_score = f32::NEG_INFINITY;
    for e in &entries {
        if e.index == base_idx && entries.len() > 1 {
            continue;
        }
        let (el, ec, eh) = e.lch;
        let hue_err = Oklab::hue_distance_rad(eh, target_h) / PI; // 0 = exact complement
        let luma_dist = (el - base_l).abs();
        let score = (1.0 - hue_err) * 2.2 + ec * 3.0 - (luma_dist - 0.12).abs() * 0.4;
        if score > best_score {
            best_score = score;
            best_idx = e.index;
        }
    }
    Ok(best_idx)
}

/// Generate a complementary hue-shifted ramp in Oklch:
/// shadows bend toward `base_hue + shadow_shift_deg` (default `160°`, rich complementary cool shadow)
/// while highlights bend toward `highlight_shift_deg` (default `-25°`, crisp warm/opposite key light).
pub fn generate_complementary_ramp(
    base: Rgba8,
    steps: usize,
    dark_l: f32,
    light_l: f32,
    shadow_shift_deg: f32,
    highlight_shift_deg: f32,
    chroma_boost: f32,
) -> Vec<Rgba8> {
    if steps == 0 {
        return Vec::new();
    }
    if steps == 1 {
        return vec![base];
    }
    let (_, base_c, base_h) = base.to_oklab().to_lch();
    let shadow_h = base_h + shadow_shift_deg.to_radians();
    let high_h = base_h + highlight_shift_deg.to_radians();
    let boost = chroma_boost.max(0.0);

    (0..steps)
        .map(|i| {
            let t = i as f32 / (steps - 1) as f32;
            let l = dark_l + (light_l - dark_l) * t;
            let h = if t < 0.5 {
                let u = t * 2.0;
                Oklab::lerp_hue_rad(shadow_h, base_h, u)
            } else {
                let u = (t - 0.5) * 2.0;
                Oklab::lerp_hue_rad(base_h, high_h, u)
            };
            // Keep chroma richer in shadows & midtones, taper gently toward specular white.
            let c_env = if t < 0.5 {
                0.85 + 0.25 * (t * 2.0)
            } else {
                1.10 - 0.40 * ((t - 0.5) * 2.0)
            };
            Oklab::from_lch(l, base_c * boost * c_env, h).to_rgba8()
        })
        .collect()
}

// ---------------------------------------------------------------------------
// 1. Complementary Shading & Hue Shifting
// ---------------------------------------------------------------------------

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum ComplementShadeMode {
    /// Remap existing tones based on their Oklab lightness relative to the active region.
    Luminance,
    /// Compute directional shading and rim light from silhouette mask normals.
    Directional,
}

impl Default for ComplementShadeMode {
    fn default() -> Self {
        Self::Luminance
    }
}

/// Hue-shifted complementary shading pass: pushes shadows toward a complementary hue
/// (or explicit `shadow_tint`), pushes highlights toward a warm/opposing hue (or `highlight_tint`),
/// and optionally adds a crisp 1px complementary rim light along the silhouette.
#[derive(Debug, Clone, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct ComplementaryShade {
    #[serde(default)]
    pub only_on: Option<Vec<u8>>,
    #[serde(default)]
    pub palette_subset: Vec<u8>,
    #[serde(default)]
    pub mode: ComplementShadeMode,
    /// Light direction vector `[dx, dy]` pointing *toward* the key light.
    #[serde(default = "default_light_dir")]
    pub light_dir: [f32; 2],
    /// Optional explicit highlight tint (`#RRGGBB`); defaults to warm shift opposite shadow.
    #[serde(default)]
    pub highlight_tint: Option<String>,
    /// Optional explicit shadow tint (`#RRGGBB`); defaults to each pixel's Oklch complement.
    #[serde(default)]
    pub shadow_tint: Option<String>,
    /// Blend strength of the hue-shifted complementary effect (`0.0..=1.0`).
    #[serde(default = "default_shade_strength")]
    pub strength: f32,
    /// Chroma multiplier applied while shifting so shadows stay vivid instead of muddy gray.
    #[serde(default = "default_chroma_boost")]
    pub chroma_boost: f32,
    /// Pixel penetration depth for `directional` mode silhouette shading.
    #[serde(default = "default_edge_depth")]
    pub edge_depth: f32,
    /// Lightness delta applied from shadow (-1) to highlight (+1) in `directional` mode.
    #[serde(default = "default_value_contrast")]
    pub value_contrast: f32,
    /// Optional ordered dithering matrix (`none` keeps solid pixel-art cel clusters).
    #[serde(default = "default_matrix_none")]
    pub matrix: OrderedMatrix,
    /// Enable a 1px complementary rim light on silhouette pixels facing away from `light_dir`.
    #[serde(default)]
    pub rim_strength: f32,
    /// Explicit palette index for the rim light; auto-picked complement when omitted.
    #[serde(default)]
    pub rim_color: Option<u8>,
    /// Neighbor palette indices considered "outside" for rim detection (defaults to outside mask).
    #[serde(default)]
    pub against: Option<Vec<u8>>,
    pub region: Option<[u32; 4]>,
}

fn default_light_dir() -> [f32; 2] {
    [-0.7, -0.7]
}
fn default_shade_strength() -> f32 {
    0.7
}
fn default_chroma_boost() -> f32 {
    1.15
}
fn default_edge_depth() -> f32 {
    8.0
}
fn default_value_contrast() -> f32 {
    0.26
}
fn default_matrix_none() -> OrderedMatrix {
    OrderedMatrix::None
}

impl ComplementaryShade {
    pub fn apply(&self, canvas: &mut IndexedCanvas) -> Result<(), String> {
        let pal = canvas.palette().clone();
        let entries = build_entries(&pal, &self.palette_subset, false)?;
        let allowed = match &self.only_on {
            Some(list) => Some(validate_mask(&pal, list, "only_on")?),
            None => None,
        };
        let against_mask = match &self.against {
            Some(list) => Some(validate_mask(&pal, list, "against")?),
            None => None,
        };
        if let Some(rc) = self.rim_color {
            validate_index(&pal, rc, "rim_color")?;
        }
        let shadow_rgb = self
            .shadow_tint
            .as_deref()
            .map(Rgba8::from_hex)
            .transpose()?;
        let high_rgb = self
            .highlight_tint
            .as_deref()
            .map(Rgba8::from_hex)
            .transpose()?;
        let shadow_ok = shadow_rgb.map(Oklab::from_rgba8);
        let high_ok = high_rgb.map(Oklab::from_rgba8);

        let strength = self.strength.clamp(0.0, 1.0);
        let chroma_boost = self.chroma_boost.max(0.0);
        let edge_depth = self.edge_depth.max(1.0);
        let value_contrast = self.value_contrast.clamp(0.0, 0.7);
        let rim_strength = self.rim_strength.clamp(0.0, 1.0);

        let ldx = self.light_dir[0];
        let ldy = self.light_dir[1];
        let l_len = (ldx * ldx + ldy * ldy).sqrt().max(1e-5);
        let (lx, ly) = (ldx / l_len, ldy / l_len);

        let w = canvas.width() as i32;
        let h = canvas.height() as i32;
        let [x0, y0, x1, y1] = region_bounds(canvas, self.region);
        let snapshot = canvas.pixels().to_vec();

        let in_subject = |idx: u8| -> bool {
            if let Some(ref mask) = allowed {
                mask[idx as usize]
            } else {
                Some(idx) != pal.transparent_index
                    && pal.get(idx).map(|c| c.a > 0).unwrap_or(false)
            }
        };

        // Determine lightness range inside the active subject mask for `Luminance` mode.
        let (mut min_l, mut max_l) = (1.0f32, 0.0f32);
        let mut subject_count = 0usize;
        let mut avg_a = 0.0f32;
        let mut avg_b = 0.0f32;
        for y in y0..y1 {
            for x in x0..x1 {
                let idx = snapshot[(y as i32 * w + x as i32) as usize];
                if in_subject(idx) {
                    let ok = pal.get(idx).unwrap_or(Rgba8::TRANSPARENT).to_oklab();
                    min_l = min_l.min(ok.l);
                    max_l = max_l.max(ok.l);
                    avg_a += ok.a;
                    avg_b += ok.b;
                    subject_count += 1;
                }
            }
        }
        if subject_count == 0 {
            return Ok(());
        }
        let l_span = (max_l - min_l).max(0.05);
        let avg_ok = Oklab {
            l: (min_l + max_l) * 0.5,
            a: avg_a / subject_count as f32,
            b: avg_b / subject_count as f32,
        };
        let (_, avg_c, avg_h) = avg_ok.to_lch();

        // Precompute mask for silhouette normal / distance queries.
        let is_fg = |x: i32, y: i32| -> bool {
            if x < 0 || y < 0 || x >= w || y >= h {
                return false;
            }
            in_subject(snapshot[(y * w + x) as usize])
        };

        // Compute Chamfer distance transform inside the canvas for smooth interior normals at any radius.
        let total = (w * h) as usize;
        let inf = (w + h) as f32;
        let mut dist_field = vec![inf; total];
        for py in 0..h {
            for px in 0..w {
                if !is_fg(px, py) {
                    dist_field[(py * w + px) as usize] = 0.0;
                }
            }
        }
        // Forward pass
        for py in 0..h {
            for px in 0..w {
                let i = (py * w + px) as usize;
                let mut d = dist_field[i];
                if d == 0.0 {
                    continue;
                }
                if px > 0 {
                    d = d.min(dist_field[i - 1] + 1.0);
                }
                if py > 0 {
                    d = d.min(dist_field[i - w as usize] + 1.0);
                    if px > 0 {
                        d = d.min(dist_field[i - w as usize - 1] + 1.414_213_5);
                    }
                    if px + 1 < w {
                        d = d.min(dist_field[i - w as usize + 1] + 1.414_213_5);
                    }
                }
                dist_field[i] = d;
            }
        }
        // Backward pass
        for py in (0..h).rev() {
            for px in (0..w).rev() {
                let i = (py * w + px) as usize;
                let mut d = dist_field[i];
                if d == 0.0 {
                    continue;
                }
                if px + 1 < w {
                    d = d.min(dist_field[i + 1] + 1.0);
                }
                if py + 1 < h {
                    d = d.min(dist_field[i + w as usize] + 1.0);
                    if px + 1 < w {
                        d = d.min(dist_field[i + w as usize + 1] + 1.414_213_5);
                    }
                    if px > 0 {
                        d = d.min(dist_field[i + w as usize - 1] + 1.414_213_5);
                    }
                }
                dist_field[i] = d;
            }
        }
        let sample_dist = |px: i32, py: i32| -> f32 {
            if px < 0 || py < 0 || px >= w || py >= h {
                0.0
            } else {
                dist_field[(py * w + px) as usize]
            }
        };
        let outward_normal = |px: i32, py: i32| -> (f32, f32) {
            // Gradient of -distance points outward toward the silhouette edge everywhere inside.
            let gx = (sample_dist(px - 1, py) - sample_dist(px + 1, py)) * 0.5
                + (sample_dist(px - 2, py) - sample_dist(px + 2, py)) * 0.25;
            let gy = (sample_dist(px, py - 1) - sample_dist(px, py + 1)) * 0.5
                + (sample_dist(px, py - 2) - sample_dist(px, py + 2)) * 0.25;
            let len = (gx * gx + gy * gy).sqrt();
            if len < 1e-4 {
                (0.0, 0.0)
            } else {
                (gx / len, gy / len)
            }
        };

        let mut rim_pixels: Vec<(i32, i32)> = Vec::new();

        for y in y0..y1 {
            for x in x0..x1 {
                let px = x as i32;
                let py = y as i32;
                let lin = (py * w + px) as usize;
                let orig_idx = snapshot[lin];
                if !in_subject(orig_idx) {
                    continue;
                }
                let orig_ok = pal.get(orig_idx).unwrap_or(Rgba8::TRANSPARENT).to_oklab();
                let (ol, oc, oh) = orig_ok.to_lch();

                // Signed shade parameter s in [-1 (shadow), +1 (highlight)].
                let (s, l_out) = match self.mode {
                    ComplementShadeMode::Luminance => {
                        let t = ((ol - min_l) / l_span).clamp(0.0, 1.0);
                        (t * 2.0 - 1.0, ol)
                    }
                    ComplementShadeMode::Directional => {
                        let (nx, ny) = outward_normal(px, py);
                        let d = sample_dist(px, py);
                        let edge_fall = (1.0 - (d - 0.5).max(0.0) / edge_depth).clamp(0.0, 1.0);
                        let facing = nx * lx + ny * ly;
                        let s_val = (facing * (0.45 + 0.55 * edge_fall)).clamp(-1.0, 1.0);
                        let dl = (s_val * value_contrast).clamp(-0.4, 0.4);
                        (s_val, (ol + dl).clamp(0.04, 0.98))
                    }
                };

                let base_hue = if oc < 0.02 { avg_h } else { oh };
                let base_chroma = oc.max(avg_c * 0.45).max(0.06);

                let target_ok = if s < 0.0 {
                    let amt = (-s) * strength;
                    let (sh_c, sh_h) = match shadow_ok {
                        Some(so) => {
                            let (_, sc, sh) = so.to_lch();
                            (sc.max(base_chroma), sh)
                        }
                        None => (base_chroma, base_hue + PI),
                    };
                    let new_h = Oklab::lerp_hue_rad(base_hue, sh_h, amt);
                    let new_c = (oc + (sh_c * chroma_boost - oc) * amt).clamp(0.0, 0.37);
                    Oklab::from_lch(l_out, new_c, new_h)
                } else {
                    let amt = s * strength;
                    let (hi_c, hi_h) = match high_ok {
                        Some(ho) => {
                            let (_, hc, hh) = ho.to_lch();
                            (hc.max(base_chroma * 0.9), hh)
                        }
                        None => {
                            // Subtle warm key shift opposite the complementary shadow direction.
                            let warm_h = 85.0f32.to_radians();
                            (base_chroma * 0.95, Oklab::lerp_hue_rad(base_hue, warm_h, 0.45))
                        }
                    };
                    let new_h = Oklab::lerp_hue_rad(base_hue, hi_h, amt * 0.75);
                    let new_c = (oc + (hi_c - oc) * amt * 0.75).clamp(0.0, 0.37);
                    Oklab::from_lch(l_out, new_c, new_h)
                };

                let mapped = map_to_palette(&entries, target_ok, x, y, self.matrix);
                canvas.set_pixel(px, py, mapped);

                if rim_strength > 0.0 {
                    let mut touches_outside = false;
                    let mut nx = 0.0f32;
                    let mut ny = 0.0f32;
                    for (dx, dy) in [(1, 0), (-1, 0), (0, 1), (0, -1)] {
                        let qx = px + dx;
                        let qy = py + dy;
                        let outside = if qx < 0 || qy < 0 || qx >= w || qy >= h {
                            against_mask.is_none()
                        } else {
                            let nidx = snapshot[(qy * w + qx) as usize];
                            if let Some(ref am) = against_mask {
                                am[nidx as usize]
                            } else {
                                !in_subject(nidx)
                            }
                        };
                        if outside {
                            touches_outside = true;
                            nx += dx as f32;
                            ny += dy as f32;
                        }
                    }
                    if touches_outside {
                        // Rim sits on the shadow-side bounce edge opposite key light.
                        let away = -(nx * lx + ny * ly);
                        if away > 0.15 {
                            rim_pixels.push((px, py));
                        }
                    }
                }
            }
        }

        // Apply crisp 1px complementary rim light after main shading so it never self-erodes.
        if rim_strength > 0.0 && !rim_pixels.is_empty() {
            let rim_target_ok = shadow_ok.unwrap_or_else(|| {
                let comp_h = avg_h + PI;
                Oklab::from_lch((avg_ok.l + 0.25).clamp(0.55, 0.90), 0.16 * chroma_boost, comp_h)
            });
            for (px, py) in rim_pixels {
                let rim_idx = match self.rim_color {
                    Some(idx) => idx,
                    None => {
                        let cur = canvas
                            .get_pixel(px, py)
                            .and_then(|i| pal.get(i))
                            .unwrap_or(Rgba8::TRANSPARENT)
                            .to_oklab();
                        let blended = Oklab {
                            l: cur.l + (rim_target_ok.l.max(cur.l + 0.18) - cur.l) * rim_strength,
                            a: cur.a + (rim_target_ok.a - cur.a) * rim_strength,
                            b: cur.b + (rim_target_ok.b - cur.b) * rim_strength,
                        };
                        nearest_entry(&entries, blended).index
                    }
                };
                canvas.set_pixel(px, py, rim_idx);
            }
        }

        Ok(())
    }
}

// ---------------------------------------------------------------------------
// 2. Complementary Dithering / Divisionism (Optical Mixing)
// ---------------------------------------------------------------------------

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum ComplementMixMode {
    /// Mix `color_a` and `color_b` (auto-complement if omitted) across a pattern or gradient.
    Mix,
    /// Pointillism / Divisionism: decompose existing pixels into hue-separated complementary
    /// palette pairs whose optical average approximates the original color.
    Divisionism,
}

impl Default for ComplementMixMode {
    fn default() -> Self {
        Self::Mix
    }
}

/// Optical-mixing dithering pass using complementary color pairs.
#[derive(Debug, Clone, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct ComplementaryDither {
    #[serde(default)]
    pub mode: ComplementMixMode,
    /// Region `[x, y, w, h]` to operate on (defaults to full canvas).
    pub region: Option<[u32; 4]>,
    #[serde(default)]
    pub only_on: Option<Vec<u8>>,
    #[serde(default)]
    pub palette_subset: Vec<u8>,
    /// Primary color index for `mix` mode (auto-picked from first pixel if omitted).
    #[serde(default)]
    pub color_a: Option<u8>,
    /// Secondary color index for `mix` mode (auto-selected complement of `color_a` if omitted).
    #[serde(default)]
    pub color_b: Option<u8>,
    /// Optional gradient direction for `mix` mode; uses uniform `ratio` when omitted.
    #[serde(default)]
    pub dir: Option<GradientDir>,
    /// Uniform mix ratio (`0.0` = all `color_a`, `1.0` = all `color_b`).
    #[serde(default = "default_half")]
    pub ratio: f32,
    /// Pattern matrix (`checkerboard` or `bayer4x4` gives crisp optical mixing).
    #[serde(default = "default_dither_matrix")]
    pub matrix: OrderedMatrix,
    /// Pixel cluster size for each dither dot (`1` = classic 1px pixel art, `2+` = bold pointillism).
    #[serde(default = "default_dot_size")]
    pub dot_size: u32,
    /// Reward weight (`0.0..=1.0`) for hue separation in `divisionism` mode.
    #[serde(default = "default_separation")]
    pub separation: f32,
    /// Minimum pixel chroma required before `divisionism` splits a pixel into a complementary pair.
    #[serde(default = "default_min_chroma")]
    pub min_chroma: f32,
}

fn default_half() -> f32 {
    0.5
}
fn default_dither_matrix() -> OrderedMatrix {
    OrderedMatrix::Bayer4x4
}
fn default_dot_size() -> u32 {
    1
}
fn default_separation() -> f32 {
    0.7
}
fn default_min_chroma() -> f32 {
    0.018
}

impl ComplementaryDither {
    pub fn apply(&self, canvas: &mut IndexedCanvas) -> Result<(), String> {
        if self.dot_size == 0 {
            return Err("complementary_dither dot_size must be >= 1".into());
        }
        let pal = canvas.palette().clone();
        let entries = build_entries(&pal, &self.palette_subset, false)?;
        let allowed = match &self.only_on {
            Some(list) => Some(validate_mask(&pal, list, "only_on")?),
            None => None,
        };
        let [x0, y0, x1, y1] = region_bounds(canvas, self.region);
        if x0 >= x1 || y0 >= y1 {
            return Ok(());
        }

        match self.mode {
            ComplementMixMode::Mix => {
                let first_opaque = {
                    let mut found = entries[0].index;
                    'outer: for y in y0..y1 {
                        for x in x0..x1 {
                            let idx = canvas.get_pixel(x as i32, y as i32).unwrap_or(0);
                            if allowed.as_ref().is_none_or(|m| m[idx as usize])
                                && Some(idx) != pal.transparent_index
                            {
                                found = idx;
                                break 'outer;
                            }
                        }
                    }
                    found
                };
                let ca = self.color_a.unwrap_or(first_opaque);
                validate_index(&pal, ca, "color_a")?;
                let cb = match self.color_b {
                    Some(idx) => {
                        validate_index(&pal, idx, "color_b")?;
                        idx
                    }
                    None => find_complementary_index(&pal, ca, &self.palette_subset)?,
                };
                let ramp = [ca, cb];
                let fw = (x1 - x0).saturating_sub(1).max(1) as f32;
                let fh = (y1 - y0).saturating_sub(1).max(1) as f32;
                let cx = (x1 - x0) as f32 * 0.5;
                let cy = (y1 - y0) as f32 * 0.5;
                let max_r = (cx * cx + cy * cy).sqrt().max(1.0);

                for y in y0..y1 {
                    for x in x0..x1 {
                        let cur = canvas.get_pixel(x as i32, y as i32).unwrap_or(0);
                        if let Some(ref mask) = allowed {
                            if !mask[cur as usize] {
                                continue;
                            }
                        }
                        let t = match self.dir {
                            None => self.ratio.clamp(0.0, 1.0),
                            Some(GradientDir::Horizontal) => (x - x0) as f32 / fw,
                            Some(GradientDir::Vertical) => (y - y0) as f32 / fh,
                            Some(GradientDir::Diagonal) => {
                                ((x - x0) as f32 / fw + (y - y0) as f32 / fh) * 0.5
                            }
                            Some(GradientDir::Radial) => {
                                let rx = (x - x0) as f32 + 0.5 - cx;
                                let ry = (y - y0) as f32 + 0.5 - cy;
                                1.0 - ((rx * rx + ry * ry).sqrt() / max_r).clamp(0.0, 1.0)
                            }
                        };
                        let dx = x / self.dot_size;
                        let dy = y / self.dot_size;
                        let chosen = dither_ramp_pixel(dx, dy, t, &ramp, self.matrix);
                        canvas.set_pixel(x as i32, y as i32, chosen);
                    }
                }
            }
            ComplementMixMode::Divisionism => {
                let sep = self.separation.clamp(0.0, 1.0);
                let min_c = self.min_chroma.max(0.0);
                let snapshot = canvas.pixels().to_vec();
                let w = canvas.width() as usize;

                // Precompute candidate complementary pairs with bonus for hue angle near PI.
                let mut pair_cache: Vec<Option<(u8, u8, f32)>> = vec![None; 256];
                for y in y0..y1 {
                    for x in x0..x1 {
                        let orig_idx = snapshot[y as usize * w + x as usize];
                        if let Some(ref mask) = allowed {
                            if !mask[orig_idx as usize] {
                                continue;
                            }
                        }
                        if Some(orig_idx) == pal.transparent_index {
                            continue;
                        }
                        let (pa, pb, ratio) = match pair_cache[orig_idx as usize] {
                            Some(cached) => cached,
                            None => {
                                let target = pal
                                    .get(orig_idx)
                                    .unwrap_or(Rgba8::TRANSPARENT)
                                    .to_oklab();
                                let (_, tc, _) = target.to_lch();
                                let res = if tc < min_c || entries.len() < 2 {
                                    (orig_idx, orig_idx, 0.0)
                                } else {
                                    let mut best_a = orig_idx;
                                    let mut best_b = orig_idx;
                                    let mut best_r = 0.0f32;
                                    let mut best_score = f32::INFINITY;

                                    for ia in 0..entries.len() {
                                        let ea = &entries[ia];
                                        for ib in (ia + 1)..entries.len() {
                                            let eb = &entries[ib];
                                            let dl = eb.ok.l - ea.ok.l;
                                            let da = eb.ok.a - ea.ok.a;
                                            let db = eb.ok.b - ea.ok.b;
                                            let len_sq = dl * dl + da * da + db * db;
                                            if len_sq < 0.002 {
                                                continue;
                                            }
                                            let proj = ((target.l - ea.ok.l) * dl
                                                + (target.a - ea.ok.a) * da
                                                + (target.b - ea.ok.b) * db)
                                                / len_sq;
                                            // Keep both dots meaningfully visible on checkerboard & Bayer patterns.
                                            let r = proj.clamp(0.28, 0.72);
                                            let mix = Oklab {
                                                l: ea.ok.l + dl * r,
                                                a: ea.ok.a + da * r,
                                                b: ea.ok.b + db * r,
                                            };
                                            let err = target.dist_sq(mix);
                                            let hue_sep =
                                                Oklab::hue_distance_rad(ea.lch.2, eb.lch.2) / PI;
                                            let avg_chroma = (ea.lch.1 + eb.lch.1) * 0.5;
                                            let luma_gap = (ea.ok.l - eb.ok.l).abs();
                                            // Reward opposite hues and rich chroma while keeping
                                            // mixed color close to target and avoiding harsh luma flicker.
                                            let bonus =
                                                sep * (0.045 * hue_sep + 0.06 * avg_chroma);
                                            let score = err + 0.025 * luma_gap - bonus;
                                            if score < best_score {
                                                best_score = score;
                                                best_a = ea.index;
                                                best_b = eb.index;
                                                best_r = r;
                                            }
                                        }
                                    }
                                    (best_a, best_b, best_r)
                                };
                                pair_cache[orig_idx as usize] = Some(res);
                                res
                            }
                        };

                        let dx = x / self.dot_size;
                        let dy = y / self.dot_size;
                        let chosen = if ratio > self.matrix.threshold(dx, dy) {
                            pb
                        } else {
                            pa
                        };
                        canvas.set_pixel(x as i32, y as i32, chosen);
                    }
                }
            }
        }

        Ok(())
    }
}

// ---------------------------------------------------------------------------
// 3A. Color Vibration & Chromostereopsis
// ---------------------------------------------------------------------------

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum VibrationMode {
    /// Isoluminant complementary edge ring / simultaneous contrast vibration around a silhouette.
    Vibration,
    /// Red/warm advancing foreground against blue/cool receding background with optional dark gap.
    Chromostereopsis,
}

impl Default for VibrationMode {
    fn default() -> Self {
        Self::Vibration
    }
}

/// Simultaneous contrast, isoluminant color vibration, and chromostereopsis effect pass.
#[derive(Debug, Clone, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct ColorVibration {
    #[serde(default)]
    pub mode: VibrationMode,
    /// Foreground subject palette indices (`only_on` is required or defaults to non-transparent).
    #[serde(default)]
    pub only_on: Option<Vec<u8>>,
    /// Neighbor palette indices treated as background/surround (defaults to outside `only_on`).
    #[serde(default)]
    pub against: Option<Vec<u8>>,
    #[serde(default)]
    pub palette_subset: Vec<u8>,
    /// Border thickness in pixels for `vibration` mode (default `1`).
    #[serde(default = "default_one_u32")]
    pub border_width: u32,
    /// Optional explicit foreground override color index (auto-chosen when omitted).
    #[serde(default)]
    pub foreground_color: Option<u8>,
    /// Optional explicit background/ring override color index (auto-chosen when omitted).
    #[serde(default)]
    pub background_color: Option<u8>,
    /// Optional 1px dark isolation border index between advancing red and receding blue.
    #[serde(default)]
    pub divider_color: Option<u8>,
    /// Advancing foreground target hue in degrees (default `28°`, vivid red-orange in Oklch).
    #[serde(default = "default_fg_hue")]
    pub foreground_hue_deg: f32,
    /// Receding background target hue in degrees (default `262°`, vivid deep blue in Oklch).
    #[serde(default = "default_bg_hue")]
    pub background_hue_deg: f32,
    /// Blend intensity (`0.0..=1.0`, default `0.9`).
    #[serde(default = "default_vib_strength")]
    pub strength: f32,
    pub region: Option<[u32; 4]>,
}

fn default_one_u32() -> u32 {
    1
}
fn default_fg_hue() -> f32 {
    28.0
}
fn default_bg_hue() -> f32 {
    262.0
}
fn default_vib_strength() -> f32 {
    0.9
}

impl ColorVibration {
    pub fn apply(&self, canvas: &mut IndexedCanvas) -> Result<(), String> {
        let pal = canvas.palette().clone();
        let entries = build_entries(&pal, &self.palette_subset, false)?;
        let allowed = match &self.only_on {
            Some(list) => Some(validate_mask(&pal, list, "only_on")?),
            None => None,
        };
        let against_mask = match &self.against {
            Some(list) => Some(validate_mask(&pal, list, "against")?),
            None => None,
        };
        if let Some(fg) = self.foreground_color {
            validate_index(&pal, fg, "foreground_color")?;
        }
        if let Some(bg) = self.background_color {
            validate_index(&pal, bg, "background_color")?;
        }
        if let Some(dv) = self.divider_color {
            validate_index(&pal, dv, "divider_color")?;
        }

        let w = canvas.width() as i32;
        let h = canvas.height() as i32;
        let [x0, y0, x1, y1] = region_bounds(canvas, self.region);
        let snapshot = canvas.pixels().to_vec();
        let strength = self.strength.clamp(0.0, 1.0);

        let is_fg_idx = |idx: u8| -> bool {
            if let Some(ref mask) = allowed {
                mask[idx as usize]
            } else {
                Some(idx) != pal.transparent_index
                    && pal.get(idx).map(|c| c.a > 0).unwrap_or(false)
            }
        };
        let is_bg_idx = |idx: u8| -> bool {
            if let Some(ref mask) = against_mask {
                mask[idx as usize]
            } else {
                !is_fg_idx(idx)
            }
        };

        // Pick highest-chroma palette entry closest to target hue & lightness.
        let pick_vivid_hue = |hue_deg: f32, target_l: f32, luma_weight: f32| -> u8 {
            let target_h = hue_deg.to_radians();
            let mut best = entries[0].index;
            let mut best_score = f32::NEG_INFINITY;
            for e in &entries {
                let (el, ec, eh) = e.lch;
                let h_sim = 1.0 - Oklab::hue_distance_rad(eh, target_h) / PI;
                let l_pen = (el - target_l).abs() * luma_weight;
                let score = h_sim * 2.0 + ec * 3.5 - l_pen;
                if score > best_score {
                    best_score = score;
                    best = e.index;
                }
            }
            best
        };

        match self.mode {
            VibrationMode::Vibration => {
                // Compute average foreground Oklab color to build an isoluminant complement.
                let mut sum_l = 0.0f32;
                let mut sum_a = 0.0f32;
                let mut sum_b = 0.0f32;
                let mut count = 0usize;
                for y in y0..y1 {
                    for x in x0..x1 {
                        let idx = snapshot[(y as i32 * w + x as i32) as usize];
                        if is_fg_idx(idx) {
                            let ok = pal.get(idx).unwrap_or(Rgba8::TRANSPARENT).to_oklab();
                            sum_l += ok.l;
                            sum_a += ok.a;
                            sum_b += ok.b;
                            count += 1;
                        }
                    }
                }
                if count == 0 {
                    return Ok(());
                }
                let avg = Oklab {
                    l: sum_l / count as f32,
                    a: sum_a / count as f32,
                    b: sum_b / count as f32,
                };
                let (fg_l, fg_c, fg_h) = avg.to_lch();
                let ring_h_deg = if fg_c < 0.025 {
                    self.background_hue_deg
                } else {
                    (fg_h + PI).to_degrees()
                };
                // Isoluminant match keeps Oklab L close to subject so complementary hues vibrate!
                let vib_ring = self
                    .background_color
                    .unwrap_or_else(|| pick_vivid_hue(ring_h_deg, fg_l.clamp(0.42, 0.72), 2.4));

                let bw = self.border_width.max(1) as i32;
                let mut border_pts = Vec::new();
                for y in y0..y1 {
                    for x in x0..x1 {
                        let px = x as i32;
                        let py = y as i32;
                        let cur = snapshot[(py * w + px) as usize];
                        if !is_bg_idx(cur) {
                            continue;
                        }
                        let mut near_fg = false;
                        'search: for dy in -bw..=bw {
                            for dx in -bw..=bw {
                                if dx * dx + dy * dy > bw * bw {
                                    continue;
                                }
                                let qx = px + dx;
                                let qy = py + dy;
                                if qx >= 0 && qy >= 0 && qx < w && qy < h {
                                    if is_fg_idx(snapshot[(qy * w + qx) as usize]) {
                                        near_fg = true;
                                        break 'search;
                                    }
                                }
                            }
                        }
                        if near_fg {
                            border_pts.push((px, py));
                        }
                    }
                }

                // Optionally shift foreground toward a vivid complementary accent color too.
                if let Some(fg_idx) = self.foreground_color {
                    for y in y0..y1 {
                        for x in x0..x1 {
                            let px = x as i32;
                            let py = y as i32;
                            if is_fg_idx(snapshot[(py * w + px) as usize]) {
                                canvas.set_pixel(px, py, fg_idx);
                            }
                        }
                    }
                } else if strength > 0.01 {
                    let fg_boost = pick_vivid_hue(
                        if fg_c < 0.025 {
                            self.foreground_hue_deg
                        } else {
                            fg_h.to_degrees()
                        },
                        fg_l,
                        1.8,
                    );
                    let boost_ok = pal.get(fg_boost).unwrap().to_oklab();
                    for y in y0..y1 {
                        for x in x0..x1 {
                            let px = x as i32;
                            let py = y as i32;
                            let cur_idx = snapshot[(py * w + px) as usize];
                            if is_fg_idx(cur_idx) {
                                let cur = pal.get(cur_idx).unwrap().to_oklab();
                                let blended = Oklab {
                                    l: cur.l + (boost_ok.l - cur.l) * (strength * 0.25),
                                    a: cur.a + (boost_ok.a - cur.a) * strength,
                                    b: cur.b + (boost_ok.b - cur.b) * strength,
                                };
                                canvas.set_pixel(px, py, nearest_entry(&entries, blended).index);
                            }
                        }
                    }
                }

                for (px, py) in border_pts {
                    canvas.set_pixel(px, py, vib_ring);
                }
            }
            VibrationMode::Chromostereopsis => {
                let fg_target = self
                    .foreground_color
                    .unwrap_or_else(|| pick_vivid_hue(self.foreground_hue_deg, 0.56, 1.4));
                let bg_target = self
                    .background_color
                    .unwrap_or_else(|| pick_vivid_hue(self.background_hue_deg, 0.34, 1.4));
                let fg_ok = pal.get(fg_target).unwrap().to_oklab();
                let bg_ok = pal.get(bg_target).unwrap().to_oklab();

                for y in y0..y1 {
                    for x in x0..x1 {
                        let px = x as i32;
                        let py = y as i32;
                        let orig = snapshot[(py * w + px) as usize];
                        if is_fg_idx(orig) {
                            if let Some(fixed) = self.foreground_color {
                                canvas.set_pixel(px, py, fixed);
                            } else {
                                let cur = pal.get(orig).unwrap().to_oklab();
                                let cur_c = (cur.a * cur.a + cur.b * cur.b).sqrt();
                                // Achromatic whites/grays pull strongly into advancing red lightness
                                // so they don't stall on pastel pink.
                                let l_blend = if cur_c < 0.05 { 0.9 } else { 0.6 };
                                let blended = Oklab {
                                    l: cur.l + (fg_ok.l - cur.l) * (strength * l_blend),
                                    a: cur.a + (fg_ok.a - cur.a) * strength,
                                    b: cur.b + (fg_ok.b - cur.b) * strength,
                                };
                                canvas.set_pixel(px, py, nearest_entry(&entries, blended).index);
                            }
                        } else if is_bg_idx(orig) {
                            if let Some(fixed) = self.background_color {
                                canvas.set_pixel(px, py, fixed);
                            } else {
                                let cur = pal.get(orig).unwrap().to_oklab();
                                let blended = Oklab {
                                    l: cur.l + (bg_ok.l - cur.l) * (strength * 0.55),
                                    a: cur.a + (bg_ok.a - cur.a) * strength,
                                    b: cur.b + (bg_ok.b - cur.b) * strength,
                                };
                                canvas.set_pixel(px, py, nearest_entry(&entries, blended).index);
                            }
                        }
                    }
                }

                // Classic chromostereopsis dark divider magnifies the floating-depth illusion.
                if let Some(div_idx) = self.divider_color {
                    let mut div_pts = Vec::new();
                    for y in y0..y1 {
                        for x in x0..x1 {
                            let px = x as i32;
                            let py = y as i32;
                            if !is_bg_idx(snapshot[(py * w + px) as usize]) {
                                continue;
                            }
                            let touches = [(1, 0), (-1, 0), (0, 1), (0, -1)].iter().any(|&(dx, dy)| {
                                let qx = px + dx;
                                let qy = py + dy;
                                qx >= 0
                                    && qy >= 0
                                    && qx < w
                                    && qy < h
                                    && is_fg_idx(snapshot[(qy * w + qx) as usize])
                            });
                            if touches {
                                div_pts.push((px, py));
                            }
                        }
                    }
                    for (px, py) in div_pts {
                        canvas.set_pixel(px, py, div_idx);
                    }
                }
            }
        }

        Ok(())
    }
}

// ---------------------------------------------------------------------------
// 3B. Palette-Locked Complementary Chromatic Aberration
// ---------------------------------------------------------------------------

/// Palette-locked complementary channel split (default: red `#ff004d` & cyan `#00e5ff`).
#[derive(Debug, Clone, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct ChromaticAberration {
    /// Pixel offset for channel A (default `[-1, 0]`).
    #[serde(default = "default_offset_a")]
    pub offset_a: [i32; 2],
    /// Optional pixel offset for channel B (defaults to `-offset_a`).
    #[serde(default)]
    pub offset_b: Option<[i32; 2]>,
    /// Tint color for channel A (`#RRGGBB`, default `#ff004d` red).
    #[serde(default = "default_tint_a")]
    pub tint_a: String,
    /// Tint color for channel B (`#RRGGBB`, default `#00e5ff` cyan complement).
    #[serde(default = "default_tint_b")]
    pub tint_b: String,
    /// When set to `[cx, cy]`, scales offsets radially away from the center.
    #[serde(default)]
    pub radial_center: Option<[f32; 2]>,
    /// Blend strength (`0.0..=1.0`, default `1.0`).
    #[serde(default = "default_one_f32")]
    pub mix: f32,
    /// Only recolor pixels where shifted samples differ from the center by `>= threshold`.
    #[serde(default = "default_true")]
    pub edge_only: bool,
    /// Oklab color-distance threshold for `edge_only` detection.
    #[serde(default = "default_edge_threshold")]
    pub threshold: f32,
    /// Optional oscillating amplitude multiplier over a loop (enables animated glitch/impact GIFs).
    #[serde(default)]
    pub pulse_amp: f32,
    #[serde(default = "default_one_f32")]
    pub pulse_cycles: f32,
    #[serde(default = "default_matrix_none")]
    pub matrix: OrderedMatrix,
    #[serde(default)]
    pub only_on: Option<Vec<u8>>,
    #[serde(default)]
    pub palette_subset: Vec<u8>,
    pub region: Option<[u32; 4]>,
}

fn default_offset_a() -> [i32; 2] {
    [-1, 0]
}
fn default_tint_a() -> String {
    "#ff004d".into()
}
fn default_tint_b() -> String {
    "#00e5ff".into()
}
fn default_one_f32() -> f32 {
    1.0
}
fn default_true() -> bool {
    true
}
fn default_edge_threshold() -> f32 {
    0.08
}

impl ChromaticAberration {
    pub fn animated(&self) -> bool {
        self.pulse_amp.abs() > 1e-4
    }

    pub fn apply(&self, canvas: &mut IndexedCanvas, phase: f32) -> Result<(), String> {
        let pal = canvas.palette().clone();
        let entries = build_entries(&pal, &self.palette_subset, false)?;
        let allowed = match &self.only_on {
            Some(list) => Some(validate_mask(&pal, list, "only_on")?),
            None => None,
        };
        let ta = Rgba8::from_hex(&self.tint_a)?;
        let tb = Rgba8::from_hex(&self.tint_b)?;
        let raw_a = [ta.r as f32 / 255.0, ta.g as f32 / 255.0, ta.b as f32 / 255.0];
        let raw_b = [tb.r as f32 / 255.0, tb.g as f32 / 255.0, tb.b as f32 / 255.0];
        let mut wa = [0.0f32; 3];
        let mut wb = [0.0f32; 3];
        let mut wc = [0.0f32; 3];
        for c in 0..3 {
            let norm = (raw_a[c] + raw_b[c]).max(1.0);
            wa[c] = raw_a[c] / norm;
            wb[c] = raw_b[c] / norm;
            wc[c] = (1.0 - wa[c] - wb[c]).max(0.0);
        }

        let off_a = self.offset_a;
        let off_b = self.offset_b.unwrap_or([-off_a[0], -off_a[1]]);
        let pulse = if self.animated() {
            let cyc = self.pulse_cycles.round().max(1.0);
            1.0 + self.pulse_amp * (TAU * phase.rem_euclid(1.0) * cyc).sin()
        } else {
            1.0
        };
        let mix = self.mix.clamp(0.0, 1.0);
        let thresh_sq = self.threshold.max(0.0).powi(2);

        let w = canvas.width() as i32;
        let h = canvas.height() as i32;
        let [x0, y0, x1, y1] = region_bounds(canvas, self.region);
        let snapshot = canvas.pixels().to_vec();
        let sample_rgb = |sx: i32, sy: i32| -> Rgba8 {
            let cx = sx.clamp(0, w - 1);
            let cy = sy.clamp(0, h - 1);
            let idx = snapshot[(cy * w + cx) as usize];
            pal.get(idx).unwrap_or(Rgba8::TRANSPARENT)
        };
        let max_radial = (w as f32 * w as f32 + h as f32 * h as f32).sqrt() * 0.5;

        for y in y0..y1 {
            for x in x0..x1 {
                let px = x as i32;
                let py = y as i32;
                let cur_idx = snapshot[(py * w + px) as usize];
                if let Some(ref mask) = allowed {
                    if !mask[cur_idx as usize] {
                        continue;
                    }
                }
                if Some(cur_idx) == pal.transparent_index {
                    continue;
                }

                let (ax, ay, bx, by) = if let Some([rcx, rcy]) = self.radial_center {
                    let rx = px as f32 + 0.5 - rcx;
                    let ry = py as f32 + 0.5 - rcy;
                    let dist = (rx * rx + ry * ry).sqrt();
                    let scale = (dist / max_radial.max(1.0)) * pulse;
                    let mag = ((off_a[0] * off_a[0] + off_a[1] * off_a[1]) as f32)
                        .sqrt()
                        .max(1.0);
                    let dir_x = if dist > 0.5 { rx / dist } else { 0.0 };
                    let dir_y = if dist > 0.5 { ry / dist } else { 0.0 };
                    let sx = (dir_x * mag * scale).round() as i32;
                    let sy = (dir_y * mag * scale).round() as i32;
                    (sx, sy, -sx, -sy)
                } else {
                    (
                        (off_a[0] as f32 * pulse).round() as i32,
                        (off_a[1] as f32 * pulse).round() as i32,
                        (off_b[0] as f32 * pulse).round() as i32,
                        (off_b[1] as f32 * pulse).round() as i32,
                    )
                };

                if ax == 0 && ay == 0 && bx == 0 && by == 0 {
                    continue;
                }

                let c_mid = sample_rgb(px, py);
                let c_a = sample_rgb(px - ax, py - ay);
                let c_b = sample_rgb(px - bx, py - by);

                if self.edge_only {
                    let ok_mid = c_mid.to_oklab();
                    let da = ok_mid.dist_sq(c_a.to_oklab());
                    let db = ok_mid.dist_sq(c_b.to_oklab());
                    if da < thresh_sq && db < thresh_sq {
                        continue;
                    }
                }

                let m = [c_mid.r as f32, c_mid.g as f32, c_mid.b as f32];
                let sa = [c_a.r as f32, c_a.g as f32, c_a.b as f32];
                let sb = [c_b.r as f32, c_b.g as f32, c_b.b as f32];
                let split_rgb = Rgba8::rgb(
                    (m[0] + ((wa[0] * sa[0] + wb[0] * sb[0] + wc[0] * m[0]) - m[0]) * mix)
                        .round()
                        .clamp(0.0, 255.0) as u8,
                    (m[1] + ((wa[1] * sa[1] + wb[1] * sb[1] + wc[1] * m[1]) - m[1]) * mix)
                        .round()
                        .clamp(0.0, 255.0) as u8,
                    (m[2] + ((wa[2] * sa[2] + wb[2] * sb[2] + wc[2] * m[2]) - m[2]) * mix)
                        .round()
                        .clamp(0.0, 255.0) as u8,
                );
                let mapped = map_to_palette(&entries, split_rgb.to_oklab(), x, y, self.matrix);
                canvas.set_pixel(px, py, mapped);
            }
        }

        Ok(())
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::raster::fill_circle;

    #[test]
    fn complementary_ramp_shifts_shadow_toward_opposite_hue() {
        let ramp = generate_complementary_ramp(
            Rgba8::rgb(235, 190, 60),
            5,
            0.28,
            0.90,
            160.0,
            -20.0,
            1.15,
        );
        assert_eq!(ramp.len(), 5);
        let (_, _, base_h) = ramp[2].to_oklab().to_lch();
        let (_, _, dark_h) = ramp[0].to_oklab().to_lch();
        assert!(Oklab::hue_distance_rad(base_h, dark_h).to_degrees() > 100.0);
    }

    #[test]
    fn complementary_shade_rim_and_palette_lock() {
        let pal = Palette::endesga32();
        let mut c = IndexedCanvas::new(32, 32, pal, 25).unwrap();
        fill_circle(&mut c, 16, 16, 9, 10); // warm yellow-orange disc
        let pass = ComplementaryShade {
            only_on: Some(vec![10]),
            palette_subset: vec![],
            mode: ComplementShadeMode::Directional,
            light_dir: [-0.7, -0.7],
            highlight_tint: None,
            shadow_tint: None,
            strength: 0.85,
            chroma_boost: 1.2,
            edge_depth: 6.0,
            value_contrast: 0.30,
            matrix: OrderedMatrix::None,
            rim_strength: 0.9,
            rim_color: None,
            against: None,
            region: None,
        };
        pass.apply(&mut c).unwrap();
        assert!(c.validate_palette_lock().unwrap() <= 32);
        // Lit upper-left and shadow lower-right should differ.
        assert_ne!(c.get_pixel(11, 11), c.get_pixel(21, 21));
        // Background pixel outside circle stays untouched.
        assert_eq!(c.get_pixel(0, 0), Some(25));
    }

    #[test]
    fn complementary_dither_mix_and_divisionism() {
        let pal = Palette::pico8_16();
        let mut c = IndexedCanvas::new(16, 16, pal.clone(), 0).unwrap();
        let mix_pass = ComplementaryDither {
            mode: ComplementMixMode::Mix,
            region: Some([0, 0, 16, 16]),
            only_on: None,
            palette_subset: vec![],
            color_a: Some(9), // orange
            color_b: None,    // auto complement (blue/cyan)
            dir: None,
            ratio: 0.5,
            matrix: OrderedMatrix::Checkerboard,
            dot_size: 1,
            separation: 0.7,
            min_chroma: 0.02,
        };
        mix_pass.apply(&mut c).unwrap();
        assert!(c.validate_palette_lock().unwrap() <= 16);
        assert_ne!(c.get_pixel(0, 0), c.get_pixel(1, 0));

        // Divisionism splits a saturated region into at least two distinct palette indices.
        let mut c2 = IndexedCanvas::new(16, 16, pal, 0).unwrap();
        for y in 0..16 {
            for x in 0..16 {
                c2.set_pixel(x, y, 14); // soft pink
            }
        }
        let div_pass = ComplementaryDither {
            mode: ComplementMixMode::Divisionism,
            region: None,
            only_on: None,
            palette_subset: vec![],
            color_a: None,
            color_b: None,
            dir: None,
            ratio: 0.5,
            matrix: OrderedMatrix::Checkerboard,
            dot_size: 1,
            separation: 0.9,
            min_chroma: 0.01,
        };
        div_pass.apply(&mut c2).unwrap();
        assert!(c2.validate_palette_lock().unwrap() <= 16);
        assert!(c2.used_color_count() >= 2);
    }

    #[test]
    fn color_vibration_and_chromatic_aberration_work_and_validate() {
        let pal = Palette::endesga32();
        let mut c = IndexedCanvas::new(32, 32, pal.clone(), 25).unwrap();
        fill_circle(&mut c, 16, 16, 6, 19); // white disc on dark bg
        let ca = ChromaticAberration {
            offset_a: [-2, 0],
            offset_b: None,
            tint_a: "#ff004d".into(),
            tint_b: "#00e5ff".into(),
            radial_center: None,
            mix: 1.0,
            edge_only: true,
            threshold: 0.1,
            pulse_amp: 0.0,
            pulse_cycles: 1.0,
            matrix: OrderedMatrix::None,
            only_on: None,
            palette_subset: vec![],
            region: None,
        };
        ca.apply(&mut c, 0.0).unwrap();
        assert!(c.validate_palette_lock().unwrap() <= 32);
        // Left fringe (reddish) and right fringe (cyanish) must both appear and differ.
        let left = pal.get(c.get_pixel(9, 16).unwrap()).unwrap();
        let right = pal.get(c.get_pixel(23, 16).unwrap()).unwrap();
        assert!(left.r > left.b, "expected warm/red left fringe, got {left:?}");
        assert!(right.b > right.r, "expected cool/cyan right fringe, got {right:?}");

        let mut c2 = IndexedCanvas::new(24, 24, pal, 25).unwrap();
        fill_circle(&mut c2, 12, 12, 5, 19);
        let vib = ColorVibration {
            mode: VibrationMode::Chromostereopsis,
            only_on: Some(vec![19]),
            against: Some(vec![25]),
            palette_subset: vec![],
            border_width: 1,
            foreground_color: None,
            background_color: None,
            divider_color: Some(25),
            foreground_hue_deg: 28.0,
            background_hue_deg: 262.0,
            strength: 1.0,
            region: None,
        };
        vib.apply(&mut c2).unwrap();
        assert!(c2.validate_palette_lock().unwrap() <= 32);
        let fg = c2.palette().get(c2.get_pixel(12, 12).unwrap()).unwrap();
        let bg = c2.palette().get(c2.get_pixel(0, 0).unwrap()).unwrap();
        assert!(fg.r > fg.b, "chromostereopsis foreground should advance red, got {fg:?}");
        assert!(bg.b > bg.r, "chromostereopsis background should recede blue, got {bg:?}");
    }

    #[test]
    fn rejects_out_of_bounds_palette_indices() {
        let mut c = IndexedCanvas::new(8, 8, Palette::pico8_16(), 0).unwrap();
        let bad = ColorVibration {
            mode: VibrationMode::Vibration,
            only_on: Some(vec![99]),
            against: None,
            palette_subset: vec![],
            border_width: 1,
            foreground_color: None,
            background_color: None,
            divider_color: None,
            foreground_hue_deg: 28.0,
            background_hue_deg: 262.0,
            strength: 1.0,
            region: None,
        };
        assert!(bad.apply(&mut c).unwrap_err().contains("outside palette"));
    }
}
