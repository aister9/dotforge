# 환세취호전(컴파일) 스타일 동물 · 손 픽셀 해부학 스터디

> **제작 방식** · 에이전트로 연출 기법을 분석해 코드로 구현했습니다. dotforge 팀은 참고 자료를 AI 모델 훈련이나 미세조정에 사용하지 않았습니다. [자세한 설명](reference-use.md)

`shaolin_arts`에서 도형(폴리곤/리본) 근사만으로 그렸던 호랑이·용·학·여래신장을 **수작업 정수 격자(`ASCII` 클러스터 스프라이트)**로 다시 설계하며, **실루엣 → 명암 면(Plane) → 해부학 클러스터 → `Sel-Out`/기(氣) 발광** 4단계를 한 장에 비교한 스터디입니다.

- 구현 코드: [gensei_anatomy_study.rs](../crates/dotforge-cli/examples/gensei_anatomy_study.rs)
- 3단계 분해 보드 (`3×`): `output/gensei_study/anatomy_study_board_3x.png`
- 개별 `4×` 카드: 맹호 `output/gensei_study/tiger_4x.png` · 금강장 `output/gensei_study/palm_4x.png` · 청룡 `output/gensei_study/dragon_4x.png` · 단정학 `output/gensei_study/crane_4x.png`
- 라이브 호흡/발광 GIF: [tiger](showcase/gensei_tiger.gif) · [palm](showcase/gensei_palm.gif) · [dragon](showcase/gensei_dragon.gif) · [crane](showcase/gensei_crane.gif)

## 핵심 작화 규칙 (도형 근사 → 진짜 도트 클러스터)

1. **실루엣 우선 검증**: 색·줄무늬·깃털을 넣기 전 단색 실루엣(`Column 1`)만으로 맹호·손바닥·용·학이 1초 안에 구분되어야 함.
2. **해부학 랜드마크**:
   - **맹호(`38×30`)**: 작은 컵형 귀, 뺨 털 다발(ruff), 구면 곡률을 감싸는 `王`자 검은 줄무늬, 찌푸린 눈썹 아래 째진 황금 눈, ω형 입술 패드, 4송곳니·혀.
   - **여래신장 손바닥(`34×36`)**: 손목 테이퍼, 엄지/새끼 근육 언덕(thenar/hypothenar) 분리 음영, 손금(life-line), 마디 그림자·손끝 하이라이트 패드, 오목한 장심의 대칭 연꽃 성흔.
   - **청룡(`40×28`)**: 갈라진 사슴뿔, 들린 콧등, 찢어진 붉은 아가리와 교차 송곳니, 콧구멍에서 이어진 수염, 겹치는 비늘 클러스터.
   - **단정학(`42×26`)**: 정면 대신 **측면 비행 구도**로 변경 — S자 목선, 붉은 정수리(`단정`), 날카로운 황금 부리, 어두운 깃끝이 갈라지는 겹날개와 꼬리깃.
3. **색상 이동 + 선택적 외곽선(`Sel-Out`)**: 어두운 쪽을 쿨(에스프레소/네이비/슬레이트)로, 밝은 쪽을 웜(크림/화이트골드/시안화이트)으로 옮기고 `parse_ascii`가 행 길이 오차를 즉시 검증해 픽셀 어긋남을 원천 차단.

## 검증 결과 (`max_colors = 64`)

| 항목 | 규격 | 색상 수 | 8방향 고립 픽셀 | 최대 델타 | 루프 경계 비 | 판정 |
| :--- | :--- | :---: | :---: | :---: | :---: | :---: |
| 스터디 보드 | `256×196` | `51 / 64` | `1.56%` | — | — | **PASS** |
| `gensei_tiger.gif` | `64×56` (`4×`), 16f | `20 / 64` | — | `19.3%` | `0.11×` | **PASS** |
| `gensei_palm.gif` | `64×56` (`4×`), 16f | `14 / 64` | — | `16.6%` | `0.15×` | **PASS** |
| `gensei_dragon.gif` | `64×56` (`4×`), 16f | `19 / 64` | — | `20.8%` | `0.20×` | **PASS** |
| `gensei_crane.gif` | `64×56` (`4×`), 16f | `19 / 64` | — | `17.9%` | `0.21×` | **PASS** |

## 재생성 명령

```powershell
cargo run --release --offline -p dotforge-cli --example gensei_anatomy_study
```
