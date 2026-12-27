# 스타일과 VFX 레퍼런스 사용 방식

**dotforge 팀은 이 프로젝트의 스타일·VFX 레퍼런스를 AI 모델의 학습이나 미세조정에 사용하지 않았습니다.** 기존 에이전트로 연출을 분석하고, 그 결과를 사람이 읽고 수정할 수 있는 제작 지침과 코드로 정리했습니다.

The dotforge team used an agent to analyze composition and timing, then documented the techniques as agent instructions and implemented them in code. We did not use these style or VFX references to train or fine-tune AI models. This statement covers our work on dotforge only.

## 관찰에서 구현까지

1. **구성을 분석합니다.** 정지 화면에서는 실루엣과 색의 명도 차이를, 연속 동작에서는 준비 동작과 타격 순간, 잔상이 사라지는 타이밍을 살핍니다.
2. **같은 원리를 다른 장면에도 적용할 수 있게 기록합니다.** [픽셀아트 스킬](../skills/pixel-art/SKILL.md)은 에이전트가 읽는 작업 지침입니다. 팔레트 제한, 레이어 순서, 접점과 프레임 검증 방법을 담고 있습니다.
3. **새 효과를 코드로 그립니다.** [16색 타격 효과](snk-vfx.md)는 섬광의 방향과 지속 시간을, [64색 검기](retro64-vfx.md)는 곡선의 위치별 두께와 색 변화를 조절합니다. [Rust 예제](../crates/dotforge-cli/examples/retro64_vfx.rs)의 `draw_crescent_arc`에서 곡선의 반지름과 가장 두꺼운 지점을 바꿔 볼 수 있습니다.

## 설명의 범위

- 게임명과 제작사명은 참고한 연출을 설명하기 위한 표기입니다. 해당 업체가 dotforge를 제작하거나 공식적으로 후원했다는 뜻은 없습니다.
- [미오·루루·유라·설·아스터·별길잡이](../README.md#산출물-쇼케이스)는 생성형 이미지 도구로 만든 각 캐릭터의 원화를 픽셀 에셋으로 변환해 리깅한 사례입니다. 순수 절차적 VFX 예제와 원화의 제작 경로를 구분합니다.
- [설의 관절과 조명 비교](showcase/seol.md)는 같은 생성 원화를 dotforge로 가공한 결과입니다. 팔 회전 예제는 저장소의 완성된 기준 PNG를 입력으로 사용합니다. 고해상도 원화와 복원용 원화는 배포하지 않습니다.
- [레서판다 폭풍검사](showcase/storm.md)는 새 에이전트가 Python과 Pillow로 직접 그린 픽셀 파츠와 절차적 번개를 사용했습니다. 공개한 PNG는 합성 전 파츠와 그 비교 결과입니다. 외부 원화나 학습 데이터는 사용하지 않았습니다.
- [아스터의 블라인드 테스트와 꼬리 복원](showcase/aster.md)은 ImageGen으로 생성한 원화에서 출발했습니다. 공개 레시피는 변환한 기준 PNG로 동작합니다. 고해상도 원화와 MCP 원본 로그는 포함하지 않습니다.
- 위 설명은 dotforge 팀이 레퍼런스를 사용한 방식에 한정됩니다. 외부 AI 서비스의 사전 훈련 데이터나 이용자의 별도 작업에 관한 진술은 포함하지 않습니다.
- 참고 작품의 권리는 각 권리자에게 있습니다. 이 저장소의 [MIT 라이선스](../LICENSE)는 참고 작품의 원본 에셋을 사용할 권한을 부여하지 않습니다.
