# dotforge 6면 복셀 베이크

프로젝트 루트에서 실행합니다. 기본 Python 인터프리터는 `python`이며, 다른 설치에서는 `--python` 또는 `DOTFORGE_PYTHON` 환경 변수로 지정합니다. Python 3.10 이상과 NumPy, SciPy, OpenCV, trimesh가 필요합니다. Rust CLI는 빌드한 저장소의 `tools/voxel_cycle.py`를 실행합니다.

```powershell
./target/release/dotforge.exe voxel scenes/voxels/<name>.json
./target/release/dotforge.exe render output/voxels/<name>/<name>.scene.json -o output/voxels/<name>/native.png
python tools/test_voxel_cycle.py
```

## 입력

원화 생성과 6면도 제작은 사전 작업입니다. 명령은 저장한 참조도와 설정에서 시작합니다. 출력 경로 기본값은 `output/voxels/<name>`입니다. `--out-dir`로 바꿀 수 있습니다.

- `size`는 `8~256`, `colors`는 `2~255`입니다. 빈 칸은 `0`입니다.
- `sheet`는 자홍색 배경의 PNG입니다. `views`의 `front`, `back`, `right`, `left`, `top`, `bottom`에 `crop [x,y,width,height]` 또는 별도 `source` 파일 경로를 줍니다. 모든 파일 경로는 설정 파일 기준입니다. 정사각형 512 단위 좌표로 정규화한 다음 `flip_x`, `flip_y`, `offset [dx,dy]` 순으로 적용합니다.
- 앞뒤는 오른쪽과 아래 방향, 좌우는 뒤쪽과 아래 방향, 위아래는 오른쪽과 뒤쪽 방향으로 정렬합니다. `reference.png`는 정렬 전의 참조도이며, `inspection.png`는 저장된 모델의 정투영입니다. 각 시트 첫 줄은 정면, 후면, 캐릭터의 오른쪽입니다. 둘째 줄은 왼쪽, 위, 아래입니다.
- `parts`를 생략하면 6개 마스크의 교집합을 사용합니다. `tolerance`는 정면 외 투영에 허용하는 오차입니다. `warm_despill`은 자홍색 오염을 줄이기 위해 파랑 채널을 제한하므로 푸른색 모델에서는 끕니다.
- 서로 일치하지 않는 그림에는 `parts`를 지정할 수 있습니다. `rows`의 각 단면은 `[위에서 잰 높이, 왼쪽 x, 오른쪽 x, 뒤쪽으로 잰 중심 깊이, 깊이 반경]`입니다. 높이 오름차순으로 지정합니다. `flow`는 오른쪽으로 갈수록 증가하는 깊이, `wave`는 주름 진폭입니다. 단면의 중심부는 유지하고 외곽은 앞뒤와 측면, 상하 마스크를 사용해 깎습니다. 가까운 작은 조각은 연결하고 먼 잔여 조각은 버리므로 여러 독립 오브젝트에는 적합하지 않습니다.
- 6방향 색은 표면 방향으로 가중하고 하나의 팔레트로 양자화합니다. `side_weight`는 정면과 후면 이외의 색 가중치입니다.

## 결과 확인

`viewer.html`은 외부 연결 없이 WebGL 2로 열립니다. `VOX`는 전체 부피, `GLB`는 외부 면의 정점색 메시, `scene.json`은 dotforge `voxel3d` 렌더용 외피입니다. `native.png`에는 배경색이 한 가지 추가됩니다. 모델에 리그는 없습니다.

`report.json`의 `silhouette_iou`는 정렬한 마스크와 복셀 투영의 교집합 면적을 합집합 면적으로 나눈 값입니다. 그림에 없는 깊이의 정확도를 뜻하지 않습니다. 망토 안쪽, 머리카락 사이, 의복 아래처럼 보이지 않는 영역은 추정 형상입니다.

## 깊이와 물리 제약 옵션

```powershell
./target/release/dotforge.exe voxel scenes/voxels/<name>-depth.json
python -m unittest discover -s tools -p 'test_voxel*.py'
```

기존 설정에는 영향이 없습니다. `drape` 옵션은 캐릭터별 가이드와 색상 마스크를 사용하므로 다른 캐릭터에 적용할 때는 단면, 가이드와 색상 조건을 다시 맞춰야 합니다.

- Depth Anything 로컬 모델은 `depth_model` 또는 `DOTFORGE_DEPTH_MODEL`에서 읽습니다. PyTorch와 transformers가 필요하며 가중치는 저장소에 포함하지 않습니다.
- `maps`의 depth PNG는 16비트 상대 깊이입니다. `0`은 배경, 밝은 쪽은 가까운 표면입니다. 각 시점의 범위가 다릅니다. normal PNG는 깊이 기울기에서 얻은 카메라 공간 노멀입니다. 축은 오른쪽, 위, 카메라 방향입니다.
- 카메라 원근에 따른 큰 기울기를 빼고 국소 깊이 차이와 노멀 변화량을 단면에 적용합니다. 움직임을 위한 리깅은 없습니다.
- `guides`는 제어점 `[x, y, 깊이, 반지름]` 목록입니다. `pin`은 어깨 고정점입니다. `gravity`, `wind`, `steps`는 위치 기반 제약 계산의 상대값입니다. 길이 제약과 원형 복원력을 사용하며, 복셀 공간에서 충돌을 제거합니다. `clearance`는 512 단위 좌표계 값입니다.
- GLB의 부위별 메시를 개별 선택할 수 있으며 별도 VOX 파일의 좌표계와 팔레트는 동일합니다.

## 부위 분리 (`surface_regions`)

`./target/release/dotforge.exe voxel scenes/voxels/<name>-layers.json`으로 실행합니다. 기존 깊이 버전과 별도 경로를 사용합니다. `surface_regions`는 캐릭터별로 지정하는 참조도 영역입니다. `front_arm`, `back_arm`, `gold_side`, `bare_side`는 정렬 후 `[높이, 시작 열, 끝 열]`이며 `yoke`는 `[높이, 시작 열, 끝 열, 시작 깊이, 끝 깊이]`입니다. 측면 팔이 옷에 중복 투영되는 부분은 인접 천의 색으로 보완합니다. 실제 가려진 표면은 추정한 결과입니다.

GLB와 `viewer.html`에서 부위별 그룹을 개별 선택할 수 있으며 모든 부품 VOX는 원점을 공유합니다.

## 자동 의미 분할 재구성

```powershell
./target/release/dotforge.exe voxel scenes/voxels/<name>-semantic.json
python tools/compare_semantic.py
```

두 번째 명령은 기존 레이어 출력도 필요합니다. 두 VOX를 읽어 같은 각도로 렌더링하고, 동일한 여섯 실루엣에 투영해 IoU를 계산합니다. 이 지표는 외곽선만 비교합니다.

- 입력은 마젠타 배경 원화와 6면도입니다. `crop`은 시트의 각 뷰를 분리합니다.
- 기존 깊이 모델과 함께 로컬 Transformers용 Grounding DINO와 SAM 2가 필요합니다. `DOTFORGE_SEG_MODELS` 아래 `dino`, `sam` 폴더와 `DOTFORGE_DEPTH_MODEL`에서 가중치를 읽습니다. 환경 변수가 없으면 장면 설정 경로를 사용합니다.
- 텍스트 질의로 각 이미지에서 후보 상자와 마스크를 얻고, 원화의 두께·6면도 윤곽·깊이·노멀을 이용해 부위별 VOX와 공통 좌표계 `viewer.html`을 출력합니다.
