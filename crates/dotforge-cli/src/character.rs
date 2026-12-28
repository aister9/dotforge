//! A single declarative recipe, replayed up to the requested stage.
use dotforge_core::cutout::{self, pose, Joint, Light};
use dotforge_core::{
    anim::save_frames_gif,
    export::save_indexed_png as save,
    quantize::{extract_palette_oklab, PaletteSampleSource, RgbaImage},
    rig::{Bone, Pt},
    validate::{validate_gif_file, validate_png_file},
    IndexedCanvas as Canvas, Palette, Rgba8,
};
use serde::{Deserialize, Serialize};
use serde_json::{json, Value};
use std::{
    collections::BTreeMap,
    fs,
    path::{Path, PathBuf},
};
type Result<T> = std::result::Result<T, String>;
type Probes = BTreeMap<(usize, String), BTreeMap<String, pose::detail::Sample>>;
type XY = [i32; 2];
#[derive(Clone, Copy, clap::ValueEnum, PartialEq)]
pub enum Stage {
    Extract,
    Layers,
    Rig,
    Animate,
}

#[derive(Deserialize)]
#[serde(untagged)]
enum Padding {
    Uniform(u32),
    Edges([u32; 4]),
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct Recipe {
    pose_sheet: Option<pose::Sheet>,
    source: Option<PathBuf>,
    #[serde(default)]
    layer_first: bool,
    #[serde(default)]
    layer_colors: bool,
    #[serde(default)]
    island_limit: usize,
    size: Option<[u32; 2]>,
    padding: Option<Padding>,
    alpha_threshold: Option<u8>,
    #[serde(default)]
    outline_skip: Vec<u8>,
    cell: Option<u32>,
    max_colors: Option<usize>,
    #[serde(default)]
    palette: Vec<String>,
    chroma: Option<f32>,
    outline: Option<u8>,
    #[serde(default)]
    edits: Vec<[i32; 3]>,
    #[serde(default)]
    parts: Vec<Part>,
    #[serde(default)]
    clips: BTreeMap<String, Clip>,
}
#[derive(Deserialize, Serialize)]
#[serde(deny_unknown_fields)]
struct Master {
    source: PathBuf,
    #[serde(default)]
    check_only: bool,
    max_area_loss_pct: Option<f64>,
    min_contour_match_pct: Option<f64>,
}
#[derive(Deserialize, Serialize)]
#[serde(deny_unknown_fields)]
struct Part {
    #[serde(default, skip_serializing_if = "BTreeMap::is_empty")]
    detail_checks: BTreeMap<String, pose::detail::Check>,
    #[serde(skip_serializing_if = "Option::is_none")]
    identity: Option<String>,
    #[serde(default)]
    pose_rotate: bool,
    #[serde(skip_serializing_if = "Option::is_none")]
    pose_follow: Option<String>,
    name: String,
    #[serde(skip_serializing_if = "Option::is_none")]
    master: Option<Master>,
    #[serde(default)]
    source_polygons: Vec<Vec<XY>>,
    joint: Option<Joint>,
    #[serde(skip_serializing_if = "Option::is_none")]
    silhouette: Option<cutout::silhouette::Silhouette>,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    tones: Vec<cutout::Tones>,
    #[serde(skip_serializing_if = "Option::is_none")]
    normal: Option<cutout::Normal>,
    #[serde(default)]
    rects: Vec<[i32; 4]>,
    #[serde(default)]
    polygons: Vec<Vec<XY>>,
    #[serde(default)]
    colors: Vec<u8>,
    #[serde(default)]
    fill: Vec<[i32; 3]>,
    pivot: Option<XY>,
    parent: Option<String>,
    #[serde(default)]
    fixed: bool,
    #[serde(default)]
    effect: bool,
    #[serde(default)]
    protect: bool,
}
#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct Clip {
    auto_inbetweens: Option<pose::Inbetweens>,
    #[serde(default)]
    pose_keys: Vec<pose::Key>,
    #[serde(default)]
    effect_sheets: BTreeMap<String, PathBuf>,
    frames: usize,
    light: Option<Light>,
    #[serde(default)]
    shadows: Vec<cutout::Shadow>,
    #[serde(default)]
    local_sheets: bool,
    max_gaps: Option<usize>,
    max_detached: Option<usize>,
    delay_cs: Option<u16>,
    columns: Option<usize>,
    scale: Option<u32>,
    #[serde(default)]
    tracks: BTreeMap<String, Vec<Key>>,
    #[serde(default)]
    order: BTreeMap<usize, Vec<String>>,
}
#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct Key {
    frame: usize,
    #[serde(default)]
    offset: XY,
    #[serde(default)]
    angle: f32,
    #[serde(default)]
    hold: bool,
    #[serde(default)]
    shapes: Vec<(u8, Vec<XY>)>,
    #[serde(default)]
    edits: Vec<[i32; 3]>,
}
fn write(path: PathBuf, v: &Value) -> Result<()> {
    fs::write(
        &path,
        serde_json::to_vec_pretty(v).map_err(|e| e.to_string())?,
    )
    .map_err(|e| format!("{}: {e}", path.display()))
}
fn valid_name(name: &str) -> bool {
    !name.is_empty()
        && name.len() <= 48
        && name
            .bytes()
            .all(|b| b.is_ascii_lowercase() || b.is_ascii_digit() || b == b'_')
}
fn blank(c: &Canvas, w: u32, h: u32) -> Result<Canvas> {
    Canvas::new(w, h, c.palette().clone(), 0)
}
fn edit(c: &mut Canvas, patch: &[[i32; 3]]) -> Result<()> {
    for &[x, y, k] in patch {
        if c.get_pixel(x, y).is_none() || k < 0 || k as usize >= c.palette().colors().len() {
            return Err(format!("invalid edit [{x},{y},{k}]"));
        }
        c.set_pixel(x, y, k as u8)
    }
    Ok(())
}
type Owners = Vec<Option<usize>>;
fn extract(r: &Recipe, limit: usize, masters: &[Option<RgbaImage>]) -> Result<(Canvas, Owners)> {
    let mut src = if let Some(path) = &r.source {
        RgbaImage::load_png(path)?
    } else {
        if r.size.is_some()
            || r.cell.is_some()
            || r.padding.is_some()
            || r.chroma.is_some()
            || r.palette.is_empty()
        {
            return Err("master composition requires explicit palette and native grid without size, cell, padding or chroma".into());
        }
        let first = masters
            .iter()
            .flatten()
            .next()
            .ok_or("expected source or complete part masters")?;
        let mut img = RgbaImage::new(first.width, first.height, Rgba8::TRANSPARENT);
        for (p, m) in r.parts.iter().zip(masters) {
            if p.effect {
                continue;
            }
            let layer = m
                .as_ref()
                .ok_or("every actor needs a master without source")?;
            if layer.width != img.width || layer.height != img.height {
                return Err("master dimensions differ".into());
            }
            for (dst, &k) in img.pixels.iter_mut().zip(&layer.pixels) {
                if k.a != 0 {
                    *dst = k;
                }
            }
        }
        img
    };
    let [w, h] = match (r.size, r.cell) {
        (Some(_), Some(_)) | (_, Some(0)) => {
            return Err("use size or a positive cell, not both".into())
        }
        (None, Some(stride)) => [src.width / stride, src.height / stride],
        (size, None) => size.unwrap_or([src.width, src.height]),
    };
    let [left, top, right, bottom] = match &r.padding {
        Some(Padding::Uniform(n)) => [*n; 4],
        Some(Padding::Edges(edges)) => *edges,
        None => [0; 4],
    };
    let threshold = r.alpha_threshold.unwrap_or(128).max(1);
    if w == 0
        || h == 0
        || [left, top, right, bottom].into_iter().any(|n| n > 512)
        || w > 512
        || w + left + right > 512
        || h > 512
        || h + top + bottom > 512
        || w > src.width
        || h > src.height
    {
        return Err("size must fit the source and 512x512 including padding".into());
    }
    if let Some(t) = r.chroma {
        if !(0.0..=1.0).contains(&t) {
            return Err("chroma must be in 0..1".into());
        }
        src.extract_chroma_key_exterior(t, true);
    }
    if r.layer_colors && !r.layer_first {
        return Err("layer_colors requires layer_first".into());
    }
    if r.parts.len() > 32 {
        return Err("too many parts".into());
    }
    for p in &r.parts {
        if !p.source_polygons.is_empty()
            && (!r.layer_first
                || p.effect
                || p.source_polygons.iter().any(|poly| {
                    poly.len() < 3
                        || poly.iter().any(|&[x, y]| {
                            x < 0 || y < 0 || x as u32 > src.width || y as u32 > src.height
                        })
                }))
        {
            return Err(format!(
                "invalid source_polygons for {} (requires layer_first)",
                p.name
            ));
        }
    }
    let sample_w = r.cell.map_or(src.width, |step| step * w);
    let sample_h = r.cell.map_or(src.height, |step| step * h);
    let mut colors = vec![Rgba8::TRANSPARENT];
    if r.palette.is_empty() {
        // Preserve small, exact palettes. Only cluster when the opaque colors exceed the budget.
        for &a in &src.pixels {
            if a.a >= threshold {
                let rgb = Rgba8::rgb(a.r, a.g, a.b);
                if !colors.contains(&rgb) {
                    colors.push(rgb)
                }
                if colors.len() > limit {
                    break;
                }
            }
        }
        if colors.len() > limit {
            let small = src.downsample_pixel_crisp(w, h, true);
            let pal = extract_palette_oklab(
                "sprite",
                &[PaletteSampleSource {
                    image: &small,
                    weight: 1.,
                }],
                &[],
                limit,
                true,
            )?;
            colors.truncate(1);
            colors.extend(pal.colors().iter().copied().filter(|k| k.a != 0));
        }
    } else {
        for s in &r.palette {
            let k = Rgba8::from_hex(s)?;
            if k.a != 255 {
                return Err("supply opaque colors only; index 0 is reserved".into());
            }
            colors.push(k)
        }
    }
    if colors.len() < 2 {
        return Err("no opaque colors".into());
    }
    let pal = Palette::new("character", colors, limit, Some(0))?;
    let mut c = Canvas::new(w + left + right, h + top + bottom, pal, 0)?;
    let mut owners = vec![None; c.pixels().len()];
    for y in 0..h {
        for x in 0..w {
            let mut coverage = [0u8; 32];
            let mut samples = [(usize::MAX, 0u8); 9];
            let mut used = 0;
            let mut votes = [0u8; 256];
            for j in [1, 2, 3] {
                for i in [1, 2, 3] {
                    let (sx, sy) = (
                        ((4 * x + i) as u64 * sample_w as u64 / (4 * w) as u64) as u32,
                        ((4 * y + j) as u64 * sample_h as u64 / (4 * h) as u64) as u32,
                    );
                    let a = src.get(sx, sy);
                    let k = if a.a < threshold {
                        0
                    } else {
                        c.palette().nearest_opaque(a)
                    };
                    if r.layer_first && k != 0 {
                        let u = (sx as f64 + 0.5) * w as f64 / sample_w as f64 + left as f64;
                        let v = (sy as f64 + 0.5) * h as f64 / sample_h as f64 + top as f64;
                        if let Some(i) = r.parts.iter().rposition(|p| {
                            if p.effect || (!p.colors.is_empty() && !p.colors.contains(&k)) {
                                return false;
                            }
                            if !p.source_polygons.is_empty() {
                                return p.source_polygons.iter().any(|poly| {
                                    cutout::inside(poly, sx as f64 + 0.5, sy as f64 + 0.5)
                                });
                            }
                            (p.rects.is_empty() && p.polygons.is_empty())
                                || p.rects.iter().any(|&[a, b, rw, rh]| {
                                    u >= a as f64
                                        && v >= b as f64
                                        && u < a as f64 + rw as f64
                                        && v < b as f64 + rh as f64
                                })
                                || p.polygons.iter().any(|poly| cutout::inside(poly, u, v))
                        }) {
                            samples[used] = (i, k);
                            used += 1;
                            coverage[i] += 1;
                        }
                    }
                    votes[k as usize] += 1;
                }
            }
            let mut k = (0..limit).max_by_key(|&i| votes[i]).unwrap();
            if r.layer_first && k != 0 {
                let n = ((y + top) * c.width() + x + left) as usize;
                owners[n] = (0..r.parts.len())
                    .filter(|&i| coverage[i] > 0)
                    .max_by_key(|&i| coverage[i]);
                if let Some(id) = owners[n].filter(|_| r.layer_colors) {
                    let mut local = [0u8; 256];
                    for &(part, color) in &samples[..used] {
                        if id == part {
                            local[color as usize] += 1
                        }
                    }
                    k = (1..limit).max_by_key(|&i| local[i]).unwrap();
                }
            }
            c.set_pixel((x + left) as i32, (y + top) as i32, k as u8)
        }
    }
    if let Some(ink) = r.outline {
        if ink == 0 || ink as usize >= c.palette().colors().len() {
            return Err("invalid outline index".into());
        }
        let raw = c.clone();
        for y in 0..c.height() as i32 {
            for x in 0..c.width() as i32 {
                if raw.get_pixel(x, y) == Some(0)
                    && [(1, 0), (-1, 0), (0, 1), (0, -1)].iter().any(|(i, j)| {
                        raw.get_pixel(x + i, y + j)
                            .is_some_and(|k| k != 0 && !r.outline_skip.contains(&k))
                    })
                {
                    c.set_pixel(x, y, ink)
                }
            }
        }
    }
    edit(&mut c, &r.edits)?;
    if c.pixels().iter().all(|&k| k == 0) {
        return Err("empty sprite".into());
    }
    c.validate_palette_lock()?;
    if r.layer_first {
        for (o, &k) in owners.iter_mut().zip(c.pixels()) {
            if k == 0 {
                *o = None
            }
        }
        cutout::extend(&c, &mut owners);
    }
    Ok((c, owners))
}

