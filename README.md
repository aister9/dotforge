# dotforge

코드로 **한 픽셀씩 직접 렌더링**하고, **엄격한 색상 수 제한**(Indexed Palette, 최대 256색 / 기본 ≤64색)을 강제하는 Rust 기반 픽셀아트 렌더링 엔진·CLI 및 에이전트 워크플로우 프로젝트입니다.

`skills/pixel-art/SKILL.md` 규칙을 따르는 코딩 에이전트와 함께 2D 씬, 절차적 VFX, 3D SDF·복셀·서펠(`SRF1`) G-buffer, 원화→도트 변환(`cycle`), 6면도 복셀 베이크(`voxel`)를 **생성 → 검증 → 반복 보정**할 수 있습니다.

> `dotforge`는 독립 오픈소스 프로젝트이며 `pixellab.ai` 등 타 서비스와 무관합니다. 문서 내 일부 상용 게임 명칭은 기법·팔레트 제약의 비공식 스타일 참고로만 언급합니다.

## 산출물 쇼케이스

> 아래 15개 이미지·GIF(`docs/showcase/`)는 **외부 원화 없이 100% 코드·수식·JSON으로 직접 렌더링한 절차적 산출물**입니다.

### 2D 절차적 씬 · 조명 · 보색 연구

| 풍경 + 마감 후처리 (512×512, 64색, 2×) | 2D 레이캐스트 그림자 & 광원 (256×256, 2×) | 보색 셰이딩 · 디더링 · 색수차 (4×) |
| :---: | :---: | :---: |
| ![Amber Crossing](docs/showcase/amber_detail_2x.png) | ![Torchlit Sanctuary](docs/showcase/torchlit_sanctuary_256.png) | ![Complementary Showcase](docs/showcase/complementary_showcase.png) |
| `scenes/amber_crossing.json` + `finishes/amber.json` | `scenes/torchlit_sanctuary_256.json` | `scenes/complementary_showcase.json` |

### 2D + 3D SDF 하이브리드 회전

| 황혼의 등대 하이브리드 (256×256, 16색, 2×) | 해안 사당 하이브리드 (400×400, 48f) |
| :---: | :---: |
| ![Lighthouse 3D Hybrid](docs/showcase/lighthouse_3d_hybrid.gif) | ![Harbor Shrine Hybrid](docs/showcase/harbor_shrine_hybrid.gif) |
| `scenes/twilight_lighthouse_3d_hybrid.json` | `scenes/harbor_shrine_hybrid.json` |

### 16색 절차적 VFX (`snk_vfx`)

| 폭발 (4계층 `smin` 스모그) | 히트스파크 MAX (팔레트 스왑) | 검기 · 蒼刃 (Cyan) | 검기 · 紅蓮 (Crimson) |
| :---: | :---: | :---: | :---: |
| ![Explosion VFX](docs/showcase/snk_explosion.gif) | ![Hitspark MAX](docs/showcase/snk_hitspark_max.gif) | ![Slash Cyan](docs/showcase/snk_slash_cyan.gif) | ![Slash Crimson](docs/showcase/snk_slash_crimson.gif) |

### 64색 고전 아케이드 VFX (`retro64_vfx` — Oklab LUT · 팔레트 사이클링)

| 다색 화염 · 보색 프린지 | 차징 · 동심원 패링 링 | 고딕 마법진 · 빛기둥 |
| :---: | :---: | :---: |
| ![Soul Flame](docs/showcase/retro64_soul_flame.gif) | ![Parry Ring](docs/showcase/retro64_parry_ring.gif) | ![Gothic Sigil](docs/showcase/retro64_gothic_sigil.gif) |

| 정령 소환 · 팔레트 사이클링 | 대지 균열 · 흑연 3계층 | 왜곡 레이저 · 연쇄 폭발 |
| :---: | :---: | :---: |
| ![Elemental Cycle](docs/showcase/retro64_elemental_cycle.gif) | ![Terrain Breach](docs/showcase/retro64_terrain_breach.gif) | ![Treasure Laser](docs/showcase/retro64_treasure_laser.gif) |

## 에이전트 워크플로우 & 프롬프트 예제

`dotforge`는 **프로젝트 지침 파일**(`AGENTS.md`, `CLAUDE.md`, `GEMINI.md`, `.agents/skills.json`)과 **내장 stdio MCP 서버**(`dotforge mcp`)를 기본 포함합니다.
**Antigravity · Claude Code / Desktop · GPT(Codex CLI / ChatGPT)** 연결 방법은 [docs/llm-integration.md](docs/llm-integration.md)를 참고하세요.

- **지침 자동 로드**: 저장소를 열기만 하면 `AGENTS.md`(Codex/범용), `CLAUDE.md`(Claude Code), `GEMINI.md` + `.agents/skills.json`(Antigravity/Gemini CLI)이 자동 인식됩니다.
- **내장 MCP 도구**: `cargo build --release` 후 `dotforge mcp --cwd <저장소 경로>`를 등록하면 `dotforge_palettes`, `dotforge_render`, `dotforge_cycle`, `dotforge_validate`, `dotforge_validate_gif`, `dotforge_voxel`, `dotforge_surfel_bake` 7개 도구가 바로 노출됩니다.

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
- **Godot 4 규격 연동**: 게임 투입용 에셋이라면 [docs/metroidvania-spec.md](docs/metroidvania-spec.md)(640×360, 32×32 타일, 64색, 발바닥 중앙 피벗)를 함께 참조하도록 지정하세요.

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

- Rust toolchain (Edition 2021)
- 선택 사항:
  - Node.js (일부 `tools/*.cjs` / `*.js` 유틸리티 및 테스트)
  - Python 3.10+ (`voxel` 베이크 및 `tools/voxel_*.py`; 세부 의존성은 [docs/voxel.md](docs/voxel.md) 참고)

### 빌드 및 테스트

```powershell
cargo build --release
cargo test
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

- [docs/llm-integration.md](docs/llm-integration.md) — Antigravity · Claude · GPT(Codex/ChatGPT) 연결 및 `dotforge mcp` 설정 가이드
- [docs/metroidvania-spec.md](docs/metroidvania-spec.md) — `dotforge` × Godot 4 메트로베니아 규격 (640×360, 32×32 타일, 64색 팔레트, 내보내기 표준)
- [docs/voxel.md](docs/voxel.md) — 6면 복셀 베이크, 깊이·물리 제약, 부위 분리 및 자동 의미 분할 파이프라인
- [docs/snk-vfx.md](docs/snk-vfx.md) — 16색 절차적 픽셀 VFX 3단계 실습
- [docs/retro64-vfx.md](docs/retro64-vfx.md) — 64색 고전 아케이드 VFX 6대 레퍼런스 실습
- [docs/cycle-interaction.md](docs/cycle-interaction.md) — `cycle` 환경 상호작용(접지 그림자·수면 파문) 옵션
- [skills/pixel-art/SKILL.md](skills/pixel-art/SKILL.md) — 에이전트용 `dotforge` 제작·검증 규칙
- [docs/references/README.md](docs/references/README.md) — 기하·색상·디더링·셰이딩·애니메이션·고해상도 풍경·`cycle` 종합 레퍼런스

## 라이선스

[MIT License](LICENSE) — 이 저장소의 **엔진 코드, 도구, 문서 및 포함된 순수 절차적 산출물**(`docs/showcase/`)에 적용됩니다. 사용자가 `cycle` / `voxel` / `surfel-bake` 명령에 직접 입력하는 외부 이미지의 저작권 및 이용약관 책임은 각 사용자에게 있습니다.
