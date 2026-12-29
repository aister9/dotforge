//! Declarative polar-coordinate, SDF, noise, and temporal-age 2D VFX layer graph renderer.
//!
//! Renders strictly onto 1× native integer [`IndexedCanvas`] buffers with locked palettes
//! (`<= 64` colors by default), hue-locked additive LUTs, 2.5D ellipse back/front depth splitting,
//! integer pixel-refraction distortion rings, negative-space cutout erasing, fractal lightning,
//! sculptural petal/shard scatter, and tapered diagonal cut-in bands.

use crate::canvas::IndexedCanvas;
use crate::color::Rgba8;
use crate::complement::ChromaticAberration;
use crate::dither::OrderedMatrix;
use crate::export::save_indexed_png;
use crate::lighting::{apply_emissive_bloom, apply_point_light, LightBlendMode, PointLightSpec};
use crate::palette::Palette;
use crate::raster::{draw_line, fill_circle, fill_polygon, fill_rect};
use crate::rig::{knee, Pt};
use serde::{Deserialize, Serialize};
use std::f32::consts::{PI, TAU};

pub const DEFAULT_MAX_COLORS: usize = 64;
pub const DEFAULT_W: u32 = 192;
pub const DEFAULT_H: u32 = 112;
pub const DEFAULT_BAR: i32 = 6;
pub const DEFAULT_FLOOR_Y: i32 = 72;

// ===========================================================================
// 64-Color Locked Studio Palettes (3 Instant Mood Swaps, Identical Indices)
// ===========================================================================

pub const PAL_CRIMSON_INK: [&str; 64] = [
    "#06060b", "#0a0c14", "#101320", "#171b2d", "#22273e", "#303652", "#474f70", "#0d0f17",
    "#1b1f30", "#2d354d", "#586587", "#fffdf7", "#fff1d6", "#ffdfa6", "#c9d9ed", "#8fa3c0",
    "#5d6885", "#1f0713", "#420b20", "#75122c", "#ad1e35", "#dc3a3b", "#f26b3a", "#fb9e47",
    "#ffd46e", "#081124", "#0d2040", "#123966", "#165e91", "#1f8ec2", "#3cc2de", "#88e6f0",
    "#d9fcff", "#10071f", "#220d3d", "#3d1766", "#632594", "#913ac2", "#c259e0", "#ea91f5",
    "#fce0ff", "#1a120b", "#382312", "#663d17", "#9e621c", "#d19224", "#f0c13e", "#fce37e",
    "#fff8cc", "#12101c", "#1d1a2b", "#2c283f", "#3f3c58", "#575675", "#787a99", "#9fa4bf",
    "#071a19", "#0d3330", "#13574d", "#1e8268", "#33b380", "#68db9f", "#b2f5c9", "#e8fff0",
];

pub const PAL_CHRONOS_AZURE: [&str; 64] = [
    "#04060c", "#080c17", "#0d1426", "#141f38", "#1d2c4b", "#2b3f66", "#425c8a", "#0a0e18",
    "#172033", "#273552", "#516b94", "#f7feff", "#ddf6ff", "#b5e6ff", "#c7d4ed", "#899dbf",
    "#546585", "#071024", "#0e2247", "#144078", "#1866ab", "#1e93d1", "#3ec7e8", "#88ebfa",
    "#d9fdff", "#0d0b24", "#1b1847", "#2d2875", "#473ea6", "#6a5cd4", "#9286f0", "#c2bcff",
    "#edeaff", "#071921", "#0c313f", "#125266", "#197b91", "#26a8b8", "#50d4d9", "#9ef0eb",
    "#e3fffc", "#11141f", "#232a3d", "#3d4866", "#637299", "#95a2c4", "#c8cfde", "#e9ecfa",
    "#fffaf0", "#0e121f", "#181e30", "#262e47", "#384261", "#4f5b7d", "#6e7c9e", "#97a5c4",
    "#1d091c", "#3b1236", "#661d56", "#992c7a", "#cc499e", "#eb7cc0", "#fab8e0", "#ffe8f6",
];

pub const PAL_SOLSTICE_JADE: [&str; 64] = [
    "#050807", "#080f0d", "#0e1916", "#152622", "#1f3631", "#2d4c45", "#466e64", "#0c100f",
    "#182421", "#293b36", "#547369", "#fffdf2", "#f5f7d4", "#d9f0b4", "#c4dbd4", "#8aa69e",
    "#546b65", "#061c17", "#0c382c", "#125e46", "#1a8c62", "#2bb87c", "#5ad995", "#9ef2b4",
    "#e3ffd9", "#1c1207", "#3b230b", "#663c11", "#995c16", "#cc841f", "#eba938", "#f7cf6a",
    "#fff1b8", "#1c0914", "#381227", "#611d3f", "#912b58", "#c24472", "#e67395", "#f7a8be",
    "#ffe0e8", "#17140b", "#332914", "#59451e", "#876929", "#ba9538", "#e0c053", "#f7e286",
    "#fffbe0", "#0f1413", "#19211f", "#263330", "#384a45", "#4f665f", "#6e8780", "#95ad9f",
    "#081a24", "#103142", "#17506b", "#207899", "#34a4c4", "#66cde0", "#abebf2", "#e6fcff",
];

// ===========================================================================
// Declarative Layer Graph Data Structures
// ===========================================================================

fn default_w() -> u32 {
    DEFAULT_W
}
fn default_h() -> u32 {
    DEFAULT_H
}
fn default_bar() -> i32 {
    DEFAULT_BAR
}
fn default_floor_y() -> i32 {
    DEFAULT_FLOOR_Y
}
fn default_one_f32() -> f32 {
    1.0
}

#[derive(Clone, Copy, Debug, Serialize, Deserialize, PartialEq, Eq)]
#[serde(rename_all = "snake_case")]
pub enum HueId {
    Primary,
    Secondary,
    Tertiary,
    Gold,
    Jade,
    Neutral,
}

#[derive(Clone, Copy, Debug, Serialize, Deserialize, PartialEq, Eq)]
#[serde(rename_all = "snake_case")]
pub enum BlendMode {
    Opaque,
    HueLockedAdd(HueId),
    ShadowTint,
    MaskCutout {
        fill_index: u8,
    },
    /// Erases earlier VFX pixels inside this layer back to the intact pre-VFX background snapshot.
    MaskErase,
}

#[derive(Clone, Copy, Debug, Serialize, Deserialize, PartialEq, Eq)]
#[serde(rename_all = "snake_case")]
pub enum DepthMode {
    Back,
    Front,
    Both,
}

#[derive(Clone, Copy, Debug, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Easing {
    Linear,
    EaseOutCubic,
    EaseOutQuart,
    EaseInQuad,
    EaseInOutSine,
    SpikeDecay,
    AnticipatePop,
}

impl Easing {
    pub fn eval(self, t: f32) -> f32 {
        let u = t.clamp(0.0, 1.0);
        match self {
            Self::Linear => u,
            Self::EaseOutCubic => 1.0 - (1.0 - u).powi(3),
            Self::EaseOutQuart => 1.0 - (1.0 - u).powi(4),
            Self::EaseInQuad => u * u,
            Self::EaseInOutSine => 0.5 - 0.5 * (PI * u).cos(),
            Self::SpikeDecay => {
                if u < 0.14 {
                    u / 0.14
                } else {
                    (1.0 - (u - 0.14) / 0.86).max(0.0).powf(1.65)
                }
            }
            Self::AnticipatePop => {
                if u < 0.25 {
                    let s = u / 0.25;
                    1.0 - 0.55 * s
                } else {
                    let s = (u - 0.25) / 0.75;
                    (1.0 - s).max(0.0).powf(1.3)
                }
            }
        }
    }
}

#[derive(Clone, Copy, Debug, Serialize, Deserialize)]
#[serde(tag = "type", rename_all = "snake_case")]
pub enum TaperSpec {
    AsymmetricPower {
        w_max: f32,
        p_tail: f32,
        p_head: f32,
    },
    SinGamma {
        w_max: f32,
        gamma: f32,
    },
    Uniform {
        w: f32,
    },
}

impl TaperSpec {
    pub fn eval(self, u: f32) -> f32 {
        let uc = u.clamp(0.0, 1.0);
        match self {
            Self::AsymmetricPower {
                w_max,
                p_tail,
                p_head,
            } => {
                if uc <= 0.0 || uc >= 1.0 {
                    return 0.0;
                }
                let pt = p_tail.max(0.05);
                let ph = p_head.max(0.05);
                let peak_u = (pt / (pt + ph)).clamp(0.001, 0.999);
                let peak = peak_u.powf(pt) * (1.0 - peak_u).powf(ph);
                let raw = uc.powf(pt) * (1.0 - uc).powf(ph);
                w_max * (raw / peak.max(1e-6)).clamp(0.0, 1.0)
            }
            Self::SinGamma { w_max, gamma } => {
                w_max * (PI * uc).sin().max(0.0).powf(gamma.max(0.1))
            }
            Self::Uniform { w } => w,
        }
    }
}

#[derive(Clone, Copy, Debug, Serialize, Deserialize)]
pub struct TrajectorySpec {
    pub center: [f32; 2],
    pub ellipse_scale: [f32; 2],
    pub tilt_rad: f32,
    pub start_angle: f32,
    pub arc_sweep: f32,
    pub clockwise: bool,
    pub swing_duration: f32,
    pub simultaneous: bool,
    pub depth_split: bool,
}

#[derive(Clone, Copy, Debug, Serialize, Deserialize)]
pub struct ArcProfile {
    pub radius: f32,
    pub bulge_amp: f32,
    pub offset_xy: [f32; 2],
    pub u_start: f32,
    pub u_end: f32,
    pub override_scale: Option<[f32; 2]>,
    pub override_tilt: Option<f32>,
    pub reverse_dir: bool,
}

impl Default for ArcProfile {
    fn default() -> Self {
        Self {
            radius: 48.0,
            bulge_amp: 3.0,
            offset_xy: [0.0, 0.0],
            u_start: 0.0,
            u_end: 1.0,
            override_scale: None,
            override_tilt: None,
            reverse_dir: false,
        }
    }
}

#[derive(Clone, Copy, Debug, Serialize, Deserialize, PartialEq, Eq)]
#[serde(rename_all = "snake_case")]
pub enum PetalShape {
    PlumBlossom,
    IceShard,
    Spore,
}

#[derive(Clone, Debug, Serialize, Deserialize)]
#[serde(tag = "kind", rename_all = "snake_case")]
pub enum LayerKind {
    ShadowArc {
        radial_shift: f32,
        dither_edge: bool,
    },
    PolarBand {
        radial_shift: f32,
        warp_amp: f32,
        warp_freq_u: f32,
        warp_scroll: f32,
        dissolve_start: f32,
        dissolve_freq: f32,
        core_bias: f32,
        /// Optional horizontal scanline stride (e.g. `Some(2)`) for holographic/afterimage slash echoes.
        #[serde(default)]
        scanline_step: Option<u32>,
    },
    CuttingEdge {
        sigma: f32,
        radial_shift: f32,
        doppler_bias: f32,
    },
    BrushStrokes {
        freq_u: f32,
        freq_v: f32,
        threshold: f32,
        scroll_u: f32,
        dissolve_start: f32,
        radial_shift: f32,
        /// Coherent radial ribbon wave strength (0.0 = pure 2-octave noise; >0.2 = distinct sumi-e ink filaments).
        #[serde(default)]
        streak_harmonics: f32,
    },
    /// Negative-space groove slicer — best paired with `BlendMode::MaskErase` or `MaskCutout`.
    MaskCutoutArc {
        radial_shift: f32,
        groove_count: u32,
        groove_duty: f32,
        freq_u: f32,
    },
    ExpandingRing {
        r_start: f32,
        r_end: f32,
        thickness: f32,
        wave_amp: f32,
        wave_freq: f32,
        dash_count: u32,
        dash_duty: f32,
        rot_speed: f32,
    },
    /// True integer pixel refraction sampling the already-rendered frame buffer along an expanding wave ring.
    DistortionRing {
        r_start: f32,
        r_end: f32,
        thickness: f32,
        shift_px: i32,
        tangent_twist: f32,
        crest_col: Option<u8>,
    },
    RadialSpokes {
        rays: u32,
        r_inner: f32,
        r_outer: f32,
        sharpness: f32,
        rot_speed: f32,
        aspect_bias: f32,
    },
    RuneClock {
        radius: f32,
        ticks: u32,
        tick_len: f32,
        ring_w: f32,
        poly_sides: u32,
        poly_sides_inner: u32,
        rot_speed: f32,
    },
    SpiralVortex {
        arms: u32,
        r_inner: f32,
        r_outer: f32,
        twist: f32,
        arm_sharpness: f32,
        rot_speed: f32,
        inward_scroll: f32,
    },
    MaskSphere {
        radius: f32,
        rim_width: f32,
        rim_col: u8,
    },
    /// Deterministic midpoint-displacement fractal lightning bolts riding along a polar trajectory arc.
    LightningArc {
        bolts: u32,
        jitter_px: f32,
        segments: u32,
        branch_prob: f32,
        reseed_hz: f32,
        core_col: u8,
    },
    /// Sculpted 5-petal plum blossoms, faceted ice shards, or spores emitted along an arc or linear cut.
    PetalScatter {
        shape: PetalShape,
        count: u32,
        drift_xy: [f32; 2],
        size_min: f32,
        size_max: f32,
        life: f32,
        line_from: Option<[f32; 2]>,
        line_to: Option<[f32; 2]>,
        core_col: Option<u8>,
    },
    /// Full-width tapered diagonal/horizontal impact slash cut-in band with optional black speed slits & X-glint.
    CutinBand {
        p0: [f32; 2],
        p1: [f32; 2],
        half_width: f32,
        slit_col: u8,
        core_col: u8,
        glint_pos: Option<[f32; 2]>,
        glint_col: Option<u8>,
    },
    /// Afterimage phantom of the active dancer rig, composable directly in the layer graph.
    ActorGhost {
        /// Relative time offset (e.g. `-0.04` samples the dancer's pose just before `t`).
        time_offset: f32,
        /// Arena dash displacement `[dx, dy]` in integer-friendly pixels.
        dash_offset_xy: [f32; 2],
        /// Optional palette index overriding all silhouette pixels for stylized mirage tinting.
        tint_index: Option<u8>,
        /// Optional horizontal scanline stride (e.g. `Some(2)`) for holographic ghost strips.
        #[serde(default)]
        scanline_step: Option<u32>,
        /// Apply Bayer8x8 ordered dissolve fading out across lifetime.
        #[serde(default)]
        use_bayer: bool,
    },
    TangentialSparks {
        count: u32,
        speed_min: f32,
        speed_max: f32,
        radial_drift: f32,
        streak_len: f32,
        spark_life: f32,
        emit_r_jitter: f32,
        inward_mode: bool,
    },
    GlowHalo {
        spread: f32,
        strength: f32,
        radial_shift: f32,
        point_mode: bool,
        point_radius: f32,
        use_bayer: bool,
    },
    AnticipationCore {
        r_start: f32,
        r_end: f32,
        at_arc_start: bool,
        star_arms: u32,
        flash_boost: f32,
    },
    /// Persistent 2.5D perspective ground scorch & cracked crater with cooling ember veins.
    ScorchCrater {
        radius: f32,
        /// Cooling ember palette index glowing inside fissures early in lifetime.
        ember_col: u8,
        /// Outer charred soot index (e.g. `49` dark charcoal soot).
        soot_col: u8,
        /// Number of jagged radial blast cracks.
        cracks: u32,
        /// Normalized lifetime fraction `[0..1]` when cooling embers extinguish into pure soot.
        ember_fade_end: f32,
    },
    DissolveSmoke {
        count: u32,
        rise_speed: f32,
        spread_r: f32,
        puff_radius: f32,
        lit_from_below: bool,
    },
    /// Per-pixel cubic Bezier signed-distance ribbon uniting smooth non-circular curves with
    /// `vfx_graph` temporal age sweep, anisotropic brush harmonics, negative-space grooves, and Bayer dissolve.
    BezierSdfRibbon {
        p0: [f32; 2],
        p1: [f32; 2],
        p2: [f32; 2],
        p3: [f32; 2],
        swing_duration: f32,
        #[serde(default)]
        freq_u: f32,
        #[serde(default)]
        freq_v: f32,
        #[serde(default)]
        streak_harmonics: f32,
        #[serde(default)]
        groove_count: u32,
        #[serde(default)]
        groove_duty: f32,
        #[serde(default)]
        dissolve_start: f32,
        #[serde(default)]
        edge_sigma: f32,
        #[serde(default)]
        ink_outline: bool,
    },
    /// Cinematic horizontal anamorphic lens streak + 4-point celestial diamond star cross.
    AnamorphicFlare {
        center: [f32; 2],
        span_x: f32,
        star_r: f32,
        #[serde(default)]
        diag_scale: f32,
        core_col: u8,
        #[serde(default)]
        diag_col: Option<u8>,
    },
    /// High-contrast comic void star (blinding outer burst with jagged dark-ink core punched inside).
    BlackInkCore {
        center: [f32; 2],
        r_outer: f32,
        r_inner: f32,
        arms: u32,
        ink_col: u8,
        flash_col: u8,
        #[serde(default)]
        rot_speed: f32,
    },
    /// Ribbons wound round a straight axis, shaded per pixel on the near and far walls of the tube.
    /// Needs `depth_split`: the far wall goes to the back pass and the near wall to the front pass.
    /// The ribbon is laid down at the head and trails to the tail, so its length follows the
    /// angle already turned (times `reach`). `taper` is its half width in px along the axis (0 = tail, 1 = head).
    HelixRibbon {
        tail: [f32; 2],
        head: [f32; 2],
        /// Tube radius at the tail, half way and at the head.
        radii: [f32; 3],
        /// Px the near wall leans towards the head, per px of radius.
        #[serde(default)]
        lean: f32,
        strands: u32,
        /// Wraps between tail and head.
        wraps: f32,
        /// Angle of the head: `[t, radians]`, straight between keys. 0 is up, then away from the viewer.
        spin: Vec<[f32; 2]>,
        #[serde(default)]
        phase: f32,
        /// Time the head lets go. The ribbon then wears away from the head backwards.
        release: f32,
        /// How much the brush breaks up the trailing side (0..1).
        #[serde(default)]
        fray: f32,
        /// Share of the ribbon missing where it is torn across, growing to the tail (0..1).
        #[serde(default)]
        tear: f32,
        #[serde(default = "default_one_f32")]
        reach: f32,
        /// Darkening of the far wall (0..1).
        #[serde(default)]
        far_dim: f32,
    },
}

#[derive(Clone, Debug, Serialize, Deserialize)]
pub struct LayerSpec {
    pub id: String,
    pub label: String,
    #[serde(default)]
    pub traj_index: usize,
    pub profile: ArcProfile,
    pub taper: TaperSpec,
    pub delay: f32,
    pub lifetime: f32,
    pub easing: Easing,
    pub ramp: Vec<u8>,
    pub blend: BlendMode,
    pub depth: DepthMode,
    pub seed: u32,
    pub kind: LayerKind,
}

#[derive(Clone, Copy, Debug, Serialize, Deserialize, PartialEq, Eq)]
#[serde(rename_all = "snake_case")]
pub enum ActorKind {
    None,
    Ronin,
    /// Dynamic IK sword-dancer rig driven automatically by active `VfxRecipe` slash trajectories.
    RoninDancer,
    ChronoMage,
}

#[derive(Clone, Debug, Serialize, Deserialize)]
pub struct LightCue {
    pub color: [u8; 3],
    pub radius: f32,
    pub intensity: f32,
    pub peak_time: f32,
    pub center: [f32; 2],
    pub reflection_col: u8,
}

/// Optional hitstop freeze, micro-shake, and anti-strobe high-contrast flash cue on a climax frame.
#[derive(Clone, Debug, Serialize, Deserialize)]
pub struct ImpactSpec {
    /// Base recipe frame index (`0..frame_count`) where the impact connects.
    pub hitstop_frame: usize,
    /// Number of extra held frames frozen at `hitstop_frame` (e.g. `3`).
    #[serde(default)]
    pub hitstop_hold_frames: usize,
    /// Number of held ticks (starting at `hitstop_frame`) receiving the bright flash + burst lines.
    #[serde(default)]
    pub flash_frames: usize,
    /// Peak white/hot palette index used for slash/silhouette inversion flash (default `11`).
    #[serde(default = "default_flash_col")]
    pub flash_col: u8,
    /// Secondary vibrant tint index for radial flash rays & frame accents (default `24`).
    #[serde(default = "default_accent_col")]
    pub accent_col: u8,
    /// Local micro-shake amplitude in pixels during hitstop (e.g. `2`).
    #[serde(default = "default_shake")]
    pub shake_px: i32,
}

fn default_flash_col() -> u8 {
    11
}
fn default_accent_col() -> u8 {
    24
}
fn default_shake() -> i32 {
    2
}

#[derive(Clone, Debug, Serialize, Deserialize)]
pub struct VfxRecipe {
    pub id: String,
    pub short: String,
    pub label: String,
    pub subtitle: String,
    #[serde(default = "default_w")]
    pub width: u32,
    #[serde(default = "default_h")]
    pub height: u32,
    #[serde(default = "default_bar")]
    pub bar: i32,
    #[serde(default = "default_floor_y")]
    pub floor_y: i32,
    #[serde(default)]
    pub stage_variant: usize,
    #[serde(default)]
    pub with_moon: bool,
    pub actor: ActorKind,
    pub peak_frame: usize,
    pub frame_count: usize,
    pub trajectories: Vec<TrajectorySpec>,
    pub light: LightCue,
    pub ca_roi: Option<[u32; 4]>,
    pub ca_peak_frame: Option<usize>,
    #[serde(default = "default_one_f32")]
    pub bloom_strength: f32,
    #[serde(default)]
    pub impact: Option<ImpactSpec>,
    pub layers: Vec<LayerSpec>,
}

