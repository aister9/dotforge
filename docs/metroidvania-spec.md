# dotforge × Godot 4 메트로베니아 제작 규격 (A안)

`dotforge`의 검증된 강점(`IndexedCanvas`, 공유 Oklab 팔레트, `dotforge cycle` 단계별 검수, `rig.rs` 관절 리깅, `timeline.rs` 접촉 우선 타임라인, 2.5D 깊이 기반 조명/반사)을 하나로 묶어 **Godot 4 메트로베니아 도트 게임 제작 도구**로 운용하기 위한 기준 문서입니다.

---

## 1. 화면 · 공간 · 스케일 규격

| 항목 | 확정 값 | 비고 |
| :--- | :--- | :--- |
| **타깃 엔진** | **Godot 4** | Viewport stretch, `texture_filter = Nearest`, 2D pixel snap 활성화 |
| **기준 해상도 (네이티브)** | **`640×360`** (16:9) | 720p **×2**, 1080p **×3**, 4K **×6** 정수배 스케일 |
| **기본 타일 크기** | **`32×32`** | 한 화면 `20 × 11.25`칸 (충돌·지형·문·플랫폼) |
| **보조 디테일/소품 그리드** | **`16×16`** | 난간, 촛대, 균열, 이끼, 작은 장식물 |
| **주인공 높이** | **`64px`** (권장 60~68px) | 충돌 박스 권장 `22×56px` (시각 높이보다 약간 작게) |
| **일반 적 높이** | `48~88px` | 소형/비행 24~40px, 중형 기사 72~88px |
| **보스 높이** | `120~180px` | 화면 높이의 약 33~50% |
| **팔레트 제한** | 바이옴당 **최대 64색** | 투명 슬롯 1칸 예약 (`63`번), 불꽃·눈·피격·UI 핵심색 선점 예약 |

### 방(Room) 크기 기준

| 방 유형 | 화면 배수 | 픽셀 크기 | 타일 수 (`32×32`) |
| :--- | :--- | :--- | :--- |
| 세이브룸 / 연결 방 | 1 × 1 | `640×360` | 20 × 11 |
| 표준 탐험 방 | 3 × 1 ~ 4 × 2 | `1920×360` ~ `2560×720` | 60×11 ~ 80×22 |
| 수직 샤프트 | 1 × 3 ~ 1 × 4 | `640×1080` ~ `640×1440` | 20×34 ~ 20×45 |
| 보스 아레나 | 1.5 × 1 ~ 2 × 1 | `960×360` ~ `1280×360` | 30×11 ~ 40×11 |

### Godot 4 물리/레벨 기준치 (`64px` 캐릭터 비례)

- 기본 점프 높이: **115~140px** (키의 1.8~2.2배, 타일 약 3.5~4.5칸)
- 대시 거리: **160~190px** (키의 2.5~3배)
- 일반 문/통로 높이: **96~128px** (키의 1.5~2배, 타일 3~4칸)
- 단차/플랫폼 간격: 수직 `64~96px` (타일 2~3칸), 수평 점프 `96~160px` (타일 3~5칸)

### Godot 4 프로젝트 설정 체크리스트

```ini
display/window/size/viewport_width = 640
display/window/size/viewport_height = 360
display/window/stretch/mode = "viewport"
display/window/stretch/aspect = "keep"
display/window/stretch/scale_mode = "integer"
rendering/textures/canvas_textures/default_texture_filter = 0 ; Nearest
rendering/2d/snap/snap_2d_transforms_to_pixel = true
rendering/2d/snap/snap_2d_vertices_to_pixel = true
```

---

## 2. 통합 파이프라인 (코덱스 · 제미나이 강점 결합)

