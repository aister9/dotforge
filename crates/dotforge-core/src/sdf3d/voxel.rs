//! Hand-indexed voxel slices. Orthographic cube rasterization with optional shared G-buffer,
//! directional ramp shading, neighbor ambient occlusion, and selective outlining.
use super::{
    gbuffer::{GBuffer, Outline, KIND_VOXEL},
    pose::{self, Joint, Pose},
    V,
};
use crate::dither::{dither_ramp_pixel, OrderedMatrix};
use crate::IndexedCanvas;
use serde::Deserialize;
use std::{
    collections::{BTreeMap, BTreeSet},
    f32::consts::TAU,
};

fn default_scale() -> f32 {
    1.0
}
fn default_distance() -> f32 {
    240.0
}
fn default_tag_offset() -> u16 {
    1000
}

#[derive(Debug, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Model {
    origin: [f32; 2],
    #[serde(default)]
    target: V,
    #[serde(default = "default_distance")]
    distance: f32,
    #[serde(default = "default_scale")]
    scale: f32,
    #[serde(default)]
    yaw: f32,
    #[serde(default)]
    osc_yaw: f32,
    #[serde(default)]
    pitch: f32,
    #[serde(default)]
    turns: f32,
    #[serde(default)]
    joints: BTreeMap<String, Joint>,
    // Side, front and top palette indices for each flat-painted symbol.
    #[serde(default)]
    colors: BTreeMap<char, [u8; 3]>,
    // Optional lit ramps (dark -> bright) shaded by world normal + light + AO.
    #[serde(default)]
    ramps: BTreeMap<char, Vec<u8>>,
    light: Option<V>,
    #[serde(default)]
    fill: f32,
    #[serde(default)]
    rim: f32,
    #[serde(default)]
    ao: f32,
    #[serde(default)]
    dither: Option<OrderedMatrix>,
    outline: Option<Outline>,
    #[serde(default)]
    share_depth: bool,
    #[serde(default = "default_tag_offset")]
    tag_offset: u16,
    slices: Vec<Slice>,
}

#[derive(Debug, Deserialize)]
#[serde(deny_unknown_fields)]
struct Slice {
    parent: Option<String>,
    origin: V,
    depth: Option<u16>,
    tag: Option<u16>,
    rows: Vec<String>,
}

// Intersect a view line with three pairs of cube faces in joint space.
// Returns (exit_t, legacy_face_index, outward_local_normal).
fn cube(p: V, d: V) -> Option<(f32, usize, V)> {
    let (mut enter, mut exit, mut face, mut normal) =
        (f32::NEG_INFINITY, f32::INFINITY, 0, V(0., 1., 0.));
    for (x, v, f, axis) in [
        (p.0, d.0, 0, V(1., 0., 0.)),
        (p.1, d.1, if d.1 > 0. { 2 } else { 0 }, V(0., 1., 0.)),
        (p.2, d.2, 1, V(0., 0., 1.)),
    ] {
        if v.abs() < 1e-6 {
            if x.abs() > 0.50001 {
                return None;
            }
            continue;
        }
        let a = (-0.50001 - x) / v;
        let b = (0.50001 - x) / v;
        enter = enter.max(a.min(b));
        let far = a.max(b);
        if far < exit {
            exit = far;
            face = f;
            normal = axis * (if v > 0. { 1. } else { -1. });
        }
        if enter > exit {
            return None;
        }
    }
    Some((exit, face, normal))
}

fn voxel_ao(occupied: &BTreeSet<(i32, i32, i32)>, (vx, vy, vz): (i32, i32, i32), n: V) -> f32 {
    let (nx, ny, nz) = (n.0.round() as i32, n.1.round() as i32, n.2.round() as i32);
    let (t1, t2) = if nx != 0 {
        ((0, 1, 0), (0, 0, 1))
    } else if ny != 0 {
        ((1, 0, 0), (0, 0, 1))
    } else {
        ((1, 0, 0), (0, 1, 0))
    };
    let mut hits = 0.0f32;
    for s1 in [-1, 0, 1] {
        for s2 in [-1, 0, 1] {
            if s1 == 0 && s2 == 0 {
                continue;
            }
            let q = (
                vx + nx + t1.0 * s1 + t2.0 * s2,
                vy + ny + t1.1 * s1 + t2.1 * s2,
                vz + nz + t1.2 * s1 + t2.2 * s2,
            );
            if occupied.contains(&q) {
                hits += if s1 == 0 || s2 == 0 { 1.0 } else { 0.5 };
            }
        }
    }
    (hits / 4.0).min(1.0)
}

