//! The full `{o}rion.` lockup as terminal half-block art.
//!
//! Six generated assets (dark and light variants at large, medium and small)
//! live in `assets/logo/` and are embedded at build time. Each asset is parsed
//! once into a [`Logo`]; [`Logo::pick`] selects the largest size that fits an
//! area and [`render`] paints it into a ratatui buffer.
//!
//! A terminal cell covers two vertical pixels. A transparent pair is a space,
//! one opaque pixel is an upper- or lower-half block, and two opaque pixels
//! use an upper-half block with the top pixel as the foreground and the bottom
//! pixel as the background. A missing background is filled with the theme's
//! `bg` token so the artwork sits on the themed surface.
//!
//! When the artwork cannot be shown faithfully the renderer falls back to the
//! one-row wordmark: in ASCII mode, below 256 colours, or when the area is
//! smaller than the logo it was handed.

use std::sync::OnceLock;

use ratatui::buffer::Buffer;
use ratatui::layout::Rect;
use ratatui::style::{Color, Style};

use crate::ui::console::ColourDepth;
use crate::ui::theme::{self, Rgb, Theme};

/// The two lockup variants.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum LogoVariant {
    /// Light-on-dark lockup for dark surfaces.
    Dark,
    /// Dark-on-light lockup for light surfaces.
    Light,
}

/// The three rendered widths.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum LogoSize {
    /// 64 terminal columns.
    Large,
    /// 44 terminal columns.
    Medium,
    /// 28 terminal columns.
    Small,
}

impl LogoSize {
    /// Pixel dimensions of the generated asset.
    #[must_use]
    pub const fn pixels(self) -> (u16, u16) {
        match self {
            Self::Large => (64, 22),
            Self::Medium => (44, 16),
            Self::Small => (28, 10),
        }
    }

    /// Cell dimensions of the generated asset (two pixels per row).
    #[must_use]
    pub const fn cells(self) -> (u16, u16) {
        let (width, height) = self.pixels();
        (width, height / 2)
    }
}

/// One parsed terminal cell.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct LogoCell {
    /// The block or space symbol.
    pub symbol: char,
    /// Foreground colour, absent for a fully transparent cell.
    pub foreground: Option<Rgb>,
    /// Background colour, absent for a single-pixel cell.
    pub background: Option<Rgb>,
}

/// One parsed logo asset.
#[derive(Debug)]
pub struct Logo {
    variant: LogoVariant,
    size: LogoSize,
    width: u16,
    height: u16,
    cells: Vec<LogoCell>,
}

impl Logo {
    /// The largest size that fits inside `area` for `variant`.
    ///
    /// Returns `None` when even the small artwork is too large; the caller
    /// should then draw the wordmark fallback.
    #[must_use]
    pub fn pick(variant: LogoVariant, area: Rect) -> Option<LogoSize> {
        [LogoSize::Large, LogoSize::Medium, LogoSize::Small]
            .into_iter()
            .find(|&size| {
                Self::get(variant, size)
                    .is_some_and(|logo| logo.width <= area.width && logo.height <= area.height)
            })
    }

