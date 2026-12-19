//! Depth-tested 2D pixel-art sprite billboard positioned inside a shared 3D SDF/voxel G-buffer.
//! Preserves 100% native hand-pixelled 2D art quality while gaining real 3D occlusion.
use super::{
    gbuffer::{GBuffer, KIND_BILLBOARD},
    orbit, V,
};
use crate::IndexedCanvas;
use serde::Deserialize;
use std::{f32::consts::TAU, fs::File, io::BufReader};

fn default_depth_bias() -> f32 {
    -4.0
}
fn default_scale() -> f32 {
    1.0
}
fn default_tag() -> u16 {
    3000
}

#[derive(Debug, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Billboard3d {
    pub frames: Vec<String>,
    pub origin: [f32; 2],
    #[serde(default)]
    pub target: V,
    pub distance: f32,
    #[serde(default)]
    pub yaw: f32,
    #[serde(default)]
    pub osc_yaw: f32,
    #[serde(default)]
    pub pitch: f32,
    #[serde(default)]
    pub turns: f32,
    pub anchor: V,
    pub pivot: [f32; 2],
    #[serde(default = "default_depth_bias")]
    pub depth_bias: f32,
    #[serde(default)]
    pub flip_x: bool,
    #[serde(default = "default_scale")]
    pub scale: f32,
    pub transparent_index: Option<u8>,
    #[serde(default)]
    pub skip_indices: Vec<u8>,
    #[serde(default = "default_tag")]
    pub tag: u16,
    #[serde(default = "default_true")]
    pub write_depth: bool,
}

fn default_true() -> bool {
    true
}

struct LoadedFrame {
    width: usize,
    height: usize,
    pixels: Vec<u8>,
    transparent: [bool; 256],
}

fn load_indexed_png(path: &str, override_ti: Option<u8>, skip: &[u8], pal_len: usize) -> Result<LoadedFrame, String> {
    let file = File::open(path).map_err(|e| format!("billboard3d: open {path}: {e}"))?;
    let decoder = png::Decoder::new(BufReader::new(file));
    let mut reader = decoder
        .read_info()
        .map_err(|e| format!("billboard3d: decode header {path}: {e}"))?;
    let info = reader.info();
    if info.color_type != png::ColorType::Indexed {
        return Err(format!("billboard3d: {path} must be an indexed PNG"));
    }
    let mut transparent = [false; 256];
    if let Some(trns) = info.trns.as_ref() {
        for (i, &a) in trns.iter().enumerate() {
            if a == 0 {
                transparent[i] = true;
            }
        }
    }
    if let Some(ti) = override_ti {
        transparent[ti as usize] = true;
    }
    for &si in skip {
        transparent[si as usize] = true;
    }
    let mut buf = vec![0u8; reader.output_buffer_size()];
    let out = reader
        .next_frame(&mut buf)
        .map_err(|e| format!("billboard3d: decode frame {path}: {e}"))?;
    let width = out.width as usize;
    let height = out.height as usize;
    let row_bytes = out.line_size;
    let mut pixels = Vec::with_capacity(width * height);
    for y in 0..height {
        let row = &buf[y * row_bytes..(y + 1) * row_bytes];
        match out.bit_depth {
            png::BitDepth::Eight => {
                for &idx in &row[..width] {
                    if !transparent[idx as usize] && idx as usize >= pal_len {
                        return Err(format!("billboard3d: {path} index {idx} outside canvas palette"));
                    }
                    pixels.push(idx);
                }
            }
            png::BitDepth::Four => {
                for x in 0..width {
                    let b = row[x / 2];
                    let idx = if x % 2 == 0 { b >> 4 } else { b & 0x0f };
                    if !transparent[idx as usize] && idx as usize >= pal_len {
                        return Err(format!("billboard3d: {path} index {idx} outside canvas palette"));
                    }
                    pixels.push(idx);
                }
            }
            _ => {
                return Err(format!("billboard3d: unsupported indexed bit depth {:?}", out.bit_depth));
            }
        }
    }
    Ok(LoadedFrame {
        width,
        height,
        pixels,
        transparent,
    })
}

impl Billboard3d {
    pub fn animated(&self) -> bool {
        self.frames.len() > 1 || self.turns != 0. || self.osc_yaw != 0.
    }

