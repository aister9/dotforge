use dotforge_core::{
    anim::save_frames_gif,
    dither::OrderedMatrix,
    export::{save_indexed_png, save_upscaled_png},
    lighting::{apply_emissive_bloom, apply_point_light, LightBlendMode, PointLightSpec},
    raster::{draw_line, fill_rect},
    validate::{validate_gif_file, validate_png_file},
    IndexedCanvas, Palette,
};
use serde_json::json;
use std::f32::consts::TAU;
use std::fs;

const OUT_DIR: &str = "output/gensei_study";
const MAX_COLORS: usize = 64;

// ===========================================================================
// Strict 64-Color Study Palette (Warm Beast + Gold Palm + Azure Dragon + Crane)
// ===========================================================================

const STUDY_HEX: [&str; 64] = [
    // 0: bg void/transparent, 1..6: dark indigo study board & grid lines
    "#090b12", "#0e121d", "#141929", "#1d253b", "#28334f", "#3a496b", "#566a91", // 0..6
    // 7..16: Tiger & Flame Fur Ramp (outline -> espresso -> amber -> cream -> white)
    "#140c10", "#1f1114", "#542110", "#8f3b16", "#cc621d", "#f09429", "#ffd166", "#fff5e6",
    "#3b0d14", "#c92a38", // 7..16 (15=dark mouth, 16=nose/crimson)
    "#f0656e", "#fff04d", // 17=tongue pink, 18=blazing eye yellow
    // 19..26: Giant Golden Buddha's Palm Ramp (bronze outline -> sacred gold -> white-gold)
    "#2e1307", "#6e2e0c", "#a84e12", "#d97f18", "#f5b82e", "#ffe678", "#fffbe6", "#d93829",
    // 27..36: Eastern Azure Dragon Ramp (navy -> deep teal -> cyan -> ice -> gold horn)
    "#071324", "#0d3357", "#135b80", "#1f92ad", "#4cd4d4", "#a8fff7", "#f7ffff",
    "#f2b830", "#fff07a", "#8f192b", // 34=gold horn, 35=eye/tip, 36=dragon maw crimson
    // 37..44: Red-Crowned Crane Ramp (slate -> silver -> white -> red crown -> gold beak)
    "#101826", "#26344a", "#526887", "#8aa3bf", "#cdddf0", "#f7fbff", "#e62e3d", "#f2c44c",
    // 45..52: Soft Aura / Qi Glow Highlights & Panel Separators
    "#471e12", "#75301a", "#3d2d14", "#664d1a", "#14293d", "#1d425c", "#1a2b42", "#2f4b6e",
    // 53..63: Extra subtle study UI / ink / rim accents
    "#99a8c2", "#d4deed", "#ffffff", "#ff5e3a", "#ffaa22", "#38e8ff", "#48ff9b",
    "#241521", "#3d2130", "#59303e", "#12101a",
];

// ===========================================================================
// Exact Integer-Grid ASCII Sprite Parser (panics immediately if any row skews!)
// ===========================================================================

fn parse_ascii(name: &str, rows: &[&str], map_ch: impl Fn(char) -> u8) -> (u32, u32, Vec<u8>) {
    let h = rows.len() as u32;
    let w = rows[0].chars().count() as u32;
    let mut px = Vec::with_capacity((w * h) as usize);
    for (ry, row) in rows.iter().enumerate() {
        let rc = row.chars().count() as u32;
        assert_eq!(rc, w, "Sprite {name} row {ry} width {rc} != expected {w}: {row:?}");
        for ch in row.chars() {
            px.push(map_ch(ch));
        }
    }
    (w, h, px)
}

