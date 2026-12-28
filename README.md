# dotforge

코드로 **한 픽셀씩 직접 렌더링**하고, **엄격한 색상 수 제한**(Indexed Palette, 최대 256색 / 기본 ≤64색)을 강제하는 Rust 기반 픽셀아트 렌더링 엔진·CLI 및 에이전트 워크플로우 프로젝트입니다.

`skills/pixel-art/SKILL.md` 규칙을 따르는 코딩 에이전트와 함께 2D 씬, 절차적 VFX, 3D SDF·복셀·서펠(`SRF1`) G-buffer, 원화→도트 변환(`cycle`), 6면도 복셀 베이크(`voxel`)를 **생성 → 검증 → 반복 보정**할 수 있습니다.

> `dotforge`는 독립 오픈소스 프로젝트이며 `pixellab.ai` 등 타 서비스와 무관합니다.

### 스타일과 시각 효과(VFX) 레퍼런스를 사용한 방법

**dotforge 팀은 이 프로젝트에서 참고한 게임의 이미지나 영상을 AI 모델 학습이나 미세조정에 사용하지 않았습니다.** 에이전트로 화면 구성과 연출 기법을 분석하고, 관찰한 원리를 새 장면에 적용할 수 있도록 [에이전트 스킬](skills/pixel-art/SKILL.md)과 [제작 문서](docs/references/README.md)에 정리했습니다.

예를 들어 검기가 강하게 느껴지는 이유를 섬광의 길이, 날의 굵기, 잔상이 사라지는 순서로 나눠 살펴봤습니다. 이를 프레임 수와 곡선, 팔레트 규칙으로 바꾸고 Rust 코드로 새 효과를 그렸습니다. 게임명은 참고한 연출을 식별하기 위해 표기했습니다.

[레퍼런스 분석과 구현 과정 · 적용 범위](docs/reference-use.md)

## 영상 속 염무 8연격 만들기

검객이 일곱 번 연속으로 베고 잠깐 멈추면, 여덟 번째 검기가 화면을 가로지릅니다. [염무 8연격 레시피](scenes/vfx_recipes/flame_dance_8.json)에 검의 궤적 8개와 잔상, 불꽃, 충격파를 담았습니다. 아래 GIF는 같은 레시피에서 팔레트만 바꾼 결과입니다.

| 홍련 · `crimson` | 청염 · `azure` | 비취 · `jade` |
| :---: | :---: | :---: |
| ![붉은 불꽃이 검을 따라 번지는 8연격](docs/showcase/flame_dance_8_final_crimson.gif) | ![푸른 검기와 잔상이 교차하는 8연격](docs/showcase/flame_dance_8_final_azure.gif) | ![비취색 궤적이 검객을 감싸는 8연격](docs/showcase/flame_dance_8_final_jade.gif) |

`vfx-graph`는 외부 이미지 없이 JSON 레시피로 픽셀 이펙트를 그립니다. Rust와 Cargo를 설치한 뒤 저장소 루트에서 아래 명령을 실행하세요. 첫 실행 시 Cargo가 `dotforge`를 빌드합니다.

```sh
cargo run --release --locked -p dotforge-cli -- vfx-graph scenes/vfx_recipes/flame_dance_8.json --palette crimson --out-dir output/flame_dance_8/crimson --split-layers
```

결과는 `output/flame_dance_8/crimson/`에 저장됩니다. 다른 색을 따로 저장하려면 명령에 있는 `crimson` 두 곳을 모두 `azure` 또는 `jade`로 바꾸세요.

- `flame_dance_8_anim.gif`는 192×112 원본을 2배로 확대한 20fps 미리보기입니다. `--scale 1`을 추가하면 원본 크기로 볼 수 있습니다.
- `flame_dance_8_sheet.png`에는 기본 60프레임에 마지막 타격을 멈춰 보여 주는 3프레임을 더해 총 63프레임이 들어갑니다. GIF는 반복 재생을 위해 첫 프레임을 맨 끝에 한 번 더 넣어 64프레임입니다.
- `--split-layers`를 지정하면 `godot_export/`에 캐릭터 뒤와 앞에 놓을 투명 PNG 시트 두 장과 프레임 정보를 담은 JSON이 생깁니다.

직접 바꿔 보려면 레시피에서 `"with_moon": true`를 `false`로 바꿔 달을 숨기거나, `impact.hitstop_hold_frames`를 `3`에서 `0`으로 줄여 마지막 타격의 차이를 비교해 보세요. [MCP로 연결](docs/llm-integration.md)했다면 `dotforge_vfx_graph`로도 같은 레시피를 실행할 수 있습니다.

## 에이전트로 설치하고 MCP 연결하기

로컬 터미널을 쓸 수 있는 에이전트에 아래 한 줄을 보내세요.

> https://github.com/aister9/dotforge 이 Git을 설치하고 지금 쓰는 에이전트에 MCP를 연결해줘. 저장소의 [설치 지침](docs/install-mcp.md)을 따라 기존 설정을 보존하고 `dotforge_palettes` 호출까지 확인해줘.

Git, 최신 안정 Rust와 Cargo가 필요합니다. 자동 설정 도우미는 Python 3.10 이상에서 추가 패키지 없이 동작합니다. 서버 자체는 Rust 실행 파일 하나로 구동됩니다.

