mod character;
mod cycle;
mod mcp;
mod surfel_bake;
mod vfx_graph_cmd;

use clap::{Parser, Subcommand};
use dotforge_core::anim::{
    save_color_cycle_gif, save_frames_gif, save_sprite_sheet_png, ColorCycle,
};
use dotforge_core::dither::{
    dither_ramp_pixel, fill_gradient_dithered, GradientDir, OrderedMatrix,
};
use dotforge_core::export::{save_indexed_png, save_upscaled_png};
use dotforge_core::lighting::{
    apply_ambient_darken, apply_dynamic_rim_light, apply_emissive_bloom, apply_point_light,
    PointLightSpec,
};
use dotforge_core::motion::{
    render_drifting_clouds, render_shoreline_foam, render_twinkling_stars, render_volumetric_beam,
    render_water_reflection, render_water_waves, BeamMotion,
};
use dotforge_core::noise::{fill_noise_clusters, NoiseKind};
use dotforge_core::outline::{apply_outline, remove_orphans, Connectivity, OutlineStyle};
use dotforge_core::raster::{
    draw_circle, draw_line, fill_circle, fill_polygon, fill_rect, flood_fill, stroke_rect,
};
use dotforge_core::sdf::{render_sdf_shaded, Sdf2D, SdfShadeParams};
use dotforge_core::validate::{validate_canvas, validate_gif_file, validate_png_file};
use dotforge_core::{IndexedCanvas, Palette, Rgba8};
use serde::Deserialize;
use std::f32::consts::TAU;
use std::fs;
use std::path::PathBuf;

#[derive(Parser)]
#[command(
    name = "dotforge",
    about = "Per-pixel programmatic pixel art renderer with strict palette limits & animation validation"
)]
struct Cli {
    #[command(subcommand)]
    command: Commands,
}

#[derive(Subcommand)]
enum Commands {
    /// Run a character JSON recipe up to a specified stage.
    Character {
        #[arg(value_enum)]
        stage: character::Stage,
        input: PathBuf,
        #[arg(long)]
        out_dir: PathBuf,
    },
    /// Run a stdio MCP (Model Context Protocol) server for Claude, GPT/Codex, Antigravity, etc.
    Mcp {
        /// Optional default working directory for resolving relative scene/asset paths.
        #[arg(long)]
        cwd: Option<PathBuf>,
    },
    /// Bake 2D concept art (+ optional depth/normal maps) directly into indexed surfels (`SRF1`)
    /// and a Godot 4 sheet bundle (`sheet.png`, `sheet_normal.png`, `sheet_depth.png`, `actor.json`).
    SurfelBake {
        input: PathBuf,
        #[arg(long)]
        out_dir: Option<PathBuf>,
    },
    /// Bake six orthographic references into an indexed VOX and a vertex-colored GLB.
    Voxel {
        input: PathBuf,
        #[arg(long)]
        out_dir: Option<PathBuf>,
        /// Interpreter with the dependencies listed in docs/voxel.md.
        #[arg(long)]
        python: Option<PathBuf>,
    },
    /// Orbit the 3D lighthouse over the Twilight Lighthouse scene background.
    Lighthouse3d {
        #[arg(short, long, default_value = "output/lighthouse_3d.gif")]
        output: PathBuf,
        #[arg(long, value_parser = clap::value_parser!(u16).range(4..=360))]
        frames: Option<u16>,
        #[arg(long, default_value_t = 2, value_parser = clap::value_parser!(u32).range(1..=6))]
        scale: u32,
    },
    /// List built-in palette presets and their color counts.
    Palettes,
    /// Render a sample 64x64 pixel-art demo.
    Demo {
        #[arg(long, default_value = "output/demo")]
        out_dir: PathBuf,
        #[arg(long, default_value_t = 8)]
        scale: u32,
    },
    /// Render a pixel art scene (still PNG + optional preview, animated GIF, and frame contact sheet).
    Render {
        /// Path to scene JSON file.
        input: PathBuf,
        /// Append a JSON array of draw operations after the scene's post_ops.
        #[arg(long)]
        post_ops: Option<PathBuf>,
        /// Export frame-zero canvas-aligned editing layers and a manifest.
        #[arg(long)]
        layers_dir: Option<PathBuf>,
        /// Also write procedural source stacks for each subsequent frame, before palette cycling.
        #[arg(long, requires = "layers_dir")]
        layer_frames: bool,
        /// Output 1x Indexed PNG path (frame 0).
        #[arg(short, long)]
        output: PathBuf,
        /// Optional integer-upscaled preview PNG path.
        #[arg(long)]
        preview: Option<PathBuf>,
        /// Integer scale factor for preview PNG (Nearest-Neighbor).
        #[arg(long, default_value_t = 4)]
        scale: u32,
        /// Optional animated GIF output path.
        #[arg(long)]
        gif: Option<PathBuf>,
        /// Integer scale factor for animated GIF.
        #[arg(long, default_value_t = 2)]
        gif_scale: u32,
        /// Optional sprite sheet PNG path for inspecting animation frames side by side.
        #[arg(long)]
        sheet: Option<PathBuf>,
        /// Number of columns in the sprite sheet grid.
        #[arg(long, default_value_t = 4)]
        sheet_cols: u32,
        /// Frame sampling stride for the sprite sheet (e.g., 3 = every 3rd frame).
        #[arg(long, default_value_t = 3)]
        sheet_step: usize,
    },
    /// Run a stage-gated concept-art-to-pixel-art conversion cycle from a manifest JSON.
    Cycle {
        /// Path to *.cycle.json manifest file.
        input: PathBuf,
        /// Output directory (defaults to output/cycles/<name>).
        #[arg(long)]
        out_dir: Option<PathBuf>,
        /// Stage gate to run: all | palette | pixelize | compose.
        #[arg(long, value_enum, default_value_t = cycle::CycleStage::All)]
        stage: cycle::CycleStage,
        /// Reuse existing <out-dir>/palette.json instead of re-running Oklab k-Means++.
        #[arg(long)]
        lock_palette: bool,
        /// Integer scale factor for composite preview PNG (Nearest-Neighbor).
        #[arg(long, default_value_t = 2)]
        scale: u32,
    },
    /// Render a declarative polar/SDF/FBM VFX recipe JSON (strict <=64 colors) with optional Godot 4 2.5D split sheets.
    VfxGraph {
        /// Path to VfxRecipe JSON file.
        input: PathBuf,
        /// Optional output directory (default: output/vfx_graph/<id>).
        #[arg(long)]
        out_dir: Option<PathBuf>,
        /// Built-in 64-color studio palette swap: crimson, azure, or jade.
        #[arg(long, default_value = "crimson")]
        palette: String,
        /// Export transparent 2.5D back/front split sheets and Godot 4 manifest.
        #[arg(long)]
        split_layers: bool,
        /// Nearest-neighbor integer scale for preview sheet and GIF.
        #[arg(long, default_value_t = 2, value_parser = clap::value_parser!(u32).range(1..=6))]
        scale: u32,
        /// Output structured JSON report to stdout.
        #[arg(long)]
        json: bool,
    },
    /// Validate an exported PNG for real-pixel-art compliance.
    Validate {
        input: PathBuf,
        #[arg(long, default_value_t = 64)]
        max_colors: usize,
        #[arg(long)]
        json: bool,
    },
    /// Validate an exported GIF for palette lock, frame rate, smoothness, and seamless looping.
    ValidateGif {
        input: PathBuf,
        #[arg(long, default_value_t = 64)]
        max_colors: usize,
        #[arg(long)]
        json: bool,
    },
}

