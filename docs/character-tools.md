# 파츠 원화 또는 전신 PNG에서 레이어 애니메이션까지

새 캐릭터와 스킬 애니메이션은 **하나의 기준 자세에서 파츠를 분리하고 리깅하는 방식**을 기본으로 한다. 전신 원화 한 장이나 같은 자세의 독립 파츠 원화를 사용한다. 가려진 부분을 복원하고 관절과 레이어 순서, `tracks`로 움직인다. 동작이 커도 자동으로 자세별 원화 방식으로 전환하지 않는다. 사용자가 본타이드식 자세별 원화를 요청하거나 기존 레시피에 `pose_sheet`가 있을 때만 해당 경로를 사용한다.

저장소 루트에서 실행한다. 설치된 서버에 네 도구가 보이지 않으면 `cargo build --release --locked -p dotforge-cli --bin dotforge`로 다시 빌드하고 MCP 서버를 재시작한다.

```sh
dotforge character animate scenes/characters/lulu.json --out-dir output/lulu
dotforge character animate scenes/characters/mio.json --out-dir output/mio
```

[루루](../scenes/characters/lulu.json)는 귀와 리본의 지연 동작과 눈 깜빡임을, [미오](../scenes/characters/mio.json)는 지팡이의 앞뒤 전환과 월아파를 보여 준다. 두 예제는 저장소의 쇼케이스 PNG를 재료로 새로 구성했다. 기존 쇼케이스 GIF와 동작이 다르다.

## 완전한 파츠 원화로 시작하기

새 리그는 먼저 꼬리의 뿌리, 망토 안쪽, 머리카락 뒤의 몸통까지 각각 그린다. 모든 파츠는 같은 원점과 크기(각 변 최대 512)의 1× PNG로 저장한다. 알파는 0 또는 255만 사용하고 가려진 무늬 색도 공통 팔레트에 넣는다. 경로는 MCP 작업 폴더 기준이다.

```json
{
  "palette": ["#171936", "#cb452a", "#ffb856", "#24bfba"],
  "parts": [
    {"name":"tail", "master":{"source":"parts/tail.png","max_area_loss_pct":0,"min_contour_match_pct":100}},
    {"name":"body", "master":{"source":"parts/body.png"}}
  ]
}
```

최상위 `source`가 없으면 모든 일반 파츠에 `master.source`가 필요하다. extract는 뒤에서 앞으로 합성한다. 이때 size, cell, padding, chroma를 생략한다. effect에는 원화를 넣지 않는다. 별도 전신 source를 유지할 때는 필요한 파츠에만 master를 붙일 수 있다. 이 경우에도 파츠 원화는 패딩을 포함한 최종 격자에 맞춘다.

layers는 별도 마스크가 없으면 원본 알파로 파츠를 배정한다. 앞 파츠가 덮은 곳에서만 원본의 불투명 픽셀을 복사한다. 원본이 있으면 기하 추론보다 우선한다. 기준 포즈가 달라지면 실패한다. rig와 animate도 관절 보완과 조명 처리 전에 같은 검사를 반복한다. `before_*.png`, `restored_*.png`, `part_*.png`와 `silhouettes.json`을 확인한다.

각 파츠의 `master.before`와 `after`는 정지 상태에서 원본과 비교한다. 면적 손실률은 원본 불투명 픽셀 중 빠진 비율이다. 초과 픽셀은 extra로 따로 세며 손실을 상쇄하지 않는다. 외곽선 일치율은 상하좌우 중 투명 또는 캔버스 밖과 접하는 픽셀 집합의 교집합을 합집합으로 나눈 백분율이다. 구멍 경계도 포함한다. recolored는 공통 영역의 팔레트 인덱스 차이이며 별도 진단값이다. 기본 허용치는 손실 0%, 일치 100%다. 범위는 0~100이다.

