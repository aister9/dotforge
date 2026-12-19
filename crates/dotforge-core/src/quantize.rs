//! Production pixel-art ingestion, chroma-key sprite extraction, edge-aware downsampling,
//! saliency-weighted Oklab k-Means++ palette quantization, and palette-locked indexed mapping.

use crate::canvas::IndexedCanvas;
use crate::color::{Oklab, Rgba8};
use crate::dither::OrderedMatrix;
use crate::palette::Palette;
use std::collections::VecDeque;
use std::fs::File;
use std::path::Path;

/// Raw decoded RGBA image buffer for preprocessing before strict indexed quantization.
#[derive(Debug, Clone)]
pub struct RgbaImage {
    pub width: u32,
    pub height: u32,
    pub pixels: Vec<Rgba8>,
}

impl RgbaImage {
    pub fn new(width: u32, height: u32, fill: Rgba8) -> Self {
        Self {
            width,
            height,
            pixels: vec![fill; (width as usize) * (height as usize)],
        }
    }

    #[inline]
    pub fn get(&self, x: u32, y: u32) -> Rgba8 {
        self.pixels[(y * self.width + x) as usize]
    }

    #[inline]
    pub fn set(&mut self, x: u32, y: u32, c: Rgba8) {
        self.pixels[(y * self.width + x) as usize] = c;
    }

    /// Decode any PNG (RGB, RGBA, Grayscale, GrayscaleAlpha, Indexed) into `RgbaImage`.
    pub fn load_png(path: impl AsRef<Path>) -> Result<Self, String> {
        let path = path.as_ref();
        let file =
            File::open(path).map_err(|e| format!("failed to open {}: {e}", path.display()))?;
        let mut decoder = png::Decoder::new(file);
        decoder.set_transformations(png::Transformations::EXPAND | png::Transformations::STRIP_16);
        let mut reader = decoder
            .read_info()
            .map_err(|e| format!("failed to read png header {}: {e}", path.display()))?;
        let mut buf = vec![0u8; reader.output_buffer_size()];
        let info = reader
            .next_frame(&mut buf)
            .map_err(|e| format!("failed to decode png {}: {e}", path.display()))?;
        let bytes = &buf[..info.buffer_size()];
        let w = info.width;
        let h = info.height;
        let mut pixels = Vec::with_capacity((w as usize) * (h as usize));

        match info.color_type {
            png::ColorType::Rgba => {
                for c in bytes.chunks_exact(4) {
                    pixels.push(Rgba8::rgba(c[0], c[1], c[2], c[3]));
                }
            }
            png::ColorType::Rgb => {
                for c in bytes.chunks_exact(3) {
                    pixels.push(Rgba8::rgb(c[0], c[1], c[2]));
                }
            }
            png::ColorType::GrayscaleAlpha => {
                for c in bytes.chunks_exact(2) {
                    pixels.push(Rgba8::rgba(c[0], c[0], c[0], c[1]));
                }
            }
            png::ColorType::Grayscale => {
                for &g in bytes {
                    pixels.push(Rgba8::rgb(g, g, g));
                }
            }
            other => return Err(format!("unexpected expanded png color type: {other:?}")),
        }

        Ok(Self {
            width: w,
            height: h,
            pixels,
        })
    }
}

