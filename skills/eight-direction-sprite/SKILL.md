---
name: eight-direction-sprite
description: 원화 한 장에서 8방향(S, SW, W, NW, N, NE, E, SE) 도트 스프라이트와 방향별 대기, 걷기, 달리기, 기본 공격 애니메이션, 합본 아틀라스, 직접 걸어 다니는 데모를 만든다. Use for eight-way or top-down/isometric character sheets, directional walk, run or basic attack cycles, turnarounds from drawn art, or fixing one direction of such a sheet in dotforge. 3D 복셀·서펠 베이크, 한 방향 캐릭터의 파츠 리깅, 단독 VFX에는 사용하지 않는다.
---

# 8방향 원화 스프라이트

원화를 방향마다 그린 뒤 도트로 한 번만 줄이고, 고정된 외곽선 안에서 명암과 천을 흘려 움직인다. 먼저 `skills/pixel-art/SKILL.md`를 읽는다. 동작을 만들기 전에는 [제작 노트](references/method.md)를, 원화를 생성하기 전에는 [원화 지시문](references/art-briefs.md)을 읽는다.

## 반드시 지킬 것

1. **허리가 기준선이다.** 골반과 어깨가 허리를 축으로 서로 반대로 돌고, 양팔과 무기가 모두 따라간다. 한쪽 팔만 흔들지 않는다.
2. **손, 다리, 무기는 원화를 자른 그림만 쓴다.** 도형으로 새로 그리지 않는다. 3배 원화에서 자세를 잡고 도트로는 한 번만 줄인다.
3. **잘린 경계가 보이면 실패다.** 몸통, 머리카락, 천은 자르지 않고 하나의 연속된 변위장과 명암 이동으로 움직인다.
4. **정면과 뒷면의 걸음은 깊이로 표현한다.** 발의 상하 위치, 크기, 명암으로 보이고 좌우 이동은 거의 넣지 않는다. 골반을 좌우로 흔들면 춤처럼 보인다.
5. **모든 방향이 같은 걸음을 쓴다.** 왼발이 위상 p, 오른발이 p+0.5다. 그래야 방향을 바꿔도 발이 튀지 않는다.
6. **정지 원화와 나란히 비교한 뒤 전달한다.** 검사 통과는 품질의 증거가 아니다.

## 순서

Python에 numpy, opencv-python, scipy, Pillow가 필요하다. 아래에서 `K`는 이 스킬 폴더, `P`는 `output/cycles/<이름>` 같은 작업 폴더다. 원화는 `assets/raw/`에 두고 커밋하지 않는다.

1. **8방향 원화.** 4×2 마젠타 시트를 만들거나 받는다. 순서는 s sw w nw / n ne e se다. 외부 이미지 생성은 사용자가 요청하거나 동의했을 때만 한다. 45도 시점이 정면이나 뒷면에 가깝게 나오는 일이 잦으므로 움직이기 전에 여기서 고친다.
2. **시트.** 축 좌표는 척추 위치를 눈으로 확인해 `--axis`로 준다.

   ```bash
   python K/scripts/build_sheet.py assets/raw/<sheet>.png P --axis 172,495,818,1148,170,510,862,1191
   dotforge cycle P/dirs.cycle.json --out-dir P/cycle
   python K/scripts/finish_sheet.py P
   ```

   줄인 뒤 외곽선이 연하게 흐려지면 `build_sheet.py` 다음, `cycle` 전에 `python K/scripts/thicken.py P --keep 24,42.67`을 한 번만 돌린다. `--keep`은 정수리에서 센 눈과 입의 행 범위로, 그 안쪽 선은 굵히지 않는다. 밝은 배경 위에 놓고 전후를 비교한다.

   한 방향만 바꿀 때는 `source/<방향>.png`를 교체하고 `cycle`에 `--lock-palette`를 붙인다. 다른 방향은 1픽셀도 바뀌지 않아야 한다.
