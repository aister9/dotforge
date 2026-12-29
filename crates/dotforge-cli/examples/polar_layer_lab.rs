use dotforge_core::{
    anim::save_frames_gif,
    dither::OrderedMatrix,
    export::{save_indexed_png, save_rgb_png, save_upscaled_png},
    quantize::RgbaImage,
    raster::fill_rect,
    validate::{validate_gif_file, validate_png_file},
    vfx_graph::{
        build_studio_bg, composite_layer, draw_actor, export_godot_split_sheets, make_pal64,
        render_layer, render_recipe_frame_split, render_recipe_sequence, validate_recipe, ActorKind,
        ArcProfile, BlendMode, DepthMode, Easing, HueId, LayerKind, LayerSpec, LightCue,
        PaletteLuts, TaperSpec, TrajectorySpec, VfxRecipe, DEFAULT_BAR, DEFAULT_FLOOR_Y, DEFAULT_H,
        DEFAULT_MAX_COLORS, DEFAULT_W, PAL_CHRONOS_AZURE, PAL_CRIMSON_INK, PAL_SOLSTICE_JADE,
    },
    IndexedCanvas, Palette,
};
use serde_json::json;
use std::env;
use std::f32::consts::{PI, TAU};
use std::fs;
use std::path::Path;

const OUT_DIR: &str = "output/polar_layer_lab";
const RECIPES_DIR: &str = "scenes/vfx_recipes";
const MAX_COLORS: usize = DEFAULT_MAX_COLORS;
const B64_ALPH: &[u8; 64] = b"0123456789ABCDEFGHIJKLMNOPQRSTUVWXYZabcdefghijklmnopqrstuvwxyz-_";

fn pal_hex(pal: &Palette) -> Vec<String> {
    pal.colors()
        .iter()
        .map(|c| {
            if c.a == 0 {
                "transparent".into()
            } else {
                format!("#{:02x}{:02x}{:02x}", c.r, c.g, c.b)
            }
        })
        .collect()
}

fn bayer8(x: i32, y: i32) -> f32 {
    OrderedMatrix::Bayer8x8.threshold(x.rem_euclid(8) as u32, y.rem_euclid(8) as u32)
}

fn encode_rle64(pixels: &[u8]) -> String {
    let mut out = String::with_capacity(pixels.len() / 2);
    let mut i = 0;
    while i < pixels.len() {
        let v = pixels[i].min(63);
        let mut run = 1usize;
        while i + run < pixels.len() && pixels[i + run].min(63) == v {
            run += 1;
        }
        if !out.is_empty() {
            out.push(',');
        }
        out.push(B64_ALPH[v as usize] as char);
        if run > 1 {
            out.push_str(&run.to_string());
        }
        i += run;
    }
    out
}

fn swap_clone(src: &IndexedCanvas, pal: &Palette) -> Result<IndexedCanvas, String> {
    let mut out = IndexedCanvas::new(src.width(), src.height(), pal.clone(), 0)?;
    out.pixels_mut().copy_from_slice(src.pixels());
    Ok(out)
}

fn bayer_dissolve(a: &IndexedCanvas, b: &IndexedCanvas, t: f32, bar: i32) -> Result<IndexedCanvas, String> {
    let mut out = a.clone();
    let (w, h) = (a.width() as i32, a.height() as i32);
    for y in 0..h {
        for x in 0..w {
            let idx = (y * w + x) as usize;
            out.pixels_mut()[idx] = if y < bar || y >= h - bar || t > bayer8(x, y) {
                b.pixels()[idx]
            } else {
                a.pixels()[idx]
            };
        }
    }
    Ok(out)
}

fn save_sheet(
    frames: &[IndexedCanvas],
    cols: u32,
    w: u32,
    h: u32,
    pal: &Palette,
    p1: &str,
    p2: &str,
) -> Result<(), String> {
    let rows = (frames.len() as u32).div_ceil(cols.max(1));
    let mut sheet = IndexedCanvas::new(w * cols, h * rows, pal.clone(), 0)?;
    for (i, f) in frames.iter().enumerate() {
        let (ox, oy) = ((i as u32 % cols) * w, (i as u32 / cols) * h);
        for y in 0..h as i32 {
            for x in 0..w as i32 {
                if let Some(p) = f.get_pixel(x, y) {
                    sheet.set_pixel(ox as i32 + x, oy as i32 + y, p);
                }
            }
        }
    }
    save_indexed_png(&sheet, p1)?;
    save_upscaled_png(&sheet, p2, 2)?;
    Ok(())
}

// ===========================================================================
// 3×5 Crisp Bitmap Font
// ===========================================================================

fn glyph_3x5(ch: char) -> [u8; 5] {
    match ch.to_ascii_uppercase() {
        'A' => [0b010, 0b101, 0b111, 0b101, 0b101],
        'B' => [0b110, 0b101, 0b110, 0b101, 0b110],
        'C' => [0b011, 0b100, 0b100, 0b100, 0b011],
        'D' => [0b110, 0b101, 0b101, 0b101, 0b110],
        'E' => [0b111, 0b100, 0b110, 0b100, 0b111],
        'F' => [0b111, 0b100, 0b110, 0b100, 0b100],
        'G' => [0b011, 0b100, 0b101, 0b101, 0b011],
        'H' => [0b101, 0b101, 0b111, 0b101, 0b101],
        'I' => [0b111, 0b010, 0b010, 0b010, 0b111],
        'J' => [0b001, 0b001, 0b001, 0b101, 0b010],
        'K' => [0b101, 0b101, 0b110, 0b101, 0b101],
        'L' => [0b100, 0b100, 0b100, 0b100, 0b111],
        'M' => [0b101, 0b111, 0b111, 0b101, 0b101],
        'N' => [0b110, 0b101, 0b101, 0b101, 0b101],
        'O' => [0b010, 0b101, 0b101, 0b101, 0b010],
        'P' => [0b110, 0b101, 0b110, 0b100, 0b100],
        'Q' => [0b010, 0b101, 0b101, 0b111, 0b011],
        'R' => [0b110, 0b101, 0b110, 0b101, 0b101],
        'S' => [0b011, 0b100, 0b010, 0b001, 0b110],
        'T' => [0b111, 0b010, 0b010, 0b010, 0b010],
        'U' => [0b101, 0b101, 0b101, 0b101, 0b111],
        'V' => [0b101, 0b101, 0b101, 0b101, 0b010],
        'W' => [0b101, 0b101, 0b111, 0b111, 0b101],
        'X' => [0b101, 0b101, 0b010, 0b101, 0b101],
        'Y' => [0b101, 0b101, 0b010, 0b010, 0b010],
        'Z' => [0b111, 0b001, 0b010, 0b100, 0b111],
        '0' => [0b111, 0b101, 0b101, 0b101, 0b111],
        '1' => [0b010, 0b110, 0b010, 0b010, 0b111],
        '2' => [0b111, 0b001, 0b111, 0b100, 0b111],
        '3' => [0b111, 0b001, 0b111, 0b001, 0b111],
        '4' => [0b101, 0b101, 0b111, 0b001, 0b001],
        '5' => [0b111, 0b100, 0b111, 0b001, 0b111],
        '6' => [0b111, 0b100, 0b111, 0b101, 0b111],
        '7' => [0b111, 0b001, 0b010, 0b010, 0b010],
        '8' => [0b111, 0b101, 0b111, 0b101, 0b111],
        '9' => [0b111, 0b101, 0b111, 0b001, 0b111],
        '+' => [0b000, 0b010, 0b111, 0b010, 0b000],
        '-' => [0b000, 0b000, 0b111, 0b000, 0b000],
        '.' => [0b000, 0b000, 0b000, 0b000, 0b010],
        ':' => [0b000, 0b010, 0b000, 0b010, 0b000],
        '/' => [0b001, 0b001, 0b010, 0b100, 0b100],
        '(' => [0b010, 0b100, 0b100, 0b100, 0b010],
        ')' => [0b010, 0b001, 0b001, 0b001, 0b010],
        _ => [0, 0, 0, 0, 0],
    }
}

fn draw_text(canvas: &mut IndexedCanvas, mut x: i32, y: i32, text: &str, col: u8, scale: i32) {
    for ch in text.chars() {
        let g = glyph_3x5(ch);
        for (ry, row) in g.iter().enumerate() {
            for rx in 0..3 {
                if (row >> (2 - rx)) & 1 == 1 {
                    fill_rect(canvas, x + rx * scale, y + ry as i32 * scale, scale, scale, col);
                }
            }
        }
        x += 4 * scale;
    }
}

// ===========================================================================
// 5 Core Upgraded Recipes (written to scenes/vfx_recipes/ + combined with 4 pure-JSON recipes!)
// ===========================================================================

