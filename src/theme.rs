//! Color themes: fixed ones, two monochrome "halftone" looks, and `auto`,
//! which takes its colors from the current cover art and brightens its
//! accents gently on the beat.

use ratatui::style::Color;
use serde::{Deserialize, Serialize};
use std::sync::RwLock;

#[derive(Debug, Clone, Copy, PartialEq, Eq, Default, Serialize, Deserialize)]
#[serde(rename_all = "kebab-case")]
pub enum ThemeName {
    #[default]
    Dark,
    Light,
    HalftoneDark,
    HalftoneLight,
    Ember,
    Ocean,
    Forest,
    Sakura,
    Auto,
}

impl ThemeName {
    pub const ALL: [ThemeName; 9] = [
        Self::Dark,
        Self::Light,
        Self::HalftoneDark,
        Self::HalftoneLight,
        Self::Ember,
        Self::Ocean,
        Self::Forest,
        Self::Sakura,
        Self::Auto,
    ];

    pub fn label(self) -> &'static str {
        match self {
            Self::Dark => "dark",
            Self::Light => "light",
            Self::HalftoneDark => "halftone-dark",
            Self::HalftoneLight => "halftone-light",
            Self::Ember => "ember",
            Self::Ocean => "ocean",
            Self::Forest => "forest",
            Self::Sakura => "sakura",
            Self::Auto => "auto",
        }
    }

    pub fn next(self) -> Self {
        let i = Self::ALL.iter().position(|t| *t == self).unwrap_or(0);
        Self::ALL[(i + 1) % Self::ALL.len()]
    }
}

#[derive(Debug, Clone, Copy, PartialEq)]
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

