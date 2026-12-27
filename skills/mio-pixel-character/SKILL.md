---
name: mio-pixel-character
description: 미오 방식으로 오리지널 SD 수인, 판타지 캐릭터 원화 한 장에서 고정 팔레트 도트 스프라이트와 리깅용 파츠를 제작한다. Use for Mio-style layered chibi character assets or their animation in dotforge. 배경 제작이나 독립 VFX 수정에는 사용하지 않는다.
---

# 미오식 픽셀 캐릭터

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