fn build_core_recipes() -> Vec<VfxRecipe> {
    vec![
        // 1. Katana 360° Spin Slash — upgraded with wide sumi-e streak_harmonics + MaskErase grooves!
        VfxRecipe {
            id: "katana_360".into(),
            short: "01·회전베기".into(),
            label: "01 · 360° 회전 베기 (Polar 10-Layer + MaskErase)".into(),
            subtitle: "2.5D 앞/뒤 분할 + 수묵 붓결 하모닉 + MaskErase 음영 홈 + 오프셋 보조 원호".into(),
            width: DEFAULT_W,
            height: DEFAULT_H,
            bar: DEFAULT_BAR,
            floor_y: DEFAULT_FLOOR_Y,
            stage_variant: 0,
            with_moon: false,
            actor: ActorKind::Ronin,
            peak_frame: 7,
            frame_count: 20,
            trajectories: vec![TrajectorySpec {
                center: [96.0, 58.0],
                ellipse_scale: [1.0, 0.42],
                tilt_rad: -0.14,
                start_angle: -0.75,
                arc_sweep: TAU,
                clockwise: true,
                swing_duration: 0.36,
                simultaneous: false,
                depth_split: true,
            }],
            light: LightCue {
                color: [228, 74, 52],
                radius: 72.0,
                intensity: 0.40,
                peak_time: 0.36,
                center: [96.0, 62.0],
                reflection_col: 18,
            },
            ca_roi: Some([28, 22, 136, 72]),
            ca_peak_frame: Some(7),
            bloom_strength: 1.0,
            impact: None,
            layers: vec![
                LayerSpec {
                    id: "L0_shadow".into(),
                    label: "L0 · Shadow Bed".into(),
                    traj_index: 0,
                    profile: ArcProfile { radius: 62.0, bulge_amp: 3.5, ..Default::default() },
                    taper: TaperSpec::AsymmetricPower { w_max: 19.0, p_tail: 2.2, p_head: 0.85 },
                    delay: 0.08,
                    lifetime: 0.38,
                    easing: Easing::EaseInQuad,
                    ramp: vec![17, 18, 49],
                    blend: BlendMode::ShadowTint,
                    depth: DepthMode::Both,
                    seed: 11,
                    kind: LayerKind::ShadowArc { radial_shift: 1.5, dither_edge: true },
                },
                LayerSpec {
                    id: "L1_main".into(),
                    label: "L1 · Main Slash".into(),
                    traj_index: 0,
                    profile: ArcProfile { radius: 60.0, bulge_amp: 3.5, ..Default::default() },
                    taper: TaperSpec::AsymmetricPower { w_max: 15.0, p_tail: 2.5, p_head: 0.95 },
                    delay: 0.08,
                    lifetime: 0.34,
                    easing: Easing::EaseInQuad,
                    ramp: vec![18, 19, 20, 21, 22, 23],
                    blend: BlendMode::Opaque,
                    depth: DepthMode::Both,
                    seed: 23,
                    kind: LayerKind::PolarBand {
                        radial_shift: 0.0, warp_amp: 0.8, warp_freq_u: 5.5, warp_scroll: 2.0,
                        dissolve_start: 0.56, dissolve_freq: 10.0, core_bias: 0.78, scanline_step: None,
                    },
                },
                LayerSpec {
                    id: "L3_inner".into(),
                    label: "L3 · Inner Energy".into(),
                    traj_index: 0,
                    profile: ArcProfile { radius: 50.0, bulge_amp: 2.5, ..Default::default() },
                    taper: TaperSpec::AsymmetricPower { w_max: 6.2, p_tail: 2.2, p_head: 1.0 },
                    delay: 0.11,
                    lifetime: 0.30,
                    easing: Easing::EaseOutCubic,
                    ramp: vec![34, 35, 36, 37, 38],
                    blend: BlendMode::HueLockedAdd(HueId::Tertiary),
                    depth: DepthMode::Both,
                    seed: 53,
                    kind: LayerKind::PolarBand {
                        radial_shift: 0.0, warp_amp: 1.4, warp_freq_u: 8.5, warp_scroll: 4.5,
                        dissolve_start: 0.45, dissolve_freq: 14.0, core_bias: 1.0, scanline_step: None,
                    },
                },
                LayerSpec {
                    id: "L4_brush".into(),
                    label: "L4 · Wide Sumi Brush".into(),
                    traj_index: 0,
                    profile: ArcProfile { radius: 58.0, bulge_amp: 3.5, ..Default::default() },
                    taper: TaperSpec::AsymmetricPower { w_max: 14.0, p_tail: 2.3, p_head: 0.9 },
                    delay: 0.09,
                    lifetime: 0.36,
                    easing: Easing::EaseInQuad,
                    ramp: vec![20, 22, 24, 12],
                    blend: BlendMode::Opaque,
                    depth: DepthMode::Both,
                    seed: 71,
                    kind: LayerKind::BrushStrokes {
                        freq_u: 1.4, freq_v: 4.2, threshold: 0.36, scroll_u: 1.2,
                        dissolve_start: 0.44, radial_shift: 0.0, streak_harmonics: 0.55,
                    },
                },
                // NEW Subtract/MaskErase negative-space groove slicer!
                LayerSpec {
                    id: "L4b_groove".into(),
                    label: "L4b · MaskErase Grooves".into(),
                    traj_index: 0,
                    profile: ArcProfile { radius: 57.0, bulge_amp: 3.5, u_start: 0.08, u_end: 0.92, ..Default::default() },
                    taper: TaperSpec::AsymmetricPower { w_max: 10.5, p_tail: 2.2, p_head: 0.95 },
                    delay: 0.09,
                    lifetime: 0.36,
                    easing: Easing::EaseInQuad,
                    ramp: vec![1],
                    blend: BlendMode::MaskErase,
                    depth: DepthMode::Both,
                    seed: 79,
                    kind: LayerKind::MaskCutoutArc {
                        radial_shift: -1.5, groove_count: 2, groove_duty: 0.20, freq_u: 3.5,
                    },
                },
                LayerSpec {
                    id: "L2_edge".into(),
                    label: "L2 · Cutting Edge".into(),
                    traj_index: 0,
                    profile: ArcProfile { radius: 60.0, bulge_amp: 3.5, ..Default::default() },
                    taper: TaperSpec::Uniform { w: 2.0 },
                    delay: 0.08,
                    lifetime: 0.27,
                    easing: Easing::EaseInQuad,
                    ramp: vec![23, 24, 12, 11],
                    blend: BlendMode::Opaque,
                    depth: DepthMode::Both,
                    seed: 37,
                    kind: LayerKind::CuttingEdge { sigma: 1.25, radial_shift: 0.3, doppler_bias: 0.22 },
                },
                LayerSpec {
                    id: "L5a_sec_outer".into(),
                    label: "L5 · Secondary Arc A".into(),
                    traj_index: 0,
                    profile: ArcProfile { radius: 70.0, bulge_amp: 2.5, offset_xy: [7.5, -5.0], u_start: 0.14, u_end: 0.68, ..Default::default() },
                    taper: TaperSpec::SinGamma { w_max: 3.2, gamma: 1.15 },
                    delay: 0.11,
                    lifetime: 0.28,
                    easing: Easing::EaseOutCubic,
                    ramp: vec![45, 46, 47, 11],
                    blend: BlendMode::Opaque,
                    depth: DepthMode::Both,
                    seed: 89,
                    kind: LayerKind::PolarBand {
                        radial_shift: 0.0, warp_amp: 0.7, warp_freq_u: 6.0, warp_scroll: 3.0,
                        dissolve_start: 0.55, dissolve_freq: 12.0, core_bias: 0.62, scanline_step: None,
                    },
                },
                LayerSpec {
                    id: "L5b_sec_inner".into(),
                    label: "L5 · Secondary Arc B".into(),
                    traj_index: 0,
                    profile: ArcProfile { radius: 40.0, bulge_amp: 2.5, offset_xy: [-11.0, 4.5], u_start: 0.16, u_end: 0.80, ..Default::default() },
                    taper: TaperSpec::AsymmetricPower { w_max: 4.0, p_tail: 1.8, p_head: 0.85 },
                    delay: 0.13,
                    lifetime: 0.32,
                    easing: Easing::EaseOutCubic,
                    ramp: vec![28, 29, 30, 31, 32],
                    blend: BlendMode::Opaque,
                    depth: DepthMode::Both,
                    seed: 103,
                    kind: LayerKind::PolarBand {
                        radial_shift: 0.0, warp_amp: 0.8, warp_freq_u: 7.0, warp_scroll: 2.0,
                        dissolve_start: 0.48, dissolve_freq: 11.0, core_bias: 0.7, scanline_step: None,
                    },
                },
                LayerSpec {
                    id: "L6_sparks".into(),
                    label: "L6 · Tangential Sparks".into(),
                    traj_index: 0,
                    profile: ArcProfile { radius: 61.0, bulge_amp: 3.5, ..Default::default() },
                    taper: TaperSpec::Uniform { w: 1.0 },
                    delay: 0.09,
                    lifetime: 0.55,
                    easing: Easing::EaseOutCubic,
                    ramp: vec![20, 22, 24, 12, 11],
                    blend: BlendMode::Opaque,
                    depth: DepthMode::Front,
                    seed: 131,
                    kind: LayerKind::TangentialSparks {
                        count: 46, speed_min: 10.0, speed_max: 24.0, radial_drift: 9.0,
                        streak_len: 4.2, spark_life: 0.36, emit_r_jitter: 5.0, inward_mode: false,
                    },
                },
                LayerSpec {
                    id: "L7_glow".into(),
                    label: "L7 · Hue-Locked Glow".into(),
                    traj_index: 0,
                    profile: ArcProfile { radius: 60.0, bulge_amp: 3.5, ..Default::default() },
                    taper: TaperSpec::AsymmetricPower { w_max: 11.0, p_tail: 2.5, p_head: 0.85 },
                    delay: 0.08,
                    lifetime: 0.36,
                    easing: Easing::EaseInQuad,
                    ramp: vec![17, 18, 19, 20, 21, 22],
                    blend: BlendMode::HueLockedAdd(HueId::Primary),
                    depth: DepthMode::Both,
                    seed: 149,
                    kind: LayerKind::GlowHalo {
                        spread: 9.0, strength: 0.52, radial_shift: 0.5,
                        point_mode: false, point_radius: 0.0, use_bayer: true,
                    },
                },
                LayerSpec {
                    id: "L8_anticipation".into(),
                    label: "L8 · Blade Glint".into(),
                    traj_index: 0,
                    profile: ArcProfile { radius: 16.0, offset_xy: [0.0, -3.0], ..Default::default() },
                    taper: TaperSpec::Uniform { w: 1.0 },
                    delay: 0.01,
                    lifetime: 0.13,
                    easing: Easing::EaseInQuad,
                    ramp: vec![23, 24, 12, 11],
                    blend: BlendMode::Opaque,
                    depth: DepthMode::Front,
                    seed: 163,
                    kind: LayerKind::AnticipationCore { r_start: 6.0, r_end: 0.5, at_arc_start: true, star_arms: 4, flash_boost: 5.5 },
                },
                LayerSpec {
                    id: "L8_smoke".into(),
                    label: "L8 · Floor Dust Wake".into(),
                    traj_index: 0,
                    profile: ArcProfile { radius: 42.0, offset_xy: [0.0, 20.0], ..Default::default() },
                    taper: TaperSpec::Uniform { w: 1.0 },
                    delay: 0.36,
                    lifetime: 0.52,
                    easing: Easing::EaseOutCubic,
                    ramp: vec![49, 50, 51, 52, 18],
                    blend: BlendMode::Opaque,
                    depth: DepthMode::Back,
                    seed: 179,
                    kind: LayerKind::DissolveSmoke { count: 10, rise_speed: 5.5, spread_r: 44.0, puff_radius: 4.8, lit_from_below: true },
                },
            ],
        },
        // 2. Chrono Rewind Sigil
        VfxRecipe {
            id: "chrono_sigil".into(),
            short: "02·역행마법진".into(),
            label: "02 · 시간 역행 마법진 (Chronos Rewind Sigil)".into(),
            subtitle: "역회전 시계 눈금 + 시침/분침 + 이중 내접 다각형 + 중심 흡수 파티클".into(),
            width: DEFAULT_W,
            height: DEFAULT_H,
            bar: DEFAULT_BAR,
            floor_y: DEFAULT_FLOOR_Y,
            stage_variant: 1,
            with_moon: false,
            actor: ActorKind::ChronoMage,
            peak_frame: 10,
            frame_count: 20,
            trajectories: vec![TrajectorySpec {
                center: [96.0, 58.0],
                ellipse_scale: [1.0, 0.72],
                tilt_rad: 0.0,
                start_angle: -PI * 0.5,
                arc_sweep: TAU,
                clockwise: false,
                swing_duration: 0.28,
                simultaneous: false,
                depth_split: false,
            }],
            light: LightCue {
                color: [56, 188, 232],
                radius: 72.0,
                intensity: 0.40,
                peak_time: 0.50,
                center: [96.0, 58.0],
                reflection_col: 26,
            },
            ca_roi: None,
            ca_peak_frame: None,
            bloom_strength: 1.0,
            impact: None,
            layers: vec![
                LayerSpec {
                    id: "clock_glow".into(), label: "Sigil Glow Bed".into(), traj_index: 0,
                    profile: ArcProfile { radius: 44.0, ..Default::default() },
                    taper: TaperSpec::Uniform { w: 1.0 }, delay: 0.05, lifetime: 0.85,
                    easing: Easing::SpikeDecay, ramp: vec![25, 26, 27, 28, 29],
                    blend: BlendMode::HueLockedAdd(HueId::Secondary), depth: DepthMode::Back, seed: 201,
                    kind: LayerKind::GlowHalo { spread: 12.0, strength: 0.55, radial_shift: 0.0, point_mode: true, point_radius: 56.0, use_bayer: true },
                },
                LayerSpec {
                    id: "rune_clock".into(), label: "Counter-Rotating Clock".into(), traj_index: 0,
                    profile: ArcProfile { radius: 46.0, ..Default::default() },
                    taper: TaperSpec::Uniform { w: 1.0 }, delay: 0.04, lifetime: 0.88,
                    easing: Easing::Linear, ramp: vec![27, 28, 29, 30, 31, 32],
                    blend: BlendMode::Opaque, depth: DepthMode::Back, seed: 211,
                    kind: LayerKind::RuneClock { radius: 46.0, ticks: 12, tick_len: 7.0, ring_w: 2.2, poly_sides: 3, poly_sides_inner: 4, rot_speed: -0.25 },
                },
                LayerSpec {
                    id: "vortex_arms".into(), label: "Rewind Vortex".into(), traj_index: 0,
                    profile: ArcProfile { radius: 38.0, ..Default::default() },
                    taper: TaperSpec::Uniform { w: 1.0 }, delay: 0.10, lifetime: 0.78,
                    easing: Easing::EaseInOutSine, ramp: vec![26, 27, 28, 29, 30, 31],
                    blend: BlendMode::HueLockedAdd(HueId::Secondary), depth: DepthMode::Front, seed: 227,
                    kind: LayerKind::SpiralVortex { arms: 4, r_inner: 4.0, r_outer: 42.0, twist: 0.9, arm_sharpness: 3.4, rot_speed: -0.5, inward_scroll: -0.6 },
                },
                LayerSpec {
                    id: "rewind_arc_a".into(), label: "Rewind Arc A".into(), traj_index: 0,
                    profile: ArcProfile { radius: 50.0, bulge_amp: 2.5, u_start: 0.0, u_end: 0.82, ..Default::default() },
                    taper: TaperSpec::AsymmetricPower { w_max: 4.8, p_tail: 2.6, p_head: 0.55 },
                    delay: 0.08, lifetime: 0.52, easing: Easing::EaseInQuad, ramp: vec![28, 29, 30, 31, 32, 11],
                    blend: BlendMode::Opaque, depth: DepthMode::Front, seed: 239,
                    kind: LayerKind::PolarBand { radial_shift: 0.0, warp_amp: 0.6, warp_freq_u: 5.0, warp_scroll: -2.0, dissolve_start: 0.55, dissolve_freq: 10.0, core_bias: 0.7, scanline_step: None },
                },
                LayerSpec {
                    id: "rewind_arc_b".into(), label: "Rewind Arc B".into(), traj_index: 0,
                    profile: ArcProfile { radius: 34.0, bulge_amp: 1.5, offset_xy: [3.0, -2.0], reverse_dir: true, u_start: 0.08, u_end: 0.78, ..Default::default() },
                    taper: TaperSpec::SinGamma { w_max: 3.6, gamma: 1.4 },
                    delay: 0.16, lifetime: 0.48, easing: Easing::EaseOutCubic, ramp: vec![35, 36, 37, 38, 39],
                    blend: BlendMode::HueLockedAdd(HueId::Tertiary), depth: DepthMode::Front, seed: 251,
                    kind: LayerKind::PolarBand { radial_shift: 0.0, warp_amp: 0.8, warp_freq_u: 6.0, warp_scroll: 2.5, dissolve_start: 0.52, dissolve_freq: 11.0, core_bias: 0.85, scanline_step: None },
                },
                LayerSpec {
                    id: "inward_sparks".into(), label: "Inward Sparks".into(), traj_index: 0,
                    profile: ArcProfile { radius: 52.0, ..Default::default() },
                    taper: TaperSpec::Uniform { w: 1.0 }, delay: 0.06, lifetime: 0.82,
                    easing: Easing::EaseInQuad, ramp: vec![29, 30, 31, 32, 11],
                    blend: BlendMode::Opaque, depth: DepthMode::Front, seed: 263,
                    kind: LayerKind::TangentialSparks { count: 42, speed_min: 6.0, speed_max: 14.0, radial_drift: 0.0, streak_len: 3.0, spark_life: 0.46, emit_r_jitter: 8.0, inward_mode: true },
                },
                LayerSpec {
                    id: "core_pulse".into(), label: "Chrono Core Flash".into(), traj_index: 0,
                    profile: ArcProfile { radius: 0.0, ..Default::default() },
                    taper: TaperSpec::Uniform { w: 1.0 }, delay: 0.30, lifetime: 0.42,
                    easing: Easing::EaseInOutSine, ramp: vec![29, 30, 31, 32, 11],
                    blend: BlendMode::Opaque, depth: DepthMode::Front, seed: 277,
                    kind: LayerKind::AnticipationCore { r_start: 10.0, r_end: 1.5, at_arc_start: false, star_arms: 4, flash_boost: 7.5 },
                },
            ],
        },
        // 3. Arcane Nova Explosion — upgraded with REAL integer pixel DistortionRing!
        VfxRecipe {
            id: "arcane_nova".into(),
            short: "03·마법폭발".into(),
            label: "03 · 마법 폭발 타임라인 (+ 정수 굴절 Distortion)".into(),
            subtitle: "응축 → 플라즈마 코어·섬광 → 2.5D 충격파 + 배경 정수 굴절 링 → 입자·연기".into(),
            width: DEFAULT_W,
            height: DEFAULT_H,
            bar: DEFAULT_BAR,
            floor_y: DEFAULT_FLOOR_Y,
            stage_variant: 2,
            with_moon: false,
            actor: ActorKind::None,
            peak_frame: 6,
            frame_count: 20,
            trajectories: vec![TrajectorySpec {
                center: [96.0, 62.0],
                ellipse_scale: [1.0, 0.92],
                tilt_rad: 0.0,
                start_angle: 0.0,
                arc_sweep: TAU,
                clockwise: true,
                swing_duration: 0.02,
                simultaneous: true,
                depth_split: false,
            }],
            light: LightCue {
                color: [232, 148, 56],
                radius: 68.0,
                intensity: 0.40,
                peak_time: 0.28,
                center: [96.0, 62.0],
                reflection_col: 43,
            },
            ca_roi: Some([44, 18, 104, 82]),
            ca_peak_frame: Some(5),
            bloom_strength: 1.0,
            impact: None,
            layers: vec![
                LayerSpec {
                    id: "nova_anticipate".into(), label: "Contraction".into(), traj_index: 0,
                    profile: ArcProfile::default(), taper: TaperSpec::Uniform { w: 1.0 },
                    delay: 0.0, lifetime: 0.22, easing: Easing::EaseInQuad, ramp: vec![37, 38, 46, 12, 11],
                    blend: BlendMode::Opaque, depth: DepthMode::Front, seed: 307,
                    kind: LayerKind::AnticipationCore { r_start: 24.0, r_end: 2.0, at_arc_start: false, star_arms: 4, flash_boost: 7.0 },
                },
                LayerSpec {
                    id: "nova_smoke".into(), label: "Residual Smoke".into(), traj_index: 0,
                    profile: ArcProfile::default(), taper: TaperSpec::Uniform { w: 1.0 },
                    delay: 0.28, lifetime: 0.64, easing: Easing::EaseOutCubic, ramp: vec![49, 50, 51, 52, 53, 21, 23],
                    blend: BlendMode::Opaque, depth: DepthMode::Back, seed: 317,
                    kind: LayerKind::DissolveSmoke { count: 14, rise_speed: 15.0, spread_r: 28.0, puff_radius: 7.5, lit_from_below: true },
                },
                LayerSpec {
                    id: "nova_glow".into(), label: "Glow Halo".into(), traj_index: 0,
                    profile: ArcProfile::default(), taper: TaperSpec::Uniform { w: 1.0 },
                    delay: 0.19, lifetime: 0.44, easing: Easing::SpikeDecay, ramp: vec![17, 19, 21, 44, 45, 46],
                    blend: BlendMode::HueLockedAdd(HueId::Gold), depth: DepthMode::Back, seed: 331,
                    kind: LayerKind::GlowHalo { spread: 14.0, strength: 0.56, radial_shift: 0.0, point_mode: true, point_radius: 42.0, use_bayer: true },
                },
                LayerSpec {
                    id: "nova_shock_ground".into(), label: "Shockwave Ring".into(), traj_index: 0,
                    profile: ArcProfile { offset_xy: [0.0, 12.0], override_scale: Some([1.0, 0.34]), ..Default::default() },
                    taper: TaperSpec::Uniform { w: 1.0 }, delay: 0.21, lifetime: 0.44,
                    easing: Easing::EaseOutQuart, ramp: vec![20, 22, 46, 47, 11],
                    blend: BlendMode::Opaque, depth: DepthMode::Front, seed: 347,
                    kind: LayerKind::ExpandingRing { r_start: 8.0, r_end: 74.0, thickness: 4.5, wave_amp: 0.9, wave_freq: 6.0, dash_count: 0, dash_duty: 1.0, rot_speed: 0.0 },
                },
                LayerSpec {
                    id: "nova_refract".into(), label: "Integer Refraction Ring".into(), traj_index: 0,
                    profile: ArcProfile { override_scale: Some([1.0, 0.88]), ..Default::default() },
                    taper: TaperSpec::Uniform { w: 1.0 }, delay: 0.22, lifetime: 0.40,
                    easing: Easing::EaseOutCubic, ramp: vec![32],
                    blend: BlendMode::Opaque, depth: DepthMode::Front, seed: 353,
                    kind: LayerKind::DistortionRing { r_start: 10.0, r_end: 58.0, thickness: 8.0, shift_px: 3, tangent_twist: 0.22, crest_col: Some(31) },
                },
                LayerSpec {
                    id: "nova_core_ball".into(), label: "Plasma Core".into(), traj_index: 0,
                    profile: ArcProfile::default(), taper: TaperSpec::Uniform { w: 1.0 },
                    delay: 0.20, lifetime: 0.22, easing: Easing::SpikeDecay, ramp: vec![19, 21, 22, 46, 12, 11],
                    blend: BlendMode::Opaque, depth: DepthMode::Front, seed: 359,
                    kind: LayerKind::RadialSpokes { rays: 8, r_inner: 13.0, r_outer: 19.0, sharpness: 1.8, rot_speed: -0.35, aspect_bias: 0.25 },
                },
                LayerSpec {
                    id: "nova_flash".into(), label: "Star Flash".into(), traj_index: 0,
                    profile: ArcProfile::default(), taper: TaperSpec::Uniform { w: 1.0 },
                    delay: 0.20, lifetime: 0.19, easing: Easing::SpikeDecay, ramp: vec![22, 45, 46, 47, 12, 11],
                    blend: BlendMode::Opaque, depth: DepthMode::Front, seed: 367,
                    kind: LayerKind::RadialSpokes { rays: 8, r_inner: 8.0, r_outer: 46.0, sharpness: 16.0, rot_speed: 0.16, aspect_bias: 0.55 },
                },
                LayerSpec {
                    id: "nova_sparks".into(), label: "Radial Sparks".into(), traj_index: 0,
                    profile: ArcProfile { radius: 8.0, ..Default::default() }, taper: TaperSpec::Uniform { w: 1.0 },
                    delay: 0.22, lifetime: 0.62, easing: Easing::EaseOutQuart, ramp: vec![20, 22, 46, 12, 11],
                    blend: BlendMode::Opaque, depth: DepthMode::Front, seed: 383,
                    kind: LayerKind::TangentialSparks { count: 54, speed_min: 10.0, speed_max: 24.0, radial_drift: 48.0, streak_len: 5.5, spark_life: 0.56, emit_r_jitter: 4.0, inward_mode: false },
                },
            ],
        },
        // 4. Void Blackhole
        VfxRecipe {
            id: "void_blackhole".into(),
            short: "04·블랙홀".into(),
            label: "04 · 사건의 지평선 & 강착 원반 (Black Hole)".into(),
            subtitle: "나선 소용돌이 + 중력 렌즈 상단 아크 + 사건의 지평선 마스크 + 도플러 광자링".into(),
            width: DEFAULT_W,
            height: DEFAULT_H,
            bar: DEFAULT_BAR,
            floor_y: DEFAULT_FLOOR_Y,
            stage_variant: 2,
            with_moon: false,
            actor: ActorKind::None,
            peak_frame: 9,
            frame_count: 20,
            trajectories: vec![TrajectorySpec {
                center: [96.0, 56.0],
                ellipse_scale: [1.0, 0.36],
                tilt_rad: -0.20,
                start_angle: 0.0,
                arc_sweep: TAU,
                clockwise: true,
                swing_duration: 0.08,
                simultaneous: true,
                depth_split: false,
            }],
            light: LightCue {
                color: [164, 84, 220],
                radius: 72.0,
                intensity: 0.40,
                peak_time: 0.50,
                center: [96.0, 56.0],
                reflection_col: 34,
            },
            ca_roi: None,
            ca_peak_frame: None,
            bloom_strength: 1.0,
            impact: None,
            layers: vec![
                LayerSpec {
                    id: "bh_lens_glow".into(), label: "Lensing Halo".into(), traj_index: 0,
                    profile: ArcProfile { override_scale: Some([1.0, 0.96]), override_tilt: Some(0.0), ..Default::default() },
                    taper: TaperSpec::Uniform { w: 1.0 }, delay: 0.0, lifetime: 1.0,
                    easing: Easing::Linear, ramp: vec![33, 34, 35, 36, 37, 38],
                    blend: BlendMode::HueLockedAdd(HueId::Tertiary), depth: DepthMode::Back, seed: 401,
                    kind: LayerKind::GlowHalo { spread: 14.0, strength: 0.52, radial_shift: 0.0, point_mode: true, point_radius: 44.0, use_bayer: true },
                },
                LayerSpec {
                    id: "bh_lens_top".into(), label: "Top Lens Arc".into(), traj_index: 0,
                    profile: ArcProfile { radius: 26.0, bulge_amp: 3.0, offset_xy: [0.0, -3.0], u_start: 0.0, u_end: 0.52, override_scale: Some([1.0, 0.92]), override_tilt: Some(-0.20), reverse_dir: true },
                    taper: TaperSpec::SinGamma { w_max: 7.0, gamma: 0.85 }, delay: 0.0, lifetime: 1.0,
                    easing: Easing::Linear, ramp: vec![34, 36, 37, 38, 23, 24],
                    blend: BlendMode::Opaque, depth: DepthMode::Back, seed: 419,
                    kind: LayerKind::PolarBand { radial_shift: 0.0, warp_amp: 1.2, warp_freq_u: 5.0, warp_scroll: 1.8, dissolve_start: 1.1, dissolve_freq: 10.0, core_bias: 0.72, scanline_step: None },
                },
                LayerSpec {
                    id: "bh_accretion".into(), label: "Accretion Disk Vortex".into(), traj_index: 0,
                    profile: ArcProfile { radius: 58.0, ..Default::default() },
                    taper: TaperSpec::Uniform { w: 1.0 }, delay: 0.0, lifetime: 1.0,
                    easing: Easing::Linear, ramp: vec![34, 35, 36, 38, 22, 23, 24, 12],
                    blend: BlendMode::Opaque, depth: DepthMode::Front, seed: 431,
                    kind: LayerKind::SpiralVortex { arms: 3, r_inner: 15.0, r_outer: 66.0, twist: 1.45, arm_sharpness: 2.3, rot_speed: 1.0, inward_scroll: 1.0 },
                },
                LayerSpec {
                    id: "bh_horizon".into(), label: "Event Horizon Cutout".into(), traj_index: 0,
                    profile: ArcProfile::default(), taper: TaperSpec::Uniform { w: 1.0 },
                    delay: 0.0, lifetime: 1.0, easing: Easing::Linear, ramp: vec![1],
                    blend: BlendMode::Opaque, depth: DepthMode::Front, seed: 443,
                    kind: LayerKind::MaskSphere { radius: 14.0, rim_width: 0.95, rim_col: 23 },
                },
                LayerSpec {
                    id: "bh_photon_edge".into(), label: "Doppler Photon Ring".into(), traj_index: 0,
                    profile: ArcProfile { radius: 18.0, bulge_amp: 0.8, override_scale: Some([1.0, 0.98]), override_tilt: Some(0.0), ..Default::default() },
                    taper: TaperSpec::Uniform { w: 1.0 }, delay: 0.0, lifetime: 1.0,
                    easing: Easing::Linear, ramp: vec![38, 23, 24, 12, 11],
                    blend: BlendMode::Opaque, depth: DepthMode::Front, seed: 457,
                    kind: LayerKind::CuttingEdge { sigma: 1.25, radial_shift: -2.0, doppler_bias: 0.78 },
                },
                LayerSpec {
                    id: "bh_front_band".into(), label: "Front Accretion Ribbon".into(), traj_index: 0,
                    profile: ArcProfile { radius: 44.0, bulge_amp: 2.0, u_start: 0.04, u_end: 0.48, ..Default::default() },
                    taper: TaperSpec::SinGamma { w_max: 7.5, gamma: 0.9 }, delay: 0.0, lifetime: 1.0,
                    easing: Easing::Linear, ramp: vec![36, 37, 22, 23, 24, 11],
                    blend: BlendMode::Opaque, depth: DepthMode::Front, seed: 467,
                    kind: LayerKind::BrushStrokes { freq_u: 1.6, freq_v: 4.8, threshold: 0.30, scroll_u: 1.6, dissolve_start: 1.2, radial_shift: 0.0, streak_harmonics: 0.35 },
                },
                LayerSpec {
                    id: "bh_infall".into(), label: "Infall Sparks".into(), traj_index: 0,
                    profile: ArcProfile { radius: 64.0, ..Default::default() },
                    taper: TaperSpec::Uniform { w: 1.0 }, delay: 0.0, lifetime: 1.0,
                    easing: Easing::EaseInQuad, ramp: vec![38, 39, 24, 12, 11],
                    blend: BlendMode::Opaque, depth: DepthMode::Front, seed: 479,
                    kind: LayerKind::TangentialSparks { count: 42, speed_min: 8.0, speed_max: 16.0, radial_drift: 0.0, streak_len: 3.5, spark_life: 0.48, emit_r_jitter: 10.0, inward_mode: true },
                },
            ],
        },
        // 5. Twin-Trajectory Crescent Slash
        VfxRecipe {
            id: "ember_crescent".into(),
            short: "05·이단참격".into(),
            label: "05 · 이단 교차 참격 (Twin-Trajectory Slash)".into(),
            subtitle: "동일 극좌표 연산자 재사용 · 시차 교차 이중 궤적 + MaskErase 홈 + 교점 플래시".into(),
            width: DEFAULT_W,
            height: DEFAULT_H,
            bar: DEFAULT_BAR,
            floor_y: DEFAULT_FLOOR_Y,
            stage_variant: 4,
            with_moon: false,
            actor: ActorKind::Ronin,
            peak_frame: 8,
            frame_count: 20,
            trajectories: vec![
                TrajectorySpec { center: [94.0, 56.0], ellipse_scale: [1.05, 0.56], tilt_rad: -0.45, start_angle: -2.5, arc_sweep: 3.6, clockwise: true, swing_duration: 0.22, simultaneous: false, depth_split: false },
                TrajectorySpec { center: [100.0, 62.0], ellipse_scale: [1.15, 0.44], tilt_rad: 0.26, start_angle: 2.3, arc_sweep: 3.9, clockwise: false, swing_duration: 0.24, simultaneous: false, depth_split: true },
            ],
            light: LightCue { color: [56, 208, 152], radius: 72.0, intensity: 0.40, peak_time: 0.40, center: [98.0, 58.0], reflection_col: 57 },
            ca_roi: Some([26, 16, 140, 80]),
            ca_peak_frame: Some(8),
            bloom_strength: 1.0,
            impact: None,
            layers: vec![
                LayerSpec {
                    id: "c1_body".into(), label: "Cut 1 · Jade Body".into(), traj_index: 0,
                    profile: ArcProfile { radius: 52.0, bulge_amp: 4.0, ..Default::default() },
                    taper: TaperSpec::AsymmetricPower { w_max: 13.5, p_tail: 2.6, p_head: 0.95 },
                    delay: 0.06, lifetime: 0.32, easing: Easing::EaseInQuad, ramp: vec![57, 58, 59, 60, 61, 62],
                    blend: BlendMode::Opaque, depth: DepthMode::Front, seed: 503,
                    kind: LayerKind::PolarBand { radial_shift: 0.0, warp_amp: 1.0, warp_freq_u: 5.0, warp_scroll: 2.5, dissolve_start: 0.5, dissolve_freq: 10.0, core_bias: 0.72, scanline_step: None },
                },
                LayerSpec {
                    id: "c1_brush".into(), label: "Cut 1 · Brush".into(), traj_index: 0,
                    profile: ArcProfile { radius: 51.0, bulge_amp: 4.0, ..Default::default() },
                    taper: TaperSpec::AsymmetricPower { w_max: 12.0, p_tail: 2.3, p_head: 0.9 },
                    delay: 0.08, lifetime: 0.34, easing: Easing::EaseInQuad, ramp: vec![59, 60, 61, 63],
                    blend: BlendMode::Opaque, depth: DepthMode::Front, seed: 521,
                    kind: LayerKind::BrushStrokes { freq_u: 1.4, freq_v: 4.4, threshold: 0.36, scroll_u: 1.2, dissolve_start: 0.42, radial_shift: 0.0, streak_harmonics: 0.48 },
                },
                LayerSpec {
                    id: "c1_edge".into(), label: "Cut 1 · Edge".into(), traj_index: 0,
                    profile: ArcProfile { radius: 52.0, bulge_amp: 4.0, ..Default::default() },
                    taper: TaperSpec::Uniform { w: 2.0 }, delay: 0.06, lifetime: 0.26,
                    easing: Easing::EaseInQuad, ramp: vec![61, 62, 63, 11],
                    blend: BlendMode::Opaque, depth: DepthMode::Front, seed: 509,
                    kind: LayerKind::CuttingEdge { sigma: 1.2, radial_shift: 0.2, doppler_bias: 0.15 },
                },
                LayerSpec {
                    id: "c2_glow".into(), label: "Cut 2 · Glow".into(), traj_index: 1,
                    profile: ArcProfile { radius: 58.0, bulge_amp: 4.5, ..Default::default() },
                    taper: TaperSpec::AsymmetricPower { w_max: 12.0, p_tail: 2.5, p_head: 0.5 },
                    delay: 0.22, lifetime: 0.38, easing: Easing::EaseInQuad, ramp: vec![17, 18, 19, 20, 21, 22],
                    blend: BlendMode::HueLockedAdd(HueId::Primary), depth: DepthMode::Both, seed: 541,
                    kind: LayerKind::GlowHalo { spread: 9.0, strength: 0.55, radial_shift: 0.0, point_mode: false, point_radius: 0.0, use_bayer: true },
                },
                LayerSpec {
                    id: "c2_body".into(), label: "Cut 2 · Crimson Body".into(), traj_index: 1,
                    profile: ArcProfile { radius: 58.0, bulge_amp: 4.5, ..Default::default() },
                    taper: TaperSpec::AsymmetricPower { w_max: 15.0, p_tail: 2.6, p_head: 0.95 },
                    delay: 0.22, lifetime: 0.34, easing: Easing::EaseInQuad, ramp: vec![18, 19, 20, 21, 22, 23],
                    blend: BlendMode::Opaque, depth: DepthMode::Both, seed: 557,
                    kind: LayerKind::PolarBand { radial_shift: 0.0, warp_amp: 1.2, warp_freq_u: 5.5, warp_scroll: 2.4, dissolve_start: 0.52, dissolve_freq: 10.5, core_bias: 0.72, scanline_step: None },
                },
                LayerSpec {
                    id: "c2_groove".into(), label: "Cut 2 · MaskErase Groove".into(), traj_index: 1,
                    profile: ArcProfile { radius: 57.0, bulge_amp: 4.5, u_start: 0.06, u_end: 0.92, ..Default::default() },
                    taper: TaperSpec::AsymmetricPower { w_max: 10.0, p_tail: 2.2, p_head: 0.95 },
                    delay: 0.23, lifetime: 0.34, easing: Easing::EaseInQuad, ramp: vec![1],
                    blend: BlendMode::MaskErase, depth: DepthMode::Both, seed: 563,
                    kind: LayerKind::MaskCutoutArc { radial_shift: -1.5, groove_count: 2, groove_duty: 0.20, freq_u: 3.5 },
                },
                LayerSpec {
                    id: "c2_brush".into(), label: "Cut 2 · Brush".into(), traj_index: 1,
                    profile: ArcProfile { radius: 57.0, bulge_amp: 4.5, ..Default::default() },
                    taper: TaperSpec::AsymmetricPower { w_max: 12.5, p_tail: 2.5, p_head: 0.9 },
                    delay: 0.23, lifetime: 0.36, easing: Easing::EaseInQuad, ramp: vec![20, 22, 46, 12],
                    blend: BlendMode::Opaque, depth: DepthMode::Both, seed: 577,
                    kind: LayerKind::BrushStrokes { freq_u: 1.45, freq_v: 4.4, threshold: 0.36, scroll_u: 1.2, dissolve_start: 0.42, radial_shift: 0.0, streak_harmonics: 0.5 },
                },
                LayerSpec {
                    id: "c2_edge".into(), label: "Cut 2 · Edge".into(), traj_index: 1,
                    profile: ArcProfile { radius: 58.0, bulge_amp: 4.5, ..Default::default() },
                    taper: TaperSpec::Uniform { w: 2.0 }, delay: 0.22, lifetime: 0.28,
                    easing: Easing::EaseInQuad, ramp: vec![23, 24, 12, 11],
                    blend: BlendMode::Opaque, depth: DepthMode::Both, seed: 569,
                    kind: LayerKind::CuttingEdge { sigma: 1.25, radial_shift: 0.2, doppler_bias: 0.2 },
                },
                LayerSpec {
                    id: "c2_cross_glint".into(), label: "Crossing Flash".into(), traj_index: 1,
                    profile: ArcProfile { offset_xy: [44.0, -8.0], ..Default::default() },
                    taper: TaperSpec::Uniform { w: 1.0 }, delay: 0.34, lifetime: 0.16,
                    easing: Easing::SpikeDecay, ramp: vec![61, 46, 12, 11],
                    blend: BlendMode::Opaque, depth: DepthMode::Front, seed: 581,
                    kind: LayerKind::AnticipationCore { r_start: 6.0, r_end: 1.0, at_arc_start: false, star_arms: 4, flash_boost: 9.0 },
                },
                LayerSpec {
                    id: "c2_sparks".into(), label: "Crossing Sparks".into(), traj_index: 1,
                    profile: ArcProfile { radius: 58.0, bulge_amp: 4.5, ..Default::default() },
                    taper: TaperSpec::Uniform { w: 1.0 }, delay: 0.22, lifetime: 0.56,
                    easing: Easing::EaseOutCubic, ramp: vec![61, 22, 46, 12, 11],
                    blend: BlendMode::Opaque, depth: DepthMode::Front, seed: 587,
                    kind: LayerKind::TangentialSparks { count: 44, speed_min: 10.0, speed_max: 24.0, radial_drift: 10.0, streak_len: 4.4, spark_life: 0.38, emit_r_jitter: 5.0, inward_mode: false },
                },
            ],
        },
    ]
}

