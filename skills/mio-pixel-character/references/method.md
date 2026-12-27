# 미오 제작 노트

원화 프롬프트 뼈대

    Original chibi [species and job], single full-body sprite facing right in three-quarter view. Large expressive eyes, readable hands, separated boots, [signature item] clear of face, [accent] on [detail]. Chunky dark indigo contour, crisp hand-placed clusters, stepped shadows like an 80px RPG sprite enlarged nearest-neighbor. Transparent background, no scenery, text, shadow or VFX.

- 귀, 꼬리, 무기 끝까지 여백을 남긴다. 원화 크기를 읽고 셀 크기를 다시 계산한다. 미오의 16px 간격과 라벤더 배경 키는 미오 전용이다.
- 원본 PNG의 알파가 충분히 낮으면 투명 인덱스 0을 투표한다. 불투명 배경이면 테두리와 연결된 배경만 키잉한다. 25%, 50%, 75% 지점의 3×3 표본을 동일한 Palette.nearest_opaque로 변환한다. 가장자리, 하이라이트, 얇은 선은 별도 픽셀 교정 대상이다.
- 얼굴 잠금은 원화 전체와 비교하지 않는다. 도트 교정을 마친 기준 포즈의 눈과 입을 저장하고 프레임별 머리 오프셋을 적용한 최종 합성본에서 비교한다. 깜빡임은 별도 키로 둔다.
- 예시 깊이 순서: 뒷머리와 꼬리 → 먼 팔과 소품 → 다리 → 몸통 → 가까운 팔 → 얼굴 → 앞머리와 장식. 실제 소품이 지나갈 때만 순서를 바꾼다. 잘린 면은 같은 재질의 그림자색으로 복원하고 최대 변위에서 구멍을 확인한다.
- 루프는 발바닥을 고정하고 호흡에 귀와 옷자락이 1~3프레임 늦게 반응하도록 만든다. 전투에서는 발사 포즈 3~4프레임 홀드 중 천과 빛을 진행할 수 있다. 몸체, 후방 효과, 전방 효과, 반사광과 잔상은 별도 출력한다.
- 로컬 사례가 있다면 crates/dotforge-cli/examples/mio_v5.rs의 sample, hair, bounce, order와 output/mio_v5/rig.json을 참고한다. 이 사례들은 gitignored이며 새 캐릭터가 의존해서는 안 된다.

[루루 구현 참고 코드](lulu.rs)는 96×96, 40색, 12파츠의 구현 예다. 원본 입력 `assets/raw/lulu_mail.png`는 배포하지 않으므로 그대로 실행할 수 없다. snap의 표본 투표, over의 경계 검사, 프레임별 시트와 JSON 출력을 재사용한다. 새 원화에 맞춰 원본 크기, 표본 간격, 팔레트, 마스크, 표정 좌표와 피벗은 반드시 다시 정한다. 지연 동작이 있으면 첫 포즈에서 모든 파츠의 위상이 기준점에 모이는지 원본 인덱스 배열과 합성 배열을 비교한다. JSON의 피벗은 정적 파츠를 편집할 때 쓰며 이미 배치한 시트에는 중복 적용하지 않는다.
