//! Convert RGB(A) artwork to a native sprite grid. Emit one existing texel
//! per cell, ranked by luminance to reject isolated specks without blending.
use dotforge_core::{Palette, Rgba8};
use std::{env, fs::File, io::BufReader};
fn main() -> Result<(), Box<dyn std::error::Error>> {
    let args: Vec<_> = env::args().collect();
    if args.len() != 5 {
        return Err("usage: sprite_grid INPUT.png WIDTH HEIGHT PALETTE.txt".into());
    }
    let w: usize = args[2].parse()?;
    let h: usize = args[3].parse()?;
    if w == 0 || h == 0 {
        return Err("grid must have positive size".into());
    }
    let inks = b"0123456789ABCDEFGHIJKLMNOPQRSTUVWXYZabcdefghijklmnopqrstuvwxyz-_";
    let colors = std::fs::read_to_string(&args[4])?
        .split_whitespace()
        .map(Rgba8::from_hex)
        .collect::<Result<Vec<_>, _>>()?;
    let pal = Palette::new("sprite", colors, inks.len(), None)?;
    let mut decoder = png::Decoder::new(BufReader::new(File::open(&args[1])?));
    decoder.set_transformations(png::Transformations::EXPAND | png::Transformations::STRIP_16);
    let mut reader = decoder.read_info()?;
    let mut buf = vec![0; reader.output_buffer_size()];
    let info = reader.next_frame(&mut buf)?;
    let stride = match info.color_type {
        png::ColorType::Rgba => 4,
        png::ColorType::Rgb => 3,
        _ => return Err("expected RGB or RGBA".into()),
    };
    let (sw, sh) = (info.width as usize, info.height as usize);
    for y in 0..h {
        let mut row = String::new();
        for x in 0..w {
            let mut samples = [Rgba8::TRANSPARENT; 9];
            for (i, c) in samples.iter_mut().enumerate() {
                let sx = (x * 6 + 1 + i % 3 * 2) * sw / (6 * w);
                let sy = (y * 6 + 1 + i / 3 * 2) * sh / (6 * h);
                let at = (sy * sw + sx) * stride;
                *c = Rgba8::rgba(
                    buf[at],
                    buf[at + 1],
                    buf[at + 2],
                    if stride == 4 { buf[at + 3] } else { 255 },
                );
            }
            samples.sort_unstable_by_key(|c| {
                (c.a >= 128, 3 * c.r as u16 + 6 * c.g as u16 + c.b as u16)
            });
            let color = samples[4];
            row.push(if color.a < 128 {
                '.'
            } else {
                inks[pal.nearest_opaque(color) as usize] as char
            });
        }
        println!("{row}");
    }
    Ok(())
}
