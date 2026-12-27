use serde_json::{json, Value};
use std::io::{BufRead, BufReader, Write};
use std::process::{Command, Stdio};

#[test]
fn mcp_stdio_roundtrip_palettes_render_validate() {
    let out_dir = std::env::temp_dir().join(format!("dotforge-mcp-test-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&out_dir);
    std::fs::create_dir_all(&out_dir).unwrap();
    let out_png = out_dir.join("basic.png");

    let workspace_root = std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("../..");
    let mut child = Command::new(env!("CARGO_BIN_EXE_dotforge"))
        .arg("mcp")
        .arg("--cwd")
        .arg(&workspace_root)
        .stdin(Stdio::piped())
        .stdout(Stdio::piped())
        .stderr(Stdio::piped())
        .spawn()
        .unwrap();

    let mut stdin = child.stdin.take().unwrap();
    let mut reader = BufReader::new(child.stdout.take().unwrap());

    let mut send = |v: &Value| {
        writeln!(stdin, "{}", serde_json::to_string(v).unwrap()).unwrap();
        stdin.flush().unwrap();
    };
    let mut recv = || -> Value {
        let mut line = String::new();
        let n = reader.read_line(&mut line).unwrap();
        assert!(n > 0, "unexpected EOF from MCP server");
        serde_json::from_str(line.trim()).unwrap()
    };

    // 1. Initialize handshake
    send(&json!({
        "jsonrpc": "2.0",
        "id": 1,
        "method": "initialize",
        "params": {
            "protocolVersion": "2025-03-26",
            "capabilities": {},
            "clientInfo": { "name": "test-client", "version": "0.1.0" }
        }
    }));
    let init = recv();
    assert_eq!(init["id"], 1);
    assert_eq!(init["result"]["protocolVersion"], "2025-03-26");
    assert_eq!(init["result"]["serverInfo"]["name"], "dotforge");

    // 2. Notification must produce no response
    send(&json!({
        "jsonrpc": "2.0",
        "method": "notifications/initialized"
    }));

    // 3. List tools
    send(&json!({
        "jsonrpc": "2.0",
        "id": 2,
        "method": "tools/list"
    }));
    let list = recv();
    let tools = list["result"]["tools"].as_array().unwrap();
    assert_eq!(tools.len(), 12);
    assert!(tools.iter().any(|t| t["name"] == "dotforge_render"));
    assert!(tools.iter().any(|t| t["name"] == "dotforge_validate"));
    assert!(tools.iter().any(|t| t["name"] == "dotforge_vfx_graph"));

    // 4. Call dotforge_palettes
    send(&json!({
        "jsonrpc": "2.0",
        "id": 3,
        "method": "tools/call",
        "params": { "name": "dotforge_palettes", "arguments": {} }
    }));
    let palettes = recv();
    assert_eq!(palettes["result"]["isError"], false);
    assert!(palettes["result"]["content"][0]["text"]
        .as_str()
        .unwrap()
        .contains("endesga64"));

    // 5. Render scenes/sdf3d_basic.json and validate via MCP
    send(&json!({
        "jsonrpc": "2.0",
        "id": 4,
        "method": "tools/call",
        "params": {
            "name": "dotforge_render",
            "arguments": {
                "input": "scenes/sdf3d_basic.json",
                "output": out_png.to_string_lossy()
            }
        }
    }));
    let render = recv();
    assert_eq!(render["result"]["isError"], false, "{render}");

    send(&json!({
        "jsonrpc": "2.0",
        "id": 5,
        "method": "tools/call",
        "params": {
            "name": "dotforge_validate",
            "arguments": {
                "input": out_png.to_string_lossy(),
                "max_colors": 16
            }
        }
    }));
    let val = recv();
    assert_eq!(val["result"]["isError"], false, "{val}");
    let report: Value =
        serde_json::from_str(val["result"]["content"][0]["text"].as_str().unwrap()).unwrap();
    assert_eq!(report["passed"], true);

    // 5b. Render a declarative VFX recipe JSON with 2.5D Godot split layers via MCP
    let vfx_out = out_dir.join("flame_dance_mcp");
    send(&json!({
        "jsonrpc": "2.0",
        "id": 55,
        "method": "tools/call",
        "params": {
            "name": "dotforge_vfx_graph",
            "arguments": {
                "input": "scenes/vfx_recipes/flame_dance_8.json",
                "out_dir": vfx_out.to_string_lossy(),
                "palette": "azure",
                "scale": 1,
                "split_layers": true
            }
        }
    }));
    let vfx_res = recv();
    assert_eq!(vfx_res["result"]["isError"], false, "{vfx_res}");
    let vfx_report: Value =
        serde_json::from_str(vfx_res["result"]["content"][0]["text"].as_str().unwrap()).unwrap();
    assert_eq!(vfx_report["passed"], true);
    assert_eq!(vfx_report["id"], "flame_dance_8");
    assert_eq!(vfx_report["palette"], "azure");
    assert_eq!(vfx_report["gif_report"]["frame_count"], 64);
    assert_eq!(vfx_report["gif_report"]["width"], 192);
    let split = vfx_out.join("godot_export");
    assert!(split.join("flame_dance_8_back_sheet.png").is_file());
    assert!(split.join("flame_dance_8_front_sheet.png").is_file());
    let manifest: Value = serde_json::from_slice(
        &std::fs::read(split.join("flame_dance_8_godot_manifest.json")).unwrap(),
    ).unwrap();
    assert_eq!(manifest["frame_count"], 63);
    assert_eq!(manifest["fps"], 20);

    // 5c. Verify RoninDancer + ActorGhost + ScorchCrater + ImpactSpec hitstop through MCP
    let custom_recipe_path = out_dir.join("mcp_vfx_features.json");
    let custom_recipe_raw = r#"{
  "id": "mcp_vfx_features",
  "short": "mcp_vfx",
  "label": "MCP VFX Features Smoke Test",
  "subtitle": "RoninDancer + ActorGhost + ScorchCrater + ImpactSpec hitstop",
  "width": 96,
  "height": 64,
  "bar": 4,
  "floor_y": 36,
  "stage_variant": 0,
  "with_moon": false,
  "actor": "ronin_dancer",
  "peak_frame": 5,
  "frame_count": 10,
  "trajectories": [{
    "center": [48.0, 32.0],
    "ellipse_scale": [1.0, 0.45],
    "tilt_rad": 0.0,
    "start_angle": -2.0,
    "arc_sweep": 4.2,
    "clockwise": true,
    "swing_duration": 0.35,
    "simultaneous": false,
    "depth_split": true
  }],
  "light": {
    "color": [244, 102, 42],
    "radius": 48.0,
    "intensity": 0.35,
    "peak_time": 0.45,
    "center": [48.0, 32.0],
    "reflection_col": 18
  },
  "ca_roi": null,
  "ca_peak_frame": null,
  "bloom_strength": 0,
  "impact": {
    "hitstop_frame": 4,
    "hitstop_hold_frames": 3,
    "flash_frames": 2,
    "flash_col": 11,
    "accent_col": 24,
    "shake_px": 1
  },
  "layers": [
    {
      "id": "crater_1",
      "label": "Floor Crater",
      "traj_index": 0,
      "profile": {
        "radius": 12.0,
        "bulge_amp": 0.0,
        "offset_xy": [0.0, 12.0],
        "u_start": 0.0,
        "u_end": 1.0,
        "override_scale": [1.0, 0.34],
        "override_tilt": 0.0,
        "reverse_dir": false
      },
      "taper": { "type": "uniform", "w": 1.0 },
      "delay": 0.0,
      "lifetime": 0.85,
      "easing": "linear",
      "ramp": [49, 50, 51, 52],
      "blend": "opaque",
      "depth": "back",
      "seed": 55,
      "kind": {
        "kind": "scorch_crater",
        "radius": 12.0,
        "ember_col": 21,
        "soot_col": 49,
        "cracks": 5,
        "ember_fade_end": 0.5
      }
    },
    {
      "id": "ghost_1",
      "label": "Afterimage",
      "traj_index": 0,
      "profile": {
        "radius": 24.0,
        "bulge_amp": 0.0,
        "offset_xy": [0.0, 0.0],
        "u_start": 0.0,
        "u_end": 1.0,
        "override_scale": null,
        "override_tilt": 0.0,
        "reverse_dir": false
      },
      "taper": { "type": "uniform", "w": 1.0 },
      "delay": 0.0,
      "lifetime": 0.8,
      "easing": "linear",
      "ramp": [20, 22],
      "blend": "opaque",
      "depth": "back",
      "seed": 91,
      "kind": {
        "kind": "actor_ghost",
        "time_offset": -0.05,
        "dash_offset_xy": [-10.0, 0.0],
        "tint_index": 19,
        "scanline_step": 2,
        "use_bayer": true
      }
    }
  ]
}"#;
    std::fs::write(&custom_recipe_path, custom_recipe_raw).unwrap();
    let custom_out = out_dir.join("mcp_vfx_features");
    send(&json!({
        "jsonrpc": "2.0",
        "id": 56,
        "method": "tools/call",
        "params": {
            "name": "dotforge_vfx_graph",
            "arguments": {
                "input": custom_recipe_path.to_string_lossy(),
                "out_dir": custom_out.to_string_lossy(),
                "palette": "jade",
                "split_layers": true
            }
        }
    }));
    let custom_res = recv();
    assert_eq!(custom_res["result"]["isError"], false, "{custom_res}");
    let custom_report: Value =
        serde_json::from_str(custom_res["result"]["content"][0]["text"].as_str().unwrap()).unwrap();
    assert_eq!(custom_report["passed"], true, "{custom_report}");
    assert_eq!(custom_report["id"], "mcp_vfx_features");
    assert_eq!(custom_report["gif_report"]["frame_count"], 14);
    assert!(custom_out.join("godot_export/mcp_vfx_features_back_sheet.png").exists());
    assert!(custom_out.join("godot_export/mcp_vfx_features_front_sheet.png").exists());

    // 6. Unknown method returns -32601
    send(&json!({
        "jsonrpc": "2.0",
        "id": 6,
        "method": "nonexistent/method"
    }));
    let unknown = recv();
    assert_eq!(unknown["error"]["code"], -32601);

    drop(stdin);
    let status = child.wait().unwrap();
    assert!(status.success());
    let _ = std::fs::remove_dir_all(&out_dir);
}