    /// The embedded asset for a variant and size, or `None` if it is invalid.
    #[must_use]
    pub fn get(variant: LogoVariant, size: LogoSize) -> Option<&'static Logo> {
        assets().get(variant, size)
    }

    /// The variant this asset belongs to.
    #[must_use]
    pub const fn variant(&self) -> LogoVariant {
        self.variant
    }

    /// The size this asset was generated at.
    #[must_use]
    pub const fn size(&self) -> LogoSize {
        self.size
    }

    /// Width in terminal cells.
    #[must_use]
    pub const fn width(&self) -> u16 {
        self.width
    }

    /// Height in terminal cells.
    #[must_use]
    pub const fn height(&self) -> u16 {
        self.height
    }

    /// The cell at `(x, y)`, or `None` outside the artwork.
    #[must_use]
    pub fn cell(&self, x: u16, y: u16) -> Option<LogoCell> {
        if x >= self.width || y >= self.height {
            return None;
        }
        let index = usize::from(y) * usize::from(self.width) + usize::from(x);
        self.cells.get(index).copied()
    }

    fn parse(source: &str, variant: LogoVariant, size: LogoSize) -> Option<Self> {
        let mut lines = source.lines();
        let mut header = lines.next()?.split_whitespace();
        let width: u16 = header.next()?.parse().ok()?;
        let height: u16 = header.next()?.parse().ok()?;
        if header.next().is_some() || (width, height) != size.cells() {
            return None;
        }

        let capacity = usize::from(width).checked_mul(usize::from(height))?;
        let mut cells = Vec::with_capacity(capacity);
        let mut rows = 0u16;
        for line in lines {
            rows = rows.checked_add(1)?;
            if rows > height {
                return None;
            }
            let mut columns = 0u16;
            for raw in line.split('|') {
                cells.push(parse_cell(raw)?);
                columns = columns.checked_add(1)?;
                if columns > width {
                    return None;
                }
            }
            if columns != width {
                return None;
            }
        }
        if rows != height || cells.len() != capacity {
            return None;
        }

        Some(Self {
            variant,
            size,
            width,
            height,
            cells,
        })
    }
}

/// The six embedded assets, parsed once on first use.
struct Assets {
    logos: [Option<Logo>; 6],
}

impl Assets {
    fn get(&self, variant: LogoVariant, size: LogoSize) -> Option<&Logo> {
        self.logos
            .iter()
            .flatten()
            .find(|logo| logo.variant == variant && logo.size == size)
    }
}

const LOGO_SOURCES: [(&str, LogoVariant, LogoSize); 6] = [
    (
        include_str!("../../assets/logo/orion-logo-dark-l.cells"),
        LogoVariant::Dark,
        LogoSize::Large,
    ),
    (
        include_str!("../../assets/logo/orion-logo-dark-m.cells"),
        LogoVariant::Dark,
        LogoSize::Medium,
    ),
    (
        include_str!("../../assets/logo/orion-logo-dark-s.cells"),
        LogoVariant::Dark,
        LogoSize::Small,
    ),
    (
        include_str!("../../assets/logo/orion-logo-light-l.cells"),
        LogoVariant::Light,
        LogoSize::Large,
    ),
    (
        include_str!("../../assets/logo/orion-logo-light-m.cells"),
        LogoVariant::Light,
        LogoSize::Medium,
    ),
    (
        include_str!("../../assets/logo/orion-logo-light-s.cells"),
        LogoVariant::Light,
        LogoSize::Small,
    ),
];

fn assets() -> &'static Assets {
    static ASSETS: OnceLock<Assets> = OnceLock::new();
    ASSETS.get_or_init(|| Assets {
        logos: std::array::from_fn(|index| {
            let (source, variant, size) = LOGO_SOURCES[index];
            Logo::parse(source, variant, size)
        }),
    })
}

fn parse_cell(raw: &str) -> Option<LogoCell> {
    let mut fields = raw.split(',');
    let mut symbols = fields.next()?.chars();
    let symbol = symbols.next()?;
    if symbols.next().is_some() {
        return None;
    }
    let foreground = parse_colour(fields.next()?)?;
    let background = parse_colour(fields.next()?)?;
    if fields.next().is_some() {
        return None;
    }

    let valid = matches!(
        (symbol, foreground, background),
        (' ', None, None) | ('\u{2580}', Some(_), _) | ('\u{2584}', Some(_), None)
    );
    if !valid {
        return None;
    }

    Some(LogoCell {
        symbol,
        foreground,
        background,
    })
}

fn parse_colour(value: &str) -> Option<Option<Rgb>> {
    if value == "-" {
        Some(None)
    } else {
        parse_hex(value).map(Some)
    }
}

fn parse_hex(value: &str) -> Option<Rgb> {
    let bytes = value.as_bytes();
    if bytes.len() != 7 || bytes[0] != b'#' {
        return None;
    }
    Some(Rgb::new(
        hex_byte(bytes[1], bytes[2])?,
        hex_byte(bytes[3], bytes[4])?,
        hex_byte(bytes[5], bytes[6])?,
    ))
}

