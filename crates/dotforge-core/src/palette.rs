use crate::color::{Oklab, Rgba8};
use serde::{Deserialize, Serialize};

/// Fixed-capacity indexed color palette enforcing a strict maximum color count (<= 256).
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct Palette {
    pub name: String,
    pub max_colors: usize,
    colors: Vec<Rgba8>,
    #[serde(skip)]
    oklab_cache: Vec<Oklab>,
    pub transparent_index: Option<u8>,
}

impl Palette {
    pub fn new(
        name: impl Into<String>,
        colors: Vec<Rgba8>,
        max_colors: usize,
        transparent_index: Option<u8>,
    ) -> Result<Self, String> {
        if max_colors == 0 || max_colors > 256 {
            return Err(format!(
                "max_colors must be in 1..=256, got {max_colors}"
            ));
        }
        if colors.is_empty() {
            return Err("palette must contain at least 1 color".into());
        }
        if colors.len() > max_colors {
            return Err(format!(
                "palette has {} colors, exceeding strict limit of {max_colors}",
                colors.len()
            ));
        }
        if let Some(ti) = transparent_index {
            if (ti as usize) >= colors.len() {
                return Err(format!(
                    "transparent_index {ti} out of bounds for {} colors",
                    colors.len()
                ));
            }
        }
        let oklab_cache = colors.iter().copied().map(Oklab::from_rgba8).collect();
        Ok(Self {
            name: name.into(),
            max_colors,
            colors,
            oklab_cache,
            transparent_index,
        })
    }

    pub fn from_hex(
        name: impl Into<String>,
        hexes: &[&str],
        max_colors: usize,
        transparent_index: Option<u8>,
    ) -> Result<Self, String> {
        let mut colors = Vec::with_capacity(hexes.len());
        for h in hexes {
            colors.push(Rgba8::from_hex(h)?);
        }
        if let Some(ti) = transparent_index {
            if let Some(slot) = colors.get_mut(ti as usize) {
                slot.a = 0;
            }
        }
        Self::new(name, colors, max_colors, transparent_index)
    }

    pub fn len(&self) -> usize {
        self.colors.len()
    }

    pub fn is_empty(&self) -> bool {
        self.colors.is_empty()
    }

    pub fn colors(&self) -> &[Rgba8] {
        &self.colors
    }

    pub fn get(&self, idx: u8) -> Option<Rgba8> {
        self.colors.get(idx as usize).copied()
    }

    pub fn ensure_cache(&mut self) {
        if self.oklab_cache.len() != self.colors.len() {
            self.oklab_cache = self.colors.iter().copied().map(Oklab::from_rgba8).collect();
        }
    }

    /// Find nearest opaque color index using Oklab perceptual distance.
    pub fn nearest_opaque(&self, target: Rgba8) -> u8 {
        if let Some(ti) = self.transparent_index {
            if target.a < 128 {
                return ti;
            }
        }
        let target_ok = target.to_oklab();
        let mut best_idx = 0u8;
        let mut best_dist = f32::INFINITY;

        for (i, c) in self.colors.iter().enumerate() {
            if Some(i as u8) == self.transparent_index || c.a == 0 {
                continue;
            }
            let ok = self
                .oklab_cache
                .get(i)
                .copied()
                .unwrap_or_else(|| c.to_oklab());
            let d = target_ok.dist_sq(ok);
            if d < best_dist {
                best_dist = d;
                best_idx = i as u8;
            }
        }
        best_idx
    }

    /// Find a preset palette by name (case-insensitive).
    pub fn preset(name: &str) -> Option<Self> {
        match name.to_ascii_lowercase().as_str() {
            "gameboy" | "gb4" | "dmg" => Some(Self::gameboy_4()),
            "pico8" | "pico-8" => Some(Self::pico8_16()),
            "db16" => Some(Self::db16()),
            "endesga32" | "e32" => Some(Self::endesga32()),
            "endesga64" | "e64" => Some(Self::endesga64()),
            "mono" | "1bit" => Some(Self::mono_2()),
            _ => None,
        }
    }