// ===========================================================================
// Single-Recipe CLI Mode (`--recipe <path.json>`)
// ===========================================================================

fn run_single_recipe(
    recipe_path: &str,
    out_dir: &str,
    pal_name: &str,
    split_layers: bool,
) -> Result<(), Box<dyn std::error::Error>> {
    let raw = fs::read_to_string(recipe_path)?;
    let recipe: VfxRecipe = serde_json::from_str(&raw)?;
    validate_recipe(&recipe)?;
    fs::create_dir_all(out_dir)?;

    let pal_hexes = match pal_name {
        "azure" => &PAL_CHRONOS_AZURE,
        "jade" => &PAL_SOLSTICE_JADE,
        _ => &PAL_CRIMSON_INK,
    };
    let pal = make_pal64("cli_pal64", pal_hexes, None)?;
    let sp_pal = make_pal64("cli_sp64", pal_hexes, Some(0))?;
    let luts = PaletteLuts::build(&pal);
    let (bg, _) = build_studio_bg(
        &pal,
        recipe.stage_variant,
        recipe.width,
        recipe.height,
        recipe.bar,
        recipe.floor_y,
        recipe.with_moon,
    )?;

    let splits = render_recipe_sequence(&recipe, &bg, &pal, &sp_pal, &luts)?;
    let frames: Vec<IndexedCanvas> = splits.iter().map(|sf| sf.composed.clone()).collect();
    let hold_extra = recipe.impact.as_ref().map_or(0, |imp| {
        if recipe.peak_frame > imp.hitstop_frame {
            imp.hitstop_hold_frames
        } else {
            0
        }
    });
    let peak_idx = (recipe.peak_frame + hold_extra).min(frames.len().saturating_sub(1));

    let sheet_p = format!("{out_dir}/{}_sheet.png", recipe.id);
    let sheet2_p = format!("{out_dir}/{}_sheet_2x.png", recipe.id);
    save_sheet(&frames, 5, recipe.width, recipe.height, &pal, &sheet_p, &sheet2_p)?;
    save_upscaled_png(&frames[peak_idx], format!("{out_dir}/{}_peak_4x.png", recipe.id), 4)?;

    let mut tl = frames.clone();
    tl.push(frames[0].clone());
    let gif_p = format!("{out_dir}/{}_anim.gif", recipe.id);
    save_frames_gif(&tl, &[], 5, 2, &gif_p)?;

    if split_layers {
        let godot_dir = format!("{out_dir}/godot_export");
        let manifest = export_godot_split_sheets(&recipe, &splits, &sp_pal, 5, &godot_dir)?;
        fs::write(
            format!("{godot_dir}/{}_godot_manifest.json", recipe.id),
            serde_json::to_string_pretty(&manifest)?,
        )?;
        println!("  Exported Godot 2.5D split sheets -> {godot_dir}/");
    }

    let sr = validate_png_file(&sheet_p, MAX_COLORS)?;
    let gr = validate_gif_file(&gif_p, MAX_COLORS)?;
    println!(
        "[JSON Recipe] {} ({}x{}): sheet=({}c, 8o={:.2}%, pass={}) | gif=({}f, max_c={}, delta_max={:.1}%, seam={:.2}x, pass={})",
        recipe.id, recipe.width, recipe.height, sr.unique_colors, sr.true_orphan_8_ratio * 100.0,
        sr.passed, gr.frame_count, gr.max_frame_colors, gr.max_frame_delta_pct, gr.seam_smoothness_ratio, gr.passed
    );
    Ok(())
}

