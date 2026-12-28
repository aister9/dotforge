# dotforge

[한국어](README.md) · **English** · [日本語](README.ja.md) · [简体中文](README.zh-CN.md)

Turn a single illustration into a pixel art character, rig its parts, and animate a special attack. dotforge is a Rust engine you can use through an MCP agent or from the command line with JSON recipes.

[Quick start](#quick-start) · [Gallery](docs/gallery.md) · [Character guide](docs/character-tools.md) · [CLI and VFX examples](docs/guide.md)

The linked guides are in Korean.

## Showcase

| Mio’s Moonwave · Single pose (V5) | Mio’s Moonwave · Key poses (V7) |
| :---: | :---: |
| ![Mio swings her staff using a single rigged drawing](docs/showcase/mio_moonwave.gif) | ![Mio lifts her knee and steps into the cast](docs/showcase/mio_moonwave_v7.gif) |

By default, dotforge animates parts from one drawing. For a longer stride or a deeper lunge, opt into the **Bonetide-style workflow**. Draw key poses and let the rig interpolate between them. [Compare the two versions](docs/showcase/mio-moonwave.md)

## Quick start

Send this to an agent with terminal access.

> Install https://github.com/aister9/dotforge and connect its MCP server to this agent. Preserve my existing settings and verify the connection by calling `dotforge_palettes`.

You’ll need Git and the latest stable Rust toolchain with Cargo. The setup helper requires Python 3.10 or later. [Client setup](docs/install-mcp.md)

**Try your first animation.** To generate the initial artwork, your agent needs an image generation tool.

> Use the `mio-pixel-character` skill to create a rabbit courier. Give me a transparent PNG and an idle GIF with gently twitching ears.

[Original prompts for Mio and Lulu](docs/character-prompts.md) · [Star Guide from a two-line prompt](docs/gallery.md#별길잡이--github-주소와-두-줄의-프롬프트) · [Suggested models](docs/guide.md#권장-에이전트-모델)

**Prefer the CLI?** From the repository root, render Lulu’s idle animation using the included artwork.

```sh
cargo run --release --locked -p dotforge-cli -- character animate scenes/characters/lulu.json --out-dir output/lulu
```

Open `output/lulu/idle/preview.gif` to see the result. [Try the eight-hit Flame Dance effect](docs/guide.md#영상-속-염무-8연격-만들기)

## References and license

The dotforge team did not use reference game images or videos to train or fine-tune AI models. We used agents to analyze composition and VFX techniques and documented the findings in [skills and implementation guides](docs/reference-use.md).

The [MIT License](LICENSE) covers the engine code, tools, documentation, and purely procedural outputs included in this repository. External artwork remains subject to its own copyright and terms of use.

dotforge is an independent open-source project with no affiliation to `pixellab.ai` or other services.
