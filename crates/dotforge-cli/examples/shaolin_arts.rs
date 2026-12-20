use dotforge_core::{
    anim::save_frames_gif,
    color::Rgba8,
    complement::ChromaticAberration,
    dither::OrderedMatrix,
    export::{save_indexed_png, save_upscaled_png},
    lighting::{
        apply_dynamic_rim_light, apply_emissive_bloom, apply_point_light, LightBlendMode,
        PointLightSpec,
    },
    raster::{draw_circle, draw_line, fill_circle, fill_polygon, fill_rect},
    validate::{validate_gif_file, validate_png_file},
    warp::render_wet_floor_reflection_masked,
    IndexedCanvas, Palette,
};
use serde_json::json;
use std::f32::consts::{PI, TAU};
use std::fs;
use std::path::Path;

const OUT_DIR: &str = "output/shaolin_arts";
const MAX_COLORS: usize = 64;
const W: u32 = 192;
const H: u32 = 120;
const BAR: i32 = 8;
const FLOOR_Y: i32 = 94;
const B64_ALPH: &[u8; 64] = b"0123456789ABCDEFGHIJKLMNOPQRSTUVWXYZabcdefghijklmnopqrstuvwxyz-_";

// ===========================================================================
// Shared Deterministic Helpers, Calligraphic Primitives & Dust Clusters
// ===========================================================================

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
    smooth_noise(x, y, seed) * 0.60
        + smooth_noise(x * 2.07 + 4.9, y * 2.03 - 3.1, seed + 17) * 0.28
        + smooth_noise(x * 4.11 - 1.9, y * 4.07 + 6.3, seed + 41) * 0.12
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

fn expand_by_holds(frames: &[IndexedCanvas], holds: &[usize]) -> Vec<IndexedCanvas> {
    let mut out = Vec::new();
    for (f, &h) in frames.iter().zip(holds.iter()) {
        for _ in 0..h.max(1) { out.push(f.clone()); }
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
        draw_spike(canvas, cx as f32, cy as f32, 0.0, arm as f32 * 0.65, 1.25, arm as f32 * 0.65, core);
        draw_spike(canvas, cx as f32, cy as f32, PI * 0.5, arm as f32 * 0.65, 1.25, arm as f32 * 0.65, core);
    }
    canvas.set_pixel(cx, cy, core);
}

fn draw_jagged_bolt(canvas: &mut IndexedCanvas, x0: f32, y0: f32, x1: f32, y1: f32, segs: usize, amp: f32, seed: u32, rim: u8, core: u8) {
    let mut pts = Vec::with_capacity(segs + 1);
    let (dx, dy) = (x1 - x0, y1 - y0);
    let len = (dx * dx + dy * dy).sqrt().max(1.0);
    let (nx, ny) = (-dy / len, dx / len);
    for s in 0..=segs {
        let t = s as f32 / segs as f32;
        let off = if s == 0 || s == segs { 0.0 } else { (hash2(s as i32, 3, seed) - 0.5) * 2.0 * amp };
        pts.push((lerp(x0, x1, t) + nx * off, lerp(y0, y1, t) + ny * off));
    }
    for w in pts.windows(2) {
        draw_streak(canvas, w[0].0, w[0].1, w[1].0, w[1].1, 1.1, 1.1, rim);
        draw_line(canvas, w[0].0.round() as i32, w[0].1.round() as i32, w[1].0.round() as i32, w[1].1.round() as i32, core);
    }
}

fn draw_feather(canvas: &mut IndexedCanvas, ox: f32, oy: f32, ang: f32, len: f32, col_body: u8, col_hi: u8, col_tip: u8) {
    let steps = 10usize;
    let (ca, sa) = (ang.cos(), ang.sin());
    let (nx, ny) = (-sa, ca);
    let mut nodes = Vec::with_capacity(steps + 1);
    for s in 0..=steps {
        let t = s as f32 / steps as f32;
        let arch = (t * PI).sin().max(0.0);
        let curve = arch * 1.6;
        let hw = arch.powf(0.8) * (len * 0.088).clamp(0.55, 2.2);
        nodes.push((ox + ca * len * t + nx * curve, oy + sa * len * t + ny * curve, hw));
    }
    draw_tapered_ribbon(canvas, &nodes, col_body);
    draw_tapered_ribbon(canvas, &nodes[2..8], col_hi);
    if let Some(&(tx, ty, _)) = nodes.last() {
        canvas.set_pixel(tx.round() as i32, ty.round() as i32, col_tip);
    }
}

fn draw_lotus_petal(canvas: &mut IndexedCanvas, ox: f32, oy: f32, ang: f32, len: f32, col: u8, hi: u8) {
    let (ca, sa) = (ang.cos(), ang.sin());
    let (px, py) = (-sa, ca);
    let hw = (len * 0.36).max(0.8);
    fill_polygon(canvas, &[
        ((ox + ca * len).round() as i32, (oy + sa * len).round() as i32),
        ((ox + ca * len * 0.45 + px * hw).round() as i32, (oy + sa * len * 0.45 + py * hw).round() as i32),
        (ox.round() as i32, oy.round() as i32),
        ((ox + ca * len * 0.45 - px * hw).round() as i32, (oy + sa * len * 0.45 - py * hw).round() as i32),
    ], col);
    draw_line(canvas, ox.round() as i32, oy.round() as i32, (ox + ca * len * 0.9).round() as i32, (oy + sa * len * 0.9).round() as i32, hi);
}