#[derive(Debug, Deserialize)]
struct SceneSpec {
    width: u32,
    height: u32,
    #[serde(default = "default_max_colors")]
    max_colors: usize,
    palette: PaletteSpec,
    #[serde(default)]
    bg_index: u8,
    #[serde(default)]
    ops: Vec<DrawOp>,
    #[serde(default)]
    layers: Vec<LayerSpec>,
    #[serde(default)]
    post_ops: Vec<DrawOp>,
    #[serde(default)]
    animation: Option<AnimationSpec>,
}

#[derive(Debug, Deserialize)]
struct LayerSpec {
    #[serde(default)]
    #[allow(dead_code)]
    name: String,
    #[serde(default)]
    transparent_index: u8,
    #[serde(default)]
    offset_x: i32,
    #[serde(default)]
    offset_y: i32,
    #[serde(default)]
    bob_y_amp: f32,
    #[serde(default = "default_one")]
    bob_cycles: f32,
    #[serde(default)]
    orbit_radius: f32,
    #[serde(default)]
    orbit_phase_offset: f32,
    #[serde(default = "default_one")]
    orbit_cycles: f32,
    #[serde(default)]
    casts_shadow: bool,
    /// When true, ops run directly on the accumulated canvas (ideal for 2D raycast lighting,
    /// cluster_shade, or rim_light between background and character layers) and export the pixel
    /// diff as a separated layer PNG.
    #[serde(default)]
    blend_on_canvas: bool,
    #[serde(default)]
    only_on: Option<Vec<u8>>,
    ops: Vec<DrawOp>,
}

#[derive(Debug, Deserialize)]
struct AnimationSpec {
    frames: usize,
    #[serde(default = "default_delay_cs")]
    delay_cs: u16,
    #[serde(default)]
    cycles: Vec<ColorCycle>,
    /// If true (or if the scene uses animated ops), renders each frame at `phase = f / frames`.
    #[serde(default)]
    procedural: bool,
}

fn default_max_colors() -> usize {
    64
}
fn default_delay_cs() -> u16 {
    8
}
fn default_one() -> f32 {
    1.0
}

#[derive(Debug, Deserialize)]
#[serde(untagged)]
enum PaletteSpec {
    Preset(String),
    Custom {
        name: Option<String>,
        colors: Vec<String>,
        transparent_index: Option<u8>,
    },
}

