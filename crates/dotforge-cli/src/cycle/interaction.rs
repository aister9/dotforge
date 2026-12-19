use dotforge_core::{color::Rgba8, IndexedCanvas};
use serde::Deserialize;

#[derive(Debug, Deserialize, PartialEq)]
#[serde(rename_all = "snake_case")]
enum Surface {
    Water,
    Ground,
}

#[derive(Debug, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Interaction {
    surface: Surface,
    // Anchor-relative x, y at the waterline and footprint half-width.
    contacts: Vec<[i16; 3]>,
    shadow_offset: [i16; 2],
    #[serde(default)]
    reflection_depth: u16,
    #[serde(default)]
    petals: Vec<[i16; 2]>,
}

fn mix(a: Rgba8, b: Rgba8, t: f32) -> Rgba8 {
    let channel = |x: u8, y: u8| (x as f32 + (y as f32 - x as f32) * t).round() as u8;
    Rgba8::rgb(channel(a.r, b.r), channel(a.g, b.g), channel(a.b, b.b))
}

impl Interaction {
    pub fn render(
        &self,
        bg: &IndexedCanvas,
        actor: &IndexedCanvas,
        ax: i32,
        ay: i32,
    ) -> Result<(IndexedCanvas, Option<IndexedCanvas>), String> {
        let pal = bg.palette();
        let ti = pal
            .transparent_index
            .ok_or("interaction requires reserve_transparent")?;
        let (w, h) = (bg.width() as i32, bg.height() as i32);
        if self.contacts.is_empty() || self.contacts.iter().any(|c| c[2] <= 0 || c[2] as i32 > w) {
            return Err(
                "interaction needs contacts with positive half-width <= canvas width".into(),
            );
        }
        let mut under = IndexedCanvas::new(bg.width(), bg.height(), pal.clone(), ti)?;
        let mut over = under.clone();
        let water = self.surface == Surface::Water;
        let line = ay + self.contacts.iter().map(|c| c[1]).max().unwrap() as i32;
        let dark = pal.nearest_opaque(Rgba8::rgb(10, 14, 21));
        let top = actor
            .pixels()
            .iter()
            .position(|&i| i != ti)
            .map(|n| n as i32 / w)
            .unwrap_or(line);
        let height = (line - top).max(1);
        let [sx, sy] = self.shadow_offset.map(i32::from);
        let depth = i32::from(self.reflection_depth);
        // Inverse projection avoids gaps in the compressed silhouette.
        for y in 0..h {
            let d = y - line;
            let t = if sy == 0 { 0.0 } else { d as f32 / sy as f32 };
            let shadow = sy != 0 && (0.0..=1.0).contains(&t);
            let reflect = water && d > 0 && d <= depth;
            if !shadow && !reflect {
                continue;
            }
            for x in 0..w {
                let base = bg.get_pixel(x, y).unwrap();
                if base == ti {
                    continue;
                }
                let mut color = pal.get(base).unwrap();
                let phase = (d * 17 + x / 9).rem_euclid(7);
                if shadow
                    && !actor.is_transparent(
                        x - (t * sx as f32).round() as i32,
                        line - (t * height as f32).round() as i32,
                    )
                {
                    color = mix(color, pal.get(dark).unwrap(), 0.75 - 0.43 * t);
                }
                if reflect && phase != 0 {
                    let dx = [0, -1, 2, 0, -2, 1, 3][phase as usize];
                    if let Some(i) = actor.get_pixel(x + dx, line - 2 * d) {
                        if i != ti {
                            let weight = (0.76 - 0.55 * d as f32 / depth as f32)
                                * if phase == 3 { 0.52 } else { 1.0 };
                            color = mix(color, pal.get(i).unwrap(), weight);
                        }
                    }
                }
                let index = pal.nearest_opaque(color);
                if index != base {
                    under.set_pixel(x, y, index);
                }
            }
        }
        let shades = [
            (55, 74, 81),
            (91, 112, 118),
            (150, 165, 165),
            (219, 217, 197),
        ]
        .map(|(r, g, b)| pal.nearest_opaque(Rgba8::rgb(r, g, b)));
        for &[ox, oy, radius] in &self.contacts {
            let (cx, cy, r) = (ax + ox as i32, ay + oy as i32, radius as i32);
            let ry = (r / 3).max(1);
            for dy in -ry..=ry {
                for dx in -r - 3..=r + 3 {
                    let (x, y) = (cx + dx, cy + dy);
                    if (dx as f32 / (r + 3) as f32).powi(2) + (dy as f32 / ry as f32).powi(2) <= 1.0
                    {
                        under.set_pixel(x, y, dark);
                    }
                    if water && dy >= 0 && !actor.is_transparent(x, y) {
                        over.set_pixel(x, y, if dy == 0 { shades[0] } else { dark });
                    }
                }
            }
            if !water {
                continue;
            }
            // Broken elliptical highlights. Keep the rear arcs behind the ankle.
            for (k, rx) in [r + 2, r * 2 + 1, r * 3 + 2].into_iter().enumerate() {
                for dx in -rx..=rx {
                    let dy = ((1.0 - (dx as f32 / rx as f32).powi(2)).sqrt() * (rx as f32 * 0.21))
                        .round() as i32;
                    for side in [-1, 1] {
                        let (x, y) = (cx + dx, cy + dy * side);
                        let p = (dx.div_euclid(3) + cy + side * 3 + k as i32 * 5).rem_euclid(11);
                        if p < 1 + k as i32 * 2 || (side < 0 && !actor.is_transparent(x, y)) {
                            continue;
                        }
                        let bright =
                            usize::from(dx < 0) + usize::from(p >= 8) + usize::from(k == 0);
                        over.set_pixel(x, y, shades[bright]);
                    }
                }
            }
        }
        if !water {
            return Ok((under, None));
        }
        for &[dx, dy] in &self.petals {
            let (x, y) = (ax + dx as i32, ay + dy as i32);
            over.set_pixel(x, y + 1, dark);
            over.set_pixel(x, y, pal.nearest_opaque(Rgba8::rgb(190, 38, 30)));
            over.set_pixel(x + 1, y, pal.nearest_opaque(Rgba8::rgb(130, 27, 24)));
        }
        Ok((under, Some(over)))
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use dotforge_core::Palette;
    #[test]
    fn contact_layers_clip_and_stay_indexed() {
        let pal = Palette::new(
            "test",
            vec![
                Rgba8::TRANSPARENT,
                Rgba8::rgb(0, 0, 0),
                Rgba8::rgb(255, 255, 255),
                Rgba8::rgb(120, 120, 120),
            ],
            4,
            Some(0),
        )
        .unwrap();
        let bg = IndexedCanvas::new(20, 15, pal.clone(), 2).unwrap();
        let mut actor = IndexedCanvas::new(20, 15, pal, 0).unwrap();
        for y in 1..10 {
            for x in 1..=6 {
                actor.set_pixel(x, y, 1);
            }
        }
        let mut spec = Interaction {
            surface: Surface::Ground,
            contacts: vec![[-1, -1, 3]],
            shadow_offset: [6, 4],
            reflection_depth: 6,
            petals: vec![],
        };
        let (ground, surface) = spec.render(&bg, &actor, 2, 9).unwrap();
        assert!(surface.is_none());
        assert_eq!(ground.get_pixel(1, 8), Some(1));
        assert!(!ground.is_transparent(4, 10));
        spec.surface = Surface::Water;
        spec.shadow_offset = [0, 0];
        let (under, over) = spec.render(&bg, &actor, 2, 9).unwrap();
        assert!(!under.is_transparent(1, 10));
        assert!(!over.unwrap().is_transparent(1, 8));
        assert!(under.validate_palette_lock().is_ok());
        spec.contacts.clear();
        assert!(spec.render(&bg, &actor, 2, 9).is_err());
    }
}
