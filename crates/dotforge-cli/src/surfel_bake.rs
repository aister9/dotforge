//! Phase 1 direct voxel-bypassing surfel baker (`dotforge surfel-bake`).
//! Unprojects 2D concept art (+ optional 16-bit depth & camera-space normal maps from
//! `tools/voxel_depth.py`) directly into `SRF1` indexed surfels with:
//!   - `relief_1view` (2.5D front relief + contour rim skirt + optional back cap)
//!   - `relief_2view` (front + back aligned 2.5D shells + sealed contour skirt)
//!   - `multi_view`   (up to 6 views fused via 2D silhouette envelopes + spatial-normal hashing)
//!   - `layers`       (optional per-part 2D layers baked independently for zero bleed)
//!   - Self-occlusion visibility pass (per-view Z-buffer gating) + depth-jump gating +
//!     normal/part-aware neighbor inpainting so foreground hands/swords don't bake onto cloth.
//! Exports `<name>.srf`, Godot 4 `sheet.png` (Indexed <=64, slot 63 transparent),
//! `sheet_normal.png` (OpenGL/CanvasTexture), `sheet_depth.png`, `actor.json`,
//! `occlusion_debug.png`, and `report.json`.

use dotforge_core::export::{save_gray_png, save_indexed_png, save_rgb_png};
use dotforge_core::quantize::{extract_palette_oklab, load_depth_u16_png, PaletteSampleSource, RgbaImage};
use dotforge_core::sdf3d::gbuffer::{GBuffer, Outline};
use dotforge_core::sdf3d::splat::{self, SrfFile, Surfel, SURFEL_TWO_SIDED};
use dotforge_core::sdf3d::V;
use dotforge_core::{IndexedCanvas, Palette, Rgba8};
use serde::Deserialize;
use serde_json::json;
use std::collections::HashMap;
use std::fs;
use std::path::{Path, PathBuf};
use std::sync::Arc;
use std::time::Instant;

const VIEW_NAMES: [&str; 6] = ["front", "back", "right", "left", "top", "bottom"];
const VIEW_FRONT: usize = 0;
const VIEW_BACK: usize = 1;
const VIEW_RIGHT: usize = 2;
const VIEW_LEFT: usize = 3;
const VIEW_TOP: usize = 4;
const VIEW_BOTTOM: usize = 5;

#[derive(Debug, Clone, Copy, Deserialize, PartialEq, Eq)]
#[serde(rename_all = "snake_case")]
pub enum BakeMode {
    #[serde(rename = "relief_1view")]
    Relief1view,
    #[serde(rename = "relief_2view")]
    Relief2view,
    #[serde(rename = "multi_view")]
    MultiView,
}

fn default_resolution() -> usize {
    192
}
fn default_max_colors() -> usize {
    64
}
fn default_true() -> bool {
    true
}
fn default_tolerance() -> f32 {
    12.0
}
fn default_side_weight() -> f32 {
    0.45
}
fn default_depth_scale() -> f32 {
    0.0
}
fn default_surfel_radius() -> f32 {
    0.92
}

#[derive(Debug, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct SurfelBakeConfig {
    pub name: String,
    pub mode: BakeMode,
    #[serde(default = "default_resolution")]
    pub resolution: usize,
    #[serde(default = "default_max_colors")]
    pub max_colors: usize,
    #[serde(default = "default_true")]
    pub reserve_transparent: bool,
    #[serde(default)]
    pub warm_despill: bool,
    #[serde(default = "default_tolerance")]
    pub tolerance: f32,
    #[serde(default = "default_side_weight")]
    pub side_weight: f32,
    /// Relative depth span as a fraction of `resolution` (0 = auto by mode).
    #[serde(default = "default_depth_scale")]
    pub depth_scale: f32,
    /// For `relief_1view`, generate a mirrored/darkened back cap so 180° turns aren't hollow.
    #[serde(default = "default_true")]
    pub back_cap: bool,
    /// Base surfel radius in model grid units (recommended 0.85..1.10).
    #[serde(default = "default_surfel_radius")]
    pub surfel_radius: f32,
    /// Optional 6-view / 1~2-view dictionary keyed by front/back/right/left/top/bottom.
    #[serde(default)]
    pub views: HashMap<String, ViewSpec>,
    /// Optional explicitly separated 2D layers (e.g., body, hand, sword, mantle).
    #[serde(default)]
    pub layers: Vec<LayerSpec>,
    #[serde(default)]
    pub occlusion: OcclusionSpec,
    #[serde(default)]
    pub godot: GodotExportSpec,
}

#[derive(Debug, Clone, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct ViewSpec {
    pub image: String,
    pub depth: Option<String>,
    pub normal: Option<String>,
    pub crop: Option<[u32; 4]>,
    #[serde(default)]
    pub flip_x: bool,
    #[serde(default)]
    pub flip_y: bool,
    /// Offset in 512-unit normalized reference coordinates (same convention as voxel JSON).
    #[serde(default)]
    pub offset: [f32; 2],
    pub weight: Option<f32>,
}

fn default_layer_thickness() -> f32 {
    0.16
}
fn default_layer_part_id() -> u8 {
    1
}
fn default_back_shade() -> f32 {
    0.68
}

#[derive(Debug, Clone, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct LayerSpec {
    pub name: String,
    #[serde(default = "default_layer_part_id")]
    pub part_id: u8,
    pub image: String,
    pub depth: Option<String>,
    pub normal: Option<String>,
    pub back_image: Option<String>,
    pub back_depth: Option<String>,
    pub back_normal: Option<String>,
    pub crop: Option<[u32; 4]>,
    #[serde(default)]
    pub flip_x: bool,
    #[serde(default)]
    pub flip_y: bool,
    #[serde(default)]
    pub offset: [f32; 2],
    /// Offset along model +Z (toward viewer) in fraction of `resolution`.
    #[serde(default)]
    pub z_offset: f32,
    /// Linear depth slope along normalized model X (`[-0.5, +0.5]`), e.g. `-0.32` sweeps a cape backward.
    #[serde(default)]
    pub z_slope_x: f32,
    /// Gentle 3D sinusoidal fold amplitude in model units (for flowing thin cloth/hair layers).
    #[serde(default)]
    pub wave_amp: f32,
    #[serde(default = "default_layer_thickness")]
    pub thickness: f32,
    #[serde(default)]
    pub two_sided: bool,
    /// Lock the layer's 3D silhouette/thickness strictly to `image` while still sampling rear colors
    /// from `back_image` — eliminates 90° side-gap ribcages caused by mismatched AI front/back curls!
    #[serde(default)]
    pub lock_back_to_front_silhouette: bool,
    /// Brightness multiplier for synthesized rear cap when `back_image` is absent.
    #[serde(default = "default_back_shade")]
    pub auto_back_from_front_shade: f32,
}

fn default_occl_tol() -> f32 {
    0.045
}
fn default_depth_jump() -> f32 {
    0.12
}
fn default_inpaint_iters() -> u32 {
    10
}
fn default_inpaint_radius() -> f32 {
    4.5
}

#[derive(Debug, Clone, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct OcclusionSpec {
    #[serde(default = "default_true")]
    pub enable: bool,
    /// Visibility Z-buffer tolerance as fraction of `resolution`.
    #[serde(default = "default_occl_tol")]
    pub depth_tol: f32,
    /// Normalized depth discontinuity threshold flagging sharp foreground edges (hand/sword over cloth).
    #[serde(default = "default_depth_jump")]
    pub depth_jump_threshold: f32,
    #[serde(default = "default_inpaint_iters")]
    pub inpaint_iters: u32,
    #[serde(default = "default_inpaint_radius")]
    pub inpaint_radius: f32,
}

impl Default for OcclusionSpec {
    fn default() -> Self {
        Self {
            enable: true,
            depth_tol: default_occl_tol(),
            depth_jump_threshold: default_depth_jump(),
            inpaint_iters: default_inpaint_iters(),
            inpaint_radius: default_inpaint_radius(),
        }
    }
}

fn default_cell_size() -> [u32; 2] {
    [180, 180]
}
fn default_cols() -> u32 {
    4
}
fn default_fps() -> u32 {
    8
}
fn default_pitch_deg() -> f32 {
    6.0
}
fn default_scale_fill() -> f32 {
    0.88
}
fn default_bottom_margin() -> u32 {
    6
}
fn default_clip_name() -> String {
    "turn".into()
}
fn default_angles() -> Vec<f32> {
    vec![0., 45., 90., 135., 180., 225., 270., 315.]
}

#[derive(Debug, Clone, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct GodotExportSpec {
    #[serde(default = "default_cell_size")]
    pub cell_size: [u32; 2],
    #[serde(default = "default_angles")]
    pub angles_deg: Vec<f32>,
    #[serde(default = "default_pitch_deg")]
    pub pitch_deg: f32,
    #[serde(default = "default_cols")]
    pub cols: u32,
    #[serde(default = "default_fps")]
    pub fps: u32,
    #[serde(default = "default_scale_fill")]
    pub scale_fill: f32,
    #[serde(default = "default_bottom_margin")]
    pub bottom_margin: u32,
    #[serde(default = "default_clip_name")]
    pub clip_name: String,
    pub outline: Option<Outline>,
    pub light: Option<[f32; 3]>,
}

impl Default for GodotExportSpec {
    fn default() -> Self {
        Self {
            cell_size: default_cell_size(),
            angles_deg: default_angles(),
            pitch_deg: default_pitch_deg(),
            cols: default_cols(),
            fps: default_fps(),
            scale_fill: default_scale_fill(),
            bottom_margin: default_bottom_margin(),
            clip_name: default_clip_name(),
            outline: None,
            light: None,
        }
    }
}

struct RegisteredView {
    res: usize,
    weight: f32,
    rgb: Vec<[f32; 3]>,
    mask: Vec<bool>,
    depth: Vec<f32>,
    normal: Vec<V>, // camera space: +X right, +Y up, +Z toward viewer
    dist_in: Vec<f32>,
    depth_jump_back: Vec<bool>, // deeper side right next to a sharp foreground jump
    fg_row_span: Vec<Option<(usize, usize)>>,
}

impl RegisteredView {
    #[inline]
    fn idx(&self, x: usize, y: usize) -> usize {
        y * self.res + x
    }
}

#[derive(Clone)]
struct WorkSurfel {
    pos: V,
    normal: V,
    radius: f32,
    rgb: [f32; 3],
    part_id: u8,
    flags: u8,
    source_view: usize,
    /// 0 = normal visible, 1 = occluded in dominant view & saved by another view, 2 = inpainted
    occl_state: u8,
    depth_jump_flagged: bool,
    locked_layer: bool,
}

fn is_magenta_bg(c: Rgba8) -> bool {
    let (r, g, b) = (c.r as i32, c.g as i32, c.b as i32);
    r.min(b) - g >= 52 && b >= 102
}

