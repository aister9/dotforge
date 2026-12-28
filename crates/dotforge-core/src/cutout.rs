//! Layer-first raster ownership, occluded joint patches and indexed lighting.
use crate::{quantize::RgbaImage, IndexedCanvas as Canvas};
use serde::{Deserialize, Serialize};
use std::collections::VecDeque;
use std::path::PathBuf;

pub mod silhouette;
pub mod pose;
pub type XY = [i32; 2];

/// Even-odd membership on the original sample grid.
pub fn inside(poly: &[XY], x: f64, y: f64) -> bool {
    let mut hit = false;
    for (a, b) in poly.iter().zip(poly.iter().cycle().skip(1)) {
        let [ax, ay] = a.map(f64::from);
        let [bx, by] = b.map(f64::from);
        if (ay > y) != (by > y) && x < ax + (y - ay) * (bx - ax) / (by - ay) {
            hit = !hit;
        }
    }
    hit
}

/// Propagate the sampled owner to outline / edit pixels only.
pub fn extend(base: &Canvas, owners: &mut [Option<usize>]) {
    let w = base.width() as usize;
    let mut queue = VecDeque::new();
    for (n, o) in owners.iter().enumerate() {
        if o.is_some() {
            queue.push_back(n)
        }
    }
    while let Some(n) = queue.pop_front() {
        for m in neighbors(n, w, owners.len(), false) {
            if owners[m].is_none() && base.pixels()[m] != 0 {
                owners[m] = owners[n];
                queue.push_back(m);
            }
        }
    }
}
fn neighbors(n: usize, w: usize, len: usize, diag: bool) -> impl Iterator<Item = usize> {
    let x = (n % w) as i32;
    let y = (n / w) as i32;
    (-1i32..=1).flat_map(move |i| {
        (-1i32..=1).filter_map(move |j| {
            if (i == 0 && j == 0)
                || (!diag && i * j != 0)
                || x + i < 0
                || x + i >= w as i32
                || y + j < 0
            {
                return None;
            }
            let m = (y + j) as usize * w + (x + i) as usize;
            (m < len).then_some(m)
        })
    })
}
/// Pixels outside the largest 8-connected character island.
pub fn detached(c: &Canvas) -> usize {
    let mut seen = vec![false; c.pixels().len()];
    let mut stack = Vec::new();
    let mut total = 0;
    let mut largest = 0;
    for (n, &v) in c.pixels().iter().enumerate() {
        if v == 0 || seen[n] {
            continue;
        }
        seen[n] = true;
        stack.push(n);
        let mut count = 0;
        while let Some(i) = stack.pop() {
            count += 1;
            for j in neighbors(i, c.width() as usize, seen.len(), true) {
                if !seen[j] && c.pixels()[j] != 0 {
                    seen[j] = true;
                    stack.push(j);
                }
            }
        }
        largest = largest.max(count);
        total += count;
    }
    total - largest
}