기존 방식과 비교할 때 전신 source와 기존 마스크를 유지하고 `master.check_only: true`로 지정하면 원본이 복원이나 배정에 개입하지 않는다. 이때 silhouette.restore를 켜면 추론 결과를 측정한다. 차이가 있는 결과도 렌더링하려면 비교용 레시피에서만 최대 손실 100과 최소 일치 0을 지정한다. 완성본은 엄격한 기본값으로 재검사한다. 원본 없는 파츠에는 일치율이 제공되지 않는다. 회전 중에는 audit.json의 isolated_detached와 silhouette_visible 및 실제 프레임을 함께 확인한다.

[폭풍검사 예제](../scenes/characters/storm.json)와 [세 방식의 비교 결과](showcase/storm.md)에서 다섯 파츠의 합성 및 복원 과정을 확인할 수 있다.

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

## 레이어 선분리와 관절 복원

기존 MCP 도구의 인자는 그대로다. 이 절의 설정은 JSON에서 선택한다. 에이전트가 먼저 원화에 맞는 파츠 경계, 부모, 피벗을 지정한다. 엔진은 각 표본이 속한 레이어를 결정하고 겹침을 생성한 뒤 모든 프레임을 검사한다.

| 단계 | 설정과 확인할 결과 |
|---|---|
| extract | 최상위 `"layer_first":true`로 원화 표본마다 마스크를 적용한다. 기존 rects와 polygons는 여백을 포함한 캔버스 좌표다. 더 정밀한 경계가 필요하면 해당 파츠의 source_polygons에 원본 PNG 픽셀 좌표로 꼭짓점을 지정한다. 해당 파츠의 일반 영역 마스크를 대체한다. |
| layers | 같은 셀의 9개 표본에서 가장 많이 덮는 파츠가 픽셀을 소유한다. 동률은 뒤에 적은 파츠가 우선이다. 기본은 원래 합성 색을 유지한다. `"layer_colors":true`는 소유 파츠의 표본만으로 색을 다시 고른다. 원화와 비교 후 사용한다. |
| rig | 관절이 있는 자식에 joint와 명시적 pivot을 지정한다. 겹침은 hidden_이름.png로 따로 내보낸다. rig.json의 underpaint에서 개수를 확인한다. |
| animate | 각 클립의 audit.json에서 프레임별 gaps, detached, revealed, relit과 관절별 누락 좌표를 확인한다. |

최상위 island_limit은 0~64이며 기본은 0이다. layer_first를 켜고 8 정도에서 시작한다. 각 파츠에서 가장 큰 8방향 연결 영역은 보존하고, 한도 이하의 작은 조각을 접한 파츠에 재배정한다. 분리된 눈 장식 등 의도적인 조각이 있다면 0으로 둔다. extract.json의 reassigned는 바뀐 픽셀 수다.

아래는 부모가 body인 파츠의 예다.

```json
{"name":"arm","parent":"body","pivot":[66,52],"rects":[[66,45,25,16]],
 "joint":{"radius":3,"overlap":6}}
```

radius는 부모에 붙은 원래 관절 중심 검사 반경(1~16px)이다. overlap은 복원 반경(0~24px)이며 0이면 검사만 한다. 기존 자세에서 서로 가린 영역에 가까운 파츠 색을 연장한다. 보호 또는 고정된 부모는 바꾸지 않는다. 변환한 뒤 다른 캐릭터 파츠가 그 자리를 덮지 않을 때만 복원 픽셀을 표시한다. 자식 쪽에는 다음처럼 선택적으로 별도 원화 조각을 지정할 수 있다.

```json
{"radius":3,"overlap":6,"ink":11,"patch":{"source":"assets/raw/atlas.png","crop":[69,192,208,181]}}
```

crop은 왼쪽 위 x,y,너비,높이다. 관절 중심에 맞춘 정사각형 영역으로 매핑해 기존 팔레트에서 가까운 색을 쓴다. 투명한 곳은 ink, 생략 시 인접색으로 채운다. 자연스러운 해부학과 무늬가 필요한 경우 파츠 원화를 따로 준비한다.

## 명암과 검사 기준

