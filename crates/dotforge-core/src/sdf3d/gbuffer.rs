//! Shared depth/normal/tag G-buffer, selective outlining (sel-out), and 3D depth-aware beams.
use super::{orbit, V};
use crate::dither::{dither_ramp_pixel, OrderedMatrix};
use crate::IndexedCanvas;
use serde::Deserialize;
use std::f32::consts::TAU;

pub const KIND_EMPTY: u8 = 0;
pub const KIND_SDF: u8 = 1;
pub const KIND_VOXEL: u8 = 2;
pub const KIND_BILLBOARD: u8 = 3;
pub const KIND_SPLAT: u8 = 4;

/// Screen-space geometry buffer shared across `sdf3d`, `voxel3d`, `beacon_beam_3d`, and `depth_outline`.
/// `depth` matches `sdf3d::trace` ray depth (smaller value is closer to the camera).
#[derive(Clone, Debug)]
pub struct GBuffer {
    pub width: usize,
    pub height: usize,
    pub depth: Vec<f32>,
    pub normal: Vec<V>,
    pub tag: Vec<u16>,
    pub kind: Vec<u8>,
}

impl GBuffer {
    pub fn new(width: usize, height: usize) -> Self {
        let len = width * height;
        Self {
            width,
            height,
            depth: vec![f32::INFINITY; len],
            normal: vec![V::default(); len],
            tag: vec![0; len],
            kind: vec![KIND_EMPTY; len],
        }
    }

    #[inline]
    pub fn write(&mut self, x: usize, y: usize, depth: f32, normal: V, tag: u16, kind: u8) -> bool {
        if x >= self.width || y >= self.height {
            return false;
        }
        let i = y * self.width + x;
        if depth <= self.depth[i] {
            self.depth[i] = depth;
            self.normal[i] = normal;
            self.tag[i] = tag;
            self.kind[i] = kind;
            true
        } else {
            false
        }
    }

    #[inline]
    pub fn sample_depth(&self, x: i32, y: i32) -> f32 {
        if x < 0 || y < 0 || x as usize >= self.width || y as usize >= self.height {
            return f32::INFINITY;
        }
        self.depth[y as usize * self.width + x as usize]
    }

    #[inline]
    pub fn sample_normal(&self, x: i32, y: i32) -> V {
        if x < 0 || y < 0 || x as usize >= self.width || y as usize >= self.height {
            return V::default();
        }
        self.normal[y as usize * self.width + x as usize]
    }

    #[inline]
    pub fn sample_tag(&self, x: i32, y: i32) -> u16 {
        if x < 0 || y < 0 || x as usize >= self.width || y as usize >= self.height {
            return 0;
        }
        self.tag[y as usize * self.width + x as usize]
    }

    /// Encode G-buffer normals into a Godot 4 / OpenGL camera-space RGB normal map
    /// (`+X` right, `+Y` up, `+Z` toward viewer). Empty pixels use `bg_rgb`.
    pub fn to_normal_rgb(&self, right: V, up: V, camera: V, bg_rgb: [u8; 3]) -> Vec<u8> {
        let mut out = Vec::with_capacity(self.width * self.height * 3);
        for (i, &d) in self.depth.iter().enumerate() {
            if !d.is_finite() || self.kind[i] == KIND_EMPTY {
                out.extend_from_slice(&bg_rgb);
                continue;
            }
            let n = self.normal[i];
            let len = n.length();
            if len <= 1e-6 {
                out.extend_from_slice(&[128, 128, 255]);
                continue;
            }
            let u = n * (1. / len);
            let nx = u.dot(right).clamp(-1., 1.);
            let ny = u.dot(up).clamp(-1., 1.);
            let nz = u.dot(camera).clamp(-1., 1.);
            let enc = |v: f32| ((v * 0.5 + 0.5) * 255.).round().clamp(0., 255.) as u8;
            out.extend_from_slice(&[enc(nx), enc(ny), enc(nz)]);
        }
        out
    }
}

fn default_lit_dot() -> f32 {
    0.25
}

/// Depth-discontinuity outline with optional selective outlining (sel-out) and internal crease lines.
#[derive(Debug, Clone, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Outline {
    pub color: u8,
    pub threshold: f32,
    pub lit_color: Option<u8>,
    #[serde(default = "default_lit_dot")]
    pub lit_dot: f32,
    #[serde(default)]
    pub top: bool,
    pub inner_color: Option<u8>,
    pub inner_threshold: Option<f32>,
    pub normal_dot: Option<f32>,
    #[serde(default)]
    pub tag_edges: bool,
}

