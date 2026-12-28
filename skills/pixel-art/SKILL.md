---
name: dotforge
description: Generate, animate, light, and validate strict-palette pixel art with the dotforge Rust engine, JSON/DSL scenes, VFX examples, and conversion pipelines.
---

# dotforge Skill

Use this skill whenever creating, editing, animating, lighting, or validating pixel art in the `dotforge` repository.

## Style and VFX references

When a work is named as a reference, describe its composition, palette, timing and layer order as adjustable design choices. Implement new shapes and motion in code. Document any source artwork used separately. This skill records instructions for agents. The dotforge team did not train or fine-tune models on the [style and VFX references](../../docs/reference-use.md).

## Rendering Modes

Default to one rest pose, complete layers, joint restoration and animation tracks, including for large attacks. Use pose sheets only when explicitly requested or already present in a recipe. For pose sheets, keep the authored drawings. Use parts[].detail_checks for small features and compare root and clip details.json alongside unlit and composited frames. Reserve identity replacement for explicitly interchangeable parts.

For new layered character animations, follow [the character workflow](../../docs/character-tools.md). Author complete native PNG parts before compositing. Use an explicit shared palette and parts[].master.source, check area loss and contour match in silhouettes.json, then inspect the largest reveal in motion. Reserve silhouette inference for parts without complete artwork.

Choose the mode that fits the request:

1. **Programmatic Scene / DSL (default)** — Build every pixel deterministically on `IndexedCanvas` (`u8` palette indices) using `dotforge-core` or `dotforge render scenes/<name>.json`.
2. **Character Sprite / Rigging** — Author pixel-exact poses with `sprite`, `rig::Bone`, and `rig::knee`, keeping faces rigid and feet planted on the ground line.
3. **Source-to-Pixel Pipeline** — Only when the user supplies licensed/original artwork. Keep raw inputs under `assets/raw/` (gitignored), disclose imported sources, extract sprites via chroma-key (`extract_chroma_key_exterior`), downsample without blur (`downsample_pixel_crisp`), quantize jointly into one locked palette (`extract_palette_oklab`, ≤ 64 colors), and validate on the native integer grid.

## Mandatory Rules

1. **Native Integer Grid & No Mixels**
   - Compute geometry, shading, dithering, outlines, and post-FX at 1× native integer coordinates. Never mix pixel scales or apply blur downsampling.
   - Export 1× Indexed PNG (`PLTE`/`tRNS` via `save_indexed_png`) and scale previews/GIFs strictly with integer nearest-neighbor.
2. **Strict Palette Lock (`max_colors`)**
   - Use a preset (`1bit`, `gameboy`, `pico8`, `db16`, `endesga32`, `endesga64`) or a custom palette with an explicit `max_colors` cap (up to `64` when requested).
   - Call `validate_palette_lock()` inside custom Rust renderers and run `validate` / `validate-gif` with the scene's exact cap.
3. **Avoid Pixel-Art Anti-Patterns**
   - **Pillow Shading**: use directional `light_dir` and clear foreground/midground/background value separation.
   - **Over-Dithering**: keep orphan ratios low; use `matrix: "none"` or `remove_orphans` for clean ramps, and report 4-conn and 8-conn isolation separately.
   - **Floating / Detached Feet & Unstable Emitters**: anchor sprites by stable torso/waist and ground contact baselines; attach torch/spell emitters to live hand coordinates.
4. **Always Verify Visually & Automatically**
   - Run `validate` (1× PNG) and `validate-gif` (GIF loop seam ratio & per-frame delta).
   - Inspect rendered frames at 1× for readability and depth, 2× for contours/layer overlaps, and contact sheets for motion continuity.

## Choreographed Interactions

For multi-character animation, use the authored frame clock in `dotforge_core::timeline`. Place contact keys before interpolating the actors. Solve one shared world-space contact and check the two attachment points on the native grid. Keep the contact pose during the hold while sparks, cloth, and reflected highlights advance on the presentation clock. Review windup, follow-through, planted feet, and return to the first pose at quarter speed. Export layered sheets, a frame manifest, and a local viewer. For animation-only briefs leave input, AI, and combat state out of the renderer.

