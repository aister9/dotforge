# dotforge

**한국어** · [English](README.en.md) · [日本語](README.ja.md) · [简体中文](README.zh-CN.md)

원화 한 장을 픽셀 캐릭터로 만들고, 파츠를 움직여 스킬 애니메이션까지 제작하는 Rust 엔진입니다. 에이전트에 MCP로 연결하거나 CLI에서 JSON 레시피를 실행할 수 있습니다.

[빠른 시작](#빠른-시작) · [전체 쇼케이스](docs/gallery.md) · [캐릭터 제작](docs/character-tools.md) · [CLI와 VFX 예제](docs/guide.md)

## 산출물 쇼케이스

| 미오의 월아파 · 기본 리깅 V5 | 미오의 월아파 · 자세별 원화 V7 |
| :---: | :---: |
| ![한 자세에서 지팡이를 휘두르는 미오](docs/showcase/mio_moonwave.gif) | ![무릎을 들고 크게 내디디며 월아파를 쏘는 미오](docs/showcase/mio_moonwave_v7.gif) |

기본 방식은 한 자세의 파츠를 분리해 움직입니다. 발사할 때 보폭을 크게 바꾸려면 **본타이드식 자세별 원화와 리깅**을 선택할 수 있습니다. [두 방식의 차이 보기](docs/showcase/mio-moonwave.md)

## 빠른 시작

터미널을 사용할 수 있는 에이전트에 아래 한 줄을 보내세요.

> 이 저장소를 설치하고 지금 쓰는 에이전트에 MCP를 연결해줘. 기존 설정을 보존하고 `dotforge_palettes` 호출까지 확인해줘. https://github.com/aister9/dotforge

Git과 최신 안정 Rust·Cargo가 필요합니다. 자동 설정 도우미에는 Python 3.10 이상이 필요합니다. [클라이언트별 설치법](docs/install-mcp.md)

**첫 애니메이션**은 이렇게 요청해 보세요. 원화 생성에는 이미지 생성 도구가 필요합니다.

> 미오식 캐릭터 스킬로 토끼 수인 우편배달부를 만들어줘. 귀가 움직이는 대기 GIF와 투명 PNG도 줘.

[미오와 루루의 실제 프롬프트](docs/character-prompts.md) · [새 에이전트가 두 줄로 만든 별길잡이](docs/gallery.md#별길잡이--github-주소와-두-줄의-프롬프트) · [권장 모델](docs/guide.md#권장-에이전트-모델)

**CLI로 바로 실행**하려면 저장소 루트에서 다음 명령으로 루루의 대기 애니메이션을 만드세요.

```sh
cargo run --release --locked -p dotforge-cli -- character animate scenes/characters/lulu.json --out-dir output/lulu
```

결과는 `output/lulu/idle/preview.gif`에 저장됩니다. [염무 8연격 VFX 실행하기](docs/guide.md#영상-속-염무-8연격-만들기)

## 레퍼런스와 라이선스

dotforge 팀은 참고한 게임 이미지와 영상을 AI 모델 학습이나 미세조정에 사용하지 않았습니다. 에이전트로 화면 구성과 VFX 연출을 분석해 [제작 규칙과 구현 방법](docs/reference-use.md)으로 정리했습니다.

[MIT 라이선스](LICENSE)는 엔진 코드, 도구, 문서와 저장소에 포함된 순수 절차적 산출물에 적용됩니다. 외부 원화에는 해당 저작권과 이용약관이 적용됩니다.

dotforge는 `pixellab.ai` 등 타 서비스와 무관한 독립 오픈소스 프로젝트입니다.
