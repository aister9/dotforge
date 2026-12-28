# dotforge

[한국어](README.md) · [English](README.en.md) · [日本語](README.ja.md) · **简体中文**

从一张原画开始，制作像素角色、绑定各个部件，再做出技能动画。dotforge 是一款用 Rust 编写的引擎，可以通过 MCP 连接智能体，也可以在命令行中运行 JSON 配方。

[快速开始](#快速开始) · [作品集](docs/gallery.md) · [角色制作](docs/character-tools.md) · [CLI 和特效示例](docs/guide.md)

链接中的详细指南为韩文。

## 作品展示

| 米奥的月牙波 · 单姿势绑定（V5） | 米奥的月牙波 · 多姿势原画（V7） |
| :---: | :---: |
| ![米奥用单张原画绑定的部件挥动法杖](docs/showcase/mio_moonwave.gif) | ![米奥抬膝向前跨步，释放月牙波](docs/showcase/mio_moonwave_v7.gif) |

默认方式是把一个姿势拆成多个部件，再分别控制它们的动作。想让角色在施法时大步向前，可以选用 **Bonetide 式工作流程**，单独绘制关键姿势，再通过骨骼绑定补间。[查看两种方式的对比](docs/showcase/mio-moonwave.md)

## 快速开始

将下面这句话发给能操作终端的智能体。

> 请安装这个仓库，将它的 MCP 服务器连接到当前智能体。保留现有配置，并调用 `dotforge_palettes` 验证连接。 https://github.com/aister9/dotforge

需要安装 Git、最新稳定版 Rust 和 Cargo。自动配置工具需要 Python 3.10 或更高版本。[各客户端的配置步骤](docs/install-mcp.md)

**制作第一个动画**。如果需要从零生成原画，请先为智能体接入图像生成工具。

> 用 `mio-pixel-character` 技能制作一位兔人邮递员。请输出透明背景的 PNG 和耳朵轻轻抖动的待机动画 GIF。

[米奥和露露的原始提示词](docs/character-prompts.md) · [用两行提示词制作星路向导](docs/gallery.md#별길잡이--github-주소와-두-줄의-프롬프트) · [推荐模型](docs/guide.md#권장-에이전트-모델)

**直接使用命令行**。在仓库根目录运行以下命令，用自带素材生成露露的待机动画。

```sh
cargo run --release --locked -p dotforge-cli -- character animate scenes/characters/lulu.json --out-dir output/lulu
```

打开 `output/lulu/idle/preview.gif` 即可查看结果。[试做炎舞八连击特效](docs/guide.md#영상-속-염무-8연격-만들기)

## 参考素材与许可证

dotforge 团队未将参考游戏的图片或视频用于训练或微调 AI 模型。我们通过智能体分析画面构图和特效表现手法，并将分析结果整理成[制作技能和实现指南](docs/reference-use.md)。

[MIT 许可证](LICENSE)适用于本仓库的引擎代码、工具、文档以及完全由程序生成的作品。外部原画受各自的版权和使用条款约束。

dotforge 是独立的开源项目，与 `pixellab.ai` 等服务无关。