    pub fn preset_names() -> &'static [&'static str] {
        &["1bit", "gameboy", "pico8", "db16", "endesga32", "endesga64"]
    }

    /// 1-bit monochrome (2 colors).
    pub fn mono_2() -> Self {
        Self::from_hex("1-bit Mono", &["#0d0d11", "#f4f4ee"], 2, None).unwrap()
    }

    /// Classic Game Boy DMG 4-shade palette.
    pub fn gameboy_4() -> Self {
        Self::from_hex(
            "GameBoy DMG-4",
            &["#0f380f", "#306230", "#8bac0f", "#9bbc0f"],
            4,
            None,
        )
        .unwrap()
    }

    /// PICO-8 16-color palette.
    pub fn pico8_16() -> Self {
        Self::from_hex(
            "PICO-8",
            &[
                "#000000", "#1d2b53", "#7e2553", "#008751", "#ab5236", "#5f574f", "#c2c3c7",
                "#fff1e8", "#ff004d", "#ffa300", "#ffec27", "#00e436", "#29adff", "#83769c",
                "#ff77a8", "#ffccaa",
            ],
            16,
            None,
        )
        .unwrap()
    }

    /// DawnBringer 16-color palette (index 0 can optionally be used as darkest/background).
    pub fn db16() -> Self {
        Self::from_hex(
            "DawnBringer 16",
            &[
                "#140c1c", "#442434", "#30346d", "#4e4a4e", "#854c30", "#346524", "#d04648",
                "#757161", "#597dce", "#d27d2c", "#8595a1", "#6daa2c", "#d2aa99", "#6dc2ca",
                "#dad45e", "#deeed6",
            ],
            16,
            None,
        )
        .unwrap()
    }

    /// Endesga 32 palette (popular modern indie pixel art palette).
    pub fn endesga32() -> Self {
        Self::from_hex(
            "Endesga 32",
            &[
                "#be4a2f", "#d77643", "#ead4aa", "#e4a672", "#b86f50", "#733e39", "#3e2731",
                "#a22633", "#e43b44", "#f77622", "#feae34", "#fee761", "#63c74d", "#3e8948",
                "#265c42", "#193c3e", "#124e89", "#0099db", "#2ce8f5", "#ffffff", "#c0cbdc",
                "#8b9bb4", "#5a6988", "#3a4466", "#262b44", "#181425", "#ff0044", "#68386c",
                "#b55088", "#f6757a", "#e8b796", "#c28569",
            ],
            32,
            None,
        )
        .unwrap()
    }
    /// Endesga 64 palette (rich 64-color hue-shifted indie pixel art palette).
    pub fn endesga64() -> Self {
        Self::from_hex(
            "Endesga 64",
            &[
                "#ff0040", "#131313", "#1b1b1b", "#272727", "#3d3d3d", "#5d5d5d", "#858585",
                "#b4b4b4", "#ffffff", "#c7cfdd", "#92a1b9", "#657392", "#424c6e", "#2a2f4e",
                "#1a1932", "#0e071b", "#1c121c", "#391f21", "#5d2c28", "#8a4836", "#bf6f4a",
                "#e69c69", "#f6ca9f", "#f9e6cf", "#edab50", "#e07438", "#c64524", "#8e251d",
                "#ff5000", "#ed7614", "#ffa214", "#ffc825", "#ffeb57", "#d3fc7e", "#99e65f",
                "#5ac54f", "#33984b", "#1e6f50", "#134c4c", "#0c2e44", "#00396d", "#0069aa",
                "#0098dc", "#00cdf9", "#0cf1ff", "#94fdff", "#fdd2ed", "#f389f5", "#db3ffd",
                "#7a09fa", "#3003d9", "#0c0293", "#03193f", "#3b1443", "#622461", "#93388f",
                "#ca52c9", "#c85086", "#f68187", "#f5555d", "#ea323c", "#c42430", "#891e2b",
                "#571c27",
            ],
            64,
            None,
        )
        .unwrap()
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn enforces_max_colors() {
        let colors = vec![Rgba8::rgb(0, 0, 0), Rgba8::rgb(255, 255, 255), Rgba8::rgb(255, 0, 0)];
        assert!(Palette::new("too-big", colors, 2, None).is_err());
    }

    #[test]
    fn presets_respect_limits() {
        assert_eq!(Palette::gameboy_4().len(), 4);
        assert_eq!(Palette::pico8_16().len(), 16);
        assert_eq!(Palette::db16().len(), 16);
        assert_eq!(Palette::endesga32().len(), 32);
        assert_eq!(Palette::endesga64().len(), 64);
    }
}