/// Output of rendering a single recipe frame with separated 2.5D depth planes (ready for Godot 4!).
pub struct SplitFrame {
    pub composed: IndexedCanvas,
    pub back: IndexedCanvas,
    pub front: IndexedCanvas,
}

/// Validate a deserialized [`VfxRecipe`] (bounds, finite floats, trajectory references).
pub fn validate_recipe(recipe: &VfxRecipe) -> Result<(), String> {
    // The id doubles as an output directory and the stem of every exported file.
    if recipe.id.is_empty()
        || !recipe
            .id
            .chars()
            .all(|c| c.is_alphanumeric() || matches!(c, '_' | '-'))
    {
        return Err("recipe id must contain only letters, digits, '_' or '-'".into());
    }
    if recipe.width < 16 || recipe.height < 16 || recipe.width > 1024 || recipe.height > 1024 {
        return Err(format!(
            "recipe '{}': invalid dimensions {}x{}",
            recipe.id, recipe.width, recipe.height
        ));
    }
    if recipe.frame_count == 0 || recipe.frame_count > 240 {
        return Err(format!(
            "recipe '{}': invalid frame_count {}",
            recipe.id, recipe.frame_count
        ));
    }
    if recipe.peak_frame >= recipe.frame_count {
        return Err(format!(
            "recipe '{}': peak_frame {} >= frame_count {}",
            recipe.id, recipe.peak_frame, recipe.frame_count
        ));
    }
    if recipe.trajectories.is_empty() {
        return Err(format!(
            "recipe '{}': trajectories cannot be empty",
            recipe.id
        ));
    }
    if recipe.layers.is_empty() {
        return Err(format!("recipe '{}': layers cannot be empty", recipe.id));
    }
    for (i, t) in recipe.trajectories.iter().enumerate() {
        if !t.center[0].is_finite()
            || !t.center[1].is_finite()
            || !t.ellipse_scale[0].is_finite()
            || !t.ellipse_scale[1].is_finite()
            || t.arc_sweep <= 0.0
        {
            return Err(format!("recipe '{}': invalid trajectory[{i}]", recipe.id));
        }
    }
    for l in &recipe.layers {
        if l.traj_index >= recipe.trajectories.len() {
            return Err(format!(
                "recipe '{}': layer '{}' references traj_index {} >= {}",
                recipe.id,
                l.id,
                l.traj_index,
                recipe.trajectories.len()
            ));
        }
        if l.lifetime <= 0.0 || !l.lifetime.is_finite() || !l.delay.is_finite() {
            return Err(format!(
                "recipe '{}': layer '{}' has invalid timing delay={} lifetime={}",
                recipe.id, l.id, l.delay, l.lifetime
            ));
        }
        if let Some(&bad) = l.ramp.iter().find(|&&c| c >= 64) {
            return Err(format!(
                "recipe '{}': layer '{}' ramp index {bad} out of 0..63 range",
                recipe.id, l.id
            ));
        }
        match &l.kind {
            LayerKind::BezierSdfRibbon {
                p0,
                p1,
                p2,
                p3,
                swing_duration,
                ..
            } => {
                if !swing_duration.is_finite()
                    || [p0, p1, p2, p3]
                        .iter()
                        .any(|p| !p[0].is_finite() || !p[1].is_finite())
                {
                    return Err(format!(
                        "recipe '{}': layer '{}' has non-finite BezierSdfRibbon params",
                        recipe.id, l.id
                    ));
                }
            }
            LayerKind::AnamorphicFlare {
                center,
                span_x,
                star_r,
                core_col,
                diag_col,
                ..
            } => {
                if !center[0].is_finite()
                    || !center[1].is_finite()
                    || !span_x.is_finite()
                    || !star_r.is_finite()
                {
                    return Err(format!(
                        "recipe '{}': layer '{}' has non-finite AnamorphicFlare params",
                        recipe.id, l.id
                    ));
                }
                if *core_col >= 64 || diag_col.is_some_and(|c| c >= 64) {
                    return Err(format!(
                        "recipe '{}': layer '{}' flare color index out of 0..63 range",
                        recipe.id, l.id
                    ));
                }
            }
            LayerKind::HelixRibbon {
                tail,
                head,
                radii,
                strands,
                wraps,
                spin,
                ..
            } => {
                let span = (head[0] - tail[0]).hypot(head[1] - tail[1]);
                let finite = radii
                    .iter()
                    .chain(spin.iter().flatten())
                    .all(|v| v.is_finite());
                if !span.is_finite() || span < 1.0 || !wraps.is_finite() || !finite {
                    return Err(format!(
                        "recipe '{}': layer '{}' has invalid HelixRibbon params",
                        recipe.id, l.id
                    ));
                }
                if *strands == 0 || spin.is_empty() || spin.windows(2).any(|k| k[1][0] <= k[0][0]) {
                    return Err(format!(
                        "recipe '{}': layer '{}' needs a strand and spin keys in rising time",
                        recipe.id, l.id
                    ));
                }
            }
            LayerKind::BlackInkCore {
                center,
                r_outer,
                r_inner,
                ink_col,
                flash_col,
                ..
            } => {
                if !center[0].is_finite()
                    || !center[1].is_finite()
                    || !r_outer.is_finite()
                    || !r_inner.is_finite()
                {
                    return Err(format!(
                        "recipe '{}': layer '{}' has non-finite BlackInkCore params",
                        recipe.id, l.id
                    ));
                }
                if *ink_col >= 64 || *flash_col >= 64 {
                    return Err(format!(
                        "recipe '{}': layer '{}' ink core color index out of 0..63 range",
                        recipe.id, l.id
                    ));
                }
            }
            _ => {}
        }
    }
    if let Some(imp) = &recipe.impact {
        if imp.hitstop_frame >= recipe.frame_count {
            return Err(format!(
                "recipe '{}': impact.hitstop_frame {} >= frame_count {}",
                recipe.id, imp.hitstop_frame, recipe.frame_count
            ));
        }
        if imp.hitstop_hold_frames > 16 || imp.flash_frames > 16 {
            return Err(format!(
                "recipe '{}': impact hold/flash frames too large",
                recipe.id
            ));
        }
        if imp.flash_col >= 64 || imp.accent_col >= 64 {
            return Err(format!(
                "recipe '{}': impact flash color index out of 0..63 range",
                recipe.id
            ));
        }
    }
    Ok(())
}

// ===========================================================================
// Deterministic Math, Noise & Hue-Locked Additive LUTs
// ===========================================================================

#[inline]
pub fn hash_u32(mut x: u32) -> u32 {
    x ^= x >> 16;
    x = x.wrapping_mul(0x7feb_352d);
    x ^= x >> 15;
    x = x.wrapping_mul(0x846c_a68b);
    x ^= x >> 16;
    x
}

#[inline]
pub fn hash2(x: i32, y: i32, seed: u32) -> f32 {
    let h = hash_u32(
        (x as u32)
            .wrapping_mul(374_761_393)
            .wrapping_add((y as u32).wrapping_mul(668_265_263))
            .wrapping_add(seed.wrapping_mul(2_246_822_519)),
    );
    (h & 0x00ff_ffff) as f32 / 16_777_215.0
}

#[inline]
pub fn hash1(i: u32, seed: u32) -> f32 {
    (hash_u32(
        i.wrapping_mul(747_796_405)
            .wrapping_add(seed.wrapping_mul(2_891_336_453)),
    ) & 0x00ff_ffff) as f32
        / 16_777_215.0
}

#[inline]
pub fn smooth_noise(x: f32, y: f32, seed: u32) -> f32 {
    let (ix, iy) = (x.floor() as i32, y.floor() as i32);
    let (fx, fy) = (x - ix as f32, y - iy as f32);
    let (ux, uy) = (fx * fx * (3.0 - 2.0 * fx), fy * fy * (3.0 - 2.0 * fy));
    let (a, b, c, d) = (
        hash2(ix, iy, seed),
        hash2(ix + 1, iy, seed),
        hash2(ix, iy + 1, seed),
        hash2(ix + 1, iy + 1, seed),
    );
    (a + (b - a) * ux) + ((c + (d - c) * ux) - (a + (b - a) * ux)) * uy
}

#[inline]
pub fn fbm2(x: f32, y: f32, seed: u32) -> f32 {
    smooth_noise(x, y, seed) * 0.56
        + smooth_noise(x * 2.07 + 4.9, y * 2.03 - 3.1, seed + 17) * 0.28
        + smooth_noise(x * 4.13 - 1.7, y * 4.09 + 6.3, seed + 41) * 0.16
}

#[inline]
fn floor_y_clamp(floor_y: i32, bar: i32) -> i32 {
    floor_y.max(bar)
}

#[inline]
fn lerp(a: f32, b: f32, t: f32) -> f32 {
    a + (b - a) * t
}

#[inline]
fn wrap_tau(a: f32) -> f32 {
    a.rem_euclid(TAU)
}

#[inline]
fn bayer8(x: i32, y: i32) -> f32 {
    OrderedMatrix::Bayer8x8.threshold(x.rem_euclid(8) as u32, y.rem_euclid(8) as u32)
}

#[inline]
fn srgb_to_lin(c: u8) -> f32 {
    let v = c as f32 / 255.0;
    if v <= 0.04045 {
        v / 12.92
    } else {
        ((v + 0.055) / 1.055).powf(2.4)
    }
}

#[inline]
fn lin_to_srgb(v: f32) -> u8 {
    let c = v.clamp(0.0, 1.0);
    let s = if c <= 0.0031308 {
        c * 12.92
    } else {
        1.055 * c.powf(1.0 / 2.4) - 0.055
    };
    (s * 255.0).round().clamp(0.0, 255.0) as u8
}

pub fn make_pal64(name: &str, hexes: &[&str; 64], tr: Option<u8>) -> Result<Palette, String> {
    Palette::from_hex(name, hexes, DEFAULT_MAX_COLORS, tr)
}

fn build_lut_hue_locked(pal: &Palette, strength: f32, allowed: &[u8]) -> Vec<u8> {
    let n = pal.len();
    let mut lut = vec![0u8; 64 * 64];
    for bg in 0..n {
        let cb = pal.colors()[bg];
        let (br, bg_g, bb) = (srgb_to_lin(cb.r), srgb_to_lin(cb.g), srgb_to_lin(cb.b));
        for fx in 0..n {
            if fx == 0 {
                lut[bg * 64 + fx] = bg as u8;
                continue;
            }
            let cf = pal.colors()[fx];
            let target = Rgba8::rgb(
                lin_to_srgb(br + srgb_to_lin(cf.r) * strength),
                lin_to_srgb(bg_g + srgb_to_lin(cf.g) * strength),
                lin_to_srgb(bb + srgb_to_lin(cf.b) * strength),
            )
            .to_oklab();
            let mut best = bg as u8;
            let mut best_d = f32::INFINITY;
            for &idx in allowed {
                let d = target.dist_sq(pal.colors()[idx as usize].to_oklab());
                if d < best_d {
                    best_d = d;
                    best = idx;
                }
            }
            lut[bg * 64 + fx] = best;
        }
    }
    lut
}

pub struct PaletteLuts {
    pub primary: Vec<u8>,
    pub secondary: Vec<u8>,
    pub tertiary: Vec<u8>,
    pub gold: Vec<u8>,
    pub jade: Vec<u8>,
    pub neutral: Vec<u8>,
    pub shadow: Vec<u8>,
}

impl PaletteLuts {
    pub fn build(pal: &Palette) -> Self {
        let primary = build_lut_hue_locked(
            pal,
            0.55,
            &[1, 2, 3, 4, 17, 18, 19, 20, 21, 22, 23, 24, 12, 11],
        );
        let secondary =
            build_lut_hue_locked(pal, 0.56, &[1, 2, 3, 4, 25, 26, 27, 28, 29, 30, 31, 32, 11]);
        let tertiary =
            build_lut_hue_locked(pal, 0.55, &[1, 2, 3, 4, 33, 34, 35, 36, 37, 38, 39, 40, 11]);
        let gold =
            build_lut_hue_locked(pal, 0.58, &[1, 2, 3, 4, 41, 42, 43, 44, 45, 46, 47, 48, 11]);
        let jade =
            build_lut_hue_locked(pal, 0.55, &[1, 2, 3, 4, 56, 57, 58, 59, 60, 61, 62, 63, 11]);
        let neutral = build_lut_hue_locked(
            pal,
            0.48,
            &[1, 2, 3, 4, 5, 49, 50, 51, 52, 53, 54, 55, 14, 12, 11],
        );
        let mut shadow = vec![0u8; 64];
        for i in 0..64 {
            let c = pal.colors()[i];
            let target = Rgba8::rgb(
                (c.r as f32 * 0.48) as u8,
                (c.g as f32 * 0.44) as u8,
                (c.b as f32 * 0.56) as u8,
            )
            .to_oklab();
            let mut best = 1u8;
            let mut bd = f32::INFINITY;
            for &idx in &[0u8, 1, 2, 17, 25, 33, 49, 50] {
                let d = target.dist_sq(pal.colors()[idx as usize].to_oklab());
                if d < bd {
                    bd = d;
                    best = idx;
                }
            }
            shadow[i] = best;
        }
        Self {
            primary,
            secondary,
            tertiary,
            gold,
            jade,
            neutral,
            shadow,
        }
    }

    pub fn get(&self, hue: HueId) -> &[u8] {
        match hue {
            HueId::Primary => &self.primary,
            HueId::Secondary => &self.secondary,
            HueId::Tertiary => &self.tertiary,
            HueId::Gold => &self.gold,
            HueId::Jade => &self.jade,
            HueId::Neutral => &self.neutral,
        }
    }
}

pub fn composite_layer(
    dst: &mut IndexedCanvas,
    fx: &IndexedCanvas,
    mode: BlendMode,
    luts: &PaletteLuts,
    bg_restore: Option<&IndexedCanvas>,
) {
    match mode {
        BlendMode::Opaque => {
            for (d, &f) in dst.pixels_mut().iter_mut().zip(fx.pixels().iter()) {
                if f != 0 {
                    *d = f;
                }
            }
        }
        BlendMode::HueLockedAdd(hue) => {
            let lut = luts.get(hue);
            for (d, &f) in dst.pixels_mut().iter_mut().zip(fx.pixels().iter()) {
                if f != 0 {
                    *d = lut[(*d as usize) * 64 + (f as usize)];
                }
            }
        }
        BlendMode::ShadowTint => {
            for (d, &f) in dst.pixels_mut().iter_mut().zip(fx.pixels().iter()) {
                if f != 0 {
                    *d = if f >= 17 { f } else { luts.shadow[*d as usize] };
                }
            }
        }
        BlendMode::MaskCutout { fill_index } => {
            for (d, &f) in dst.pixels_mut().iter_mut().zip(fx.pixels().iter()) {
                if f != 0 {
                    *d = fill_index;
                }
            }
        }
        BlendMode::MaskErase => {
            if let Some(bg) = bg_restore {
                for ((d, &f), &b) in dst
                    .pixels_mut()
                    .iter_mut()
                    .zip(fx.pixels().iter())
                    .zip(bg.pixels().iter())
                {
                    if f != 0 {
                        *d = b;
                    }
                }
            } else {
                for (d, &f) in dst.pixels_mut().iter_mut().zip(fx.pixels().iter()) {
                    if f != 0 {
                        *d = 0;
                    }
                }
            }
        }
    }
}

// ===========================================================================
// Polar Coordinate Math & Unified Procedural Layer Renderer
// ===========================================================================

struct PolarSample {
    r: f32,
    theta: f32,
    ly: f32,
    u_full: f32,
    grad_r: f32,
}

#[inline]
fn eval_polar(px: f32, py: f32, traj: &TrajectorySpec, prof: &ArcProfile) -> Option<PolarSample> {
    let cx = traj.center[0] + prof.offset_xy[0];
    let cy = traj.center[1] + prof.offset_xy[1];
    let dx = px - cx;
    let dy = py - cy;
    let tilt = prof.override_tilt.unwrap_or(traj.tilt_rad);
    let (ct, st) = (tilt.cos(), tilt.sin());
    let rx = dx * ct + dy * st;
    let ry = -dx * st + dy * ct;
    let scale = prof.override_scale.unwrap_or(traj.ellipse_scale);
    let sx = scale[0].max(0.15);
    let sy = scale[1].max(0.15);
    let lx = rx / sx;
    let ly = ry / sy;
    let r = (lx * lx + ly * ly).sqrt();
    let theta = ly.atan2(lx);
    let cw = if prof.reverse_dir {
        !traj.clockwise
    } else {
        traj.clockwise
    };
    let sweep = traj.arc_sweep.clamp(0.05, TAU);
    let d_ang = if cw {
        wrap_tau(theta - traj.start_angle)
    } else {
        wrap_tau(traj.start_angle - theta)
    };
    if sweep < TAU - 0.001 && d_ang > sweep {
        return None;
    }
    let u_full = (d_ang / sweep).clamp(0.0, 1.0);
    let (cth, sth) = (theta.cos(), theta.sin());
    let px_per_r = ((sx * cth) * (sx * cth) + (sy * sth) * (sy * sth))
        .sqrt()
        .max(0.25);
    Some(PolarSample {
        r,
        theta,
        ly,
        u_full,
        grad_r: px_per_r,
    })
}

#[inline]
fn eval_temporal_age(
    u_full: f32,
    t: f32,
    traj: &TrajectorySpec,
    layer: &LayerSpec,
) -> Option<(f32, f32)> {
    let t_birth = if traj.simultaneous {
        layer.delay
    } else {
        layer.delay + u_full * traj.swing_duration
    };
    let age = t - t_birth;
    if age < 0.0 || age > layer.lifetime {
        return None;
    }
    let life_u = (age / layer.lifetime.max(1e-4)).clamp(0.0, 1.0);
    Some((life_u, age))
}

#[inline]
fn pick_ramp(ramp: &[u8], v: f32) -> u8 {
    if ramp.is_empty() {
        return 0;
    }
    let idx = (v.clamp(0.0, 1.0) * (ramp.len() - 1) as f32).round() as usize;
    ramp[idx.min(ramp.len() - 1)]
}

#[inline]
pub fn polar_point_to_screen(
    r: f32,
    theta: f32,
    traj: &TrajectorySpec,
    prof: &ArcProfile,
) -> (f32, f32) {
    let scale = prof.override_scale.unwrap_or(traj.ellipse_scale);
    let tilt = prof.override_tilt.unwrap_or(traj.tilt_rad);
    let lx = r * theta.cos() * scale[0];
    let ly = r * theta.sin() * scale[1];
    let (ct, st) = (tilt.cos(), tilt.sin());
    (
        traj.center[0] + prof.offset_xy[0] + lx * ct - ly * st,
        traj.center[1] + prof.offset_xy[1] + lx * st + ly * ct,
    )
}

#[inline]
fn traj_theta(u_full: f32, traj: &TrajectorySpec, prof: &ArcProfile) -> f32 {
    let cw = if prof.reverse_dir {
        !traj.clockwise
    } else {
        traj.clockwise
    };
    let sweep = traj.arc_sweep.clamp(0.05, TAU);
    if cw {
        traj.start_angle + u_full * sweep
    } else {
        traj.start_angle - u_full * sweep
    }
}

fn draw_plum_blossom(
    canvas: &mut IndexedCanvas,
    cx: f32,
    cy: f32,
    r: f32,
    rot: f32,
    petal_col: u8,
    hi_col: u8,
    core_col: u8,
) {
    let cxi = cx.round() as i32;
    let cyi = cy.round() as i32;
    if r <= 1.6 {
        canvas.set_pixel(cxi, cyi, hi_col);
        canvas.set_pixel(cxi + 1, cyi, petal_col);
        canvas.set_pixel(cxi, cyi + 1, petal_col);
        return;
    }
    for k in 0..5 {
        let a = rot + k as f32 * TAU / 5.0;
        let px = cx + a.cos() * r * 0.72;
        let py = cy + a.sin() * r * 0.72;
        let pr = (r * 0.42).max(1.0).round() as i32;
        fill_circle(
            canvas,
            px.round() as i32,
            py.round() as i32,
            pr,
            if k % 2 == 0 { hi_col } else { petal_col },
        );
    }
    canvas.set_pixel(cxi, cyi, core_col);
}

fn draw_ice_shard(
    canvas: &mut IndexedCanvas,
    cx: f32,
    cy: f32,
    r: f32,
    rot: f32,
    col: u8,
    hi_col: u8,
) {
    let len = r.max(1.5);
    let wid = (r * 0.42).max(0.9);
    let (ca, sa) = (rot.cos(), rot.sin());
    let pts = [
        (
            (cx + ca * len).round() as i32,
            (cy + sa * len).round() as i32,
        ),
        (
            (cx - sa * wid).round() as i32,
            (cy + ca * wid).round() as i32,
        ),
        (
            (cx - ca * len * 0.8).round() as i32,
            (cy - sa * len * 0.8).round() as i32,
        ),
        (
            (cx + sa * wid).round() as i32,
            (cy - ca * wid).round() as i32,
        ),
    ];
    fill_polygon(canvas, &pts, col);
    draw_line(canvas, pts[0].0, pts[0].1, pts[1].0, pts[1].1, hi_col);
}

