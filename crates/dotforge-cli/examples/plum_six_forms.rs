use dotforge_core::{
    color::Rgba8,
    complement::ChromaticAberration,
    dither::OrderedMatrix,
    export::{save_indexed_png, save_upscaled_png},
    lighting::{apply_emissive_bloom, apply_point_light, LightBlendMode, PointLightSpec},
    raster::{draw_line, fill_circle, fill_polygon, fill_rect},
    validate::{validate_gif_file, validate_png_file},
    warp::render_wet_floor_reflection_masked,
    anim::save_frames_gif,
    IndexedCanvas, Palette,
};
use serde_json::json;
use std::f32::consts::{PI, TAU};
use std::fs;
use std::path::Path;

const OUT_DIR: &str = "output/plum_six_forms";
const MAX_COLORS: usize = 64;
const W: u32 = 192;
const H: u32 = 120;
const BAR: i32 = 8;
const FLOOR_Y: i32 = 94;
const B64_ALPH: &[u8; 64] = b"0123456789ABCDEFGHIJKLMNOPQRSTUVWXYZabcdefghijklmnopqrstuvwxyz-_";

#[inline]
fn hash_u32(mut x: u32) -> u32 {
    x ^= x >> 16; x = x.wrapping_mul(0x7feb_352d); x ^= x >> 15; x = x.wrapping_mul(0x846c_a68b); x ^= x >> 16; x
}

#[inline]
fn hash2(x: i32, y: i32, seed: u32) -> f32 {
    let h = hash_u32((x as u32).wrapping_mul(374_761_393).wrapping_add((y as u32).wrapping_mul(668_265_263)).wrapping_add(seed.wrapping_mul(2_246_822_519)));
    (h & 0x00ff_ffff) as f32 / 16_777_215.0
}

#[inline]
fn smooth_noise(x: f32, y: f32, seed: u32) -> f32 {
    let (ix, iy) = (x.floor() as i32, y.floor() as i32);
    let (fx, fy) = (x - ix as f32, y - iy as f32);
    let (ux, uy) = (fx * fx * (3.0 - 2.0 * fx), fy * fy * (3.0 - 2.0 * fy));
    let (a, b, c, d) = (hash2(ix, iy, seed), hash2(ix + 1, iy, seed), hash2(ix, iy + 1, seed), hash2(ix + 1, iy + 1, seed));
    (a + (b - a) * ux) + ((c + (d - c) * ux) - (a + (b - a) * ux)) * uy
}

#[inline]
fn fbm2(x: f32, y: f32, seed: u32) -> f32 {
    smooth_noise(x, y, seed) * 0.60 + smooth_noise(x * 2.07 + 4.9, y * 2.03 - 3.1, seed + 17) * 0.28 + smooth_noise(x * 4.11 - 1.9, y * 4.07 + 6.3, seed + 41) * 0.12
}

#[inline]
fn lerp(a: f32, b: f32, t: f32) -> f32 { a + (b - a) * t }

#[inline]
fn bayer8(x: i32, y: i32) -> f32 {
    OrderedMatrix::Bayer8x8.threshold(x.rem_euclid(8) as u32, y.rem_euclid(8) as u32)
}

#[inline]
fn srgb_to_lin(c: u8) -> f32 {
    let v = c as f32 / 255.0;
    if v <= 0.04045 { v / 12.92 } else { ((v + 0.055) / 1.055).powf(2.4) }
}

#[inline]
fn lin_to_srgb(v: f32) -> u8 {
    let c = v.clamp(0.0, 1.0);
    let s = if c <= 0.0031308 { c * 12.92 } else { 1.055 * c.powf(1.0 / 2.4) - 0.055 };
    (s * 255.0).round().clamp(0.0, 255.0) as u8
}

fn build_lut_add(pal: &Palette, strength: f32) -> Vec<u8> {
    let n = pal.len();
    let mut lut = vec![0u8; 64 * 64];
    for bg in 0..n {
        let cb = pal.colors()[bg];
        let (br, bg_g, bb) = (srgb_to_lin(cb.r), srgb_to_lin(cb.g), srgb_to_lin(cb.b));
        for fx in 0..n {
            if fx == 0 { lut[bg * 64 + fx] = bg as u8; continue; }
            let cf = pal.colors()[fx];
            let t = Rgba8::rgb(
                lin_to_srgb(br + srgb_to_lin(cf.r) * strength),
                lin_to_srgb(bg_g + srgb_to_lin(cf.g) * strength),
                lin_to_srgb(bb + srgb_to_lin(cf.b) * strength),
            );
            lut[bg * 64 + fx] = pal.nearest_opaque(t);
        }
    }
    lut
}

fn composite_opaque(dst: &mut IndexedCanvas, src: &IndexedCanvas, tr: u8) {
    for (d, &s) in dst.pixels_mut().iter_mut().zip(src.pixels().iter()) {
        if s != tr { *d = s; }
    }
}

fn composite_lut(dst: &mut IndexedCanvas, fx: &IndexedCanvas, lut: &[u8], tr: u8) {
    for (d, &f) in dst.pixels_mut().iter_mut().zip(fx.pixels().iter()) {
        if f != tr { *d = lut[(*d as usize) * 64 + (f as usize)]; }
    }
}

fn make_pal64(name: &str, hexes: &[&str; 64], tr: Option<u8>) -> Result<Palette, String> {
    Palette::from_hex(name, hexes, MAX_COLORS, tr)
}

fn pal_hex(pal: &Palette) -> Vec<String> {
    pal.colors().iter().map(|c| if c.a == 0 { "transparent".into() } else { format!("#{:02x}{:02x}{:02x}", c.r, c.g, c.b) }).collect()
}

fn encode_rle64(pixels: &[u8]) -> String {
    let mut out = String::with_capacity(pixels.len() / 2);
    let mut i = 0;
    while i < pixels.len() {
        let v = pixels[i].min(63);
        let mut run = 1usize;
        while i + run < pixels.len() && pixels[i + run].min(63) == v { run += 1; }
        if !out.is_empty() { out.push(','); }
        out.push(B64_ALPH[v as usize] as char);
        if run > 1 { out.push_str(&run.to_string()); }
        i += run;
    }
    out
}

fn swap_clone(src: &IndexedCanvas, pal: &Palette) -> Result<IndexedCanvas, String> {
    let mut out = IndexedCanvas::new(src.width(), src.height(), pal.clone(), 0)?;
    out.pixels_mut().copy_from_slice(src.pixels());
    Ok(out)
}

fn save_sheet(frames: &[IndexedCanvas], cols: u32, pal: &Palette, p1: &str, p2: &str) -> Result<(), String> {
    let rows = (frames.len() as u32).div_ceil(cols);
    let mut sheet = IndexedCanvas::new(W * cols, H * rows, pal.clone(), 0)?;
    for (i, f) in frames.iter().enumerate() {
        let ox = (i as u32 % cols) * W;
        let oy = (i as u32 / cols) * H;
        for y in 0..H as i32 {
            for x in 0..W as i32 {
                if let Some(p) = f.get_pixel(x, y) { sheet.set_pixel(ox as i32 + x, oy as i32 + y, p); }
            }
        }
    }
    save_indexed_png(&sheet, p1)?;
    save_upscaled_png(&sheet, p2, 2)?;
    Ok(())
}

fn apply_sel_out_dust(canvas: &mut IndexedCanvas, outline_idx: u8) {
    let (w, h) = (canvas.width() as i32, canvas.height() as i32);
    let src = canvas.pixels().to_vec();
    let at = |x: i32, y: i32| if x < 0 || y < 0 || x >= w || y >= h { 0 } else { src[(y * w + x) as usize] };
    for y in 0..h {
        for x in 0..w {
            if at(x, y) != 0 { continue; }
            if [at(x - 1, y), at(x + 1, y), at(x, y - 1), at(x, y + 1)].iter().any(|&v| (48..=52).contains(&v)) {
                canvas.set_pixel(x, y, outline_idx);
            }
        }
    }
}

