# dotforge — 픽셀아트 기법 및 코드 기반 렌더링 종합 레퍼런스

이 디렉터리는 **코드로 한 픽셀 한 픽셀 직접 렌더링하고, 엄격한 색상 수 제한(Indexed Palette)을 적용하는 픽셀아트 생성 엔진(Rust)과 에이전트 스킬**을 구축하기 위한 기술·미학 레퍼런스 모음입니다.

[스타일과 VFX 레퍼런스 사용 방식](../reference-use.md)에서 에이전트를 통한 구성 분석과 절차적 구현 과정을 확인할 수 있습니다.

---

## 핵심 설계 원칙 (Project Constraints)

1. **Per-Pixel Programmatic Rendering (픽셀 단위 코드 렌더링)**
   - 모든 픽셀아트는 고해상도 이미지 다운샘플링이나 임의의 안티앨리어싱 브러시에 의존하지 않고, 정수 격자 `(x, y)` 위에서 한 픽셀씩 결정론적(deterministic)으로 계산·기록한다.
   - 픽셀 크기 불일치(**Mixels**)를 원천 차단하며, 모든 기하·음영·디더링·외곽선 패스는 정수 좌표계에서 동작한다.
2. **Strict Palette / Color Count Limit (색상 수 제한)**
   - 캔버스는 RGBA 직렬 버퍼가 아니라 **인덱스 컬러 프레임버퍼(`u8` / `uint8_t` 인덱스 배열) + 고정 팔레트(최대 $N$색)**를 기본 내부 표현으로 사용한다.
   - 렌더링 중간 단계에서 연속 톤(높이맵, 법선, 조도, 노이즈, SDF 등)을 계산하더라도, 최종 출력은 반드시 **지정된 팔레트 인덱스($0 \dots N-1$)로 양자화 및 디더링**되어야 한다.
3. **High Performance Native Core (Rust)**
   - 대량 스프라이트 배치 생성, 실시간 미리보기, 절차적 노이즈/SDF 평가, 오차 확산 및 지각 색공간(Oklab/CIELAB) 양자화를 고속으로 처리할 수 있도록 Rust 네이티브 엔진으로 구현한다.

---

## 레퍼런스 목차

| 문서 | 다루는 핵심 내용 |
| :--- | :--- |
| [01-geometry-and-lines.md](./01-geometry-and-lines.md) | Bresenham 직선, Midpoint 원/타원, 베지어 곡선, 스캔라인 채우기, **Jaggies / Doubles / Orphans** 제거, **2:1 Isometric**, 투영법, **RotSprite** 회전 |
| [02-color-and-palette.md](./02-color-and-palette.md) | **Hue Shifting**, 컬러 램프 설계, 명도/채도 제어, 레트로 하드웨어 팔레트 제약(2/4/16/32색), **Oklab / CIELAB / Redmean** 색거리, 팔레트 양자화(Median Cut, Octree, k-Means) |
| [03-dithering-and-gradients.md](./03-dithering-and-gradients.md) | 패턴 디더링(Checkerboard, 25%/75%, Cross-hatch, Stippling), **Ordered Dithering(Bayer, Blue Noise, Halftone, IGN)**, **Error Diffusion(Floyd–Steinberg, Atkinson, JJN, Stucki, Burkes, Sierra)**, **Riemersma(Hilbert Curve)**, **Yliluoma 멀티컬러 디더링**, 비교표 |
| [04-shading-outlines-and-aa.md](./04-shading-outlines-and-aa.md) | **Cluster Theory**, 광원·음영·AO·Rim Light, 안티패턴(**Pillow Shading / Banding / Mixels**), **Outlines & Sel-Out / Lineless / Inline**, 수동·알고리즘 **Anti-Aliasing**, 재질(금속/돌/나무/잎/물/불) 표현 |
| [05-animation-and-procedural-pipeline.md](./05-animation-and-procedural-pipeline.md) | **Sub-Pixel Animation**, Smear Frame, **Color Cycling**, C++/Rust Indexed Canvas 아키텍처, 2D SDF 그리드 스냅, 절차적 노이즈 클러스터링, 후처리 패스 파이프라인 |
| [06-high-resolution-scenes.md](./06-high-resolution-scenes.md) | 고해상도 풍경의 깊이, 재질별 명암, 방향성 가장자리 조명, 비교 렌더 |
| [09-concept-to-pixel-cycle.md](./09-concept-to-pixel-cycle.md) | `dotforge cycle` 원화 → 도트 변환, 팔레트 잠금 및 단계별 검수 가이드 |
