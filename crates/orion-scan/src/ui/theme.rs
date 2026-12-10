//! Orion's terminal colour tokens, theme resolution and capability downgrade.
//!
//! These values mirror the brand tokens in the HTML exporter and the legacy
//! ECDAT palette. Renderers must take colours from here rather than spelling
//! hex values inline.
//!
//! Risk colours follow the V3 warm ramp (flame → amber → sand → grey →
//! sage). They are tuned for the dashboard canvas (the `bg` token), where
//! every risk word clears the body-text contrast floor. [`FLAME`] doubles as
//! the dark critical hue and stays an accent for rules, headings and the
//! selection bar; it must never style body copy.
//!
//! # E-design palette
//!
//! Ten semantic tokens per theme. Dark is the brand palette on deep ink;
//! light re-balances the same brand constants for off-white. `Panel`,
//! `surface_hi` and `subtle` (and the dark border) are mixes of the brand
//! values rather than new hex colours; the mix weights are the constants
//! next to [`Palette::dark`] and [`Palette::light`]. `surface_hi` is the
//! interactive lift: the canvas pushed a hair toward its own extreme
//! (flame in the dark theme, paper in the light one) — the widest lift on
//! which every risk word still clears the text floor.
//!
//! | Token | Dark | Light | Used for |
//! | --- | --- | --- | --- |
//! | `bg` | `#252422` | `#FFFCF2` | screen background |
//! | `surface` | `#403D39` | `#FCF9EF` | raised surface |
//! | `surface_hi` | `#262422` | `#FFFDF4` | selected rows and bar tracks |
//! | `panel` | `#2C2A28` | `#FDFAF0` | panel and card background |
//! | `border` | `#979187` | `#8A847A` | hairlines and block borders |
//! | `text` | `#FFFCF2` | `#403D39` | body text |
//! | `muted` | `#CCC5B9` | `#65615A` | secondary text |
//! | `subtle` | `#B2ABA0` | `#726D65` | tertiary text and disabled labels |
//! | `accent` | `#EB5E28` | `#EB5E28` | flame accent, graphics and headings |
//! | `accent_text` | `#252422` | `#252422` | text on an accent background |
//!
//! Risk colours follow the V3 warm ramp: flame, amber, sand, then the two
//! quiet endpoints. The dashboard canvas is `bg`, so a risk-coloured word
//! always clears the 4.5 text floor; on `panel` cards, `surface` and the
//! selected-row `surface_hi` the same hues act as emphasis riding on a
//! shape glyph and are held to the 3:1 graphics floor:
//!
//! | Risk | Dark | Light |
//! | --- | --- | --- |
//! | critical | `#EB5E28` | `#BC4B20` |
//! | high | `#F2A33A` | `#A8650F` |
//! | medium | `#D8C58A` | `#7D6B2E` |
//! | low | `#9AA5A0` | `#5C6B66` |
//! | safe | `#8FB69C` | `#3F7A5A` |
//!
//! Every text pair the UI uses clears 4.5:1 and every graphics pair clears
//! 3:1 in both themes; `contrast_ratio` recomputes those WCAG 2.x values so a
//! palette edit cannot silently dim a role.

use super::console::ColourDepth;
#[cfg(feature = "tui")]
use orion_scan_core::model::RiskLevel;
#[cfg(feature = "tui")]
use ratatui::style::{Color, Modifier, Style};

/// An 8-bit sRGB colour.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Rgb {
    /// Red channel.
    pub r: u8,
    /// Green channel.
    pub g: u8,
    /// Blue channel.
    pub b: u8,
}

impl Rgb {
    /// Build a colour from its three channels.
    #[must_use]
    pub const fn new(r: u8, g: u8, b: u8) -> Self {
        Self { r, g, b }
    }

    /// Blend from `self` toward `other` by `progress` (0..=1).
    #[must_use]
    pub fn mix(self, other: Self, progress: f64) -> Self {
        let t = progress.clamp(0.0, 1.0);
        let channel = |a: u8, b: u8| -> u8 {
            let value = f64::from(a) * (1.0 - t) + f64::from(b) * t;
            value.round().clamp(f64::from(u8::MIN), f64::from(u8::MAX)) as u8
        };
        Self {
            r: channel(self.r, other.r),
            g: channel(self.g, other.g),
            b: channel(self.b, other.b),
        }
    }
}

/// Brand flame, used for accents and rules.
pub const FLAME: Rgb = Rgb::new(0xEB, 0x5E, 0x28);
/// Ink, the darkest brand neutral.
pub const INK: Rgb = Rgb::new(0x40, 0x3D, 0x39);
/// Deep ink, the dark canvas. Never body text.
pub const DEEP_INK: Rgb = Rgb::new(0x25, 0x24, 0x22);
/// Off-white, the light brand neutral.
pub const OFF_WHITE: Rgb = Rgb::new(0xFF, 0xFC, 0xF2);
/// Taupe, a quiet brand neutral.
pub const TAUPE: Rgb = Rgb::new(0xCC, 0xC5, 0xB9);
/// Mid grey, for secondary text.
pub const MID: Rgb = Rgb::new(0x8A, 0x84, 0x7A);

/// Linear blend of two brand colours, `weight`/255 of the way to `b`.
///
/// The palette derives its extra surface and quiet-text tokens from the brand
/// constants with this helper instead of introducing new hex values.
#[cfg(feature = "tui")]
const fn blend(a: Rgb, b: Rgb, weight: u8) -> Rgb {
    let weight = weight as u16;
    let inverse = 255 - weight;
    Rgb::new(
        ((a.r as u16 * inverse + b.r as u16 * weight + 127) / 255) as u8,
        ((a.g as u16 * inverse + b.g as u16 * weight + 127) / 255) as u8,
        ((a.b as u16 * inverse + b.b as u16 * weight + 127) / 255) as u8,
    )
}

