#!/usr/bin/env python3
"""Zero-dependency OpenAI GPT Image API client (stdio MCP server + CLI).

Defaults to the latest GPT Image 2.6 lineup:
- gpt-image-2.6-sunburst (default: high detail, dense layouts, precise edits)
- gpt-image-2.6-flare    (fast everyday generation and rapid iteration)

Reads the API key strictly from environment variables (never hardcoded or logged):
1. OPENAI_IMAGE_API_KEY
2. OPENAI_API_KEY (fallback)

Optional environment overrides:
- OPENAI_IMAGE_MODEL    (default: gpt-image-2.6-sunburst)
- OPENAI_IMAGE_BASE_URL (default: https://api.openai.com/v1)
"""

from __future__ import annotations

import argparse
import base64
import json
import mimetypes
import os
import sys
import urllib.error
import urllib.request
from pathlib import Path
from typing import Any

DEFAULT_MODEL = "gpt-image-2.6-sunburst"
FAST_MODEL = "gpt-image-2.6-flare"
DEFAULT_BASE_URL = "https://api.openai.com/v1"
DEFAULT_PROTOCOL_VERSION = "2025-03-26"
SERVER_NAME = "openai-image"
SERVER_VERSION = "1.0.0"
REQUEST_TIMEOUT_SECONDS = 300

VALID_QUALITIES = ("auto", "low", "medium", "high", "xhigh", "max")
VALID_COMPLEXITIES = ("low", "medium", "high")
VALID_BACKGROUNDS = ("auto", "opaque", "transparent")
VALID_FORMATS = ("png", "jpeg", "webp", "svg", "gif")
MAX_EDIT_IMAGES = 16


def _env_model() -> str:
    value = os.environ.get("OPENAI_IMAGE_MODEL", "").strip()
    return value or DEFAULT_MODEL


def _env_base_url() -> str:
    value = os.environ.get("OPENAI_IMAGE_BASE_URL", "").strip()
    return (value or DEFAULT_BASE_URL).rstrip("/")


def _detect_key_source() -> str | None:
    if os.environ.get("OPENAI_IMAGE_API_KEY", "").strip():
        return "OPENAI_IMAGE_API_KEY"
    if os.environ.get("OPENAI_API_KEY", "").strip():
        return "OPENAI_API_KEY"
    return None


def _resolve_api_key() -> tuple[str, str]:
    for name in ("OPENAI_IMAGE_API_KEY", "OPENAI_API_KEY"):
        val = os.environ.get(name, "").strip()
        if val:
            return name, val
    raise RuntimeError(
        "Missing API key. Set OPENAI_IMAGE_API_KEY (or OPENAI_API_KEY) as an environment "
        "variable and restart your IDE/app/terminal so the process inherits it."
    )


def _status_report() -> dict[str, Any]:
    key_source = _detect_key_source()
    return {
        "api_key_configured": key_source is not None,
        "api_key_env": key_source or "OPENAI_IMAGE_API_KEY (not inherited in this process)",
        "default_model": _env_model(),
        "recommended_models": {
            "precision_and_edits": DEFAULT_MODEL,
            "fast_iteration": FAST_MODEL,
        },
        "base_url": _env_base_url(),
        "python": sys.version.split()[0],
    }


def _to_image_ref(path_or_url: str) -> dict[str, str]:
    raw = path_or_url.strip()
    if raw.startswith("https://") or raw.startswith("http://") or raw.startswith("data:"):
        return {"image_url": raw}
    path = Path(raw).expanduser()
    if not path.is_file():
        raise FileNotFoundError(f"Image file not found: {path}")
    mime, _ = mimetypes.guess_type(str(path))
    if not mime or not mime.startswith("image/"):
        ext = path.suffix.lower()
        mime = {
            ".png": "image/png",
            ".jpg": "image/jpeg",
            ".jpeg": "image/jpeg",
            ".webp": "image/webp",
            ".gif": "image/gif",
        }.get(ext, "image/png")
    encoded = base64.b64encode(path.read_bytes()).decode("ascii")
    return {"image_url": f"data:{mime};base64,{encoded}"}