    pub fn render_with_gbuffer(
        &self,
        c: &mut IndexedCanvas,
        phase: f32,
        mut gbuffer: Option<&mut GBuffer>,
    ) -> Result<(), String> {
        if self.frames.is_empty() {
            return Err("billboard3d: requires at least one frame".into());
        }
        if self.distance <= 0. || self.scale <= 0. {
            return Err("billboard3d: distance and scale must be positive".into());
        }
        let fi = ((phase.rem_euclid(1.0) * self.frames.len() as f32) as usize)
            .min(self.frames.len() - 1);
        let frame = load_indexed_png(
            &self.frames[fi],
            self.transparent_index,
            &self.skip_indices,
            c.palette().len(),
        )?;

        let yaw = self.yaw + phase * TAU * self.turns + self.osc_yaw * (phase * TAU).sin();
        let (s, co) = yaw.sin_cos();
        let (a, b) = self.pitch.sin_cos();
        let right = V(co, 0., -s);
        let up = V(-s * a, b, -co * a);
        let view = orbit(self.target, yaw, self.pitch, 0., 0., self.distance).dir;

        let rel = self.anchor - self.target;
        let anchor_sx = self.origin[0] + rel.dot(right);
        let anchor_sy = self.origin[1] - rel.dot(up);
        let bill_depth = self.distance + rel.dot(view) + self.depth_bias;
        let bill_normal = view * -1.0;

        let w = c.width() as i32;
        let h = c.height() as i32;
        let out_w = (frame.width as f32 * self.scale).round().max(1.0) as i32;
        let out_h = (frame.height as f32 * self.scale).round().max(1.0) as i32;
        let dst_x0 = (anchor_sx - self.pivot[0] * self.scale).round() as i32;
        let dst_y0 = (anchor_sy - self.pivot[1] * self.scale).round() as i32;

        for dy in 0..out_h {
            let py = dst_y0 + dy;
            if py < 0 || py >= h {
                continue;
            }
            let sy = ((dy as f32 / self.scale).floor() as usize).min(frame.height - 1);
            for dx in 0..out_w {
                let px = dst_x0 + dx;
                if px < 0 || px >= w {
                    continue;
                }
                let raw_sx = ((dx as f32 / self.scale).floor() as usize).min(frame.width - 1);
                let sx = if self.flip_x {
                    frame.width - 1 - raw_sx
                } else {
                    raw_sx
                };
                let idx = frame.pixels[sy * frame.width + sx];
                if frame.transparent[idx as usize] {
                    continue;
                }
                if let Some(gb) = gbuffer.as_deref() {
                    if bill_depth > gb.sample_depth(px, py) {
                        continue;
                    }
                }
                if self.write_depth {
                    if let Some(gb) = gbuffer.as_deref_mut() {
                        gb.write(px as usize, py as usize, bill_depth, bill_normal, self.tag, KIND_BILLBOARD);
                    }
                }
                c.set_pixel(px, py, idx);
            }
        }
        Ok(())
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::Palette;

    #[test]
    fn billboard_depth_occludes_and_preserves_pixels() {
        let dir = std::env::temp_dir().join("dotforge_billboard_test.png");
        let mut pal = Palette::pico8_16();
        pal.transparent_index = Some(0);
        let mut src = IndexedCanvas::new(3, 3, pal, 0).unwrap();
        src.set_pixel(1, 1, 8);
        src.set_pixel(2, 1, 9);
        crate::export::save_indexed_png(&src, &dir).unwrap();

        let bill = Billboard3d {
            frames: vec![dir.to_string_lossy().into_owned()],
            origin: [2., 2.],
            target: V(0., 0., 0.),
            distance: 50.,
            yaw: 0.,
            osc_yaw: 0.,
            pitch: 0.,
            turns: 0.,
            anchor: V(0., 0., 0.),
            pivot: [1., 1.],
            depth_bias: 0.,
            flip_x: false,
            scale: 1.,
            transparent_index: Some(0),
            skip_indices: vec![],
            tag: 3000,
            write_depth: true,
        };
        let mut dst = IndexedCanvas::new(5, 5, Palette::pico8_16(), 1).unwrap();
        let mut gb = GBuffer::new(5, 5);
        // Place an SDF wall in front of pixel (3, 1) -> actually (3, 2)
        gb.write(3, 2, 10., V(0., 0., 1.), 1, 1);
        bill.render_with_gbuffer(&mut dst, 0., Some(&mut gb)).unwrap();
        assert_eq!(dst.get_pixel(2, 2), Some(8)); // visible native pixel
        assert_eq!(dst.get_pixel(3, 2), Some(1)); // occluded by closer SDF
        assert_eq!(dst.get_pixel(1, 2), Some(1)); // transparent stays bg
        let _ = std::fs::remove_file(dir);
    }
}