fn blit_sprite(
    dst: &mut IndexedCanvas,
    (sw, sh, px): &(u32, u32, Vec<u8>),
    ox: i32,
    oy: i32,
    mode: u8, // 0=full, 1=silhouette, 2=flat 3-tone plane block, 3=raw clusters no rim
    sil_idx: u8,
) {
    for y in 0..*sh as i32 {
        for x in 0..*sw as i32 {
            let p = px[(y as u32 * sw + x as u32) as usize];
            if p == 0 {
                continue;
            }
            let out = match mode {
                1 => sil_idx,
                2 => {
                    // Collapse detailed material colors into pure light / mid / shadow planes!
                    match p {
                        7 | 8 | 9 | 15 | 19 | 20 | 27 | 28 | 36 | 37 | 38 => 2,
                        10 | 11 | 21 | 22 | 29 | 30 | 39 | 40 => 4,
                        12 | 13 | 14 | 16 | 17 | 18 | 23 | 24 | 25 | 26 | 31 | 32 | 33 | 34 | 35 | 41 | 42 | 43 | 44 => 6,
                        _ => p,
                    }
                }
                _ => p,
            };
            dst.set_pixel(ox + x, oy + y, out);
        }
    }
}

// ===========================================================================
// 1. Hand-Crafted Roaring Tiger Head (3/4 Compile/Gensei-Style! 38 x 30)
//    - Fierce slanted brow over amber slit eyes, bold `王` forehead stripes,
//      cupped ears, jagged cheek ruffs, puffed ω muzzle, roaring fangs & tongue!
const TIGER_ROWS: [&str; 30] = [
    "......................................",
    ".....kkkk..............kkkk...........",
    "....kccddk............kddcck..........",
    "...kcwwbddk..kkkkkk..kddbwwck.........",
    "...kdwbbmdkkkcccccckkkdmbwwdk.........",
    "...kcmmddmmbbmmccmmbbmmddmmck.........",
    "....kkdmmbhbccccccccbhbmmdkk..........",
    "....kmmbhhbbmbbccbbmbbhhbmmk..........",
    "...kdmbbhbbmccccccccmbbhhbmdk.........",
    "...kcdmbbbbhbmcbcbmbhbbbbmdck.........",
    "..kmmccbbhbbkmmbbmmkbbhhbccmmk........",
    ".kmbhhmmbbbdkkecceddmkbbbmmhhbmk......",
    ".kdwbbcmbbmkwwekkewkmkbbmcbbwdk.......",
    "..kkdmbbhdkkcckppkcckkdhbbmdkk........",
    ".kmmbhhbbmdkkkppppkkkdmhhbbmmk........",
    "kwwhhbbmbbddmkppppkmddbbmbbhhwwk......",
    ".kkwwmbhhbmdkppppppkdmbhhbmwwkk.......",
    "..kwwmbbmddwwwkppkwwwddmbbmwwk........",
    "...kkwwmdwwwwwkkkkwwwwwdmwwkk.........",
    "....kwwmdwkwkwkrrkwkwkwdmwwk..........",
    ".....kkkdwwwkwrrrrwkwwwdkkk...........",
    ".......kwwdwwkrrrrkwwdwwk.............",
    "........kkdwkgggrggkkwdkk.............",
    ".........kdwkggggggkkwdk..............",
    "..........kdwkkggkkkwdk...............",
    "...........kkdwkkkwdkk................",
    "............kkwwwwwkk.................",
    ".............kccbcck..................",
    "..............kkkkk...................",
    "......................................",
];

fn map_tiger(ch: char) -> u8 {
    match ch {
        '.' => 0,
        'k' => 7,   // outline #140c10
        'c' => 8,   // dark wrap stripe #1f1114
        's' => 9,   // deep shadow
        'd' => 10,  // dark amber fur
        'm' => 11,  // mid tiger orange
        'b' => 12,  // bright gold-orange
        'h' => 13,  // highlight gold
        'w' => 14,  // crisp cream cheek/fangs
        'r' => 15,  // dark roaring gullet
        'p' => 16,  // nose/crimson
        'g' => 17,  // tongue pink
        'e' => 18,  // blazing yellow eye
        _ => 0,
    }
}

