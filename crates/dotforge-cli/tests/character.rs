use dotforge_core::quantize::RgbaImage;
use serde_json::{json, Value};
use std::{
    fs,
    io::Write,
    path::Path,
    process::{Command, Stdio},
};

fn cli() -> Command {
    let mut c = Command::new(env!("CARGO_BIN_EXE_dotforge"));
    c.current_dir(Path::new(env!("CARGO_MANIFEST_DIR")).join("../.."));
    c
}

#[test]
fn character_stdio_and_layer_roundtrip() {
    let out = std::env::temp_dir().join(format!("dotforge-character-{}", std::process::id()));
    let mut child = cli()
        .arg("mcp")
        .stdin(Stdio::piped())
        .stdout(Stdio::piped())
        .spawn()
        .unwrap();
    let mut tx = child.stdin.take().unwrap();
    writeln!(tx,"{}",json!({"jsonrpc":"2.0","method":"initialize","id":0,"params":{"protocolVersion":"2025-03-26","capabilities":{},"clientInfo":{"name":"test","version":"1"}}})).unwrap();
    writeln!(
        tx,
        "{}",
        json!({"jsonrpc":"2.0","method":"notifications/initialized"})
    )
    .unwrap();
    for (i, stage) in ["extract", "layers", "rig", "animate", "animate"]
        .iter()
        .enumerate()
    {
        let id = if i == 4 { "mio" } else { "lulu" };
        writeln!(tx,"{}",json!({"jsonrpc":"2.0","id":i+1,"method":"tools/call","params":{"name":format!("dotforge_character_{stage}"),"arguments":{"input":format!("scenes/characters/{id}.json"),"out_dir":out.join(id)}}})).unwrap();
    }
    drop(tx);
    let bytes = child.wait_with_output().unwrap();
    assert!(bytes.status.success());
    let messages: Vec<Value> = String::from_utf8(bytes.stdout)
        .unwrap()
        .lines()
        .map(|line| serde_json::from_str(line).unwrap())
        .collect();
    assert_eq!(messages.len(), 6);
    for (i, v) in messages.iter().enumerate().skip(1) {
        assert_eq!(v["id"], i);
        assert_eq!(v["result"]["isError"], false, "{v}");
    }
    for (id, clip, count) in [("lulu", "idle", 16), ("mio", "cast", 24)] {
        let dir = out.join(id).join(clip);
        let get = |file: &str| RgbaImage::load_png(&dir.join(file)).unwrap();
        let meta: Value =
            serde_json::from_slice(&fs::read(dir.join("frames.json")).unwrap()).unwrap();
        assert_eq!(meta["gif"]["passed"], true);
        assert_eq!(meta["frames"].as_array().unwrap().len(), count);
        let sheet = get("sheet.png");
        let base = get("../base.png");
        let src = RgbaImage::load_png(
            &Path::new(env!("CARGO_MANIFEST_DIR")).join(format!("../../docs/showcase/{id}.png")),
        )
        .unwrap();
        assert_eq!(base.pixels, src.pixels);
        let cols = meta["columns"].as_u64().unwrap() as u32;
        let layers: std::collections::HashMap<_, _> = meta["frames"][0]["order"]
            .as_array()
            .unwrap()
            .iter()
            .map(|name| {
                let n = name.as_str().unwrap();
                (n, get(&format!("part_{n}.png")))
            })
            .collect();
        for (i, f) in meta["frames"].as_array().unwrap().iter().enumerate() {
            let order: Vec<_> = f["order"]
                .as_array()
                .unwrap()
                .iter()
                .map(|n| &layers[n.as_str().unwrap()])
                .collect();
            for y in 0..base.height {
                for x in 0..base.width {
                    let u = x + i as u32 % cols * base.width;
                    let v = y + i as u32 / cols * base.height;
                    let top = order.iter().rev().map(|l| l.get(u, v)).find(|c| c.a != 0);
                    assert_eq!(top, Some(sheet.get(u, v)).filter(|c| c.a != 0));
                }
            }
        }
    }
    fs::remove_dir_all(out).unwrap();
}

#[test]
fn reject_broken_recipes() {
    let out = std::env::temp_dir().join(format!("dotforge-reject-{}", std::process::id()));
    fs::create_dir_all(&out).unwrap();
    let file = out.join("input.json");
    for (parts, tracks, reason) in [
        (
            json!([{"name":"body","parent":"body"}]),
            json!({}),
            "parent cycle",
        ),
        (
            json!([{"name":"body","fixed":true}]),
            json!({"body":[{"frame":0}]}),
            "fixed track",
        ),
        (
            json!([{"name":"body"}]),
            json!({"body":[{"frame":0,"offset":[200,0]}]}),
            "clipped",
        ),
        (
            json!([{"name":"body","rects":[[0,0,1,1]]}]),
            json!({}),
            "unassigned pixel",
        ),
    ] {
        fs::write(&file,json!({"source":"docs/showcase/lulu.png","parts":parts,"clips":{"test":{"frames":2,"tracks":tracks}}}).to_string()).unwrap();
        let result = cli()
            .args(["character", "animate"])
            .arg(&file)
            .arg("--out-dir")
            .arg(&out)
            .output()
            .unwrap();
        let err = String::from_utf8(result.stderr).unwrap();
        assert!(!result.status.success() && err.contains(reason), "{err}");
    }
    fs::remove_dir_all(out).unwrap();
}

#[test]
fn restore_upscaled_sprite_with_padding_and_pixel_edits() {
    let out = std::env::temp_dir().join(format!("dotforge-restore-{}", std::process::id()));
    let recipe = out.join("scaled.json");
    let run = |input: &Path| {
        let res = cli()
            .args(["character", "extract"])
            .arg(input)
            .arg("--out-dir")
            .arg(&out)
            .output()
            .unwrap();
        assert!(
            res.status.success(),
            "{}",
            String::from_utf8_lossy(&res.stderr)
        );
        RgbaImage::load_png(&out.join("base.png")).unwrap()
    };
    let original = run(Path::new("scenes/characters/lulu.json"));
    let mut r: Value =
        serde_json::from_str(include_str!("../../../scenes/characters/lulu.json")).unwrap();
    r["source"] = json!(out.join("base_2x.png"));
    r["cell"] = json!(2);
    r["padding"] = json!([2, 3, 1, 0]);
    r["edits"] = json!([[0, 0, 1]]);
    fs::write(&recipe, r.to_string()).unwrap();
    let restored = run(&recipe);
    assert_eq!((restored.width, restored.height), (99, 99));
    assert_eq!(restored.get(0, 0).a, 255);
    for y in 0..96 {
        for x in 0..96 {
            assert_eq!(original.get(x, y), restored.get(x + 2, y + 3));
        }
    }
    fs::remove_dir_all(out).unwrap();
}