/// Dark panel: deep ink lifted a quarter of the way to ink.
#[cfg(feature = "tui")]
const DARK_PANEL: Rgb = blend(DEEP_INK, INK, 64);
/// Dark border: mid lifted a fifth of the way to taupe.
#[cfg(feature = "tui")]
const DARK_BORDER: Rgb = blend(MID, TAUPE, 51);
/// Dark subtle text: mid lifted three fifths of the way to taupe.
#[cfg(feature = "tui")]
const DARK_SUBTLE: Rgb = blend(MID, TAUPE, 153);
/// Light surface: off-white tinted a little toward taupe.
#[cfg(feature = "tui")]
const LIGHT_SURFACE: Rgb = blend(OFF_WHITE, TAUPE, 15);
/// Light panel: off-white tinted very slightly toward taupe.
#[cfg(feature = "tui")]
const LIGHT_PANEL: Rgb = blend(OFF_WHITE, TAUPE, 8);
/// Light muted text: ink lifted halfway to mid.
#[cfg(feature = "tui")]
const LIGHT_MUTED: Rgb = blend(INK, MID, 128);
/// Light subtle text: ink lifted most of the way to mid.
#[cfg(feature = "tui")]
const LIGHT_SUBTLE: Rgb = blend(INK, MID, 173);
/// Dark selected surface: deep ink lifted a single wisp toward flame —
/// the largest lift on which the critical word still clears 4.5:1.
#[cfg(feature = "tui")]
const DARK_SURFACE_HI: Rgb = blend(DEEP_INK, FLAME, 1);
/// Light selected surface: off-white lifted one step toward pure paper.
#[cfg(feature = "tui")]
const LIGHT_SURFACE_HI: Rgb = blend(OFF_WHITE, Rgb::new(0xFF, 0xFF, 0xFF), 48);

/// Critical risk: the brand flame itself.
pub const CRITICAL: Rgb = Rgb::new(0xEB, 0x5E, 0x28);
/// High risk: amber.
pub const HIGH: Rgb = Rgb::new(0xF2, 0xA3, 0x3A);
/// Medium risk: sand.
pub const MEDIUM: Rgb = Rgb::new(0xD8, 0xC5, 0x8A);
/// Low risk: cool grey.
pub const LOW: Rgb = Rgb::new(0x9A, 0xA5, 0xA0);
/// Quantum-safe: sage.
pub const SAFE: Rgb = Rgb::new(0x8F, 0xB6, 0x9C);

/// Critical risk on a light canvas.
pub const LIGHT_CRITICAL: Rgb = Rgb::new(0xBC, 0x4B, 0x20);
/// High risk on a light canvas.
pub const LIGHT_HIGH: Rgb = Rgb::new(0xA8, 0x65, 0x0F);
/// Medium risk on a light canvas.
pub const LIGHT_MEDIUM: Rgb = Rgb::new(0x7D, 0x6B, 0x2E);
/// Low risk on a light canvas.
pub const LIGHT_LOW: Rgb = Rgb::new(0x5C, 0x6B, 0x66);
/// Quantum-safe on a light canvas.
pub const LIGHT_SAFE: Rgb = Rgb::new(0x3F, 0x7A, 0x5A);

/// Body text is uncoloured and inherits the terminal's default foreground.
///
/// Renderers should pass [`BODY`] through unchanged and emit no SGR sequence,
/// which keeps the output readable on light and dark terminals alike.
pub const BODY: Option<Rgb> = None;

/// A colour after the terminal's capability has been applied.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Colour {
    /// One of the 16 classic ANSI colours (`0..=15`).
    Ansi16(u8),
    /// An index into the 256-colour xterm palette.
    Ansi256(u8),
    /// A 24-bit colour.
    TrueColor(Rgb),
}

impl Colour {
    /// The SGR foreground sequence that selects this colour.
    #[must_use]
    pub fn foreground(self) -> String {
        match self {
            Self::Ansi16(index) => {
                if index < 8 {
                    format!("\u{1b}[{}m", 30 + index)
                } else {
                    format!("\u{1b}[{}m", 90 + index - 8)
                }
            }
            Self::Ansi256(index) => format!("\u{1b}[38;5;{index}m"),
            Self::TrueColor(Rgb { r, g, b }) => format!("\u{1b}[38;2;{r};{g};{b}m"),
        }
    }
}

/// Downgrade an RGB token to what `depth` can display.
///
/// Returns `None` for [`ColourDepth::None`] so callers emit no escape
/// sequence at all. `TrueColor` keeps the exact channels, `Ansi256` picks the
/// nearest xterm palette entry, and `Ansi16` picks the nearest classic ANSI
/// colour.
#[must_use]
pub fn downgrade(rgb: Rgb, depth: ColourDepth) -> Option<Colour> {
    match depth {
        ColourDepth::None => None,
        ColourDepth::TrueColor => Some(Colour::TrueColor(rgb)),
        ColourDepth::Ansi256 => Some(Colour::Ansi256(rgb_to_ansi256(rgb))),
        ColourDepth::Ansi16 => Some(Colour::Ansi16(rgb_to_ansi16(rgb))),
    }
}

/// The xterm palettes used for the 16- and 256-colour downgrades.
const ANSI16: [Rgb; 16] = [
    Rgb::new(0x00, 0x00, 0x00),
    Rgb::new(0x80, 0x00, 0x00),
    Rgb::new(0x00, 0x80, 0x00),
    Rgb::new(0x80, 0x80, 0x00),
    Rgb::new(0x00, 0x00, 0x80),
    Rgb::new(0x80, 0x00, 0x80),
    Rgb::new(0x00, 0x80, 0x80),
    Rgb::new(0xC0, 0xC0, 0xC0),
    Rgb::new(0x80, 0x80, 0x80),
    Rgb::new(0xFF, 0x00, 0x00),
    Rgb::new(0x00, 0xFF, 0x00),
    Rgb::new(0xFF, 0xFF, 0x00),
    Rgb::new(0x00, 0x00, 0xFF),
    Rgb::new(0xFF, 0x00, 0xFF),
    Rgb::new(0x00, 0xFF, 0xFF),
    Rgb::new(0xFF, 0xFF, 0xFF),
];

/// Map a colour onto the nearest xterm 256-colour index.
fn rgb_to_ansi256(rgb: Rgb) -> u8 {
    let Rgb { r, g, b } = rgb;
    let max = r.max(g).max(b);
    let min = r.min(g).min(b);

    // Near-grey colours read better from the dedicated grey ramp.
    if max - min <= 10 {
        let grey = u16::from(r) + u16::from(g) + u16::from(b);
        let grey = grey / 3;
        let index = if grey < 8 {
            0
        } else if grey > 238 {
            23
        } else {
            ((grey - 8 + 5) / 10).min(23)
        };
        return 232 + u8::try_from(index).unwrap_or(23);
    }

    16 + 36 * quantise_cube(r) + 6 * quantise_cube(g) + quantise_cube(b)
}

/// Quantise one channel onto the 6-level xterm colour cube.
fn quantise_cube(value: u8) -> u8 {
    if value < 48 {
        0
    } else if value < 115 {
        1
    } else {
        ((u16::from(value) - 35) / 40).min(5) as u8
    }
}

/// Map a colour onto the nearest classic ANSI palette entry.
fn rgb_to_ansi16(rgb: Rgb) -> u8 {
    let mut best = 0;
    let mut best_distance = u32::MAX;
    for (index, candidate) in ANSI16.iter().enumerate() {
        let distance = distance_squared(rgb, *candidate);
        if distance < best_distance {
            best_distance = distance;
            best = index;
        }
    }
    best as u8
}

