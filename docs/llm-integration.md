# LLM / 에이전트 연결 가이드 (`dotforge`)

`dotforge`는 **프로젝트 지침 파일**(`AGENTS.md`, `CLAUDE.md`, `GEMINI.md`, `.agents/skills.json`)과 **내장 stdio MCP 서버**(`dotforge mcp`)를 함께 제공하므로, 별도 Python/Node 서버 없이 **Claude, GPT(Codex), Antigravity, Gemini CLI**에 바로 연결할 수 있습니다.

처음 설치한다면 [에이전트용 설치 절차](install-mcp.md)를 사용하세요. 아래는 수동 설정 예시입니다.

## 0. 공통 준비

저장소를 클론한 뒤 릴리즈 바이너리를 한 번 빌드합니다.

```powershell
git clone https://github.com/aister9/dotforge.git
cd dotforge
cargo build --release --locked
```

빌드된 실행 파일 경로:
- Windows: `<저장소 경로>\target\release\dotforge.exe`
- macOS / Linux: `<저장소 경로>/target/release/dotforge`

> 클라이언트별 프로젝트 지침 파일입니다. 자동 인식 여부는 클라이언트와 설정에 따라 다릅니다.
> - **Codex (GPT)** / 범용 에이전트: [AGENTS.md](../AGENTS.md)
> - **Claude Code**: [CLAUDE.md](../CLAUDE.md)
> - **Antigravity / Gemini CLI**: [GEMINI.md](../GEMINI.md) + [.agents/skills.json](../.agents/skills.json) → [skills/pixel-art/SKILL.md](../skills/pixel-art/SKILL.md)

---

## 1. Antigravity 연결

1. 저장소의 `GEMINI.md`와 `AGENTS.md`에서 작업 규칙을 확인합니다.
2. 클라이언트의 MCP 설정 화면에서 아래 JSON의 `dotforge` 키를 기존 목록에 병합합니다.

```json
{
  "mcpServers": {
    "dotforge": {
      "command": "/path/to/dotforge/target/release/dotforge",
      "args": ["mcp", "--cwd", "/path/to/dotforge"]
    }
  }
}
```

Windows 예시:

```json
{
  "mcpServers": {
    "dotforge": {
      "command": "C:\\path\\to\\dotforge\\target\\release\\dotforge.exe",
      "args": ["mcp", "--cwd", "C:\\path\\to\\dotforge"]
    }
  }
}
```

연결 후 MCP 도구 목록에서 `dotforge_palettes`를 호출해 응답을 확인합니다.

---

## 2. Claude 연결 (Claude Code / Claude Desktop)

### Claude Code
저장소 루트에서 실행하면 `CLAUDE.md`가 자동 로드되며, 아래 명령으로 MCP 서버를 등록할 수 있습니다.

```bash
claude mcp add dotforge -- /path/to/dotforge/target/release/dotforge mcp --cwd /path/to/dotforge
```

또는 프로젝트 루트에 `.mcp.json`으로 직접 지정:

```json
{
  "mcpServers": {
    "dotforge": {
      "command": "/path/to/dotforge/target/release/dotforge",
      "args": ["mcp", "--cwd", "/path/to/dotforge"]
    }
  }
}
```

### Claude Desktop
설정 파일(`claude_desktop_config.json`)에 동일한 `mcpServers` 항목을 추가한 뒤 앱을 재시작합니다.
- Windows: `%APPDATA%\Claude\claude_desktop_config.json`
- macOS: `~/Library/Application Support/Claude/claude_desktop_config.json`

---

## 3. GPT / OpenAI 연결 (Codex CLI / ChatGPT)

### Codex CLI
저장소 루트에서 실행하면 `AGENTS.md`가 자동 로드됩니다. MCP 서버는 `~/.codex/config.toml`에 추가합니다.

```toml
[mcp_servers.dotforge]
command = "/path/to/dotforge/target/release/dotforge"
args = ["mcp", "--cwd", "/path/to/dotforge"]
```

Windows 예시:

```toml
[mcp_servers.dotforge]
command = "C:\\path\\to\\dotforge\\target\\release\\dotforge.exe"
args = ["mcp", "--cwd", "C:\\path\\to\\dotforge"]
```