fn crop_image(img: &RgbaImage, crop: Option<[u32; 4]>) -> Result<RgbaImage, String> {
    let Some([cx, cy, cw, ch]) = crop else {
        return Ok(img.clone());
    };
    if cw == 0 || ch == 0 || cx + cw > img.width || cy + ch > img.height {
        return Err(format!(
            "crop [{cx},{cy},{cw},{ch}] out of bounds for {}x{}",
            img.width, img.height
        ));
    }
    let mut out = RgbaImage::new(cw, ch, Rgba8::rgba(0, 0, 0, 0));
    for y in 0..ch {
        for x in 0..cw {
            out.set(x, y, img.get(cx + x, cy + y));
        }
    }
    Ok(out)
}

fn crop_u16(w: u32, h: u32, data: &[u16], crop: Option<[u32; 4]>) -> Result<(u32, u32, Vec<u16>), String> {
    let Some([cx, cy, cw, ch]) = crop else {
        return Ok((w, h, data.to_vec()));
    };
    if cw == 0 || ch == 0 || cx + cw > w || cy + ch > h {
        return Err(format!("depth crop [{cx},{cy},{cw},{ch}] out of bounds for {w}x{h}"));
    }
    let mut out = Vec::with_capacity((cw * ch) as usize);
    for y in 0..ch {
        let row = ((cy + y) * w + cx) as usize;
        out.extend_from_slice(&data[row..row + cw as usize]);
    }
    Ok((cw, ch, out))
}

/// Fast 2-pass Chamfer 3-4 distance transform on a 2D boolean target mask (distance to `target == true`).
fn chamfer_dist_2d(w: usize, h: usize, target: &[bool]) -> Vec<f32> {
    const INF: f32 = 1e6;
    let mut d: Vec<f32> = target
        .iter()
        .map(|&t| if t { 0.0 } else { INF })
        .collect();
    for y in 0..h {
        for x in 0..w {
            let i = y * w + x;
            let mut v = d[i];
            if x > 0 {
                v = v.min(d[i - 1] + 1.0);
            }
            if y > 0 {
                v = v.min(d[i - w] + 1.0);
                if x > 0 {
                    v = v.min(d[i - w - 1] + 1.4142);
                }
                if x + 1 < w {
                    v = v.min(d[i - w + 1] + 1.4142);
                }
            }
            d[i] = v;
        }
    }
    for y in (0..h).rev() {
        for x in (0..w).rev() {
            let i = y * w + x;
            let mut v = d[i];
            if x + 1 < w {
                v = v.min(d[i + 1] + 1.0);
            }
            if y + 1 < h {
                v = v.min(d[i + w] + 1.0);
                if x > 0 {
                    v = v.min(d[i + w - 1] + 1.4142);
                }
                if x + 1 < w {
                    v = v.min(d[i + w + 1] + 1.4142);
                }
            }
            d[i] = v;
        }
    }
    d
}

fn normals_from_depth(res: usize, z: &[f32], mask: &[bool]) -> Vec<V> {
    // Extend depth slightly outside mask to keep silhouette boundary gradients stable.
    let mut z_pad = z.to_vec();
    for _ in 0..3 {
        let prev = z_pad.clone();
        for y in 0..res {
            for x in 0..res {
                let i = y * res + x;
                if mask[i] || prev[i] > 0.0 {
                    continue;
                }
                let mut sum = 0.0f32;
                let mut cnt = 0.0f32;
                for (dx, dy) in [(-1isize, 0), (1, 0), (0, -1), (0, 1)] {
                    let nx = x as isize + dx;
                    let ny = y as isize + dy;
                    if nx >= 0 && ny >= 0 && (nx as usize) < res && (ny as usize) < res {
                        let ni = ny as usize * res + nx as usize;
                        if mask[ni] || prev[ni] > 0.0 {
                            sum += prev[ni];
                            cnt += 1.0;
                        }
                    }
                }
                if cnt > 0.0 {
                    z_pad[i] = sum / cnt;
                }
            }
        }
    }
    // 1-pass separable box blur for clean smooth slopes.
    let mut tmp = vec![0.0f32; res * res];
    for y in 0..res {
        for x in 0..res {
            let x0 = x.saturating_sub(1);
            let x1 = (x + 1).min(res - 1);
            tmp[y * res + x] = (z_pad[y * res + x0] + z_pad[y * res + x] * 2.0 + z_pad[y * res + x1]) * 0.25;
        }
    }
    let mut z_s = vec![0.0f32; res * res];
    for y in 0..res {
        let y0 = y.saturating_sub(1);
        let y1 = (y + 1).min(res - 1);
        for x in 0..res {
            z_s[y * res + x] = (tmp[y0 * res + x] + tmp[y * res + x] * 2.0 + tmp[y1 * res + x]) * 0.25;
        }
    }
    let gain = res as f32 * 0.28;
    let mut normals = vec![V(0., 0., 1.); res * res];
    for y in 0..res {
        let y0 = y.saturating_sub(1);
        let y1 = (y + 1).min(res - 1);
        for x in 0..res {
            let i = y * res + x;
            if !mask[i] {
                continue;
            }
            let x0 = x.saturating_sub(1);
            let x1 = (x + 1).min(res - 1);
            let dzdx = (z_s[y * res + x1] - z_s[y * res + x0]) * 0.5 * gain;
            let dzdy = (z_s[y1 * res + x] - z_s[y0 * res + x]) * 0.5 * gain;
            // Camera space: +X right, +Y up (screen Y down -> flip dzdy), +Z toward viewer.
            normals[i] = V(-dzdx, dzdy, 1.0).unit();
        }
    }
    normals
}

fn load_registered_view(
    id: usize,
    spec: &ViewSpec,
    base_dir: &Path,
    res: usize,
    warm_despill: bool,
    default_weight: f32,
    depth_jump_threshold: f32,
) -> Result<RegisteredView, String> {
    let img_path = base_dir.join(&spec.image);
    let raw = RgbaImage::load_png(&img_path)?;
    let cropped = crop_image(&raw, spec.crop)?;
    let has_alpha = cropped.pixels.iter().any(|p| p.a < 128);

    let depth_raw = if let Some(dpath) = &spec.depth {
        let (dw, dh, dvec) = load_depth_u16_png(base_dir.join(dpath))?;
        Some(crop_u16(dw, dh, &dvec, spec.crop)?)
    } else {
        None
    };

    let norm_raw = if let Some(npath) = &spec.normal {
        let nr = RgbaImage::load_png(base_dir.join(npath))?;
        Some(crop_image(&nr, spec.crop)?)
    } else {
        None
    };

    let mut rgb = vec![[0.0f32; 3]; res * res];
    let mut mask = vec![false; res * res];
    let mut depth = vec![0.0f32; res * res];
    let mut normal = vec![V(0., 0., 1.); res * res];

    let off_x = spec.offset[0] * (res as f32 / 512.0);
    let off_y = spec.offset[1] * (res as f32 / 512.0);
    let (cw, ch) = (cropped.width as usize, cropped.height as usize);
    let sx_ratio = cw as f32 / res as f32;
    let sy_ratio = ch as f32 / res as f32;

    // Area-weighted box downsample onto (res, res) with inverse offset and flip.
    for dy in 0..res {
        let pre_y = dy as f32 - off_y;
        let fy = if spec.flip_y {
            res as f32 - 1.0 - pre_y
        } else {
            pre_y
        };
        if fy < -0.5 || fy >= res as f32 - 0.5 {
            continue;
        }
        let sy0 = ((fy) * sy_ratio).floor().clamp(0., (ch - 1) as f32) as usize;
        let sy1 = (((fy + 1.0) * sy_ratio).ceil()).clamp((sy0 + 1) as f32, ch as f32) as usize;
        for dx in 0..res {
            let pre_x = dx as f32 - off_x;
            let fx = if spec.flip_x {
                res as f32 - 1.0 - pre_x
            } else {
                pre_x
            };
            if fx < -0.5 || fx >= res as f32 - 0.5 {
                continue;
            }
            let sx0 = (fx * sx_ratio).floor().clamp(0., (cw - 1) as f32) as usize;
            let sx1 = (((fx + 1.0) * sx_ratio).ceil()).clamp((sx0 + 1) as f32, cw as f32) as usize;

            let mut fg_cnt = 0.0f32;
            let mut tot_cnt = 0.0f32;
            let mut cr = 0.0f32;
            let mut cg = 0.0f32;
            let mut cb = 0.0f32;
            let mut dz_sum = 0.0f32;
            let mut dz_cnt = 0.0f32;
            let mut n_sum = V::default();
            let mut n_cnt = 0.0f32;

            for sy in sy0..sy1 {
                for sx in sx0..sx1 {
                    tot_cnt += 1.0;
                    let mut p = cropped.get(sx as u32, sy as u32);
                    let fg = if has_alpha {
                        p.a >= 128
                    } else {
                        !is_magenta_bg(p)
                    };
                    if !fg {
                        continue;
                    }
                    if warm_despill {
                        p.b = p.b.min(p.g.saturating_add(13));
                    }
                    fg_cnt += 1.0;
                    cr += p.r as f32;
                    cg += p.g as f32;
                    cb += p.b as f32;

                    if let Some((dw, dh, dvec)) = &depth_raw {
                        let dux = (sx * *dw as usize / cw).min(*dw as usize - 1);
                        let duy = (sy * *dh as usize / ch).min(*dh as usize - 1);
                        let dv = dvec[duy * *dw as usize + dux];
                        if dv > 0 {
                            dz_sum += (dv as f32 - 1.0) / 65534.0;
                            dz_cnt += 1.0;
                        }
                    }
                    if let Some(nimg) = &norm_raw {
                        let nux = (sx * nimg.width as usize / cw).min(nimg.width as usize - 1) as u32;
                        let nuy = (sy * nimg.height as usize / ch).min(nimg.height as usize - 1) as u32;
                        let np = nimg.get(nux, nuy);
                        if np.r > 0 || np.g > 0 || np.b > 0 {
                            let mut vx = np.r as f32 / 127.5 - 1.0;
                            let mut vy = np.g as f32 / 127.5 - 1.0;
                            let vz = np.b as f32 / 127.5 - 1.0;
                            if spec.flip_x {
                                vx = -vx;
                            }
                            if spec.flip_y {
                                vy = -vy;
                            }
                            n_sum = n_sum + V(vx, vy, vz);
                            n_cnt += 1.0;
                        }
                    }
                }
            }

            if tot_cnt > 0.0 && fg_cnt / tot_cnt >= 0.25 {
                let i = dy * res + dx;
                mask[i] = true;
                rgb[i] = [cr / fg_cnt, cg / fg_cnt, cb / fg_cnt];
                if dz_cnt > 0.0 {
                    depth[i] = (dz_sum / dz_cnt).clamp(0.0, 1.0);
                }
                if n_cnt > 0.0 && n_sum.length() > 0.05 {
                    normal[i] = n_sum.unit();
                }
            }
        }
    }

    if !mask.iter().any(|&m| m) {
        return Err(format!("view '{}' produced an empty mask from {}", VIEW_NAMES[id], img_path.display()));
    }

    let inv_mask: Vec<bool> = mask.iter().map(|&m| !m).collect();
    let dist_in = chamfer_dist_2d(res, res, &inv_mask);

    // If no depth map was supplied, synthesize a smooth silhouette dome from distance-to-edge.
    if depth_raw.is_none() {
        let max_d = dist_in.iter().copied().fold(1.0f32, f32::max);
        for i in 0..res * res {
            if mask[i] {
                depth[i] = (dist_in[i] / max_d).sqrt().clamp(0.0, 1.0);
            }
        }
    }
    if norm_raw.is_none() {
        normal = normals_from_depth(res, &depth, &mask);
    }

    // Flag pixels right on the deeper side of a sharp 1px depth-jump cliff (e.g., cloth behind a hand/sword).
    // Skip synthesized smooth domes since they contain no real foreground occluders.
    let mut depth_jump_back = vec![false; res * res];
    if depth_raw.is_some() {
        for y in 0..res {
            for x in 0..res {
                let i = y * res + x;
                if !mask[i] {
                    continue;
                }
                let z0 = depth[i];
                let mut behind_cliff = false;
                for (dx, dy) in [(-1isize, 0), (1, 0), (0, -1), (0, 1)] {
                    let nx = x as isize + dx;
                    let ny = y as isize + dy;
                    if nx < 0 || ny < 0 || (nx as usize) >= res || (ny as usize) >= res {
                        continue;
                    }
                    let ni = ny as usize * res + nx as usize;
                    if mask[ni] && depth[ni] - z0 > depth_jump_threshold {
                        behind_cliff = true;
                        break;
                    }
                }
                depth_jump_back[i] = behind_cliff;
            }
        }
    }

    // Precompute per-row mask spans for fast 2D silhouette envelope alignment.
    let mut fg_row_span = vec![None; res];
    for y in 0..res {
        let (mut lo, mut hi) = (usize::MAX, 0usize);
        for x in 0..res {
            if mask[y * res + x] {
                lo = lo.min(x);
                hi = hi.max(x);
            }
        }
        if lo <= hi {
            fg_row_span[y] = Some((lo, hi));
        }
    }

    Ok(RegisteredView {
        res,
        weight: spec.weight.unwrap_or(default_weight),
        rgb,
        mask,
        depth,
        normal,
        dist_in,
        depth_jump_back,
        fg_row_span,
    })
}