fn hex_byte(high: u8, low: u8) -> Option<u8> {
    Some(hex_nibble(high)? * 16 + hex_nibble(low)?)
}

fn hex_nibble(byte: u8) -> Option<u8> {
    match byte {
        b'0'..=b'9' => Some(byte - b'0'),
        b'a'..=b'f' => Some(byte - b'a' + 10),
        b'A'..=b'F' => Some(byte - b'A' + 10),
        _ => None,
    }
}

/// Draw `logo` at the top-left of `area`.
///
/// The artwork needs Unicode half blocks and at least 256 colours. When
/// `theme` cannot provide either, or when `area` is smaller than the logo,
/// this draws the one-row wordmark fallback instead.
pub fn render(buf: &mut Buffer, area: Rect, logo: &Logo, theme: &Theme) {
    if theme.ascii || below_256(theme.depth) || area.width < logo.width || area.height < logo.height
    {
        render_fallback(buf, area, theme);
        return;
    }

    let background = theme.palette.bg;
    for y in 0..logo.height {
        for x in 0..logo.width {
            let Some(cell) = logo.cell(x, y) else {
                continue;
            };
            let Some(target) = buf.cell_mut((area.x.saturating_add(x), area.y.saturating_add(y)))
            else {
                continue;
            };
            target.set_char(cell.symbol);

            let mut style = Style::new();
            if let Some(foreground) = cell
                .foreground
                .and_then(|rgb| ratatui_colour(rgb, theme.depth))
            {
                style = style.fg(foreground);
            }
            if let Some(fill) = ratatui_colour(cell.background.unwrap_or(background), theme.depth) {
                style = style.bg(fill);
            }
            target.set_style(style);
        }
    }
}

/// Draw the one-row `{o}rion.` wordmark.
///
/// Braces and the dot use the accent, the bracketed `o` uses muted, and the
/// remaining `rion` uses body text. The wordmark is clipped to `area` and
/// never wraps.
pub fn render_fallback(buf: &mut Buffer, area: Rect, theme: &Theme) {
    if area.height == 0 || area.width == 0 {
        return;
    }
    let spans = [
        ("{", theme.accent()),
        ("o", theme.muted()),
        ("}", theme.accent()),
        ("rion", theme.text()),
        (".", theme.accent()),
    ];

    let mut column = 0u16;
    for (text, style) in spans {
        for character in text.chars() {
            if column >= area.width {
                return;
            }
            let x = area.x.saturating_add(column);
            column = column.saturating_add(1);
            if let Some(target) = buf.cell_mut((x, area.y)) {
                target.set_char(character);
                target.set_style(style);
            }
        }
    }
}

fn below_256(depth: ColourDepth) -> bool {
    matches!(depth, ColourDepth::None | ColourDepth::Ansi16)
}

