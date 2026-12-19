use clap::ValueEnum;
use dotforge_core::color::Rgba8;
use dotforge_core::dither::OrderedMatrix;
use dotforge_core::export::{save_indexed_png, save_layer_png, save_upscaled_png};
use dotforge_core::lighting::{apply_ambient_darken, apply_point_light, PointLightSpec};
use dotforge_core::outline::{apply_outline, remove_orphans, Connectivity, OutlineStyle};
use dotforge_core::quantize::{
    extract_palette_oklab, map_rgba_to_indexed, PaletteSampleSource, RgbaImage,
};
use dotforge_core::validate::{validate_canvas, PixelArtReport};
use dotforge_core::{IndexedCanvas, Palette};
use serde::{Deserialize, Serialize};
use serde_json::json;
use std::fs;
use std::path::{Path, PathBuf};
mod interaction;

#[derive(Debug, Clone, Copy, ValueEnum, PartialEq, Eq)]
pub enum CycleStage {
    /// Run all stages: palette -> pixelize -> compose + QC report.
    All,
    /// Extract shared weighted Oklab palette and export swatch preview.
    Palette,
    /// Downsample and quantize background/characters into separated layers and QC close-ups.
    Pixelize,
    /// Composite layers (+ optional lighting) and run per-layer + composite validation.
    Compose,
}

#[derive(Debug, Deserialize)]
pub struct CycleManifest {
    pub name: String,
    pub width: u32,
    pub height: u32,
    #[serde(default = "default_max_colors")]
    pub max_colors: usize,
    #[serde(default = "default_true")]
    pub reserve_transparent: bool,
    #[serde(default)]
    pub reserved_colors: Vec<String>,
    #[serde(default)]
    pub background: Option<BackgroundSpec>,
    #[serde(default)]
    pub characters: Vec<CharacterSpec>,
    #[serde(default)]
    pub lighting: Option<LightingSpec>,
}

#[derive(Debug, Deserialize)]
pub struct BackgroundSpec {
    pub source: PathBuf,
    #[serde(default = "default_vertical_bias")]
    pub vertical_bias: f32,
    #[serde(default = "default_one")]
    pub palette_weight: f32,
    #[serde(default = "default_bayer4x4")]
    pub dither_matrix: String,
    #[serde(default = "default_bg_dither")]
    pub dither_strength: f32,
    #[serde(default)]
    pub preserve_dark_lines: bool,
    #[serde(default)]
    pub remove_orphans: bool,
}

#[derive(Debug, Deserialize)]
pub struct CharacterSpec {
    pub name: String,
    pub source: PathBuf,
    #[serde(default)]
    pub chroma_key: ChromaKeySpec,
    #[serde(default = "default_true")]
    pub trim: bool,
    pub target_width: u32,
    pub target_height: u32,
    /// Anchor position on the composite canvas (bottom-center of the sprite).
    pub anchor_x: i32,
    pub anchor_y: i32,
    #[serde(default = "default_char_weight")]
    pub palette_weight: f32,
    #[serde(default = "default_bayer4x4")]
    pub dither_matrix: String,
    #[serde(default = "default_char_dither")]
    pub dither_strength: f32,
    #[serde(default = "default_true")]
    pub preserve_dark_lines: bool,
    #[serde(default)]
    pub remove_orphans: bool,
    #[serde(default)]
    pub outline: Option<OutlineConfig>,
    pub interaction: Option<interaction::Interaction>,
}

#[derive(Debug, Deserialize)]
pub struct ChromaKeySpec {
    #[serde(default = "default_true")]
    pub enabled: bool,
    #[serde(default = "default_chroma_dist")]
    pub max_oklab_dist: f32,
    #[serde(default = "default_true")]
    pub despill_fringe: bool,
}

impl Default for ChromaKeySpec {
    fn default() -> Self {
        Self {
            enabled: true,
            max_oklab_dist: default_chroma_dist(),
            despill_fringe: true,
        }
    }
}

#[derive(Debug, Deserialize)]
pub struct OutlineConfig {
    #[serde(default = "default_outline_style")]
    pub style: String,
    #[serde(default)]
    pub color_index: u8,
}

#[derive(Debug, Deserialize)]
pub struct LightingSpec {
    #[serde(default = "default_ambient_tint")]
    pub ambient_tint: String,
    #[serde(default)]
    pub ambient_darken: f32,
    #[serde(default = "default_bayer4x4")]
    pub ambient_matrix: String,
    /// Rear lights applied ONLY to the background layer BEFORE compositing characters,
    /// preventing background sconces/windows from bleeding onto foreground actors.
    #[serde(default)]
    pub background_lights: Vec<PointLightSpec>,
    /// Foreground lights applied AFTER compositing characters.
    #[serde(default)]
    pub lights: Vec<PointLightSpec>,
}