fn draw_tapered_ribbon(canvas: &mut IndexedCanvas, nodes: &[(f32, f32, f32)], color: u8) {
    if nodes.len() < 2 { return; }
    let n = nodes.len();
    let mut lp = Vec::with_capacity(n);
    let mut rp = Vec::with_capacity(n);
    for i in 0..n {
        let (ax, ay, _) = nodes[i.saturating_sub(1)];
        let (bx, by, _) = nodes[(i + 1).min(n - 1)];
        let (dx, dy) = (bx - ax, by - ay);
        let len = (dx * dx + dy * dy).sqrt().max(1e-4);
        let (nx, ny) = (-dy / len, dx / len);
        let (px, py, hw) = nodes[i];
        lp.push((px + nx * hw, py + ny * hw));
        rp.push((px - nx * hw, py - ny * hw));
    }
    for i in 0..(n - 1) {
        if nodes[i].2.max(nodes[i + 1].2) < 0.55 {
            draw_line(canvas, nodes[i].0.round() as i32, nodes[i].1.round() as i32, nodes[i + 1].0.round() as i32, nodes[i + 1].1.round() as i32, color);
        } else {
            fill_polygon(canvas, &[
                (lp[i].0.round() as i32, lp[i].1.round() as i32),
                (lp[i + 1].0.round() as i32, lp[i + 1].1.round() as i32),
                (rp[i + 1].0.round() as i32, rp[i + 1].1.round() as i32),
                (rp[i].0.round() as i32, rp[i].1.round() as i32),
            ], color);
        }
    }
}

#[allow(clippy::too_many_arguments)]
fn draw_crescent_arc(canvas: &mut IndexedCanvas, cx: f32, cy: f32, rx: f32, ry: f32, rot: f32, a0: f32, a1: f32, max_hw: f32, peak_pos: f32, scan: Option<i32>, color: u8) {
    let steps = (((rx.max(ry)) * (a1 - a0).abs()).ceil() as usize).clamp(16, 90);
    let (cr, sr) = (rot.cos(), rot.sin());
    let mut nodes = Vec::with_capacity(steps + 1);
    for i in 0..=steps {
        let t = i as f32 / steps as f32;
        let a = lerp(a0, a1, t);
        let w = if t < peak_pos { (t / peak_pos.max(0.05)).max(0.0).powf(0.85) } else { ((1.0 - t) / (1.0 - peak_pos).max(0.05)).max(0.0).powf(0.55) };
        let (lx, ly) = (a.cos() * rx, a.sin() * ry);
        nodes.push((cx + lx * cr - ly * sr, cy + lx * sr + ly * cr, max_hw * w));
    }
    if let Some(stride) = scan {
        let mut tmp = IndexedCanvas::new(W, H, canvas.palette().clone(), 0).expect("arc tmp");
        draw_tapered_ribbon(&mut tmp, &nodes, color);
        for y in 0..H as i32 {
            if y % stride == 0 { continue; }
            for x in 0..W as i32 {
                if let Some(p) = tmp.get_pixel(x, y) { if p != 0 { canvas.set_pixel(x, y, p); } }
            }
        }
    } else {
        draw_tapered_ribbon(canvas, &nodes, color);
    }
}

fn draw_needle(canvas: &mut IndexedCanvas, x0: f32, y0: f32, x1: f32, y1: f32, hw: f32, rim: u8, core: u8) {
    let (mx, my) = ((x0 + x1) * 0.5, (y0 + y1) * 0.5);
    draw_tapered_ribbon(canvas, &[(x0, y0, 0.15), (lerp(x0, mx, 0.5), lerp(y0, my, 0.5), hw * 0.72 + 0.9), (mx, my, hw + 1.2), (lerp(mx, x1, 0.5), lerp(my, y1, 0.5), hw * 0.72 + 0.9), (x1, y1, 0.15)], rim);
    draw_tapered_ribbon(canvas, &[(x0, y0, 0.1), (mx, my, hw), (x1, y1, 0.1)], core);
}

fn draw_streak(canvas: &mut IndexedCanvas, x0: f32, y0: f32, x1: f32, y1: f32, w0: f32, w1: f32, col: u8) {
    let (dx, dy) = (x1 - x0, y1 - y0);
    let len = (dx * dx + dy * dy).sqrt();
    if len < 0.4 { return; }
    let (px, py) = (-dy / len, dx / len);
    fill_polygon(canvas, &[
        ((x0 + px * w0).round() as i32, (y0 + py * w0).round() as i32),
        ((x1 + px * w1).round() as i32, (y1 + py * w1).round() as i32),
        ((x1 - px * w1).round() as i32, (y1 - py * w1).round() as i32),
        ((x0 - px * w0).round() as i32, (y0 - py * w0).round() as i32),
    ], col);
}

fn draw_spike(canvas: &mut IndexedCanvas, ox: f32, oy: f32, ang: f32, len: f32, hw: f32, back: f32, col: u8) {
    let (ca, sa) = (ang.cos(), ang.sin());
    let (px, py) = (-sa, ca);
    fill_polygon(canvas, &[
        ((ox + ca * len).round() as i32, (oy + sa * len).round() as i32),
        ((ox + px * hw).round() as i32, (oy + py * hw).round() as i32),
        ((ox - ca * back).round() as i32, (oy - sa * back).round() as i32),
        ((ox - px * hw).round() as i32, (oy - py * hw).round() as i32),
    ], col);
}

#[allow(clippy::too_many_arguments)]
fn draw_star(canvas: &mut IndexedCanvas, cx: i32, cy: i32, arm: i32, diag: i32, core: u8, rim: u8, glow: Option<u8>) {
    if let Some(g) = glow {
        if diag >= 1 { draw_line(canvas, cx - diag, cy - diag, cx + diag, cy + diag, g); draw_line(canvas, cx - diag, cy + diag, cx + diag, cy - diag, g); }
    }
    if arm >= 1 { draw_line(canvas, cx - arm, cy, cx + arm, cy, rim); draw_line(canvas, cx, cy - arm, cx, cy + arm, rim); }
    if arm >= 4 {
        draw_spike(canvas, cx as f32, cy as f32, 0.0, arm as f32 * 0.65, 1.2, arm as f32 * 0.65, core);
        draw_spike(canvas, cx as f32, cy as f32, PI * 0.5, arm as f32 * 0.65, 1.2, arm as f32 * 0.65, core);
    }
    canvas.set_pixel(cx, cy, core);
}

#[allow(clippy::too_many_arguments)]
fn draw_blossom(canvas: &mut IndexedCanvas, cx: f32, cy: f32, radius: f32, rot: f32, outer: u8, inner: u8, core: u8, tip: u8) {
    if radius < 1.8 {
        canvas.set_pixel(cx.round() as i32, cy.round() as i32, inner);
        if radius > 1.1 { canvas.set_pixel(cx.round() as i32 + 1, cy.round() as i32, outer); }
        return;
    }
    for k in 0..5 {
        let a = rot + (k as f32) * (TAU / 5.0);
        let pr = radius * 0.58;
        let prd = (radius * 0.44).max(1.0);
        fill_circle(canvas, (cx + a.cos() * pr).round() as i32, (cy + a.sin() * pr).round() as i32, prd.round() as i32, outer);
        if radius >= 3.0 {
            fill_circle(canvas, (cx + a.cos() * pr * 0.85).round() as i32, (cy + a.sin() * pr * 0.85).round() as i32, (prd * 0.6).round().max(1.0) as i32, inner);
            canvas.set_pixel((cx + a.cos() * radius * 0.88).round() as i32, (cy + a.sin() * radius * 0.88).round() as i32, tip);
        }
    }
    canvas.set_pixel(cx.round() as i32, cy.round() as i32, core);
}