클립에 다음 항목을 추가할 수 있다. ramps는 어두운 색부터 밝은 색 순으로 적은 중복 없는 불투명 인덱스 배열이다. direction은 화면에서 광원이 있는 방향이다. 음수 y는 위쪽이다.

```json
{"light":{"direction":[-0.6,-1],"ramps":[[10,11,12,13,14,15],[25,26,27,28,29,30]],
 "flashes":[{"frame":11,"position":[102,70],"radius":66,"duration":8,"strength":3.4,"rim":30}]},
 "max_gaps":0,"max_detached":0}
```

7×7 실루엣에서 표면 방향을 추정하고 회전 전후의 빛 입사 차이를 최대 두 단계로 반영한다. flashes는 시작 프레임에서 가장 밝고 duration 동안 약해진다. rim은 강하게 빛을 받는 가장자리의 선택 색이다. 보호·고정·이펙트 파츠와 램프에서 제외한 잉크는 유지한다. 광원 결과는 PNG와 GIF에 굽는다. 원화에 그려진 내부 그림자 선을 의미별로 분리하거나 물체 간 그림자를 계산하지 않는다.

검사에서 effect는 제외한다. gaps는 지정한 각 원 안의 빈 픽셀 합계이며 좌표는 관절당 프레임별 최대 32개를 기록한다. detached는 가장 큰 8방향 연결 영역 밖에 남은 불투명 픽셀 합계다. 두 한도는 클립 누계이며 생략하면 기록만 한다. 떨어진 소품, 분리된 손가락, 얼굴 옆 여백은 정상이어도 검출될 수 있다. revealed와 relit은 각각 노출된 복원 픽셀 수와 합성 전 색이 변경된 파츠 픽셀 수다.

## 회전하는 파츠의 명암 분리

parts 배열의 움직이는 파츠에 tones를 추가한다. 설의 소매는 털과 천을 따로 지정한다.

```json
{"name":"arm","tones":[
  {"ramp":[5,6,7,8,9],"base":7,"travel":2.1},
  {"ramp":[11,12,13,14],"base":12,"travel":1.8}
]}
```

원화를 고정 팔레트로 변환한 직후 파츠별로 색상 인덱스를 분류한다. 각 ramp는 어두운 색부터 밝은 색 순으로 중복 없이 지정한다. base는 양 끝을 제외한 기본색이다. 같은 파츠의 다른 ramp와 색을 공유할 수 없다. 점무늬, 눈, 외곽선 등 움직이지 않을 색은 제외한다. fixed, protect, effect에는 지정할 수 없다.

character layers부터 tone_<파츠>_base.png, tone_<파츠>_shadow.png, tone_<파츠>_highlight.png를 내보낸다. 이 순서로 불투명 픽셀을 덮으면 원래 파츠와 일치한다. 이 파일들은 검수용 출력이다. 애니메이션에서는 키프레임 편집까지 적용한 파츠에서 매번 분리한다.

클립의 light.direction을 파츠의 누적 회전각으로 역회전하고 기준 방향과의 차이에 travel(0~12픽셀)을 곱한다. 명암은 해당 재질 안에서만 정수 격자로 옮긴다. 작은 이동은 반올림으로 생략된다. 이 파츠에서 기존 회전 기반 윤곽 조명은 끄고 flashes는 합성한다. light 생략 시 원래 명암이 유지된다. audit.json의 tone_moves는 회전 변환 및 가림 처리 전 색이 달라진 파츠 픽셀 수다. relit은 이후 조명 패스만 센다. 동일한 팔레트 색을 공유하는 무늬와 음영은 자동으로 구분할 수 없다.

## 파츠별 간이 노멀맵

tones가 있는 파츠에 normal을 추가하면 명암 이동 대신 기준 실루엣에서 추정한 표면 방향으로 색 단계를 정한다.

```json
{"name":"tail","tones":[{"ramp":[5,6,7,8,9],"base":7,"travel":3.5}],
 "normal":{"radius":11,"strength":1.35}}
```

