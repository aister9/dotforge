//! Rest-space silhouette completion. No target name, pivot or hidden reference required.
use super::neighbors;
use crate::IndexedCanvas as Canvas;
use serde::{Deserialize, Serialize};

#[derive(Clone, Copy, Serialize, Deserialize, Debug, Default, PartialEq)]
#[serde(rename_all = "lowercase")]
pub enum Side {
    #[default]
    Auto,
    Right,
    Left,
    Down,
    Up,
}

#[derive(Serialize, Deserialize, Debug, Default)]
#[serde(default, deny_unknown_fields)]
pub struct Silhouette {
    pub restore: bool,
    pub snap_ink: usize,
    pub side: Side,
    pub depth: Option<usize>,
    pub outline: Option<u8>,
    pub max_detached: Option<usize>,
    pub max_holes: Option<usize>,
    pub max_unbacked: Option<usize>,
}
#[derive(Serialize, Debug, Clone)]
pub struct Inspection {
    pub pixels: usize,
    pub components: usize,
    pub detached: usize,
    pub holes: usize,
    pub hole_pixels: usize,
    pub unbacked_run: usize,
}
#[derive(Serialize, Debug)]
pub struct Report {
    #[serde(skip_serializing_if = "Option::is_none")]
    pub master: Option<MasterAudit>,
    pub side: Side,
    pub before: Inspection,
    pub after: Inspection,
    pub added: usize,
    pub snapped: usize,
    pub passed: bool,
}
#[derive(Debug, Serialize)]
pub struct Fidelity {
    pub missing: usize,
    pub extra: usize,
    pub recolored: usize,
    pub area_loss_pct: f64,
    pub contour_match_pct: f64,
}

#[derive(Debug, Serialize)]
pub struct MasterAudit {
    pub pixels: usize,
    pub copied: usize,
    pub before: Fidelity,
    pub after: Fidelity,
}

/// Exact, native-grid boundary IoU. Canvas edges and boundaries of holes count.
fn fidelity(src: &Canvas, reference: &Canvas, pixels: usize) -> Fidelity {
    let w = src.width() as usize;
    let len = src.pixels().len();
    let edge = |c: &Canvas, i: usize| {
        c.pixels()[i] != 0
            && (i < w
                || i + w >= len
                || i % w == 0
                || i % w == w - 1
                || neighbors(i, w, len, false).any(|j| c.pixels()[j] == 0))
    };
    let (mut missing, mut extra, mut recolored, mut intersection, mut union) = (0, 0, 0, 0, 0);
    for (i, (&a, &b)) in src.pixels().iter().zip(reference.pixels()).enumerate() {
        missing += usize::from(a == 0 && b != 0);
        extra += usize::from(a != 0 && b == 0);
        recolored += usize::from(a != 0 && b != 0 && a != b);
        let (x, y) = (edge(src, i), edge(reference, i));
        intersection += usize::from(x && y);
        union += usize::from(x || y);
    }
    Fidelity {
        missing,
        extra,
        recolored,
        area_loss_pct: 100.0 * missing as f64 / pixels as f64,
        contour_match_pct: 100.0 * intersection as f64 / union as f64,
    }
}

/// A reference replaces geometric inference unless explicitly used for measurement only.
pub fn complete_from_master(
    src: &mut Canvas,
    front: &[bool],
    opt: &Silhouette,
    reference: &Canvas,
    check_only: bool,
    max_loss: f64,
    min_match: f64,
) -> Result<Report, String> {
    if src.width() != reference.width()
        || src.height() != reference.height()
        || src.palette().colors() != reference.palette().colors()
        || front.len() != src.pixels().len()
        || !(0.0..=100.0).contains(&max_loss)
        || !(0.0..=100.0).contains(&min_match)
    {
        return Err("master needs identical grid and palette, thresholds in 0..100".into());
    }
    let pixels = reference.pixels().iter().filter(|&&k| k != 0).count();
    if pixels == 0 {
        return Err("empty master".into());
    }
    let before = fidelity(src, reference, pixels);
    let mut copied = 0;
    let mut report = if check_only {
        complete(src, front, opt)?
    } else {
        let audit = Silhouette {
            side: opt.side,
            max_detached: opt.max_detached,
            max_holes: opt.max_holes,
            max_unbacked: opt.max_unbacked,
            ..Default::default()
        };
        let initial = complete(src, front, &audit)?;
        for (i, k) in src.pixels_mut().iter_mut().enumerate() {
            let color = reference.pixels()[i];
            if front[i] && color != 0 && *k != color {
                *k = color;
                copied += 1;
            }
        }
        let mut result = complete(src, front, &audit)?;
        result.before = initial.before;
        result.added = result.after.pixels - result.before.pixels;
        result
    };
    let after = fidelity(src, reference, pixels);
    report.passed &= after.area_loss_pct <= max_loss && after.contour_match_pct >= min_match;
    report.master = Some(MasterAudit {
        pixels,
        copied,
        before,
        after,
    });
    Ok(report)
}