#[derive(Debug, Serialize)]
struct CycleReport {
    name: String,
    stage: String,
    palette_colors: usize,
    max_colors: usize,
    transparent_index: Option<u8>,
    composite: PixelArtReport,
    layers: Vec<LayerReport>,
}

#[derive(Debug, Serialize)]
struct LayerReport {
    name: String,
    kind: String,
    report: PixelArtReport,
}

fn default_max_colors() -> usize {
    64
}
fn default_true() -> bool {
    true
}
fn default_one() -> f32 {
    1.0
}
fn default_vertical_bias() -> f32 {
    0.5
}
fn default_bg_dither() -> f32 {
    0.45
}
fn default_char_dither() -> f32 {
    0.22
}
fn default_char_weight() -> f32 {
    4.5
}
fn default_chroma_dist() -> f32 {
    0.24
}
fn default_bayer4x4() -> String {
    "bayer4x4".into()
}
fn default_outline_style() -> String {
    "none".into()
}
fn default_ambient_tint() -> String {
    "#0a0c18".into()
}

fn parse_matrix(s: &str) -> Result<OrderedMatrix, String> {
    match s.to_lowercase().as_str() {
        "none" => Ok(OrderedMatrix::None),
        "bayer2x2" => Ok(OrderedMatrix::Bayer2x2),
        "bayer4x4" => Ok(OrderedMatrix::Bayer4x4),
        "bayer8x8" => Ok(OrderedMatrix::Bayer8x8),
        "blue_noise" => Ok(OrderedMatrix::BlueNoise),
        "checkerboard" => Ok(OrderedMatrix::Checkerboard),
        "ign" => Ok(OrderedMatrix::Ign),
        other => Err(format!("unknown dither_matrix: {other}")),
    }
}

fn resolve_asset_path(base_dir: &Path, path: &Path) -> PathBuf {
    if path.is_absolute() || path.exists() {
        path.to_path_buf()
    } else {
        base_dir.join(path)
    }
}

fn prepare_background(
    spec: &BackgroundSpec,
    base_dir: &Path,
    w: u32,
    h: u32,
) -> Result<RgbaImage, String> {
    let path = resolve_asset_path(base_dir, &spec.source);
    let raw = RgbaImage::load_png(&path)?;
    let cropped = raw.crop_to_aspect(w, h, spec.vertical_bias);
    Ok(cropped.downsample_pixel_crisp(w, h, spec.preserve_dark_lines))
}

fn prepare_character(spec: &CharacterSpec, base_dir: &Path) -> Result<RgbaImage, String> {
    let path = resolve_asset_path(base_dir, &spec.source);
    let mut raw = RgbaImage::load_png(&path)?;
    if spec.chroma_key.enabled {
        raw.extract_chroma_key_exterior(
            spec.chroma_key.max_oklab_dist,
            spec.chroma_key.despill_fringe,
        );
    }
    let work = if spec.trim {
        raw.trim_transparent()
    } else {
        raw
    };
    Ok(work.downsample_pixel_crisp(
        spec.target_width,
        spec.target_height,
        spec.preserve_dark_lines,
    ))
}

fn save_palette_json(palette: &Palette, path: &Path) -> Result<(), String> {
    if let Some(parent) = path.parent() {
        if !parent.as_os_str().is_empty() {
            fs::create_dir_all(parent).map_err(|e| format!("mkdir {}: {e}", parent.display()))?;
        }
    }
    let text = serde_json::to_string_pretty(palette).map_err(|e| e.to_string())?;
    fs::write(path, text).map_err(|e| format!("write {}: {e}", path.display()))
}

fn load_palette_json(path: &Path) -> Result<Palette, String> {
    let text = fs::read_to_string(path).map_err(|e| format!("read {}: {e}", path.display()))?;
    let parsed: Palette = serde_json::from_str(&text).map_err(|e| format!("parse palette: {e}"))?;
    // Rebuild so `oklab_cache` (serde-skipped) is populated.
    let colors = parsed.colors().to_vec();
    Palette::new(
        parsed.name,
        colors,
        parsed.max_colors,
        parsed.transparent_index,
    )
}

