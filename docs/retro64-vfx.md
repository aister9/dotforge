# 64색 고전 도트 VFX 6종 연출 분석과 구현 (v2 클린 클러스터 리빌드)

> **제작 방식** · 에이전트로 연출 기법을 분석해 코드로 구현했습니다. dotforge 팀은 참고 자료를 AI 모델 훈련이나 미세조정에 사용하지 않았습니다. [자세한 설명](reference-use.md)

기존 [SNK 네오지오 16색 VFX 구현](snk-vfx.md)에 이어, **인덱스 팔레트 상한 64색(`0..63`)**, **정수 격자 `1×`**, **RGBA 알파 블렌딩 없음** 제약 안에서 서로 다른 고전 아케이드/콘솔 VFX 문법 6종을 절차적으로 구현·리빌드한 실습입니다.

- 구현 코드: [retro64_vfx.rs](../crates/dotforge-cli/examples/retro64_vfx.rs)
- 인터랙티브 뷰어 (오프라인 `file://` 단독 실행): `output/retro64_vfx/index.html`
- 검증 메타데이터: `output/retro64_vfx/manifest.json`

## v1 → v2 미학 리빌드 핵심 (왜 더 예뻐졌는가)

v1을 `snk_vfx`와 나란히 비교한 결과, 64색을 썼는데도 덜 예뻤던 원인은 명확했습니다.

1. **과도한 Bayer 디더 안개 제거**: 피크 발광 구간에서 `4×4 Bayer` 하프톤 구름과 원형 패치를 전면 제거하고, **선명한 단색 계단 클러스터 + `lut_add`/`lut_tint` 유리광 밴드**로 정리 (`8방향 고립 픽셀` 최대 `28×` 감소: `treasure_laser` `1.41% → 0.05%`, `elemental_cycle` `3.27% → 0.15%`, `soul_flame` `3.65% → 0.32%`)
2. **기하 원/직선 → 칼리그래픽 곡선 프리미티브**: `draw_tapered_ribbon`(연속 테이퍼 쿼드 리본), `draw_crescent_arc`(0→굵은 선단→0 초승달 아크), `draw_feather`(곡선 깃털), `draw_faceted_crystal`(4면 컷 수정), `12점 Bezier 물보라 아크` 도입
3. **덩어리 `smin` 감자 연기 → SNK급 4계층 청키 구름**: `terrain_breach`는 개별 동선·지연·회전을 가진 11개 깊이 정렬 청키 구름(`paint_chunky_smoke_puff`) + 하부 마그마 반사로 교체, `soul_flame`은 회색 연기 모자를 걷어내고 8갈래 비대칭 S커브 화염 혀로 정리
4. **미니멀 암부 스테이지 & `NaN` 원점 버그 수정**: 과밀한 배경 장식을 비우고, `(t * PI).sin().powf(...)`의 부동소수점 음수 `NaN`으로 `draw_feather` 끝점이 `(0, 0)`으로 튀던 버그를 `.max(0.0)`으로 차단

## 6단계 요약

| 단계 | 레퍼런스 | 규격 | 핵심 연출 |
| :--- | :--- | :--- | :--- |
| 1 · 소울 파이어 로터스 | Darkstalkers (CPS-2) | `128×112` × 14f × 3팔레트 | 도메인 워프 상승 난류 화염(`render_advected_fire`, `Bayer4x4`) + `apply_point_light` 시안 조명 + `apply_emissive_bloom` + 바닥 반사 |
| 2 · 가몬 패링 링 | SF3 3rd Strike + Mega Man Zero | `120×120` × 14f × 3팔레트 | 스카프 검객 실루엣 + 4갈래 초승달 수렴 → 1틱 팔각 섬광 → 4분할 가몬 링 & 3D 기울임 링 |
| 3 · 성광 기둥·마법진·깃털 | SotN + Valkyrie + Legend of Mana | `160×128` × 16f × 3팔레트 | `lut_tint` 3단 고스트 잔상 + 중앙 란셋 창 위 `lut_add` 유리 커튼 기둥 + 이중 금빛 나선 + 곡선 깃털 |
| 4 · 수정 연꽃 & 이중 나선 수류 | SD3 + Chrono Trigger + Golden Sun | `160×120` × 16f × 3팔레트 | 수평 4모드 밤하늘 + 4면 컷 수정 공전 + 연속 3D 이중 나선 리본(`Discrete` 사이클링) + Bezier 물보라 |
| 5 · 해안 화산 분출 & 청키 흑연 | BoF IV + In the Hunt + SNK 4층 | `144×112` × 16f (35t 루프) | `Bayer8x8` 하늘·해양/현무암 균열 협곡 + 도메인 워프 상승 난류 화염(`render_advected_fire`) + 화염 림 먼지·청키 구름 + `fbm` 물보라 + `apply_point_light`·기포 마스킹 수면 반사·`apply_emissive_bloom` |
| 6 · 이중 나선 플라즈마 캐논 | Gunstar Heroes / Alien Soldier | `160×96` × 14f × 3팔레트 | 순백 나팔형 코어 + 시안/마젠타 브레이드 이중 나선 + 보스 1틱 백색 플래시 + 별 왕관 4연쇄 폭발 |

