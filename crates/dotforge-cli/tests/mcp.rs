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
    assert_eq!(tools.len(), 11);
    assert!(tools.iter().any(|t| t["name"] == "dotforge_render"));
    assert!(tools.iter().any(|t| t["name"] == "dotforge_validate"));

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