### ChatGPT 웹 / Custom GPT
웹 ChatGPT는 로컬 Rust 바이너리를 직접 실행할 수 없으므로 두 가지 방식으로 활용합니다.
1. **지침/JSON 작성 전용**: [skills/pixel-art/SKILL.md](../skills/pixel-art/SKILL.md)와 [docs/references/README.md](references/README.md) 내용을 Custom GPT의 Instructions / Knowledge에 업로드해 `scenes/*.json` 또는 `*.cycle.json`을 생성하고, 로컬에서 `dotforge render` / `validate`를 실행합니다.
2. **로컬 실행까지 자동화**: 위 Codex CLI 또는 MCP 지원 데스크톱 클라이언트와 연결해 생성·렌더링·검증 루프를 자동화합니다.

---

## 4. 제공 MCP 도구 목록 (`dotforge mcp`)

| 도구 이름 | 역할 | 주요 파라미터 |
| :--- | :--- | :--- |
| `dotforge_palettes` | 내장 팔레트 프리셋 조회 | `cwd`(선택) |
| `dotforge_render` | JSON 씬 렌더링 (PNG / 프리뷰 / GIF / 시트 / 레이어) | `input`, `output`, `post_ops`, `preview`, `scale`, `gif`, `gif_scale`, `sheet`, `sheet_cols`, `sheet_step`, `layers_dir`, `layer_frames`, `cwd` |
| `dotforge_cycle` | 원화 → 도트 단계별 변환 사이클 | `input`, `out_dir`, `stage`(`all`\|`palette`\|`pixelize`\|`compose`), `lock_palette`, `scale`, `cwd` |
| `dotforge_validate` | 1× PNG 색상 수·고립 픽셀 검증 (JSON 반환) | `input`, `max_colors`, `cwd` |
| `dotforge_validate_gif` | GIF 팔레트 잠금·델타·루프 검증 (JSON 반환) | `input`, `max_colors`, `cwd` |
| `dotforge_voxel` | 6면 참조도 → VOX / GLB / `scene.json` 베이크 | `input`, `out_dir`, `python`, `cwd` |
| `dotforge_character_extract` | [캐릭터 JSON](character-tools.md)에서 격자와 팔레트 복원 | `input`, `out_dir`, `cwd` |
| `dotforge_character_layers` | 파츠 분리 및 재합성 검사 | `input`, `out_dir`, `cwd` |
| `dotforge_character_rig` | 부모 관계와 피벗 검증 | `input`, `out_dir`, `cwd` |
| `dotforge_character_animate` | 동작별 레이어 시트, GIF, 프레임 정보 출력 | `input`, `out_dir`, `cwd` |
| `dotforge_surfel_bake` | 2D 원화(+깊이/노멀) → `SRF1` 서펠 & Godot 4 번들 | `input`, `out_dir`, `cwd` |
| `dotforge_vfx_graph` | VFX 레시피로 PNG 시트, GIF, 선택적 Godot 분할 시트를 만들고 검증 결과를 JSON으로 반환 | `input`, `out_dir`, `palette`, `split_layers`, `scale`(1–6), `cwd` |

> **검증 결과 처리**: `dotforge_validate`와 `dotforge_validate_gif`가 규칙 위반(`"passed": false`)을 발견하면, `isError: true`와 함께 전체 JSON 리포트를 텍스트로 반환하므로 에이전트가 원인을 읽고 바로 재수정할 수 있습니다.

### 염무 8연격을 MCP로 렌더하기

저장소 루트를 작업 폴더로 지정한 서버에서 `dotforge_vfx_graph`에 다음 인수를 전달합니다. [같은 레시피](../scenes/vfx_recipes/flame_dance_8.json)에 `crimson`, `azure`, `jade` 세 팔레트를 사용할 수 있습니다.

```json
{
  "input": "scenes/vfx_recipes/flame_dance_8.json",
  "out_dir": "output/flame_dance_8/azure",
  "palette": "azure",
  "split_layers": true,
  "scale": 2
}
```

성공하면 `passed`가 `true`이고 `anim_gif`, `sheet_1x`, `godot_manifest`에서 출력 경로를 확인할 수 있습니다.

## 5. 참고 및 보안 유의사항

- `dotforge mcp`는 추가 의존성 없이 표준 입출력(stdio JSON-RPC 2.0)으로 동작하며, 각 도구 호출을 현재 `dotforge` 바이너리의 하위 프로세스로 실행합니다. 따라서 CLI 출력이 MCP 프로토콜 스트림(`stdout`)을 오염시키지 않습니다.
- 도구는 전달된 `input` / `output` 경로에 로컬 파일을 읽고 씁니다. **신뢰할 수 있는 로컬 워크스페이스**에서만 연결하세요.
- `dotforge_voxel`은 [docs/voxel.md](voxel.md)에 안내된 Python 3.10+ 패키지 환경이 필요합니다 (`--python` 또는 `DOTFORGE_PYTHON`).
