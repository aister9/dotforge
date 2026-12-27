# KR ARPG VFX 연출 문법 연구 프로토타입 (메이플스토리 × 던전앤파이터, 64색 잠금)

> **제작 방식** · 에이전트로 연출 기법을 분석해 코드로 구현했습니다. dotforge 팀은 참고 자료를 AI 모델 훈련이나 미세조정에 사용하지 않았습니다. [자세한 설명](reference-use.md)

[SNK 16색](snk-vfx.md) · [Retro 64색](retro64-vfx.md) · [Modern 인디 64색](modern-vfx.md)에 이어, **메이플스토리와 던전앤파이터**의 대표 VFX 연출 문법(텔레그래프 · 3단 명도 피라미드 · 2.5D 앞/뒤 이중 오라 · 연타→막타 리듬 · 단일 기하 모티프 재사용)을 **인덱스 팔레트 상한 64색(`0..63`)**, **정수 격자 `1×`**, **RGBA 알파 블렌딩 없음** 조건으로 번역·구현한 실습입니다.

- 구현 코드: [kr_arpg_vfx.rs](../crates/dotforge-cli/examples/kr_arpg_vfx.rs)
- 인터랙티브 뷰어 (오프라인 `file://` 단독 실행, 3팔레트 동시 비교): `output/kr_arpg_vfx/index.html`
- 검증 메타데이터: `output/kr_arpg_vfx/manifest.json`

## 가짜 도트에서 버릴 것 vs 진짜 도트로 가져올 것

| 구분 | 버릴 것 (렌더링 반칙) | `dotforge` 번역 원칙 |
| :--- | :--- | :--- |
| **광원·글로우** | 연속 알파 블러, 다중 Additive 블룸 남발 | **3단 명도 피라미드** (좁은 순백 코어 + 선명한 본체 + `lut_add` 외곽광) |
| **변형** | 서브픽셀 확대축소·자유 회전(믹셀) | 키프레임별 정수 격자 재래스터라이즈 (`draw_crescent_arc`, `draw_tapered_ribbon`, `draw_chain_bezier`) |
| **반전·컷인** | 풀스크린 100% 섬광(GIF 스트로빙), 고해상도 일러스트 덮기 | **부분 영역 고대비 컷인 밴드 + 점진 방사형 비네트 암전** (`Δmax ≤ 43.3%`) |
| **색 오염 방지** | 전체 캔버스 위에 라이트 덧칠 | **깊이 정렬 조명**: `apply_point_light` / `render_wet_floor_reflection_masked`를 VFX·인물 합성 **이전** 배경 패스에 적용 |

## 4단계 요약

| 단계 | 연출 문법 출처 | 규격 | 핵심 기법 및 사용 엔진 API |
| :--- | :--- | :--- | :--- |
| 1 · 보스 패턴 텔레그래프 & 성좌 기둥 | MapleStory | `192×112` × 16f × 3팔레트 | 2.5D 원근 바닥 예고선 Fill-Up → 1틱 락 플래시 + 코너 프레이밍/점진 비네트 → 물결 외곽광(`lut_add`) + 셰브런 상승 3단 피라미드 기둥 + 잔존 바닥 룬 소멸 (`apply_point_light`, `render_wet_floor_reflection_masked`, `apply_emissive_bloom`) |
| 2 · 2.5D 앞/뒤 이중 오라 & 지면 파쇄 | Dungeon & Fighter | `192×112` × 16f × 3팔레트 | `Back Aura → 캐릭터/뿔투구 골렘 → Front Aura` 3층 깊이 샌드위치 + 앞/뒤 분할 타원 충격파(`ry=0.27rx`) + 5요소 동시 합성(섬광·스파이크·타원 링·잔존 지면 균열/바운스 돌파편·1틱 백색 플래시) + 국소 마이크로 셰이크 |
| 3 · 연타→막타 비대칭 콤보 & 반전 피니시 | DNF × MapleStory | `192×108` × 18f × 3팔레트 | 3연타 마이크로 셰이크 & 고채도→보색→암부 잔상 계단 → 침묵 웅크림·비네트 암전 → 부분 영역 컷인 반전 밴드 → `ChromaticAberration` 방사형 색수차(달 제외 ROI `[92, 34, 96, 54]`) & 3틱 히트스톱 |
| 4 · 단일 기하 모티프 4단계 재사용 | Maple 6차 / DNF 진각성 | `192×112` × 16f × 3팔레트 | 단일 기하 키트(`8각 별 + 4면 다이아몬드 + 연속 베지어 사슬`)를 ① 시전 문양·코너 사슬 프레이밍 → ② 공전 수렴 투사체 → ③ 사슬 장력·4분할 파열/만다라 → ④ 바닥 각인 잔존 소멸까지 일관 재사용 |

## 검증 결과 (`max_colors = 64`, 경고 0건)

