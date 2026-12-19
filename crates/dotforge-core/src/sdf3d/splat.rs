//! Compact indexed surface-splat (`SRF1`) format and orthographic hard-edged surfel rasterizer.
//! Stores continuous octahedral normals and palette indices so renders stay locked to <=64 colors
//! while sharing the scene `GBuffer` (`KIND_SPLAT`) for `sel-out`, creases, and Godot 4 normal maps.
use super::{
    gbuffer::{GBuffer, Outline, KIND_SPLAT},
    pose::{self, Joint, Pose},
    V,
};
use crate::dither::{dither_ramp_pixel, OrderedMatrix};
use crate::IndexedCanvas;
use serde::Deserialize;
use std::{
    collections::BTreeMap,
    f32::consts::TAU,
    fs,
    path::Path,
    sync::{Arc, OnceLock},
};

pub const SRF_MAGIC: &[u8; 4] = b"SRF1";
pub const SRF_VERSION: u16 = 1;
pub const SRF_HEADER_BYTES: usize = 48;
pub const SRF_SURFEL_BYTES: usize = 12;

pub const HEADER_FLAG_BAKED_COLOR: u16 = 1 << 0;
pub const HEADER_FLAG_HAS_PALETTE: u16 = 1 << 1;

pub const SURFEL_TWO_SIDED: u8 = 1 << 0;
pub const SURFEL_EMISSIVE: u8 = 1 << 1;

/// Decoded single surfel in model space (Y-up, right-handed, centered near origin).
#[derive(Clone, Copy, Debug)]
pub struct Surfel {
    pub pos: V,
    pub normal: V,
    pub radius: f32,
    pub albedo_idx: u8,
    pub part_id: u8,
    pub flags: u8,
}

#[derive(Clone, Debug)]
pub struct SrfHeader {
    pub version: u16,
    pub flags: u16,
    pub surfel_count: u32,
    pub palette: Vec<[u8; 4]>,
    pub bbox_min: [f32; 3],
    pub bbox_max: [f32; 3],
    pub max_radius: f32,
}

/// Loaded `SRF1` surfel cloud. Packed on disk as `48 + palette_len*4 + surfel_count*12` bytes.
#[derive(Clone, Debug)]
pub struct SrfFile {
    pub header: SrfHeader,
    pub surfels: Vec<Surfel>,
}

#[inline]
pub fn encode_oct(v: V) -> [i8; 2] {
    let len = v.length();
    if len <= 1e-8 {
        return [0, 0];
    }
    let u = v * (1. / len);
    let l1 = u.0.abs() + u.1.abs() + u.2.abs();
    let (mut ox, mut oy) = (u.0 / l1, u.1 / l1);
    if u.2 < 0. {
        let sx = if ox >= 0. { 1. } else { -1. };
        let sy = if oy >= 0. { 1. } else { -1. };
        let nx = (1. - oy.abs()) * sx;
        let ny = (1. - ox.abs()) * sy;
        ox = nx;
        oy = ny;
    }
    [
        (ox * 127.).round().clamp(-127., 127.) as i8,
        (oy * 127.).round().clamp(-127., 127.) as i8,
    ]
}

#[inline]
pub fn decode_oct(q: [i8; 2]) -> V {
    let ox = q[0] as f32 / 127.;
    let oy = q[1] as f32 / 127.;
    let oz = 1. - ox.abs() - oy.abs();
    let (x, y) = if oz < 0. {
        let sx = if ox >= 0. { 1. } else { -1. };
        let sy = if oy >= 0. { 1. } else { -1. };
        ((1. - oy.abs()) * sx, (1. - ox.abs()) * sy)
    } else {
        (ox, oy)
    };
    V(x, y, oz).unit()
}