#[derive(Debug, Deserialize)]
#[serde(tag = "op", rename_all = "snake_case")]
enum DrawOp {
    Voxel3d(Box<dotforge_core::sdf3d::voxel::Model>),
    Splat3d(Box<dotforge_core::sdf3d::splat::Model>),
    Sdf3d(Box<dotforge_core::sdf3d::scene::Scene>),
    Billboard3d(Box<dotforge_core::sdf3d::billboard::Billboard3d>),
    DepthOutline(Box<dotforge_core::sdf3d::gbuffer::DepthOutlineOp>),
    BeaconBeam3d(Box<dotforge_core::sdf3d::gbuffer::BeaconBeam3d>),
    Sprite(dotforge_core::sprite::Sprite),
    ClusterShade(dotforge_core::detail::ClusterShade),
    RimLight(dotforge_core::detail::RimLight),
    ComplementaryShade(dotforge_core::complement::ComplementaryShade),
    ComplementaryDither(dotforge_core::complement::ComplementaryDither),
    ColorVibration(dotforge_core::complement::ColorVibration),
    ChromaticAberration(dotforge_core::complement::ChromaticAberration),
    Pixel {
        x: i32,
        y: i32,
        color: u8,
    },
    Line {
        x0: i32,
        y0: i32,
        x1: i32,
        y1: i32,
        color: u8,
    },
    Rect {
        x: i32,
        y: i32,
        w: i32,
        h: i32,
        color: u8,
    },
    StrokeRect {
        x: i32,
        y: i32,
        w: i32,
        h: i32,
        color: u8,
    },
    Circle {
        cx: i32,
        cy: i32,
        r: i32,
        color: u8,
    },
    StrokeCircle {
        cx: i32,
        cy: i32,
        r: i32,
        color: u8,
    },
    Polygon {
        points: Vec<(i32, i32)>,
        color: u8,
    },
    FloodFill {
        x: i32,
        y: i32,
        color: u8,
    },
    Gradient {
        x: i32,
        y: i32,
        w: i32,
        h: i32,
        dir: GradientDir,
        ramp: Vec<u8>,
        #[serde(default = "default_matrix")]
        matrix: OrderedMatrix,
    },
    Sdf {
        sdf: Sdf2D,
        ramp: Vec<u8>,
        #[serde(default)]
        shade: SdfShadeParams,
    },
    NoiseClusters {
        x: i32,
        y: i32,
        w: i32,
        h: i32,
        #[serde(default = "default_noise_kind")]
        kind: NoiseKind,
        #[serde(default = "default_noise_scale")]
        scale: f32,
        #[serde(default = "default_seed")]
        seed: u32,
        #[serde(default = "default_octaves")]
        octaves: u32,
        #[serde(default)]
        threshold: f32,
        ramp: Vec<u8>,
        #[serde(default = "default_matrix")]
        matrix: OrderedMatrix,
        #[serde(default)]
        only_on: Option<Vec<u8>>,
    },
    Scatter {
        x: i32,
        y: i32,
        w: i32,
        h: i32,
        count: usize,
        #[serde(default = "default_seed")]
        seed: u32,
        colors: Vec<u8>,
        #[serde(default)]
        twinkle_cross: bool,
        #[serde(default)]
        only_on: Option<Vec<u8>>,
    },
    DriftingClouds {
        x: i32,
        y: i32,
        w: i32,
        h: i32,
        #[serde(default = "default_cloud_scale")]
        scale: f32,
        #[serde(default = "default_seed")]
        seed: u32,
        #[serde(default = "default_octaves")]
        octaves: u32,
        #[serde(default = "default_cloud_thresh")]
        threshold: f32,
        #[serde(default = "default_one")]
        drift_cycles: f32,
        ramp: Vec<u8>,
        #[serde(default = "default_matrix")]
        matrix: OrderedMatrix,
    },
    TwinklingStars {
        x: i32,
        y: i32,
        w: i32,
        h: i32,
        count: usize,
        #[serde(default = "default_seed")]
        seed: u32,
        ramp: Vec<u8>,
        #[serde(default)]
        only_on: Option<Vec<u8>>,
    },
    WaterWaves {
        x: i32,
        y: i32,
        w: i32,
        h: i32,
        #[serde(default = "default_wave_rows")]
        wave_rows: f32,
        #[serde(default = "default_two")]
        speed_cycles: f32,
        ramp: Vec<u8>,
        #[serde(default = "default_scanline")]
        matrix: OrderedMatrix,
    },
    WaterReflection {
        cx: f32,
        y_start: i32,
        height: i32,
        top_half_width: f32,
        ramp: Vec<u8>,
    },
    VolumetricBeam {
        origin_x: f32,
        origin_y: f32,
        length: f32,
        #[serde(default = "default_spread")]
        spread_deg: f32,
        #[serde(default)]
        motion: BeamMotion,
        ramp: Vec<u8>,
        #[serde(default = "default_matrix")]
        matrix: OrderedMatrix,
        #[serde(default)]
        preserve_indices: Vec<u8>,
    },
    ShorelineFoam {
        y_min: i32,
        y_max: i32,
        water_indices: Vec<u8>,
        rock_indices: Vec<u8>,
        foam_ramp: Vec<u8>,
    },
    Outline {
        bg_index: u8,
        style: OutlineStyle,
        #[serde(default = "default_conn")]
        connectivity: Connectivity,
    },
    RemoveOrphans {
        #[serde(default)]
        protect: Vec<u8>,
    },
    PointLight(PointLightSpec),
    /// Sample the same normalized frame clock as sprite animation.
    PointLightTrack {
        frames: Vec<PointLightSpec>,
    },
    AmbientDarken {
        tint: String,
        strength: f32,
        #[serde(default = "default_matrix")]
        matrix: OrderedMatrix,
        #[serde(default)]
        exclude_indices: Vec<u8>,
    },
    EmissiveBloom {
        emissive_indices: Vec<u8>,
        radius: i32,
        #[serde(default = "default_one")]
        intensity: f32,
        #[serde(default)]
        tint: Option<String>,
        #[serde(default = "default_matrix")]
        matrix: OrderedMatrix,
    },
    DynamicRimLight {
        light: PointLightSpec,
        rim_index: u8,
    },
}

impl DrawOp {
    fn is_time_dependent(&self) -> bool {
        match self {
            DrawOp::Sprite(sprite) => sprite.frames.len() > 1,
            DrawOp::Sdf3d(scene) => scene.animated(),
            DrawOp::Billboard3d(b) => b.animated(),
            DrawOp::Voxel3d(_) => true,
            DrawOp::Splat3d(m) => m.animated(),
            DrawOp::DepthOutline(_) => false,
            DrawOp::BeaconBeam3d(beam) => beam.animated(),
            DrawOp::ChromaticAberration(op) => op.animated(),
            DrawOp::PointLightTrack { .. } => true,
            DrawOp::DriftingClouds { .. }
            | DrawOp::TwinklingStars { .. }
            | DrawOp::WaterWaves { .. }
            | DrawOp::WaterReflection { .. }
            | DrawOp::VolumetricBeam { .. }
            | DrawOp::ShorelineFoam { .. } => true,
            DrawOp::PointLight(spec) => {
                spec.orbit_radius.abs() > 1e-4 || spec.pulse_amp.abs() > 1e-4
            }
            DrawOp::DynamicRimLight { light, .. } => {
                light.orbit_radius.abs() > 1e-4 || light.pulse_amp.abs() > 1e-4
            }
            _ => false,
        }
    }
}

fn default_matrix() -> OrderedMatrix {
    OrderedMatrix::Bayer4x4
}
fn default_scanline() -> OrderedMatrix {
    OrderedMatrix::HorizontalScanline
}
fn default_conn() -> Connectivity {
    Connectivity::Four
}
fn default_noise_kind() -> NoiseKind {
    NoiseKind::Fbm
}
fn default_noise_scale() -> f32 {
    16.0
}
fn default_cloud_scale() -> f32 {
    28.0
}
fn default_cloud_thresh() -> f32 {
    0.55
}
fn default_wave_rows() -> f32 {
    7.0
}
fn default_two() -> f32 {
    2.0
}
fn default_spread() -> f32 {
    12.0
}
fn default_seed() -> u32 {
    42
}
fn default_octaves() -> u32 {
    3
}

fn resolve_palette(spec: &PaletteSpec, max_colors: usize) -> Result<Palette, String> {
    match spec {
        PaletteSpec::Preset(name) => {
            let pal =
                Palette::preset(name).ok_or_else(|| format!("unknown palette preset '{name}'"))?;
            if pal.len() > max_colors {
                return Err(format!(
                    "preset '{}' has {} colors, exceeding max_colors={max_colors}",
                    pal.name,
                    pal.len()
                ));
            }
            Ok(pal)
        }
        PaletteSpec::Custom {
            name,
            colors,
            transparent_index,
        } => {
            let mut parsed = Vec::with_capacity(colors.len());
            for hex in colors {
                parsed.push(Rgba8::from_hex(hex)?);
            }
            if let Some(ti) = *transparent_index {
                if let Some(c) = parsed.get_mut(ti as usize) {
                    c.a = 0;
                }
            }
            Palette::new(
                name.clone().unwrap_or_else(|| "Custom".into()),
                parsed,
                max_colors,
                *transparent_index,
            )
        }
    }
}

fn apply_ops(
    canvas: &mut IndexedCanvas,
    ops: &[DrawOp],
    phase: f32,
    layer_occluders: Option<&[bool]>,
) -> Result<(), String> {
    apply_ops_with_gbuffer(canvas, ops, phase, layer_occluders, None)
}

