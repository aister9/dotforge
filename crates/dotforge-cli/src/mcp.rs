//! Built-in stdio Model Context Protocol (MCP) server (`dotforge mcp`).
//! Speaks newline-delimited JSON-RPC 2.0 over stdin/stdout and delegates each
//! tool call to a subprocess of the current `dotforge` binary so CLI stdout
//! can never corrupt the protocol stream.

use serde_json::{json, Value};
use std::io::{self, BufRead, Write};
use std::path::{Path, PathBuf};
use std::process::Command;

const SUPPORTED_VERSIONS: [&str; 3] = ["2025-06-18", "2025-03-26", "2024-11-05"];
const DEFAULT_PROTOCOL_VERSION: &str = "2024-11-05";

pub fn run_mcp_server(default_cwd: Option<&Path>) -> Result<(), String> {
    let exe = std::env::current_exe().map_err(|e| format!("failed to locate dotforge binary: {e}"))?;
    let stdin = io::stdin();
    let stdout = io::stdout();
    let mut out = io::BufWriter::new(stdout.lock());

    for line_res in stdin.lock().lines() {
        let line = line_res.map_err(|e| format!("stdin read error: {e}"))?;
        let trimmed = line.trim();
        if trimmed.is_empty() {
            continue;
        }

        let msg: Value = match serde_json::from_str(trimmed) {
            Ok(v) => v,
            Err(err) => {
                write_json(
                    &mut out,
                    &json!({
                        "jsonrpc": "2.0",
                        "id": Value::Null,
                        "error": {
                            "code": -32700,
                            "message": format!("Parse error: {err}")
                        }
                    }),
                )?;
                continue;
            }
        };

        let Some(method) = msg.get("method").and_then(Value::as_str) else {
            // Ignore responses/unexpected objects lacking a method.
            continue;
        };

        // JSON-RPC notifications have no "id" and must never receive a response.
        let Some(id) = msg.get("id").cloned() else {
            continue;
        };

        let params = msg.get("params").cloned().unwrap_or_else(|| json!({}));
        let response = handle_request(&exe, default_cwd, id, method, &params);
        write_json(&mut out, &response)?;
    }

    Ok(())
}

fn write_json(out: &mut impl Write, value: &Value) -> Result<(), String> {
    let serialized = serde_json::to_string(value).map_err(|e| format!("json encode error: {e}"))?;
    out.write_all(serialized.as_bytes())
        .and_then(|_| out.write_all(b"\n"))
        .and_then(|_| out.flush())
        .map_err(|e| format!("stdout write error: {e}"))
}

fn handle_request(
    exe: &Path,
    default_cwd: Option<&Path>,
    id: Value,
    method: &str,
    params: &Value,
) -> Value {
    match method {
        "initialize" => {
            let requested = params.get("protocolVersion").and_then(Value::as_str);
            let version = requested
                .filter(|v| SUPPORTED_VERSIONS.contains(v))
                .unwrap_or(DEFAULT_PROTOCOL_VERSION);
            json!({
                "jsonrpc": "2.0",
                "id": id,
                "result": {
                    "protocolVersion": version,
                    "capabilities": {
                        "tools": {}
                    },
                    "serverInfo": {
                        "name": "dotforge",
                        "version": env!("CARGO_PKG_VERSION")
                    },
                    "instructions": "Per-pixel programmatic pixel art renderer with strict indexed palette limits. Read skills/pixel-art/SKILL.md and validate outputs with dotforge_validate / dotforge_validate_gif."
                }
            })
        }
        "ping" => json!({
            "jsonrpc": "2.0",
            "id": id,
            "result": {}
        }),
        "tools/list" => json!({
            "jsonrpc": "2.0",
            "id": id,
            "result": {
                "tools": tool_definitions()
            }
        }),
        "tools/call" => {
            let Some(name) = params.get("name").and_then(Value::as_str) else {
                return json!({
                    "jsonrpc": "2.0",
                    "id": id,
                    "error": {
                        "code": -32602,
                        "message": "Invalid params: missing tool 'name'"
                    }
                });
            };
            let args = params.get("arguments").unwrap_or(&Value::Null);
            match call_tool(exe, default_cwd, name, args) {
                Ok((text, is_error)) => json!({
                    "jsonrpc": "2.0",
                    "id": id,
                    "result": {
                        "content": [{ "type": "text", "text": text }],
                        "isError": is_error
                    }
                }),
                Err((code, message)) => json!({
                    "jsonrpc": "2.0",
                    "id": id,
                    "error": {
                        "code": code,
                        "message": message
                    }
                }),
            }
        }
        _ => json!({
            "jsonrpc": "2.0",
            "id": id,
            "error": {
                "code": -32601,
                "message": format!("Method not found: {method}")
            }
        }),
    }
}