impl Model {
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
        if self.scale <= 0. || self.distance <= 0. {
            return Err("voxel3d: scale and distance must be positive".into());
        }
        if self.colors.values().flatten().any(|&i| i as usize >= len) {
            return Err("voxel3d: color outside palette".into());
        }
        if self
            .ramps
            .values()
            .any(|r| r.is_empty() || r.iter().any(|&i| i as usize >= len))
        {
            return Err("voxel3d: invalid ramp".into());
        }
        if let Some(o) = &self.outline {
            o.validate(len)?;
        }
        let light = self.light.filter(|v| v.length() > 0.).map(V::unit);
        let poses = pose::resolve(&self.joints, phase)?;
        let (s, k) = (self.yaw + self.turns * TAU * phase + self.osc_yaw * (phase * TAU).sin()).sin_cos();
        let (a, b) = self.pitch.sin_cos();
        let right = V(k, 0., -s);
        let up = V(-s * a, b, -k * a);
        let camera = V(s * b, a, k * b);
        let (w, h) = (c.width() as usize, c.height() as usize);
        let mut local_gb = GBuffer::new(w, h);
        let r_bound = 0.87 * self.scale;

        // Precompute occupied grid cells per parent joint for fast corner ambient occlusion.
        let mut occ_by_parent: BTreeMap<Option<String>, BTreeSet<(i32, i32, i32)>> = BTreeMap::new();
        if self.ao > 0. {
            for slice in &self.slices {
                let count = slice.depth.unwrap_or(1);
                let set = occ_by_parent.entry(slice.parent.clone()).or_default();
                let (ox, oy, oz) = (
                    slice.origin.0.round() as i32,
                    slice.origin.1.round() as i32,
                    slice.origin.2.round() as i32,
                );
                for (row, line) in slice.rows.iter().enumerate() {
                    for (col, ch) in line.chars().enumerate() {
                        if ch == '.' || ch == ' ' {
                            continue;
                        }
                        for z in 0..count {
                            set.insert((ox + col as i32, oy - row as i32, oz + z as i32));
                        }
                    }
                }
            }
        }

