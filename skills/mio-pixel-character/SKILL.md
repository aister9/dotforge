---
name: mio-pixel-character
description: 미오 방식으로 오리지널 SD 수인, 판타지 캐릭터 원화 한 장에서 고정 팔레트 도트 스프라이트와 리깅용 파츠를 제작한다. Use for Mio-style layered chibi character assets or their animation in dotforge. 배경 제작이나 독립 VFX 수정에는 사용하지 않는다.
---

# 미오식 픽셀 캐릭터

새 캐릭터와 스킬 애니메이션은 **하나의 기준 자세에서 파츠를 분리하고 리깅하는 방식**을 기본으로 한다. 전신 원화 한 장이나 같은 자세의 독립 파츠 원화를 사용한다. 가려진 부분을 복원하고 관절과 레이어 순서, `tracks`로 움직인다. 동작이 커도 자동으로 자세별 원화 방식으로 전환하지 않는다. 사용자가 본타이드식 자세별 원화를 요청하거나 기존 레시피에 `pose_sheet`가 있을 때만 해당 경로를 사용한다.

저장소의 skills/pixel-art/SKILL.md와 [제작 노트](references/method.md)를 먼저 확인한다. 미오의 캐릭터 디자인을 복제하지 말고 비율, 표정의 가독성, 레이어 분리 원칙을 계승한다.

[캐릭터 도구](../../docs/character-tools.md)를 기본으로 사용한다. 완전한 파츠가 있으면 scenes/characters/storm.json을, 전신 한 장에서 시작하면 scenes/characters/lulu.json 또는 mio.json을 참고해 별도 JSON으로 작성한다. dotforge_character_extract → dotforge_character_layers → dotforge_character_rig → dotforge_character_animate 순으로 호출한다. MCP가 없으면 같은 단계의 dotforge character CLI를 쓴다. 예제의 마스크와 관절을 새 원화에 그대로 적용하지 않는다.

한 장의 원화에서 큰 회전이 있는 리그를 만들 때는 레시피에 layer_first를 켜고 island_limit 8부터 시험한다. 기존 가시 색을 유지하려면 layer_colors를 끈다. 움직이는 관절의 자식 파츠마다 pivot과 parent, joint의 radius와 overlap을 지정한다. 별도 복원 원화가 있으면 patch에 경로와 crop을 넣는다. 기준 포즈를 잠근 뒤 최대로 회전하는 프레임의 audit.json과 실제 확대본을 함께 확인한다. 명암이 고정되어 보이면 해당 클립의 light에 재질별 ramps와 direction을 지정하고, 마법 발동 시 flashes를 넣는다. 팔레트의 잉크와 표정은 빼고 고정 명암 시트와 실루엣을 비교한다.

1. 종족, 직업, 멀리서 읽히는 실루엣, 대표 소품 하나와 포인트 색 하나를 결정한다. 요청이 없다면 오른쪽 3/4 전신, 귀 제외 2.3~2.6등신, 발이 떨어진 대기 자세로 시작한다.
2. 사용자 원화를 존중한다. 새 애니메이션은 합성 전에 꼬리, 망토, 머리카락, 몸통, 팔다리와 소품을 끝까지 그린 독립 파츠 원화로 준비한다. 필요하면 imagegen으로 원화를 생성하고 assets/raw 아래 보관한다. 한 장만 받으면 가려진 무늬를 별도로 완성하고 추정한 부분을 기록한다.
3. 네이티브 높이와 중심축을 정한 후 dotforge-core로 투명 인덱스 포함 기본 40색을 잠근다. 셀 안쪽 표본의 인덱스 최빈값으로 격자를 복원한다. 1배율에서 눈, 입, 액세서리, 발 윤곽을 직접 정리하고 결과를 기준 포즈로 고정한다.
4. 같은 1× 캔버스, 이진 알파, 공통 팔레트로 각 파츠 PNG를 보존한다. 뒤에서 앞으로 피벗과 `"master":{"source":"parts/tail.png"}`를 지정한다. 전 파츠가 있으면 palette를 명시하고 최상위 source와 마스크를 생략해 extract에서 합성한다. layers의 silhouettes.json에서 master.after.area_loss_pct 0, contour_match_pct 100, extra와 recolored 0을 확인한다. 어긋나면 원본 정렬과 배정을 고친다. 추론 결과를 원본으로 재사용하지 않는다.
5. 캐릭터 요청은 기본 자세를 우선 완성한다. 동작을 만들면 보호 영역은 정수 이동만 하고 관절, 접지, 지연 동작을 분리한다. 공격 요청에 한해 소품의 앞뒤 전환, 손 접점, 히트스톱과 별개로 흐르는 이펙트 시간을 설계한다.
6. 파츠 재합성과 기준 포즈, 표정 보호 픽셀, 프레임 경계와 팔레트를 검사한다. dotforge validate와 GIF가 있으면 validate-gif에 실제 상한을 넘긴다. 1×와 2×, 모션 접촉표를 확인한다. 원화, 투명 에셋, 확대본, 레이어, 재현 코드와 검증 결과를 구분해 전달한다.

