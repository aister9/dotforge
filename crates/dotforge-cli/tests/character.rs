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
fn pose_sheet_guides_variants_hold_and_interpolation() {
    use dotforge_core::{export::save_indexed_png, IndexedCanvas, Palette, Rgba8};
    let out = std::env::temp_dir().join(format!("dotforge-pose-{}", std::process::id()));
    fs::create_dir_all(&out).unwrap();
    let pal = Palette::new(
        "keys",
        vec![
            Rgba8::TRANSPARENT,
            Rgba8::rgb(255, 0, 0),
            Rgba8::rgb(0, 0, 255),
        ],
        3,
        Some(0),
    )
    .unwrap();
    let mut base = IndexedCanvas::new(16, 12, pal.clone(), 0).unwrap();
    let mut atlas = IndexedCanvas::new(32, 12, pal, 0).unwrap();
    for x in 2..8 {
        for y in 3..9 {
            base.set_pixel(x, y, 1);
            atlas.set_pixel(x, y, 1);
            atlas.set_pixel(x + 22, y, 2);
        }
    }
    save_indexed_png(&base, out.join("base.png")).unwrap();
    save_indexed_png(&atlas, out.join("atlas.png")).unwrap();
    let mut recipe = json!({"source":"base.png","palette":["#ff0000","#0000ff"],"parts":[{"name":"arm"},{"name":"coat"}],
     "pose_sheet":{"source":"atlas.png","grid":[2,1],"poses":{"rest":{"bones":{"arm":[[2,5]],"coat":[[7,5]]}},"right":{"cell":1}}},
     "clips":{"walk":{"frames":8,"columns":4,"pose_keys":[{"frame":0,"pose":"rest","switch":0.75},{"frame":4,"pose":"right","hold":true},{"frame":6,"pose":"rest","variants":{"arm":"right"}}]}}});
    let run = |r: &Value| {
        fs::write(out.join("r.json"), r.to_string()).unwrap();
        cli()
            .current_dir(&out)
            .args(["character", "animate", "r.json", "--out-dir", "test"])
            .output()
            .unwrap()
    };
    let result = run(&recipe);
    assert!(result.status.success(), "{result:?}");
    let doc: Value =
        serde_json::from_slice(&fs::read(out.join("test/walk/frames.json")).unwrap()).unwrap();
    let f = &doc["frames"];
    assert_eq!(f[2]["anchors"]["arm"], json!([5, 5]));
    assert_eq!(f[2]["drawings"]["arm"], "rest");
    assert_eq!(f[3]["drawings"]["arm"], "right");
    assert_eq!(f[5]["anchors"]["coat"], json!([13, 5]));
    assert_eq!(f[6]["drawings"], json!({"arm":"right","coat":"rest"}));
    let sheet = RgbaImage::load_png(&out.join("test/walk/sheet.png")).unwrap();
    assert_eq!(sheet.get(37, 5), Rgba8::rgb(255, 0, 0));
    assert_eq!(sheet.get(8, 17), Rgba8::rgb(0, 0, 255));
    // A color change must be reported without substituting the reference drawing.
    let before = fs::read(out.join("test/walk/sheet.png")).unwrap();
    let mut checked = recipe.clone();
    checked["parts"][0]["detail_checks"] =
        json!({"pin":{"colors":[1],"min_pct":100,"boxes":{"rest":[2,5,1,1]}}});
    let result = run(&checked);
    assert!(result.status.success(), "{result:?}");
    assert_eq!(before, fs::read(out.join("test/walk/sheet.png")).unwrap());
    let details: Value =
        serde_json::from_slice(&fs::read(out.join("test/walk/details.json")).unwrap()).unwrap();
    let frames = &details["frames"];
    assert_eq!(frames[0]["checks"][0]["visibility"]["visible"], 1);
    assert_eq!(frames[0]["review"], false);
    assert_eq!(frames[3]["checks"][0]["source_review"], true);
    assert_eq!(frames[6]["checks"][0]["pose"], "right");
    checked["parts"][0]["identity"] = json!("rest");
    assert!(!run(&checked).status.success());
    checked["parts"][0]["identity"] = Value::Null;
    checked["parts"][0]["detail_checks"]["pin"]["boxes"]["rest"] = json!([0, 0, 1, 1]);
    assert!(!run(&checked).status.success());
    checked["parts"][0]["detail_checks"]["pin"]["boxes"]["rest"] = json!([16, 5, 1, 1]);
    assert!(!run(&checked).status.success());
    let mut enhanced = recipe.clone();
    enhanced["parts"][0]["identity"] = json!("rest");
    enhanced["pose_sheet"]["extra_source"] = json!("atlas.png");
    enhanced["pose_sheet"]["poses"]["mid"] = json!({"cell":0,"extra":true,"offset":[3,0]});
    enhanced["clips"]["walk"]["auto_inbetweens"] = json!({"threshold":4,"candidates":["mid"]});
    let result = run(&enhanced);
    assert!(result.status.success(), "{result:?}");
    let report: Value =
        serde_json::from_slice(&fs::read(out.join("test/inbetweens.json")).unwrap()).unwrap();
    assert_eq!(report["walk"][0]["frame"], 2);
    assert_eq!(report["walk"][0]["peak_after"], 3.0);
    assert!(report["walk"][1]["inserted"].is_null());
    let image = RgbaImage::load_png(&out.join("test/walk/sheet.png")).unwrap();
    assert_eq!(image.get(8, 17), Rgba8::rgb(255, 0, 0));
    assert_eq!(image.get(13, 17), Rgba8::rgb(0, 0, 255));
    enhanced["parts"][0]["identity"] = json!("missing");
    assert!(!run(&enhanced).status.success());
    recipe["clips"]["walk"]["pose_keys"][0]["switch"] = json!(0);
    assert!(!run(&recipe).status.success());
    recipe["clips"]["walk"]["pose_keys"][0]["switch"] = json!(0.5);
    recipe["pose_sheet"]["poses"]["right"]["cell"] = json!(2);
    assert!(!run(&recipe).status.success());
    fs::remove_dir_all(out).unwrap();
}