fn draw_fractal_segment(
    canvas: &mut IndexedCanvas,
    a: (f32, f32),
    b: (f32, f32),
    jitter: f32,
    depth: u32,
    seed: u32,
    jacket_col: u8,
    core_col: u8,
    branch_prob: f32,
) {
    if depth == 0 {
        let (x0, y0) = (a.0.round() as i32, a.1.round() as i32);
        let (x1, y1) = (b.0.round() as i32, b.1.round() as i32);
        if jitter > 2.2 {
            draw_line(canvas, x0, y0 + 1, x1, y1 + 1, jacket_col);
            draw_line(canvas, x0, y0 - 1, x1, y1 - 1, jacket_col);
        }
        draw_line(canvas, x0, y0, x1, y1, core_col);
        return;
    }
    let (dx, dy) = (b.0 - a.0, b.1 - a.1);
    let len = (dx * dx + dy * dy).sqrt().max(1e-3);
    let (nx, ny) = (-dy / len, dx / len);
    let disp = (hash1(depth, seed) - 0.5) * 2.0 * jitter;
    let mid = ((a.0 + b.0) * 0.5 + nx * disp, (a.1 + b.1) * 0.5 + ny * disp);
    draw_fractal_segment(
        canvas,
        a,
        mid,
        jitter * 0.54,
        depth - 1,
        seed.wrapping_add(13),
        jacket_col,
        core_col,
        branch_prob,
    );
    draw_fractal_segment(
        canvas,
        mid,
        b,
        jitter * 0.54,
        depth - 1,
        seed.wrapping_add(37),
        jacket_col,
        core_col,
        branch_prob,
    );
    if depth >= 2 && hash1(depth + 7, seed + 5) < branch_prob {
        let side = if hash1(depth + 11, seed) < 0.5 {
            1.0
        } else {
            -1.0
        };
        let b_end = (
            mid.0 + dx * 0.35 + nx * len * 0.35 * side,
            mid.1 + dy * 0.35 + ny * len * 0.35 * side,
        );
        draw_fractal_segment(
            canvas,
            mid,
            b_end,
            jitter * 0.42,
            depth - 2,
            seed.wrapping_add(97),
            jacket_col,
            jacket_col,
            0.0,
        );
    }
}

