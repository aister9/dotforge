# 소림 무학: 여래신장(如來神掌) & 소림오권(少林五拳)

> **제작 방식** · 에이전트로 연출 기법을 분석해 코드로 구현했습니다. dotforge 팀은 참고 자료를 AI 모델 훈련이나 미세조정에 사용하지 않았습니다. [자세한 설명](reference-use.md)

지금까지 분석하고 구현한 **SNK(네오지오) + Retro 64색 + Modern 인디** 모든 기법을 한 무대에 집약한 64색 고정(`1×` 정수 격자) 오리지널 무협 VFX 모음입니다.

- 구현 코드: [shaolin_arts.rs](../crates/dotforge-cli/examples/shaolin_arts.rs)
- 오프라인 인터랙티브 뷰어 (6종 탭 + 오권 70f 릴 + 3팔레트 동시 비교): `output/shaolin_arts/index.html`
- 6종 한눈에 보기 (`2×`): `output/shaolin_arts/shaolin_poster_2x.png`
- 쇼케이스 GIF:
  - 여래신장 (금강 / 청옥): [shaolin_buddha_palm.gif](showcase/shaolin_buddha_palm.gif) · [shaolin_buddha_palm_jade.gif](showcase/shaolin_buddha_palm_jade.gif)
  - 소림오권 70f 릴: [shaolin_five_animals.gif](showcase/shaolin_five_animals.gif)

## 6종 구성 및 색조 분리 조명

모든 기술이 숭산 야경 사찰(쌍둥이 청동 향로 · 처마 · 달 보호 마스킹 · 젖은 석판 반사)을 공유하며, **기(氣) 색상에 따라 `palette_subset`이 난색(금강·호·표) ↔ 한색(용·학·사)으로 분리**되어 교차 색 오염이 발생하지 않습니다.

| 무학 | 규격 | 시트 색상 / 8방향 고립 | GIF 프레임 / 최대색 / Δmax / seam | 판정 |
| :--- | :--- | :---: | :---: | :---: |
| 여래신장(如來神掌) | `192×120` × 24f | `53c` / `2.91%` | `46f` / `48c` / `35.2%` / `0.00×` | **PASS** |
| 용권(龍拳) | `192×120` × 14f | `53c` / `2.51%` | `15f` / `52c` / `26.8%` / `0.00×` | **PASS** |
| 호권(虎拳) | `192×120` × 14f | `51c` / `3.13%` | `15f` / `49c` / `32.7%` / `0.00×` | **PASS** |
| 학권(鶴拳) | `192×120` × 14f | `49c` / `2.29%` | `15f` / `46c` / `18.6%` / `0.00×` | **PASS** |
| 표권(豹拳) | `192×120` × 14f | `52c` / `3.50%` | `15f` / `51c` / `22.5%` / `0.00×` | **PASS** |
| 사권(蛇拳) | `192×120` × 14f | `47c` / `2.62%` | `15f` / `46c` / `19.0%` / `0.00×` | **PASS** |
| 오권 릴 | 70f (+ 닫힘 1f) | — | `71f` / `52c` / `32.7%` / `0.00×` | **PASS** |

## 재생성 명령

```powershell
cargo run --release --offline -p dotforge-cli --example shaolin_arts
```