fn draw_petal(canvas: &mut IndexedCanvas, cx: f32, cy: f32, ang: f32, len: f32, col: u8, hi: u8) {
    let (ca, sa) = (ang.cos(), ang.sin());
    let (px, py) = (-sa, ca);
    let hw = (len * 0.42).max(0.55);
    fill_polygon(canvas, &[
        ((cx + ca * len).round() as i32, (cy + sa * len).round() as i32),
        ((cx + px * hw).round() as i32, (cy + py * hw).round() as i32),
        ((cx - ca * len * 0.65).round() as i32, (cy - sa * len * 0.65).round() as i32),
        ((cx - px * hw * 0.6).round() as i32, (cy - py * hw * 0.6).round() as i32),
    ], col);
    canvas.set_pixel((cx + ca * len * 0.6).round() as i32, (cy + sa * len * 0.6).round() as i32, hi);
}

fn paint_dust(canvas: &mut IndexedCanvas, base_x: f32, base_y: f32, width: f32, height: f32, dir: f32, fade: f32) {
    if width < 2.0 || height < 1.5 || fade >= 1.0 { return; }
    let lobes = [
        (0.0, -height * 0.36, width * 0.36, height * 0.48),
        (dir * width * 0.25, -height * 0.26, width * 0.30, height * 0.35),
        (dir * width * 0.48, -height * 0.14, width * 0.22, height * 0.22),
        (-dir * width * 0.18, -height * 0.20, width * 0.24, height * 0.26),
    ];
    for y in (base_y - height - 1.0).floor() as i32..=base_y.round() as i32 {
        for x in (base_x - width).floor() as i32..=(base_x + width).ceil() as i32 {
            let (fx, fy) = (x as f32, y as f32);
            if !lobes.iter().any(|&(ox, oy, rx, ry)| ((fx - (base_x + ox)) / rx).powi(2) + ((fy - (base_y + oy)) / ry).powi(2) <= 1.0) { continue; }
            if fade > 0.25 && fbm2(fx * 0.22, fy * 0.26, 613) < fade * 0.65 { continue; }
            let lum = (1.0 - ((fy - (base_y - height)) / height).clamp(0.0, 1.0)) * 0.72 + 0.22 - fade * 0.32;
            canvas.set_pixel(x, y, if lum > 0.60 { 52 } else if lum > 0.36 { 51 } else if lum > 0.15 { 50 } else { 49 });
        }
    }
}

// Shared 64-color Mount Hua palettes (Crimson / Frost / Gold)
const P_CRIMSON: [&str; 64] = [
    "#05050d", "#070914", "#0b1021", "#121a33", "#1b2647", "#26335c", "#354570", "#4d5f8a",
    "#7385ad", "#b2c2e0", "#e8f0ff",
    "#110f17", "#1c1824", "#292333", "#3c3445", "#54495e", "#73657d",
    "#ffffff", "#fff0f5", "#ffc4d8", "#ff80ab", "#ff3b74", "#e81a54", "#b80e3e", "#820a2e",
    "#50071e", "#2b0412",
    "#e6fffd", "#94f5ed", "#42d9d4", "#1ba6b3", "#16758f", "#174d6b", "#16304f", "#2b3b73",
    "#fffbe0", "#ffe680", "#ffbd38", "#e0871d", "#9e5311", "#5e2d0a",
    "#0c0e17", "#1c2236", "#39445e", "#8c9cb8", "#d8e2f0", "#f2d3c4",
    "#110c17", "#272233", "#3f384d", "#625873", "#8e82a3", "#c9bfd6",
    "#1d1221", "#2e1628", "#471e36", "#662844", "#8a3352", "#b34465", "#331a2c",
    "#030206", "#d90d3c", "#a3082d", "#1c040b",
];

const P_FROST: [&str; 64] = [
    "#04060d", "#050914", "#091124", "#0f1c38", "#172a4f", "#213a69", "#2f4e82", "#45689c",
    "#688bb8", "#a8c7e6", "#ebf6ff",
    "#0d111a", "#161d2b", "#212c3d", "#314057", "#465975", "#627896",
    "#ffffff", "#f0fcff", "#b8f2ff", "#66dcff", "#24beff", "#1291eb", "#0e64bd", "#0c428a",
    "#0a2857", "#071733",
    "#fff0f8", "#ffc2e6", "#ff78c4", "#e03898", "#ad1d72", "#781252", "#4d0e3b", "#3a1e59",
    "#fffbe8", "#ffe89e", "#ffd15c", "#e09d28", "#9c6216", "#5c340b",
    "#0a0f1a", "#182438", "#324663", "#829ec2", "#d8eaf7", "#f2d8cc",
    "#0c101a", "#222938", "#384359", "#596882", "#8395b0", "#c2d0e0",
    "#111c2b", "#182a42", "#223b5c", "#2e4f78", "#3d6896", "#5285b5", "#1c2c45",
    "#020408", "#0c82e6", "#0857a8", "#051426",
];

const P_GOLD: [&str; 64] = [
    "#080605", "#0c0a08", "#14110f", "#1f1a16", "#2e261f", "#40352b", "#57493a", "#75634e",
    "#9c8568", "#cfb997", "#fff5db",
    "#120e0b", "#1f1914", "#2e251e", "#42362c", "#5c4c3e", "#7a6654",
    "#ffffff", "#fff9e0", "#ffe596", "#ffc845", "#ff9d1c", "#eb720c", "#bd4d08", "#852d06",
    "#521905", "#2e0d03",
    "#f2ecff", "#d4bfff", "#a680ff", "#7845e8", "#5426b8", "#381880", "#220f52", "#3a1e4d",
    "#ffffff", "#fff2b3", "#ffd95c", "#f0a224", "#b06512", "#693409",
    "#0f0c0a", "#241d18", "#453a30", "#998773", "#e6d8c5", "#f2d3be",
    "#120d0a", "#29221d", "#423830", "#66584b", "#94816f", "#cfc0ae",
    "#241910", "#382414", "#543318", "#75451d", "#995922", "#bf732c", "#332216",
    "#040302", "#d97a0d", "#9e5107", "#1f0e02",
];

fn build_bg(pal: &Palette) -> Result<IndexedCanvas, String> {
    let mut bg = IndexedCanvas::new(W, H, pal.clone(), 1)?;
    for y in BAR..FLOOR_Y {
        let t = (y - BAR) as f32 / (FLOOR_Y - BAR) as f32;
        for x in 0..W as i32 {
            bg.set_pixel(x, y, (1.0 + t * 2.5 + (bayer8(x, y) - 0.5) * 0.4).round().clamp(1.0, 4.0) as u8);
        }
    }
    // Moon upper-left (protected from lighting & aberration!)
    let (mx, my, mr) = (36, 30, 11.5f32);
    for y in (my - 14)..=(my + 14) {
        for x in (mx - 14)..=(mx + 14) {
            let d = (((x - mx) as f32).powi(2) + ((y - my) as f32).powi(2)).sqrt();
            if d <= mr - 1.0 { bg.set_pixel(x, y, if fbm2(x as f32 * 0.16, y as f32 * 0.16, 101) > 0.58 { 9 } else { 10 }); }
            else if d <= mr { bg.set_pixel(x, y, 9); }
        }
    }
    for x in 0..W as i32 {
        let r = (76.0 - (x as f32 * 0.04).sin() * 8.0 - fbm2(x as f32 * 0.035, 1.0, 202) * 11.0).round() as i32;
        for y in r.max(BAR)..FLOOR_Y { bg.set_pixel(x, y, if y == r { 3 } else { 2 }); }
    }
    // Delicate plum branch framing upper-right
    draw_tapered_ribbon(&mut bg, &[(191.0, 44.0, 3.4), (174.0, 22.0, 2.2), (146.0, 17.0, 1.2), (124.0, 20.0, 0.4)], 12);
    for &(bx, by) in &[(172, 20), (158, 16), (142, 18), (128, 20)] {
        bg.set_pixel(bx, by, 20); bg.set_pixel(bx + 1, by, 19); bg.set_pixel(bx, by - 1, 19);
    }
    for y in FLOOR_Y..(H as i32 - BAR) {
        for x in 0..W as i32 {
            let seam = y == FLOOR_Y || ((x + (y - FLOOR_Y) * 2) % 36 == 0);
            bg.set_pixel(x, y, if y == FLOOR_Y { 6 } else if seam { 1 } else { 2 });
        }
    }
    Ok(bg)
}