/// Project a model-space point `p` and normal `n` into view `view_id` coordinates `(ix, iy, depth_toward_cam, nv)`.
fn world_to_view(view_id: usize, p: V, n: V, res: usize) -> (f32, f32, f32, f32) {
    let half = res as f32 * 0.5;
    let (u, v, d, nv) = match view_id {
        VIEW_FRONT => (p.0, p.1, p.2, n.2),
        VIEW_BACK => (p.0, p.1, -p.2, -n.2),
        VIEW_RIGHT => (-p.2, p.1, p.0, n.0),
        VIEW_LEFT => (-p.2, p.1, -p.0, -n.0),
        VIEW_TOP => (p.0, p.2, p.1, n.1),
        VIEW_BOTTOM => (p.0, p.2, -p.1, -n.1),
        _ => (p.0, p.1, p.2, n.2),
    };
    (u + half, half - v, d, nv)
}

fn is_contour_pixel(view: &RegisteredView, x: usize, y: usize) -> Option<V> {
    let res = view.res;
    if !view.mask[view.idx(x, y)] {
        return None;
    }
    let mut ox = 0.0f32;
    let mut oy = 0.0f32;
    let mut edge = false;
    for (dx, dy) in [(-1isize, 0), (1, 0), (0, -1), (0, 1)] {
        let nx = x as isize + dx;
        let ny = y as isize + dy;
        let empty = nx < 0
            || ny < 0
            || (nx as usize) >= res
            || (ny as usize) >= res
            || !view.mask[view.idx(nx as usize, ny as usize)];
        if empty {
            edge = true;
            ox += dx as f32;
            oy -= dy as f32; // screen Y down -> +Y up
        }
    }
    if edge {
        let dir = V(ox, oy, 0.0);
        Some(if dir.length() > 0.01 { dir.unit() } else { V(1., 0., 0.) })
    } else {
        None
    }
}

#[inline]
fn smooth_dome(dist_in: f32, rim_width: f32) -> f32 {
    // Smoothstep keeps 1~3px thin features (sword blade, wing tips, hair) razor-thin instead of
    // inflating instantly like sqrt().
    let u = (dist_in / rim_width).clamp(0.0, 1.0);
    u * u * (3.0 - 2.0 * u)
}

/// Compute a smooth local thickness based on distance to silhouette contour so broad
/// torso/skirt forms stay sculpted while thin blades, wings, and hair strands stay sleek.
fn local_thickness_at(dist_in: f32, max_thickness: f32, rim_width: f32) -> f32 {
    let dome = smooth_dome(dist_in, rim_width);
    max_thickness * (0.02 + 0.98 * dome)
}

/// Compute slope-adaptive surfel radius on a heightfield `Z(x, y)` so steep curved folds
/// (viewed at 28°/45°/90°) stay completely watertight without bloating flat camera-facing art.
fn heightfield_radius(z_buf: &[f32], res: usize, x: usize, y: usize, base_r: f32) -> f32 {
    let z0 = z_buf[y * res + x];
    let sample = |xx: isize, yy: isize| -> f32 {
        if xx < 0 || yy < 0 || (xx as usize) >= res || (yy as usize) >= res {
            return z0;
        }
        let v = z_buf[yy as usize * res + xx as usize];
        if v.is_finite() && (v - z0).abs() < 6.0 { v } else { z0 }
    };
    let dzdx = (sample(x as isize + 1, y as isize) - sample(x as isize - 1, y as isize)) * 0.5;
    let dzdy = (sample(x as isize, y as isize + 1) - sample(x as isize, y as isize - 1)) * 0.5;
    let stretch = (1.0 + dzdx * dzdx + dzdy * dzdy).sqrt().clamp(1.0, 2.6);
    base_r * stretch
}

/// Seal the sides of a baked shell. Every pixel is a solid column `[lo, hi]` along Z; whatever part
/// of its side a 4-neighbour leaves uncovered (silhouette rim, depth step, or front/back outlines
/// that disagree) gets wall surfels, so side views never look through the model.
#[allow(clippy::too_many_arguments)]
fn emit_side_walls(
    out: &mut Vec<WorkSurfel>,
    front: &RegisteredView,
    back: Option<&RegisteredView>,
    columns: &[Option<Column>],
    surfel_radius: f32,
    part_id: u8,
    flags: u8,
    locked_layer: bool,
) {
    const MIN_STEP: f32 = 0.5;
    const FOLD: f32 = 3.0; // shorter steps are relief on a face, not a side of the model
    let res = front.res;
    let half = res as f32 * 0.5;
    let spacing = surfel_radius * 0.75;
    let mut spans: Vec<(f32, f32)> = Vec::with_capacity(8);
    for y in 0..res {
        for x in 0..res {
            let i = y * res + x;
            let Some(Column { lo, hi, flap }) = columns[i] else { continue };
            spans.clear();
            let mut dir = V::default();
            for (dx, dy) in [(-1isize, 0isize), (1, 0), (0, -1), (0, 1)] {
                let (nx, ny) = (x as isize + dx, y as isize + dy);
                let inside = nx >= 0 && ny >= 0 && (nx as usize) < res && (ny as usize) < res;
                let neighbor = if inside { columns[ny as usize * res + nx as usize] } else { None };
                // A flap is invisible from one side, so it cannot cover a solid neighbour's wall.
                let exposed = match neighbor.filter(|n| n.flap == 0. || n.flap == flap) {
                    Some(Column { lo: nlo, hi: nhi, .. }) => [(lo.max(nhi), hi), (lo, hi.min(nlo))],
                    None => [(lo, hi), (lo, lo)],
                };
                for (a, b) in exposed {
                    if b - a > MIN_STEP {
                        spans.push((a, b));
                        dir = dir + V(dx as f32, -(dy as f32), 0.) * (b - a);
                    }
                }
            }
            if spans.is_empty() {
                continue;
            }
            // Opposite walls of a one-pixel strand cancel out; any sideways normal works there.
            let normal = if dir.length() > 0.01 { dir.unit() } else { V(1., 0., 0.) };
            // Merge overlaps so a corner pixel does not stack duplicate walls.
            spans.sort_by(|a, b| a.0.total_cmp(&b.0));
            let mut merged = 0;
            for k in 1..spans.len() {
                if spans[k].0 <= spans[merged].1 {
                    spans[merged].1 = spans[merged].1.max(spans[k].1);
                } else {
                    merged += 1;
                    spans[merged] = spans[k];
                }
            }
            spans.truncate(merged + 1);

            let front_rgb = front.mask[i].then(|| front.rgb[i]);
            let back_rgb = back.filter(|b| b.mask[i]).map(|b| b.rgb[i]);
            for &(a, b) in &spans {
                // Folds lean toward the face's normal, so they pick up the same colour donors as the
                // face. Thin rims are whole columns and stay sideways, or they would fatten the outline.
                let (wall_n, wall_flags) = if flap != 0. {
                    // Paint that exists on one side only must stay invisible from the other side.
                    ((normal * 0.9 + V(0., 0., 0.45 * flap)).unit(), flags & !SURFEL_TWO_SIDED)
                } else if b - a > FOLD || (a <= lo && b >= hi) {
                    (normal, flags | SURFEL_TWO_SIDED)
                } else if hi - b < a - lo {
                    ((front.normal[i] * 0.8 + normal * 0.6).unit(), flags | SURFEL_TWO_SIDED)
                } else {
                    let n = back.filter(|v| v.mask[i]).map_or(front.normal[i], |v| v.normal[i]);
                    ((V(n.0, n.1, -n.2) * 0.8 + normal * 0.6).unit(), flags | SURFEL_TWO_SIDED)
                };
                let steps = ((b - a) / spacing).ceil().max(1.) as usize;
                for k in 0..=steps {
                    let z = a + (b - a) * k as f32 / steps as f32;
                    let t = ((hi - z) / (hi - lo).max(1e-3)).clamp(0., 1.);
                    let rgb = match (front_rgb, back_rgb) {
                        (Some(f), Some(r)) => std::array::from_fn(|c| f[c] * (1. - t) + r[c] * t),
                        (Some(f), None) => f.map(|c| c * (1. - 0.28 * t)),
                        (None, Some(r)) => r,
                        (None, None) => continue,
                    };
                    let from_front = back_rgb.is_none() || (front_rgb.is_some() && t < 0.5);
                    out.push(WorkSurfel {
                        pos: V(x as f32 - half, half - y as f32, z),
                        normal: wall_n,
                        radius: surfel_radius * 1.15,
                        rgb,
                        part_id,
                        flags: wall_flags,
                        source_view: if from_front { VIEW_FRONT } else { VIEW_BACK },
                        occl_state: 0,
                        depth_jump_flagged: if from_front {
                            front.depth_jump_back[i]
                        } else {
                            back.is_some_and(|b| b.depth_jump_back[i])
                        },
                        locked_layer,
                    });
                }
            }
        }
    }
}