fn apply_ops_with_gbuffer(
    canvas: &mut IndexedCanvas,
    ops: &[DrawOp],
    phase: f32,
    layer_occluders: Option<&[bool]>,
    mut gbuffer: Option<&mut dotforge_core::sdf3d::gbuffer::GBuffer>,
) -> Result<(), String> {
    for op in ops {
        match op {
            DrawOp::ClusterShade(pass) => pass.apply(canvas)?,
            DrawOp::ComplementaryShade(pass) => pass.apply(canvas)?,
            DrawOp::ComplementaryDither(pass) => pass.apply(canvas)?,
            DrawOp::ColorVibration(pass) => pass.apply(canvas)?,
            DrawOp::ChromaticAberration(pass) => pass.apply(canvas, phase)?,
            DrawOp::Sprite(sprite) => sprite.draw(canvas, phase)?,
            DrawOp::RimLight(pass) => pass.apply(canvas)?,
            DrawOp::Pixel { x, y, color } => canvas.set_pixel(*x, *y, *color),
            DrawOp::Line {
                x0,
                y0,
                x1,
                y1,
                color,
            } => draw_line(canvas, *x0, *y0, *x1, *y1, *color),
            DrawOp::Rect { x, y, w, h, color } => fill_rect(canvas, *x, *y, *w, *h, *color),
            DrawOp::StrokeRect { x, y, w, h, color } => stroke_rect(canvas, *x, *y, *w, *h, *color),
            DrawOp::Circle { cx, cy, r, color } => fill_circle(canvas, *cx, *cy, *r, *color),
            DrawOp::StrokeCircle { cx, cy, r, color } => draw_circle(canvas, *cx, *cy, *r, *color),
            DrawOp::Polygon { points, color } => fill_polygon(canvas, points, *color),
            DrawOp::FloodFill { x, y, color } => flood_fill(canvas, *x, *y, *color),
            DrawOp::Gradient {
                x,
                y,
                w,
                h,
                dir,
                ramp,
                matrix,
            } => fill_gradient_dithered(canvas, *x, *y, *w, *h, *dir, ramp, *matrix),
            DrawOp::Sdf { sdf, ramp, shade } => render_sdf_shaded(canvas, sdf, ramp, shade),
            DrawOp::Sdf3d(scene) => scene.render_with_gbuffer(canvas, phase, gbuffer.as_deref_mut())?,
            DrawOp::Billboard3d(b) => b.render_with_gbuffer(canvas, phase, gbuffer.as_deref_mut())?,
            DrawOp::Voxel3d(model) => model.render_with_gbuffer(canvas, phase, gbuffer.as_deref_mut())?,
            DrawOp::Splat3d(model) => model.render_with_gbuffer(canvas, phase, gbuffer.as_deref_mut())?,
            DrawOp::DepthOutline(op) => {
                let gb = gbuffer
                    .as_deref()
                    .ok_or_else(|| "depth_outline requires an active 3D G-buffer".to_string())?;
                op.render(canvas, gb)?;
            }
            DrawOp::BeaconBeam3d(beam) => {
                beam.render(canvas, gbuffer.as_deref(), phase)?;
            }
            DrawOp::NoiseClusters {
                x,
                y,
                w,
                h,
                kind,
                scale,
                seed,
                octaves,
                threshold,
                ramp,
                matrix,
                only_on,
            } => fill_noise_clusters(
                canvas,
                *x,
                *y,
                *w,
                *h,
                *kind,
                *scale,
                *seed,
                *octaves,
                *threshold,
                ramp,
                *matrix,
                only_on.as_deref(),
            ),
            DrawOp::Scatter {
                x,
                y,
                w,
                h,
                count,
                seed,
                colors,
                twinkle_cross,
                only_on,
            } => {
                if *w <= 0 || *h <= 0 || colors.is_empty() {
                    continue;
                }
                let mut state = (*seed as u64).wrapping_add(0x9E37_79B9_7F4A_7C15);
                let mut next_u32 = || -> u32 {
                    state ^= state >> 12;
                    state ^= state << 25;
                    state ^= state >> 27;
                    (state.wrapping_mul(0x2545_F491_4F6C_DD1D) >> 32) as u32
                };
                for i in 0..*count {
                    let px = *x + (next_u32() % (*w as u32)) as i32;
                    let py = *y + (next_u32() % (*h as u32)) as i32;
                    if let Some(mask) = only_on {
                        match canvas.get_pixel(px, py) {
                            Some(cur) if mask.contains(&cur) => {}
                            _ => continue,
                        }
                    }
                    let c = colors[i % colors.len()];
                    canvas.set_pixel(px, py, c);
                    if *twinkle_cross && i % 5 == 0 {
                        let dim = colors[0];
                        canvas.set_pixel(px - 1, py, dim);
                        canvas.set_pixel(px + 1, py, dim);
                        canvas.set_pixel(px, py - 1, dim);
                        canvas.set_pixel(px, py + 1, dim);
                    }
                }
            }
            DrawOp::DriftingClouds {
                x,
                y,
                w,
                h,
                scale,
                seed,
                octaves,
                threshold,
                drift_cycles,
                ramp,
                matrix,
            } => render_drifting_clouds(
                canvas,
                *x,
                *y,
                *w,
                *h,
                *scale,
                *seed,
                *octaves,
                *threshold,
                *drift_cycles,
                phase,
                ramp,
                *matrix,
            ),
            DrawOp::TwinklingStars {
                x,
                y,
                w,
                h,
                count,
                seed,
                ramp,
                only_on,
            } => render_twinkling_stars(
                canvas,
                *x,
                *y,
                *w,
                *h,
                *count,
                *seed,
                phase,
                ramp,
                only_on.as_deref(),
            ),
            DrawOp::WaterWaves {
                x,
                y,
                w,
                h,
                wave_rows,
                speed_cycles,
                ramp,
                matrix,
            } => render_water_waves(
                canvas,
                *x,
                *y,
                *w,
                *h,
                phase,
                *wave_rows,
                *speed_cycles,
                ramp,
                *matrix,
            ),
            DrawOp::WaterReflection {
                cx,
                y_start,
                height,
                top_half_width,
                ramp,
            } => render_water_reflection(
                canvas,
                *cx,
                *y_start,
                *height,
                *top_half_width,
                phase,
                ramp,
            ),
            DrawOp::VolumetricBeam {
                origin_x,
                origin_y,
                length,
                spread_deg,
                motion,
                ramp,
                matrix,
                preserve_indices,
            } => render_volumetric_beam(
                canvas,
                *origin_x,
                *origin_y,
                *length,
                *spread_deg,
                *motion,
                phase,
                ramp,
                *matrix,
                preserve_indices,
            ),
            DrawOp::ShorelineFoam {
                y_min,
                y_max,
                water_indices,
                rock_indices,
                foam_ramp,
            } => render_shoreline_foam(
                canvas,
                *y_min,
                *y_max,
                water_indices,
                rock_indices,
                foam_ramp,
                phase,
            ),
            DrawOp::Outline {
                bg_index,
                style,
                connectivity,
            } => apply_outline(canvas, *bg_index, *style, *connectivity),
            DrawOp::RemoveOrphans { protect } => {
                remove_orphans(canvas, protect);
            }
            DrawOp::PointLight(spec) => {
                apply_point_light(canvas, spec, layer_occluders, phase)?;
            }
            DrawOp::PointLightTrack { frames } => {
                if frames.is_empty() {
                    return Err("point_light_track requires at least one frame".into());
                }
                let index =
                    ((phase.rem_euclid(1.0) * frames.len() as f32) as usize).min(frames.len() - 1);
                apply_point_light(canvas, &frames[index], layer_occluders, phase)?;
            }
            DrawOp::AmbientDarken {
                tint,
                strength,
                matrix,
                exclude_indices,
            } => {
                apply_ambient_darken(canvas, tint, *strength, *matrix, exclude_indices)?;
            }
            DrawOp::EmissiveBloom {
                emissive_indices,
                radius,
                intensity,
                tint,
                matrix,
            } => {
                apply_emissive_bloom(
                    canvas,
                    emissive_indices,
                    *radius,
                    *intensity,
                    tint.as_deref(),
                    *matrix,
                )?;
            }
            DrawOp::DynamicRimLight { light, rim_index } => {
                if let Some(occ) = layer_occluders {
                    apply_dynamic_rim_light(canvas, light, occ, *rim_index, phase);
                }
            }
        }
    }
    Ok(())
}