```sh
git clone https://github.com/aister9/dotforge.git
cd dotforge
python tools/setup_mcp.py codex
```

- **Codex**에서는 위 명령이 릴리스 빌드, stdio 통신 검사, 사용자 설정 등록을 수행합니다. 새 세션에서 `dotforge_palettes`를 호출해 `endesga64`가 보이는지 확인하세요.
- **다른 클라이언트**에서는 마지막 줄을 `python tools/setup_mcp.py json`으로 바꾸세요. 출력된 `dotforge` 항목만 기존 `mcpServers`에 추가합니다. [Claude Code, Gemini CLI 및 수동 등록](docs/install-mcp.md)
- **검사만** 하려면 `python tools/setup_mcp.py check`를 실행하세요. OS에 따라 `python3` 또는 `py -3`를 사용하세요.

### 권장 에이전트 모델

원화와 렌더링 결과를 비교하면서 리깅 코드까지 수정하려면, 사용 환경에서 선택할 수 있는 최신 모델을 권장합니다. 프로젝트 추천 예시는 [GPT-6.3 Astra](https://openai.com/index/introducing-gpt-6-3-astra/), [Claude Opus 5.6](https://www.anthropic.com/claude-opus-5-6-and-sonnet-5-6), [Gemini Helium](https://blog.google/innovation-and-ai/models-and-research/gemini-models/introducing-gemini-helium/)입니다.

특정 모델은 필수가 아닙니다. 에이전트에서 이미지 확인, 파일 편집, 로컬 명령 실행을 지원하는지 확인하세요. 원화부터 만들려면 이미지 생성 도구도 연결해야 합니다.

## JSON으로 캐릭터 움직이기

> 미오식 캐릭터 스킬로 여우 수인 약초상을 만들어줘. 유리병을 든 손과 귀가 살짝 움직이는 대기 모션까지 만들어줘.

에이전트가 원화에 맞게 [캐릭터 레시피](docs/character-tools.md)를 작성하면 네 MCP 도구가 격자 복원, 레이어 분리, 리깅, 애니메이션 출력을 맡습니다. 캐릭터별 Rust 코드를 작성할 필요가 없습니다. [루루의 대기 동작](scenes/characters/lulu.json)과 [미오의 월아파](scenes/characters/mio.json)는 저장소에 포함한 픽셀 PNG로 실행할 수 있습니다.

```sh
dotforge character animate scenes/characters/lulu.json --out-dir output/lulu
```

## 산출물 쇼케이스

[미오와 루루](#한-장의-원화에서-움직이는-캐릭터까지) · [월아파 V5와 V7](docs/showcase/mio-moonwave.md) · [유라](#유라--같은-mcp-도구로-다른-그림체-살리기) · [설](#설--빙결의-종소리) · [아스터](#아스터--블라인드-테스트와-꼬리-복원) · [폭풍검사](#레서판다-폭풍검사--가려진-줄무늬-복원) · [별길잡이와 실제 프롬프트](#별길잡이--github-주소와-두-줄의-프롬프트)

### 한 장의 원화에서 움직이는 캐릭터까지

| 미오 · 월아파 | 루루 · 당근 우편국 |
| :---: | :---: |
| ![미오가 초승달 지팡이를 휘둘러 월아파를 발사하는 모습](docs/showcase/mio_moonwave.gif) | ![루루가 편지를 들고 귀를 움직이며 눈을 깜빡이는 모습](docs/showcase/lulu_idle.gif) |
| [기준 포즈 PNG](docs/showcase/mio.png) · 208×104 · 40프레임 · 20fps | [기준 포즈 PNG](docs/showcase/lulu.png) · 96×96 · 16프레임 · 12.5fps |

### 미오 월아파 · 한 자세로 리깅할 때와 여러 자세를 그릴 때

**기본은 하나의 기준 자세를 파츠로 나눠 움직이는 방식입니다.** 몸을 깊게 낮추거나 팔이 얼굴 앞을 가로지르는 동작에는 본타이드식 자세별 원화와 리깅을 함께 쓰는 옵션이 있습니다. 아래에서 미오가 지팡이를 들어 올릴 때의 무릎과 발사 순간의 보폭을 비교해 보세요.

| V5 · 단일 원화 리깅 | V7 · 자세별 원화 + 리깅 |
| :---: | :---: |
| ![V5 미오가 한 자세에서 지팡이를 휘두르는 월아파](docs/showcase/mio_moonwave.gif) | ![V7 미오가 무릎을 들고 크게 내디디며 발사하는 월아파](docs/showcase/mio_moonwave_v7.gif) |

V7은 대기와 네 가지 동작을 따로 그리고, 피벗 이동과 지팡이 회전을 보간했습니다. 기존 네 MCP 도구에서 `pose_sheet`와 `pose_keys`로 선택합니다. [동작별 비교와 검사 결과](docs/showcase/mio-moonwave.md) · [레시피 작성법](docs/character-tools.md#선택-기능--본타이드식-자세별-원화와-리깅)

### 유라 · 같은 MCP 도구로 다른 그림체 살리기

**원화의 그림체가 달라도 같은 네 가지 MCP 도구로 캐릭터와 스킬 애니메이션을 만들 수 있습니다.** 여우 수인 약초상 유라는 미오와 루루보다 눈이 크고 꼬리의 명암이 넓게 나뉩니다. 이 특징을 살려 기준 포즈를 만들고, 같은 포즈에서 대기 동작과 투척 스킬을 시작했습니다.

| 유라 · 대기 | 유라 · 신록의 물약 |
| :---: | :---: |
| ![유라가 약병을 들고 눈을 깜빡이며 두 귀와 꼬리를 흔드는 모습](docs/showcase/yura_idle.gif) | ![유라가 던진 약병이 포물선을 그리며 날아가 터지고 풀잎이 흩날리는 모습](docs/showcase/yura_bloom.gif) |
| [기준 포즈 PNG](docs/showcase/yura.png) · 128×128 · 36프레임 | 280×136 · 60프레임 · 3.6초 |

에이전트는 원화에 맞춰 팔레트와 파츠 경계, 관절 위치를 JSON에 기록합니다. [캐릭터 MCP 도구](docs/character-tools.md)는 그 설정으로 픽셀 격자를 복원하고(`extract`), 레이어를 분리하고(`layers`), 관절을 연결해(`rig`) 애니메이션을 출력합니다(`animate`).

- **대기 동작**은 8개 레이어로 구성했습니다. 두 발은 고정하고 양쪽 귀와 꼬리는 서로 다른 박자로 움직입니다.
- **신록의 물약**은 손과 약병을 분리하고 잔상, 물보라, 풀잎, 빛을 더해 13개 레이어로 구성했습니다. Python으로 약병의 궤적과 풀잎 21장의 움직임을 계산해 JSON에 담았습니다. 캐릭터 전용 Rust 코드는 추가하지 않았습니다.

### 설 · 빙결의 종소리

눈표범 수인 설이 손종을 울리면 푸른 음파가 퍼지고, 지면을 따라 얼음 결정 다섯 무리가 차례로 솟아오릅니다. 팔과 종의 회전축을 분리해 팔이 멈춘 뒤에도 종이 한 번 더 흔들리게 했습니다.

| 설 · 대기 | 설 · 빙결의 종소리 |
| :---: | :---: |
| ![설의 꼬리와 붉은 목도리가 움직이고 손종이 흔들리는 모습](docs/showcase/seol_idle.gif) | ![설이 종을 울리자 얼음 결정이 지면을 따라 솟아오르는 모습](docs/showcase/seol_frost.gif) |
| [기준 포즈 PNG](docs/showcase/seol.png) · 112×112 · 24프레임 | 256×112 · 48프레임 · 2.88초 |

#### 설의 관절 복원과 조명 비교

![왼쪽은 픽셀화 후 분리한 설, 오른쪽은 선분리와 관절 복원 및 동적 조명을 적용한 설](docs/showcase/seol_pipeline.gif)

같은 48프레임을 왼쪽은 픽셀화한 뒤 잘라서, 오른쪽은 **레이어 선분리와 가려진 관절 복원(B+C)** 으로 만들었습니다. 어깨·꼬리 뿌리·종 손잡이에서 빈틈이 생긴 프레임은 **32개에서 0개**로 줄었습니다. 아래 확대 화면에서 소매 아래와 꼬리 뿌리를 살펴보세요.

재질별 기본색·그림자·하이라이트를 분리한 뒤 간이 노멀맵으로 명암 경계를 바꿉니다. 팔은 몸통에, 몸통은 꼬리에 그림자를 드리웁니다. 접촉 음영(AO)은 두 파츠의 윤곽이 가까워질수록 짙어집니다.

[관절 10배 확대 · 노멀맵 · 그림자 비교와 측정 기준](docs/showcase/seol.md) · [공개 PNG로 실행하는 130° 팔 회전 레시피](scenes/characters/seol.json)

### 아스터 · 블라인드 테스트와 꼬리 복원

이전 대화를 물려받지 않은 새 에이전트가 공개 저장소를 복제하고 MCP를 연결해 다람쥐 별종술사 아스터의 원화와 유성우를 만들었습니다. 아래는 처음 전달한 요청 전문입니다. 도중에 원화를 누가 만들지 묻는 질문에 에이전트가 직접 만들라고 한 번 확인했습니다.

```text
https://github.com/aister9/dotforge
빈 폴더에 이 공개 저장소만 새로 설치하고 MCP를 연결해, 오리지널 다람쥐 수인 별종술사가 몸 앞에서 별종을 휘둘러 유성우를 부르는 픽셀 아트 스킬 애니메이션을 원화부터 만들어줘.
기존 로컬 프로젝트와 작업물은 참고하지 말고 B+C 리깅, 노멀맵, 투영 그림자와 AO를 적용해 줘. 결과 GIF와 재현용 레시피, MCP 실행 기록도 남겨줘.
```

| 블라인드 테스트 결과 | 후속 실험 · 전체 실루엣 자동 복원 |
| :---: | :---: |
| ![아스터가 별종을 휘둘러 유성우를 부르는 원래 동작](docs/showcase/aster_blind.gif) | ![같은 동작에서 머리 뒤의 꼬리 윤곽을 복원한 결과](docs/showcase/aster_auto.gif) |

**관절 검사에서 빈틈이 0개여도 꼬리는 잘릴 수 있습니다.** 꼬리가 왼쪽으로 기울 때 귀와 소매 뒤에 숨었던 빈 영역이 드러났습니다. 같은 원화와 동작으로 수작업 복원과 엔진의 자동 복원을 비교했습니다.

![왼쪽부터 원래 꼬리, 수작업으로 복원한 꼬리, 자동으로 복원한 꼬리](docs/showcase/aster_tail.gif)

수작업본과 겹치는 꼬리 실루엣의 비율(IoU)은 77.3%에서 95.8%로 높아졌습니다. 기존 면적을 제외하고 새로 채운 부분끼리만 비교하면 83.2%입니다.

[세 버전 동시 재생과 검증 기록](docs/showcase/aster.md) · [실행용 레시피](scenes/characters/aster.json) · [기준 PNG](docs/showcase/aster.png)

### 레서판다 폭풍검사 · 가려진 줄무늬 복원

이전 대화를 모르는 새 에이전트에게 GitHub 주소와 두 줄의 요청을 전달했습니다. 에이전트는 같은 PC의 빈 폴더에 공개 저장소를 복제하고 stdio MCP를 연결했습니다. Python으로 꼬리와 망토를 포함한 다섯 파츠를 직접 그린 뒤, 가려진 무늬를 일부 미리 채우고 나머지는 엔진이 추론하도록 했습니다.

| 블라인드 테스트 · 사전 보완과 추론 | 후속 실험 · 원본 파츠 복원 |
|---|---|
| ![블라인드 테스트에서 만든 폭풍검사의 번개 공격](docs/showcase/storm/hybrid.gif) | ![같은 검격에서 꼬리와 망토를 원본 파츠로 복원한 모습](docs/showcase/storm/master.gif) |

두 GIF는 같은 23프레임 동작입니다. **면적 손실이 0%여도 줄무늬 색이 달라질 수 있습니다.** 블라인드 결과에서 원본과 색이 다른 픽셀은 꼬리 91개, 망토 17개였습니다. 새 방식은 합성 전 PNG에서 가려진 픽셀을 복사해 두 파츠 모두 외곽선 일치율 100%, 색 불일치 0개를 기록했습니다.

[실제 프롬프트와 세 방식 비교](docs/showcase/storm.md) · [파츠 원화로 실행하기](scenes/characters/storm.json) · [면적과 외곽선 검사 설정](docs/character-tools.md#완전한-파츠-원화로-시작하기)

### 별길잡이 · GitHub 주소와 두 줄의 프롬프트

**이전 대화 내용을 전혀 전달받지 않은 새 에이전트가 MCP 설치부터 원화 생성, 대기 모션과 스킬 애니메이션 제작까지 마쳤습니다.** 아래가 에이전트에게 보낸 요청 전문입니다. 제작 도중 추가 지시나 피드백은 없었습니다.

```text
https://github.com/aister9/dotforge
이 Git을 빈 별도 폴더에 새로 설치하고 기존 작업 파일이나 사용자 설정을 쓰지 말고 격리된 설정에서 MCP를 연결해줘.
반딧불 등불을 든 너구리 수인 길잡이를 원화부터 만들고, 대기 모션과 등불에서 반딧불 떼가 날아가 별자리로 이어지는 스킬 애니메이션까지 만들어줘.
```

| 별길잡이 · 대기 | 별길잡이 · 반딧불 별자리 |
| :---: | :---: |
| ![등불을 든 너구리 길잡이가 눈을 깜빡이며 꼬리를 흔드는 모습](docs/showcase/starguide_idle.gif) | ![등불에서 날아오른 반딧불이 오각별 모양으로 이어지는 모습](docs/showcase/starguide_skill.gif) |
| [기준 포즈 PNG](docs/showcase/starguide.png) · 152×148 · 32프레임 | 256×192 · 74프레임 · 5.18초 |

별자리 모양은 요청에 없었습니다. 에이전트는 길잡이의 브로치에 새긴 오각별을 하늘에 다시 그렸습니다. 대기와 스킬을 합친 106프레임 모두에서 8개 레이어를 다시 합친 결과가 완성 시트와 픽셀 단위로 일치했습니다.

**테스트 환경** — 같은 PC와 에이전트 플랫폼에서 [공개 저장소의 당시 버전](https://github.com/aister9/dotforge/tree/91dcaa30f552f502897542ee2edb6a7b82e76e27)을 새 폴더에 복제하고 Cargo와 Codex 설정을 분리했습니다. 에이전트는 외부 이미지 생성 도구로 원화를 만들고, Python으로 JSON 레시피를 작성해 [캐릭터 MCP 도구 4개](docs/character-tools.md)를 호출했습니다. 기존 Rust 코드는 그대로 사용했습니다.

### 에이전트에 몇 줄을 입력했나요?

**루루는 미오를 만든 대화에서 아래 한 줄로 시작했습니다.**

> 미오 캐릭터는 진짜 이쁜거같은데, 이 캐릭터 만든 방식을 새로운 스킬로 하나 묶어주고, 그 스킬을 이용해서 토끼 수인도 하나 만들어줘.

미오의 첫 요청은 원화부터 리깅과 스킬 애니메이션까지 만들고, 앞뒤 레이어를 분리해 달라는 두 문단이었습니다. 에이전트가 외형과 소품을 구체화해 이미지 생성 도구에 전달했습니다. 월아파의 잔상과 원근감은 이후 피드백을 거쳐 다듬었습니다.

**[미오·루루의 실제 요청과 원화 생성 프롬프트 전문](docs/character-prompts.md)** · [새 대화용 예시 두 가지](docs/character-prompts.md#새-대화에서-바로-써-보기)

새 대화에서는 저장소를 열고 아래처럼 요청해 보세요.

```text
skills/mio-pixel-character/SKILL.md를 읽고 토끼 수인 우편배달부를 만들어줘. 귀가 움직이는 대기 GIF와 투명 PNG도 줘.
```

### 원화에서 도트와 리깅으로

미오, 루루, 유라는 각각 생성형 이미지 도구로 만든 원화 한 장에서 시작했습니다. 셀 안쪽의 3×3 표본을 팔레트 인덱스로 바꿔 가장 많이 나온 색을 고르고, 눈과 작은 장식을 1배율에서 다듬었습니다. 투명색을 포함해 최대 40색으로 제한한 뒤 파츠를 분리했습니다.

**미오**는 15개 레이어를 사용합니다. 휘두르기 전에는 지팡이를 몸 뒤에, 발사할 때는 앞으로 배치합니다. 발사 자세를 4프레임 동안 고정해도 앞머리와 뒷머리, 방울, 반사광은 계속 움직입니다. 검기는 아래쪽 날이 앞으로 뻗도록 원근을 계산하고 지난 5프레임의 궤적을 잔상에 사용합니다.

**루루**는 12개 파츠로 나눴습니다. 부츠를 고정하고 호흡보다 귀와 목도리가 조금 늦게 움직이도록 했습니다. 첫 프레임을 다시 합성해 기준 포즈와 모든 픽셀이 같은지 검사합니다.

[캐릭터 제작 스킬](skills/mio-pixel-character/SKILL.md) · [팔레트와 리깅 설계](skills/mio-pixel-character/references/method.md) · [루루 구현 참고 코드](skills/mio-pixel-character/references/lulu.rs)

쇼케이스에는 고해상도 생성 이미지와 작업용 시트를 포함하지 않습니다. 폭풍검사는 합성 전의 1배율 픽셀 파츠를 제공합니다. 유라와 별길잡이는 완성된 PNG와 GIF만 제공합니다. 직접 실행해 볼 수 있는 레시피는 [루루의 대기 동작](scenes/characters/lulu.json)과 [미오의 월아파](scenes/characters/mio.json), [설의 팔 회전과 그림자](scenes/characters/seol.json), [아스터의 유성우](scenes/characters/aster.json), [폭풍검사의 번개 검격](scenes/characters/storm.json)입니다.

다음 절부터는 원화 없이 코드와 JSON으로 그린 절차적 작업입니다.

### 2D 절차적 씬 · 조명 · 보색 연구

| 풍경 + 마감 후처리 (512×512, 64색, 2×) | 2D 레이캐스트 그림자 & 광원 (256×256, 2×) | 보색 셰이딩 · 디더링 · 색수차 (4×) |
| :---: | :---: | :---: |
| ![Amber Crossing](docs/showcase/amber_detail_2x.png) | ![Torchlit Sanctuary](docs/showcase/torchlit_sanctuary_256.png) | ![Complementary Showcase](docs/showcase/complementary_showcase.png) |
| `scenes/amber_crossing.json` + `finishes/amber.json` | `scenes/torchlit_sanctuary_256.json` | `scenes/complementary_showcase.json` |

### 2D + 3D SDF 하이브리드 회전

| 황혼의 등대 하이브리드 (256×256, 16색, 2×) | 해안 사당 하이브리드 (400×400, 48f) |
| :---: | :---: |
| ![Lighthouse 3D Hybrid](docs/showcase/lighthouse_3d_hybrid.gif) | ![Harbor Shrine Hybrid](docs/showcase/harbor_shrine_hybrid.gif) |
| `scenes/twilight_lighthouse_3d_hybrid.json` | `scenes/harbor_shrine_hybrid.json` |

### 16색 절차적 VFX (`snk_vfx`)

| 폭발 (4계층 `smin` 스모그) | 히트스파크 MAX (팔레트 스왑) | 검기 · 蒼刃 (Cyan) | 검기 · 紅蓮 (Crimson) |
| :---: | :---: | :---: | :---: |
| ![Explosion VFX](docs/showcase/snk_explosion.gif) | ![Hitspark MAX](docs/showcase/snk_hitspark_max.gif) | ![Slash Cyan](docs/showcase/snk_slash_cyan.gif) | ![Slash Crimson](docs/showcase/snk_slash_crimson.gif) |

### 64색 고전 아케이드 VFX (`retro64_vfx` — Oklab LUT · 팔레트 사이클링)

| 다색 화염 · 보색 프린지 | 차징 · 동심원 패링 링 | 고딕 마법진 · 빛기둥 |
| :---: | :---: | :---: |
| ![Soul Flame](docs/showcase/retro64_soul_flame.gif) | ![Parry Ring](docs/showcase/retro64_parry_ring.gif) | ![Gothic Sigil](docs/showcase/retro64_gothic_sigil.gif) |

| 정령 소환 · 팔레트 사이클링 | 대지 균열 · 흑연 3계층 | 왜곡 레이저 · 연쇄 폭발 |
| :---: | :---: | :---: |
| ![Elemental Cycle](docs/showcase/retro64_elemental_cycle.gif) | ![Terrain Breach](docs/showcase/retro64_terrain_breach.gif) | ![Treasure Laser](docs/showcase/retro64_treasure_laser.gif) |

## 에이전트 워크플로우 & 프롬프트 예제

`dotforge`는 **프로젝트 지침 파일**(`AGENTS.md`, `CLAUDE.md`, `GEMINI.md`, `.agents/skills.json`)과 **내장 stdio MCP 서버**(`dotforge mcp`)를 기본 포함합니다.
**Antigravity · Claude Code / Desktop · GPT(Codex CLI / ChatGPT)** 연결 방법은 [docs/llm-integration.md](docs/llm-integration.md)를 참고하세요.

- [설치 지침](docs/install-mcp.md)에 따라 등록한 뒤 실제 도구 목록은 `tools/list`로 확인합니다.

에이전트는 **규칙 확인 → 코드/매니페스트 작성 → 렌더링 → `validate` / `validate-gif` 및 시각 검수 → 파라미터 반복 보정** 순서로 작업합니다. 프롬프트 첫 줄에 `skills/pixel-art/SKILL.md`를 읽도록 안내하면 품질 편차가 크게 줄어듭니다.

### 1. 절차적 2D 씬 & 마감 후처리 (`render` + `--post-ops`)

```text
skills/pixel-art/SKILL.md와 docs/references/06-high-resolution-scenes.md를 읽고,
외부 원화 없이 코드/JSON만으로 512x512, 최대 64색 픽셀아트 풍경 씬을 만들어 줘.

- 테마: 황혼의 아치형 돌다리, 먼 산성과 폭포, 붉은 망토의 기사, 가로등 4개
- 원본 구도 씬(scenes/<name>.json)과 재질/림라이트 후처리(scenes/finishes/<name>.json)를 분리해.
- 필로우 셰이딩을 피하고 명확한 광원 방향(light_dir)과 원경/중경/전경 명도 대비를 유지해.
- 1x Indexed PNG와 2x Nearest-Neighbor 프리뷰를 출력하고,
  validate --max-colors 64 결과를 보고해.
```

> **산출물 예시**: `amber_detail_2x.png`, `torchlit_sanctuary_256.png`

### 2. 16색 / 64색 절차적 VFX (`examples/` 확장)

```text
docs/snk-vfx.md(16색) 또는 docs/retro64-vfx.md(64색)의 규칙을 따라
정수 격자 1x, RGBA 알파 블렌딩 없는 픽셀 VFX를 추가해 줘.

- 대상: 번개 강타(Hitspark 계열, 64x64, 6키프레임)
- 픽셀 인덱스 배열은 한 번만 만들고 팔레트 스왑으로 청색/황색/보라색 3종을 파생해.
- 발광부 외곽선은 생략하고 연기·파편 외곽에만 Sel-Out 1px 테두리를 부여해.
- 스프라이트 시트(1x/2x), 애니메이션 GIF, 오프라인 HTML 프리뷰를 생성하고
  validate와 validate-gif로 색상 상한을 검증해.
```

> **산출물 예시**: `snk_*.gif`, `retro64_*.gif`

### 3. 2D + 3D SDF 하이브리드 회전 장면 (`sdf3d`)

```text
dotforge의 sdf3d/voxel3d 기능을 사용해 256x256, 최대 16색 2D+3D 하이브리드 회전 씬을 만들어 줘.

- 배경 하늘·구름·파도·수면 반사는 2D 레이어로, 등대와 바위섬·부두는 sdf3d로 구성해.
- 깊이 차이 기반 외곽선(outline)을 적용하고 120프레임이 끊김 없이 한 바퀴 루프되도록 해.
- 1x PNG와 2x 회전 GIF를 렌더링하고 validate-gif --max-colors 16을 통과시켜 줘.
```

> **산출물 예시**: `lighthouse_3d_hybrid.gif`, `harbor_shrine_hybrid.gif`

### 4. 사용자 제공 원화 → 도트 변환 (`cycle`)

```text
skills/pixel-art/SKILL.md와 docs/references/09-concept-to-pixel-cycle.md를 참고해서,
내가 준비한 배경/캐릭터 원화(assets/raw/bg.png, assets/raw/char.png)로
640x360, 최대 64색(투명 슬롯 1칸 예약) dotforge cycle 매니페스트를 만들어 줘.

- --stage palette로 팔레트와 palette_swatch_16x.png를 추출해 검수하고,
  불꽃·눈·피부 핵심색은 reserved_colors로 고정해.
- 이후 반드시 --lock-palette로 --stage pixelize와 --stage compose를 실행해.
- 배경과 캐릭터의 orphan4/orphan8 비율을 분리 확인하고,
  qc/<캐릭터>_3x.png와 composite_2x.png를 검수해 dither_strength와 anchor_y를 보정해.
- validate --max-colors 64 통과 여부를 보고해.
```

### 5. 6면 참조도 → 3D 복셀 베이크 (`voxel`) & 서펠 베이크 (`surfel-bake`)

```text
docs/voxel.md를 참고해 직접 준비한 6면 참조도로 256 해상도, 64색 복셀 모델을 베이크해 줘.

- dotforge voxel 명령으로 VOX, 정점색 GLB, voxel3d scene.json을 생성해.
- 정투영 검수 시트(inspection.png)와 report.json의 silhouette_iou를 확인해.
- 정렬 오차가 보이는 뷰는 offset/flip 옵션을 보정해 다시 베이크하고,
  가려져서 추정된 영역을 명시해 줘.
```

### 6. 두 캐릭터 전투 안무 & 리깅 (`timeline` / `rig`)

```text
skills/pixel-art/SKILL.md의 Choreographed Interactions 섹션을 참고해서
두 캐릭터의 짧은 패링·반격 시퀀스를 만들어 줘.

- dotforge_core::timeline을 사용하고 보간 전에 접촉 키 좌표를 먼저 배치해.
- 히트스톱 정지 중에도 불꽃·불티·망토 같은 2차 모션은 계속 진행되게 분리해.
- 전경 광원과 바닥 반사는 render_wet_floor_reflection_masked로 장애물 마스크를 적용해.
- 1x 프레임 시트와 1/4배속 확인용 로컬 HTML 뷰어를 출력하고 접지선·접촉점을 점검해 줘.
```

### 프롬프트 작성 팁

- **해상도와 색상 상한 고정**: `640x360, max_colors=64`처럼 네이티브 격자와 팔레트 제한을 먼저 못 박아야 믹셀(Mixel)과 색 번짐을 막습니다.
- **팔레트 잠금 명시**: 반복 보정 시 반드시 `--lock-palette`를 쓰게 지시하면 색이 매번 흔들리지 않습니다.
- **검수 기준 함께 요구**: “`validate` / `validate-gif` 통과 + 1×·2×·시트 육안 검수 후 문제 수정”을 넣으면 1회 생성으로 끝내지 않고 품질을 끌어올립니다.
- **Godot 4 규격 연동**: 게임 투입용 에셋이라면 [docs/metroidvania-spec.md](docs/metroidvania-spec.md)(640×360, 32×32 타일, 64색, 발바닥 중앙 피벗)를 함께 참조하도록 지정하세요.

## 주요 기능

- **엄격한 Indexed Palette & Oklab 색공간** — `IndexedCanvas`(`u8` 인덱스), `Palette`(투명 슬롯 예약 및 Oklab 지각 거리 매칭), `PLTE`/`tRNS` Indexed PNG 및 정수 Nearest-Neighbor 업스케일 출력
- **2D 래스터 · 디더링 · 보색 · 마감** — 프리미티브/SDF2D, Bayer·Blue Noise·Error Diffusion 등 디더링, `Sel-Out` 아웃라인·고립 픽셀 제거, `cluster_shade`/`rim_light`, 보색 셰이딩·디더링·색수차
- **조명 · 환경 모션 · 리깅** — 2.5D 포인트 라이트·그림자/장애물 마스크 반사, 구름/별/파도/빛줄기/포말, `rig::Bone`/`rig::knee` 역변환 관절 애니메이션, `timeline` 접촉 우선 안무 타임라인
- **원화 → 도트 사이클 (`cycle`)** — 크로마키 추출, 엣지 보존 축소, Oklab k-Means++ 공유 팔레트 잠금(`--lock-palette`), 레이어 분리, 환경 상호작용(접지 그림자·수면 파문), 단계별 QC 리포트
- **3D SDF · 복셀 · 서펠 G-buffer** — 직교 카메라 `sdf3d`(CSG·관절 키프레임), `voxel3d`, `splat3d`(`SRF1`), `billboard3d`, 깊이 기반 `depth_outline`·`beacon_beam_3d`
- **6면도 복셀 & 서펠 베이크** — 6면 참조도 기반 `VOX`/정점색 `GLB`/`voxel3d` 씬 베이크(`voxel`), 2D 원화+깊이/노멀 기반 `SRF1` 서펠 및 Godot 4 `sheet`/`normal`/`depth`/`actor.json` 베이크(`surfel-bake`)
- **자동 품질 검증** — PNG 색상 수·고립 픽셀(`orphan4`/`orphan8`) 검사(`validate`) 및 GIF 팔레트 잠금·프레임 델타·루프 이음새 검사(`validate-gif`)

## 프로젝트 구조

```text
dotforge/
├── .agents/skills.json  # Antigravity 워크스페이스 스킬 자동 등록
├── AGENTS.md            # Codex(GPT) / 범용 코딩 에이전트 지침
├── CLAUDE.md            # Claude Code 지침
├── GEMINI.md            # Antigravity / Gemini CLI 지침
├── crates/
│   ├── dotforge-core/   # IndexedCanvas, Palette, 래스터·디더링·보색·조명·리깅·타임라인·SDF3D/Voxel/Splat 코어
│   └── dotforge-cli/    # dotforge CLI, 내장 MCP 서버(mcp.rs) 및 순수 절차적 VFX 예제(snk_vfx.rs, retro64_vfx.rs)
├── scenes/              # 순수 절차적 JSON 씬 및 후처리(finishes/)
├── tools/               # 범용 6면도 복셀 베이크·깊이·의미 분할 Python 도구 및 로컬 HTML 뷰어·검증 스크립트
├── docs/                # LLM 연결 가이드, 제작 규격, 복셀/VFX 문서, 기술 레퍼런스(references/), 쇼케이스(showcase/)
└── skills/pixel-art/    # 에이전트용 dotforge 제작·검증 규칙 스킬 (SKILL.md)
```

> `/target`, `/output`, `/assets/`(사용자 원화), 비절차적·특정 캐릭터 파생 씬/예제/도구/문서 및 로컬 ML 모델 가중치는 `.gitignore`로 제외됩니다.

## 빠른 시작

### 요구 사항

- 최신 안정 Rust 및 Cargo (Edition 2021 프로젝트)
- 선택 사항:
  - Node.js (일부 `tools/*.cjs` / `*.js` 유틸리티 및 테스트)
  - Python 3.10+ (`voxel` 베이크 및 `tools/voxel_*.py`; 세부 의존성은 [docs/voxel.md](docs/voxel.md) 참고)

### 빌드 및 테스트

```powershell
cargo build --release --locked
cargo test --workspace --locked
```

### 기본 실행 예제

```powershell
# 내장 팔레트 프리셋 조회
cargo run -p dotforge-cli -- palettes

# 샘플 64x64 픽셀아트 데모
cargo run -p dotforge-cli -- demo --out-dir output/demo --scale 8

# 절차적 2D 풍경 + 재질/림라이트 후처리
cargo run -p dotforge-cli -- render scenes/amber_crossing.json --post-ops scenes/finishes/amber.json -o output/amber_detail_1x.png --preview output/amber_detail_2x.png --scale 2

# 2D + 3D SDF 하이브리드 등대 회전 GIF
cargo run --release -p dotforge-cli -- render scenes/twilight_lighthouse_3d_hybrid.json -o output/lighthouse_1x.png --gif output/lighthouse.gif --gif-scale 2

# 16색 / 64색 절차적 VFX 생성
cargo run --release -p dotforge-cli --example snk_vfx
cargo run --release -p dotforge-cli --example retro64_vfx

# PNG / GIF 품질 검증
cargo run -p dotforge-cli -- validate output/amber_detail_1x.png --max-colors 64
cargo run -p dotforge-cli -- validate-gif output/lighthouse.gif --max-colors 16
```

## CLI 명령 요약

| 명령 | 설명 |
| :--- | :--- |
| `dotforge palettes` | 내장 팔레트 프리셋과 색상 수 목록 출력 |
| `dotforge demo` | 64×64 샘플 데모 PNG 및 업스케일 프리뷰 생성 |
| `dotforge render <scene.json> -o <out.png>` | JSON 씬 렌더링 (`--post-ops`, `--preview`, `--scale`, `--gif`, `--gif-scale`, `--sheet`, `--sheet-cols`, `--sheet-step`, `--layers-dir`, `--layer-frames`) |
| `dotforge cycle <*.cycle.json>` | 단계별 원화 → 도트 변환 (`--stage all\|palette\|pixelize\|compose`, `--lock-palette`, `--out-dir`, `--scale`) |
| `dotforge voxel <*.json>` | 6면 참조도 기반 `VOX` / `GLB` / `voxel3d` 씬 베이크 (`--out-dir`, `--python`) |
| `dotforge surfel-bake <*.json>` | 2D 원화(+선택 깊이/노멀) → `SRF1` 서펠 및 Godot 4 시트 번들 베이크 (`--out-dir`) |
| `dotforge lighthouse3d` | Twilight Lighthouse 3D 회전 GIF 단축 명령 (`-o`, `--frames`, `--scale`) |
| `dotforge validate <file.png>` | 1× Indexed PNG 색상 수 및 픽셀아트 규칙 검증 (`--max-colors`, `--json`) |
| `dotforge validate-gif <file.gif>` | GIF 팔레트 잠금·델타·무이음새 루프 검증 (`--max-colors`, `--json`) |
| `dotforge mcp` | Claude · GPT(Codex) · Antigravity 연동용 내장 stdio MCP 서버 실행 (`--cwd`) |

## 문서 안내

- [docs/llm-integration.md](docs/llm-integration.md) — Antigravity · Claude · GPT(Codex/ChatGPT) 연결 및 `dotforge mcp` 설정 가이드
- [docs/metroidvania-spec.md](docs/metroidvania-spec.md) — `dotforge` × Godot 4 메트로베니아 규격 (640×360, 32×32 타일, 64색 팔레트, 내보내기 표준)
- [docs/voxel.md](docs/voxel.md) — 6면 복셀 베이크, 깊이·물리 제약, 부위 분리 및 자동 의미 분할 파이프라인
- [docs/snk-vfx.md](docs/snk-vfx.md) — 16색 절차적 픽셀 VFX 3단계 실습
- [docs/retro64-vfx.md](docs/retro64-vfx.md) — 64색 고전 아케이드 VFX 6대 레퍼런스 실습
- [docs/cycle-interaction.md](docs/cycle-interaction.md) — `cycle` 환경 상호작용(접지 그림자·수면 파문) 옵션
- [skills/pixel-art/SKILL.md](skills/pixel-art/SKILL.md) — 에이전트용 `dotforge` 제작·검증 규칙
- [docs/references/README.md](docs/references/README.md) — 기하·색상·디더링·셰이딩·애니메이션·고해상도 풍경·`cycle` 종합 레퍼런스

## 라이선스

[MIT License](LICENSE) — 이 저장소의 **엔진 코드, 도구, 문서 및 포함된 순수 절차적 산출물**(`docs/showcase/`)에 적용됩니다. 사용자가 `cycle` / `voxel` / `surfel-bake` 명령에 직접 입력하는 외부 이미지의 저작권 및 이용약관 책임은 각 사용자에게 있습니다.