fn split(
    base: &Canvas,
    parts: &[Part],
    sampled: Owners,
    masters: &[Option<Canvas>],
) -> Result<Vec<Canvas>> {
    let (w, h) = (base.width(), base.height());
    if !(1..=32).contains(&parts.len()) {
        return Err("expected 1..32 parts".into());
    }
    let mut layers = Vec::new();
    let mut owner = vec![None; base.pixels().len()];
    for (i, p) in parts.iter().enumerate() {
        if !valid_name(&p.name) || parts[..i].iter().any(|q| q.name == p.name) {
            return Err(format!("invalid or duplicate part {}", p.name));
        }
        if p.effect {
            if p.pivot.is_none()
                || !p.rects.is_empty()
                || !p.polygons.is_empty()
                || p.silhouette.is_some()
                || !p.fill.is_empty()
                || !p.colors.is_empty()
                || p.fixed
                || p.protect
            {
                return Err(format!(
                    "effect {} requires pivot and no rest mask, fill, protect or fixed",
                    p.name
                ));
            }
            layers.push(blank(base, w, h)?);
            continue;
        }
        if p.colors
            .iter()
            .any(|&k| k == 0 || k as usize >= base.palette().colors().len())
        {
            return Err(format!("invalid color selector in {}", p.name));
        }
        let mut mask = blank(base, w, h)?;
        let mut all = p.source_polygons.is_empty() && p.rects.is_empty() && p.polygons.is_empty();
        if all && p.master.as_ref().is_some_and(|m| !m.check_only) {
            mask = masters[i].as_ref().unwrap().clone();
            all = false;
        }
        for &[x, y, a, b] in &p.rects {
            if a <= 0
                || b <= 0
                || x < 0
                || y < 0
                || i64::from(x) + i64::from(a) > w.into()
                || i64::from(y) + i64::from(b) > h.into()
            {
                return Err(format!("rectangle outside {}", p.name));
            }
            dotforge_core::raster::fill_rect(&mut mask, x, y, a, b, 1);
        }
        for poly in &p.polygons {
            if poly.len() < 3 || poly.iter().any(|&[x, y]| base.get_pixel(x, y).is_none()) {
                return Err(format!("invalid polygon in {}", p.name));
            }
            let pts: Vec<_> = poly.iter().map(|&[x, y]| (x, y)).collect();
            dotforge_core::raster::fill_polygon(&mut mask, &pts, 1);
            for j in 0..pts.len() {
                let (x, y) = pts[j];
                let (a, b) = pts[(j + 1) % pts.len()];
                dotforge_core::raster::draw_line(&mut mask, x, y, a, b, 1);
            }
        }
        for (n, &k) in base.pixels().iter().enumerate() {
            if k != 0
                && (all || mask.pixels()[n] != 0)
                && (p.colors.is_empty() || p.colors.contains(&k))
            {
                owner[n] = Some(i)
            }
        }
        let mut c = blank(base, w, h)?;
        edit(&mut c, &p.fill)?;
        layers.push(c);
    }
    for (n, &k) in base.pixels().iter().enumerate() {
        if k == 0 {
            continue;
        }
        let i = sampled[n]
            .or(owner[n])
            .ok_or_else(|| format!("unassigned pixel {},{}", n % w as usize, n / w as usize))?;
        layers[i].set_pixel((n % w as usize) as i32, (n / w as usize) as i32, k);
    }
    for (p, c) in parts.iter().zip(&layers) {
        if !p.effect && p.master.is_none() && c.pixels().iter().all(|&k| k == 0) {
            return Err(format!("empty layer {}", p.name));
        }
    }
    for (n, &k) in base.pixels().iter().enumerate() {
        if layers
            .iter()
            .rev()
            .map(|c| c.pixels()[n])
            .find(|&v| v != 0)
            .unwrap_or(0)
            != k
        {
            return Err(format!("fill changes rest pose at pixel {n}"));
        }
    }
    Ok(layers)
}
fn poses(r: &Recipe, base: &Canvas, out: &Path, stage: Stage) -> Result<pose::Library> {
    let Some(sheet) = &r.pose_sheet else {
        return Ok(BTreeMap::new());
    };
    let names: Vec<_> = r
        .parts
        .iter()
        .filter(|p| !p.effect)
        .map(|p| p.name.as_str())
        .collect();
    if names.is_empty()
        || r.parts
            .iter()
            .enumerate()
            .any(|(i, p)| !valid_name(&p.name) || r.parts[..i].iter().any(|q| q.name == p.name))
        || !sheet.poses.contains_key("rest")
        || sheet.poses.len() > 64
        || sheet.poses.len() * base.pixels().len() * names.len() > 64_000_000
    {
        return Err(
            "pose_sheet requires unique actor names, rest, <=64 poses and <=64M layer pixels"
                .into(),
        );
    }
    if r.parts.iter().any(|p| {
        !p.effect
            && (p.fixed
                || p.parent.is_some()
                || p.joint.is_some()
                || p.master.is_some()
                || p.silhouette.is_some()
                || !p.fill.is_empty()
                || !p.rects.is_empty()
                || !p.polygons.is_empty()
                || !p.colors.is_empty()
                || !p.source_polygons.is_empty())
    }) {
        return Err("pose_sheet uses absolute guides instead of rest masks, masters, fixed parts or parent joints".into());
    }
    for p in &r.parts {
        if p.pose_follow
            .as_ref()
            .is_some_and(|n| p.effect || !names.contains(&n.as_str()) || n == &p.name)
        {
            return Err(format!("invalid pose_follow for {}", p.name));
        }
    }
    let image = RgbaImage::load_png(&sheet.source)?;
    let extra = sheet
        .extra_source
        .as_ref()
        .map(RgbaImage::load_png)
        .transpose()?;
    if sheet.grid.contains(&0)
        || image.width % sheet.grid[0] != 0
        || image.height % sheet.grid[1] != 0
    {
        return Err("pose grid must divide the sheet exactly".into());
    }
    let mut lib = BTreeMap::new();
    for (name, cell) in &sheet.poses {
        if !valid_name(name) {
            return Err("invalid pose name".into());
        }
        let c = match (name.as_str(), cell.cell) {
            ("rest", None) => base.clone(),
            ("rest", Some(_)) | (_, None) => return Err("only rest must omit cell".into()),
            (_, Some(id)) => pose::sample(
                base,
                if cell.extra {
                    extra.as_ref().ok_or("extra cell requires extra_source")?
                } else {
                    &image
                },
                sheet.grid,
                id,
                cell.width,
                cell.offset,
                r.alpha_threshold.unwrap_or(128),
            )?,
        };
        let dir = out.join("poses").join(name);
        fs::create_dir_all(&dir).map_err(|e| e.to_string())?;
        save(&c, dir.join("pose.png"))?;
        if stage == Stage::Extract {
            continue;
        }
        let mut resolved = cell.clone();
        pose::inherit(base, &c, &sheet.poses["rest"], &mut resolved)?;
        let layers = pose::split(&c, &resolved, &names, sheet.overlap)
            .map_err(|e| format!("{name}: {e}"))?;
        for (key, layer) in &layers {
            save(&layer.image, dir.join(format!("part_{key}.png")))?;
        }
        for (n, &k) in c.pixels().iter().enumerate() {
            if names
                .iter()
                .rev()
                .map(|id| layers[*id].image.pixels()[n])
                .find(|&v| v != 0)
                .unwrap_or(0)
                != k
            {
                return Err(format!("pose {name} changed at {n}"));
            }
        }
        lib.insert(name.clone(), layers);
    }
    Ok(lib)
}
fn check_poses(clip: &Clip, lib: &pose::Library, parts: &[Part]) -> Result<()> {
    let keys = &clip.pose_keys;
    for p in parts {
        if let Some(id) = &p.identity {
            if keys.is_empty()
                || !lib.get(id).is_some_and(|m| m.contains_key(&p.name))
                || !p.tones.is_empty()
                || p.normal.is_some()
                || clip.tracks.get(&p.name).is_some_and(|track| {
                    track.iter().any(|k| {
                        !k.shapes.is_empty()
                            || !k.edits.is_empty()
                            || (!p.pose_rotate && k.angle != 0.)
                    })
                })
            {
                return Err(format!("{} identity requires an unedited pose layer and pose_keys; enable pose_rotate for angular tracks",p.name));
            }
        }
    }
    if keys.is_empty() {
        return Ok(());
    }
    if keys[0].frame != 0
        || keys.windows(2).any(|w| w[0].frame >= w[1].frame)
        || keys.iter().any(|k| {
            k.frame >= clip.frames
                || !lib.contains_key(&k.pose)
                || k.switch.is_some_and(|s| s <= 0. || s > 1.)
                || k.variants
                    .iter()
                    .any(|(name, id)| !lib.get(id).is_some_and(|m| m.contains_key(name)))
        })
        || parts
            .iter()
            .any(|p| !p.effect && p.pose_rotate && p.protect)
    {
        return Err("invalid pose timeline: start at 0, increasing frames, known poses/variants, switch in (0,1], no protected rotation".into());
    }
    Ok(())
}
struct Rig<'a> {
    parts: &'a [Part],
    layers: Vec<Canvas>,
    parents: Vec<Option<usize>>,
    traversal: Vec<usize>,
    pivots: Vec<XY>,
    backing: Vec<Option<Canvas>>,
    restored: BTreeMap<usize, Canvas>,
}
impl<'a> Rig<'a> {
    fn new(
        parts: &'a [Part],
        layers: Vec<Canvas>,
        restored: BTreeMap<usize, Canvas>,
    ) -> Result<Self> {
        let mut parents = vec![];
        let mut pivots = vec![];
        for (p, c) in parts.iter().zip(&layers) {
            let parent = p
                .parent
                .as_ref()
                .map(|name| {
                    parts
                        .iter()
                        .position(|a| a.name == *name)
                        .ok_or_else(|| format!("unknown parent {name}"))
                })
                .transpose()?;
            if p.fixed && parent.is_some() {
                return Err("fixed parts must be roots".into());
            }
            parents.push(parent);
            let mut bounds = [i32::MAX, i32::MAX, 0, 0];
            for (n, &k) in c.pixels().iter().enumerate() {
                if k != 0 {
                    let (x, y) = (n as i32 % c.width() as i32, n as i32 / c.width() as i32);
                    bounds = [
                        bounds[0].min(x),
                        bounds[1].min(y),
                        bounds[2].max(x),
                        bounds[3].max(y),
                    ]
                }
            }
            let [x, y] = p
                .pivot
                .unwrap_or([(bounds[0] + bounds[2]) / 2, (bounds[1] + bounds[3]) / 2]);
            if c.get_pixel(x, y).is_none() {
                return Err(format!("pivot outside {}", p.name));
            }
            pivots.push([x, y]);
        }
        let mut traversal = vec![];
        while traversal.len() < parts.len() {
            let i = (0..parts.len())
                .find(|i| {
                    !traversal.contains(i) && parents[*i].is_none_or(|q| traversal.contains(&q))
                })
                .ok_or("parent cycle")?;
            traversal.push(i);
        }
        let mut backing = vec![None; parts.len()];
        for (i, p) in parts.iter().enumerate() {
            if let Some(j) = &p.joint {
                let q = parents[i].ok_or("joint requires a parent")?;
                if p.effect || parts[q].effect || p.protect || p.pivot.is_none() {
                    return Err(
                        "joint requires an explicit movable pivot and non-effect parent".into(),
                    );
                }
                if j.overlap > 0 {
                    for (a, b) in [(i, q), (q, i)] {
                        if parts[a].protect || parts[a].fixed {
                            continue;
                        }
                        let parent_patch = Joint {
                            overlap: j.overlap,
                            radius: j.radius,
                            ink: None,
                            patch: None,
                        };
                        let mut patch = cutout::underpaint(
                            &layers[a],
                            &layers[b],
                            pivots[i],
                            if a == i { j } else { &parent_patch },
                        )?;
                        if let Some(prev) = &backing[a] {
                            let prev: &Canvas = prev;
                            for (v, &old) in patch.pixels_mut().iter_mut().zip(prev.pixels()) {
                                if old != 0 {
                                    *v = old
                                }
                            }
                        }
                        backing[a] = Some(patch)
                    }
                } else {
                    cutout::underpaint(&layers[i], &layers[q], pivots[i], j)?;
                }
            }
        }
        Ok(Self {
            backing,
            restored,
            parts,
            layers,
            parents,
            traversal,
            pivots,
        })
    }
    fn animate(
        &self,
        base: &Canvas,
        clip: &Clip,
        library: &pose::Library,
        probes: &Probes,
        normals: &[Option<cutout::NormalMap>],
        dir: &Path,
    ) -> Result<Value> {
        let mut detail_frames = vec![];
        let mut review_frames = 0;
        let count = clip.frames;
        let cols = clip.columns.unwrap_or(count.min(4));
        let scale = clip.scale.unwrap_or(3);
        let delay = clip.delay_cs.unwrap_or(8);
        let (w, h) = (base.width(), base.height());
        if !(2..=240).contains(&count)
            || !(1..=count).contains(&cols)
            || delay < 2
            || !(1..=8).contains(&scale)
        {
            return Err("invalid frames, columns, scale or delay_cs".into());
        }
        let (sw, sh) = (w * cols as u32, h * count.div_ceil(cols) as u32);
        let extra = if clip.local_sheets {
            self.parts.iter().filter(|p| !p.tones.is_empty()).count()
        } else {
            0
        };
        if sw as u64 * sh as u64 * (self.parts.len() + 2 + extra + clip.effect_sheets.len()) as u64
            > 64_000_000
            || w as u64 * h as u64 * count as u64 * (scale * scale) as u64 > 64_000_000
        {
            return Err("animation exceeds 64M sample budget".into());
        }
        let lookup = |name: &String| {
            self.parts
                .iter()
                .position(|p| &p.name == name)
                .ok_or_else(|| format!("unknown part {name}"))
        };
        let mut orders = BTreeMap::new();
        let mut effects = BTreeMap::new();
        for (name, path) in &clip.effect_sheets {
            let i = lookup(name)?;
            let img = RgbaImage::load_png(path)?;
            if !self.parts[i].effect || img.width != sw || img.height != sh {
                return Err(format!(
                    "effect sheet {name} requires an effect part and {sw}x{sh} pixels"
                ));
            }
            let mut indexed = blank(base, sw, sh)?;
            for (v, k) in indexed.pixels_mut().iter_mut().zip(img.pixels) {
                if k.a >= 128 {
                    *v = base
                        .palette()
                        .colors()
                        .iter()
                        .position(|&c| c == k)
                        .ok_or_else(|| format!("effect {name} outside palette"))?
                        as u8;
                }
            }
            effects.insert(i, indexed);
        }
        for (&f, names) in &clip.order {
            let ids = names.iter().map(lookup).collect::<Result<Vec<_>>>()?;
            if f >= count
                || ids.len() != self.parts.len()
                || !(0..ids.len()).all(|i| ids.contains(&i))
            {
                return Err("order must list every part exactly once at a valid frame".into());
            }
            orders.insert(f, ids);
        }
        for (name, keys) in &clip.tracks {
            let i = lookup(name)?;
            if self.parts[i].fixed
                || keys.is_empty()
                || keys.windows(2).any(|k| k[0].frame >= k[1].frame)
                || keys.iter().any(|k| {
                    k.frame >= count
                        || k.angle.abs() > 360.
                        || k.offset.iter().any(|a| a.unsigned_abs() > 512)
                })
            {
                return Err(format!("invalid or fixed track {name}"));
            }
        }
        if let Some(l) = &clip.light {
            l.check(base.palette().colors().len(), count)?;
        }
        if clip.shadows.len() > 32 || (!clip.shadows.is_empty() && clip.light.is_none()) {
            return Err("shadows require light and at most 32 pairs".into());
        }
        let mut pairs = vec![vec![]; self.parts.len()];
        for rule in &clip.shadows {
            rule.check()?;
            let a = lookup(&rule.caster)?;
            let b = lookup(&rule.receiver)?;
            let target = &self.parts[b];
            if self.parts[a].effect
                || target.effect
                || target.fixed
                || target.protect
                || pairs[b].iter().any(|&(id, _)| id == a)
            {
                return Err("invalid shadow pair: use unique actor pairs with movable, unprotected receivers".into());
            }
            pairs[b].push((a, rule));
        }
        let mut audit = vec![];
        let (mut gaps, mut detached, mut gap_frames, mut changed) =
            (0usize, 0usize, 0usize, 0usize);
        let mut sheets = (0..self.parts.len())
            .map(|_| blank(base, sw, sh))
            .collect::<Result<Vec<_>>>()?;
        let mut local_sheets = self
            .parts
            .iter()
            .map(|p| {
                (clip.local_sheets && !p.tones.is_empty())
                    .then(|| blank(base, sw, sh))
                    .transpose()
            })
            .collect::<Result<Vec<_>>>()?;
        let mut all = blank(base, sw, sh)?;
        let mut frames = vec![];
        let mut info = vec![];
        let mut order: Vec<_> = (0..self.parts.len()).collect();
        for f in 0..count {
            if let Some(ids) = orders.get(&f) {
                order.clone_from(ids)
            }
            let mut world: Vec<Option<(Bone, f32)>> = vec![None; self.parts.len()];
            let mut frame = blank(base, w, h)?;
            let mut anchors = BTreeMap::new();
            let mut drawings = BTreeMap::new();
            let mut identities = BTreeMap::new();
            let mut bridges = BTreeMap::new();
            let mut moved = BTreeMap::new();
            let mut rendered = (0..self.parts.len())
                .map(|_| blank(base, w, h))
                .collect::<Result<Vec<_>>>()?;
            let (ox, oy) = ((f % cols) as i32 * w as i32, (f / cols) as i32 * h as i32);
            for &i in &self.traversal {
                let p = &self.parts[i];
                let [x, y] = self.pivots[i];
                let mut origin = Pt(x as f32, y as f32);
                let mut target = origin;
                let mut angle = 0.;
                let mut local = self.layers[i].clone();
                if !p.effect && !clip.pose_keys.is_empty() {
                    let sample = pose::tween(library, &clip.pose_keys, f, &p.name, p.pose_rotate)?;
                    drawings.insert(&p.name, sample.pose);
                    local = sample.layer.image.clone();
                    let [u, v] = sample.layer.pivot;
                    origin = Pt(u as f32, v as f32);
                    target = Pt(sample.target[0] as f32, sample.target[1] as f32);
                    if let Some(anchor) = &p.pose_follow {
                        let leader = pose::tween(library, &clip.pose_keys, f, anchor, false)?;
                        target = origin.offset(
                            (leader.target[0] - leader.layer.pivot[0]) as f32,
                            (leader.target[1] - leader.layer.pivot[1]) as f32,
                        );
                    }
                    angle = sample.turn;
                    if let Some(id) = &p.identity {
                        let reference = &library[id][&p.name];
                        local = reference.image.clone();
                        origin = Pt(reference.pivot[0] as f32, reference.pivot[1] as f32);
                        if p.pose_rotate {
                            angle += sample.layer.angle - reference.angle;
                        }
                        identities.insert(&p.name, id);
                    }
                }
                if let Some(sheet) = effects.get(&i) {
                    for y in 0..h as i32 {
                        for x in 0..w as i32 {
                            local.set_pixel(x, y, sheet.get_pixel(ox + x, oy + y).unwrap());
                        }
                    }
                }
                if let Some(keys) = clip.tracks.get(&p.name) {
                    let j = keys.partition_point(|k| k.frame <= f);
                    if j > 0 {
                        let a = &keys[j - 1];
                        let b = keys.get(j).unwrap_or(a);
                        let t = if a.hold || a.frame == b.frame {
                            0.
                        } else {
                            (f - a.frame) as f32 / (b.frame - a.frame) as f32
                        };
                        let offset =
                            |n: usize| a.offset[n] as f32 + (b.offset[n] - a.offset[n]) as f32 * t;
                        target = target.offset(offset(0), offset(1));
                        angle += (a.angle + (b.angle - a.angle) * t).to_radians();
                        for (color, poly) in &a.shapes {
                            if *color as usize >= local.palette().colors().len()
                                || poly.len() < 3
                                || poly.iter().any(|&[x, y]| local.get_pixel(x, y).is_none())
                            {
                                return Err(format!("invalid key shape in {}", p.name));
                            }
                            let pts: Vec<_> = poly.iter().map(|&[x, y]| (x, y)).collect();
                            dotforge_core::raster::fill_polygon(&mut local, &pts, *color);
                        }
                        edit(&mut local, &a.edits)?;
                    }
                }
                if let Some(q) = self.parents[i] {
                    let (parent, turn) = world[q].as_ref().ok_or("unresolved parent")?;
                    target = parent.map(target);
                    angle += turn;
                }
                if p.protect {
                    angle = 0.
                }
                if let Some(l) = &clip.light {
                    if !p.tones.is_empty() {
                        let posed_map = if !clip.pose_keys.is_empty() {
                            p.normal.as_ref().map(|n| n.bake(&local)).transpose()?
                        } else {
                            None
                        };
                        let count: usize = if let (Some(map), Some(opt)) =
                            (posed_map.as_ref().or(normals[i].as_ref()), &p.normal)
                        {
                            map.shade(&mut local, &p.tones, angle, l.direction, opt.strength)
                        } else {
                            p.tones
                                .iter()
                                .map(|m| m.move_masks(&mut local, angle, l.direction))
                                .sum()
                        };
                        moved.insert(&p.name, count);
                    }
                }
                if let Some(sheet) = &mut local_sheets[i] {
                    for (n, &k) in local.pixels().iter().enumerate() {
                        if k != 0 {
                            sheet.set_pixel(
                                ox + (n % w as usize) as i32,
                                oy + (n / w as usize) as i32,
                                k,
                            );
                        }
                    }
                }
                let (tx, ty) = target.pixel();
                let bone = Bone::pivot(origin, Pt(tx as f32, ty as f32), angle);
                for (n, &k) in local.pixels().iter().enumerate() {
                    if k == 0 {
                        continue;
                    }
                    let (u, v) = bone
                        .map(Pt((n % w as usize) as f32, (n / w as usize) as f32))
                        .pixel();
                    if frame.get_pixel(u, v).is_none() {
                        return Err(format!("{} clipped at frame {f}; increase padding", p.name));
                    }
                }
                bone.paint(&local, &mut rendered[i], |p| p);
                if !p.effect
                    && !clip.pose_keys.is_empty()
                    && angle != 0.
                    && cutout::detached(&rendered[i]) > cutout::detached(&local)
                {
                    let added = pose::bridge(&local, &mut rendered[i], bone);
                    bridges.insert(&p.name, added);
                }
                anchors.insert(&p.name, json!([tx, ty]));
                world[i] = Some((bone, angle));
            }
            // Inspect isolated layers before joint backing can hide a split.
            let mut isolated = BTreeMap::new();
            for (i, p) in self.parts.iter().enumerate() {
                if p.silhouette.is_some() || p.master.is_some() || drawings.contains_key(&p.name) {
                    isolated.insert(&p.name, cutout::detached(&rendered[i]));
                }
            }
            let mut actor = blank(base, w, h)?;
            for &i in &order {
                if self.parts[i].effect {
                    continue;
                }
                for (v, &k) in actor.pixels_mut().iter_mut().zip(rendered[i].pixels()) {
                    if k != 0 {
                        *v = k
                    }
                }
            }
            let mut revealed = 0;
            for &i in order.iter().rev() {
                if let Some(patch) = &self.backing[i] {
                    let mut layer = blank(base, w, h)?;
                    world[i].unwrap().0.paint(patch, &mut layer, |p| p);
                    for (n, &k) in layer.pixels().iter().enumerate() {
                        if k != 0 && actor.pixels()[n] == 0 {
                            rendered[i].pixels_mut()[n] = k;
                            actor.pixels_mut()[n] = k;
                            revealed += 1;
                        }
                    }
                }
            }
            let mut joints = BTreeMap::new();
            let mut missing = 0usize;
            let mut depth = vec![0; order.len()];
            for (z, &id) in order.iter().enumerate() {
                depth[id] = z;
            }
            let mut active = BTreeMap::new();
            let mut lit = 0usize;
            for (i, p) in self.parts.iter().enumerate() {
                if let Some(j) = &p.joint {
                    let [x, y] = self.pivots[i];
                    let (u, v) = world[self.parents[i].unwrap()]
                        .unwrap()
                        .0
                        .map(Pt(x as f32, y as f32))
                        .pixel();
                    let mut holes = vec![];
                    let mut count = 0;
                    let r = j.radius;
                    for dx in -r..=r {
                        for dy in -r..=r {
                            if dx * dx + dy * dy <= r * r
                                && actor.get_pixel(u + dx, v + dy).unwrap_or(0) == 0
                            {
                                count += 1;
                                if holes.len() < 32 {
                                    holes.push([u + dx, v + dy])
                                }
                            }
                        }
                    }
                    missing += count;
                    joints.insert(
                        &p.name,
                        json!({"center":[u,v],"missing":count,"pixels":holes}),
                    );
                }
                if let Some(l) = &clip.light {
                    if !p.effect && !p.protect && !p.fixed && p.identity.is_none() {
                        let turn = if p.tones.is_empty() {
                            world[i].unwrap().1
                        } else {
                            0.
                        };
                        if pairs[i].is_empty() {
                            lit += l.apply(&mut rendered[i], turn, f);
                        } else {
                            let (before, rest) = rendered.split_at_mut(i);
                            let (target, after) = rest.split_first_mut().unwrap();
                            let sources: Vec<_> = pairs[i]
                                .iter()
                                .filter(|&&(a, _)| depth[a] > depth[i])
                                .map(|&(a, rule)| cutout::Occluder {
                                    mask: if a < i { &before[a] } else { &after[a - i - 1] },
                                    rule,
                                })
                                .collect();
                            active.insert(
                                &p.name,
                                sources
                                    .iter()
                                    .map(|o| o.rule.caster.clone())
                                    .collect::<Vec<_>>(),
                            );
                            lit += l.apply_shadowed(target, turn, f, &sources);
                        }
                    }
                }
            }
            let stray = cutout::detached(&actor);
            detached += stray;
            gaps += missing;
            gap_frames += usize::from(missing > 0);
            changed += lit;
            let mut exposed = BTreeMap::new();
            for (&i, mask) in &self.restored {
                let mut posed = blank(base, w, h)?;
                world[i].unwrap().0.paint(mask, &mut posed, |p| p);
                let pixels = posed
                    .pixels()
                    .iter()
                    .enumerate()
                    .filter(|&(n, &k)| {
                        k != 0
                            && rendered[i].pixels()[n] != 0
                            && order[depth[i] + 1..]
                                .iter()
                                .all(|&j| rendered[j].pixels()[n] == 0)
                    })
                    .count();
                exposed.insert(&self.parts[i].name, pixels);
            }
            if !probes.is_empty() {
                let mut checks = vec![];
                let mut review = false;
                for ((i, name), samples) in probes {
                    let part = &self.parts[*i].name;
                    let pose = drawings[part];
                    let visibility =
                        samples[pose].visibility(world[*i].unwrap().0, &rendered[*i], |x, y| {
                            order[depth[*i] + 1..]
                                .iter()
                                .any(|&j| rendered[j].get_pixel(x, y) != Some(0))
                        });
                    let source_review = samples[pose].compare(&samples["rest"]).review;
                    review |= visibility.review || source_review;
                    checks.push(json!({"part":part,"detail":name,"pose":pose,"source_review":source_review,"visibility":visibility}));
                }
                if review {
                    review_frames += 1;
                }
                detail_frames.push(json!({"frame":f,"review":review,"checks":checks}));
            }
            audit.push(json!({"frame":f,"isolated_detached":isolated,"silhouette_visible":exposed,"shadow_casters":active,"tone_moves":moved,"joints":joints,"gaps":missing,"detached":stray,"revealed":revealed,"relit":lit}));
            for &i in &order {
                for (n, &k) in rendered[i].pixels().iter().enumerate() {
                    if k == 0 {
                        continue;
                    }
                    let (x, y) = (n as i32 % w as i32, n as i32 / w as i32);
                    frame.set_pixel(x, y, k);
                    sheets[i].set_pixel(x + ox, y + oy, k);
                    all.set_pixel(x + ox, y + oy, k);
                }
            }
            for (i, p) in self.parts.iter().enumerate() {
                if p.protect
                    && rendered[i]
                        .pixels()
                        .iter()
                        .zip(frame.pixels())
                        .any(|(&a, &b)| a != 0 && a != b)
                {
                    return Err(format!("{} occluded at frame {f}", p.name));
                }
            }
            frame.validate_palette_lock()?;
            info.push(json!({"frame":f,"anchors":anchors,"drawings":drawings,"identities":identities,"bridge_pixels":bridges,"order":order.iter().map(|&i|&self.parts[i].name).collect::<Vec<_>>()}));
            frames.push(frame);
        }
        fs::create_dir_all(dir).map_err(|e| e.to_string())?;
        for (p, c) in self.parts.iter().zip(sheets) {
            save(&c, dir.join(format!("part_{}.png", p.name)))?;
        }
        for (p, sheet) in self.parts.iter().zip(local_sheets) {
            if let Some(image) = sheet {
                save(&image, dir.join(format!("local_{}.png", p.name)))?;
            }
        }
        save(&all, dir.join("sheet.png"))?;
        let gif = dir.join("preview.gif");
        save_frames_gif(&frames, &[], delay, scale, &gif)?;
        let limit = base.palette().max_colors;
        let png_report = validate_png_file(dir.join("sheet.png"), limit)?;
        let report = validate_gif_file(&gif, limit)?;
        write(
            dir.join("frames.json"),
            &json!({"size":[w,h],"columns":cols,"delay_cs":delay,"frames":info,"gif":report}),
        )?;
        let stats =
            json!({"gaps":gaps,"gap_frames":gap_frames,"detached":detached,"relit":changed});
        write(
            dir.join("audit.json"),
            &json!({"summary":stats,"frames":audit}),
        )?;
        if !report.passed || !png_report.passed {
            return Err(format!(
                "validation failed: see {}/frames.json",
                dir.display()
            ));
        }
        if clip.max_gaps.is_some_and(|n| gaps > n)
            || clip.max_detached.is_some_and(|n| detached > n)
        {
            return Err(format!(
                "pixel checks exceeded limits: {stats}, see audit.json"
            ));
        }
        let mut result = json!({"dir":dir,"gif":report,"sheet":"sheet.png","audit":stats});
        if !probes.is_empty() {
            write(
                dir.join("details.json"),
                &json!({"review_frames":review_frames,"frames":detail_frames}),
            )?;
            result["detail_review_frames"] = json!(review_frames);
        }
        Ok(result)
    }
}

