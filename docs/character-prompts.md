# 미오와 루루를 만든 프롬프트

처음에는 사용자가 **어떤 에셋이 필요한지** 에이전트에 요청했습니다. 에이전트는 외형과 자세를 구체화해 이미지 생성 도구로 캐릭터당 원화 한 장을 만들었습니다. 이후 dotforge에서 격자와 팔레트를 정하고, 얼굴과 소품을 보정하고, 파츠별로 움직임을 구현했습니다.

## 미오 · 원화부터 스킬 애니메이션까지

### 사용자가 에이전트에 보낸 첫 요청

> 좋아. 이번엔 아스트라가 직접 새로운 오리지널 캐릭터를 원화 생성부터 픽셀 아트 에셋 제작, 리깅, 절차적 VFX를 결합한 스킬 애니메이션까지 만들어보자.
>
> 리깅과 애니메이션 만들때 레이어분리가 꼭 들어가야하는거같아. 앞쪽에 올거, 뒤에 올거 이런거 중요한듯

이 요청에서 정한 것은 제작 범위와 앞뒤 레이어의 중요성이었습니다. 에이전트가 고양이 귀의 종지기, 붉은 목도리, 방울이 달린 초승달 지팡이라는 디자인을 제안했습니다.

### 에이전트가 원화 생성에 사용한 프롬프트

> Create a polished original pixel art game character concept, single centered full body chibi 2.4 heads tall, 3/4 profile facing right, on flat pale lavender. A little night tide bell keeper, dark indigo bob hair with teal highlights, two large pointed black cat ears with pink interiors, a small gold star hair clip, serious big amber eyes, peach skin, bright coral red scarf with long split tails streaming left, short teal shrine coat with wide cuffs, gold trim, dark leather boots apart. Holds a long slim gold staff with a large turquoise crescent moon and hanging golden bell, tilted up to right clear of face. Strong chunky dark navy outlines, crisp hand-placed pixel clusters like a 72px tall sprite enlarged nearest neighbor. No text, no scenery, no glow. Charming distinctive silhouette.

| 프롬프트에서 정한 것 | 제작에 도움이 된 이유 |
| --- | --- |
| 오른쪽을 향한 ¾ 전신, 두 발 사이에 여백 | 부츠별 접지점과 전진 방향을 정할 수 있습니다. |
| 얼굴에서 떨어진 지팡이와 왼쪽으로 뻗은 목도리 | 얼굴을 보존하면서 무기와 천을 분리하기 쉽습니다. |
| 단색 배경, 발광과 배경 소품 제외 | 배경을 분리하고 마법광을 별도 레이어로 조절할 수 있습니다. |

![미오의 기준 포즈](showcase/mio.png) → ![미오의 월아파](showcase/mio_moonwave.gif)

원화 프롬프트의 72px는 도트의 시각적 밀도를 설명합니다. 게임용 프레임은 이펙트 공간까지 포함해 208×104로 제작했습니다. 첫 동작을 확인한 뒤 앞머리와 뒷머리 분리, 전진 스텝, 히트스톱, 반사광을 요청했습니다. 이후 검기의 잔상과 원근감을 여러 차례 다듬어 위 장면을 완성했습니다.

## 루루 · 제작 방식을 한 줄로 재사용하기

### 사용자가 에이전트에 보낸 요청

> 미오 캐릭터는 진짜 이쁜거같은데, 이 캐릭터 만든 방식을 새로운 스킬로 하나 묶어주고, 그 스킬을 이용해서 토끼 수인도 하나 만들어줘.

미오의 제작 과정이 대화에 남아 있었기 때문에 이 한 줄로 충분했습니다. 에이전트는 먼저 [캐릭터 제작 스킬](../skills/mio-pixel-character/SKILL.md)을 만들고, 토끼 귀의 방향과 우편배달부라는 직업, 당근 가방과 하트 봉투를 새로 정했습니다.

### 에이전트가 원화 생성에 사용한 프롬프트

> Draw a gorgeous original chibi rabbit beastfolk courier girl LULU, a single full-body pixel art RPG unit, transparent background. 3/4 view facing RIGHT, cute determined happy big ruby red eyes with white glints, peach human anime face, creamy white fluffy short bob with lavender shadows, two VERY LONG white rabbit ears with blush pink interiors one perked one tipped outward to left. A little navy postal cap with a gold wing pin nestled between ear bases. Bright strawberry red short neck scarf with two ends streaming left. Royal navy mail carrier coat dress with gold piping and buttons, white cuff gloves, dark brown knee boots with gold buckles, feet separated planted. A very distinctive bright orange carrot-shaped satchel with green leaves at near hip on left of picture, brown crossbody strap. Far right hand extends a small white envelope with red heart seal clear of torso. Big head, 2.35 heads tall excluding ears, strong silhouette. High polish Japanese fantasy mobile game sprite, crisp chunky dark ink outlines and compact hand-placed pixel clusters like a 85 pixel sprite enlarged nearest-neighbor, beautiful controlled hue-shift ramps. Portrait canvas with clear padding around BOTH ear tips and boots. No text, no watermark, no ground shadow, no scene, no effects.

![루루의 기준 포즈](showcase/lulu.png) → ![루루의 대기 모션](showcase/lulu_idle.gif)

원화 생성 시 투명 배경 옵션도 켰습니다. 에이전트가 눈동자와 하트 봉인을 도트 단위로 보정하고 12개 파츠를 분리했습니다. 첫 프레임과 기준 포즈가 일치하도록 귀와 목도리의 지연 동작을 조정했습니다.

## 새 대화에서 바로 써 보기

다음은 이전 대화 없이 사용할 수 있도록 작성한 예시입니다. 저장소를 연 상태에서 이미지 생성, 파일 편집, 로컬 명령 실행이 가능한 에이전트에 전달하세요.

**미오처럼 전투 동작까지 만들 때**

```text
skills/mio-pixel-character/SKILL.md를 읽고 초승달 지팡이를 쓰는 고양이 수인 종지기를 원화부터 40색 도트 에셋으로 만들어줘.
몸 뒤에서 앞으로 지팡이를 휘둘러 검기를 쏘게 하고, 캐릭터와 VFX를 분리한 투명 시트와 검증한 GIF를 줘.
```

**루루처럼 대기 모션부터 만들 때**

```text
skills/mio-pixel-character/SKILL.md를 읽고 당근 가방을 멘 토끼 수인 우편배달부를 만들어줘. 두 귀가 시차를 두고 움직이는 대기 GIF와 투명 PNG도 줘.
```

같은 요청으로도 외형과 동작은 달라질 수 있습니다. 기존 캐릭터를 유지하려면 기준 PNG와 보존할 얼굴·장식 영역을 함께 지정하세요. dotforge MCP는 렌더링과 검증을 담당하며, 새 원화 생성에는 별도의 이미지 생성 도구가 필요합니다.
