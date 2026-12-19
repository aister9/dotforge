use dotforge_core::quantize::RgbaImage;
use serde_json::Value;
use std::{fs, path::Path};

fn main() -> Result<(), Box<dyn std::error::Error>> {
    let root = Path::new("scenes/cycles");
    let names: Vec<String> = std::env::args().skip(1).collect();
    if names.is_empty() {
        return Err("usage: audit_sources <cycle-name>...".into());
    }
    for name in names {
        let scene: Value =
            serde_json::from_slice(&fs::read(root.join(format!("{name}.cycle.json")))?)?;
        let bg = &scene["background"];
        let c = &scene["characters"][0];
        let mut image = RgbaImage::load_png(root.join(bg["source"].as_str().unwrap()))?
            .crop_to_aspect(320, 180, bg["vertical_bias"].as_f64().unwrap() as f32)
            .downsample_pixel_crisp(1920, 1080, false);
        let mut raw = RgbaImage::load_png(root.join(c["source"].as_str().unwrap()))?;
        raw.extract_chroma_key_exterior(
            c["chroma_key"]["max_oklab_dist"].as_f64().unwrap() as f32,
            true,
        );
        let n = |key: &str| c[key].as_u64().unwrap() as u32;
        let w = n("target_width");
        let h = n("target_height");
        let sprite = raw
            .trim_transparent()
            .downsample_pixel_crisp(w * 6, h * 6, false);
        for y in 0..sprite.height {
            for x in 0..sprite.width {
                let p = sprite.get(x, y);
                if p.a >= 128 {
                    image.set(
                        (n("anchor_x") - w / 2) * 6 + x,
                        (n("anchor_y") - h) * 6 + y,
                        p,
                    );
                }
            }
        }
        let file = fs::File::create(format!("output/cycles/{name}/qc/source-composite.png"))?;
        let mut encoder = png::Encoder::new(file, image.width, image.height);
        encoder.set_color(png::ColorType::Rgb);
        encoder.write_header()?.write_image_data(
            &image
                .pixels
                .iter()
                .flat_map(|p| [p.r, p.g, p.b])
                .collect::<Vec<_>>(),
        )?;
    }
    Ok(())
}