const CHARACTER_STAGES: [(&str, &str); 4] = [
    ("extract", "Default to one rest pose from a source PNG or complete part masters. Use pose_sheet only for explicit multi-pose requests or existing pose-sheet recipes. See docs/character-tools.md."),
    ("layers", "Default to single-pose layers. Use parts[].master.source or silhouette.restore, verify recomposition and inspect silhouettes.json. Optional pose_sheet recipes support detail_checks in details.json."),
    ("rig", "Default to a single rest pose with pivots, parent and joint overlap. Check rig.json and hidden parts. Only for explicit pose_sheet recipes, validate pose_keys and optional auto_inbetweens."),
    ("animate", "Default to single-pose part tracks, layer order, lighting and effects. Inspect frames.json and audit.json. For explicit pose_keys, use parts[].detail_checks for read-only review in details.json."),
];

fn tool_definitions() -> Value {
    let mut tools = json!([
        {
            "name": "dotforge_palettes",
            "description": "List built-in palette presets and their maximum color counts.",
            "inputSchema": {
                "type": "object",
                "properties": {
                    "cwd": { "type": "string", "description": "Optional working directory." }
                }
            }
        },
        {
            "name": "dotforge_render",
            "description": "Render a dotforge JSON scene into a 1x indexed PNG and optional upscaled preview, animated GIF, sprite sheet, or separated layers.",
            "inputSchema": {
                "type": "object",
                "required": ["input", "output"],
                "properties": {
                    "input": { "type": "string", "description": "Path to scene JSON file." },
                    "output": { "type": "string", "description": "Output 1x indexed PNG path." },
                    "post_ops": { "type": "string", "description": "Optional JSON array of DrawOp post-processing operations." },
                    "preview": { "type": "string", "description": "Optional integer-upscaled preview PNG path." },
                    "scale": { "type": "integer", "minimum": 1, "description": "Nearest-neighbor scale for preview PNG (default 4)." },
                    "gif": { "type": "string", "description": "Optional animated GIF output path." },
                    "gif_scale": { "type": "integer", "minimum": 1, "description": "Integer scale for animated GIF (default 2)." },
                    "sheet": { "type": "string", "description": "Optional contact sheet PNG path." },
                    "sheet_cols": { "type": "integer", "minimum": 1, "description": "Columns in contact sheet (default 4)." },
                    "sheet_step": { "type": "integer", "minimum": 1, "description": "Frame stride for contact sheet (default 3)." },
                    "layers_dir": { "type": "string", "description": "Optional directory for canvas-aligned layer PNGs and layers.json." },
                    "layer_frames": { "type": "boolean", "description": "Export layer stacks for subsequent frames (requires layers_dir)." },
                    "cwd": { "type": "string", "description": "Optional working directory for resolving relative paths." }
                }
            }
        },
        {
            "name": "dotforge_cycle",
            "description": "Run a stage-gated source-art-to-pixel-art conversion cycle from a *.cycle.json manifest.",
            "inputSchema": {
                "type": "object",
                "required": ["input"],
                "properties": {
                    "input": { "type": "string", "description": "Path to *.cycle.json manifest." },
                    "out_dir": { "type": "string", "description": "Optional output directory." },
                    "stage": { "type": "string", "enum": ["all", "palette", "pixelize", "compose"], "description": "Stage gate (default: all)." },
                    "lock_palette": { "type": "boolean", "description": "Reuse existing palette.json instead of re-running Oklab k-Means++." },
                    "scale": { "type": "integer", "minimum": 1, "description": "Integer scale factor for composite preview PNG." },
                    "cwd": { "type": "string", "description": "Optional working directory for resolving relative paths." }
                }
            }
        },
        {
            "name": "dotforge_validate",
            "description": "Validate a 1x PNG for indexed palette lock, unique color limit, and orphan pixel ratios. Returns JSON report.",
            "inputSchema": {
                "type": "object",
                "required": ["input"],
                "properties": {
                    "input": { "type": "string", "description": "Path to PNG file." },
                    "max_colors": { "type": "integer", "minimum": 1, "maximum": 256, "description": "Strict maximum color limit (default 64)." },
                    "cwd": { "type": "string", "description": "Optional working directory for resolving relative paths." }
                }
            }
        },
        {
            "name": "dotforge_validate_gif",
            "description": "Validate an animated GIF for palette lock, frame delta, and seamless looping. Returns JSON report.",
            "inputSchema": {
                "type": "object",
                "required": ["input"],
                "properties": {
                    "input": { "type": "string", "description": "Path to GIF file." },
                    "max_colors": { "type": "integer", "minimum": 1, "maximum": 256, "description": "Strict maximum color limit (default 64)." },
                    "cwd": { "type": "string", "description": "Optional working directory for resolving relative paths." }
                }
            }
        },
        {
            "name": "dotforge_voxel",
            "description": "Bake six orthographic reference views into an indexed VOX, vertex-colored GLB, and voxel3d scene.json (requires Python deps per docs/voxel.md).",
            "inputSchema": {
                "type": "object",
                "required": ["input"],
                "properties": {
                    "input": { "type": "string", "description": "Path to voxel JSON config." },
                    "out_dir": { "type": "string", "description": "Optional output directory." },
                    "python": { "type": "string", "description": "Optional Python executable path." },
                    "cwd": { "type": "string", "description": "Optional working directory for resolving relative paths." }
                }
            }
        },
        {
            "name": "dotforge_surfel_bake",
            "description": "Bake 2D artwork (+ optional depth/normal maps) into indexed surfels (SRF1) and a Godot 4 sheet bundle.",
            "inputSchema": {
                "type": "object",
                "required": ["input"],
                "properties": {
                    "input": { "type": "string", "description": "Path to surfel bake JSON config." },
                    "out_dir": { "type": "string", "description": "Optional output directory." },
                    "cwd": { "type": "string", "description": "Optional working directory for resolving relative paths." }
                }
            }
        },
        {
            "name": "dotforge_vfx_graph",
            "description": "Render a declarative polar/SDF/FBM VFX recipe JSON (strict <=64-color 1x integer grid) into sprite sheets, peak preview, seamless GIF, and optional Godot 4 2.5D split (back/front) sheets, returning automated validation metrics.",
            "inputSchema": {
                "type": "object",
                "required": ["input"],
                "properties": {
                    "input": { "type": "string", "description": "Path to VfxRecipe JSON file." },
                    "out_dir": { "type": "string", "description": "Optional output directory (default: output/vfx_graph/<id>)." },
                    "palette": { "type": "string", "enum": ["crimson", "azure", "jade"], "description": "64-color studio palette swap (default: crimson)." },
                    "split_layers": { "type": "boolean", "description": "Export Godot 4 transparent back/front split sheets and manifest." },
                    "scale": { "type": "integer", "minimum": 1, "maximum": 6, "description": "Nearest-neighbor scale for preview sheet and GIF (default: 2)." },
                    "cwd": { "type": "string", "description": "Optional working directory for resolving relative paths." }
                }
            }
        }
    ]);
    for (stage, description) in CHARACTER_STAGES {
        tools.as_array_mut().unwrap().push(json!({
            "name": format!("dotforge_character_{stage}"),
            "description": format!("{description} Use scenes/characters/lulu.json as a template. See docs/character-tools.md."),
            "inputSchema": {
                "type":"object","required":["input","out_dir"],"additionalProperties":false,
                "properties":{
                    "input":{"type":"string","description":"Character JSON recipe path. Relative paths resolve from cwd."},
                    "out_dir":{"type":"string","description":"Dedicated output directory. Generated files are replaced."},
                    "cwd":{"type":"string","description":"Working directory (defaults to server root)."}
                }
            }
        }));
    }
    tools
}

