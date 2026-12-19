use crate::canvas::IndexedCanvas;
use crate::dither::{dither_ramp_pixel, OrderedMatrix};
use serde::{Deserialize, Serialize};

/// Composable 2D Signed Distance Field tree evaluated on integer pixel centers `(x + 0.5, y + 0.5)`.
#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(tag = "shape", rename_all = "snake_case")]
pub enum Sdf2D {
    Circle {
        cx: f32,
        cy: f32,
        r: f32,
    },
    Ellipse {
        cx: f32,
        cy: f32,
        rx: f32,
        ry: f32,
    },
    RoundedBox {
        cx: f32,
        cy: f32,
        hw: f32,
        hh: f32,
        #[serde(default)]
        radius: f32,
    },
    Capsule {
        x0: f32,
        y0: f32,
        x1: f32,
        y1: f32,
        r: f32,
    },
    Union {
        a: Box<Sdf2D>,
        b: Box<Sdf2D>,
    },
    SmoothUnion {
        a: Box<Sdf2D>,
        b: Box<Sdf2D>,
        k: f32,
    },
    Subtract {
        a: Box<Sdf2D>,
        b: Box<Sdf2D>,
    },
    Intersect {
        a: Box<Sdf2D>,
        b: Box<Sdf2D>,
    },
}

impl Sdf2D {
    pub fn eval(&self, x: f32, y: f32) -> f32 {
        match self {
            Sdf2D::Circle { cx, cy, r } => ((x - cx).hypot(y - cy)) - r,
            Sdf2D::Ellipse { cx, cy, rx, ry } => {
                let dx = (x - cx) / rx.max(0.001);
                let dy = (y - cy) / ry.max(0.001);
                let k0 = dx.hypot(dy);
                if k0 < 1e-6 {
                    -rx.min(*ry)
                } else {
                    let k1 = (dx / rx.max(0.001)).hypot(dy / ry.max(0.001));
                    k0 * (k0 - 1.0) / k1.max(1e-6)
                }
            }
            Sdf2D::RoundedBox {
                cx,
                cy,
                hw,
                hh,
                radius,
            } => {
                let r = radius.clamp(0.0, hw.min(*hh));
                let qx = (x - cx).abs() - (hw - r);
                let qy = (y - cy).abs() - (hh - r);
                qx.max(0.0).hypot(qy.max(0.0)) + qx.max(qy).min(0.0) - r
            }
            Sdf2D::Capsule { x0, y0, x1, y1, r } => {
                let pax = x - x0;
                let pay = y - y0;
                let bax = x1 - x0;
                let bay = y1 - y0;
                let denom = (bax * bax + bay * bay).max(1e-6);
                let h = ((pax * bax + pay * bay) / denom).clamp(0.0, 1.0);
                (pax - bax * h).hypot(pay - bay * h) - r
            }
            Sdf2D::Union { a, b } => a.eval(x, y).min(b.eval(x, y)),
            Sdf2D::SmoothUnion { a, b, k } => {
                let d1 = a.eval(x, y);
                let d2 = b.eval(x, y);
                let k = k.max(0.001);
                let h = (0.5 + 0.5 * (d2 - d1) / k).clamp(0.0, 1.0);
                d2 * (1.0 - h) + d1 * h - k * h * (1.0 - h)
            }
            Sdf2D::Subtract { a, b } => a.eval(x, y).max(-b.eval(x, y)),
            Sdf2D::Intersect { a, b } => a.eval(x, y).max(b.eval(x, y)),
        }
    }

    /// Estimate 2D outward unit gradient via central differences.
    pub fn gradient(&self, x: f32, y: f32) -> (f32, f32) {
        let eps = 0.5;
        let gx = self.eval(x + eps, y) - self.eval(x - eps, y);
        let gy = self.eval(x, y + eps) - self.eval(x, y - eps);
        let len = gx.hypot(gy).max(1e-6);
        (gx / len, gy / len)
    }
}

/// Directional lighting parameters for SDF shading (prevents pillow shading).
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct SdfShadeParams {
    /// Key light direction `(lx, ly, lz)` — default top-left-front `(-0.6, -0.65, 0.46)`.
    #[serde(default = "default_light_dir")]
    pub light_dir: [f32; 3],
    /// Distance in pixels over which the beveled edge curves from rim to flat top.
    #[serde(default = "default_bevel")]
    pub bevel_depth: f32,
    /// Optional subtle rim light strength on the shadow edge (`0.0..=0.5`).
    #[serde(default)]
    pub rim_strength: f32,
    /// Ordered dithering matrix for ramp transitions.
    #[serde(default = "default_sdf_matrix")]
    pub matrix: OrderedMatrix,
}

fn default_light_dir() -> [f32; 3] {
    [-0.6, -0.65, 0.46]
}
fn default_bevel() -> f32 {
    8.0
}
fn default_sdf_matrix() -> OrderedMatrix {
    OrderedMatrix::Bayer4x4
}

impl Default for SdfShadeParams {
    fn default() -> Self {
        Self {
            light_dir: default_light_dir(),
            bevel_depth: default_bevel(),
            rim_strength: 0.0,
            matrix: default_sdf_matrix(),
        }
    }
}

/// Render a 2D SDF snapped to the integer pixel grid with directional beveled 3D lighting
/// and ramp-aware dithering.
pub fn render_sdf_shaded(
    canvas: &mut IndexedCanvas,
    sdf: &Sdf2D,
    ramp: &[u8],
    params: &SdfShadeParams,
) {
    if ramp.is_empty() {
        return;
    }
    let l_len = (params.light_dir[0].powi(2)
        + params.light_dir[1].powi(2)
        + params.light_dir[2].powi(2))
    .sqrt()
    .max(1e-6);
    let lx = params.light_dir[0] / l_len;
    let ly = params.light_dir[1] / l_len;
    let lz = params.light_dir[2] / l_len;
    let bevel = params.bevel_depth.max(1.0);

    for y in 0..canvas.height() {
        for x in 0..canvas.width() {
            let fx = x as f32 + 0.5;
            let fy = y as f32 + 0.5;
            let d = sdf.eval(fx, fy);
            if d <= 0.0 {
                if ramp.len() == 1 {
                    canvas.set_pixel(x as i32, y as i32, ramp[0]);
                    continue;
                }
                let depth = (-d).min(bevel) / bevel; // 0 at edge, 1 deep inside
                let (gx, gy) = sdf.gradient(fx, fy);
                // Smooth dome/bevel profile: steeper near edge, flatter inside.
                let edge_tilt = (1.0 - depth).powf(0.75);
                let nx = gx * edge_tilt;
                let ny = gy * edge_tilt;
                let nz = (1.0 - (nx * nx + ny * ny).min(0.99)).sqrt();

                let ndotl = (nx * lx + ny * ly + nz * lz).clamp(0.0, 1.0);
                // Directional bias so flat interior isn't pillow-shaded.
                let rim = if params.rim_strength > 0.0 && depth < 0.25 && (nx * lx + ny * ly) < -0.2
                {
                    params.rim_strength * (1.0 - depth / 0.25)
                } else {
                    0.0
                };
                let shade = (ndotl + rim).clamp(0.0, 1.0);
                let idx = dither_ramp_pixel(x, y, shade, ramp, params.matrix);
                canvas.set_pixel(x as i32, y as i32, idx);
            }
        }
    }
}