#[derive(Serialize, Deserialize, Debug)]
#[serde(deny_unknown_fields)]
pub struct Patch {
    pub source: PathBuf,
    pub crop: [u32; 4],
}
#[derive(Serialize, Deserialize, Debug)]
#[serde(deny_unknown_fields)]
pub struct Joint {
    pub radius: i32,
    #[serde(default)]
    pub overlap: i32,
    pub patch: Option<Patch>,
    pub ink: Option<u8>,
}
/// Return a backing layer, never visible in the rest pose.
/// Only the two members of a joint can donate coverage.
pub fn underpaint(
    moving: &Canvas,
    other: &Canvas,
    [cx, cy]: XY,
    j: &Joint,
) -> Result<Canvas, String> {
    let r = j.overlap;
    if !(1..=16).contains(&j.radius) || !(0..=24).contains(&r) {
        return Err("radius 1..16, overlap 0..24".into());
    }
    if j.ink
        .is_some_and(|v| v == 0 || v as usize >= moving.palette().colors().len())
    {
        return Err("invalid joint ink".into());
    }
    let mut dst = Canvas::new(moving.width(), moving.height(), moving.palette().clone(), 0)?;
    if r == 0 {
        if j.patch.is_some() || j.ink.is_some() {
            return Err("patch/ink requires overlap".into());
        }
        return Ok(dst);
    }
    let atlas = if let Some(p) = &j.patch {
        let a = RgbaImage::load_png(&p.source)?;
        let [x, y, w, h] = p.crop;
        if w == 0
            || h == 0
            || x.checked_add(w).is_none_or(|v| v > a.width)
            || y.checked_add(h).is_none_or(|v| v > a.height)
        {
            return Err("patch crop outside source".into());
        }
        Some((a, p.crop))
    } else {
        None
    };
    let mut donors = vec![];
    for y in cy - r..=cy + r {
        for x in cx - r..=cx + r {
            if let Some(k) = moving.get_pixel(x, y).filter(|&v| v != 0) {
                donors.push((x, y, k));
            }
        }
    }
    if donors.is_empty() {
        return Err("joint has no local pixels; check pivot/overlap".into());
    }
    for y in cy - r..=cy + r {
        for x in cx - r..=cx + r {
            if (x - cx).pow(2) + (y - cy).pow(2) > r * r
                || moving.get_pixel(x, y) != Some(0)
                || other.get_pixel(x, y) == Some(0)
            {
                continue;
            }
            let from_patch = atlas.as_ref().and_then(|(a, [ox, oy, w, h])| {
                let uv = |v: i32, dim: u32| {
                    ((2 * v + 1) as u64 * dim as u64 / (4 * r + 2) as u64) as u32
                };
                let k = a.get(*ox + uv(x - cx + r, *w), *oy + uv(y - cy + r, *h));
                (k.a >= 128).then(|| moving.palette().nearest_opaque(k))
            });
            let k = from_patch.or(j.ink).unwrap_or_else(|| {
                donors
                    .iter()
                    .min_by_key(|&&(u, v, _)| (x - u).pow(2) + (y - v).pow(2))
                    .unwrap()
                    .2
            });
            dst.set_pixel(x, y, k);
        }
    }
    Ok(dst)
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Light {
    pub direction: [f32; 2],
    pub ramps: Vec<Vec<u8>>,
    #[serde(default)]
    pub flashes: Vec<Flash>,
}
#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Flash {
    pub frame: usize,
    pub position: XY,
    pub radius: u32,
    pub duration: usize,
    pub strength: f32,
    pub rim: Option<u8>,
}

/// A foreground silhouette, in the receiver's screen-space pixel grid.
pub struct Occluder<'a> {
    pub mask: &'a Canvas,
    pub rule: &'a Shadow,
}
#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Shadow {
    pub caster: String,
    pub receiver: String,
    pub distance: f32,
    pub radius: i32,
    pub cast: f32,
    pub ao: f32,
}
impl Shadow {
    pub fn check(&self) -> Result<(), String> {
        if self.caster == self.receiver
            || !(0.0..=32.).contains(&self.distance)
            || !(1..=12).contains(&self.radius)
            || !(0.0..=2.).contains(&self.cast)
            || !(0.0..=6.).contains(&self.ao)
        {
            return Err(
                "shadows need distinct parts, distance 0..32, radius 1..12, cast 0..2 and ao 0..6"
                    .into(),
            );
        }
        Ok(())
    }
}
impl Occluder<'_> {
    fn covers(&self, x: i32, y: i32) -> bool {
        self.mask.get_pixel(x, y).unwrap_or(0) != 0
    }
    // Trace to the caster plane. Bilinear coverage softens the moving edge;
    // no RGB interpolation is used on the sprite.
    fn project(&self, x: i32, y: i32, u: f32, v: f32, d: f32) -> f32 {
        if self.rule.cast == 0. || d < 0.001 {
            return 0.;
        }
        let t = self.rule.distance / d;
        let (px, py) = (x as f32 + u * t, y as f32 + v * t);
        let (a, b) = (px.floor() as i32, py.floor() as i32);
        let (fx, fy) = (px - a as f32, py - b as f32);
        let row = |j| {
            (1. - fx) * u8::from(self.covers(a, j)) as f32
                + fx * u8::from(self.covers(a + 1, j)) as f32
        };
        self.rule.cast * ((1. - fy) * row(b) + fy * row(b + 1))
    }
    // Estimate local occlusion from radially weighted coverage, not light direction.
    fn contact(&self, x: i32, y: i32) -> f32 {
        if self.rule.ao == 0. {
            return 0.;
        }
        let r = self.rule.radius;
        let (mut total, mut hit) = (0, 0);
        for j in -r..=r {
            for i in -r..=r {
                let w = r * r + 1 - i * i - j * j;
                if w > 0 && (i != 0 || j != 0) {
                    total += w;
                    if self.covers(x + i, y + j) {
                        hit += w;
                    }
                }
            }
        }
        self.rule.ao * hit as f32 / total as f32
    }
}