// ===========================================================================
// Breakdown, A/B Experiments & Handcrafted-vs-JSON Limit Comparison
// ===========================================================================

fn build_layer_breakdown(
    recipe: &VfxRecipe,
    bg: &IndexedCanvas,
    pal: &Palette,
    sp_pal: &Palette,
    luts: &PaletteLuts,
) -> Result<(Vec<IndexedCanvas>, Vec<IndexedCanvas>), String> {
    let t = recipe.peak_frame as f32 / recipe.frame_count as f32;
    let cx = recipe.trajectories[0].center[0].round() as i32;
    let foot_y = (recipe.trajectories[0].center[1] + 22.0).round() as i32;

    let mut cumulative = Vec::new();
    let mut isolated = Vec::new();

    for (li, layer) in recipe.layers.iter().enumerate() {
        let back = render_layer(layer, recipe, t, sp_pal, Some(true), Some(bg))?;
        let front = render_layer(layer, recipe, t, sp_pal, Some(false), Some(bg))?;

        let mut iso = IndexedCanvas::new(recipe.width, recipe.height, pal.clone(), 0)?;
        fill_rect(&mut iso, 0, recipe.bar, recipe.width as i32, recipe.height as i32 - recipe.bar * 2, 1);
        composite_layer(&mut iso, &back, if matches!(layer.blend, BlendMode::MaskErase) { BlendMode::Opaque } else { layer.blend }, luts, None);
        composite_layer(&mut iso, &front, if matches!(layer.blend, BlendMode::MaskErase) { BlendMode::Opaque } else { layer.blend }, luts, None);
        draw_text(&mut iso, 6, 9, &layer.label.to_ascii_uppercase(), 31, 1);
        isolated.push(iso);

        let mut cum = bg.clone();
        for l in &recipe.layers[..=li] {
            let b = render_layer(l, recipe, t, sp_pal, Some(true), Some(&cum))?;
            composite_layer(&mut cum, &b, l.blend, luts, Some(bg));
        }
        let mut act = IndexedCanvas::new(recipe.width, recipe.height, sp_pal.clone(), 0)?;
        draw_actor(&mut act, recipe.actor, cx, foot_y, t);
        composite_layer(&mut cum, &act, BlendMode::Opaque, luts, None);
        for l in &recipe.layers[..=li] {
            let f = render_layer(l, recipe, t, sp_pal, Some(false), Some(&cum))?;
            composite_layer(&mut cum, &f, l.blend, luts, Some(bg));
        }
        fill_rect(&mut cum, 0, 0, recipe.width as i32, recipe.bar, 0);
        fill_rect(&mut cum, 0, recipe.height as i32 - recipe.bar, recipe.width as i32, recipe.bar, 0);
        draw_text(&mut cum, 6, 9, &format!("+ {}", layer.id.to_ascii_uppercase()), 12, 1);
        cumulative.push(cum);
    }

    Ok((cumulative, isolated))
}

