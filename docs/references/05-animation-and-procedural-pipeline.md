# 05. 애니메이션 기법 및 코드 기반 픽셀 렌더링 파이프라인 (C++ / Rust)

이 문서는 픽셀아트 전용 애니메이션 기법과, **한 픽셀씩 코드로 렌더링하고 색상 수를 엄격히 제한하는 네이티브(C++ / Rust) 엔진·스킬 파이프라인 설계**를 다룬다.

---

## 1. 픽셀아트 애니메이션 기법 (Animation)

저해상도 격자에서는 1픽셀 이동 자체가 큰 변화이므로, 일반 벡터/3D 애니메이션과 다른 전용 기법이 필요하다.

### 1.1 Sub-Pixel Animation (서브픽셀 애니메이션)
- **원리**: 물체를 통째로 1px 옮기지 않고, 경계선이나 내부 음영 픽셀의 **명도(팔레트 인덱스)만 한 단계씩 이동·전환**시켜 인간의 뇌가 0.25~0.5px 단위의 미세한 움직임(숨쉬기, 천의 흔들림, 느린 이동)을 지각하게 만드는 기법.
- **코드 구현**: 연속 위상 $\phi \in [0, 1)$에 따라 경계 픽셀의 램프 인덱스를 프레임별로 보간(또는 Ordered Dither 위상 이동).

### 1.2 Smear Frames (스미어 프레임)
- 빠른 검 휘두르기, 펀치, 대시 동작에서 중간 프레임을 길게 늘어진 호(Arc) 형태의 단일/2색 클러스터로 대체해 3~4프레임만으로도 폭발적인 속도감을 표현한다.

### 1.3 Squash & Stretch / Follow-Through
- 착지 시 세로로 1~2px 압축하고 가로로 1~2px 확장(부피 보존)하여 탄성감을 준다.
- 망토, 머리카락, 꼬리 등은 본체보다 1~2프레임 늦게 따라오게(Follow-through) 처리한다.

### 1.4 Color Cycling & Palette Swapping (컬러 사이클링 / 팔레트 스왑)
- **Color Cycling**: 픽셀 데이터(인덱스 배열)는 전혀 바꾸지 않고, **팔레트 테이블의 지정된 인덱스 구간(예: 인덱스 `12..15`)만 프레임마다 순환(rotate)**시킨다.
  - 흐르는 폭포, 타오르는 용암, 네온 사인, 마법진 빛 흐름을 제로 드로잉 비용으로 부드럽게 애니메이션화할 수 있다(Mark Ferrari 기법).
- **Palette Swapping**: 동일 스프라이트 인덱스 데이터에 팔레트만 교체해 적 등급(일반/엘리트/보스), 계절(봄/가을/겨울), 낮/밤(시간대 틴트)을 즉시 생성한다.

### 1.5 변위 강도별 3단계 조합 기준 (메탈슬러그 레퍼런스)
저해상도 도트에서는 **1픽셀 이동도 크게 읽히고**, 반대로 **색상 변경만으로도 움직임이 성립**한다. 한 가지 방식만 고르기보다 상태·레이어별로 아래 3단계를 조합한다.

| 단계 | 방식 | 적용 대상 | 주의점 |
| :--- | :--- | :--- | :--- |
| **`0px` (색상 변화만)** | 팔레트 사이클링, 하이라이트·명암 톤 이동, 플래시 | 배경·환경, 광택, 바이저/눈빛, 에너지 코어, 보조 호흡 | 실루엣·좌표를 고정해 시선을 과하게 뺏지 않는다 |
| **`1px` (미세 변위)** | 발/접지 앵커 고정 + 몸통·무기·소품의 `1px` 위상차 이동 | 대기(Idle), 호흡, 망토·머리카락·스카프 후속 동작 | 모든 부위를 매 프레임 흔들지 않고 고정 기준점을 둔다 |
| **`2px+` (실루엣 변형)** | 예비동작(Anticipation), 반동 킥, 스미어 프레임, 파편·연기 | 사격, 타격, 대시, 피격, 폭발 등 액션 순간 | 평소에 억제하다가 힘이 실리는 짧은 구간에만 집중한다 |