3. **방향별 동작.** W를 먼저 완성해 걸음을 정하고 S, SW, N, NW 순으로 만든다. E, NE, SE는 반대쪽 코드를 거울 좌표(`mirror=True`)에서 다시 쓴다. 그림을 뒤집어 대신하지 않는다. 갑옷 팔, 무기, 트임이 반대쪽에 있기 때문이다.
   - `python K/scripts/grid.py P sw P/grid_sw.png`로 좌표가 표시된 확대 원화를 만들고 다각형 좌표를 읽는다. 거울 좌표는 `--mirror`를 붙인다.
   - 옷차림에 맞는 예제를 고른다. **다리가 밑단 아래로 모두 드러나면** [짧은 옷 예제](examples/short-robe-chibi/walk.py)를 쓴다. 스크립트 하나와 방향별 표 하나로 여덟 방향을 한 번에 만든다. **긴 치마의 트임이나 망토 안에서 다리가 움직이면** [망토 검사 예제](examples/caped-knight/)를 쓴다. 방향마다 스크립트가 따로 있다. **늘어진 귀, 두 팔, 꼬리, 매달린 물건이 저마다 따로 흔들려야 하면** [늘어진 귀와 등불 예제](examples/lop-ear-layers/walk.py)를 쓴다. 역시 스크립트 하나와 표 하나다.
   - 고른 예제를 `P/scripts/`로 복사하고 `dir8.py`를 찾는 `sys.path` 줄을 `K/scripts`로 바꾼다. 좌표는 그 캐릭터의 것이므로 모두 새로 읽어 바꾼다.
   - `python P/scripts/sw.py P P/motions/sw` 또는 `python P/scripts/walk.py P P/motions/sw sw`로 렌더한다.
4. **비교.** `python K/scripts/compare.py P sw P/motions/sw P/cmp_sw.png`로 정지 원화와 걷기 프레임을 나란히 보고, `legless_view.png`로 팔다리를 뺀 자리에 찌꺼기가 없는지 본다. 고칠 증상은 제작 노트의 표에서 찾는다. 한 방향이 통과한 뒤 다음으로 간다.
5. **달리기와 공격 (요청받았을 때).** 걷기가 여덟 방향 모두 통과한 뒤에 만든다. [달리기와 공격 예제](examples/lop-ear-layers/actions.py)는 같은 폴더의 `walk.py`가 떼어 둔 층을 그대로 쓰므로 두 파일을 함께 복사한다. S와 E를 먼저 맞추고 나머지로 넓힌다.
   - `python P/scripts/actions.py P P/motions/sw sw`가 `run_*`와 `attack_*`를 걷기 옆에 쓴다. 아래 도구들은 이 파일이 있으면 알아서 포함한다.
   - 다른 예제에 동작을 더할 때는 `V.write(이름, 프레임들, 시간, 폴더)`로 쓴다. 이름은 `run`이나 `attack`이고, 달리기에는 `cycle_px=`로 한 주기의 이동 거리를 준다.
   - 고칠 곳은 [제작 노트](references/method.md)의 "달리기와 공격"을 본다.
6. **합치기와 검사.** 저장소의 `target/release/dotforge`가 오래됐으면 다시 빌드한 실행 파일을 지정한다.

   ```bash
   python K/scripts/pack_atlas.py P P/motions P/demo --stride <보폭> --shadow <그림자 반폭>
   python K/scripts/check.py P/motions --dotforge <dotforge>
   dotforge validate P/demo/atlas.png --max-colors 64
   python K/scripts/build_demo.py P/demo P/demo --title "<이름>"
   ```

   `--stride`는 스크립트의 `Gait(stride=…)`와 같아야 발이 덜 미끄러진다.
7. **데모.** `index.html`을 열어 8방향 이동, 달리기(Shift), 공격(스페이스), 방향 전환, 정지, 기둥 뒤 가림, 좁은 화면을 실제로 조작해 확인한다.

## 전달

1배 시트와 `atlas.png`, `atlas.json`, 확대 GIF, 원화 비교 이미지, 데모를 전달한다. 가려져 있던 부분을 추정해 채운 곳, 다른 방향의 그림을 빌린 곳, 낱개 픽셀 수를 함께 알린다. 데모의 세로 이동은 화면 기준으로 그림의 보폭보다 빨라 발이 조금 미끄러진다는 점도 밝힌다.
