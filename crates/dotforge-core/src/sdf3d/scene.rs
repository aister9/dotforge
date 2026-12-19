//! A palette-indexed, orthographic SDF draw operation.
use super::decal::{CompiledPatch, PixelPatch, PixelSample};
use super::gbuffer::{GBuffer, Outline, KIND_SDF};
use super::*;
use crate::dither::{dither_ramp_pixel, OrderedMatrix};
use crate::IndexedCanvas;
use serde::Deserialize;
use std::{collections::BTreeMap, f32::consts::TAU};

fn default_shadow_dist() -> f32 {
    120.
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn boolean_fields_and_smoothing() {
        for (shape, inside) in [
            ("union", true),
            ("intersection", false),
            ("difference", true),
            ("smooth_union", true),
        ] {
            let mut value = serde_json::json!({"shape":shape,"a":{"shape":"sphere","radius":3},
                "b":{"shape":"translate","offset":[2,0,0],"sdf":{"shape":"sphere","radius":2}}});
            if shape == "smooth_union" {
                value["k"] = serde_json::json!(1);
            }
            let sdf: Shape = serde_json::from_value(value).unwrap();
            assert!(sdf.valid());
            assert_eq!(sdf.distance(V(-1., 0., 0.)) < 0., inside);
            assert_eq!(sdf.distance(V(2., 0., 0.)) < 0., shape != "difference");
            if shape == "smooth_union" {
                assert!(sdf.distance(V(1.5, 0., 0.)) < -1.5);
            }
        }
    }
    #[test]
    fn distant_ellipsoid_is_not_a_surface() {
        let sdf = Shape::Ellipsoid {
            radii: V(0.5, 4., 6.),
        };
        assert!(sdf.distance(V(2e18, 0., 0.)) > 1e18);
    }
}

#[derive(Debug, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct PointLight3d {
    pub position: V,
    pub radius: f32,
    pub strength: f32,
    pub warm_ramp: Option<Vec<u8>>,
    #[serde(default = "default_warm_threshold")]
    pub warm_threshold: f32,
}

fn default_warm_threshold() -> f32 {
    0.22
}