- radius는 2~16픽셀이다. 파츠의 반폭 근처에서 시작한다. 작은 값은 가장자리 위주로 반응하고 큰 값은 넓은 굴곡을 만든다. strength는 0~4이며 0은 원래 명암을 유지한다. normal을 켜면 travel은 사용하지 않는다.
- layers부터 normal_<파츠>.png를 생성한다. 투명 배경과 37개 방향으로 구성된 별도 38색 데이터 팔레트다. RGB는 오른쪽, 아래쪽, 화면 앞쪽을 각각 -1~1에서 0~255로 변환한다. 조명은 같은 방향표의 벡터를 사용한다. PNG는 확인용이다.
- 기준 파츠의 불투명 영역만 사용한다. 원 안의 빈 공간이 어느 방향에 몰렸는지 거리 가중치로 추정한다. 부모까지 합친 회전에 맞춰 light.direction을 파츠 로컬 방향으로 변환하고 확산광과 좁은 반사광을 계산한다. 기준 방향에서는 원래 색을 보존한다. 마법 flashes는 회전 후 기존 화면 좌표에서 적용한다.
- 클립의 local_sheets를 true로 지정하면 tones 파츠별로 local_<파츠>.png도 저장한다. 키 편집 및 명암 처리 후, 회전·이동·관절 보완·마법 반사광 전 상태다. 추가 시트도 메모리 한도에 포함한다.
- 실제 깊이나 다른 파츠가 드리우는 그림자는 추정하지 않는다. 가려져 잘린 실루엣도 가장자리로 본다. 기준 파츠에 없던 키프레임 추가 픽셀과 관절 보완 픽셀에는 노멀맵을 적용하지 않는다.

## 파츠 간 투영 그림자와 접촉 음영

light가 있는 클립에 shadows 배열을 넣는다. 예를 들어 설의 소매는 몸통에, 몸통은 꼬리에 그림자를 만든다.

```json
{"shadows":[
  {"caster":"arm","receiver":"body","distance":6,"radius":5,"cast":1.6,"ao":4.6},
  {"caster":"body","receiver":"tail","distance":6,"radius":7,"cast":1.5,"ao":5.0}
]}
```

- caster가 receiver보다 앞에 그려지는 프레임에만 동작한다. 같은 방향의 쌍은 한 번만, 클립당 최대 32쌍이다. effect는 참여할 수 없고 protect와 fixed는 받는 파츠로 지정할 수 없다. audit.json의 shadow_casters는 대상별로 그 프레임에 활성화된 파츠 이름을 기록한다.
- distance는 주광 방향을 따라 가림 파츠를 찾을 화면 거리(0~32픽셀), cast는 가려진 영역에서 감할 색 단계(0~2)다. 같은 거리로 각 마법 광원을 향해서도 차폐율을 구해 해당 반사광과 테두리 빛을 줄인다. 가림 마스크의 피복률만 보간한다.
- radius는 AO 반경(1~12픽셀), ao는 근처 가림 파츠의 가중 점유율에 곱하는 세기(0~6)다. 어느 한 효과를 끄려면 cast 또는 ao를 0으로 둔다. 여러 파츠가 겹치면 효과별 최댓값을 취하고 두 감광량의 합을 최대 두 단계로 제한한다.
- 매 프레임 회전, 이동, 가려진 관절 복원이 끝난 파츠의 불투명 픽셀로 계산한다. light.ramps에 포함된 색만 움직인다. 원본 파츠와 local 시트는 유지되고 part 시트와 최종 GIF에 반영된다. 활성화하면 대기 자세에도 적용된다.
- 화면 공간의 2D 근사다. 실제 깊이를 추정하지 않으며 별도의 3D 런타임이 필요 없다. 레시피에 shadows가 없으면 이전 조명 방식을 유지한다.

## 파츠 전체 윤곽 복원과 독립 검사

[아스터 쇼케이스](showcase/aster.md)에서 세 가지 결과를 비교하고 [유성우 레시피](../scenes/characters/aster.json)의 tail 파츠에서 설정을 확인할 수 있다.