fn save_palette_swatch(palette: &Palette, path: &Path, tile: u32) -> Result<(), String> {
    let cols = 8u32;
    let rows = ((palette.len() as u32) + cols - 1) / cols;
    let w = cols * tile;
    let h = rows.max(1) * tile;
    let bg = palette.transparent_index.unwrap_or(0);
    let mut canvas = IndexedCanvas::new(w, h, palette.clone(), bg)?;
    for idx in 0..palette.len() {
        let col = (idx as u32) % cols;
        let row = (idx as u32) / cols;
        for dy in 0..tile {
            for dx in 0..tile {
                canvas.set_pixel(
                    (col * tile + dx) as i32,
                    (row * tile + dy) as i32,
                    idx as u8,
                );
            }
        }
    }
    save_indexed_png(&canvas, path)
}

fn blit_sprite(dst: &mut IndexedCanvas, src: &IndexedCanvas, anchor_x: i32, anchor_y: i32) {
    let ti = src.palette().transparent_index;
    let ox = anchor_x - (src.width() as i32) / 2;
    let oy = anchor_y - (src.height() as i32);
    for y in 0..src.height() {
        for x in 0..src.width() {
            let idx = src.get_pixel(x as i32, y as i32).unwrap_or(0);
            if Some(idx) == ti {
                continue;
            }
            dst.set_pixel(ox + x as i32, oy + y as i32, idx);
        }
    }
}

fn build_or_load_palette(
    manifest: &CycleManifest,
    bg_img: Option<&RgbaImage>,
    char_imgs: &[(String, &RgbaImage, f32)],
    palette_path: &Path,
    lock_palette: bool,
) -> Result<Palette, String> {
    if lock_palette && palette_path.exists() {
        return load_palette_json(palette_path);
    }

    let mut reserved = Vec::with_capacity(manifest.reserved_colors.len());
    for hex in &manifest.reserved_colors {
        reserved.push(Rgba8::from_hex(hex)?);
    }

    let mut sources: Vec<PaletteSampleSource<'_>> = Vec::new();
    if let (Some(spec), Some(img)) = (&manifest.background, bg_img) {
        sources.push(PaletteSampleSource {
            image: img,
            weight: spec.palette_weight,
        });
    }
    for (_, img, weight) in char_imgs {
        sources.push(PaletteSampleSource {
            image: img,
            weight: *weight,
        });
    }
    if sources.is_empty() {
        return Err("cycle manifest must define a background or at least one character".into());
    }

    let palette = extract_palette_oklab(
        &manifest.name,
        &sources,
        &reserved,
        manifest.max_colors,
        manifest.reserve_transparent,
    )?;
    save_palette_json(&palette, palette_path)?;
    Ok(palette)
}