fn scene_has_time_ops(spec: &SceneSpec) -> bool {
    spec.ops.iter().any(DrawOp::is_time_dependent)
        || spec.post_ops.iter().any(DrawOp::is_time_dependent)
        || spec.layers.iter().any(|l| {
            l.bob_y_amp.abs() > 0.0
                || l.orbit_radius.abs() > 1e-4
                || l.ops.iter().any(DrawOp::is_time_dependent)
        })
}

fn run_scene_at(
    spec: &SceneSpec,
    frame: usize,
    layers_dir: Option<&std::path::Path>,
) -> Result<IndexedCanvas, String> {
    let phase = frame as f32 / spec.animation.as_ref().map_or(1, |a| a.frames.max(1)) as f32;
    let pal = resolve_palette(&spec.palette, spec.max_colors)?;
    let mut canvas = IndexedCanvas::new(spec.width, spec.height, pal.clone(), spec.bg_index)?;
    let w = spec.width as i32;
    let h = spec.height as i32;
    let mut occluder_mask = vec![false; (w * h) as usize];
    let mut has_shadow_layer = false;
    let uses_gbuffer = spec.ops.iter().chain(spec.post_ops.iter()).chain(
        spec.layers
            .iter()
            .filter(|l| l.blend_on_canvas)
            .flat_map(|l| l.ops.iter()),
    ).any(|op| {
        matches!(
            op,
            DrawOp::Sdf3d(_)
                | DrawOp::Billboard3d(_)
                | DrawOp::Voxel3d(_)
                | DrawOp::Splat3d(_)
                | DrawOp::DepthOutline(_)
                | DrawOp::BeaconBeam3d(_)
        )
    });
    let mut gbuffer = uses_gbuffer
        .then(|| dotforge_core::sdf3d::gbuffer::GBuffer::new(spec.width as usize, spec.height as usize));

    apply_ops_with_gbuffer(&mut canvas, &spec.ops, phase, None, gbuffer.as_mut())?;
    let mut stack = Vec::new();
    let mut export = |name: &str, image: &IndexedCanvas, coverage: &[bool]| -> Result<(), String> {
        if let Some(dir) = layers_dir {
            let file = format!("{:03}.png", stack.len());
            dotforge_core::export::save_layer_png(image, coverage, &dir.join(&file))?;
            stack.push(serde_json::json!({"name":name,"file":file}));
        }
        Ok(())
    };
    if let Some(dir) = layers_dir {
        fs::create_dir_all(dir).map_err(|e| e.to_string())?;
        export("Base", &canvas, &vec![true; canvas.pixels().len()])?;
    }

    for layer in &spec.layers {
        let occ_ref = if has_shadow_layer {
            Some(occluder_mask.as_slice())
        } else {
            None
        };
        if layer.blend_on_canvas {
            let before = layers_dir.is_some().then(|| canvas.pixels().to_vec());
            apply_ops_with_gbuffer(&mut canvas, &layer.ops, phase, occ_ref, gbuffer.as_mut())?;
            if let Some(prev) = before {
                let changed: Vec<bool> = canvas
                    .pixels()
                    .iter()
                    .zip(prev)
                    .map(|(&a, b)| a != b)
                    .collect();
                export(&layer.name, &canvas, &changed)?;
            }
            continue;
        }
        let mut l_canvas = IndexedCanvas::new(
            spec.width,
            spec.height,
            pal.clone(),
            layer.transparent_index,
        )?;
        apply_ops(&mut l_canvas, &layer.ops, phase, occ_ref)?;
        let dy_bob = if layer.bob_y_amp.abs() > 0.0 {
            ((phase * layer.bob_cycles * TAU).sin() * layer.bob_y_amp).round() as i32
        } else {
            0
        };
        let (dx_orb, dy_orb) = if layer.orbit_radius.abs() > 1e-4 {
            let theta =
                TAU * (phase * layer.orbit_cycles.round().max(1.0) + layer.orbit_phase_offset);
            (
                (theta.cos() * layer.orbit_radius).round() as i32,
                (theta.sin() * layer.orbit_radius).round() as i32,
            )
        } else {
            (0, 0)
        };
        let ox = layer.offset_x + dx_orb;
        let oy = layer.offset_y + dy_bob + dy_orb;
        if layers_dir.is_some() {
            let mut aligned = IndexedCanvas::new(
                spec.width,
                spec.height,
                pal.clone(),
                layer.transparent_index,
            )?;
            if let Some(mask) = &layer.only_on {
                // Masked compositing currently uses canvas coordinates.
                for (i, &idx) in canvas.pixels().iter().enumerate() {
                    if mask.contains(&idx) {
                        aligned.pixels_mut()[i] = l_canvas.pixels()[i];
                    }
                }
            } else {
                aligned.composite_over(&l_canvas, ox, oy, layer.transparent_index);
            }
            let visible: Vec<_> = aligned
                .pixels()
                .iter()
                .map(|&p| p != layer.transparent_index)
                .collect();
            export(&layer.name, &aligned, &visible)?;
        }

        if layer.casts_shadow {
            has_shadow_layer = true;
            for sy in 0..h {
                for sx in 0..w {
                    if let Some(p) = l_canvas.get_pixel(sx, sy) {
                        if p != layer.transparent_index {
                            let tx = sx + ox;
                            let ty = sy + oy;
                            if tx >= 0 && ty >= 0 && tx < w && ty < h {
                                occluder_mask[(ty * w + tx) as usize] = true;
                            }
                        }
                    }
                }
            }
        }

        if let Some(mask) = &layer.only_on {
            canvas.composite_masked(&l_canvas, layer.transparent_index, mask);
        } else {
            canvas.composite_over(&l_canvas, ox, oy, layer.transparent_index);
        }
    }

    let occ_ref = if has_shadow_layer {
        Some(occluder_mask.as_slice())
    } else {
        None
    };
    let before =
        (layers_dir.is_some() && !spec.post_ops.is_empty()).then(|| canvas.pixels().to_vec());
    apply_ops_with_gbuffer(&mut canvas, &spec.post_ops, phase, occ_ref, gbuffer.as_mut())?;
    if let Some(indices) = before {
        let changed: Vec<_> = canvas
            .pixels()
            .iter()
            .zip(indices)
            .map(|(&a, b)| a != b)
            .collect();
        export("Post effects (baked difference)", &canvas, &changed)?;
    }
    if let Some(dir) = layers_dir {
        let manifest = serde_json::json!({"width":spec.width,"height":spec.height,"frame":frame,"delay_cs":spec.animation.as_ref().map(|a|a.delay_cs),"bottom_to_top":stack});
        fs::write(
            dir.join("layers.json"),
            serde_json::to_string_pretty(&manifest).map_err(|e| e.to_string())?,
        )
        .map_err(|e| e.to_string())?;
    }

    canvas.validate_palette_lock()?;
    Ok(canvas)
}