## 2.5D Lighting, Shadows & Reflections

These rules prevent the two most common depth bugs in side-view scenes:

1. **Mask Floor Reflections to the Actual Flat Floor**
   - Use `warp::render_wet_floor_reflection_masked` (not unmasked scanning over `y >= floor_y`) with an `occluders` mask covering pillars, rubble heaps, skulls, and wall skirts so horizontal reflection dashes never draw on top of solid props.
   - Set `floor_y` to where the flat walkable floor actually begins.
2. **Match Shadow Occlusion to 2.5D Depth Order**
   - **Light behind/beside a pillar**: enable `cast_shadows: true` with `Some(&occluders)` and pass `light_origin: Some((tx, ty))` to `render_wet_floor_reflection_masked` so the pillar casts crisp 2D Bresenham shadows (with optional `soft_radius` penumbra).
   - **Character walking IN FRONT of a pillar**: do **not** let a background pillar polygon swallow the foreground torch. Disable `cast_shadows` on the foreground `point_light` (`layer_occluders: None`) and pass `light_origin: None` to `render_wet_floor_reflection_masked` while **keeping** `Some(&occluders)` so reflections still never paint onto the pillar, rubble, or skull.
3. **Protect Emissive & Facial Indices**
   - Put pure fire cores, glowing eyes, or key facial colors in `exclude_indices` and restrict lights with `palette_subset` when preventing cross-hue dot contamination.

## Reference Index

Consult the relevant guide in `docs/references/` before designing a scene:

| Guide | Topic |
| :--- | :--- |
| [01-geometry-and-lines.md](../../docs/references/01-geometry-and-lines.md) | Bresenham, Midpoint circles, Jaggies/Doubles/Orphans, 2:1 Isometric, RotSprite |
| [02-color-and-palette.md](../../docs/references/02-color-and-palette.md) | Hue shifting, ramps, Oklab/CIELAB/Redmean distance, palette limits & quantization |
| [03-dithering-and-gradients.md](../../docs/references/03-dithering-and-gradients.md) | Checkerboard, Bayer, Blue Noise, Scanline, IGN, Error Diffusion, Riemersma, Yliluoma |
| [04-shading-outlines-and-aa.md](../../docs/references/04-shading-outlines-and-aa.md) | Cluster theory, anti-pillow-shading, Sel-Out, Auto-AA, material studies |
| [05-animation-and-procedural-pipeline.md](../../docs/references/05-animation-and-procedural-pipeline.md) | Sub-pixel animation, color cycling, SDF snap, procedural noise, post-FX pipeline |
| [06-high-resolution-scenes.md](../../docs/references/06-high-resolution-scenes.md) | High-res landscapes, value depth, `cluster_shade`, `rim_light`, `--post-ops` |
| [09-concept-to-pixel-cycle.md](../../docs/references/09-concept-to-pixel-cycle.md) | Stage-gated concept-to-pixel conversion cycle (`dotforge cycle`) |

## Engine & JSON/DSL Quick Reference

