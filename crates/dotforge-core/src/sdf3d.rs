//! Y-up signed distances and orthographic sphere tracing. Directions are unit length.
use std::ops::{Add, Mul, Sub};
pub mod billboard;
pub mod decal;
pub mod gbuffer;
mod pose;
pub mod scene;
pub mod splat;
pub mod voxel;
#[derive(Clone, Copy, Debug, Default, serde::Deserialize)]
pub struct V(pub f32, pub f32, pub f32);
impl Add for V {
    type Output = Self;
    fn add(self, b: Self) -> Self {
        V(self.0 + b.0, self.1 + b.1, self.2 + b.2)
    }
}
impl Sub for V {
    type Output = Self;
    fn sub(self, b: Self) -> Self {
        self + b * (-1.)
    }
}
impl Mul<f32> for V {
    type Output = Self;
    fn mul(self, b: f32) -> Self {
        V(self.0 * b, self.1 * b, self.2 * b)
    }
}
impl V {
    pub fn dot(self, b: V) -> f32 {
        self.0 * b.0 + self.1 * b.1 + self.2 * b.2
    }
    pub fn length(self) -> f32 {
        self.dot(self).sqrt()
    }
    pub fn unit(self) -> Self {
        self * (1. / self.length().max(f32::EPSILON))
    }
    pub fn radial(self) -> f32 {
        (self.0 * self.0 + self.2 * self.2).sqrt()
    }
}
pub fn sphere(p: V, r: f32) -> f32 {
    p.length() - r
}
pub fn cuboid(p: V, h: V) -> f32 {
    let V(x, y, z) = V(p.0.abs(), p.1.abs(), p.2.abs()) - h;
    V(x.max(0.), y.max(0.), z.max(0.)).length() + x.max(y).max(z).min(0.)
}
/// Conservative distance to a vertical truncated cone, including both caps.
pub fn frustum(p: V, bottom: f32, top: f32, r0: f32, r1: f32) -> f32 {
    let slope = (r1 - r0) / (top - bottom);
    let side = (p.radial() - r0 - slope * (p.1 - bottom)) / (1. + slope * slope).sqrt();
    side.max(bottom - p.1).max(p.1 - top)
}
#[derive(Clone, Copy)]
pub struct Ray {
    pub origin: V,
    pub dir: V,
}
pub fn orbit(target: V, yaw: f32, pitch: f32, x: f32, y: f32, distance: f32) -> Ray {
    let (s, c) = yaw.sin_cos();
    let (a, b) = pitch.sin_cos();
    let dir = V(-s * b, -a, -c * b);
    Ray {
        origin: target + V(c, 0., -s) * x + V(-s * a, b, -c * a) * y - dir * distance,
        dir,
    }
}
pub struct Hit<M> {
    pub point: V,
    pub normal: V,
    pub depth: f32,
    pub material: M,
}
pub fn trace<M>(ray: Ray, far: f32, epsilon: f32, field: impl Fn(V) -> (f32, M)) -> Option<Hit<M>> {
    let mut depth = 0.;
    for _ in 0..160 {
        if depth > far || !depth.is_finite() {
            break;
        }
        let point = ray.origin + ray.dir * depth;
        let (d, material) = field(point);
        if !d.is_finite() { return None; }
        if d <= epsilon {
            let grad = |v: V| field(point + v).0 - field(point - v).0;
            let e = epsilon * 2.;
            let normal = V(grad(V(e, 0., 0.)), grad(V(0., e, 0.)), grad(V(0., 0., e))).unit();
            return Some(Hit {
                point,
                normal,
                depth,
                material,
            });
        }
        depth += d;
    }
    None
}
#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn orbit_hits() {
        for k in 0..8 {
            let ray = orbit(
                V(0., 0., 0.),
                k as f32 * std::f32::consts::FRAC_PI_4,
                0.3,
                0.,
                0.,
                5.,
            );
            let field = |p| (sphere(p, 1.), 7);
            assert!(trace(ray, 3., 0.001, field).is_none());
            let h = trace(ray, 6., 0.001, field).unwrap();
            assert!(
                (h.depth - 4.).abs() < 0.001 && h.normal.dot(ray.dir) < -0.999 && h.material == 7
            );
        }
    }
    #[test]
    fn distances() {
        assert_eq!(cuboid(V(4., 5., 0.), V(1., 1., 1.)), 5.);
        assert_eq!(frustum(V(2., 1., 0.), 0., 2., 3., 1.), 0.);
        assert_eq!(frustum(V(0., 3., 0.), 0., 2., 3., 1.), 1.);
    }
}