/// Squared Euclidean distance between two colours.
fn distance_squared(left: Rgb, right: Rgb) -> u32 {
    let dr = u32::from(left.r).abs_diff(u32::from(right.r));
    let dg = u32::from(left.g).abs_diff(u32::from(right.g));
    let db = u32::from(left.b).abs_diff(u32::from(right.b));
    dr * dr + dg * dg + db * db
}

/// WCAG 2.x relative luminance of an sRGB colour.
fn relative_luminance(rgb: Rgb) -> f64 {
    fn channel(value: u8) -> f64 {
        let value = f64::from(value) / 255.0;
        if value <= 0.040_45 {
            value / 12.92
        } else {
            ((value + 0.055) / 1.055).powf(2.4)
        }
    }
    0.2126 * channel(rgb.r) + 0.7152 * channel(rgb.g) + 0.0722 * channel(rgb.b)
}

/// WCAG 2.x contrast ratio between two sRGB colours, from 1.0 to 21.0.
///
/// The accessibility tests recompute every pair the theme exposes with this
/// function, so a palette edit that dims a role fails them.
#[must_use]
pub fn contrast_ratio(a: Rgb, b: Rgb) -> f64 {
    let (lighter, darker) = {
        let (la, lb) = (relative_luminance(a), relative_luminance(b));
        if la >= lb { (la, lb) } else { (lb, la) }
    };
    (lighter + 0.05) / (darker + 0.05)
}

/// A selectable theme.
#[cfg(feature = "tui")]
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum ThemeId {
    /// Follow the terminal's own light/dark scheme.
    Auto,
    /// The dark brand palette on deep ink.
    Dark,
    /// The light brand palette on off-white.
    Light,
}

#[cfg(feature = "tui")]
impl ThemeId {
    /// Stable lowercase label used on the command line and in the status bar.
    #[must_use]
    pub const fn label(self) -> &'static str {
        match self {
            Self::Auto => "auto",
            Self::Dark => "dark",
            Self::Light => "light",
        }
    }

    /// The palette this id selects; [`ThemeId::Auto`] resolves to dark.
    #[must_use]
    const fn palette(self) -> Palette {
        match self {
            Self::Light => Palette::light(),
            Self::Auto | Self::Dark => Palette::dark(),
        }
    }
}

#[cfg(feature = "tui")]
impl std::fmt::Display for ThemeId {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.write_str(self.label())
    }
}

/// The terminal's colour scheme as detected from the environment.
#[cfg(feature = "tui")]
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Scheme {
    /// A dark terminal background.
    Dark,
    /// A light terminal background.
    Light,
}

/// The ten semantic tokens plus the five risk colours for one theme.
#[cfg(feature = "tui")]
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Palette {
    /// Screen background.
    pub bg: Rgb,
    /// Raised surface.
    pub surface: Rgb,
    /// Selected rows and bar tracks: the interactive lift.
    pub surface_hi: Rgb,
    /// Panel and card background.
    pub panel: Rgb,
    /// Hairlines and block borders.
    pub border: Rgb,
    /// Body text.
    pub text: Rgb,
    /// Secondary text.
    pub muted: Rgb,
    /// Tertiary text and disabled labels.
    pub subtle: Rgb,
    /// Flame accent, graphics and headings.
    pub accent: Rgb,
    /// Text drawn on an accent background.
    pub accent_text: Rgb,
    /// Critical risk.
    pub critical: Rgb,
    /// High risk.
    pub high: Rgb,
    /// Medium risk.
    pub medium: Rgb,
    /// Low risk.
    pub low: Rgb,
    /// Quantum-safe.
    pub safe: Rgb,
}

#[cfg(feature = "tui")]
impl Palette {
    /// The dark palette: the brand constants on deep ink.
    #[must_use]
    pub const fn dark() -> Self {
        Self {
            bg: DEEP_INK,
            surface: INK,
            surface_hi: DARK_SURFACE_HI,
            panel: DARK_PANEL,
            border: DARK_BORDER,
            text: OFF_WHITE,
            muted: TAUPE,
            subtle: DARK_SUBTLE,
            accent: FLAME,
            accent_text: DEEP_INK,
            critical: CRITICAL,
            high: HIGH,
            medium: MEDIUM,
            low: LOW,
            safe: SAFE,
        }
    }

    /// The light palette: the brand constants re-balanced for off-white.
    #[must_use]
    pub const fn light() -> Self {
        Self {
            bg: OFF_WHITE,
            surface: LIGHT_SURFACE,
            surface_hi: LIGHT_SURFACE_HI,
            panel: LIGHT_PANEL,
            border: MID,
            text: INK,
            muted: LIGHT_MUTED,
            subtle: LIGHT_SUBTLE,
            accent: FLAME,
            accent_text: DEEP_INK,
            critical: LIGHT_CRITICAL,
            high: LIGHT_HIGH,
            medium: LIGHT_MEDIUM,
            low: LIGHT_LOW,
            safe: LIGHT_SAFE,
        }
    }

    /// The five risk colours in severity order.
    #[must_use]
    pub const fn risk(self, level: RiskLevel) -> Rgb {
        match level {
            RiskLevel::Critical => self.critical,
            RiskLevel::High => self.high,
            RiskLevel::Medium => self.medium,
            RiskLevel::Low => self.low,
            RiskLevel::QuantumSafe => self.safe,
        }
    }

    /// Blend every token toward `other` by `progress` (0..=1).
    #[must_use]
    pub fn cross_fade(self, other: Self, progress: f64) -> Self {
        Self {
            bg: self.bg.mix(other.bg, progress),
            surface: self.surface.mix(other.surface, progress),
            surface_hi: self.surface_hi.mix(other.surface_hi, progress),
            panel: self.panel.mix(other.panel, progress),
            border: self.border.mix(other.border, progress),
            text: self.text.mix(other.text, progress),
            muted: self.muted.mix(other.muted, progress),
            subtle: self.subtle.mix(other.subtle, progress),
            accent: self.accent.mix(other.accent, progress),
            accent_text: self.accent_text.mix(other.accent_text, progress),
            critical: self.critical.mix(other.critical, progress),
            high: self.high.mix(other.high, progress),
            medium: self.medium.mix(other.medium, progress),
            low: self.low.mix(other.low, progress),
            safe: self.safe.mix(other.safe, progress),
        }
    }
}