#[derive(Clone, Copy)]
struct Column {
    lo: f32,
    hi: f32,
    /// `1` = painted on the front only, `-1` = on the back only, `0` = solid.
    flap: f32,
}

/// Z column per pixel for [`emit_side_walls`]. A pixel painted on only one side is a thin flap.
fn shell_columns(front_z: &[f32], back_z: &[f32]) -> Vec<Option<Column>> {
    const FLAP: f32 = 1.6;
    front_z
        .iter()
        .zip(back_z)
        .map(|(&f, &b)| match (f.is_finite(), b.is_finite()) {
            (true, true) => Some(Column { lo: b.min(f), hi: f.max(b), flap: 0. }),
            (true, false) => Some(Column { lo: f - FLAP, hi: f, flap: 1. }),
            (false, true) => Some(Column { lo: b, hi: b + FLAP, flap: -1. }),
            (false, false) => None,
        })
        .collect()
}

/// Nearest-valid RGB lookup inside `view` (used when locking a layer's back silhouette to front
/// while keeping the real painted `back_image` colors).
fn sample_nearest_masked_rgb(view: &RegisteredView, x: usize, y: usize, max_rad: isize) -> Option<[f32; 3]> {
    let res = view.res;
    let i0 = view.idx(x, y);
    if view.mask[i0] {
        return Some(view.rgb[i0]);
    }
    let mut best: Option<(isize, [f32; 3])> = None;
    for r in 1..=max_rad {
        for dy in -r..=r {
            for dx in -r..=r {
                if dx.abs().max(dy.abs()) != r {
                    continue;
                }
                let nx = x as isize + dx;
                let ny = y as isize + dy;
                if nx < 0 || ny < 0 || (nx as usize) >= res || (ny as usize) >= res {
                    continue;
                }
                let ni = view.idx(nx as usize, ny as usize);
                if view.mask[ni] {
                    let d2 = dx * dx + dy * dy;
                    if best.is_none_or(|(bd, _)| d2 < bd) {
                        best = Some((d2, view.rgb[ni]));
                    }
                }
            }
        }
        if let Some((_, rgb)) = best {
            return Some(rgb);
        }
    }
    None
}

#[allow(clippy::too_many_arguments)]
fn bake_relief_shell(
    front: &RegisteredView,
    back: Option<&RegisteredView>,
    depth_scale: f32,
    z_offset_frac: f32,
    z_slope_x: f32,
    wave_amp: f32,
    part_id: u8,
    surfel_radius: f32,
    back_cap: bool,
    two_sided: bool,
    locked_layer: bool,
    lock_back_to_front_sil: bool,
    back_shade: f32,
) -> Vec<WorkSurfel> {
    let res = front.res;
    let half = res as f32 * 0.5;
    let max_thickness = (depth_scale * res as f32).max(2.0);
    let z_shift_base = z_offset_frac * res as f32;
    let rim_width = (res as f32 * 0.09).max(5.0);
    let mut out = Vec::new();
    let base_flags = if two_sided { SURFEL_TWO_SIDED } else { 0 };
    let geo_back = if lock_back_to_front_sil { None } else { back };

    // Shared smooth midline so front/back of thin structures (sword, wing tips, cape fringe)
    // hug tightly around the same plane instead of extruding into thick planks!
    let mut front_z_buf = vec![f32::NAN; res * res];
    let mut back_z_buf = vec![f32::NAN; res * res];
    for y in 0..res {
        for x in 0..res {
            let i = y * res + x;
            let f_on = front.mask[i];
            let b_on = geo_back.is_some_and(|b| b.mask[i]);
            if !f_on && !b_on {
                continue;
            }
            let u = (x as f32 - half) / res as f32;
            let v = (half - y as f32) / res as f32;
            let wave = if wave_amp.abs() > 1e-4 {
                wave_amp * (u * 16.0 + v * 5.0).sin()
            } else {
                0.0
            };
            let z_shift = z_shift_base + z_slope_x * (x as f32 - half) + wave;

            let dist = if f_on && b_on {
                front.dist_in[i].max(geo_back.unwrap().dist_in[i])
            } else if f_on {
                front.dist_in[i]
            } else {
                geo_back.unwrap().dist_in[i]
            };
            let local_thick = local_thickness_at(dist, max_thickness, rim_width);
            let dome = smooth_dome(dist, rim_width);

            if let Some(b) = geo_back {
                let zf_rel = if f_on { front.depth[i] - 0.5 } else { b.depth[i] - 0.5 };
                let zb_rel = if b_on { b.depth[i] - 0.5 } else { front.depth[i] - 0.5 };
                let z_mid = z_shift + max_thickness * 0.30 * (zf_rel - zb_rel) * (0.15 + 0.85 * dome);
                let relief_boost = if f_on && b_on {
                    0.65 + 0.35 * ((front.depth[i] + b.depth[i]) * 0.5)
                } else {
                    0.55
                };
                let half_t = (local_thick * 0.5 * relief_boost).max(0.55);
                if f_on {
                    front_z_buf[i] = z_mid + half_t;
                }
                if b_on {
                    back_z_buf[i] = z_mid - half_t;
                }
            } else {
                let relief_z = z_shift + max_thickness * 0.38 * (front.depth[i] - 0.5) * (0.25 + 0.75 * dome);
                let half_t = (local_thick * 0.45).max(0.5);
                front_z_buf[i] = relief_z + half_t;
                back_z_buf[i] = relief_z - half_t;
            }
        }
    }

    // Front surface surfels
    for y in 0..res {
        let wy = half - y as f32;
        for x in 0..res {
            let i = front.idx(x, y);
            if !front.mask[i] {
                continue;
            }
            let wx = x as f32 - half;
            let front_z = front_z_buf[i];
            let back_z = if back_z_buf[i].is_finite() {
                back_z_buf[i]
            } else {
                front_z - 1.6
            };
            let mut n = front.normal[i];
            if let Some(contour_n) = is_contour_pixel(front, x, y) {
                n = (n * 0.55 + contour_n * 0.45).unit();
            }
            // Apply subtle normal tilt when the layer sweeps along X or ripples as cloth.
            if z_slope_x.abs() > 1e-4 || wave_amp.abs() > 1e-4 {
                let u = (x as f32 - half) / res as f32;
                let v = (half - y as f32) / res as f32;
                let slope_x = z_slope_x + wave_amp * 16.0 / res as f32 * (u * 16.0 + v * 5.0).cos();
                let slope_y = wave_amp * 5.0 / res as f32 * (u * 16.0 + v * 5.0).cos();
                n = (n + V(-slope_x, -slope_y, 0.0)).unit();
            }
            let r_front = heightfield_radius(&front_z_buf, res, x, y, surfel_radius);
            out.push(WorkSurfel {
                pos: V(wx, wy, front_z),
                normal: n,
                radius: r_front,
                rgb: front.rgb[i],
                part_id,
                flags: base_flags,
                source_view: VIEW_FRONT,
                occl_state: 0,
                depth_jump_flagged: front.depth_jump_back[i],
                locked_layer,
            });

            // Synthesized rear face (or silhouette-locked rear face colored from real `back_image`!).
            if geo_back.is_none() && (back_cap || lock_back_to_front_sil) {
                let (bn, rear_rgb) = if let Some(b) = back {
                    let sampled = sample_nearest_masked_rgb(b, x, y, 22).unwrap_or_else(|| {
                        let c = front.rgb[i];
                        [c[0] * back_shade, c[1] * back_shade, c[2] * (back_shade + 0.04).min(1.0)]
                    });
                    let mut rn = if b.mask[i] {
                        V(b.normal[i].0, b.normal[i].1, -b.normal[i].2).unit()
                    } else {
                        V(
                            front.normal[i].0 * 0.5,
                            front.normal[i].1 * 0.5,
                            -front.normal[i].2.max(0.35),
                        )
                        .unit()
                    };
                    if z_slope_x.abs() > 1e-4 || wave_amp.abs() > 1e-4 {
                        let u = (x as f32 - half) / res as f32;
                        let v = (half - y as f32) / res as f32;
                        let slope_x = z_slope_x + wave_amp * 16.0 / res as f32 * (u * 16.0 + v * 5.0).cos();
                        let slope_y = wave_amp * 5.0 / res as f32 * (u * 16.0 + v * 5.0).cos();
                        rn = (rn + V(slope_x, slope_y, 0.0)).unit();
                    }
                    (rn, sampled)
                } else {
                    let c = front.rgb[i];
                    let dark = [
                        c[0] * back_shade,
                        c[1] * back_shade,
                        c[2] * (back_shade + 0.04).min(1.0),
                    ];
                    let rn = V(
                        front.normal[i].0 * 0.5,
                        front.normal[i].1 * 0.5,
                        -front.normal[i].2.max(0.35),
                    )
                    .unit();
                    (rn, dark)
                };
                let r_back = heightfield_radius(&back_z_buf, res, x, y, surfel_radius);
                out.push(WorkSurfel {
                    pos: V(wx, wy, back_z),
                    normal: bn,
                    radius: r_back,
                    rgb: rear_rgb,
                    part_id,
                    flags: base_flags,
                    source_view: if back.is_some() { VIEW_BACK } else { VIEW_FRONT },
                    occl_state: 0,
                    depth_jump_flagged: false,
                    locked_layer,
                });
            }

        }
    }

    // Back surface surfels (only when back owns its own silhouette, not silhouette-locked to front).
    if let Some(b) = geo_back {
        for y in 0..res {
            let wy = half - y as f32;
            for x in 0..res {
                let i = b.idx(x, y);
                if !b.mask[i] {
                    continue;
                }
                let wx = x as f32 - half;
                let back_z = back_z_buf[i];
                let mut bn = V(b.normal[i].0, b.normal[i].1, -b.normal[i].2).unit();
                if let Some(contour_n) = is_contour_pixel(b, x, y) {
                    bn = (bn * 0.55 + contour_n * 0.45).unit();
                }
                let r_back = heightfield_radius(&back_z_buf, res, x, y, surfel_radius);
                out.push(WorkSurfel {
                    pos: V(wx, wy, back_z),
                    normal: bn,
                    radius: r_back,
                    rgb: b.rgb[i],
                    part_id,
                    flags: base_flags,
                    source_view: VIEW_BACK,
                    occl_state: 0,
                    depth_jump_flagged: b.depth_jump_back[i],
                    locked_layer,
                });
            }
        }
    }

    emit_side_walls(
        &mut out,
        front,
        back,
        &shell_columns(&front_z_buf, &back_z_buf),
        surfel_radius,
        part_id,
        base_flags,
        locked_layer,
    );
    out
}