def _validate_common_options(args: dict[str, Any]) -> dict[str, Any]:
    payload: dict[str, Any] = {}

    model = str(args.get("model") or _env_model()).strip()
    if not model:
        raise ValueError("model must not be empty")
    payload["model"] = model

    prompt = str(args.get("prompt") or "").strip()
    if not prompt:
        raise ValueError("prompt is required and must not be empty")
    payload["prompt"] = prompt

    n = args.get("n")
    if n is not None:
        n_int = int(n)
        if n_int < 1 or n_int > 10:
            raise ValueError("n must be an integer between 1 and 10")
        payload["n"] = n_int

    size = args.get("size")
    if size is not None and str(size).strip():
        payload["size"] = str(size).strip()

    quality = args.get("quality")
    if quality is not None and str(quality).strip():
        q = str(quality).strip().lower()
        if q not in VALID_QUALITIES:
            raise ValueError(f"quality must be one of {VALID_QUALITIES}, got {q!r}")
        payload["quality"] = q

    complexity = args.get("complexity")
    if complexity is not None and str(complexity).strip():
        c = str(complexity).strip().lower()
        if c not in VALID_COMPLEXITIES:
            raise ValueError(f"complexity must be one of {VALID_COMPLEXITIES}, got {c!r}")
        payload["complexity"] = c

    output_format = args.get("output_format")
    fmt = "png"
    if output_format is not None and str(output_format).strip():
        fmt = str(output_format).strip().lower()
        if fmt not in VALID_FORMATS:
            raise ValueError(f"output_format must be one of {VALID_FORMATS}, got {fmt!r}")
        payload["output_format"] = fmt

    background = args.get("background")
    if background is not None and str(background).strip():
        bg = str(background).strip().lower()
        if bg not in VALID_BACKGROUNDS:
            raise ValueError(f"background must be one of {VALID_BACKGROUNDS}, got {bg!r}")
        if bg == "transparent" and fmt not in ("png", "webp"):
            raise ValueError(
                f"background='transparent' requires output_format 'png' or 'webp', got {fmt!r}"
            )
        payload["background"] = bg

    output_compression = args.get("output_compression")
    if output_compression is not None:
        if fmt not in ("jpeg", "webp"):
            raise ValueError("output_compression only applies to 'jpeg' or 'webp' output_format")
        comp = int(output_compression)
        if comp < 0 or comp > 100:
            raise ValueError("output_compression must be between 0 and 100")
        payload["output_compression"] = comp

    frame_count = args.get("frame_count")
    frame_duration_ms = args.get("frame_duration_ms")
    if frame_count is not None or frame_duration_ms is not None:
        if fmt != "gif":
            raise ValueError("frame_count and frame_duration_ms require output_format='gif'")
        if frame_count is not None:
            fc = int(frame_count)
            if fc < 2 or fc > 16:
                raise ValueError("frame_count must be between 2 and 16")
            payload["frame_count"] = fc
        if frame_duration_ms is not None:
            fd = int(frame_duration_ms)
            if fd < 20 or fd > 2000:
                raise ValueError("frame_duration_ms must be between 20 and 2000")
            payload["frame_duration_ms"] = fd

    if args.get("store") is not None:
        payload["store"] = bool(args["store"])

    # Note: Do NOT send deprecated 'response_format' (unsupported on GPT Image 2.x; always returns b64_json).
    return payload