/// Risk glyphs for one rendering mode.
#[cfg(feature = "tui")]
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Glyphs {
    /// Critical marker.
    pub critical: &'static str,
    /// High marker.
    pub high: &'static str,
    /// Medium marker.
    pub medium: &'static str,
    /// Low marker.
    pub low: &'static str,
    /// Quantum-safe marker.
    pub safe: &'static str,
    /// Generic bullet.
    pub bullet: &'static str,
    /// Filled bar cell.
    pub bar_filled: char,
    /// Empty bar cell.
    pub bar_empty: char,
    /// Selection pointer.
    pub pointer: &'static str,
}

#[cfg(feature = "tui")]
impl Glyphs {
    /// Unicode glyphs for a UTF-8 terminal.
    #[must_use]
    pub const fn unicode() -> Self {
        Self {
            critical: "✖",
            high: "▲",
            medium: "●",
            low: "◆",
            safe: "✔",
            bullet: "•",
            bar_filled: '█',
            bar_empty: '░',
            pointer: "▶",
        }
    }

    /// ASCII glyphs for terminals without Unicode support.
    #[must_use]
    pub const fn ascii() -> Self {
        Self {
            critical: "[x]",
            high: "[!]",
            medium: "[*]",
            low: "[-]",
            safe: "[ok]",
            bullet: "*",
            bar_filled: '#',
            bar_empty: '-',
            pointer: ">",
        }
    }

    /// The marker for one risk level.
    #[must_use]
    pub const fn risk(self, level: RiskLevel) -> &'static str {
        match level {
            RiskLevel::Critical => self.critical,
            RiskLevel::High => self.high,
            RiskLevel::Medium => self.medium,
            RiskLevel::Low => self.low,
            RiskLevel::QuantumSafe => self.safe,
        }
    }

    /// Whether every glyph is pure ASCII.
    #[must_use]
    pub fn is_ascii(self) -> bool {
        self.critical.is_ascii()
            && self.high.is_ascii()
            && self.medium.is_ascii()
            && self.low.is_ascii()
            && self.safe.is_ascii()
            && self.bullet.is_ascii()
            && self.bar_filled.is_ascii()
            && self.bar_empty.is_ascii()
            && self.pointer.is_ascii()
    }
}

/// A resolved theme: one palette, one glyph set and one colour capability.
#[cfg(feature = "tui")]
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Theme {
    /// The resolved id; never [`ThemeId::Auto`].
    pub id: ThemeId,
    /// The resolved palette.
    pub palette: Palette,
    /// The effective colour depth (`None` in monochrome mode).
    pub depth: ColourDepth,
    /// Whether the ASCII glyph set is active.
    pub ascii: bool,
    /// Whether styles carry no colour at all.
    pub mono: bool,
}

#[cfg(feature = "tui")]
impl Theme {
    /// Resolve a theme id to a concrete palette and style set.
    ///
    /// `detected_scheme` is the terminal's own light/dark answer (normally
    /// from [`detect_scheme`]). [`ThemeId::Auto`] uses it, falling back to
    /// dark when the terminal did not answer; an explicit dark or light id
    /// ignores it. `mono` (or a [`ColourDepth::None`] depth) forces the
    /// monochrome style set, whose styles use only bold, dim, underline and
    /// reverse. This function is pure so every combination is testable.
    #[must_use]
    pub fn resolve(
        id: ThemeId,
        detected_scheme: Option<Scheme>,
        depth: ColourDepth,
        ascii: bool,
        mono: bool,
    ) -> Self {
        let id = match id {
            ThemeId::Auto => match detected_scheme {
                Some(Scheme::Light) => ThemeId::Light,
                Some(Scheme::Dark) | None => ThemeId::Dark,
            },
            ThemeId::Dark => ThemeId::Dark,
            ThemeId::Light => ThemeId::Light,
        };
        let mono = mono || matches!(depth, ColourDepth::None);
        Self {
            id,
            palette: id.palette(),
            depth: if mono { ColourDepth::None } else { depth },
            ascii,
            mono,
        }
    }

    /// Resolve a theme from the environment, querying the terminal for
    /// [`ThemeId::Auto`] only.
    #[must_use]
    pub fn resolve_from_env(id: ThemeId, depth: ColourDepth, ascii: bool, mono: bool) -> Self {
        let detected = if id == ThemeId::Auto {
            detect_scheme()
        } else {
            None
        };
        Self::resolve(id, detected, depth, ascii, mono)
    }

    /// The active risk glyph set.
    #[must_use]
    pub const fn glyphs(self) -> Glyphs {
        if self.ascii {
            Glyphs::ascii()
        } else {
            Glyphs::unicode()
        }
    }

    /// A 150 ms theme cross-fade: this palette blended toward `next`.
    ///
    /// The id, glyph mode and depth come from `next` so the header label and
    /// glyph set switch immediately while only the colours interpolate.
    #[must_use]
    pub fn cross_fade(self, next: Self, progress: f64) -> Self {
        Self {
            id: next.id,
            palette: self.palette.cross_fade(next.palette, progress),
            depth: next.depth,
            ascii: next.ascii,
            mono: next.mono,
        }
    }