- **기본 대기(Idle) 권장 조합**: `1px`(접지 고정 + 부위별 위상차)를 뼈대로 삼고 `0px`(광택·명암·코어 맥동)를 상시 레이어로 얹는다.
- **메탈슬러그(Metal Slug) 참고 포인트**:
  - 상체·하체 분리와 무기·소품·머리카락의 서로 다른 타이밍(위상차)으로 대기 상태에서도 밀도를 확보한다.
  - 발은 단단히 고정하고, 호흡·반동·후속 동작을 명확히 분리해 지터(Jitter)를 줄인다.
  - 테스트 비교 씬: [motion_compare_test.json](../../scenes/motion_compare_test.json) (`0PX` / `1PX` / `2PX+` 3레인 비교).

---

## 2. 코드 기반 한 픽셀 렌더링 아키텍처 (C++ / Rust 엔진 설계)

우리 프로젝트의 목표인 **"코드로 한 픽셀 한 픽셀 렌더링 + 색상 수 제한"**을 보장하기 위한 데이터 모델과 6단계 파이프라인이다.

### 2.1 핵심 데이터 구조 (Strict Indexed Model)

```text
Palette (max_colors <= N, e.g. 4 / 16 / 32 / 256)
 ├── colors: [Rgba8; N]          // 인덱스 0은 투명(Transparent) 예약 가능
 ├── oklab:  [Oklab; N]          // 고속 색거리/양자화용 사전 캐시
 └── ramps:  Vec<ColorRamp>      // [darkest, ..., mid, ..., lightest] 인덱스 시퀀스

IndexedCanvas (width: u32, height: u32)
 ├── pixels: Vec<u8>             // 길이 = width * height, 모든 값은 < palette.len() 불변식(Invariant)
 └── palette: Palette

AuxBuffers (중간 계산용 — 최종 출력은 반드시 IndexedCanvas로 수렴)
 ├── height_or_sdf: Vec<f32>     // 2D SDF / 높이맵
 ├── normal:        Vec<Vec3>    // 픽셀별 표면 법선 (조명/Sel-Out용)
 └── material_id:   Vec<u8>      // 재질/램프 ID (재질별 디더링·하이라이트 분기)
```

> **불변식(Invariant)**: 최종 캔버스에 기록되는 모든 연산(`set_pixel`, `draw_line`, `fill_polygon`, `dither_region`)은 RGBA 값이 아니라 **유효한 팔레트 인덱스 `u8`**만 허용한다. 이로써 색상 수 제한 위반이나 임의의 블러 색 혼입이 타입/구조 수준에서 원천 차단된다.

### 2.2 6단계 절차적 픽셀 렌더링 파이프라인

1. **Stage 1 — Palette & Ramp Setup (팔레트·램프 정의)**
   - 고정 프리셋(Game Boy, PICO-8, DB16, Endesga 32) 로드 또는 Hue-Shifted 램프 절차적 생성(최대 $N$색 하드 캡).
   - Oklab 캐시 테이블 빌드.
2. **Stage 2 — Geometry & Layer Rasterization (정수 격자 기하 렌더링)**
   - 픽셀 퍼펙트 프리미티브: Bresenham 직선, Midpoint 원/타원, 베지어, 스캔라인 폴리곤, 2:1 Isometric 타일.
   - **2D SDF (Signed Distance Field) 그리드 스냅**: 원, 캡슐, 둥근 사각형, 합집합/차집합/Smooth-Min으로 유기적 실루엣을 구성하되, 픽셀 중심 $(x + 0.5, y + 0.5)$에서 $d(x, y) \le 0$으로 이진 마스크화하여 선명한 정수 픽셀 경계 생성.
   - 대칭(Symmetry X/Y) 및 레이어 합성(Z-Order + Alpha Mask).
