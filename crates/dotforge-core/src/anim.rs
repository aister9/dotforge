use crate::canvas::IndexedCanvas;
use crate::color::{Oklab, Rgba8};
use crate::export::save_indexed_png;
use serde::{Deserialize, Serialize};
use std::fs::{self, File};
use std::path::Path;

/// Interpolation mode for palette color cycling.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum CycleMode {
    /// Classic discrete palette index rotation (can strobe on short 3-4 color ramps).
    Discrete,
    /// Continuous circular interpolation in Oklab space (eliminates abrupt stepping).
    SmoothOklab,
    /// Continuous ping-pong cosine wave in Oklab space (zero bright-to-dark wrap pop).
    PingPongOklab,
}

impl Default for CycleMode {
    fn default() -> Self {
        Self::PingPongOklab
    }
}

/// Palette color-cycling range (`start..=end`), supporting smooth Oklab sub-frame interpolation
/// and ping-pong wrapping while keeping every frame strictly within the fixed palette count.
#[derive(Debug, Clone, Copy, Serialize, Deserialize)]
pub struct ColorCycle {
    pub start: u8,
    pub end: u8,
    #[serde(default = "default_forward")]
    pub forward: bool,
    #[serde(default)]
    pub mode: CycleMode,
}

fn default_forward() -> bool {
    true
}

impl ColorCycle {
    /// Apply cycle at normalized loop phase `phase` in `[0.0, 1.0)`.
    pub fn apply_phase(&self, base_colors: &[Rgba8], dst_colors: &mut [Rgba8], phase: f32) {
        let s = self.start as usize;
        let e = self.end as usize;
        if s >= e || e >= base_colors.len() || e >= dst_colors.len() {
            return;
        }
        let len = e - s + 1;
        let p = phase.rem_euclid(1.0);
        let dir = if self.forward { 1.0f32 } else { -1.0f32 };

        match self.mode {
            CycleMode::Discrete => {
                let shift = ((p * len as f32).floor() as usize) % len;
                for i in 0..len {
                    let src_i = if self.forward {
                        (i + len - shift) % len
                    } else {
                        (i + shift) % len
                    };
                    dst_colors[s + i] = base_colors[s + src_i];
                }
            }
            CycleMode::SmoothOklab => {
                let oklabs: Vec<Oklab> = base_colors[s..=e].iter().copied().map(Oklab::from_rgba8).collect();
                let shift = p * len as f32 * dir;
                for i in 0..len {
                    let pos = (i as f32 - shift).rem_euclid(len as f32);
                    let lo = (pos.floor() as usize) % len;
                    let hi = (lo + 1) % len;
                    let frac = pos - pos.floor();
                    let c = lerp_oklab(oklabs[lo], oklabs[hi], frac).to_rgba8();
                    dst_colors[s + i] = Rgba8::rgba(c.r, c.g, c.b, base_colors[s + i].a);
                }
            }
            CycleMode::PingPongOklab => {
                // Map indices along a smooth symmetric cosine wave across the ramp endpoints
                // so the darkest color smoothly brightens and returns without ever jumping.
                let oklabs: Vec<Oklab> = base_colors[s..=e].iter().copied().map(Oklab::from_rgba8).collect();
                let span = (len - 1) as f32;
                for i in 0..len {
                    let base_phase = i as f32 / len as f32;
                    let theta = (base_phase - p * dir) * std::f32::consts::TAU;
                    // Cosine wave mapped to [0.0, 1.0] -> smooth ramp position
                    let wave = 0.5 - 0.5 * theta.cos();
                    let pos = wave * span;
                    let lo = (pos.floor() as usize).min(len - 1);
                    let hi = (lo + 1).min(len - 1);
                    let frac = pos - lo as f32;
                    let c = lerp_oklab(oklabs[lo], oklabs[hi], frac).to_rgba8();
                    dst_colors[s + i] = Rgba8::rgba(c.r, c.g, c.b, base_colors[s + i].a);
                }
            }
        }
    }
}

#[inline]
fn lerp_oklab(a: Oklab, b: Oklab, t: f32) -> Oklab {
    Oklab {
        l: a.l + (b.l - a.l) * t,
        a: a.a + (b.a - a.a) * t,
        b: a.b + (b.b - a.b) * t,
    }
}