    /// The glyph for one risk level.
    #[must_use]
    pub const fn glyph(self, level: RiskLevel) -> &'static str {
        self.glyphs().risk(level)
    }

    /// The style for one risk level.
    #[must_use]
    pub fn risk(&self, level: RiskLevel) -> Style {
        let (colour, modifiers, mono_modifiers) = match level {
            RiskLevel::Critical => (
                self.palette.critical,
                Modifier::BOLD | Modifier::UNDERLINED,
                Modifier::BOLD | Modifier::UNDERLINED,
            ),
            RiskLevel::High => (self.palette.high, Modifier::BOLD, Modifier::BOLD),
            RiskLevel::Medium => (
                self.palette.medium,
                Modifier::UNDERLINED,
                Modifier::UNDERLINED,
            ),
            RiskLevel::Low => (self.palette.low, Modifier::empty(), Modifier::REVERSED),
            RiskLevel::QuantumSafe => (
                self.palette.safe,
                Modifier::empty(),
                Modifier::DIM | Modifier::BOLD,
            ),
        };
        self.style(Some(colour), None, modifiers, mono_modifiers)
    }

    /// Body text.
    #[must_use]
    pub fn text(&self) -> Style {
        self.style(
            Some(self.palette.text),
            None,
            Modifier::empty(),
            Modifier::empty(),
        )
    }

    /// Secondary text.
    #[must_use]
    pub fn muted(&self) -> Style {
        self.style(
            Some(self.palette.muted),
            None,
            Modifier::empty(),
            Modifier::DIM,
        )
    }

    /// Tertiary text and disabled labels.
    #[must_use]
    pub fn subtle(&self) -> Style {
        self.style(
            Some(self.palette.subtle),
            None,
            Modifier::empty(),
            Modifier::DIM | Modifier::UNDERLINED,
        )
    }

    /// The flame accent for rules, headings and highlights.
    #[must_use]
    pub fn accent(&self) -> Style {
        self.style(
            Some(self.palette.accent),
            None,
            Modifier::BOLD,
            Modifier::BOLD,
        )
    }

    /// Text on an accent background.
    #[must_use]
    pub fn accent_text(&self) -> Style {
        self.style(
            Some(self.palette.accent_text),
            Some(self.palette.accent),
            Modifier::BOLD,
            Modifier::BOLD | Modifier::UNDERLINED,
        )
    }

    /// Hairlines and block borders.
    #[must_use]
    pub fn border(&self) -> Style {
        self.style(
            Some(self.palette.border),
            None,
            Modifier::empty(),
            Modifier::DIM,
        )
    }

    /// The screen canvas: body text on the background colour.
    #[must_use]
    pub fn canvas(&self) -> Style {
        self.style(
            Some(self.palette.text),
            Some(self.palette.bg),
            Modifier::empty(),
            Modifier::empty(),
        )
    }

    /// The interactive lift: selected rows and bar tracks.
    #[must_use]
    pub fn surface_hi(&self) -> Style {
        self.style(
            Some(self.palette.text),
            Some(self.palette.surface_hi),
            Modifier::empty(),
            Modifier::empty(),
        )
    }

    /// The bar groove behind a risk fill: empty cells over the lift.
    /// Monochrome has no colour to carry a track, so it paints nothing.
    #[must_use]
    pub fn track(&self) -> Style {
        self.style(
            None,
            Some(self.palette.surface_hi),
            Modifier::empty(),
            Modifier::empty(),
        )
    }

    /// The two-cell flame bar that marks the selected row's left edge:
    /// full blocks in Unicode, `#` pairs in ASCII mode.
    #[must_use]
    pub fn selection_bar(&self) -> &'static str {
        if self.ascii { "##" } else { "\u{2588}\u{2588}" }
    }

    /// A panel or card background.
    #[must_use]
    pub fn panel(&self) -> Style {
        self.style(
            Some(self.palette.text),
            Some(self.palette.panel),
            Modifier::empty(),
            Modifier::empty(),
        )
    }

    /// The selected table row: the interactive lift plus bold, with no
    /// foreground of its own so the row's risk colour stays visible.
    #[must_use]
    pub fn selected_row(&self) -> Style {
        self.style(
            None,
            Some(self.palette.surface_hi),
            Modifier::BOLD,
            Modifier::REVERSED,
        )
    }

    /// Critical-risk style.
    #[must_use]
    pub fn critical(&self) -> Style {
        self.risk(RiskLevel::Critical)
    }

    /// High-risk style.
    #[must_use]
    pub fn high(&self) -> Style {
        self.risk(RiskLevel::High)
    }

    /// Medium-risk style.
    #[must_use]
    pub fn medium(&self) -> Style {
        self.risk(RiskLevel::Medium)
    }

    /// Low-risk style.
    #[must_use]
    pub fn low(&self) -> Style {
        self.risk(RiskLevel::Low)
    }

    /// Quantum-safe style.
    #[must_use]
    pub fn safe(&self) -> Style {
        self.risk(RiskLevel::QuantumSafe)
    }

    /// Build one style, dropping every colour in monochrome mode.
    fn style(
        &self,
        foreground: Option<Rgb>,
        background: Option<Rgb>,
        modifiers: Modifier,
        mono_modifiers: Modifier,
    ) -> Style {
        if self.mono {
            return Style::new().add_modifier(mono_modifiers);
        }
        let mut style = Style::new().add_modifier(modifiers);
        if let Some(rgb) = foreground
            && let Some(colour) = ratatui_colour(rgb, self.depth)
        {
            style = style.fg(colour);
        }
        if let Some(rgb) = background
            && let Some(colour) = ratatui_colour(rgb, self.depth)
        {
            style = style.bg(colour);
        }
        style
    }
}

/// Detect the terminal's colour scheme.
///
/// Terminal-colorsaurus is tried first with a short timeout because it reads
/// the terminal's own answer. When that is unsupported or slow, the widely
/// supported `COLORFGBG` variable decides; when neither speaks, the caller
/// falls back to dark.
#[cfg(feature = "tui")]
#[must_use]
pub fn detect_scheme() -> Option<Scheme> {
    let mut options = terminal_colorsaurus::QueryOptions::default();
    options.timeout = std::time::Duration::from_millis(250);
    if let Ok(mode) = terminal_colorsaurus::theme_mode(options) {
        return Some(match mode {
            terminal_colorsaurus::ThemeMode::Dark => Scheme::Dark,
            terminal_colorsaurus::ThemeMode::Light => Scheme::Light,
        });
    }
    scheme_from_colorfgbg(std::env::var("COLORFGBG").ok().as_deref())
}

/// Parse `COLORFGBG` (`foreground;background`, with the background last).
///
/// The final field is the ANSI background index: 0–8 are dark, 9–15 are
/// light. `default` and malformed values return `None`.
#[cfg(feature = "tui")]
#[must_use]
fn scheme_from_colorfgbg(value: Option<&str>) -> Option<Scheme> {
    let value = value?;
    let background = value.rsplit(';').next()?.trim();
    if background.eq_ignore_ascii_case("default") {
        return None;
    }
    let index: u8 = background.parse().ok()?;
    Some(if index <= 8 {
        Scheme::Dark
    } else {
        Scheme::Light
    })
}

/// Convert a palette colour to the ratatui colour for `depth`.
#[cfg(feature = "tui")]
fn ratatui_colour(rgb: Rgb, depth: ColourDepth) -> Option<Color> {
    match downgrade(rgb, depth)? {
        Colour::TrueColor(Rgb { r, g, b }) => Some(Color::Rgb(r, g, b)),
        Colour::Ansi256(index) => Some(Color::Indexed(index)),
        Colour::Ansi16(index) => Some(match index {
            0 => Color::Black,
            1 => Color::Red,
            2 => Color::Green,
            3 => Color::Yellow,
            4 => Color::Blue,
            5 => Color::Magenta,
            6 => Color::Cyan,
            7 => Color::Gray,
            8 => Color::DarkGray,
            9 => Color::LightRed,
            10 => Color::LightGreen,
            11 => Color::LightYellow,
            12 => Color::LightBlue,
            13 => Color::LightMagenta,
            14 => Color::LightCyan,
            _ => Color::White,
        }),
    }
}

#[cfg(test)]
mod tests {
    use super::{
        BODY, CRITICAL, Colour, ColourDepth, FLAME, HIGH, LOW, MEDIUM, SAFE, downgrade,
        rgb_to_ansi16, rgb_to_ansi256,
    };