fn inspect(src: &Canvas, run: usize) -> Inspection {
    let w = src.width() as usize;
    let len = src.pixels().len();
    let mut seen = vec![false; len];
    let mut out = Inspection {
        pixels: 0,
        components: 0,
        detached: 0,
        holes: 0,
        hole_pixels: 0,
        unbacked_run: run,
    };
    let mut max = 0;
    let mut stack = Vec::new();
    for n in 0..len {
        if seen[n] {
            continue;
        }
        let solid = src.pixels()[n] != 0;
        let mut boundary = false;
        let mut area = 0;
        seen[n] = true;
        stack.push(n);
        while let Some(i) = stack.pop() {
            area += 1;
            boundary |= i < w || i + w >= len || i % w == 0 || i % w == w - 1;
            for k in neighbors(i, w, len, solid) {
                if !seen[k] && (src.pixels()[k] != 0) == solid {
                    seen[k] = true;
                    stack.push(k);
                }
            }
        }
        if solid {
            out.components += 1;
            out.pixels += area;
            max = max.max(area);
        } else if !boundary {
            out.holes += 1;
            out.hole_pixels += area;
        }
    }
    out.detached = out.pixels - max;
    out
}

struct Scan {
    side: Side,
    w: usize,
    h: usize,
}
impl Scan {
    fn dims(&self) -> (usize, usize) {
        if matches!(self.side, Side::Up | Side::Down) {
            (self.h, self.w)
        } else {
            (self.w, self.h)
        }
    }
    fn at(&self, x: usize, y: usize) -> usize {
        match self.side {
            Side::Left => y * self.w + self.w - 1 - x,
            Side::Up => (self.h - 1 - x) * self.w + y,
            Side::Down => x * self.w + y,
            _ => y * self.w + x,
        }
    }
    // Profile the last *visible* pixel, so authored fills count as backing too.
    fn edges(&self, src: &Canvas, front: &[bool]) -> Vec<Option<usize>> {
        let (w, h) = self.dims();
        (0..h)
            .map(|y| {
                (0..w).rev().find(|&x| {
                    let n = self.at(x, y);
                    !front[n] && src.pixels()[n] != 0
                })
            })
            .collect()
    }
    fn run(&self, src: &Canvas, front: &[bool], edges: &[Option<usize>]) -> usize {
        let mut longest = 0;
        let mut run = 0;
        for (y, e) in edges.iter().enumerate() {
            if e.is_some_and(|x| {
                x + 1 < self.dims().0
                    && front[self.at(x + 1, y)]
                    && src.pixels()[self.at(x + 1, y)] == 0
            }) {
                run += 1;
                longest = longest.max(run)
            } else {
                run = 0;
            }
        }
        longest
    }
}
/// Infer rounded extensions between visible contour anchors. Clamp to actual
/// occluders, even when that leaves a shorter extension than requested.
pub fn complete(src: &mut Canvas, front: &[bool], opt: &Silhouette) -> Result<Report, String> {
    if front.len() != src.pixels().len()
        || opt.depth.is_some_and(|v| !(1..=64).contains(&v))
        || opt
            .outline
            .is_some_and(|k| k == 0 || k as usize >= src.palette().colors().len())
    {
        return Err("invalid silhouette mask, depth (1..64) or outline index".into());
    }
    let (run, scan, edges) = profile(src, front, opt.side);
    let before = inspect(src, run);
    if opt.restore {
        let original = src.clone();
        let (cols, rows) = scan.dims();
        let at = |x, y| scan.at(x, y);
        let ink = outline(src, front, opt.outline);
        let cut = |y: usize| edges[y].is_some_and(|x| x + 1 < cols && front[at(x + 1, y)]);
        // Close intervals bracketed by visible material (e.g. a lock of hair
        // cuts across a curl). Never bridge a transparent rest-space gap.
        for row in 0..rows {
            let mut a = 0;
            while a < cols {
                if !front[at(a, row)] {
                    a += 1;
                    continue;
                }
                let start = a;
                while a < cols && front[at(a, row)] {
                    a += 1;
                }
                if start == 0 || a == cols || a - start > opt.depth.unwrap_or(32) * 2 {
                    continue;
                }
                let l = src.pixels()[at(start - 1, row)];
                let r = src.pixels()[at(a, row)];
                if l == 0 || r == 0 {
                    continue;
                }
                for x in start..a {
                    let n = at(x, row);
                    if src.pixels()[n] == 0 {
                        src.pixels_mut()[n] = if Some(l) != ink { l } else { r };
                    }
                }
            }
        }
        let mut y = 0;
        while y < rows {
            if !cut(y) {
                y += 1;
                continue;
            }
            let start = y;
            while y < rows && cut(y) {
                y += 1
            }
            let end = y;
            let len = end - start;
            let left = edges[start].unwrap() as f32;
            let right = edges[end - 1].unwrap() as f32;
            let depth = opt.depth.unwrap_or(((len + 2) / 4).clamp(2, 24));
            for row in start..end {
                let x = edges[row].unwrap();
                let t = (row - start + 1) as f32 / (len + 1) as f32;
                let chord = left + (right - left) * t;
                let arch = 4. * t * (1. - t) * depth as f32;
                let end_x =
                    ((chord + arch).round() as usize).clamp(x + 1, (x + depth * 3).min(cols - 1));
                let mut last = x;
                while last < end_x && front[at(last + 1, row)] {
                    last += 1;
                }
                for a in x + 1..=last {
                    let n = at(a, row);
                    if src.pixels()[n] != 0 {
                        continue;
                    }
                    // Vote just inside the seam. Follow the curve towards the
                    // nearer anchor so highlights wrap instead of stretching.
                    let offset = ((a - x) as f32 * (2. * t - 1.) * 0.55).round() as isize;
                    let center = row.saturating_add_signed(offset).clamp(start, end - 1);
                    let mut freq = [0u16; 256];
                    let mut best = 0;
                    let mut color = original.pixels()[at(x, row)];
                    for j in center.saturating_sub(2).max(start)..=(center + 2).min(end - 1) {
                        let edge = edges[j].unwrap();
                        for u in edge.saturating_sub(5)..=edge {
                            let v = original.pixels()[at(u, j)];
                            if v == 0 || Some(v) == ink {
                                continue;
                            }
                            let votes = &mut freq[v as usize];
                            *votes += ((3 - center.abs_diff(j)) * (6 - (edge - u))) as u16;
                            if *votes > best {
                                color = v;
                                best = *votes;
                            }
                        }
                    }
                    src.pixels_mut()[n] = if a == last {
                        ink.unwrap_or(color)
                    } else {
                        color
                    };
                }
            }
        }
    }
    let after = if opt.restore {
        inspect(src, scan.run(src, front, &edges))
    } else {
        before.clone()
    };
    let passed = opt.max_detached.is_none_or(|n| after.detached <= n)
        && opt.max_holes.is_none_or(|n| after.holes <= n)
        && opt.max_unbacked.is_none_or(|n| after.unbacked_run <= n);
    Ok(Report {
        master: None,
        side: scan.side,
        added: after.pixels - before.pixels,
        snapped: 0,
        before,
        after,
        passed,
    })
}
fn profile(src: &Canvas, front: &[bool], side_opt: Side) -> (usize, Scan, Vec<Option<usize>>) {
    let (w, h) = (src.width() as usize, src.height() as usize);
    [Side::Right, Side::Left, Side::Down, Side::Up]
        .into_iter()
        .filter(|&side| side_opt == Side::Auto || side_opt == side)
        .map(|side| {
            let s = Scan { side, w, h };
            let e = s.edges(src, front);
            (s.run(src, front, &e), s, e)
        })
        .max_by_key(|t| t.0)
        .unwrap()
}
fn outline(src: &Canvas, front: &[bool], hint: Option<u8>) -> Option<u8> {
    let w = src.width() as usize;
    let mut freq = [0usize; 256];
    for (n, &k) in src.pixels().iter().enumerate() {
        if k != 0 && neighbors(n, w, front.len(), false).any(|i| !front[i] && src.pixels()[i] == 0)
        {
            freq[k as usize] += 1;
        }
    }
    hint.or_else(|| {
        (1..src.palette().colors().len())
            .max_by_key(|&i| freq[i])
            .filter(|&i| freq[i] > 0)
            .map(|i| i as u8)
    })
}