fn draw_master(canvas: &mut IndexedCanvas, cx: i32, fy: i32, pose: usize, flip: bool, mono: Option<(u8, u8, u8)>, scan: Option<i32>) {
    let mut tmp = IndexedCanvas::new(W, H, canvas.palette().clone(), 0).expect("master");
    let dir = if flip { -1 } else { 1 };
    let (c_dark, _c_mid, c_robe, c_white, c_sash, c_skin) = match mono {
        None => (41, 42, 43, 44, 22, 45),
        Some((hi, mid, lo)) => (lo, mid, hi, hi, hi, mid),
    };
    let lean = match pose { 0 => -2, 1 => 9, 2 => 7, 3 => 2, _ => -3 } * dir;
    let crouch = match pose { 0 => 4, 1 => 7, 2 => 6, 3 => 2, _ => 3 };
    let (hx, hy) = (cx + lean, fy - 27 + crouch);
    let (wx, wy) = (cx, fy - 12 + crouch / 2);

    draw_tapered_ribbon(&mut tmp, &[
        ((hx - 3 * dir) as f32, hy as f32, 1.3),
        ((cx - 12 * dir) as f32, (hy + 2) as f32, 1.7),
        ((cx - 24 * dir) as f32, (hy + 4) as f32, 0.5),
    ], c_sash);
    let (bx, fx) = (cx - 7 * dir, cx + 8 * dir);
    fill_polygon(&mut tmp, &[(wx - 5, wy), (wx + 5, wy), (fx + 3 * dir, fy - 1), (bx - 3 * dir, fy - 1)], c_dark);
    fill_rect(&mut tmp, bx - 2, fy - 2, 4, 2, c_robe);
    fill_rect(&mut tmp, fx - 2, fy - 2, 4, 2, c_white);
    fill_polygon(&mut tmp, &[(hx - 4, hy + 4), (hx + 4, hy + 4), (wx + 5, wy), (wx - 5, wy)], c_white);
    fill_rect(&mut tmp, wx - 5, wy - 1, 10, 2, c_sash);
    fill_circle(&mut tmp, hx, hy, 4, c_dark);
    fill_rect(&mut tmp, if flip { hx - 3 } else { hx + 1 }, hy - 1, 3, 2, c_skin);
    draw_streak(&mut tmp, (hx - 2 * dir) as f32, (hy - 3) as f32, (hx - 10 * dir) as f32, (hy + 1) as f32, 2.0, 0.5, c_dark);
    draw_line(&mut tmp, hx - 4, hy - 2, hx + 4, hy - 2, c_sash);
    if mono.is_none() {
        let ex = hx + 2 * dir;
        let ey = hy + 5;
        let (tx, ty) = match pose { 0 => (wx - 16 * dir, wy + 2), 1 => (ex + 22 * dir, ey - 10), 2 => (ex + 22 * dir, ey + 2), 3 => (ex + 10 * dir, ey - 18), _ => (ex - 16 * dir, ey - 12) };
        draw_streak(&mut tmp, ex as f32, ey as f32, tx as f32, ty as f32, 0.9, 0.3, 17);
    }
    for y in 0..H as i32 {
        if let Some(st) = scan { if y % st == 0 { continue; } }
        for x in 0..W as i32 {
            if let Some(p) = tmp.get_pixel(x, y) { if p != 0 { canvas.set_pixel(x, y, p); } }
        }
    }
}