const DARK: Theme = Theme {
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

const LIGHT: Theme = Theme {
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

const HALFTONE_DARK: Theme = Theme {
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

const HALFTONE_LIGHT: Theme = Theme {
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

type Rgb = [u8; 3];

/// The few colors a tinted theme is built from; the rest are blends.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
pub struct Palette {
    pub bg: Rgb,
    pub ink: Rgb,
    pub accent: Rgb,
    pub gold: Rgb,
    pub red: Rgb,
    pub blue: Rgb,
}

const EMBER: Palette = Palette {
    bg: [28, 18, 16],
    ink: [244, 228, 214],
    accent: [255, 140, 66],
    gold: [255, 201, 92],
    red: [240, 84, 79],
    blue: [214, 164, 190],
};
const OCEAN: Palette = Palette {
    bg: [12, 22, 36],
    ink: [218, 232, 244],
    accent: [64, 196, 222],
    gold: [130, 226, 186],
    red: [244, 124, 138],
    blue: [130, 170, 255],
};
const FOREST: Palette = Palette {
    bg: [17, 25, 20],
    ink: [226, 232, 216],
    accent: [142, 200, 110],
    gold: [222, 190, 104],
    red: [222, 116, 84],
    blue: [126, 188, 180],
};
const SAKURA: Palette = Palette {
    bg: [253, 243, 244],
    ink: [62, 36, 46],
    accent: [190, 52, 104],
    gold: [156, 98, 24],
    red: [186, 40, 50],
    blue: [104, 84, 168],
};
/// `auto` before any cover art has loaded.
const AUTO_START: Palette = Palette {
    bg: [20, 20, 24],
    ink: [230, 230, 235],
    accent: [170, 170, 220],
    gold: [210, 190, 150],
    red: [225, 130, 130],
    blue: [140, 170, 220],
};

fn mix(a: Rgb, b: Rgb, t: f32) -> Rgb {
    std::array::from_fn(|i| (a[i] as f32 + (b[i] as f32 - a[i] as f32) * t).round() as u8)
}

fn luminance(c: Rgb) -> f32 {
    let l = c.map(|v| {
        let v = v as f32 / 255.0;
        if v <= 0.040_45 {
            v / 12.92
        } else {
            ((v + 0.055) / 1.055).powf(2.4)
        }
    });
    0.2126 * l[0] + 0.7152 * l[1] + 0.0722 * l[2]
}

/// WCAG contrast ratio, 1 to 21.
fn contrast(a: Rgb, b: Rgb) -> f32 {
    let (a, b) = (luminance(a), luminance(b));
    (a.max(b) + 0.05) / (a.min(b) + 0.05)
}

impl Palette {
    fn mix(&self, to: &Palette, t: f32) -> Palette {
        Palette {
            bg: mix(self.bg, to.bg, t),
            ink: mix(self.ink, to.ink, t),
            accent: mix(self.accent, to.accent, t),
            gold: mix(self.gold, to.gold, t),
            red: mix(self.red, to.red, t),
            blue: mix(self.blue, to.blue, t),
        }
    }

    fn theme(&self, name: ThemeName) -> Theme {
        let c = |v: Rgb| Color::Rgb(v[0], v[1], v[2]);
        let fade = |t| c(mix(self.ink, self.bg, t));
        Theme {
            name,
            bg: c(self.bg),
            fg: c(self.ink),
            muted: fade(0.2),
            dim: fade(0.36),
            strong: c(self.ink),
            border: fade(0.7),
            faint: fade(0.8),
            accent: c(self.accent),
            gold: c(self.gold),
            red: c(self.red),
            blue: c(self.blue),
            sel_bg: c(mix(self.bg, self.accent, 0.18)),
            sel_fg: c(self.ink),
            on_tag: c(self.bg),
            peak: fade(0.1),
            halftone: false,
        }
    }

    /// A dark palette from a cover's pixels: its most present vivid hue, and
    /// up to two more that are clearly different.
    pub fn from_pixels(rgb: &[u8]) -> Palette {
        const BINS: usize = 24;
        let mut weight = [0f32; BINS];
        let mut sat = [0f32; BINS];
        let mut total = 0f32;
        for p in rgb.chunks_exact(3) {
            let (h, s, v) = hsv([p[0], p[1], p[2]]);
            total += 1.0;
            // Near-black, near-grey pixels have no meaningful hue.
            if v < 0.15 || s < 0.15 {
                continue;
            }
            let b = ((h / 360.0 * BINS as f32) as usize).min(BINS - 1);
            weight[b] += s * v;
            sat[b] += s * s * v;
        }
        let colorful = weight.iter().sum::<f32>() / total.max(1.0);
        if colorful < 0.02 {
            // Black and white covers get a neutral palette.
            return Palette {
                bg: [18, 18, 19],
                ink: [232, 232, 232],
                accent: [214, 214, 214],
                gold: [176, 176, 176],
                red: [214, 130, 130],
                blue: [150, 160, 176],
            };
        }
        let mut order: Vec<usize> = (0..BINS).collect();
        order.sort_by(|a, b| weight[*b].total_cmp(&weight[*a]));
        let hue = |b: usize| (b as f32 + 0.5) * 360.0 / BINS as f32;
        let mut picks: Vec<(f32, f32)> = Vec::new();
        for b in order {
            let far = picks.iter().all(|(h, _)| {
                let d = (h - hue(b)).abs();
                d.min(360.0 - d) >= 45.0
            });
            if far && weight[b] > weight.iter().sum::<f32>() * 0.04 {
                picks.push((hue(b), sat[b] / weight[b]));
            }
            if picks.len() == 3 {
                break;
            }
        }
        let (h, s) = picks[0];
        let pick = |i: usize, turn: f32| {
            picks
                .get(i)
                .copied()
                .unwrap_or(((h + turn).rem_euclid(360.0), s))
        };
        let bg = hsl(h, (s * 0.5).min(0.35), 0.08);
        // Lighten until it reads on the background.
        let readable = |(h, s): (f32, f32)| {
            let mut l = 0.6;
            let mut c = hsl(h, s.clamp(0.45, 0.85), l);
            while contrast(c, bg) < 5.0 && l < 0.95 {
                l += 0.03;
                c = hsl(h, s.clamp(0.45, 0.85), l);
            }
            c
        };
        Palette {
            bg,
            ink: hsl(h, 0.25, 0.92),
            accent: readable((h, s)),
            gold: readable(pick(1, 40.0)),
            red: readable(pick(2, -60.0)),
            blue: readable(pick(1, 180.0)),
        }
    }
}

fn hsv(c: Rgb) -> (f32, f32, f32) {
    let [r, g, b] = c.map(|v| v as f32 / 255.0);
    let (max, min) = (r.max(g).max(b), r.min(g).min(b));
    let d = max - min;
    let h = if d == 0.0 {
        0.0
    } else if max == r {
        60.0 * ((g - b) / d).rem_euclid(6.0)
    } else if max == g {
        60.0 * ((b - r) / d + 2.0)
    } else {
        60.0 * ((r - g) / d + 4.0)
    };
    (h, if max == 0.0 { 0.0 } else { d / max }, max)
}

fn hsl(h: f32, s: f32, l: f32) -> Rgb {
    let a = s * l.min(1.0 - l);
    [0.0, 8.0, 4.0].map(|n| {
        let k = (n + h / 30.0) % 12.0;
        let v = l - a * (k - 3.0).min(9.0 - k).clamp(-1.0, 1.0);
        (v * 255.0).round() as u8
    })
}

struct State {
    name: ThemeName,
    current: Theme,
    /// `auto`: fading `from` one palette `to` the next (`t` from 0 to 1).
    from: Palette,
    to: Palette,
    t: f32,
}

static STATE: RwLock<State> = RwLock::new(State {
    name: ThemeName::Dark,
    current: DARK,
    from: AUTO_START,
    to: AUTO_START,
    t: 1.0,
});

pub fn set(name: ThemeName) {
    let mut s = STATE.write().unwrap();
    s.name = name;
    s.current = match name {
        ThemeName::Dark => DARK,
        ThemeName::Light => LIGHT,
        ThemeName::HalftoneDark => HALFTONE_DARK,
        ThemeName::HalftoneLight => HALFTONE_LIGHT,
        ThemeName::Ember => EMBER.theme(name),
        ThemeName::Ocean => OCEAN.theme(name),
        ThemeName::Forest => FOREST.theme(name),
        ThemeName::Sakura => SAKURA.theme(name),
        ThemeName::Auto => s.to.theme(name),
    };
}

/// The active theme.
pub fn th() -> Theme {
    STATE.read().unwrap().current
}

/// Where `auto` is heading, for the Touch Bar.
pub fn auto_palette() -> Palette {
    STATE.read().unwrap().to
}

/// New colors for `auto`; they fade in with [`tick`].
pub fn set_auto_palette(p: Palette) {
    let mut s = STATE.write().unwrap();
    if s.to != p {
        s.from = s.from.mix(&s.to, s.t);
        s.to = p;
        s.t = 0.0;
    }
}

/// Advance `auto` by one frame (~30 a second). `pulse` is 1 on a beat and
/// falls to 0; it only lifts the accents, so nothing flashes.
///
/// Every new color means redrawing each cell that uses it, so both the beat
/// and the fade move in a few steps rather than a little on every frame.
pub fn tick(pulse: f32) {
    let mut s = STATE.write().unwrap();
    if s.name != ThemeName::Auto {
        return;
    }
    s.t = (s.t + 1.0 / 45.0).min(1.0);
    let mut p = s.from.mix(&s.to, (s.t * 10.0).floor() / 10.0);
    let lift = 0.3 * (pulse.clamp(0.0, 1.0) * 3.0).round() / 3.0;
    p.accent = mix(p.accent, p.ink, lift);
    p.gold = mix(p.gold, p.ink, lift);
    s.current = p.theme(ThemeName::Auto);
}

/// Download a cover and take a palette from it.
pub async fn palette_from_cover(url: &str) -> anyhow::Result<Palette> {
    let bytes = crate::lyrics::client()
        .get(url)
        .send()
        .await?
        .error_for_status()?
        .bytes()
        .await?;
    let mut d = jpeg_decoder::Decoder::new(&bytes[..]);
    let pixels = d.decode()?;
    match d.info().map(|i| i.pixel_format) {
        Some(jpeg_decoder::PixelFormat::RGB24) => Ok(Palette::from_pixels(&pixels)),
        Some(jpeg_decoder::PixelFormat::L8) => {
            let rgb: Vec<u8> = pixels.iter().flat_map(|v| [*v; 3]).collect();
            Ok(Palette::from_pixels(&rgb))
        }
        other => anyhow::bail!("unsupported cover format {other:?}"),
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
        for _ in ThemeName::ALL {
            t = t.next();
        }
        assert_eq!(t, ThemeName::Dark);
    }

    fn check(p: &Palette, what: &str) {
        assert!(
            contrast(p.ink, p.bg) >= 7.0,
            "{what}: text {}",
            contrast(p.ink, p.bg)
        );
        assert!(
            contrast(mix(p.ink, p.bg, 0.36), p.bg) >= 3.5,
            "{what}: dim text"
        );
        for c in [p.accent, p.gold, p.red, p.blue] {
            assert!(
                contrast(c, p.bg) >= 4.5,
                "{what}: {c:?} {}",
                contrast(c, p.bg)
            );
        }
        assert!(
            contrast(p.ink, mix(p.bg, p.accent, 0.18)) >= 5.0,
            "{what}: selection"
        );
    }

    #[test]
    fn every_palette_is_readable() {
        for (p, n) in [
            (EMBER, "ember"),
            (OCEAN, "ocean"),
            (FOREST, "forest"),
            (SAKURA, "sakura"),
            (AUTO_START, "auto"),
        ] {
            check(&p, n);
        }
        // Covers of every hue, vivid, pale and dark.
        for h in (0..360).step_by(10) {
            for (s, l) in [(1.0, 0.5), (0.4, 0.8), (0.9, 0.2)] {
                let px = hsl(h as f32, s, l).repeat(64);
                check(&Palette::from_pixels(&px), &format!("hue {h} s {s} l {l}"));
            }
        }
        check(&Palette::from_pixels(&[128; 300]), "grey");
        check(&Palette::from_pixels(&[]), "empty");
    }

    #[test]
    fn cover_hue_leads() {
        let mut px = [200u8, 30, 30].repeat(80);
        px.extend([30u8, 60, 200].repeat(20));
        let p = Palette::from_pixels(&px);
        assert!(p.accent[0] > p.accent[2], "red leads: {:?}", p.accent);
        assert!(p.gold[2] > p.gold[0], "blue follows: {:?}", p.gold);
    }

    /// Live: `cargo test cover_live -- --ignored --nocapture`.
    #[tokio::test]
    #[ignore]
    async fn cover_live() {
        let url = std::env::var("COVER_URL").expect("COVER_URL");
        let p = palette_from_cover(&url).await.unwrap();
        println!("{p:?}");
        check(&p, "live");
    }
}
