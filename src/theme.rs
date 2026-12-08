//! Color themes: dark, light and two monochrome "halftone" looks.

use ratatui::style::Color;
use serde::{Deserialize, Serialize};
use std::sync::atomic::{AtomicU8, Ordering};

#[derive(Debug, Clone, Copy, PartialEq, Eq, Default, Serialize, Deserialize)]
#[serde(rename_all = "kebab-case")]
pub enum ThemeName {
    #[default]
    Dark,
    Light,
    HalftoneDark,
    HalftoneLight,
}

impl ThemeName {
    pub const ALL: [ThemeName; 4] = [
        Self::Dark,
        Self::Light,
        Self::HalftoneDark,
        Self::HalftoneLight,
    ];

    pub fn label(self) -> &'static str {
        match self {
            Self::Dark => "dark",
            Self::Light => "light",
            Self::HalftoneDark => "halftone-dark",
            Self::HalftoneLight => "halftone-light",
        }
    }

    pub fn next(self) -> Self {
        let i = Self::ALL.iter().position(|t| *t == self).unwrap_or(0);
        Self::ALL[(i + 1) % Self::ALL.len()]
    }
}

pub struct Theme {
    pub name: ThemeName,
    /// Background painted behind everything (`Reset` keeps the terminal's own).
    pub bg: Color,
    pub fg: Color,
    /// Secondary text (artists, hints).
    pub muted: Color,
    /// Tertiary text (numbers, durations, labels).
    pub dim: Color,
    /// Strongest text (titles).
    pub strong: Color,
    pub border: Color,
    /// Unfilled gauges, empty meter cells, dividers.
    pub faint: Color,
    pub accent: Color,
    pub gold: Color,
    pub red: Color,
    pub blue: Color,
    pub sel_bg: Color,
    pub sel_fg: Color,
    /// Text drawn on top of an accent-colored tag.
    pub on_tag: Color,
    /// Visualizer peak markers.
    pub peak: Color,
    /// Monochrome: no color gradients; shade with dot patterns instead.
    pub halftone: bool,
}

const fn rgb(r: u8, g: u8, b: u8) -> Color {
    Color::Rgb(r, g, b)
}

static DARK: Theme = Theme {
    name: ThemeName::Dark,
    bg: Color::Reset,
    fg: rgb(225, 225, 230),
    muted: rgb(180, 180, 185),
    dim: rgb(120, 120, 130),
    strong: Color::White,
    border: rgb(70, 75, 80),
    faint: rgb(60, 60, 65),
    accent: rgb(30, 215, 96),
    gold: rgb(250, 200, 40),
    red: rgb(230, 60, 50),
    blue: rgb(120, 170, 255),
    sel_bg: rgb(45, 52, 48),
    sel_fg: Color::White,
    on_tag: Color::Black,
    peak: rgb(200, 200, 200),
    halftone: false,
};

static LIGHT: Theme = Theme {
    name: ThemeName::Light,
    bg: rgb(250, 249, 245),
    fg: rgb(35, 35, 40),
    muted: rgb(80, 80, 90),
    dim: rgb(125, 125, 130),
    strong: rgb(0, 0, 0),
    border: rgb(200, 200, 195),
    faint: rgb(222, 222, 216),
    accent: rgb(18, 140, 62),
    gold: rgb(176, 124, 0),
    red: rgb(196, 45, 35),
    blue: rgb(35, 95, 200),
    sel_bg: rgb(220, 236, 224),
    sel_fg: rgb(0, 0, 0),
    on_tag: rgb(255, 255, 255),
    peak: rgb(90, 90, 90),
    halftone: false,
};

static HALFTONE_DARK: Theme = Theme {
    name: ThemeName::HalftoneDark,
    bg: Color::Reset,
    fg: rgb(225, 225, 220),
    muted: rgb(175, 175, 170),
    dim: rgb(125, 125, 120),
    strong: rgb(250, 250, 245),
    border: rgb(85, 85, 82),
    faint: rgb(58, 58, 56),
    accent: rgb(245, 245, 240),
    gold: rgb(200, 200, 195),
    red: rgb(250, 250, 245),
    blue: rgb(200, 200, 195),
    sel_bg: rgb(225, 225, 220),
    sel_fg: rgb(15, 15, 15),
    on_tag: rgb(15, 15, 15),
    peak: rgb(250, 250, 245),
    halftone: true,
};

static HALFTONE_LIGHT: Theme = Theme {
    name: ThemeName::HalftoneLight,
    bg: rgb(244, 240, 230),
    fg: rgb(28, 28, 26),
    muted: rgb(72, 72, 68),
    dim: rgb(128, 126, 118),
    strong: rgb(0, 0, 0),
    border: rgb(168, 165, 155),
    faint: rgb(214, 210, 198),
    accent: rgb(10, 10, 10),
    gold: rgb(70, 70, 66),
    red: rgb(0, 0, 0),
    blue: rgb(70, 70, 66),
    sel_bg: rgb(28, 28, 26),
    sel_fg: rgb(244, 240, 230),
    on_tag: rgb(244, 240, 230),
    peak: rgb(0, 0, 0),
    halftone: true,
};

static CURRENT: AtomicU8 = AtomicU8::new(0);

pub fn set(name: ThemeName) {
    let i = ThemeName::ALL.iter().position(|t| *t == name).unwrap_or(0);
    CURRENT.store(i as u8, Ordering::Relaxed);
}

/// The active theme.
pub fn th() -> &'static Theme {
    match ThemeName::ALL[CURRENT.load(Ordering::Relaxed) as usize % ThemeName::ALL.len()] {
        ThemeName::Dark => &DARK,
        ThemeName::Light => &LIGHT,
        ThemeName::HalftoneDark => &HALFTONE_DARK,
        ThemeName::HalftoneLight => &HALFTONE_LIGHT,
    }
}

/// Halftone shading for a filled cell at height fraction `t` (0 bottom, 1 top):
/// solid ink low down, thinning to sparse dots near the top.
pub fn halftone_cell(t: f32) -> &'static str {
    match t {
        t if t < 0.45 => "█",
        t if t < 0.7 => "▓",
        t if t < 0.88 => "▒",
        _ => "░",
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn names_round_trip_and_cycle() {
        for t in ThemeName::ALL {
            let s = format!("theme = \"{}\"", t.label());
            #[derive(Deserialize)]
            struct C {
                theme: ThemeName,
            }
            assert_eq!(toml::from_str::<C>(&s).unwrap().theme, t);
        }
        let mut t = ThemeName::Dark;
        for _ in 0..4 {
            t = t.next();
        }
        assert_eq!(t, ThemeName::Dark);
    }
}
