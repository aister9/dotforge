use crate::color::Rgba8;
use crate::palette::Palette;

/// Strict indexed pixel buffer: every pixel holds a validated palette index (u8).
#[derive(Debug, Clone)]
pub struct IndexedCanvas {
    width: u32,
    height: u32,
    pixels: Vec<u8>,
    palette: Palette,
}

impl IndexedCanvas {
    pub fn new(width: u32, height: u32, palette: Palette, fill_index: u8) -> Result<Self, String> {
        if width == 0 || height == 0 {
            return Err("canvas dimensions must be non-zero".into());
        }
        if (fill_index as usize) >= palette.len() {
            return Err(format!(
                "fill_index {fill_index} out of palette bounds (len={})",
                palette.len()
            ));
        }
        let len = (width as usize)
            .checked_mul(height as usize)
            .ok_or_else(|| "canvas size overflow".to_string())?;
        Ok(Self {
            width,
            height,
            pixels: vec![fill_index; len],
            palette,
        })
    }

    pub fn width(&self) -> u32 {
        self.width
    }

    pub fn height(&self) -> u32 {
        self.height
    }

    pub fn palette(&self) -> &Palette {
        &self.palette
    }

    pub fn pixels(&self) -> &[u8] {
        &self.pixels
    }

    pub fn pixels_mut(&mut self) -> &mut [u8] {
        &mut self.pixels
    }

    #[inline]
    pub fn in_bounds(&self, x: i32, y: i32) -> bool {
        x >= 0 && y >= 0 && (x as u32) < self.width && (y as u32) < self.height
    }

    #[inline]
    pub fn get_pixel(&self, x: i32, y: i32) -> Option<u8> {
        if self.in_bounds(x, y) {
            Some(self.pixels[(y as u32 * self.width + x as u32) as usize])
        } else {
            None
        }
    }

    /// Write a single pixel by palette index. Silently clips out-of-bounds; panics on invalid index in debug or ignores out-of-palette index safely.
    #[inline]
    pub fn set_pixel(&mut self, x: i32, y: i32, color_idx: u8) {
        if self.in_bounds(x, y) && (color_idx as usize) < self.palette.len() {
            self.pixels[(y as u32 * self.width + x as u32) as usize] = color_idx;
        }
    }

    pub fn clear(&mut self, color_idx: u8) {
        if (color_idx as usize) < self.palette.len() {
            self.pixels.fill(color_idx);
        }
    }

    pub fn is_transparent(&self, x: i32, y: i32) -> bool {
        match (self.get_pixel(x, y), self.palette.transparent_index) {
            (None, _) => true,
            (Some(idx), Some(ti)) => idx == ti,
            (Some(idx), None) => self.palette.get(idx).map(|c| c.a == 0).unwrap_or(true),
        }
    }

    /// Count distinct palette indices actually used on the canvas.
    pub fn used_color_count(&self) -> usize {
        let mut seen = [false; 256];
        let mut count = 0usize;
        for &idx in &self.pixels {
            if !seen[idx as usize] {
                seen[idx as usize] = true;
                count += 1;
            }
        }
        count
    }

    /// Verify strict palette invariant: every pixel index < palette.len() <= palette.max_colors.
    pub fn validate_palette_lock(&self) -> Result<usize, String> {
        let max_allowed = self.palette.max_colors;
        let pal_len = self.palette.len();
        if pal_len > max_allowed {
            return Err(format!(
                "palette length {pal_len} exceeds max_colors {max_allowed}"
            ));
        }
        for (i, &idx) in self.pixels.iter().enumerate() {
            if (idx as usize) >= pal_len {
                return Err(format!(
                    "pixel at linear offset {i} has invalid index {idx} (palette len={pal_len})"
                ));
            }
        }
        let used = self.used_color_count();
        if used > max_allowed {
            return Err(format!(
                "used color count {used} exceeds max_colors {max_allowed}"
            ));
        }
        Ok(used)
    }

    /// Integer-only nearest-neighbor upscale (prevents mixels and preserves exact palette).
    pub fn upscale_nearest(&self, scale: u32) -> Result<Self, String> {
        if scale == 0 {
            return Err("scale must be >= 1".into());
        }
        if scale == 1 {
            return Ok(self.clone());
        }
        let nw = self.width * scale;
        let nh = self.height * scale;
        let mut out = vec![0u8; (nw * nh) as usize];
        for y in 0..self.height {
            for x in 0..self.width {
                let idx = self.pixels[(y * self.width + x) as usize];
                for sy in 0..scale {
                    let dy = y * scale + sy;
                    let row_start = (dy * nw + x * scale) as usize;
                    for sx in 0..scale as usize {
                        out[row_start + sx] = idx;
                    }
                }
            }
        }
        Ok(Self {
            width: nw,
            height: nh,
            pixels: out,
            palette: self.palette.clone(),
        })
    }

    /// Composite `src` onto `self` at `(offset_x, offset_y)`, skipping `transparent_index`.
    pub fn composite_over(
        &mut self,
        src: &IndexedCanvas,
        offset_x: i32,
        offset_y: i32,
        transparent_index: u8,
    ) {
        for sy in 0..src.height as i32 {
            for sx in 0..src.width as i32 {
                if let Some(p) = src.get_pixel(sx, sy) {
                    if p != transparent_index {
                        self.set_pixel(sx + offset_x, sy + offset_y, p);
                    }
                }
            }
        }
    }

    /// Composite `src` onto `self` only where the destination pixel is in `only_on`.
    pub fn composite_masked(
        &mut self,
        src: &IndexedCanvas,
        transparent_index: u8,
        only_on: &[u8],
    ) {
        for y in 0..src.height.min(self.height) as i32 {
            for x in 0..src.width.min(self.width) as i32 {
                if let (Some(sp), Some(dp)) = (src.get_pixel(x, y), self.get_pixel(x, y)) {
                    if sp != transparent_index && only_on.contains(&dp) {
                        self.set_pixel(x, y, sp);
                    }
                }
            }
        }
    }

    pub fn to_rgba_bytes(&self) -> Vec<u8> {
        let mut out = Vec::with_capacity(self.pixels.len() * 4);
        for &idx in &self.pixels {
            let c = self.palette.get(idx).unwrap_or(Rgba8::TRANSPARENT);
            out.extend_from_slice(&[c.r, c.g, c.b, c.a]);
        }
        out
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn canvas_enforces_palette_lock() {
        let pal = Palette::gameboy_4();
        let mut c = IndexedCanvas::new(8, 8, pal, 0).unwrap();
        c.set_pixel(1, 1, 3);
        c.set_pixel(2, 2, 99); // silently ignored because 99 >= 4
        assert_eq!(c.get_pixel(2, 2), Some(0));
        assert_eq!(c.validate_palette_lock().unwrap(), 2);
    }
}
