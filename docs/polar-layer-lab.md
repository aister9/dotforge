# Polar Layer VFX Lab v2 (`dotforge_core::vfx_graph`)

첨부 노트 **「VFX 레이어 쌓기 원리」**의 전체 파이프라인—**정식 엔진 모듈 승격(`dotforge_core::vfx_graph`) → 신규 연산자(`DistortionRing`, `MaskErase`, `LightningArc`, `PetalScatter`, `CutinBand`) → 자연어→JSON 레시피 CLI 렌더 → 수작업 `plum_iaijutsu` 역재현 한계 테스트 → Godot 4 2.5D 분할 시트 & 셰이더 이식**—을 `1×` 정수 격자 / 64색 엄격 락 조건에서 완주한 리포트입니다.

- **코어 모듈 (신규 승격, 의존성 추가 0건)**: [`crates/dotforge-core/src/vfx_graph.rs`](../crates/dotforge-core/src/vfx_graph.rs) (`dotforge-core` 단위 테스트 **57/57 PASS**)
- **CLI / 쇼케이스 러너 (`.gitignore` 예외 등록 완료)**: [`crates/dotforge-cli/examples/polar_layer_lab.rs`](../crates/dotforge-cli/examples/polar_layer_lab.rs)
- **정식 CLI & MCP 도구**: `dotforge vfx-graph` ([`vfx_graph_cmd.rs`](../crates/dotforge-cli/src/vfx_graph_cmd.rs)), `dotforge_vfx_graph` ([`mcp.rs`](../crates/dotforge-cli/src/mcp.rs), [`docs/llm-integration.md`](llm-integration.md))
- **선언형 JSON 레시피 12종**: [`scenes/vfx_recipes/`](../scenes/vfx_recipes/) (코어·실험 9종 + `flame_dance_8`, `cluster_bomb_10`, `cluster_bomb_24`)
- **Godot 4 2.5D 분할 셰이더 & 가이드**: [`tools/godot/polar_slash_25d.gdshader`](../tools/godot/polar_slash_25d.gdshader), [`tools/godot/README.md`](../tools/godot/README.md)
- **인터랙티브 오프라인 뷰어**: [`output/polar_layer_lab/index.html`](../output/polar_layer_lab/index.html) (9개 탭 + `katana_360` 실시간 레이어 ON/OFF/`MaskErase`/Solo 조합기 + JSON 열람 + 3팔레트 스왑)

![Polar Layer VFX Lab v2 3x3 Poster](../output/polar_layer_lab/poster_2x.png)

## 1. 신규 추가 연산자 (`dotforge_core::vfx_graph::LayerKind`)

| 연산자 | 핵심 기능 | 대표 사용 레시피 |
| :--- | :--- | :--- |
| `DistortionRing` | 이미 합성된 프레임 버퍼를 정수 오프셋(`±shift_px`, 회전 트위스트)으로 **실제 픽셀 굴절** (`0` 믹셀·블러 없음) | `03·마법폭발`, `06·빙결발도`, `07·뇌전중력장`, `09·독안개파동` |
| `MaskCutoutArc` + `BlendMode::MaskErase` | 이전 VFX 레이어만 파내 **배경(`bg_lit`)을 그대로 복원하는 네거티브 스페이스 홈** (`Subtract`) | `01·회전베기`, `05·이단참격`, `06·빙결발도`, `08·매화JSON` |
| `BrushStrokes.streak_harmonics` | 2옥타브 나이퀴스트 정합 노이즈 + 코히런트 리본 하모닉 결합 (`B1 vs B2` 대비 극대화) | `01·회전베기`, `05·이단참격`, `06·빙결발도` |
| `LightningArc` | 결정론적 재귀 중점 변위 프랙탈 번개 + 가지 분기 + 프레임 시드 리플 | `07·뇌전중력장` |
| `PetalScatter` | 조각된 **5엽 매화 / 다이아 빙정 / 독포자**를 원호 또는 직선 베기 구간에 방출 | `06·빙결발도`, `08·매화JSON`, `09·독안개파동` |
| `CutinBand` | 전폭 테이퍼 대각선 컷인 밴드 + 내부 블랙 스피드 슬릿 + 순백 코어 + X-글린트 | `08·매화JSON` |
| `PolarBand.scanline_step` | 스캔라인 잔상 에코(`Some(2)`) | `08·매화JSON` |
| `ActorGhost` | `actor` 포즈의 시차 잔상 레이어(위치 오프셋·색조 램프·알파/디더 소멸)를 원하는 깊이 슬롯에 합성 | `flame_dance_8` (11레이어) |
| `ScorchCrater` | 원근 바닥(`y >= floor_y`)에 클리핑된 방사형 균열·잔광 크레이터(냉각→그을음→`Bayer8x8` 루프 소멸) | `cluster_bomb_24` (24레이어) |