fn build_ab_experiments(
    base_recipe: &VfxRecipe,
    bg: &IndexedCanvas,
    pal: &Palette,
    sp_pal: &Palette,
    luts: &PaletteLuts,
) -> Result<Vec<IndexedCanvas>, String> {
    let mut tiles = Vec::new();
    let label_tile = |mut c: IndexedCanvas, title: &str, col: u8| {
        fill_rect(&mut c, 4, 8, 134, 9, 0);
        draw_text(&mut c, 6, 10, title, col, 1);
        c
    };

    // Exp A: Symmetric sin(pi*u) vs Asymmetric u^2.5(1-u)^0.95
    let mut r_taper = base_recipe.clone();
    r_taper.layers.retain(|l| matches!(l.id.as_str(), "L0_shadow" | "L1_main" | "L2_edge"));
    let mut r_sym = r_taper.clone();
    r_sym.layers[1].taper = TaperSpec::SinGamma { w_max: 15.0, gamma: 1.0 };
    tiles.push(label_tile(render_recipe_frame_split(&r_sym, bg, pal, sp_pal, luts, 7)?.composed, "A1: SYM SIN(PI U)", 15));
    tiles.push(label_tile(render_recipe_frame_split(&r_taper, bg, pal, sp_pal, luts, 7)?.composed, "A2: ASYM U2.5(1-U)0.95", 24));

    // Exp B: Wide Isotropic FBM vs Wide Sumi-e Anisotropic + MaskErase Grooves (night & day!)
    let mut r_b2 = base_recipe.clone();
    r_b2.layers.retain(|l| matches!(l.id.as_str(), "L0_shadow" | "L4_brush" | "L4b_groove"));
    if let LayerKind::BrushStrokes { ref mut threshold, ref mut streak_harmonics, .. } = r_b2.layers[1].kind {
        *threshold = 0.28;
        *streak_harmonics = 0.72;
    }
    r_b2.layers[1].taper = TaperSpec::AsymmetricPower { w_max: 20.0, p_tail: 2.2, p_head: 0.9 };
    r_b2.layers[2].taper = TaperSpec::AsymmetricPower { w_max: 15.0, p_tail: 2.2, p_head: 0.9 };
    let mut r_b1 = r_b2.clone();
    r_b1.layers.retain(|l| l.id != "L4b_groove");
    if let LayerKind::BrushStrokes { ref mut freq_u, ref mut freq_v, ref mut threshold, ref mut streak_harmonics, .. } = r_b1.layers[1].kind {
        *freq_u = 7.5;
        *freq_v = 2.6;
        *threshold = 0.34;
        *streak_harmonics = 0.0;
    }
    tiles.push(label_tile(render_recipe_frame_split(&r_b1, bg, pal, sp_pal, luts, 7)?.composed, "B1: ISOTROPIC FBM", 15));
    tiles.push(label_tile(render_recipe_frame_split(&r_b2, bg, pal, sp_pal, luts, 7)?.composed, "B2: SUMI RIBBON+ERASE", 24));

    // Exp C: Concentric Radar vs Offset Partial
    let mut r_sec = base_recipe.clone();
    r_sec.layers.retain(|l| !matches!(l.id.as_str(), "L8_smoke" | "L8_anticipation"));
    let mut r_conc = r_sec.clone();
    for l in &mut r_conc.layers {
        if l.id.starts_with("L5") {
            l.profile.offset_xy = [0.0, 0.0];
            l.profile.u_start = 0.0;
            l.profile.u_end = 1.0;
        }
    }
    tiles.push(label_tile(render_recipe_frame_split(&r_conc, bg, pal, sp_pal, luts, 7)?.composed, "C1: CONCENTRIC RADAR", 15));
    tiles.push(label_tile(render_recipe_frame_split(&r_sec, bg, pal, sp_pal, luts, 7)?.composed, "C2: OFFSET PARTIAL", 24));

    // Exp D: Simultaneous 360° vs Temporal Age Sweep
    let mut r_sim = r_sec.clone();
    r_sim.trajectories[0].simultaneous = true;
    tiles.push(label_tile(render_recipe_frame_split(&r_sim, bg, pal, sp_pal, luts, 5)?.composed, "D1: SIMULTANEOUS 360", 15));
    tiles.push(label_tile(render_recipe_frame_split(&r_sec, bg, pal, sp_pal, luts, 5)?.composed, "D2: TEMPORAL SWEEP", 24));

    Ok(tiles)
}

