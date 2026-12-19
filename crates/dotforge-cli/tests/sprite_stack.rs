use std::{fs, process::Command};
#[test]
fn animated_layers_follow_timeline_and_include_post_effects() {
    let root = std::env::temp_dir().join(format!("dotforge-stack-{}", std::process::id()));
    fs::create_dir_all(&root).unwrap();
    let input = root.join("scene.json");
    let png = root.join("result.png");
    fs::write(
        &input,
        r#"{"width":4,"height":3,"palette":"pico8","max_colors":16,
"layers":[{"name":"spark","transparent_index":0,"offset_x":1,
"ops":[{"op":"sprite","x":0,"y":1,"inks":{"x":2},"frames":[["x."],[".x"]]}]}],
"post_ops":[{"op":"pixel","x":3,"y":2,"color":4}],"animation":{"frames":2}}"#,
    )
    .unwrap();
    let res = Command::new(env!("CARGO_BIN_EXE_dotforge"))
        .arg("render")
        .arg(&input)
        .arg("-o")
        .arg(&png)
        .arg("--layers-dir")
        .arg(&root)
        .arg("--layer-frames")
        .output()
        .unwrap();
    assert!(
        res.status.success(),
        "{}",
        String::from_utf8_lossy(&res.stderr)
    );
    let next = root.join("frame_0001");
    assert_ne!(
        fs::read(root.join("001.png")).unwrap(),
        fs::read(next.join("001.png")).unwrap()
    );
    for (frame, dir) in [&root, &next].into_iter().enumerate() {
        let path = dir.join("layers.json");
        let v: serde_json::Value = serde_json::from_slice(&fs::read(&path).unwrap()).unwrap();
        assert_eq!(v["frame"], frame);
        assert_eq!(v["bottom_to_top"][1]["name"], "spark");
        for idx in 0..3 {
            fs::remove_file(dir.join(format!("{idx:03}.png"))).unwrap();
        }
        fs::remove_file(path).unwrap();
    }
    fs::remove_file(input).unwrap();
    fs::remove_file(png).unwrap();
    fs::remove_dir(next).unwrap();
    fs::remove_dir(root).unwrap();
}