/// Evaluate one declarative layer at normalized time `t ∈ [0, 1)`.
///
/// For `LayerKind::DistortionRing`, pass the current pre-distortion frame in `bg_snapshot`.
pub fn render_layer(
    layer: &LayerSpec,
    recipe: &VfxRecipe,
    t: f32,
    sp_pal: &Palette,
    depth_pass: Option<bool>,
    bg_snapshot: Option<&IndexedCanvas>,
) -> Result<IndexedCanvas, String> {
    let (w, h, bar) = (recipe.width, recipe.height, recipe.bar);
    let mut canvas = IndexedCanvas::new(w, h, sp_pal.clone(), 0)?;
    let traj = &recipe.trajectories[layer.traj_index.min(recipe.trajectories.len() - 1)];
    let prof = &layer.profile;
    let u_span = (prof.u_end - prof.u_start).max(0.01);

    let pass_ok = |ly: f32| -> bool {
        if !traj.depth_split {
            return depth_pass.is_none() || depth_pass == Some(false);
        }
        match depth_pass {
            None => true,
            Some(true) => match layer.depth {
                DepthMode::Back => true,
                DepthMode::Front => false,
                DepthMode::Both => ly < 0.0,
            },
            Some(false) => match layer.depth {
                DepthMode::Back => false,
                DepthMode::Front => true,
                DepthMode::Both => ly >= 0.0,
            },
        }
    };

    match &layer.kind {
        LayerKind::DistortionRing {
            r_start,
            r_end,
            thickness,
            shift_px,
            tangent_twist,
            crest_col,
        } => {
            if !matches!(depth_pass, None | Some(false)) {
                return Ok(canvas);
            }
            let Some(snap) = bg_snapshot else {
                return Ok(canvas);
            };
            let age = t - layer.delay;
            if age < 0.0 || age > layer.lifetime {
                return Ok(canvas);
            }
            let lu = (age / layer.lifetime.max(1e-4)).clamp(0.0, 1.0);
            let e = layer.easing.eval(lu);
            let fade = (1.0 - lu).max(0.0);
            let r_cur = lerp(*r_start, *r_end, e);
            let half_w = (*thickness * (0.45 + 0.55 * fade) * 0.5).max(1.0);

            for y in bar..(h as i32 - bar) {
                for x in 0..w as i32 {
                    let Some(s) = eval_polar(x as f32, y as f32, traj, prof) else {
                        continue;
                    };
                    let dist_px = (s.r - r_cur).abs() * s.grad_r;
                    if dist_px <= half_w {
                        let wave = (1.0 - dist_px / half_w.max(0.5)) * fade;
                        let (ct, st) = (s.theta.cos(), s.theta.sin());
                        let (tx, ty) = (-st, ct);
                        let dx =
                            ((ct + tx * tangent_twist) * (*shift_px as f32) * wave).round() as i32;
                        let dy =
                            ((st + ty * tangent_twist) * (*shift_px as f32) * wave).round() as i32;
                        if dist_px < 0.85 && fade > 0.25 {
                            if let Some(cc) = crest_col {
                                if bayer8(x, y) < fade * 0.9 {
                                    canvas.set_pixel(x, y, *cc);
                                    continue;
                                }
                            }
                        }
                        if dx != 0 || dy != 0 {
                            let sx = (x - dx).clamp(0, w as i32 - 1);
                            let sy = (y - dy).clamp(bar, h as i32 - bar - 1);
                            let sampled = snap.get_pixel(sx, sy).unwrap_or(1);
                            if sampled != 0 {
                                canvas.set_pixel(x, y, sampled);
                            }
                        }
                    }
                }
            }
            return Ok(canvas);
        }

        LayerKind::HelixRibbon {
            tail,
            head,
            radii,
            lean,
            strands,
            wraps,
            spin,
            phase,
            release,
            fray,
            tear,
            reach,
            far_dim,
        } => {
            let age = t - layer.delay;
            if age < 0.0 || age > layer.lifetime {
                return Ok(canvas);
            }
            let turned = {
                let i = spin.iter().rposition(|k| k[0] <= t).unwrap_or(0);
                match spin.get(i + 1) {
                    Some(b) => {
                        let a = spin[i];
                        lerp(a[1], b[1], ((t - a[0]) / (b[0] - a[0])).clamp(0.0, 1.0))
                    }
                    None => spin[i][1],
                }
            };
            let since = turned - spin[0][1];
            let gone = ((t - release) / (layer.delay + layer.lifetime - release).max(1e-4))
                .clamp(0.0, 1.0);
            let gone = layer.easing.eval(gone);
            let (ax, ay) = (head[0] - tail[0], head[1] - tail[1]);
            let len = (ax * ax + ay * ay).sqrt().max(1.0);
            let (ax, ay) = (ax / len, ay / len);
            let step = TAU / *strands as f32;
            let radius = |u: f32| -> f32 {
                let v = 1.0 - u;
                let mid = 2.0 * radii[1] - 0.5 * (radii[0] + radii[2]);
                (v * v * radii[0] + 2.0 * v * u * mid + u * u * radii[2]).max(1.0)
            };
            for y in bar..(h as i32 - bar) {
                for x in 0..w as i32 {
                    let (dx, dy) = (x as f32 - tail[0], y as f32 - tail[1]);
                    let along = dx * ax + dy * ay;
                    let up = dx * ay - dy * ax;
                    for near in [false, true] {
                        if !pass_ok(if near { 1.0 } else { -1.0 }) {
                            continue;
                        }
                        // The leaning wall moves the point along the axis, which changes the radius.
                        let mut u = along / len;
                        let mut r = radius(u.clamp(0.0, 1.0));
                        let mut depth = 0.0;
                        for _ in 0..4 {
                            let c = (up / r).clamp(-1.0, 1.0);
                            depth = (1.0 - c * c).sqrt();
                            u = (along - if near { *lean } else { -*lean } * r * depth) / len;
                            r = radius(u.clamp(0.0, 1.0));
                        }
                        if !(0.0..=1.0).contains(&u) || up.abs() > r {
                            continue;
                        }
                        let ang = (up / r).clamp(-1.0, 1.0).acos();
                        let ang = if near { -ang } else { ang };
                        let lag = wraps * TAU * (1.0 - u);
                        if lag > since * reach || 1.0 - u < gone * 0.55 {
                            continue;
                        }
                        // Px on the wall from the middle of the nearest strand, at right angles to it.
                        let q = (ang + lag - turned - phase) / step;
                        let k = q.round();
                        let slope = wraps * TAU * r / len;
                        let off = (q - k) * step * r / (1.0 + slope * slope).sqrt();
                        let hw = layer.taper.eval(u) * (1.0 - 0.6 * gone);
                        if hw < 0.3 || off.abs() > hw {
                            continue;
                        }
                        // 0 at the edge that cuts, 1 at the side that trails.
                        let v = 0.5 - 0.5 * off / hw;
                        let seed = layer
                            .seed
                            .wrapping_add((k as i32).rem_euclid(*strands as i32) as u32 * 71);
                        // Hairs of the brush run along the strand and turn with it.
                        let px = lag * r * (1.0 + 1.0 / (slope * slope).max(0.04)).sqrt();
                        let grain = smooth_noise(px * 0.045, v * hw * 1.1 + 3.0, seed);
                        if v * hw * 2.0 > 1.6
                            && grain < fray * (0.25 + 0.75 * v) * (0.6 + 0.6 * (1.0 - u))
                        {
                            continue;
                        }
                        let old = (1.0 - u).max(gone);
                        if smooth_noise(px * 0.06, v * 1.2, seed + 9)
                            < tear * (0.35 + 0.65 * old) + 0.6 * gone
                        {
                            continue;
                        }
                        let light = (1.0 - v).powf(0.8) * (0.4 + 0.6 * u) + 0.22 * depth - 0.12;
                        let tone = light * if near { 1.0 } else { 1.0 - far_dim } - 0.35 * gone;
                        canvas.set_pixel(x, y, pick_ramp(&layer.ramp, tone));
                    }
                }
            }
            return Ok(canvas);
        }

        LayerKind::LightningArc {
            bolts,
            jitter_px,
            segments,
            branch_prob,
            reseed_hz,
            core_col,
        } => {
            if !matches!(depth_pass, None | Some(false)) {
                return Ok(canvas);
            }
            let age = t - layer.delay;
            if age < 0.0 || age > layer.lifetime {
                return Ok(canvas);
            }
            let lu = (age / layer.lifetime.max(1e-4)).clamp(0.0, 1.0);
            let env = if layer.lifetime >= 0.99 {
                1.0
            } else {
                (1.0 - layer.easing.eval(lu)).max(0.0)
            };
            if env < 0.08 {
                return Ok(canvas);
            }
            let frame_seed = layer
                .seed
                .wrapping_add(((t * reseed_hz).floor() as u32).wrapping_mul(193));
            let jacket = pick_ramp(&layer.ramp, (0.65 * env + 0.2).clamp(0.0, 1.0));
            for bi in 0..*bolts {
                let segs = (*segments).max(2);
                let u0 = prof.u_start + hash1(bi, frame_seed) * 0.08;
                let u1 = (prof.u_end - hash1(bi, frame_seed + 13) * 0.08).max(u0 + 0.12);
                for s_i in 0..segs {
                    let a_u = lerp(u0, u1, s_i as f32 / segs as f32);
                    let b_u = lerp(u0, u1, (s_i + 1) as f32 / segs as f32);
                    let ra = prof.radius + prof.bulge_amp * (PI * a_u).sin();
                    let rb = prof.radius + prof.bulge_amp * (PI * b_u).sin();
                    let pa = polar_point_to_screen(ra, traj_theta(a_u, traj, prof), traj, prof);
                    let pb = polar_point_to_screen(rb, traj_theta(b_u, traj, prof), traj, prof);
                    draw_fractal_segment(
                        &mut canvas,
                        pa,
                        pb,
                        *jitter_px * (0.4 + 0.6 * env),
                        2,
                        frame_seed.wrapping_add(bi * 71 + s_i * 29),
                        jacket,
                        *core_col,
                        *branch_prob,
                    );
                }
            }
            return Ok(canvas);
        }

        LayerKind::PetalScatter {
            shape,
            count,
            drift_xy,
            size_min,
            size_max,
            life,
            line_from,
            line_to,
            core_col,
        } => {
            if !matches!(depth_pass, None | Some(false)) {
                return Ok(canvas);
            }
            let ambient = layer.lifetime >= 0.99;
            for i in 0..*count {
                let hu = hash1(i, layer.seed);
                let hs = hash1(i, layer.seed + 11);
                let hj = hash1(i, layer.seed + 23);
                let hr = hash1(i, layer.seed + 41);
                let p_life = life * (0.7 + 0.55 * hs);
                let age = if ambient {
                    (t + hj).rem_euclid(1.0) * p_life
                } else {
                    t - (layer.delay + hu * traj.swing_duration + (hj - 0.5) * 0.08)
                };
                if age < 0.0 || age > p_life {
                    continue;
                }
                let lu = (age / p_life.max(1e-4)).clamp(0.0, 1.0);
                let (x0, y0) = if let (Some(a), Some(b)) = (line_from, line_to) {
                    (lerp(a[0], b[0], hu), lerp(a[1], b[1], hu))
                } else {
                    let u_f = lerp(prof.u_start, prof.u_end, hu);
                    let th = traj_theta(u_f, traj, prof);
                    polar_point_to_screen(prof.radius + (hr - 0.5) * 14.0, th, traj, prof)
                };
                let sway = (lu * TAU * 1.4 + hr * TAU).sin() * 4.5;
                let px = x0 + drift_xy[0] * lu + sway;
                let py = y0 + drift_xy[1] * lu + (lu * TAU + hu * 5.0).cos() * 2.5;
                if px < 1.0
                    || px >= (w - 1) as f32
                    || py < bar as f32
                    || py >= (h as i32 - bar) as f32
                {
                    continue;
                }
                let env = (PI * lu).sin().max(0.0).powf(0.45);
                let sz = lerp(*size_min, *size_max, hs) * (0.55 + 0.45 * env);
                let petal_c = pick_ramp(&layer.ramp, (0.35 + 0.55 * env).clamp(0.0, 1.0));
                let hi_c = *layer.ramp.last().unwrap_or(&petal_c);
                let core_c = core_col.unwrap_or(hi_c);
                match shape {
                    PetalShape::PlumBlossom => draw_plum_blossom(
                        &mut canvas,
                        px,
                        py,
                        sz,
                        lu * TAU + hr * TAU,
                        petal_c,
                        hi_c,
                        core_c,
                    ),
                    PetalShape::IceShard => {
                        draw_ice_shard(&mut canvas, px, py, sz, hr * TAU + lu * 2.2, petal_c, hi_c)
                    }
                    PetalShape::Spore => {
                        let ri = sz.round() as i32;
                        if ri <= 1 {
                            canvas.set_pixel(px.round() as i32, py.round() as i32, hi_c);
                        } else {
                            fill_circle(
                                &mut canvas,
                                px.round() as i32,
                                py.round() as i32,
                                ri,
                                petal_c,
                            );
                            canvas.set_pixel(px.round() as i32, py.round() as i32, core_c);
                        }
                    }
                }
            }
            return Ok(canvas);
        }

        LayerKind::CutinBand {
            p0,
            p1,
            half_width,
            slit_col,
            core_col,
            glint_pos,
            glint_col,
        } => {
            if !matches!(depth_pass, None | Some(false)) {
                return Ok(canvas);
            }
            let age = t - layer.delay;
            if age < 0.0 || age > layer.lifetime {
                return Ok(canvas);
            }
            let lu = (age / layer.lifetime.max(1e-4)).clamp(0.0, 1.0);
            let env = layer.easing.eval(lu);
            let hw = (*half_width * env).max(0.0);
            if hw < 0.4 {
                return Ok(canvas);
            }
            let (dx, dy) = (p1[0] - p0[0], p1[1] - p0[1]);
            let len = (dx * dx + dy * dy).sqrt().max(1e-3);
            let (nx, ny) = (-dy / len, dx / len);
            let band_col = pick_ramp(&layer.ramp, 0.55);
            let edge_col = pick_ramp(&layer.ramp, 0.2);

            for y in bar..(h as i32 - bar) {
                for x in 0..w as i32 {
                    let rx = x as f32 - p0[0];
                    let ry = y as f32 - p0[1];
                    let u = (rx * dx + ry * dy) / (len * len);
                    if !(-0.08..=1.08).contains(&u) {
                        continue;
                    }
                    let d = (rx * nx + ry * ny).abs();
                    let local_hw = hw * (0.65 + 0.35 * (PI * u.clamp(0.0, 1.0)).sin().max(0.0));
                    if d > local_hw {
                        continue;
                    }
                    if d > local_hw - 1.2 {
                        canvas.set_pixel(x, y, edge_col);
                    } else if d < (local_hw * 0.26).max(1.2) {
                        canvas.set_pixel(x, y, *core_col);
                    } else {
                        // Crisp horizontal speed slit cutouts!
                        let n = smooth_noise(u * 9.0 + lu * 2.0, d * 0.6, layer.seed);
                        if d > local_hw * 0.48 && d < local_hw * 0.72 && n > 0.62 {
                            canvas.set_pixel(x, y, *slit_col);
                        } else {
                            canvas.set_pixel(x, y, band_col);
                        }
                    }
                }
            }
            if let Some(gp) = glint_pos {
                let (gx, gy) = (gp[0].round() as i32, gp[1].round() as i32);
                let g_len = (10.0 + 8.0 * env).round() as i32;
                let gc = glint_col.unwrap_or(*core_col);
                draw_line(&mut canvas, gx - g_len, gy, gx + g_len, gy, *core_col);
                draw_line(&mut canvas, gx, gy - g_len, gx, gy + g_len, *core_col);
                draw_line(
                    &mut canvas,
                    gx - g_len * 2 / 3,
                    gy - g_len * 2 / 3,
                    gx + g_len * 2 / 3,
                    gy + g_len * 2 / 3,
                    gc,
                );
                draw_line(
                    &mut canvas,
                    gx - g_len * 2 / 3,
                    gy + g_len * 2 / 3,
                    gx + g_len * 2 / 3,
                    gy - g_len * 2 / 3,
                    gc,
                );
            }
            return Ok(canvas);
        }

        LayerKind::ActorGhost {
            time_offset,
            dash_offset_xy,
            tint_index,
            scanline_step,
            use_bayer,
        } => {
            let allow_pass = match (depth_pass, layer.depth) {
                (None, _) => true,
                (Some(true), DepthMode::Back) => true,
                (Some(false), DepthMode::Front) => true,
                (Some(true), DepthMode::Both) => true,
                _ => false,
            };
            if !allow_pass || matches!(recipe.actor, ActorKind::None) {
                return Ok(canvas);
            }
            let age = t - layer.delay;
            if age < 0.0 || age > layer.lifetime {
                return Ok(canvas);
            }
            let lu = (age / layer.lifetime.max(1e-4)).clamp(0.0, 1.0);
            let fade = (1.0 - layer.easing.eval(lu)).max(0.0);
            if fade <= 0.05 {
                return Ok(canvas);
            }
            let cx = (recipe.trajectories[0].center[0] + dash_offset_xy[0]).round() as i32;
            let foot_y = match recipe.actor {
                ActorKind::Ronin | ActorKind::RoninDancer => {
                    (recipe.trajectories[0].center[1] + 22.0 + dash_offset_xy[1]).round() as i32
                }
                ActorKind::ChronoMage => {
                    (recipe.trajectories[0].center[1] + 14.0 + dash_offset_xy[1]).round() as i32
                }
                ActorKind::None => return Ok(canvas),
            };
            let sample_t = (t + time_offset).rem_euclid(1.0);
            let mut ghost = IndexedCanvas::new(w, h, sp_pal.clone(), 0)?;
            if matches!(recipe.actor, ActorKind::RoninDancer) {
                draw_ronin_dancer(&mut ghost, recipe, cx, foot_y, sample_t);
            } else {
                draw_actor(&mut ghost, recipe.actor, cx, foot_y, sample_t);
            }
            // Recolor silhouette pixels cleanly & optionally apply scanline / Bayer fade!
            for y in bar..(h as i32 - bar) {
                if let Some(step) = scanline_step {
                    if *step > 1 && y.rem_euclid(*step as i32) != 0 {
                        continue;
                    }
                }
                for x in 0..w as i32 {
                    let p = ghost.get_pixel(x, y).unwrap_or(0);
                    if p == 0 {
                        continue;
                    }
                    if *use_bayer && bayer8(x, y) > fade * 1.12 {
                        continue;
                    }
                    let out_col = match tint_index {
                        Some(ti) => {
                            if !layer.ramp.is_empty() && p >= 11 {
                                pick_ramp(&layer.ramp, fade)
                            } else {
                                *ti
                            }
                        }
                        None => {
                            if !layer.ramp.is_empty() {
                                pick_ramp(
                                    &layer.ramp,
                                    (fade * 0.85 + if p >= 10 { 0.2 } else { 0.0 }).clamp(0.0, 1.0),
                                )
                            } else {
                                p
                            }
                        }
                    };
                    canvas.set_pixel(x, y, out_col);
                }
            }
            return Ok(canvas);
        }

        LayerKind::TangentialSparks {
            count,
            speed_min,
            speed_max,
            radial_drift,
            streak_len,
            spark_life,
            emit_r_jitter,
            inward_mode,
        } => {
            if !matches!(depth_pass, None | Some(false)) {
                return Ok(canvas);
            }
            let cw = if prof.reverse_dir {
                !traj.clockwise
            } else {
                traj.clockwise
            };
            let dir_sign = if cw { 1.0 } else { -1.0 };
            for i in 0..*count {
                let h_u = hash1(i, layer.seed);
                let h_spd = hash1(i, layer.seed + 7);
                let h_rad = hash1(i, layer.seed + 13);
                let h_jit = hash1(i, layer.seed + 29);
                let u_full = lerp(prof.u_start, prof.u_end, h_u);
                let t_birth = if traj.simultaneous {
                    layer.delay + h_jit * 0.06
                } else {
                    layer.delay + u_full * traj.swing_duration + (h_jit - 0.5) * 0.03
                };
                let p_life = spark_life * (0.65 + 0.55 * hash1(i, layer.seed + 31));
                let age = if layer.lifetime >= 0.99 {
                    (t + h_jit).rem_euclid(1.0) * p_life
                } else {
                    t - t_birth
                };
                if age < 0.0 || age > p_life {
                    continue;
                }
                let lu = (age / p_life).clamp(0.0, 1.0);
                let th = traj_theta(u_full, traj, prof);
                let r_emit = prof.radius
                    + prof.bulge_amp * (PI * h_u).sin()
                    + (h_rad - 0.5) * 2.0 * emit_r_jitter;
                let (x0, y0) = polar_point_to_screen(r_emit, th, traj, prof);
                let (x1, y1) = polar_point_to_screen(r_emit, th + dir_sign * 0.03, traj, prof);
                let (mut tx, mut ty) = (x1 - x0, y1 - y0);
                let tl = (tx * tx + ty * ty).sqrt().max(1e-4);
                tx /= tl;
                ty /= tl;
                let (rx_v, ry_v) = (x0 - traj.center[0], y0 - traj.center[1]);
                let rl = (rx_v * rx_v + ry_v * ry_v).sqrt().max(1e-4);
                let (nx, ny) = (rx_v / rl, ry_v / rl);
                let spd = lerp(*speed_min, *speed_max, h_spd);
                let e_lu = layer.easing.eval(lu);
                let (px, py) = if *inward_mode {
                    let cur_r = (r_emit * (1.0 - e_lu * 0.88)).max(2.0);
                    let swirl_th = th + dir_sign * e_lu * 1.45;
                    polar_point_to_screen(cur_r, swirl_th, traj, prof)
                } else {
                    let vx = tx * spd + nx * radial_drift * (0.4 + h_rad);
                    let vy = ty * spd + ny * radial_drift * (0.4 + h_rad) - 4.0 * lu * lu;
                    (x0 + vx * e_lu, y0 + vy * e_lu)
                };
                if *inward_mode && lu > 0.92 {
                    continue;
                }
                let fade = (1.0 - lu).max(0.0);
                let col = pick_ramp(&layer.ramp, fade);
                let (tail_x, tail_y) = if *inward_mode {
                    let prev_lu = (lu - 0.12).max(0.0);
                    let prev_e = layer.easing.eval(prev_lu);
                    let pr = (r_emit * (1.0 - prev_e * 0.88)).max(2.0);
                    let pth = th + dir_sign * prev_e * 1.45;
                    polar_point_to_screen(pr, pth, traj, prof)
                } else {
                    let sl = streak_len * fade;
                    let vx = tx * spd + nx * radial_drift * (0.4 + h_rad);
                    let vy = ty * spd + ny * radial_drift * (0.4 + h_rad);
                    let vl = (vx * vx + vy * vy).sqrt().max(1e-4);
                    (px - vx / vl * sl, py - vy / vl * sl)
                };
                let (ix, iy) = (px.round() as i32, py.round() as i32);
                let (txi, tyi) = (tail_x.round() as i32, tail_y.round() as i32);
                if iy >= bar && iy < h as i32 - bar && tyi >= bar && tyi < h as i32 - bar {
                    draw_line(&mut canvas, txi, tyi, ix, iy, col);
                    if fade > 0.55 && i % 4 == 0 {
                        let tip = *layer.ramp.last().unwrap_or(&col);
                        canvas.set_pixel(ix, iy, tip);
                    }
                }
            }
            return Ok(canvas);
        }

        LayerKind::ScorchCrater {
            radius,
            ember_col,
            soot_col,
            cracks,
            ember_fade_end,
        } => {
            if !matches!(depth_pass, None | Some(true)) {
                return Ok(canvas);
            }
            let age = t - layer.delay;
            if age < 0.0 || age > layer.lifetime {
                return Ok(canvas);
            }
            let lu = (age / layer.lifetime.max(1e-4)).clamp(0.0, 1.0);
            let fade_out = if lu > 0.72 {
                ((1.0 - lu) / 0.28).clamp(0.0, 1.0)
            } else {
                1.0
            };
            let ember_life = if lu < *ember_fade_end {
                (1.0 - lu / (*ember_fade_end).max(0.05)).clamp(0.0, 1.0)
            } else {
                0.0
            };
            let scale = prof.override_scale.unwrap_or(traj.ellipse_scale);
            let rx_lim = (radius * scale[0]).ceil() as i32 + 3;
            let ry_lim = (radius * scale[1]).ceil() as i32 + 3;
            let cx = traj.center[0] + prof.offset_xy[0];
            let cy = traj.center[1] + prof.offset_xy[1];
            let (cxi, cyi) = (cx.round() as i32, cy.round() as i32);

            for dy in -ry_lim..=ry_lim {
                let py = cyi + dy;
                if py < floor_y_clamp(recipe.floor_y, bar) || py >= h as i32 - bar {
                    continue;
                }
                for dx in -rx_lim..=rx_lim {
                    let px = cxi + dx;
                    if px < 0 || px >= w as i32 {
                        continue;
                    }
                    let lx = dx as f32 / scale[0].max(0.15);
                    let ly = dy as f32 / scale[1].max(0.15);
                    let nd = (lx * lx + ly * ly).sqrt() / radius.max(1.0);
                    let warp = (smooth_noise(lx * 0.28, ly * 0.28, layer.seed) - 0.5) * 0.36;
                    let d = nd + warp;
                    if d > 1.06 {
                        continue;
                    }
                    // Smooth Bayer fade at edge and end of lifetime
                    if fade_out < 0.99 && bayer8(px, py) > fade_out {
                        continue;
                    }
                    let ang = ly.atan2(lx);
                    let crack_wave = (ang * (*cracks).max(3) as f32
                        + (smooth_noise(ang * 2.0, nd * 4.0, layer.seed + 19) - 0.5) * 2.4)
                        .cos()
                        .abs();
                    let is_crack = crack_wave > 0.93 && nd > 0.14 && nd < 0.96;
                    if d < 0.44 {
                        // Deep pit interior with cooling glowing ember cracks!
                        if (is_crack || nd < 0.24)
                            && ember_life > 0.12
                            && bayer8(px, py) < ember_life * 1.15
                        {
                            canvas.set_pixel(px, py, *ember_col);
                        } else {
                            canvas.set_pixel(px, py, 1);
                        }
                    } else if d < 0.62 {
                        // Raised lower lip rim (2.5D crater bevel!) or jagged fissure
                        if is_crack {
                            canvas.set_pixel(
                                px,
                                py,
                                if ember_life > 0.25 { *ember_col } else { 1 },
                            );
                        } else if dy > 0 && d < 0.55 {
                            canvas.set_pixel(px, py, pick_ramp(&layer.ramp, 0.72));
                        } else {
                            canvas.set_pixel(px, py, *soot_col);
                        }
                    } else if is_crack && nd < 0.85 {
                        canvas.set_pixel(px, py, 1);
                    } else if bayer8(px, py) < (1.06 - d) / 0.44 {
                        // Soft feathered outer charred soot apron
                        canvas.set_pixel(px, py, *soot_col);
                    }
                }
            }
            return Ok(canvas);
        }

        LayerKind::DissolveSmoke {
            count,
            rise_speed,
            spread_r,
            puff_radius,
            lit_from_below,
        } => {
            if !matches!(depth_pass, None | Some(true)) {
                return Ok(canvas);
            }
            let age = t - layer.delay;
            if age < 0.0 || age > layer.lifetime {
                return Ok(canvas);
            }
            let lu = (age / layer.lifetime.max(1e-4)).clamp(0.0, 1.0);
            for i in 0..*count {
                let h0 = hash1(i, layer.seed);
                let h1 = hash1(i, layer.seed + 19);
                let h2 = hash1(i, layer.seed + 43);
                let ang = lerp(0.0, TAU, h0);
                let dist = spread_r * (0.28 + 0.72 * h1) * (0.35 + 0.65 * layer.easing.eval(lu));
                let cx =
                    traj.center[0] + prof.offset_xy[0] + ang.cos() * dist * traj.ellipse_scale[0];
                let cy =
                    traj.center[1] + prof.offset_xy[1] + ang.sin() * dist * traj.ellipse_scale[1]
                        - rise_speed * lu * (0.55 + 0.65 * h2);
                let rad =
                    (puff_radius * (0.7 + 0.55 * h2) * (0.45 + 0.72 * (PI * lu).sin().max(0.0)))
                        .max(0.0);
                if rad < 1.2 {
                    continue;
                }
                let r_i = rad.ceil() as i32;
                let (cxi, cyi) = (cx.round() as i32, cy.round() as i32);
                for dy in -r_i..=r_i {
                    for dx in -r_i..=r_i {
                        let px = cxi + dx;
                        let py = cyi + dy;
                        if px < 0 || px >= w as i32 || py < bar || py >= h as i32 - bar {
                            continue;
                        }
                        let nd = (((dx as f32 * 0.78).powi(2) + (dy as f32 * 1.18).powi(2)).sqrt())
                            / rad.max(1.0);
                        let warp = (fbm2(
                            px as f32 * 0.16 + lu * 1.6,
                            py as f32 * 0.16 - lu,
                            layer.seed + i,
                        ) - 0.5)
                            * 0.55;
                        if nd + warp > 0.90 {
                            continue;
                        }
                        if lu > 0.45 {
                            let d_prog = (lu - 0.45) / 0.55;
                            if bayer8(px, py) < d_prog * 1.05 + (nd - 0.40) * 0.55 {
                                continue;
                            }
                        }
                        let shade = if *lit_from_below {
                            let bottom = (dy as f32 / rad.max(1.0)) * 0.5 + 0.5;
                            (bottom * 0.68 + (1.0 - lu) * 0.35 - nd * 0.25).clamp(0.0, 0.85)
                        } else {
                            (1.0 - nd * 0.72 - lu * 0.32).clamp(0.0, 0.78)
                        };
                        canvas.set_pixel(px, py, pick_ramp(&layer.ramp, shade));
                    }
                }
            }
            return Ok(canvas);
        }

        LayerKind::AnticipationCore {
            r_start,
            r_end,
            at_arc_start,
            star_arms,
            flash_boost,
        } => {
            if !matches!(depth_pass, None | Some(false)) {
                return Ok(canvas);
            }
            let age = t - layer.delay;
            if age < 0.0 || age > layer.lifetime {
                return Ok(canvas);
            }
            let lu = (age / layer.lifetime.max(1e-4)).clamp(0.0, 1.0);
            let (cx, cy) = if *at_arc_start {
                let th = traj_theta(prof.u_start, traj, prof);
                polar_point_to_screen(prof.radius, th, traj, prof)
            } else {
                (
                    traj.center[0] + prof.offset_xy[0],
                    traj.center[1] + prof.offset_xy[1],
                )
            };
            let r_now = lerp(*r_start, *r_end, layer.easing.eval(lu));
            let r_i = (r_now + 6.0).ceil() as i32;
            let (cxi, cyi) = (cx.round() as i32, cy.round() as i32);
            let bright = (PI * lu).sin().max(0.0);
            for dy in -r_i..=r_i {
                for dx in -r_i..=r_i {
                    let px = cxi + dx;
                    let py = cyi + dy;
                    if px < 0 || px >= w as i32 || py < bar || py >= h as i32 - bar {
                        continue;
                    }
                    let d = ((dx * dx + dy * dy) as f32).sqrt();
                    let ring = if *r_start > 10.0 && lu < 0.72 {
                        (-(d - r_now).powi(2) / (2.0 * 0.75f32.powi(2))).exp() * 0.88
                    } else {
                        0.0
                    };
                    let ang = (dy as f32).atan2(dx as f32);
                    let star_mod = ((*star_arms as f32 * ang * 0.5).cos().abs()).powf(11.0);
                    let star_r = (2.0 + *flash_boost * bright) * (0.20 + 0.80 * star_mod);
                    let core = if d < star_r {
                        1.0 - (d / star_r.max(0.5)) * 0.55
                    } else {
                        0.0
                    };
                    let val = (ring * bright + core).clamp(0.0, 1.0);
                    if val > 0.28 {
                        canvas.set_pixel(px, py, pick_ramp(&layer.ramp, val));
                    }
                }
            }
            return Ok(canvas);
        }

        LayerKind::RuneClock {
            radius,
            ticks,
            tick_len,
            ring_w,
            poly_sides,
            poly_sides_inner,
            rot_speed,
        } => {
            if !matches!(depth_pass, None | Some(true)) {
                return Ok(canvas);
            }
            let age = t - layer.delay;
            if age < 0.0 || age > layer.lifetime {
                return Ok(canvas);
            }
            let lu = (age / layer.lifetime.max(1e-4)).clamp(0.0, 1.0);
            let env = if lu < 0.14 {
                lu / 0.14
            } else if lu > 0.82 {
                (1.0 - lu) / 0.18
            } else {
                1.0
            };
            let rot = t * TAU * rot_speed;
            let r_cur = *radius * (0.86 + 0.14 * env);
            for y in bar..(h as i32 - bar) {
                for x in 0..w as i32 {
                    let Some(s) = eval_polar(x as f32, y as f32, traj, prof) else {
                        continue;
                    };
                    let d_out = (s.r - r_cur).abs() * s.grad_r;
                    let d_in = (s.r - r_cur * 0.78).abs() * s.grad_r;
                    let d_core = (s.r - r_cur * 0.44).abs() * s.grad_r;
                    let mut hit = 0.0f32;
                    if d_out < *ring_w * 0.55 {
                        hit = hit.max(0.82);
                    }
                    if d_in < *ring_w * 0.42 {
                        hit = hit.max(0.58);
                    }
                    if d_core < *ring_w * 0.40 {
                        hit = hit.max(0.72);
                    }
                    if s.r >= r_cur - tick_len && s.r <= r_cur + 1.2 {
                        let a_rel = wrap_tau(s.theta - rot);
                        let sector = TAU / (*ticks).max(4) as f32;
                        let frac = ((a_rel % sector) / sector - 0.5).abs();
                        let is_cardinal = ((a_rel / sector).round() as u32) % 3 == 0;
                        let tw = if is_cardinal { 0.075 } else { 0.042 };
                        if frac < tw && (is_cardinal || s.r >= r_cur - tick_len * 0.65) {
                            hit = hit.max(if is_cardinal { 1.0 } else { 0.78 });
                        }
                    }
                    let a_hand_hr = wrap_tau(s.theta + rot * 1.15);
                    let a_hand_min = wrap_tau(s.theta + rot * 2.6);
                    if s.r <= r_cur * 0.62
                        && s.r >= 3.0
                        && (a_hand_hr.min(TAU - a_hand_hr)) * s.r < 1.1
                    {
                        hit = hit.max(0.95);
                    }
                    if s.r <= r_cur * 0.84
                        && s.r >= 3.0
                        && (a_hand_min.min(TAU - a_hand_min)) * s.r < 0.85
                    {
                        hit = hit.max(0.82);
                    }
                    if hit > 0.0 && (env >= 0.99 || bayer8(x, y) < env) {
                        canvas.set_pixel(x, y, pick_ramp(&layer.ramp, hit));
                    }
                }
            }
            let draw_poly = |c: &mut IndexedCanvas, sides: u32, rad: f32, r_ang: f32, col: u8| {
                if sides < 3 {
                    return;
                }
                for k in 0..sides {
                    let a0 = r_ang + k as f32 * TAU / sides as f32;
                    let a1 = r_ang + (k + 1) as f32 * TAU / sides as f32;
                    let (x0, y0) = polar_point_to_screen(rad, a0, traj, prof);
                    let (x1, y1) = polar_point_to_screen(rad, a1, traj, prof);
                    draw_line(
                        c,
                        x0.round() as i32,
                        y0.round() as i32,
                        x1.round() as i32,
                        y1.round() as i32,
                        col,
                    );
                }
            };
            if env > 0.25 {
                let c_outer = pick_ramp(&layer.ramp, (0.34 * env).clamp(0.0, 0.45));
                let c_inner = pick_ramp(&layer.ramp, (0.62 * env).clamp(0.0, 0.72));
                draw_poly(&mut canvas, *poly_sides, r_cur * 0.78, rot * 0.75, c_outer);
                draw_poly(
                    &mut canvas,
                    *poly_sides,
                    r_cur * 0.78,
                    rot * 0.75 + PI / (*poly_sides).max(1) as f32,
                    c_outer,
                );
                draw_poly(
                    &mut canvas,
                    *poly_sides_inner,
                    r_cur * 0.44,
                    -rot * 1.4,
                    c_inner,
                );
            }
            return Ok(canvas);
        }

        LayerKind::MaskSphere {
            radius,
            rim_width,
            rim_col,
        } => {
            if !matches!(depth_pass, None | Some(false)) {
                return Ok(canvas);
            }
            let age = t - layer.delay;
            if age < 0.0 || age > layer.lifetime {
                return Ok(canvas);
            }
            let (cx, cy) = (
                traj.center[0] + prof.offset_xy[0],
                traj.center[1] + prof.offset_xy[1],
            );
            let r_i = (radius + rim_width + 2.0).ceil() as i32;
            let (cxi, cyi) = (cx.round() as i32, cy.round() as i32);
            for dy in -r_i..=r_i {
                for dx in -r_i..=r_i {
                    let px = cxi + dx;
                    let py = cyi + dy;
                    if px < 0 || px >= w as i32 || py < bar || py >= h as i32 - bar {
                        continue;
                    }
                    let d = ((dx * dx + dy * dy) as f32).sqrt();
                    if d <= *radius {
                        canvas.set_pixel(px, py, 1);
                    } else if d <= *radius + *rim_width {
                        canvas.set_pixel(px, py, *rim_col);
                    }
                }
            }
            return Ok(canvas);
        }

        LayerKind::BezierSdfRibbon {
            p0,
            p1,
            p2,
            p3,
            swing_duration,
            freq_u,
            freq_v,
            streak_harmonics,
            groove_count,
            groove_duty,
            dissolve_start,
            edge_sigma,
            ink_outline,
        } => {
            let depth_ok = match (depth_pass, layer.depth) {
                (None, _) => true,
                (Some(true), DepthMode::Back) => true,
                (Some(false), DepthMode::Front | DepthMode::Both) => true,
                _ => false,
            };
            if !depth_ok {
                return Ok(canvas);
            }
            let b_lerp = |a: [f32; 2], b: [f32; 2], s: f32| -> [f32; 2] {
                [a[0] + (b[0] - a[0]) * s, a[1] + (b[1] - a[1]) * s]
            };
            let mut pts = [[0.0f32; 2]; 17];
            let mut min_x = w as f32;
            let mut max_x = 0.0f32;
            let mut min_y = h as f32;
            let mut max_y = 0.0f32;
            for (i, slot) in pts.iter_mut().enumerate() {
                let s = i as f32 / 16.0;
                let a = b_lerp(*p0, *p1, s);
                let b = b_lerp(*p1, *p2, s);
                let c = b_lerp(*p2, *p3, s);
                let p = b_lerp(b_lerp(a, b, s), b_lerp(b, c, s), s);
                *slot = p;
                min_x = min_x.min(p[0]);
                max_x = max_x.max(p[0]);
                min_y = min_y.min(p[1]);
                max_y = max_y.max(p[1]);
            }
            let mut nrm = [[0.0f32, -1.0f32]; 17];
            for i in 0usize..17 {
                let a = pts[i.saturating_sub(1)];
                let b = pts[(i + 1).min(16)];
                let dx = b[0] - a[0];
                let dy = b[1] - a[1];
                let l = (dx * dx + dy * dy).sqrt().max(1e-4);
                nrm[i] = [dy / l, -dx / l];
            }
            let w_peak = match layer.taper {
                TaperSpec::AsymmetricPower { w_max, .. } => w_max,
                TaperSpec::SinGamma { w_max, .. } => w_max,
                TaperSpec::Uniform { w } => w,
            };
            let pad = (w_peak * 0.65 + edge_sigma.max(0.0) + 3.0).ceil() as i32;
            let x0 = (min_x.floor() as i32 - pad).max(0);
            let x1 = (max_x.ceil() as i32 + pad).min(w as i32 - 1);
            let y0 = (min_y.floor() as i32 - pad).max(bar);
            let y1 = (max_y.ceil() as i32 + pad).min(h as i32 - bar - 1);

            for y in y0..=y1 {
                let fy = y as f32 + 0.5;
                for x in x0..=x1 {
                    let fx = x as f32 + 0.5;
                    let mut best_d2 = f32::INFINITY;
                    let mut best_u = 0.0f32;
                    let mut best_s = 1.0f32;
                    for i in 0..16 {
                        let a = pts[i];
                        let b = pts[i + 1];
                        let abx = b[0] - a[0];
                        let aby = b[1] - a[1];
                        let l2 = (abx * abx + aby * aby).max(1e-5);
                        let s = (((fx - a[0]) * abx + (fy - a[1]) * aby) / l2).clamp(0.0, 1.0);
                        let dx = fx - (a[0] + abx * s);
                        let dy = fy - (a[1] + aby * s);
                        let d2 = dx * dx + dy * dy;
                        if d2 < best_d2 {
                            best_d2 = d2;
                            best_u = (i as f32 + s) / 16.0;
                            let n = nrm[i];
                            best_s = if dx * n[0] + dy * n[1] >= 0.0 {
                                1.0
                            } else {
                                -1.0
                            };
                        }
                    }
                    if best_u < prof.u_start || best_u > prof.u_end {
                        continue;
                    }
                    let t_birth = layer.delay + best_u * swing_duration.max(0.0);
                    let age = t - t_birth;
                    if age < 0.0 || age > layer.lifetime {
                        continue;
                    }
                    let lu = (age / layer.lifetime.max(1e-4)).clamp(0.0, 1.0);
                    let env = (1.0 - layer.easing.eval(lu)).max(0.0);
                    let head_lead = if *swing_duration <= 0.001 {
                        1.0
                    } else {
                        (age / 0.06).clamp(0.0, 1.0)
                    };
                    let u = ((best_u - prof.u_start) / u_span).clamp(0.0, 1.0);
                    let hw = layer.taper.eval(u) * 0.5 * (0.30 + 0.70 * env) * head_lead;
                    if hw < 0.35 {
                        continue;
                    }
                    let sd = best_d2.sqrt() * best_s;
                    let abs_d = sd.abs();
                    if abs_d > hw + 1.05 {
                        continue;
                    }
                    let v = sd / hw.max(0.35);
                    if abs_d > hw {
                        if *ink_outline && v < 0.0 && env > 0.18 {
                            canvas.set_pixel(x, y, 1);
                        }
                        continue;
                    }
                    let v01 = (v * 0.5 + 0.5).clamp(0.0, 1.0);
                    if *groove_count > 0 && *groove_duty > 0.01 && v01 > 0.14 && v01 < 0.84 {
                        let wob = (smooth_noise(u * 3.0 - age * 1.4, v01 * 2.0, layer.seed + 7)
                            - 0.5)
                            * 0.28;
                        let g_ph = ((v01 + wob) * (*groove_count as f32)).rem_euclid(1.0);
                        if g_ph < *groove_duty {
                            continue;
                        }
                    }
                    if *edge_sigma > 0.05 {
                        let ed = (hw - sd).abs();
                        let eg = (-(ed * ed) / (2.0 * edge_sigma * edge_sigma)).exp();
                        if eg * (PI * u).sin().max(0.0).powf(0.3) * env > 0.45 {
                            canvas.set_pixel(x, y, pick_ramp(&layer.ramp, 1.0));
                            continue;
                        }
                    }
                    if *dissolve_start < 0.99 && lu > *dissolve_start {
                        let dp = (lu - dissolve_start) / (1.0 - dissolve_start).max(0.05);
                        if bayer8(x, y) < dp + (1.0 - v01) * 0.25 {
                            continue;
                        }
                    }
                    let val = if *freq_u > 0.01 || *freq_v > 0.01 {
                        let fu = freq_u.max(0.5);
                        let fv = freq_v.max(1.0);
                        let n0 = smooth_noise(u * fu - age * 1.2, v01 * fv, layer.seed);
                        let n1 = smooth_noise(
                            u * fu * 2.05 - age * 1.7 + 3.1,
                            v01 * fv * 1.9 - 1.7,
                            layer.seed + 19,
                        );
                        let ns = n0 * 0.68 + n1 * 0.32;
                        let rib = 0.5 + 0.5 * (v01 * fv * PI + (ns - 0.5) * 3.0 + u * 2.2).sin();
                        lerp(ns, rib, streak_harmonics.clamp(0.0, 0.85))
                    } else {
                        v01
                    };
                    let tone = (v01 * 0.68 + env * 0.30 + (val - 0.5) * 0.28).clamp(0.0, 1.0);
                    canvas.set_pixel(x, y, pick_ramp(&layer.ramp, tone));
                }
            }
            return Ok(canvas);
        }

        LayerKind::AnamorphicFlare {
            center,
            span_x,
            star_r,
            diag_scale,
            core_col,
            diag_col,
        } => {
            let depth_ok = match (depth_pass, layer.depth) {
                (None, _) => true,
                (Some(true), DepthMode::Back) => true,
                (Some(false), DepthMode::Front | DepthMode::Both) => true,
                _ => false,
            };
            if !depth_ok {
                return Ok(canvas);
            }
            let age = t - layer.delay;
            if age < 0.0 || age > layer.lifetime {
                return Ok(canvas);
            }
            let lu = (age / layer.lifetime.max(1e-4)).clamp(0.0, 1.0);
            let env = layer.easing.eval(lu);
            if env <= 0.04 {
                return Ok(canvas);
            }
            let (cx, cy) = (center[0], center[1]);
            let sx_cur = *span_x * (0.35 + 0.65 * env);
            let sr_cur = *star_r * (0.30 + 0.70 * env);
            let pt_i = |x: f32, y: f32| (x.round() as i32, y.round() as i32);

            let mid_c = pick_ramp(&layer.ramp, 0.45);
            let hi_c = pick_ramp(&layer.ramp, 0.82);
            for (mul_x, mul_y, col) in [
                (1.0f32, 0.8f32, mid_c),
                (0.64, 1.4, hi_c),
                (0.28, 2.1, *core_col),
            ] {
                let lx = sx_cur * mul_x;
                let ly = mul_y * env.max(0.5);
                fill_polygon(
                    &mut canvas,
                    &[
                        pt_i(cx - lx, cy),
                        pt_i(cx, cy - ly),
                        pt_i(cx + lx, cy),
                        pt_i(cx, cy + ly),
                    ],
                    col,
                );
            }
            if *diag_scale > 0.05 {
                let dc = diag_col.unwrap_or(hi_c);
                let gr = sr_cur * diag_scale;
                let (ca, sa) = (0.72f32.cos(), 0.72f32.sin());
                for sign in [1.0f32, -1.0] {
                    let dx = ca * gr * sign;
                    let dy = sa * gr * sign;
                    let (nx, ny) = (-sa * 1.1, ca * 1.1);
                    fill_polygon(
                        &mut canvas,
                        &[
                            pt_i(cx + dx, cy + dy),
                            pt_i(cx + nx, cy + ny),
                            pt_i(cx - dx, cy - dy),
                            pt_i(cx - nx, cy - ny),
                        ],
                        dc,
                    );
                }
            }
            let vr = sr_cur * 1.32;
            let hr = sr_cur * 1.02;
            let wa = (sr_cur * 0.16).max(1.1);
            fill_polygon(
                &mut canvas,
                &[
                    pt_i(cx, cy - vr),
                    pt_i(cx + wa, cy),
                    pt_i(cx, cy + vr),
                    pt_i(cx - wa, cy),
                ],
                hi_c,
            );
            fill_polygon(
                &mut canvas,
                &[
                    pt_i(cx - hr, cy),
                    pt_i(cx, cy - wa),
                    pt_i(cx + hr, cy),
                    pt_i(cx, cy + wa),
                ],
                hi_c,
            );
            fill_polygon(
                &mut canvas,
                &[
                    pt_i(cx, cy - vr * 0.7),
                    pt_i(cx + wa * 0.7, cy),
                    pt_i(cx, cy + vr * 0.7),
                    pt_i(cx - wa * 0.7, cy),
                ],
                *core_col,
            );
            fill_polygon(
                &mut canvas,
                &[
                    pt_i(cx - hr * 0.7, cy),
                    pt_i(cx, cy - wa * 0.7),
                    pt_i(cx + hr * 0.7, cy),
                    pt_i(cx, cy + wa * 0.7),
                ],
                *core_col,
            );
            fill_rect(&mut canvas, 0, 0, w as i32, bar, 0);
            fill_rect(&mut canvas, 0, h as i32 - bar, w as i32, bar, 0);
            return Ok(canvas);
        }

        LayerKind::BlackInkCore {
            center,
            r_outer,
            r_inner,
            arms,
            ink_col,
            flash_col,
            rot_speed,
        } => {
            let depth_ok = match (depth_pass, layer.depth) {
                (None, _) => true,
                (Some(true), DepthMode::Back) => true,
                (Some(false), DepthMode::Front | DepthMode::Both) => true,
                _ => false,
            };
            if !depth_ok {
                return Ok(canvas);
            }
            let age = t - layer.delay;
            if age < 0.0 || age > layer.lifetime {
                return Ok(canvas);
            }
            let lu = (age / layer.lifetime.max(1e-4)).clamp(0.0, 1.0);
            let env = layer.easing.eval(lu);
            if env <= 0.05 {
                return Ok(canvas);
            }
            let n = (*arms).max(4) as usize;
            let rot = lu * *rot_speed;
            let build_star = |r_o: f32, r_i: f32, phase: f32, seed: u32| -> Vec<(i32, i32)> {
                let mut vs = Vec::with_capacity(n * 2);
                for i in 0..(n * 2) {
                    let a = rot + phase + i as f32 * PI / n as f32;
                    let jit = 0.80 + 0.34 * hash1(i as u32, seed);
                    let r = (if i % 2 == 0 {
                        r_o
                    } else {
                        r_o * 0.44_f32.max(r_i / r_o.max(1.0))
                    }) * jit
                        * env;
                    vs.push((
                        (center[0] + a.cos() * r).round() as i32,
                        (center[1] + a.sin() * r * 0.88).round() as i32,
                    ));
                }
                vs
            };
            let outer_vs = build_star(*r_outer, *r_outer * 0.46, 0.0, layer.seed);
            fill_polygon(&mut canvas, &outer_vs, *flash_col);
            let inner_vs = build_star(*r_inner, *r_inner * 0.42, 0.22, layer.seed + 17);
            fill_polygon(&mut canvas, &inner_vs, *ink_col);
            fill_rect(&mut canvas, 0, 0, w as i32, bar, 0);
            fill_rect(&mut canvas, 0, h as i32 - bar, w as i32, bar, 0);
            return Ok(canvas);
        }

        _ => {}
    }

    // Per-pixel polar coordinate fragment pass
    for y in bar..(h as i32 - bar) {
        for x in 0..w as i32 {
            let Some(s) = eval_polar(x as f32, y as f32, traj, prof) else {
                continue;
            };
            if !pass_ok(s.ly) {
                continue;
            }

            match &layer.kind {
                LayerKind::ShadowArc {
                    radial_shift,
                    dither_edge,
                } => {
                    if s.u_full < prof.u_start || s.u_full > prof.u_end {
                        continue;
                    }
                    let Some((lu, age)) = eval_temporal_age(s.u_full, t, traj, layer) else {
                        continue;
                    };
                    let u = (s.u_full - prof.u_start) / u_span;
                    let env = (1.0 - layer.easing.eval(lu)).max(0.0);
                    let head_lead = if traj.simultaneous {
                        1.0
                    } else {
                        (age / 0.065).clamp(0.0, 1.0)
                    };
                    let w_arc = layer.taper.eval(u) * (0.35 + 0.65 * env) * head_lead;
                    if w_arc < 0.6 {
                        continue;
                    }
                    let r_out = prof.radius + radial_shift + prof.bulge_amp * (PI * u).sin();
                    let r_in = r_out - w_arc;
                    if s.r <= r_out && s.r >= r_in {
                        if *dither_edge {
                            let v = ((s.r - r_in) / w_arc.max(0.5)).clamp(0.0, 1.0);
                            let edge_soft = (PI * v).sin().max(0.0);
                            if edge_soft * env < 0.25 && bayer8(x, y) > edge_soft * 2.0 {
                                continue;
                            }
                        }
                        canvas.set_pixel(x, y, pick_ramp(&layer.ramp, env * 0.65));
                    }
                }

                LayerKind::PolarBand {
                    radial_shift,
                    warp_amp,
                    warp_freq_u,
                    warp_scroll,
                    dissolve_start,
                    dissolve_freq,
                    core_bias,
                    scanline_step,
                } => {
                    if let Some(step) = scanline_step {
                        if *step > 1 && (y.rem_euclid(*step as i32) != 0) {
                            continue;
                        }
                    }
                    if s.u_full < prof.u_start || s.u_full > prof.u_end {
                        continue;
                    }
                    let Some((lu, age)) = eval_temporal_age(s.u_full, t, traj, layer) else {
                        continue;
                    };
                    let u = (s.u_full - prof.u_start) / u_span;
                    let life_fade = (1.0 - layer.easing.eval(lu)).max(0.0);
                    let head_lead = if traj.simultaneous {
                        1.0
                    } else {
                        (age / 0.065).clamp(0.0, 1.0)
                    };
                    let w_arc = layer.taper.eval(u) * (0.28 + 0.72 * life_fade) * head_lead;
                    if w_arc < 0.45 {
                        continue;
                    }
                    let warp = if *warp_amp > 0.01 {
                        (fbm2(
                            u * warp_freq_u + age * warp_scroll,
                            1.3 + s.r * 0.04,
                            layer.seed,
                        ) - 0.5)
                            * 2.0
                            * warp_amp
                    } else {
                        0.0
                    };
                    let r_out = prof.radius + radial_shift + prof.bulge_amp * (PI * u).sin() + warp;
                    let r_in = r_out - w_arc;
                    if s.r <= r_out && s.r >= r_in {
                        let v = ((s.r - r_in) / w_arc.max(0.5)).clamp(0.0, 1.0);
                        if lu > *dissolve_start {
                            let dp = (lu - dissolve_start) / (1.0 - dissolve_start).max(0.01);
                            let n = fbm2(
                                u * dissolve_freq + 2.1,
                                v * dissolve_freq * 0.65,
                                layer.seed + 91,
                            );
                            if n < dp * 1.08 + (1.0 - v) * 0.25 {
                                continue;
                            }
                        }
                        let tone = (v.powf(*core_bias) * 0.78 + life_fade * 0.34
                            - (1.0 - u) * 0.12)
                            .clamp(0.0, 1.0);
                        canvas.set_pixel(x, y, pick_ramp(&layer.ramp, tone));
                    }
                }

                LayerKind::CuttingEdge {
                    sigma,
                    radial_shift,
                    doppler_bias,
                } => {
                    if s.u_full < prof.u_start || s.u_full > prof.u_end {
                        continue;
                    }
                    let Some((lu, _)) = eval_temporal_age(s.u_full, t, traj, layer) else {
                        continue;
                    };
                    let u = (s.u_full - prof.u_start) / u_span;
                    let env = (1.0 - layer.easing.eval(lu)).max(0.0);
                    let r_out = prof.radius + radial_shift + prof.bulge_amp * (PI * u).sin();
                    let dist_px = (s.r - r_out).abs() * s.grad_r;
                    let gauss = (-(dist_px * dist_px) / (2.0 * sigma * sigma)).exp();
                    let tip_env = (PI * u).sin().max(0.0).powf(0.35);
                    let doppler = if *doppler_bias > 0.01 {
                        (1.0 - doppler_bias * 0.65 + doppler_bias * 0.65 * (-s.theta.cos()))
                            .clamp(0.3, 1.2)
                    } else {
                        1.0
                    };
                    let e = gauss * tip_env * env * doppler;
                    if e > 0.36 {
                        canvas.set_pixel(
                            x,
                            y,
                            pick_ramp(&layer.ramp, ((e - 0.36) / 0.56).clamp(0.0, 1.0)),
                        );
                    }
                }

                LayerKind::BrushStrokes {
                    freq_u,
                    freq_v,
                    threshold,
                    scroll_u,
                    dissolve_start,
                    radial_shift,
                    streak_harmonics,
                } => {
                    if s.u_full < prof.u_start || s.u_full > prof.u_end {
                        continue;
                    }
                    let Some((lu, age)) = eval_temporal_age(s.u_full, t, traj, layer) else {
                        continue;
                    };
                    let u = (s.u_full - prof.u_start) / u_span;
                    let life_fade = (1.0 - layer.easing.eval(lu)).max(0.0);
                    let head_lead = if traj.simultaneous {
                        1.0
                    } else {
                        (age / 0.065).clamp(0.0, 1.0)
                    };
                    let w_arc = layer.taper.eval(u) * (0.45 + 0.55 * life_fade) * head_lead;
                    if w_arc < 0.8 {
                        continue;
                    }
                    let r_out = prof.radius + radial_shift + prof.bulge_amp * (PI * u).sin();
                    let r_in = r_out - w_arc;
                    if s.r <= r_out && s.r >= r_in {
                        let v = ((s.r - r_in) / w_arc.max(0.5)).clamp(0.0, 1.0);
                        let n_smooth =
                            smooth_noise(u * freq_u - age * scroll_u, v * freq_v, layer.seed)
                                * 0.68
                                + smooth_noise(
                                    u * freq_u * 2.05 - age * scroll_u * 1.4 + 3.1,
                                    v * freq_v * 1.9 - 1.7,
                                    layer.seed + 19,
                                ) * 0.32;
                        let harmonic = if *streak_harmonics > 0.01 {
                            let phase = v * freq_v * PI + (n_smooth - 0.5) * 3.2 + u * 2.5;
                            let rib = 0.5 + 0.5 * phase.sin();
                            lerp(n_smooth, rib, streak_harmonics.clamp(0.0, 0.85))
                        } else {
                            n_smooth
                        };
                        let edge_falloff = (PI * v).sin().max(0.0).powf(0.35);
                        let tip_falloff = (PI * u).sin().max(0.0).powf(0.35);
                        let dissolve = if lu > *dissolve_start {
                            ((lu - dissolve_start) / (1.0 - dissolve_start).max(0.01)) * 0.62
                        } else {
                            0.0
                        };
                        let val = harmonic * (0.68 + 0.32 * edge_falloff) * tip_falloff - dissolve;
                        if val > *threshold {
                            let tone = ((val - threshold) / (1.0 - threshold).max(0.05) * 0.85
                                + v * 0.28)
                                .clamp(0.0, 1.0);
                            canvas.set_pixel(x, y, pick_ramp(&layer.ramp, tone));
                        }
                    }
                }

                LayerKind::MaskCutoutArc {
                    radial_shift,
                    groove_count,
                    groove_duty,
                    freq_u,
                } => {
                    if s.u_full < prof.u_start || s.u_full > prof.u_end {
                        continue;
                    }
                    let Some((lu, age)) = eval_temporal_age(s.u_full, t, traj, layer) else {
                        continue;
                    };
                    let u = (s.u_full - prof.u_start) / u_span;
                    let life_fade = (1.0 - layer.easing.eval(lu)).max(0.0);
                    let w_arc = layer.taper.eval(u) * (0.35 + 0.65 * life_fade);
                    if w_arc < 1.0 {
                        continue;
                    }
                    let r_out = prof.radius + radial_shift + prof.bulge_amp * (PI * u).sin();
                    let r_in = r_out - w_arc;
                    if s.r <= r_out && s.r >= r_in {
                        let v = ((s.r - r_in) / w_arc.max(0.5)).clamp(0.0, 1.0);
                        let wobble = (smooth_noise(u * freq_u - age * 1.5, v * 2.0, layer.seed)
                            - 0.5)
                            * 0.35;
                        let ph = ((v + wobble) * (*groove_count).max(1) as f32).rem_euclid(1.0);
                        if ph < *groove_duty && v > 0.10 && v < 0.84 {
                            canvas.set_pixel(x, y, layer.ramp.first().copied().unwrap_or(1));
                        }
                    }
                }

                LayerKind::ExpandingRing {
                    r_start,
                    r_end,
                    thickness,
                    wave_amp,
                    wave_freq,
                    dash_count,
                    dash_duty,
                    rot_speed,
                } => {
                    let age = t - layer.delay;
                    if age < 0.0 || age > layer.lifetime {
                        continue;
                    }
                    let lu = (age / layer.lifetime.max(1e-4)).clamp(0.0, 1.0);
                    let e = layer.easing.eval(lu);
                    let fade = (1.0 - lu).max(0.0);
                    let wave = if *wave_amp > 0.01 {
                        (s.theta * wave_freq + t * TAU * 1.5).sin() * wave_amp * fade
                    } else {
                        0.0
                    };
                    let r_cur = lerp(*r_start, *r_end, e) + wave;
                    let half_w = (*thickness * (0.28 + 0.72 * fade) * 0.5).max(0.45);
                    let dist_px = (s.r - r_cur).abs() * s.grad_r;
                    if dist_px <= half_w {
                        if *dash_count > 0 {
                            let a_rot = wrap_tau(s.theta + t * TAU * rot_speed);
                            let ph = ((a_rot * (*dash_count as f32) / TAU).fract() + 1.0).fract();
                            if ph > *dash_duty {
                                continue;
                            }
                        }
                        if lu > 0.65 && bayer8(x, y) < (lu - 0.65) / 0.35 {
                            continue;
                        }
                        let tone = (1.0 - dist_px / half_w.max(0.5)) * 0.6 + fade * 0.45;
                        canvas.set_pixel(x, y, pick_ramp(&layer.ramp, tone));
                    }
                }

                LayerKind::RadialSpokes {
                    rays,
                    r_inner,
                    r_outer,
                    sharpness,
                    rot_speed,
                    aspect_bias,
                } => {
                    let age = t - layer.delay;
                    if age < 0.0 || age > layer.lifetime {
                        continue;
                    }
                    let lu = (age / layer.lifetime.max(1e-4)).clamp(0.0, 1.0);
                    let env = layer.easing.eval(lu);
                    let a_rot = s.theta + t * TAU * rot_speed;
                    let spoke = (a_rot * (*rays as f32 * 0.5)).cos().abs().powf(*sharpness);
                    let cardinal = (a_rot * 2.0).cos().abs().powf(10.0) * *aspect_bias;
                    let r_tip = lerp(
                        *r_inner,
                        *r_outer,
                        (spoke + cardinal * 0.65).clamp(0.0, 1.0),
                    ) * (0.28 + 0.72 * env);
                    if s.r <= r_tip {
                        let rn = (s.r / r_tip.max(0.5)).clamp(0.0, 1.0);
                        let tone = ((1.0 - rn.powf(0.85)) * 0.92 + env * 0.25).clamp(0.0, 1.0);
                        canvas.set_pixel(x, y, pick_ramp(&layer.ramp, tone));
                    }
                }

                LayerKind::SpiralVortex {
                    arms,
                    r_inner,
                    r_outer,
                    twist,
                    arm_sharpness,
                    rot_speed,
                    inward_scroll,
                } => {
                    let age = t - layer.delay;
                    if age < 0.0 || age > layer.lifetime {
                        continue;
                    }
                    if s.r < *r_inner || s.r > *r_outer {
                        continue;
                    }
                    let lu = (age / layer.lifetime.max(1e-4)).clamp(0.0, 1.0);
                    let env = if layer.lifetime >= 0.99 {
                        1.0
                    } else if lu < 0.16 {
                        lu / 0.16
                    } else if lu > 0.84 {
                        (1.0 - lu) / 0.16
                    } else {
                        1.0
                    };
                    let rn = ((s.r - r_inner) / (r_outer - r_inner).max(1.0)).clamp(0.0, 1.0);
                    let ph = s.theta * (*arms as f32) + rn * twist * TAU - t * TAU * rot_speed
                        + t * TAU * inward_scroll;
                    let ridge = (0.5 + 0.5 * ph.sin()).powf(*arm_sharpness);
                    let n = fbm2(rn * 4.5 + t * 2.0, s.theta * 1.8, layer.seed);
                    let r_env = ((rn * 3.2).min(1.0)) * (1.0 - rn).max(0.0).powf(0.55);
                    let val = ridge * (0.58 + 0.42 * n) * r_env * env;
                    if val > 0.18 {
                        let tone = ((1.0 - rn) * 0.55 + (val - 0.18) * 0.72).clamp(0.0, 1.0);
                        canvas.set_pixel(x, y, pick_ramp(&layer.ramp, tone));
                    }
                }

                LayerKind::GlowHalo {
                    spread,
                    strength,
                    radial_shift,
                    point_mode,
                    point_radius,
                    use_bayer,
                } => {
                    let g = if *point_mode {
                        let age = t - layer.delay;
                        if age < 0.0 || age > layer.lifetime {
                            continue;
                        }
                        let lu = (age / layer.lifetime.max(1e-4)).clamp(0.0, 1.0);
                        let env = layer.easing.eval(lu);
                        let d = s.r * s.grad_r;
                        if d > *point_radius {
                            continue;
                        }
                        ((1.0 - d / point_radius.max(1.0)).powf(1.8)) * env * strength
                    } else {
                        if s.u_full < prof.u_start || s.u_full > prof.u_end {
                            continue;
                        }
                        let Some((lu, _)) = eval_temporal_age(s.u_full, t, traj, layer) else {
                            continue;
                        };
                        let u = (s.u_full - prof.u_start) / u_span;
                        let env = (1.0 - layer.easing.eval(lu)).max(0.0);
                        let r_c = prof.radius + radial_shift + prof.bulge_amp * (PI * u).sin()
                            - layer.taper.eval(u) * 0.35;
                        let dist_px = (s.r - r_c).abs() * s.grad_r;
                        if dist_px > *spread {
                            continue;
                        }
                        ((1.0 - dist_px / spread.max(1.0)).powf(1.75))
                            * (PI * u).sin().max(0.0).powf(0.45)
                            * env
                            * strength
                    };
                    if g <= 0.04 {
                        continue;
                    }
                    if *use_bayer {
                        if g * 1.15 > bayer8(x, y) {
                            let tone = (g * 0.85).clamp(0.0, 0.72);
                            canvas.set_pixel(x, y, pick_ramp(&layer.ramp, tone));
                        }
                    } else if g > 0.24 {
                        canvas.set_pixel(x, y, pick_ramp(&layer.ramp, (g * 0.75).clamp(0.0, 0.68)));
                    }
                }

                LayerKind::HelixRibbon { .. }
                | LayerKind::DistortionRing { .. }
                | LayerKind::ActorGhost { .. }
                | LayerKind::ScorchCrater { .. }
                | LayerKind::LightningArc { .. }
                | LayerKind::PetalScatter { .. }
                | LayerKind::CutinBand { .. }
                | LayerKind::TangentialSparks { .. }
                | LayerKind::DissolveSmoke { .. }
                | LayerKind::BezierSdfRibbon { .. }
                | LayerKind::AnamorphicFlare { .. }
                | LayerKind::BlackInkCore { .. }
                | LayerKind::AnticipationCore { .. }
                | LayerKind::RuneClock { .. }
                | LayerKind::MaskSphere { .. } => unreachable!(),
            }
        }
    }

    Ok(canvas)
}

