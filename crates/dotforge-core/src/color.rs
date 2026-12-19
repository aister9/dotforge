use serde::{Deserialize, Serialize};

/// 8-bit sRGB + Alpha color.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
pub struct Rgba8 {
    pub r: u8,
    pub g: u8,
    pub b: u8,
    pub a: u8,
}

impl Rgba8 {
    pub const TRANSPARENT: Self = Self {
        r: 0,
        g: 0,
        b: 0,
        a: 0,
    };

    pub const fn rgb(r: u8, g: u8, b: u8) -> Self {
        Self { r, g, b, a: 255 }
    }

    pub const fn rgba(r: u8, g: u8, b: u8, a: u8) -> Self {
        Self { r, g, b, a }
    }

    /// Parse `#RRGGBB` or `#RRGGBBAA` hex strings.
    pub fn from_hex(hex: &str) -> Result<Self, String> {
        let s = hex.trim().trim_start_matches('#');
        match s.len() {
            6 => {
                let r = u8::from_str_radix(&s[0..2], 16).map_err(|e| e.to_string())?;
                let g = u8::from_str_radix(&s[2..4], 16).map_err(|e| e.to_string())?;
                let b = u8::from_str_radix(&s[4..6], 16).map_err(|e| e.to_string())?;
                Ok(Self::rgb(r, g, b))
            }
            8 => {
                let r = u8::from_str_radix(&s[0..2], 16).map_err(|e| e.to_string())?;
                let g = u8::from_str_radix(&s[2..4], 16).map_err(|e| e.to_string())?;
                let b = u8::from_str_radix(&s[4..6], 16).map_err(|e| e.to_string())?;
                let a = u8::from_str_radix(&s[6..8], 16).map_err(|e| e.to_string())?;
                Ok(Self::rgba(r, g, b, a))
            }
            _ => Err(format!("invalid hex color '{hex}': expected 6 or 8 hex digits")),
        }
    }

    pub fn to_oklab(self) -> Oklab {
        Oklab::from_rgba8(self)
    }

    /// Fast integer perceptual approximation (Redmean squared distance).
    pub fn redmean_dist_sq(self, other: Self) -> i64 {
        let r_bar = (self.r as i64 + other.r as i64) / 2;
        let dr = self.r as i64 - other.r as i64;
        let dg = self.g as i64 - other.g as i64;
        let db = self.b as i64 - other.b as i64;
        (((512 + r_bar) * dr * dr) >> 8) + 4 * dg * dg + (((767 - r_bar) * db * db) >> 8)
    }
}

/// Perceptually uniform Oklab color space (Björn Ottosson, 2020).
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Oklab {
    pub l: f32,
    pub a: f32,
    pub b: f32,
}

impl Oklab {
    #[inline]
    fn srgb_to_linear(c: u8) -> f32 {
        let v = c as f32 / 255.0;
        if v <= 0.04045 {
            v / 12.92
        } else {
            ((v + 0.055) / 1.055).powf(2.4)
        }
    }

    #[inline]
    fn linear_to_srgb(v: f32) -> u8 {
        let clamped = v.clamp(0.0, 1.0);
        let s = if clamped <= 0.0031308 {
            clamped * 12.92
        } else {
            1.055 * clamped.powf(1.0 / 2.4) - 0.055
        };
        (s * 255.0).round().clamp(0.0, 255.0) as u8
    }

    pub fn from_rgba8(c: Rgba8) -> Self {
        let r = Self::srgb_to_linear(c.r);
        let g = Self::srgb_to_linear(c.g);
        let b = Self::srgb_to_linear(c.b);

        let l = 0.4122214708 * r + 0.5363325363 * g + 0.0514459929 * b;
        let m = 0.2119034982 * r + 0.6806995451 * g + 0.1073969566 * b;
        let s = 0.0883024619 * r + 0.2817188376 * g + 0.6299787005 * b;

        let l_ = l.cbrt();
        let m_ = m.cbrt();
        let s_ = s.cbrt();

        Self {
            l: 0.2104542553 * l_ + 0.7936177850 * m_ - 0.0040720468 * s_,
            a: 1.9779984951 * l_ - 2.4285922050 * m_ + 0.4505937099 * s_,
            b: 0.0259040371 * l_ + 0.7827717662 * m_ - 0.8086757660 * s_,
        }
    }