/// Multi-view watertight continuous surfel fusion (never allocates a 3D `N^3` voxel grid!).
/// Builds a unified closed shell anchored on `front`/`back` silhouettes, sculpted continuously
/// by `right`/`left` silhouette spans + `Depth Anything` relative depth & normal maps, then seals
/// contour sides with interpolated skirt surfels. Secondary views (`right`/`left`/`top`/`bottom`)
/// then donate colors through the Z-buffer self-occlusion visibility pass!
fn bake_multi_view(
    views: &[Option<RegisteredView>; 6],
    res: usize,
    depth_scale: f32,
    _tolerance_512: f32,
    surfel_radius: f32,
) -> Vec<WorkSurfel> {
    let half = res as f32 * 0.5;
    let max_thickness = (depth_scale * res as f32).max(4.0);
    let rim_width = (res as f32 * 0.11).max(6.0);

    let Some(front) = views[VIEW_FRONT].as_ref() else {
        // Fallback if only non-front views are provided: use whichever view exists.
        if let Some(first) = views.iter().find_map(Option::as_ref) {
            return bake_relief_shell(first, None, depth_scale, 0.0, 0.0, 0.0, 1, surfel_radius, true, false, false, false, 0.68);
        }
        return Vec::new();
    };
    let back = views[VIEW_BACK].as_ref();

    // Estimate per-row Z center and half-thickness envelope from `right`/`left` 2D silhouettes.
    let mut row_z_mid = vec![0.0f32; res];
    let mut row_z_half = vec![max_thickness * 0.5; res];
    let mut has_side_row = vec![false; res];
    for y in 0..res {
        let mut lo = f32::INFINITY;
        let mut hi = f32::NEG_INFINITY;
        for vid in [VIEW_RIGHT, VIEW_LEFT] {
            if let Some(v) = &views[vid] {
                if let Some((u0, u1)) = v.fg_row_span[y] {
                    let z_front = half - u0 as f32;
                    let z_back = half - u1 as f32;
                    lo = lo.min(z_back);
                    hi = hi.max(z_front);
                }
            }
        }
        if lo <= hi {
            has_side_row[y] = true;
            row_z_mid[y] = (lo + hi) * 0.5;
            row_z_half[y] = ((hi - lo) * 0.5).clamp(2.0, max_thickness * 0.65);
        }
    }
    // Smooth the row envelope vertically so side profile transitions never band horizontally.
    let mut mid_s = row_z_mid.clone();
    let mut half_s = row_z_half.clone();
    for y in 0..res {
        let y0 = y.saturating_sub(3);
        let y1 = (y + 3).min(res - 1);
        let mut sm = 0.0f32;
        let mut sh = 0.0f32;
        let mut cnt = 0.0f32;
        for yy in y0..=y1 {
            if has_side_row[yy] {
                sm += row_z_mid[yy];
                sh += row_z_half[yy];
                cnt += 1.0;
            }
        }
        if cnt > 0.0 {
            mid_s[y] = sm / cnt;
            half_s[y] = sh / cnt;
        }
    }

    // Build unified smooth front/back Z fields + watertight curved side rim bridging.
    let mut front_z_buf = vec![f32::NAN; res * res];
    let mut back_z_buf = vec![f32::NAN; res * res];
    let mut dome_buf = vec![0.0f32; res * res];
    for y in 0..res {
        for x in 0..res {
            let i = y * res + x;
            let f_on = front.mask[i];
            let b_on = back.is_some_and(|b| b.mask[i]);
            if !f_on && !b_on {
                continue;
            }
            let dist = if f_on && b_on {
                front.dist_in[i].max(back.unwrap().dist_in[i])
            } else if f_on {
                front.dist_in[i]
            } else {
                back.unwrap().dist_in[i]
            };
            let dome = smooth_dome(dist, rim_width);
            dome_buf[i] = dome;

            // Blend smoothstep-tapered thickness (thin sword/hair stays sleek!) with side envelope.
            let local_half = (row_z_half[y].min(half_s[y]) * (0.02 + 0.98 * dome)).max(0.55);
            let zf_rel = if f_on { front.depth[i] - 0.5 } else { 0.0 };
            let zb_rel = if b_on { back.unwrap().depth[i] - 0.5 } else { 0.0 };
            let env_mid = if has_side_row[y] { mid_s[y] * 0.35 } else { 0.0 };
            let z_mid = env_mid + max_thickness * 0.25 * (zf_rel - zb_rel) * (0.15 + 0.85 * dome);
            let relief_mod = if f_on && b_on {
                0.55 + 0.45 * ((front.depth[i] + back.unwrap().depth[i]) * 0.5)
            } else {
                0.55
            };
            let ht = (local_half * relief_mod).max(0.55);
            if f_on {
                front_z_buf[i] = z_mid + ht;
            }
            if b_on {
                back_z_buf[i] = z_mid - ht;
            } else if f_on {
                back_z_buf[i] = z_mid - ht;
            }
        }
    }

    // Smooth front_z_buf & back_z_buf lightly (only over valid neighbors) to suppress vertical noise.
    let smooth_z = |buf: &[f32]| -> Vec<f32> {
        let mut out = buf.to_vec();
        for y in 0..res {
            for x in 0..res {
                let i = y * res + x;
                if !buf[i].is_finite() {
                    continue;
                }
                let mut sum = buf[i] * 2.0;
                let mut w = 2.0;
                for (dx, dy) in [(-1isize, 0), (1, 0), (0, -1), (0, 1)] {
                    let nx = x as isize + dx;
                    let ny = y as isize + dy;
                    if nx >= 0 && ny >= 0 && (nx as usize) < res && (ny as usize) < res {
                        let v = buf[ny as usize * res + nx as usize];
                        if v.is_finite() && (v - buf[i]).abs() < 8.0 {
                            sum += v;
                            w += 1.0;
                        }
                    }
                }
                out[i] = sum / w;
            }
        }
        out
    };
    let front_z_buf = smooth_z(&front_z_buf);
    let back_z_buf = smooth_z(&back_z_buf);

    let mut out = Vec::new();
    // Emit front shell + rounded side-wall skirt surfels (connecting front -> back smoothly!).
    for y in 0..res {
        let wy = half - y as f32;
        for x in 0..res {
            let i = y * res + x;
            if !front.mask[i] {
                continue;
            }
            let wx = x as f32 - half;
            let fz = front_z_buf[i];
            let bz = back_z_buf[i];
            let mut fn_w = front.normal[i];
            if let Some(contour_n) = is_contour_pixel(front, x, y) {
                fn_w = (fn_w * 0.65 + contour_n * 0.35).unit();
            }
            let r_f = heightfield_radius(&front_z_buf, res, x, y, surfel_radius);
            out.push(WorkSurfel {
                pos: V(wx, wy, fz),
                normal: fn_w,
                radius: r_f,
                rgb: front.rgb[i],
                part_id: 1,
                flags: 0,
                source_view: VIEW_FRONT,
                occl_state: 0,
                depth_jump_flagged: front.depth_jump_back[i],
                locked_layer: false,
            });

            // Also synthesize back face where `back` mask doesn't cover `front`.
            if back.is_none_or(|b| !b.mask[i]) {
                let bn = V(front.normal[i].0 * 0.5, front.normal[i].1 * 0.5, -front.normal[i].2.max(0.35)).unit();
                let r_b = heightfield_radius(&back_z_buf, res, x, y, surfel_radius);
                out.push(WorkSurfel {
                    pos: V(wx, wy, bz),
                    normal: bn,
                    radius: r_b,
                    rgb: [front.rgb[i][0] * 0.72, front.rgb[i][1] * 0.72, front.rgb[i][2] * 0.76],
                    part_id: 1,
                    flags: 0,
                    source_view: VIEW_FRONT,
                    occl_state: 0,
                    depth_jump_flagged: false,
                    locked_layer: false,
                });
            }

        }
    }

    // Emit back shell surfels (where back mask exists).
    if let Some(b) = back {
        for y in 0..res {
            let wy = half - y as f32;
            for x in 0..res {
                let i = y * res + x;
                if !b.mask[i] {
                    continue;
                }
                let wx = x as f32 - half;
                let bz = back_z_buf[i];
                let mut bn = V(b.normal[i].0, b.normal[i].1, -b.normal[i].2).unit();
                if let Some(contour_n) = is_contour_pixel(b, x, y) {
                    bn = (bn * 0.65 + contour_n * 0.35).unit();
                }
                let r_b = heightfield_radius(&back_z_buf, res, x, y, surfel_radius);
                out.push(WorkSurfel {
                    pos: V(wx, wy, bz),
                    normal: bn,
                    radius: r_b,
                    rgb: b.rgb[i],
                    part_id: 1,
                    flags: 0,
                    source_view: VIEW_BACK,
                    occl_state: 0,
                    depth_jump_flagged: b.depth_jump_back[i],
                    locked_layer: false,
                });
            }
        }
    }

    emit_side_walls(
        &mut out,
        front,
        back,
        &shell_columns(&front_z_buf, &back_z_buf),
        surfel_radius,
        1,
        0,
        false,
    );
    out
}

