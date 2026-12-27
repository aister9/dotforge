---
name: mio-pixel-character
description: 미오 방식으로 오리지널 SD 수인, 판타지 캐릭터 원화 한 장에서 고정 팔레트 도트 스프라이트와 리깅용 파츠를 제작한다. Use for Mio-style layered chibi character assets or their animation in dotforge. 배경 제작이나 독립 VFX 수정에는 사용하지 않는다.
---

# 미오식 픽셀 캐릭터

저장소의 skills/pixel-art/SKILL.md와 [제작 노트](references/method.md)를 먼저 확인한다. 미오의 캐릭터 디자인을 복제하지 말고 비율, 표정의 가독성, 레이어 분리 원칙을 계승한다.

[캐릭터 도구](../../docs/character-tools.md)를 기본으로 사용한다. 새 캐릭터는 scenes/characters/lulu.json 또는 mio.json을 참고해 별도 JSON으로 작성한다. dotforge_character_extract → dotforge_character_layers → dotforge_character_rig → dotforge_character_animate 순으로 호출한다. MCP가 없으면 같은 단계의 dotforge character CLI를 쓴다. 예제의 마스크와 관절을 새 원화에 그대로 적용하지 않는다.

1. 종족, 직업, 멀리서 읽히는 실루엣, 대표 소품 하나와 포인트 색 하나를 결정한다. 요청이 없다면 오른쪽 3/4 전신, 귀 제외 2.3~2.6등신, 발이 떨어진 대기 자세로 시작한다.
2. 사용자가 제공한 원화를 존중한다. 새 원화는 imagegen으로 한 장 생성하고 assets/raw 아래 보관한다. 머리와 손, 도구가 겹치지 않도록 설계한다. 원화는 제작 입력이다.
3. 네이티브 높이와 중심축을 정한 후 dotforge-core로 투명 인덱스 포함 기본 40색을 잠근다. 셀 안쪽 표본의 인덱스 최빈값으로 격자를 복원한다. 1배율에서 눈, 입, 액세서리, 발 윤곽을 직접 정리하고 결과를 기준 포즈로 고정한다.
4. 머리와 표정, 귀, 머리카락, 몸통, 팔, 다리, 소품을 실제 가림 관계에 따라 분해한다. 움직여서 드러나는 부분을 먼저 채운다. 파츠별로 임의의 외곽선을 둘러 내부에 이중선이 생기지 않게 한다. 동일 캔버스의 투명 PNG, 뒤에서 앞으로 순서, 피벗을 함께 내보낸다.
5. 캐릭터 요청은 기본 자세를 우선 완성한다. 동작을 만들면 보호 영역은 정수 이동만 하고 관절, 접지, 지연 동작을 분리한다. 공격 요청에 한해 소품의 앞뒤 전환, 손 접점, 히트스톱과 별개로 흐르는 이펙트 시간을 설계한다.
6. 파츠 재합성과 기준 포즈, 표정 보호 픽셀, 프레임 경계와 팔레트를 검사한다. dotforge validate와 GIF가 있으면 validate-gif에 실제 상한을 넘긴다. 1×와 2×, 모션 접촉표를 확인한다. 원화, 투명 에셋, 확대본, 레이어, 재현 코드와 검증 결과를 구분해 전달한다.
