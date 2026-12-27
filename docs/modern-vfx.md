# 최신 도트 VFX 3대 레퍼런스 프로토타입 (64색 잠금)

> **제작 방식** · 에이전트로 연출 기법을 분석해 코드로 구현했습니다. dotforge 팀은 참고 자료를 AI 모델 훈련이나 미세조정에 사용하지 않았습니다. [자세한 설명](reference-use.md)

[64색 고전 도트 VFX 구현](retro64-vfx.md)에 이어, 최신 모던 인디 도트 게임의 대표 VFX 문법 3종을 **인덱스 팔레트 상한 64색(`0..63`)**, **정수 격자 `1×`**, **RGBA 알파 블렌딩 없음** 조건으로 `dotforge` 엔진에 직접 구현했습니다.

- 구현 코드: [modern_vfx.rs](../crates/dotforge-cli/examples/modern_vfx.rs)
- 인터랙티브 뷰어 (오프라인 `file://` 단독 실행): `output/modern_vfx/index.html`
- 검증 메타데이터: `output/modern_vfx/manifest.json`

## 3단계 요약

| 단계 | 레퍼런스 | 규격 | 핵심 연출 및 사용 엔진 API |
| :--- | :--- | :--- | :--- |
| 1 · 네온 검기 + 홀로그램 잔상 | Blade Chimera (Team Ladybug) | `160×104` × 16f × 3팔레트 | 스캔라인 3단 홀로그램 잔상 + 시안/마젠타 이중 초승달 검기(`draw_crescent_arc`) + 옵시디언 드론 절단 + `apply_point_light` / `render_wet_floor_reflection_masked` / `apply_emissive_bloom` |
| 2 · 레이캐스트 광원 / 포그 / 물보라 | Animal Well (Billy Basso) | `160×112` × 16f × 3팔레트 | `apply_point_light(cast_shadows=true, soft_radius=1.6, Bayer8x8)` 석재·이끼 색조 분리 이중 조명 패스 + `apply_dynamic_rim_light` + `fbm` 바닥 안개·부유 먼지 + 곡선 물보라 크라운·리플 왜곡 반사 |
| 3 · 슬래시 임팩트 / 반전 컷인 / 색수차 | Katana Zero (Askiisoft) | `160×96` × 16f × 3팔레트 | 시네마 레터박스 + 정지 빗방울 + 전폭 테이퍼 크림슨/칠흑 컷인 반전 프레임 + `complement::ChromaticAberration` 방사형 보색 분리 + 지연 상체 슬라이드 절단 + 바닥 반사 |

## 검증 결과 (`max_colors = 64`)

| 단계 | 스테이지 시트 (`1×`) | 시트 색상 | 8방향 고립 픽셀 | GIF 프레임 / 최대색 | 최대 델타 | 루프 경계 비 | 판정 |
| :--- | :--- | :---: | :---: | :---: | :---: | :---: | :---: |
| 1단계 | `blade_chimera_stage_sheet.png` | 50 | 3.59% (VFX `0.23%`) | 33f / 47c | 38.8% | 0.00× | **PASS** |
| 2단계 | `animal_well_stage_sheet.png` | 55 | 3.46% | 33f / 49c | 35.5% | 0.00× | **PASS** |
| 3단계 | `katana_zero_stage_sheet.png` | 52 | 2.51% | 30f / 39c | 41.0% | 0.00× | **PASS** |

## 주요 시각 튜닝 포인트

- **Blade Chimera**: 원형 마젠타 `PointLightSpec`로 생기던 보라색 원반과 과포화된 흰 드론 박스를 제거하고, 좁은 `lut_add` 초승달 잔광과 옵시디언 드론 + 순백 절단선으로 가독성을 확보했습니다.
- **Animal Well**: 빛의 궤적을 석주 사이 개방 공간(`lx ∈ [54, 106]`)으로 잡아 블랙아웃 프레임을 없애고, **석재와 이끼에 별도 `palette_subset` 이중 조명 패스**를 적용해 암벽 위의 녹색 디더 잡점을 제거했습니다. 직선 3갈래 물보라는 곡선 테이퍼 리본 크라운으로 교체하고, 루프 경계 전에 파문을 소멸시켜 `seam = 0.00×`를 달성했습니다.
- **Katana Zero**: 정지 빗방울을 `emissive_bloom` 대상 인덱스(`13`)에서 분리(`25`)해 하늘의 사각 붉은 후광을 없앴으며, 컷인 반전 프레임을 화면 좌우 끝까지 뻗는 테이퍼 크림슨 밴드 + 검은 스피드 쐐기 컷으로 개선했습니다. `ChromaticAberration`을 타격 구역(`[44, 24, 92, 50]`)에 집중해 배경 유리창의 색 번짐 잡음을 차단했습니다.

## 재생성 명령

```powershell
cargo run --release --offline -p dotforge-cli --example modern_vfx
```

쇼케이스 GIF:
- [modern_blade_chimera.gif](showcase/modern_blade_chimera.gif)
- [modern_animal_well.gif](showcase/modern_animal_well.gif)
- [modern_katana_zero.gif](showcase/modern_katana_zero.gif)