/// Build an exact RGB side-by-side comparison PNG between handcrafted `plum_iaijutsu` and pure JSON `plum_iaijutsu_json`.
fn build_plum_comparison(json_peak: &IndexedCanvas, out_path: &str) -> Result<bool, String> {
    let left_path = "output/plum_iaijutsu/plum_cutin_4x.png";
    let bloom_path = "output/plum_iaijutsu/plum_bloom_4x.png";
    if !Path::new(left_path).exists() || !Path::new(bloom_path).exists() {
        return Ok(false);
    }
    let left = RgbaImage::load_png(left_path)?;
    let bloom = RgbaImage::load_png(bloom_path)?;
    // Downsample 4x -> 2x cleanly by taking every 2nd pixel (exact nearest-neighbor!)
    let (tw, th) = (384u32, 224u32);
    let mut rgb = vec![6u8; (tw * 3 + 8) as usize * th as usize * 3];
    let stride_w = tw * 3 + 8;

    let blit_rgba = |dst: &mut [u8], src: &RgbaImage, ox: u32| {
        for y in 0..th {
            let sy = (y * 2).min(src.height - 1);
            for x in 0..tw {
                let sx = (x * 2).min(src.width - 1);
                let c = src.pixels[(sy * src.width + sx) as usize];
                let o = ((y * stride_w + ox + x) * 3) as usize;
                dst[o] = c.r;
                dst[o + 1] = c.g;
                dst[o + 2] = c.b;
            }
        }
    };
    blit_rgba(&mut rgb, &left, 0);
    blit_rgba(&mut rgb, &bloom, tw + 4);

    // Right panel: our pure JSON graph `plum_iaijutsu_json` (192x112 -> 2x NN = 384x224!)
    let ox = tw * 2 + 8;
    let pal = json_peak.palette();
    for y in 0..th {
        let sy = (y / 2) as i32;
        for x in 0..tw {
            let sx = (x / 2) as i32;
            let idx = json_peak.get_pixel(sx, sy).unwrap_or(0);
            let c = pal.colors()[idx as usize];
            let o = ((y * stride_w + ox + x) * 3) as usize;
            rgb[o] = c.r;
            rgb[o + 1] = c.g;
            rgb[o + 2] = c.b;
        }
    }

    save_rgb_png(stride_w, th, &rgb, out_path)?;
    Ok(true)
}

// ===========================================================================
// Offline Interactive HTML Lab Viewer (9 Recipes + Live Layer Composer!)
// ===========================================================================