// ===========================================================================
// Minimal Procedural Stage & Actor Silhouettes (2.5D Depth Split)
// ===========================================================================

pub fn build_studio_bg(
    pal: &Palette,
    variant: usize,
    width: u32,
    height: u32,
    bar: i32,
    floor_y: i32,
    with_moon: bool,
) -> Result<(IndexedCanvas, Vec<bool>), String> {
    let mut bg = IndexedCanvas::new(width, height, pal.clone(), 0)?;
    let mut occ = vec![false; (width * height) as usize];
    let (w, h) = (width as i32, height as i32);

    fill_rect(&mut bg, 0, 0, w, h, 1);
    for y in bar..floor_y {
        let t = (y - bar) as f32 / (floor_y - bar).max(1) as f32;
        let col = if t < 0.36 {
            1
        } else if t < 0.72 {
            2
        } else {
            3
        };
        for x in 0..w {
            let jitter = bayer8(x, y) * 0.14;
            let c = if t + jitter > 0.78 {
                3
            } else if t + jitter > 0.42 {
                2
            } else {
                col
            };
            bg.set_pixel(x, y, c);
        }
    }

    if with_moon {
        let (mx, my, mr) = (52i32, bar + 24, 13i32);
        for dy in -(mr + 4)..=(mr + 4) {
            for dx in -(mr + 4)..=(mr + 4) {
                let d = ((dx * dx + dy * dy) as f32).sqrt();
                let (px, py) = (mx + dx, my + dy);
                if px < 0 || px >= w || py < bar || py >= floor_y {
                    continue;
                }
                if d <= mr as f32 {
                    let crater = smooth_noise(px as f32 * 0.25, py as f32 * 0.25, 77);
                    bg.set_pixel(px, py, if crater > 0.62 { 15 } else { 14 });
                } else if d <= (mr + 4) as f32
                    && bayer8(px, py) < (1.0 - (d - mr as f32) / 4.0) * 0.48
                {
                    bg.set_pixel(px, py, 5);
                }
            }
        }
    }

    let pillar_xs: Vec<i32> = match variant {
        0 | 4 => vec![12, w - 18],
        1 => vec![18, w - 24],
        _ => vec![10, w - 16],
    };
    for px in pillar_xs {
        fill_rect(&mut bg, px, bar, 6, floor_y - bar, 2);
        fill_rect(&mut bg, px + 1, bar, 2, floor_y - bar, 3);
        fill_rect(&mut bg, px + 5, bar, 1, floor_y - bar, 1);
        for y in bar..floor_y {
            for x in px..(px + 6) {
                if x >= 0 && x < w {
                    occ[(y * w + x) as usize] = true;
                }
            }
        }
    }

    fill_rect(&mut bg, 0, floor_y, w, h - bar - floor_y, 3);
    fill_rect(&mut bg, 0, floor_y, w, 1, 5);
    for y in (floor_y + 1)..(h - bar) {
        let depth = (y - floor_y) as f32 / (h - bar - floor_y).max(1) as f32;
        fill_rect(&mut bg, 0, y, w, 1, if depth > 0.45 { 2 } else { 3 });
    }
    let vx = width as f32 * 0.5;
    let vy = (floor_y - 14) as f32;
    for k in -6..=6 {
        let bx = vx + k as f32 * 24.0;
        let dx = bx - vx;
        let t0 = (floor_y as f32 - vy) / ((h - bar) as f32 - vy).max(1.0);
        let x_top = (vx + dx * t0).round() as i32;
        draw_line(&mut bg, x_top, floor_y, bx.round() as i32, h - bar - 1, 4);
    }
    for dy in [6, 15, 26] {
        let hy = floor_y + dy;
        if hy < h - bar {
            fill_rect(&mut bg, 0, hy, w, 1, 4);
        }
    }

    fill_rect(&mut bg, 0, 0, w, bar, 0);
    fill_rect(&mut bg, 0, h - bar, w, bar, 0);
    Ok((bg, occ))
}

