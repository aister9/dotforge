//! Read-only probes on the actual pose drawings and their final layer order.
use super::Library;
use crate::{
    rig::{Bone, Pt},
    IndexedCanvas as Canvas,
};
use serde::{Deserialize, Serialize};
use std::collections::{BTreeMap, BTreeSet};

#[derive(Deserialize, Serialize)]
#[serde(deny_unknown_fields)]
pub struct Check {
    pub colors: Vec<u8>,
    pub min_pct: u8,
    #[serde(default)]
    pub boxes: BTreeMap<String, [u32; 4]>,
}

pub struct Sample {
    pixels: Vec<(Pt, u8)>,
    histogram: [usize; 256],
    threshold: u8,
}
#[derive(Serialize)]
pub struct Comparison {
    pub reference: usize,
    pub source: usize,
    pub shared: usize,
    pub review: bool,
}
#[derive(Serialize)]
pub struct Visibility {
    pub source: usize,
    pub matched: usize,
    pub covered: usize,
    pub visible: usize,
    pub review: bool,
}
impl Check {
    pub fn prepare(&self, lib: &Library, part: &str) -> Result<BTreeMap<String, Sample>, String> {
        if self.colors.is_empty()
            || self.colors.contains(&0)
            || !(1..=100).contains(&self.min_pct)
            || self.boxes.keys().any(|k| !lib.contains_key(k))
        {
            return Err("invalid detail colors, min_pct or pose box".into());
        }
        let mut samples = BTreeMap::new();
        for (name, group) in lib {
            let c = &group.get(part).ok_or("missing detail part")?.image;
            let [x, y, w, h] =
                self.boxes
                    .get(name)
                    .copied()
                    .unwrap_or([0, 0, c.width(), c.height()]);
            if w == 0
                || h == 0
                || x.saturating_add(w) > c.width()
                || y.saturating_add(h) > c.height()
                || self
                    .colors
                    .iter()
                    .any(|&i| i as usize >= c.palette().colors().len())
            {
                return Err(format!("invalid detail box or palette index in {name}"));
            }
            let mut sample = Sample {
                pixels: vec![],
                histogram: [0; 256],
                threshold: self.min_pct,
            };
            for j in y..y + h {
                for i in x..x + w {
                    let k = c.get_pixel(i as i32, j as i32).unwrap();
                    if self.colors.contains(&k) {
                        sample.pixels.push((Pt(i as f32, j as f32), k));
                        sample.histogram[k as usize] += 1;
                    }
                }
            }
            samples.insert(name.clone(), sample);
        }
        if samples.get("rest").is_none_or(|s| s.pixels.is_empty()) {
            return Err("detail has no reference pixels in rest".into());
        }
        Ok(samples)
    }
}
impl Sample {
    pub fn compare(&self, reference: &Self) -> Comparison {
        let shared = self
            .histogram
            .iter()
            .zip(&reference.histogram)
            .map(|(a, b)| a.min(b))
            .sum::<usize>();
        let reference = reference.pixels.len();
        Comparison {
            reference,
            source: self.pixels.len(),
            shared,
            review: shared * 100 < reference * self.threshold as usize,
        }
    }
    pub fn visibility(
        &self,
        bone: Bone,
        layer: &Canvas,
        front: impl Fn(i32, i32) -> bool,
    ) -> Visibility {
        // Several source pixels can round to one destination. Count it only once.
        let mut hits = BTreeSet::new();
        for &(pt, k) in &self.pixels {
            let (x, y) = bone.map(pt).pixel();
            if layer.get_pixel(x, y) == Some(k) {
                hits.insert((x, y));
            }
        }
        let covered = hits.iter().filter(|&&(x, y)| front(x, y)).count();
        let visible = hits.len() - covered;
        let source = self.pixels.len();
        Visibility {
            source,
            matched: hits.len(),
            covered,
            visible,
            review: source == 0 || visible * 100 < source * self.threshold as usize,
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::{Palette, Rgba8};
    #[test]
    fn distinguish_recolor_and_coverage() {
        let pal = Palette::new(
            "test",
            vec![Rgba8::TRANSPARENT, Rgba8::rgb(255, 0, 0)],
            2,
            Some(0),
        )
        .unwrap();
        let mut image = Canvas::new(3, 1, pal, 0).unwrap();
        image.set_pixel(0, 0, 1);
        image.set_pixel(1, 0, 1);
        let sample = Sample {
            pixels: vec![(Pt(0., 0.), 1), (Pt(1., 0.), 1), (Pt(2., 0.), 1)],
            histogram: [0; 256],
            threshold: 50,
        };
        let origin = Pt(0., 0.);
        let v = sample.visibility(Bone::pivot(origin, origin, 0.), &image, |x, _| x == 1);
        assert_eq!((v.source, v.matched, v.covered, v.visible), (3, 2, 1, 1));
        assert!(v.review);
    }
}