pub fn run(stage: Stage, input: &Path, out: &Path) -> Result<()> {
    let mut r: Recipe =
        serde_json::from_slice(&fs::read(input).map_err(|e| format!("{}: {e}", input.display()))?)
            .map_err(|e| e.to_string())?;
    let limit = r.max_colors.unwrap_or(40);
    if !(2..=256).contains(&limit) {
        return Err("max_colors must be 2..256".into());
    }
    if r.parts.len() > 32 {
        return Err("too many parts".into());
    }
    let raw = r
        .parts
        .iter()
        .map(|p| {
            p.master
                .as_ref()
                .map(|m| {
                    if p.effect {
                        return Err("effect cannot have a master".to_string());
                    }
                    let img = RgbaImage::load_png(&m.source)?;
                    if img.width > 512
                        || img.height > 512
                        || !img.pixels.iter().any(|k| k.a == 255)
                        || img.pixels.iter().any(|k| k.a != 0 && k.a != 255)
                    {
                        return Err(format!(
                            "{} master needs nonempty binary alpha and native size <=512",
                            p.name
                        ));
                    }
                    Ok(img)
                })
                .transpose()
        })
        .collect::<Result<Vec<_>>>()?;
    let (base, mut owners) = extract(&r, limit, &raw)?;
    let masters = raw
        .iter()
        .zip(&r.parts)
        .map(|(image, p)| {
            image
                .as_ref()
                .map(|img| {
                    if (img.width, img.height) != (base.width(), base.height()) {
                        return Err(format!(
                            "{} master must match padded base dimensions",
                            p.name
                        ));
                    }
                    let mut c = blank(&base, img.width, img.height)?;
                    for (v, &k) in c.pixels_mut().iter_mut().zip(&img.pixels) {
                        if k.a != 0 {
                            *v = base
                                .palette()
                                .colors()
                                .iter()
                                .position(|&a| a == k)
                                .ok_or_else(|| format!("{} master color outside palette", p.name))?
                                as u8;
                        }
                    }
                    Ok(c)
                })
                .transpose()
        })
        .collect::<Result<Vec<_>>>()?;
    if r.island_limit > 64 || (!r.layer_first && r.island_limit > 0) {
        return Err("island_limit requires layer_first and must be <=64".into());
    }
    let repaired = cutout::repair(&base, &mut owners, r.island_limit);
    fs::create_dir_all(out).map_err(|e| e.to_string())?;
    save(&base, out.join("base.png"))?;
    save(&base.upscale_nearest(2)?, out.join("base_2x.png"))?;
    let report = validate_png_file(out.join("base.png"), limit)?;
    if !report.passed {
        return Err("invalid base.png".into());
    }
    let mut summary = json!({"out_dir":out,"base":report,"palette":base.palette().colors().iter().skip(1).map(|k|format!("#{:02x}{:02x}{:02x}",k.r,k.g,k.b)).collect::<Vec<_>>()});
    summary["layer_first"] = json!(r.layer_first);
    summary["layer_colors"] = json!(r.layer_colors);
    summary["reassigned"] = json!(repaired);
    let library = poses(&r, &base, out, stage)?;
    let mut probes = Probes::new();
    let mut details = vec![];
    for (i, p) in r.parts.iter().enumerate() {
        for (name, check) in &p.detail_checks {
            if !valid_name(name)
                || r.pose_sheet.is_none()
                || p.effect
                || p.identity.is_some()
                || r.clips.values().any(|c| c.pose_keys.is_empty())
            {
                return Err(format!("{}: detail_checks require named checks on pose_sheet actors, pose_keys and no identity override",p.name));
            }
            if stage == Stage::Extract {
                continue;
            }
            if probes.len() >= 64 {
                return Err("at most 64 detail checks".into());
            }
            let samples = check
                .prepare(&library, &p.name)
                .map_err(|e| format!("{}.{name}: {e}", p.name))?;
            for (label, sample) in &samples {
                let comparison = sample.compare(&samples["rest"]);
                details.push(json!({"part":p.name,"detail":name,"pose":label,"min_pct":check.min_pct,"comparison":comparison}));
            }
            probes.insert((i, name.clone()), samples);
        }
    }
    if !details.is_empty() {
        write(out.join("details.json"), &json!({"checks":details}))?;
        summary["detail_reviews"] = json!(details
            .iter()
            .filter(|d| d["comparison"]["review"] == true)
            .count());
    }
    if let Some(sheet) = &r.pose_sheet {
        summary["poses"] = json!(sheet.poses.keys().collect::<Vec<_>>());
    }
    write(out.join("extract.json"), &summary)?;
    if stage != Stage::Extract {
        let mut parts = if let Some(rest) = library.get("rest") {
            r.parts
                .iter()
                .map(|p| {
                    if p.effect {
                        if p.pivot.is_none() {
                            return Err("effect requires pivot".into());
                        }
                        blank(&base, base.width(), base.height())
                    } else {
                        Ok(rest[&p.name].image.clone())
                    }
                })
                .collect::<Result<Vec<_>>>()?
        } else {
            split(&base, &r.parts, owners, &masters)?
        };
        let mut snapped = BTreeMap::new();
        for (i, p) in r.parts.iter().enumerate() {
            if let Some(opt) = &p.silhouette {
                snapped.insert(&p.name, cutout::silhouette::snap(&mut parts, i, opt)?);
            }
        }
        let mut front = vec![false; base.pixels().len()];
        let mut composite = vec![0u8; front.len()];
        let mut inspections = BTreeMap::new();
        let mut restored = BTreeMap::new();
        let mut rejected = vec![];
        for (id, (p, c)) in r.parts.iter().zip(&mut parts).enumerate().rev() {
            if p.effect {
                continue;
            }
            let defaults = cutout::silhouette::Silhouette::default();
            let opt = p.silhouette.as_ref().unwrap_or(&defaults);
            let mut delta = c.clone();
            let mut report = if let (Some(m), Some(reference)) = (&p.master, &masters[id]) {
                cutout::silhouette::complete_from_master(
                    c,
                    &front,
                    opt,
                    reference,
                    m.check_only,
                    m.max_area_loss_pct.unwrap_or(0.),
                    m.min_contour_match_pct.unwrap_or(100.),
                )?
            } else {
                cutout::silhouette::complete(c, &front, opt)?
            };
            if c.pixels().iter().all(|&k| k == 0) {
                report.passed = false;
            }
            report.snapped = snapped.get(&p.name).copied().unwrap_or(0);
            if opt.restore || p.master.is_some() {
                save(&delta, out.join(format!("before_{}.png", p.name)))?;
                for (n, k) in delta.pixels_mut().iter_mut().enumerate() {
                    *k = if *k != c.pixels()[n] && front[n] {
                        c.pixels()[n]
                    } else {
                        0
                    };
                }
                save(&delta, out.join(format!("restored_{}.png", p.name)))?;
                restored.insert(id, delta);
            }
            if !report.passed {
                rejected.push(&p.name);
            }
            inspections.insert(&p.name, report);
            for (n, &k) in c.pixels().iter().enumerate() {
                if !front[n] && k != 0 {
                    composite[n] = k;
                    front[n] = true;
                }
            }
        }
        if composite != base.pixels() {
            return Err("silhouette changed visible rest pixels".into());
        }
        write(out.join("silhouettes.json"), &json!(inspections))?;
        summary["silhouettes"] = json!(inspections);
        if !rejected.is_empty() {
            return Err(format!(
                "independent part checks failed for {rejected:?}; see silhouettes.json"
            ));
        }
        let mut normals = Vec::new();
        for (p, c) in r.parts.iter().zip(&parts) {
            if p.normal.is_some() && p.tones.is_empty() {
                return Err("normal requires tones".into());
            }
            let map = p.normal.as_ref().map(|opt| opt.bake(c)).transpose()?;
            if let Some(m) = &map {
                save(&m.image, out.join(format!("normal_{}.png", p.name)))?;
            }
            normals.push(map);
            if !p.tones.is_empty() {
                if p.fixed || p.protect || p.effect {
                    return Err("tones require a movable actor part".into());
                }
                cutout::Tones::check_all(&p.tones, base.palette().colors().len())?;
                for (label, image) in ["base", "shadow", "highlight"]
                    .into_iter()
                    .zip(cutout::Tones::split(c, &p.tones))
                {
                    save(&image, out.join(format!("tone_{}_{}.png", p.name, label)))?;
                }
            }
            save(c, out.join(format!("part_{}.png", p.name)))?;
        }
        summary["layers"] = json!(r.parts.iter().map(|p| &p.name).collect::<Vec<_>>());
        write(
            out.join("layers.json"),
            &json!({"parts":r.parts,"rest_matches":true}),
        )?;
        if stage != Stage::Layers {
            let mut decisions = BTreeMap::new();
            let rotating: Vec<_> = r
                .parts
                .iter()
                .filter(|p| p.pose_rotate)
                .map(|p| p.name.as_str())
                .collect();
            for (name, clip) in &mut r.clips {
                check_poses(clip, &library, &r.parts)?;
                if let Some(config) = &clip.auto_inbetweens {
                    let log = pose::insert_keys(&library, &mut clip.pose_keys, config, &rotating)?;
                    decisions.insert(name.clone(), log);
                }
            }
            if !decisions.is_empty() {
                write(out.join("inbetweens.json"), &json!(decisions))?;
                summary["inbetweens"] = json!(decisions);
            }
            if !library.is_empty() {
                let mut guides = BTreeMap::new();
                for (label, group) in &library {
                    guides.insert(
                        label,
                        group
                            .iter()
                            .map(|(n, l)| (n, json!({"pivot":l.pivot,"angle":l.angle})))
                            .collect::<BTreeMap<_, _>>(),
                    );
                }
                write(
                    out.join("poses.json"),
                    &json!({"guides":guides,"timelines":r.clips.iter().map(|(n,c)|(n,&c.pose_keys)).collect::<BTreeMap<_,_>>() }),
                )?;
            }
            let rig = Rig::new(&r.parts, parts, restored)?;
            let mut counts = BTreeMap::new();
            for (p, layer) in r.parts.iter().zip(&rig.backing) {
                if let Some(c) = layer {
                    save(c, out.join(format!("hidden_{}.png", p.name)))?;
                    counts.insert(&p.name, c.pixels().iter().filter(|&&v| v != 0).count());
                }
            }
            summary["underpaint"] = json!(counts);
            write(
                out.join("rig.json"),
                &json!({"parts":r.parts,"pivots":rig.pivots,"underpaint":counts,"size":[base.width(),base.height()]}),
            )?;
            summary["pivots"] = json!(rig.pivots);
            if stage == Stage::Animate {
                if r.clips.is_empty() || r.clips.len() > 16 {
                    return Err("provide 1..16 clips".into());
                }
                for (name, clip) in &r.clips {
                    if !valid_name(name) {
                        return Err("invalid clip name".into());
                    }
                    summary["clips"][name] = rig
                        .animate(&base, clip, &library, &probes, &normals, &out.join(name))
                        .map_err(|e| format!("{name}: {e}"))?;
                }
            }
        }
    }
    println!("{summary}");
    Ok(())
}
