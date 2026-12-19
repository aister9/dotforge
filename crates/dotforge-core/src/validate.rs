use crate::canvas::IndexedCanvas;
use serde::Serialize;
use std::collections::HashSet;
use std::fs::File;
use std::path::Path;

/// Automated "Real-Pixel-Art" quality & constraint report for still frames.
#[derive(Debug, Clone, Serialize)]
pub struct PixelArtReport {
    pub width: u32,
    pub height: u32,
    pub is_indexed_png: bool,
    pub unique_colors: usize,
    pub max_colors_limit: usize,
    pub palette_ok: bool,
    /// Pixels with no matching 4-connected neighbor (includes intentional checkerboard/Bayer dithering).
    pub orphan_4_pixels: usize,
    pub orphan_4_ratio: f32,
    /// Pixels with no matching 8-connected neighbor (true stray dust/noise pixels, excluding diagonal dithering).
    pub true_orphan_8_pixels: usize,
    pub true_orphan_8_ratio: f32,
    pub warnings: Vec<String>,
    pub passed: bool,
}

/// Automated quality & temporal stability report for animated GIF pixel art.
#[derive(Debug, Clone, Serialize)]
pub struct GifAnimationReport {
    pub width: u32,
    pub height: u32,
    pub frame_count: usize,
    pub approx_fps: f32,
    pub max_frame_colors: usize,
    pub max_colors_limit: usize,
    pub palette_ok: bool,
    /// Average percentage of pixels changing between consecutive frames (in RGB space).
    pub avg_frame_delta_pct: f32,
    /// Maximum jump between any consecutive frames (detects harsh strobing/popping).
    pub max_frame_delta_pct: f32,
    /// Difference between last frame and first frame (detects broken loop seam).
    pub loop_seam_delta_pct: f32,
    /// Ratio of loop seam delta to average step delta (`<= 1.8` indicates seamless loop).
    pub seam_smoothness_ratio: f32,
    pub warnings: Vec<String>,
    pub passed: bool,
}

/// Validate an in-memory `IndexedCanvas` for real-pixel-art invariants.
pub fn validate_canvas(canvas: &IndexedCanvas) -> PixelArtReport {
    let w = canvas.width() as usize;
    let h = canvas.height() as usize;
    let pixels = canvas.pixels();
    let unique_colors = canvas.used_color_count();
    let max_colors_limit = canvas.palette().max_colors;
    let palette_ok = canvas.validate_palette_lock().is_ok();

    let orphan_4_pixels = count_orphans_4_u8(pixels, w, h);
    let true_orphan_8_pixels = count_orphans_8_u8(pixels, w, h);
    let total = (w * h).max(1) as f32;
    let orphan_4_ratio = orphan_4_pixels as f32 / total;
    let true_orphan_8_ratio = true_orphan_8_pixels as f32 / total;

    let mut warnings = Vec::new();
    if !palette_ok {
        warnings.push(format!(
            "Palette limit violated: {unique_colors} > {max_colors_limit}"
        ));
    }
    if true_orphan_8_ratio > 0.08 {
        warnings.push(format!(
            "High true-orphan (8-connected) noise ratio ({:.2}%): consider cluster cleanup",
            true_orphan_8_ratio * 100.0
        ));
    }

    let passed = palette_ok;
    PixelArtReport {
        width: canvas.width(),
        height: canvas.height(),
        is_indexed_png: true,
        unique_colors,
        max_colors_limit,
        palette_ok,
        orphan_4_pixels,
        orphan_4_ratio,
        true_orphan_8_pixels,
        true_orphan_8_ratio,
        warnings,
        passed,
    }
}

