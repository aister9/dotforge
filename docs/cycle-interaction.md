# Cycle environment interaction

Run the example from the project root with an existing palette.

```powershell
./target/release/dotforge.exe cycle scenes/cycles/<name>.cycle.json --stage compose --lock-palette --scale 3
```

Add an optional `interaction` object to each character. Use a background and reserve transparency. All distances are native pixels. The pass runs during All and Compose before lighting. Pixelize skips it. Omit the object to retain the original composite.

```json
{
  "surface": "water",
  "contacts": [[-24, -4, 9], [18, -3, 6]],
  "shadow_offset": [58, 10],
  "reflection_depth": 25,
  "petals": [[-51, 2], [-10, 11]]
}
```

- Each contact is [x offset, y offset, footprint half-width] relative to the character bottom-center anchor. Positive y points down. Align the contact with the first row of submerged pixels. Adjust manually after changing poses or scale.
- Ground and water both cast a compressed silhouette toward the shadow offset from the lowest contact. A zero vertical offset disables the projected shadow. Contact shadows remain.
- Use `"surface": "ground"` for dry terrain. Water also draws broken elliptical ripples and covers the bottom of each foot. Reflection depth limits the reflected rows. Zero or omitted disables reflections. Optional petals use anchor-relative [x, y] offsets.
- Stack files in the order recorded in layers/layers.json. Previous exports may leave unreferenced files. Ground contains shadow and reflection. Surface contains foreground water and petals. Both use the shared palette. Re-render after moving a character or changing the background because the effects sample those layers.
