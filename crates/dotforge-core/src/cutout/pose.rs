//! Palette-locked pose cells, guided ownership and rigid in-between transforms.
pub mod detail;
use super::XY;
use crate::{quantize::RgbaImage, IndexedCanvas as Canvas};
use serde::{Deserialize, Serialize};
use std::collections::BTreeMap;
use std::path::PathBuf;

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Sheet {
    pub source: PathBuf,
    pub extra_source: Option<PathBuf>,
    pub grid: [u32; 2],
    pub poses: BTreeMap<String, Cell>,
    #[serde(default)]
    pub overlap: u8,
}
#[derive(Deserialize, Clone)]
#[serde(deny_unknown_fields)]
pub struct Cell {
    #[serde(default)]
    pub extra: bool,
    pub cell: Option<u32>,
    pub width: Option<u32>,
    #[serde(default)]
    pub offset: XY,
    #[serde(default)]
    pub bones: BTreeMap<String, Vec<XY>>,
}
#[derive(Deserialize, Serialize, Clone)]
#[serde(deny_unknown_fields)]
pub struct Key {
    pub frame: usize,
    pub pose: String,
    #[serde(default)]
    pub hold: bool,
    pub switch: Option<f32>,
    #[serde(default)]
    pub variants: BTreeMap<String, String>,
}
pub struct Layer {
    pub image: Canvas,
    pub pivot: XY,
    pub angle: f32,
}
pub type Library = BTreeMap<String, BTreeMap<String, Layer>>;

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Inbetweens {
    pub threshold: f32,
    pub candidates: Vec<String>,
}

#[derive(Serialize)]
pub struct Decision {
    from: usize,
    to: usize,
    change: f32,
    peak_after: f32,
    inserted: Option<String>,
    frame: Option<usize>,
}

/// RMS displacement in pixels. Turning parts contribute a 24px direction marker.
/// Only accept an actual drawing that reduces the larger of the two new steps.
pub fn insert_keys(
    lib: &Library,
    keys: &mut Vec<Key>,
    config: &Inbetweens,
    rotating: &[&str],
) -> Result<Vec<Decision>, String> {
    if keys.is_empty()
        || config.threshold <= 0.
        || !config.threshold.is_finite()
        || config.candidates.len() > 64
        || config.candidates.iter().any(|n| !lib.contains_key(n))
        || keys.windows(2).any(|k| k[1].frame <= k[0].frame)
    {
        return Err("invalid auto_inbetweens threshold, keys or candidates".into());
    }
    let names = lib.get("rest").ok_or("missing rest")?;
    let distance = |a: &Key, b: &Key| -> Result<f32, String> {
        let mut sum = 0.;
        for name in names.keys() {
            let layer = |k: &Key| {
                lib.get(k.variants.get(name).unwrap_or(&k.pose))
                    .and_then(|m| m.get(name))
                    .ok_or("unknown pose guide")
            };
            let (x, y) = (layer(a)?, layer(b)?);
            for i in 0..2 {
                sum += (x.pivot[i] as f32 - y.pivot[i] as f32).powi(2);
            }
            if rotating.contains(&name.as_str()) {
                sum += (48. * ((x.angle - y.angle) * 0.5).sin()).powi(2);
            }
        }
        Ok((sum / names.len().max(1) as f32).sqrt())
    };
    let mut expanded = vec![keys[0].clone()];
    let mut log = vec![];
    for pair in keys.windows(2) {
        let (a, b) = (&pair[0], &pair[1]);
        let change = distance(a, b)?;
        let mut best = change;
        let mut selected = None;
        if !a.hold && b.frame - a.frame >= 2 && change >= config.threshold {
            for label in &config.candidates {
                if label == &a.pose || label == &b.pose {
                    continue;
                }
                let key = Key {
                    frame: a.frame + (b.frame - a.frame).div_ceil(2),
                    pose: label.clone(),
                    hold: false,
                    switch: None,
                    variants: BTreeMap::new(),
                };
                let peak = distance(a, &key)?.max(distance(&key, b)?);
                if peak < best {
                    best = peak;
                    selected = Some(key);
                }
            }
        }
        log.push(Decision {
            from: a.frame,
            to: b.frame,
            change,
            peak_after: best,
            inserted: selected.as_ref().map(|k| k.pose.clone()),
            frame: selected.as_ref().map(|k| k.frame),
        });
        if let Some(key) = selected {
            expanded.push(key);
        }
        expanded.push(b.clone());
    }
    *keys = expanded;
    Ok(log)
}

