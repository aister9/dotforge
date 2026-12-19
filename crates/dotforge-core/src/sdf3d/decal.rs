//! Hand-authored indexed 2D pixel textures and face-aligned decals mapped onto 3D SDF surfaces.
use super::V;
use serde::Deserialize;
use std::collections::BTreeMap;
use std::f32::consts::{PI, TAU};

#[derive(Debug, Clone, Copy, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Projection {
    PlanarXy,
    PlanarXz,
    PlanarZy,
    Cylindrical,
    Triplanar,
}

fn default_scale() -> [f32; 2] {
    [1.0, 1.0]
}
fn default_min_dot() -> f32 {
    0.25
}

#[derive(Debug, Clone, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct PixelPatch {
    pub projection: Projection,
    #[serde(default)]
    pub origin: V,
    #[serde(default = "default_scale")]
    pub scale: [f32; 2],
    #[serde(default)]
    pub wrap: bool,
    pub facing: Option<V>,
    #[serde(default = "default_min_dot")]
    pub min_dot: f32,
    #[serde(default)]
    pub flip_x: bool,
    #[serde(default)]
    pub flip_y: bool,
    #[serde(default)]
    pub colors: BTreeMap<char, u8>,
    #[serde(default)]
    pub ramps: BTreeMap<char, Vec<u8>>,
    pub rows: Vec<String>,
}

#[derive(Clone, Copy)]
pub enum PixelSample<'a> {
    Color(u8),
    Ramp(&'a [u8]),
}

#[derive(Clone)]
enum Cell {
    Skip,
    Color(u8),
    Ramp(usize),
}

/// Flattened, validated representation for O(1) per-pixel lookup during raymarching.
pub struct CompiledPatch {
    projection: Projection,
    origin: V,
    scale: [f32; 2],
    wrap: bool,
    facing: Option<V>,
    min_dot: f32,
    flip_x: bool,
    flip_y: bool,
    width: usize,
    height: usize,
    cells: Vec<Cell>,
    ramps: Vec<Vec<u8>>,
}

impl PixelPatch {
    pub fn compile(&self, palette_len: usize) -> Result<CompiledPatch, String> {
        if self.scale[0] <= 0. || self.scale[1] <= 0. {
            return Err("sdf3d: pixel_map scale must be positive".into());
        }
        if self.rows.is_empty() {
            return Err("sdf3d: pixel_map rows cannot be empty".into());
        }
        if self.facing.is_some_and(|v| v.length() == 0.) {
            return Err("sdf3d: pixel_map facing vector cannot be zero".into());
        }
        for (&ch, &idx) in &self.colors {
            if idx as usize >= palette_len {
                return Err(format!("sdf3d: pixel_map color '{ch}' index {idx} outside palette"));
            }
        }
        let mut ramps = Vec::new();
        let mut ramp_ids = BTreeMap::new();
        for (&ch, r) in &self.ramps {
            if r.is_empty() || r.iter().any(|&i| i as usize >= palette_len) {
                return Err(format!("sdf3d: pixel_map ramp '{ch}' invalid"));
            }
            if self.colors.contains_key(&ch) {
                return Err(format!("sdf3d: pixel_map symbol '{ch}' defined in both colors and ramps"));
            }
            ramp_ids.insert(ch, ramps.len());
            ramps.push(r.clone());
        }
        let height = self.rows.len();
        let width = self.rows.iter().map(|r| r.chars().count()).max().unwrap_or(0);
        if width == 0 {
            return Err("sdf3d: pixel_map rows are empty strings".into());
        }
        let mut cells = Vec::with_capacity(width * height);
        for row in &self.rows {
            let mut count = 0usize;
            for ch in row.chars() {
                count += 1;
                if ch == '.' || ch == ' ' {
                    cells.push(Cell::Skip);
                } else if let Some(&c) = self.colors.get(&ch) {
                    cells.push(Cell::Color(c));
                } else if let Some(&id) = ramp_ids.get(&ch) {
                    cells.push(Cell::Ramp(id));
                } else {
                    return Err(format!("sdf3d: pixel_map unpainted symbol '{ch}'"));
                }
            }
            while count < width {
                cells.push(Cell::Skip);
                count += 1;
            }
        }
        Ok(CompiledPatch {
            projection: self.projection,
            origin: self.origin,
            scale: self.scale,
            wrap: self.wrap,
            facing: self.facing.map(V::unit),
            min_dot: self.min_dot,
            flip_x: self.flip_x,
            flip_y: self.flip_y,
            width,
            height,
            cells,
            ramps,
        })
    }
}