def _post_json(endpoint: str, payload: dict[str, Any]) -> tuple[dict[str, Any], str | None]:
    _, api_key = _resolve_api_key()
    url = f"{_env_base_url()}/{endpoint.lstrip('/')}"
    body = json.dumps(payload).encode("utf-8")
    req = urllib.request.Request(
        url,
        data=body,
        method="POST",
        headers={
            "Authorization": f"Bearer {api_key}",
            "Content-Type": "application/json",
            "Accept": "application/json",
        },
    )
    try:
        with urllib.request.urlopen(req, timeout=REQUEST_TIMEOUT_SECONDS) as resp:
            raw = resp.read().decode("utf-8")
            req_id = resp.headers.get("x-request-id")
            return json.loads(raw), req_id
    except urllib.error.HTTPError as exc:
        err_text = exc.read().decode("utf-8", errors="replace")
        detail = err_text
        code = None
        err_type = None
        try:
            err_obj = json.loads(err_text).get("error", {})
            detail = err_obj.get("message") or err_text
            code = err_obj.get("code")
            err_type = err_obj.get("type")
        except Exception:
            pass
        parts = [f"OpenAI API HTTP {exc.code}"]
        if err_type:
            parts.append(f"type={err_type}")
        if code:
            parts.append(f"code={code}")
        parts.append(str(detail))
        raise RuntimeError(" | ".join(parts)) from None
    except urllib.error.URLError as exc:
        raise RuntimeError(f"Network error calling OpenAI API: {exc.reason}") from None


def _save_outputs(
    response: dict[str, Any],
    output_path: str,
    fmt: str,
) -> tuple[list[str], list[str]]:
    items = response.get("data")
    if not isinstance(items, list) or not items:
        raise RuntimeError(f"Unexpected API response (missing 'data' array): {list(response.keys())}")

    ext_map = {"jpeg": ".jpg", "png": ".png", "webp": ".webp", "svg": ".svg", "gif": ".gif"}
    target = Path(output_path).expanduser()
    if not target.suffix:
        target = target.with_suffix(ext_map.get(fmt, ".png"))
    target.parent.mkdir(parents=True, exist_ok=True)

    saved: list[str] = []
    revised_prompts: list[str] = []
    for idx, item in enumerate(items, start=1):
        b64_data = item.get("b64_json")
        if not b64_data:
            raise RuntimeError(
                f"Response item {idx} missing 'b64_json' field (keys: {list(item.keys())})."
            )
        if len(items) == 1:
            out_file = target
        else:
            out_file = target.with_name(f"{target.stem}_{idx}{target.suffix}")
        out_file.write_bytes(base64.b64decode(b64_data))
        saved.append(str(out_file.resolve()))
        if item.get("revised_prompt"):
            revised_prompts.append(str(item["revised_prompt"]))

    return saved, revised_prompts


def _build_result_summary(
    endpoint: str,
    payload: dict[str, Any],
    response: dict[str, Any],
    header_req_id: str | None,
    saved: list[str],
    revised_prompts: list[str],
) -> dict[str, Any]:
    summary: dict[str, Any] = {
        "saved_paths": saved,
        "endpoint": endpoint,
        "model": payload["model"],
        "request_id": response.get("id") or header_req_id,
        "output_format": payload.get("output_format", "png"),
    }
    for key in ("size", "quality", "complexity", "background"):
        if key in payload:
            summary[key] = payload[key]
    if "usage" in response:
        summary["usage"] = response["usage"]
    if revised_prompts:
        summary["revised_prompts"] = revised_prompts
    return summary


def generate_image(args: dict[str, Any]) -> dict[str, Any]:
    output_path = str(args.get("output_path") or "").strip()
    if not output_path:
        raise ValueError("output_path is required")
    payload = _validate_common_options(args)
    response, req_id = _post_json("images/generations", payload)
    saved, revised = _save_outputs(response, output_path, payload.get("output_format", "png"))
    return _build_result_summary("images/generations", payload, response, req_id, saved, revised)