팔이나 꼬리 내부 명암을 옮길 때는 parts의 tones에 재질별 ramp, base, travel을 지정하고 light.direction과 함께 사용한다. 무늬와 잉크는 ramp에서 제외한다. tone PNG 세 장의 기준 포즈 재합성과 반사광을 끈 비교, audit.json의 tone_moves를 확인한다. 상세 설정은 docs/character-tools.md를 참고한다.

회전할 때 그림자의 면적까지 바꾸려면 tones가 있는 파츠에 normal을 넣고 radius는 파츠 반폭, strength는 1부터 시험한다. local_sheets로 회전 전 명암 형태를 비교하고 점무늬와 얼굴, 첫 프레임을 확인한다. normal PNG는 캐릭터와 분리된 38색 데이터 팔레트로 검사한다.

앞뒤 파츠 간 그림자는 클립의 light와 shadows를 함께 설정한다. caster와 receiver 순서를 지정하고 거리와 AO 반경은 네이티브 픽셀 단위로 맞춘다. 각 효과를 따로 켜 비교하고 순서 전환, 노출된 관절, 대기 자세와 루프 이음새를 확인한다.

### 가려진 파츠의 독립 검사

관절 검사에 통과해도 꼬리, 망토, 뒷머리의 잘린 면을 따로 확인한다. dotforge_character_layers 결과의 silhouettes.json과 각 part PNG를 먼저 보고, 긴 unbacked_run이 있는 둥근 파츠에는 `"silhouette":{"restore":true}`를 넣고 다시 실행한다. 앞쪽 소매나 귀의 잉크가 남으면 snap_ink를 3~5로 시험하고, 무늬가 앞 파츠로 넘어가면 0으로 되돌린다. 기준 합성본과 before, restored, part를 비교하고 의도적인 구멍·분리 장식을 구분해 파츠별 max_holes, max_detached, max_unbacked를 정한다. 애니메이션 audit.json의 silhouette_visible이 가장 큰 자세와 반대 자세를 확대해 확인하고 isolated_detached도 점검한다. 형태가 부자연스러우면 side와 depth를 조정하거나 fill로 보완한다. 자세한 설정은 dotforge 저장소의 docs/character-tools.md를 따른다.

## 선택 기능 · 본타이드식 자세별 원화와 리깅

이 방식을 선택한 경우 같은 캐릭터의 핵심 자세를 투명한 등분 시트로 준비한다. 기본 자세 PNG는 별도로 보관한다. 배경과 발광은 원화에서 제외한다. 기존 네 도구를 같은 입력으로 순서대로 호출한다.

1. `dotforge_character_extract`에서 `pose_sheet.grid`를 [열, 행]으로 지정한다. `rest`는 최상위 source, 다른 자세는 행 우선 0번부터 cell을 지정한다. 공통 palette와 max_colors를 잠그고 각 poses/<이름>/pose.png의 발바닥과 눈 높이를 검사한다. width는 여백을 포함한 셀 전체의 목표 너비이며 offset은 기준 캔버스에서의 좌상단이다.
2. `dotforge_character_layers`에서 rest.bones에 파츠별 관절선을 넣는다. 첫 점은 피벗, 두 번째 점은 회전 방향, 이후 점은 픽셀 배정용이다. 다른 자세의 생략한 선은 불투명 경계 상자를 기준으로 옮긴다. 손과 무기처럼 서로 교차하는 구간은 위치를 직접 지정한다. 자동으로 신체를 인식하는 기능은 없다. 겹침에는 overlap 1~3부터 시도하고 독립 파츠와 재합성본을 검사한다.
3. `dotforge_character_rig`에서 clips의 pose_keys를 0부터 오름차순으로 지정한다. 회전할 파츠만 pose_rotate를 켜고, 물건을 손과 함께 움직일 때는 pose_follow로 기준 파츠의 변위를 사용한다. poses.json을 검사한다.
4. `dotforge_character_animate`에서 키 사이의 이동과 회전은 보간되고 그림은 switch 시점에 바뀐다. hold는 다음 키까지 자세를 유지한다. variants로 특정 파츠만 다른 원화에서 선택할 수 있다. frames.json의 drawings와 bridge_pixels, audit.json의 detached와 isolated_detached를 확인한다. 전환 직전과 직후에 손·얼굴·접지·무기 끝을 확대한다. 자세 차이가 커서 튀면 중간 원화를 추가한다. 자세별 시트와 단일 포즈 master는 별도 모드다.

### 자세별 원화 보존과 디테일 검사