fn write_html_viewer(manifest_json: &str) -> Result<(), String> {
    let html = format!(
        r##"<!doctype html>
<html lang="ko">
<head>
<meta charset="utf-8">
<title>dotforge · Polar Layer VFX Lab (v2 — 9 Recipes + Godot Split)</title>
<style>
  :root {{ --bg:#080a10; --panel:#111520; --line:#242c42; --txt:#e7edf7; --mut:#8b98b8; --acc:#f26b3a; --cyan:#3cc2de; }}
  * {{ box-sizing:border-box; }}
  body {{ margin:0; background:var(--bg); color:var(--txt); font:13px/1.45 -apple-system,BlinkMacSystemFont,"Segoe UI",sans-serif; padding:18px; }}
  header {{ display:flex; flex-wrap:wrap; align-items:baseline; justify-content:space-between; gap:12px; border-bottom:1px solid var(--line); padding-bottom:10px; margin-bottom:14px; }}
  h1 {{ margin:0; font-size:18px; letter-spacing:-0.01em; }}
  .sub {{ color:var(--mut); font-size:12px; }}
  .tabs, .pals, .controls {{ display:flex; flex-wrap:wrap; gap:6px; align-items:center; margin-bottom:10px; }}
  button {{ background:var(--panel); color:var(--txt); border:1px solid var(--line); border-radius:6px; padding:6px 10px; cursor:pointer; font:inherit; }}
  button:hover {{ border-color:#46567d; }}
  button.active {{ background:#1f2840; border-color:var(--acc); color:#fff; }}
  .grid {{ display:grid; grid-template-columns:minmax(384px, 1fr) 310px; gap:14px; align-items:start; }}
  @media (max-width:860px) {{ .grid {{ grid-template-columns:1fr; }} }}
  .card {{ background:var(--panel); border:1px solid var(--line); border-radius:10px; padding:12px; }}
  canvas {{ image-rendering:pixelated; display:block; width:100%; height:auto; border-radius:6px; background:#06060b; border:1px solid #1d2336; }}
  .strip {{ display:flex; gap:4px; overflow-x:auto; margin-top:8px; padding-bottom:4px; }}
  .strip canvas {{ width:96px; min-width:96px; cursor:pointer; opacity:0.65; }}
  .strip canvas.cur {{ opacity:1; border-color:var(--acc); }}
  .layer-row {{ display:flex; align-items:center; justify-content:space-between; gap:6px; padding:4px 6px; border-radius:6px; margin-bottom:3px; background:#0d111a; border:1px solid #192033; }}
  .layer-row label {{ display:flex; align-items:center; gap:6px; cursor:pointer; flex:1; }}
  .layer-row button {{ padding:2px 6px; font-size:11px; }}
  pre {{ margin:8px 0 0; max-height:240px; overflow:auto; font-size:11px; background:#090c14; border:1px solid #1d2336; border-radius:6px; padding:8px; color:#b8c7e6; }}
  .badge {{ font-size:11px; color:var(--cyan); border:1px solid #224b63; padding:1px 6px; border-radius:999px; }}
  .ab-img {{ width:100%; image-rendering:pixelated; border-radius:6px; border:1px solid var(--line); margin-top:8px; }}
</style>
</head>
<body>
<header>
  <div>
    <h1>dotforge · Polar Layer VFX Lab (v2)</h1>
    <div class="sub">dotforge_core::vfx_graph 승격 · 1× 정수 격자 · 64색 락 · 5 코어 + 4 순수 JSON 레시피 + MaskErase + DistortionRing + Godot 4 2.5D 분할</div>
  </div>
  <div class="pals" id="pals"></div>
</header>

<div class="tabs" id="tabs"></div>

<div class="grid">
  <div class="card">
    <div style="display:flex;justify-content:space-between;align-items:baseline;gap:8px;margin-bottom:6px;">
      <strong id="stageTitle"></strong>
      <span class="badge" id="metaBadge"></span>
    </div>
    <div class="sub" id="stageSub" style="margin-bottom:8px;"></div>
    <canvas id="main" width="192" height="112"></canvas>
    <div class="controls" style="margin-top:8px;">
      <button id="playBtn">⏸ Pause</button>
      <button id="prevBtn">⟨</button>
      <input id="scrub" type="range" min="0" max="19" value="0" style="flex:1;min-width:120px;">
      <button id="nextBtn">⟩</button>
      <select id="rate" style="background:var(--panel);color:var(--txt);border:1px solid var(--line);border-radius:6px;padding:5px;">
        <option value="0.25">0.25×</option>
        <option value="0.5">0.5×</option>
        <option value="1" selected>1×</option>
        <option value="1.5">1.5×</option>
      </select>
      <span class="sub" id="fLabel">F00</span>
    </div>
    <div class="strip" id="strip"></div>
  </div>

  <div class="card">
    <div style="display:flex;justify-content:space-between;align-items:center;margin-bottom:6px;">
      <strong>실시간 레이어 조합기</strong>
      <button id="allLayersBtn" style="padding:3px 7px;font-size:11px;">ALL ON</button>
    </div>
    <div class="sub" style="margin-bottom:8px;">
      01·회전베기(katana_360) 피크 프레임에서 MaskErase 홈을 포함해 L0~L8을 실시간 토글/Solo 합니다.
    </div>
    <div id="layerBox"></div>
    <details style="margin-top:10px;">
      <summary style="cursor:pointer;color:var(--cyan);">레시피 JSON 보기 (scenes/vfx_recipes/*.json)</summary>
      <pre id="recipeJson"></pre>
    </details>
  </div>
</div>

<div class="card" style="margin-top:14px;">
  <strong>수작업 vs 순수 JSON 그래프 한계 테스트 (plum_iaijutsu Cut-In | Bloom | pure JSON Graph)</strong>
  <img class="ab-img" src="plum_handcrafted_vs_graph_2x.png" alt="Handcrafted vs Pure JSON Graph">
</div>

<div class="card" style="margin-top:14px;">
  <strong>PDF 핵심 가설 A/B 검증 시트 v2 (2× NN)</strong>
  <div class="sub">A: 대칭 vs 비대칭 · B: 등방성 FBM vs 수묵 하모닉 + MaskErase 홈 · C: 동심원 레이더 vs 오프셋 · D: 동시 출현 vs 시간축 스윕</div>
  <img class="ab-img" src="ab_experiments_2x.png" alt="A/B Experiments">
</div>

<div class="card" style="margin-top:14px;">
  <strong>01·회전베기 누적 빌드업 시트 (L0 → L8, 2× NN)</strong>
  <img class="ab-img" src="katana_breakdown_cum_2x.png" alt="Cumulative Breakdown">
</div>

<script>
const M = {manifest_json};
const A = "0123456789ABCDEFGHIJKLMNOPQRSTUVWXYZabcdefghijklmnopqrstuvwxyz-_";
const AM = {{}}; for (let i=0;i<64;i++) AM[A[i]] = i;
const decRle = s => {{
  const out = new Uint8Array(M.w * M.h); let p = 0;
  for (const tok of s.split(',')) {{
    const v = AM[tok[0]]; const n = tok.length > 1 ? +tok.slice(1) : 1;
    out.fill(v, p, p + n); p += n;
  }}
  return out;
}};
const hexToRgb = h => h === 'transparent' ? [0,0,0,0] : [parseInt(h.slice(1,3),16),parseInt(h.slice(3,5),16),parseInt(h.slice(5,7),16),255];
const pals = M.palettes.map(p => ({{ name: p.name, rgb: p.colors.map(hexToRgb) }}));
const stages = M.stages.map(s => ({{ ...s, frames: s.frames.map(decRle) }}));
const comp = {{
  bg: decRle(M.composer.bg),
  actor: decRle(M.composer.actor),
  layers: M.composer.layers.map(l => ({{
    id: l.id, label: l.label, mode: l.mode, on: true,
    back: decRle(l.back), front: decRle(l.front),
  }})),
  luts: M.composer.luts,
}};

let tabIdx = 0, palIdx = 0, fi = 0, playing = true, soloComposer = false, acc = 0, lastTs = 0;
const $ = id => document.getElementById(id);
const mainCtx = $('main').getContext('2d');
const imgBuf = mainCtx.createImageData(M.w, M.h);

function blit(ctx, idxBuf) {{
  const rgb = pals[palIdx].rgb;
  const d = imgBuf.data;
  for (let i=0;i<idxBuf.length;i++) {{
    const c = rgb[idxBuf[i]];
    d[i*4]=c[0]; d[i*4+1]=c[1]; d[i*4+2]=c[2]; d[i*4+3]=255;
  }}
  ctx.putImageData(imgBuf, 0, 0);
}}

function compositeLayerInto(dst, src, mode) {{
  if (mode === 'opaque') {{
    for (let i=0;i<dst.length;i++) if (src[i]) dst[i] = src[i];
  }} else if (mode === 'erase') {{
    for (let i=0;i<dst.length;i++) if (src[i]) dst[i] = comp.bg[i];
  }} else if (mode === 'shadow') {{
    const sh = comp.luts.shadow;
    for (let i=0;i<dst.length;i++) if (src[i]) dst[i] = src[i] >= 17 ? src[i] : sh[dst[i]];
  }} else {{
    const lut = comp.luts[mode];
    for (let i=0;i<dst.length;i++) if (src[i]) dst[i] = lut[dst[i]*64 + src[i]];
  }}
}}

function renderComposer() {{
  const dst = new Uint8Array(comp.bg);
  for (const l of comp.layers) if (l.on) compositeLayerInto(dst, l.back, l.mode);
  compositeLayerInto(dst, comp.actor, 'opaque');
  for (const l of comp.layers) if (l.on) compositeLayerInto(dst, l.front, l.mode);
  blit(mainCtx, dst);
}}

function render() {{
  const st = stages[tabIdx];
  $('stageTitle').textContent = st.label;
  $('stageSub').textContent = st.subtitle;
  $('metaBadge').textContent = `${{st.colors}}c / 64 · Δmax ${{st.delta_max}}% · ${{st.gif_pass ? 'PASS' : 'FAIL'}}`;
  if (soloComposer) {{
    renderComposer();
    $('fLabel').textContent = 'PEAK LAYER VIEW';
  }} else {{
    blit(mainCtx, st.frames[fi]);
    $('fLabel').textContent = `F${{String(fi).padStart(2,'0')}} / ${{st.frames.length}}`;
  }}
  $('scrub').max = st.frames.length - 1;
  $('scrub').value = fi;
  [...$('strip').children].forEach((el,i) => el.classList.toggle('cur', !soloComposer && i === fi));
}}

function rebuildUI() {{
  $('tabs').innerHTML = '';
  stages.forEach((s,i) => {{
    const b = document.createElement('button'); b.textContent = s.short;
    b.className = (!soloComposer && i===tabIdx) ? 'active' : '';
    b.onclick = () => {{ soloComposer = false; tabIdx = i; fi = 0; rebuildStrip(); $('recipeJson').textContent = JSON.stringify(s.recipe, null, 2); rebuildUI(); render(); }};
    $('tabs').appendChild(b);
  }});
  const cb = document.createElement('button'); cb.textContent = '🎛 레이어 합성기 (Peak)';
  cb.className = soloComposer ? 'active' : '';
  cb.onclick = () => {{ soloComposer = true; playing = false; $('playBtn').textContent = '▶ Play'; rebuildUI(); render(); }};
  $('tabs').appendChild(cb);

  $('pals').innerHTML = '';
  pals.forEach((p,i) => {{
    const b = document.createElement('button'); b.textContent = p.name;
    b.className = i===palIdx ? 'active' : '';
    b.onclick = () => {{ palIdx = i; rebuildStrip(); rebuildUI(); render(); }};
    $('pals').appendChild(b);
  }});

  $('layerBox').innerHTML = '';
  comp.layers.forEach((l,i) => {{
    const row = document.createElement('div'); row.className = 'layer-row';
    const lab = document.createElement('label');
    const chk = document.createElement('input'); chk.type = 'checkbox'; chk.checked = l.on;
    chk.onchange = () => {{ l.on = chk.checked; soloComposer = true; playing = false; $('playBtn').textContent = '▶ Play'; rebuildUI(); render(); }};
    const span = document.createElement('span'); span.textContent = l.label;
    lab.appendChild(chk); lab.appendChild(span);
    const sb = document.createElement('button'); sb.textContent = 'Solo';
    sb.onclick = () => {{ comp.layers.forEach((x,j) => x.on = (j===i)); soloComposer = true; playing = false; $('playBtn').textContent = '▶ Play'; rebuildUI(); render(); }};
    row.appendChild(lab); row.appendChild(sb);
    $('layerBox').appendChild(row);
  }});
}}

function rebuildStrip() {{
  $('strip').innerHTML = '';
  stages[tabIdx].frames.forEach((f,i) => {{
    const c = document.createElement('canvas'); c.width = M.w; c.height = M.h;
    blit(c.getContext('2d'), f);
    c.onclick = () => {{ soloComposer = false; fi = i; playing = false; $('playBtn').textContent = '▶ Play'; render(); }};
    $('strip').appendChild(c);
  }});
}}

$('playBtn').onclick = () => {{ playing = !playing; if (playing) soloComposer = false; $('playBtn').textContent = playing ? '⏸ Pause' : '▶ Play'; rebuildUI(); }};
$('prevBtn').onclick = () => {{ soloComposer = false; fi = (fi - 1 + stages[tabIdx].frames.length) % stages[tabIdx].frames.length; render(); }};
$('nextBtn').onclick = () => {{ soloComposer = false; fi = (fi + 1) % stages[tabIdx].frames.length; render(); }};
$('scrub').oninput = e => {{ soloComposer = false; fi = +e.target.value; render(); }};
$('allLayersBtn').onclick = () => {{ comp.layers.forEach(l => l.on = true); soloComposer = true; rebuildUI(); render(); }};
$('recipeJson').textContent = JSON.stringify(stages[0].recipe, null, 2);

function loop(ts) {{
  if (lastTs && playing && !soloComposer) {{
    acc += (ts - lastTs) / 1000 * 16 * +$('rate').value;
    if (acc >= 1) {{ fi = (fi + Math.floor(acc)) % stages[tabIdx].frames.length; acc %= 1; render(); }}
  }}
  lastTs = ts; requestAnimationFrame(loop);
}}
rebuildUI(); rebuildStrip(); render(); requestAnimationFrame(loop);
</script>
</body>
</html>
"##,
        manifest_json = manifest_json
    );
    fs::write(Path::new(OUT_DIR).join("index.html"), html).map_err(|e| e.to_string())
}

fn lut_key_for_blend(mode: BlendMode) -> &'static str {
    match mode {
        BlendMode::Opaque => "opaque",
        BlendMode::MaskErase => "erase",
        BlendMode::ShadowTint => "shadow",
        BlendMode::MaskCutout { .. } => "opaque",
        BlendMode::HueLockedAdd(HueId::Primary) => "primary",
        BlendMode::HueLockedAdd(HueId::Secondary) => "secondary",
        BlendMode::HueLockedAdd(HueId::Tertiary) => "tertiary",
        BlendMode::HueLockedAdd(HueId::Gold) => "gold",
        BlendMode::HueLockedAdd(HueId::Jade) => "jade",
        BlendMode::HueLockedAdd(HueId::Neutral) => "neutral",
    }
}

fn main() -> Result<(), Box<dyn std::error::Error>> {
    let args: Vec<String> = env::args().collect();
    let mut recipe_arg: Option<String> = None;
    let mut out_arg: Option<String> = None;
    let mut pal_arg = "crimson".to_string();
    let mut split_layers = false;
    let mut i = 1;
    while i < args.len() {
        match args[i].as_str() {
            "--recipe" if i + 1 < args.len() => {
                recipe_arg = Some(args[i + 1].clone());
                i += 2;
            }
            "--out" if i + 1 < args.len() => {
                out_arg = Some(args[i + 1].clone());
                i += 2;
            }
            "--palette" if i + 1 < args.len() => {
                pal_arg = args[i + 1].clone();
                i += 2;
            }
            "--split-layers" => {
                split_layers = true;
                i += 1;
            }
            _ => i += 1,
        }
    }

    if let Some(rp) = recipe_arg {
        let out_dir = out_arg.unwrap_or_else(|| "output/polar_recipe_cli".into());
        return run_single_recipe(&rp, &out_dir, &pal_arg, split_layers);
    }

    fs::create_dir_all(OUT_DIR)?;
    fs::create_dir_all(RECIPES_DIR)?;

    let sp_pal = make_pal64("pl_sp64", &PAL_CRIMSON_INK, Some(0))?;
    let pals = [
        ("Crimson Ink · 홍련먹", make_pal64("pl_crimson64", &PAL_CRIMSON_INK, None)?),
        ("Chronos Azure · 창공시간", make_pal64("pl_azure64", &PAL_CHRONOS_AZURE, None)?),
        ("Solstice Jade · 금비취", make_pal64("pl_jade64", &PAL_SOLSTICE_JADE, None)?),
    ];
    let luts = PaletteLuts::build(&pals[0].1);

    // Save 5 core recipes into scenes/vfx_recipes/ and load the 4 new pure-JSON recipes from disk!
    let mut recipes = build_core_recipes();
    for r in &recipes {
        validate_recipe(r)?;
        fs::write(format!("{RECIPES_DIR}/{}.json", r.id), serde_json::to_string_pretty(r)?)?;
    }
    for json_id in ["frost_shatter", "tempest_chain", "plum_iaijutsu_json", "poison_miasma"] {
        let p = format!("{RECIPES_DIR}/{json_id}.json");
        let raw = fs::read_to_string(&p)?;
        let r: VfxRecipe = serde_json::from_str(&raw)?;
        validate_recipe(&r)?;
        recipes.push(r);
    }

    let mut stage_seqs = Vec::new();
    let mut poster_tiles = Vec::new();
    let mut stages_json = Vec::new();
    let mut plum_peak_opt: Option<IndexedCanvas> = None;

    println!("=== Polar Layer VFX Lab v2 (9 Recipes via dotforge_core::vfx_graph) ===");
    for recipe in &recipes {
        let (bg, _) = build_studio_bg(
            &pals[0].1,
            recipe.stage_variant,
            recipe.width,
            recipe.height,
            recipe.bar,
            recipe.floor_y,
            recipe.with_moon,
        )?;
        let splits = render_recipe_sequence(recipe, &bg, &pals[0].1, &sp_pal, &luts)?;
        let frames: Vec<IndexedCanvas> = splits.iter().map(|sf| sf.composed.clone()).collect();
        let hold_extra = recipe.impact.as_ref().map_or(0, |imp| {
            if recipe.peak_frame > imp.hitstop_frame {
                imp.hitstop_hold_frames
            } else {
                0
            }
        });
        let peak_idx = (recipe.peak_frame + hold_extra).min(frames.len().saturating_sub(1));

        let sheet_p = format!("{OUT_DIR}/{}_sheet.png", recipe.id);
        let sheet2_p = format!("{OUT_DIR}/{}_sheet_2x.png", recipe.id);
        save_sheet(&frames, 5, recipe.width, recipe.height, &pals[0].1, &sheet_p, &sheet2_p)?;
        save_upscaled_png(&frames[peak_idx], format!("{OUT_DIR}/{}_peak_4x.png", recipe.id), 4)?;
        poster_tiles.push(frames[peak_idx].clone());
        if recipe.id == "plum_iaijutsu_json" {
            plum_peak_opt = Some(frames[peak_idx].clone());
        }

        // Export Godot 4 2.5D split transparent sheets for hero slash recipes!
        if matches!(recipe.id.as_str(), "katana_360" | "frost_shatter" | "plum_iaijutsu_json") {
            let godot_dir = format!("{OUT_DIR}/godot_export");
            let gm = export_godot_split_sheets(recipe, &splits, &sp_pal, 5, &godot_dir)?;
            fs::write(
                format!("{godot_dir}/{}_godot_manifest.json", recipe.id),
                serde_json::to_string_pretty(&gm)?,
            )?;
        }

        let mut tl = frames.clone();
        tl.push(frames[0].clone());
        let gif_p = format!("{OUT_DIR}/{}_anim.gif", recipe.id);
        save_frames_gif(&tl, &[], 5, 2, &gif_p)?;

        let sr = validate_png_file(&sheet_p, MAX_COLORS)?;
        let gr = validate_gif_file(&gif_p, MAX_COLORS)?;
        println!(
            "  {}: sheet=({}c, 4o={:.2}%, 8o={:.2}%, pass={}) | gif=({}f, max_c={}, delta_max={:.1}%, seam={:.2}x, pass={})",
            recipe.short, sr.unique_colors, sr.orphan_4_ratio * 100.0, sr.true_orphan_8_ratio * 100.0,
            sr.passed, gr.frame_count, gr.max_frame_colors, gr.max_frame_delta_pct, gr.seam_smoothness_ratio, gr.passed
        );
        for w in &gr.warnings {
            println!("    WARN: {w}");
        }

        stages_json.push(json!({
            "id": recipe.id,
            "short": recipe.short,
            "label": recipe.label,
            "subtitle": recipe.subtitle,
            "colors": sr.unique_colors,
            "delta_max": format!("{:.1}", gr.max_frame_delta_pct),
            "gif_pass": gr.passed,
            "frames": frames.iter().map(|f| encode_rle64(f.pixels())).collect::<Vec<_>>(),
            "recipe": recipe,
        }));
        stage_seqs.push(frames);
    }

    // 3x3 Master Poster (ALL 9 recipes!)
    save_sheet(
        &poster_tiles,
        3,
        DEFAULT_W,
        DEFAULT_H,
        &pals[0].1,
        &format!("{OUT_DIR}/poster.png"),
        &format!("{OUT_DIR}/poster_2x.png"),
    )?;
    let pr = validate_png_file(format!("{OUT_DIR}/poster.png"), MAX_COLORS)?;
    println!("  POSTER (3x3): {}c, 8-orphan={:.2}%, pass={}", pr.unique_colors, pr.true_orphan_8_ratio * 100.0, pr.passed);

    // Layer Breakdown & Upgraded A/B Hypothesis Sheet
    let (bg0, _) = build_studio_bg(&pals[0].1, 0, DEFAULT_W, DEFAULT_H, DEFAULT_BAR, DEFAULT_FLOOR_Y, false)?;
    let (cum_tiles, iso_tiles) = build_layer_breakdown(&recipes[0], &bg0, &pals[0].1, &sp_pal, &luts)?;
    save_sheet(&cum_tiles, 4, DEFAULT_W, DEFAULT_H, &pals[0].1, &format!("{OUT_DIR}/katana_breakdown_cum.png"), &format!("{OUT_DIR}/katana_breakdown_cum_2x.png"))?;
    save_sheet(&iso_tiles, 4, DEFAULT_W, DEFAULT_H, &pals[0].1, &format!("{OUT_DIR}/katana_breakdown_iso.png"), &format!("{OUT_DIR}/katana_breakdown_iso_2x.png"))?;

    let ab_tiles = build_ab_experiments(&recipes[0], &bg0, &pals[0].1, &sp_pal, &luts)?;
    save_sheet(&ab_tiles, 2, DEFAULT_W, DEFAULT_H, &pals[0].1, &format!("{OUT_DIR}/ab_experiments.png"), &format!("{OUT_DIR}/ab_experiments_2x.png"))?;
    let abr = validate_png_file(format!("{OUT_DIR}/ab_experiments.png"), MAX_COLORS)?;
    println!("  AB_SHEET: {}c, 8-orphan={:.2}%, pass={}", abr.unique_colors, abr.true_orphan_8_ratio * 100.0, abr.passed);

    // Handcrafted plum_iaijutsu vs pure JSON graph comparison!
    if let Some(ref plum_json_peak) = plum_peak_opt {
        let made = build_plum_comparison(plum_json_peak, &format!("{OUT_DIR}/plum_handcrafted_vs_graph_2x.png"))?;
        println!("  PLUM HANDCRAFTED vs JSON COMPARISON: generated={made}");
    }

    // Seamless 9-recipe reel across all 3 palettes!
    let mut reel_tl = Vec::new();
    for si in 0..stage_seqs.len() {
        reel_tl.extend(stage_seqs[si].iter().cloned());
        let next_si = (si + 1) % stage_seqs.len();
        let a = stage_seqs[si].last().unwrap();
        let b = &stage_seqs[next_si][0];
        for t in [0.25f32, 0.50, 0.75] {
            reel_tl.push(bayer_dissolve(a, b, t, DEFAULT_BAR)?);
        }
    }
    reel_tl.push(stage_seqs[0][0].clone());

    save_frames_gif(&reel_tl, &[], 5, 2, format!("{OUT_DIR}/polar_lab_crimson_reel.gif"))?;
    let r_az: Vec<_> = reel_tl.iter().map(|f| swap_clone(f, &pals[1].1)).collect::<Result<_, _>>()?;
    save_frames_gif(&r_az, &[], 5, 2, format!("{OUT_DIR}/polar_lab_azure_reel.gif"))?;
    let r_jd: Vec<_> = reel_tl.iter().map(|f| swap_clone(f, &pals[2].1)).collect::<Result<_, _>>()?;
    save_frames_gif(&r_jd, &[], 5, 2, format!("{OUT_DIR}/polar_lab_jade_reel.gif"))?;

    let rr = validate_gif_file(format!("{OUT_DIR}/polar_lab_crimson_reel.gif"), MAX_COLORS)?;
    println!(
        "  REEL ({}f): max_c={}, delta_max={:.1}%, seam={:.2}x, pass={}",
        rr.frame_count, rr.max_frame_colors, rr.max_frame_delta_pct, rr.seam_smoothness_ratio, rr.passed
    );

    // Interactive layer composer payload (katana_360 peak frame)
    let peak_t = recipes[0].peak_frame as f32 / recipes[0].frame_count as f32;
    let cx = recipes[0].trajectories[0].center[0].round() as i32;
    let foot_y = (recipes[0].trajectories[0].center[1] + 22.0).round() as i32;
    let mut act_canvas = IndexedCanvas::new(DEFAULT_W, DEFAULT_H, sp_pal.clone(), 0)?;
    draw_actor(&mut act_canvas, recipes[0].actor, cx, foot_y, peak_t);
    let mut comp_layers = Vec::new();
    for l in &recipes[0].layers {
        let back = render_layer(l, &recipes[0], peak_t, &sp_pal, Some(true), Some(&bg0))?;
        let front = render_layer(l, &recipes[0], peak_t, &sp_pal, Some(false), Some(&bg0))?;
        comp_layers.push(json!({
            "id": l.id, "label": l.label, "mode": lut_key_for_blend(l.blend),
            "back": encode_rle64(back.pixels()), "front": encode_rle64(front.pixels()),
        }));
    }

    let manifest = json!({
        "w": DEFAULT_W, "h": DEFAULT_H,
        "palettes": pals.iter().map(|(n, p)| json!({"name": n, "colors": pal_hex(p)})).collect::<Vec<_>>(),
        "stages": stages_json,
        "composer": {
            "bg": encode_rle64(bg0.pixels()),
            "actor": encode_rle64(act_canvas.pixels()),
            "layers": comp_layers,
            "luts": {
                "primary": luts.primary, "secondary": luts.secondary, "tertiary": luts.tertiary,
                "gold": luts.gold, "jade": luts.jade, "neutral": luts.neutral, "shadow": luts.shadow,
            }
        },
        "reel_colors": rr.max_frame_colors, "reel_pass": rr.passed,
    });
    let manifest_str = serde_json::to_string(&manifest)?;
    fs::write(format!("{OUT_DIR}/manifest.json"), serde_json::to_string_pretty(&manifest)?)?;
    write_html_viewer(&manifest_str)?;

    Ok(())
}
