use crate::canvas::IndexedCanvas;
use std::fs::{self, File};
use std::io::BufWriter;
use std::path::Path;

/// Export a full-size editing layer including a coverage mask. RGBA supports
/// transparency even when every palette entry is in use in the composite.
pub fn save_layer_png(canvas: &IndexedCanvas, visible: &[bool], path: &Path) -> Result<(), String> {
    if visible.len() != canvas.pixels().len() {
        return Err("layer coverage size mismatch".into());
    }
    let mut pixels = canvas.to_rgba_bytes();
    for (rgba, &keep) in pixels.chunks_exact_mut(4).zip(visible) {
        if !keep {
            rgba.fill(0);
        }
    }
    let file = File::create(path).map_err(|e| format!("{}: {e}", path.display()))?;
    let mut encoder = png::Encoder::new(BufWriter::new(file), canvas.width(), canvas.height());
    encoder.set_color(png::ColorType::Rgba);
    encoder.set_depth(png::BitDepth::Eight);
    let mut writer = encoder.write_header().map_err(|e| e.to_string())?;
    writer
        .write_image_data(&pixels)
        .map_err(|e| e.to_string())?;
    writer.finish().map_err(|e| e.to_string())
}

/// Export `IndexedCanvas` as a true Indexed PNG (ColorType::Indexed with PLTE and optional tRNS).
/// Enforces palette lock validation before writing.
pub fn save_indexed_png(canvas: &IndexedCanvas, path: impl AsRef<Path>) -> Result<(), String> {
    canvas.validate_palette_lock()?;

    let path = path.as_ref();
    if let Some(parent) = path.parent() {
        if !parent.as_os_str().is_empty() {
            fs::create_dir_all(parent).map_err(|e| format!("failed to create dir: {e}"))?;
        }
    }

    let file =
        File::create(path).map_err(|e| format!("failed to create {}: {e}", path.display()))?;
    let writer = BufWriter::new(file);

    let mut encoder = png::Encoder::new(writer, canvas.width(), canvas.height());
    encoder.set_color(png::ColorType::Indexed);
    encoder.set_depth(png::BitDepth::Eight);

    let colors = canvas.palette().colors();
    let mut plte = Vec::with_capacity(colors.len() * 3);
    let mut trns = Vec::with_capacity(colors.len());
    let mut has_alpha = false;

    for c in colors {
        plte.extend_from_slice(&[c.r, c.g, c.b]);
        trns.push(c.a);
        if c.a < 255 {
            has_alpha = true;
        }
    }

    encoder.set_palette(plte);
    if has_alpha {
        encoder.set_trns(trns);
    }

    let mut png_writer = encoder
        .write_header()
        .map_err(|e| format!("png header error: {e}"))?;
    png_writer
        .write_image_data(canvas.pixels())
        .map_err(|e| format!("png write error: {e}"))?;
    Ok(())
}

/// Export an integer-upscaled Nearest-Neighbor preview PNG (still strictly Indexed PNG).
pub fn save_upscaled_png(
    canvas: &IndexedCanvas,
    path: impl AsRef<Path>,
    scale: u32,
) -> Result<(), String> {
    let upscaled = canvas.upscale_nearest(scale)?;
    save_indexed_png(&upscaled, path)
}

/// Export an RGB8 image (e.g., Godot 4 `CanvasTexture` normal map or comparison sheet).
pub fn save_rgb_png(
    width: u32,
    height: u32,
    rgb: &[u8],
    path: impl AsRef<Path>,
) -> Result<(), String> {
    let expected = (width as usize)
        .checked_mul(height as usize)
        .and_then(|n| n.checked_mul(3))
        .ok_or_else(|| "rgb image size overflow".to_string())?;
    if rgb.len() != expected {
        return Err(format!(
            "rgb buffer length mismatch: got {}, expected {}",
            rgb.len(),
            expected
        ));
    }
    let path = path.as_ref();
    if let Some(parent) = path.parent() {
        if !parent.as_os_str().is_empty() {
            fs::create_dir_all(parent).map_err(|e| format!("failed to create dir: {e}"))?;
        }
    }
    let file =
        File::create(path).map_err(|e| format!("failed to create {}: {e}", path.display()))?;
    let mut encoder = png::Encoder::new(BufWriter::new(file), width, height);
    encoder.set_color(png::ColorType::Rgb);
    encoder.set_depth(png::BitDepth::Eight);
    let mut writer = encoder
        .write_header()
        .map_err(|e| format!("png header error: {e}"))?;
    writer
        .write_image_data(rgb)
        .map_err(|e| format!("png write error: {e}"))?;
    writer.finish().map_err(|e| format!("png finish error: {e}"))
}

/// Export an 8-bit grayscale image (e.g., Godot 4 `sheet_depth.png` depth/mask atlas).
pub fn save_gray_png(
    width: u32,
    height: u32,
    gray: &[u8],
    path: impl AsRef<Path>,
) -> Result<(), String> {
    let expected = (width as usize)
        .checked_mul(height as usize)
        .ok_or_else(|| "gray image size overflow".to_string())?;
    if gray.len() != expected {
        return Err(format!(
            "gray buffer length mismatch: got {}, expected {}",
            gray.len(),
            expected
        ));
    }
    let path = path.as_ref();
    if let Some(parent) = path.parent() {
        if !parent.as_os_str().is_empty() {
            fs::create_dir_all(parent).map_err(|e| format!("failed to create dir: {e}"))?;
        }
    }
    let file =
        File::create(path).map_err(|e| format!("failed to create {}: {e}", path.display()))?;
    let mut encoder = png::Encoder::new(BufWriter::new(file), width, height);
    encoder.set_color(png::ColorType::Grayscale);
    encoder.set_depth(png::BitDepth::Eight);
    let mut writer = encoder
        .write_header()
        .map_err(|e| format!("png header error: {e}"))?;
    writer
        .write_image_data(gray)
        .map_err(|e| format!("png write error: {e}"))?;
    writer.finish().map_err(|e| format!("png finish error: {e}"))
}

/// Export an RGBA8 image preserving full 24-bit color and alpha (e.g., separated 2D bake layers).
pub fn save_rgba_png(
    width: u32,
    height: u32,
    rgba: &[u8],
    path: impl AsRef<Path>,
) -> Result<(), String> {
    let expected = (width as usize)
        .checked_mul(height as usize)
        .and_then(|n| n.checked_mul(4))
        .ok_or_else(|| "rgba image size overflow".to_string())?;
    if rgba.len() != expected {
        return Err(format!(
            "rgba buffer length mismatch: got {}, expected {}",
            rgba.len(),
            expected
        ));
    }
    let path = path.as_ref();
    if let Some(parent) = path.parent() {
        if !parent.as_os_str().is_empty() {
            fs::create_dir_all(parent).map_err(|e| format!("failed to create dir: {e}"))?;
        }
    }
    let file =
        File::create(path).map_err(|e| format!("failed to create {}: {e}", path.display()))?;
    let mut encoder = png::Encoder::new(BufWriter::new(file), width, height);
    encoder.set_color(png::ColorType::Rgba);
    encoder.set_depth(png::BitDepth::Eight);
    let mut writer = encoder
        .write_header()
        .map_err(|e| format!("png header error: {e}"))?;
    writer
        .write_image_data(rgba)
        .map_err(|e| format!("png write error: {e}"))?;
    writer.finish().map_err(|e| format!("png finish error: {e}"))
}