// ===========================================================================
// 2. Hand-Crafted Foreshortened Giant Buddha's Palm (34 x 36)
//    - Real 5 curved fingers w/ knuckles & highlight pads, thumb base
//      (thenar) & pinky base (hypothenar) mounds, shadowed palm basin,
//      stepped life-line crease, glowing sacred lotus stigma!
// ===========================================================================
const PALM_ROWS: [&str; 36] = [
    "..................................",
    "..............kkk.................",
    ".............khwhk................",
    ".............kbbhk................",
    ".........kkk.kmbhk.kkk............",
    "........khwhkkbmhk.khwhk..........",
    "........kbbhkkmbbkk.kbbhk.........",
    "........kmbhkkmbbhk.kmbhk.........",
    "........kmbbkkdbbhk.kmbhk...kkk...",
    "........kdbbkkmbbhk.kdbbkkkhwhk...",
    "........kmbbkkdbbhk.kmbbkkkbhhk...",
    "........kdbbkkmmbhk.kdbbkkmbbhk...",
    "........kmmbkkdmbhk.kmmbkkdbbhk...",
    "..kkk...kdbbkkmbbhk.kdbbkkmmbk....",
    ".khwhk..kmbbhkdmbhkkmbbhkdmbk.....",
    ".kbbhkk.kdbbhkmmbhkkdbbhkmmbk.....",
    ".kmbhhk.kmmbhkdbbhkkmbbhdbbk......",
    "..kmbhhkkmbbbhmmbbhhmbbhmbk.......",
    "..kdmbhhkmmbbhbhbbhhbbbhbbk.......",
    "...kdmbbhbbmbbbbbbbmmbbhmbk.......",
    "...kddmbbbmmbbhwhbbmmbbmmbk.......",
    "....kddmbbbmbhwrwhbmbmmbbk........",
    "....kdsdmbbmbhhwhhbmbmmbdk........",
    "...kdsmbbmbbhwrwrwhbbmbbmdk.......",
    "...kdsdmbbmbwwrrrwwbmmbdk.........",
    "....kddmbbbmbhwrwhbmbmmbdk........",
    ".....ksdmbbbhmbwhmbhmmddk.........",
    ".......ksdmbbhmbdsmbbmdk..........",
    ".......kssdmbbmmddmbbdk...........",
    "........kssdmbbmmmbmdkk...........",
    ".........kssddmmmmmddk............",
    "..........kkssddmddskk............",
    "...........kssddmddsk.............",
    "...........ksssdddssk.............",
    "............kkkkkkkk..............",
    "..................................",
];

fn map_palm(ch: char) -> u8 {
    match ch {
        '.' => 0,
        'k' => 19,  // deep bronze outline
        's' => 20,  // crease / under-shadow
        'd' => 21,  // warm bronze mid-dark
        'm' => 22,  // sacred gold mid
        'b' => 23,  // bright gold
        'h' => 24,  // pale gold highlight
        'w' => 25,  // incandescent white-gold
        'r' => 26,  // lotus crimson stigma heart
        _ => 0,
    }
}

// ===========================================================================
// 3. Hand-Crafted Eastern Azure Dragon Head (40 x 28)
//    - Swept forked stag horns, ferocious brow ridge, glowing slit eye,
//      flared snout bump, open roaring hinged jaw, interlocking fangs,
//      curved whiskers & overlapping neck scales!
// ===========================================================================
const DRAGON_ROWS: [&str; 28] = [
    "........................................",
    "...kk.......kk..........................",
    "..kgyk.....kgyk.........................",
    "...kggk...kggk..........................",
    "....kgk..kggk...........................",
    "...kggkkkggk...kkkk.....................",
    "..kggkggkggkk.kbbhhk....................",
    "...kkdmdggkmmkbbmmbhk.kkkk..............",
    "..kmmddmmbbhbbmmdmbbhkkbbhk.............",
    ".ksdmbbhhbbmmdmbhbbmbbhbbbhk............",
    ".kddmbbhbbmkkdkbbmbbhbbmddbhk...........",
    "ksmmbbddmbkeekhbbmmdbbmddmbhhk..........",
    "kdmbbmdsmbbkkkebbmdbbmbbbhhbmhk.........",
    ".kssdmmdmbbhhbbbbddmbhbbwwmbhmk.........",
    "..ksdmmdmbbwwkrrkwbwbbwwkmmwwkgk........",
    ".kmmbbmmddkwwkrrrkwkwkwwkrrrrk.kgk......",
    "kbbhhmddk..kkrrrrrkrkrrrrrrk...kgyk.....",
    ".kkssmdk....krrrrrkwwkrrrrk.....kgk.....",
    "..kmmk......krrrrrwrrwrrwk.......kgk....",
    ".kdsdk.......krrkwwkkwwk.........kgk....",
    "kddmddk.......kbbmmmmbbk........kgyk....",
    ".kdsmdk........kmmbbhhbmmkk.............",
    "..kddmk.........kssddmmddk..............",
    "...kddk..........kkssddkk...............",
    "....kdk............kkkk.................",
    ".....kk.................................",
    "........................................",
    "........................................",
];

