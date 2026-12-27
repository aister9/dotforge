"""Build and probe dotforge. Only the explicit codex mode modifies user settings."""
import argparse
import json
import shutil
import subprocess
import sys
from pathlib import Path

ROOT = Path(__file__).resolve().parents[1]


def run(*cmd, **kwargs):
    return subprocess.run(cmd, cwd=ROOT, check=True, stdout=subprocess.PIPE,
                          encoding="utf-8", **kwargs).stdout


def build():
    messages = run("cargo", "build", "--locked", "--release", "-p", "dotforge-cli",
                   "--bin", "dotforge", "--message-format=json-render-diagnostics")
    for line in messages.splitlines():
        item = json.loads(line)
        if (item.get("reason") == "compiler-artifact" and item.get("executable")
                and item["target"]["name"] == "dotforge"):
            return item["executable"]
    raise RuntimeError("Cargo did not report a dotforge binary")


def probe(command):
    messages = [
        dict(id=1, method="initialize", params=dict(
            protocolVersion="2025-03-26", capabilities={},
            clientInfo=dict(name="dotforge-setup", version="1"))),
        dict(method="notifications/initialized"),
        dict(id=2, method="tools/list"),
        dict(id=3, method="tools/call", params=dict(name="dotforge_palettes", arguments={})),
    ]
    request = "".join(json.dumps(dict(jsonrpc="2.0", **m)) + "\n" for m in messages)
    replies = [json.loads(s) for s in run(*command, input=request, timeout=30).splitlines()]
    if [r.get("id") for r in replies] != [1, 2, 3] or any("error" in r for r in replies):
        raise RuntimeError("Unexpected MCP response")
    init, tools, palettes = (r["result"] for r in replies)
    names = {t["name"] for t in tools["tools"]}
    if (init["serverInfo"]["name"] != "dotforge"
            or not {"dotforge_palettes", "dotforge_render", "dotforge_validate"} <= names
            or palettes.get("isError") or "endesga64" not in palettes["content"][0]["text"]):
        raise RuntimeError("Invalid server, tool list or palette response")
    print("MCP OK:", ", ".join(sorted(names)), file=sys.stderr)


def register(command):
    codex = shutil.which("codex")
    if not codex:
        raise RuntimeError("Codex CLI missing. Use json mode or the manual setup guide.")

    def current():
        entries = json.loads(run(codex, "mcp", "list", "--json", timeout=30))
        return next((e for e in entries if e["name"] == "dotforge"), None)

    entry = current()
    if entry is None:
        run(codex, "mcp", "add", "dotforge", "--", *command, timeout=30)
        entry = current()
    transport = (entry or {}).get("transport", {})
    if (not entry or not entry.get("enabled", True)
            or transport.get("command") != command[0] or transport.get("args") != command[1:]):
        raise RuntimeError("Check 'codex mcp get dotforge'. No existing entry was replaced.")
    print("Codex registration verified. Open a new session and call dotforge_palettes.")


def main():
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("mode", choices=["check", "json", "codex"], nargs="?", default="check")
    mode = parser.parse_args().mode
    command = [build(), "mcp", "--cwd", str(ROOT)]
    probe(command)
    if mode == "codex":
        register(command)
    elif mode == "json":
        print(json.dumps({"mcpServers": {"dotforge": {
            "command": command[0], "args": command[1:]}}}, indent=2))


if __name__ == "__main__":
    try:
        main()
    except (OSError, subprocess.SubprocessError, RuntimeError, ValueError, KeyError) as exc:
        sys.exit(f"Setup failed: {exc}")