def edit_image(args: dict[str, Any]) -> dict[str, Any]:
    output_path = str(args.get("output_path") or "").strip()
    if not output_path:
        raise ValueError("output_path is required")
    payload = _validate_common_options(args)

    images_arg = args.get("images") or []
    if isinstance(images_arg, str):
        images_arg = [images_arg]
    prev_id = str(args.get("previous_request_id") or "").strip()

    if not images_arg and not prev_id:
        raise ValueError("edit requires either 'images' (1-16 paths/URLs) or 'previous_request_id'")
    if len(images_arg) > MAX_EDIT_IMAGES:
        raise ValueError(f"At most {MAX_EDIT_IMAGES} input images are supported")

    mask = str(args.get("mask") or "").strip()
    markup = str(args.get("markup") or "").strip()
    if mask and markup:
        raise ValueError("'mask' and 'markup' are mutually exclusive; provide at most one")

    if images_arg:
        payload["images"] = [_to_image_ref(str(p)) for p in images_arg]
    if prev_id:
        payload["previous_request_id"] = prev_id
    if mask:
        payload["mask"] = _to_image_ref(mask)
    if markup:
        payload["markup"] = _to_image_ref(markup)

    response, req_id = _post_json("images/edits", payload)
    saved, revised = _save_outputs(response, output_path, payload.get("output_format", "png"))
    return _build_result_summary("images/edits", payload, response, req_id, saved, revised)


MCP_TOOLS: list[dict[str, Any]] = [
    {
        "name": "openai_image_status",
        "description": (
            "Check whether OPENAI_IMAGE_API_KEY (or OPENAI_API_KEY) is visible to this server, "
            "the default GPT Image model, and base URL. Never reveals the key value."
        ),
        "inputSchema": {
            "type": "object",
            "properties": {},
            "additionalProperties": False,
        },
    },
    {
        "name": "openai_generate_image",
        "description": (
            "Generate an image (PNG/JPEG/WebP/SVG/animated GIF) with OpenAI GPT Image 2.6 API "
            "and save the decoded file(s) to disk. Defaults to gpt-image-2.6-sunburst."
        ),
        "inputSchema": {
            "type": "object",
            "properties": {
                "prompt": {"type": "string", "description": "Detailed text prompt."},
                "output_path": {
                    "type": "string",
                    "description": "Absolute or working-directory-relative output file path.",
                },
                "model": {
                    "type": "string",
                    "description": (
                        "Model ID. Default: gpt-image-2.6-sunburst (precision/detail). "
                        "Use gpt-image-2.6-flare for fast iteration."
                    ),
                },
                "size": {
                    "type": "string",
                    "description": "Dimensions such as 'auto', '1024x1024', '1536x1024', '1024x1536'.",
                },
                "quality": {
                    "type": "string",
                    "enum": list(VALID_QUALITIES),
                    "description": "Rendering quality tier.",
                },
                "complexity": {
                    "type": "string",
                    "enum": list(VALID_COMPLEXITIES),
                    "description": "Layout planning depth (low/medium/high).",
                },
                "background": {
                    "type": "string",
                    "enum": list(VALID_BACKGROUNDS),
                    "description": "Background mode. 'transparent' requires output_format 'png' or 'webp'.",
                },
                "output_format": {
                    "type": "string",
                    "enum": list(VALID_FORMATS),
                    "description": "Output format (default: png).",
                },
                "output_compression": {
                    "type": "integer",
                    "minimum": 0,
                    "maximum": 100,
                    "description": "Compression level (jpeg/webp only).",
                },
                "frame_count": {
                    "type": "integer",
                    "minimum": 2,
                    "maximum": 16,
                    "description": "Animation frames (output_format='gif' only).",
                },
                "frame_duration_ms": {
                    "type": "integer",
                    "minimum": 20,
                    "maximum": 2000,
                    "description": "Frame delay in ms (output_format='gif' only).",
                },
                "n": {
                    "type": "integer",
                    "minimum": 1,
                    "maximum": 10,
                    "description": "Number of images to generate (default: 1).",
                },
                "store": {
                    "type": "boolean",
                    "description": "If true, enables referencing the returned request_id for follow-up edits.",
                },
            },
            "required": ["prompt", "output_path"],
            "additionalProperties": False,
        },
    },
    {
        "name": "openai_edit_image",
        "description": (
            "Edit or compose images using OpenAI GPT Image 2.6 (/v1/images/edits). "
            "Supports up to 16 local/URL images, optional mask OR markup overlay (mutually exclusive), "
            "or stateful continuation via previous_request_id. Defaults to gpt-image-2.6-sunburst."
        ),
        "inputSchema": {
            "type": "object",
            "properties": {
                "prompt": {"type": "string", "description": "Edit instruction prompt."},
                "output_path": {
                    "type": "string",
                    "description": "Absolute or working-directory-relative output file path.",
                },
                "images": {
                    "type": "array",
                    "items": {"type": "string"},
                    "description": "Up to 16 source/reference image paths or HTTPS URLs (first is primary).",
                },
                "previous_request_id": {
                    "type": "string",
                    "description": "Prior request_id from a stored generation/edit for multi-turn consistency.",
                },
                "mask": {
                    "type": "string",
                    "description": "Optional mask PNG path/URL (alpha=0 areas editable). Cannot be combined with markup.",
                },
                "markup": {
                    "type": "string",
                    "description": "Optional transparent PNG markup overlay path/URL. Cannot be combined with mask.",
                },
                "model": {
                    "type": "string",
                    "description": "Model ID (default: gpt-image-2.6-sunburst).",
                },
                "size": {"type": "string"},
                "quality": {"type": "string", "enum": list(VALID_QUALITIES)},
                "complexity": {"type": "string", "enum": list(VALID_COMPLEXITIES)},
                "background": {"type": "string", "enum": list(VALID_BACKGROUNDS)},
                "output_format": {"type": "string", "enum": list(VALID_FORMATS)},
                "output_compression": {"type": "integer", "minimum": 0, "maximum": 100},
                "frame_count": {"type": "integer", "minimum": 2, "maximum": 16},
                "frame_duration_ms": {"type": "integer", "minimum": 20, "maximum": 2000},
                "n": {"type": "integer", "minimum": 1, "maximum": 10},
                "store": {"type": "boolean"},
            },
            "required": ["prompt", "output_path"],
            "additionalProperties": False,
        },
    },
]