V7처럼 각 자세의 그림을 사용한다. 얼굴 전체를 교체하기 전에 눈, 귀 옆 장신구, 옷단, 장비 장식에 각각 `parts[].detail_checks`를 설정한다. 이 검사는 픽셀을 변경하지 않는다. 같은 파츠에 `identity`를 함께 지정할 수 없다. 클립마다 pose_keys가 필요하다.

```json
{"name":"head","detail_checks":{"ear_star":{"colors":[21,27,28,29],"min_pct":70,"boxes":{"rest":[49,27,6,7],"fire":[58,36,7,7]}}}}
```

- colors는 공통 팔레트의 불투명 인덱스다. boxes는 자세별 1× 캔버스의 [x,y,너비,높이]다. 생략한 자세는 파츠 전체를 검사한다. 여러 장식이 같은 색을 쓰면 각 자세에 작은 영역을 지정한다. rest 표본은 비어 있을 수 없다. 레시피당 최대 64개까지 검사한다.
- layers와 rig의 루트 details.json에서 reference와 source는 기준과 현재 자세의 표본 수다. shared는 색마다 두 개수의 최솟값을 더한 값이다. shared/reference가 min_pct(1~100%) 미만이면 review가 켜진다. 위치·형태의 동일성이나 추가 픽셀은 판정하지 않는다.
- animate는 클립별 details.json도 쓴다. 선택된 원화의 표본을 실제 관절 변환으로 투영한다. matched는 같은 색으로 남은 고유 좌표 수, covered는 그중 앞 레이어가 덮은 수, visible은 나머지다. 표본이 없거나 visible/source가 기준 미만이면 visibility.review가 켜진다. 회전 반올림과 조명도 일치율을 낮출 수 있다. source_review는 원화 비교 결과다.
- MCP 결과의 detail_reviews는 원화 경고 건수, clips의 detail_review_frames는 두 종류 중 하나라도 경고가 있는 프레임 수다. 경고는 렌더를 중단하지 않는다. 효과를 끈 클립과 최종 합성을 같은 시점에서 비교하고 의도된 가림과 손실을 구분한다. 수정이 필요하면 해당 자세의 원화나 마스크, 순서만 조정한다.

### 명시적으로 파츠 교체가 필요한 경우

고정 전에 얼굴과 장비를 각각 단독으로 표시하고, 두 파츠를 숨긴 몸체도 확인한다. 장비에 손이나 소매가 딸려 있거나 몸체에 이전 얼굴·장비의 경계가 남으면 마스크부터 수정한다. 가려진 목과 손잡이는 독립 파츠에 그려 채우고 손가락은 손잡이 위에 합성한다.

얼굴은 파츠에 `"identity":"rest"`를 지정해 기준 자세의 그림을 정수 이동한다. 장비는 여기에 `"pose_rotate":true`를 추가한다. 각 자세의 첫 관절점을 손잡이에 맞추고 두 번째 점을 장비 끝 방향으로 지정한다. 고정한 파츠는 포즈별 그림을 교체하지 않고 조명과 색상 편집을 건너뛴다. 회전 시 재표본화로 외곽선 픽셀 수가 바뀔 수 있다. 얼굴이 장비 뒤로 숨지 않도록 order와 접촉점을 점검한다.

분리 픽셀이 0이어도 잠금 전후의 동일 프레임을 VFX 없이 원배율과 정수 확대에서 비교한다. 목·어깨·소매·손목·장비가 이어지는지 확인하고 발사와 회수에 같은 중간 자세가 선택되면 역동작이 생기지 않는지 검토한다.

변화가 큰 동작에는 양 끝 자세를 참고해 **별개의 중간 원화 후보**를 그린다. 기존 시트의 빈 칸 또는 동일한 열·행 수의 두 번째 시트를 사용한다. 후자는 pose_sheet.extra_source에 경로를 넣고 해당 자세에 extra를 true로 지정한다. 자동 배치를 시험할 때 후보를 pose_keys에 미리 넣지 않는다. 클립에 `"auto_inbetweens":{"threshold":9,"candidates":["gather","step"]}`를 추가하고 rig를 호출한다. 후보는 실제로 등록한 자세 이름으로 바꾼다.

inbetweens.json에서 교체 전후 변화량과 삽입된 프레임을 확인한다. 큰 변화가 남는 구간은 추가 후보를 그리거나 피벗을 수정한다. 엔진은 제공된 원화 중에서 선택하며 새로운 이미지를 합성해 그리지는 않는다. frames.json의 drawings는 동작 기준, identities는 실제 고정 원본이다. 얼굴 파츠는 피벗을 맞춘 뒤 기준 원화와 비교하고, 장비는 길이·손 접촉과 회전 중 분리 픽셀을 확인한다. 캐릭터 단독 시트로 전환 직전과 직후를 비교한다.
