//! Orion's terminal colour tokens and capability downgrade.
//!
//! These values mirror the brand tokens in the HTML exporter and the legacy
//! ECDAT palette. Renderers must take colours from here rather than spelling
//! hex values inline.
//!
//! Risk colours follow the legacy terminal palette: they are tuned for
//! readability on both light and dark backgrounds. Body text is deliberately
//! left to the terminal's default foreground ([`BODY`]) so Orion never imposes
//! a contrast choice on the user; [`FLAME`] is an accent for rules, headings
//! and highlights and must never style body copy.

use super::console::ColourDepth;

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
}

/// Brand flame, used for accents and rules.
pub const FLAME: Rgb = Rgb::new(0xEB, 0x5E, 0x28);
/// Ink, the darkest brand neutral.
pub const INK: Rgb = Rgb::new(0x40, 0x3D, 0x39);
/// Off-white, the light brand neutral.
pub const OFF_WHITE: Rgb = Rgb::new(0xFF, 0xFC, 0xF2);
/// Taupe, a quiet brand neutral.
pub const TAUPE: Rgb = Rgb::new(0xCC, 0xC5, 0xB9);
/// Mid grey, for secondary text.
pub const MID: Rgb = Rgb::new(0x8A, 0x84, 0x7A);

/// Critical risk.
pub const CRITICAL: Rgb = Rgb::new(0xFF, 0x5D, 0x5D);
/// High risk.
pub const HIGH: Rgb = Rgb::new(0xFF, 0x9A, 0x3C);
/// Medium risk.
pub const MEDIUM: Rgb = Rgb::new(0xFF, 0xD2, 0x3F);
/// Low risk.
pub const LOW: Rgb = Rgb::new(0x4C, 0xC3, 0xFF);
/// Quantum-safe.
pub const SAFE: Rgb = Rgb::new(0x4A, 0xDE, 0x80);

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