#[derive(Debug, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Scene {
    pub camera: Camera,
    light: V,
    #[serde(default)]
    fill: f32,
    #[serde(default)]
    rim: f32,
    #[serde(default)]
    point_lights: Vec<PointLight3d>,
    #[serde(default)]
    cast_shadow: f32,
    #[serde(default = "default_shadow_dist")]
    shadow_dist: f32,
    #[serde(default)]
    dither: Option<OrderedMatrix>,
    #[serde(default)]
    dither_band: f32,
    #[serde(default)]
    share_depth: bool,
    epsilon: f32,
    viewport: Option<[usize; 4]>,
    outline: Option<Outline>,
    materials: BTreeMap<String, Material>,
    #[serde(default)]
    joints: BTreeMap<String, pose::Joint>,
    objects: Vec<Object>,
}
#[derive(Debug, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Camera {
    #[serde(default)]
    target: V,
    origin: [f32; 2],
    distance: f32,
    #[serde(default)]
    yaw: f32,
    #[serde(default)]
    osc_yaw: f32,
    #[serde(default)]
    pitch: f32,
    #[serde(default)]
    pub turns: f32,
    far: Option<f32>,
    floor_y: Option<f32>,
}
#[derive(Debug, Deserialize)]
#[serde(deny_unknown_fields)]
struct Object {
    parent: Option<String>,
    #[serde(default)]
    rotation: V,
    #[serde(default)]
    center: V,
    material: String,
    band: Option<Band>,
    #[serde(default)]
    decals: Vec<PixelPatch>,
    #[serde(default)]
    no_shadow: bool,
    tag: Option<u16>,
    sdf: Shape,
}
#[derive(Debug, Deserialize)]
#[serde(deny_unknown_fields)]
struct Band {
    y: [f32; 2],
    material: String,
}
#[derive(Debug, Deserialize)]
#[serde(tag = "shape", rename_all = "snake_case", deny_unknown_fields)]
enum Shape {
    Ellipsoid {
        radii: V,
    },
    Capsule {
        a: V,
        b: V,
        radius: f32,
    },
    Translate {
        offset: V,
        sdf: Box<Shape>,
    },
    Union {
        a: Box<Shape>,
        b: Box<Shape>,
    },
    Intersection {
        a: Box<Shape>,
        b: Box<Shape>,
    },
    Difference {
        a: Box<Shape>,
        b: Box<Shape>,
    },
    SmoothUnion {
        a: Box<Shape>,
        b: Box<Shape>,
        k: f32,
    },
    Sphere {
        radius: f32,
    },
    Box {
        half: V,
    },
    Frustum {
        bottom: f32,
        top: f32,
        radii: [f32; 2],
    },
    Cylinder {
        radius: f32,
        half_height: f32,
    },
    Torus {
        radius: f32,
        tube: f32,
    },
    Gable {
        half: V,
        height: f32,
        slope: f32,
        step: f32,
    },
    TwinBoxes {
        half: V,
        offset: f32,
    },
    OctagonalColumn {
        width: f32,
        height: f32,
        taper: f32,
        corner: f32,
        step: f32,
    },
    RadialPosts {
        pairs: u16,
        rings: Vec<Ring>,
        bounds: Option<Bounds>,
    },
}
#[derive(Debug, Deserialize)]
#[serde(deny_unknown_fields)]
struct Ring {
    radius: f32,
    y: f32,
    half_height: f32,
    thickness: f32,
    angular_scale: f32,
}
#[derive(Debug, Deserialize)]
#[serde(deny_unknown_fields)]
struct Bounds {
    active: [f32; 2],
    y: [f32; 2],
    radius: f32,
}
impl Shape {
    // Conservative extent for orthographic tile culling. Unbounded shapes
    // stay in every tile, including columns extending below the waterline.
    fn radius(&self) -> f32 {
        use Shape::*;
        match self {
            Sphere { radius } => *radius,
            Ellipsoid { radii: V(x, y, z) } => x.max(*y).max(*z),
            Capsule { a, b, radius } => a.length().max(b.length()) + radius,
            Box { half } => half.length(),
            Cylinder {
                radius,
                half_height,
            } => radius.hypot(*half_height),
            Frustum {
                bottom,
                top,
                radii: [a, b],
            } => bottom.abs().max(top.abs()).hypot(a.max(*b)),
            Torus { radius, tube } => radius + tube,
            Translate { offset, sdf } => offset.length() + sdf.radius(),
            Union { a, b } => a.radius().max(b.radius()),
            SmoothUnion { a, b, k } => a.radius().max(b.radius()) + k,
            Difference { a, .. } => a.radius(),
            Intersection { a, b } => a.radius().min(b.radius()),
            _ => f32::INFINITY,
        }
    }
    fn valid(&self) -> bool {
        use Shape::*;
        let positive = |V(x, y, z): V| x > 0. && y > 0. && z > 0.;
        match *self {
            Sphere { radius } => radius > 0.,
            Ellipsoid { radii } => positive(radii),
            Capsule { radius, .. } => radius > 0.,
            Translate { ref sdf, .. } => sdf.valid(),
            Union { ref a, ref b }
            | Intersection { ref a, ref b }
            | Difference { ref a, ref b } => a.valid() && b.valid(),
            SmoothUnion { ref a, ref b, k } => k > 0. && a.valid() && b.valid(),
            Box { half } => positive(half),
            TwinBoxes { half, offset } => positive(half) && offset >= 0.,
            Gable {
                half, slope, step, ..
            } => positive(half) && slope >= 0. && step > 0. && step <= 1.,
            Frustum {
                bottom,
                top,
                radii: [a, b],
            } => top > bottom && a >= 0. && b >= 0. && a + b > 0.,
            Cylinder {
                radius,
                half_height,
            } => radius > 0. && half_height > 0.,
            Torus { radius, tube } => radius > 0. && tube > 0.,
            OctagonalColumn {
                width,
                height,
                taper,
                corner,
                step,
            } => step > 0. && step <= 1. && width > 0. && height > 0. && taper >= 0. && corner > 0.,
            RadialPosts {
                pairs,
                ref rings,
                ref bounds,
            } => {
                pairs > 0
                    && !rings.is_empty()
                    && rings.iter().all(|r| {
                        r.radius > 0.
                            && r.half_height > 0.
                            && r.thickness > 0.
                            && r.angular_scale > 0.
                            && bounds.as_ref().is_none_or(|b| {
                                b.active[0] < b.y[0]
                                    && b.active[1] > b.y[1]
                                    && b.radius >= r.radius + r.thickness
                                    && b.y[0] <= r.y - r.half_height - r.thickness
                                    && b.y[1] >= r.y + r.half_height + r.thickness
                            })
                    })
            }
        }
    }
    fn distance(&self, p: V) -> f32 {
        use Shape::*;
        let V(x, y, z) = p;
        match *self {
            Ellipsoid { radii: V(a, b, c) } => {
                let q = V(x / a, y / b, z / c);
                let k = q.length();
                if k < 0.00001 {
                    return -a.min(b).min(c);
                }
                // Normalize first so a receding ray cannot overflow the denominator.
                if !k.is_finite() {
                    return f32::INFINITY;
                }
                let u = q * (1. / k);
                (k - 1.) / V(u.0 / a, u.1 / b, u.2 / c).length()
            }
            Capsule { a, b, radius } => {
                let v = b - a;
                let t = ((p - a).dot(v) / v.dot(v).max(f32::EPSILON)).clamp(0., 1.);
                (p - a - v * t).length() - radius
            }
            Translate { offset, ref sdf } => sdf.distance(p - offset),
            Union { ref a, ref b } => a.distance(p).min(b.distance(p)),
            Intersection { ref a, ref b } => a.distance(p).max(b.distance(p)),
            Difference { ref a, ref b } => a.distance(p).max(-b.distance(p)),
            SmoothUnion { ref a, ref b, k } => {
                let (u, v) = (a.distance(p), b.distance(p));
                let h = (k - (u - v).abs()).max(0.);
                u.min(v) - h * h / (4. * k)
            }
            Sphere { radius } => sphere(p, radius),
            Box { half } => cuboid(p, half),
            TwinBoxes { half, offset } => cuboid(V(x.abs() - offset, y, z), half),
            Frustum {
                bottom,
                top,
                radii: [a, b],
            } => frustum(p, bottom, top, a, b),
            Cylinder {
                radius,
                half_height,
            } => (p.radial() - radius).max(y.abs() - half_height),
            Torus { radius, tube } => ((p.radial() - radius).powi(2) + y.powi(2)).sqrt() - tube,
            Gable {
                half,
                height,
                slope,
                step,
            } => cuboid(p - V(0., height - half.1, 0.), half)
                .max((z.abs() * slope + y - height) * step),
            OctagonalColumn {
                width,
                height,
                taper,
                corner,
                step,
            } => {
                let side = x.abs().max(z.abs()).max((x.abs() + z.abs()) * corner);
                ((side + y * taper - width) * step).max(y - height)
            }
            RadialPosts {
                pairs,
                ref rings,
                ref bounds,
            } => {
                let radius = p.radial();
                if let Some(b) = bounds {
                    if !(b.active[0]..b.active[1]).contains(&y) {
                        return (b.y[0] - y).max(y - b.y[1]).max(radius - b.radius);
                    }
                }
                let a = (x.atan2(z) * pairs as f32).sin().abs();
                rings
                    .iter()
                    .map(|r| {
                        (radius - r.radius)
                            .abs()
                            .max(a * r.angular_scale)
                            .max((y - r.y).abs() - r.half_height)
                            - r.thickness
                    })
                    .fold(f32::INFINITY, f32::min)
            }
        }
    }
}
#[derive(Debug, Deserialize)]
#[serde(deny_unknown_fields)]
struct Material {
    #[serde(default)]
    world_space: bool,
    ramp: Vec<u8>,
    min_light: Option<f32>,
    #[serde(default)]
    dither: Option<OrderedMatrix>,
    dither_band: Option<f32>,
    #[serde(default)]
    pattern: Pattern,
}
#[derive(Debug, Deserialize, Default)]
#[serde(tag = "kind", rename_all = "snake_case", deny_unknown_fields)]
enum Pattern {
    #[default]
    Plain,
    PixelMap(PixelPatch),
    Grain {
        top: [f32; 3],
        side: [f32; 3],
        shadow: [f32; 3],
    },
    Stripes {
        start: f32,
        period: f32,
        width: f32,
        color: u8,
    },
    Glow {
        y: f32,
        half_height: f32,
    },
    Facade {
        windows: Vec<f32>,
        half: [f32; 2],
        inset: [f32; 2],
        spacing: Option<f32>,
        door: Option<[f32; 3]>,
        eave: Option<[f32; 2]>,
        colors: [u8; 2],
    },
}
fn shade_ramp(
    ramp: &[u8],
    l: f32,
    x: u32,
    y: u32,
    dither: Option<OrderedMatrix>,
    band: f32,
) -> u8 {
    let last = ramp.len() - 1;
    if last == 0 {
        return ramp[0];
    }
    let pos = ((l * 2.8 + 2.65) * (last as f32 / 5.)).clamp(0., last as f32);
    match dither {
        None | Some(OrderedMatrix::None) => ramp[pos.floor() as usize],
        Some(matrix) => {
            if band > 0. && band < 1. {
                let lo = (pos.floor() as usize).min(last);
                let hi = (lo + 1).min(last);
                let frac = pos - lo as f32;
                let half = band * 0.5;
                if frac < 0.5 - half {
                    ramp[lo]
                } else if frac > 0.5 + half {
                    ramp[hi]
                } else {
                    let t = ((frac - (0.5 - half)) / band).clamp(0., 1.);
                    if t > matrix.threshold(x, y) {
                        ramp[hi]
                    } else {
                        ramp[lo]
                    }
                }
            } else {
                dither_ramp_pixel(x, y, pos / last as f32, ramp, matrix)
            }
        }
    }
}