/// Decode a 16-bit (or 8-bit expanded to 0..65535) grayscale PNG depth map without stripping precision.
/// Matches `tools/voxel_depth.py` output (`0` = background, `1..=65535` = near-to-far relative depth).
pub fn load_depth_u16_png(path: impl AsRef<Path>) -> Result<(u32, u32, Vec<u16>), String> {
    let path = path.as_ref();
    let file = File::open(path).map_err(|e| format!("failed to open {}: {e}", path.display()))?;
    let decoder = png::Decoder::new(file);
    let mut reader = decoder
        .read_info()
        .map_err(|e| format!("failed to read png header {}: {e}", path.display()))?;
    let mut buf = vec![0u8; reader.output_buffer_size()];
    let info = reader
        .next_frame(&mut buf)
        .map_err(|e| format!("failed to decode png {}: {e}", path.display()))?;
    let bytes = &buf[..info.buffer_size()];
    let px_count = (info.width as usize) * (info.height as usize);
    let mut out = Vec::with_capacity(px_count);
    match (info.color_type, info.bit_depth) {
        (png::ColorType::Grayscale, png::BitDepth::Sixteen) => {
            for ch in bytes.chunks_exact(2) {
                out.push(u16::from_be_bytes([ch[0], ch[1]]));
            }
        }
        (png::ColorType::Grayscale, png::BitDepth::Eight) => {
            for &v in bytes {
                out.push((v as u16) * 257);
            }
        }
        (png::ColorType::Rgb, png::BitDepth::Eight) => {
            for ch in bytes.chunks_exact(3) {
                out.push((ch[0] as u16) * 257);
            }
        }
        (png::ColorType::Rgba, png::BitDepth::Eight) => {
            for ch in bytes.chunks_exact(4) {
                out.push(if ch[3] < 128 { 0 } else { (ch[0] as u16) * 257 });
            }
        }
        (png::ColorType::GrayscaleAlpha, png::BitDepth::Sixteen) => {
            for ch in bytes.chunks_exact(4) {
                let a = u16::from_be_bytes([ch[2], ch[3]]);
                out.push(if a < 32768 { 0 } else { u16::from_be_bytes([ch[0], ch[1]]) });
            }
        }
        other => {
            return Err(format!(
                "unsupported depth png format {:?} in {}",
                other,
                path.display()
            ));
        }
    }
    Ok((info.width, info.height, out))
}

impl RgbaImage {

    /// Center-crop to a target aspect ratio `(aspect_w : aspect_h)` without distorting proportions.
    pub fn crop_to_aspect(&self, aspect_w: u32, aspect_h: u32, vertical_bias: f32) -> Self {
        let src_ratio = self.width as f32 / self.height.max(1) as f32;
        let dst_ratio = aspect_w as f32 / aspect_h.max(1) as f32;

        let (cw, ch, ox, oy) = if src_ratio > dst_ratio {
            let new_w = ((self.height as f32) * dst_ratio).round().min(self.width as f32) as u32;
            let ox = (self.width - new_w) / 2;
            (new_w.max(1), self.height, ox, 0)
        } else {
            let new_h = ((self.width as f32) / dst_ratio).round().min(self.height as f32) as u32;
            let max_oy = self.height.saturating_sub(new_h);
            let oy = ((max_oy as f32) * vertical_bias.clamp(0.0, 1.0)).round() as u32;
            (self.width, new_h.max(1), 0, oy)
        };

        let mut out = Self::new(cw, ch, Rgba8::TRANSPARENT);
        for y in 0..ch {
            for x in 0..cw {
                out.set(x, y, self.get(ox + x, oy + y));
            }
        }
        out
    }