impl Light {
    pub fn check(&self, n: usize, frames: usize) -> Result<(), String> {
        let [x, y] = self.direction;
        let mut seen = [false; 256];
        if !x.hypot(y).is_finite()
            || x.hypot(y) < 0.001
            || self.ramps.is_empty()
            || self.ramps.iter().any(|r| {
                r.len() < 2
                    || r.iter().any(|&k| {
                        k == 0 || k as usize >= n || std::mem::replace(&mut seen[k as usize], true)
                    })
            })
        {
            return Err("need a direction and disjoint opaque palette ramps".into());
        }
        if self.flashes.len() > 16
            || self.flashes.iter().any(|f| {
                f.frame >= frames
                    || f.rim.is_some_and(|k| k == 0 || k as usize >= n)
                    || f.duration == 0
                    || f.duration > frames
                    || f.radius == 0
                    || !(0.0..=4.0).contains(&f.strength)
            })
        {
            return Err("invalid character flash".into());
        }
        Ok(())
    }
    /// Approximate outward normals from a 7x7 silhouette. Compare current
    /// incidence to rest incidence rather than re-shading the original twice.
    pub fn apply(&self, c: &mut Canvas, turn: f32, frame: usize) -> usize {
        self.apply_shadowed(c, turn, frame, &[])
    }
    pub fn apply_shadowed(
        &self,
        c: &mut Canvas,
        turn: f32,
        frame: usize,
        casters: &[Occluder<'_>],
    ) -> usize {
        let mut map = [None; 256];
        for ramp in &self.ramps {
            for (i, &k) in ramp.iter().enumerate() {
                map[k as usize] = Some((ramp, i))
            }
        }
        let [dx, dy] = self.direction;
        let norm = dx.hypot(dy);
        let (s, co) = turn.sin_cos();
        let mut changes = 0;
        for n in 0..c.pixels().len() {
            let k = c.pixels()[n];
            let Some((ramp, i)) = map[k as usize] else {
                continue;
            };
            let x = n as i32 % c.width() as i32;
            let y = n as i32 / c.width() as i32;
            let (mut nx, mut ny) = (0f32, 0f32);
            for u in -3..=3 {
                for v in -3..=3 {
                    if c.get_pixel(x + u, y + v).unwrap_or(0) == 0 {
                        nx += u as f32;
                        ny += v as f32
                    }
                }
            }
            let len = nx.hypot(ny).max(20.);
            nx /= len;
            ny /= len;
            let mut amount =
                ((nx * (1. - co) - ny * s) * dx + (ny * (1. - co) + nx * s) * dy) / norm;
            let (mut cast, mut contact) = (0f32, 0f32);
            for source in casters {
                cast = cast.max(source.project(x, y, dx, dy, norm));
                contact = contact.max(source.contact(x, y));
            }
            amount -= (cast + contact).min(2.);
            let mut rim = None;
            for flash in &self.flashes {
                if frame < flash.frame || frame - flash.frame >= flash.duration {
                    continue;
                }
                let u = flash.position[0] as f32 - x as f32;
                let v = flash.position[1] as f32 - y as f32;
                let d = u.hypot(v);
                let gain = (1. - d / flash.radius as f32).max(0.)
                    * (1. - (frame - flash.frame) as f32 / flash.duration as f32);
                let mut blocked = 0f32;
                for source in casters {
                    if d > source.rule.distance {
                        blocked = blocked.max(source.project(x, y, u, v, d));
                    }
                }
                let gain = gain * (1. - blocked.min(1.));
                if flash.rim.is_some()
                    && flash.strength * gain * ((nx * u + ny * v) / d.max(1.)) > 1.2
                {
                    rim = flash.rim;
                }
                amount +=
                    flash.strength * gain * (0.38 + 0.62 * ((nx * u + ny * v) / d.max(1.)).max(0.));
            }
            let next = ramp[(i as i32 + (amount.round() as i32).clamp(-2, 2))
                .clamp(0, ramp.len() as i32 - 1) as usize];
            let next = rim.unwrap_or(next);
            c.pixels_mut()[n] = next;
            changes += usize::from(next != k);
        }
        changes
    }
}

/// Reassign small, disconnected mask fragments only along connected sprite pixels.
/// Keep the largest component of every part, including tiny accessories.
pub fn repair(base: &Canvas, owner: &mut [Option<usize>], limit: usize) -> usize {
    if limit == 0 {
        return 0;
    }
    let mut seen = vec![false; owner.len()];
    let mut sizes = std::collections::BTreeMap::new();
    let mut candidates = vec![];
    for n in 0..owner.len() {
        let Some(id) = owner[n] else { continue };
        if seen[n] {
            continue;
        }
        seen[n] = true;
        let mut pixels = vec![n];
        let mut t = 0;
        while t < pixels.len() {
            for m in neighbors(pixels[t], base.width() as usize, owner.len(), true) {
                if !seen[m] && owner[m] == Some(id) {
                    pixels.push(m);
                    seen[m] = true;
                }
            }
            t += 1;
        }
        let max = sizes.entry(id).or_insert(0usize);
        *max = (*max).max(t);
        if t <= limit {
            candidates.push((id, pixels))
        }
    }
    let mut old = vec![];
    for (id, frag) in candidates {
        if frag.len() == sizes[&id] {
            continue;
        }
        for n in frag {
            owner[n] = None;
            old.push((n, id))
        }
    }
    extend(base, owner);
    let mut changed = 0;
    for (n, id) in old {
        if *owner[n].get_or_insert(id) != id {
            changed += 1
        }
    }
    changed
}

/// Material indices are ordered from shadow to highlight. Other inks stay attached.
#[derive(Serialize, Deserialize, Debug)]
#[serde(deny_unknown_fields)]
pub struct Tones {
    pub ramp: Vec<u8>,
    pub base: u8,
    pub travel: f32,
}

impl Tones {
    pub fn check_all(materials: &[Self], colors: usize) -> Result<(), String> {
        let mut used = [false; 256];
        for m in materials {
            if !(0.0..=12.0).contains(&m.travel)
                || m.ramp.len() < 3
                || !m.ramp[1..m.ramp.len() - 1].contains(&m.base)
                || m.ramp.iter().any(|&k| {
                    k == 0 || k as usize >= colors || std::mem::replace(&mut used[k as usize], true)
                })
            {
                return Err(
                    "tones need disjoint opaque ramps, an interior base and travel 0..12".into(),
                );
            }
        }
        Ok(())
    }