/// Snap a cut to an internal ink contour only when the entire path between
/// the contour and the foreground is opaque. Reassign the original samples
/// rather than painting over them. The caller checks exact rest composition.
pub fn snap(layers: &mut [Canvas], i: usize, opt: &Silhouette) -> Result<usize, String> {
    if opt.snap_ink == 0 {
        return Ok(0);
    }
    if opt.snap_ink > 8 || !opt.restore {
        return Err("snap_ink requires restore and a distance of 1..8".into());
    }
    let src = layers.get(i).ok_or("missing silhouette layer")?;
    let w = src.width() as usize;
    if layers
        .iter()
        .any(|c| c.width() != src.width() || c.height() != src.height())
    {
        return Err("layer sizes must match".into());
    }
    let mut owner = vec![0; src.pixels().len()];
    for (id, layer) in layers.iter().enumerate().skip(i + 1) {
        for (n, &k) in layer.pixels().iter().enumerate() {
            if k != 0 {
                owner[n] = id;
            }
        }
    }
    let front: Vec<_> = owner.iter().map(|&id| id != 0).collect();
    let (_, scan, edges) = profile(src, &front, opt.side);
    let (cols, _) = scan.dims();
    let ink = outline(src, &front, opt.outline);
    let mut edits = Vec::new();
    for (y, edge) in edges.into_iter().enumerate() {
        let Some(x) = edge else { continue };
        if x + 1 >= cols {
            continue;
        }
        let id = owner[scan.at(x + 1, y)];
        if id == 0 {
            continue;
        }
        let mut begin = None;
        for a in (x.saturating_sub(opt.snap_ink - 1)..=x).rev() {
            let n = scan.at(a, y);
            if front[n]
                || src.pixels()[n] == 0
                || neighbors(n, w, front.len(), false).any(|m| !front[m] && src.pixels()[m] == 0)
            {
                break;
            }
            if Some(src.pixels()[n]) == ink {
                begin = Some(a);
            } else if begin.is_some() {
                break;
            }
        }
        if let Some(a) = begin {
            if a == 0 || src.pixels()[scan.at(a - 1, y)] == 0 {
                continue;
            }
            for u in a..=x {
                edits.push((scan.at(u, y), i, id));
            }
        } else if Some(src.pixels()[scan.at(x, y)]) != ink {
            // A narrow strip of matching pigment on the far side of a cut
            // belongs to this layer if the foreground outline lies just beyond.
            let mut border = None;
            for u in x + 1..=(x + opt.snap_ink + 1).min(cols - 1) {
                let n = scan.at(u, y);
                if owner[n] != id || src.pixels()[n] != 0 {
                    break;
                }
                let k = layers[id].pixels()[n];
                if Some(k) == ink {
                    border = Some(u);
                    break;
                }
                if !(x.saturating_sub(3)..=x).any(|j| src.pixels()[scan.at(j, y)] == k) {
                    break;
                }
            }
            if let Some(u) = border {
                for v in x + 1..u {
                    let n = scan.at(v, y);
                    if layers[i + 1..id].iter().any(|l| l.pixels()[n] != 0) {
                        break;
                    }
                    edits.push((n, id, i));
                }
            }
        }
    }
    for &(n, from, to) in &edits {
        layers[to].pixels_mut()[n] = layers[from].pixels()[n];
        layers[from].pixels_mut()[n] = 0;
    }
    Ok(edits.len())
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::{Palette, Rgba8};
    fn canvas() -> Canvas {
        Canvas::new(
            12,
            10,
            Palette::new(
                "test",
                vec![
                    Rgba8::TRANSPARENT,
                    Rgba8::rgb(10, 9, 8),
                    Rgba8::rgb(80, 50, 30),
                ],
                3,
                Some(0),
            )
            .unwrap(),
            0,
        )
        .unwrap()
    }
    #[test]
    fn master_counts_missing_even_when_an_extra_pixel_balances_area() {
        let mut reference = canvas();
        reference.set_pixel(0, 0, 1);
        reference.set_pixel(1, 0, 2);
        let mut layer = canvas();
        layer.set_pixel(0, 0, 2);
        layer.set_pixel(2, 0, 1);
        let mut front = vec![false; 120];
        let opt = Silhouette::default();
        let r =
            complete_from_master(&mut layer, &front, &opt, &reference, false, 0., 100.).unwrap();
        assert!(!r.passed);
        let m = r.master.unwrap().after;
        assert_eq!((m.area_loss_pct, m.extra, m.recolored), (50., 1, 1));
        assert!((m.contour_match_pct - 100. / 3.).abs() < 1e-9);
        assert_eq!(layer.get_pixel(0, 0), Some(2));
        front[1] = true;
        layer.set_pixel(2, 0, 0);
        assert!(
            !complete_from_master(&mut layer, &front, &opt, &reference, true, 0., 100.)
                .unwrap()
                .passed
        );
        let r =
            complete_from_master(&mut layer, &front, &opt, &reference, false, 0., 100.).unwrap();
        assert!(r.passed);
        assert_eq!(r.added, 1);
        assert_eq!(layer.get_pixel(1, 0), Some(2));
        assert!(
            complete_from_master(&mut layer, &front, &opt, &reference, false, -1., 100.).is_err()
        );
    }
    #[test]
    fn fills_only_occluded_pixels_in_four_directions() {
        for side in [Side::Right, Side::Left, Side::Down, Side::Up] {
            let mut c = canvas();
            let mut mask = vec![false; 120];
            let s = Scan { side, w: 12, h: 10 };
            for y in 2..8 {
                for x in 1..5 {
                    c.pixels_mut()[s.at(x, y)] = 2;
                }
                for x in 5..9 {
                    mask[s.at(x, y)] = true;
                }
            }
            let old = c.clone();
            let config = Silhouette {
                restore: true,
                outline: Some(1),
                max_unbacked: Some(0),
                ..Default::default()
            };
            let report = complete(&mut c, &mask, &config).unwrap();
            assert_eq!(report.side, side);
            assert_eq!(report.before.unbacked_run, 6);
            assert!(report.passed && report.added > 0);
            for (i, &k) in old.pixels().iter().enumerate() {
                if !mask[i] {
                    assert_eq!(c.pixels()[i], k);
                }
            }
            let first = c.clone();
            complete(&mut c, &mask, &config).unwrap();
            assert_eq!(c.pixels(), first.pixels());
        }
    }
    #[test]
    fn isolated_limits_distinguish_holes_from_background() {
        let mut c = canvas();
        for y in 2..5 {
            for x in 2..5 {
                c.set_pixel(x, y, 2);
            }
        }
        c.set_pixel(3, 3, 0);
        c.set_pixel(10, 8, 1);
        let mut mask = vec![false; 120];
        let config = Silhouette {
            restore: true,
            max_holes: Some(0),
            max_detached: Some(0),
            ..Default::default()
        };
        let report = complete(&mut c, &mask, &config).unwrap();
        assert_eq!(
            (report.after.detached, report.after.holes, report.added),
            (1, 1, 0)
        );
        assert!(!report.passed);
        mask[39] = true;
        let report = complete(&mut c, &mask, &config).unwrap();
        assert_eq!((report.after.holes, report.added), (0, 1));
        assert!(complete(
            &mut c,
            &mask,
            &Silhouette {
                depth: Some(0),
                ..Default::default()
            }
        )
        .is_err());
    }
    #[test]
    fn snap_preserves_visible_ink_and_respects_existing_fills() {
        let mut layers = vec![canvas(), canvas()];
        for y in 1..9 {
            for x in 1..6 {
                layers[0].set_pixel(x, y, 2);
            }
            for x in 6..10 {
                layers[1].set_pixel(x, y, 2);
            }
            layers[1].set_pixel(7, y, 1);
        }
        layers[0].set_pixel(5, 4, 1);
        layers[0].set_pixel(6, 5, 1);
        let snapshot = |v: &[Canvas]| {
            v[0].pixels()
                .iter()
                .zip(v[1].pixels())
                .map(|(&a, &b)| if b == 0 { a } else { b })
                .collect::<Vec<_>>()
        };
        let before = snapshot(&layers);
        let config = Silhouette {
            restore: true,
            side: Side::Right,
            snap_ink: 2,
            outline: Some(1),
            ..Default::default()
        };
        assert!(snap(&mut layers, 0, &config).unwrap() > 0);
        assert_eq!(layers[1].get_pixel(5, 4), Some(1));
        assert_eq!(layers[0].get_pixel(6, 3), Some(2));
        assert_eq!(layers[0].get_pixel(6, 5), Some(1));
        assert_eq!(snapshot(&layers), before);
    }
}