impl SrfFile {
    pub fn from_surfels(surfels: Vec<Surfel>, palette: Vec<[u8; 4]>, baked_color: bool) -> Self {
        let mut bbox_min = [f32::INFINITY; 3];
        let mut bbox_max = [f32::NEG_INFINITY; 3];
        let mut max_radius = 0.0f32;
        for s in &surfels {
            let p = [s.pos.0, s.pos.1, s.pos.2];
            for k in 0..3 {
                bbox_min[k] = bbox_min[k].min(p[k]);
                bbox_max[k] = bbox_max[k].max(p[k]);
            }
            max_radius = max_radius.max(s.radius.max(0.));
        }
        if surfels.is_empty() {
            bbox_min = [0.; 3];
            bbox_max = [0.; 3];
        }
        if max_radius <= 0. {
            max_radius = 1.0;
        }
        let mut flags = 0u16;
        if baked_color {
            flags |= HEADER_FLAG_BAKED_COLOR;
        }
        if !palette.is_empty() {
            flags |= HEADER_FLAG_HAS_PALETTE;
        }
        Self {
            header: SrfHeader {
                version: SRF_VERSION,
                flags,
                surfel_count: surfels.len() as u32,
                palette,
                bbox_min,
                bbox_max,
                max_radius,
            },
            surfels,
        }
    }

    pub fn to_bytes(&self) -> Result<Vec<u8>, String> {
        let count = self.surfels.len();
        if count > u32::MAX as usize {
            return Err("srf: too many surfels".into());
        }
        let pal_len = self.header.palette.len();
        if pal_len > 256 {
            return Err("srf: palette exceeds 256 entries".into());
        }
        let mut buf = Vec::with_capacity(SRF_HEADER_BYTES + pal_len * 4 + count * SRF_SURFEL_BYTES);
        buf.extend_from_slice(SRF_MAGIC);
        buf.extend_from_slice(&self.header.version.to_le_bytes());
        buf.extend_from_slice(&self.header.flags.to_le_bytes());
        buf.extend_from_slice(&(count as u32).to_le_bytes());
        buf.extend_from_slice(&(pal_len as u32).to_le_bytes());
        for v in self.header.bbox_min {
            buf.extend_from_slice(&v.to_le_bytes());
        }
        for v in self.header.bbox_max {
            buf.extend_from_slice(&v.to_le_bytes());
        }
        let max_r = self.header.max_radius.max(1e-6);
        buf.extend_from_slice(&max_r.to_le_bytes());
        buf.extend_from_slice(&0u32.to_le_bytes());

        for rgba in &self.header.palette {
            buf.extend_from_slice(rgba);
        }

        let span = [
            (self.header.bbox_max[0] - self.header.bbox_min[0]).max(1e-6),
            (self.header.bbox_max[1] - self.header.bbox_min[1]).max(1e-6),
            (self.header.bbox_max[2] - self.header.bbox_min[2]).max(1e-6),
        ];
        let quant = |val: f32, lo: f32, sp: f32| -> u16 {
            (((val - lo) / sp).clamp(0., 1.) * 65535.).round() as u16
        };
        for s in &self.surfels {
            let qx = quant(s.pos.0, self.header.bbox_min[0], span[0]);
            let qy = quant(s.pos.1, self.header.bbox_min[1], span[1]);
            let qz = quant(s.pos.2, self.header.bbox_min[2], span[2]);
            let oct = encode_oct(s.normal);
            let rq = ((s.radius / max_r).clamp(0., 1.) * 255.).round() as u8;
            buf.extend_from_slice(&qx.to_le_bytes());
            buf.extend_from_slice(&qy.to_le_bytes());
            buf.extend_from_slice(&qz.to_le_bytes());
            buf.push(oct[0] as u8);
            buf.push(oct[1] as u8);
            buf.push(rq);
            buf.push(s.albedo_idx);
            buf.push(s.part_id);
            buf.push(s.flags);
        }
        Ok(buf)
    }

