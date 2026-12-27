# 화산 매화검 · 발검 일도양단 (Modern × Retro64 × SNK 융합)

> **제작 방식** · 에이전트로 연출 기법을 분석해 코드로 구현했습니다. dotforge 팀은 참고 자료를 AI 모델 훈련이나 미세조정에 사용하지 않았습니다. [자세한 설명](reference-use.md)

SNK 네오지오(16색), 고전 64색(Retro64), 최신 모던 인디(Blade Chimera · Animal Well · Katana Zero)의 강점만 하나로 결합해 만든 **64색 고정 · `1×` 정수 격자** 시네마틱 검술 VFX입니다.

- 구현 코드: [plum_iaijutsu.rs](../crates/dotforge-cli/examples/plum_iaijutsu.rs)
- 인터랙티브 뷰어 (오프라인 `file://` 단독 실행): `output/plum_iaijutsu/index.html`
- 검증 메타데이터: `output/plum_iaijutsu/manifest.json`

## 3세대 융합 설계표

| 출처 | 적용 기법 |
| :--- | :--- |
| **SNK (네오지오)** | 1틱 스냅 & 정지 타이밍(`2t→1t→2t`), 지면에 깔리는 풍압형 4계층 먼지 클러스터(`paint_dust_cluster`, `Sel-Out`), 4각·팔각 보석 섬광(`draw_star_flare`), 월화의 검사풍 점선 잔존 절단선 |
| **Retro 64색** | `64×64` Oklab `lut_add` 반투명 잔광, 3갈래 초승달 리본 분리(`draw_crescent_arc`), 5꽃잎 조각 매화(`draw_plum_blossom`, 꽃술 금빛 코어), 동일 인덱스 3문파 팔레트 즉시 스왑 |
| **Modern 인디** | Blade Chimera식 스캔라인 절단 잔상, Animal Well식 레이캐스트 광원·림 라이트(달 보호 마스킹 포함)·바닥 `fbm` 안개, Katana Zero식 시네마 레터박스·정지 낙화·전폭 테이퍼 크림슨 컷인 반전·방사형 색수차·지연 양단 및 젖은 바닥 반사 |

## 3문파 팔레트 스왑

- **화산 홍매 · Crimson Blossom**: [plum_crimson.gif](showcase/plum_crimson.gif)
- **설산 청매 · Frost Jade**: [plum_frost.gif](showcase/plum_frost.gif)
- **흑야 금매 · Golden Moon**: [plum_gold.gif](showcase/plum_gold.gif)

## 검증 결과 (`max_colors = 64`)

| 산출물 | 규격 | 색상 수 | 8방향 고립 픽셀 | 최대 델타 | 루프 경계 비 | 판정 |
| :--- | :--- | :---: | :---: | :---: | :---: | :---: |
| `plum_iaijutsu_stage_sheet.png` | `192×120` × 20f (`960×480`) | `57 / 64` | `3.53%` (피크 VFX `0.54%`) | — | — | **PASS** |
| `plum_crimson.gif` | `384×240` (`2×`), 39f @ 25fps | `50 / 64` | — | `42.3%` | `0.00×` | **PASS** |
| `plum_frost.gif` | `384×240` (`2×`), 39f @ 25fps | `50 / 64` | — | `42.3%` | `0.00×` | **PASS** |
| `plum_gold.gif` | `384×240` (`2×`), 39f @ 25fps | `50 / 64` | — | `42.3%` | `0.00×` | **PASS** |

## 재생성 명령

```powershell
cargo run --release --offline -p dotforge-cli --example plum_iaijutsu
```