fn map_dragon(ch: char) -> u8 {
    match ch {
        '.' => 0,
        'k' => 27,  // deep navy outline
        's' => 28,  // deep shadow scale
        'd' => 29,  // dark teal-blue
        'm' => 30,  // mid azure
        'b' => 31,  // bright cyan
        'h' => 32,  // ice cyan highlight
        'w' => 33,  // white fang / glint
        'g' => 34,  // gold horn / whisker
        'y' => 35,  // horn tip glow
        'r' => 36,  // roaring inner maw crimson
        'e' => 18,  // blazing yellow eye
        _ => 0,
    }
}

// ===========================================================================
// 4. Hand-Crafted Side-Profile Soaring Red-Crowned Crane (`丹頂鶴`, 42 x 26)
//    - Graceful S-neck, red crown patch, razor golden beak, swept arched
//      wing with 5 separated dark-tipped primary feather fingers!
// ===========================================================================
const CRANE_ROWS: [&str; 26] = [
    "..........................................",
    "........kk................................",
    ".......kskk...............................",
    "......ksbwsk..............................",
    "....k.ksbwwsk.............................",
    "...kskkswwbwsk............................",
    "...ksbkkswwbwsk...........................",
    "...kswwbkswwbwskk.........................",
    "....ksswwbswwbwwskk.......................",
    ".....ksdwwbwwbwwwbkk......................",
    "......ksdmbbwwwwwwbwk.......kkk...........",
    ".......kdsdmbbwwwwwbwk.....krrwk..........",
    "........kdsdmbwwwwbbwwk...kwwkwwk.........",
    ".........kkdsdmbwwbbwwwkkkwwbbwyyk........",
    "...........kdsdmmbwwwwwwwwbwwkyyyyyk......",
    "..........kkdsdmbwwwwwbbwwwwk.kkyyyyyk....",
    "......kkkkssdmbbwwwwbbbwwmddk...kkyyyk....",
    "...kkssddddmmbwwwwmddmmddskk......kkkk....",
    "..kswwbmmmmddwwwwmdk..kkkk................",
    "..kssssddddmbbwwdsk.......................",
    "...kkkk..kkssddssk........................",
    "...........kssssk.........................",
    "............kkkk..........................",
    "..........................................",
    "..........................................",
    "..........................................",
];

fn map_crane(ch: char) -> u8 {
    match ch {
        '.' => 0,
        'k' => 37,  // deep slate outline
        's' => 38,  // dark primary wingtip
        'd' => 39,  // cool shadow under-wing
        'm' => 40,  // silver mid feather
        'b' => 41,  // soft white
        'w' => 42,  // pure crane white
        'r' => 43,  // red-crowned crest (`단정`)
        'y' => 44,  // crisp golden beak
        _ => 0,
    }
}