- **Primitives (`raster.rs`)**: `pixel`, `line`, `rect`, `stroke_rect`, `circle`, `stroke_circle`, `polygon`, `flood_fill`, `scatter`
- **Gradients & Dithering (`dither.rs`)**: `gradient` (`horizontal`, `vertical`, `diagonal`, `radial`) with `none`, `bayer2x2`, `bayer4x4`, `bayer8x8`, `blue_noise`, `checkerboard`, `horizontal_scanline`, `vertical_scanline`, `cross_hatch`, `ign`
- **2D SDF & Noise (`sdf.rs`, `noise.rs`)**: `sdf` (`circle`, `ellipse`, `rounded_box`, `capsule`, `union`, `smooth_union`, `subtract`, `intersect`) with directional lighting, bevel, and rim; `noise_clusters` (`value`, `fbm`, `worley`) with `only_on` masking
- **Detail, Complementary & Sprites (`detail.rs`, `complement.rs`, `sprite.rs`, `rig.rs`)**: `cluster_shade`, `rim_light`, `complementary_shade`, `complementary_dither`, `color_vibration`, `chromatic_aberration`, ASCII `sprite` frames, `rig::Bone`, `rig::knee`
- **3D SDF, Voxel & Surfel (`sdf3d/`)**: `sdf3d`, `voxel3d`, `splat3d` (`SRF1`), `billboard3d`, `depth_outline`, `beacon_beam_3d`
- **Layers & Post-FX (`canvas.rs`, `outline.rs`, `export.rs`)**: per-layer `outline` (`solid`/`sel_out`), `bob_y_amp`, `orbit_radius`, `casts_shadow`, `remove_orphans`, `only_on`, `blend_on_canvas`, separated PNG layers + `layers.json` (`save_layer_png`)
- **Lighting (`lighting.rs`)**: `point_light` (Additive/Screen/Tint, `orbit_radius`, `pulse_amp`, `cast_shadows`, `soft_radius`, `occluder_front_lit`, `exclude_indices`, `palette_subset`), `ambient_darken`, `dynamic_rim_light`, `emissive_bloom`
- **Animation & Motion (`anim.rs`, `motion.rs`)**: `drifting_clouds`, `twinkling_stars`, `water_waves`, `water_reflection`, `volumetric_beam`, `shoreline_foam`; `cycles` (`ping_pong_oklab`, `smooth_oklab`, `discrete`)
- **Quantization & FX (`quantize.rs`, `warp.rs`)**: `extract_chroma_key_exterior`, `downsample_pixel_crisp`, `extract_palette_oklab`, `map_rgba_to_indexed`, `animate_character_sprite`, `render_torch_flame`, `render_wet_floor_reflection_masked`

## Standard Workflow

On Windows PowerShell 5.1, use `;` (not `&&`).

```powershell
# 1. Run unit & integration tests
cargo test

# 2. Render a JSON/DSL scene (omit --gif / --sheet flags for stills; add --post-ops / --layers-dir --layer-frames as needed)
cargo run --release -p dotforge-cli -- render scenes/<name>.json -o output/<name>_1x.png --preview output/<name>_2x.png --scale 2 --gif output/<name>_anim.gif --gif-scale 2 --sheet output/<name>_sheet.png --sheet-cols 4 --sheet-step 3

# 3. Render procedural VFX examples
cargo run --release -p dotforge-cli --example snk_vfx
cargo run --release -p dotforge-cli --example retro64_vfx

# 4. Validate real-pixel-art PNG and GIF invariants (substitute actual color cap, up to 64)
target\release\dotforge.exe validate output/<name>_1x.png --max-colors 64
target\release\dotforge.exe validate-gif output/<name>_anim.gif --max-colors 64
```

## Source-to-Pixel Cycle (`dotforge cycle`)

Read `docs/references/09-concept-to-pixel-cycle.md` when converting user-supplied artwork (characters + optional backgrounds) into a shared-palette, layered pixel-art asset set.

```powershell
# Stage-gated review cycle (lock palette after step 1 for stable iteration)
cargo run --release -p dotforge-cli -- cycle scenes/cycles/<name>.cycle.json --stage palette
cargo run --release -p dotforge-cli -- cycle scenes/cycles/<name>.cycle.json --stage pixelize --lock-palette
cargo run --release -p dotforge-cli -- cycle scenes/cycles/<name>.cycle.json --stage compose --lock-palette --scale 2
```

- Review `palette_swatch_16x.png` before locking colors.
- Review `qc/<char>_3x.png` for chroma-key fringe, facial cluster clarity, and dark line preservation.
- Check `report.json` per layer separately (background dithering vs. character `true_orphan_8_ratio`).
- Use **depth-ordered lighting**: apply rear/wall lights (`background_lights`) to the background layer *before* compositing characters, and apply foreground/floor lights (`lights`) *after* compositing so rear lights never bleed through foreground actors.
- Once approved, extend the locked rest sprite and palette with `rig::Bone`/`rig::knee` and `timeline` choreography.