    #[test]
    fn brand_tokens_match_the_design_palette() {
        assert_eq!(FLAME, super::Rgb::new(0xEB, 0x5E, 0x28));
        assert_eq!(super::INK, super::Rgb::new(0x40, 0x3D, 0x39));
        assert_eq!(super::OFF_WHITE, super::Rgb::new(0xFF, 0xFC, 0xF2));
        assert_eq!(super::TAUPE, super::Rgb::new(0xCC, 0xC5, 0xB9));
        assert_eq!(super::MID, super::Rgb::new(0x8A, 0x84, 0x7A));
    }

    #[test]
    fn risk_tokens_are_distinct() {
        let levels = [CRITICAL, HIGH, MEDIUM, LOW, SAFE];
        for (index, colour) in levels.iter().enumerate() {
            assert!(!levels[..index].contains(colour));
        }
    }

    #[test]
    fn body_text_is_terminal_default() {
        assert_eq!(BODY, None);
    }

    #[test]
    fn truecolor_keeps_exact_channels() {
        assert_eq!(
            downgrade(FLAME, ColourDepth::TrueColor),
            Some(Colour::TrueColor(FLAME))
        );
        assert_eq!(
            Colour::TrueColor(FLAME).foreground(),
            "\u{1b}[38;2;235;94;40m"
        );
    }

    #[test]
    fn no_colour_emits_nothing() {
        assert_eq!(downgrade(FLAME, ColourDepth::None), None);
    }

    #[test]
    fn pure_red_is_the_expected_cube_entry() {
        assert_eq!(rgb_to_ansi256(super::Rgb::new(0xFF, 0x00, 0x00)), 196);
        assert_eq!(Colour::Ansi256(196).foreground(), "\u{1b}[38;5;196m");
    }

    #[test]
    fn greys_use_the_grey_ramp() {
        assert_eq!(rgb_to_ansi256(super::Rgb::new(0x80, 0x80, 0x80)), 244);
    }

    #[test]
    fn ansi16_prefers_bright_red_for_pure_red() {
        assert_eq!(rgb_to_ansi16(super::Rgb::new(0xFF, 0x00, 0x00)), 9);
        assert_eq!(Colour::Ansi16(9).foreground(), "\u{1b}[91m");
        assert_eq!(Colour::Ansi16(1).foreground(), "\u{1b}[31m");
    }
}

#[cfg(all(test, feature = "tui"))]
mod tui_theme {
    use proptest::prelude::*;

    use super::*;

    fn rgb(r: u8, g: u8, b: u8) -> Rgb {
        Rgb::new(r, g, b)
    }

    #[test]
    fn dark_palette_is_the_pinned_brand_palette() {
        let palette = Palette::dark();
        assert_eq!(palette.bg, rgb(0x25, 0x24, 0x22), "bg");
        assert_eq!(palette.surface, rgb(0x40, 0x3D, 0x39), "surface");
        assert_eq!(palette.surface_hi, rgb(0x26, 0x24, 0x22), "surface_hi");
        assert_eq!(palette.panel, rgb(0x2C, 0x2A, 0x28), "panel");
        assert_eq!(palette.border, rgb(0x97, 0x91, 0x87), "border");
        assert_eq!(palette.text, rgb(0xFF, 0xFC, 0xF2), "text");
        assert_eq!(palette.muted, rgb(0xCC, 0xC5, 0xB9), "muted");
        assert_eq!(palette.subtle, rgb(0xB2, 0xAB, 0xA0), "subtle");
        assert_eq!(palette.accent, rgb(0xEB, 0x5E, 0x28), "accent");
        assert_eq!(palette.accent_text, rgb(0x25, 0x24, 0x22), "accent_text");
        assert_eq!(palette.critical, rgb(0xEB, 0x5E, 0x28), "critical");
        assert_eq!(palette.high, rgb(0xF2, 0xA3, 0x3A), "high");
        assert_eq!(palette.medium, rgb(0xD8, 0xC5, 0x8A), "medium");
        assert_eq!(palette.low, rgb(0x9A, 0xA5, 0xA0), "low");
        assert_eq!(palette.safe, rgb(0x8F, 0xB6, 0x9C), "safe");

        // The brand constants are reused, not copied into the palette.
        assert_eq!(palette.bg, DEEP_INK);
        assert_eq!(palette.surface, INK);
        assert_eq!(palette.surface_hi, DARK_SURFACE_HI);
        assert_eq!(palette.text, OFF_WHITE);
        assert_eq!(palette.muted, TAUPE);
        assert_eq!(palette.border, DARK_BORDER);
        assert_eq!(palette.subtle, DARK_SUBTLE);
        assert_eq!(palette.panel, DARK_PANEL);
        assert_eq!(palette.accent, FLAME);
        assert_eq!(palette.accent_text, DEEP_INK);
        assert_eq!(palette.critical, CRITICAL);
        assert_eq!(palette.high, HIGH);
        assert_eq!(palette.medium, MEDIUM);
        assert_eq!(palette.low, LOW);
        assert_eq!(palette.safe, SAFE);
        // The warm ramp starts at the brand flame itself.
        assert_eq!(palette.critical, palette.accent);
    }

    #[test]
    fn light_palette_is_the_pinned_balanced_palette() {
        let palette = Palette::light();
        assert_eq!(palette.bg, rgb(0xFF, 0xFC, 0xF2), "bg");
        assert_eq!(palette.surface, rgb(0xFC, 0xF9, 0xEF), "surface");
        assert_eq!(palette.surface_hi, rgb(0xFF, 0xFD, 0xF4), "surface_hi");
        assert_eq!(palette.panel, rgb(0xFD, 0xFA, 0xF0), "panel");
        assert_eq!(palette.border, rgb(0x8A, 0x84, 0x7A), "border");
        assert_eq!(palette.text, rgb(0x40, 0x3D, 0x39), "text");
        assert_eq!(palette.muted, rgb(0x65, 0x61, 0x5A), "muted");
        assert_eq!(palette.subtle, rgb(0x72, 0x6D, 0x65), "subtle");
        assert_eq!(palette.accent, rgb(0xEB, 0x5E, 0x28), "accent");
        assert_eq!(palette.accent_text, rgb(0x25, 0x24, 0x22), "accent_text");
        assert_eq!(palette.critical, rgb(0xBC, 0x4B, 0x20), "critical");
        assert_eq!(palette.high, rgb(0xA8, 0x65, 0x0F), "high");
        assert_eq!(palette.medium, rgb(0x7D, 0x6B, 0x2E), "medium");
        assert_eq!(palette.low, rgb(0x5C, 0x6B, 0x66), "low");
        assert_eq!(palette.safe, rgb(0x3F, 0x7A, 0x5A), "safe");
    }