def _write_rpc(message: dict[str, Any]) -> None:
    encoded = (json.dumps(message, ensure_ascii=False) + "\n").encode("utf-8")
    sys.stdout.buffer.write(encoded)
    sys.stdout.buffer.flush()


def _handle_rpc(request: dict[str, Any]) -> dict[str, Any] | None:
    method = request.get("method")
    req_id = request.get("id")
    params = request.get("params") or {}

    # Notifications have no id and must not receive a response.
    if "id" not in request:
        return None

    if method == "initialize":
        proto = params.get("protocolVersion")
        version = proto if isinstance(proto, str) and proto else DEFAULT_PROTOCOL_VERSION
        return {
            "jsonrpc": "2.0",
            "id": req_id,
            "result": {
                "protocolVersion": version,
                "capabilities": {"tools": {}},
                "serverInfo": {"name": SERVER_NAME, "version": SERVER_VERSION},
            },
        }

    if method == "ping":
        return {"jsonrpc": "2.0", "id": req_id, "result": {}}

    if method == "tools/list":
        return {"jsonrpc": "2.0", "id": req_id, "result": {"tools": MCP_TOOLS}}

    if method == "tools/call":
        name = params.get("name")
        arguments = params.get("arguments") or {}
        try:
            if name == "openai_image_status":
                data = _status_report()
            elif name == "openai_generate_image":
                data = generate_image(arguments)
            elif name == "openai_edit_image":
                data = edit_image(arguments)
            else:
                return {
                    "jsonrpc": "2.0",
                    "id": req_id,
                    "error": {"code": -32602, "message": f"Unknown tool: {name}"},
                }
            return {
                "jsonrpc": "2.0",
                "id": req_id,
                "result": {
                    "content": [{"type": "text", "text": json.dumps(data, ensure_ascii=False, indent=2)}],
                    "isError": False,
                },
            }
        except Exception as exc:
            return {
                "jsonrpc": "2.0",
                "id": req_id,
                "result": {
                    "content": [{"type": "text", "text": f"Error: {exc}"}],
                    "isError": True,
                },
            }

    return {
        "jsonrpc": "2.0",
        "id": req_id,
        "error": {"code": -32601, "message": f"Method not found: {method}"},
    }


