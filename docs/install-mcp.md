# 에이전트용 dotforge MCP 설치

설치를 요청받았을 때 현재 에이전트가 사용하는 **한 클라이언트**만 설정한다. 저장소를 열거나 문서를 읽는 것만으로 설정을 바꾸지 않는다.

## 1. 경로와 준비물

- 이미 체크아웃한 dotforge가 있으면 경로와 원격을 확인하고 재사용한다. 새 설치는 유지할 로컬 경로에 `git clone https://github.com/aister9/dotforge.git`을 실행한다. 임시 폴더에 설치하면 나중에 실행 경로가 사라질 수 있다.
- 저장소 루트에서 `cargo --version`과 `rustc --version`을 확인한다. 누락 시 [Rust 설치 안내](https://rustup.rs/)를 따른다. Windows에서는 MSVC 빌드 도구가 필요할 수 있다.
- 아래 `python`은 사용자 환경의 Python 3.10 이상을 뜻한다. 설치 도우미는 표준 라이브러리만 쓴다. Python이 없는 경우 3절의 Cargo 절차를 쓴다.

## 2. 연결할 클라이언트 선택

| 대상 | 저장소 루트에서 실행 |
| --- | --- |
| [Codex CLI](https://developers.openai.com/codex/mcp/) | `python tools/setup_mcp.py codex` |
| [Claude Code](https://code.claude.com/docs/en/mcp) | `python tools/setup_mcp.py json`으로 경로 확인 후 아래 CLI 명령 사용 |
| [Gemini CLI](https://geminicli.com/docs/tools/mcp-server/) 및 JSON 설정 클라이언트 | `python tools/setup_mcp.py json` 실행 후 대상 클라이언트의 기존 `mcpServers`에 `dotforge` 키만 병합 |
| 설정 변경 없이 검사 | `python tools/setup_mcp.py check` |

모든 모드가 잠금 파일로 빌드한 후 Cargo가 실제로 출력한 실행 경로를 사용한다. `initialize`, `tools/list`, `tools/call`을 검사한다. JSON 모드는 설정 조각만 표준 출력으로 보낸다. 전체 설정 파일을 리다이렉션으로 덮어쓰지 않는다.

Codex 모드는 `codex mcp list --json`을 확인하고 항목이 없을 때만 `codex mcp add`로 등록한다. 같은 경로라면 재사용한다. 다른 경로, 비활성화된 항목 또는 동명 서버가 발견되면 기존 항목을 보존하고 변경할 대상을 사용자와 확인한다. 다른 클라이언트에서도 같은 원칙을 적용한다. 개인 설정이나 환경변수를 채팅 또는 Git에 복사하지 않는다.

## 3. CLI 직접 등록

Python이 없으면 아래 두 명령으로 빌드와 MCP 왕복 검사를 실행한다.

```sh
cargo build --locked --release -p dotforge-cli --bin dotforge
cargo test --locked -p dotforge-cli --test mcp
```

아래에서 `<BIN>`은 빌드된 실행 파일, `<ROOT>`는 저장소의 절대 경로다. 기본 실행 파일은 `target/release/dotforge`이며 Windows는 `.exe`가 붙는다. 사용자 지정 타깃 디렉터리는 `cargo metadata --no-deps --format-version 1`의 `target_directory`를 확인한다. 대상 클라이언트에서만 한 줄을 실행한다.

```sh
codex mcp add dotforge -- "<BIN>" mcp --cwd "<ROOT>"
claude mcp add --transport stdio --scope user dotforge -- "<BIN>" mcp --cwd "<ROOT>"
```

Gemini CLI의 사용자 설정은 `~/.gemini/settings.json`이다. JSON 방식과 TOML 예시는 [연결 가이드](llm-integration.md)를 참고한다. 저장소에서 다른 프로젝트를 작업할 때는 입력과 출력에 절대 경로를 쓰거나 도구의 `cwd`를 지정한다. `--cwd`는 기본 작업 경로이며 파일 접근을 제한하지 않는다.

## 4. 완료 조건

1. 대상 클라이언트의 MCP 목록에서 dotforge를 확인한다. Codex는 `codex mcp get dotforge`, Claude Code와 Gemini CLI는 각각 `claude mcp list`, `gemini mcp list`를 쓴다.
2. 도구를 다시 로드하거나 새 세션을 열고 **MCP 도구** `dotforge_palettes`를 빈 인수로 호출해 `endesga64`를 확인한다. 현재 세션에서 재로드가 불가능하면 로컬 통신 성공, 등록 여부, 새 세션에서 남은 확인을 구분해 보고한다.
3. 업데이트는 같은 폴더에서 다시 빌드하고 검증한다. Windows에서 실행 파일이 잠기면 해당 MCP 연결을 종료한 뒤 재시도한다. 연결 해제는 Codex에서 `codex mcp remove dotforge`, JSON 클라이언트에서는 해당 키만 제거한다.