fn draw_thick_seg(canvas: &mut IndexedCanvas, a: Pt, b: Pt, half_w: f32, col: u8) {
    let dx = b.0 - a.0;
    let dy = b.1 - a.1;
    let len = dx.hypot(dy).max(1e-3);
    let (nx, ny) = (-dy / len * half_w, dx / len * half_w);
    fill_polygon(
        canvas,
        &[
            (a.0 + nx, a.1 + ny),
            (b.0 + nx, b.1 + ny),
            (b.0 - nx, b.1 - ny),
            (a.0 - nx, a.1 - ny),
        ]
        .map(|(x, y)| (x.round() as i32, y.round() as i32)),
        col,
    );
}

#[inline]
fn knee_facing(hip: Pt, ankle: Pt, thigh: f32, shin: f32, facing: f32) -> Pt {
    if facing >= 0.0 {
        knee(hip, ankle, thigh, shin)
    } else {
        let mir_ankle = Pt(2.0 * hip.0 - ankle.0, ankle.1);
        let mk = knee(hip, mir_ankle, thigh, shin);
        Pt(2.0 * hip.0 - mk.0, mk.1)
    }
}

struct DancerPose {
    hip_dx: f32,
    crouch: f32,
    lean_x: f32,
    facing: f32,
    aim_x: f32,
    aim_y: f32,
    stance: f32,
    swing_energy: f32,
    blade_len: f32,
    depth_front: bool,
    hit_flash: f32,
}

fn sample_dancer_pose(recipe: &VfxRecipe, cx: f32, foot_y: f32, t: f32) -> DancerPose {
    // Pick the active slash layer (latest-started PolarBand body with live swing or crisp follow-through)
    let mut best: Option<(&LayerSpec, f32, f32)> = None;
    for l in &recipe.layers {
        if !matches!(l.kind, LayerKind::PolarBand { .. }) || !l.id.ends_with("_body") {
            continue;
        }
        let traj = &recipe.trajectories[l.traj_index.min(recipe.trajectories.len() - 1)];
        let active_end = l.delay + traj.swing_duration + l.lifetime * 0.72;
        if t >= l.delay - 0.025 && t <= active_end {
            match best {
                None => best = Some((l, l.delay, traj.swing_duration)),
                Some((_, bd, _)) if l.delay >= bd => best = Some((l, l.delay, traj.swing_duration)),
                _ => {}
            }
        }
    }

    // Fallback: if recipe uses non-*_body naming, inspect any PolarBand
    if best.is_none() {
        for l in &recipe.layers {
            if !matches!(l.kind, LayerKind::PolarBand { .. }) {
                continue;
            }
            let traj = &recipe.trajectories[l.traj_index.min(recipe.trajectories.len() - 1)];
            let active_end = l.delay + traj.swing_duration + l.lifetime * 0.55;
            if t >= l.delay - 0.02 && t <= active_end {
                match best {
                    None => best = Some((l, l.delay, traj.swing_duration)),
                    Some((_, bd, _)) if l.delay >= bd => {
                        best = Some((l, l.delay, traj.swing_duration))
                    }
                    _ => {}
                }
            }
        }
    }

    let Some((layer, delay, swing_dur)) = best else {
        // Calm grounded iaijutsu ready/sheath stance
        let breathe = (t * TAU * 2.0).sin();
        return DancerPose {
            hip_dx: 0.0,
            crouch: 0.8 + breathe * 0.4,
            lean_x: 1.0,
            facing: 1.0,
            aim_x: 0.86,
            aim_y: 0.50,
            stance: 7.0,
            swing_energy: 0.0,
            blade_len: 17.0,
            depth_front: true,
            hit_flash: 0.0,
        };
    };

    let traj = &recipe.trajectories[layer.traj_index.min(recipe.trajectories.len() - 1)];
    let prof = &layer.profile;
    let raw_u = (t - delay) / swing_dur.max(0.01);
    let u_clamped = raw_u.clamp(0.0, 1.0);
    let is_lead = (0.0..=1.18).contains(&raw_u);
    let swing_energy = if raw_u < 0.0 {
        0.35
    } else if raw_u <= 1.0 {
        1.0
    } else {
        (1.0 - (raw_u - 1.0) / 1.1).clamp(0.0, 1.0)
    };

    let th = traj_theta(u_clamped, traj, prof);
    let (tx, ty) = polar_point_to_screen(prof.radius * 0.90, th, traj, prof);
    let dx = tx - cx;
    let dy = ty - (foot_y - 20.0);
    let dlen = dx.hypot(dy).max(1.0);
    let (ax, ay) = (dx / dlen, dy / dlen);
    let facing = if ax >= -0.08 { 1.0 } else { -1.0 };

    // Athletic weight shift, crouch, and rising-slash lift driven by slash tilt & aim!
    let horiz = (traj.ellipse_scale[0] / traj.ellipse_scale[1].max(0.2)).clamp(1.0, 4.0);
    let vertical_rise = (-ay).max(0.0);
    let is_finisher = layer.id.starts_with("h8") || layer.id.starts_with("c2");
    let hip_dx = (ax * (if is_finisher { 6.5 } else { 4.2 }) * swing_energy).clamp(-7.5, 7.5);
    let crouch =
        ((horiz * 0.85 + (1.0 - vertical_rise) * 2.4 + if is_finisher { 2.0 } else { 0.0 })
            * swing_energy
            - vertical_rise * 2.8 * swing_energy)
            .clamp(-2.0, 4.8);
    let lean_x = (ax * (if is_finisher { 5.8 } else { 4.4 }) * swing_energy).clamp(-6.5, 6.5);
    let stance = (7.0 + swing_energy * (if is_finisher { 4.2 } else { 2.6 })).clamp(6.0, 11.5);
    // Perspective blade foreshortening along ellipse depth
    let depth_front = th.sin() >= 0.0;
    let foreshorten = (0.76 + 0.24 * th.cos().abs()).clamp(0.74, 1.0);
    let blade_len = (if is_finisher { 25.0 } else { 21.0 }) * foreshorten;
    let hit_flash = if is_lead {
        swing_energy
    } else {
        swing_energy * 0.4
    };

    DancerPose {
        hip_dx,
        crouch,
        lean_x,
        facing,
        aim_x: ax,
        aim_y: ay,
        stance,
        swing_energy,
        blade_len,
        depth_front,
        hit_flash,
    }
}

/// Trajectory-synchronized dynamic IK sword-dancer rig (uses `dotforge_core::rig::knee`).
///
/// Automatically reads the active slash arc in `recipe` at time `t` so the swordsman's
/// stance, hip shift, knee bend, torso lean, hat tilt, scarf whip, and flaming katana
/// follow every strike cleanly while keeping both feet planted on `foot_y`.
pub fn draw_ronin_dancer(
    canvas: &mut IndexedCanvas,
    recipe: &VfxRecipe,
    cx: i32,
    foot_y: i32,
    t: f32,
) {
    let p = sample_dancer_pose(recipe, cx as f32, foot_y as f32, t);
    let prev = sample_dancer_pose(
        recipe,
        cx as f32,
        foot_y as f32,
        (t - 0.025).rem_euclid(1.0),
    );
    let vel_x = (p.aim_x - prev.aim_x) * 14.0 + (p.hip_dx - prev.hip_dx) * 1.4;
    let vel_y = (p.aim_y - prev.aim_y) * 10.0;

    let fy = foot_y as f32;
    let hip = Pt(cx as f32 + p.hip_dx, fy - 14.5 + p.crouch);
    let shoulder = Pt(hip.0 + p.lean_x, hip.1 - 11.0);
    let head = Pt(shoulder.0 + p.lean_x * 0.25, shoulder.1 - 4.0);

    // Planted ankles firmly anchored on `foot_y - 1` (tiny lift only at steep uppercut peak)
    let hop_lift = if p.crouch < -1.0 {
        (-p.crouch - 1.0).min(1.5)
    } else {
        0.0
    };
    let ankle_back = Pt(
        cx as f32 + p.hip_dx * 0.25 - p.facing * p.stance * 0.92,
        fy - 1.0 - hop_lift * 0.5,
    );
    let ankle_lead = Pt(
        cx as f32 + p.hip_dx * 0.45 + p.facing * p.stance,
        fy - 1.0 - hop_lift,
    );
    let knee_back = knee_facing(hip, ankle_back, 8.6, 8.6, p.facing);
    let knee_lead = knee_facing(hip, ankle_lead, 8.6, 8.6, p.facing);

    // Contact shadow anchored strictly to floor beneath hips
    let sh_hw = (10.0 + p.stance * 0.25 - hop_lift * 1.5).round() as i32;
    fill_rect(
        canvas,
        hip.0.round() as i32 - sh_hw,
        foot_y - 1,
        sh_hw * 2,
        2,
        1,
    );
    fill_rect(
        canvas,
        hip.0.round() as i32 - (sh_hw - 3),
        foot_y,
        (sh_hw - 3) * 2,
        1,
        0,
    );

    // 1. Physics-whipped 5-node silk crimson scarf trailing gracefully opposite blade velocity!
    let neck = Pt(shoulder.0 - p.facing * 2.0, shoulder.1 + 1.0);
    let vx_clamped = vel_x.clamp(-11.0, 11.0);
    let vy_clamped = vel_y.clamp(-7.0, 7.0);
    let mut scarf = [neck; 5];
    for i in 1..5 {
        let f = i as f32 / 4.0;
        let whip_x = -p.facing * (3.5 + f * 8.5) - vx_clamped * f * 0.48;
        let droop = f * f * 4.2;
        let flutter = (t * TAU * 3.0 - f * 3.4).sin() * 2.8 * f;
        let whip_y = 0.8 + droop - vy_clamped * f * 0.25 + flutter;
        scarf[i] = Pt(neck.0 + whip_x, neck.1 + whip_y);
    }
    for i in 0..4 {
        draw_thick_seg(
            canvas,
            scarf[i],
            scarf[i + 1],
            if i < 2 { 1.25 } else { 0.7 },
            if i % 2 == 0 { 20 } else { 19 },
        );
    }

    // 2. Back leg (hakama dark silhouette)
    draw_thick_seg(canvas, hip, knee_back, 2.3, 7);
    draw_thick_seg(canvas, knee_back, ankle_back, 2.1, 7);
    draw_thick_seg(canvas, hip, knee_back, 1.5, 8);
    draw_thick_seg(canvas, knee_back, ankle_back, 1.3, 8);

    // 3. Lead leg (with crisp lit crease)
    draw_thick_seg(canvas, hip, knee_lead, 2.4, 7);
    draw_thick_seg(canvas, knee_lead, ankle_lead, 2.2, 7);
    draw_thick_seg(canvas, hip, knee_lead, 1.6, 8);
    draw_thick_seg(canvas, knee_lead, ankle_lead, 1.4, 9);

    // 4. Flowing torso / haori coat + crimson waist sash
    let skirt_shift = -vel_x * 0.25;
    fill_polygon(
        canvas,
        &[
            (shoulder.0 - 6.0, shoulder.1),
            (shoulder.0 + 6.0, shoulder.1),
            (hip.0 + 6.5 + skirt_shift * 0.5, hip.1 + 2.0),
            (hip.0 - 6.5 + skirt_shift, hip.1 + 2.0),
        ]
        .map(|(x, y)| (x.round() as i32, y.round() as i32)),
        7,
    );
    fill_polygon(
        canvas,
        &[
            (shoulder.0 - 5.0, shoulder.1 + 0.5),
            (shoulder.0 + 5.0, shoulder.1 + 0.5),
            (hip.0 + 5.5 + skirt_shift * 0.5, hip.1 + 1.0),
            (hip.0 - 5.5 + skirt_shift, hip.1 + 1.0),
        ]
        .map(|(x, y)| (x.round() as i32, y.round() as i32)),
        8,
    );
    draw_thick_seg(
        canvas,
        Pt(hip.0 - 5.0, hip.1 - 0.5),
        Pt(hip.0 + 5.0, hip.1 - 0.5),
        1.0,
        19,
    );
    // Lit shoulder crest facing active flame
    draw_line(
        canvas,
        (shoulder.0 - 5.5).round() as i32,
        shoulder.1.round() as i32,
        (shoulder.0 + 5.5).round() as i32,
        shoulder.1.round() as i32,
        if p.hit_flash > 0.6 { 23 } else { 10 },
    );

    // 5. Off-hand counterbalance arm (2-bone IK elbow!)
    let off_shoulder = Pt(shoulder.0 - p.facing * 4.5, shoulder.1 + 1.5);
    let off_hand = Pt(
        off_shoulder.0 - p.aim_x * 6.5 - p.facing * 3.0,
        off_shoulder.1 - p.aim_y * 4.0 + 2.5,
    );
    let off_elbow = knee_facing(off_shoulder, off_hand, 4.8, 4.8, -p.facing);
    draw_thick_seg(canvas, off_shoulder, off_elbow, 1.3, 8);
    draw_thick_seg(canvas, off_elbow, off_hand, 1.1, 8);
    canvas.set_pixel(off_hand.0.round() as i32, off_hand.1.round() as i32, 10);

    // 6. Head + tilting kasa straw hat (flames catch the blade-facing rim!)
    fill_circle(canvas, head.0.round() as i32, head.1.round() as i32, 3, 7);
    let hat_tilt = (p.lean_x * 0.045 + p.aim_y * 0.14).clamp(-0.28, 0.28);
    let (htc, hts) = (hat_tilt.cos(), hat_tilt.sin());
    let hat_pt = |lx: f32, ly: f32| -> (i32, i32) {
        (
            (head.0 + lx * htc - ly * hts).round() as i32,
            (head.1 - 1.5 + lx * hts + ly * htc).round() as i32,
        )
    };
    fill_polygon(
        canvas,
        &[hat_pt(-11.5, 0.5), hat_pt(0.0, -5.0), hat_pt(11.5, 0.5)],
        7,
    );
    fill_polygon(
        canvas,
        &[hat_pt(-9.5, 0.0), hat_pt(0.0, -4.0), hat_pt(9.5, 0.0)],
        9,
    );
    // Warm flame rim on blade-facing edge of the kasa hat
    let rim_col = if p.hit_flash > 0.55 { 23 } else { 10 };
    let (hl, hr) = (hat_pt(-9.5, 0.2), hat_pt(9.5, 0.2));
    if p.facing >= 0.0 {
        draw_line(
            canvas,
            hl.0,
            hl.1,
            head.0.round() as i32,
            (head.1 - 1.3).round() as i32,
            10,
        );
        draw_line(
            canvas,
            head.0.round() as i32,
            (head.1 - 1.3).round() as i32,
            hr.0,
            hr.1,
            rim_col,
        );
    } else {
        draw_line(
            canvas,
            hl.0,
            hl.1,
            head.0.round() as i32,
            (head.1 - 1.3).round() as i32,
            rim_col,
        );
        draw_line(
            canvas,
            head.0.round() as i32,
            (head.1 - 1.3).round() as i32,
            hr.0,
            hr.1,
            10,
        );
    }

    // 7. Lead sword arm + Live Flaming Katana aimed straight into the active slash arc!
    let lead_shoulder = Pt(shoulder.0 + p.facing * 4.0, shoulder.1 + 1.5);
    let grip = Pt(
        lead_shoulder.0 + p.aim_x * 9.5,
        lead_shoulder.1 + p.aim_y * 7.5,
    );
    let lead_elbow = knee_facing(lead_shoulder, grip, 5.6, 5.6, p.facing);
    draw_thick_seg(canvas, lead_shoulder, lead_elbow, 1.4, 8);
    draw_thick_seg(canvas, lead_elbow, grip, 1.2, 9);

    let blade_tip = Pt(
        grip.0 + p.aim_x * p.blade_len,
        grip.1 + p.aim_y * p.blade_len,
    );
    let hilt_tail = Pt(grip.0 - p.aim_x * 4.5, grip.1 - p.aim_y * 4.5);
    // Hilt & golden tsuba guard
    draw_line(
        canvas,
        hilt_tail.0.round() as i32,
        hilt_tail.1.round() as i32,
        grip.0.round() as i32,
        grip.1.round() as i32,
        7,
    );
    let (px_perp, py_perp) = (-p.aim_y * 2.2, p.aim_x * 2.2);
    draw_line(
        canvas,
        (grip.0 - px_perp).round() as i32,
        (grip.1 - py_perp).round() as i32,
        (grip.0 + px_perp).round() as i32,
        (grip.1 + py_perp).round() as i32,
        46,
    );
    // Fiery aura jacket around blade during active dance strikes!
    if p.swing_energy > 0.2 {
        let jcol = if p.depth_front { 22 } else { 20 };
        draw_line(
            canvas,
            (grip.0 + px_perp * 0.45).round() as i32,
            (grip.1 + py_perp * 0.45).round() as i32,
            (blade_tip.0 + px_perp * 0.2).round() as i32,
            (blade_tip.1 + py_perp * 0.2).round() as i32,
            jcol,
        );
        draw_line(
            canvas,
            (grip.0 - px_perp * 0.45).round() as i32,
            (grip.1 - py_perp * 0.45).round() as i32,
            (blade_tip.0 - px_perp * 0.2).round() as i32,
            (blade_tip.1 - py_perp * 0.2).round() as i32,
            23,
        );
    }
    // Crisp razor steel katana core + white-hot tip glint
    draw_line(
        canvas,
        grip.0.round() as i32,
        grip.1.round() as i32,
        blade_tip.0.round() as i32,
        blade_tip.1.round() as i32,
        14,
    );
    if p.swing_energy > 0.35 {
        draw_line(
            canvas,
            lerp(grip.0, blade_tip.0, 0.35).round() as i32,
            lerp(grip.1, blade_tip.1, 0.35).round() as i32,
            blade_tip.0.round() as i32,
            blade_tip.1.round() as i32,
            11,
        );
    } else {
        canvas.set_pixel(blade_tip.0.round() as i32, blade_tip.1.round() as i32, 11);
    }
}

