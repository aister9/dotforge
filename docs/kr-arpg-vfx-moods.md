# 신규 모션 VFX 4종 (다크 판타지 2종 × 파스텔 성광 2종, 64색 잠금)

> **제작 방식** · 에이전트로 연출 기법을 분석해 코드로 구현했습니다. dotforge 팀은 참고 자료를 AI 모델 훈련이나 미세조정에 사용하지 않았습니다. [자세한 설명](reference-use.md)

기존 [KR ARPG VFX 기본 4단계](kr-arpg-vfx.md)의 팔레트 스왑이 아닌, **완전히 새로운 캐릭터·실루엣·모션·카메라 타이밍**으로 제작한 `1×` 정수 격자 / 최대 64색 / 무 알파 블렌딩 시나리오 4종입니다.

- 구현 코드: [kr_arpg_vfx_moods.rs](../crates/dotforge-cli/examples/kr_arpg_vfx_moods.rs)
- 2×2 한눈에 보기 (`2×` NN): `output/kr_arpg_vfx_moods/new_moods_poster_2x.png`
- 인터랙티브 뷰어 (오프라인 `file://` 단독 실행, 각 시나리오 3팔레트 스왑 비교): `output/kr_arpg_vfx_moods/index.html`
- 검증 메타데이터: `output/kr_arpg_vfx_moods/manifest.json`

## 4종 신규 모션 시나리오

| ID | 테마 | 규격 | 모션 & 연출 포인트 | 팔레트 스왑 3종 |
| :--- | :--- | :--- | :--- | :--- |
| `DF-01` · 대낫 처형 | 다크 판타지 | `192×112` × 18f | 느린 대낫 치켜올림(`F01–F05`) → 날끝 1틱 글린트(`F06`) → 대각 단두대 스미어 + 심연 균열 개방(`F07–F09`) → **3갈래 망령 위스프 시차 상승**(`F09–F15`) | Ashen Blood / Soulfire Teal / Tarnished Gold |
| `DF-02` · 철창 도미노 | 다크 판타지 | `192×112` × 18f | 기사 무릎 꿇고 대검 내리꽂기(`F04`) → **1프레임 선행 붉은 균열 예고** + 좌→우 **5연속 미늘 흑철 창 도미노 융기**(`F05–F09`, 숏→미드→톨→미드→숏) → 잿가루 파쇄 | Iron Execution / Blight Verdigris / Frost Gravestone |
| `PS-01` · 치천사 6날개 | 파스텔 성광 | `192×112` × 18f | 기도 자세 상승 → **2→4→6날개 순차 전개**(개별 곡선 깃털 `draw_feather`) + 외곽 날개 지연 날갯짓 → 동심원 윤광 펄스 & **14갈래 파스텔 깃털 비** | Seraphim Dawn / Celestial Blossom / Mint Sanctuary |
| `PS-02` · 프리즘 유성연꽃 | 파스텔 성광 | `192×112` × 18f | 곡선 대각 유성 낙하 + 3색 테이퍼 꼬리(`F01–F06`) → 거울 수면 반사 & 동심원 파문 → **2중(7+4꽃잎) 성광 연꽃 시차 개화** & 상승 금빛 화분 입자 | Astral Pearl / Sakura Mirror / Dawn Opal |

## 검증 결과 (`max_colors = 64`, 경고 0건)

| 시나리오 | 스테이지 시트 (`1×`) | 시트 색 / 8방향 고립 | 피크 VFX 색 / 고립 | GIF 프레임 / 최대색 | Δmax | 루프 경계 비 | 판정 |
| :--- | :--- | :---: | :---: | :---: | :---: | :---: | :---: |
| `DF-01` · 대낫 처형 | `reaper_eclipse_stage_sheet.png` | 38c / 2.76% | 11c / **0.82%** | 36f / 35c | 44.6% | 0.00× | **PASS** |
| `DF-02` · 철창 도미노 | `abyss_spears_stage_sheet.png` | 37c / 2.81% | 16c / **0.59%** | 37f / 34c | 29.4% | 0.00× | **PASS** |
| `PS-01` · 치천사 6날개 | `seraph_wings_stage_sheet.png` | 39c / 2.02% | 9c / **0.71%** | 37f / 38c | 18.6% | 0.00× | **PASS** |
| `PS-02` · 프리즘 유성연꽃 | `prism_meteor_stage_sheet.png` | 34c / **1.22%** | 11c / **0.07%** | 37f / 28c | 23.1% | 0.00× | **PASS** |

## 주요 시각 검수 보정 (`v1 → v2`)

1. **초소형 별 붕괴 수정 (`M3`, `M4`)**: `r = 2.5` 수준에서 `fill_polygon`이 가로 꼭짓점을 누락해 세로 막대(`|`)로 보이던 별들을 정수 십자 스파클(`draw_pixel_sparkle`)로 교체했습니다.
2. **도넛 구멍 제거 (`M1`, `M3`, `M4`)**: `draw_soft_halo`의 내부 빈 반경(`r_inner`) 때문에 대낫 안쪽과 치천사 머리 위에 생기던 어두운 원형 틈을 `r_inner = 0.0` 연속 글로우로 채웠습니다(`DF-01` `Δmax`도 `45.4% → 44.6%`로 경고 해소).
3. **고딕 창 미늘·날개 윤곽·연꽃 밀도 보강**: `M2`의 어색한 타원형 구름을 멀리 비치는 고딕 아치 실루엣으로 교체하고 창끝 미늘(crossbar barbs)을 추가했습니다. `M3` 날개는 폭을 넓히고 외곽 톤을 내려 깃털 결을 살렸으며, `M4` 외곽 연꽃을 5꽃잎 → 7꽃잎으로 확장했습니다.

## 재생성 명령 & 쇼케이스 GIF

```powershell
cargo run --release --offline -p dotforge-cli --example kr_arpg_vfx_moods
```

- [kr_mood_reaper.gif](showcase/kr_mood_reaper.gif) (DF-01 · 대낫 처형)
- [kr_mood_spears.gif](showcase/kr_mood_spears.gif) (DF-02 · 철창 도미노)
- [kr_mood_seraph.gif](showcase/kr_mood_seraph.gif) (PS-01 · 치천사 6날개)
- [kr_mood_meteor.gif](showcase/kr_mood_meteor.gif) (PS-02 · 프리즘 유성연꽃)