impl Material {
    fn check(&self, len: usize) -> bool {
        let valid = |c: u8| (c as usize) < len;
        !self.ramp.is_empty()
            && self.ramp.iter().copied().all(valid)
            && match &self.pattern {
                Pattern::Glow { half_height, .. } => self.ramp.len() >= 2 && *half_height > 0.,
                Pattern::Stripes {
                    color,
                    period,
                    width,
                    ..
                } => valid(*color) && *period > 0. && *width >= 0.,
                Pattern::Facade { colors, .. } => colors.iter().copied().all(valid),
                Pattern::PixelMap(patch) => patch.compile(len).is_ok(),
                _ => true,
            }
    }
    #[allow(clippy::too_many_arguments)]
    fn shade(
        &self,
        V(x, y, z): V,
        n: V,
        intensity: f32,
        px: u32,
        py: u32,
        dither: Option<OrderedMatrix>,
        band: f32,
        compiled_patch: Option<&CompiledPatch>,
    ) -> u8 {
        let mut l = intensity.max(self.min_light.unwrap_or(-1.));
        let eff_dither = self.dither.or(dither);
        let eff_band = self.dither_band.unwrap_or(band);
        match self.pattern {
            Pattern::Plain => (),
            Pattern::PixelMap(_) => {
                if let Some(patch) = compiled_patch {
                    if let Some(sample) = patch.sample(V(x, y, z), n) {
                        return match sample {
                            PixelSample::Color(c) => c,
                            PixelSample::Ramp(r) => shade_ramp(r, l, px, py, eff_dither, eff_band),
                        };
                    }
                }
            }
            Pattern::Grain { top, side, shadow } => {
                if n.1 > 0.9 {
                    l += top[0] * (x * top[1] + z * top[2]).sin();
                    if x > shadow[0] && z.abs() < shadow[1] {
                        l -= shadow[2]
                    }
                } else {
                    l += side[0] * ((x + z) * side[1] + y * side[2]).sin()
                }
            }
            Pattern::Stripes {
                start,
                period,
                width,
                color,
            } => {
                if z > start && z.rem_euclid(period) < width {
                    return color;
                }
            }
            Pattern::Glow {
                y: mid,
                half_height,
            } => return self.ramp[usize::from((y - mid).abs() < half_height)],
            Pattern::Facade {
                ref windows,
                half,
                inset,
                spacing,
                door,
                eave,
                colors,
            } => {
                let a = x.abs();
                let u = a.min(z.abs());
                if let Some([r, h, sill]) = door {
                    if z > 0. && a < r && y < h + (r * r - a * a).sqrt() {
                        return colors[usize::from(a < half[0] && y > sill)];
                    }
                }
                for mid in windows {
                    let dy = (y - mid).abs();
                    if dy < half[1]
                        && (u < half[0] || spacing.is_some_and(|s| (u - s).abs() < half[0] + 0.5))
                    {
                        let inside = if spacing.is_some() {
                            u > inset[0]
                        } else {
                            u < inset[0]
                        };
                        return colors[usize::from(inside && dy < inset[1])];
                    }
                }
                if let Some([h, amount]) = eave {
                    if y > h {
                        l -= amount
                    }
                }
            }
        }
        shade_ramp(&self.ramp, l, px, py, eff_dither, eff_band)
    }
}