    pub fn from_bytes(data: &[u8]) -> Result<Self, String> {
        if data.len() < SRF_HEADER_BYTES {
            return Err("srf: truncated header".into());
        }
        if &data[0..4] != SRF_MAGIC {
            return Err("srf: invalid magic".into());
        }
        let u16_at = |i: usize| u16::from_le_bytes([data[i], data[i + 1]]);
        let u32_at = |i: usize| u32::from_le_bytes([data[i], data[i + 1], data[i + 2], data[i + 3]]);
        let f32_at = |i: usize| f32::from_le_bytes([data[i], data[i + 1], data[i + 2], data[i + 3]]);

        let version = u16_at(4);
        if version != SRF_VERSION {
            return Err(format!("srf: unsupported version {version}"));
        }
        let flags = u16_at(6);
        let count = u32_at(8) as usize;
        let pal_len = u32_at(12) as usize;
        if pal_len > 256 {
            return Err("srf: invalid palette length".into());
        }
        let bbox_min = [f32_at(16), f32_at(20), f32_at(24)];
        let bbox_max = [f32_at(28), f32_at(32), f32_at(36)];
        let max_radius = f32_at(40);
        if !max_radius.is_finite() || max_radius <= 0. {
            return Err("srf: invalid max_radius".into());
        }

        let pal_start = SRF_HEADER_BYTES;
        let surfel_start = pal_start
            .checked_add(pal_len * 4)
            .ok_or_else(|| "srf: size overflow".to_string())?;
        let expected = surfel_start
            .checked_add(count.checked_mul(SRF_SURFEL_BYTES).ok_or_else(|| "srf: count overflow".to_string())?)
            .ok_or_else(|| "srf: size overflow".to_string())?;
        if data.len() < expected {
            return Err(format!("srf: truncated payload ({} < {expected})", data.len()));
        }

        let mut palette = Vec::with_capacity(pal_len);
        for i in 0..pal_len {
            let o = pal_start + i * 4;
            palette.push([data[o], data[o + 1], data[o + 2], data[o + 3]]);
        }

        let span = [
            bbox_max[0] - bbox_min[0],
            bbox_max[1] - bbox_min[1],
            bbox_max[2] - bbox_min[2],
        ];
        let mut surfels = Vec::with_capacity(count);
        for i in 0..count {
            let o = surfel_start + i * SRF_SURFEL_BYTES;
            let qx = u16::from_le_bytes([data[o], data[o + 1]]) as f32 / 65535.;
            let qy = u16::from_le_bytes([data[o + 2], data[o + 3]]) as f32 / 65535.;
            let qz = u16::from_le_bytes([data[o + 4], data[o + 5]]) as f32 / 65535.;
            let pos = V(
                bbox_min[0] + qx * span[0],
                bbox_min[1] + qy * span[1],
                bbox_min[2] + qz * span[2],
            );
            let normal = decode_oct([data[o + 6] as i8, data[o + 7] as i8]);
            let radius = data[o + 8] as f32 / 255. * max_radius;
            surfels.push(Surfel {
                pos,
                normal,
                radius,
                albedo_idx: data[o + 9],
                part_id: data[o + 10],
                flags: data[o + 11],
            });
        }

        Ok(Self {
            header: SrfHeader {
                version,
                flags,
                surfel_count: count as u32,
                palette,
                bbox_min,
                bbox_max,
                max_radius,
            },
            surfels,
        })
    }

    pub fn save(&self, path: impl AsRef<Path>) -> Result<(), String> {
        let path = path.as_ref();
        if let Some(parent) = path.parent() {
            if !parent.as_os_str().is_empty() {
                fs::create_dir_all(parent).map_err(|e| format!("srf: create dir: {e}"))?;
            }
        }
        let bytes = self.to_bytes()?;
        fs::write(path, bytes).map_err(|e| format!("srf: write {}: {e}", path.display()))
    }

    pub fn load(path: impl AsRef<Path>) -> Result<Self, String> {
        let path = path.as_ref();
        let bytes = fs::read(path).map_err(|e| format!("srf: read {}: {e}", path.display()))?;
        Self::from_bytes(&bytes)
    }
}