/// Validate an exported PNG file on disk for real-pixel-art compliance.
pub fn validate_png_file(path: impl AsRef<Path>, max_colors: usize) -> Result<PixelArtReport, String> {
    let path = path.as_ref();
    let file = File::open(path).map_err(|e| format!("failed to open {}: {e}", path.display()))?;
    let decoder = png::Decoder::new(file);
    let mut reader = decoder
        .read_info()
        .map_err(|e| format!("failed to decode png info: {e}"))?;

    let info = reader.info();
    let w = info.width;
    let h = info.height;
    let color_type = info.color_type;
    let is_indexed_png = color_type == png::ColorType::Indexed;

    let mut buf = vec![0u8; reader.output_buffer_size()];
    let out = reader
        .next_frame(&mut buf)
        .map_err(|e| format!("failed to read png frame: {e}"))?;
    let bytes = &buf[..out.buffer_size()];

    let (unique_colors, orphan_4_pixels, true_orphan_8_pixels) = match color_type {
        png::ColorType::Indexed => {
            let mut seen = [false; 256];
            let mut count = 0usize;
            for &idx in bytes {
                if !seen[idx as usize] {
                    seen[idx as usize] = true;
                    count += 1;
                }
            }
            (
                count,
                count_orphans_4_u8(bytes, w as usize, h as usize),
                count_orphans_8_u8(bytes, w as usize, h as usize),
            )
        }
        png::ColorType::Rgb => {
            let mut set: HashSet<[u8; 3]> = HashSet::new();
            let mut packed = Vec::with_capacity((w * h) as usize);
            for chunk in bytes.chunks_exact(3) {
                let k = [chunk[0], chunk[1], chunk[2]];
                set.insert(k);
                packed.push(u32::from_le_bytes([k[0], k[1], k[2], 255]));
            }
            (
                set.len(),
                count_orphans_4_u32(&packed, w as usize, h as usize),
                count_orphans_8_u32(&packed, w as usize, h as usize),
            )
        }
        png::ColorType::Rgba => {
            let mut set: HashSet<[u8; 4]> = HashSet::new();
            let mut packed = Vec::with_capacity((w * h) as usize);
            for chunk in bytes.chunks_exact(4) {
                let k = [chunk[0], chunk[1], chunk[2], chunk[3]];
                set.insert(k);
                packed.push(u32::from_le_bytes(k));
            }
            (
                set.len(),
                count_orphans_4_u32(&packed, w as usize, h as usize),
                count_orphans_8_u32(&packed, w as usize, h as usize),
            )
        }
        other => {
            return Err(format!("unsupported PNG color type for validation: {other:?}"));
        }
    };

    let palette_ok = unique_colors <= max_colors;
    let total = ((w as usize) * (h as usize)).max(1) as f32;
    let orphan_4_ratio = orphan_4_pixels as f32 / total;
    let true_orphan_8_ratio = true_orphan_8_pixels as f32 / total;

    let mut warnings = Vec::new();
    if !is_indexed_png {
        warnings.push("PNG is not ColorType::Indexed (PLTE); true pixel-art exports should use Indexed PNG".into());
    }
    if !palette_ok {
        warnings.push(format!(
            "Unique color count ({unique_colors}) exceeds max_colors ({max_colors})"
        ));
    }
    if true_orphan_8_ratio > 0.08 {
        warnings.push(format!(
            "High true-orphan (8-connected) noise ratio ({:.2}%): check for noisy stray pixels",
            true_orphan_8_ratio * 100.0
        ));
    }

    let passed = palette_ok && is_indexed_png;
    Ok(PixelArtReport {
        width: w,
        height: h,
        is_indexed_png,
        unique_colors,
        max_colors_limit: max_colors,
        palette_ok,
        orphan_4_pixels,
        orphan_4_ratio,
        true_orphan_8_pixels,
        true_orphan_8_ratio,
        warnings,
        passed,
    })
}

/// Validate an exported animated GIF for palette limits, temporal smoothness, and seamless looping.
pub fn validate_gif_file(
    path: impl AsRef<Path>,
    max_colors: usize,
) -> Result<GifAnimationReport, String> {
    let path = path.as_ref();
    let file = File::open(path).map_err(|e| format!("failed to open {}: {e}", path.display()))?;
    let mut opts = gif::DecodeOptions::new();
    opts.set_color_output(gif::ColorOutput::RGBA);
    let mut decoder = opts
        .read_info(file)
        .map_err(|e| format!("failed to decode gif info: {e}"))?;

    let w = decoder.width() as u32;
    let h = decoder.height() as u32;
    let pixel_count = (w as usize) * (h as usize);

    let mut frames_rgba: Vec<Vec<u8>> = Vec::new();
    let mut total_delay_cs = 0u32;
    let mut max_frame_colors = 0usize;

    while let Some(frame) = decoder
        .read_next_frame()
        .map_err(|e| format!("gif frame decode error: {e}"))?
    {
        total_delay_cs += frame.delay.max(1) as u32;
        let mut set: HashSet<[u8; 4]> = HashSet::new();
        for chunk in frame.buffer.chunks_exact(4) {
            set.insert([chunk[0], chunk[1], chunk[2], chunk[3]]);
        }
        max_frame_colors = max_frame_colors.max(set.len());
        frames_rgba.push(frame.buffer.to_vec());
    }

    if frames_rgba.is_empty() {
        return Err("GIF contains 0 frames".into());
    }

    let frame_count = frames_rgba.len();
    let avg_delay_cs = (total_delay_cs as f32 / frame_count as f32).max(1.0);
    let approx_fps = 100.0 / avg_delay_cs;

    let mut deltas = Vec::new();
    for i in 0..frame_count {
        let next = (i + 1) % frame_count;
        let a = &frames_rgba[i];
        let b = &frames_rgba[next];
        let mut diff_px = 0usize;
        for p in 0..pixel_count {
            let off = p * 4;
            if a[off..off + 4] != b[off..off + 4] {
                diff_px += 1;
            }
        }
        deltas.push((diff_px as f32 / pixel_count.max(1) as f32) * 100.0);
    }

    let loop_seam_delta_pct = *deltas.last().unwrap_or(&0.0);
    let step_deltas = if frame_count > 1 {
        &deltas[..frame_count - 1]
    } else {
        &deltas[..]
    };
    let avg_frame_delta_pct =
        step_deltas.iter().sum::<f32>() / (step_deltas.len().max(1) as f32);
    let max_frame_delta_pct = deltas.iter().copied().fold(0.0f32, f32::max);
    let seam_smoothness_ratio = if avg_frame_delta_pct > 0.01 {
        loop_seam_delta_pct / avg_frame_delta_pct
    } else {
        1.0
    };

    let palette_ok = max_frame_colors <= max_colors;
    let mut warnings = Vec::new();
    if !palette_ok {
        warnings.push(format!(
            "Frame color count ({max_frame_colors}) exceeds max_colors ({max_colors})"
        ));
    }
    if frame_count < 12 {
        warnings.push(format!(
            "Low frame count ({frame_count}): animations under 12 frames often look choppy"
        ));
    }
    if approx_fps < 8.0 {
        warnings.push(format!(
            "Low frame rate ({approx_fps:.1} fps): consider delay_cs <= 10 for smoother motion"
        ));
    }
    if seam_smoothness_ratio > 1.8 {
        warnings.push(format!(
            "Visible loop seam detected (seam/avg ratio = {:.2}x)",
            seam_smoothness_ratio
        ));
    }
    if max_frame_delta_pct > 45.0 {
        warnings.push(format!(
            "Large per-frame jump ({max_frame_delta_pct:.1}% pixels changed): possible strobing/flicker"
        ));
    }

    let passed = palette_ok && seam_smoothness_ratio <= 2.2 && max_frame_delta_pct <= 50.0;
    Ok(GifAnimationReport {
        width: w,
        height: h,
        frame_count,
        approx_fps,
        max_frame_colors,
        max_colors_limit: max_colors,
        palette_ok,
        avg_frame_delta_pct,
        max_frame_delta_pct,
        loop_seam_delta_pct,
        seam_smoothness_ratio,
        warnings,
        passed,
    })
}