/// Reuse the rest skeleton for nearby poses; explicit strokes override individual bones.
pub fn inherit(
    rest: &Canvas,
    image: &Canvas,
    template: &Cell,
    cell: &mut Cell,
) -> Result<(), String> {
    fn bounds(c: &Canvas) -> Result<[XY; 2], String> {
        let w = c.width() as usize;
        let mut lo = [i32::MAX; 2];
        let mut hi = [0; 2];
        for (i, _) in c.pixels().iter().enumerate().filter(|(_, k)| **k != 0) {
            let xy = [(i % w) as i32, (i / w) as i32];
            for d in 0..2 {
                lo[d] = lo[d].min(xy[d]);
                hi[d] = hi[d].max(xy[d]);
            }
        }
        if lo[0] == i32::MAX {
            return Err("empty pose cell".into());
        }
        Ok([lo, hi])
    }
    let [a, b] = bounds(rest)?;
    let [u, v] = bounds(image)?;
    for (name, stroke) in &template.bones {
        if cell.bones.contains_key(name) {
            continue;
        }
        let mapped = stroke
            .iter()
            .map(|pt| {
                std::array::from_fn(|d| {
                    let t =
                        ((pt[d] as f32 - a[d] as f32) / (b[d] - a[d]).max(1) as f32).clamp(0., 1.);
                    u[d] + ((v[d] - u[d]) as f32 * t).round() as i32
                })
            })
            .collect();
        cell.bones.insert(name.clone(), mapped);
    }
    Ok(())
}

/// Preserve 8-connected source edges lost to rounding in an inverse rigid rotation.
pub fn bridge(src: &Canvas, dst: &mut Canvas, bone: crate::rig::Bone) -> usize {
    let w = src.width() as usize;
    let mut count = 0;
    let map = |i: usize| {
        bone.map(crate::rig::Pt((i % w) as f32, (i / w) as f32))
            .pixel()
    };
    for (i, &k) in src.pixels().iter().enumerate() {
        if k == 0 {
            continue;
        }
        let (x, y) = map(i);
        let mut put = |x, y| {
            if dst.get_pixel(x, y) == Some(0) {
                dst.set_pixel(x, y, k);
                count += 1;
            }
        };
        put(x, y);
        for j in super::neighbors(i, w, src.pixels().len(), true) {
            if j <= i || src.pixels()[j] == 0 {
                continue;
            }
            let (u, v) = map(j);
            if (u - x).abs().max((v - y).abs()) == 2 {
                put((u + x) / 2, (v + y) / 2);
            }
        }
    }
    count
}

/// Row-major crop. Place the entire cell at the native offset and reject lost ink.
pub fn sample(
    base: &Canvas,
    img: &RgbaImage,
    grid: [u32; 2],
    id: u32,
    width: Option<u32>,
    offset: XY,
    threshold: u8,
) -> Result<Canvas, String> {
    let [cols, rows] = grid;
    if cols == 0
        || rows == 0
        || cols > img.width
        || rows > img.height
        || img.width % cols != 0
        || img.height % rows != 0
        || id / cols >= rows
    {
        return Err("invalid pose grid or cell".into());
    }
    let (w, h) = (img.width / cols, img.height / rows);
    let (sx, sy) = (id % cols * w, id / cols * h);
    let dw = width.unwrap_or(w);
    if dw == 0 || dw > 512 || offset.iter().any(|x| x.unsigned_abs() > 512) {
        return Err("invalid pose width or offset".into());
    }
    let dh = (dw as u64 * h as u64 + w as u64 / 2) / w as u64;
    if !(1..=512).contains(&dh) {
        return Err("invalid scaled pose height".into());
    }
    let mut out = base.clone();
    out.pixels_mut().fill(0);
    let mut votes = [0u8; 256];
    for y in 0..dh as u32 {
        for x in 0..dw {
            let mut winner = 0;
            let mut best = 0;
            let mut samples = [0; 9];
            for j in 0..3 {
                for i in 0..3 {
                    let u = ((6 * x + 2 * i + 1) as u64 * w as u64 / (6 * dw) as u64) as u32;
                    let v = ((6 * y + 2 * j + 1) as u64 * h as u64 / (6 * dh)) as u32;
                    let a = img.get(sx + u, sy + v);
                    let k = if a.a < threshold.max(1) {
                        0
                    } else {
                        base.palette().nearest_opaque(a)
                    };
                    samples[(3 * j + i) as usize] = k;
                    votes[k as usize] += 1;
                    if votes[k as usize] > best {
                        winner = k;
                        best = votes[k as usize];
                    }
                }
            }
            for k in samples {
                votes[k as usize] = 0;
            }
            if winner != 0 {
                let (u, v) = (x as i32 + offset[0], y as i32 + offset[1]);
                if out.get_pixel(u, v).is_none() {
                    return Err(format!("cell {id} clipped at {u},{v}"));
                }
                out.set_pixel(u, v, winner);
            }
        }
    }
    Ok(out)
}

