//! Native-grid cutout animation. Transform each masked bone from its rest pose.
use crate::IndexedCanvas;
#[derive(Clone, Copy, Debug)]
pub struct Pt(pub f32, pub f32);
impl Pt {
    pub fn offset(self, x: f32, y: f32) -> Self {
        Self(self.0 + x, self.1 + y)
    }
    pub fn delta(self, b: Self) -> Self {
        self.offset(-b.0, -b.1)
    }
    pub fn rotate(self, a: f32) -> Self {
        let (s, c) = a.sin_cos();
        Self(self.0 * c - self.1 * s, self.0 * s + self.1 * c)
    }
    pub fn pixel(self) -> (i32, i32) {
        (self.0.round() as i32, self.1.round() as i32)
    }
}
/// Forward-bending joint, sharing excess reach between both links.
pub fn knee(hip: Pt, ankle: Pt, thigh: f32, shin: f32) -> Pt {
    let Pt(x, y) = ankle.delta(hip);
    let d = x.hypot(y).max(0.001);
    let a = ((d * d + thigh * thigh - shin * shin) / (2. * d)).clamp(0., d);
    let h = (thigh * thigh - a * a).max(0.).sqrt();
    hip.offset((a * x + h * y) / d, (a * y - h * x) / d)
}
#[derive(Clone, Copy)]
pub struct Bone {
    src: Pt,
    dst: Pt,
    c: f32,
    s: f32,
    stretch: f32,
    axis: Pt,
}
impl Bone {
    pub fn pivot(src: Pt, dst: Pt, angle: f32) -> Self {
        let (s, c) = angle.sin_cos();
        Self {
            src,
            dst,
            c,
            s,
            stretch: 1.,
            axis: Pt(1., 0.),
        }
    }
    pub fn link(a: Pt, b: Pt, p: Pt, q: Pt) -> Self {
        let u = b.delta(a);
        let v = q.delta(p);
        let len = u.0.hypot(u.1).max(0.001);
        let mut t = Self::pivot(a, p, v.1.atan2(v.0) - u.1.atan2(u.0));
        t.stretch = v.0.hypot(v.1).max(0.001) / len;
        t.axis = Pt(u.0 / len, u.1 / len);
        t
    }
    fn scale(&self, Pt(x, y): Pt, k: f32) -> Pt {
        let Pt(u, v) = self.axis;
        let a = (x * u + y * v) * (k - 1.);
        Pt(x + a * u, y + a * v)
    }
    pub fn map(&self, p: Pt) -> Pt {
        let Pt(x, y) = self.scale(p.delta(self.src), self.stretch);
        self.dst
            .offset(x * self.c - y * self.s, x * self.s + y * self.c)
    }
    pub fn inverse(&self, p: Pt) -> Pt {
        let Pt(x, y) = p.delta(self.dst);
        let Pt(u, v) = self.scale(
            Pt(x * self.c + y * self.s, y * self.c - x * self.s),
            1. / self.stretch,
        );
        self.src.offset(u, v)
    }
    /// Sample a layer with an optional rest-space displacement for cloth and hair.
    pub fn paint(&self, src: &IndexedCanvas, dst: &mut IndexedCanvas, displace: impl Fn(Pt) -> Pt) {
        let key = src.palette().transparent_index;
        for y in 0..dst.height() as i32 {
            for x in 0..dst.width() as i32 {
                let (i, j) = displace(self.inverse(Pt(x as f32, y as f32))).pixel();
                if let Some(v) = src.get_pixel(i, j) {
                    if Some(v) != key {
                        dst.set_pixel(x, y, v)
                    }
                }
            }
        }
    }
}
#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn stretched_rotation_roundtrip() {
        let t = Bone::link(Pt(0., 2.), Pt(3., 6.), Pt(12., 7.), Pt(4., 13.));
        assert_eq!(t.map(Pt(3., 6.)).pixel(), (4, 13));
        assert_eq!(t.inverse(t.map(Pt(7., 3.))).pixel(), (7, 3));
    }
    #[test]
    fn bent_and_extended() {
        assert_eq!(knee(Pt(0., 0.), Pt(0., 8.), 5., 5.).pixel(), (3, 4));
        assert_eq!(knee(Pt(0., 0.), Pt(0., 12.), 5., 5.).pixel(), (0, 6));
    }
}