/// Export a static `IndexedCanvas` animated via palette color cycling as an Indexed GIF.
pub fn save_color_cycle_gif(
    canvas: &IndexedCanvas,
    cycles: &[ColorCycle],
    frames: usize,
    delay_cs: u16,
    scale: u32,
    path: impl AsRef<Path>,
) -> Result<(), String> {
    if frames == 0 {
        return Err("frames must be >= 1".into());
    }
    let scaled = canvas.upscale_nearest(scale)?;
    scaled.validate_palette_lock()?;

    let path = path.as_ref();
    if let Some(parent) = path.parent() {
        if !parent.as_os_str().is_empty() {
            fs::create_dir_all(parent).map_err(|e| format!("failed to create dir: {e}"))?;
        }
    }

    let w = u16::try_from(scaled.width()).map_err(|_| "GIF width exceeds u16")?;
    let h = u16::try_from(scaled.height()).map_err(|_| "GIF height exceeds u16")?;

    let base_colors = scaled.palette().colors().to_vec();
    let global_pal: Vec<u8> = base_colors.iter().flat_map(|c| [c.r, c.g, c.b]).collect();

    let file =
        File::create(path).map_err(|e| format!("failed to create {}: {e}", path.display()))?;
    let mut encoder = gif::Encoder::new(file, w, h, &global_pal)
        .map_err(|e| format!("gif encoder init error: {e}"))?;
    encoder
        .set_repeat(gif::Repeat::Infinite)
        .map_err(|e| format!("gif repeat error: {e}"))?;

    for f in 0..frames {
        let phase = f as f32 / frames as f32;
        let mut frame_colors = base_colors.clone();
        for cyc in cycles {
            cyc.apply_phase(&base_colors, &mut frame_colors, phase);
        }
        let local_pal: Vec<u8> = frame_colors.iter().flat_map(|c| [c.r, c.g, c.b]).collect();

        let mut frame = gif::Frame::default();
        frame.width = w;
        frame.height = h;
        frame.delay = delay_cs;
        frame.dispose = if scaled.palette().transparent_index.is_some() {
            gif::DisposalMethod::Background
        } else {
            gif::DisposalMethod::Keep
        };
        frame.palette = Some(local_pal);
        frame.transparent = scaled.palette().transparent_index;
        frame.buffer = std::borrow::Cow::Borrowed(scaled.pixels());

        encoder
            .write_frame(&frame)
            .map_err(|e| format!("gif write frame {f} error: {e}"))?;
    }

    Ok(())
}

/// Export a sequence of `IndexedCanvas` frames (optionally combined with palette color cycles)
/// as a seamless, flicker-free Indexed GIF.
pub fn save_frames_gif(
    frames: &[IndexedCanvas],
    cycles: &[ColorCycle],
    delay_cs: u16,
    scale: u32,
    path: impl AsRef<Path>,
) -> Result<(), String> {
    let first = frames.first().ok_or("at least one frame is required")?;
    let first_scaled = first.upscale_nearest(scale)?;
    first_scaled.validate_palette_lock()?;

    let path = path.as_ref();
    if let Some(parent) = path.parent() {
        if !parent.as_os_str().is_empty() {
            fs::create_dir_all(parent).map_err(|e| format!("failed to create dir: {e}"))?;
        }
    }

    let w = u16::try_from(first_scaled.width()).map_err(|_| "GIF width exceeds u16")?;
    let h = u16::try_from(first_scaled.height()).map_err(|_| "GIF height exceeds u16")?;
    let base_colors = first_scaled.palette().colors().to_vec();
    let global_pal: Vec<u8> = base_colors.iter().flat_map(|c| [c.r, c.g, c.b]).collect();

    let file =
        File::create(path).map_err(|e| format!("failed to create {}: {e}", path.display()))?;
    let mut encoder = gif::Encoder::new(file, w, h, &global_pal)
        .map_err(|e| format!("gif encoder init error: {e}"))?;
    encoder
        .set_repeat(gif::Repeat::Infinite)
        .map_err(|e| format!("gif repeat error: {e}"))?;

    let total = frames.len();
    for (idx, c) in frames.iter().enumerate() {
        let sc = c.upscale_nearest(scale)?;
        sc.validate_palette_lock()?;

        let mut frame = gif::Frame::default();
        frame.width = w;
        frame.height = h;
        frame.delay = delay_cs;
        frame.dispose = if sc.palette().transparent_index.is_some() {
            gif::DisposalMethod::Background
        } else {
            gif::DisposalMethod::Keep
        };
        frame.transparent = sc.palette().transparent_index;

        if !cycles.is_empty() {
            let phase = idx as f32 / total as f32;
            let mut frame_colors = base_colors.clone();
            for cyc in cycles {
                cyc.apply_phase(&base_colors, &mut frame_colors, phase);
            }
            frame.palette = Some(frame_colors.iter().flat_map(|col| [col.r, col.g, col.b]).collect());
        }

        frame.buffer = std::borrow::Cow::Borrowed(sc.pixels());
        encoder
            .write_frame(&frame)
            .map_err(|e| format!("gif write frame {idx} error: {e}"))?;
    }

    Ok(())
}