fn default_scale() -> f32 {
    1.0
}
fn default_distance() -> f32 {
    240.0
}
fn default_radius_scale() -> f32 {
    1.0
}
fn default_min_screen_radius() -> f32 {
    0.52
}
fn default_true() -> bool {
    true
}
fn default_tag_offset() -> u16 {
    2000
}

#[derive(Debug, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Model {
    pub src: String,
    pub origin: [f32; 2],
    #[serde(default)]
    pub target: V,
    #[serde(default = "default_distance")]
    pub distance: f32,
    #[serde(default = "default_scale")]
    pub scale: f32,
    #[serde(default)]
    pub yaw: f32,
    #[serde(default)]
    pub osc_yaw: f32,
    #[serde(default)]
    pub pitch: f32,
    #[serde(default)]
    pub turns: f32,
    #[serde(default = "default_radius_scale")]
    pub radius_scale: f32,
    #[serde(default = "default_min_screen_radius")]
    pub min_screen_radius: f32,
    #[serde(default = "default_true")]
    pub backface_cull: bool,
    #[serde(default)]
    pub depth_bias: f32,
    #[serde(default)]
    pub color_offset: u8,
    #[serde(default)]
    pub part_joints: BTreeMap<u8, String>,
    #[serde(default)]
    joints: BTreeMap<String, Joint>,
    #[serde(default)]
    pub ramps: BTreeMap<u8, Vec<u8>>,
    pub light: Option<V>,
    #[serde(default)]
    pub fill: f32,
    #[serde(default)]
    pub rim: f32,
    #[serde(default)]
    pub dither: Option<OrderedMatrix>,
    pub outline: Option<Outline>,
    #[serde(default)]
    pub share_depth: bool,
    #[serde(default = "default_tag_offset")]
    pub tag_offset: u16,
    #[serde(skip)]
    cached: OnceLock<Arc<SrfFile>>,
}

impl Model {
    pub fn from_srf(
        srf: Arc<SrfFile>,
        origin: [f32; 2],
        distance: f32,
        scale: f32,
        yaw: f32,
        pitch: f32,
    ) -> Self {
        let cached = OnceLock::new();
        let _ = cached.set(srf);
        Self {
            src: String::new(),
            origin,
            target: V::default(),
            distance,
            scale,
            yaw,
            osc_yaw: 0.,
            pitch,
            turns: 0.,
            radius_scale: 1.,
            min_screen_radius: default_min_screen_radius(),
            backface_cull: true,
            depth_bias: 0.,
            color_offset: 0,
            part_joints: BTreeMap::new(),
            joints: BTreeMap::new(),
            ramps: BTreeMap::new(),
            light: None,
            fill: 0.,
            rim: 0.,
            dither: None,
            outline: None,
            share_depth: false,
            tag_offset: default_tag_offset(),
            cached,
        }
    }

    pub fn animated(&self) -> bool {
        self.turns != 0. || self.osc_yaw != 0. || self.joints.values().any(|j| !j.keys.is_empty())
    }

    /// Returns `(right, up, camera)` unit vectors matching `voxel3d` / Godot 4 camera convention.
    pub fn camera_basis(&self, phase: f32) -> (V, V, V) {
        let (s, k) =
            (self.yaw + self.turns * TAU * phase + self.osc_yaw * (phase * TAU).sin()).sin_cos();
        let (a, b) = self.pitch.sin_cos();
        let right = V(k, 0., -s);
        let up = V(-s * a, b, -k * a);
        let camera = V(s * b, a, k * b);
        (right, up, camera)
    }

    fn load_srf(&self) -> Result<&Arc<SrfFile>, String> {
        if let Some(srf) = self.cached.get() {
            return Ok(srf);
        }
        let loaded = Arc::new(SrfFile::load(&self.src)?);
        let _ = self.cached.set(loaded);
        Ok(self.cached.get().expect("cached srf initialized"))
    }

    pub fn render(&self, c: &mut IndexedCanvas, phase: f32) -> Result<(), String> {
        self.render_with_gbuffer(c, phase, None)
    }