fn render_demo() -> Result<IndexedCanvas, String> {
    let pal = Palette::db16();
    let w = 64u32;
    let h = 64u32;
    let mut canvas = IndexedCanvas::new(w, h, pal, 0)?;

    let sky_ramp = [0u8, 1, 6, 9, 14, 15];
    fill_gradient_dithered(
        &mut canvas,
        0,
        0,
        64,
        42,
        GradientDir::Vertical,
        &sky_ramp,
        OrderedMatrix::Bayer4x4,
    );
    fill_polygon(&mut canvas, &[(0, 42), (14, 28), (30, 42)], 2);
    fill_polygon(&mut canvas, &[(22, 42), (44, 24), (64, 42)], 1);

    let water_ramp = [2u8, 8, 13, 14];
    fill_gradient_dithered(
        &mut canvas,
        0,
        42,
        64,
        22,
        GradientDir::Vertical,
        &water_ramp,
        OrderedMatrix::HorizontalScanline,
    );

    let mut orb_layer = IndexedCanvas::new(w, h, Palette::db16(), 0)?;
    let orb_ramp = [2u8, 8, 13, 15];
    let cx = 32.0f32;
    let cy = 28.0f32;
    let r = 13.0f32;
    let light = (-0.58f32, -0.58f32, 0.57f32);

    for y in 12..44 {
        for x in 16..48 {
            let dx = (x as f32 + 0.5 - cx) / r;
            let dy = (y as f32 + 0.5 - cy) / r;
            let d2 = dx * dx + dy * dy;
            if d2 <= 1.0 {
                let dz = (1.0 - d2).sqrt();
                let ndotl = (dx * light.0 + dy * light.1 + dz * light.2).clamp(0.0, 1.0);
                let rim = if dz < 0.35 && dx > 0.25 && dy > 0.25 {
                    0.28
                } else {
                    0.0
                };
                let shade = (ndotl * 0.92 + rim).clamp(0.0, 1.0);
                let idx = dither_ramp_pixel(
                    x as u32,
                    y as u32,
                    shade,
                    &orb_ramp,
                    OrderedMatrix::Bayer4x4,
                );
                orb_layer.set_pixel(x, y, idx);
            }
        }
    }
    orb_layer.set_pixel(27, 22, 15);
    orb_layer.set_pixel(28, 22, 15);
    orb_layer.set_pixel(27, 23, 15);
    apply_outline(
        &mut orb_layer,
        0,
        OutlineStyle::SelOut {
            lit_index: 8,
            shadow_index: 0,
        },
        Connectivity::Four,
    );

    for y in 0..h as i32 {
        for x in 0..w as i32 {
            let dx = x as f32 + 0.5 - cx;
            let dy = y as f32 + 0.5 - cy;
            if dx * dx + dy * dy <= (r + 1.4) * (r + 1.4) {
                if let Some(p) = orb_layer.get_pixel(x, y) {
                    if p != 0 || (dx * dx + dy * dy <= (r + 1.2) * (r + 1.2) && dx + dy > 0.0) {
                        canvas.set_pixel(x, y, p);
                    }
                }
            }
        }
    }

    draw_line(&mut canvas, 26, 48, 38, 48, 15);
    draw_line(&mut canvas, 28, 51, 36, 51, 13);
    draw_line(&mut canvas, 30, 54, 34, 54, 15);

    canvas.validate_palette_lock()?;
    Ok(canvas)
}

