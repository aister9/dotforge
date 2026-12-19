//! Native-grid finishing passes. Both masks refer to palette indices.
use crate::{noise::value_noise_2d, IndexedCanvas};
use serde::Deserialize;

#[derive(Debug, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct ClusterShade {
    pub only_on: Vec<u8>,
    pub ramp: Vec<u8>,
    pub scale: [u32; 2],
    #[serde(default)]
    pub seed: u32,
    pub region: Option<[u32; 4]>,
}

#[derive(Debug, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct RimLight {
    pub only_on: Vec<u8>,
    pub against: Vec<u8>,
    pub direction: [i8; 2],
    pub color: u8,
    pub region: Option<[u32; 4]>,
}

fn mask(canvas: &IndexedCanvas, indices: &[u8]) -> Result<[bool; 256], String> {
    if indices.is_empty() {
        return Err("detail pass requires a nonempty palette index list".into());
    }
    let mut table = [false; 256];
    for &i in indices {
        if i as usize >= canvas.palette().len() {
            return Err(format!("detail pass index {i} outside palette"));
        }
        table[i as usize] = true;
    }
    Ok(table)
}

fn bounds(c: &IndexedCanvas, region: Option<[u32; 4]>) -> [u32; 4] {
    let [x, y, w, h] = region.unwrap_or([0, 0, c.width(), c.height()]);
    [
        x,
        y,
        x.saturating_add(w).min(c.width()),
        y.saturating_add(h).min(c.height()),
    ]
}

impl ClusterShade {
    pub fn apply(&self, c: &mut IndexedCanvas) -> Result<(), String> {
        let allowed = mask(c, &self.only_on)?;
        mask(c, &self.ramp)?;
        if self.scale.contains(&0) || self.ramp.len() < 2 {
            return Err("cluster_shade needs positive scales and at least two ramp entries".into());
        }
        let [x0, y0, x1, y1] = bounds(c, self.region);
        // Anchor noise to canvas coordinates, so adjacent regions join seamlessly.
        for y in y0..y1 {
            for x in x0..x1 {
                let i = y as usize * c.width() as usize + x as usize;
                if !allowed[c.pixels()[i] as usize] {
                    continue;
                }
                let u = x as f32 / self.scale[0] as f32;
                let v = y as f32 / self.scale[1] as f32;
                let field = 0.75 * value_noise_2d(u, v, self.seed)
                    + 0.25 * value_noise_2d(u * 3.0, v * 3.0, self.seed ^ 0xa311);
                let step = (field * self.ramp.len() as f32) as usize;
                c.pixels_mut()[i] = self.ramp[step.min(self.ramp.len() - 1)];
            }
        }
        Ok(())
    }
}

impl RimLight {
    pub fn apply(&self, c: &mut IndexedCanvas) -> Result<(), String> {
        let allowed = mask(c, &self.only_on)?;
        let background = mask(c, &self.against)?;
        mask(c, &[self.color])?;
        if self.direction == [0, 0] || self.direction.iter().any(|d| !(-1..=1).contains(d)) {
            return Err("rim_light direction must point to one of eight neighbors".into());
        }
        let [x0, y0, x1, y1] = bounds(c, self.region);
        let [dx, dy] = self.direction.map(i32::from);
        // Read the original silhouette even when the output color is in 'against'.
        let mut lit = Vec::new();
        for y in y0..y1 {
            for x in x0..x1 {
                let i = y as usize * c.width() as usize + x as usize;
                if allowed[c.pixels()[i] as usize]
                    && c.get_pixel(x as i32 + dx, y as i32 + dy)
                        .is_some_and(|n| background[n as usize])
                {
                    lit.push(i);
                }
            }
        }
        for i in lit {
            c.pixels_mut()[i] = self.color;
        }
        Ok(())
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::Palette;

    #[test]
    fn rim_reads_snapshot_and_respects_region() {
        let mut c = IndexedCanvas::new(6, 1, Palette::pico8_16(), 1).unwrap();
        c.set_pixel(0, 0, 0);
        c.set_pixel(3, 0, 0);
        let mut pass = RimLight {
            only_on: vec![1],
            against: vec![0],
            direction: [-1, 0],
            color: 0,
            region: Some([1, 0, 3, 1]),
        };
        pass.apply(&mut c).unwrap();
        assert_eq!(c.pixels(), &[0, 0, 1, 0, 1, 1]);
        pass.direction = [0, 0];
        assert!(pass.apply(&mut c).is_err());
    }

    #[test]
    fn split_regions_match_full_canvas_and_preserve_mask() {
        let mut c = IndexedCanvas::new(64, 48, Palette::pico8_16(), 1).unwrap();
        c.set_pixel(14, 21, 7);
        let mut split = c.clone();
        let mut pass = ClusterShade {
            only_on: vec![1],
            ramp: vec![2, 3, 4],
            scale: [7, 12],
            seed: 42,
            region: None,
        };
        pass.apply(&mut c).unwrap();
        assert_eq!(c.get_pixel(14, 21), Some(7));
        assert_eq!(c.used_color_count(), 4);
        for rect in [[0, 0, 29, 48], [29, 0, u32::MAX, 48]] {
            pass.region = Some(rect);
            pass.apply(&mut split).unwrap();
        }
        assert_eq!(c.pixels(), split.pixels());
        pass.scale = [0, 1];
        assert!(pass.apply(&mut c).is_err());
        pass.scale = [1, 1];
        pass.ramp.clear();
        assert!(pass.apply(&mut c).is_err());
    }
}