### 시퀀스·리깅 확장 (`dotforge_core::vfx_graph`)
- **`ActorKind::RoninDancer`**: [`draw_ronin_dancer`](../crates/dotforge-core/src/vfx_graph.rs#L2511) — 활성 베기 궤적에 동기화되는 2-bone IK 검무 리깅 및 머플러 물리 처짐/S-커브 흔들림.
- **`ImpactSpec` + [`render_recipe_sequence`](../crates/dotforge-core/src/vfx_graph.rs#L3094)**: 히트스탑 정지 홀드(`hitstop_hold_frames`), 국부 대각 플래시(`flash_frames`, 스트로빙 억제), 정수 미세 진동(`shake_px`). `dotforge vfx-graph`, `dotforge_vfx_graph` MCP, `polar_layer_lab` 단일/전체 실행 모두 동일 시퀀스 파이프라인을 사용합니다.

## 2. 9대 레시피 검증 결과 (`max_colors = 64`, 경고 0건)

| 레시피 | 출처 / 핵심 | 시트 색 / `4o` / `8o` | GIF (`21f`) 최대색 / `Δmax` / Seam | 판정 |
| :--- | :--- | :---: | :---: | :---: |
| `01·회전베기` (`katana_360`) | 코어 · 2.5D 분할 + `MaskErase` 홈 + 수묵 하모닉 | `49c / 9.85% / 2.36%` | `42c / 15.8% / 0.00×` | **PASS** |
| `02·역행마법진` (`chrono_sigil`) | 코어 · `RuneClock` 시계 눈금·시침/분침 + 흡수 입자 | `28c / 8.83% / 2.09%` | `26c / 19.3% / 0.00×` | **PASS** |
| `03·마법폭발` (`arcane_nova`) | 코어 · 응축→플라즈마 코어→정수 굴절 링→연기 | `31c / 9.14% / 2.79%` | `28c / 22.2% / 0.00×` | **PASS** |
| `04·블랙홀` (`void_blackhole`) | 코어 · 강착 원반 와류 + 중력 렌즈 + 광자링 루프 | `24c / 12.13% / 4.82%` | `24c / 5.3% / 0.00×` | **PASS** |
| `05·이단참격` (`ember_crescent`) | 코어 · 시차 이중 궤적 + `MaskErase` + 교점 플래시 | `38c / 10.42% / 2.25%` | `35c / 20.5% / 0.00×` | **PASS** |
| `06·빙결발도` (`frost_shatter`) | **순수 JSON** · 달 굴절 `DistortionRing` + 빙정 파편 | `27c / 8.85% / 1.97%` | `26c / 20.0% / 0.00×` | **PASS** |
| `07·뇌전중력장` (`tempest_chain`) | **순수 JSON** · `LightningArc` + 중력 와류·굴절 | `24c / 14.80% / 4.72%` | `24c / 12.4% / 0.00×` | **PASS** |
| `08·매화JSON` (`plum_iaijutsu_json`) | **순수 JSON 역재현** · `CutinBand` + 스캔라인 + 5엽 매화 | `37c / 9.23% / 2.46%` | `37c / 23.1% / 0.00×` | **PASS** |
| `09·독안개파동` (`poison_miasma`) | **순수 JSON** · 독안개 + 굴절 링 + 상승 포자 | `15c / 10.21% / 2.50%` | `15c / 22.7% / 0.00×` | **PASS** |

- **3×3 포스터 (`576×336`)**: `60 / 64c`, `4-conn 14.48%`, `8-conn 4.26%` — **PASS**
- **A/B 가설 시트 v2 (`384×448`)**: `47 / 64c`, `4-conn 16.85%`, `8-conn 3.60%` — **PASS** (`B1` 등방성 뭉침 vs `B2` 수묵 하모닉+`MaskErase` 홈 대비 명확)
- **Godot 4 2.5D 분할 투명 시트 (`katana_360`, `frost_shatter`, `plum_iaijutsu_json`)**:
  - `katana_360_back_sheet.png` (`960×448`): `25 / 64c`, `8-conn 0.33%` — **PASS**
  - `katana_360_front_sheet.png` (`960×448`): `24 / 64c`, `8-conn 0.42%` — **PASS**
- **3팔레트 208프레임 릴 GIF (`384×224`, `20fps`)**: [Crimson](showcase/polar_lab_crimson_reel.gif) · [Azure](showcase/polar_lab_azure_reel.gif) · [Jade](showcase/polar_lab_jade_reel.gif) 모두 `42 / 64c`, `avg 9.57%`, `delta_max 23.14%`, `seam 0.00×` — **PASS**
- **단독 `--recipe` CLI 실행 검증** (`frost_shatter.json`, `--palette azure --split-layers`): `output/polar_recipe_cli/frost_shatter_anim.gif` (`31 / 64c`, `delta_max 17.58%`, `seam 0.00×`) — **PASS**

## 3. 한계 테스트: 수작업 `plum_iaijutsu` vs 순수 JSON `plum_iaijutsu_json`

비교 이미지: `output/polar_layer_lab/plum_handcrafted_vs_graph_2x.png` (`Cut-In | Bloom | pure JSON Graph`)

- **JSON 그래프만으로 재현 성공한 요소**: 대각선 붉은 컷인 밴드 + 내부 스피드 슬릿 + 순백 코어선 + 시안 X-글린트, 스캔라인 잔상 원호, `MaskErase` 붓결 홈, 5엽 매화 직선 개화, 달 배경, 시차 스파크, 루프 말미 완전 소멸(`life: 0.36` JSON 1줄 수정으로 **재컴파일 없이** 잔존 매화 해결).
- **여전히 수작업 코드가 앞서는 영역 (솔직한 경계)**: 캐릭터의 역동적 발도 포즈 전환, 두 동강 나는 석주 프롭/고유 서사 연출, 컷인 반전 홀드의 수제작 타이밍. 즉, **보편 VFX 문법과 연출 변주는 `VfxRecipe` JSON으로 80%+ 커버하고, 핵심 보스·컷신 서사 기믹만 커스텀 러스트/타임라인으로 보강**하는 하이브리드 구조가 최적입니다.

## 4. 쇼케이스 GIF & 실행 명령

- 개별 GIF 9종: [`katana_360`](showcase/polar_lab_katana_360.gif) · [`chrono_sigil`](showcase/polar_lab_chrono_sigil.gif) · [`arcane_nova`](showcase/polar_lab_arcane_nova.gif) · [`void_blackhole`](showcase/polar_lab_void_blackhole.gif) · [`ember_crescent`](showcase/polar_lab_ember_crescent.gif) · [`frost_shatter`](showcase/polar_lab_frost_shatter.gif) · [`tempest_chain`](showcase/polar_lab_tempest_chain.gif) · [`plum_json`](showcase/polar_lab_plum_json.gif) · [`poison_miasma`](showcase/polar_lab_poison_miasma.gif)

```powershell
# 코어 단위 테스트 (57/57)
cargo test --offline -p dotforge-core

# 전체 9종 쇼케이스 + Godot 4 2.5D 분할 시트 + 3팔레트 릴 생성
cargo run --release --offline -p dotforge-cli --example polar_layer_lab

# 정식 CLI로 단일 JSON 레시피 렌더 (러스트 수정 0줄)
target\release\dotforge.exe vfx-graph scenes\vfx_recipes\flame_dance_8.json --out-dir output\flame_dance_8 --palette crimson --split-layers --json
target\release\dotforge.exe vfx-graph scenes\vfx_recipes\cluster_bomb_24.json --out-dir output\cluster_bomb_24 --palette crimson --split-layers --json
```

## 5. 응용 검증: 염무 8연격 (`flame_dance_8.json`)

- **레시피**: [`scenes/vfx_recipes/flame_dance_8.json`](../scenes/vfx_recipes/flame_dance_8.json) (`actor: "ronin_dancer"`, `frame_count: 60`, **8궤적 · 71레이어**, `actor_ghost` 11개)
- **단계별 진화**:
  1. 정적 낭인 버전 (`49f`): [홍련](showcase/flame_dance_8_crimson.gif) · [청염](showcase/flame_dance_8_azure.gif) · [비취](showcase/flame_dance_8_jade.gif)
  2. 동적 2-bone IK 칼춤 리깅 (`49f`): [홍련](showcase/flame_dance_8_rigged_crimson.gif) · [청염](showcase/flame_dance_8_rigged_azure.gif) · [비취](showcase/flame_dance_8_rigged_jade.gif)
  3. 피니셔 직전 정적 *마(間)* 추가 (`61f`): [홍련](showcase/flame_dance_8_ma_crimson.gif) · [청염](showcase/flame_dance_8_ma_azure.gif) · [비취](showcase/flame_dance_8_ma_jade.gif)
  4. 최종본 — 11 `ActorGhost` 잔상 + `ImpactSpec` 히트스탑(`hitstop_frame: 44`, `hold: 3`, `flash: 2`, `shake_px: 1`, `64f @ 20fps`): [홍련](showcase/flame_dance_8_final_crimson.gif) · [청염](showcase/flame_dance_8_final_azure.gif) · [비취](showcase/flame_dance_8_final_jade.gif)
- **최종본 검증 (`max_colors = 64`, 경고 0건)**:
  - `crimson`: `64f / 37c / avg 11.42% / Δmax 43.26% / seam 0.00% (0.00x)` — **PASS**
  - `azure`: `64f / 36c / avg 11.26% / Δmax 37.73% / seam 0.00% (0.00x)` — **PASS**
  - `jade`: `64f / 39c / avg 11.17% / Δmax 36.95% / seam 0.00% (0.00x)` — **PASS**

## 6. 응용 검증: 클러스터 폭격 (`cluster_bomb_10.json` · `cluster_bomb_24.json`)

### `cluster_bomb_10` (`N=10`)
- **레시피**: [`scenes/vfx_recipes/cluster_bomb_10.json`](../scenes/vfx_recipes/cluster_bomb_10.json) (`frame_count: 68`, **11궤적 · 66레이어**, `distortion_ring` 3개, `hitstop_frame: 49`, `hold: 3`, `flash: 2`, `shake_px: 1`)
- **쇼케이스 GIF (`384×224`, `72f @ 20fps`)**: [Crimson](showcase/cluster_bomb_10_crimson.gif) · [Azure](showcase/cluster_bomb_10_azure.gif) · [Jade](showcase/cluster_bomb_10_jade.gif)
  - `crimson`: `30c / avg 10.10% / Δmax 37.39% / seam 0.00% (0.00x)` — **PASS**
  - `azure`: `29c / avg 9.87% / Δmax 32.71% / seam 0.00% (0.00x)` — **PASS**
  - `jade`: `30c / avg 9.97% / Δmax 33.24% / seam 0.00% (0.00x)` — **PASS**

### `cluster_bomb_24` (`N=24` 고속 연쇄 + `ScorchCrater`)
- **레시피**: [`scenes/vfx_recipes/cluster_bomb_24.json`](../scenes/vfx_recipes/cluster_bomb_24.json) (`frame_count: 64`, **25궤적 · 177레이어**, `scorch_crater` 24개, `distortion_ring` 6개, `hitstop_frame: 37`, `hold: 3`, `flash: 2`, `shake_px: 1`)
- **쇼케이스 GIF (`384×224`, `68f @ 20fps`)**: [Crimson](showcase/cluster_bomb_24_crimson.gif) · [Azure](showcase/cluster_bomb_24_azure.gif) · [Jade](showcase/cluster_bomb_24_jade.gif)
  - `crimson`: `33c / avg 10.91% / Δmax 43.85% / seam 0.00% (0.00x)` — **PASS**
  - `azure`: `30c / avg 10.73% / Δmax 39.03% / seam 0.00% (0.00x)` — **PASS**
  - `jade`: `32c / avg 10.71% / Δmax 39.30% / seam 0.00% (0.00x)` — **PASS**
- **Godot 4 2.5D 분할 투명 시트 (`960×1568`, `max_colors = 64`)**:
  - `output/cluster_bomb_24/godot_export/cluster_bomb_24_back_sheet.png`: `10 / 64c / 4o 2.54% / 8o 0.67%` — **PASS**
  - `output/cluster_bomb_24/godot_export/cluster_bomb_24_front_sheet.png`: `16 / 64c / 4o 1.29% / 8o 0.82%` — **PASS**