/// Render frame `i` (`0..12`) of sword form `form` (`0..6`).
fn render_form_frame(bg: &IndexedCanvas, pal: &Palette, sp_pal: &Palette, lut: &[u8], form: usize, i: usize) -> Result<IndexedCanvas, String> {
    let mut c = bg.clone();
    let mut glow = IndexedCanvas::new(W, H, sp_pal.clone(), 0)?;
    let mut vfx = IndexedCanvas::new(W, H, sp_pal.clone(), 0)?;

    // Ambient gentle falling petals unifying all 6 forms
    for k in 0..6 {
        let px = (hash2(k, form as i32, 55) * W as f32 - i as f32 * 3.5).rem_euclid(W as f32);
        let py = BAR as f32 + (hash2(k, form as i32 + 10, 55) * 76.0 + i as f32 * 2.8).rem_euclid((FLOOR_Y - BAR) as f32);
        draw_petal(&mut vfx, px, py, i as f32 * 0.35 + k as f32, 2.0, 20, 18);
    }

    let (mx, pose, flip, lx, ly, li, use_chroma, cutin): (i32, usize, bool, f32, f32, f32, bool, bool) = match form {
        // ── 1식 · 매화교차 (Cross-X -> Rising Diagonal Blossom Slash) ──────
        0 => {
            if i == 1 { draw_star(&mut vfx, 76, 62, 8, 4, 35, 36, Some(28)); }
            if i >= 2 && i <= 6 {
                let hw = if i <= 4 { 2.0 } else { 0.9 };
                draw_needle(&mut glow, 62.0, 42.0, 128.0, 74.0, hw + 1.4, 29, 21);
                draw_needle(&mut vfx, 62.0, 42.0, 128.0, 74.0, hw, 21, if i <= 4 { 17 } else { 19 });
                draw_needle(&mut vfx, 64.0, 76.0, 124.0, 38.0, hw, 21, if i <= 4 { 17 } else { 19 });
                draw_blossom(&mut vfx, 95.0, 58.0, if i <= 4 { 5.2 } else { 4.2 }, i as f32 * 0.16, 21, 18, 36, 17);
            }
            if i >= 4 && i <= 10 {
                let bt = (i - 4) as f32;
                let scan = if i >= 8 { Some(2) } else { None };
                let hw = match i { 4 => 4.2, 5 => 6.4, 6 => 5.6, 7 => 4.2, 8 => 2.6, _ => 1.4 };
                draw_crescent_arc(&mut glow, 108.0, 62.0, 66.0, 32.0, -0.58, -1.6, 0.35, hw + 3.0, 0.72, Some(2), 29);
                draw_crescent_arc(&mut vfx, 108.0, 62.0, 66.0, 32.0, -0.58, -1.5, 0.3, hw, 0.76, scan, 21);
                draw_crescent_arc(&mut vfx, 108.0, 62.0, 66.0, 32.0, -0.58, -1.3, 0.25, hw * 0.55, 0.78, scan, 17);
                for k in 0..6 {
                    let t = k as f32 / 5.0;
                    let bx = lerp(64.0, 150.0, t) + (k as f32 * 1.4).sin() * bt * 0.9;
                    let by = lerp(78.0, 30.0, t) - bt * 0.8 + bt * bt * 0.12;
                    draw_blossom(&mut vfx, bx, by, (4.8 - bt * 0.45).max(1.5), k as f32 + bt * 0.2, 21, 19, 36, 17);
                }
                paint_dust(&mut vfx, 68.0 - bt * 2.0, FLOOR_Y as f32 - 1.0, 16.0, (9.0 - bt * 0.8).max(2.0), -1.0, bt * 0.14);
            }
            if i >= 4 && i <= 7 { draw_master(&mut glow, 72, FLOOR_Y, 1, false, Some((29, 30, 31)), Some(2)); }
            (if i < 4 { 66 } else { 96 }, if i < 3 { 0 } else if i < 9 { 2 } else { 3 }, false, 106.0, 56.0, if i >= 4 && i <= 7 { 0.45 } else { 0.18 }, i == 5 || i == 6, false)
        }
        // ── 2식 · 낙매우 (Triple Plunging Thrusts -> Diagonal Sweep) ────────
        1 => {
            let spears: [(f32, f32, f32, f32, usize); 3] = [
                (82.0, 18.0, 68.0, FLOOR_Y as f32 - 4.0, 1),
                (118.0, 16.0, 102.0, FLOOR_Y as f32 - 2.0, 3),
                (152.0, 20.0, 134.0, FLOOR_Y as f32 - 4.0, 4),
            ];
            for &(x0, y0, x1, y1, sf) in &spears {
                if i >= sf && i <= sf + 4 {
                    let age = (i - sf) as f32;
                    let hw = (2.1 - age * 0.35).max(0.6);
                    draw_needle(&mut glow, x0, y0, x1, y1, hw + 1.4, 29, 21);
                    draw_needle(&mut vfx, x0, y0, x1, y1, hw, 21, 17);
                    draw_blossom(&mut vfx, x1, y1 - 3.0, (5.2 - age * 0.6).max(1.8), age * 0.3, 21, 18, 36, 17);
                    paint_dust(&mut vfx, x1, FLOOR_Y as f32 - 1.0, 12.0 + age * 2.0, (8.0 - age).max(1.5), -1.0, age * 0.22);
                    if age < 1.5 { draw_star(&mut vfx, x1 as i32, y1 as i32 - 2, 9, 4, 17, 20, Some(28)); }
                }
            }
            if i >= 6 && i <= 10 {
                let bt = (i - 6) as f32;
                let scan = if i >= 9 { Some(2) } else { None };
                draw_crescent_arc(&mut glow, 108.0, 64.0, 62.0, 29.0, -0.58, -1.65, 0.25, 6.0 - bt * 0.8, 0.76, Some(2), 29);
                draw_crescent_arc(&mut vfx, 108.0, 64.0, 60.0, 27.0, -0.58, -1.55, 0.2, 5.0 - bt * 0.8, 0.78, scan, 21);
                draw_crescent_arc(&mut vfx, 108.0, 64.0, 60.0, 27.0, -0.58, -1.35, 0.15, (2.4 - bt * 0.4).max(0.6), 0.80, None, 17);
                for k in 0..6 {
                    let t = k as f32 / 5.0;
                    draw_blossom(&mut vfx, lerp(148.0, 74.0, t), lerp(24.0, 80.0, t) + bt * 0.8, (4.4 - bt * 0.4).max(1.4), k as f32 + bt * 0.2, 21, 19, 36, 17);
                }
            }
            (if i < 6 { 128 } else { 88 }, if i < 5 { 3 } else { 2 }, true, 108.0, 62.0, if i >= 3 && i <= 8 { 0.42 } else { 0.16 }, i == 7, false)
        }
        // ── 3식 · 매화월호 (Swirling Crescent Boomerang Ring) ──────────────
        2 => {
            if i >= 2 && i <= 10 {
                let p = (i - 2) as f32 / 8.0;
                let scan = if i >= 8 { Some(2) } else { None };
                let (cx, cy) = (106.0, 58.0);
                let a0 = lerp(-2.9, -1.4, p);
                let a1 = lerp(-0.5, 2.7, (p * 1.4).min(1.0));
                let hw = match i { 2 => 3.0, 3 => 5.5, 4..=6 => 7.6, 7 => 5.6, 8 => 3.6, _ => 1.8 };
                draw_crescent_arc(&mut glow, cx, cy, 48.0, 30.0, -0.1, a0 - 0.15, a1 + 0.1, hw + 3.0, 0.72, Some(2), 29);
                draw_crescent_arc(&mut vfx, cx, cy, 46.0, 28.0, -0.1, a0, a1, hw, 0.76, scan, 21);
                draw_crescent_arc(&mut vfx, cx, cy, 46.0, 28.0, -0.1, a0 + 0.15, a1 - 0.04, hw * 0.56, 0.78, scan, 19);
                if i <= 7 { draw_crescent_arc(&mut vfx, cx, cy, 46.0, 28.0, -0.1, a0 + 0.3, a1 - 0.02, hw * 0.28, 0.80, None, 17); }
                if i >= 6 { draw_crescent_arc(&mut vfx, cx + 2.0, cy + 2.0, 41.0, 24.0, 0.12, a0 + 0.2, a1 - 0.1, hw * 0.32, 0.70, Some(2), 28); }
                for k in 0..7 {
                    let a = lerp(a0, a1, k as f32 / 6.0);
                    let r = (if k % 2 == 0 { 4.8 } else { 3.5 }) * (1.0 - p * 0.45);
                    draw_blossom(&mut vfx, cx + a.cos() * 44.0, cy + a.sin() * 27.0, r, a + p * 2.0, 21, 18, 36, 17);
                }
                if i == 4 || i == 5 { draw_star(&mut vfx, (cx + a1.cos() * 46.0) as i32, (cy + a1.sin() * 28.0) as i32, 10, 5, 17, 20, Some(28)); }
            }
            (92, if i < 3 { 4 } else { 2 }, false, 106.0, 58.0, if i >= 4 && i <= 7 { 0.46 } else { 0.18 }, i == 5, false)
        }
        // ── 4식 · 일문자 섬광 (Horizontal Blink Pierce + Holo Ghosts) ──────
        3 => {
            let (rx, ghosts) = match i {
                0 | 1 => (38, vec![]),
                2 => (76, vec![(40, 1, (29, 30, 31))]),
                3 => (122, vec![(54, 1, (31, 32, 33)), (86, 1, (28, 29, 30))]),
                4..=8 => (154, vec![(68, 1, (32, 33, 34)), (98, 1, (29, 30, 31)), (126, 1, (20, 21, 22))]),
                _ => (154, vec![]),
            };
            for &(gx, gp, r) in &ghosts { draw_master(&mut glow, gx, FLOOR_Y, gp, false, Some(r), Some(2)); }
            if i >= 2 && i <= 9 {
                let hw = match i { 2 => 1.8, 3 => 3.2, 4 => 3.6, 5 => 2.6, 6 => 1.8, _ => 0.9 };
                draw_needle(&mut glow, 18.0, 66.0, 178.0, 66.0, hw + 2.0, 29, 21);
                draw_needle(&mut vfx, 18.0, 66.0, 178.0, 66.0, hw, 21, 17);
                if i >= 3 && i <= 7 {
                    draw_line(&mut vfx, 32, 61, 166, 61, 19);
                    draw_line(&mut vfx, 44, 71, 152, 71, 28);
                }
                let bt = (i - 2) as f32;
                for k in 0..8 {
                    let bx = lerp(34.0, 162.0, k as f32 / 7.0);
                    let by = 66.0 + (k as f32 * 2.1).sin() * (2.5 + bt * 0.9);
                    draw_blossom(&mut vfx, bx, by, (4.8 - bt * 0.42).max(1.4), k as f32 + bt * 0.25, 21, 18, 36, 17);
                }
                paint_dust(&mut vfx, 42.0 - bt * 1.5, FLOOR_Y as f32 - 1.0, 20.0, (10.0 - bt * 0.8).max(2.0), -1.0, bt * 0.12);
                if i == 4 { draw_star(&mut vfx, 154, 66, 12, 6, 17, 20, Some(28)); }
            }
            (rx, if i < 2 { 0 } else if i < 9 { 1 } else { 3 }, false, 108.0, 66.0, if i >= 3 && i <= 6 { 0.48 } else { 0.16 }, i == 4 || i == 5, false)
        }
        // ── 5식 · 쌍매승천 (Dual V-Slash Uppercut X-Burst) ─────────────────
        4 => {
            if i >= 2 && i <= 6 {
                let hw = if i <= 4 { 2.0 } else { 1.0 };
                draw_needle(&mut vfx, 56.0, 48.0, 98.0, 82.0, hw, 21, 17);
                draw_needle(&mut vfx, 136.0, 46.0, 94.0, 82.0, hw, 21, 17);
                draw_blossom(&mut vfx, 96.0, 74.0, 5.4, i as f32 * 0.2, 21, 18, 36, 17);
            }
            if i >= 4 && i <= 10 {
                let bt = (i - 4) as f32;
                let scan = if i >= 8 { Some(2) } else { None };
                draw_crescent_arc(&mut glow, 96.0, 68.0, 52.0, 42.0, 0.0, -2.5, -0.6, 6.0 - bt * 0.7, 0.5, Some(2), 29);
                draw_crescent_arc(&mut vfx, 96.0, 68.0, 50.0, 40.0, -0.25, -2.6, -1.0, (5.2 - bt * 0.65).max(1.0), 0.75, scan, 21);
                draw_crescent_arc(&mut vfx, 96.0, 68.0, 50.0, 40.0, 0.25, -2.1, -0.5, (5.2 - bt * 0.65).max(1.0), 0.25, scan, 19);
                for k in 0..8 {
                    let spread = (k as f32 - 3.5) * 14.0;
                    let bx = 96.0 + spread * (0.45 + bt * 0.14);
                    let by = 78.0 - bt * (7.5 + (k % 3) as f32 * 1.4);
                    if by > BAR as f32 + 4.0 {
                        draw_blossom(&mut vfx, bx, by, (4.8 - bt * 0.35).max(1.5), k as f32 + bt * 0.22, 21, 18, 36, 17);
                    }
                }
                paint_dust(&mut vfx, 96.0, FLOOR_Y as f32 - 1.0, 22.0, (9.0 - bt * 0.8).max(1.8), -1.0, bt * 0.13);
            }
            (96, if i < 3 { 0 } else if i < 9 { 3 } else { 2 }, false, 96.0, 62.0, if i >= 4 && i <= 7 { 0.45 } else { 0.16 }, i == 5, false)
        }
        // ── 6식 · 매화선풍 (Pinwheel Vortex -> Cut-In Diagonal Finisher!) ────
        _ => {
            let cut = i == 6 || i == 7;
            // Vortex arcs spin F01..F05 then yield cleanly to the razor Katana Zero cut-in on F06..F07!
            if i >= 1 && i <= 5 {
                let rot = (i - 1) as f32 * 0.62;
                let rad = 28.0 + (i as f32) * 2.5;
                for arm in 0..4 {
                    let a = rot + arm as f32 * (PI * 0.5);
                    draw_crescent_arc(&mut vfx, 102.0, 58.0, rad, rad * 0.62, a, -0.7, 0.9, 3.6, 0.72, None, if arm % 2 == 0 { 21 } else { 28 });
                    draw_blossom(&mut vfx, 102.0 + a.cos() * rad, 58.0 + a.sin() * rad * 0.62, 4.6, a, 21, 18, 36, 17);
                }
            }
            if cut {
                let hw = if i == 6 { 10.5 } else { 8.0 };
                for y in BAR..(H as i32 - BAR) {
                    for x in 0..W as i32 {
                        let ly = lerp(86.0, 28.0, x as f32 / W as f32);
                        let d = (y as f32 - ly).abs();
                        if d < hw {
                            let wedge = d > hw * 0.56 && d < hw * 0.72 && (x > 20 && x < 74 || x > 124 && x < 176);
                            c.set_pixel(x, y, if wedge { 60 } else if i == 6 { 61 } else { 62 });
                        }
                    }
                }
            }
            if i >= 6 && i <= 11 {
                let bt = (i - 6) as f32;
                draw_needle(&mut vfx, 10.0, 86.0, 184.0, 28.0, (3.2 - bt * 0.45).max(0.7), 21, 17);
                if i == 6 || i == 7 { draw_star(&mut vfx, 102, 58, 16, 8, 17, 20, Some(28)); }
                for k in 0..10 {
                    let t = k as f32 / 9.0;
                    let bx = lerp(28.0, 172.0, t) + (k as f32 * 1.9).cos() * bt * 1.4;
                    let by = lerp(80.0, 32.0, t) + (k as f32 * 1.3).sin() * bt * 1.5;
                    if by > BAR as f32 + 4.0 && by < FLOOR_Y as f32 {
                        draw_blossom(&mut vfx, bx, by, (5.2 - bt * 0.45).max(1.4), k as f32 + bt * 0.25, 21, 18, 36, 17);
                    }
                }
            }
            (if i < 6 { 76 } else { 144 }, if i < 6 { 4 } else { 2 }, false, 102.0, 58.0, if i >= 5 && i <= 9 { 0.46 } else { 0.16 }, i == 8 || i == 9, cut)
        }
    };

    composite_lut(&mut c, &glow, lut, 0);
    apply_sel_out_dust(&mut vfx, 47);
    let sil = if cutin { Some((60, 60, 60)) } else { None };
    draw_master(&mut c, mx, FLOOR_Y, pose, flip, sil, None);
    composite_opaque(&mut c, &vfx, 0);

    if use_chroma {
        let ab = ChromaticAberration {
            offset_a: [-2, 0], offset_b: None,
            tint_a: if pal.name.contains("frost") { "#24beff".into() } else if pal.name.contains("gold") { "#ff9d1c".into() } else { "#ff2a6d".into() },
            tint_b: if pal.name.contains("frost") { "#ff78c4".into() } else if pal.name.contains("gold") { "#8e58ff".into() } else { "#42d9d4".into() },
            radial_center: Some([lx, ly]), mix: 0.62, edge_only: true, threshold: 0.25,
            pulse_amp: 0.0, pulse_cycles: 1.0, matrix: OrderedMatrix::None,
            only_on: None, palette_subset: vec![], region: Some([56, 16, 126, 76]),
        };
        ab.apply(&mut c, 0.0)?;
    }

    if !cutin {
        let l_hex = match pal.name.as_str() { "psf_frost64" => "#4ad4ff", "psf_gold64" => "#ffb038", _ => "#ff5c8a" };
        let light = PointLightSpec {
            x: lx, y: ly, radius: 48.0, color: l_hex.into(), intensity: li * 0.78, falloff: 2.0,
            blend: LightBlendMode::Screen, matrix: OrderedMatrix::Bayer8x8,
            orbit_radius: 0.0, orbit_phase_offset: 0.0, orbit_cycles: 1.0, pulse_amp: 0.0, pulse_cycles: 1.0,
            cast_shadows: false, occluder_indices: vec![], soft_radius: 0.0, occluder_front_lit: 0.0,
            exclude_indices: vec![9, 10, 17, 18, 19, 20, 21, 22, 27, 28, 35, 36, 44, 45, 47, 60],
            palette_subset: vec![1, 2, 3, 4, 5, 6, 11, 12, 13, 14, 15, 53, 54, 55, 56],
        };
        apply_point_light(&mut c, &light, None, i as f32 / 12.0)?;
    }
    render_wet_floor_reflection_masked(&mut c, FLOOR_Y + 1, lx, 44.0, i as f32 / 12.0, &[55, 56, 20, 18], None, None);
    if !cutin {
        let b_hex = match pal.name.as_str() { "psf_frost64" => "#66dcff", "psf_gold64" => "#ffbe48", _ => "#ff6b96" };
        apply_emissive_bloom(&mut c, &[17], 3, 0.22, Some(b_hex), OrderedMatrix::Bayer8x8)?;
    }
    fill_rect(&mut c, 0, 0, W as i32, BAR, 60);
    fill_rect(&mut c, 0, H as i32 - BAR, W as i32, BAR, 60);
    Ok(c)
}

