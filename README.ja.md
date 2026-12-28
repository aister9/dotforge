# dotforge

[한국어](README.md) · [English](README.en.md) · **日本語** · [简体中文](README.zh-CN.md)

1枚のイラストからドット絵のキャラクターを作り、パーツを動かしてスキル演出まで仕上げられる Rust 製エンジンです。MCP 経由でエージェントに依頼することも、CLI で JSON レシピを実行することもできます。

[クイックスタート](#クイックスタート) · [作品集](docs/gallery.md) · [キャラクター制作](docs/character-tools.md) · [CLI と VFX の例](docs/guide.md)

リンク先のガイドは韓国語です。

## 作例

| ミオの月牙波 · 基本のリグ（V5） | ミオの月牙波 · ポーズ別の原画（V7） |
| :---: | :---: |
| ![1枚の原画を使って杖を振るミオ](docs/showcase/mio_moonwave.gif) | ![膝を上げて大きく踏み込み、月牙波を放つミオ](docs/showcase/mio_moonwave_v7.gif) |

標準では、1つのポーズをパーツに分けて動かします。大きく踏み込む動作には、主要なポーズを個別に描き、その間をリグで補間する **Bonetide 方式**も選べます。[2つの方式を比較](docs/showcase/mio-moonwave.md)

## クイックスタート

ターミナルを操作できるエージェントに、次のように依頼してください。

> https://github.com/aister9/dotforge をインストールして、今使っているエージェントに MCP サーバーを接続してください。既存の設定を維持し、`dotforge_palettes` を呼び出して接続を確認してください。

Git と最新の安定版 Rust・Cargo が必要です。自動設定ツールには Python 3.10 以上が必要です。[クライアント別の設定手順](docs/install-mcp.md)

**最初のアニメーション**を作ってみましょう。原画から生成する場合は、エージェントに画像生成ツールを接続してください。

> `mio-pixel-character` スキルでウサギの獣人の郵便配達員を作ってください。背景透過 PNG と、耳がぴくっと動く待機アニメーションの GIF をください。

[ミオとルルの実際のプロンプト](docs/character-prompts.md) · [2行の依頼から生まれた星の案内人](docs/gallery.md#별길잡이--github-주소와-두-줄의-프롬프트) · [推奨モデル](docs/guide.md#권장-에이전트-모델)

**CLI で試す場合**は、リポジトリのルートで次のコマンドを実行すると、同梱の素材からルルの待機アニメーションを作れます。

```sh
cargo run --release --locked -p dotforge-cli -- character animate scenes/characters/lulu.json --out-dir output/lulu
```

出力先は `output/lulu/idle/preview.gif` です。[炎舞8連撃のエフェクトを試す](docs/guide.md#영상-속-염무-8연격-만들기)

## 参考資料とライセンス

dotforge チームは、参考にしたゲームの画像や映像を AI モデルの学習やファインチューニングに使用していません。エージェントで画面構成や VFX の演出を分析し、[制作スキルと実装手順](docs/reference-use.md)にまとめました。

[MIT ライセンス](LICENSE)は、エンジンのコード、ツール、ドキュメント、および同梱の純粋なプロシージャル生成物に適用されます。外部の原画には、それぞれの著作権と利用規約が適用されます。

dotforge は独立したオープンソースプロジェクトで、`pixellab.ai` などのサービスとは関係ありません。
