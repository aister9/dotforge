# 벚꽃 멸(滅)·참(斬) & 매화검법 6식 픽셀 리빌드

> **제작 방식** · 에이전트로 연출 기법을 분석해 코드로 구현했습니다. dotforge 팀은 참고 자료를 AI 모델 훈련이나 미세조정에 사용하지 않았습니다. [자세한 설명](reference-use.md)

에이전트로 참고 영상(`Sakura_Metsu_Shards.mp4`, `Plum_6_Forms.mp4`)의 화면 구성과 동작 타이밍을 분석했습니다. [화산 매화검 · 발검 일도양단](plum-iaijutsu.md)에서 검증된 **SNK × Retro64 × Modern 융합 문법**(64색 고정, `1×` 정수 격자, 무 알파 블렌딩)으로 새 장면을 코드로 그렸습니다.

## 1. 사쿠라 멸(滅) · 참(斬) 공간 파편 베기 (`sakura_metsu`)
- 코드: [sakura_metsu.rs](../crates/dotforge-cli/examples/sakura_metsu.rs)
- 뷰어: `output/sakura_metsu/index.html`
- 4× 주요 컷: 파편 베기 `output/sakura_metsu/sakura_shards_4x.png` · `output/sakura_metsu/sakura_tree_4x.png` · `output/sakura_metsu/sakura_metsu_kanji_4x.png`
- 쇼케이스 GIF: [홍매](showcase/sakura_metsu_crimson.gif) · [설매](showcase/sakura_metsu_frost.gif) · [흑야금매](showcase/sakura_metsu_gold.gif)
- 연출 핵심: 7연쇄 저지먼트 컷 + 이동된 어두운 공간 파편 패널 → 균열에서 피어나는 벚나무와 금빛 스파크 → **가중치 테이퍼 붓글씨 `滅`**(`氵+厂+一+火+戈`) + 크림슨 컷인 반전 → 방사형 색수차 + 대각 양단 + **`斬` 13×13 양각 낙관**.
- 검증 (`max_colors = 64`): 시트 `45c` (`8-orphan 3.17%`, VFX `0.49%`), GIF `42f / 32c`, `delta_max = 32.7%`, `seam = 0.00×`, **PASS**.

## 2. 매화검법 6식 (`plum_six_forms`)
- 코드: [plum_six_forms.rs](../crates/dotforge-cli/examples/plum_six_forms.rs)
- 뷰어 (6식 개별 탭 + 전체 72f 연계): `output/plum_six_forms/index.html`
- 6식 한눈에 보기 (`2×`): `output/plum_six_forms/six_forms_poster_2x.png`
- 쇼케이스 GIF (72프레임 연속 릴): [홍매](showcase/plum_six_forms_crimson.gif) · [설매](showcase/plum_six_forms_frost.gif) · [흑야금매](showcase/plum_six_forms_gold.gif)

| 식 | 이름 | 시트 색 / 8방향 고립 | GIF (`13f`) 최대색 / Δmax / seam | 판정 |
| :--- | :--- | :---: | :---: | :---: |
| 1식 | 매화교차 (`Cross-X → Rising`) | `51c` / `3.53%` | `49c` / `18.2%` / `0.00×` | **PASS** |
| 2식 | 낙매우 (`Triple Plunge → Sweep`) | `50c` / `3.37%` | `50c` / `16.3%` / `0.00×` | **PASS** |
| 3식 | 매화월호 (`Swirling Crescent`) | `47c` / `3.59%` | `46c` / `18.6%` / `0.00×` | **PASS** |
| 4식 | 일문자 섬광 (`Horizontal Pierce`) | `53c` / `3.63%` | `52c` / `18.9%` / `0.00×` | **PASS** |
| 5식 | 쌍매승천 (`Dual V-Uppercut`) | `43c` / `3.40%` | `40c` / `17.3%` / `0.00×` | **PASS** |
| 6식 | 매화선풍 (`Vortex → Finisher`) | `52c` / `3.11%` | `50c` / `31.5%` / `0.00×` | **PASS** |
| 릴 | 전체 연계 (`72f`) | — | `52c` / `31.5%` / `0.00×` | **PASS** |

## 재생성 명령

```powershell
cargo run --release --offline -p dotforge-cli --example sakura_metsu
cargo run --release --offline -p dotforge-cli --example plum_six_forms
```
