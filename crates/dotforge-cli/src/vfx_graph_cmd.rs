use dotforge_core::anim::save_frames_gif;
use dotforge_core::export::{save_indexed_png, save_upscaled_png};
use dotforge_core::validate::{validate_gif_file, validate_png_file};
use dotforge_core::vfx_graph::{
    build_studio_bg, export_godot_split_sheets, make_pal64, render_recipe_sequence,
    validate_recipe, PaletteLuts, VfxRecipe, DEFAULT_MAX_COLORS, PAL_CHRONOS_AZURE,
    PAL_CRIMSON_INK, PAL_SOLSTICE_JADE,
};
use dotforge_core::{IndexedCanvas, Palette};
use serde_json::json;
use std::fs;
use std::path::{Path, PathBuf};

fn select_palette_hex(name: &str) -> Result<&'static [&'static str; 64], String> {
    match name {
        "crimson" => Ok(&PAL_CRIMSON_INK),
        "azure" => Ok(&PAL_CHRONOS_AZURE),
        "jade" => Ok(&PAL_SOLSTICE_JADE),
        other => Err(format!(
            "unknown palette '{other}' (expected one of: crimson, azure, jade)"
        )),
    }
}

fn save_sheet(
    frames: &[IndexedCanvas],
    cols: u32,
    w: u32,
    h: u32,
    pal: &Palette,
    scale: u32,
    p1: &Path,
    ps: &Path,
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
    save_upscaled_png(&sheet, ps, scale.max(1))?;
    Ok(())
}

pub fn run_vfx_graph(
    input: &Path,
    out_dir: Option<&Path>,
    palette_name: &str,
    split_layers: bool,
    scale: u32,
    as_json: bool,
) -> Result<(), String> {
    let raw = fs::read_to_string(input)
        .map_err(|e| format!("failed to read recipe {}: {e}", input.display()))?;
    let recipe: VfxRecipe = serde_json::from_str(&raw)
        .map_err(|e| format!("failed to parse VfxRecipe {}: {e}", input.display()))?;
    validate_recipe(&recipe)?;

    let hexes = select_palette_hex(palette_name)?;
    let pal = make_pal64(&format!("vfx_{palette_name}_64"), hexes, None)?;
    let sp_pal = make_pal64(&format!("vfx_{palette_name}_sp64"), hexes, Some(0))?;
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

    let dir: PathBuf = match out_dir {
        Some(d) => d.to_path_buf(),
        None => PathBuf::from("output/vfx_graph").join(&recipe.id),
    };
    fs::create_dir_all(&dir)
        .map_err(|e| format!("failed to create output dir {}: {e}", dir.display()))?;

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

    let sheet_1x = dir.join(format!("{}_sheet.png", recipe.id));
    let sheet_sx = dir.join(format!("{}_sheet_{}x.png", recipe.id, scale));
    let peak_4x = dir.join(format!("{}_peak_4x.png", recipe.id));
    let anim_gif = dir.join(format!("{}_anim.gif", recipe.id));

    save_sheet(
        &frames,
        5,
        recipe.width,
        recipe.height,
        &pal,
        scale,
        &sheet_1x,
        &sheet_sx,
    )?;
    save_upscaled_png(&frames[peak_idx], &peak_4x, 4)?;

    let mut tl = frames.clone();
    tl.push(frames[0].clone());
    save_frames_gif(&tl, &[], 5, scale, &anim_gif)?;

    let mut godot_manifest_path: Option<PathBuf> = None;
    let mut back_sheet_path: Option<PathBuf> = None;
    let mut front_sheet_path: Option<PathBuf> = None;
    if split_layers {
        let godot_dir = dir.join("godot_export");
        let gm = export_godot_split_sheets(&recipe, &splits, &sp_pal, 5, &godot_dir)?;
        let gm_path = godot_dir.join(format!("{}_godot_manifest.json", recipe.id));
        fs::write(
            &gm_path,
            serde_json::to_string_pretty(&gm).map_err(|e| e.to_string())?,
        )
        .map_err(|e| e.to_string())?;
        back_sheet_path = Some(godot_dir.join(&gm.back_sheet));
        front_sheet_path = Some(godot_dir.join(&gm.front_sheet));
        godot_manifest_path = Some(gm_path);
    }

    let sr = validate_png_file(&sheet_1x, DEFAULT_MAX_COLORS)?;
    let gr = validate_gif_file(&anim_gif, DEFAULT_MAX_COLORS)?;

    if as_json {
        let out = json!({
            "id": recipe.id,
            "width": recipe.width,
            "height": recipe.height,
            "palette": palette_name,
            "max_colors": DEFAULT_MAX_COLORS,
            "sheet_1x": sheet_1x,
            "sheet_scaled": sheet_sx,
            "peak_4x": peak_4x,
            "anim_gif": anim_gif,
            "back_sheet": back_sheet_path,
            "front_sheet": front_sheet_path,
            "godot_manifest": godot_manifest_path,
            "sheet_report": sr,
            "gif_report": gr,
            "passed": sr.passed && gr.passed,
        });
        println!(
            "{}",
            serde_json::to_string_pretty(&out).map_err(|e| e.to_string())?
        );
    } else {
        println!(
            "VFX Graph Render: {} ({}x{}, palette={})",
            recipe.id, recipe.width, recipe.height, palette_name
        );
        println!(
            "  Sheet (1x)  : {} ({}c / {}, 8o={:.2}%, pass={})",
            sheet_1x.display(),
            sr.unique_colors,
            DEFAULT_MAX_COLORS,
            sr.true_orphan_8_ratio * 100.0,
            sr.passed
        );
        println!("  Sheet ({scale}x)  : {}", sheet_sx.display());
        println!("  Peak (4x)   : {}", peak_4x.display());
        println!(
            "  GIF         : {} ({}f, max_c={}, delta_max={:.1}%, seam={:.2}x, pass={})",
            anim_gif.display(),
            gr.frame_count,
            gr.max_frame_colors,
            gr.max_frame_delta_pct,
            gr.seam_smoothness_ratio,
            gr.passed
        );
        if let Some(gm) = godot_manifest_path {
            println!("  Godot Split : {}", gm.display());
        }
    }

    if !sr.passed || !gr.passed {
        return Err(format!(
            "vfx-graph validation failed for '{}' (sheet_pass={}, gif_pass={})",
            recipe.id, sr.passed, gr.passed
        ));
    }
    Ok(())
}