impl Outline {
    pub fn validate(&self, palette_len: usize) -> Result<(), String> {
        let ok = |c: u8| (c as usize) < palette_len;
        if !ok(self.color) || self.threshold < 0. {
            return Err("sdf3d: invalid outline".into());
        }
        if self.lit_color.is_some_and(|c| !ok(c)) {
            return Err("sdf3d: invalid outline lit_color".into());
        }
        if self.inner_color.is_some_and(|c| !ok(c)) {
            return Err("sdf3d: invalid outline inner_color".into());
        }
        if self.inner_threshold.is_some_and(|t| t < 0.) {
            return Err("sdf3d: invalid outline inner_threshold".into());
        }
        Ok(())
    }

    /// Apply outline over a viewport region using a shared G-buffer.
    #[allow(clippy::too_many_arguments)]
    pub fn apply_region(
        &self,
        c: &mut IndexedCanvas,
        gb: &GBuffer,
        x0: usize,
        y0: usize,
        x1: usize,
        y1: usize,
        light: Option<V>,
    ) {
        let l = light.filter(|v| v.length() > 0.).map(V::unit);
        let dirs: &[(i32, i32)] = if self.top {
            &[(0, 1), (1, 0), (-1, 0), (0, -1)]
        } else {
            &[(0, 1), (1, 0), (-1, 0)]
        };
        for y in y0..y1 {
            for x in x0..x1 {
                let d0 = gb.sample_depth(x as i32, y as i32);
                if !d0.is_finite() || gb.kind[y * gb.width + x] == KIND_BILLBOARD {
                    continue;
                }
                let n0 = gb.sample_normal(x as i32, y as i32);
                let t0 = gb.sample_tag(x as i32, y as i32);
                let is_outer = dirs
                    .iter()
                    .any(|&(dx, dy)| gb.sample_depth(x as i32 + dx, y as i32 + dy) > d0 + self.threshold);
                if is_outer {
                    let chosen = match (self.lit_color, l) {
                        (Some(lit), Some(lv)) if n0.dot(lv) > self.lit_dot => lit,
                        (Some(lit), None) if n0.1 > 0.45 => lit,
                        _ => self.color,
                    };
                    c.set_pixel(x as i32, y as i32, chosen);
                    continue;
                }
                if let Some(inner) = self.inner_color {
                    let mut hit_inner = false;
                    if let Some(it) = self.inner_threshold {
                        if dirs.iter().any(|&(dx, dy)| {
                            let dj = gb.sample_depth(x as i32 + dx, y as i32 + dy);
                            dj.is_finite() && dj > d0 + it
                        }) {
                            hit_inner = true;
                        }
                    }
                    if !hit_inner {
                        if let Some(nd) = self.normal_dot {
                            for &(dx, dy) in dirs {
                                let dj = gb.sample_depth(x as i32 + dx, y as i32 + dy);
                                if !dj.is_finite() || (dj - d0).abs() > self.threshold {
                                    continue;
                                }
                                let nj = gb.sample_normal(x as i32 + dx, y as i32 + dy);
                                if n0.dot(nj) < nd {
                                    // Prefer the darker/recessed side so crease lines stay 1px thin.
                                    let dark_bias = match l {
                                        Some(lv) => n0.dot(lv) <= nj.dot(lv),
                                        None => dx >= 0 && dy >= 0,
                                    };
                                    if dark_bias {
                                        hit_inner = true;
                                        break;
                                    }
                                }
                            }
                        }
                    }
                    if !hit_inner && self.tag_edges && t0 != 0 {
                        // Single-pixel seam on bottom/right edge between distinct materials/objects.
                        for &(dx, dy) in &[(0, 1), (1, 0)] {
                            let dj = gb.sample_depth(x as i32 + dx, y as i32 + dy);
                            let tj = gb.sample_tag(x as i32 + dx, y as i32 + dy);
                            if tj != 0 && tj != t0 && dj.is_finite() && dj >= d0 - 0.5 {
                                hit_inner = true;
                                break;
                            }
                        }
                    }
                    if hit_inner {
                        c.set_pixel(x as i32, y as i32, inner);
                    }
                }
            }
        }
    }
}

/// Standalone draw op to run a unified sel-out/crease outline across shared `sdf3d` + `voxel3d` depth.
#[derive(Debug, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct DepthOutlineOp {
    pub light: Option<V>,
    pub viewport: Option<[usize; 4]>,
    #[serde(flatten)]
    pub outline: Outline,
}

impl DepthOutlineOp {
    pub fn render(&self, c: &mut IndexedCanvas, gb: &GBuffer) -> Result<(), String> {
        let w = c.width() as usize;
        let h = c.height() as usize;
        let [x0, y0, x1, y1] = self.viewport.unwrap_or([0, 0, w, h]);
        if x0 >= x1 || y0 >= y1 || x1 > w || y1 > h {
            return Err("depth_outline: invalid viewport".into());
        }
        self.outline.validate(c.palette().len())?;
        self.outline.apply_region(c, gb, x0, y0, x1, y1, self.light);
        Ok(())
    }
}