fn paint_dust(canvas: &mut IndexedCanvas, base_x: f32, base_y: f32, width: f32, height: f32, dir: f32, fade: f32) {
    if width < 2.5 || height < 1.5 || fade >= 1.0 { return; }
    let lobes = [
        (0.0, -height * 0.36, width * 0.36, height * 0.48),
        (dir * width * 0.26, -height * 0.26, width * 0.30, height * 0.35),
        (dir * width * 0.50, -height * 0.14, width * 0.22, height * 0.22),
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

// ===========================================================================
// 3 Cohesive 64-Color Shaolin Palettes (Instant Index Swap!)
// ===========================================================================
// 0:void/trans, 1..10:temple night/moon/courtyard, 11..16:pillars/brazier/roof,
// 17..24:Gold/Solar Qi (Buddha Palm, Tiger, Leopard sparks),
// 25..31:Crimson/Vermilion (Kasaya, Tiger fury, Cut-In accents),
// 32..38:Azure/Jade Spirit (Dragon lightning, Snake venom, Crane mist),
// 39..43:Silver/White (Crane feathers, monk highlights, core glow),
// 44..47:Monk dark/skin/beads, 48..52:SNK dust (47=Sel-Out), 53..59:warm lit stone,
// 60..63:cinema black, kill-cam crimson, deep red, jade core
const SH_SAFFRON_HEX: [&str; 64] = [
    "#06060d", "#080914", "#0e1224", "#151c36", "#1f294d", "#2c3863", "#3d4c78", "#586791",
    "#7f8db5", "#bcc7e0", "#f0f4ff", // 0..10 sky, moon, wet courtyard
    "#120d10", "#211618", "#332121", "#4a2e2a", "#664036", "#875746", // 11..16 temple wood & bronze
    "#ffffff", "#fffbe0", "#ffe88a", "#ffc83d", "#f59d18", "#d6700c", "#9e4808", "#5e2706",
    // 17..24 Sacred Golden Qi (Buddha Palm / Tiger / Mandala)
    "#ffe0dc", "#ff9e8f", "#ff594a", "#e62c22", "#b81818", "#800e14", "#47080e",
    // 25..31 Shaolin Vermilion Kasaya & Roar
    "#e6fffb", "#9ef5eb", "#48e0d8", "#1ab8c4", "#1487a6", "#155980", "#17345c",
    // 32..38 Spirit Azure/Jade (Dragon / Snake / Crane Rim)
    "#f7fbff", "#d4e3f2", "#a2b8d1", "#6c84a3", "#40526e", // 39..43 Crane feather silver/white
    "#120d0c", "#261c18", "#e8c4a6", "#bd8f70", // 44..47 Monk shadow / skin
    "#110c14", "#28212b", "#403745", "#615669", "#8d8096", "#c9bfd1", // 48..53 SNK dust (48=Sel-Out!)
    "#211618", "#362018", "#54301d", "#754424", "#9c5e2d", "#c78038", "#030205", // 54..60 lit stone + bar black
    "#d42818", "#9c1610", "#42ff9e", // 61..63 kill-cam crimson, deep red, Snake emerald!
];

const SH_JADE_HEX: [&str; 64] = [
    "#04070d", "#060c14", "#0a1524", "#112238", "#1a334f", "#244769", "#345e82", "#4c799c",
    "#729db8", "#b0d0e6", "#eef8ff",
    "#0d1214", "#172124", "#243336", "#33474a", "#476163", "#618080",
    "#ffffff", "#e8fffa", "#b0ffea", "#61f0d0", "#22cfab", "#10a388", "#0c7061", "#08423b",
    "#e0f5ff", "#a6e0ff", "#5cc2ff", "#2494f0", "#1668bd", "#10448a", "#0a2757",
    "#fff4f0", "#ffd1b8", "#ff9d73", "#f06842", "#bd422b", "#82271f", "#4d1414",
    "#f7fffc", "#d6f0e8", "#a4ccc2", "#6c9990", "#3f635e",
    "#0d1214", "#1c2629", "#e6c8b3", "#ba957d",
    "#0c1214", "#212b2e", "#37454a", "#57686e", "#819499", "#bfd0d4",
    "#142124", "#1d3336", "#2a4a4a", "#3a6661", "#4d877a", "#66ab96", "#020406",
    "#128cb8", "#0b5e85", "#a6ff61",
];

const SH_OBSIDIAN_HEX: [&str; 64] = [
    "#07050a", "#0c0812", "#140e21", "#1e1633", "#2b2047", "#3b2d5e", "#4e3e75", "#695694",
    "#8e7bb8", "#c2b5db", "#f2ecff",
    "#140e17", "#211726", "#332238", "#4a314f", "#634369", "#825a87",
    "#ffffff", "#fff2ff", "#e8b8ff", "#cb7aff", "#a442ff", "#7b1ee0", "#5512a6", "#330a69",
    "#fff2d6", "#ffd485", "#ffa63b", "#eb7214", "#bd4a0d", "#852d0a", "#4d1607",
    "#e6faff", "#9ee8ff", "#4cc8ff", "#1c94eb", "#1462b8", "#103c80", "#0c2452",
    "#fcfaff", "#e0d6f0", "#b3a4cc", "#7d6d96", "#4e4263",
    "#120d14", "#261c29", "#e8c8b5", "#bd957e",
    "#100a14", "#271f2e", "#3e3347", "#5e506b", "#8a7899", "#c8bad4",
    "#201526", "#311e3d", "#472959", "#613678", "#804799", "#a35ebd", "#040206",
    "#a81ce6", "#700fa3", "#ffdc52",
];

// ===========================================================================
// Shaolin Cliffside Courtyard Stage + Monk + Sculpted Palm & Five Beasts
// ===========================================================================

struct TempleData {
    bg: IndexedCanvas,
    occluders: Vec<bool>,
    braziers: [(i32, i32); 2],
}

fn build_temple_courtyard(pal: &Palette) -> Result<TempleData, String> {
    let mut bg = IndexedCanvas::new(W, H, pal.clone(), 1)?;
    let mut occ = vec![false; (W * H) as usize];
    let mut mark_occ = |cv: &mut IndexedCanvas, x: i32, y: i32, idx: u8| {
        if x >= 0 && y >= 0 && x < W as i32 && y < H as i32 {
            cv.set_pixel(x, y, idx);
            occ[(y as usize) * (W as usize) + (x as usize)] = true;
        }
    };

    // Serene deep indigo Bayer8x8 twilight sky
    for y in BAR..FLOOR_Y {
        let t = (y - BAR) as f32 / (FLOOR_Y - BAR) as f32;
        for x in 0..W as i32 {
            bg.set_pixel(x, y, (1.0 + t * 2.5 + (bayer8(x, y) - 0.5) * 0.4).round().clamp(1.0, 4.0) as u8);
        }
    }

    // Moon upper-left (protected from lighting & aberration!)
    let (mx, my, mr) = (34, 28, 11.5f32);
    for y in (my - 14)..=(my + 14) {
        for x in (mx - 14)..=(mx + 14) {
            let d = (((x - mx) as f32).powi(2) + ((y - my) as f32).powi(2)).sqrt();
            if d <= mr - 1.0 { bg.set_pixel(x, y, if fbm2(x as f32 * 0.16, y as f32 * 0.16, 108) > 0.58 { 9 } else { 10 }); }
            else if d <= mr { bg.set_pixel(x, y, 9); }
        }
    }

    // Distant layered Songshan mountain ridge + tiny silhouette pagoda spire far right!
    for x in 0..W as i32 {
        let r = (74.0 - (x as f32 * 0.045).sin() * 9.0 - fbm2(x as f32 * 0.04, 1.0, 212) * 12.0).round() as i32;
        for y in r.max(BAR)..FLOOR_Y { bg.set_pixel(x, y, if y == r { 3 } else { 2 }); }
    }
    // Curved Shaolin temple eaves framing upper-right edge
    fill_polygon(&mut bg, &[(158, 18), (191, 14), (191, 22), (166, 22)], 12);
    draw_line(&mut bg, 158, 18, 191, 14, 15);
    fill_rect(&mut bg, 174, 22, 18, FLOOR_Y - 22, 11);
    // Low stone balustrade parapet
    fill_rect(&mut bg, 0, FLOOR_Y - 11, W as i32, 11, 2);
    draw_line(&mut bg, 0, FLOOR_Y - 11, W as i32 - 1, FLOOR_Y - 11, 4);

    // Twin bronze temple incense braziers (shadow-casters!)
    let braziers = [(24, FLOOR_Y - 13), (168, FLOOR_Y - 13)];
    for &(bx, by) in &braziers {
        for y in by..FLOOR_Y {
            let hw = if y < by + 5 { 5 } else if y > FLOOR_Y - 3 { 4 } else { 2 };
            for x in (bx - hw)..=(bx + hw) {
                mark_occ(&mut bg, x, y, if x == bx + hw { 15 } else { 13 });
            }
        }
        draw_line(&mut bg, bx - 5, by, bx + 5, by, 16);
    }

    // Wet courtyard flagstones
    for y in FLOOR_Y..(H as i32 - BAR) {
        for x in 0..W as i32 {
            let seam = y == FLOOR_Y || ((x + (y - FLOOR_Y) * 2) % 36 == 0);
            bg.set_pixel(x, y, if y == FLOOR_Y { 6 } else if seam { 1 } else { 2 });
        }
    }

    Ok(TempleData { bg, occluders: occ, braziers })
}

/// Shaolin martial monk silhouette (pose 0=prayer/charge, 1=palm thrust, 2=low tiger/snake, 3=crane crane-wing, 4=leopard dash).
fn draw_monk(canvas: &mut IndexedCanvas, cx: i32, fy: i32, pose: usize, mono: Option<(u8, u8, u8)>, scan: Option<i32>) {
    let mut tmp = IndexedCanvas::new(W, H, canvas.palette().clone(), 0).expect("monk tmp");
    let (c_dark, c_kasaya, c_hi, c_gold, c_skin, c_bead) = match mono {
        None => (44, 28, 26, 20, 46, 19),
        Some((hi, mid, lo)) => (lo, mid, hi, hi, mid, hi),
    };
    let lean = match pose { 0 => 0, 1 => 9, 2 => 7, 3 => 2, _ => 11 };
    let crouch = match pose { 0 => 2, 1 => 5, 2 => 7, 3 => 0, _ => 6 };
    let (hx, hy) = (cx + lean, fy - 28 + crouch);
    let (wx, wy) = (cx, fy - 13 + crouch / 2);

    // Flowing saffron/vermilion sash trailing left!
    draw_tapered_ribbon(&mut tmp, &[
        ((wx - 2) as f32, wy as f32, 1.5),
        ((cx - 12) as f32, (wy + 2) as f32, 1.9),
        ((cx - 24) as f32, (wy + 4) as f32, 0.5),
    ], c_gold);

    // Grounded martial trousers & wrapped boots
    let (bx, fx) = match pose { 0 => (cx - 5, cx + 5), 1 | 2 | 4 => (cx - 10, cx + 11), _ => (cx - 4, cx + 5) };
    fill_polygon(&mut tmp, &[(wx - 5, wy), (wx + 5, wy), (fx + 3, fy - 1), (bx - 3, fy - 1)], c_dark);
    fill_rect(&mut tmp, bx - 2, fy - 2, 4, 2, c_hi);
    fill_rect(&mut tmp, fx - 1, fy - 2, 4, 2, c_hi);

    // Draped vermilion *kasaya* robe over saffron under-tunic!
    fill_polygon(&mut tmp, &[(hx - 5, hy + 4), (hx + 5, hy + 4), (wx + 6, wy), (wx - 6, wy)], c_kasaya);
    draw_line(&mut tmp, hx - 4, hy + 4, wx + 5, wy, c_gold);
    draw_line(&mut tmp, hx + 4, hy + 4, wx + 6, wy, c_hi);
    fill_rect(&mut tmp, wx - 6, wy - 1, 12, 2, c_gold);

    // Floating prayer beads collar
    for k in 0..4 { tmp.set_pixel(hx - 2 + k * 2, hy + 5 + (k % 2), c_bead); }

    // Clean shaved head + crisp ear/jaw profile
    fill_circle(&mut tmp, hx, hy, 4, c_skin);
    draw_circle(&mut tmp, hx, hy, 4, c_dark);
    if mono.is_none() {
        tmp.set_pixel(hx - 1, hy - 2, 18); // crisp moonlight dome glint
        tmp.set_pixel(hx + 2, hy - 1, c_dark); // focused eye
    }

    // Extended strike arm / prayer palms
    match pose {
        0 => { fill_rect(&mut tmp, hx + 4, hy + 6, 3, 4, c_skin); }
        1 => { draw_streak(&mut tmp, (hx + 2) as f32, (hy + 6) as f32, (hx + 16) as f32, (hy + 4) as f32, 1.8, 1.4, c_skin); fill_rect(&mut tmp, hx + 16, hy + 1, 3, 5, 18); }
        2 => { draw_streak(&mut tmp, (hx + 2) as f32, (hy + 7) as f32, (hx + 14) as f32, (hy + 10) as f32, 1.7, 1.2, c_skin); }
        3 => { draw_streak(&mut tmp, (hx - 2) as f32, (hy + 5) as f32, (hx - 12) as f32, (hy - 3) as f32, 1.4, 0.8, c_gold); draw_streak(&mut tmp, (hx + 3) as f32, (hy + 5) as f32, (hx + 15) as f32, (hy - 4) as f32, 1.4, 0.8, c_skin); }
        _ => { draw_streak(&mut tmp, (hx + 3) as f32, (hy + 6) as f32, (hx + 17) as f32, (hy + 6) as f32, 1.7, 1.1, c_skin); }
    }

    for y in 0..H as i32 {
        if let Some(st) = scan { if y % st == 0 { continue; } }
        for x in 0..W as i32 {
            if let Some(p) = tmp.get_pixel(x, y) { if p != 0 { canvas.set_pixel(x, y, p); } }
        }
    }
}

/// Sculpted colossal open **Golden Buddha's Palm (`여래신장`)** — real curved fingers, thumb & glowing lotus stigma!
fn draw_buddha_palm(canvas: &mut IndexedCanvas, cx: f32, cy: f32, scale: f32, rim: u8, body: u8, core: u8) {
    let s = |x: f32, y: f32| (cx + x * scale, cy + y * scale);
    // Broad sculpted wrist & muscular palm heel
    fill_polygon(canvas, &[
        (s(-9.0, 22.0).0.round() as i32, s(-9.0, 22.0).1.round() as i32),
        (s(9.0, 22.0).0.round() as i32, s(9.0, 22.0).1.round() as i32),
        (s(13.0, 6.0).0.round() as i32, s(13.0, 6.0).1.round() as i32),
        (s(11.0, -5.0).0.round() as i32, s(11.0, -5.0).1.round() as i32),
        (s(-11.0, -5.0).0.round() as i32, s(-11.0, -5.0).1.round() as i32),
        (s(-13.0, 8.0).0.round() as i32, s(-13.0, 8.0).1.round() as i32),
    ], rim);
    fill_polygon(canvas, &[
        (s(-7.0, 20.0).0.round() as i32, s(-7.0, 20.0).1.round() as i32),
        (s(7.0, 20.0).0.round() as i32, s(7.0, 20.0).1.round() as i32),
        (s(11.0, 6.0).0.round() as i32, s(11.0, 6.0).1.round() as i32),
        (s(9.0, -4.0).0.round() as i32, s(9.0, -4.0).1.round() as i32),
        (s(-9.0, -4.0).0.round() as i32, s(-9.0, -4.0).1.round() as i32),
        (s(-11.0, 8.0).0.round() as i32, s(-11.0, 8.0).1.round() as i32),
    ], body);

    // 4 slightly splayed graceful fingers (index, middle, ring, pinky) + thumb!
    let fingers: [(f32, f32, f32, f32, f32); 5] = [
        (-12.0, 8.0, -21.0, -4.0, 3.0),   // Thumb
        (-8.5, -3.5, -11.5, -24.0, 2.7),  // Index
        (-2.5, -4.5, -2.5, -28.0, 2.9),   // Middle (tallest!)
        (3.8, -4.0, 5.2, -25.0, 2.7),     // Ring
        (9.5, -2.0, 14.5, -18.5, 2.3),    // Pinky
    ];
    for &(x0, y0, x1, y1, hw) in &fingers {
        let (p0, p1) = (s(x0, y0), s(x1, y1));
        let (mx, my) = (lerp(p0.0, p1.0, 0.55), lerp(p0.1, p1.1, 0.55));
        draw_tapered_ribbon(canvas, &[(p0.0, p0.1, hw * scale), (mx, my, hw * 0.92 * scale), (p1.0, p1.1, hw * 0.52 * scale)], rim);
        draw_tapered_ribbon(canvas, &[(p0.0, p0.1, hw * 0.65 * scale), (mx, my, hw * 0.58 * scale), (p1.0, p1.1, hw * 0.25 * scale)], body);
        fill_circle(canvas, p1.0.round() as i32, p1.1.round() as i32, (hw * 0.55 * scale).round().max(1.0) as i32, core);
    }

    // Glowing sacred lotus stigma right inside center of the palm!
    let (pcx, pcy) = (s(0.0, 6.0).0, s(0.0, 6.0).1);
    for k in 0..8 {
        let a = k as f32 * (TAU / 8.0);
        draw_lotus_petal(canvas, pcx, pcy, a, 6.8 * scale, core, 17);
    }
    fill_circle(canvas, pcx.round() as i32, pcy.round() as i32, (3.0 * scale).round().max(1.0) as i32, 17);
}

/// Sculpted fierce roaring Eastern Dragon head & sinuous mane (`용권`).
fn draw_dragon_spirit(canvas: &mut IndexedCanvas, cx: f32, cy: f32, phase: f32, rim: u8, body: u8, core: u8) {
    // Sinuous coiling serpentine body tapering smoothly behind head
    let mut nodes = Vec::with_capacity(22);
    for k in 0..22 {
        let t = k as f32 / 21.0;
        let x = cx - 76.0 + t * 76.0;
        let y = cy + (t * TAU * 1.1 - phase * 2.4).sin() * (13.0 - t * 2.0);
        let hw = 0.8 + (t * PI).sin().max(0.0) * 5.2;
        nodes.push((x, y, hw));
    }
    draw_tapered_ribbon(canvas, &nodes, rim);
    let inner: Vec<(f32, f32, f32)> = nodes.iter().map(|&(x, y, w)| (x, y - 0.6, (w * 0.56).max(0.4))).collect();
    draw_tapered_ribbon(canvas, &inner, body);
    // Crisp dorsal spine fins
    for k in (3..19).step_by(3) {
        let (x, y, w) = nodes[k];
        draw_spike(canvas, x, y - w, -PI * 0.62, 5.0, 1.5, 0.5, core);
    }
    // Dynamic side-profile snarling dragon head with open hinged jaw & sweeping mane!
    let (hx, hy) = (cx + 2.0, cy - 3.0 + (TAU * 1.1 - phase * 2.4).sin() * 9.0);
    // Sweeping back flame-mane ribbons
    for &(dy, len) in &[(-6.0f32, 18.0f32), (-1.0, 22.0), (5.0, 16.0)] {
        draw_tapered_ribbon(canvas, &[
            (hx - 4.0, hy + dy, 2.2),
            (hx - 4.0 - len * 0.6, hy + dy - 4.0, 1.2),
            (hx - 4.0 - len, hy + dy - 1.5, 0.3),
        ], rim);
    }
    // Upper arched skull + fierce snout
    draw_tapered_ribbon(canvas, &[
        (hx - 8.0, hy - 2.0, 5.2),
        (hx + 2.0, hy - 5.0, 4.6),
        (hx + 15.0, hy - 3.0, 2.6),
        (hx + 22.0, hy - 6.0, 1.0),
    ], rim);
    draw_tapered_ribbon(canvas, &[
        (hx - 6.0, hy - 2.0, 3.4),
        (hx + 3.0, hy - 4.0, 2.8),
        (hx + 14.0, hy - 2.5, 1.3),
    ], body);
    // Hinged roaring lower jaw curving down-forward
    draw_tapered_ribbon(canvas, &[
        (hx - 5.0, hy + 4.0, 3.0),
        (hx + 6.0, hy + 8.5, 2.3),
        (hx + 17.0, hy + 9.0, 1.2),
    ], rim);
    draw_line(canvas, (hx + 12.0) as i32, (hy - 1.0) as i32, (hx + 12.0) as i32, (hy + 2.0) as i32, 17); // upper fang
    draw_line(canvas, (hx + 16.0) as i32, (hy - 1.5) as i32, (hx + 16.0) as i32, (hy + 2.0) as i32, 17);
    draw_line(canvas, (hx + 14.0) as i32, (hy + 8.0) as i32, (hx + 14.0) as i32, (hy + 5.0) as i32, 17); // lower fang
    // Antler horns + flowing whiskers + glowing eye!
    draw_tapered_ribbon(canvas, &[(hx - 3.0, hy - 6.0, 1.8), (hx - 13.0, hy - 18.0, 1.0), (hx - 23.0, hy - 22.0, 0.3)], core);
    draw_tapered_ribbon(canvas, &[(hx - 8.0, hy - 12.0, 1.1), (hx - 4.0, hy - 20.0, 0.5)], core);
    draw_tapered_ribbon(canvas, &[(hx + 18.0, hy - 3.0, 0.8), (hx + 28.0, hy - 9.0, 0.4), (hx + 34.0, hy - 2.0, 0.2)], core);
    fill_polygon(canvas, &[
        ((hx + 1.0) as i32, (hy - 5.0) as i32),
        ((hx + 7.0) as i32, (hy - 4.0) as i32),
        ((hx + 3.0) as i32, (hy - 2.0) as i32),
    ], 18); // fierce glowing dragon slit eye
}

/// Fierce stylized **side-profile roaring flame Tiger aura** (`호권`) built from razor calligraphic strokes!
fn draw_tiger_spirit(canvas: &mut IndexedCanvas, cx: f32, cy: f32, scale: f32, rim: u8, core: u8) {
    let s = |x: f32, y: f32| (cx + x * scale, cy + y * scale);
    // Sweeping back mane flames (pure kinetic beast spirit, zero flat cat emoji!)
    for &(y0, len, ang_off) in &[(-14.0f32, 26.0f32, -0.35f32), (-7.0, 32.0, -0.18), (0.0, 28.0, 0.0), (8.0, 22.0, 0.22)] {
        let p0 = s(-6.0, y0);
        let p1 = s(-6.0 - len * 0.55, y0 + ang_off * 18.0);
        let p2 = s(-6.0 - len, y0 + ang_off * 24.0);
        draw_tapered_ribbon(canvas, &[(p0.0, p0.1, 3.8 * scale), (p1.0, p1.1, 2.2 * scale), (p2.0, p2.1, 0.4)], rim);
    }
    // Fierce upper tiger skull arch & snarling nose bridge
    let (u0, u1, u2, u3) = (s(-10.0, -8.0), s(2.0, -14.0), s(16.0, -9.0), s(22.0, -3.0));
    draw_tapered_ribbon(canvas, &[(u0.0, u0.1, 5.2 * scale), (u1.0, u1.1, 5.8 * scale), (u2.0, u2.1, 3.8 * scale), (u3.0, u3.1, 1.5 * scale)], rim);
    draw_tapered_ribbon(canvas, &[(u0.0, u0.1, 2.8 * scale), (u1.0, u1.1, 3.2 * scale), (u2.0, u2.1, 1.8 * scale)], core);
    // Swept-back sharp pointed tiger ear
    let (e0, e1, e2) = (s(-6.0, -12.0), s(-14.0, -22.0), s(-2.0, -16.0));
    fill_polygon(canvas, &[(e0.0 as i32, e0.1 as i32), (e1.0 as i32, e1.1 as i32), (e2.0 as i32, e2.1 as i32)], rim);
    // Roaring wide-open lower jaw lunging forward
    let (j0, j1, j2) = (s(-8.0, 6.0), s(6.0, 12.0), s(20.0, 10.0));
    draw_tapered_ribbon(canvas, &[(j0.0, j0.1, 4.0 * scale), (j1.0, j1.1, 3.2 * scale), (j2.0, j2.1, 1.5 * scale)], rim);
    draw_tapered_ribbon(canvas, &[(j0.0, j0.1, 1.8 * scale), (j1.0, j1.1, 1.5 * scale)], core);
    // Razor fangs!
    let (ft, fb) = (s(17.0, -2.0), s(16.0, 9.0));
    draw_spike(canvas, ft.0, ft.1, PI * 0.56, 6.5 * scale, 1.6 * scale, 0.2, 17);
    draw_spike(canvas, s(12.0, -3.5).0, s(12.0, -3.5).1, PI * 0.56, 4.8 * scale, 1.2 * scale, 0.2, 17);
    draw_spike(canvas, fb.0, fb.1, -PI * 0.52, 5.5 * scale, 1.4 * scale, 0.2, 17);
    // Blazing slanted predator eye!
    let (ey0, ey1, ey2) = (s(3.0, -9.0), s(12.0, -7.0), s(6.0, -4.5));
    fill_polygon(canvas, &[(ey0.0 as i32, ey0.1 as i32), (ey1.0 as i32, ey1.1 as i32), (ey2.0 as i32, ey2.1 as i32)], 17);
}

/// Sculpted Emerald Viper head & coiling double-helix (`사권`).
fn draw_snake_spirit(canvas: &mut IndexedCanvas, _cx: f32, cy: f32, reach: f32, phase: f32, rim: u8, body: u8, core: u8) {
    for strand in [-1.0f32, 1.0] {
        let mut nodes = Vec::with_capacity(20);
        for k in 0..20 {
            let t = k as f32 / 19.0;
            let x = 56.0 + t * reach;
            let y = cy + strand * (t * TAU * 1.4 - phase * 2.0).sin() * (8.0 + (1.0 - t) * 4.0);
            let hw = 0.8 + (t * PI).sin().max(0.0) * 2.8;
            nodes.push((x, y, hw));
        }
        draw_tapered_ribbon(canvas, &nodes, rim);
        let inner: Vec<(f32, f32, f32)> = nodes.iter().map(|&(x, y, w)| (x, y, (w * 0.55).max(0.4))).collect();
        draw_tapered_ribbon(canvas, &inner, body);
    }
    // Sleek triangular viper strike head!
    let (hx, hy) = (56.0 + reach, cy);
    fill_polygon(canvas, &[
        ((hx - 8.0) as i32, (hy - 6.0) as i32),
        ((hx + 12.0) as i32, hy as i32),
        ((hx - 8.0) as i32, (hy + 6.0) as i32),
    ], rim);
    fill_polygon(canvas, &[
        ((hx - 5.0) as i32, (hy - 3.5) as i32),
        ((hx + 8.0) as i32, hy as i32),
        ((hx - 5.0) as i32, (hy + 3.5) as i32),
    ], core);
    fill_rect(canvas, (hx - 2.0) as i32, (hy - 2.0) as i32, 3, 2, 18); // golden slit eye
    // Forked flicking strike tongue
    draw_line(canvas, (hx + 12.0) as i32, hy as i32, (hx + 20.0) as i32, hy as i32, 27);
    draw_line(canvas, (hx + 20.0) as i32, hy as i32, (hx + 24.0) as i32, (hy - 3.0) as i32, 27);
    draw_line(canvas, (hx + 20.0) as i32, hy as i32, (hx + 24.0) as i32, (hy + 3.0) as i32, 27);
}

// ===========================================================================
// Stage Renderers: 여래신장 (24f) + 소림오권 5 Forms (14f each)
// ===========================================================================

#[allow(clippy::too_many_arguments)]
fn apply_shared_post(
    c: &mut IndexedCanvas,
    temple: &TempleData,
    pal: &Palette,
    lx: f32,
    ly: f32,
    li: f32,
    l_hex: &str,
    cool_light: bool,
    use_chroma: bool,
    cutin: bool,
    phase: f32,
) -> Result<(), String> {
    if use_chroma {
        let ab = ChromaticAberration {
            offset_a: [-2, 0], offset_b: None,
            tint_a: if cool_light { "#24beff".into() } else { "#ff9d1c".into() },
            tint_b: if cool_light { "#ff78c4".into() } else { "#42d9d4".into() },
            radial_center: Some([lx, ly]), mix: 0.65, edge_only: true, threshold: 0.25,
            pulse_amp: 0.0, pulse_cycles: 1.0, matrix: OrderedMatrix::None,
            only_on: None, palette_subset: vec![], region: Some([56, 16, 128, 78]),
        };
        ab.apply(c, 0.0)?;
    }

    if !cutin {
        // Strict hue-locked palette_subset: NEVER bleed brown stone tones onto Dragon/Crane/Snake!
        let (subset, excl): (Vec<u8>, Vec<u8>) = if cool_light {
            (
                vec![1, 2, 3, 4, 5, 6, 36, 37, 38, 42, 43],
                vec![9, 10, 17, 18, 19, 20, 26, 27, 32, 33, 34, 35, 39, 40, 48, 60, 61, 62, 63],
            )
        } else {
            (
                vec![1, 2, 3, 4, 5, 6, 11, 12, 13, 14, 15, 54, 55, 56, 57, 58, 59],
                vec![9, 10, 17, 18, 19, 20, 26, 27, 32, 33, 39, 40, 48, 60, 61, 62, 63],
            )
        };
        let light = PointLightSpec {
            x: lx, y: ly, radius: 52.0, color: l_hex.into(), intensity: li * 0.85, falloff: 1.95,
            blend: LightBlendMode::Screen, matrix: OrderedMatrix::Bayer8x8,
            orbit_radius: 0.0, orbit_phase_offset: 0.0, orbit_cycles: 1.0, pulse_amp: 0.0, pulse_cycles: 1.0,
            cast_shadows: true, occluder_indices: vec![], soft_radius: 1.4, occluder_front_lit: 0.90,
            exclude_indices: excl,
            palette_subset: subset,
        };
        apply_point_light(c, &light, Some(&temple.occluders), phase)?;
        apply_dynamic_rim_light(c, &light, &temple.occluders, if cool_light { 34 } else { 19 }, phase);
    }

    // Incense brazier glowing ember tips + rising smoke wisps!
    for (bi, &(bx, by)) in temple.braziers.iter().enumerate() {
        fill_rect(c, bx - 2, by - 1, 5, 1, 20);
        c.set_pixel(bx + ((phase * 12.0 + bi as f32).sin().round() as i32), by - 2, 18);
        for s in 0..4 {
            let sy = by - 4 - s * 5 - ((phase * 14.0) as i32 % 4);
            let sx = bx + ((phase * TAU + s as f32 * 1.1).sin() * 2.2).round() as i32;
            if sy > BAR + 2 { c.set_pixel(sx, sy, 50); }
        }
    }

    // Wet courtyard reflection & crisp emissive bloom matched to qi hue!
    let refl: &[u8] = if cool_light {
        &[37, 36, 34, 32]
    } else if pal.name.as_str() == "sh_jade64" {
        &[56, 57, 20, 18]
    } else {
        &[55, 56, 20, 18]
    };
    render_wet_floor_reflection_masked(c, FLOOR_Y + 1, lx, 44.0, phase, refl, Some(&temple.occluders), None);
    if !cutin {
        apply_emissive_bloom(c, &[17], 3, 0.22, Some(l_hex), OrderedMatrix::Bayer8x8)?;
    }
    fill_rect(c, 0, 0, W as i32, BAR, 60);
    fill_rect(c, 0, H as i32 - BAR, W as i32, BAR, 60);
    Ok(())
}

fn render_buddha_frame(temple: &TempleData, pal: &Palette, sp_pal: &Palette, lut: &[u8], i: usize) -> Result<IndexedCanvas, String> {
    let mut c = temple.bg.clone();
    let mut glow = IndexedCanvas::new(W, H, sp_pal.clone(), 0)?;
    let mut vfx = IndexedCanvas::new(W, H, sp_pal.clone(), 0)?;
    let is_flash = i == 6 || i == 7;

    // 1. Cut-in golden/vermilion impact band behind colossal palm (`F06..F07`)!
    if is_flash {
        let hw = if i == 6 { 12.0 } else { 9.5 };
        for y in BAR..(H as i32 - BAR) {
            for x in 0..W as i32 {
                let ly = lerp(64.0, 48.0, x as f32 / W as f32);
                let d = (y as f32 - ly).abs();
                if d < hw {
                    let wedge = d > hw * 0.56 && d < hw * 0.72 && (x > 16 && x < 72 || x > 128 && x < 178);
                    c.set_pixel(x, y, if wedge { 60 } else if i == 6 { 61 } else { 62 });
                }
            }
        }
    }

    // 2. Monk stance + Blade-Chimera golden hologram ghosts on lunge
    let mx = match i { 0..=3 => 48, 4 => 58, 5..=14 => 68, _ => 54 };
    let pose = match i { 0..=3 => 0, 4..=13 => 1, _ => 0 };
    if i >= 4 && i <= 8 {
        draw_monk(&mut glow, mx - 24, FLOOR_Y, 0, Some((20, 21, 22)), Some(2));
        draw_monk(&mut glow, mx - 12, FLOOR_Y, 1, Some((19, 20, 21)), Some(3));
    }

    // 3. Expanding sacred golden mandala behind monk (`F01..F06`)
    if i >= 1 && i <= 6 {
        let mr = 10.0 + (i as f32) * 3.8;
        draw_circle(&mut glow, mx, FLOOR_Y - 18, mr.round() as i32, 20);
        for k in 0..8 {
            let a = k as f32 * (TAU / 8.0) + i as f32 * 0.14;
            draw_lotus_petal(&mut glow, mx as f32, FLOOR_Y as f32 - 18.0, a, mr * 0.85, 21, 18);
        }
    }

    // 4. Colossal Sculpted Golden Buddha's Palm (`F04..F16`)!
    if i >= 4 && i <= 16 {
        let bt = (i - 4) as f32;
        let px = lerp(94.0, 126.0, (bt / 3.0).min(1.0));
        let py = lerp(52.0, 56.0, (bt / 3.0).min(1.0));
        let scale = if i == 4 { 0.72 } else if i == 5 { 1.05 } else if i <= 9 { 1.24 } else { (1.24 - (bt - 5.0) * 0.08).max(0.65) };
        // Additive halo aura behind palm
        draw_buddha_palm(&mut glow, px, py, scale * 1.16, 22, 21, 19);
        if !is_flash {
            draw_buddha_palm(&mut vfx, px, py, scale, 22, 20, 18);
        } else {
            // Stark white-gold blazing handprint during kill-cam cut-in!
            draw_buddha_palm(&mut vfx, px, py, scale * 1.06, 20, 18, 17);
        }
        // Radiating golden shockwave rings surging cleanly right of pinky tip (`F06..F13`)
        if i >= 6 && i <= 13 {
            let rt = (i - 6) as f32;
            draw_crescent_arc(&mut vfx, px + 14.0, py + 4.0, 22.0 + rt * 5.2, 24.0 + rt * 3.8, 0.0, -1.35, 1.35, (4.8 - rt * 0.5).max(0.8), 0.5, if i >= 10 { Some(2) } else { None }, 19);
            draw_crescent_arc(&mut glow, px + 2.0, py + 4.0, 16.0 + rt * 4.5, 20.0 + rt * 3.2, 0.0, -1.2, 1.2, 3.0, 0.5, Some(2), 34);
            if i == 6 || i == 7 { draw_star(&mut vfx, px as i32, py as i32 + 4, 18, 9, 17, 19, Some(33)); }
        }
    }

    // 5. SNK Ground Shockwave Dust + Glowing Handprint Floor Crater (`F06..F18`)!
    if i >= 6 && i <= 18 {
        let dt = (i - 6) as f32;
        if i <= 14 {
            paint_dust(&mut vfx, 126.0 + 18.0 + dt * 2.5, FLOOR_Y as f32 - 1.0, 18.0 + dt * 2.0, (12.0 - dt * 0.9).max(2.0), 1.0, dt * 0.10);
            paint_dust(&mut vfx, 108.0 - dt * 2.2, FLOOR_Y as f32 - 1.0, 16.0 + dt * 1.4, (10.0 - dt * 0.85).max(1.8), -1.0, dt * 0.11);
        }
        // Cracked radiant golden lotus crater along flagstones
        let cr = 26.0 - (dt - 5.0).max(0.0) * 1.2;
        draw_line(&mut c, 126 - cr as i32, FLOOR_Y, 126 + cr as i32, FLOOR_Y, if i <= 12 { 19 } else { 21 });
        for k in 0..4 {
            let ex = 126 + (k - 2) * 12;
            draw_line(&mut c, ex, FLOOR_Y, ex + (k - 1) * 4, FLOOR_Y + 4, if i <= 12 { 20 } else { 22 });
        }
    }

    // 6. Floating golden lotus petals scattering upward & settling!
    if i >= 7 && i <= 21 {
        let pt = (i - 7) as f32;
        for k in 0..14 {
            let ang = hash2(k, 1, 555) * TAU;
            let spd = 2.0 + hash2(k, 2, 555) * 3.8;
            let px = 124.0 + ang.cos() * spd * pt;
            let py = 58.0 + ang.sin() * spd * pt * 0.72 + pt * pt * 0.08;
            if py > BAR as f32 + 2.0 && py < FLOOR_Y as f32 {
                draw_lotus_petal(&mut vfx, px, py, ang + pt * 0.25, 3.2, 20, 18);
            }
        }
    }

    composite_lut(&mut c, &glow, lut, 0);
    apply_sel_out_dust(&mut vfx, 48);
    draw_monk(&mut c, mx, FLOOR_Y, pose, if is_flash { Some((60, 60, 60)) } else { None }, None);
    composite_opaque(&mut c, &vfx, 0);

    let li = match i { 4..=5 => 0.34, 8..=11 => 0.50, 12..=15 => 0.30, _ => 0.16 };
    apply_shared_post(&mut c, temple, pal, 118.0, 56.0, li, "#ffb838", false, i == 8 || i == 9, is_flash, i as f32 / 24.0)?;
    Ok(c)
}

/// Render frame `i` (`0..14`) of Shaolin Five Animals (`0=Dragon, 1=Tiger, 2=Crane, 3=Leopard, 4=Snake`).
fn render_animal_frame(temple: &TempleData, pal: &Palette, sp_pal: &Palette, lut: &[u8], animal: usize, i: usize) -> Result<IndexedCanvas, String> {
    let mut c = temple.bg.clone();
    let mut glow = IndexedCanvas::new(W, H, sp_pal.clone(), 0)?;
    let mut vfx = IndexedCanvas::new(W, H, sp_pal.clone(), 0)?;

    let (mx, pose, lx, ly, li, l_hex, use_chroma, cutin): (i32, usize, f32, f32, f32, &str, bool, bool) = match animal {
        // ── 0 · 용권 (Azure-Jade Eastern Dragon + Lightning!) ──────────────
        0 => {
            if i >= 2 && i <= 11 {
                let p = (i - 2) as f32 / 9.0;
                let reach = lerp(64.0, 146.0, (p * 1.45).min(1.0));
                draw_dragon_spirit(&mut glow, reach, 52.0, p, 36, 34, 32);
                draw_dragon_spirit(&mut vfx, reach - 2.0, 52.0, p, 35, 33, 18);
                // Swirling qi cloud puffs under dragon coil
                paint_dust(&mut vfx, reach - 24.0, FLOOR_Y as f32 - 1.0, 20.0, (11.0 - p * 4.0).max(2.0), -1.0, p * 0.5);
                if i >= 4 && i <= 8 {
                    draw_jagged_bolt(&mut vfx, reach + 6.0, 52.0, reach + 28.0, 32.0, 5, 6.0, i as u32 * 13 + 7, 34, 17);
                    draw_jagged_bolt(&mut vfx, reach + 6.0, 54.0, reach + 26.0, 74.0, 5, 5.0, i as u32 * 19 + 3, 34, 17);
                }
                if i == 5 || i == 6 { draw_star(&mut vfx, reach as i32 + 12, 52, 11, 5, 17, 33, Some(19)); }
            }
            (54, if i < 2 { 0 } else { 1 }, 118.0, 52.0, if i >= 3 && i <= 9 { 0.44 } else { 0.16 }, "#48e0d8", i == 5 || i == 6, false)
        }
        // ── 1 · 호권 (Roaring Tiger Spirit + Triple Claw Rake!) ────────────
        1 => {
            let cut = i == 5;
            if cut {
                for y in BAR..(H as i32 - BAR) {
                    for x in 0..W as i32 {
                        let d = (y as f32 - lerp(74.0, 36.0, x as f32 / W as f32)).abs();
                        if d < 10.5 { c.set_pixel(x, y, if d > 6.5 && d < 8.0 && (x > 20 && x < 74 || x > 124 && x < 176) { 60 } else { 61 }); }
                    }
                }
            }
            if i >= 2 && i <= 10 {
                let p = (i - 2) as f32 / 8.0;
                draw_tiger_spirit(&mut glow, 118.0, 52.0, 1.05 + p * 0.25, 28, 20);
                if i >= 4 && i <= 9 {
                    let scan = if i >= 8 { Some(2) } else { None };
                    // 3 bold parallel tiger claw gashes!
                    for off in [-10.0f32, 0.0, 10.0] {
                        draw_crescent_arc(&mut vfx, 116.0, 56.0 + off, 54.0, 22.0, -0.34, -1.3, 0.85, (4.2 - p * 2.2).max(1.0), 0.72, scan, 27);
                        draw_crescent_arc(&mut vfx, 116.0, 56.0 + off, 54.0, 22.0, -0.34, -1.1, 0.75, (2.0 - p * 1.1).max(0.5), 0.75, None, if cut { 17 } else { 19 });
                    }
                    paint_dust(&mut vfx, 62.0 - p * 8.0, FLOOR_Y as f32 - 1.0, 20.0, (12.0 - p * 6.0).max(2.0), -1.0, p * 0.65);
                }
            }
            (58, if i < 2 { 0 } else { 2 }, 116.0, 54.0, if i >= 4 && i <= 8 { 0.48 } else { 0.16 }, "#ff8238", i == 6 || i == 7, cut)
        }
        // ── 2 · 학권 (White Crane Sweeping Feather Wings + Beak Thrust!) ───
        2 => {
            if i >= 2 && i <= 11 {
                let p = (i - 2) as f32 / 9.0;
                let spread = (p * 1.8).min(1.0);
                // Wide sweeping separated feather-fan crane wings (distinct dark gaps between feathers!)
                for side in [-1.0f32, 1.0] {
                    let root_x = 84.0 + side * 10.0;
                    let root_y = 49.0;
                    for f in 0..6 {
                        let t = f as f32 / 5.0;
                        let a = if side < 0.0 {
                            lerp(-3.06, -1.96, t)
                        } else {
                            lerp(-0.08, -1.18, t)
                        };
                        let flen = (24.0 + (1.0 - t) * 18.0) * spread;
                        draw_feather(&mut vfx, root_x + side * (1.0 - t) * 6.0, root_y - t * 2.0, a, flen, 40, 39, 43);
                    }
                    // Wing leading shoulder arc
                    draw_crescent_arc(&mut vfx, 84.0, 50.0, 22.0 * spread, 14.0 * spread, 0.0, if side < 0.0 { -2.95 } else { -1.1 }, if side < 0.0 { -2.0 } else { -0.15 }, 1.8, 0.5, None, 39);
                }
                // Crisp silver-cyan crane beak pinpoint thrust!
                if i >= 4 && i <= 8 {
                    draw_needle(&mut glow, 66.0, 58.0, 174.0, 52.0, 3.0, 34, 40);
                    draw_needle(&mut vfx, 66.0, 58.0, 174.0, 52.0, 1.8, 33, 17);
                    draw_star(&mut vfx, 168, 52, 11, 5, 17, 33, Some(39));
                }
                // Floating loose crane feathers!
                for k in 0..8 {
                    let fx = (60.0 + k as f32 * 16.0 - p * 18.0).clamp(12.0, 182.0);
                    let fy = 36.0 + (k as f32 * 1.7).sin() * 14.0 + p * 22.0;
                    if fy < FLOOR_Y as f32 { draw_feather(&mut vfx, fx, fy, 0.4 + p * 1.6 + k as f32 * 0.5, 7.0, 40, 39, 42); }
                }
            }
            (84, if i < 2 { 0 } else { 3 }, 112.0, 54.0, if i >= 4 && i <= 8 { 0.40 } else { 0.16 }, "#b0e6ff", i == 5, false)
        }
        // ── 3 · 표권 (Leopard Blink-Blitz Chain + Zig-Zag Fang Flashes!) ───
        3 => {
            let (rx, ghosts) = match i {
                0 | 1 => (40, vec![]),
                2 => (72, vec![(40, 4)]),
                3 => (108, vec![(46, 4), (76, 4)]),
                4..=7 => (148, vec![(54, 4), (82, 4), (114, 4)]),
                8..=10 => (148, vec![(96, 4), (122, 4)]),
                _ => (148, vec![]),
            };
            for (gi, &(gx, gp)) in ghosts.iter().enumerate() {
                draw_monk(&mut glow, gx, FLOOR_Y, gp, Some(if gi % 2 == 0 { (33, 34, 35) } else { (19, 20, 22) }), Some(2));
            }
            if i >= 2 && i <= 9 {
                let fangs = [
                    (46.0, 74.0, 88.0, 42.0, 2usize),
                    (78.0, 42.0, 114.0, 76.0, 3),
                    (104.0, 78.0, 152.0, 40.0, 4),
                    (124.0, 38.0, 168.0, 72.0, 5),
                ];
                for &(x0, y0, x1, y1, sf) in &fangs {
                    if i >= sf && i <= sf + 3 {
                        draw_needle(&mut glow, x0, y0, x1, y1, 2.4, 21, 19);
                        draw_needle(&mut vfx, x0, y0, x1, y1, 1.4, 20, 17);
                        if i == sf { draw_star(&mut vfx, x1 as i32, y1 as i32, 8, 4, 17, 19, Some(33)); }
                    }
                }
                paint_dust(&mut vfx, 44.0, FLOOR_Y as f32 - 1.0, 18.0, (9.0 - (i - 2) as f32 * 0.8).max(1.5), -1.0, (i - 2) as f32 * 0.12);
            }
            (rx, if i < 2 { 0 } else if i < 10 { 4 } else { 0 }, 118.0, 58.0, if i >= 3 && i <= 7 { 0.44 } else { 0.14 }, "#ffd15c", i == 5 || i == 6, false)
        }
        // ── 4 · 사권 (Coiling Twin-Viper Emerald Qi + Venom Mist!) ─────────
        _ => {
            if i >= 2 && i <= 11 {
                let p = (i - 2) as f32 / 9.0;
                let reach = lerp(24.0, 102.0, (p * 1.5).min(1.0));
                draw_snake_spirit(&mut glow, 60.0, 62.0, reach, p * 2.0, 36, 35, 63);
                draw_snake_spirit(&mut vfx, 60.0, 62.0, reach - 2.0, p * 2.0, 35, 63, 18);
                // Drifting emerald hiss vapor around viper path
                for y in (FLOOR_Y - 24)..FLOOR_Y {
                    for x in 56..168 {
                        let n = fbm2(x as f32 * 0.08 - p * 4.0, y as f32 * 0.14, 808);
                        if n > 0.62 && (x as f32) < 62.0 + reach { c.set_pixel(x, y, 36); }
                    }
                }
                if i == 5 || i == 6 { draw_star(&mut vfx, (60.0 + reach + 10.0) as i32, 62, 10, 5, 17, 63, Some(27)); }
            }
            (52, if i < 2 { 0 } else { 2 }, 114.0, 62.0, if i >= 3 && i <= 9 { 0.42 } else { 0.16 }, "#42ff9e", i == 5, false)
        }
    };

    composite_lut(&mut c, &glow, lut, 0);
    apply_sel_out_dust(&mut vfx, 48);
    draw_monk(&mut c, mx, FLOOR_Y, pose, if cutin { Some((60, 60, 60)) } else { None }, None);
    composite_opaque(&mut c, &vfx, 0);

    let cool_light = matches!(animal, 0 | 2 | 4);
    apply_shared_post(&mut c, temple, pal, lx, ly, li, l_hex, cool_light, use_chroma, cutin, i as f32 / 14.0)?;
    Ok(c)
}

fn write_html_viewer(manifest_json: &str) -> Result<(), String> {
    let html = format!(
        r##"<!DOCTYPE html>
<html lang="ko">
<head>
<meta charset="utf-8">
<title>dotforge — 소림 무학: 여래신장 &amp; 소림오권 (64색 마스터피스)</title>
<style>
  :root {{ --bg:#08070d; --panel:#12101a; --line:#2e283b; --fg:#f5f0e8; --mut:#a89db3; --acc:#ffb838; }}
  * {{ box-sizing:border-box; }}
  body {{ margin:0; padding:18px; font-family:system-ui,-apple-system,sans-serif; background:var(--bg); color:var(--fg); }}
  h1 {{ font-size:19px; margin:0 0 6px; }}
  .sub {{ color:var(--mut); font-size:12.5px; margin-bottom:12px; }}
  .tabs {{ display:flex; gap:6px; flex-wrap:wrap; margin-bottom:12px; }}
  button, select {{ background:#1f1a29; color:var(--fg); border:1px solid var(--line); border-radius:6px; padding:6px 11px; font-size:12px; cursor:pointer; }}
  button.active {{ background:var(--acc); border-color:var(--acc); color:#140c00; font-weight:700; }}
  .card {{ background:var(--panel); border:1px solid var(--line); border-radius:10px; padding:14px; margin-bottom:12px; }}
  .row {{ display:flex; gap:10px; align-items:center; flex-wrap:wrap; margin-bottom:10px; }}
  .badge {{ font:700 11px monospace; padding:3px 9px; border-radius:99px; background:#0d3b2e; color:#6bffb8; }}
  .stageWrap {{ display:flex; gap:16px; flex-wrap:wrap; justify-content:center; align-items:center; background:#050408; border:1px solid var(--line); border-radius:8px; padding:14px; min-height:260px; }}
  canvas.px {{ image-rendering:pixelated; image-rendering:crisp-edges; background:#000; border:1px solid #362e45; }}
  .strip {{ display:flex; gap:5px; overflow-x:auto; padding:6px 0; }}
  .th {{ flex:0 0 auto; cursor:pointer; border:2px solid transparent; border-radius:4px; padding:2px; background:#0b0910; text-align:center; }}
  .th.cur {{ border-color:#ffc83d; }}
  .th em {{ display:block; font:10px monospace; color:var(--mut); font-style:normal; margin-top:2px; }}
  label.chk {{ display:flex; align-items:center; gap:4px; font-size:12px; color:#e0d6eb; cursor:pointer; }}
</style>
</head>
<body>
<h1>소림 절기: 여래신장(如來神掌) &amp; 소림오권(少林五拳) · 64색 융합</h1>
<div class="sub">SNK 타이밍/먼지/섬광 · Retro64 곡선/깃털/3문파 스왑 · Modern 스캔라인 잔상/레이캐스트 광원/컷인 반전/색수차/수면 반사</div>
<div class="tabs" id="tabs"></div>
<div class="card">
  <div class="row">
    <strong id="title"></strong>
    <span class="badge" id="pass"></span>
    <span id="clock" style="margin-left:auto;font:700 12px monospace;color:#ffe88a"></span>
  </div>
  <div class="row">
    <select id="palSel"></select>
    <label class="chk"><input type="checkbox" id="cmp"> 3팔레트 동시 비교</label>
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
DATA.stages.forEach(s => s._px = s.frames.map(r => decodeRLE(r, LEN)));
const FIVE_PX = [].concat(...DATA.stages.slice(1).map(s => s._px));
const TABS = DATA.stages.map(s => ({{ name: s.short, label: s.label, frames: s._px, colors: s.colors, pass: s.gif_pass }}));
TABS.push({{ name: '오권 연계 (70f)', label: '소림오권 연속 시연 (용·호·학·표·사)', frames: FIVE_PX, colors: DATA.reel_colors, pass: DATA.reel_pass }});

let tabIdx = 0, palIdx = 0, cmp = false, playing = true, fi = 0, acc = 0, lastTs = 0;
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
    if (list.length > 1) {{ const cap = document.createElement('div'); cap.style.cssText='font:700 12px monospace;color:#ffe88a;margin-top:6px'; cap.textContent = list[i].name; box.appendChild(cap); }}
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
    let sp_pal = make_pal64("sh_sp64", &SH_SAFFRON_HEX, Some(0))?;
    let pals = [
        ("소림 금강 · Saffron Gold", make_pal64("sh_saffron64", &SH_SAFFRON_HEX, None)?),
        ("청옥 무극 · Jade Mist", make_pal64("sh_jade64", &SH_JADE_HEX, None)?),
        ("흑야 나찰 · Obsidian Violet", make_pal64("sh_obs64", &SH_OBSIDIAN_HEX, None)?),
    ];
    let lut = build_lut_add(&pals[0].1, 0.68);
    let temple = build_temple_courtyard(&pals[0].1)?;

    let mut stages_json = Vec::new();
    let mut poster_tiles = Vec::new();
    println!("=== Shaolin Arts Validation (strict max_colors=64) ===");

    // 1. Buddha's Palm (여래신장, 24f)
    let mut palm_frames = Vec::new();
    for i in 0..24 {
        let sc = render_buddha_frame(&temple, &pals[0].1, &sp_pal, &lut, i)?;
        sc.validate_palette_lock()?;
        palm_frames.push(sc);
    }
    let palm_holds: [usize; 24] = [2, 2, 2, 2, 1, 1, 1, 1, 2, 2, 2, 2, 2, 2, 2, 2, 2, 2, 2, 2, 2, 2, 2, 2];
    save_sheet(&palm_frames, 6, &pals[0].1, &format!("{OUT_DIR}/buddha_palm_sheet.png"), &format!("{OUT_DIR}/buddha_palm_sheet_2x.png"))?;
    save_upscaled_png(&palm_frames[6], format!("{OUT_DIR}/buddha_palm_cutin_4x.png"), 4)?;
    save_upscaled_png(&palm_frames[8], format!("{OUT_DIR}/buddha_palm_peak_4x.png"), 4)?;
    poster_tiles.push(palm_frames[8].clone());
    let mut palm_tl = expand_by_holds(&palm_frames, &palm_holds);
    for _ in 0..2 { palm_tl.push(palm_frames[0].clone()); }
    save_frames_gif(&palm_tl, &[], 4, 2, format!("{OUT_DIR}/buddha_palm_anim.gif"))?;
    let palm_jade: Vec<_> = palm_tl.iter().map(|f| swap_clone(f, &pals[1].1)).collect::<Result<_, _>>()?;
    save_frames_gif(&palm_jade, &[], 4, 2, format!("{OUT_DIR}/buddha_palm_jade_anim.gif"))?;
    let psr = validate_png_file(format!("{OUT_DIR}/buddha_palm_sheet.png"), MAX_COLORS)?;
    let pgr = validate_gif_file(format!("{OUT_DIR}/buddha_palm_anim.gif"), MAX_COLORS)?;
    println!("  여래신장: sheet=({}c, 8-orphan={:.2}%, pass={}) | gif=({}f, max_c={}, delta_max={:.1}%, seam={:.2}x, pass={})",
        psr.unique_colors, psr.true_orphan_8_ratio * 100.0, psr.passed,
        pgr.frame_count, pgr.max_frame_colors, pgr.max_frame_delta_pct, pgr.seam_smoothness_ratio, pgr.passed);
    stages_json.push(json!({
        "id": "buddha_palm", "short": "여래신장(如來)", "label": "절기 · 여래신장 (如來神掌)",
        "colors": psr.unique_colors, "gif_pass": pgr.passed,
        "frames": palm_frames.iter().map(|f| encode_rle64(f.pixels())).collect::<Vec<_>>(),
    }));

    // 2. Shaolin Five Animals (5 forms x 14f = 70f!)
    let animal_defs = [
        ("dragon", "용권(龍)", "소림오권 · 용권 (청룡 번개 나선)", 6usize),
        ("tiger", "호권(虎)", "소림오권 · 호권 (맹호 3연 할퀴기)", 6),
        ("crane", "학권(鶴)", "소림오권 · 학권 (백학 비익 일침)", 5),
        ("leopard", "표권(豹)", "소림오권 · 표권 (표범 잔상 연격)", 5),
        ("snake", "사권(蛇)", "소림오권 · 사권 (독사 쌍나선 기공)", 6),
    ];
    let mut five_frames = Vec::new();
    for (ai, &(id, short, label, pk)) in animal_defs.iter().enumerate() {
        let mut frames = Vec::new();
        for i in 0..14 {
            let sc = render_animal_frame(&temple, &pals[0].1, &sp_pal, &lut, ai, i)?;
            sc.validate_palette_lock()?;
            frames.push(sc);
        }
        save_sheet(&frames, 7, &pals[0].1, &format!("{OUT_DIR}/{id}_sheet.png"), &format!("{OUT_DIR}/{id}_sheet_2x.png"))?;
        save_upscaled_png(&frames[pk], format!("{OUT_DIR}/{id}_peak_4x.png"), 4)?;
        poster_tiles.push(frames[pk].clone());
        let mut tl = frames.clone();
        tl.push(frames[0].clone());
        save_frames_gif(&tl, &[], 5, 2, format!("{OUT_DIR}/{id}_anim.gif"))?;
        let sr = validate_png_file(format!("{OUT_DIR}/{id}_sheet.png"), MAX_COLORS)?;
        let gr = validate_gif_file(format!("{OUT_DIR}/{id}_anim.gif"), MAX_COLORS)?;
        println!("  {short}: sheet=({}c, 8-orphan={:.2}%, pass={}) | gif=({}f, max_c={}, delta_max={:.1}%, seam={:.2}x, pass={})",
            sr.unique_colors, sr.true_orphan_8_ratio * 100.0, sr.passed,
            gr.frame_count, gr.max_frame_colors, gr.max_frame_delta_pct, gr.seam_smoothness_ratio, gr.passed);
        for w in &gr.warnings { println!("    WARN: {w}"); }
        stages_json.push(json!({
            "id": id, "short": short, "label": label,
            "colors": sr.unique_colors, "gif_pass": gr.passed,
            "frames": frames.iter().map(|f| encode_rle64(f.pixels())).collect::<Vec<_>>(),
        }));
        five_frames.extend(frames);
    }

    // Combined 3x2 Poster + Five Animals 70f Reel GIF
    save_sheet(&poster_tiles, 3, &pals[0].1, &format!("{OUT_DIR}/shaolin_poster.png"), &format!("{OUT_DIR}/shaolin_poster_2x.png"))?;
    let mut reel_tl = five_frames.clone();
    reel_tl.push(five_frames[0].clone());
    save_frames_gif(&reel_tl, &[], 5, 2, format!("{OUT_DIR}/shaolin_five_animals_reel.gif"))?;
    let reel_rep = validate_gif_file(format!("{OUT_DIR}/shaolin_five_animals_reel.gif"), MAX_COLORS)?;
    println!("  오권 릴 (70f): max_c={}, delta_max={:.1}%, seam={:.2}x, pass={}",
        reel_rep.max_frame_colors, reel_rep.max_frame_delta_pct, reel_rep.seam_smoothness_ratio, reel_rep.passed);

    let manifest = json!({
        "w": W, "h": H,
        "palettes": pals.iter().map(|(n, p)| json!({"name": n, "colors": pal_hex(p)})).collect::<Vec<_>>(),
        "stages": stages_json,
        "reel_colors": reel_rep.max_frame_colors,
        "reel_pass": reel_rep.passed,
    });
    let manifest_str = serde_json::to_string(&manifest)?;
    fs::write(format!("{OUT_DIR}/manifest.json"), serde_json::to_string_pretty(&manifest)?)?;
    write_html_viewer(&manifest_str)?;
    Ok(())
}