    #[test]
    fn every_used_pair_clears_its_contrast_threshold() {
        for (name, palette) in [("dark", Palette::dark()), ("light", Palette::light())] {
            // Risk words are painted on the dashboard canvas (`bg`), the
            // selected-row lift (`surface_hi`) and nowhere else a colour
            // carries weight, so those two backgrounds hold the text floor.
            let text_pairs = [
                ("text/bg", palette.text, palette.bg),
                ("text/surface", palette.text, palette.surface),
                ("text/panel", palette.text, palette.panel),
                ("text/surface_hi", palette.text, palette.surface_hi),
                ("muted/bg", palette.muted, palette.bg),
                ("muted/surface", palette.muted, palette.surface),
                ("muted/panel", palette.muted, palette.panel),
                ("muted/surface_hi", palette.muted, palette.surface_hi),
                ("subtle/bg", palette.subtle, palette.bg),
                ("subtle/surface", palette.subtle, palette.surface),
                ("subtle/panel", palette.subtle, palette.panel),
                ("subtle/surface_hi", palette.subtle, palette.surface_hi),
                ("accent_text/accent", palette.accent_text, palette.accent),
                ("critical/bg", palette.critical, palette.bg),
                ("critical/surface_hi", palette.critical, palette.surface_hi),
                ("high/bg", palette.high, palette.bg),
                ("high/surface_hi", palette.high, palette.surface_hi),
                ("medium/bg", palette.medium, palette.bg),
                ("medium/surface_hi", palette.medium, palette.surface_hi),
                ("low/bg", palette.low, palette.bg),
                ("low/surface_hi", palette.low, palette.surface_hi),
                ("safe/bg", palette.safe, palette.bg),
                ("safe/surface_hi", palette.safe, palette.surface_hi),
            ];
            for (label, foreground, background) in text_pairs {
                let ratio = contrast_ratio(foreground, background);
                assert!(
                    ratio >= 4.5,
                    "{name} {label} is {ratio:.3}:1, below the 4.5 text floor"
                );
            }

            // On cards (`panel`) and raised surfaces the same hues appear
            // only as bars, blocks and accent fills: graphics floor.
            let graphics_pairs = [
                ("accent/bg", palette.accent, palette.bg),
                ("accent/surface", palette.accent, palette.surface),
                ("accent/panel", palette.accent, palette.panel),
                ("accent/surface_hi", palette.accent, palette.surface_hi),
                ("border/bg", palette.border, palette.bg),
                ("border/surface", palette.border, palette.surface),
                ("border/panel", palette.border, palette.panel),
                ("critical/surface", palette.critical, palette.surface),
                ("critical/panel", palette.critical, palette.panel),
                ("high/surface", palette.high, palette.surface),
                ("high/panel", palette.high, palette.panel),
                ("medium/surface", palette.medium, palette.surface),
                ("medium/panel", palette.medium, palette.panel),
                ("low/surface", palette.low, palette.surface),
                ("low/panel", palette.low, palette.panel),
                ("safe/surface", palette.safe, palette.surface),
                ("safe/panel", palette.safe, palette.panel),
            ];
            for (label, foreground, background) in graphics_pairs {
                let ratio = contrast_ratio(foreground, background);
                assert!(
                    ratio >= 3.0,
                    "{name} {label} is {ratio:.3}:1, below the 3.0 graphics floor"
                );
            }
        }
    }

    #[test]
    fn theme_cross_fade_interpolates_and_lands_exactly() {
        let dark = Theme::resolve(ThemeId::Dark, None, ColourDepth::TrueColor, false, false);
        let light = Theme::resolve(ThemeId::Light, None, ColourDepth::TrueColor, false, false);
        assert_eq!(dark.cross_fade(light, 0.0).palette, dark.palette);
        assert_eq!(dark.cross_fade(light, 1.0).palette, light.palette);
        assert_eq!(dark.cross_fade(light, 0.5).id, ThemeId::Light);
        let midpoint = dark.cross_fade(light, 0.5).palette;
        // A 50% blend sits between the two endpoint channels.
        let low = dark.palette.bg.r.min(light.palette.bg.r);
        let high = dark.palette.bg.r.max(light.palette.bg.r);
        assert!(midpoint.bg.r >= low && midpoint.bg.r <= high);
        // `Rgb::mix` clamps any out-of-range progress.
        assert_eq!(
            Rgb::new(10, 20, 30).mix(Rgb::new(40, 50, 60), -1.0),
            Rgb::new(10, 20, 30)
        );
        assert_eq!(
            Rgb::new(10, 20, 30).mix(Rgb::new(40, 50, 60), 2.0),
            Rgb::new(40, 50, 60)
        );
    }

    #[test]
    fn contrast_ratio_matches_the_wcag_reference_points() {
        assert!((contrast_ratio(rgb(0, 0, 0), rgb(255, 255, 255)) - 21.0).abs() < 0.01);
        assert!((contrast_ratio(rgb(0x25, 0x24, 0x22), rgb(0x25, 0x24, 0x22)) - 1.0).abs() < 1e-9);
        let first = contrast_ratio(FLAME, OFF_WHITE);
        let second = contrast_ratio(OFF_WHITE, FLAME);
        assert!((first - second).abs() < 1e-9);
    }

    #[test]
    fn depth_mapping_spot_checks() {
        let truecolor = Theme::resolve(ThemeId::Dark, None, ColourDepth::TrueColor, false, false);
        assert_eq!(truecolor.text().fg, Some(Color::Rgb(0xFF, 0xFC, 0xF2)));
        assert_eq!(truecolor.accent().fg, Some(Color::Rgb(0xEB, 0x5E, 0x28)));
        assert_eq!(truecolor.panel().bg, Some(Color::Rgb(0x2C, 0x2A, 0x28)));
        assert_eq!(truecolor.canvas().bg, Some(Color::Rgb(0x25, 0x24, 0x22)));
        assert_eq!(
            truecolor.surface_hi().bg,
            Some(Color::Rgb(0x26, 0x24, 0x22))
        );
        assert_eq!(
            truecolor.selected_row().bg,
            Some(Color::Rgb(0x26, 0x24, 0x22))
        );
        // The selection paints no foreground: the row's own colours survive.
        assert_eq!(truecolor.selected_row().fg, None);

        let ansi256 = Theme::resolve(ThemeId::Dark, None, ColourDepth::Ansi256, false, false);
        assert_eq!(ansi256.accent().fg, Some(Color::Indexed(202)));
        assert_eq!(ansi256.text().fg, Some(Color::Indexed(231)));

        let ansi16 = Theme::resolve(ThemeId::Dark, None, ColourDepth::Ansi16, false, false);
        assert_eq!(ansi16.accent().fg, Some(Color::LightRed));
        assert_eq!(ansi16.text().fg, Some(Color::White));
    }