## 검증 결과 (`max_colors = 64`)

| 단계 | 스테이지 시트 (`1×`) | 시트 색상 | 8방향 고립 픽셀 | 피크 VFX 색상 / 고립 | GIF 프레임 / 최대색 | 최대 델타 | 루프 경계 비 | 판정 |
| :--- | :--- | :---: | :---: | :---: | :---: | :---: | :---: | :---: |
| 1단계 | `soul_flame_stage_sheet.png` | 37 | 9.17%* | 13c / **0.61%** | 28f / 31c | 41.9% | 0.00× | **PASS** |
| 2단계 | `parry_ring_stage_sheet.png` | 27 | 3.13% | 7c / **0.22%** | 31f / 21c | 39.0% | 0.62× | **PASS** |
| 3단계 | `gothic_sigil_stage_sheet.png` | 46 | **0.23%** | 19c / **0.25%** | 35f / 36c | 41.6% | 0.89× | **PASS** |
| 4단계 | `elemental_cycle_stage_sheet.png` | 42 | **0.15%** | 15c / **0.11%** | 31f / 27c | 44.3% | 0.20× | **PASS** |
| 5단계 | `terrain_breach_stage_sheet.png` | 57 | 8.20%* | 29c / **0.61%** | 35f / 53c | 34.7% | 0.00× | **PASS** |
| 6단계 | `treasure_laser_stage_sheet.png` | 32 | **0.05%** | 14c / **0.04%** | 25f / 25c | 30.2% | 1.18× | **PASS** |

> `*` 1·5단계 스테이지 시트의 8방향 고립 픽셀 비율은 배경과 `apply_point_light` / `apply_emissive_bloom`의 의도적인 `Bayer4x4`·`Bayer8x8` 오더드 디더링 결과이며, 순수 VFX 스프라이트(`peak_vfx`)의 고립 비율은 `0.61%` / `0.61%`입니다.

## v3 클로즈업 보정 요약 (화염·지형·디더링·광원)

- `terrain_breach_closeup_4x.png` 및 `soul_flame_closeup_4x.png`(`4×` 정수 확대)에서 확인한 단색 줄무늬·계단형 가시·광원 부재 문제를 수정했습니다.
- **엔진 광원·반사·블룸 실연동**: `dotforge_core::lighting::{apply_point_light, apply_emissive_bloom}` 및 `dotforge_core::warp::render_wet_floor_reflection_masked`(기포 오클루더 마스킹 포함)를 1·5단계 최종 합성에 직접 적용했습니다.
- **도메인 워프 상승 난류 화염 (`render_advected_fire`)**: 직선 가시나 구슬 뭉침 대신, 둥근 바닥 티어드롭 밀도장을 상승 스크롤 `fbm`으로 도메인 워프해 혀가 휘감기고 꼬리며 뜯겨 나가는 유기적 실루엣과 `dither_ramp_pixel(..., OrderedMatrix::Bayer4x4)` 내부 그라디언트를 구현했습니다.

## 재생성 명령

```powershell
cargo run --release --offline -p dotforge-cli --example retro64_vfx
```

쇼케이스 GIF(`docs/showcase/retro64_*.gif`)와 오프라인 인터랙티브 뷰어(`output/retro64_vfx/index.html`)가 모두 v2 산출물로 갱신되어 있습니다.