impl Scene {
    pub fn animated(&self) -> bool {
        self.camera.turns != 0.
            || self.camera.osc_yaw != 0.
            || self.joints.values().any(|j| j.keys.len() > 1)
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
        let w = c.width() as usize;
        let h = c.height() as usize;
        let [x0, y0, x1, y1] = self.viewport.unwrap_or([0, 0, w, h]);
        let cam = &self.camera;
        let len = c.palette().len();
        if x0 >= x1 || y0 >= y1 || x1 > w || y1 > h {
            return Err("sdf3d: invalid viewport".into());
        }
        if cam.distance <= 0.
            || cam.far.is_some_and(|f| f <= 0.)
            || cam.floor_y.is_some() && cam.pitch.sin() <= 0.
            || self.epsilon <= 0.
            || self.light.length() == 0.
        {
            return Err("sdf3d: check camera, floor angle, epsilon and light".into());
        }
        if let Some(o) = &self.outline {
            o.validate(len)?;
        }
        if self.cast_shadow < 0.
            || self.shadow_dist <= 0.
            || !(0. ..=1.).contains(&self.dither_band)
        {
            return Err("sdf3d: invalid shadow or dither_band".into());
        }
        for pl in &self.point_lights {
            if pl.radius <= 0. || pl.strength < 0. {
                return Err("sdf3d: invalid point_light radius or strength".into());
            }
            if let Some(wr) = &pl.warm_ramp {
                if wr.is_empty() || wr.iter().any(|&idx| idx as usize >= len) {
                    return Err("sdf3d: invalid point_light warm_ramp".into());
                }
            }
        }
        let mut compiled_materials = BTreeMap::new();
        for (name, m) in &self.materials {
            if !m.check(len) {
                return Err(format!("sdf3d: invalid ramp or pattern for {name}"));
            }
            if let Pattern::PixelMap(patch) = &m.pattern {
                compiled_materials.insert(name.as_str(), patch.compile(len)?);
            }
        }
        if self.objects.is_empty() {
            return Err("sdf3d: missing objects".into());
        }
        let get = |name: &str| {
            self.materials
                .get(name)
                .ok_or_else(|| format!("sdf3d: unknown material {name}"))
        };
        // Resolve names before marching. Earlier objects win exact ties.
        let mut parts = Vec::new();
        let mut compiled_decals = Vec::new();
        let poses = pose::resolve(&self.joints, phase)?;
        for (i, obj) in self.objects.iter().enumerate() {
            if !obj.sdf.valid() || obj.band.as_ref().is_some_and(|b| b.y[0] >= b.y[1]) {
                return Err(format!("sdf3d: invalid geometry or band at objects[{i}]"));
            }
            let band = match &obj.band {
                Some(b) => Some((
                    b.y,
                    get(&b.material)?,
                    compiled_materials.get(b.material.as_str()),
                )),
                None => None,
            };
            let parent = match &obj.parent {
                None => pose::Pose::identity(),
                Some(name) => *poses
                    .get(name)
                    .ok_or_else(|| format!("sdf3d: objects[{i}] has unknown parent {name}"))?,
            };
            let mut decals = Vec::with_capacity(obj.decals.len());
            for d in &obj.decals {
                decals.push(d.compile(len)?);
            }
            compiled_decals.push(decals);
            parts.push((
                obj,
                get(&obj.material)?,
                compiled_materials.get(obj.material.as_str()),
                band,
                parent.child(obj.center, obj.rotation),
                obj.tag.unwrap_or((i + 1).min(u16::MAX as usize) as u16),
            ));
        }
        let yaw = phase * TAU * cam.turns + cam.yaw + cam.osc_yaw * (phase * TAU).sin();
        let (s, co) = yaw.sin_cos();
        let (a, b) = cam.pitch.sin_cos();
        const TILE: usize = 8;
        let cols = w.div_ceil(TILE);
        let mut tiles = vec![Vec::new(); cols * h.div_ceil(TILE)];
        for (i, (obj, _, _, _, pose, _)) in parts.iter().enumerate() {
            let rel = pose.origin - cam.target;
            let cx = cam.origin[0] + rel.dot(V(co, 0., -s));
            let cy = cam.origin[1] - rel.dot(V(-s * a, b, -co * a));
            let r = if self.joints.is_empty() {
                f32::INFINITY
            } else {
                obj.sdf.radius() + self.epsilon * 4.
            };
            for ty in
                ((cy - r) as usize / TILE)..=((cy + r) as usize / TILE).min(h.div_ceil(TILE) - 1)
            {
                for tx in ((cx - r) as usize / TILE)..=((cx + r) as usize / TILE).min(cols - 1) {
                    tiles[ty * cols + tx].push(i);
                }
            }
        }
        let light = self.light.unit();
        let mut local_gb = GBuffer::new(w, h);
        for y in y0..y1 {
            for x in x0..x1 {
                let ids = &tiles[y / TILE * cols + x / TILE];
                if ids.is_empty() {
                    continue;
                }
                let field = |p: V| {
                    let mut best = (f32::INFINITY, 0);
                    for &i in ids {
                        let (obj, _, _, _, pose, _) = parts[i];
                        let d = obj.sdf.distance(pose.local(p));
                        if d < best.0 {
                            best = (d, i)
                        }
                    }
                    best
                };
                let ray = orbit(
                    cam.target,
                    yaw,
                    cam.pitch,
                    x as f32 - cam.origin[0],
                    cam.origin[1] - y as f32,
                    cam.distance,
                );
                let mut far = cam.far.unwrap_or(f32::INFINITY);
                if let Some(floor) = cam.floor_y {
                    far = far.min((ray.origin.1 - floor) / -ray.dir.1)
                }
                if let Some(hit) = trace(ray, far, self.epsilon, field) {
                    if self.share_depth {
                        if let Some(gb) = gbuffer.as_deref() {
                            if hit.depth > gb.sample_depth(x as i32, y as i32) {
                                continue;
                            }
                        }
                    }
                    let (obj, mut mat, mut mat_patch, band, pose, tag) = parts[hit.material];
                    let local = pose.local(hit.point);
                    let local_n = pose.local_vector(hit.normal);
                    if let Some(([lo, hi], m, mp)) = band {
                        if (lo..hi).contains(&local.1) {
                            mat = m;
                            mat_patch = mp;
                        }
                    }
                    local_gb.write(x, y, hit.depth, hit.normal, tag, KIND_SDF);
                    if let Some(gb) = gbuffer.as_deref_mut() {
                        gb.write(x, y, hit.depth, hit.normal, tag, KIND_SDF);
                    }
                    let facing = (-ray.dir.dot(hit.normal)).clamp(0., 1.);
                    let mut intensity = hit.normal.dot(light)
                        + self.fill * facing
                        + self.rim * (1. - facing).powi(3);
                    let mut warm_override = None;
                    let mut best_warm = 0.0f32;
                    for pl in &self.point_lights {
                        let to_l = pl.position - hit.point;
                        let dist = to_l.length();
                        if dist >= pl.radius || dist < 1e-4 {
                            continue;
                        }
                        let att = (1.0 - dist / pl.radius).powi(2);
                        let ndl = hit.normal.dot(to_l * (1.0 / dist)).max(0.0);
                        let contrib = att * (0.28 + 0.72 * ndl) * pl.strength;
                        intensity += contrib;
                        if let Some(wr) = &pl.warm_ramp {
                            if contrib > pl.warm_threshold && contrib > best_warm {
                                let t = ((contrib - pl.warm_threshold) / (1.0 - pl.warm_threshold).max(0.1))
                                    .clamp(0.0, 1.0);
                                let dmat = self.dither.unwrap_or(OrderedMatrix::Bayer4x4);
                                if t > dmat.threshold(x as u32, y as u32) * 0.85 {
                                    best_warm = contrib;
                                    warm_override = Some(dither_ramp_pixel(
                                        x as u32,
                                        y as u32,
                                        (t * 0.92).clamp(0.0, 1.0),
                                        wr,
                                        dmat,
                                    ));
                                }
                            }
                        }
                    }
                    if self.cast_shadow > 0. && !obj.no_shadow {
                        let mut sd = self.epsilon * 5.;
                        let origin = hit.point + hit.normal * (self.epsilon * 5.);
                        for _ in 0..48 {
                            if sd > self.shadow_dist {
                                break;
                            }
                            let sp = origin + light * sd;
                            let mut dmin = f32::INFINITY;
                            for (o2, _, _, _, p2, _) in &parts {
                                if o2.no_shadow {
                                    continue;
                                }
                                let d = o2.sdf.distance(p2.local(sp));
                                if d < dmin {
                                    dmin = d;
                                }
                            }
                            if !dmin.is_finite() {
                                break;
                            }
                            if dmin <= self.epsilon {
                                intensity -= self.cast_shadow;
                                break;
                            }
                            sd += dmin.max(self.epsilon * 1.5);
                        }
                    }
                    let eff_dither = mat.dither.or(self.dither);
                    let eff_band = mat.dither_band.unwrap_or(self.dither_band);
                    let mut pixel = None;
                    for decal in compiled_decals[hit.material].iter().rev() {
                        if let Some(sample) = decal.sample(local, local_n) {
                            pixel = Some(match sample {
                                PixelSample::Color(idx) => idx,
                                PixelSample::Ramp(r) => shade_ramp(
                                    r,
                                    intensity.max(mat.min_light.unwrap_or(-1.)),
                                    x as u32,
                                    y as u32,
                                    eff_dither,
                                    eff_band,
                                ),
                            });
                            break;
                        }
                    }
                    let color = warm_override
                        .or(pixel)
                        .unwrap_or_else(|| {
                        let (uvw, uvw_n) = if mat.world_space {
                            (hit.point, hit.normal)
                        } else {
                            (local, local_n)
                        };
                        mat.shade(
                            uvw,
                            uvw_n,
                            intensity,
                            x as u32,
                            y as u32,
                            self.dither,
                            self.dither_band,
                            mat_patch,
                        )
                    });
                    c.set_pixel(x as i32, y as i32, color)
                }
            }
        }
        if let Some(o) = &self.outline {
            o.apply_region(c, &local_gb, x0, y0, x1, y1, Some(light));
        }
        Ok(())
    }
}
