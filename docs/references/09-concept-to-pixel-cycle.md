# 원화 기반 도트 생성 사이클 (`dotforge cycle`)

원화(캐릭터·배경)를 **공유 Oklab 팔레트**, **레이어 분리**, **단계별 검수 게이트**를 거쳐 일관된 도트 에셋으로 변환·반복 보정하는 표준 사이클입니다.

## 사이클 흐름

```text
[1] 원화 준비 (배경 + 크로마키 캐릭터)
        ↓
[2] 팔레트 추출 (--stage palette)
        → palette.json + palette_swatch_16x.png 확인
        ↓
[3] 도트화 & 레이어 분리 (--stage pixelize --lock-palette)
        → layers/000_bg.png, layers/001_<char>.png, layers.json
        → qc/<char>_1x.png, qc/<char>_3x.png
        ↓
[4] 합성 & 검증 (--stage compose --lock-palette)
        → composite_1x.png, composite_2x.png, report.json
        → 레이어별 orphan4 / orphan8 비율 확인 후 디더링·외곽선·크기 보정
        ↓
[5] (선택) 모션/조명 확장
        → 기존 rig.rs / warp.rs / lighting.rs 단계로 애니메이션 시트 제작
```

> **핵심 원칙**: 색·디더링·외곽선·크기를 튜닝할 때는 반드시 `--lock-palette`를 붙여 `palette.json`이 매번 흔들리지 않게 유지합니다.

## 매니페스트 작성 (`scenes/cycles/<name>.cycle.json`)

직접 준비한 저작권 클린 원화(배경·크로마키 캐릭터) 경로를 매니페스트에 연결해 사용합니다.

- `width`, `height`, `max_colors`: 최종 네이티브 도트 캔버스 크기와 엄격한 색상 상한 (`<= 256`).
- `reserve_transparent`: 투명 슬롯 1칸 예약 여부 (캐릭터 포함 시 `true` 권장).
- `reserved_colors`: 불꽃, 눈빛 등 절대 사라지면 안 되는 핵심 포인트 컬러 HEX 배열.
- `background` (선택):
  - `vertical_bias`: 캔버스 비율로 크롭할 때 세로 정렬 (`0.0` 위 ~ `1.0` 아래).
  - `palette_weight`: Oklab k-Means++ 추출 시 배경 가중치 (보통 `1.0`).
  - `dither_matrix` / `dither_strength`: 배경은 거친 질감(`bayer4x4`, `0.45~0.50`)도 잘 어울림.
- `characters[]` (선택, 복수 지원):
  - `chroma_key`: 외곽 연결 Oklab 크로마키 제거 (`max_oklab_dist`, `despill_fringe`).
  - `target_width`, `target_height`: 최종 도트 스프라이트 크기.
  - `anchor_x`, `anchor_y`: 합성 캔버스 기준 발바닥 중앙 좌표.
  - `palette_weight`: 인물이 팔레트 슬롯을 충분히 가져가도록 `3.5~5.0` 권장.
  - `dither_strength`: 얼굴/금실 등 좁은 클러스터를 지키기 위해 `0.15~0.25` 권장.
  - `preserve_dark_lines`: 축소 시 잉크/윤곽선을 살림.
  - `outline`: `none` | `solid` | `sel_out` (`color_index`).
- `lighting` (선택): `ambient_darken`, `ambient_tint`, `lights[]` (`PointLightSpec` 동일 구조).

## 실행 명령

```powershell
# 1단계: 공유 팔레트 추출 및 스와치 확인
cargo run --release -p dotforge-cli -- cycle scenes/cycles/<name>.cycle.json --stage palette

# 2단계: 팔레트를 잠근 채 도트화·레이어 분리·캐릭터 3배 확대 QC
cargo run --release -p dotforge-cli -- cycle scenes/cycles/<name>.cycle.json --stage pixelize --lock-palette

# 3단계: 합성 + 조명 + 레이어별/전체 검증 리포트
cargo run --release -p dotforge-cli -- cycle scenes/cycles/<name>.cycle.json --stage compose --lock-palette --scale 2

# 한 번에 전체 실행 (기본값)
cargo run --release -p dotforge-cli -- cycle scenes/cycles/<name>.cycle.json --scale 2
```

## 검수 체크리스트

1. **스와치 (`palette_swatch_16x.png`)**: 핵심 예약색(불꽃·눈·피부·금실)과 배경 명암 단계가 충분히 확보되었는가?
2. **캐릭터 확대 (`qc/<char>_3x.png`)**: 얼굴·눈·손 실루엣이 뭉개지지 않았는가? 크로마키 프린지(자홍색 테두리 등)가 남아있지 않은가?
3. **고립 픽셀 (`report.json`)**:
   - 배경과 캐릭터를 **따로** 확인합니다. (배경 디더링 때문에 전체 `orphan_8` 수치가 높아 보여도 정상일 수 있습니다.)
   - 캐릭터 `true_orphan_8_ratio`가 높다면 `dither_strength`를 낮추거나 `remove_orphans: true`를 검토합니다.
4. **접지·스케일 (`composite_2x.png`)**: `anchor_x`, `anchor_y`가 바닥 원근과 맞고 인물과 배경이 같은 도트 밀도(Mixel 없음)로 어울리는가?
5. **깊이 기반 광원 분리**: 배경 뒤쪽 광원(벽 횃불·창문 등)은 반드시 **배경 레이어에만 먼저 적용**한 뒤 전경 캐릭터를 합성합니다. 전경 광원(바닥 촛불 등)만 합성 후 적용해 뒷광원이 앞 레이어 캐릭터를 뚫고 비치지 않게 합니다.
6. **모션 확장**: 정지 원화 도트화가 확정되면 같은 팔레트·휴지 스프라이트를 재사용해 `rig::Bone`/`rig::knee` 관절·보행·시전 클립으로 확장합니다.