fn default_beam_pitch() -> f32 {
    -0.08
}
fn default_start_offset() -> f32 {
    12.0
}
fn default_spread_deg() -> f32 {
    9.5
}
fn default_depth_bias() -> f32 {
    1.5
}
fn default_flare_radius() -> f32 {
    24.0
}
fn default_beam_matrix() -> OrderedMatrix {
    OrderedMatrix::Bayer4x4
}

/// Depth-aware 3D orthographic rotating volumetric lighthouse beam using the shared G-buffer.
#[derive(Debug, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct BeaconBeam3d {
    pub origin: [f32; 2],
    #[serde(default)]
    pub target: V,
    pub distance: f32,
    #[serde(default)]
    pub yaw: f32,
    #[serde(default)]
    pub osc_yaw: f32,
    #[serde(default)]
    pub pitch: f32,
    #[serde(default)]
    pub turns: f32,
    pub anchor: V,
    #[serde(default)]
    pub beam_yaw: f32,
    #[serde(default = "default_beam_pitch")]
    pub beam_pitch: f32,
    #[serde(default)]
    pub beam_turns: f32,
    pub length: f32,
    #[serde(default = "default_start_offset")]
    pub start_offset: f32,
    #[serde(default = "default_spread_deg")]
    pub spread_deg: f32,
    #[serde(default)]
    pub dual: bool,
    #[serde(default = "default_depth_bias")]
    pub depth_bias: f32,
    #[serde(default = "default_flare_radius")]
    pub flare_radius: f32,
    pub ramp: Vec<u8>,
    #[serde(default = "default_beam_matrix")]
    pub matrix: OrderedMatrix,
    #[serde(default)]
    pub preserve_indices: Vec<u8>,
}

impl BeaconBeam3d {
    pub fn animated(&self) -> bool {
        self.turns != 0. || self.osc_yaw != 0. || self.beam_turns != 0.
    }