| 단계 | 사용하는 dotforge 기능 | 규칙 |
| :--- | :--- | :--- |
| **1. 바이옴 팔레트 확정** | `dotforge cycle --stage palette` | `max_colors: 64`, `reserve_transparent: true`, 불꽃·눈·피격색 `reserved_colors` 고정, `palette_swatch_16x.png` 검수 |
| **2. 원화 → 도트 변환** | `dotforge cycle --stage pixelize --lock-palette` | 배경 `palette_weight: 1.0`, 인물 `4.0~5.0`. 얼굴·금실·윤곽선 보호(`preserve_dark_lines: true`), `bayer4x4` 강도는 인물 `0.20~0.24`, 배경 `0.45~0.50` |
| **3. 캐릭터 관절 모션** | `rig.rs` (`rig::Bone`, `rig::knee`) | 얼굴·몸통은 고정, 다리·망토·머리칼만 역변환 최근접 샘플링. 접지선(발뒤꿈치/앞코) 보정 및 루프 경계 테스트 통과 |
| **4. 보스/전투 안무** | `timeline.rs` + `tools/ember_duel.html` | 접촉 좌표 우선 배치 후 보간. 히트스톱 정지 중에도 불꽃·망토 등 2차 모션은 독립 진행 |
| **5. 씬 합성 · 상호작용 · 조명** | `cycle --stage compose`, `lighting.rs`, `warp.rs` | 뒷광원은 배경에 선적용, 앞광원은 합성 후 적용. 바닥 반사는 장애물 마스크 필수(`render_wet_floor_reflection_masked`). 발바닥 그림자/수면 파문은 `interaction` 필드 사용 |
| **6. 자동 검증** | `dotforge validate`, `dotforge validate-gif` | 1× Indexed PNG 색상 수 상한, 배경/인물 `orphan4`/`orphan8` 분리 확인, GIF 루프 이음새 확인 |

---

## 3. Godot 4 내보내기 표준 (향후 CLI 통합 규격)

모든 에셋은 **같은 좌표계(원점: 좌상단, 캐릭터 기준점: 발바닥 중앙)**와 **잠긴 바이옴 팔레트**를 공유합니다.

### A. 캐릭터 / 보스 패키지 (`output/godot/actors/<id>/`)
- `sheet.png` — 투명 배경(인덱스 `63`), 셀 크기 통일(예: 주인공 `96×96`, 보스 `256×256`)
- `fx.png` (선택) — 무기 궤적, 불티, 마법진 별도 레이어 시트
- `actor.json` — Godot `AnimatedSprite2D` + `AnimationPlayer` 로더용 메타데이터:
  - `cell_size`: `[w, h]`
  - `pivot`: `[cx, bottom_y]` (발바닥 중앙)
  - `clips`: `{ "idle": { "frames": [...], "fps": 12, "loop": true, "durations_ms": [...] }, ... }`
  - `anchors`: 프레임별 발광점/손/무기 끝 좌표 (예: `torch`, `weapon_tip`)
  - `hitboxes` / `hurtboxes`: 프레임별 `[x, y, w, h]` (pivot 기준 상대 좌표)
  - `events`: `hitstop_ms`, `emit_projectile`, `footstep`

### B. 방(Room) 패럴랙스 패키지 (`output/godot/rooms/<id>/`)
- `bg_far.png` / `bg_mid.png` / `bg_near.png` — 원경·중경·근경 분리 레이어
- `fg_overlay.png` (선택) — 전경 기둥·안개·꽃잎
- `lights.json` — Godot `PointLight2D` / 셰이더 배치용 광원 좌표·반경·색상

### C. 타일셋 패키지 (`output/godot/tilesets/<biome>/`)
- `tiles_32.png` — `32×32` 지형/벽/플랫폼 아틀라스
- `props_16.png` — `16×16` 장식 소품 아틀라스
- `palette.json` — 해당 바이옴 공유 팔레트

---

## 4. 기존 `examples/` 정리 방향

당장 동작하는 코드는 깨지 않고 유지하되, 다음 순서로 CLI 서브커맨드화합니다.

1. **즉시 사용**: `dotforge cycle` + 직접 준비한 `640×360` + `64px` 캐릭터 기준 매니페스트
2. **다음 단계**: 관절 시트 내보내기를 `dotforge rig` 서브커맨드로 일반화 (`64px` 셀 규격 지원)
3. **보스/스킬 단계**: 타임라인/히트박스/뷰어 출력을 `dotforge timeline` 서브커맨드로 일반화
4. **엔진 연동 단계**: `dotforge export-godot`으로 위 `actor.json` / `SpriteFrames` 생성 및 `godot` 연동 테스트