fn count_orphans_4_u8(pixels: &[u8], w: usize, h: usize) -> usize {
    let mut count = 0usize;
    for y in 0..h {
        for x in 0..w {
            let c = pixels[y * w + x];
            let same = (x > 0 && pixels[y * w + (x - 1)] == c)
                || (x + 1 < w && pixels[y * w + (x + 1)] == c)
                || (y > 0 && pixels[(y - 1) * w + x] == c)
                || (y + 1 < h && pixels[(y + 1) * w + x] == c);
            if !same {
                count += 1;
            }
        }
    }
    count
}

fn count_orphans_8_u8(pixels: &[u8], w: usize, h: usize) -> usize {
    let mut count = 0usize;
    for y in 0..h {
        for x in 0..w {
            let c = pixels[y * w + x];
            let mut same = false;
            'outer: for dy in -1i32..=1 {
                for dx in -1i32..=1 {
                    if dx == 0 && dy == 0 {
                        continue;
                    }
                    let nx = x as i32 + dx;
                    let ny = y as i32 + dy;
                    if nx >= 0
                        && ny >= 0
                        && (nx as usize) < w
                        && (ny as usize) < h
                        && pixels[(ny as usize) * w + (nx as usize)] == c
                    {
                        same = true;
                        break 'outer;
                    }
                }
            }
            if !same {
                count += 1;
            }
        }
    }
    count
}

fn count_orphans_4_u32(pixels: &[u32], w: usize, h: usize) -> usize {
    let mut count = 0usize;
    for y in 0..h {
        for x in 0..w {
            let c = pixels[y * w + x];
            let same = (x > 0 && pixels[y * w + (x - 1)] == c)
                || (x + 1 < w && pixels[y * w + (x + 1)] == c)
                || (y > 0 && pixels[(y - 1) * w + x] == c)
                || (y + 1 < h && pixels[(y + 1) * w + x] == c);
            if !same {
                count += 1;
            }
        }
    }
    count
}

fn count_orphans_8_u32(pixels: &[u32], w: usize, h: usize) -> usize {
    let mut count = 0usize;
    for y in 0..h {
        for x in 0..w {
            let c = pixels[y * w + x];
            let mut same = false;
            'outer: for dy in -1i32..=1 {
                for dx in -1i32..=1 {
                    if dx == 0 && dy == 0 {
                        continue;
                    }
                    let nx = x as i32 + dx;
                    let ny = y as i32 + dy;
                    if nx >= 0
                        && ny >= 0
                        && (nx as usize) < w
                        && (ny as usize) < h
                        && pixels[(ny as usize) * w + (nx as usize)] == c
                    {
                        same = true;
                        break 'outer;
                    }
                }
            }
            if !same {
                count += 1;
            }
        }
    }
    count
}