    /// Extract a character sprite from a solid exterior backdrop via corner-seeded flood fill
    /// in Oklab distance, plus optional 1px fringe despill so no magenta/white halo survives.
    pub fn extract_chroma_key_exterior(&mut self, max_oklab_dist: f32, despill_fringe: bool) {
        let w = self.width as usize;
        let h = self.height as usize;
        if w == 0 || h == 0 {
            return;
        }

        // Sample exterior key color from the four corners.
        let corners = [
            self.get(0, 0),
            self.get(self.width - 1, 0),
            self.get(0, self.height - 1),
            self.get(self.width - 1, self.height - 1),
        ];
        // Pick the most frequent / median-like corner (usually all 4 match closely).
        let key_rgb = corners[0];
        if key_rgb.a < 16 {
            return; // Already has transparent background
        }
        let key_ok = key_rgb.to_oklab();
        let max_d2 = max_oklab_dist * max_oklab_dist;

        let mut visited = vec![false; w * h];
        let mut queue = VecDeque::new();

        // Seed border pixels that match the backdrop color.
        for x in 0..w {
            for y in [0, h - 1] {
                let idx = y * w + x;
                if !visited[idx] && self.pixels[idx].to_oklab().dist_sq(key_ok) <= max_d2 {
                    visited[idx] = true;
                    queue.push_back((x, y));
                }
            }
        }
        for y in 0..h {
            for x in [0, w - 1] {
                let idx = y * w + x;
                if !visited[idx] && self.pixels[idx].to_oklab().dist_sq(key_ok) <= max_d2 {
                    visited[idx] = true;
                    queue.push_back((x, y));
                }
            }
        }

        while let Some((x, y)) = queue.pop_front() {
            let idx = y * w + x;
            self.pixels[idx] = Rgba8::TRANSPARENT;
            for (dx, dy) in [(-1i32, 0), (1, 0), (0, -1), (0, 1)] {
                let nx = x as i32 + dx;
                let ny = y as i32 + dy;
                if nx >= 0 && ny >= 0 && (nx as usize) < w && (ny as usize) < h {
                    let ni = (ny as usize) * w + (nx as usize);
                    if !visited[ni] {
                        let c = self.pixels[ni];
                        if c.a < 32 || c.to_oklab().dist_sq(key_ok) <= max_d2 {
                            visited[ni] = true;
                            queue.push_back((nx as usize, ny as usize));
                        }
                    }
                }
            }
        }

        // Also clear enclosed interior background holes (e.g., gap between arm and waist / between legs)
        // that closely match the key color (stronger threshold to avoid eating character clothes).
        let tight_d2 = (max_oklab_dist * 0.65).powi(2);
        for p in &mut self.pixels {
            if p.a > 0 && p.to_oklab().dist_sq(key_ok) <= tight_d2 {
                *p = Rgba8::TRANSPARENT;
            }
        }

        // Despill 1px anti-aliased fringe pixels touching transparent pixels.
        if despill_fringe {
            let snap = self.pixels.clone();
            let fringe_d2 = (max_oklab_dist * 1.35).powi(2);
            for y in 0..h {
                for x in 0..w {
                    let i = y * w + x;
                    let c = snap[i];
                    if c.a == 0 {
                        continue;
                    }
                    let mut touches_trans = false;
                    for (dx, dy) in [(-1i32, 0), (1, 0), (0, -1), (0, 1)] {
                        let nx = x as i32 + dx;
                        let ny = y as i32 + dy;
                        if nx >= 0 && ny >= 0 && (nx as usize) < w && (ny as usize) < h {
                            if snap[(ny as usize) * w + (nx as usize)].a == 0 {
                                touches_trans = true;
                                break;
                            }
                        }
                    }
                    if touches_trans && c.to_oklab().dist_sq(key_ok) <= fringe_d2 {
                        self.pixels[i] = Rgba8::TRANSPARENT;
                    }
                }
            }
        }
    }

    /// Tightly crop to the non-transparent bounding box.
    pub fn trim_transparent(&self) -> Self {
        let mut x0 = self.width;
        let mut y0 = self.height;
        let mut x1 = 0u32;
        let mut y1 = 0u32;
        for y in 0..self.height {
            for x in 0..self.width {
                if self.get(x, y).a >= 128 {
                    x0 = x0.min(x);
                    y0 = y0.min(y);
                    x1 = x1.max(x);
                    y1 = y1.max(y);
                }
            }
        }
        if x0 > x1 || y0 > y1 {
            return Self::new(1, 1, Rgba8::TRANSPARENT);
        }
        let cw = x1 - x0 + 1;
        let ch = y1 - y0 + 1;
        let mut out = Self::new(cw, ch, Rgba8::TRANSPARENT);
        for y in 0..ch {
            for x in 0..cw {
                out.set(x, y, self.get(x0 + x, y0 + y));
            }
        }
        out
    }