관절 원 바깥의 잘린 꼬리, 망토, 머리카락은 관절 검사에서 놓칠 수 있다. 먼저 layers를 실행한다. 별도 옵션 없이도 silhouettes.json에 각 일반 파츠의 독립 검사 결과를 기록한다. 파츠의 앞뒤 관계는 레시피 parts 배열의 기준 자세 순서를 사용한다. 앞 파츠를 뒤에 적고 effect는 제외한다.

넓게 가린 파츠에 다음 항목을 추가하면 layers부터 자동 복원한다. 복원된 파츠로 명암, 노멀맵, 리그, 애니메이션을 다시 계산한다.

```json
{"silhouette":{"restore":true,"snap_ink":5,"max_detached":0,"max_holes":0,"max_unbacked":2}}
```

- side는 auto(기본), left, right, up, down 중 하나다. auto는 뒤쪽 파츠의 보이는 끝이 앞쪽 파츠와 맞닿았으나 받침이 없는 줄이 가장 길게 이어지는 방향을 고른다. 선택한 축에서 양쪽에 파츠가 보이는 가림 구간을 잇고, 바깥쪽 절단면은 양 끝을 잇는 곡선으로 연장한다. depth(선택, 1~64px)는 곡선의 볼록한 정도다. 생략하면 접촉 길이에서 추정한다. 빈 배경으로는 확장하지 않는다.
- outline은 윤곽색 팔레트 번호다. 기본은 외부 경계에서 가장 흔한 색이다. snap_ink는 0(기본)~8px다. restore가 켜진 상태에서 양수로 지정하면 잘린 경계의 양쪽에서 잉크선을 찾는다. 안쪽 잉크선까지의 픽셀은 앞 파츠에 넘기고, 앞 파츠 경계에서 뒤쪽과 같은 색이 잉크선까지 이어지면 해당 띠는 뒤 파츠로 돌려보낸다. 원래 무늬나 의도적인 선을 옮길 수 있으므로 필요할 때만 켠다. 이 단계 이후가 before다. snapped는 재배정 수, added는 자동 채움 수다.
- 기존 fill과 원래 보이는 픽셀은 덮어쓰지 않는다. 기준 합성본이 base.png와 다르면 중단한다. before_파츠.png, restored_파츠.png(추가분), part_파츠.png(복원 결과)를 비교한다. hidden_파츠.png는 별도 관절 받침이다.
- before와 after에서 components는 8방향 불투명 연결 영역 수, detached는 최대 영역 바깥 픽셀 수다. holes와 hole_pixels는 4방향으로 바깥에 닿지 않는 투명 영역 개수와 면적이다. unbacked_run은 선택한 방향의 접촉 경계 바로 뒤에 받침이 없는 최대 연속 줄 수다. 깊이, 색, 윤곽의 자연스러움까지 판정하지 않는다.
- max_detached, max_holes, max_unbacked는 해당 파츠의 after 한도다. 생략하면 수치만 기록한다. 초과 시 silhouettes.json에 결과를 남기고 실패한다. 클립 전체의 max_detached와 별개다.
- animate의 audit.json에서 isolated_detached는 silhouette을 지정한 파츠를 프레임마다 단독으로 변환한 직후의 분리 픽셀 수다. silhouette_visible은 복원 영역을 같은 자세로 변환했을 때 앞 레이어에 덮이지 않은 불투명 위치 수다. 수치가 최대인 프레임과 반대 방향의 자세를 확대해 본다.

하나의 실루엣에서 보이지 않던 무늬와 실제 깊이를 알 수 없다. 곡선의 양 끝이 없거나 여러 방향으로 복잡하게 잘리면 방향과 깊이, 경계 마스크를 조절하거나 직접 fill을 지정한다. 원래 고리인 장신구와 분리된 장식은 정상적인 구멍이나 조각을 포함할 수 있다.

## 선택 기능 · 본타이드식 자세별 원화와 리깅