fn dist(p: XY, a: XY, b: XY) -> f32 {
    let (x, y) = ((p[0] - a[0]) as f32, (p[1] - a[1]) as f32);
    let (u, v) = ((b[0] - a[0]) as f32, (b[1] - a[1]) as f32);
    let t = ((x * u + y * v) / (u * u + v * v).max(1.)).clamp(0., 1.);
    (x - t * u).powi(2) + (y - t * v).powi(2)
}
/// Guides are in composited native coordinates. Ties favor the front part.
pub fn split(
    image: &Canvas,
    cell: &Cell,
    names: &[&str],
    overlap: u8,
) -> Result<BTreeMap<String, Layer>, String> {
    if overlap > 8 || names.is_empty() || names.len() != cell.bones.len() {
        return Err("expected one guide per actor and overlap <=8".into());
    }
    let mut layers = vec![];
    for &name in names {
        let points = cell
            .bones
            .get(name)
            .ok_or_else(|| format!("missing bone {name}"))?;
        if !(1..=32).contains(&points.len())
            || points.iter().any(|&[x, y]| image.get_pixel(x, y).is_none())
        {
            return Err(format!("invalid bone {name}"));
        }
        let [x, y] = points[0];
        let [u, v] = *points.get(1).unwrap_or(&points[0]);
        let mut c = image.clone();
        c.pixels_mut().fill(0);
        layers.push(Layer {
            image: c,
            pivot: [x, y],
            angle: ((v - y) as f32).atan2((u - x) as f32),
        });
    }
    let w = image.width() as usize;
    let mut owner = vec![None; image.pixels().len()];
    for (i, &k) in image.pixels().iter().enumerate() {
        if k == 0 {
            continue;
        }
        let p = [(i % w) as i32, (i / w) as i32];
        let mut best = f32::INFINITY;
        for (j, &name) in names.iter().enumerate() {
            let s = &cell.bones[name];
            let d = s
                .windows(2)
                .map(|v| dist(p, v[0], v[1]))
                .fold(dist(p, s[0], s[0]), f32::min);
            if d <= best {
                best = d;
                owner[i] = Some(j);
            }
        }
    }
    for (i, o) in owner.iter().enumerate() {
        if let Some(id) = *o {
            layers[id].image.pixels_mut()[i] = image.pixels()[i];
        }
    }
    let mut out = BTreeMap::new();
    for (id, (name, mut layer)) in names.iter().zip(layers).enumerate() {
        let c = &mut layer.image;
        if c.pixels().iter().all(|&k| k == 0) {
            return Err(format!("empty pose part {name}"));
        }
        // Extend only behind nearer parts, never into the transparent background.
        for _ in 0..overlap {
            let prev = c.pixels().to_vec();
            for (n, o) in owner.iter().enumerate() {
                if prev[n] == 0 && o.is_some_and(|j| j > id) {
                    if let Some(k) = super::neighbors(n, w, prev.len(), false)
                        .map(|i| prev[i])
                        .find(|&k| k != 0)
                    {
                        c.pixels_mut()[n] = k;
                    }
                }
            }
        }
        out.insert(name.to_string(), layer);
    }
    Ok(out)
}

pub struct Tween<'a> {
    pub pose: &'a str,
    pub layer: &'a Layer,
    pub target: XY,
    pub turn: f32,
}
/// Switch the drawing discretely. Interpolate the pivot and shortest angular path only.
pub fn tween<'a>(
    lib: &'a Library,
    keys: &'a [Key],
    frame: usize,
    name: &str,
    rotate: bool,
) -> Result<Tween<'a>, String> {
    let j = keys.partition_point(|k| k.frame <= frame);
    let a = keys
        .get(j.checked_sub(1).ok_or("pose keys must start at zero")?)
        .ok_or("empty pose keys")?;
    let b = keys.get(j).unwrap_or(a);
    let t = if a.hold || b.frame == a.frame {
        0.
    } else {
        (frame - a.frame) as f32 / (b.frame - a.frame) as f32
    };
    let find = |k: &'a Key| -> Result<(&'a str, &'a Layer), String> {
        let label = k.variants.get(name).unwrap_or(&k.pose);
        Ok((
            label,
            lib.get(label)
                .and_then(|m| m.get(name))
                .ok_or_else(|| format!("unknown pose or part {label}/{name}"))?,
        ))
    };
    let left = find(a)?;
    let right = find(b)?;
    let on_left = t < a.switch.unwrap_or(0.5);
    let (pose, layer) = if on_left { left } else { right };
    let target = std::array::from_fn(|i| {
        (left.1.pivot[i] as f32 + (right.1.pivot[i] - left.1.pivot[i]) as f32 * t).round() as i32
    });
    let d = right.1.angle - left.1.angle;
    let turn = if rotate {
        d.sin().atan2(d.cos()) * if on_left { t } else { t - 1. }
    } else {
        0.
    };
    Ok(Tween {
        pose,
        layer,
        target,
        turn,
    })
}