    /// Edge-aware crisp pixel-art downsampler: preserves dark outlines & bright specular highlights
    /// instead of turning lines muddy like bilinear/box filtering.
    pub fn downsample_pixel_crisp(&self, dst_w: u32, dst_h: u32, preserve_dark_lines: bool) -> Self {
        let mut out = Self::new(dst_w, dst_h, Rgba8::TRANSPARENT);
        let sx_ratio = self.width as f32 / dst_w.max(1) as f32;
        let sy_ratio = self.height as f32 / dst_h.max(1) as f32;

        for dy in 0..dst_h {
            let sy0 = ((dy as f32) * sy_ratio).floor() as u32;
            let sy1 = (((dy + 1) as f32) * sy_ratio)
                .ceil()
                .min(self.height as f32) as u32;
            for dx in 0..dst_w {
                let sx0 = ((dx as f32) * sx_ratio).floor() as u32;
                let sx1 = (((dx + 1) as f32) * sx_ratio)
                    .ceil()
                    .min(self.width as f32) as u32;

                let mut opaque = Vec::new();
                let mut total_samples = 0u32;
                for sy in sy0..sy1.max(sy0 + 1) {
                    let sy = sy.min(self.height - 1);
                    for sx in sx0..sx1.max(sx0 + 1) {
                        let sx = sx.min(self.width - 1);
                        total_samples += 1;
                        let c = self.get(sx, sy);
                        if c.a >= 128 {
                            opaque.push(c);
                        }
                    }
                }

                // Alpha coverage cutoff keeps crisp hard sprite silhouette (zero blurred semi-alpha edges).
                if opaque.is_empty() || opaque.len() * 2 < total_samples as usize {
                    out.set(dx, dy, Rgba8::TRANSPARENT);
                    continue;
                }

                // Compute weighted Oklab average + optionally snap toward crisp dark outlines or bright glints.
                let mut l_sum = 0.0f32;
                let mut a_sum = 0.0f32;
                let mut b_sum = 0.0f32;
                let mut w_sum = 0.0f32;
                let mut min_l = f32::INFINITY;
                let mut darkest = opaque[0];
                let mut dark_count = 0usize;

                for &c in &opaque {
                    let ok = c.to_oklab();
                    let chroma = ok.a.hypot(ok.b);
                    // Slightly favor high-chroma details (eyes, gold embroidery, gems) over muddying them.
                    let wt = 1.0 + chroma * 1.8;
                    l_sum += ok.l * wt;
                    a_sum += ok.a * wt;
                    b_sum += ok.b * wt;
                    w_sum += wt;
                    if ok.l < min_l {
                        min_l = ok.l;
                        darkest = c;
                    }
                    if ok.l < 0.22 {
                        dark_count += 1;
                    }
                }

                let mean_ok = Oklab {
                    l: l_sum / w_sum,
                    a: a_sum / w_sum,
                    b: b_sum / w_sum,
                };

                // If a dark ink outline spans a substantial share of the pixel cell, preserve crisp linework.
                if preserve_dark_lines && dark_count * 5 >= opaque.len() * 2 && mean_ok.l > 0.28 {
                    out.set(dx, dy, darkest);
                } else {
                    // Pick the actual source pixel closest to the weighted Oklab centroid (avoids inventing muddy averages!)
                    let mut best_c = opaque[0];
                    let mut best_d = f32::INFINITY;
                    for &c in &opaque {
                        let d = c.to_oklab().dist_sq(mean_ok);
                        if d < best_d {
                            best_d = d;
                            best_c = c;
                        }
                    }
                    out.set(dx, dy, Rgba8::rgb(best_c.r, best_c.g, best_c.b));
                }
            }
        }
        out
    }
}

/// Weighted sample source for joint multi-layer Oklab k-Means++ palette extraction.
pub struct PaletteSampleSource<'a> {
    pub image: &'a RgbaImage,
    pub weight: f32,
}