/// Self-occlusion visibility pass:
/// 1) Rasterizes every surfel onto each view's Z-buffer (`zbuf[v]`).
/// 2) For every surfel, blocks color projection from any view where the surfel lies behind a closer
///    surface (e.g., dress behind a hand/sword) OR behind a sharp depth-jump edge.
/// 3) Reshades using only unoccluded views; if hidden from ALL views (or still flagged behind a
///    foreground jump in 1~2 view mode), marks it occluded and inpaints from nearby unoccluded
///    same-part surfels with matching normals.
fn resolve_occlusion_and_inpaint(
    surfels: &mut [WorkSurfel],
    views: &[Option<RegisteredView>; 6],
    res: usize,
    spec: &OcclusionSpec,
) -> (usize, usize, usize) {
    if !spec.enable || surfels.is_empty() {
        return (0, 0, 0);
    }
    let occl_tol = (spec.depth_tol * res as f32).max(1.5);

    // Build per-view Z-buffer (larger `d` = closer to that view's camera).
    let mut zbufs: Vec<Option<Vec<f32>>> = vec![None; 6];
    for vid in 0..6 {
        if views[vid].is_none() {
            continue;
        }
        let mut zb = vec![f32::NEG_INFINITY; res * res];
        for s in surfels.iter() {
            let (fx, fy, d, _) = world_to_view(vid, s.pos, s.normal, res);
            let cx = fx.round() as isize;
            let cy = fy.round() as isize;
            for oy in -1isize..=1 {
                for ox in -1isize..=1 {
                    let px = cx + ox;
                    let py = cy + oy;
                    if px >= 0 && py >= 0 && (px as usize) < res && (py as usize) < res {
                        let idx = py as usize * res + px as usize;
                        if d > zb[idx] {
                            zb[idx] = d;
                        }
                    }
                }
            }
        }
        zbufs[vid] = Some(zb);
    }

    let mut reprojected_count = 0usize;
    let mut need_inpaint = vec![false; surfels.len()];
    let mut jump_flagged_total = 0usize;

    for (si, s) in surfels.iter_mut().enumerate() {
        if s.locked_layer {
            // Artist explicitly isolated this layer — never bleed colors across layers.
            continue;
        }
        if s.depth_jump_flagged {
            jump_flagged_total += 1;
        }

        let mut acc = [0.0f32; 3];
        let mut w_sum = 0.0f32;
        let mut dominant_blocked = false;
        let mut dominant_seen = false;

        for vid in 0..6 {
            let Some(v) = &views[vid] else { continue };
            let Some(zb) = &zbufs[vid] else { continue };
            let (fx, fy, d, nv) = world_to_view(vid, s.pos, s.normal, res);
            if nv <= 0.08 {
                continue;
            }
            let px = fx.round() as isize;
            let py = fy.round() as isize;
            if px < 0 || py < 0 || (px as usize) >= res || (py as usize) >= res {
                continue;
            }
            let idx = py as usize * res + px as usize;
            if !v.mask[idx] {
                continue;
            }
            let front_d = zb[idx];
            let occluded = d < front_d - occl_tol;
            if vid == s.source_view {
                dominant_seen = true;
                if occluded || s.depth_jump_flagged {
                    dominant_blocked = true;
                }
            }
            // Reject color donation from views where a closer object occludes this surfel,
            // or where this surfel sits behind a sharp depth-jump edge.
            if occluded || (vid == s.source_view && s.depth_jump_flagged) || v.depth_jump_back[idx] {
                continue;
            }
            let w = v.weight * nv.powf(2.0);
            acc[0] += v.rgb[idx][0] * w;
            acc[1] += v.rgb[idx][1] * w;
            acc[2] += v.rgb[idx][2] * w;
            w_sum += w;
        }

        if w_sum > 1e-4 {
            s.rgb = [acc[0] / w_sum, acc[1] / w_sum, acc[2] / w_sum];
            if dominant_blocked && dominant_seen {
                s.occl_state = 1; // rescued cleanly by another unoccluded view!
                reprojected_count += 1;
            }
        } else if dominant_blocked || s.depth_jump_flagged {
            // Hidden from every view -> schedule neighbor inpainting!
            need_inpaint[si] = true;
            s.occl_state = 2;
        }
    }

    // Iterative normal-and-part-aware spatial neighbor inpainting.
    let cell = spec.inpaint_radius.max(2.0);
    let r2 = cell * cell * 2.25;
    let mut grid: HashMap<(i32, i32, i32), Vec<usize>> = HashMap::new();
    for (i, s) in surfels.iter().enumerate() {
        let key = (
            (s.pos.0 / cell).floor() as i32,
            (s.pos.1 / cell).floor() as i32,
            (s.pos.2 / cell).floor() as i32,
        );
        grid.entry(key).or_default().push(i);
    }

    let mut filled = need_inpaint.iter().map(|&b| !b).collect::<Vec<_>>();
    let mut inpainted_count = 0usize;
    for _ in 0..spec.inpaint_iters {
        let mut updates: Vec<(usize, [f32; 3])> = Vec::new();
        for (i, s) in surfels.iter().enumerate() {
            if filled[i] {
                continue;
            }
            let cx = (s.pos.0 / cell).floor() as i32;
            let cy = (s.pos.1 / cell).floor() as i32;
            let cz = (s.pos.2 / cell).floor() as i32;
            let mut acc = [0.0f32; 3];
            let mut w_sum = 0.0f32;
            for dz in -1..=1 {
                for dy in -1..=1 {
                    for dx in -1..=1 {
                        let Some(bucket) = grid.get(&(cx + dx, cy + dy, cz + dz)) else {
                            continue;
                        };
                        for &j in bucket {
                            if !filled[j] || i == j {
                                continue;
                            }
                            let nb = &surfels[j];
                            if nb.part_id != s.part_id {
                                continue;
                            }
                            let nd = s.normal.dot(nb.normal);
                            if nd < 0.25 {
                                continue;
                            }
                            let d2 = (nb.pos - s.pos).dot(nb.pos - s.pos);
                            if d2 > r2 {
                                continue;
                            }
                            let w = (0.3 + nd) / (d2 + 0.5);
                            acc[0] += nb.rgb[0] * w;
                            acc[1] += nb.rgb[1] * w;
                            acc[2] += nb.rgb[2] * w;
                            w_sum += w;
                        }
                    }
                }
            }
            if w_sum > 1e-5 {
                updates.push((i, [acc[0] / w_sum, acc[1] / w_sum, acc[2] / w_sum]));
            }
        }
        if updates.is_empty() {
            break;
        }
        for (i, rgb) in updates {
            surfels[i].rgb = rgb;
            filled[i] = true;
            inpainted_count += 1;
        }
    }

    (reprojected_count, inpainted_count, jump_flagged_total)
}

fn save_occlusion_debug(surfels: &[WorkSurfel], res: usize, path: &Path) -> Result<(), String> {
    let mut rgb = vec![23u8; res * res * 3];
    for y in 0..res {
        for x in 0..res {
            let o = (y * res + x) * 3;
            rgb[o] = 23;
            rgb[o + 1] = 29;
            rgb[o + 2] = 38;
        }
    }
    let mut zbuf = vec![f32::NEG_INFINITY; res * res];
    for s in surfels {
        // Show rear/hidden occlusions clearly by keeping occluded surfels visible if nothing else is drawn,
        // or showing frontmost with state color coding.
        let (fx, fy, d, _) = world_to_view(VIEW_FRONT, s.pos, s.normal, res);
        let px = fx.round() as isize;
        let py = fy.round() as isize;
        if px < 0 || py < 0 || (px as usize) >= res || (py as usize) >= res {
            continue;
        }
        let idx = py as usize * res + px as usize;
        // Prioritize surfacing occlusion markers on top of normal pixels so defects jump out visually.
        let col = if s.occl_state == 2 {
            [255, 64, 210] // magenta = hidden from all views & inpainted
        } else if s.occl_state == 1 {
            [40, 235, 255] // cyan = occluded in dominant view & rescued by another view
        } else if s.depth_jump_flagged {
            [255, 220, 60] // yellow = depth-jump cliff edge
        } else {
            let lum = (0.2126 * s.rgb[0] + 0.7152 * s.rgb[1] + 0.0722 * s.rgb[2]).clamp(0., 255.) * 0.65;
            [lum as u8, lum as u8, lum as u8]
        };
        let is_marker = s.occl_state > 0 || s.depth_jump_flagged;
        if is_marker || d >= zbuf[idx] {
            if !is_marker {
                zbuf[idx] = d;
            }
            let o = idx * 3;
            rgb[o..o + 3].copy_from_slice(&col);
        }
    }
    save_rgb_png(res as u32, res as u32, &rgb, path)
}

fn export_godot_bundle(
    cfg: &SurfelBakeConfig,
    srf: Arc<SrfFile>,
    palette: &Palette,
    out_dir: &Path,
) -> Result<(), String> {
    let g = &cfg.godot;
    let [cw, ch] = g.cell_size;
    if cw == 0 || ch == 0 || g.angles_deg.is_empty() {
        return Err("godot export: invalid cell_size or empty angles_deg".into());
    }
    let cols = g.cols.max(1).min(g.angles_deg.len() as u32);
    let rows = ((g.angles_deg.len() as u32) + cols - 1) / cols;
    let atlas_w = cw * cols;
    let atlas_h = ch * rows;
    let transparent_idx = palette.transparent_index.unwrap_or(0);

    let bmin = srf.header.bbox_min;
    let bmax = srf.header.bbox_max;
    let mid = V(
        (bmin[0] + bmax[0]) * 0.5,
        (bmin[1] + bmax[1]) * 0.5,
        (bmin[2] + bmax[2]) * 0.5,
    );
    let mh = (bmax[1] - bmin[1]).max(1.0);
    let mw = (bmax[0] - bmin[0]).max(bmax[2] - bmin[2]).max(1.0);
    let fill = g.scale_fill.clamp(0.2, 0.98);
    let scale = (ch as f32 * fill / mh).min(cw as f32 * fill / mw);
    let diag = ((bmax[0] - bmin[0]).powi(2) + (bmax[1] - bmin[1]).powi(2) + (bmax[2] - bmin[2]).powi(2)).sqrt() * scale;
    let distance = (diag * 2.5).max(300.0);

    let pivot_x = (cw as f32 * 0.5).round();
    let pivot_y = (ch.saturating_sub(g.bottom_margin)) as f32;
    let origin = [pivot_x, pivot_y - mh * scale * 0.5];
    let pitch = g.pitch_deg.to_radians();

    let mut sheet = IndexedCanvas::new(atlas_w, atlas_h, palette.clone(), transparent_idx)?;
    let mut normal_atlas = vec![0u8; (atlas_w as usize) * (atlas_h as usize) * 3];
    for px in normal_atlas.chunks_exact_mut(3) {
        px.copy_from_slice(&[128, 128, 255]);
    }
    let mut depth_atlas = vec![0u8; (atlas_w as usize) * (atlas_h as usize)];

    let mut anchors = Vec::with_capacity(g.angles_deg.len());
    let mut frames_idx = Vec::with_capacity(g.angles_deg.len());
    let depth_near = distance - diag * 0.55;
    let depth_far = distance + diag * 0.55;
    let depth_span = (depth_far - depth_near).max(1.0);

    for (fi, &deg) in g.angles_deg.iter().enumerate() {
        let yaw = deg.to_radians();
        let mut model = splat::Model::from_srf(srf.clone(), origin, distance, scale, yaw, pitch);
        model.target = mid;
        model.outline = g.outline.clone();
        model.light = g.light.map(|v| V(v[0], v[1], v[2]));
        let (right, up, camera) = model.camera_basis(0.);

        let mut cell_canvas = IndexedCanvas::new(cw, ch, palette.clone(), transparent_idx)?;
        let mut gb = GBuffer::new(cw as usize, ch as usize);
        model.render_with_gbuffer(&mut cell_canvas, 0., Some(&mut gb))?;

        let gx = (fi as u32 % cols) * cw;
        let gy = (fi as u32 / cols) * ch;
        // Blit indexed pixels
        for y in 0..ch {
            for x in 0..cw {
                if let Some(p) = cell_canvas.get_pixel(x as i32, y as i32) {
                    sheet.set_pixel((gx + x) as i32, (gy + y) as i32, p);
                }
            }
        }
        // Blit OpenGL/Godot 4 camera-space normal map
        let norm_rgb = gb.to_normal_rgb(right, up, camera, [128, 128, 255]);
        for y in 0..ch as usize {
            let s = y * cw as usize * 3;
            let d = ((gy as usize + y) * atlas_w as usize + gx as usize) * 3;
            normal_atlas[d..d + cw as usize * 3].copy_from_slice(&norm_rgb[s..s + cw as usize * 3]);
        }
        // Blit 8-bit grayscale depth (bright = closer, 0 = empty)
        for y in 0..ch as usize {
            for x in 0..cw as usize {
                let d = gb.depth[y * cw as usize + x];
                if d.is_finite() {
                    let norm_d = (1.0 - (d - depth_near) / depth_span).clamp(0.0, 1.0);
                    depth_atlas[(gy as usize + y) * atlas_w as usize + gx as usize + x] =
                        1 + (norm_d * 254.0).round() as u8;
                }
            }
        }

        // Compute cell-local pivot-relative anchors.
        let head_world = V(mid.0, bmax[1], mid.2) - mid;
        let head_x = origin[0] + head_world.dot(right) - pivot_x;
        let head_y = origin[1] - head_world.dot(up) - pivot_y;
        anchors.push(json!({
            "frame": fi,
            "angle_deg": deg,
            "root": [0, 0],
            "center": [0, -(mh * scale * 0.5).round()],
            "head": [head_x.round(), head_y.round()]
        }));
        frames_idx.push(fi);
    }

    save_indexed_png(&sheet, out_dir.join("sheet.png"))?;
    save_rgb_png(atlas_w, atlas_h, &normal_atlas, out_dir.join("sheet_normal.png"))?;
    save_gray_png(atlas_w, atlas_h, &depth_atlas, out_dir.join("sheet_depth.png"))?;

    let pal_hex: Vec<String> = palette
        .colors()
        .iter()
        .map(|c| format!("#{:02x}{:02x}{:02x}{:02x}", c.r, c.g, c.b, c.a))
        .collect();
    let layer_meta: Vec<serde_json::Value> = cfg
        .layers
        .iter()
        .map(|l| json!({ "name": l.name, "part_id": l.part_id }))
        .collect();
    let actor = json!({
        "name": cfg.name,
        "source_srf": format!("{}.srf", cfg.name),
        "sheet": "sheet.png",
        "normal_sheet": "sheet_normal.png",
        "depth_sheet": "sheet_depth.png",
        "atlas_size": [atlas_w, atlas_h],
        "cell_size": [cw, ch],
        "columns": cols,
        "rows": rows,
        "pivot": [pivot_x, pivot_y],
        "transparent_index": palette.transparent_index,
        "palette_count": palette.len(),
        "palette": pal_hex,
        "layers": layer_meta,
        "clips": {
            (g.clip_name.clone()): {
                "frames": frames_idx,
                "angles_deg": g.angles_deg,
                "pitch_deg": g.pitch_deg,
                "fps": g.fps,
                "loop": g.angles_deg.len() > 1
            }
        },
        "anchors": anchors
    });
    fs::write(
        out_dir.join("actor.json"),
        serde_json::to_string_pretty(&actor).map_err(|e| e.to_string())?,
    )
    .map_err(|e| e.to_string())?;
    Ok(())
}