이 방식을 선택한 경우 같은 캐릭터의 핵심 자세를 투명한 등분 시트로 준비한다. 기본 자세 PNG는 별도로 보관한다. 배경과 발광은 원화에서 제외한다. 기존 네 도구를 같은 입력으로 순서대로 호출한다.

1. `dotforge_character_extract`에서 `pose_sheet.grid`를 [열, 행]으로 지정한다. `rest`는 최상위 source, 다른 자세는 행 우선 0번부터 cell을 지정한다. 공통 palette와 max_colors를 잠그고 각 poses/<이름>/pose.png의 발바닥과 눈 높이를 검사한다. width는 여백을 포함한 셀 전체의 목표 너비이며 offset은 기준 캔버스에서의 좌상단이다.
2. `dotforge_character_layers`에서 rest.bones에 파츠별 관절선을 넣는다. 첫 점은 피벗, 두 번째 점은 회전 방향, 이후 점은 픽셀 배정용이다. 다른 자세의 생략한 선은 불투명 경계 상자를 기준으로 옮긴다. 손과 무기처럼 서로 교차하는 구간은 위치를 직접 지정한다. 자동으로 신체를 인식하는 기능은 없다. 겹침에는 overlap 1~3부터 시도하고 독립 파츠와 재합성본을 검사한다.
3. `dotforge_character_rig`에서 clips의 pose_keys를 0부터 오름차순으로 지정한다. 회전할 파츠만 pose_rotate를 켜고, 물건을 손과 함께 움직일 때는 pose_follow로 기준 파츠의 변위를 사용한다. poses.json을 검사한다.
4. `dotforge_character_animate`에서 키 사이의 이동과 회전은 보간되고 그림은 switch 시점에 바뀐다. hold는 다음 키까지 자세를 유지한다. variants로 특정 파츠만 다른 원화에서 선택할 수 있다. frames.json의 drawings와 bridge_pixels, audit.json의 detached와 isolated_detached를 확인한다. 전환 직전과 직후에 손·얼굴·접지·무기 끝을 확대한다. 자세 차이가 커서 튀면 중간 원화를 추가한다. 자세별 시트와 단일 포즈 master는 별도 모드다.

### 최소 레시피

아래 예시는 32×32 기본 PNG와 64×32 투명 2칸 시트를 사용한다. 세 입력 그림에 두 파츠가 모두 보여야 한다. 모든 점은 offset을 적용한 뒤의 1배율 캔버스 좌표다. 서버 작업 폴더에서 상대 경로를 해석한다.

```json
{
  "source":"idle.png",
  "palette":["#130e29","#413669","#48e6d4","#fff8da"],
  "parts":[{"name":"body"},{"name":"wand","pose_rotate":true}],
  "pose_sheet":{
    "source":"poses.png","grid":[2,1],"overlap":2,
    "poses":{
      "rest":{"bones":{"body":[[12,14],[12,25]],"wand":[[21,17],[22,6]]}},
      "wind":{"cell":0,"width":32,"offset":[0,0],"bones":{"wand":[[17,17],[7,7]]}},
      "cast":{"cell":1,"bones":{"body":[[15,16],[13,25]],"wand":[[19,16],[29,15]]}}
    }
  },
  "clips":{"spell":{"frames":21,"delay_cs":5,"pose_keys":[
    {"frame":0,"pose":"rest"},{"frame":6,"pose":"wind","switch":0.7},
    {"frame":9,"pose":"cast","hold":true},{"frame":12,"pose":"cast"},
    {"frame":20,"pose":"rest"}
  ]}}
}
```

