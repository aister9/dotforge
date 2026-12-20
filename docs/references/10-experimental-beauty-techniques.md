# 10. 실험적 픽셀아트 미학 기법 아카이브 (`experimental`)

> [!IMPORTANT]
> 이 문서와 구현 모듈([`dotforge_core::experimental`](../../crates/dotforge-core/src/experimental.rs))은 **현재 사용 중인 `skills/pixel-art/SKILL.md`, CLI, MCP, JSON/DSL 파이프라인 및 기본 동작에일절 간섭하지 않도록 격리 저장**한 실험 아카이브입니다. 기존 파이프라인 승격은 별도 결정 후 진행합니다.

---

## 분류 및 실측 결과 요약 (`beauty_lab` V2 검증 기준)

| 상태 | 기법 | 구현 함수 (`dotforge_core::experimental`) | 실측 지표 (`validate` / `validate-gif`) | 핵심 발견 & 주의점 |
| :--- | :--- | :--- | :--- | :--- |
| **즉시 가능** | **Internal Auto-AA** (내부 경계 계단 완화) | `apply_internal_auto_aa` | 스프라이트 45/64색, 8c `3.49%` (PASS) | `bg_index` 인접 외곽은 건드리지 않아 헤일로(Halo) 없음. Oklab 중간색 존재 시에만 1px 삽입. |
| **즉시 가능** | **Broken Sel-Out Outline** (방향성 외곽선/끊김) | `apply_broken_selout_outline` | 상동 (PASS) | 주광원 정면 능선 외곽을 끊어내고, 그림자 쪽은 깊은 남색 계열로 치환해 단색 검정보다 부드럽고 입체적. |
| **즉시 가능** | **Feature-Guarded Anisotropic Kuwahara** | `anisotropic_kuwahara_guarded` | 원화 96×96(32색): A 8c `22.4%` → B `17.8%` (84ms) | **필수 가드:** 일반 Kuwahara는 눈/가는 선을 지우므로, 저명도(`l < 0.24`)·고경사(`grad > 0.34`) 영역 원본 보존 가드 필수. |
| **즉시 가능** | **Dual-Grid Autotiling** (Oskar Stålberg / Marching Squares) | `dual_grid_signed_field` | 9/64색, 4c `0.54%`, 8c **`0.08%`** (PASS) | 0.5타일 오프셋 + 5종 정규 타일 회전으로 15상태 전부 커버. 직교 타일 대비 해안선·절벽·거품·웅덩이 품질 상승 폭 최상위. |
| **즉시 가능** | **PC-98 인터로킹 램프 & 방향성 해칭** | `pc98_best_palette_pair`, `hatch_threshold_etf` | 16/16색, 4c **`4.2%`** (Bayer `40.5%` 대비 약 10배 감소), 8c `1.99%` (PASS) | 하이라이트 코어(`t < 0.10`, `t > 0.90`) 보호 + 하늘 수평 스캔라인 + 곡면 방향성 해칭 조합이 16색에서 가장 깔끔. |
| **즉시 가능** | **CRT/NTSC 광학 혼합 검수 프리뷰** (검수 전용) | `render_crt_ntsc_preview_rgb` | 1× 원본 PNG 불변, 4× RGB 비교용 | 50% 체커보드·1px 세로줄이 의도한 중간색으로 광학 혼합되는지 확인하는 전용 프리뷰. 최종 1× 인덱스 PNG 대체 금지. |
| **튜닝 필요** | **2D Radiance Cascades GI + 수면 코스틱** | `build_sdf_jfa`, `compute_radiance_cascades_2d`, `sample_water_caustic` | 34/64색, 8c `11.98%` → **`4.93%`** (WARN 해소), GIF 16f Seam `1.07x` (PASS) | **튜닝 과제:** `dirs0=4`에서 밝은 소형 광원 주변 동심원 **링잉(ringing)** 발생, 128×96 CPU 기준 `~424ms`. 저주파 사인 기반 코스틱은 정전기 노이즈 없이 깔끔. |
| **튜닝 필요** | **채도 가드 Terminator / SSS / Bounce Rim** | `shade_terminator_sss_bounce` | 스프라이트 45/64색, 8c `3.49%` (PASS) | **버그 수정 반영:** 무채색 석재/강철까지 채도/웜 시프트를 적용하면 연분홍 편향이 발생 → `base_chroma > 0.045` 가드를 모듈에 기본 내장. |
| **튜닝 필요** | **SLIC 픽셀화 추상화** *(Gerstner et al., 2012)* | `slic_pixelate_abstraction` | 96×96(32색) 18ms, 단독 8c `27.7%` / 하이브리드 `2.43%` | 윤곽과 고대비 눈/금장 보존은 탁월하나, 채도 편향 픽셀 선택 시 잡음 상승(중심값 최근접으로 수정 완료). 압축률(`compact`) 추가 튜닝 필요. |
| **튜닝 필요** | **공간 마스크 고립점 제거** | `remove_orphans_masked` | 원화 하이브리드 8c `2.43%` (PASS) | **교훈:** 얼굴 보호 없이 `remove_orphans`를 돌리면 1px 눈동자가 삭제됨. `protect_mask`로 얼굴/랜드마크 좌표 보호 필수. |
| **튜닝 필요** | **Object/Texel-Space Stable Dither** | `object_space_bayer4` | 3D 회전 GIF 24f, 25/64색, Seam `0.86x` (PASS) | 스크린 유리에 붙어 미끄러지는 디더를 모델 UV에 고정. **측정 주의:** 회전 중에는 고정 화면 좌표 churn 대신 정지/평행 이동 기준으로 평가해야 함. |

---

## 추가 조사 메모 (미구현 / 설계 참고)

- **SNES HDMA 방식 스캔라인 팔레트 시프트:** Y좌표별로 하늘/수면용 인덱스 색 램프를 교체하면 64색 제한 내에서도 깊은 그라데이션 표현 가능. 단, 단일 PNG 글로벌 `PLTE` 기준 총 RGB 색 수가 늘어나므로 엄격한 `max_colors` 락 출력과 분리한 선택 모드로만 고려할 것.
- **2D 노멀 맵 + 스텝 양자화(Toon) 조명** *(Eastward / Dead Cells / Rain World)*: 기존 3D G-buffer(`dotforge_core::sdf3d::gbuffer`) 개념을 2D 스프라이트용 높이/노멀 추정 패스로 확장하는 후속 후보.