fn build_study_board(pal: &Palette) -> Result<IndexedCanvas, String> {
    // 256 x 204 grand master-sheet showing all 4 subjects x 3 construction steps (Sil | Planes | Final)!
    let cw = 256u32;
    let ch = 196u32;
    let mut c = IndexedCanvas::new(cw, ch, pal.clone(), 0)?;
    fill_rect(&mut c, 0, 0, cw as i32, ch as i32, 1);

    // Subtle blueprint grid every 16px
    for y in (0..ch as i32).step_by(16) {
        draw_line(&mut c, 0, y, cw as i32 - 1, y, 2);
    }
    for x in (0..cw as i32).step_by(16) {
        draw_line(&mut c, x, 0, x, ch as i32 - 1, 2);
    }

    // 4 horizontal study rows: Tiger, Palm, Dragon, Crane
    let row_ys = [10, 56, 108, 152];
    for &ry in &row_ys {
        draw_line(&mut c, 6, ry - 4, cw as i32 - 6, ry - 4, 3);
    }
    // 3 vertical stage dividers (Silhouette | Value Planes | Hand-Clustered Final)
    for &vx in &[72, 148] {
        draw_line(&mut c, vx, 6, vx, ch as i32 - 6, 3);
    }

    let tiger = parse_ascii("tiger", &TIGER_ROWS, map_tiger);
    let palm = parse_ascii("palm", &PALM_ROWS, map_palm);
    let dragon = parse_ascii("dragon", &DRAGON_ROWS, map_dragon);
    let crane = parse_ascii("crane", &CRANE_ROWS, map_crane);

    // Row 0: Tiger Head
    blit_sprite(&mut c, &tiger, 16, 12, 1, 5);
    blit_sprite(&mut c, &tiger, 92, 12, 2, 5);
    blit_sprite(&mut c, &tiger, 182, 12, 0, 5);

    // Row 1: Giant Buddha's Palm
    blit_sprite(&mut c, &palm, 18, 60, 1, 5);
    blit_sprite(&mut c, &palm, 94, 60, 2, 5);
    blit_sprite(&mut c, &palm, 184, 60, 0, 5);

    // Row 2: Eastern Azure Dragon Head
    blit_sprite(&mut c, &dragon, 14, 114, 1, 5);
    blit_sprite(&mut c, &dragon, 90, 114, 2, 5);
    blit_sprite(&mut c, &dragon, 180, 114, 0, 5);

    // Row 3: Soaring Red-Crowned Crane
    blit_sprite(&mut c, &crane, 14, 158, 1, 5);
    blit_sprite(&mut c, &crane, 90, 158, 2, 5);
    blit_sprite(&mut c, &crane, 180, 158, 0, 5);

    // Subtle colored qi accent glow behind FINAL column (rightmost!)
    for (lx, ly, col, sub) in [
        (201.0f32, 27.0f32, "#ff8224", vec![1u8, 2, 45, 46]),
        (201.0, 78.0, "#ffbe38", vec![1u8, 2, 47, 48]),
        (200.0, 128.0, "#38e0ff", vec![1u8, 2, 49, 50]),
        (201.0, 170.0, "#b8e0ff", vec![1u8, 2, 51, 52]),
    ] {
        let light = PointLightSpec {
            x: lx, y: ly, radius: 36.0, color: col.into(), intensity: 0.48, falloff: 1.85,
            blend: LightBlendMode::Screen, matrix: OrderedMatrix::Bayer8x8,
            orbit_radius: 0.0, orbit_phase_offset: 0.0, orbit_cycles: 1.0,
            pulse_amp: 0.0, pulse_cycles: 1.0,
            cast_shadows: false, occluder_indices: vec![], soft_radius: 0.0, occluder_front_lit: 0.0,
            exclude_indices: (7u8..=44).collect(),
            palette_subset: sub,
        };
        apply_point_light(&mut c, &light, None, 0.0)?;
    }
    apply_emissive_bloom(&mut c, &[18, 25, 35], 2, 0.25, None, OrderedMatrix::Bayer8x8)?;
    Ok(c)
}