pub fn run_cycle(
    manifest_path: &Path,
    out_dir: Option<PathBuf>,
    stage: CycleStage,
    lock_palette: bool,
    preview_scale: u32,
) -> Result<(), String> {
    let raw_text = fs::read_to_string(manifest_path)
        .map_err(|e| format!("failed to read {}: {e}", manifest_path.display()))?;
    let manifest: CycleManifest = serde_json::from_str(&raw_text)
        .map_err(|e| format!("failed to parse {}: {e}", manifest_path.display()))?;

    let base_dir = manifest_path.parent().unwrap_or_else(|| Path::new("."));
    let out_dir = out_dir.unwrap_or_else(|| PathBuf::from("output/cycles").join(&manifest.name));
    let layers_dir = out_dir.join("layers");
    let qc_dir = out_dir.join("qc");
    fs::create_dir_all(&out_dir).map_err(|e| e.to_string())?;
    fs::create_dir_all(&layers_dir).map_err(|e| e.to_string())?;
    fs::create_dir_all(&qc_dir).map_err(|e| e.to_string())?;

    let palette_path = out_dir.join("palette.json");
    let swatch_path = out_dir.join("palette_swatch_16x.png");

    // Step 1: Prepare source images.
    let bg_img = match &manifest.background {
        Some(spec) => Some(prepare_background(
            spec,
            base_dir,
            manifest.width,
            manifest.height,
        )?),
        None => None,
    };

    let mut char_imgs: Vec<(String, RgbaImage, f32)> =
        Vec::with_capacity(manifest.characters.len());
    for c in &manifest.characters {
        let img = prepare_character(c, base_dir)?;
        char_imgs.push((c.name.clone(), img, c.palette_weight));
    }

    // Step 2: Palette stage.
    let char_refs: Vec<(String, &RgbaImage, f32)> = char_imgs
        .iter()
        .map(|(n, i, w)| (n.clone(), i, *w))
        .collect();
    let palette = build_or_load_palette(
        &manifest,
        bg_img.as_ref(),
        &char_refs,
        &palette_path,
        lock_palette,
    )?;
    save_palette_swatch(&palette, &swatch_path, 16)?;

    println!(
        "Cycle '{}' [stage: {:?}] — palette: {}/{} colors -> {}",
        manifest.name,
        stage,
        palette.len(),
        palette.max_colors,
        palette_path.display()
    );
    if stage == CycleStage::Palette {
        println!("Swatch preview: {}", swatch_path.display());
        return Ok(());
    }

    // Step 3: Pixelize each layer onto the shared indexed palette.
    let ti = palette.transparent_index.unwrap_or(0);
    let mut layer_entries = Vec::new();
    let mut layer_reports = Vec::new();
    let mut composite = IndexedCanvas::new(manifest.width, manifest.height, palette.clone(), ti)?;

    if let (Some(spec), Some(img)) = (&manifest.background, bg_img.as_ref()) {
        let matrix = parse_matrix(&spec.dither_matrix)?;
        let mut bg_canvas = map_rgba_to_indexed(img, &palette, matrix, spec.dither_strength)?;
        if spec.remove_orphans {
            let _ = remove_orphans(&mut bg_canvas, &[]);
        }
        // Depth-ordered rear lights affect ONLY the background before compositing characters.
        if matches!(stage, CycleStage::All | CycleStage::Compose) {
            if let Some(lighting) = &manifest.lighting {
                for light in &lighting.background_lights {
                    apply_point_light(&mut bg_canvas, light, None, 0.0)?;
                }
            }
        }
        let visible = vec![true; (manifest.width * manifest.height) as usize];
        let layer_file = "000_bg.png";
        save_layer_png(&bg_canvas, &visible, &layers_dir.join(layer_file))?;
        save_indexed_png(&bg_canvas, qc_dir.join("bg_1x.png"))?;

        layer_reports.push(LayerReport {
            name: "background".into(),
            kind: "background".into(),
            report: validate_canvas(&bg_canvas),
        });
        layer_entries.push(json!({
            "index": 0,
            "name": "background",
            "kind": "background",
            "file": layer_file,
        }));

        // Copy background into composite.
        for y in 0..manifest.height {
            for x in 0..manifest.width {
                let p = bg_canvas.get_pixel(x as i32, y as i32).unwrap_or(ti);
                composite.set_pixel(x as i32, y as i32, p);
            }
        }
    }

    for (i, c_spec) in manifest.characters.iter().enumerate() {
        let (_, img, _) = &char_imgs[i];
        let matrix = parse_matrix(&c_spec.dither_matrix)?;
        let mut sprite = map_rgba_to_indexed(img, &palette, matrix, c_spec.dither_strength)?;
        if c_spec.remove_orphans {
            let protect: Vec<u8> = palette.transparent_index.into_iter().collect();
            let _ = remove_orphans(&mut sprite, &protect);
        }
        if let Some(ol) = &c_spec.outline {
            if let Some(ti_idx) = palette.transparent_index {
                match ol.style.to_lowercase().as_str() {
                    "solid" => apply_outline(
                        &mut sprite,
                        ti_idx,
                        OutlineStyle::Solid(ol.color_index),
                        Connectivity::Four,
                    ),
                    "sel_out" => apply_outline(
                        &mut sprite,
                        ti_idx,
                        OutlineStyle::SelOut {
                            lit_index: ol.color_index,
                            shadow_index: ol.color_index,
                        },
                        Connectivity::Four,
                    ),
                    _ => {}
                }
            }
        }

        // Save 1x sprite + 3x close-up for visual QC.
        let safe_name = c_spec.name.replace(' ', "_");
        save_indexed_png(&sprite, qc_dir.join(format!("{safe_name}_1x.png")))?;
        save_upscaled_png(&sprite, qc_dir.join(format!("{safe_name}_3x.png")), 3)?;

        // Place onto a canvas-aligned layer PNG.
        let mut layer_canvas =
            IndexedCanvas::new(manifest.width, manifest.height, palette.clone(), ti)?;
        blit_sprite(&mut layer_canvas, &sprite, c_spec.anchor_x, c_spec.anchor_y);
        let mut add_effect = |canvas: &mut IndexedCanvas,
                              entries: &mut Vec<serde_json::Value>,
                              effect: &IndexedCanvas,
                              kind: &str|
         -> Result<(), String> {
            let index = entries.len();
            let file = format!("{index:03}_{safe_name}_{kind}.png");
            let mask: Vec<_> = effect.pixels().iter().map(|&p| p != ti).collect();
            save_layer_png(effect, &mask, &layers_dir.join(&file))?;
            entries.push(
                json!({"index":index,"name":format!("{safe_name}_{kind}"),"kind":kind,"file":file}),
            );
            layer_reports.push(LayerReport {
                name: format!("{safe_name}_{kind}"),
                kind: kind.into(),
                report: validate_canvas(effect),
            });
            canvas.composite_over(effect, 0, 0, ti);
            Ok(())
        };
        let effects = match &c_spec.interaction {
            Some(spec) if stage != CycleStage::Pixelize => {
                let (under, over) =
                    spec.render(&composite, &layer_canvas, c_spec.anchor_x, c_spec.anchor_y)?;
                add_effect(&mut composite, &mut layer_entries, &under, "ground")?;
                over
            }
            _ => None,
        };
        let visible: Vec<bool> = layer_canvas
            .pixels()
            .iter()
            .map(|&idx| Some(idx) != palette.transparent_index)
            .collect();
        let layer_idx = layer_entries.len();
        let layer_file = format!("{layer_idx:03}_{safe_name}.png");
        save_layer_png(&layer_canvas, &visible, &layers_dir.join(&layer_file))?;

        layer_entries.push(json!({
            "index": layer_idx,
            "name": c_spec.name,
            "kind": "character",
            "file": layer_file,
            "anchor": [c_spec.anchor_x, c_spec.anchor_y],
            "sprite_size": [c_spec.target_width, c_spec.target_height],
        }));

        blit_sprite(&mut composite, &sprite, c_spec.anchor_x, c_spec.anchor_y);
        if let Some(surface) = effects {
            add_effect(&mut composite, &mut layer_entries, &surface, "surface")?;
        }
        layer_reports.push(LayerReport {
            name: c_spec.name.clone(),
            kind: "character".into(),
            report: validate_canvas(&sprite),
        });
    }

    let layers_manifest = json!({
        "name": manifest.name,
        "width": manifest.width,
        "height": manifest.height,
        "palette": "palette.json",
        "layers": layer_entries,
    });
    fs::write(
        layers_dir.join("layers.json"),
        serde_json::to_string_pretty(&layers_manifest).map_err(|e| e.to_string())?,
    )
    .map_err(|e| e.to_string())?;

    // Optional lighting pass during Compose / All.
    if matches!(stage, CycleStage::All | CycleStage::Compose) {
        if let Some(lighting) = &manifest.lighting {
            if lighting.ambient_darken > 0.0 {
                let amb_matrix = parse_matrix(&lighting.ambient_matrix)?;
                apply_ambient_darken(
                    &mut composite,
                    &lighting.ambient_tint,
                    lighting.ambient_darken,
                    amb_matrix,
                    &[],
                )?;
            }
            for light in &lighting.lights {
                apply_point_light(&mut composite, light, None, 0.0)?;
            }
        }
    }

    // Export composite & preview.
    let comp_1x = out_dir.join("composite_1x.png");
    save_indexed_png(&composite, &comp_1x)?;
    let scale = preview_scale.max(1);
    let comp_scaled = out_dir.join(format!("composite_{scale}x.png"));
    save_upscaled_png(&composite, &comp_scaled, scale)?;

    let comp_report = validate_canvas(&composite);
    let report = CycleReport {
        name: manifest.name.clone(),
        stage: format!("{stage:?}"),
        palette_colors: palette.len(),
        max_colors: palette.max_colors,
        transparent_index: palette.transparent_index,
        composite: comp_report,
        layers: layer_reports,
    };
    let report_path = out_dir.join("report.json");
    fs::write(
        &report_path,
        serde_json::to_string_pretty(&report).map_err(|e| e.to_string())?,
    )
    .map_err(|e| e.to_string())?;

    println!("  Composite 1x : {}", comp_1x.display());
    println!("  Preview {scale}x   : {}", comp_scaled.display());
    println!("  Layers dir   : {}", layers_dir.display());
    println!("  QC report    : {}", report_path.display());
    for lr in &report.layers {
        println!(
            "  [{}] colors={}/{}, orphan4={:.2}%, orphan8={:.2}%",
            lr.name,
            lr.report.unique_colors,
            lr.report.max_colors_limit,
            lr.report.orphan_4_ratio * 100.0,
            lr.report.true_orphan_8_ratio * 100.0
        );
    }
    println!(
        "  [composite] colors={}/{}, orphan4={:.2}%, orphan8={:.2}%",
        report.composite.unique_colors,
        report.composite.max_colors_limit,
        report.composite.orphan_4_ratio * 100.0,
        report.composite.true_orphan_8_ratio * 100.0
    );

    Ok(())
}