pub fn run_surfel_bake(input: &Path, out_dir_override: Option<&Path>) -> Result<(), String> {
    let t0 = Instant::now();
    let text = fs::read_to_string(input).map_err(|e| format!("read {}: {e}", input.display()))?;
    let cfg: SurfelBakeConfig = serde_json::from_str(&text).map_err(|e| format!("parse config: {e}"))?;
    if cfg.name.is_empty() || cfg.name.contains('/') || cfg.name.contains('\\') || cfg.name == ".." {
        return Err("surfel-bake: invalid name".into());
    }
    if !(16..=512).contains(&cfg.resolution) {
        return Err("surfel-bake: resolution must be 16..=512".into());
    }
    if !(2..=256).contains(&cfg.max_colors) {
        return Err("surfel-bake: max_colors must be 2..=256".into());
    }
    let base_dir = input.parent().unwrap_or_else(|| Path::new("."));
    let out_dir = out_dir_override
        .map(PathBuf::from)
        .unwrap_or_else(|| PathBuf::from("output/surfels").join(&cfg.name));
    fs::create_dir_all(&out_dir).map_err(|e| e.to_string())?;

    let mut views: [Option<RegisteredView>; 6] = [None, None, None, None, None, None];
    let mut work_surfels: Vec<WorkSurfel> = Vec::new();
    let mut palette_imgs: Vec<RgbaImage> = Vec::new();

    if !cfg.layers.is_empty() {
        // Explicit multi-layer baking: zero cross-layer bleed (e.g., hand/sword/dress separated).
        for layer in &cfg.layers {
            let fspec = ViewSpec {
                image: layer.image.clone(),
                depth: layer.depth.clone(),
                normal: layer.normal.clone(),
                crop: layer.crop,
                flip_x: layer.flip_x,
                flip_y: layer.flip_y,
                offset: layer.offset,
                weight: Some(1.0),
            };
            let fv = load_registered_view(
                VIEW_FRONT,
                &fspec,
                base_dir,
                cfg.resolution,
                cfg.warm_despill,
                1.0,
                cfg.occlusion.depth_jump_threshold,
            )?;
            let bv = if let Some(bi) = &layer.back_image {
                let bspec = ViewSpec {
                    image: bi.clone(),
                    depth: layer.back_depth.clone(),
                    normal: layer.back_normal.clone(),
                    crop: layer.crop,
                    flip_x: layer.flip_x,
                    flip_y: layer.flip_y,
                    offset: layer.offset,
                    weight: Some(0.9),
                };
                Some(load_registered_view(
                    VIEW_BACK,
                    &bspec,
                    base_dir,
                    cfg.resolution,
                    cfg.warm_despill,
                    0.9,
                    cfg.occlusion.depth_jump_threshold,
                )?)
            } else {
                None
            };
            let layer_surfels = bake_relief_shell(
                &fv,
                bv.as_ref(),
                layer.thickness,
                layer.z_offset,
                layer.z_slope_x,
                layer.wave_amp,
                layer.part_id,
                cfg.surfel_radius,
                bv.is_none() && cfg.back_cap,
                layer.two_sided,
                true,
                layer.lock_back_to_front_silhouette,
                layer.auto_back_from_front_shade,
            );
            work_surfels.extend(layer_surfels);
            palette_imgs.push(view_to_sample_rgba(&fv));
            if let Some(b) = bv {
                palette_imgs.push(view_to_sample_rgba(&b));
            }
            if views[VIEW_FRONT].is_none() {
                views[VIEW_FRONT] = Some(fv);
            }
        }
    } else {
        for (vid, &vname) in VIEW_NAMES.iter().enumerate() {
            let Some(vspec) = cfg.views.get(vname) else {
                continue;
            };
            let def_w = match vid {
                VIEW_FRONT => 1.0,
                VIEW_BACK => 0.85,
                _ => cfg.side_weight,
            };
            let rv = load_registered_view(
                vid,
                vspec,
                base_dir,
                cfg.resolution,
                cfg.warm_despill,
                def_w,
                cfg.occlusion.depth_jump_threshold,
            )?;
            palette_imgs.push(view_to_sample_rgba(&rv));
            views[vid] = Some(rv);
        }

        let ds = if cfg.depth_scale > 0.0 {
            cfg.depth_scale
        } else {
            match cfg.mode {
                BakeMode::Relief1view => 0.34,
                BakeMode::Relief2view => 0.48,
                BakeMode::MultiView => 0.62,
            }
        };

        match cfg.mode {
            BakeMode::Relief1view => {
                let front = views[VIEW_FRONT]
                    .as_ref()
                    .ok_or("relief_1view requires views.front")?;
                work_surfels = bake_relief_shell(
                    front,
                    None,
                    ds,
                    0.0,
                    0.0,
                    0.0,
                    1,
                    cfg.surfel_radius,
                    cfg.back_cap,
                    false,
                    false,
                    false,
                    0.68,
                );
            }
            BakeMode::Relief2view => {
                let front = views[VIEW_FRONT]
                    .as_ref()
                    .ok_or("relief_2view requires views.front")?;
                let back = views[VIEW_BACK]
                    .as_ref()
                    .ok_or("relief_2view requires views.back")?;
                work_surfels = bake_relief_shell(
                    front,
                    Some(back),
                    ds,
                    0.0,
                    0.0,
                    0.0,
                    1,
                    cfg.surfel_radius,
                    false,
                    false,
                    false,
                    false,
                    0.68,
                );
            }
            BakeMode::MultiView => {
                if views.iter().all(Option::is_none) {
                    return Err("multi_view requires at least one view".into());
                }
                work_surfels = bake_multi_view(
                    &views,
                    cfg.resolution,
                    ds,
                    cfg.tolerance,
                    cfg.surfel_radius,
                );
            }
        }
    }

    let (reprojected, inpainted, jump_flagged) =
        resolve_occlusion_and_inpaint(&mut work_surfels, &views, cfg.resolution, &cfg.occlusion);

    save_occlusion_debug(&work_surfels, cfg.resolution, &out_dir.join("occlusion_debug.png"))?;

    // Build strict palette (<=64 colors, slot 63 transparent reserved when enabled).
    let sources: Vec<PaletteSampleSource<'_>> = palette_imgs
        .iter()
        .enumerate()
        .map(|(i, img)| PaletteSampleSource {
            image: img,
            weight: if i == 0 { 2.0 } else { 1.0 },
        })
        .collect();
    let palette = extract_palette_oklab(
        &cfg.name,
        &sources,
        &[],
        cfg.max_colors,
        cfg.reserve_transparent,
    )?;

    let surfels: Vec<Surfel> = work_surfels
        .iter()
        .map(|s| {
            let rgba = Rgba8::rgb(
                s.rgb[0].round().clamp(0., 255.) as u8,
                s.rgb[1].round().clamp(0., 255.) as u8,
                s.rgb[2].round().clamp(0., 255.) as u8,
            );
            Surfel {
                pos: s.pos,
                normal: s.normal,
                radius: s.radius,
                albedo_idx: palette.nearest_opaque(rgba),
                part_id: s.part_id,
                flags: s.flags,
            }
        })
        .collect();
    let pal_rgba: Vec<[u8; 4]> = palette.colors().iter().map(|c| [c.r, c.g, c.b, c.a]).collect();
    let srf = SrfFile::from_surfels(surfels, pal_rgba, true);
    let srf_path = out_dir.join(format!("{}.srf", cfg.name));
    srf.save(&srf_path)?;
    let srf_bytes = fs::metadata(&srf_path).map_err(|e| e.to_string())?.len();

    let srf_arc = Arc::new(srf);
    export_godot_bundle(&cfg, srf_arc.clone(), &palette, &out_dir)?;

    let loaded_views: Vec<&str> = VIEW_NAMES
        .iter()
        .enumerate()
        .filter_map(|(i, &n)| views[i].as_ref().map(|_| n))
        .collect();
    let report = json!({
        "name": cfg.name,
        "mode": format!("{:?}", cfg.mode),
        "resolution": cfg.resolution,
        "views_used": loaded_views,
        "layers_used": cfg.layers.len(),
        "surfel_count": srf_arc.surfels.len(),
        "srf_bytes": srf_bytes,
        "palette_colors": palette.len(),
        "transparent_index": palette.transparent_index,
        "occlusion": {
            "enabled": cfg.occlusion.enable,
            "depth_jump_flagged": jump_flagged,
            "reprojected_from_other_view": reprojected,
            "inpainted_from_neighbors": inpainted
        },
        "godot_cell_size": cfg.godot.cell_size,
        "godot_frames": cfg.godot.angles_deg.len(),
        "elapsed_ms": t0.elapsed().as_secs_f32() * 1000.0
    });
    fs::write(
        out_dir.join("report.json"),
        serde_json::to_string_pretty(&report).map_err(|e| e.to_string())?,
    )
    .map_err(|e| e.to_string())?;
    println!(
        "Baked {} ({} surfels, {} B, {} colors, reprojected={}, inpainted={}) -> {}",
        cfg.name,
        srf_arc.surfels.len(),
        srf_bytes,
        palette.len(),
        reprojected,
        inpainted,
        out_dir.display()
    );
    Ok(())
}

