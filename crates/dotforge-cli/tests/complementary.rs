use std::{fs, process::Command};

#[test]
fn complementary_ops_render_and_reject_invalid_indices() {
    let dir = std::env::temp_dir().join(format!("dotforge-complement-{}", std::process::id()));
    fs::create_dir_all(&dir).unwrap();
    let scene = dir.join("scene.json");
    let png = dir.join("out.png");
    let pass = dir.join("pass.json");

    fs::write(
        &scene,
        r#"{
            "width": 64,
            "height": 32,
            "palette": "endesga32",
            "max_colors": 32,
            "bg_index": 25,
            "ops": [
                {"op": "circle", "cx": 16, "cy": 16, "r": 10, "color": 10},
                {"op": "circle", "cx": 48, "cy": 16, "r": 8, "color": 19}
            ]
        }"#,
    )
    .unwrap();

    let render = |extra: bool| {
        let mut cmd = Command::new(env!("CARGO_BIN_EXE_dotforge"));
        cmd.arg("render").arg(&scene).arg("-o").arg(&png);
        if extra {
            cmd.arg("--post-ops").arg(&pass);
        }
        cmd.output().unwrap()
    };

    assert!(render(false).status.success());
    let before = fs::read(&png).unwrap();

    fs::write(
        &pass,
        r#"[
            {"op": "complementary_shade", "only_on": [10], "mode": "directional", "rim_strength": 0.9, "region": [0, 0, 32, 32]},
            {"op": "complementary_dither", "mode": "mix", "color_a": 9, "dir": "horizontal", "region": [0, 0, 12, 8]},
            {"op": "color_vibration", "mode": "chromostereopsis", "only_on": [19], "against": [25], "divider_color": 25, "region": [32, 0, 32, 32]},
            {"op": "chromatic_aberration", "offset_a": [-2, 0], "region": [32, 0, 32, 32]}
        ]"#,
    )
    .unwrap();
    let ok = render(true);
    assert!(
        ok.status.success(),
        "stderr: {}",
        String::from_utf8_lossy(&ok.stderr)
    );
    assert_ne!(before, fs::read(&png).unwrap());

    fs::write(
        &pass,
        r#"[{"op": "complementary_dither", "mode": "mix", "color_a": 99}]"#,
    )
    .unwrap();
    let bad = render(true);
    assert!(!bad.status.success());
    assert!(String::from_utf8_lossy(&bad.stderr).contains("outside palette"));

    for file in [scene, pass, png] {
        fs::remove_file(file).unwrap();
    }
    fs::remove_dir(dir).unwrap();
}