    pub fn split(src: &Canvas, materials: &[Self]) -> [Canvas; 3] {
        let mut layers = [src.clone(), src.clone(), src.clone()];
        for layer in &mut layers[1..] {
            layer.pixels_mut().fill(0);
        }
        for m in materials {
            let b = m.ramp.iter().position(|&k| k == m.base).unwrap();
            for (n, &k) in src.pixels().iter().enumerate() {
                if let Some(j) = m.ramp.iter().position(|&v| v == k) {
                    layers[0].pixels_mut()[n] = m.base;
                    if j != b {
                        layers[if j < b { 1 } else { 2 }].pixels_mut()[n] = k;
                    }
                }
            }
        }
        layers
    }

    /// Advect tone ranks in bind space, before the bone transform. Never sample
    /// another material or interpolate actual RGB values.
    pub fn move_masks(&self, dst: &mut Canvas, angle: f32, [x, y]: [f32; 2]) -> usize {
        let (s, c) = angle.sin_cos();
        let scale = self.travel / x.hypot(y);
        let dx = ((c - 1.) * x + s * y) * scale;
        let dy = ((c - 1.) * y - s * x) * scale;
        if dx.hypot(dy) < 0.5 {
            return 0;
        }
        let mut rank = [None; 256];
        for (j, &k) in self.ramp.iter().enumerate() {
            rank[k as usize] = Some(j);
        }
        let [flat, shadow, highlight] = Self::split(dst, std::slice::from_ref(self));
        let src = &flat;
        let mut count = 0;
        for (n, &k) in src.pixels().iter().enumerate() {
            if k != self.base {
                continue;
            }
            let u = n as i32 % src.width() as i32;
            let v = n as i32 / src.width() as i32;
            let at = |a: i32, b: i32| {
                let index = shadow
                    .get_pixel(u + a, v + b)?
                    .max(highlight.get_pixel(u + a, v + b)?);
                rank[if index == 0 {
                    src.get_pixel(u + a, v + b)?
                } else {
                    index
                } as usize]
            };
            let j = at(0, 0).unwrap();
            // Stop at the nearest material boundary. A small cross vote suppresses
            // isolated dots, while retaining fine detail at small displacements.
            let steps = dx.abs().max(dy.abs()).round() as i32;
            let (mut a, mut b) = (0, 0);
            for t in 1..=steps {
                let f = -(t as f32) / steps as f32;
                let p = ((dx * f).round() as i32, (dy * f).round() as i32);
                if at(p.0, p.1).is_none() {
                    break;
                }
                (a, b) = p;
            }
            let center = at(a, b).unwrap();
            let mut next = center;
            if (a, b) != (0, 0) {
                let mut votes = [0u8; 256];
                for (h, l) in [(1, 0), (-1, 0), (0, 1), (0, -1)] {
                    if let Some(r) = at(a + h, b + l) {
                        votes[r] += 1;
                        if votes[r] >= 3 {
                            next = r;
                        }
                    }
                }
            }
            if next != j {
                dst.pixels_mut()[n] = self.ramp[next];
                count += 1;
            }
        }
        count
    }
}

/// Rest-space convex surface inferred from the opaque silhouette.
/// The normal data has its own palette, independent of the sprite's inks.
#[derive(Serialize, Deserialize, Debug)]
#[serde(deny_unknown_fields)]
pub struct Normal {
    pub radius: u8,
    pub strength: f32,
}

pub struct NormalMap {
    pub image: Canvas,
    vectors: Vec<[f32; 3]>,
}
impl Normal {
    pub fn bake(&self, src: &Canvas) -> Result<NormalMap, String> {
        use crate::{Palette, Rgba8};
        if !(2..=16).contains(&self.radius) || !(0.0..=4.0).contains(&self.strength) {
            return Err("normal requires radius 2..16 and strength 0..4".into());
        }
        let mut vectors = vec![[0., 0., 0.], [0., 0., 1.]];
        for (slope, steps) in [(0.38f32, 8), (0.72, 12), (0.96, 16)] {
            for i in 0..steps {
                let (s, c) = (std::f32::consts::TAU * i as f32 / steps as f32).sin_cos();
                vectors.push([slope * c, slope * s, (1. - slope * slope).sqrt()]);
            }
        }
        let mut colors = vec![Rgba8::TRANSPARENT];
        let byte = |a: f32| ((a + 1.) * 127.5).round() as u8;
        for &[x, y, z] in &vectors[1..] {
            colors.push(Rgba8::rgb(byte(x), byte(y), byte(z)));
        }
        let mut image = Canvas::new(
            src.width(),
            src.height(),
            Palette::new("normal", colors, 38, Some(0))?,
            0,
        )?;
        let r = i32::from(self.radius);
        // Weighted first moment of missing coverage. The kernel follows bends
        // without reading painted spots or shadows as dents in the surface.
        let mut taps = Vec::new();
        let mut half = 0.;
        for j in -r..=r {
            for i in -r..=r {
                let weight = (r * r - i * i - j * j).max(0) as f32;
                if weight > 0. {
                    taps.push((i, j, weight));
                    half += i.max(0) as f32 * weight;
                }
            }
        }
        for (n, &ink) in src.pixels().iter().enumerate() {
            if ink == 0 {
                continue;
            }
            let x = (n % src.width() as usize) as i32;
            let y = (n / src.width() as usize) as i32;
            let (mut u, mut v) = (0., 0.);
            for &(a, b, w) in &taps {
                if src.get_pixel(x + a, y + b).unwrap_or(0) == 0 {
                    u += a as f32 * w;
                    v += b as f32 * w;
                }
            }
            let len = u.hypot(v);
            let slope = (len / half).sqrt().min(0.96);
            let z = (1. - slope * slope).sqrt();
            let (nx, ny) = (u * slope / len.max(1.), v * slope / len.max(1.));
            let mut best = -1.;
            for (index, &[a, b, c]) in vectors.iter().enumerate().skip(1) {
                let score = nx * a + ny * b + z * c;
                if score > best {
                    best = score;
                    image.pixels_mut()[n] = index as u8;
                }
            }
        }
        Ok(NormalMap { image, vectors })
    }
}
impl NormalMap {
    pub fn shade(
        &self,
        dst: &mut Canvas,
        tones: &[Tones],
        angle: f32,
        [x, y]: [f32; 2],
        strength: f32,
    ) -> usize {
        let (s, c) = angle.sin_cos();
        let norm = x.hypot(y);
        let (x, y) = (x / norm, y / norm);
        let (lx, ly) = (c * x + s * y, c * y - s * x);
        let mut lookup = [None; 256];
        for t in tones {
            let base = t.ramp.iter().position(|&k| k == t.base).unwrap();
            for (i, &ink) in t.ramp.iter().enumerate() {
                lookup[ink as usize] = Some((t, base, i));
            }
        }
        let mut count = 0;
        for (k, &id) in dst.pixels_mut().iter_mut().zip(self.image.pixels()) {
            let Some((t, b, i)) = lookup[*k as usize] else {
                continue;
            };
            if id == 0 {
                continue;
            }
            let [u, v, z] = self.vectors[id as usize];
            // Wrapped diffuse plus a narrow front-facing lobe. Anchor to the
            // authored tone at rest, then quantize only once to the material ramp.
            let light = |a: f32, b: f32| {
                let dot = u * a + v * b;
                let diffuse = (0.85 * dot + 0.32 * z).max(-0.48);
                let spec = (0.54 * dot + 0.84 * z).max(0.).powi(8);
                diffuse + 0.38 * spec
            };
            let now = light(lx, ly);
            let before = light(x, y);
            let blend = ((lx - x).hypot(ly - y) * 0.65 * strength).min(0.82);
            let rank = (i as f32) * (1. - blend)
                + blend * (b as f32 + (now - 0.35) * 1.65)
                + (now - before) * strength * 0.85;
            let next = t.ramp[rank.round().clamp(0., (t.ramp.len() - 1) as f32) as usize];
            count += usize::from(*k != next);
            *k = next;
        }
        count
    }
}
