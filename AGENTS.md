# dotforge — Agent Instructions

When asked to install dotforge or connect MCP, follow [docs/install-mcp.md](docs/install-mcp.md) first. Configure only the requested client, preserve existing settings, and verify a real tool call.

This repository is **dotforge**, a deterministic, per-pixel Rust pixel-art renderer, CLI, and validation pipeline with strict indexed palette limits (up to 256 colors; default ≤64).

## Read First

- Character recipes and layer animation: `docs/character-tools.md` and `skills/mio-pixel-character/SKILL.md` (use `dotforge_character_extract`, `dotforge_character_layers`, `dotforge_character_rig`, `dotforge_character_animate`)

- Eight-direction sprites from drawn art (idle/walk per direction, atlas, walkable demo): `skills/eight-direction-sprite/SKILL.md`
- Pixel-art rules & workflow: `skills/pixel-art/SKILL.md`
- Technical references: `docs/references/README.md`
- Domain guides:
  - 2D high-res scenes: `docs/references/06-high-resolution-scenes.md`
  - Source-to-pixel cycle (`cycle`): `docs/references/09-concept-to-pixel-cycle.md`
  - 16-color / 64-color VFX: `docs/snk-vfx.md`, `docs/retro64-vfx.md`
  - Declarative procedural VFX graph (`vfx-graph`): default for 《Bonetide》 VFX (`scenes/vfx_recipes/*_bonetide.json`, `bloom_strength: 0.0`, `ronin_dancer`)
  - 6-view voxel bake (`voxel`): `docs/voxel.md`
  - Godot 4 metroidvania spec: `docs/metroidvania-spec.md`

## Core Rules

1. **Native integer grid & no mixels**: Render, shade, dither, and outline at 1× integer coordinates. Scale previews/GIFs strictly with nearest-neighbor.
2. **Strict palette lock**: Enforce `max_colors` on every scene/renderer. Use `--lock-palette` when iterating on `dotforge cycle`.
3. **Mandatory verification**: After every render or animation change, run `dotforge validate` (1× PNG) and/or `dotforge validate-gif` (GIF), and visually inspect outputs (1× readability, 2× contours, contact sheets for motion).
4. **Pure CLI & MCP**: If the `dotforge` MCP server (`dotforge mcp`) is connected, prefer calling `dotforge_palettes`, `dotforge_render`, `dotforge_cycle`, `dotforge_validate`, `dotforge_validate_gif`, `dotforge_voxel`, and `dotforge_surfel_bake`. Otherwise run `cargo run --release -p dotforge-cli -- ...` or `target/release/dotforge`.
5. **License & source art hygiene**: Do not commit third-party/scraped images into Git. Keep external inputs inside `/assets/` (gitignored).