fn ratatui_colour(rgb: Rgb, depth: ColourDepth) -> Option<Color> {
    match theme::downgrade(rgb, depth)? {
        theme::Colour::TrueColor(Rgb { r, g, b }) => Some(Color::Rgb(r, g, b)),
        theme::Colour::Ansi256(index) => Some(Color::Indexed(index)),
        theme::Colour::Ansi16(index) => Some(match index {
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
mod tui_logo {
    use std::collections::BTreeMap;

    use ratatui::Terminal;
    use ratatui::backend::TestBackend;
    use ratatui::buffer::Buffer;
    use ratatui::layout::Rect;
    use ratatui::style::Color;

    use super::{LOGO_SOURCES, Logo, LogoSize, LogoVariant, below_256, render, render_fallback};
    use crate::ui::console::ColourDepth;
    use crate::ui::theme::{Theme, ThemeId};

    const SIZES: [(LogoSize, u16, u16); 3] = [
        (LogoSize::Large, 64, 11),
        (LogoSize::Medium, 44, 8),
        (LogoSize::Small, 28, 5),
    ];

    fn theme(id: ThemeId) -> Theme {
        Theme::resolve(id, None, ColourDepth::TrueColor, false, false)
    }

    #[test]
    fn tui_logo_every_asset_parses_with_its_declared_cell_count() {
        assert_eq!(LOGO_SOURCES.len(), 6);
        for variant in [LogoVariant::Dark, LogoVariant::Light] {
            for (size, width, height) in SIZES {
                let logo = Logo::get(variant, size)
                    .unwrap_or_else(|| panic!("missing {variant:?} {size:?} asset"));
                assert_eq!(logo.variant(), variant);
                assert_eq!(logo.size(), size);
                assert_eq!((logo.width(), logo.height()), (width, height));
                assert_eq!(
                    logo.cells.len(),
                    usize::from(width) * usize::from(height),
                    "{variant:?} {size:?} cell count"
                );

                let mut parsed = 0;
                for y in 0..height {
                    for x in 0..width {
                        let cell = logo
                            .cell(x, y)
                            .unwrap_or_else(|| panic!("missing cell {x},{y}"));
                        assert!(matches!(cell.symbol, ' ' | '\u{2580}' | '\u{2584}'));
                        parsed += 1;
                    }
                }
                assert_eq!(parsed, usize::from(width) * usize::from(height));
                assert!(logo.cell(width, 0).is_none());
                assert!(logo.cell(0, height).is_none());
            }
        }
    }

    #[test]
    fn tui_logo_sizes_report_the_generated_geometry() {
        assert_eq!(LogoSize::Large.pixels(), (64, 22));
        assert_eq!(LogoSize::Medium.pixels(), (44, 16));
        assert_eq!(LogoSize::Small.pixels(), (28, 10));
        assert_eq!(LogoSize::Large.cells(), (64, 11));
        assert_eq!(LogoSize::Medium.cells(), (44, 8));
        assert_eq!(LogoSize::Small.cells(), (28, 5));
    }

    #[test]
    fn tui_logo_pick_chooses_the_largest_size_that_fits() {
        for variant in [LogoVariant::Dark, LogoVariant::Light] {
            let cases = [
                (Rect::new(0, 0, 200, 100), Some(LogoSize::Large)),
                (Rect::new(5, 5, 64, 11), Some(LogoSize::Large)),
                (Rect::new(0, 0, 63, 100), Some(LogoSize::Medium)),
                (Rect::new(0, 0, 64, 10), Some(LogoSize::Medium)),
                (Rect::new(0, 0, 44, 8), Some(LogoSize::Medium)),
                (Rect::new(0, 0, 43, 8), Some(LogoSize::Small)),
                (Rect::new(0, 0, 44, 7), Some(LogoSize::Small)),
                (Rect::new(0, 0, 28, 5), Some(LogoSize::Small)),
                (Rect::new(0, 0, 27, 5), None),
                (Rect::new(0, 0, 28, 4), None),
                (Rect::new(0, 0, 0, 0), None),
            ];
            for (area, expected) in cases {
                assert_eq!(
                    Logo::pick(variant, area),
                    expected,
                    "{variant:?} in {area:?}"
                );
            }
        }
    }

    fn draw(theme: &Theme, size: LogoSize, variant: LogoVariant) -> (u16, u16, Buffer) {
        let logo = Logo::get(variant, size).unwrap_or_else(|| panic!("missing asset"));
        let (width, height) = (logo.width(), logo.height());
        let mut terminal = Terminal::new(TestBackend::new(width, height)).expect("test terminal");
        terminal
            .draw(|frame| {
                let area = frame.area();
                render(frame.buffer_mut(), area, logo, theme);
            })
            .expect("draw to the test backend");
        (width, height, terminal.backend().buffer().clone())
    }

    fn colour_name(colour: Color) -> String {
        match colour {
            Color::Rgb(r, g, b) => format!("#{r:02X}{g:02X}{b:02X}"),
            Color::Indexed(index) => format!("indexed({index})"),
            Color::Reset => "-".to_owned(),
            other => format!("{other:?}"),
        }
    }

    /// Grid of symbols followed by an exact histogram of cell colours.
    fn snapshot(theme: &Theme, size: LogoSize, variant: LogoVariant) -> String {
        let (width, height, buffer) = draw(theme, size, variant);
        let mut out = String::new();
        for y in 0..height {
            for x in 0..width {
                if let Some(cell) = buffer.cell((x, y)) {
                    out.push_str(cell.symbol());
                }
            }
            out.push('\n');
        }

        let mut counts: BTreeMap<String, usize> = BTreeMap::new();
        for y in 0..height {
            for x in 0..width {
                if let Some(cell) = buffer.cell((x, y)) {
                    let key = format!("fg={} bg={}", colour_name(cell.fg), colour_name(cell.bg));
                    *counts.entry(key).or_default() += 1;
                }
            }
        }

        out.push_str("\ncolours:\n");
        for (key, count) in counts {
            out.push_str(&format!("{count:>4} {key}\n"));
        }
        out
    }

    #[test]
    fn tui_logo_large_dark_snapshot() {
        insta::assert_snapshot!(
            "tui_logo_large_dark",
            snapshot(&theme(ThemeId::Dark), LogoSize::Large, LogoVariant::Dark)
        );
    }

    #[test]
    fn tui_logo_large_light_snapshot() {
        insta::assert_snapshot!(
            "tui_logo_large_light",
            snapshot(&theme(ThemeId::Light), LogoSize::Large, LogoVariant::Light)
        );
    }

    #[test]
    fn tui_logo_medium_dark_snapshot() {
        insta::assert_snapshot!(
            "tui_logo_medium_dark",
            snapshot(&theme(ThemeId::Dark), LogoSize::Medium, LogoVariant::Dark)
        );
    }

    #[test]
    fn tui_logo_medium_light_snapshot() {
        insta::assert_snapshot!(
            "tui_logo_medium_light",
            snapshot(&theme(ThemeId::Light), LogoSize::Medium, LogoVariant::Light)
        );
    }

    #[test]
    fn tui_logo_small_dark_snapshot() {
        insta::assert_snapshot!(
            "tui_logo_small_dark",
            snapshot(&theme(ThemeId::Dark), LogoSize::Small, LogoVariant::Dark)
        );
    }

    #[test]
    fn tui_logo_small_light_snapshot() {
        insta::assert_snapshot!(
            "tui_logo_small_light",
            snapshot(&theme(ThemeId::Light), LogoSize::Small, LogoVariant::Light)
        );
    }

    #[test]
    fn tui_logo_ascii_mode_draws_the_wordmark() {
        let ascii = Theme::resolve(ThemeId::Dark, None, ColourDepth::TrueColor, true, false);
        let logo = Logo::get(LogoVariant::Dark, LogoSize::Large).expect("large asset");
        let mut terminal = Terminal::new(TestBackend::new(64, 11)).expect("test terminal");
        terminal
            .draw(|frame| {
                let area = frame.area();
                render(frame.buffer_mut(), area, logo, &ascii);
            })
            .expect("draw to the test backend");

        let row: String = (0..64)
            .map(|x| {
                terminal
                    .backend()
                    .buffer()
                    .cell((x, 0))
                    .expect("cell in bounds")
                    .symbol()
                    .to_owned()
            })
            .collect();
        assert_eq!(row.trim_end(), "{o}rion.");
        let second: String = (0..64)
            .map(|x| {
                terminal
                    .backend()
                    .buffer()
                    .cell((x, 1))
                    .expect("cell in bounds")
                    .symbol()
                    .to_owned()
            })
            .collect();
        assert!(second.trim().is_empty(), "fallback must be one row only");
    }

    #[test]
    fn tui_logo_below_256_colours_draws_the_wordmark() {
        for depth in [ColourDepth::None, ColourDepth::Ansi16] {
            assert!(below_256(depth));
            let theme = Theme::resolve(ThemeId::Dark, None, depth, false, false);
            let logo = Logo::get(LogoVariant::Dark, LogoSize::Large).expect("large asset");
            let mut buffer = Buffer::empty(Rect::new(0, 0, 64, 11));
            render(&mut buffer, Rect::new(0, 0, 64, 11), logo, &theme);

            let row: String = (0..64)
                .map(|x| {
                    buffer
                        .cell((x, 0))
                        .expect("cell in bounds")
                        .symbol()
                        .to_owned()
                })
                .collect();
            assert_eq!(row.trim_end(), "{o}rion.", "depth {depth:?}");
        }
        assert!(!below_256(ColourDepth::Ansi256));
        assert!(!below_256(ColourDepth::TrueColor));
    }

    #[test]
    fn tui_logo_small_area_draws_the_wordmark_and_pick_returns_none() {
        let area = Rect::new(0, 0, 20, 3);
        assert_eq!(Logo::pick(LogoVariant::Light, area), None);

        let theme = theme(ThemeId::Light);
        let logo = Logo::get(LogoVariant::Light, LogoSize::Large).expect("large asset");
        let mut buffer = Buffer::empty(area);
        render(&mut buffer, area, logo, &theme);

        let row: String = (0..area.width)
            .map(|x| {
                buffer
                    .cell((x, 0))
                    .expect("cell in bounds")
                    .symbol()
                    .to_owned()
            })
            .collect();
        assert_eq!(row.trim_end(), "{o}rion.");
    }

    #[test]
    fn tui_logo_fallback_styles_match_the_wordmark_roles() {
        let theme = Theme::resolve(ThemeId::Dark, None, ColourDepth::TrueColor, true, false);
        let mut buffer = Buffer::empty(Rect::new(0, 0, 8, 1));
        render_fallback(&mut buffer, Rect::new(0, 0, 8, 1), &theme);

        let styles: Vec<(String, Color)> = (0..8)
            .map(|x| {
                let cell = buffer.cell((x, 0)).expect("cell in bounds");
                (cell.symbol().to_owned(), cell.fg)
            })
            .collect();
        assert_eq!(
            styles,
            vec![
                ("{".to_owned(), Color::Rgb(0xEB, 0x5E, 0x28)),
                ("o".to_owned(), Color::Rgb(0xCC, 0xC5, 0xB9)),
                ("}".to_owned(), Color::Rgb(0xEB, 0x5E, 0x28)),
                ("r".to_owned(), Color::Rgb(0xFF, 0xFC, 0xF2)),
                ("i".to_owned(), Color::Rgb(0xFF, 0xFC, 0xF2)),
                ("o".to_owned(), Color::Rgb(0xFF, 0xFC, 0xF2)),
                ("n".to_owned(), Color::Rgb(0xFF, 0xFC, 0xF2)),
                (".".to_owned(), Color::Rgb(0xEB, 0x5E, 0x28)),
            ]
        );
    }

    #[test]
    fn tui_logo_fallback_is_clipped_to_the_area() {
        let theme = theme(ThemeId::Dark);
        let mut buffer = Buffer::empty(Rect::new(0, 0, 4, 1));
        render_fallback(&mut buffer, Rect::new(0, 0, 4, 1), &theme);

        let row: String = (0..4)
            .map(|x| {
                buffer
                    .cell((x, 0))
                    .expect("cell in bounds")
                    .symbol()
                    .to_owned()
            })
            .collect();
        assert_eq!(row, "{o}r");

        let mut empty = Buffer::empty(Rect::new(0, 0, 8, 1));
        let before = empty.clone();
        render_fallback(&mut empty, Rect::new(0, 0, 8, 0), &theme);
        assert_eq!(empty, before);
    }

    #[test]
    fn tui_logo_render_fills_transparent_backgrounds_with_the_theme_bg() {
        let theme = theme(ThemeId::Dark);
        let logo = Logo::get(LogoVariant::Dark, LogoSize::Large).expect("large asset");
        let mut buffer = Buffer::empty(Rect::new(0, 0, 64, 11));
        render(&mut buffer, Rect::new(0, 0, 64, 11), logo, &theme);

        let sample = logo.cell(0, 0).expect("cell in bounds");
        let cell = buffer.cell((0, 0)).expect("cell in bounds");
        assert_eq!(cell.symbol(), sample.symbol.to_string());
        assert_eq!(cell.bg, Color::Rgb(0x25, 0x24, 0x22));
    }
}
