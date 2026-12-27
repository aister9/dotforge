# 한 장의 PNG에서 레이어 애니메이션까지

저장소 루트에서 실행한다. 설치된 서버에 네 도구가 보이지 않으면 `cargo build --release --locked -p dotforge-cli --bin dotforge`로 다시 빌드하고 MCP 서버를 재시작한다.

```sh
dotforge character animate scenes/characters/lulu.json --out-dir output/lulu
dotforge character animate scenes/characters/mio.json --out-dir output/mio
```

[루루](../scenes/characters/lulu.json)는 귀와 리본의 지연 동작과 눈 깜빡임을, [미오](../scenes/characters/mio.json)는 지팡이의 앞뒤 전환과 월아파를 보여 준다. 두 예제는 저장소의 쇼케이스 PNG를 재료로 새로 구성했다. 기존 쇼케이스 GIF와 동작이 다르다.

## 에이전트가 하는 일

사용자가 “여우 수인 약초상에게 작은 유리병을 들려서 숨 쉬는 대기 모션까지 만들어 줘”라고 요청하면, 에이전트가 투명 전신 PNG를 준비하고 원화에 맞게 JSON을 작성한다. 이미지 생성은 별도 도구가 담당한다. 얼굴이나 관절을 자동으로 인식하지 않으므로 새 그림에는 마스크와 피벗을 다시 맞춘다.

네 도구는 같은 인자를 받는다. 경로는 모두 서버 작업 폴더 또는 지정한 `cwd` 기준이다. 각 단계가 원화와 JSON부터 다시 계산하므로 수정은 레시피에 남긴다. 출력 폴더는 작업별로 분리한다. 같은 이름의 파일은 덮어쓰며 이전 실행의 다른 파일은 남을 수 있다.

```json
{"input":"scenes/characters/lulu.json","out_dir":"output/lulu"}
```

| MCP | CLI 단계 | 확인할 파일 |
|---|---|---|
| `dotforge_character_extract` | extract | base.png, base_2x.png, extract.json의 팔레트와 검사 결과 |
| `dotforge_character_layers` | layers | part_이름.png, layers.json의 기준 포즈 재합성 결과 |
| `dotforge_character_rig` | rig | rig.json의 파츠 순서, 부모, 피벗 |
| `dotforge_character_animate` | animate | 동작별 sheet.png, part_이름.png 시트, preview.gif, frames.json의 순서와 좌표 |

## 새 원화에 맞추기

1. **격자와 팔레트** — 먼저 아래처럼 extract만 실행한다. 원본 크기를 유지하려면 size를 생략한다. 확대된 픽셀 원화는 size 대신 `"cell":16`처럼 정수 셀 크기를 주면 오른쪽과 아래의 불완전한 셀을 버린다. 각 셀 안쪽 9개 표본으로 색을 투표한다. padding은 정수 또는 [왼쪽, 위, 오른쪽, 아래]이며 포함해서 최대 512×512다.

```json
{"source":"assets/raw/fox.png","size":[80,80],"padding":8,"max_colors":40}
```

2. **표정 보정** — 색 제한은 투명 0번 포함 2~256, 기본 40이다. extract.json의 palette 배열을 레시피로 복사하면 색 번호가 고정된다. 첫 불투명 색은 1번이다. alpha_threshold 기본값은 128이다. 단색 외곽 배경은 chroma(0~1), 외곽선은 outline 색 번호와 outline_skip 제외 번호 배열로 조절한다. edits는 [x,y,색 번호] 배열이다. 모든 좌표는 여백 포함 1배율 왼쪽 위가 [0,0]이다.
3. **분리** — parts에 뒤에서 앞으로 1~32개 파츠를 넣는다. 이름은 영문 소문자, 숫자, 밑줄 1~48자다. 첫 파츠를 `{"name":"body"}`로 두면 남는 픽셀을 받는다. rects의 [x,y,폭,높이]와 polygons의 꼭짓점 목록들을 합친 후 colors가 있으면 해당 색만 고른다. 겹치면 뒤에 적은 파츠가 소유한다. 관절 뒤에 숨은 픽셀은 fill에 edits와 같은 형식으로 추가한다. 재합성이 달라지면 실패한다.
4. **관절** — 파츠마다 pivot [x,y]를 주거나 경계 상자 중심을 쓴다. parent는 부모 이름이다. fixed는 움직이지 않는 루트에만 쓴다. protect는 회전을 막고 합성 후 해당 파츠의 색이 가려지면 실패한다. effect는 빈 이펙트 레이어이며 pivot을 명시한다.
5. **동작** — clips는 이름별 1~16개다. frames는 2~240, delay_cs는 1/100초 단위(기본 8, 최소 2), scale은 GIF 배율 1~8, columns는 시트 열 수다. tracks는 파츠별 오름차순 키 목록이다. frame은 0부터 시작한다. offset [dx,dy]와 angle(시계 방향 도)은 키 사이에서 선형 보간한다. hold가 참이면 다음 키까지 정지한다. 첫 키 전에는 기본 자세, 마지막 키 이후에는 마지막 값이 유지된다. shapes의 [색 번호, 꼭짓점 목록]과 edits는 변환 전 좌표로 그리며 다음 키에서 교체된다. order는 프레임 번호별 전체 파츠 이름 배열이며 다음 변경까지 유지된다.
6. **검수** — base.png와 확대본에서 눈과 손, 시트에서 접지와 관절을 확인한다. 프레임 경계 이탈, 팔레트 위반, GIF 검사 실패를 해결한 뒤 전달한다. 게임에서 파츠 시트를 쓰면 frames.json의 순서로 합성한다. 이미 변환된 시트에 피벗을 다시 적용하지 않는다.

신뢰하는 로컬 파일과 전용 출력 경로를 사용한다. cwd는 파일 접근을 제한하는 보안 경계가 아니다.
