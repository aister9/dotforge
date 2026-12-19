use std::{fs, process::Command};

#[test]
fn optional_finish_preserves_original_and_rejects_bad_indices() {
    let dir = std::env::temp_dir().join(format!("dotforge-finish-{}", std::process::id()));
    fs::create_dir_all(&dir).unwrap();
    let scene = dir.join("scene.json");
    let pass = dir.join("pass.json");
    let png = dir.join("image.png");
    fs::write(
        &scene,
        r#"{"width":16,"height":16,"palette":"pico8","max_colors":16,
        "post_ops":[{"op":"rect","x":2,"y":2,"w":12,"h":12,"color":3}]}"#,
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
        r#"[{"op":"cluster_shade","only_on":[3],"scale":[4,8],"ramp":[1,2]},
        {"op":"rim_light","only_on":[1,2],"against":[0],"direction":[0,-1],"color":7}]"#,
    )
    .unwrap();
    assert!(render(true).status.success());
    assert_ne!(before, fs::read(&png).unwrap());
    fs::write(
        &pass,
        r#"[{"op":"rim_light","only_on":[3],"against":[0],"direction":[0,-1],"color":16}]"#,
    )
    .unwrap();
    let invalid = render(true);
    assert!(!invalid.status.success());
    assert!(String::from_utf8_lossy(&invalid.stderr).contains("outside palette"));
    assert!(render(false).status.success());
    assert_eq!(before, fs::read(&png).unwrap());
    for file in [scene, pass, png] {
        fs::remove_file(file).unwrap();
    }
    fs::remove_dir(dir).unwrap();
}