- 시트는 최대 64자세(rest 포함), 파츠는 이펙트 포함 최대 32개다. 셀과 원본 격자 비율로 3×3 표본을 뽑아 팔레트 인덱스 최빈값을 사용한다. 투명 배경을 사용한다. 잘린 픽셀, 빈 파츠, 잘못된 그리드 및 재합성 불일치는 오류다.
- 선과 가장 가까운 픽셀을 파츠에 배정한다. 거리가 같으면 앞 파츠가 우선이다. overlap은 앞 파츠 뒤에만 색을 0~8픽셀 연장한다. 기본 자세용 rects, polygons, fill, master, joint, parent, fixed, silhouette와 함께 쓰지 않는다. 기존 단일 원화 형식은 그대로 사용할 수 있다.
- pose_keys는 피벗의 선형 이동과 선택적인 최단각 회전을 사용한다. switch는 해당 키에서 다음 키까지의 전환 비율로 0 초과 1 이하, 기본값은 0.5다. 예를 들어 `"variants":{"wand":"wind"}`를 cast 키에 추가하면 해당 키의 지팡이는 wind 원화를 사용한다. pose_follow는 연결한 파츠의 **원화 간 이동량**을 사용하며 추가 tracks 변형은 상속하지 않는다. 변형 적용 후의 픽셀은 정수 격자에 놓인다.
- 클립의 `"effect_sheets":{"spark":"fx.png"}`는 effect 파츠에 기존 시트를 매 프레임 공급한다. 크기는 (캔버스 너비 × columns, 캔버스 높이 × 올림(frames / columns))이다. 불투명 색은 팔레트에 있어야 한다. 기존 tracks의 offset과 angle은 보간에 더해진다. hold는 자세 키만 정지시키므로 효과와 보조 움직임을 따로 유지할 수 있다.
- 회전 후 떨어진 픽셀이 늘면 원래 연결된 픽셀의 좌표를 전방 투영해 빈 곳을 보완한다. frames.json의 bridge_pixels는 추가한 픽셀 수다. poses.json의 angle은 라디안, 기존 tracks.angle은 도 단위다. 별도 관절 마스크를 쓰지 않는 이 모드에서는 gaps 수치만으로 접촉 상태를 판정하지 않는다.

### 자세별 원화 보존과 디테일 검사

V7처럼 각 자세의 그림을 사용한다. 얼굴 전체를 교체하기 전에 눈, 귀 옆 장신구, 옷단, 장비 장식에 각각 `parts[].detail_checks`를 설정한다. 이 검사는 픽셀을 변경하지 않는다. 같은 파츠에 `identity`를 함께 지정할 수 없다. 클립마다 pose_keys가 필요하다.

```json
{"name":"head","detail_checks":{"ear_star":{"colors":[21,27,28,29],"min_pct":70,"boxes":{"rest":[49,27,6,7],"fire":[58,36,7,7]}}}}
```

- colors는 공통 팔레트의 불투명 인덱스다. boxes는 자세별 1× 캔버스의 [x,y,너비,높이]다. 생략한 자세는 파츠 전체를 검사한다. 여러 장식이 같은 색을 쓰면 각 자세에 작은 영역을 지정한다. rest 표본은 비어 있을 수 없다. 레시피당 최대 64개까지 검사한다.
- layers와 rig의 루트 details.json에서 reference와 source는 기준과 현재 자세의 표본 수다. shared는 색마다 두 개수의 최솟값을 더한 값이다. shared/reference가 min_pct(1~100%) 미만이면 review가 켜진다. 위치·형태의 동일성이나 추가 픽셀은 판정하지 않는다.
- animate는 클립별 details.json도 쓴다. 선택된 원화의 표본을 실제 관절 변환으로 투영한다. matched는 같은 색으로 남은 고유 좌표 수, covered는 그중 앞 레이어가 덮은 수, visible은 나머지다. 표본이 없거나 visible/source가 기준 미만이면 visibility.review가 켜진다. 회전 반올림과 조명도 일치율을 낮출 수 있다. source_review는 원화 비교 결과다.
- MCP 결과의 detail_reviews는 원화 경고 건수, clips의 detail_review_frames는 두 종류 중 하나라도 경고가 있는 프레임 수다. 경고는 렌더를 중단하지 않는다. 효과를 끈 클립과 최종 합성을 같은 시점에서 비교하고 의도된 가림과 손실을 구분한다. 수정이 필요하면 해당 자세의 원화나 마스크, 순서만 조정한다.