| 단계 | 스테이지 시트 (`1×`) | 시트 색상 | 8방향 고립 픽셀 | 피크 VFX 색상 / 고립 | GIF 프레임 / 최대색 | 최대 델타 | 루프 경계 비 | 판정 |
| :--- | :--- | :---: | :---: | :---: | :---: | :---: | :---: | :---: |
| 1단계 | `boss_telegraph_stage_sheet.png` | 43 | 2.83% | 16c / **0.73%** | 33f / 35c | 43.3% | 0.00× | **PASS** |
| 2단계 | `dual_aura_stage_sheet.png` | 43 | 2.95% | 19c / **0.25%** | 32f / 41c | 40.8% | 0.00× | **PASS** |
| 3단계 | `combo_finisher_stage_sheet.png` | 54 | **1.61%** | — | 34f / 49c | 41.4% | 0.00× | **PASS** |
| 4단계 | `motif_awakening_stage_sheet.png` | 46 | 2.52% | 13c / **1.01%** | 33f / 36c | 41.1% | 0.00× | **PASS** |

## 주요 시각 검수 및 반복 보정 내역

1. **회색 스티커 원 버그 해결 (`v1 → v2`)**: `apply_point_light`를 VFX 합성 이후에 `palette_subset`과 함께 실행해 밝은 화염·마법진·검기가 어두운 슬레이트 색으로 눌리던 문제를 **배경 패스 선행 조명(깊이 정렬 조명)**으로 교정했습니다.
2. **GIF 스트로빙 제거 (`Δmax 83%~93% → 40.8%~43.3%`)**: 전체 화면 즉시 암전(`dim_lut` 일괄 반전)과 전폭 `blit_shifted` 흔들림을 **점진 방사형 비네트(`apply_bg_vignette`)**와 **배경 벽을 고정한 국소 액터/VFX 마이크로 셰이크(`composite_shifted`)**로 교체했습니다.
3. **사슬 연결·기둥/만다라 실루엣·달 보호 보정 (`v2 → v4`)**: `draw_chain_bezier`에 연속 아웃라인 스파인을 추가해 사슬이 끊어져 보이지 않도록 개선했고, Stage 1 외곽 사각 글로우를 `Bayer4x4` 물결 페더로 다듬었습니다. Stage 3 `ChromaticAberration` ROI를 `[92, 34, 96, 54]`로 좁혀 배경 달 가장자리의 색수차 번짐을 차단했고, Stage 4 마법진 소멸(`F12–F13`)과 사슬 회수(`F10`)를 점진적으로 풀어 경고 없이 4/4 **PASS**를 달성했습니다.

## 재생성 명령

```powershell
cargo run --release --offline -p dotforge-cli --example kr_arpg_vfx
```

## 쇼케이스 GIF & 무드 팔레트 비교 (다크 판타지 · 파스텔 성광)

인덱스 배열은 **1픽셀도 바꾸지 않고** 64색 hex 테이블만 교체해 5종 팔레트 스왑(기존 3종 + 다크 판타지 + 파스텔 성광)을 구성했습니다.

- 4×3 비교 시트 (`원본 | 다크 판타지 | 파스텔 성광`, `2×` NN): `output/kr_arpg_vfx/palette_mood_compare_2x.png`

| 단계 | 다크 판타지 (DF) | 파스텔 성광 (PS) | 핵심 배색 차이 |
| :--- | :--- | :--- | :--- |
| 1 · 보스 텔레그래프 | `DF · Ashen Soulfire` (잿빛 영혼화) | `PS · Seraphim Dawn` (세라핌 여명) | 적녹/올리브 탁색 제거: 블러드러스트→상아 코어 vs 페리윙클 야경·로즈피치→샴페인 골드 |
| 2 · 2.5D 이중 오라 | `DF · Abyssal Blight` (심연의 사기) | `PS · Celestial Blossom` (천계 벚꽃) | 흑이끼-에메랄드+녹슨 황동 vs 사쿠라 핑크+민트 아쿠아 |
| 3 · 연타→막타 | `DF · Eclipse Bloodmoon` (일식 혈월) | `PS · Pastel Halo` (천사 윤광) | 명도 낮춘 혈월+칠흑·와인·슬레이트 블루 vs 황혼 슬레이트·피치코랄·베이비스카이 |
| 4 · 단일 모티프 | `DF · Cathedral Reliquary` (성유물 흑철) | `PS · Astral Pearl` (성흔 진주·수국) | 잿빛 성소+스펙트럴 플럼·앤틱 황동 vs 아이리스 야경·파우더 블루·허니 샴페인 |

> 8개 추가 GIF(`output/kr_arpg_vfx/*_{dark,pastel}_anim.gif`) 모두 `dotforge validate-gif --max-colors 64` **PASS** (`34~49c`, `Δmax 40.81%~43.31%`, `seam 0.00×`).

쇼케이스 GIF:
- [kr_arpg_boss_telegraph.gif](showcase/kr_arpg_boss_telegraph.gif) · [다크 판타지](showcase/kr_arpg_boss_dark.gif) · [파스텔 성광](showcase/kr_arpg_boss_pastel.gif)
- [kr_arpg_dual_aura.gif](showcase/kr_arpg_dual_aura.gif)
- [kr_arpg_combo_finisher.gif](showcase/kr_arpg_combo_finisher.gif)
- [kr_arpg_motif_awakening.gif](showcase/kr_arpg_motif_awakening.gif) · [다크 판타지](showcase/kr_arpg_motif_dark.gif) · [파스텔 성광](showcase/kr_arpg_motif_pastel.gif)