fn run() -> Result<(), String> {
    let cli = Cli::parse();
    match cli.command {
        Commands::Character { stage, input, out_dir } => character::run(stage, &input, &out_dir),
        Commands::Mcp { cwd } => mcp::run_mcp_server(cwd.as_deref()),
        Commands::VfxGraph {
            input,
            out_dir,
            palette,
            split_layers,
            scale,
            json,
        } => vfx_graph_cmd::run_vfx_graph(
            &input,
            out_dir.as_deref(),
            &palette,
            split_layers,
            scale,
            json,
        ),
        Commands::SurfelBake { input, out_dir } => {
            surfel_bake::run_surfel_bake(&input, out_dir.as_deref())
        }
        Commands::Voxel { input, out_dir, python } => {
            let exe = python.or_else(|| std::env::var_os("DOTFORGE_PYTHON").map(PathBuf::from))
                .unwrap_or_else(|| PathBuf::from(if cfg!(windows) {
                    "python"
                } else { "python3" }));
            let script = PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("../../tools/voxel_cycle.py");
            let mut cmd = std::process::Command::new(&exe);
            cmd.arg(script).arg(input);
            if let Some(dir) = out_dir {
                cmd.arg("--out-dir").arg(dir);
            }
            let result = cmd.status().map_err(|e| format!("{}: {e}", exe.display()))?;
            if !result.success() {
                return Err(format!("voxel bake failed ({result})"));
            }
            Ok(())
        }
        Commands::Lighthouse3d { output, frames, scale } => {
            let path = "scenes/twilight_lighthouse_3d.json";
            let text = fs::read_to_string(path).map_err(|e| format!("{path}: {e}"))?;
            let mut scene: SceneSpec = serde_json::from_str(&text).map_err(|e| e.to_string())?;
            let anim = scene.animation.as_mut().ok_or("missing animation")?;
            if let Some(count) = frames {
                anim.frames = count.into();
            }
            if anim.frames == 0 {
                return Err("animation needs at least one frame".into());
            }
            let images = (0..anim.frames)
                .map(|i| run_scene_at(&scene, i, None))
                .collect::<Result<Vec<_>, _>>()?;
            save_indexed_png(&images[0], output.with_extension("png"))?;
            let anim = scene.animation.as_ref().unwrap();
            save_frames_gif(&images, &anim.cycles, anim.delay_cs, scale, output)
        }
        Commands::Cycle {
            input,
            out_dir,
            stage,
            lock_palette,
            scale,
        } => cycle::run_cycle(&input, out_dir, stage, lock_palette, scale),
        Commands::Palettes => {
            println!("Built-in Palette Presets:");
            for name in Palette::preset_names() {
                if let Some(p) = Palette::preset(name) {
                    println!("  - {:10} : {} (max {} colors)", name, p.name, p.max_colors);
                }
            }
            Ok(())
        }
        Commands::Demo { out_dir, scale } => {
            let canvas = render_demo()?;
            let report = validate_canvas(&canvas);
            let p1 = out_dir.join("demo_1x.png");
            let p_up = out_dir.join(format!("demo_{scale}x.png"));
            save_indexed_png(&canvas, &p1)?;
            save_upscaled_png(&canvas, &p_up, scale)?;
            println!(
                "Rendered demo ({}x{}, {}/{} colors, true-orphan {:.2}%):\n  1x Indexed PNG : {}\n  {}x Preview PNG : {}",
                report.width,
                report.height,
                report.unique_colors,
                report.max_colors_limit,
                report.true_orphan_8_ratio * 100.0,
                p1.display(),
                scale,
                p_up.display()
            );
            Ok(())
        }
        Commands::Render {
            input,
            post_ops,
            layers_dir,
            layer_frames,
            output,
            preview,
            scale,
            gif,
            gif_scale,
            sheet,
            sheet_cols,
            sheet_step,
        } => {
            let text = fs::read_to_string(&input)
                .map_err(|e| format!("failed to read {}: {e}", input.display()))?;
            let mut spec: SceneSpec =
                serde_json::from_str(&text).map_err(|e| format!("invalid scene json: {e}"))?;
            if let Some(path) = post_ops {
                let extra = fs::read_to_string(&path)
                    .map_err(|e| format!("failed to read {}: {e}", path.display()))?;
                let ops: Vec<DrawOp> = serde_json::from_str(&extra)
                    .map_err(|e| format!("invalid post_ops in {}: {e}", path.display()))?;
                spec.post_ops.extend(ops);
            }

            if layer_frames && spec.animation.as_ref().is_none_or(|a| a.frames == 0) {
                return Err("--layer-frames requires animation with at least one frame".into());
            }
            let frame0 = run_scene_at(&spec, 0, layers_dir.as_deref())?;
            let report = validate_canvas(&frame0);
            save_indexed_png(&frame0, &output)?;
            if let Some(prev) = &preview {
                save_upscaled_png(&frame0, prev, scale)?;
            }

            if gif.is_some() || sheet.is_some() || layer_frames {
                let anim = spec.animation.as_ref().ok_or_else(|| {
                    "scene JSON has no `animation` block for --gif/--sheet export".to_string()
                })?;
                let is_procedural = anim.procedural || scene_has_time_ops(&spec);

                if is_procedural || layer_frames {
                    let keep_frames = gif.is_some() || sheet.is_some();
                    let mut frames = Vec::new();
                    if keep_frames {
                        frames.push(frame0.clone());
                    }
                    for f in 1..anim.frames {
                        let dir = layers_dir
                            .as_ref()
                            .filter(|_| layer_frames)
                            .map(|root| root.join(format!("frame_{f:04}")));
                        let image = run_scene_at(&spec, f, dir.as_deref())?;
                        if keep_frames {
                            frames.push(image);
                        }
                    }
                    if let Some(gif_path) = &gif {
                        save_frames_gif(&frames, &anim.cycles, anim.delay_cs, gif_scale, gif_path)?;
                    }
                    if let Some(sheet_path) = &sheet {
                        save_sprite_sheet_png(&frames, sheet_cols, sheet_step, sheet_path)?;
                    }
                } else {
                    if let Some(gif_path) = &gif {
                        save_color_cycle_gif(
                            &frame0,
                            &anim.cycles,
                            anim.frames,
                            anim.delay_cs,
                            gif_scale,
                            gif_path,
                        )?;
                    }
                    if let Some(sheet_path) = &sheet {
                        save_sprite_sheet_png(&[frame0.clone()], 1, 1, sheet_path)?;
                    }
                }
            }

            println!(
                "Rendered {}x{} ({}/{} colors, true-orphan {:.2}%, passed={}) -> {}",
                report.width,
                report.height,
                report.unique_colors,
                report.max_colors_limit,
                report.true_orphan_8_ratio * 100.0,
                report.passed,
                output.display()
            );
            if let Some(prev) = preview {
                println!("  Preview ({scale}x): {}", prev.display());
            }
            if let Some(g) = gif {
                println!("  Animated GIF ({gif_scale}x): {}", g.display());
            }
            if let Some(s) = sheet {
                println!("  Sprite Sheet: {}", s.display());
            }
            for w in &report.warnings {
                println!("  [WARN] {w}");
            }
            Ok(())
        }
        Commands::Validate {
            input,
            max_colors,
            json,
        } => {
            let report = validate_png_file(&input, max_colors)?;
            if json {
                println!(
                    "{}",
                    serde_json::to_string_pretty(&report).map_err(|e| e.to_string())?
                );
            } else {
                println!("Real-Pixel-Art Validation: {}", input.display());
                println!("  Dimensions       : {}x{}", report.width, report.height);
                println!("  Indexed PNG      : {}", report.is_indexed_png);
                println!(
                    "  Unique Colors    : {} / {} (ok={})",
                    report.unique_colors, report.max_colors_limit, report.palette_ok
                );
                println!(
                    "  Orphan (4-conn)  : {} ({:.2}%, includes dithering)",
                    report.orphan_4_pixels,
                    report.orphan_4_ratio * 100.0
                );
                println!(
                    "  True Orphan (8c) : {} ({:.2}%)",
                    report.true_orphan_8_pixels,
                    report.true_orphan_8_ratio * 100.0
                );
                for w in &report.warnings {
                    println!("  [WARN] {w}");
                }
                println!(
                    "  Result           : {}",
                    if report.passed { "PASS" } else { "FAIL" }
                );
            }
            if !report.passed {
                return Err("real-pixel-art validation failed".into());
            }
            Ok(())
        }
        Commands::ValidateGif {
            input,
            max_colors,
            json,
        } => {
            let report = validate_gif_file(&input, max_colors)?;
            if json {
                println!(
                    "{}",
                    serde_json::to_string_pretty(&report).map_err(|e| e.to_string())?
                );
            } else {
                println!("Real-Pixel-Art GIF Validation: {}", input.display());
                println!("  Dimensions         : {}x{}", report.width, report.height);
                println!(
                    "  Frames / FPS       : {} frames @ {:.1} fps",
                    report.frame_count, report.approx_fps
                );
                println!(
                    "  Max Frame Colors   : {} / {} (ok={})",
                    report.max_frame_colors, report.max_colors_limit, report.palette_ok
                );
                println!("  Avg Frame Delta    : {:.2}%", report.avg_frame_delta_pct);
                println!("  Max Frame Delta    : {:.2}%", report.max_frame_delta_pct);
                println!(
                    "  Loop Seam Delta    : {:.2}% (ratio {:.2}x)",
                    report.loop_seam_delta_pct, report.seam_smoothness_ratio
                );
                for w in &report.warnings {
                    println!("  [WARN] {w}");
                }
                println!(
                    "  Result             : {}",
                    if report.passed { "PASS" } else { "FAIL" }
                );
            }
            if !report.passed {
                return Err("real-pixel-art GIF validation failed".into());
            }
            Ok(())
        }
    }
}