    #[test]
    fn mono_mode_produces_no_colour_and_only_allowed_modifiers() {
        let theme = Theme::resolve(
            ThemeId::Light,
            Some(Scheme::Light),
            ColourDepth::TrueColor,
            false,
            true,
        );
        assert!(theme.mono);
        assert_eq!(theme.depth, ColourDepth::None);

        let styles = [
            ("text", theme.text()),
            ("muted", theme.muted()),
            ("subtle", theme.subtle()),
            ("accent", theme.accent()),
            ("accent_text", theme.accent_text()),
            ("border", theme.border()),
            ("canvas", theme.canvas()),
            ("surface_hi", theme.surface_hi()),
            ("track", theme.track()),
            ("panel", theme.panel()),
            ("selected_row", theme.selected_row()),
            ("critical", theme.critical()),
            ("high", theme.high()),
            ("medium", theme.medium()),
            ("low", theme.low()),
            ("safe", theme.safe()),
        ];
        for (name, style) in styles {
            assert!(style.fg.is_none(), "{name} must not set a foreground");
            assert!(style.bg.is_none(), "{name} must not set a background");
            assert!(
                style.sub_modifier.is_empty(),
                "{name} must not subtract a modifier"
            );
            for forbidden in [
                Modifier::ITALIC,
                Modifier::CROSSED_OUT,
                Modifier::HIDDEN,
                Modifier::SLOW_BLINK,
                Modifier::RAPID_BLINK,
            ] {
                assert!(
                    !style.add_modifier.contains(forbidden),
                    "{name} uses a modifier outside bold/dim/underline/reverse"
                );
            }
        }

        // A no-colour depth is monochrome even when the flag is not passed.
        let none_depth = Theme::resolve(ThemeId::Dark, None, ColourDepth::None, false, false);
        assert!(none_depth.mono);
        assert!(none_depth.text().fg.is_none());
    }

    #[test]
    fn unicode_and_ascii_glyph_sets_differ() {
        let unicode = Theme::resolve(ThemeId::Dark, None, ColourDepth::TrueColor, false, false);
        let ascii = Theme::resolve(ThemeId::Dark, None, ColourDepth::TrueColor, true, false);
        let unicode = unicode.glyphs();
        let ascii = ascii.glyphs();

        for (left, right) in [
            (unicode.critical, ascii.critical),
            (unicode.high, ascii.high),
            (unicode.medium, ascii.medium),
            (unicode.low, ascii.low),
            (unicode.safe, ascii.safe),
            (unicode.bullet, ascii.bullet),
            (unicode.pointer, ascii.pointer),
        ] {
            assert_ne!(left, right);
            assert!(!left.is_empty());
            assert!(!right.is_empty());
        }
        assert_ne!(unicode.bar_filled, ascii.bar_filled);
        assert_ne!(unicode.bar_empty, ascii.bar_empty);
        assert!(ascii.is_ascii());
        assert!(!unicode.is_ascii());
    }

    #[test]
    fn auto_uses_the_detected_scheme_and_falls_back_to_dark() {
        assert_eq!(
            Theme::resolve(
                ThemeId::Auto,
                Some(Scheme::Light),
                ColourDepth::TrueColor,
                false,
                false
            )
            .id,
            ThemeId::Light
        );
        assert_eq!(
            Theme::resolve(
                ThemeId::Auto,
                Some(Scheme::Dark),
                ColourDepth::TrueColor,
                false,
                false
            )
            .id,
            ThemeId::Dark
        );
        assert_eq!(
            Theme::resolve(ThemeId::Auto, None, ColourDepth::TrueColor, false, false).id,
            ThemeId::Dark
        );
        // An explicit id never lets the detected scheme override it.
        assert_eq!(
            Theme::resolve(
                ThemeId::Dark,
                Some(Scheme::Light),
                ColourDepth::TrueColor,
                false,
                false
            )
            .id,
            ThemeId::Dark
        );
    }

    #[test]
    fn colorfgbg_background_index_decides_the_scheme() {
        assert_eq!(scheme_from_colorfgbg(Some("15;0")), Some(Scheme::Dark));
        assert_eq!(scheme_from_colorfgbg(Some("0;8")), Some(Scheme::Dark));
        assert_eq!(scheme_from_colorfgbg(Some("0;9")), Some(Scheme::Light));
        assert_eq!(scheme_from_colorfgbg(Some("0;15")), Some(Scheme::Light));
        assert_eq!(scheme_from_colorfgbg(Some("15;default")), None);
        assert_eq!(scheme_from_colorfgbg(Some("nonsense")), None);
        assert_eq!(scheme_from_colorfgbg(None), None);
    }

    proptest! {
        #[test]
        fn resolve_never_panics_for_any_combination(
            id in proptest::sample::select(vec![ThemeId::Auto, ThemeId::Dark, ThemeId::Light]),
            detected in proptest::option::of(
                proptest::sample::select(vec![Scheme::Dark, Scheme::Light])
            ),
            depth in proptest::sample::select(vec![
                ColourDepth::None,
                ColourDepth::Ansi16,
                ColourDepth::Ansi256,
                ColourDepth::TrueColor,
            ]),
            ascii in any::<bool>(),
            mono in any::<bool>(),
        ) {
            let theme = Theme::resolve(id, detected, depth, ascii, mono);
            let _ = theme.text();
            let _ = theme.muted();
            let _ = theme.subtle();
            let _ = theme.accent();
            let _ = theme.accent_text();
            let _ = theme.border();
            let _ = theme.canvas();
            let _ = theme.surface_hi();
            let _ = theme.track();
            let _ = theme.panel();
            let _ = theme.selected_row();
            let _ = theme.selection_bar();
            let _ = theme.critical();
            let _ = theme.high();
            let _ = theme.medium();
            let _ = theme.low();
            let _ = theme.safe();
            let _ = theme.glyphs();
            for level in [
                RiskLevel::Critical,
                RiskLevel::High,
                RiskLevel::Medium,
                RiskLevel::Low,
                RiskLevel::QuantumSafe,
            ] {
                let _ = theme.risk(level);
                let _ = theme.glyph(level);
            }
            prop_assert_ne!(theme.id, ThemeId::Auto);
            prop_assert_eq!(theme.ascii, ascii);
            prop_assert_eq!(theme.mono, mono || matches!(depth, ColourDepth::None));
        }
    }
}