    pub fn render_with_gbuffer(
        &self,
        c: &mut IndexedCanvas,
        phase: f32,
        mut gbuffer: Option<&mut GBuffer>,
    ) -> Result<(), String> {
        let len = c.palette().len();
        if self.scale <= 0. || self.distance <= 0. || self.radius_scale <= 0. {
            return Err("splat3d: scale, distance, and radius_scale must be positive".into());
        }
        if self
            .ramps
            .values()
            .any(|r| r.is_empty() || r.iter().any(|&i| i as usize >= len))
        {
            return Err("splat3d: invalid ramp".into());
        }
        if let Some(o) = &self.outline {
            o.validate(len)?;
        }
        let srf = self.load_srf()?;
        let light = self.light.filter(|v| v.length() > 0.).map(V::unit);
        let poses = pose::resolve(&self.joints, phase)?;
        let (right, up, camera) = self.camera_basis(phase);
        let (w, h) = (c.width() as usize, c.height() as usize);
        let mut local_gb = GBuffer::new(w, h);

        for s in &srf.surfels {
            let pose = match self.part_joints.get(&s.part_id) {
                Some(id) => *poses
                    .get(id)
                    .ok_or_else(|| format!("splat3d: unknown joint {id}"))?,
                None => Pose::identity(),
            };
            let world_n = pose.vector(s.normal).unit();
            let nv = world_n.dot(camera);
            let two_sided = (s.flags & SURFEL_TWO_SIDED) != 0;
            if self.backface_cull && !two_sided && nv <= 0. {
                continue;
            }
            let effective_n = if two_sided && nv < 0. {
                world_n * -1.
            } else {
                world_n
            };
            let abs_nv = nv.abs();
            // Clamp grazing denominator so tilted tangent planes never explode in depth.
            let nv_clamped = abs_nv.max(0.35);

            let world_p = pose.origin + pose.vector(s.pos * self.scale);
            let rel = world_p - self.target;
            let cx = self.origin[0] + rel.dot(right);
            let cy = self.origin[1] - rel.dot(up);
            let base_dist = rel.dot(camera);

            let r_world = (s.radius * self.radius_scale * self.scale).max(self.min_screen_radius);
            let r2 = r_world * r_world;
            if cx + r_world < 0. || cx - r_world >= w as f32 || cy + r_world < 0. || cy - r_world >= h as f32 {
                continue;
            }

            let base_idx = s.albedo_idx.saturating_add(self.color_offset);
            if (base_idx as usize) >= len {
                return Err(format!("splat3d: color index {base_idx} outside palette ({len})"));
            }
            let tag = self.tag_offset.saturating_add(s.part_id as u16 + 1);
            let emissive = (s.flags & SURFEL_EMISSIVE) != 0;

            let shade_color = |x: usize, y: usize| -> u8 {
                if emissive {
                    return base_idx;
                }
                if let Some(r) = self.ramps.get(&s.albedo_idx) {
                    let ndl = light.map_or(effective_n.1 * 0.5 + 0.35, |lv| effective_n.dot(lv));
                    let facing = abs_nv.clamp(0., 1.);
                    let intensity = ndl + self.fill * facing + self.rim * (1. - facing).powi(3);
                    let norm_t = ((intensity * 2.8 + 2.65) / 5.).clamp(0., 1.);
                    match self.dither {
                        None | Some(OrderedMatrix::None) => {
                            let last = r.len() - 1;
                            r[(norm_t * last as f32).floor().clamp(0., last as f32) as usize]
                        }
                        Some(m) => dither_ramp_pixel(x as u32, y as u32, norm_t, r, m),
                    }
                } else {
                    base_idx
                }
            };

            let r_n = right.dot(effective_n);
            let u_n = up.dot(effective_n);
            let x_start = (cx - r_world).ceil().max(0.) as usize;
            let x_end = ((cx + r_world).floor().max(0.) as usize).min(w - 1);
            let y_start = (cy - r_world).ceil().max(0.) as usize;
            let y_end = ((cy + r_world).floor().max(0.) as usize).min(h - 1);

            let mut hit_any = false;
            for y in y_start..=y_end {
                let oy = cy - y as f32;
                let oy_n = oy * u_n;
                for x in x_start..=x_end {
                    let ox = x as f32 - cx;
                    let screen_d2 = ox * ox + oy * oy;
                    if screen_d2 > r2 {
                        continue;
                    }
                    // Tangent-plane ray hit: t = -(d_plane . n) / (camera . n).
                    // Because d_plane is orthogonal to camera, ||d_plane + t*camera||^2 = screen_d2 + t^2.
                    let t = -(ox * r_n + oy_n) / nv_clamped;
                    let min_px_hit = screen_d2 <= self.min_screen_radius * self.min_screen_radius;
                    if !min_px_hit && screen_d2 + t * t > r2 {
                        continue;
                    }
                    hit_any = true;
                    let sdf_depth = self.distance - (base_dist + t) + self.depth_bias;
                    if sdf_depth > local_gb.sample_depth(x as i32, y as i32) {
                        continue;
                    }
                    if self.share_depth {
                        if let Some(gb) = gbuffer.as_deref() {
                            if sdf_depth > gb.sample_depth(x as i32, y as i32) {
                                continue;
                            }
                        }
                    }
                    local_gb.write(x, y, sdf_depth, effective_n, tag, KIND_SPLAT);
                    if let Some(gb) = gbuffer.as_deref_mut() {
                        gb.write(x, y, sdf_depth, effective_n, tag, KIND_SPLAT);
                    }
                    let color = shade_color(x, y);
                    c.set_pixel(x as i32, y as i32, color);
                }
            }

            // Guarantee razor-sharp 1px survival for sub-pixel tips (e.g. sword point at downscale).
            if !hit_any && r_world < 0.72 {
                let xi = cx.round() as i32;
                let yi = cy.round() as i32;
                if xi >= 0 && yi >= 0 && (xi as usize) < w && (yi as usize) < h {
                    let (x, y) = (xi as usize, yi as usize);
                    let sdf_depth = self.distance - base_dist + self.depth_bias;
                    if sdf_depth <= local_gb.sample_depth(xi, yi) {
                        let occluded = self.share_depth
                            && gbuffer
                                .as_deref()
                                .is_some_and(|gb| sdf_depth > gb.sample_depth(xi, yi));
                        if !occluded {
                            local_gb.write(x, y, sdf_depth, effective_n, tag, KIND_SPLAT);
                            if let Some(gb) = gbuffer.as_deref_mut() {
                                gb.write(x, y, sdf_depth, effective_n, tag, KIND_SPLAT);
                            }
                            let color = shade_color(x, y);
                            c.set_pixel(xi, yi, color);
                        }
                    }
                }
            }
        }

        if let Some(o) = &self.outline {
            o.apply_region(c, &local_gb, 0, 0, w, h, light);
        }
        Ok(())
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::Palette;

    #[test]
    fn oct_normal_roundtrip() {
        for z in [-1.0f32, -0.6, -0.1, 0.0, 0.25, 0.7, 1.0] {
            for y in [-1.0f32, -0.5, 0.0, 0.5, 1.0] {
                for x in [-1.0f32, -0.5, 0.0, 0.5, 1.0] {
                    let v = V(x, y, z);
                    if v.length() < 0.1 {
                        continue;
                    }
                    let u = v.unit();
                    let dec = decode_oct(encode_oct(u));
                    assert!(u.dot(dec) > 0.998, "u={u:?} dec={dec:?}");
                }
            }
        }
    }

    #[test]
    fn srf_binary_roundtrip() {
        let surfels = vec![
            Surfel {
                pos: V(-1.5, 2.0, 0.5),
                normal: V(0.0, 0.6, 0.8),
                radius: 0.85,
                albedo_idx: 3,
                part_id: 1,
                flags: SURFEL_TWO_SIDED,
            },
            Surfel {
                pos: V(1.5, -2.0, -0.5),
                normal: V(-0.707, 0.0, -0.707),
                radius: 1.25,
                albedo_idx: 12,
                part_id: 2,
                flags: 0,
            },
        ];
        let pal = vec![[23, 29, 38, 255], [255, 0, 0, 255]];
        let srf = SrfFile::from_surfels(surfels, pal, true);
        let bytes = srf.to_bytes().unwrap();
        assert_eq!(bytes.len(), SRF_HEADER_BYTES + 2 * 4 + 2 * SRF_SURFEL_BYTES);
        let loaded = SrfFile::from_bytes(&bytes).unwrap();
        assert_eq!(loaded.surfels.len(), 2);
        assert_eq!(loaded.header.palette.len(), 2);
        assert_eq!(loaded.surfels[0].albedo_idx, 3);
        assert_eq!(loaded.surfels[0].part_id, 1);
        assert_eq!(loaded.surfels[0].flags, SURFEL_TWO_SIDED);
        assert!((loaded.surfels[0].pos - V(-1.5, 2.0, 0.5)).length() < 1e-3);
        assert!((loaded.surfels[1].radius - 1.25).abs() < 0.01);
        assert!(loaded.surfels[0].normal.dot(V(0.0, 0.6, 0.8)) > 0.998);
    }

    #[test]
    fn splat_occlusion_and_outline() {
        let surfels = vec![
            Surfel {
                pos: V(0., 0., 2.),
                normal: V(0., 0., 1.),
                radius: 1.5,
                albedo_idx: 8,
                part_id: 1,
                flags: 0,
            },
            Surfel {
                pos: V(0., 0., 0.),
                normal: V(0., 0., 1.),
                radius: 2.0,
                albedo_idx: 5,
                part_id: 2,
                flags: 0,
            },
        ];
        let srf = Arc::new(SrfFile::from_surfels(surfels, vec![], true));
        let mut model = Model::from_srf(srf, [3., 3.], 20., 1., 0., 0.);
        model.outline = Some(serde_json::from_str(r#"{"color":1,"threshold":4}"#).unwrap());
        let mut c = IndexedCanvas::new(7, 7, Palette::pico8_16(), 0).unwrap();
        let mut gb = GBuffer::new(7, 7);
        model.render_with_gbuffer(&mut c, 0., Some(&mut gb)).unwrap();
        assert_eq!(c.get_pixel(3, 3), Some(8)); // closer surfel wins
        assert_eq!(gb.kind[3 * 7 + 3], KIND_SPLAT);
        assert_eq!(gb.sample_normal(3, 3).2.round(), 1.0);
        // Bottom/side outer edge gets outline color 1.
        assert_eq!(c.get_pixel(3, 5), Some(1));
    }

    #[test]
    fn shared_depth_with_sdf_convention() {
        let srf = Arc::new(SrfFile::from_surfels(
            vec![Surfel {
                pos: V(0., 0., 2.),
                normal: V(0., 0., 1.),
                radius: 0.9,
                albedo_idx: 2,
                part_id: 1,
                flags: 0,
            }],
            vec![],
            true,
        ));
        let mut m = Model::from_srf(srf, [2., 2.], 20., 1., 0., 0.);
        m.share_depth = true;
        let mut c = IndexedCanvas::new(5, 5, Palette::pico8_16(), 0).unwrap();
        let mut gb = GBuffer::new(5, 5);
        gb.write(2, 2, 16.0, V(0., 0., 1.), 1, 1); // closer SDF wins
        m.render_with_gbuffer(&mut c, 0., Some(&mut gb)).unwrap();
        assert_eq!(c.get_pixel(2, 2), Some(0));

        let mut gb2 = GBuffer::new(5, 5);
        gb2.write(2, 2, 20.0, V(0., 0., 1.), 1, 1); // farther SDF loses
        m.render_with_gbuffer(&mut c, 0., Some(&mut gb2)).unwrap();
        assert_eq!(c.get_pixel(2, 2), Some(2));
    }
}