fn req_str<'a>(args: &'a Value, key: &str) -> Result<&'a str, String> {
    args.get(key)
        .and_then(Value::as_str)
        .filter(|s| !s.is_empty())
        .ok_or_else(|| format!("missing or invalid string argument '{key}'"))
}

fn opt_str<'a>(args: &'a Value, key: &str) -> Option<&'a str> {
    args.get(key).and_then(Value::as_str).filter(|s| !s.is_empty())
}

fn opt_u64(args: &Value, key: &str) -> Result<Option<u64>, String> {
    match args.get(key) {
        None | Some(Value::Null) => Ok(None),
        Some(v) => v
            .as_u64()
            .ok_or_else(|| format!("argument '{key}' must be a non-negative integer"))
            .map(Some),
    }
}

fn opt_bool(args: &Value, key: &str) -> Result<bool, String> {
    match args.get(key) {
        None | Some(Value::Null) => Ok(false),
        Some(v) => v
            .as_bool()
            .ok_or_else(|| format!("argument '{key}' must be a boolean")),
    }
}

fn call_tool(
    exe: &Path,
    default_cwd: Option<&Path>,
    name: &str,
    args: &Value,
) -> Result<(String, bool), (i32, String)> {
    let effective_cwd: Option<PathBuf> = opt_str(args, "cwd")
        .map(PathBuf::from)
        .or_else(|| default_cwd.map(Path::to_path_buf));

    let cli_args = match build_cli_args(name, args) {
        Ok(Some(v)) => v,
        Ok(None) => return Err((-32602, format!("Unknown tool: {name}"))),
        Err(msg) => return Ok((msg, true)),
    };

    let mut cmd = Command::new(exe);
    cmd.args(&cli_args);
    if let Some(dir) = effective_cwd {
        cmd.current_dir(dir);
    }

    let output = cmd
        .output()
        .map_err(|e| (-32603, format!("failed to execute dotforge: {e}")))?;

    let stdout = String::from_utf8_lossy(&output.stdout).trim().to_string();
    let stderr = String::from_utf8_lossy(&output.stderr).trim().to_string();
    let is_error = !output.status.success();

    let text = match (stdout.is_empty(), stderr.is_empty()) {
        (false, true) => stdout,
        (true, false) => stderr,
        (false, false) => format!("{stdout}\n{stderr}"),
        (true, true) => {
            if is_error {
                format!("dotforge exited with status {}", output.status)
            } else {
                "ok".into()
            }
        }
    };

    Ok((text, is_error))
}