/// Export a contact sheet (grid of sampled frames) as an Indexed PNG for visual animation inspection.
pub fn save_sprite_sheet_png(
    frames: &[IndexedCanvas],
    cols: u32,
    sample_step: usize,
    path: impl AsRef<Path>,
) -> Result<(), String> {
    let first = frames.first().ok_or("at least one frame is required")?;
    let step = sample_step.max(1);
    let sampled: Vec<&IndexedCanvas> = frames.iter().step_by(step).collect();
    let count = sampled.len() as u32;
    let cols = cols.max(1).min(count);
    let rows = count.div_ceil(cols);

    let fw = first.width();
    let fh = first.height();
    let mut sheet = IndexedCanvas::new(fw * cols, fh * rows, first.palette().clone(), 0)?;

    for (i, frame) in sampled.iter().enumerate() {
        let col = (i as u32) % cols;
        let row = (i as u32) / cols;
        let ox = (col * fw) as i32;
        let oy = (row * fh) as i32;
        for y in 0..fh as i32 {
            for x in 0..fw as i32 {
                if let Some(p) = frame.get_pixel(x, y) {
                    sheet.set_pixel(ox + x, oy + y, p);
                }
            }
        }
    }

    save_indexed_png(&sheet, path)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn ping_pong_cycle_loops_smoothly_without_jump() {
        let base = vec![
            Rgba8::rgb(10, 20, 40),
            Rgba8::rgb(40, 80, 120),
            Rgba8::rgb(100, 160, 200),
            Rgba8::rgb(220, 240, 255),
        ];
        let cyc = ColorCycle {
            start: 0,
            end: 3,
            forward: true,
            mode: CycleMode::PingPongOklab,
        };
        let mut f0 = base.clone();
        let mut f_end = base.clone();
        cyc.apply_phase(&base, &mut f0, 0.0);
        cyc.apply_phase(&base, &mut f_end, 23.0 / 24.0);
        // Adjacent loop phases must be close in brightness (no harsh bright->dark wrap).
        let diff: i32 = (0..4)
            .map(|i| (f0[i].r as i32 - f_end[i].r as i32).abs())
            .max()
            .unwrap();
        assert!(diff < 45, "unexpected seam jump: {diff}");
    }

    #[test]
    fn transparent_gif_uses_background_disposal() {
        let mut pal = crate::Palette::pico8_16();
        pal.transparent_index = Some(15);
        let mut f0 = IndexedCanvas::new(4, 4, pal.clone(), 15).unwrap();
        f0.set_pixel(0, 0, 8);
        let mut f1 = IndexedCanvas::new(4, 4, pal, 15).unwrap();
        f1.set_pixel(3, 3, 8);

        let tmp = std::env::temp_dir().join("dotforge_disposal_test.gif");
        save_frames_gif(&[f0, f1], &[], 10, 1, &tmp).unwrap();
        let file = File::open(&tmp).unwrap();
        let mut dec = gif::DecodeOptions::new().read_info(file).unwrap();
        let frame0 = dec.read_next_frame().unwrap().unwrap();
        assert_eq!(frame0.dispose, gif::DisposalMethod::Background);
        let _ = fs::remove_file(&tmp);
    }
}
