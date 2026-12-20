# Pure Procedural 64-Color VFX Showcase (`pure_procedural_vfx`)

원화 생성 및 동물·손·인체 스프라이트를 **전면 배제**하고, 순수 절차적 수학·노이즈·광원·캘리그라피 곡선이 가장 강한 5대 VFX 영역에만 집중한 64색 1× 정수 격자 쇼케이스입니다.

- **소스**: [`crates/dotforge-cli/examples/pure_procedural_vfx.rs`](../crates/dotforge-cli/examples/pure_procedural_vfx.rs)
- **해상도 / 프레임**: `192×120` (레터박스 `BAR=8`), 스테이지당 `16f` × 5종 (`80` 키프레임)
- **릴 GIF**: 스테이지 간 `Bayer8x8` 3프레임 디졸브 전환 + 루프 앵커 (`96f`, `2×` nearest-neighbor → `384×240`)
- **팔레트 제한**: 엄격한 `max_colors = 64` 락, 3종 즉시 스왑 (`Prime`, `Celestial`, `Solar`)
- **오프라인 뷰어**: `output/pure_procedural_vfx/index.html` (단, Node/브라우저 미실행 환경에서 구조 검증만 완료)

![Pure Procedural VFX Poster](../output/pure_procedural_vfx/poster_2x.png)

## 5대 스테이지 구성

| 스테이지 | 기법 및 연출 포인트 | 배경 / 조명 처리 |
|---|---|---|
| `01 · 금강 기공파` (`qi_beam`) | 회전 만다라 머즐, 3D 깊이 정렬 이중 나선 리본(`back/front`), 마하 쇼크 링, 에어로다이내믹 스피어헤드, `F04` 컷인, `Sel-Out` 평저면 먼지 | 우상단 달 분리, `ChromaticAberration` 영역 제한 `[48, 38, 134, 42]`, `gold` 휴락 LUT |
| `02 · 뇌전 심판` (`lightning`) | 재귀 중점 변위 프랙탈 낙뢰(`build_fractal_bolt`) + 5단 분기/잔가지 + 원형 이음새 테이퍼, 하부 조광 뇌운, 집중 수직 섬광 | 좌우 모놀리스 2D 레이캐스트 그림자 & 림라이트, `cyan` 휴락 LUT |
| `03 · 업화 선풍` (`fire_vortex`) | 2옥타브 컬-워프 `fbm` 화염 기둥(`30→29→24→23→22→21→20→19→18→17`, 탁한 갈색 제거), 엔벨로프 클리핑으로 상단/달 오염 차단, 깊이 정렬 이중 소용돌이 리본, 속도 잔상 불씨 | 웜 앰버 지면 반사, `gold` 휴락 LUT |
| `04 · 천상 성광진` (`holy_pillar`) | 고딕 랜싯/장미창 스테인드글라스, 중앙 핀홀 제거된 `Bayer8x8` 반투명 황금 기둥, 깊이 정렬 황금·시안 이중 나선, 회전 팔각 마법진, 조각된 깃털 | 석재 기둥 레이캐스트 그림자, `gold` 휴락 LUT |
| `05 · 무극 검기난무` (`blade_storm`) | 서로 다른 각도의 5연속 스캔라인 초승달 참격, `F07` Katana Zero식 테이퍼드 크림슨 베기 + `Bayer8x8` 페더 배경, 크기·회전·법선 거리를 분산한 5엽 매화 9송이 | `rose` 휴락 LUT, `ChromaticAberration` 영역 제한 `[56, 16, 128, 78]` |

> 포스터 6번 슬롯(`poster_2x.png`)에는 `DOTFORGE` 3×5 비트맵 타이틀 카드와 4계열 8단계 팔레트 스와치 바를 배치했습니다.

## 핵심 설계 수정 사항 (초안 시각 검수 기반)

1. **배경 선조명 순서 고정**: `apply_point_light` / `apply_dynamic_rim_light` / `render_wet_floor_reflection_masked`를 `glow`·`vfx` 합성 **이전** 배경 버퍼에만 적용하여, 시안 나선·화염·먼지가 조명 `palette_subset`의 갈색 톤으로 오염되던 문제를 근본 해결했습니다.
2. **휴락(Hue-Locked) 가산 LUT 3종**: `gold`·`cyan`·`rose` 전용 허용 인덱스 집합 내에서만 가산 합성해 황금 기둥 내 핑크 띠, 번개 내부 갈색 번짐을 제거했습니다.
3. **릴 전환 및 컷인 `delta_max` 제어**: 전 화면 일괄 색전환 대신 집중 페더 컷인 + 스테이지 간 3프레임 `Bayer8x8` 디졸브 전환으로 모든 GIF의 `delta_max ≤ 42.11%` (경고 0건)를 달성했습니다.

## 검증 결과 (자동 검증 + `1×`/`2×`/`4×` 시각 검수)

| 대상 | 색상 수 (≤64) | 8-conn orphan | GIF 프레임 | `delta_max` (≤50%) | Loop seam | 판정 |
|---|---:|---:|---:|---:|---:|---|
| `01·기공파` sheet / gif | `53` / `50` | `2.70%` | `17f` | `42.1%` | `0.00×` | PASS |
| `02·뇌전` sheet / gif | `36` / `35` | `3.46%` | `17f` | `39.3%` | `0.00×` | PASS |
| `03·업화` sheet / gif | `37` / `37` | `3.65%` | `17f` | `16.8%` | `0.00×` | PASS |
| `04·성광진` sheet / gif | `31` / `29` | `3.56%` | `17f` | `27.9%` | `0.00×` | PASS |
| `05·검기난무` sheet / gif | `48` / `48` | `4.24%` | `17f` | `41.6%` | `0.00×` | PASS |
| `poster.png` (`576×240`) | `62` | `3.36%` | — | — | — | PASS |
| `pure_procedural_prime_reel.gif` | `50` | — | `96f` | `42.11%` | `0.00×` | PASS |
| `pure_procedural_celestial_reel.gif` | `50` | — | `96f` | `42.11%` | `0.00×` | PASS |
| `pure_procedural_solar_reel.gif` | `50` | — | `96f` | `42.11%` | `0.00×` | PASS |

## 쇼케이스 GIF

- 릴 3종: [`pure_procedural_prime_reel.gif`](showcase/pure_procedural_prime_reel.gif), [`pure_procedural_celestial_reel.gif`](showcase/pure_procedural_celestial_reel.gif), [`pure_procedural_solar_reel.gif`](showcase/pure_procedural_solar_reel.gif)
- 개별 5종: [`qi_beam`](showcase/pure_procedural_qi_beam.gif), [`lightning`](showcase/pure_procedural_lightning.gif), [`fire_vortex`](showcase/pure_procedural_fire_vortex.gif), [`holy_pillar`](showcase/pure_procedural_holy_pillar.gif), [`blade_storm`](showcase/pure_procedural_blade_storm.gif)

## 재생성 및 검증 명령

```powershell
cargo run --release --offline -p dotforge-cli --example pure_procedural_vfx
target\release\dotforge.exe validate output\pure_procedural_vfx\poster.png --max-colors 64
target\release\dotforge.exe validate-gif docs\showcase\pure_procedural_prime_reel.gif --max-colors 64
target\release\dotforge.exe validate-gif docs\showcase\pure_procedural_celestial_reel.gif --max-colors 64
target\release\dotforge.exe validate-gif docs\showcase\pure_procedural_solar_reel.gif --max-colors 64
```