    pub fn render(&self, c: &mut IndexedCanvas, gb: Option<&GBuffer>, phase: f32) -> Result<(), String> {
        let len = c.palette().len();
        if self.ramp.is_empty() || self.ramp.iter().any(|&i| i as usize >= len) {
            return Err("beacon_beam_3d: invalid ramp".into());
        }
        if self.distance <= 0. || self.length <= self.start_offset {
            return Err("beacon_beam_3d: invalid distance or length".into());
        }
        let yaw = phase * TAU * self.turns + self.yaw + self.osc_yaw * (phase * TAU).sin();
        let (s, co) = yaw.sin_cos();
        let (a, b) = self.pitch.sin_cos();
        let right = V(co, 0., -s);
        let up = V(-s * a, b, -co * a);
        let cam_ray = orbit(self.target, yaw, self.pitch, 0., 0., self.distance);
        let view = cam_ray.dir;
        let rel = self.anchor - self.target;
        let ax = self.origin[0] + rel.dot(right);
        let ay = self.origin[1] - rel.dot(up);
        let ad = self.distance + rel.dot(view);

        let beam_yaw = self.beam_yaw + phase * TAU * self.beam_turns;
        let (cp, sp) = (self.beam_pitch.cos(), self.beam_pitch.sin());
        let dirs = if self.dual { 2 } else { 1 };
        let tan_half = self.spread_deg.to_radians().max(0.03).tan();

        let w = c.width() as i32;
        let h = c.height() as i32;
        let pad = (self.length * tan_half + self.flare_radius + 8.0).ceil() as i32;
        let x0 = (ax.floor() as i32 - self.length.ceil() as i32 - pad).max(0);
        let x1 = (ax.ceil() as i32 + self.length.ceil() as i32 + pad).min(w - 1);
        let y0 = (ay.floor() as i32 - self.length.ceil() as i32 - pad).max(0);
        let y1 = (ay.ceil() as i32 + self.length.ceil() as i32 + pad).min(h - 1);

        for y in y0..=y1 {
            for x in x0..=x1 {
                if let Some(cur) = c.get_pixel(x, y) {
                    if self.preserve_indices.contains(&cur) {
                        continue;
                    }
                }
                let rx = x as f32 + 0.5 - ax;
                let ry = ay - (y as f32 + 0.5);
                let screen_dist = rx.hypot(ry);
                let scene_depth = gb.map_or(f32::INFINITY, |g| g.sample_depth(x, y));

                let mut best_intensity = 0.0f32;
                let mut best_depth = f32::INFINITY;

                for k in 0..dirs {
                    let yaw_k = beam_yaw + k as f32 * std::f32::consts::PI;
                    let (sy, cy) = yaw_k.sin_cos();
                    let dir = V(sy * cp, sp, cy * cp);
                    let ux = dir.dot(right);
                    let uy = dir.dot(up);
                    let uz = -dir.dot(view); // +1 toward camera, -1 away from camera
                    let u2 = ux * ux + uy * uy;
                    let ulen = u2.sqrt();

                    // Gentle lens flare when a beam aims near the camera.
                    if self.flare_radius > 1.0 && uz > 0.45 && screen_dist < self.flare_radius {
                        let flare_depth = ad - self.start_offset * uz;
                        if flare_depth <= scene_depth + self.depth_bias {
                            let flare = ((uz - 0.45) / 0.55).powf(1.5);
                            let r_fall = (1.0 - screen_dist / self.flare_radius).powf(1.7);
                            let cross = if rx.abs() < 1.8 || ry.abs() < 1.8 { 1.0 } else { 0.45 };
                            let v = flare * r_fall * cross * 1.1;
                            if v > best_intensity {
                                best_intensity = v;
                                best_depth = flare_depth;
                            }
                        }
                    }

                    if ulen < 0.08 {
                        continue;
                    }
                    let t = ((rx * ux + ry * uy) / u2).clamp(0.0, self.length);
                    if t < self.start_offset {
                        continue;
                    }
                    let perp = (rx - ux * t).hypot(ry - uy * t);
                    let half_w = 1.6 + t * tan_half;
                    if perp > half_w {
                        continue;
                    }
                    let beam_depth = ad + t * dir.dot(view);
                    if beam_depth > scene_depth + self.depth_bias {
                        continue;
                    }
                    let dist_fall = (1.0 - (t - self.start_offset) / (self.length - self.start_offset)).powf(0.95);
                    let ang_fall = (1.0 - perp / half_w).powf(1.1);
                    let fore_boost = 0.65 + 0.35 * ((uz + 1.0) * 0.5);
                    let v = (dist_fall * ang_fall * fore_boost * ulen.powf(0.35) * 1.35).min(1.15);
                    if v > best_intensity {
                        best_intensity = v;
                        best_depth = beam_depth;
                    }
                }

                if best_intensity <= 0.03 || best_depth > scene_depth + self.depth_bias {
                    continue;
                }
                if best_intensity > self.matrix.threshold(x as u32, y as u32) {
                    let shade = ((best_intensity - 0.12) / 0.88).clamp(0.0, 1.0);
                    let idx = dither_ramp_pixel(x as u32, y as u32, shade, &self.ramp, self.matrix);
                    c.set_pixel(x, y, idx);
                }
            }
        }
        Ok(())
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::Palette;

    #[test]
    fn sel_out_and_tag_seam() {
        let mut c = IndexedCanvas::new(7, 7, Palette::pico8_16(), 0).unwrap();
        let mut gb = GBuffer::new(7, 7);
        for y in 1..6 {
            for x in 1..6 {
                let n = if y == 1 { V(0., 1., 0.) } else { V(0., -1., 0.) };
                let tag = if x <= 2 { 1 } else { 2 };
                gb.write(x, y, 10., n, tag, KIND_SDF);
                c.set_pixel(x as i32, y as i32, 7);
            }
        }
        let outline: Outline = serde_json::from_str(
            r#"{"color":1,"lit_color":10,"top":true,"threshold":4,"inner_color":5,"tag_edges":true}"#,
        )
        .unwrap();
        outline.apply_region(&mut c, &gb, 0, 0, 7, 7, Some(V(0., 1., 0.)));
        assert_eq!(c.get_pixel(3, 1), Some(10)); // lit top edge uses sel-out lit_color
        assert_eq!(c.get_pixel(3, 5), Some(1)); // shadow bottom edge uses dark ink
        assert_eq!(c.get_pixel(2, 3), Some(5)); // interior tag transition seam at x=2 -> x=3
    }

    #[test]
    fn beacon_respects_gbuffer_occlusion() {
        let mut c = IndexedCanvas::new(64, 32, Palette::pico8_16(), 0).unwrap();
        let mut gb = GBuffer::new(64, 32);
        // Solid wall in front of the beam (depth 10 vs beam at anchor depth 100).
        for y in 0..32 {
            gb.write(28, y, 10., V(0., 0., 1.), 1, KIND_SDF);
        }
        let beam: BeaconBeam3d = serde_json::from_str(
            r#"{"origin":[10,16],"distance":100,"anchor":[0,0,0],"beam_yaw":1.5708,"beam_pitch":0,"length":40,"start_offset":4,"ramp":[9,10,7],"matrix":"none"}"#,
        )
        .unwrap();
        beam.render(&mut c, Some(&gb), 0.).unwrap();
        assert_eq!(c.get_pixel(28, 16), Some(0)); // occluded by wall
        assert_ne!(c.get_pixel(22, 16), Some(0)); // visible before wall
    }
}