    pub fn to_rgba8(self) -> Rgba8 {
        let l_ = self.l + 0.3963377774 * self.a + 0.2158037573 * self.b;
        let m_ = self.l - 0.1055613458 * self.a - 0.0638541728 * self.b;
        let s_ = self.l - 0.0894841775 * self.a - 1.2914855480 * self.b;

        let l = l_ * l_ * l_;
        let m = m_ * m_ * m_;
        let s = s_ * s_ * s_;

        let r = 4.0767416621 * l - 3.3077115913 * m + 0.2309699292 * s;
        let g = -1.2684380046 * l + 2.6097574011 * m - 0.3413193965 * s;
        let b = -0.0041960863 * l - 0.7034186147 * m + 1.7076147010 * s;

        Rgba8::rgb(
            Self::linear_to_srgb(r),
            Self::linear_to_srgb(g),
            Self::linear_to_srgb(b),
        )
    }

    #[inline]
    pub fn dist_sq(self, other: Self) -> f32 {
        let dl = self.l - other.l;
        let da = self.a - other.a;
        let db = self.b - other.b;
        dl * dl + da * da + db * db
    }

    /// Convert to cylindrical Oklch `(L, chroma, hue_radians)`.
    #[inline]
    pub fn to_lch(self) -> (f32, f32, f32) {
        let c = (self.a * self.a + self.b * self.b).sqrt();
        let h = self.b.atan2(self.a);
        (self.l, c, h)
    }

    /// Construct from cylindrical Oklch `(L, chroma, hue_radians)`.
    #[inline]
    pub fn from_lch(l: f32, c: f32, h_rad: f32) -> Self {
        let c = c.max(0.0);
        Self {
            l,
            a: c * h_rad.cos(),
            b: c * h_rad.sin(),
        }
    }

    /// Shortest angular distance between two hue angles in radians (`[0, PI]`).
    #[inline]
    pub fn hue_distance_rad(h1: f32, h2: f32) -> f32 {
        let mut d = (h1 - h2).rem_euclid(std::f32::consts::TAU);
        if d > std::f32::consts::PI {
            d = std::f32::consts::TAU - d;
        }
        d
    }

    /// Interpolate between two hue angles along the shortest arc.
    #[inline]
    pub fn lerp_hue_rad(h1: f32, h2: f32, t: f32) -> f32 {
        let mut d = (h2 - h1).rem_euclid(std::f32::consts::TAU);
        if d > std::f32::consts::PI {
            d -= std::f32::consts::TAU;
        }
        h1 + d * t
    }
}

/// Generate a hue-shifted color ramp in Oklch (darker -> cooler blue/purple, lighter -> warmer yellow).
pub fn generate_hue_shifted_ramp(
    base: Rgba8,
    steps: usize,
    dark_l: f32,
    light_l: f32,
    hue_shift_deg: f32,
) -> Vec<Rgba8> {
    if steps == 0 {
        return Vec::new();
    }
    if steps == 1 {
        return vec![base];
    }

    let ok = base.to_oklab();
    let base_c = (ok.a * ok.a + ok.b * ok.b).sqrt();
    let base_h = ok.b.atan2(ok.a);
    let shift_rad = hue_shift_deg.to_radians();

    (0..steps)
        .map(|i| {
            let t = i as f32 / (steps - 1) as f32; // 0.0 (shadow) .. 1.0 (highlight)
            let centered = (t - 0.5) * 2.0; // -1.0 .. 1.0
            let l = dark_l + (light_l - dark_l) * t;
            // Peak chroma near midtones, slightly reduced at extremes.
            let c = (base_c * (1.0 - 0.25 * centered * centered)).max(0.0);
            let h = base_h + centered * shift_rad;
            Oklab {
                l,
                a: c * h.cos(),
                b: c * h.sin(),
            }
            .to_rgba8()
        })
        .collect()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn oklab_roundtrip_accuracy() {
        let samples = [
            Rgba8::rgb(0, 0, 0),
            Rgba8::rgb(255, 255, 255),
            Rgba8::rgb(220, 60, 45),
            Rgba8::rgb(42, 168, 120),
            Rgba8::rgb(35, 65, 190),
        ];
        for c in samples {
            let rt = c.to_oklab().to_rgba8();
            assert!((c.r as i16 - rt.r as i16).abs() <= 1);
            assert!((c.g as i16 - rt.g as i16).abs() <= 1);
            assert!((c.b as i16 - rt.b as i16).abs() <= 1);
        }
    }

    #[test]
    fn hex_parsing() {
        assert_eq!(Rgba8::from_hex("#ff8040").unwrap(), Rgba8::rgb(255, 128, 64));
        assert_eq!(
            Rgba8::from_hex("10203080").unwrap(),
            Rgba8::rgba(16, 32, 48, 128)
        );
    }
}
