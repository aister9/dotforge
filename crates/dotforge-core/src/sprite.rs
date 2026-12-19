//! One printable ASCII cell per canvas pixel. A dot keeps the destination.
use crate::IndexedCanvas;
use serde::Deserialize;
use std::collections::BTreeMap;

#[derive(Debug, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Sprite {
    pub x: i32,
    pub y: i32,
    pub inks: BTreeMap<char, u8>,
    pub frames: Vec<Vec<String>>,
    #[serde(default)]
    pub flip_x: bool,
    /// Sequence of zero-based frame indices. Repeat an index to hold a pose.
    #[serde(default)]
    pub timeline: Vec<usize>,
}

impl Sprite {
    pub fn draw(&self, canvas: &mut IndexedCanvas, phase: f32) -> Result<(), String> {
        let Some(first) = self.frames.first() else {
            return Err("sprite needs a frame".into());
        };
        let width = first.first().map_or(0, String::len);
        if width == 0 || self.timeline.iter().any(|&i| i >= self.frames.len()) {
            return Err("empty sprite or invalid timeline index".into());
        }
        let mut lookup = [None; 256];
        for (&symbol, &index) in &self.inks {
            if !symbol.is_ascii_graphic()
                || symbol == '.'
                || index as usize >= canvas.palette().len()
            {
                return Err(format!("invalid sprite ink {symbol:?} -> {index}"));
            }
            lookup[symbol as usize] = Some(index);
        }
        // Check even hidden poses before changing the destination.
        for (i, frame) in self.frames.iter().enumerate() {
            if frame.len() != first.len() || frame.iter().any(|row| row.len() != width) {
                return Err(format!("sprite frame {i} must be {width}x{}", first.len()));
            }
            for (y, row) in frame.iter().enumerate() {
                if let Some(x) = row
                    .bytes()
                    .position(|b| b != b'.' && lookup[b as usize].is_none())
                {
                    return Err(format!("unknown sprite ink in frame {i} at ({x},{y})"));
                }
            }
        }
        let len = if self.timeline.is_empty() {
            self.frames.len()
        } else {
            self.timeline.len()
        };
        let tick = ((phase.rem_euclid(1.0) * len as f32) as usize).min(len - 1);
        let frame = self.timeline.get(tick).copied().unwrap_or(tick);
        for (y, row) in self.frames[frame].iter().enumerate() {
            for (x, b) in row.bytes().enumerate() {
                if let Some(index) = lookup[b as usize] {
                    let u = if self.flip_x { width - 1 - x } else { x };
                    canvas.set_pixel(
                        self.x.saturating_add_unsigned(u as u32),
                        self.y.saturating_add_unsigned(y as u32),
                        index,
                    );
                }
            }
        }
        Ok(())
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::Palette;
    fn sprite() -> Sprite {
        Sprite {
            x: -1,
            y: 0,
            inks: BTreeMap::from([('a', 0), ('b', 2)]),
            frames: vec![vec![".ab.".into()], vec!["b..a".into()]],
            flip_x: false,
            timeline: vec![0, 0, 0, 1],
        }
    }
    #[test]
    fn transparency_mirror_and_loop() {
        let mut s = sprite();
        let mut c = IndexedCanvas::new(3, 1, Palette::pico8_16(), 1).unwrap();
        for (phase, expected) in [(0.5, [0, 2, 1]), (0.75, [1, 1, 0]), (1.0, [0, 2, 1])] {
            c.clear(1);
            s.draw(&mut c, phase).unwrap();
            assert_eq!(c.pixels(), expected);
        }
        s.flip_x = true;
        s.draw(&mut c, 0.0).unwrap();
        assert_eq!(c.pixels(), [2, 0, 1]);
    }
    #[test]
    fn bad_poses_are_rejected_atomically() {
        let mut s = sprite();
        let mut c = IndexedCanvas::new(3, 1, Palette::pico8_16(), 1).unwrap();
        for row in ["a", "x..a", "....a"] {
            s.frames[1][0] = row.into();
            assert!(s.draw(&mut c, 0.0).is_err());
        }
        s.frames[1][0] = "b..a".into();
        s.timeline.push(2);
        assert!(s.draw(&mut c, 0.0).is_err());
        s.timeline.clear();
        s.inks.insert('a', 16);
        assert!(s.draw(&mut c, 0.0).is_err());
        assert_eq!(c.pixels(), [1, 1, 1]);
    }
}
