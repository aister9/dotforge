# 레서판다 폭풍검사 · 망토 뒤에 숨은 줄무늬

[README](../../README.md#레서판다-폭풍검사--가려진-줄무늬-복원) · [기준 포즈](storm/storm.png) · [검사 결과 JSON](storm/results.json)

## 블라인드 테스트

이전 대화를 넘기지 않은 새 에이전트에게 아래 요청만 전달했습니다. 제작 중 추가 힌트는 주지 않았습니다.

```text
https://github.com/aister9/dotforge
빈 폴더에 이 공개 저장소만 새로 설치하고 MCP를 연결해서, 큰 줄무늬 꼬리와 긴 망토가 몸과 서로를 가리는 오리지널 레서판다 폭풍검사의 원화부터 검을 휘둘러 번개를 내리치는 픽셀 아트 스킬 애니메이션까지 만들어줘.
기존 로컬 작업물은 참고하지 말고, 꼬리와 망토가 크게 휘날려 가려진 부분이 드러날 때도 잘리지 않도록 실루엣 자동 복원과 독립 파츠 검사를 적용해 줘. 완성 GIF와 재현 레시피, MCP 실행 기록도 남겨줘.
```

같은 PC의 빈 폴더에 [당시 공개 버전 64a4448](https://github.com/aister9/dotforge/commit/64a4448cf814da1f216bd9a231ba92f355355d6a)을 복제했습니다. 기존 Rust와 Python 환경을 사용했고, 스크립트가 실행될 때 stdio MCP 서버를 시작했습니다. 에이전트는 Rust 코드를 추가하지 않고 Pillow로 네이티브 픽셀 파츠를 그렸습니다. MCP로 추출, 분리, 리깅, 애니메이션, PNG와 GIF 검증을 진행했습니다.

![폭풍검사가 검을 올리고 번개를 내리치는 블라인드 결과](storm/hybrid.gif)

에이전트는 처음부터 파츠의 숨은 부분을 그려 두었습니다. 초벌 복원 후 원본과 비교해 부족한 곳을 보완했습니다. 최종 레시피의 `fill`에 꼬리 1,011픽셀과 망토 447픽셀이 들어갔고, 엔진이 각각 164픽셀과 40픽셀을 추가했습니다. 이 결과를 다시 렌더링해 기존 GIF와 바이트 단위로 일치하는지 확인했습니다.

## 후속 실험 · 독립 파츠를 원본과 대조하기

원본은 [꼬리](storm/tail.png), [망토](storm/cloak.png), [몸통](storm/body.png), [머리](storm/head.png), [검](storm/blade.png) 다섯 장입니다. 같은 192×144 격자에서 동일한 팔레트, 피벗, 동작, 앞뒤 순서와 번개를 사용했습니다. 아래 표는 파츠를 다시 합성하기 전의 모습입니다.

| 파츠 | 자동 추론만 | 블라인드 결과 | 원본 복원 |
|---|---|---|---|
| 꼬리 | ![뿌리가 잘린 꼬리](storm/infer_tail.png) | ![일부 줄무늬를 추론한 꼬리](storm/hybrid_tail.png) | ![줄무늬가 온전한 꼬리](storm/tail.png) |
| 망토 | ![오른쪽이 짧아진 망토](storm/infer_cloak.png) | ![사전 보완한 망토](storm/hybrid_cloak.png) | ![어깨까지 복원된 망토](storm/cloak.png) |

| 기준 포즈 검사 | 자동 추론만 | 블라인드 결과 | 원본 복원 |
|---|---:|---:|---:|
| 꼬리 면적 손실률 | 30.90% | 0% | 0% |
| 망토 면적 손실률 | 27.07% | 0% | 0% |
| 꼬리 외곽선 일치율 | 34.05% | 98.85% | 100% |
| 망토 외곽선 일치율 | 57.28% | 100% | 100% |
| 꼬리 색 불일치 | 213px | 91px | 0px |
| 망토 색 불일치 | 28px | 17px | 0px |

면적 손실률은 원본에서 빠진 픽셀의 비율입니다. 더 생긴 픽셀은 따로 셉니다. 외곽선 일치율은 상하좌우가 투명 영역이나 캔버스 밖과 맞닿은 경계 픽셀의 교집합을 합집합으로 나눕니다. 색 불일치는 두 파츠가 모두 불투명한 위치에서 팔레트 인덱스가 다른 개수입니다.

자동 추론만 사용했을 때 독립 파츠에 구멍과 분리 조각이 없어도 꼬리 773픽셀, 망토 429픽셀이 사라졌습니다. 블라인드 결과는 누락이 없었지만 꼬리에 1픽셀이 더 붙었습니다. 새 방식에서는 원본에서 꼬리 1,174픽셀과 망토 487픽셀을 복사했습니다. 다섯 파츠가 모두 원본과 일치했고 기준 자세도 유지됐습니다. 이 방식에는 가려진 부분까지 그려 둔 원본이 필요합니다.

| 자동 추론만 | 블라인드 결과 | 원본 복원 |
|---|---|---|
| ![사전 보완을 끈 동작](storm/infer.gif) | ![사전 보완과 추론](storm/hybrid.gif) | ![원본 복원](storm/master.gif) |

23프레임 중 21프레임에서 블라인드 결과와 원본 복원이 달랐습니다. 프레임별로 합산하면 총 1,565픽셀입니다. 세 버전 모두 검의 회전에서 분리 픽셀이 총 4개 발생했습니다. [감상용 보정본](storm/clean.gif)은 별도로 0부터 센 3·12·14·16번 프레임의 검 각도를 각각 +0.2°, +0.2°, +0.3°, −0.3° 조정해 분리 픽셀을 없앴습니다. 표와 비교 GIF에는 이 보정을 적용하지 않았습니다.

## 재현하기

저장소 루트에서 실행합니다. 각 GIF는 3배 확대, 프레임당 70ms, 최대 25색입니다.

```sh
cargo build --release --locked -p dotforge-cli --bin dotforge
target/release/dotforge character animate scenes/characters/storm_blind.json --out-dir output/storm-blind
target/release/dotforge character animate scenes/characters/storm.json --out-dir output/storm-master
```

- [블라인드 레시피](../../scenes/characters/storm_blind.json)는 검사용 `master.check_only`를 추가했습니다. 원본이 복원에 개입하지 않고, 비교를 위해 손실과 일치율의 허용 범위를 넓혔습니다. 자동 추론만 재현하려면 이 레시피의 tail과 cloak에서만 fill을 빈 배열로 바꾸고 silhouette의 max_holes, max_detached, max_unbacked를 제거합니다.
- [원본 복원 레시피](../../scenes/characters/storm.json)는 최상위 source 없이 파츠별 master.source로 시작합니다. 기본 허용치는 면적 손실 0%, 외곽선 일치 100%입니다. 색 불일치는 별도로 확인합니다.
- 각 출력 폴더의 `silhouettes.json`에서 master.before와 master.after를 비교하고, `thunder/audit.json`의 silhouette_visible 및 isolated_detached를 확인합니다. [캐릭터 도구 가이드](../character-tools.md)에서 MCP 호출 방법을 볼 수 있습니다.
