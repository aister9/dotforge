# Godot 4 2.5D Polar VFX Integration

Two ways to consume `dotforge_core::vfx_graph` assets inside Godot 4:

## Option A — Live Procedural Shader (`polar_slash_25d.gdshader`)
1. Place two `ColorRect` nodes (`size = 192×112`, `texture_filter = Nearest`) as siblings of your character sprite:
   - `SlashBack` (ordered **behind** the character): `depth_pass = -1`
   - `SlashFront` (ordered **in front of** the character): `depth_pass = 1`
2. Assign `polar_slash_25d.gdshader` to both (duplicate material or set per-node instance uniform) and animate `time_norm` from `0.0` → `1.0`.
3. Swap the 6 `col_*` uniforms (`col_shadow`..`col_edge`) for instant faction/element swaps with zero texture re-baking.

## Option B — Pre-Baked Transparent Split Sprite Sheets
Run:
```powershell
cargo run --release --offline -p dotforge-cli --example polar_layer_lab -- --split-layers
```
Outputs to `output/polar_layer_lab/godot_export/`:
- `<id>_back_sheet.png` (indexed `1×`, `tRNS` index `0` transparent)
- `<id>_front_sheet.png` (indexed `1×`, `tRNS` index `0` transparent)
- `<id>_godot_manifest.json` (`frame_width`, `frame_height`, `cols`, `rows`, `fps`, `pivot`, `palette_hex`)

Use two `Sprite2D` nodes (`hframes = cols`, `vframes = rows`, `texture_filter = Nearest`) sandwiching the character node and drive `frame` in lockstep.