fn main() {
    if let Err(err) = run() {
        eprintln!("error: {err}");
        std::process::exit(1);
    }
}

#[cfg(test)]
mod sdf3d_tests {
    use super::*;
    const BASIC: &str = include_str!("../../../scenes/sdf3d_basic.json");

    #[test]
    fn camera_rotates_and_wraps() {
        let scene: SceneSpec = serde_json::from_str(BASIC).unwrap();
        assert!(scene_has_time_ops(&scene));
        let first = run_scene_at(&scene, 0, None).unwrap();
        assert_ne!(first.pixels(), run_scene_at(&scene, 12, None).unwrap().pixels());
        assert_eq!(first.pixels(), run_scene_at(&scene, 48, None).unwrap().pixels());
    }

    #[test]
    fn rejects_invalid_sdf_inputs() {
        let mut json: serde_json::Value = serde_json::from_str(BASIC).unwrap();
        for (path, value) in [
            ("/ops/0/objects/0/material", serde_json::json!("missing")),
            ("/ops/0/materials/gold/ramp/0", serde_json::json!(16)),
            ("/ops/0/objects/1/sdf/radius", serde_json::json!(0)),
            ("/ops/0/epsilon", serde_json::json!(-1)),
        ] {
            let old = json.pointer_mut(path).unwrap().take();
            *json.pointer_mut(path).unwrap() = value;
            let scene: SceneSpec = serde_json::from_value(json.clone()).unwrap();
            assert!(run_scene_at(&scene, 0, None).is_err(), "{path}");
            *json.pointer_mut(path).unwrap() = old;
        }
    }

    #[test]
    fn lantern_has_no_phantom_surfaces() {
        let scene: SceneSpec = serde_json::from_str(include_str!(
            "../../../scenes/twilight_lighthouse_3d.json"
        )).unwrap();
        let mut canvas = IndexedCanvas::new(256, 256, Palette::pico8_16(), 15).unwrap();
        let op = scene.ops.iter().find(|op| matches!(op, DrawOp::Sdf3d(_))).unwrap();
        apply_ops(&mut canvas, std::slice::from_ref(op), 0., None).unwrap();
        assert_ne!(canvas.get_pixel(144, 65), Some(15));
        for y in 40..85 {
            assert_eq!(canvas.get_pixel(204, y), Some(15));
        }
    }
}

#[cfg(test)]
mod light_track_tests {
    use super::*;

    #[test]
    fn moves_with_frame_clock_and_wraps() {
        let spec: SceneSpec = serde_json::from_str(
            r##"{
          "width":9,"height":1,"palette":"pico8","max_colors":16,
          "animation":{"frames":4},
          "post_ops":[{"op":"point_light_track","frames":[
            {"x":0.5,"y":0.5,"radius":2,"color":"#ffffff","matrix":"none"},
            {"x":8.5,"y":0.5,"radius":2,"color":"#ffffff","matrix":"none"}
          ]}]
        }"##,
        )
        .unwrap();
        assert!(scene_has_time_ops(&spec));
        let first = run_scene_at(&spec, 0, None).unwrap();
        let last = run_scene_at(&spec, 3, None).unwrap();
        assert_ne!(first.get_pixel(0, 0), Some(0));
        assert_eq!(first.get_pixel(8, 0), Some(0));
        assert_eq!(last.get_pixel(0, 0), Some(0));
        assert_ne!(last.get_pixel(8, 0), Some(0));
        assert_eq!(
            first.pixels(),
            run_scene_at(&spec, 4, None).unwrap().pixels()
        );
    }

    #[test]
    fn rejects_empty_light_tracks() {
        let mut canvas = IndexedCanvas::new(1, 1, Palette::pico8_16(), 0).unwrap();
        let ops = [DrawOp::PointLightTrack { frames: vec![] }];
        assert!(apply_ops(&mut canvas, &ops, 0.0, None).is_err());
    }
}