fn write_html_viewer(manifest_json: &str) -> Result<(), String> {
    let html = format!(
        r##"<!DOCTYPE html>
<html lang="ko">
<head>
<meta charset="utf-8">
<title>dotforge — 매화검법 6식 (SNK × Retro64 × Modern)</title>
<style>
  :root {{ --bg:#080912; --panel:#111524; --line:#27304d; --fg:#f0f3ff; --mut:#94a1bd; --acc:#ff4a7e; }}
  * {{ box-sizing:border-box; }}
  body {{ margin:0; padding:18px; font-family:system-ui,-apple-system,sans-serif; background:var(--bg); color:var(--fg); }}
  h1 {{ font-size:19px; margin:0 0 6px; }}
  .sub {{ color:var(--mut); font-size:12.5px; margin-bottom:12px; }}
  .tabs {{ display:flex; gap:6px; flex-wrap:wrap; margin-bottom:12px; }}
  button, select {{ background:#192038; color:var(--fg); border:1px solid var(--line); border-radius:6px; padding:6px 11px; font-size:12px; cursor:pointer; }}
  button.active {{ background:var(--acc); border-color:var(--acc); color:#fff; font-weight:700; }}
  .card {{ background:var(--panel); border:1px solid var(--line); border-radius:10px; padding:14px; margin-bottom:12px; }}
  .row {{ display:flex; gap:10px; align-items:center; flex-wrap:wrap; margin-bottom:10px; }}
  .badge {{ font:700 11px monospace; padding:3px 9px; border-radius:99px; background:#0d3b2e; color:#6bffb8; }}
  .stageWrap {{ display:flex; gap:16px; flex-wrap:wrap; justify-content:center; align-items:center; background:#05060c; border:1px solid var(--line); border-radius:8px; padding:14px; min-height:260px; }}
  canvas.px {{ image-rendering:pixelated; image-rendering:crisp-edges; background:#000; border:1px solid #2b3554; }}
  .strip {{ display:flex; gap:5px; overflow-x:auto; padding:6px 0; }}
  .th {{ flex:0 0 auto; cursor:pointer; border:2px solid transparent; border-radius:4px; padding:2px; background:#0a0d17; text-align:center; }}
  .th.cur {{ border-color:#ff80ab; }}
  .th em {{ display:block; font:10px monospace; color:var(--mut); font-style:normal; margin-top:2px; }}
  label.chk {{ display:flex; align-items:center; gap:4px; font-size:12px; color:#d2dcf5; cursor:pointer; }}
</style>
</head>
<body>
<h1>화산 매화검법 6식 · 리빌드 (64색 고정 · 1× 정수 격자)</h1>
<div class="sub">제1식 매화교차 · 제2식 낙매우 · 제3식 매화월호 · 제4식 일문자 섬광 · 제5식 쌍매승천 · 제6식 매화선풍 (+ 전체 연계 72프레임)</div>
<div class="tabs" id="tabs"></div>
<div class="card">
  <div class="row">
    <strong id="title"></strong>
    <span class="badge" id="pass"></span>
    <span id="clock" style="margin-left:auto;font:700 12px monospace;color:#ffe680"></span>
  </div>
  <div class="row">
    <select id="palSel"></select>
    <label class="chk"><input type="checkbox" id="cmp"> 3문파 동시 비교</label>
    <label class="chk">배율
      <select id="zoom"><option value="1">1×</option><option value="2">2×</option><option value="3" selected>3×</option><option value="4">4×</option></select>
    </label>
    <label class="chk">속도
      <select id="rate"><option value="0.25">0.25×</option><option value="0.5">0.5×</option><option value="1" selected>1×</option></select>
    </label>
    <button id="play">일시정지</button><button id="prev">◀</button><button id="next">▶</button>
  </div>
  <div class="stageWrap" id="stageWrap"></div>
  <div class="strip" id="strip"></div>
</div>
<script>
const DATA = {manifest_json};
const ALPH = "0123456789ABCDEFGHIJKLMNOPQRSTUVWXYZabcdefghijklmnopqrstuvwxyz-_";
const B64_MAP = new Uint8Array(128);
for (let i = 0; i < ALPH.length; i++) B64_MAP[ALPH.charCodeAt(i)] = i;
const $ = id => document.getElementById(id);
function decodeRLE(str, len) {{
  const out = new Uint8Array(len); let pos = 0; const parts = str.split(',');
  for (let p = 0; p < parts.length; p++) {{
    const s = parts[p]; const v = B64_MAP[s.charCodeAt(0)];
    const cnt = s.length > 1 ? parseInt(s.slice(1), 10) : 1;
    out.fill(v, pos, pos + cnt); pos += cnt;
  }}
  return out;
}}
function hexToRgb(h) {{ const n = parseInt(h.slice(1), 16); return [(n>>16)&255,(n>>8)&255,n&255]; }}
const LEN = DATA.w * DATA.h;
DATA.forms.forEach(fm => fm._px = fm.frames.map(r => decodeRLE(r, LEN)));
const ALL_PX = [].concat(...DATA.forms.map(fm => fm._px));
const TABS = DATA.forms.map((fm, i) => ({{ name: fm.short, label: fm.label, frames: fm._px, colors: fm.colors, pass: fm.gif_pass }}));
TABS.push({{ name: '전체 연계 (72f)', label: '매화검법 6식 연속 시연', frames: ALL_PX, colors: DATA.reel_colors, pass: DATA.reel_pass }});

let tabIdx = 6, palIdx = 0, cmp = false, playing = true, fi = 0, acc = 0, lastTs = 0;
DATA.palettes.forEach((p, i) => {{ const o = document.createElement('option'); o.value = i; o.textContent = p.name; $('palSel').appendChild(o); }});
function curTab() {{ return TABS[tabIdx]; }}
function drawIdx(cv, palHex, px) {{
  const ctx = cv.getContext('2d'); const img = ctx.createImageData(DATA.w, DATA.h); const d = img.data;
  const rgb = palHex.map(hexToRgb);
  for (let i = 0; i < px.length; i++) {{ const c = rgb[px[i]]; const o = i * 4; d[o]=c[0]; d[o+1]=c[1]; d[o+2]=c[2]; d[o+3]=255; }}
  ctx.putImageData(img, 0, 0);
}}
function rebuildTabs() {{
  $('tabs').innerHTML = TABS.map((t, i) => `<button class="${{i===tabIdx?'active':''}}" data-i="${{i}}">${{t.name}}</button>`).join('');
  $('tabs').querySelectorAll('button').forEach(b => b.onclick = () => {{ tabIdx = +b.dataset.i; fi = 0; rebuildTabs(); buildCanvases(); rebuildStrip(); render(); }});
}}
function buildCanvases() {{
  const wrap = $('stageWrap'); wrap.innerHTML = ''; const z = +$('zoom').value;
  const list = cmp ? DATA.palettes : [DATA.palettes[palIdx]];
  for (let i = 0; i < list.length; i++) {{
    const box = document.createElement('div'); box.style.textAlign = 'center';
    const cv = document.createElement('canvas'); cv.className = 'px'; cv.width = DATA.w; cv.height = DATA.h;
    const sc = cmp ? Math.min(z, 2) : z; cv.style.width = (DATA.w*sc)+'px'; cv.style.height = (DATA.h*sc)+'px';
    cv.dataset.pal = cmp ? i : palIdx; box.appendChild(cv);
    if (list.length > 1) {{ const cap = document.createElement('div'); cap.style.cssText='font:700 12px monospace;color:#94f5ed;margin-top:6px'; cap.textContent = list[i].name; box.appendChild(cap); }}
    wrap.appendChild(box);
  }}
}}
function rebuildStrip() {{
  const t = curTab(); const strip = $('strip'); strip.innerHTML = '';
  const step = t.frames.length > 24 ? 3 : 1;
  for (let i = 0; i < t.frames.length; i += step) {{
    const el = document.createElement('div'); el.className = 'th'+(i===fi?' cur':'');
    const cv = document.createElement('canvas'); cv.className = 'px'; cv.width = DATA.w; cv.height = DATA.h;
    cv.style.width='80px'; cv.style.height='50px'; drawIdx(cv, DATA.palettes[palIdx].colors, t.frames[i]);
    const em = document.createElement('em'); em.textContent = 'F' + String(i+1).padStart(2,'0');
    el.appendChild(cv); el.appendChild(em); el.onclick = () => {{ fi = i; playing = false; $('play').textContent='재생'; render(); }};
    strip.appendChild(el);
  }}
}}
function render() {{
  const t = curTab(); fi = fi % t.frames.length;
  $('title').textContent = `${{t.label}} (${{t.frames.length}}f)`;
  $('pass').textContent = `${{t.colors}}색 / 상한 64 · GIF ${{(t.pass?'PASS':'CHECK')}}`;
  $('clock').textContent = `F${{String(fi+1).padStart(2,'0')}} / ${{t.frames.length}}`;
  $('stageWrap').querySelectorAll('canvas').forEach(cv => drawIdx(cv, DATA.palettes[+cv.dataset.pal].colors, t.frames[fi]));
}}
$('palSel').onchange = e => {{ palIdx=+e.target.value; rebuildStrip(); render(); }};
$('cmp').onchange = e => {{ cmp=e.target.checked; buildCanvases(); render(); }};
$('zoom').onchange = () => {{ buildCanvases(); render(); }};
$('play').onclick = () => {{ playing=!playing; $('play').textContent=playing?'일시정지':'재생'; }};
$('prev').onclick = () => {{ const n=curTab().frames.length; playing=false; $('play').textContent='재생'; fi=(fi+n-1)%n; render(); }};
$('next').onclick = () => {{ const n=curTab().frames.length; playing=false; $('play').textContent='재생'; fi=(fi+1)%n; render(); }};
function loop(ts) {{
  if (lastTs && playing) {{ acc += (ts - lastTs) / 1000 * 14 * +$('rate').value; if (acc >= 1) {{ fi = (fi + Math.floor(acc)) % curTab().frames.length; acc %= 1; render(); }} }}
  lastTs = ts; requestAnimationFrame(loop);
}}
rebuildTabs(); buildCanvases(); rebuildStrip(); render(); requestAnimationFrame(loop);
</script>
</body>
</html>
"##,
        manifest_json = manifest_json
    );
    fs::write(Path::new(OUT_DIR).join("index.html"), html).map_err(|e| e.to_string())
}

fn main() -> Result<(), Box<dyn std::error::Error>> {
    fs::create_dir_all(OUT_DIR)?;
    let sp_pal = make_pal64("psf_sp64", &P_CRIMSON, Some(0))?;
    let pals = [
        ("화산 홍매 · Crimson", make_pal64("psf_crimson64", &P_CRIMSON, None)?),
        ("설산 청매 · Frost Jade", make_pal64("psf_frost64", &P_FROST, None)?),
        ("흑야 금매 · Golden Moon", make_pal64("psf_gold64", &P_GOLD, None)?),
    ];
    let lut = build_lut_add(&pals[0].1, 0.70);
    let bg = build_bg(&pals[0].1)?;

    let form_defs = [
        ("form1", "1식·매화교차", "제1식 · 매화교차 (Cross-X → Rising)", 5usize),
        ("form2", "2식·낙매우", "제2식 · 낙매우 (Triple Plunge → Sweep)", 6),
        ("form3", "3식·매화월호", "제3식 · 매화월호 (Swirling Crescent)", 5),
        ("form4", "4식·일문자", "제4식 · 일문자 섬광 (Horizontal Pierce)", 4),
        ("form5", "5식·쌍매승천", "제5식 · 쌍매승천 (Dual V-Uppercut)", 5),
        ("form6", "6식·매화선풍", "제6식 · 매화선풍 (Vortex → Finisher)", 6),
    ];

    let mut all_frames = Vec::new();
    let mut forms_json = Vec::new();
    let mut peak_tiles = Vec::new();
    println!("=== Plum Blossom 6 Forms Validation (strict max_colors=64) ===");
    for (fi, &(id, short, label, peak_idx)) in form_defs.iter().enumerate() {
        let mut frames = Vec::new();
        for i in 0..12 {
            let sc = render_form_frame(&bg, &pals[0].1, &sp_pal, &lut, fi, i)?;
            sc.validate_palette_lock()?;
            frames.push(sc);
        }
        save_sheet(&frames, 4, &pals[0].1, &format!("{OUT_DIR}/{id}_sheet.png"), &format!("{OUT_DIR}/{id}_sheet_2x.png"))?;
        save_upscaled_png(&frames[peak_idx], format!("{OUT_DIR}/{id}_peak_4x.png"), 4)?;
        peak_tiles.push(frames[peak_idx].clone());
        let mut gif_tl = frames.clone();
        gif_tl.push(frames[0].clone());
        save_frames_gif(&gif_tl, &[], 6, 2, format!("{OUT_DIR}/{id}_anim.gif"))?;
        let sr = validate_png_file(format!("{OUT_DIR}/{id}_sheet.png"), MAX_COLORS)?;
        let gr = validate_gif_file(format!("{OUT_DIR}/{id}_anim.gif"), MAX_COLORS)?;
        println!(
            "  {short}: sheet=({}c, 8-orphan={:.2}%, pass={}) | gif=({}f, max_c={}, delta_max={:.1}%, seam={:.2}x, pass={})",
            sr.unique_colors, sr.true_orphan_8_ratio * 100.0, sr.passed,
            gr.frame_count, gr.max_frame_colors, gr.max_frame_delta_pct, gr.seam_smoothness_ratio, gr.passed
        );
        for w in &gr.warnings { println!("    WARN: {w}"); }
        forms_json.push(json!({
            "id": id, "short": short, "label": label,
            "colors": sr.unique_colors, "gif_pass": gr.passed,
            "frames": frames.iter().map(|f| encode_rle64(f.pixels())).collect::<Vec<_>>(),
        }));
        all_frames.extend(frames);
    }

    // Combined 6-form peak poster (3x2 grid) + combined 72f combo reel GIFs (3 palettes!)
    save_sheet(&peak_tiles, 3, &pals[0].1, &format!("{OUT_DIR}/six_forms_poster.png"), &format!("{OUT_DIR}/six_forms_poster_2x.png"))?;
    let mut reel_tl = all_frames.clone();
    reel_tl.push(all_frames[0].clone());
    save_frames_gif(&reel_tl, &[], 6, 2, format!("{OUT_DIR}/plum_six_forms_crimson_reel.gif"))?;
    let reel_f: Vec<_> = reel_tl.iter().map(|f| swap_clone(f, &pals[1].1)).collect::<Result<_, _>>()?;
    save_frames_gif(&reel_f, &[], 6, 2, format!("{OUT_DIR}/plum_six_forms_frost_reel.gif"))?;
    let reel_g: Vec<_> = reel_tl.iter().map(|f| swap_clone(f, &pals[2].1)).collect::<Result<_, _>>()?;
    save_frames_gif(&reel_g, &[], 6, 2, format!("{OUT_DIR}/plum_six_forms_gold_reel.gif"))?;
    let reel_rep = validate_gif_file(format!("{OUT_DIR}/plum_six_forms_crimson_reel.gif"), MAX_COLORS)?;
    println!(
        "  REEL (72f): max_c={}, delta_max={:.1}%, seam={:.2}x, pass={}",
        reel_rep.max_frame_colors, reel_rep.max_frame_delta_pct, reel_rep.seam_smoothness_ratio, reel_rep.passed
    );

    let manifest = json!({
        "w": W, "h": H,
        "palettes": pals.iter().map(|(n, p)| json!({"name": n, "colors": pal_hex(p)})).collect::<Vec<_>>(),
        "forms": forms_json,
        "reel_colors": reel_rep.max_frame_colors,
        "reel_pass": reel_rep.passed,
    });
    let manifest_str = serde_json::to_string(&manifest)?;
    fs::write(format!("{OUT_DIR}/manifest.json"), serde_json::to_string_pretty(&manifest)?)?;
    write_html_viewer(&manifest_str)?;
    Ok(())
}