pub fn draw_actor(canvas: &mut IndexedCanvas, kind: ActorKind, cx: i32, foot_y: i32, t: f32) {
    match kind {
        ActorKind::None => {}
        ActorKind::Ronin => {
            let phase = (t * TAU).sin();
            let lean = (phase * 1.6).round() as i32;
            let bob = ((t * TAU * 2.0).cos() * 0.5).round() as i32;
            fill_rect(canvas, cx - 10, foot_y - 1, 20, 3, 1);
            fill_rect(canvas, cx - 7, foot_y, 14, 1, 0);
            fill_polygon(
                canvas,
                &[
                    (cx - 5 + lean / 2, foot_y - 14 + bob),
                    (cx + 5 + lean / 2, foot_y - 14 + bob),
                    (cx + 9, foot_y - 1),
                    (cx + 3, foot_y - 1),
                    (cx, foot_y - 7),
                    (cx - 4, foot_y - 1),
                    (cx - 10, foot_y - 1),
                ],
                7,
            );
            fill_polygon(
                canvas,
                &[
                    (cx - 4 + lean / 2, foot_y - 14 + bob),
                    (cx + 3 + lean / 2, foot_y - 14 + bob),
                    (cx + 7, foot_y - 2),
                    (cx + 4, foot_y - 2),
                    (cx, foot_y - 8),
                    (cx - 3, foot_y - 2),
                    (cx - 7, foot_y - 2),
                ],
                8,
            );
            fill_rect(canvas, cx - 5 + lean / 2, foot_y - 15 + bob, 10, 2, 19);
            fill_polygon(
                canvas,
                &[
                    (cx - 7 + lean, foot_y - 26 + bob),
                    (cx + 7 + lean, foot_y - 26 + bob),
                    (cx + 10 + lean / 2, foot_y - 14 + bob),
                    (cx - 9 + lean / 2, foot_y - 14 + bob),
                ],
                8,
            );
            draw_line(
                canvas,
                cx - 6 + lean,
                foot_y - 26 + bob,
                cx + 6 + lean,
                foot_y - 26 + bob,
                10,
            );
            draw_line(
                canvas,
                cx - 7 + lean,
                foot_y - 25 + bob,
                cx - 9 + lean / 2,
                foot_y - 15 + bob,
                9,
            );
            let tail_dx = -((t * TAU).cos() * 7.0).round() as i32 - 5;
            fill_polygon(
                canvas,
                &[
                    (cx - 3 + lean, foot_y - 26 + bob),
                    (cx - 6 + lean, foot_y - 24 + bob),
                    (cx + tail_dx - 2, foot_y - 20 + bob),
                    (cx + tail_dx + 1, foot_y - 23 + bob),
                ],
                20,
            );
            fill_circle(canvas, cx + lean, foot_y - 29 + bob, 3, 7);
            fill_polygon(
                canvas,
                &[
                    (cx + lean - 11, foot_y - 31 + bob),
                    (cx + lean, foot_y - 36 + bob),
                    (cx + lean + 11, foot_y - 31 + bob),
                ],
                7,
            );
            fill_polygon(
                canvas,
                &[
                    (cx + lean - 9, foot_y - 31 + bob),
                    (cx + lean, foot_y - 35 + bob),
                    (cx + lean + 9, foot_y - 31 + bob),
                ],
                9,
            );
            draw_line(
                canvas,
                cx + lean - 9,
                foot_y - 31 + bob,
                cx + lean + 9,
                foot_y - 31 + bob,
                10,
            );
            let ang = -0.3 + t * TAU;
            let bx = cx + lean + (ang.cos() * 14.0).round() as i32;
            let by = foot_y - 22 + bob + (ang.sin() * 6.0).round() as i32;
            draw_line(canvas, cx + lean + 2, foot_y - 21 + bob, bx, by, 14);
            canvas.set_pixel(bx, by, 11);
        }
        ActorKind::RoninDancer => {
            // Fallback rest pose if called without a recipe context
            draw_actor(canvas, ActorKind::Ronin, cx, foot_y, t);
        }
        ActorKind::ChronoMage => {
            let bob = ((t * TAU).sin() * 1.5).round() as i32;
            fill_rect(canvas, cx - 7, foot_y - 1, 14, 2, 1);
            fill_polygon(
                canvas,
                &[
                    (cx - 4, foot_y - 20 + bob),
                    (cx + 4, foot_y - 20 + bob),
                    (cx + 7, foot_y - 3 + bob),
                    (cx - 7, foot_y - 3 + bob),
                ],
                7,
            );
            fill_polygon(
                canvas,
                &[
                    (cx - 3, foot_y - 19 + bob),
                    (cx + 3, foot_y - 19 + bob),
                    (cx + 5, foot_y - 4 + bob),
                    (cx - 5, foot_y - 4 + bob),
                ],
                8,
            );
            fill_circle(canvas, cx, foot_y - 24 + bob, 4, 7);
            canvas.set_pixel(cx - 1, foot_y - 24 + bob, 31);
            canvas.set_pixel(cx + 1, foot_y - 24 + bob, 31);
            draw_line(
                canvas,
                cx - 4,
                foot_y - 20 + bob,
                cx + 4,
                foot_y - 20 + bob,
                10,
            );
        }
    }
}

// ===========================================================================
// Full Frame Renderer (Depth-Ordered Lighting + Split Back/Front Planes)
// ===========================================================================

pub fn render_recipe_frame_split(
    recipe: &VfxRecipe,
    bg_base: &IndexedCanvas,
    pal: &Palette,
    sp_pal: &Palette,
    luts: &PaletteLuts,
    fi: usize,
) -> Result<SplitFrame, String> {
    let (w, h, bar, floor_y) = (recipe.width, recipe.height, recipe.bar, recipe.floor_y);
    let t = fi as f32 / recipe.frame_count.max(1) as f32;
    let mut bg_lit = bg_base.clone();

    let light_env = if recipe.id == "void_blackhole" || recipe.id == "tempest_chain" {
        0.72
    } else {
        (1.0 - ((t - recipe.light.peak_time).abs() * 2.6).min(1.0))
            .max(0.0)
            .powf(1.25)
    };
    if light_env > 0.05 {
        let light_subset = match recipe.light.reflection_col {
            18 | 43 => vec![1, 2, 3, 4, 17, 18, 41, 49],
            26 => vec![1, 2, 3, 4, 25, 26, 27],
            34 => vec![1, 2, 3, 4, 33, 34, 35],
            57 => vec![1, 2, 3, 4, 56, 57, 58],
            _ => vec![1, 2, 3, 4, 49, 50],
        };
        let lp = PointLightSpec {
            x: recipe.light.center[0],
            y: recipe.light.center[1],
            radius: recipe.light.radius.min(72.0),
            color: format!(
                "#{:02x}{:02x}{:02x}",
                recipe.light.color[0], recipe.light.color[1], recipe.light.color[2]
            ),
            intensity: (recipe.light.intensity * light_env).min(0.42),
            falloff: 1.85,
            blend: LightBlendMode::Additive,
            matrix: OrderedMatrix::Bayer4x4,
            orbit_radius: 0.0,
            orbit_phase_offset: 0.0,
            orbit_cycles: 1.0,
            pulse_amp: 0.0,
            pulse_cycles: 1.0,
            cast_shadows: false,
            occluder_indices: vec![],
            soft_radius: 0.0,
            occluder_front_lit: 0.25,
            exclude_indices: vec![0, 14, 15],
            palette_subset: light_subset,
        };
        apply_point_light(&mut bg_lit, &lp, None, t)?;
        let rx = recipe.light.center[0].round() as i32;
        for y in (floor_y + 2)..(floor_y + 18) {
            if y >= h as i32 - bar {
                continue;
            }
            let dist_y = (y - floor_y) as f32;
            let hw = ((1.0 - dist_y / 18.0) * 32.0 * light_env).round() as i32;
            let shimmer = ((y as f32 * 0.7 + t * TAU * 2.0).sin() * 2.0).round() as i32;
            for x in (rx - hw + shimmer)..=(rx + hw + shimmer) {
                if x >= 0 && x < w as i32 && bayer8(x, y) < light_env * (1.0 - dist_y / 19.0) * 0.40
                {
                    let cur = bg_lit.get_pixel(x, y).unwrap_or(1);
                    if cur <= 4 {
                        bg_lit.set_pixel(x, y, recipe.light.reflection_col);
                    }
                }
            }
        }
    }

    let mut frame = bg_lit.clone();
    let mut back_buf = IndexedCanvas::new(w, h, sp_pal.clone(), 0)?;
    let mut front_buf = IndexedCanvas::new(w, h, sp_pal.clone(), 0)?;

    // 1. Back pass (behind actor!)
    for layer in &recipe.layers {
        let snap = if matches!(layer.kind, LayerKind::DistortionRing { .. }) {
            Some(&frame)
        } else {
            None
        };
        let lc = render_layer(layer, recipe, t, sp_pal, Some(true), snap)?;
        composite_layer(&mut frame, &lc, layer.blend, luts, Some(&bg_lit));
        if !matches!(layer.kind, LayerKind::DistortionRing { .. }) {
            let eff_mode = match layer.blend {
                BlendMode::HueLockedAdd(_) => BlendMode::Opaque,
                other => other,
            };
            composite_layer(&mut back_buf, &lc, eff_mode, luts, None);
        }
    }

    // 2. Actor silhouette sandwiched cleanly between Back & Front planes
    if !matches!(recipe.actor, ActorKind::None) {
        let cx = recipe.trajectories[0].center[0].round() as i32;
        let foot_y = match recipe.actor {
            ActorKind::Ronin | ActorKind::RoninDancer => {
                (recipe.trajectories[0].center[1] + 22.0).round() as i32
            }
            ActorKind::ChronoMage => (recipe.trajectories[0].center[1] + 14.0).round() as i32,
            ActorKind::None => floor_y + 8,
        };
        let mut act = IndexedCanvas::new(w, h, sp_pal.clone(), 0)?;
        if matches!(recipe.actor, ActorKind::RoninDancer) {
            draw_ronin_dancer(&mut act, recipe, cx, foot_y, t);
        } else {
            draw_actor(&mut act, recipe.actor, cx, foot_y, t);
        }
        composite_layer(&mut frame, &act, BlendMode::Opaque, luts, None);
    }

    // 3. Front pass (in front of actor!)
    for layer in &recipe.layers {
        let snap = if matches!(layer.kind, LayerKind::DistortionRing { .. }) {
            Some(&frame)
        } else {
            None
        };
        let lc = render_layer(layer, recipe, t, sp_pal, Some(false), snap)?;
        composite_layer(&mut frame, &lc, layer.blend, luts, Some(&bg_lit));
        if !matches!(layer.kind, LayerKind::DistortionRing { .. }) {
            let eff_mode = match layer.blend {
                BlendMode::HueLockedAdd(_) => BlendMode::Opaque,
                other => other,
            };
            composite_layer(&mut front_buf, &lc, eff_mode, luts, None);
        }
    }

    // 4. Optional localized Chromatic Aberration
    if let (Some(roi), Some(pf)) = (recipe.ca_roi, recipe.ca_peak_frame) {
        if fi == pf {
            let ca = ChromaticAberration {
                offset_a: [-1, 0],
                offset_b: Some([1, 0]),
                tint_a: "#ff2a55".into(),
                tint_b: "#3cc2de".into(),
                radial_center: Some(recipe.trajectories[0].center),
                mix: 0.45,
                edge_only: true,
                threshold: 0.24,
                pulse_amp: 0.0,
                pulse_cycles: 1.0,
                matrix: OrderedMatrix::None,
                only_on: Some(vec![11, 12, 22, 23, 24, 31, 32, 39, 40]),
                palette_subset: vec![],
                region: Some(roi),
            };
            ca.apply(&mut frame, t)?;
        }
    }

    // 5. Subtle localized bloom on pure white core (idx 11)
    if recipe.bloom_strength > 0.01 {
        apply_emissive_bloom(
            &mut frame,
            &[11],
            2,
            0.22 * recipe.bloom_strength,
            None,
            OrderedMatrix::Bayer4x4,
        )?;
    }

    // 6. Clean letterbox bars
    fill_rect(&mut frame, 0, 0, w as i32, bar, 0);
    fill_rect(&mut frame, 0, h as i32 - bar, w as i32, bar, 0);
    fill_rect(&mut back_buf, 0, 0, w as i32, bar, 0);
    fill_rect(&mut back_buf, 0, h as i32 - bar, w as i32, bar, 0);
    fill_rect(&mut front_buf, 0, 0, w as i32, bar, 0);
    fill_rect(&mut front_buf, 0, h as i32 - bar, w as i32, bar, 0);

    let mut composed = IndexedCanvas::new(w, h, pal.clone(), 0)?;
    composed.pixels_mut().copy_from_slice(frame.pixels());
    composed.validate_palette_lock()?;
    back_buf.validate_palette_lock()?;
    front_buf.validate_palette_lock()?;

    Ok(SplitFrame {
        composed,
        back: back_buf,
        front: front_buf,
    })
}

fn shift_canvas_region(src: &IndexedCanvas, dx: i32, dy: i32, bar: i32, fill: u8) -> IndexedCanvas {
    let mut out = src.clone();
    let (w, h) = (src.width() as i32, src.height() as i32);
    for y in bar..(h - bar) {
        for x in 0..w {
            let sx = x - dx;
            let sy = y - dy;
            let p = if sx >= 0 && sx < w && sy >= bar && sy < h - bar {
                src.get_pixel(sx, sy).unwrap_or(fill)
            } else {
                fill
            };
            out.set_pixel(x, y, p);
        }
    }
    fill_rect(&mut out, 0, 0, w, bar, 0);
    fill_rect(&mut out, 0, h - bar, w, bar, 0);
    out
}

/// Apply a crisp localized anime impact flash (bounded area so GIF `delta_max` stays <= ~45%!).
fn apply_impact_flash(
    canvas: &mut IndexedCanvas,
    cx: f32,
    cy: f32,
    flash_col: u8,
    accent_col: u8,
    bar: i32,
    tick: usize,
) {
    let (w, h) = (canvas.width() as i32, canvas.height() as i32);
    let strong = tick == 0;
    // 1. Flash hot midtones & bright slash pixels inside a wide central horizontal/diagonal band
    let hw = if strong { 15.0 } else { 8.0 };
    for y in bar..(h - bar) {
        for x in 0..w {
            let rx = x as f32 - cx;
            let ry = y as f32 - cy;
            // Diagonal impact band matching typical katana slash line
            let d_diag = (rx * 0.28 + ry * 0.96).abs();
            let d_rad = (rx * rx + (ry * 1.45) * (ry * 1.45)).sqrt();
            let p = canvas.get_pixel(x, y).unwrap_or(0);
            if strong && d_diag < hw * 0.55 && p >= 17 {
                // High-contrast silhouette & slash inversion flash!
                canvas.set_pixel(
                    x,
                    y,
                    if p >= 21 || d_diag < hw * 0.25 {
                        flash_col
                    } else {
                        accent_col
                    },
                );
            } else if d_rad < (if strong { 26.0 } else { 18.0 }) && p >= 17 {
                canvas.set_pixel(x, y, flash_col);
            } else if strong && d_rad < 38.0 && p <= 5 && bayer8(x, y) < (1.0 - d_rad / 38.0) * 0.55
            {
                canvas.set_pixel(x, y, accent_col);
            }
        }
    }
    // 2. Razor radial starburst rays radiating out of the impact point
    let rays = if strong { 12usize } else { 8usize };
    for k in 0..rays {
        let ang = k as f32 * TAU / rays as f32 + (tick as f32 * 0.24);
        let len = if k % 2 == 0 {
            if strong {
                54.0
            } else {
                36.0
            }
        } else if strong {
            30.0
        } else {
            20.0
        };
        let col = if k % 2 == 0 { flash_col } else { accent_col };
        let x1 = (cx + ang.cos() * len).round() as i32;
        let y1 = (cy + ang.sin() * len * 0.72).round() as i32;
        draw_line(canvas, cx.round() as i32, cy.round() as i32, x1, y1, col);
        if strong && k % 3 == 0 {
            draw_line(
                canvas,
                cx.round() as i32,
                cy.round() as i32 + 1,
                x1,
                y1 + 1,
                col,
            );
        }
    }
    // 3. Re-stamp clean letterbox bars
    fill_rect(canvas, 0, 0, w, bar, 0);
    fill_rect(canvas, 0, h - bar, w, bar, 0);
}

/// Render an entire [`VfxRecipe`] animation sequence, automatically inserting `impact` hitstop holds,
/// micro-shake, and localized anti-strobe impact flashes if configured.
pub fn render_recipe_sequence(
    recipe: &VfxRecipe,
    bg_base: &IndexedCanvas,
    pal: &Palette,
    sp_pal: &Palette,
    luts: &PaletteLuts,
) -> Result<Vec<SplitFrame>, String> {
    let mut out = Vec::with_capacity(
        recipe.frame_count + recipe.impact.as_ref().map_or(0, |i| i.hitstop_hold_frames),
    );
    let impact_cx = recipe
        .trajectories
        .last()
        .map_or(recipe.width as f32 * 0.5, |t| t.center[0]);
    let impact_cy = recipe
        .trajectories
        .last()
        .map_or(recipe.height as f32 * 0.5, |t| t.center[1]);

    for fi in 0..recipe.frame_count {
        let sf = render_recipe_frame_split(recipe, bg_base, pal, sp_pal, luts, fi)?;
        if let Some(imp) = &recipe.impact {
            if fi == imp.hitstop_frame {
                let total_ticks = 1 + imp.hitstop_hold_frames;
                let shakes: [(i32, i32); 4] = [
                    (imp.shake_px, -imp.shake_px / 2),
                    (-imp.shake_px, imp.shake_px / 2),
                    (imp.shake_px.signum(), 0),
                    (0, 0),
                ];
                for tick in 0..total_ticks {
                    let (sx, sy) = shakes[tick.min(shakes.len() - 1)];
                    let mut c = shift_canvas_region(&sf.composed, sx, sy, recipe.bar, 1);
                    let b = shift_canvas_region(&sf.back, sx, sy, recipe.bar, 0);
                    let mut f = shift_canvas_region(&sf.front, sx, sy, recipe.bar, 0);
                    if tick < imp.flash_frames {
                        apply_impact_flash(
                            &mut c,
                            impact_cx + sx as f32,
                            impact_cy + sy as f32,
                            imp.flash_col,
                            imp.accent_col,
                            recipe.bar,
                            tick,
                        );
                        apply_impact_flash(
                            &mut f,
                            impact_cx + sx as f32,
                            impact_cy + sy as f32,
                            imp.flash_col,
                            imp.accent_col,
                            recipe.bar,
                            tick,
                        );
                    }
                    c.validate_palette_lock()?;
                    f.validate_palette_lock()?;
                    out.push(SplitFrame {
                        composed: c,
                        back: b,
                        front: f,
                    });
                }
                continue;
            }
        }
        out.push(sf);
    }
    Ok(out)
}

/// Typed manifest metadata for exporting 2.5D split (`back` / `front`) sprite sheets to Godot 4.
#[derive(Clone, Debug, Serialize, Deserialize)]
pub struct GodotSplitManifest {
    pub id: String,
    pub frame_width: u32,
    pub frame_height: u32,
    pub frame_count: usize,
    pub cols: u32,
    pub rows: u32,
    pub fps: u32,
    pub pivot: [f32; 2],
    pub depth_split: bool,
    pub back_sheet: String,
    pub front_sheet: String,
    pub transparent_index: u8,
    pub max_colors: usize,
    pub palette_hex: Vec<String>,
}

