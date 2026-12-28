# dotforge 사용 가이드

[홈](../README.md) · [빠른 시작](#빠른-시작) · [MCP 설치](install-mcp.md) · [CLI 명령](#cli-명령-요약) · [쇼케이스](gallery.md)

## 에이전트로 설치하고 MCP 연결하기

로컬 터미널을 쓸 수 있는 에이전트에 아래 한 줄을 보내세요.

> https://github.com/aister9/dotforge 이 Git을 설치하고 지금 쓰는 에이전트에 MCP를 연결해줘. 저장소의 [설치 지침](install-mcp.md)을 따라 기존 설정을 보존하고 `dotforge_palettes` 호출까지 확인해줘.

Git, 최신 안정 Rust와 Cargo가 필요합니다. 자동 설정 도우미는 Python 3.10 이상에서 추가 패키지 없이 동작합니다. 서버 자체는 Rust 실행 파일 하나로 구동됩니다.

```sh
git clone https://github.com/aister9/dotforge.git
cd dotforge
python tools/setup_mcp.py codex
```

- **Codex**에서는 위 명령이 릴리스 빌드, stdio 통신 검사, 사용자 설정 등록을 수행합니다. 새 세션에서 `dotforge_palettes`를 호출해 `endesga64`가 보이는지 확인하세요.
- **다른 클라이언트**에서는 마지막 줄을 `python tools/setup_mcp.py json`으로 바꾸세요. 출력된 `dotforge` 항목만 기존 `mcpServers`에 추가합니다. [Claude Code, Gemini CLI 및 수동 등록](install-mcp.md)
- **검사만** 하려면 `python tools/setup_mcp.py check`를 실행하세요. OS에 따라 `python3` 또는 `py -3`를 사용하세요.

### 권장 에이전트 모델

원화와 렌더링 결과를 비교하면서 리깅 코드까지 수정하려면, 사용 환경에서 선택할 수 있는 최신 모델을 권장합니다. 프로젝트 추천 예시는 [GPT-6.3 Astra](https://openai.com/index/introducing-gpt-6-3-astra/), [Claude Opus 5.6](https://www.anthropic.com/claude-opus-5-6-and-sonnet-5-6), [Gemini Helium](https://blog.google/innovation-and-ai/models-and-research/gemini-models/introducing-gemini-helium/)입니다.

특정 모델은 필수가 아닙니다. 에이전트에서 이미지 확인, 파일 편집, 로컬 명령 실행을 지원하는지 확인하세요. 원화부터 만들려면 이미지 생성 도구도 연결해야 합니다.

## JSON으로 캐릭터 움직이기

> 미오식 캐릭터 스킬로 여우 수인 약초상을 만들어줘. 유리병을 든 손과 귀가 살짝 움직이는 대기 모션까지 만들어줘.

에이전트가 원화에 맞게 [캐릭터 레시피](character-tools.md)를 작성하면 네 MCP 도구가 격자 복원, 레이어 분리, 리깅, 애니메이션 출력을 맡습니다. 캐릭터별 Rust 코드를 작성할 필요가 없습니다. [루루의 대기 동작](../scenes/characters/lulu.json)과 [미오의 월아파](../scenes/characters/mio.json)는 저장소에 포함한 픽셀 PNG로 실행할 수 있습니다.

```sh
dotforge character animate scenes/characters/lulu.json --out-dir output/lulu
```

## 영상 속 염무 8연격 만들기

검객이 일곱 번 연속으로 베고 잠깐 멈추면, 여덟 번째 검기가 화면을 가로지릅니다. [염무 8연격 레시피](../scenes/vfx_recipes/flame_dance_8.json)에 검의 궤적 8개와 잔상, 불꽃, 충격파를 담았습니다. 아래 GIF는 같은 레시피에서 팔레트만 바꾼 결과입니다.

| 홍련 · `crimson` | 청염 · `azure` | 비취 · `jade` |
| :---: | :---: | :---: |
| ![붉은 불꽃이 검을 따라 번지는 8연격](showcase/flame_dance_8_final_crimson.gif) | ![푸른 검기와 잔상이 교차하는 8연격](showcase/flame_dance_8_final_azure.gif) | ![비취색 궤적이 검객을 감싸는 8연격](showcase/flame_dance_8_final_jade.gif) |

`vfx-graph`는 외부 이미지 없이 JSON 레시피로 픽셀 이펙트를 그립니다. Rust와 Cargo를 설치한 뒤 저장소 루트에서 아래 명령을 실행하세요. 첫 실행 시 Cargo가 `dotforge`를 빌드합니다.

```sh
cargo run --release --locked -p dotforge-cli -- vfx-graph scenes/vfx_recipes/flame_dance_8.json --palette crimson --out-dir output/flame_dance_8/crimson --split-layers
```

결과는 `output/flame_dance_8/crimson/`에 저장됩니다. 다른 색을 따로 저장하려면 명령에 있는 `crimson` 두 곳을 모두 `azure` 또는 `jade`로 바꾸세요.

- `flame_dance_8_anim.gif`는 192×112 원본을 2배로 확대한 20fps 미리보기입니다. `--scale 1`을 추가하면 원본 크기로 볼 수 있습니다.
- `flame_dance_8_sheet.png`에는 기본 60프레임에 마지막 타격을 멈춰 보여 주는 3프레임을 더해 총 63프레임이 들어갑니다. GIF는 반복 재생을 위해 첫 프레임을 맨 끝에 한 번 더 넣어 64프레임입니다.
- `--split-layers`를 지정하면 `godot_export/`에 캐릭터 뒤와 앞에 놓을 투명 PNG 시트 두 장과 프레임 정보를 담은 JSON이 생깁니다.

직접 바꿔 보려면 레시피에서 `"with_moon": true`를 `false`로 바꿔 달을 숨기거나, `impact.hitstop_hold_frames`를 `3`에서 `0`으로 줄여 마지막 타격의 차이를 비교해 보세요. [MCP로 연결](llm-integration.md)했다면 `dotforge_vfx_graph`로도 같은 레시피를 실행할 수 있습니다.

## 에이전트 워크플로우 & 프롬프트 예제

`dotforge`는 **프로젝트 지침 파일**(`AGENTS.md`, `CLAUDE.md`, `GEMINI.md`, `.agents/skills.json`)과 **내장 stdio MCP 서버**(`dotforge mcp`)를 기본 포함합니다.
**Antigravity · Claude Code / Desktop · GPT(Codex CLI / ChatGPT)** 연결 방법은 [docs/llm-integration.md](llm-integration.md)를 참고하세요.

- [설치 지침](install-mcp.md)에 따라 등록한 뒤 실제 도구 목록은 `tools/list`로 확인합니다.

에이전트는 **규칙 확인 → 코드/매니페스트 작성 → 렌더링 → `validate` / `validate-gif` 및 시각 검수 → 파라미터 반복 보정** 순서로 작업합니다. 프롬프트 첫 줄에 `skills/pixel-art/SKILL.md`를 읽도록 안내하면 품질 편차가 크게 줄어듭니다.

### 1. 절차적 2D 씬 & 마감 후처리 (`render` + `--post-ops`)

```text
skills/pixel-art/SKILL.md와 docs/references/06-high-resolution-scenes.md를 읽고,
외부 원화 없이 코드/JSON만으로 512x512, 최대 64색 픽셀아트 풍경 씬을 만들어 줘.

- 테마: 황혼의 아치형 돌다리, 먼 산성과 폭포, 붉은 망토의 기사, 가로등 4개
- 원본 구도 씬(scenes/<name>.json)과 재질/림라이트 후처리(scenes/finishes/<name>.json)를 분리해.
- 필로우 셰이딩을 피하고 명확한 광원 방향(light_dir)과 원경/중경/전경 명도 대비를 유지해.
- 1x Indexed PNG와 2x Nearest-Neighbor 프리뷰를 출력하고,
  validate --max-colors 64 결과를 보고해.
```

> **산출물 예시**: `amber_detail_2x.png`, `torchlit_sanctuary_256.png`

### 2. 16색 / 64색 절차적 VFX (`examples/` 확장)

```text
docs/snk-vfx.md(16색) 또는 docs/retro64-vfx.md(64색)의 규칙을 따라
정수 격자 1x, RGBA 알파 블렌딩 없는 픽셀 VFX를 추가해 줘.

- 대상: 번개 강타(Hitspark 계열, 64x64, 6키프레임)
- 픽셀 인덱스 배열은 한 번만 만들고 팔레트 스왑으로 청색/황색/보라색 3종을 파생해.
- 발광부 외곽선은 생략하고 연기·파편 외곽에만 Sel-Out 1px 테두리를 부여해.
- 스프라이트 시트(1x/2x), 애니메이션 GIF, 오프라인 HTML 프리뷰를 생성하고
  validate와 validate-gif로 색상 상한을 검증해.
```

> **산출물 예시**: `snk_*.gif`, `retro64_*.gif`

### 3. 2D + 3D SDF 하이브리드 회전 장면 (`sdf3d`)

```text
dotforge의 sdf3d/voxel3d 기능을 사용해 256x256, 최대 16색 2D+3D 하이브리드 회전 씬을 만들어 줘.

- 배경 하늘·구름·파도·수면 반사는 2D 레이어로, 등대와 바위섬·부두는 sdf3d로 구성해.
- 깊이 차이 기반 외곽선(outline)을 적용하고 120프레임이 끊김 없이 한 바퀴 루프되도록 해.
- 1x PNG와 2x 회전 GIF를 렌더링하고 validate-gif --max-colors 16을 통과시켜 줘.
```

> **산출물 예시**: `lighthouse_3d_hybrid.gif`, `harbor_shrine_hybrid.gif`

### 4. 사용자 제공 원화 → 도트 변환 (`cycle`)

```text
skills/pixel-art/SKILL.md와 docs/references/09-concept-to-pixel-cycle.md를 참고해서,
내가 준비한 배경/캐릭터 원화(assets/raw/bg.png, assets/raw/char.png)로
640x360, 최대 64색(투명 슬롯 1칸 예약) dotforge cycle 매니페스트를 만들어 줘.

- --stage palette로 팔레트와 palette_swatch_16x.png를 추출해 검수하고,
  불꽃·눈·피부 핵심색은 reserved_colors로 고정해.
- 이후 반드시 --lock-palette로 --stage pixelize와 --stage compose를 실행해.
- 배경과 캐릭터의 orphan4/orphan8 비율을 분리 확인하고,
  qc/<캐릭터>_3x.png와 composite_2x.png를 검수해 dither_strength와 anchor_y를 보정해.
- validate --max-colors 64 통과 여부를 보고해.
```

### 5. 6면 참조도 → 3D 복셀 베이크 (`voxel`) & 서펠 베이크 (`surfel-bake`)

```text
docs/voxel.md를 참고해 직접 준비한 6면 참조도로 256 해상도, 64색 복셀 모델을 베이크해 줘.

- dotforge voxel 명령으로 VOX, 정점색 GLB, voxel3d scene.json을 생성해.
- 정투영 검수 시트(inspection.png)와 report.json의 silhouette_iou를 확인해.
- 정렬 오차가 보이는 뷰는 offset/flip 옵션을 보정해 다시 베이크하고,
  가려져서 추정된 영역을 명시해 줘.
```

### 6. 두 캐릭터 전투 안무 & 리깅 (`timeline` / `rig`)

```text
skills/pixel-art/SKILL.md의 Choreographed Interactions 섹션을 참고해서
두 캐릭터의 짧은 패링·반격 시퀀스를 만들어 줘.

- dotforge_core::timeline을 사용하고 보간 전에 접촉 키 좌표를 먼저 배치해.
- 히트스톱 정지 중에도 불꽃·불티·망토 같은 2차 모션은 계속 진행되게 분리해.
- 전경 광원과 바닥 반사는 render_wet_floor_reflection_masked로 장애물 마스크를 적용해.
- 1x 프레임 시트와 1/4배속 확인용 로컬 HTML 뷰어를 출력하고 접지선·접촉점을 점검해 줘.
```

### 프롬프트 작성 팁

- **해상도와 색상 상한 고정**: `640x360, max_colors=64`처럼 네이티브 격자와 팔레트 제한을 먼저 못 박아야 믹셀(Mixel)과 색 번짐을 막습니다.
- **팔레트 잠금 명시**: 반복 보정 시 반드시 `--lock-palette`를 쓰게 지시하면 색이 매번 흔들리지 않습니다.
- **검수 기준 함께 요구**: “`validate` / `validate-gif` 통과 + 1×·2×·시트 육안 검수 후 문제 수정”을 넣으면 1회 생성으로 끝내지 않고 품질을 끌어올립니다.
- **Godot 4 규격 연동**: 게임 투입용 에셋이라면 [docs/metroidvania-spec.md](metroidvania-spec.md)(640×360, 32×32 타일, 64색, 발바닥 중앙 피벗)를 함께 참조하도록 지정하세요.

## 주요 기능

- **엄격한 Indexed Palette & Oklab 색공간** — `IndexedCanvas`(`u8` 인덱스), `Palette`(투명 슬롯 예약 및 Oklab 지각 거리 매칭), `PLTE`/`tRNS` Indexed PNG 및 정수 Nearest-Neighbor 업스케일 출력
- **2D 래스터 · 디더링 · 보색 · 마감** — 프리미티브/SDF2D, Bayer·Blue Noise·Error Diffusion 등 디더링, `Sel-Out` 아웃라인·고립 픽셀 제거, `cluster_shade`/`rim_light`, 보색 셰이딩·디더링·색수차
- **조명 · 환경 모션 · 리깅** — 2.5D 포인트 라이트·그림자/장애물 마스크 반사, 구름/별/파도/빛줄기/포말, `rig::Bone`/`rig::knee` 역변환 관절 애니메이션, `timeline` 접촉 우선 안무 타임라인
- **원화 → 도트 사이클 (`cycle`)** — 크로마키 추출, 엣지 보존 축소, Oklab k-Means++ 공유 팔레트 잠금(`--lock-palette`), 레이어 분리, 환경 상호작용(접지 그림자·수면 파문), 단계별 QC 리포트
- **3D SDF · 복셀 · 서펠 G-buffer** — 직교 카메라 `sdf3d`(CSG·관절 키프레임), `voxel3d`, `splat3d`(`SRF1`), `billboard3d`, 깊이 기반 `depth_outline`·`beacon_beam_3d`
- **6면도 복셀 & 서펠 베이크** — 6면 참조도 기반 `VOX`/정점색 `GLB`/`voxel3d` 씬 베이크(`voxel`), 2D 원화+깊이/노멀 기반 `SRF1` 서펠 및 Godot 4 `sheet`/`normal`/`depth`/`actor.json` 베이크(`surfel-bake`)
- **자동 품질 검증** — PNG 색상 수·고립 픽셀(`orphan4`/`orphan8`) 검사(`validate`) 및 GIF 팔레트 잠금·프레임 델타·루프 이음새 검사(`validate-gif`)

## 프로젝트 구조

```text
dotforge/
├── .agents/skills.json  # Antigravity 워크스페이스 스킬 자동 등록
├── AGENTS.md            # Codex(GPT) / 범용 코딩 에이전트 지침
├── CLAUDE.md            # Claude Code 지침
├── GEMINI.md            # Antigravity / Gemini CLI 지침
├── crates/
│   ├── dotforge-core/   # IndexedCanvas, Palette, 래스터·디더링·보색·조명·리깅·타임라인·SDF3D/Voxel/Splat 코어
│   └── dotforge-cli/    # dotforge CLI, 내장 MCP 서버(mcp.rs) 및 순수 절차적 VFX 예제(snk_vfx.rs, retro64_vfx.rs)
├── scenes/              # 순수 절차적 JSON 씬 및 후처리(finishes/)
├── tools/               # 범용 6면도 복셀 베이크·깊이·의미 분할 Python 도구 및 로컬 HTML 뷰어·검증 스크립트
├── docs/                # LLM 연결 가이드, 제작 규격, 복셀/VFX 문서, 기술 레퍼런스(references/), 쇼케이스(showcase/)
└── skills/pixel-art/    # 에이전트용 dotforge 제작·검증 규칙 스킬 (SKILL.md)
```

> `/target`, `/output`, `/assets/`(사용자 원화), 비절차적·특정 캐릭터 파생 씬/예제/도구/문서 및 로컬 ML 모델 가중치는 `.gitignore`로 제외됩니다.

## 빠른 시작

### 요구 사항

- 최신 안정 Rust 및 Cargo (Edition 2021 프로젝트)
- 선택 사항:
  - Node.js (일부 `tools/*.cjs` / `*.js` 유틸리티 및 테스트)
  - Python 3.10+ (`voxel` 베이크 및 `tools/voxel_*.py`; 세부 의존성은 [docs/voxel.md](voxel.md) 참고)

### 빌드 및 테스트

```powershell
cargo build --release --locked
cargo test --workspace --locked
```

### 기본 실행 예제

```powershell
# 내장 팔레트 프리셋 조회
cargo run -p dotforge-cli -- palettes

# 샘플 64x64 픽셀아트 데모
cargo run -p dotforge-cli -- demo --out-dir output/demo --scale 8

# 절차적 2D 풍경 + 재질/림라이트 후처리
cargo run -p dotforge-cli -- render scenes/amber_crossing.json --post-ops scenes/finishes/amber.json -o output/amber_detail_1x.png --preview output/amber_detail_2x.png --scale 2

# 2D + 3D SDF 하이브리드 등대 회전 GIF
cargo run --release -p dotforge-cli -- render scenes/twilight_lighthouse_3d_hybrid.json -o output/lighthouse_1x.png --gif output/lighthouse.gif --gif-scale 2

# 16색 / 64색 절차적 VFX 생성
cargo run --release -p dotforge-cli --example snk_vfx
cargo run --release -p dotforge-cli --example retro64_vfx

# PNG / GIF 품질 검증
cargo run -p dotforge-cli -- validate output/amber_detail_1x.png --max-colors 64
cargo run -p dotforge-cli -- validate-gif output/lighthouse.gif --max-colors 16
```

## CLI 명령 요약

| 명령 | 설명 |
| :--- | :--- |
| `dotforge palettes` | 내장 팔레트 프리셋과 색상 수 목록 출력 |
| `dotforge demo` | 64×64 샘플 데모 PNG 및 업스케일 프리뷰 생성 |
| `dotforge render <scene.json> -o <out.png>` | JSON 씬 렌더링 (`--post-ops`, `--preview`, `--scale`, `--gif`, `--gif-scale`, `--sheet`, `--sheet-cols`, `--sheet-step`, `--layers-dir`, `--layer-frames`) |
| `dotforge cycle <*.cycle.json>` | 단계별 원화 → 도트 변환 (`--stage all\|palette\|pixelize\|compose`, `--lock-palette`, `--out-dir`, `--scale`) |
| `dotforge voxel <*.json>` | 6면 참조도 기반 `VOX` / `GLB` / `voxel3d` 씬 베이크 (`--out-dir`, `--python`) |
| `dotforge surfel-bake <*.json>` | 2D 원화(+선택 깊이/노멀) → `SRF1` 서펠 및 Godot 4 시트 번들 베이크 (`--out-dir`) |
| `dotforge lighthouse3d` | Twilight Lighthouse 3D 회전 GIF 단축 명령 (`-o`, `--frames`, `--scale`) |
| `dotforge validate <file.png>` | 1× Indexed PNG 색상 수 및 픽셀아트 규칙 검증 (`--max-colors`, `--json`) |
| `dotforge validate-gif <file.gif>` | GIF 팔레트 잠금·델타·무이음새 루프 검증 (`--max-colors`, `--json`) |
| `dotforge mcp` | Claude · GPT(Codex) · Antigravity 연동용 내장 stdio MCP 서버 실행 (`--cwd`) |

## 문서 안내

- [docs/llm-integration.md](llm-integration.md) — Antigravity · Claude · GPT(Codex/ChatGPT) 연결 및 `dotforge mcp` 설정 가이드
- [docs/metroidvania-spec.md](metroidvania-spec.md) — `dotforge` × Godot 4 메트로베니아 규격 (640×360, 32×32 타일, 64색 팔레트, 내보내기 표준)
- [docs/voxel.md](voxel.md) — 6면 복셀 베이크, 깊이·물리 제약, 부위 분리 및 자동 의미 분할 파이프라인
- [docs/snk-vfx.md](snk-vfx.md) — 16색 절차적 픽셀 VFX 3단계 실습
- [docs/retro64-vfx.md](retro64-vfx.md) — 64색 고전 아케이드 VFX 6대 레퍼런스 실습
- [docs/cycle-interaction.md](cycle-interaction.md) — `cycle` 환경 상호작용(접지 그림자·수면 파문) 옵션
- [skills/pixel-art/SKILL.md](../skills/pixel-art/SKILL.md) — 에이전트용 `dotforge` 제작·검증 규칙
- [docs/references/README.md](references/README.md) — 기하·색상·디더링·셰이딩·애니메이션·고해상도 풍경·`cycle` 종합 레퍼런스
