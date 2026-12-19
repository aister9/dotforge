use crate::canvas::IndexedCanvas;
use std::collections::VecDeque;

/// Bresenham integer-only line algorithm.
pub fn draw_line(canvas: &mut IndexedCanvas, mut x0: i32, mut y0: i32, x1: i32, y1: i32, color: u8) {
    let dx = (x1 - x0).abs();
    let sx = if x0 < x1 { 1 } else { -1 };
    let dy = -(y1 - y0).abs();
    let sy = if y0 < y1 { 1 } else { -1 };
    let mut err = dx + dy;

    loop {
        canvas.set_pixel(x0, y0, color);
        if x0 == x1 && y0 == y1 {
            break;
        }
        let e2 = 2 * err;
        if e2 >= dy {
            err += dy;
            x0 += sx;
        }
        if e2 <= dx {
            err += dx;
            y0 += sy;
        }
    }
}

/// Remove L-corner "doubles" from an ordered stroke path to produce pixel-perfect 1px lines.
pub fn filter_pixel_perfect(points: &[(i32, i32)]) -> Vec<(i32, i32)> {
    if points.len() <= 2 {
        return points.to_vec();
    }
    let mut out = Vec::with_capacity(points.len());
    out.push(points[0]);
    for i in 1..(points.len() - 1) {
        let (px, py) = *out.last().unwrap();
        let (cx, cy) = points[i];
        let (nx, ny) = points[i + 1];
        let is_l_corner = (nx - px).abs() == 1
            && (ny - py).abs() == 1
            && ((cx == px && cy == ny) || (cx == nx && cy == py));
        if !is_l_corner {
            out.push((cx, cy));
        }
    }
    out.push(*points.last().unwrap());
    out
}

pub fn fill_rect(canvas: &mut IndexedCanvas, x: i32, y: i32, w: i32, h: i32, color: u8) {
    for py in y..(y + h) {
        for px in x..(x + w) {
            canvas.set_pixel(px, py, color);
        }
    }
}

pub fn stroke_rect(canvas: &mut IndexedCanvas, x: i32, y: i32, w: i32, h: i32, color: u8) {
    if w <= 0 || h <= 0 {
        return;
    }
    draw_line(canvas, x, y, x + w - 1, y, color);
    draw_line(canvas, x, y + h - 1, x + w - 1, y + h - 1, color);
    draw_line(canvas, x, y, x, y + h - 1, color);
    draw_line(canvas, x + w - 1, y, x + w - 1, y + h - 1, color);
}

/// Midpoint circle outline algorithm (integer-only).
pub fn draw_circle(canvas: &mut IndexedCanvas, cx: i32, cy: i32, radius: i32, color: u8) {
    if radius < 0 {
        return;
    }
    let mut x = radius;
    let mut y = 0;
    let mut err = 1 - x;

    while x >= y {
        canvas.set_pixel(cx + x, cy + y, color);
        canvas.set_pixel(cx + y, cy + x, color);
        canvas.set_pixel(cx - y, cy + x, color);
        canvas.set_pixel(cx - x, cy + y, color);
        canvas.set_pixel(cx - x, cy - y, color);
        canvas.set_pixel(cx - y, cy - x, color);
        canvas.set_pixel(cx + y, cy - x, color);
        canvas.set_pixel(cx + x, cy - y, color);

        y += 1;
        if err < 0 {
            err += 2 * y + 1;
        } else {
            x -= 1;
            err += 2 * (y - x) + 1;
        }
    }
}

/// Filled circle evaluated strictly on integer pixel centers.
pub fn fill_circle(canvas: &mut IndexedCanvas, cx: i32, cy: i32, radius: i32, color: u8) {
    if radius < 0 {
        return;
    }
    let r2 = radius * radius;
    for dy in -radius..=radius {
        for dx in -radius..=radius {
            if dx * dx + dy * dy <= r2 {
                canvas.set_pixel(cx + dx, cy + dy, color);
            }
        }
    }
}

/// Scanline polygon fill (even-odd rule, integer scanlines).
pub fn fill_polygon(canvas: &mut IndexedCanvas, verts: &[(i32, i32)], color: u8) {
    if verts.len() < 3 {
        return;
    }
    let min_y = verts.iter().map(|v| v.1).min().unwrap().max(0);
    let max_y = verts
        .iter()
        .map(|v| v.1)
        .max()
        .unwrap()
        .min(canvas.height() as i32 - 1);

    let mut xs = Vec::new();
    for y in min_y..=max_y {
        xs.clear();
        let fy = y as f32 + 0.5;
        for i in 0..verts.len() {
            let (x0, y0) = verts[i];
            let (x1, y1) = verts[(i + 1) % verts.len()];
            let (fy0, fy1) = (y0 as f32 + 0.5, y1 as f32 + 0.5);
            if (fy0 <= fy && fy1 > fy) || (fy1 <= fy && fy0 > fy) {
                let t = (fy - fy0) / (fy1 - fy0);
                xs.push(x0 as f32 + t * (x1 - x0) as f32);
            }
        }
        xs.sort_by(|a, b| a.partial_cmp(b).unwrap_or(std::cmp::Ordering::Equal));
        for pair in xs.chunks_exact(2) {
            let x_start = pair[0].ceil() as i32;
            let x_end = pair[1].floor() as i32;
            for x in x_start..=x_end {
                canvas.set_pixel(x, y, color);
            }
        }
    }
}

/// 4-connected non-recursive flood fill.
pub fn flood_fill(canvas: &mut IndexedCanvas, start_x: i32, start_y: i32, fill_color: u8) {
    let Some(target) = canvas.get_pixel(start_x, start_y) else {
        return;
    };
    if target == fill_color {
        return;
    }
    let mut queue = VecDeque::new();
    queue.push_back((start_x, start_y));
    while let Some((x, y)) = queue.pop_front() {
        if canvas.get_pixel(x, y) != Some(target) {
            continue;
        }
        canvas.set_pixel(x, y, fill_color);
        queue.push_back((x + 1, y));
        queue.push_back((x - 1, y));
        queue.push_back((x, y + 1));
        queue.push_back((x, y - 1));
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::palette::Palette;

    #[test]
    fn pixel_perfect_removes_l_corners() {
        let stroke = vec![(0, 0), (1, 0), (1, 1), (2, 1), (2, 2)];
        let clean = filter_pixel_perfect(&stroke);
        assert_eq!(clean, vec![(0, 0), (1, 1), (2, 2)]);
    }

    #[test]
    fn bresenham_draws_endpoints() {
        let mut c = IndexedCanvas::new(10, 10, Palette::gameboy_4(), 0).unwrap();
        draw_line(&mut c, 1, 1, 8, 5, 3);
        assert_eq!(c.get_pixel(1, 1), Some(3));
        assert_eq!(c.get_pixel(8, 5), Some(3));
    }
}