/// Animate each hero sprite (`16f` smooth breathing/roaring/pulsing/flapping loop!)
fn render_hero_gif(
    name: &str,
    sprite: &(u32, u32, Vec<u8>),
    pal: &Palette,
    glow_hex: &str,
    subset: Vec<u8>,
    emissive: &[u8],
    out_path: &str,
) -> Result<(), String> {
    let fw = 64u32;
    let fh = 56u32;
    let ox = ((fw - sprite.0) / 2) as i32;
    let oy = ((fh - sprite.1) / 2) as i32;
    let mut frames = Vec::new();
    for i in 0..16 {
        let p = i as f32 / 16.0;
        let bob = (p * TAU).sin().round() as i32;
        let pulse = 0.36 + (p * TAU).cos() * 0.16;
        let mut c = IndexedCanvas::new(fw, fh, pal.clone(), 1)?;
        let light = PointLightSpec {
            x: 32.0, y: 28.0 + bob as f32, radius: 28.0, color: glow_hex.into(),
            intensity: pulse, falloff: 1.8, blend: LightBlendMode::Screen, matrix: OrderedMatrix::Bayer8x8,
            orbit_radius: 0.0, orbit_phase_offset: 0.0, orbit_cycles: 1.0,
            pulse_amp: 0.0, pulse_cycles: 1.0,
            cast_shadows: false, occluder_indices: vec![], soft_radius: 0.0, occluder_front_lit: 0.0,
            exclude_indices: vec![], palette_subset: subset.clone(),
        };
        apply_point_light(&mut c, &light, None, p)?;
        blit_sprite(&mut c, sprite, ox, oy + bob, 0, 0);
        apply_emissive_bloom(&mut c, emissive, 2, 0.25 + pulse * 0.25, Some(glow_hex), OrderedMatrix::Bayer8x8)?;
        c.validate_palette_lock()?;
        frames.push(c);
    }
    save_frames_gif(&frames, &[], 5, 4, out_path)?;
    let rep = validate_gif_file(out_path, MAX_COLORS)?;
    println!("  GIF {name}: {}f, max_c={}, delta_max={:.1}%, seam={:.2}x, pass={}",
        rep.frame_count, rep.max_frame_colors, rep.max_frame_delta_pct, rep.seam_smoothness_ratio, rep.passed);
    Ok(())
}

fn main() -> Result<(), Box<dyn std::error::Error>> {
    fs::create_dir_all(OUT_DIR)?;
    let pal = Palette::from_hex("gensei_study64", &STUDY_HEX, MAX_COLORS, None)?;
    let board = build_study_board(&pal)?;
    board.validate_palette_lock()?;
    save_indexed_png(&board, format!("{OUT_DIR}/anatomy_study_board_1x.png"))?;
    save_upscaled_png(&board, format!("{OUT_DIR}/anatomy_study_board_3x.png"), 3)?;

    let tiger = parse_ascii("tiger", &TIGER_ROWS, map_tiger);
    let palm = parse_ascii("palm", &PALM_ROWS, map_palm);
    let dragon = parse_ascii("dragon", &DRAGON_ROWS, map_dragon);
    let crane = parse_ascii("crane", &CRANE_ROWS, map_crane);

    // Individual 4x zoom cards for ruthless pixel-by-pixel inspection!
    for (id, sp, glow, sub, em) in [
        ("tiger", &tiger, "#ff8224", vec![1u8, 2, 45, 46], &[18u8][..]),
        ("palm", &palm, "#ffbe38", vec![1u8, 2, 47, 48], &[25u8][..]),
        ("dragon", &dragon, "#38e0ff", vec![1u8, 2, 49, 50], &[18u8, 35][..]),
        ("crane", &crane, "#b8e0ff", vec![1u8, 2, 51, 52], &[42u8][..]),
    ] {
        let mut card = IndexedCanvas::new(56, 48, pal.clone(), 1)?;
        blit_sprite(&mut card, sp, ((56 - sp.0) / 2) as i32, ((48 - sp.1) / 2) as i32, 0, 0);
        save_upscaled_png(&card, format!("{OUT_DIR}/{id}_4x.png"), 4)?;
        render_hero_gif(id, sp, &pal, glow, sub, em, &format!("{OUT_DIR}/{id}_study.gif"))?;
    }

    let rep = validate_png_file(format!("{OUT_DIR}/anatomy_study_board_1x.png"), MAX_COLORS)?;
    println!("=== Gensei-Style Anatomy Study Board ===");
    println!("  board: {}x{}, {}c / {}, 8-orphan={:.2}%, pass={}",
        rep.width, rep.height, rep.unique_colors, rep.max_colors_limit, rep.true_orphan_8_ratio * 100.0, rep.passed);
    fs::write(format!("{OUT_DIR}/manifest.json"), serde_json::to_string_pretty(&json!({ "board": rep }))?)?;
    Ok(())
}
