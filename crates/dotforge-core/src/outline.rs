use crate::canvas::IndexedCanvas;
use serde::{Deserialize, Serialize};

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Connectivity {
    Four,
    Eight,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum OutlineStyle {
    /// Uniform outline color index (e.g. black or darkest shade).
    Solid(u8),
    /// Selective outline: uses `lit_index` on light-facing edges and `shadow_index` on shadow edges.
    SelOut {
        lit_index: u8,
        shadow_index: u8,
    },
}

/// Apply morphological outline around non-transparent pixels (relative to `bg_index`).
pub fn apply_outline(
    canvas: &mut IndexedCanvas,
    bg_index: u8,
    style: OutlineStyle,
    connectivity: Connectivity,
) {
    let w = canvas.width() as i32;
    let h = canvas.height() as i32;
    let snapshot = canvas.pixels().to_vec();

    let is_fg = |x: i32, y: i32| -> bool {
        if x < 0 || y < 0 || x >= w || y >= h {
            return false;
        }
        snapshot[(y * w + x) as usize] != bg_index
    };

    let dirs_4 = [(1, 0), (-1, 0), (0, 1), (0, -1)];
    let dirs_8 = [
        (1, 0),
        (-1, 0),
        (0, 1),
        (0, -1),
        (1, 1),
        (-1, 1),
        (1, -1),
        (-1, -1),
    ];
    let dirs: &[(i32, i32)] = match connectivity {
        Connectivity::Four => &dirs_4,
        Connectivity::Eight => &dirs_8,
    };

    for y in 0..h {
        for x in 0..w {
            if is_fg(x, y) {
                continue;
            }
            let mut touches = false;
            let mut nx_sum = 0i32;
            let mut ny_sum = 0i32;
            for &(dx, dy) in dirs {
                if is_fg(x + dx, y + dy) {
                    touches = true;
                    // Outward normal points away from foreground neighbor.
                    nx_sum -= dx;
                    ny_sum -= dy;
                }
            }
            if touches {
                let color = match style {
                    OutlineStyle::Solid(idx) => idx,
                    OutlineStyle::SelOut {
                        lit_index,
                        shadow_index,
                    } => {
                        // Top-left key light (-1, -1): outward normal facing top-left gets lit_index.
                        let dot = -(nx_sum as f32) - (ny_sum as f32);
                        if dot > 0.0 {
                            lit_index
                        } else {
                            shadow_index
                        }
                    }
                };
                canvas.set_pixel(x, y, color);
            }
        }
    }
}

/// Remove isolated 1px "orphan" pixels that share no color with any 4-connected neighbor.
/// Indices in `protect` (e.g. eye highlights) are never modified.
pub fn remove_orphans(canvas: &mut IndexedCanvas, protect: &[u8]) -> usize {
    let w = canvas.width() as i32;
    let h = canvas.height() as i32;
    let snapshot = canvas.pixels().to_vec();
    let mut removed = 0usize;

    for y in 0..h {
        for x in 0..w {
            let cur = snapshot[(y * w + x) as usize];
            if protect.contains(&cur) {
                continue;
            }
            let mut neighbors = [0u8; 4];
            let mut n_count = 0usize;
            let mut has_same = false;
            for (dx, dy) in [(1, 0), (-1, 0), (0, 1), (0, -1)] {
                let nx = x + dx;
                let ny = y + dy;
                if nx >= 0 && ny >= 0 && nx < w && ny < h {
                    let nb = snapshot[(ny * w + nx) as usize];
                    if nb == cur {
                        has_same = true;
                        break;
                    }
                    neighbors[n_count] = nb;
                    n_count += 1;
                }
            }
            if !has_same && n_count > 0 {
                // Replace with most frequent neighbor index.
                let mut best = neighbors[0];
                let mut best_freq = 0usize;
                for &cand in &neighbors[..n_count] {
                    let freq = neighbors[..n_count].iter().filter(|&&v| v == cand).count();
                    if freq > best_freq {
                        best_freq = freq;
                        best = cand;
                    }
                }
                canvas.set_pixel(x, y, best);
                removed += 1;
            }
        }
    }
    removed
}