fn build_cli_args(name: &str, args: &Value) -> Result<Option<Vec<String>>, String> {
    let mut cmd = Vec::new();
    if let Some(stage) = name.strip_prefix("dotforge_character_") {
        if !CHARACTER_STAGES.iter().any(|(key, _)| *key == stage) {
            return Ok(None);
        }
        return Ok(Some(vec![
            "character".into(),
            stage.into(),
            req_str(args, "input")?.into(),
            "--out-dir".into(),
            req_str(args, "out_dir")?.into(),
        ]));
    }
    match name {
        "dotforge_palettes" => {
            cmd.push("palettes".into());
        }
        "dotforge_render" => {
            cmd.push("render".into());
            cmd.push(req_str(args, "input")?.into());
            cmd.push("-o".into());
            cmd.push(req_str(args, "output")?.into());
            if let Some(v) = opt_str(args, "post_ops") {
                cmd.push("--post-ops".into());
                cmd.push(v.into());
            }
            if let Some(v) = opt_str(args, "preview") {
                cmd.push("--preview".into());
                cmd.push(v.into());
            }
            if let Some(n) = opt_u64(args, "scale")? {
                cmd.push("--scale".into());
                cmd.push(n.to_string());
            }
            if let Some(v) = opt_str(args, "gif") {
                cmd.push("--gif".into());
                cmd.push(v.into());
            }
            if let Some(n) = opt_u64(args, "gif_scale")? {
                cmd.push("--gif-scale".into());
                cmd.push(n.to_string());
            }
            if let Some(v) = opt_str(args, "sheet") {
                cmd.push("--sheet".into());
                cmd.push(v.into());
            }
            if let Some(n) = opt_u64(args, "sheet_cols")? {
                cmd.push("--sheet-cols".into());
                cmd.push(n.to_string());
            }
            if let Some(n) = opt_u64(args, "sheet_step")? {
                cmd.push("--sheet-step".into());
                cmd.push(n.to_string());
            }
            if let Some(v) = opt_str(args, "layers_dir") {
                cmd.push("--layers-dir".into());
                cmd.push(v.into());
            }
            if opt_bool(args, "layer_frames")? {
                cmd.push("--layer-frames".into());
            }
        }
        "dotforge_cycle" => {
            cmd.push("cycle".into());
            cmd.push(req_str(args, "input")?.into());
            if let Some(v) = opt_str(args, "out_dir") {
                cmd.push("--out-dir".into());
                cmd.push(v.into());
            }
            if let Some(v) = opt_str(args, "stage") {
                if !["all", "palette", "pixelize", "compose"].contains(&v) {
                    return Err(format!("invalid stage '{v}' (expected all|palette|pixelize|compose)"));
                }
                cmd.push("--stage".into());
                cmd.push(v.into());
            }
            if opt_bool(args, "lock_palette")? {
                cmd.push("--lock-palette".into());
            }
            if let Some(n) = opt_u64(args, "scale")? {
                cmd.push("--scale".into());
                cmd.push(n.to_string());
            }
        }
        "dotforge_validate" => {
            cmd.push("validate".into());
            cmd.push(req_str(args, "input")?.into());
            if let Some(n) = opt_u64(args, "max_colors")? {
                cmd.push("--max-colors".into());
                cmd.push(n.to_string());
            }
            cmd.push("--json".into());
        }
        "dotforge_validate_gif" => {
            cmd.push("validate-gif".into());
            cmd.push(req_str(args, "input")?.into());
            if let Some(n) = opt_u64(args, "max_colors")? {
                cmd.push("--max-colors".into());
                cmd.push(n.to_string());
            }
            cmd.push("--json".into());
        }
        "dotforge_voxel" => {
            cmd.push("voxel".into());
            cmd.push(req_str(args, "input")?.into());
            if let Some(v) = opt_str(args, "out_dir") {
                cmd.push("--out-dir".into());
                cmd.push(v.into());
            }
            if let Some(v) = opt_str(args, "python") {
                cmd.push("--python".into());
                cmd.push(v.into());
            }
        }
        "dotforge_surfel_bake" => {
            cmd.push("surfel-bake".into());
            cmd.push(req_str(args, "input")?.into());
            if let Some(v) = opt_str(args, "out_dir") {
                cmd.push("--out-dir".into());
                cmd.push(v.into());
            }
        }
        "dotforge_vfx_graph" => {
            cmd.push("vfx-graph".into());
            cmd.push(req_str(args, "input")?.into());
            if let Some(v) = opt_str(args, "out_dir") {
                cmd.push("--out-dir".into());
                cmd.push(v.into());
            }
            if let Some(v) = opt_str(args, "palette") {
                cmd.push("--palette".into());
                cmd.push(v.into());
            }
            if opt_bool(args, "split_layers")? {
                cmd.push("--split-layers".into());
            }
            if let Some(n) = opt_u64(args, "scale")? {
                cmd.push("--scale".into());
                cmd.push(n.to_string());
            }
            cmd.push("--json".into());
        }
        _ => return Ok(None),
    }
    Ok(Some(cmd))
}