/// Export Godot-ready 2.5D split transparent indexed sprite sheets (`back` / `front`) and return
/// a serializable [`GodotSplitManifest`].
pub fn export_godot_split_sheets(
    recipe: &VfxRecipe,
    frames: &[SplitFrame],
    sp_pal: &Palette,
    cols: u32,
    out_dir: impl AsRef<std::path::Path>,
) -> Result<GodotSplitManifest, String> {
    validate_recipe(recipe)?;
    if cols == 0 || frames.is_empty() {
        return Err("Godot export requires at least one frame and one column".into());
    }
    let dir = out_dir.as_ref();
    std::fs::create_dir_all(dir).map_err(|e| e.to_string())?;
    let (w, h) = (recipe.width, recipe.height);
    let rows = (frames.len() as u32).div_ceil(cols);
    let mut back_sheet = IndexedCanvas::new(w * cols, h * rows, sp_pal.clone(), 0)?;
    let mut front_sheet = IndexedCanvas::new(w * cols, h * rows, sp_pal.clone(), 0)?;

    for (i, sf) in frames.iter().enumerate() {
        let (ox, oy) = ((i as u32 % cols) * w, (i as u32 / cols) * h);
        for y in 0..h as i32 {
            for x in 0..w as i32 {
                if let Some(p) = sf.back.get_pixel(x, y) {
                    if p != 0 {
                        back_sheet.set_pixel(ox as i32 + x, oy as i32 + y, p);
                    }
                }
                if let Some(p) = sf.front.get_pixel(x, y) {
                    if p != 0 {
                        front_sheet.set_pixel(ox as i32 + x, oy as i32 + y, p);
                    }
                }
            }
        }
    }

    let back_name = format!("{}_back_sheet.png", recipe.id);
    let front_name = format!("{}_front_sheet.png", recipe.id);
    save_indexed_png(&back_sheet, dir.join(&back_name))?;
    save_indexed_png(&front_sheet, dir.join(&front_name))?;

    let palette_hex: Vec<String> = sp_pal
        .colors()
        .iter()
        .map(|c| {
            if c.a == 0 {
                "transparent".into()
            } else {
                format!("#{:02x}{:02x}{:02x}", c.r, c.g, c.b)
            }
        })
        .collect();
    Ok(GodotSplitManifest {
        id: recipe.id.clone(),
        frame_width: w,
        frame_height: h,
        frame_count: frames.len(),
        cols,
        rows,
        fps: 20,
        pivot: recipe.trajectories[0].center,
        depth_split: recipe.trajectories[0].depth_split,
        back_sheet: back_name,
        front_sheet: front_name,
        transparent_index: 0,
        max_colors: DEFAULT_MAX_COLORS,
        palette_hex,
    })
}

// ===========================================================================
// Unit Tests
// ===========================================================================

#[cfg(test)]
mod tests {
    use super::*;

    fn sample_recipe() -> VfxRecipe {
        VfxRecipe {
            id: "test_slash".into(),
            short: "test".into(),
            label: "Test".into(),
            subtitle: "Unit test".into(),
            width: 96,
            height: 64,
            bar: 4,
            floor_y: 44,
            stage_variant: 0,
            with_moon: false,
            actor: ActorKind::Ronin,
            peak_frame: 2,
            frame_count: 6,
            trajectories: vec![TrajectorySpec {
                center: [48.0, 32.0],
                ellipse_scale: [1.0, 0.45],
                tilt_rad: -0.1,
                start_angle: -0.5,
                arc_sweep: TAU,
                clockwise: true,
                swing_duration: 0.4,
                simultaneous: false,
                depth_split: true,
            }],
            light: LightCue {
                color: [240, 100, 60],
                radius: 40.0,
                intensity: 0.35,
                peak_time: 0.4,
                center: [48.0, 32.0],
                reflection_col: 18,
            },
            ca_roi: None,
            ca_peak_frame: None,
            bloom_strength: 1.0,
            impact: None,
            layers: vec![
                LayerSpec {
                    id: "band".into(),
                    label: "Band".into(),
                    traj_index: 0,
                    profile: ArcProfile {
                        radius: 26.0,
                        bulge_amp: 2.0,
                        ..Default::default()
                    },
                    taper: TaperSpec::AsymmetricPower {
                        w_max: 8.0,
                        p_tail: 2.2,
                        p_head: 0.9,
                    },
                    delay: 0.0,
                    lifetime: 0.5,
                    easing: Easing::EaseInQuad,
                    ramp: vec![19, 21, 23, 11],
                    blend: BlendMode::Opaque,
                    depth: DepthMode::Both,
                    seed: 7,
                    kind: LayerKind::PolarBand {
                        radial_shift: 0.0,
                        warp_amp: 0.0,
                        warp_freq_u: 4.0,
                        warp_scroll: 1.0,
                        dissolve_start: 0.8,
                        dissolve_freq: 8.0,
                        core_bias: 0.8,
                        scanline_step: None,
                    },
                },
                LayerSpec {
                    id: "cut".into(),
                    label: "Cut".into(),
                    traj_index: 0,
                    profile: ArcProfile {
                        radius: 26.0,
                        bulge_amp: 2.0,
                        ..Default::default()
                    },
                    taper: TaperSpec::AsymmetricPower {
                        w_max: 6.0,
                        p_tail: 2.2,
                        p_head: 0.9,
                    },
                    delay: 0.0,
                    lifetime: 0.5,
                    easing: Easing::EaseInQuad,
                    ramp: vec![1],
                    blend: BlendMode::MaskErase,
                    depth: DepthMode::Both,
                    seed: 13,
                    kind: LayerKind::MaskCutoutArc {
                        radial_shift: -1.0,
                        groove_count: 2,
                        groove_duty: 0.35,
                        freq_u: 3.0,
                    },
                },
                LayerSpec {
                    id: "dist".into(),
                    label: "Distort".into(),
                    traj_index: 0,
                    profile: ArcProfile::default(),
                    taper: TaperSpec::Uniform { w: 1.0 },
                    delay: 0.0,
                    lifetime: 0.8,
                    easing: Easing::EaseOutCubic,
                    ramp: vec![31],
                    blend: BlendMode::Opaque,
                    depth: DepthMode::Front,
                    seed: 19,
                    kind: LayerKind::DistortionRing {
                        r_start: 6.0,
                        r_end: 28.0,
                        thickness: 4.0,
                        shift_px: 2,
                        tangent_twist: 0.2,
                        crest_col: Some(32),
                    },
                },
                LayerSpec {
                    id: "bolt".into(),
                    label: "Bolt".into(),
                    traj_index: 0,
                    profile: ArcProfile {
                        radius: 24.0,
                        u_start: 0.0,
                        u_end: 0.6,
                        ..Default::default()
                    },
                    taper: TaperSpec::Uniform { w: 1.0 },
                    delay: 0.0,
                    lifetime: 0.9,
                    easing: Easing::Linear,
                    ramp: vec![29, 30, 31],
                    blend: BlendMode::Opaque,
                    depth: DepthMode::Front,
                    seed: 29,
                    kind: LayerKind::LightningArc {
                        bolts: 1,
                        jitter_px: 2.5,
                        segments: 4,
                        branch_prob: 0.5,
                        reseed_hz: 10.0,
                        core_col: 11,
                    },
                },
                LayerSpec {
                    id: "petals".into(),
                    label: "Petals".into(),
                    traj_index: 0,
                    profile: ArcProfile {
                        radius: 24.0,
                        ..Default::default()
                    },
                    taper: TaperSpec::Uniform { w: 1.0 },
                    delay: 0.0,
                    lifetime: 1.0,
                    easing: Easing::Linear,
                    ramp: vec![21, 39, 12],
                    blend: BlendMode::Opaque,
                    depth: DepthMode::Front,
                    seed: 37,
                    kind: LayerKind::PetalScatter {
                        shape: PetalShape::PlumBlossom,
                        count: 6,
                        drift_xy: [6.0, -4.0],
                        size_min: 1.5,
                        size_max: 2.8,
                        life: 0.5,
                        line_from: None,
                        line_to: None,
                        core_col: Some(46),
                    },
                },
                LayerSpec {
                    id: "cutin".into(),
                    label: "Cutin".into(),
                    traj_index: 0,
                    profile: ArcProfile::default(),
                    taper: TaperSpec::Uniform { w: 1.0 },
                    delay: 0.1,
                    lifetime: 0.4,
                    easing: Easing::SpikeDecay,
                    ramp: vec![18, 20, 22],
                    blend: BlendMode::Opaque,
                    depth: DepthMode::Front,
                    seed: 43,
                    kind: LayerKind::CutinBand {
                        p0: [0.0, 44.0],
                        p1: [96.0, 18.0],
                        half_width: 5.0,
                        slit_col: 1,
                        core_col: 11,
                        glint_pos: Some([48.0, 31.0]),
                        glint_col: Some(31),
                    },
                },
            ],
        }
    }

    #[test]
    fn recipe_id_is_a_single_filename_stem() {
        let mut recipe = sample_recipe();
        for id in ["", ".", "..", "../outside", r"dir\name", "D:output"] {
            recipe.id = id.into();
            assert!(validate_recipe(&recipe).is_err(), "{id}");
        }
        recipe.id = "염무_8-hit".into();
        validate_recipe(&recipe).unwrap();
    }

    #[test]
    fn recipe_roundtrip_and_split_render_lock_palette() {
        let r = sample_recipe();
        validate_recipe(&r).unwrap();
        let s = serde_json::to_string(&r).unwrap();
        let back: VfxRecipe = serde_json::from_str(&s).unwrap();
        validate_recipe(&back).unwrap();

        let pal = make_pal64("test64", &PAL_CRIMSON_INK, None).unwrap();
        let sp_pal = make_pal64("test_sp64", &PAL_CRIMSON_INK, Some(0)).unwrap();
        let luts = PaletteLuts::build(&pal);
        let (bg, _) = build_studio_bg(&pal, 0, r.width, r.height, r.bar, r.floor_y, false).unwrap();

        let sf = render_recipe_frame_split(&back, &bg, &pal, &sp_pal, &luts, 2).unwrap();
        assert!(sf.composed.validate_palette_lock().is_ok());
        assert!(sf.back.pixels().iter().any(|&p| p != 0));
        assert!(sf.front.pixels().iter().any(|&p| p != 0));
    }

    #[test]
    fn ronin_dancer_rig_tracks_active_slash_pose() {
        let mut r = sample_recipe();
        r.actor = ActorKind::RoninDancer;
        r.layers[0].id = "h1_body".into();
        let sp_pal = make_pal64("rd_sp64", &PAL_CRIMSON_INK, Some(0)).unwrap();
        let mut a = IndexedCanvas::new(r.width, r.height, sp_pal.clone(), 0).unwrap();
        let mut b = IndexedCanvas::new(r.width, r.height, sp_pal, 0).unwrap();
        draw_ronin_dancer(&mut a, &r, 48, 54, 0.08);
        draw_ronin_dancer(&mut b, &r, 48, 54, 0.28);
        assert!(a.validate_palette_lock().is_ok());
        assert!(b.validate_palette_lock().is_ok());
        assert_ne!(
            a.pixels(),
            b.pixels(),
            "dancer rig must articulate along the slash arc"
        );
    }

    #[test]
    fn actor_ghost_and_impact_hitstop_work_deterministically() {
        let mut r = sample_recipe();
        r.actor = ActorKind::RoninDancer;
        r.impact = Some(ImpactSpec {
            hitstop_frame: 2,
            hitstop_hold_frames: 3,
            flash_frames: 2,
            flash_col: 11,
            accent_col: 24,
            shake_px: 2,
        });
        r.layers.push(LayerSpec {
            id: "ghost_1".into(),
            label: "Ghost".into(),
            traj_index: 0,
            profile: ArcProfile::default(),
            taper: TaperSpec::Uniform { w: 1.0 },
            delay: 0.0,
            lifetime: 0.8,
            easing: Easing::Linear,
            ramp: vec![30, 31],
            blend: BlendMode::Opaque,
            depth: DepthMode::Back,
            seed: 91,
            kind: LayerKind::ActorGhost {
                time_offset: -0.05,
                dash_offset_xy: [-12.0, 0.0],
                tint_index: Some(29),
                scanline_step: Some(2),
                use_bayer: true,
            },
        });
        validate_recipe(&r).unwrap();
        let pal = make_pal64("ih64", &PAL_CRIMSON_INK, None).unwrap();
        let sp_pal = make_pal64("ih_sp64", &PAL_CRIMSON_INK, Some(0)).unwrap();
        let luts = PaletteLuts::build(&pal);
        let (bg, _) = build_studio_bg(&pal, 0, r.width, r.height, r.bar, r.floor_y, false).unwrap();

        let ghost_c = render_layer(
            r.layers.last().unwrap(),
            &r,
            0.25,
            &sp_pal,
            Some(true),
            None,
        )
        .unwrap();
        assert!(ghost_c.pixels().iter().any(|&p| p == 29));

        let seq = render_recipe_sequence(&r, &bg, &pal, &sp_pal, &luts).unwrap();
        assert_eq!(seq.len(), r.frame_count + 3);
        assert!(seq[2].composed.pixels().iter().any(|&p| p == 11));
        assert!(seq
            .iter()
            .all(|sf| sf.composed.validate_palette_lock().is_ok()));
    }

    #[test]
    fn scorch_crater_renders_on_floor_and_locks_palette() {
        let mut r = sample_recipe();
        r.floor_y = 36;
        r.layers.push(LayerSpec {
            id: "crater".into(),
            label: "Crater".into(),
            traj_index: 0,
            profile: ArcProfile {
                offset_xy: [0.0, 12.0],
                override_scale: Some([1.0, 0.34]),
                ..Default::default()
            },
            taper: TaperSpec::Uniform { w: 1.0 },
            delay: 0.0,
            lifetime: 0.9,
            easing: Easing::Linear,
            ramp: vec![49, 50, 51, 52],
            blend: BlendMode::Opaque,
            depth: DepthMode::Back,
            seed: 55,
            kind: LayerKind::ScorchCrater {
                radius: 14.0,
                ember_col: 22,
                soot_col: 49,
                cracks: 5,
                ember_fade_end: 0.55,
            },
        });
        let sp_pal = make_pal64("sc_sp64", &PAL_CRIMSON_INK, Some(0)).unwrap();
        let c = render_layer(
            r.layers.last().unwrap(),
            &r,
            0.12,
            &sp_pal,
            Some(true),
            None,
        )
        .unwrap();
        assert!(c.validate_palette_lock().is_ok());
        assert!(c.pixels().iter().any(|&p| p == 49));
        assert!(c.pixels().iter().any(|&p| p == 22));
    }

    #[test]
    fn helix_ribbon_goes_round_the_actor() {
        let mut recipe = sample_recipe();
        let mut traj = recipe.trajectories[0];
        traj.depth_split = true;
        recipe.trajectories = vec![traj];
        let mut layer = recipe.layers[0].clone();
        layer.traj_index = 0;
        layer.delay = 0.0;
        layer.lifetime = 1.0;
        layer.depth = DepthMode::Both;
        layer.taper = TaperSpec::Uniform { w: 3.0 };
        layer.ramp = vec![17, 18, 19, 11];
        layer.kind = LayerKind::HelixRibbon {
            tail: [8.0, 32.0],
            head: [84.0, 32.0],
            radii: [10.0, 18.0, 22.0],
            lean: 0.15,
            strands: 2,
            wraps: 1.5,
            spin: vec![[0.0, 0.0], [0.8, 4.0 * TAU]],
            phase: 0.0,
            release: 0.8,
            fray: 0.4,
            tear: 0.0,
            reach: 1.0,
            far_dim: 0.4,
        };
        recipe.layers = vec![layer];
        validate_recipe(&recipe).unwrap();
        let pal = make_pal64("sp", &PAL_SOLSTICE_JADE, Some(0)).unwrap();
        let count = |t: f32, back: bool| {
            let c = render_layer(&recipe.layers[0], &recipe, t, &pal, Some(back), None).unwrap();
            c.pixels().iter().filter(|&&p| p != 0).count()
        };
        assert!(count(0.0, false) + count(0.0, true) <= 40); // Nothing is laid down before it turns.
        let (near, far) = (count(0.6, false), count(0.6, true));
        assert!(near > 200 && far > 200, "near {near}, far {far}"); // Both walls.
        assert!(count(0.95, false) < count(0.6, false) / 2); // It wears away once let go.
    }

    #[test]
    fn distortion_and_mask_erase_behave_deterministically() {
        let r = sample_recipe();
        let pal = make_pal64("d64", &PAL_CRIMSON_INK, None).unwrap();
        let sp_pal = make_pal64("d_sp64", &PAL_CRIMSON_INK, Some(0)).unwrap();
        let luts = PaletteLuts::build(&pal);
        let (bg, _) = build_studio_bg(&pal, 0, r.width, r.height, r.bar, r.floor_y, false).unwrap();

        let dist_canvas =
            render_layer(&r.layers[2], &r, 0.35, &sp_pal, Some(false), Some(&bg)).unwrap();
        assert!(dist_canvas.pixels().iter().any(|&p| p != 0));

        // Verify MaskErase restores intact background pixels
        let mut dst = bg.clone();
        fill_rect(&mut dst, 0, 10, 96, 40, 22);
        let mask = render_layer(&r.layers[1], &r, 0.35, &sp_pal, None, None).unwrap();
        let erased_count = mask.pixels().iter().filter(|&&p| p != 0).count();
        assert!(erased_count > 0);
        composite_layer(&mut dst, &mask, BlendMode::MaskErase, &luts, Some(&bg));
        for i in 0..mask.pixels().len() {
            if mask.pixels()[i] != 0 {
                assert_eq!(dst.pixels()[i], bg.pixels()[i]);
            }
        }
    }

    #[test]
    fn bezier_sdf_flare_and_ink_core_lock_palette() {
        let mut r = sample_recipe();
        r.width = 128;
        r.height = 72;
        r.bar = 4;
        r.floor_y = 52;
        r.layers = vec![
            LayerSpec {
                id: "bz".into(),
                label: "Bezier".into(),
                traj_index: 0,
                profile: ArcProfile::default(),
                taper: TaperSpec::AsymmetricPower {
                    w_max: 16.0,
                    p_tail: 1.8,
                    p_head: 0.7,
                },
                delay: 0.0,
                lifetime: 0.5,
                easing: Easing::EaseInQuad,
                ramp: vec![26, 28, 30, 32, 11],
                blend: BlendMode::Opaque,
                depth: DepthMode::Front,
                seed: 101,
                kind: LayerKind::BezierSdfRibbon {
                    p0: [12.0, 56.0],
                    p1: [40.0, 14.0],
                    p2: [88.0, 62.0],
                    p3: [116.0, 20.0],
                    swing_duration: 0.2,
                    freq_u: 1.5,
                    freq_v: 4.0,
                    streak_harmonics: 0.5,
                    groove_count: 2,
                    groove_duty: 0.2,
                    dissolve_start: 0.6,
                    edge_sigma: 1.2,
                    ink_outline: true,
                },
            },
            LayerSpec {
                id: "fl".into(),
                label: "Flare".into(),
                traj_index: 0,
                profile: ArcProfile::default(),
                taper: TaperSpec::Uniform { w: 1.0 },
                delay: 0.05,
                lifetime: 0.4,
                easing: Easing::SpikeDecay,
                ramp: vec![28, 30, 32, 11],
                blend: BlendMode::HueLockedAdd(HueId::Secondary),
                depth: DepthMode::Front,
                seed: 202,
                kind: LayerKind::AnamorphicFlare {
                    center: [64.0, 36.0],
                    span_x: 48.0,
                    star_r: 12.0,
                    diag_scale: 0.65,
                    core_col: 11,
                    diag_col: Some(46),
                },
            },
            LayerSpec {
                id: "ink".into(),
                label: "InkCore".into(),
                traj_index: 0,
                profile: ArcProfile::default(),
                taper: TaperSpec::Uniform { w: 1.0 },
                delay: 0.08,
                lifetime: 0.2,
                easing: Easing::SpikeDecay,
                ramp: vec![1, 11],
                blend: BlendMode::Opaque,
                depth: DepthMode::Front,
                seed: 303,
                kind: LayerKind::BlackInkCore {
                    center: [64.0, 36.0],
                    r_outer: 14.0,
                    r_inner: 8.0,
                    arms: 8,
                    ink_col: 1,
                    flash_col: 11,
                    rot_speed: 0.2,
                },
            },
        ];
        validate_recipe(&r).unwrap();
        let pal = make_pal64("bz64", &PAL_CHRONOS_AZURE, None).unwrap();
        let sp_pal = make_pal64("bz_sp64", &PAL_CHRONOS_AZURE, Some(0)).unwrap();
        let luts = PaletteLuts::build(&pal);
        let (bg, _) = build_studio_bg(&pal, 0, r.width, r.height, r.bar, r.floor_y, false).unwrap();
        let seq = render_recipe_sequence(&r, &bg, &pal, &sp_pal, &luts).unwrap();
        assert!(seq
            .iter()
            .all(|sf| sf.composed.validate_palette_lock().is_ok()));
        let bz_c = render_layer(&r.layers[0], &r, 0.22, &sp_pal, Some(false), None).unwrap();
        let fl_c = render_layer(&r.layers[1], &r, 0.14, &sp_pal, Some(false), None).unwrap();
        let ik_c = render_layer(&r.layers[2], &r, 0.11, &sp_pal, Some(false), None).unwrap();
        assert!(bz_c.pixels().iter().any(|&p| p != 0));
        assert!(fl_c.pixels().iter().any(|&p| p == 11));
        assert!(ik_c.pixels().iter().any(|&p| p == 1));
    }
}