fn view_to_sample_rgba(v: &RegisteredView) -> RgbaImage {
    let mut img = RgbaImage::new(v.res as u32, v.res as u32, Rgba8::rgba(0, 0, 0, 0));
    for i in 0..v.res * v.res {
        if v.mask[i] {
            img.pixels[i] = Rgba8::rgb(
                v.rgb[i][0].round().clamp(0., 255.) as u8,
                v.rgb[i][1].round().clamp(0., 255.) as u8,
                v.rgb[i][2].round().clamp(0., 255.) as u8,
            );
        }
    }
    img
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn occlusion_gating_prevents_hand_painting_dress_behind_it() {
        // Synthetic scene: blue dress surface at z=0, red hand surface floating in front at z=12.
        // The front view only sees red at center; left/right/back see blue.
        let res = 32usize;
        let make_view = |rgb_fill: [f32; 3]| {
            let mask = vec![true; res * res];
            let rgb = vec![rgb_fill; res * res];
            let depth = vec![0.5f32; res * res];
            let normal = vec![V(0., 0., 1.); res * res];
            RegisteredView {
                res,
                weight: 1.0,
                rgb,
                mask,
                depth,
                normal,
                dist_in: vec![4.; res * res],
                depth_jump_back: vec![false; res * res],
                fg_row_span: vec![Some((0, res - 1)); res],
            }
        };
        let mut front_view = make_view([20., 70., 230.]); // blue dress elsewhere
        for y in 0..res {
            for x in 0..=17 {
                front_view.rgb[y * res + x] = [230., 20., 20.]; // red foreground hand at center/left
            }
        }
        let views: [Option<RegisteredView>; 6] = [
            Some(front_view),
            Some(make_view([20., 70., 230.])),  // blue dress
            None,
            None,
            None,
            None,
        ];
        // Build surfels: 1 red hand at (0,0,12), 1 hidden blue-dress surfel behind it at (0,0,0)
        // erroneously tagged with front's red RGB and source_view=FRONT, plus surrounding blue surfels.
        let mut surfels = vec![
            WorkSurfel {
                pos: V(0., 0., 12.),
                normal: V(0., 0., 1.),
                radius: 1.0,
                rgb: [230., 20., 20.],
                part_id: 1,
                flags: 0,
                source_view: VIEW_FRONT,
                occl_state: 0,
                depth_jump_flagged: false,
                locked_layer: false,
            },
            WorkSurfel {
                pos: V(0., 0., 0.),
                normal: V(0., 0., 1.),
                radius: 1.0,
                rgb: [230., 20., 20.], // contaminated from front hand!
                part_id: 1,
                flags: 0,
                source_view: VIEW_FRONT,
                occl_state: 0,
                depth_jump_flagged: false,
                locked_layer: false,
            },
            WorkSurfel {
                pos: V(2., 0., 0.),
                normal: V(0., 0., 1.),
                radius: 1.0,
                rgb: [20., 70., 230.],
                part_id: 1,
                flags: 0,
                source_view: VIEW_BACK,
                occl_state: 0,
                depth_jump_flagged: false,
                locked_layer: false,
            },
        ];
        let spec = OcclusionSpec {
            enable: true,
            depth_tol: 0.05,
            depth_jump_threshold: 0.08,
            inpaint_iters: 6,
            inpaint_radius: 4.0,
        };
        let (_, inpainted, _) = resolve_occlusion_and_inpaint(&mut surfels, &views, res, &spec);
        // Hand stays red.
        assert!(surfels[0].rgb[0] > 200. && surfels[0].rgb[2] < 50.);
        // Hidden dress surfel MUST be inpainted blue (NOT red!).
        assert_eq!(inpainted, 1);
        assert_eq!(surfels[1].occl_state, 2);
        assert!(surfels[1].rgb[2] > 200. && surfels[1].rgb[0] < 50., "got {:?}", surfels[1].rgb);
    }

    #[test]
    fn relief_1view_builds_watertight_shell_and_exports_godot_bundle() {
        let dir = std::env::temp_dir().join("dotforge_surfel_1view_test");
        let _ = fs::remove_dir_all(&dir);
        fs::create_dir_all(&dir).unwrap();
        let img_path = dir.join("sprite.png");
        let pal = Palette::new(
            "badge",
            vec![
                Rgba8::rgb(220, 180, 90),
                Rgba8::rgb(170, 40, 45),
            ],
            2,
            None,
        )
        .unwrap();
        let mut canvas = IndexedCanvas::new(24, 24, pal, 0).unwrap();
        let mut visible = vec![false; 24 * 24];
        for y in 4..20 {
            for x in 6..18 {
                let c = if y < 10 { 0 } else { 1 };
                canvas.set_pixel(x, y, c);
                visible[(y * 24 + x) as usize] = true;
            }
        }
        dotforge_core::export::save_layer_png(&canvas, &visible, &img_path).unwrap();

        let cfg_path = dir.join("bake.json");
        let cfg = json!({
            "name": "test_badge",
            "mode": "relief_1view",
            "resolution": 32,
            "max_colors": 16,
            "views": { "front": { "image": "sprite.png" } },
            "godot": {
                "cell_size": [48, 48],
                "angles_deg": [0, 90, 180, 270],
                "cols": 2,
                "outline": { "color": 0, "threshold": 4.0 }
            }
        });
        fs::write(&cfg_path, serde_json::to_string(&cfg).unwrap()).unwrap();
        let out_dir = dir.join("out");
        run_surfel_bake(&cfg_path, Some(&out_dir)).unwrap();
        for f in [
            "test_badge.srf",
            "sheet.png",
            "sheet_normal.png",
            "sheet_depth.png",
            "actor.json",
            "occlusion_debug.png",
            "report.json",
        ] {
            assert!(out_dir.join(f).exists(), "missing {f}");
        }
        let actor: serde_json::Value = serde_json::from_str(&fs::read_to_string(out_dir.join("actor.json")).unwrap()).unwrap();
        assert_eq!(actor["cell_size"], json!([48, 48]));
        let pal_count = actor["palette_count"].as_u64().unwrap();
        assert!(pal_count <= 16);
        assert_eq!(actor["transparent_index"], json!(pal_count - 1));
        let _ = fs::remove_dir_all(&dir);
    }

    /// Side views used to look straight through the model wherever the relief stepped or the front
    /// and back outlines disagreed.
    #[test]
    fn side_views_have_no_holes_when_relief_steps_and_outlines_disagree() {
        let res = 48usize;
        let make_view = |x0: usize, x1: usize| {
            let (mut mask, mut dist_in, mut depth) =
                (vec![false; res * res], vec![0.; res * res], vec![0.5; res * res]);
            // Reaches the last row on purpose: the old bridge pass indexed past the buffer there.
            for y in 6..res {
                for x in x0..x1 {
                    let i = y * res + x;
                    mask[i] = true;
                    dist_in[i] = (x - x0 + 1).min(x1 - x).min(y - 5) as f32;
                    depth[i] = if (y / 6) % 2 == 0 { 1.0 } else { 0.0 };
                }
            }
            RegisteredView {
                res,
                weight: 1.0,
                rgb: vec![[200., 60., 40.]; res * res],
                mask,
                depth,
                normal: vec![V(0., 0., 1.); res * res],
                dist_in,
                depth_jump_back: vec![false; res * res],
                fg_row_span: vec![None; res],
            }
        };
        let holes = |work: &[WorkSurfel], deg: f32| {
            let surfels = work
                .iter()
                .map(|s| Surfel {
                    pos: s.pos,
                    normal: s.normal,
                    radius: s.radius,
                    albedo_idx: 1,
                    part_id: s.part_id,
                    flags: s.flags,
                })
                .collect();
            let srf = SrfFile::from_surfels(surfels, vec![[0, 0, 0, 0], [200, 60, 40, 255]], true);
            let pal = Palette::new("t", vec![Rgba8::rgb(0, 0, 0), Rgba8::rgb(200, 60, 40)], 2, None).unwrap();
            let mut canvas = IndexedCanvas::new(96, 96, pal, 0).unwrap();
            let model = splat::Model::from_srf(Arc::new(srf), [48., 48.], 400., 1.0, deg.to_radians(), 0.);
            model.render(&mut canvas, 0.).unwrap();
            // A hole is an empty pixel that the background cannot reach.
            let filled = |x: i32, y: i32| canvas.get_pixel(x, y) == Some(1);
            let drawn = (0..96 * 96).filter(|i| filled(i % 96, i / 96)).count();
            assert!(drawn > 500, "only {drawn} pixels drawn at {deg}");
            let mut outside = vec![false; 96 * 96];
            let mut stack = vec![(0i32, 0i32)];
            while let Some((x, y)) = stack.pop() {
                if !(0..96).contains(&x) || !(0..96).contains(&y) || filled(x, y) || outside[(y * 96 + x) as usize] {
                    continue;
                }
                outside[(y * 96 + x) as usize] = true;
                stack.extend([(x - 1, y), (x + 1, y), (x, y - 1), (x, y + 1)]);
            }
            96 * 96 - drawn - outside.iter().filter(|&&o| o).count()
        };
        let front = make_view(8, 36);
        let back = make_view(13, 42);
        let relief = bake_relief_shell(
            &front, Some(&back), 0.5, 0., 0., 0., 1, 0.96, false, false, false, false, 0.68,
        );
        let multi = bake_multi_view(
            &[Some(make_view(8, 36)), Some(make_view(13, 42)), None, None, None, None],
            res, 0.5, 14., 0.98,
        );
        for (name, work) in [("relief_2view", &relief), ("multi_view", &multi)] {
            for deg in [60., 90., 120., 240., 270., 300.] {
                assert_eq!(holes(work, deg), 0, "{name} at {deg} degrees");
            }
        }
    }
}