impl CompiledPatch {
    pub fn sample(&self, p: V, n: V) -> Option<PixelSample<'_>> {
        if let Some(f) = self.facing {
            if n.dot(f) < self.min_dot {
                return None;
            }
        }
        let (mut u, mut v) = match self.projection {
            Projection::PlanarXy => (
                (p.0 - self.origin.0) / self.scale[0],
                (self.origin.1 - p.1) / self.scale[1],
            ),
            Projection::PlanarXz => (
                (p.0 - self.origin.0) / self.scale[0],
                (p.2 - self.origin.2) / self.scale[1],
            ),
            Projection::PlanarZy => (
                (p.2 - self.origin.2) / self.scale[0],
                (self.origin.1 - p.1) / self.scale[1],
            ),
            Projection::Cylindrical => {
                let da = (p.0.atan2(p.2) - self.origin.0.to_radians() + PI).rem_euclid(TAU) - PI;
                let arc = if self.origin.2 > 0. {
                    da * self.origin.2
                } else {
                    da.to_degrees()
                };
                (arc / self.scale[0], (self.origin.1 - p.1) / self.scale[1])
            }
            Projection::Triplanar => {
                let ax = n.0.abs();
                let ay = n.1.abs();
                let az = n.2.abs();
                if ay >= ax && ay >= az {
                    (
                        (p.0 - self.origin.0) / self.scale[0],
                        (p.2 - self.origin.2) / self.scale[1],
                    )
                } else if ax >= az {
                    (
                        (p.2 - self.origin.2) / self.scale[0],
                        (self.origin.1 - p.1) / self.scale[1],
                    )
                } else {
                    (
                        (p.0 - self.origin.0) / self.scale[0],
                        (self.origin.1 - p.1) / self.scale[1],
                    )
                }
            }
        };
        if self.flip_x {
            u = -u;
        }
        if self.flip_y {
            v = -v;
        }
        let (ix, iy) = if self.wrap {
            (
                (u.floor() as i32).rem_euclid(self.width as i32) as usize,
                (v.floor() as i32).rem_euclid(self.height as i32) as usize,
            )
        } else {
            let x = (u + self.width as f32 * 0.5).floor() as i32;
            let y = (v + self.height as f32 * 0.5).floor() as i32;
            if x < 0 || y < 0 || x as usize >= self.width || y as usize >= self.height {
                return None;
            }
            (x as usize, y as usize)
        };
        match self.cells[iy * self.width + ix] {
            Cell::Skip => None,
            Cell::Color(c) => Some(PixelSample::Color(c)),
            Cell::Ramp(id) => Some(PixelSample::Ramp(&self.ramps[id])),
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn planar_decal_respects_facing_and_bounds() {
        let patch: PixelPatch = serde_json::from_str(
            r#"{"projection":"planar_xy","origin":[0,5,0],"facing":[0,0,1],"min_dot":0.3,"colors":{"w":7},"rows":["ww","w."]}"#,
        )
        .unwrap();
        let c = patch.compile(16).unwrap();
        assert!(matches!(c.sample(V(-0.5, 5.5, 0.), V(0., 0., 1.)), Some(PixelSample::Color(7))));
        assert!(c.sample(V(0.5, 4.5, 0.), V(0., 0., 1.)).is_none());
        assert!(c.sample(V(-0.5, 5.5, 0.), V(0., 0., -1.)).is_none());
        assert!(c.sample(V(5.0, 5.5, 0.), V(0., 0., 1.)).is_none());
    }

    #[test]
    fn cylindrical_and_wrapped_triplanar() {
        let patch: PixelPatch = serde_json::from_str(
            r#"{"projection":"cylindrical","origin":[0,10,10],"colors":{"r":5},"rows":["r"]}"#,
        )
        .unwrap();
        let c = patch.compile(16).unwrap();
        assert!(matches!(c.sample(V(0., 10., 10.), V(0., 0., 1.)), Some(PixelSample::Color(5))));
        assert!(c.sample(V(10., 10., 0.), V(1., 0., 0.)).is_none());

        let tile: PixelPatch = serde_json::from_str(
            r#"{"projection":"triplanar","wrap":true,"ramps":{"b":[1,2]},"rows":["b."]}"#,
        )
        .unwrap();
        let t = tile.compile(16).unwrap();
        assert!(matches!(t.sample(V(2.1, 0., 0.), V(0., 0., 1.)), Some(PixelSample::Ramp(&[1, 2]))));
        assert!(t.sample(V(3.1, 0., 0.), V(0., 0., 1.)).is_none());
    }
}