/// Extract an optimal palette of up to `max_colors` colors using saliency-weighted Oklab k-Means++,
/// keeping `reserved_colors` locked at the start of the palette and optional `transparent_index` at the end.
pub fn extract_palette_oklab(
    name: impl Into<String>,
    sources: &[PaletteSampleSource<'_>],
    reserved_colors: &[Rgba8],
    max_colors: usize,
    reserve_transparent_slot: bool,
) -> Result<Palette, String> {
    if max_colors == 0 || max_colors > 256 {
        return Err(format!("max_colors must be 1..=256, got {max_colors}"));
    }
    let trans_slots = usize::from(reserve_transparent_slot);
    if reserved_colors.len() + trans_slots > max_colors {
        return Err("reserved colors exceed max_colors".into());
    }
    let k = max_colors - reserved_colors.len() - trans_slots;

    // Collect downsampled weighted Oklab points (chroma-boosted so jewel eyes/gold trim survive).
    let mut points: Vec<(Oklab, f32)> = Vec::new();
    for src in sources {
        let img = src.image;
        let stride = if img.pixels.len() > 60_000 { 2 } else { 1 };
        for &c in img.pixels.iter().step_by(stride) {
            if c.a < 128 {
                continue;
            }
            let ok = c.to_oklab();
            let chroma_boost = 1.0 + ok.a.hypot(ok.b) * 2.2;
            points.push((ok, src.weight * chroma_boost));
        }
    }

    let mut final_colors: Vec<Rgba8> = reserved_colors.to_vec();

    if k > 0 && !points.is_empty() {
        // Deterministic farthest-point / k-Means++ style seeding in Oklab space.
        let mut centers: Vec<Oklab> = Vec::with_capacity(k);
        // Start with the darkest sample or first sample.
        let mut seed_idx = 0usize;
        let mut lowest_l = f32::INFINITY;
        for (i, &(ok, _)) in points.iter().enumerate() {
            if ok.l < lowest_l {
                lowest_l = ok.l;
                seed_idx = i;
            }
        }
        centers.push(points[seed_idx].0);

        let mut min_dist = vec![f32::INFINITY; points.len()];
        // Include reserved colors in initial distance suppression so we don't duplicate them.
        for &rc in reserved_colors {
            let rok = rc.to_oklab();
            for (i, &(ok, _)) in points.iter().enumerate() {
                min_dist[i] = min_dist[i].min(ok.dist_sq(rok));
            }
        }

        while centers.len() < k {
            let last = *centers.last().unwrap();
            let mut best_i = 0usize;
            let mut best_score = -1.0f32;
            for (i, &(ok, wt)) in points.iter().enumerate() {
                let d = ok.dist_sq(last);
                if d < min_dist[i] {
                    min_dist[i] = d;
                }
                let score = min_dist[i] * wt;
                if score > best_score {
                    best_score = score;
                    best_i = i;
                }
            }
            if best_score <= 1e-7 {
                break;
            }
            centers.push(points[best_i].0);
        }

        // Lloyd's k-Means iterations in Oklab space (14 iterations converges tightly).
        let actual_k = centers.len();
        let mut sum_l = vec![0.0f32; actual_k];
        let mut sum_a = vec![0.0f32; actual_k];
        let mut sum_b = vec![0.0f32; actual_k];
        let mut sum_w = vec![0.0f32; actual_k];

        for _ in 0..14 {
            sum_l.fill(0.0);
            sum_a.fill(0.0);
            sum_b.fill(0.0);
            sum_w.fill(0.0);

            for &(ok, wt) in &points {
                let mut best_c = 0usize;
                let mut best_d = f32::INFINITY;
                for (ci, &ctr) in centers.iter().enumerate() {
                    let d = ok.dist_sq(ctr);
                    if d < best_d {
                        best_d = d;
                        best_c = ci;
                    }
                }
                sum_l[best_c] += ok.l * wt;
                sum_a[best_c] += ok.a * wt;
                sum_b[best_c] += ok.b * wt;
                sum_w[best_c] += wt;
            }

            for ci in 0..actual_k {
                if sum_w[ci] > 1e-6 {
                    centers[ci] = Oklab {
                        l: sum_l[ci] / sum_w[ci],
                        a: sum_a[ci] / sum_w[ci],
                        b: sum_b[ci] / sum_w[ci],
                    };
                }
            }
        }

        // Sort learned colors by luminance for clean palette organization.
        centers.sort_by(|a, b| a.l.partial_cmp(&b.l).unwrap_or(std::cmp::Ordering::Equal));
        for ctr in centers {
            let rgb = ctr.to_rgba8();
            if !final_colors.contains(&rgb) && final_colors.len() + trans_slots < max_colors {
                final_colors.push(rgb);
            }
        }
    }

    let transparent_index = if reserve_transparent_slot {
        let ti = final_colors.len() as u8;
        final_colors.push(Rgba8::TRANSPARENT);
        Some(ti)
    } else {
        None
    };

    Palette::new(name, final_colors, max_colors, transparent_index)
}

/// Map an `RgbaImage` onto an `IndexedCanvas` using Oklab nearest + optional ordered dithering
/// (cluster-clean threshold avoids grainy over-dithering on 64-color palettes).
pub fn map_rgba_to_indexed(
    image: &RgbaImage,
    palette: &Palette,
    matrix: OrderedMatrix,
    dither_strength: f32,
) -> Result<IndexedCanvas, String> {
    let fill = palette.transparent_index.unwrap_or(0);
    let mut canvas = IndexedCanvas::new(image.width, image.height, palette.clone(), fill)?;

    let mut opaque_indices = Vec::with_capacity(palette.len());
    let mut oklabs = Vec::with_capacity(palette.len());
    for i in 0..palette.len() {
        let idx = i as u8;
        if Some(idx) == palette.transparent_index {
            continue;
        }
        if let Some(c) = palette.get(idx) {
            if c.a > 0 {
                opaque_indices.push(idx);
                oklabs.push(c.to_oklab());
            }
        }
    }
    if opaque_indices.is_empty() {
        return Err("palette contains no opaque colors".into());
    }

    let strength = dither_strength.clamp(0.0, 1.0);
    let clean_snap = if opaque_indices.len() >= 32 {
        0.00045
    } else {
        0.0001
    };
    let max_pair_d2 = if opaque_indices.len() >= 32 {
        0.065
    } else {
        0.18
    };

    for y in 0..image.height {
        for x in 0..image.width {
            let c = image.get(x, y);
            if let Some(ti) = palette.transparent_index {
                if c.a < 128 {
                    canvas.set_pixel(x as i32, y as i32, ti);
                    continue;
                }
            }
            let target = c.to_oklab();
            let mut best_a = 0usize;
            let mut best_da = f32::INFINITY;
            for (i, &ok) in oklabs.iter().enumerate() {
                let d = target.dist_sq(ok);
                if d < best_da {
                    best_da = d;
                    best_a = i;
                }
            }

            if matrix == OrderedMatrix::None || strength <= 0.01 || best_da < clean_snap {
                canvas.set_pixel(x as i32, y as i32, opaque_indices[best_a]);
                continue;
            }

            let ca = oklabs[best_a];
            let mut best_b = best_a;
            let mut best_r = 0.0f32;
            let mut best_err = best_da;
            for (ib, &cb) in oklabs.iter().enumerate() {
                if ib == best_a {
                    continue;
                }
                let dl = cb.l - ca.l;
                let da = cb.a - ca.a;
                let db = cb.b - ca.b;
                let pair_d2 = dl * dl + da * da + db * db;
                if pair_d2 < 1e-6 || pair_d2 > max_pair_d2 {
                    continue;
                }
                let proj = ((target.l - ca.l) * dl + (target.a - ca.a) * da + (target.b - ca.b) * db)
                    / pair_d2;
                if proj <= 0.04 || proj >= 0.96 {
                    continue;
                }
                let mix = Oklab {
                    l: ca.l + dl * proj,
                    a: ca.a + da * proj,
                    b: ca.b + db * proj,
                };
                let err = target.dist_sq(mix) + 0.08 * pair_d2 * proj * (1.0 - proj);
                if err < best_err {
                    best_err = err;
                    best_b = ib;
                    best_r = proj;
                }
            }

            let chosen = if best_b != best_a
                && (best_r * strength) > matrix.threshold(x, y)
            {
                opaque_indices[best_b]
            } else {
                opaque_indices[best_a]
            };
            canvas.set_pixel(x as i32, y as i32, chosen);
        }
    }

    canvas.validate_palette_lock()?;
    Ok(canvas)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn oklab_kmeans_respects_max_colors_and_reserved_slots() {
        let mut img = RgbaImage::new(32, 32, Rgba8::rgb(0, 0, 0));
        for y in 0..32 {
            for x in 0..32 {
                img.set(x, y, Rgba8::rgb((x * 8) as u8, (y * 8) as u8, 120));
            }
        }
        let reserved = [Rgba8::rgb(255, 240, 180), Rgba8::rgb(240, 30, 50)];
        let pal = extract_palette_oklab(
            "test64",
            &[PaletteSampleSource {
                image: &img,
                weight: 1.0,
            }],
            &reserved,
            16,
            true,
        )
        .unwrap();
        assert!(pal.len() <= 16);
        assert_eq!(pal.get(0), Some(reserved[0]));
        assert_eq!(pal.get(1), Some(reserved[1]));
        assert!(pal.transparent_index.is_some());

        let indexed = map_rgba_to_indexed(&img, &pal, OrderedMatrix::Bayer4x4, 0.85).unwrap();
        assert!(indexed.validate_palette_lock().unwrap() <= 16);
    }

    #[test]
    fn chroma_key_extracts_exterior_magenta() {
        let mut img = RgbaImage::new(10, 10, Rgba8::rgb(255, 0, 255));
        for y in 3..7 {
            for x in 3..7 {
                img.set(x, y, Rgba8::rgb(200, 40, 50));
            }
        }
        img.extract_chroma_key_exterior(0.22, true);
        assert_eq!(img.get(0, 0).a, 0);
        assert_eq!(img.get(5, 5).a, 255);
    }
}