### 선택 사항 · 파츠 교체와 중간 원화 선택

얼굴은 파츠에 `"identity":"rest"`를 지정해 기준 자세의 그림을 정수 이동한다. 장비는 여기에 `"pose_rotate":true`를 추가한다. 각 자세의 첫 관절점을 손잡이에 맞추고 두 번째 점을 장비 끝 방향으로 지정한다. 고정한 파츠는 포즈별 그림을 교체하지 않고 조명과 색상 편집을 건너뛴다. 회전 시 재표본화로 외곽선 픽셀 수가 바뀔 수 있다. 얼굴이 장비 뒤로 숨지 않도록 order와 접촉점을 점검한다.

변화가 큰 동작에는 양 끝 자세를 참고해 **별개의 중간 원화 후보**를 그린다. 기존 시트의 빈 칸 또는 동일한 열·행 수의 두 번째 시트를 사용한다. 후자는 pose_sheet.extra_source에 경로를 넣고 해당 자세에 extra를 true로 지정한다. 자동 배치를 시험할 때 후보를 pose_keys에 미리 넣지 않는다. 클립에 `"auto_inbetweens":{"threshold":9,"candidates":["gather","step"]}`를 추가하고 rig를 호출한다. 후보는 실제로 등록한 자세 이름으로 바꾼다.

inbetweens.json에서 교체 전후 변화량과 삽입된 프레임을 확인한다. 큰 변화가 남는 구간은 추가 후보를 그리거나 피벗을 수정한다. 엔진은 제공된 원화 중에서 선택하며 새로운 이미지를 합성해 그리지는 않는다. frames.json의 drawings는 동작 기준, identities는 실제 고정 원본이다. 얼굴 파츠는 피벗을 맞춘 뒤 기준 원화와 비교하고, 장비는 길이·손 접촉과 회전 중 분리 픽셀을 확인한다. 캐릭터 단독 시트로 전환 직전과 직후를 비교한다.

각 구간에서 모든 일반 파츠의 피벗 변위 제곱에 회전 파츠의 각도 변화에 따른 반지름 24px 방향점의 이동 거리 제곱을 더하고, 파츠 수로 나눠 제곱근을 구한다. 이 값은 시각 품질 점수가 아니다. threshold는 양수이고, 후보 수는 최대 64개다. 두 키의 간격이 2프레임 이상이고 첫 키가 hold가 아니면서 변화량이 threshold 이상이면 후보마다 양쪽 변화량 중 큰 값을 비교한다. 그 값이 가장 작고 기존 변화량보다 작은 후보 하나를 중간 프레임에 추가한다. 홀수 간격은 뒤쪽으로 올림한다. 같은 후보가 여러 구간에서 선택될 수 있다. 적합한 후보가 없으면 원래 키를 유지한다.

예를 들어 원본 시트의 0번 칸이 준비 자세이고 후보 시트의 0번 칸이 중간 자세라면 아래처럼 지정한다. 실제 좌표와 팔레트는 원화에 맞춘다.

```json
{
 "source":"idle.png","palette":["#130e29","#48e6d4","#fff8da"],
 "parts":[{"name":"coat"},{"name":"staff","pose_rotate":true},{"name":"head"}],
 "pose_sheet":{"source":"key.png","extra_source":"transition.png","grid":[1,1],
   "poses":{"rest":{"bones":{"head":[[16,12]],"coat":[[16,21]],"staff":[[23,19],[24,5]]}},
            "cast":{"cell":0,"bones":{"staff":[[22,20],[30,20]]}},
            "step":{"extra":true,"cell":0,"bones":{"staff":[[22,20],[29,11]]}}}},
 "clips":{"cast":{"frames":9,"pose_keys":[{"frame":0,"pose":"rest"},{"frame":8,"pose":"cast"}],
 "auto_inbetweens":{"threshold":9,"candidates":["step"]}}}
}
```