def run_mcp_server() -> int:
    for raw_line in sys.stdin.buffer:
        line = raw_line.decode("utf-8", errors="replace").strip()
        if not line:
            continue
        try:
            message = json.loads(line)
        except json.JSONDecodeError as exc:
            _write_rpc(
                {
                    "jsonrpc": "2.0",
                    "id": None,
                    "error": {"code": -32700, "message": f"Parse error: {exc}"},
                }
            )
            continue
        if not isinstance(message, dict):
            _write_rpc(
                {
                    "jsonrpc": "2.0",
                    "id": None,
                    "error": {"code": -32600, "message": "Invalid Request"},
                }
            )
            continue
        response = _handle_rpc(message)
        if response is not None:
            _write_rpc(response)
    return 0


def _add_common_cli_args(parser: argparse.ArgumentParser) -> None:
    parser.add_argument("--prompt", required=True, help="Text prompt.")
    parser.add_argument("--output", required=True, help="Output file path.")
    parser.add_argument("--model", default=None, help=f"Model ID (default: {DEFAULT_MODEL}).")
    parser.add_argument("--size", default=None, help="e.g. auto, 1024x1024, 1536x1024, 1024x1536.")
    parser.add_argument("--quality", choices=VALID_QUALITIES, default=None)
    parser.add_argument("--complexity", choices=VALID_COMPLEXITIES, default=None)
    parser.add_argument("--background", choices=VALID_BACKGROUNDS, default=None)
    parser.add_argument("--format", dest="output_format", choices=VALID_FORMATS, default=None)
    parser.add_argument("--compression", dest="output_compression", type=int, default=None)
    parser.add_argument("--frame-count", type=int, default=None)
    parser.add_argument("--frame-duration-ms", type=int, default=None)
    parser.add_argument("--n", type=int, default=None)
    parser.add_argument("--store", action="store_true", default=None)


def main(argv: list[str] | None = None) -> int:
    parser = argparse.ArgumentParser(description="OpenAI GPT Image 2.6 MCP server & CLI")
    sub = parser.add_subparsers(dest="command")

    sub.add_parser("mcp", help="Run as a stdio MCP server (default when no subcommand is given).")
    sub.add_parser("status", help="Show API key visibility and default model (never prints the key).")

    gen_p = sub.add_parser("generate", help="Generate image(s) via /v1/images/generations.")
    _add_common_cli_args(gen_p)

    edit_p = sub.add_parser("edit", help="Edit image(s) via /v1/images/edits.")
    _add_common_cli_args(edit_p)
    edit_p.add_argument("--image", dest="images", action="append", default=[], help="Repeatable source image path/URL.")
    edit_p.add_argument("--previous-request-id", default=None)
    edit_p.add_argument("--mask", default=None)
    edit_p.add_argument("--markup", default=None)

    ns = parser.parse_args(argv)
    cmd = ns.command or "mcp"

    try:
        if cmd == "mcp":
            return run_mcp_server()
        if cmd == "status":
            print(json.dumps(_status_report(), ensure_ascii=False, indent=2))
            return 0
        args = vars(ns).copy()
        args.pop("command", None)
        args["output_path"] = args.pop("output")
        if cmd == "generate":
            result = generate_image(args)
        elif cmd == "edit":
            result = edit_image(args)
        else:
            parser.error(f"Unknown command: {cmd}")
            return 2
        print(json.dumps(result, ensure_ascii=False, indent=2))
        return 0
    except Exception as exc:
        print(f"Error: {exc}", file=sys.stderr)
        return 1


if __name__ == "__main__":
    raise SystemExit(main())