#[test]
fn native_master_composes_and_recovers_a_fully_hidden_part() {
    use dotforge_core::{export::save_indexed_png, IndexedCanvas, Palette, Rgba8};
    let out = std::env::temp_dir().join(format!("dotforge-masters-{}", std::process::id()));
    fs::create_dir_all(&out).unwrap();
    let pal = Palette::new(
        "master",
        vec![
            Rgba8::TRANSPARENT,
            Rgba8::rgb(255, 0, 0),
            Rgba8::rgb(0, 0, 255),
        ],
        3,
        Some(0),
    )
    .unwrap();
    let mut c = IndexedCanvas::new(12, 12, pal, 0).unwrap();
    for x in 3..7 {
        for y in 3..7 {
            c.set_pixel(x, y, 1);
        }
    }
    save_indexed_png(&c, out.join("rear.png")).unwrap();
    for x in 2..9 {
        for y in 2..9 {
            c.set_pixel(x, y, 2);
        }
    }
    save_indexed_png(&c, out.join("front.png")).unwrap();
    let mut recipe = json!({"palette":["#ff0000","#0000ff"],"parts":[
        {"name":"rear","master":{"source":"rear.png"}},
        {"name":"front","master":{"source":"front.png"}}]});
    let run = |r: &Value| {
        fs::write(out.join("r.json"), r.to_string()).unwrap();
        cli()
            .current_dir(&out)
            .args(["character", "layers", "r.json", "--out-dir", "test"])
            .output()
            .unwrap()
    };
    let result = run(&recipe);
    assert!(result.status.success(), "{result:?}");
    let report = || {
        serde_json::from_slice::<Value>(&fs::read(out.join("test/silhouettes.json")).unwrap())
            .unwrap()
    };
    assert_eq!(report()["rear"]["master"]["copied"], 16);
    assert_eq!(
        report()["rear"]["master"]["after"]["contour_match_pct"],
        100.
    );
    recipe["source"] = json!("front.png");
    recipe["parts"][0]["master"]["check_only"] = json!(true);
    assert!(!run(&recipe).status.success());
    assert_eq!(report()["rear"]["master"]["after"]["area_loss_pct"], 100.);
    recipe["palette"] = json!(["#0000ff"]);
    assert!(String::from_utf8_lossy(&run(&recipe).stderr).contains("outside palette"));
    fs::remove_dir_all(out).unwrap();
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
        // The default examples animate a single rest drawing, even during the cast.
        for frame in meta["frames"].as_array().unwrap() {
            assert_eq!(frame["drawings"], json!({}));
            assert_eq!(frame["identities"], json!({}));
        }
        for file in ["poses.json", "inbetweens.json", "details.json"] {
            assert!(!out.join(id).join(file).exists());
        }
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

#[test]
fn cutout_recovery_lighting_and_limits() {
    let out = std::env::temp_dir().join(format!("dotforge-bc-{}", std::process::id()));
    fs::create_dir_all(&out).unwrap();
    let file = out.join("input.json");
    let run = |r: &Value| {
        fs::write(&file, r.to_string()).unwrap();
        cli()
            .args(["character", "animate"])
            .arg(&file)
            .arg("--out-dir")
            .arg(&out)
            .output()
            .unwrap()
    };
    use dotforge_core::{export::save_indexed_png, IndexedCanvas, Palette, Rgba8};
    let palette = Palette::new(
        "test",
        vec![Rgba8::TRANSPARENT, Rgba8::rgb(206, 137, 32)],
        4,
        Some(0),
    )
    .unwrap();
    let mut source = IndexedCanvas::new(28, 24, palette, 0).unwrap();
    for x in 7..18 {
        for y in 8..18 {
            source.set_pixel(x, y, 1);
        }
    }
    let png = out.join("test.png");
    save_indexed_png(&source, png.clone()).unwrap();
    let mut r = json!({
        "source":png,"layer_first":true,"layer_colors":true,
        "palette":["#301234","#ce8920","#fff099"],"edits":[],
        "parts":[{"name":"body"},{"name":"arm","parent":"body","pivot":[12,12],
         "source_polygons":[[[12,8],[18,8],[18,18],[12,18]]],"joint":{"radius":2}}],
        "clips":{"raise":{"frames":5,"scale":1,"max_gaps":0,
        "tracks":{"arm":[{"frame":0},{"frame":2,"offset":[2,0]},{"frame":4}]}}}
    });
    let rejected = run(&r);
    assert!(!rejected.status.success());
    assert!(
        String::from_utf8_lossy(&rejected.stderr).contains("pixel checks"),
        "{rejected:?}"
    );
    let report = || -> Value {
        serde_json::from_slice(&fs::read(out.join("raise/audit.json")).unwrap()).unwrap()
    };
    assert!(report()["summary"]["gaps"].as_u64().unwrap() > 0);
    r["parts"][1]["joint"]["overlap"] = json!(4);
    let ok = run(&r);
    assert!(ok.status.success(), "{ok:?}");
    assert_eq!(report()["summary"]["gaps"], 0);
    assert!(out.join("hidden_arm.png").is_file());
    let get = || {
        RgbaImage::load_png(&out.join("raise/sheet.png"))
            .unwrap()
            .pixels
    };
    let still = get();
    r["parts"][0]["silhouette"] = json!({"max_unbacked":0});
    let incomplete = run(&r);
    assert!(String::from_utf8_lossy(&incomplete.stderr).contains("independent part checks failed"));
    r["parts"][0]["silhouette"]["restore"] = json!(true);
    let restored = run(&r);
    assert!(restored.status.success(), "{restored:?}");
    let inspection: Value =
        serde_json::from_slice(&fs::read(out.join("silhouettes.json")).unwrap()).unwrap();
    assert!(inspection["body"]["added"].as_u64().unwrap() > 0);
    assert!(out.join("restored_body.png").is_file());
    assert_eq!(report()["frames"][0]["silhouette_visible"]["body"], 0);
    r["parts"][0]["silhouette"] = Value::Null;

    r["clips"]["raise"]["light"] = json!({"direction":[-1,-1],"ramps":[[1,2,3]],"flashes":[{"frame":2,"radius":18,"duration":1,"strength":3,"position":[12,12],"rim":3}]});
    let lit = run(&r);
    assert!(lit.status.success(), "{lit:?}");
    let bright = get();
    assert_ne!(still, bright);
    assert!(still.iter().zip(&bright).all(|(a, b)| a.a == b.a));
    assert_eq!(report()["frames"][0]["relit"], 0);
    assert!(report()["frames"][2]["relit"].as_u64().unwrap() > 0);
    r["parts"][1]["tones"] = json!([{"ramp":[1,2,3],"base":2,"travel":2}]);
    r["edits"] = json!([[14, 12, 1], [15, 12, 3]]);
    r["clips"]["raise"]["tracks"]["arm"][1]["angle"] = json!(45);
    r["clips"]["raise"]["max_gaps"] = json!(100);
    let moved = run(&r);
    assert!(moved.status.success(), "{moved:?}");
    assert_eq!(report()["frames"][0]["tone_moves"]["arm"], 0);
    assert!(report()["frames"][2]["tone_moves"]["arm"].as_u64().unwrap() > 0);
    for label in ["base", "shadow", "highlight"] {
        assert!(out.join(format!("tone_arm_{label}.png")).is_file());
    }
    r["parts"][1]["normal"] = json!({"radius":4,"strength":1.6});
    r["clips"]["raise"]["local_sheets"] = json!(true);
    let normal = run(&r);
    assert!(normal.status.success(), "{normal:?}");
    assert_eq!(report()["frames"][0]["tone_moves"]["arm"], 0);
    assert!(report()["frames"][2]["tone_moves"]["arm"].as_u64().unwrap() > 0);
    assert!(out.join("normal_arm.png").is_file());
    assert!(out.join("raise/local_arm.png").is_file());
    let no_shadow = get();
    r["clips"]["raise"]["shadows"] =
        json!([{"caster":"arm","receiver":"body","distance":3,"radius":3,"ao":4,"cast":1.5}]);
    r["clips"]["raise"]["order"] = json!({"1":["arm","body"],"2":["body","arm"]});
    let occluded = run(&r);
    assert!(occluded.status.success(), "{occluded:?}");
    let shaded = get();
    assert_ne!(shaded, no_shadow);
    assert!(shaded.iter().zip(&no_shadow).all(|(a, b)| a.a == b.a));
    assert_eq!(
        report()["frames"][0]["shadow_casters"]["body"],
        json!(["arm"])
    );
    assert_eq!(report()["frames"][1]["shadow_casters"]["body"], json!([]));
    r["clips"]["raise"]["shadows"][0]["caster"] = json!("body");
    assert!(!run(&r).status.success());
    r["clips"]["raise"]["shadows"] = json!([]);
    r["parts"][1]["normal"]["radius"] = json!(0);
    assert!(!run(&r).status.success());
    r["parts"][1]["normal"] = Value::Null;
    r["parts"][1]["tones"][0]["base"] = json!(3);
    assert!(!run(&r).status.success());
    r["parts"][1]["tones"] = json!([]);
    r["clips"]["raise"]["light"]["ramps"] = json!([[1, 2], [2, 3]]);
    assert!(!run(&r).status.success());
    r["parts"][1]["joint"]["patch"] = json!({"source":"docs/showcase/mio.png","crop":[0,0,999,99]});
    assert!(String::from_utf8_lossy(&run(&r).stderr).contains("patch crop"));
    fs::remove_dir_all(out).unwrap();
}