3. **Stage 3 — Shading & Procedural Texturing (음영·재질 계산)**
   - 2D SDF 기울기(또는 높이맵 차분)로 픽셀별 법선 $\mathbf{N}(x, y)$ 추정 $\to$ 주광원 $\mathbf{L}$과 내적해 조도 계산(Pillow Shading 방지).
   - 절차적 노이즈(Value / Simplex / Worley / Cellular Automata)를 저주파로 샘플링해 **재질 클러스터** 생성.
4. **Stage 4 — Dithering & Quantization (디더링 및 팔레트 양자화)**
   - 램프가 지정된 영역: **Ramp-Aware Ordered Dithering** (Bayer / Blue Noise / Custom Pattern).
   - 자유 색공간/그라데이션 영역: **Yliluoma Ordered**, **Floyd–Steinberg (Serpentine)**, **Atkinson**, **Sierra**, **Riemersma** 중 선택 적용.
   - 모든 픽셀을 최종 팔레트 인덱스($< N$)로 확정.
5. **Stage 5 — Pixel-Art Refinement Passes (후처리 정제 패스)**
   - **Doubles / L-Corner Cleanup**: 1px 외곽선의 불필요한 더블 제거.
   - **Orphan Pixel Removal**: 고립된 1px 노이즈 픽셀을 이웃 클러스터에 병합(하이라이트 마스크 제외).
   - **Morphological Outline / Sel-Out**: 4-연결 외곽선 생성 + 광원 방향에 따른 Sel-Out 색 적용.
   - **Selective Auto-AA**: 긴 계단 경계 내부 코너에 팔레트 내 중간색 1px 제한 적용.
6. **Stage 6 — Validation & Export (검증 및 내보내기)**
   - **Palette Lock Validator**: 사용된 고유 색상 수 $\le N$ 및 모든 색이 팔레트 내 존재함을 어설션 검증.
   - 출력 포맷:
     - **Indexed PNG** (Color Type 3: `PLTE` + `tRNS` 청크 직접 기록 — 파일 크기 극소화 + 무손실)
     - 정수배 업스케일 프리뷰 PNG (`--scale 4` 등, Nearest-Neighbor 전용)
     - 애니메이션: **GIF** / **APNG** / **Sprite Sheet PNG + JSON 메타데이터** (프레임 좌표, 피벗, 컬러 사이클 구간)

---

## 3. C++ vs Rust 구현 언어 선택 가이드

| 항목 | Rust | C++ (C++20/23) |
| :--- | :--- | :--- |
| **성능 / SIMD** | LLVM 최적화, C++와 동급 성능, `rayon`으로 병렬화 매우 간편 | 최고 수준 제어력, SIMD/인스트린직·기존 그래픽스 생태계 풍부 |
| **패키지/빌드 관리** | `cargo` 단일 빌드·테스트·크레이트 관리(Windows 환경에서도 의존성 고통 적음) | `CMake` + `vcpkg`/`FetchContent` 구성 필요 |
| **안전성 / 불변식** | 인덱스 범위 검사·타입 시스템으로 팔레트/버퍼 안전성 보장에 유리 | 높은 자유도, 수동 경계 관리 주의 필요 |
| **에이전트 스킬 연동** | 단일 정적 바이너리 CLI 빌드 + 선택적 WASM/FFI(Python/Node) 확장 용이 | 단일 바이너리 CLI + 기존 C/C++ 게임엔진(Godot GDExtension 등) 직접 통합 유리 |
| **스크립팅 / DSL** | JSON/TOML/Rhai/Lua 또는 Rust API로 픽셀아트 씬 기술 | JSON/Lua/ChaiScript 또는 C++ API로 픽셀아트 씬 기술 |

> **실무 권장**: 에이전트 스킬이 호출할 **고속 CLI 툴 + 결정론적 픽셀아트 렌더링 라이브러리**를 빠르게 구축하고 유지보수하려면, 빌드·테스트·패키징이 단순한 **Rust** 또는 CMake 기반 **C++20** 중 팀/개발 환경에 맞는 쪽을 선택하면 된다.