        for (si, slice) in self.slices.iter().enumerate() {
            let pose = match &slice.parent {
                Some(id) => *poses
                    .get(id)
                    .ok_or_else(|| format!("voxel3d: unknown joint {id}"))?,
                None => Pose::identity(),
            };
            let inv = |v| pose.local(pose.origin + v);
            let (dx, dy, dir) = (inv(right), inv(up), inv(camera));
            let count = slice.depth.unwrap_or(1);
            if count == 0 {
                return Err("voxel3d: zero slice depth".into());
            }
            let tag = slice.tag.unwrap_or(self.tag_offset.saturating_add(si as u16 + 1));
            let occ = occ_by_parent.get(&slice.parent);
            let (ox, oy, oz) = (
                slice.origin.0.round() as i32,
                slice.origin.1.round() as i32,
                slice.origin.2.round() as i32,
            );
            for (row, line) in slice.rows.iter().enumerate() {
                for (col, ch) in line.chars().enumerate() {
                    if ch == '.' || ch == ' ' {
                        continue;
                    }
                    let ramp = self.ramps.get(&ch);
                    let paint = self.colors.get(&ch);
                    if ramp.is_none() && paint.is_none() {
                        return Err(format!("voxel3d: unpainted symbol {ch}"));
                    }
                    for z in 0..count {
                        let p = pose.origin
                            + pose.vector(
                                (slice.origin + V(col as f32, -(row as f32), z as f32))
                                    * self.scale,
                            );
                        let rel = p - self.target;
                        let cx = self.origin[0] + rel.dot(right);
                        let cy = self.origin[1] - rel.dot(up);
                        let base_dist = rel.dot(camera);
                        let y_start = (cy - r_bound).ceil().max(0.) as usize;
                        let y_end = ((cy + r_bound).max(0.) as usize).min(h - 1);
                        let x_start = (cx - r_bound).ceil().max(0.) as usize;
                        let x_end = ((cx + r_bound).max(0.) as usize).min(w - 1);
                        let cell = (ox + col as i32, oy - row as i32, oz + z as i32);
                        for y in y_start..=y_end {
                            for x in x_start..=x_end {
                                let q = (dx * (x as f32 - cx) + dy * (cy - y as f32))
                                    * (1. / self.scale);
                                if let Some((t, face, local_n)) = cube(q, dir) {
                                    let sdf_depth = self.distance - (base_dist + t * self.scale);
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
                                    let world_n = pose.vector(local_n).unit();
                                    local_gb.write(x, y, sdf_depth, world_n, tag, KIND_VOXEL);
                                    if let Some(gb) = gbuffer.as_deref_mut() {
                                        gb.write(x, y, sdf_depth, world_n, tag, KIND_VOXEL);
                                    }
                                    let color = if let Some(r) = ramp {
                                        let ndl = light.map_or(world_n.1 * 0.5 + 0.35, |lv| {
                                            world_n.dot(lv)
                                        });
                                        let facing = camera.dot(world_n).clamp(0., 1.);
                                        let ao_term = match occ {
                                            Some(set) if self.ao > 0. => {
                                                self.ao * voxel_ao(set, cell, local_n)
                                            }
                                            _ => 0.,
                                        };
                                        let intensity = ndl + self.fill * facing
                                            + self.rim * (1. - facing).powi(3)
                                            - ao_term;
                                        let norm_t = ((intensity * 2.8 + 2.65) / 5.).clamp(0., 1.);
                                        match self.dither {
                                            None | Some(OrderedMatrix::None) => {
                                                let last = r.len() - 1;
                                                r[(norm_t * last as f32)
                                                    .floor()
                                                    .clamp(0., last as f32)
                                                    as usize]
                                            }
                                            Some(m) => {
                                                dither_ramp_pixel(x as u32, y as u32, norm_t, r, m)
                                            }
                                        }
                                    } else {
                                        paint.unwrap()[face]
                                    };
                                    c.set_pixel(x as i32, y as i32, color);
                                }
                            }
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
    #[test]
    fn paint_and_occlusion() {
        let m: Model = serde_json::from_str(r#"{"origin":[2,2],"colors":{"g":[1,2,3],"h":[4,5,6]},"slices":[{"origin":[0,0,1],"rows":["g."]},{"origin":[0,0,0],"rows":["hh"]}]}"#).unwrap();
        let mut c = IndexedCanvas::new(5, 5, crate::Palette::pico8_16(), 0).unwrap();
        m.render(&mut c, 0.).unwrap();
        assert_eq!(c.get_pixel(2, 2), Some(2));
        assert_eq!(c.get_pixel(3, 2), Some(5));
        assert_eq!(c.get_pixel(2, 1), Some(0));
    }

    #[test]
    fn shared_depth_with_sdf_convention() {
        let m: Model = serde_json::from_str(
            r#"{"origin":[2,2],"distance":20,"share_depth":true,"colors":{"g":[1,2,3]},"slices":[{"origin":[0,0,2],"rows":["g"]}]}"#,
        )
        .unwrap();
        let mut c = IndexedCanvas::new(5, 5, crate::Palette::pico8_16(), 0).unwrap();
        let mut gb = GBuffer::new(5, 5);
        // Simulate closer SDF at z=4 (depth = 20 - 4 = 16) vs voxel at z=2 (depth ≈ 17.5).
        gb.write(2, 2, 16.0, V(0., 0., 1.), 1, 1);
        m.render_with_gbuffer(&mut c, 0., Some(&mut gb)).unwrap();
        assert_eq!(c.get_pixel(2, 2), Some(0));
        // Now simulate farther SDF at z=0 (depth = 20). Voxel wins!
        let mut gb2 = GBuffer::new(5, 5);
        gb2.write(2, 2, 20.0, V(0., 0., 1.), 1, 1);
        m.render_with_gbuffer(&mut c, 0., Some(&mut gb2)).unwrap();
        assert_eq!(c.get_pixel(2, 2), Some(2));
    }
}
