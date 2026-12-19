use dotforge_core::quantize::RgbaImage;
use serde_json::Value;
use std::{fs, path::Path};

fn main() -> Result<(), Box<dyn std::error::Error>> {
    let root = Path::new("scenes/cycles");
    let names: Vec<String> = std::env::args().skip(1).collect();
    if names.is_empty() {
        return Err("usage: layer_breakdown <cycle-name>...".into());
    }
    for name in names {
        let scene: Value =
            serde_json::from_slice(&fs::read(root.join(format!("{name}.cycle.json")))?)?;
        let c = &scene["characters"][0];
        let mut raw = RgbaImage::load_png(root.join(c["source"].as_str().unwrap()))?;
        raw.extract_chroma_key_exterior(
            c["chroma_key"]["max_oklab_dist"].as_f64().unwrap() as f32,
            c["chroma_key"]["despill_fringe"].as_bool().unwrap(),
        );
        fs::create_dir_all("output/layers")?;
        let file = fs::File::create(format!("output/layers/{name}-keyed.png"))?;
        let mut encoder = png::Encoder::new(file, raw.width, raw.height);
        encoder.set_color(png::ColorType::Rgba);
        encoder.write_header()?.write_image_data(
            &raw.pixels
                .iter()
                .flat_map(|p| [p.r, p.g, p.b, p.a])
                .collect::<Vec<_>>(),
        )?;
    }
    Ok(())
}
