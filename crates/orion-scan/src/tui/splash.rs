//! The 1.6 second launch splash.
//!
//! The final frame is the static lockup: seven Orion stars above the
//! [`Logo::pick`] artwork (or the one-row wordmark when the artwork cannot be
//! shown), the tagline, and the version line. The animation is expressed as
//! [`tachyonfx`] effects over a buffer that already contains that final frame:
//!
//! | Window | Element |
//! | --- | --- |
//! | 0.0–0.4 s | the constellation coalesces and twinkles |
//! | 0.2–1.0 s | the two braces slide in from the left and right edges |
//! | 0.5–1.1 s | the `o` fades up |
//! | 0.8–1.3 s | `rion` coalesces |
//! | 1.2–1.6 s | the dot pulses once |
//! | 1.2–1.6 s | the tagline and version fade in |
//!
//! Time is injected by the caller; nothing here reads a clock. A key or click
//! calls [`Splash::dismiss`], which cancels every effect so the next frame is
//! the static lockup. With motion off the caller skips the splash entirely.

use std::time::Duration;

use ratatui::buffer::Buffer;
use ratatui::layout::Rect;
use ratatui::style::{Color, Style};
use tachyonfx::{Interpolation, Motion as FxMotion, SimpleRng, fx};

use crate::tui::fx::Motion;
use crate::tui::logo::{self, Logo, LogoVariant};
use crate::ui::console::ColourDepth;
use crate::ui::theme::{self, Rgb, Theme, ThemeId};

/// Total length of the splash timeline.
pub const SPLASH_LENGTH: Duration = Duration::from_millis(1600);

/// The line under the logo.
pub const TAGLINE: &str = "Find the cryptography quantum computers will break.";

const CONSTELLATION_FADE_MS: u32 = 200;
const CONSTELLATION_TWINKLE_MS: u32 = 200;
const BRACES_START_MS: u32 = 200;
const BRACES_MS: u32 = 800;
const O_START_MS: u32 = 500;
const O_MS: u32 = 600;
const RION_START_MS: u32 = 800;
const RION_MS: u32 = 500;
const DOT_START_MS: u32 = 1200;
const DOT_MS: u32 = 400;
const TEXT_START_MS: u32 = 1200;
const TEXT_MS: u32 = 400;

const ART_WIDTH: usize = 50;
const ART_HEIGHT: usize = 15;

/// One labelled star, copied from `orion about` so both surfaces show the same
/// constellation.
struct Star {
    col: usize,
    row: usize,
    label_col: usize,
    label_row: usize,
    name: &'static str,
}

/// Betelgeuse, Bellatrix, the three belt stars, Rigel and Saiph.
const STARS: [Star; 7] = [
    Star {
        col: 8,
        row: 2,
        label_col: 11,
        label_row: 2,
        name: "Betelgeuse",
    },
    Star {
        col: 33,
        row: 1,
        label_col: 35,
        label_row: 1,
        name: "Bellatrix",
    },
    Star {
        col: 15,
        row: 7,
        label_col: 4,
        label_row: 8,
        name: "Alnitak",
    },
    Star {
        col: 22,
        row: 7,
        label_col: 19,
        label_row: 9,
        name: "Alnilam",
    },
    Star {
        col: 29,
        row: 7,
        label_col: 31,
        label_row: 8,
        name: "Mintaka",
    },
    Star {
        col: 12,
        row: 12,
        label_col: 6,
        label_row: 13,
        name: "Saiph",
    },
    Star {
        col: 38,
        row: 11,
        label_col: 40,
        label_row: 11,
        name: "Rigel",
    },
];

/// Faint connector dots between the stars.
const CONNECTORS: &[(usize, usize)] = &[
    (9, 3),
    (10, 4),
    (11, 4),
    (12, 5),
    (13, 5),
    (14, 6),
    (33, 2),
    (32, 3),
    (32, 4),
    (31, 5),
    (30, 6),
    (16, 7),
    (17, 7),
    (18, 7),
    (19, 7),
    (20, 7),
    (21, 7),
    (23, 7),
    (24, 7),
    (25, 7),
    (26, 7),
    (27, 7),
    (28, 7),
    (14, 8),
    (14, 9),
    (13, 10),
    (13, 11),
    (30, 8),
    (31, 9),
    (32, 10),
    (33, 10),
    (34, 10),
    (35, 10),
    (36, 10),
    (37, 10),
];

/// Which lockup the current area can show.
#[derive(Debug, Clone, Copy)]
enum LogoMode {
    /// The embedded half-block artwork.
    Artwork(&'static Logo),
    /// The one-row `{o}rion.` wordmark at `(x, y)`.
    Wordmark { x: u16, y: u16, width: u16 },
}

/// The rectangles the splash and its effects are laid out against.
#[derive(Debug, Clone, Copy)]
struct SplashLayout {
    area: Rect,
    constellation: Rect,
    logo_rect: Rect,
    left_brace: Rect,
    o: Rect,
    rion: Rect,
    right_brace: Rect,
    dot: Rect,
    text: Rect,
    mode: LogoMode,
}

impl SplashLayout {
    fn new(area: Rect, theme: &Theme) -> Self {
        let text_height = if area.height >= 6 { 2 } else { 0 };
        let constellation_height = ART_HEIGHT.min(usize::from(
            area.height.saturating_sub(text_height).saturating_sub(1),
        )) as u16;
        let constellation = Rect::new(
            area.x
                .saturating_add(area.width.saturating_sub(ART_WIDTH as u16) / 2),
            area.y,
            (ART_WIDTH as u16).min(area.width),
            constellation_height,
        );

        let logo_area = Rect::new(
            area.x,
            area.y.saturating_add(constellation_height),
            area.width,
            area.height
                .saturating_sub(constellation_height)
                .saturating_sub(text_height),
        );
        let text = Rect::new(
            area.x,
            area.y
                .saturating_add(area.height.saturating_sub(text_height)),
            area.width,
            text_height,
        );

        let variant = if theme.id == ThemeId::Light {
            LogoVariant::Light
        } else {
            LogoVariant::Dark
        };
        let show_artwork = !theme.ascii && !below_256(theme.depth);
        let artwork = if show_artwork {
            Logo::pick(variant, logo_area).and_then(|size| Logo::get(variant, size))
        } else {
            None
        };

        if let Some(logo) = artwork {
            let logo_rect = Rect::new(
                area.x
                    .saturating_add(area.width.saturating_sub(logo.width()) / 2),
                logo_area
                    .y
                    .saturating_add(logo_area.height.saturating_sub(logo.height()) / 2),
                logo.width(),
                logo.height(),
            );
            return Self {
                area,
                constellation,
                logo_rect,
                left_brace: percent(logo_rect, 0, 18),
                o: percent(logo_rect, 18, 45),
                rion: percent(logo_rect, 45, 82),
                right_brace: percent(logo_rect, 82, 100),
                dot: percent(logo_rect, 88, 100),
                text,
                mode: LogoMode::Artwork(logo),
            };
        }

        let width = 8u16.min(area.width);
        let x = area.x.saturating_add(area.width.saturating_sub(width) / 2);
        let y = logo_area
            .y
            .saturating_add(logo_area.height.saturating_sub(1) / 2);
        let word_cell = |index: u16| {
            if index < width {
                Rect::new(x.saturating_add(index), y, 1, 1)
            } else {
                Rect::new(x, y, 0, 0)
            }
        };
        Self {
            area,
            constellation,
            logo_rect: Rect::new(x, y, width, 1),
            left_brace: word_cell(0),
            o: word_cell(1),
            rion: Rect::new(x.saturating_add(3), y, width.saturating_sub(3).min(4), 1),
            right_brace: word_cell(2),
            dot: word_cell(7),
            text,
            mode: LogoMode::Wordmark { x, y, width },
        }
    }
}

/// Cut a horizontal percentage band out of `rect`.
fn percent(rect: Rect, from: u16, to: u16) -> Rect {
    let start = rect
        .x
        .saturating_add((u32::from(rect.width) * u32::from(from) / 100) as u16);
    let end = rect
        .x
        .saturating_add((u32::from(rect.width) * u32::from(to) / 100) as u16);
    Rect::new(start, rect.y, end.saturating_sub(start), rect.height)
}

/// The splash timeline and its live effects.
pub struct Splash {
    motion: Motion,
    enabled: bool,
    elapsed: Duration,
    finished: bool,
    ready: bool,
    last_area: Rect,
    last_theme: Option<(ThemeId, ColourDepth, bool)>,
}

impl Splash {
    /// Build a splash. With `enabled` false it renders the static lockup and
    /// reports itself finished immediately.
    #[must_use]
    pub fn new(enabled: bool) -> Self {
        Self {
            motion: Motion::new(enabled),
            enabled,
            elapsed: Duration::ZERO,
            finished: !enabled,
            ready: false,
            last_area: Rect::new(0, 0, 0, 0),
            last_theme: None,
        }
    }

    /// Whether the timeline has ended or a key/click dismissed it.
    #[must_use]
    pub fn is_finished(&self) -> bool {
        self.finished || self.elapsed >= SPLASH_LENGTH
    }

    /// Whether the splash timeline is still producing new frames.
    #[must_use]
    pub fn is_animating(&self) -> bool {
        self.enabled && !self.is_finished()
    }

    /// End the splash at once and leave the static lockup on screen.
    pub fn dismiss(&mut self) {
        self.finished = true;
        self.motion.cancel_all();
    }

    /// Advance the timeline by `dt` and draw one frame.
    ///
    /// The base lockup is painted first; the effects then hide the parts that
    /// have not arrived yet. At the end of the timeline every effect is
    /// cancelled, so the frame is byte-for-byte the static lockup.
    pub fn frame(
        &mut self,
        buf: &mut Buffer,
        area: Rect,
        theme: &Theme,
        version: &str,
        dt: Duration,
    ) {
        self.elapsed = self.elapsed.saturating_add(dt);
        if self.elapsed >= SPLASH_LENGTH {
            self.finished = true;
        }

        let layout = SplashLayout::new(area, theme);
        render_base(buf, &layout, theme, version);

        if self.finished || !self.enabled {
            self.motion.cancel_all();
            return;
        }

        let key = (theme.id, theme.depth, theme.ascii);
        if !self.ready || self.last_area != area || self.last_theme != Some(key) {
            self.motion.cancel_all();
            install_effects(&mut self.motion, &layout, theme);
            self.ready = true;
            self.last_area = area;
            self.last_theme = Some(key);
        }

        self.motion.process(buf, area, dt);
    }
}

/// Draw the finished lockup with no animation.
pub fn render_static(buf: &mut Buffer, area: Rect, theme: &Theme, version: &str) {
    let layout = SplashLayout::new(area, theme);
    render_base(buf, &layout, theme, version);
}

/// Paint the constellation, lockup and text the effects then reveal.
fn render_base(buf: &mut Buffer, layout: &SplashLayout, theme: &Theme, version: &str) {
    buf.reset();
    buf.set_style(
        layout.area,
        Style::new().bg(colour(theme.palette.bg, theme.depth)),
    );

    draw_constellation(buf, layout.constellation, theme);

    match layout.mode {
        LogoMode::Artwork(logo) => logo::render(buf, layout.logo_rect, logo, theme),
        LogoMode::Wordmark { x, y, width } => {
            logo::render_fallback(buf, Rect::new(x, y, width, 1), theme);
        }
    }

    if layout.text.height >= 1 {
        draw_centered(buf, layout.text, 0, TAGLINE, theme.text());
    }
    if layout.text.height >= 2 {
        let version = format!("orion {version}");
        draw_centered(buf, layout.text, 1, &version, theme.muted());
    }
}

/// Register the timeline on `motion`, each effect clipped to its element.
fn install_effects(motion: &mut Motion, layout: &SplashLayout, theme: &Theme) {
    let background = colour(theme.palette.bg, theme.depth);
    let accent = colour(theme.palette.accent, theme.depth);

    let constellation = fx::sequence(&[
        fx::coalesce((CONSTELLATION_FADE_MS, Interpolation::SineOut))
            .with_rng(SimpleRng::new(0x000C_057A)),
        fx::ping_pong(fx::fade_to_fg(
            accent,
            (CONSTELLATION_TWINKLE_MS, Interpolation::SineInOut),
        )),
    ]);
    add(motion, "constellation", layout.constellation, constellation);

    let left = fx::prolong_start(
        BRACES_START_MS,
        fx::slide_in(
            FxMotion::LeftToRight,
            8,
            0,
            background,
            (BRACES_MS, Interpolation::SineOut),
        ),
    );
    add(motion, "brace-left", layout.left_brace, left);

    let right = fx::prolong_start(
        BRACES_START_MS,
        fx::slide_in(
            FxMotion::RightToLeft,
            8,
            0,
            background,
            (BRACES_MS, Interpolation::SineOut),
        ),
    );
    add(motion, "brace-right", layout.right_brace, right);

    let o = fx::prolong_start(
        O_START_MS,
        fx::fade_from_fg(background, (O_MS, Interpolation::SineOut)),
    );
    add(motion, "o", layout.o, o);

    let rion = fx::prolong_start(
        RION_START_MS,
        fx::coalesce((RION_MS, Interpolation::SineOut)).with_rng(SimpleRng::new(0x0000_2105)),
    );
    add(motion, "rion", layout.rion, rion);

    let dot = fx::prolong_start(
        DOT_START_MS,
        fx::ping_pong(fx::fade_to_fg(
            accent,
            (DOT_MS / 2, Interpolation::SineInOut),
        )),
    );
    add(motion, "dot", layout.dot, dot);

    let text = fx::prolong_start(
        TEXT_START_MS,
        fx::fade_from_fg(background, (TEXT_MS, Interpolation::SineOut)),
    );
    add(motion, "tagline", layout.text, text);
}

/// Add `effect` only when its rectangle can actually be painted.
fn add(motion: &mut Motion, key: &'static str, rect: Rect, effect: tachyonfx::Effect) {
    if rect.width > 0 && rect.height > 0 {
        motion.add(key, effect.with_area(rect));
    }
}

/// Paint the seven stars, their connectors and labels inside `rect`.
fn draw_constellation(buf: &mut Buffer, rect: Rect, theme: &Theme) {
    if rect.width == 0 || rect.height == 0 {
        return;
    }
    let connector = if theme.ascii { '.' } else { '\u{00b7}' };
    let connector_style = theme.muted();
    for &(col, row) in CONNECTORS {
        put(buf, rect, col, row, connector, connector_style);
    }

    let star_style = theme.accent();
    for star in &STARS {
        put(
            buf,
            rect,
            star.col,
            star.row,
            star_symbol(!theme.ascii),
            star_style,
        );
    }

    let label_style = theme.muted();
    for star in &STARS {
        put_text(
            buf,
            rect,
            star.label_col,
            star.label_row,
            star.name,
            label_style,
        );
    }
}

/// A fully bright star glyph, with the ASCII fallback `orion about` uses.
fn star_symbol(utf8: bool) -> char {
    if utf8 { '\u{2605}' } else { '*' }
}

fn put(buf: &mut Buffer, rect: Rect, col: usize, row: usize, symbol: char, style: Style) {
    let (Ok(dx), Ok(dy)) = (u16::try_from(col), u16::try_from(row)) else {
        return;
    };
    let x = rect.x.saturating_add(dx);
    let y = rect.y.saturating_add(dy);
    if x >= rect.right() || y >= rect.bottom() {
        return;
    }
    if let Some(cell) = buf.cell_mut((x, y)) {
        cell.set_char(symbol);
        cell.set_style(style);
    }
}

fn put_text(buf: &mut Buffer, rect: Rect, col: usize, row: usize, text: &str, style: Style) {
    for (offset, symbol) in text.chars().enumerate() {
        put(buf, rect, col + offset, row, symbol, style);
    }
}

/// Draw one line centred in `area`, clipped to its width.
fn draw_centered(buf: &mut Buffer, area: Rect, row: u16, text: &str, style: Style) {
    if row >= area.height {
        return;
    }
    let width = u16::try_from(text.chars().count()).unwrap_or(u16::MAX);
    let x = area.x.saturating_add(area.width.saturating_sub(width) / 2);
    let y = area.y.saturating_add(row);
    for (offset, symbol) in text.chars().enumerate() {
        let Ok(offset) = u16::try_from(offset) else {
            break;
        };
        let column = x.saturating_add(offset);
        if column >= area.right() {
            break;
        }
        if let Some(cell) = buf.cell_mut((column, y)) {
            cell.set_char(symbol);
            cell.set_style(style);
        }
    }
}

fn below_256(depth: ColourDepth) -> bool {
    matches!(depth, ColourDepth::None | ColourDepth::Ansi16)
}

/// Map an RGB token onto the ratatui colour for the active depth.
fn colour(rgb: Rgb, depth: ColourDepth) -> Color {
    match theme::downgrade(rgb, depth) {
        Some(theme::Colour::TrueColor(Rgb { r, g, b })) => Color::Rgb(r, g, b),
        Some(theme::Colour::Ansi256(index)) => Color::Indexed(index),
        Some(theme::Colour::Ansi16(index)) => ansi16(index),
        None => Color::Reset,
    }
}

fn ansi16(index: u8) -> Color {
    match index {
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
    }
}

#[cfg(test)]
mod tui_splash {
    use std::collections::BTreeMap;
    use std::time::Duration;

    use crossterm::event::{KeyCode, KeyEvent, KeyModifiers, MouseEvent, MouseEventKind};
    use ratatui::Terminal;
    use ratatui::backend::TestBackend;
    use ratatui::buffer::Buffer;
    use ratatui::layout::Rect;
    use ratatui::style::Color;

    use super::{SPLASH_LENGTH, Splash, render_static, star_symbol};
    use crate::tui::event::AppEvent;
    use crate::tui::state::{AppState, Screen, Theme as StateTheme, update};
    use crate::ui::console::ColourDepth;
    use crate::ui::theme::{Theme, ThemeId};

    const WIDTH: u16 = 100;
    const HEIGHT: u16 = 30;
    /// Fixed, short version string so the centred lockup never depends on the
    /// crate version.
    const TEST_VERSION: &str = "0.0.0-test";

    fn theme(id: ThemeId) -> Theme {
        Theme::resolve(id, None, ColourDepth::TrueColor, false, false)
    }

    fn ascii_theme() -> Theme {
        Theme::resolve(ThemeId::Dark, None, ColourDepth::TrueColor, true, false)
    }

    fn area() -> Rect {
        Rect::new(0, 0, WIDTH, HEIGHT)
    }

    /// Draw the first frame, then step to `target_ms` in 400 ms increments.
    fn frame_at(id: ThemeId, target_ms: u64) -> Buffer {
        stepped(&theme(id), target_ms)
    }

    fn stepped(theme: &Theme, target_ms: u64) -> Buffer {
        let mut splash = Splash::new(true);
        let mut terminal = Terminal::new(TestBackend::new(WIDTH, HEIGHT)).expect("test terminal");
        let mut elapsed = 0u64;

        terminal
            .draw(|frame| {
                let area = frame.area();
                splash.frame(
                    frame.buffer_mut(),
                    area,
                    theme,
                    TEST_VERSION,
                    Duration::ZERO,
                );
            })
            .expect("first splash frame");

        while elapsed < target_ms {
            let step = (target_ms - elapsed).min(400);
            terminal
                .draw(|frame| {
                    let area = frame.area();
                    splash.frame(
                        frame.buffer_mut(),
                        area,
                        theme,
                        TEST_VERSION,
                        Duration::from_millis(step),
                    );
                })
                .expect("splash frame");
            elapsed += step;
        }

        terminal.backend().buffer().clone()
    }

    fn buffer_text(buffer: &Buffer) -> String {
        let area = *buffer.area();
        let mut out =
            String::with_capacity((usize::from(area.width) + 1) * usize::from(area.height));
        for y in 0..area.height {
            for x in 0..area.width {
                out.push_str(buffer[(x, y)].symbol());
            }
            out.push('\n');
        }
        out
    }

    fn colour_name(colour: Color) -> String {
        match colour {
            Color::Rgb(r, g, b) => format!("#{r:02X}{g:02X}{b:02X}"),
            Color::Indexed(index) => format!("indexed({index})"),
            Color::Reset => "-".to_owned(),
            other => format!("{other:?}"),
        }
    }

    fn snapshot(buffer: &Buffer) -> String {
        let mut out = buffer_text(buffer);
        let mut counts: BTreeMap<String, usize> = BTreeMap::new();
        for cell in buffer.content() {
            let key = format!("fg={} bg={}", colour_name(cell.fg), colour_name(cell.bg));
            *counts.entry(key).or_default() += 1;
        }
        out.push_str("\nstyles:\n");
        for (key, count) in counts {
            out.push_str(&format!("{count:>5} {key}\n"));
        }
        out
    }

    fn assert_frame(name: &str, id: ThemeId, target_ms: u64) {
        let buffer = frame_at(id, target_ms);
        insta::assert_snapshot!(name, snapshot(&buffer));
    }

    #[test]
    fn tui_splash_dark_0() {
        assert_frame("tui_splash_dark_0", ThemeId::Dark, 0);
    }

    #[test]
    fn tui_splash_dark_400() {
        assert_frame("tui_splash_dark_400", ThemeId::Dark, 400);
    }

    #[test]
    fn tui_splash_dark_800() {
        assert_frame("tui_splash_dark_800", ThemeId::Dark, 800);
    }

    #[test]
    fn tui_splash_dark_1200() {
        assert_frame("tui_splash_dark_1200", ThemeId::Dark, 1200);
    }

    #[test]
    fn tui_splash_dark_1600() {
        assert_frame("tui_splash_dark_1600", ThemeId::Dark, 1600);
    }

    #[test]
    fn tui_splash_light_0() {
        assert_frame("tui_splash_light_0", ThemeId::Light, 0);
    }

    #[test]
    fn tui_splash_light_400() {
        assert_frame("tui_splash_light_400", ThemeId::Light, 400);
    }

    #[test]
    fn tui_splash_light_800() {
        assert_frame("tui_splash_light_800", ThemeId::Light, 800);
    }

    #[test]
    fn tui_splash_light_1200() {
        assert_frame("tui_splash_light_1200", ThemeId::Light, 1200);
    }

    #[test]
    fn tui_splash_light_1600() {
        assert_frame("tui_splash_light_1600", ThemeId::Light, 1600);
    }

    #[test]
    fn tui_splash_last_frame_equals_the_static_logo() {
        for id in [ThemeId::Dark, ThemeId::Light] {
            let animated = frame_at(id, SPLASH_LENGTH.as_millis() as u64);
            let mut static_frame = Buffer::empty(area());
            render_static(&mut static_frame, area(), &theme(id), TEST_VERSION);
            assert_eq!(
                animated, static_frame,
                "the final {id:?} frame must be the lockup"
            );
        }
    }

    #[test]
    fn tui_splash_ends_on_its_own_at_the_timeline_end() {
        let mut splash = Splash::new(true);
        let mut buffer = Buffer::empty(area());
        splash.frame(
            &mut buffer,
            area(),
            &theme(ThemeId::Dark),
            TEST_VERSION,
            SPLASH_LENGTH,
        );
        assert!(splash.is_finished());
    }

    #[test]
    fn tui_splash_key_press_ends_within_one_update() {
        let mut state = AppState::new(
            "repo".to_owned(),
            false,
            StateTheme::Dark,
            true,
            WIDTH,
            HEIGHT,
        );
        assert_eq!(state.screen, Screen::Splash);
        let commands = update(
            &mut state,
            AppEvent::Key(KeyEvent::new(KeyCode::Char('x'), KeyModifiers::NONE)),
        );
        assert!(
            commands.is_empty(),
            "dismissing the splash issues no command"
        );
        assert_eq!(state.screen, Screen::Scanning, "one update ends the splash");
    }

    #[test]
    fn tui_splash_click_ends_within_one_update() {
        let mut state = AppState::new(
            "repo".to_owned(),
            false,
            StateTheme::Light,
            true,
            WIDTH,
            HEIGHT,
        );
        let click = MouseEvent {
            kind: MouseEventKind::Down(crossterm::event::MouseButton::Left),
            column: 4,
            row: 4,
            modifiers: KeyModifiers::NONE,
        };
        let commands = update(&mut state, AppEvent::Mouse(click));
        assert!(commands.is_empty(), "a click issues no command");
        assert_eq!(state.screen, Screen::Scanning, "one update ends the splash");
    }

    #[test]
    fn tui_splash_motion_off_skips_the_splash() {
        let state = AppState::new(
            "repo".to_owned(),
            false,
            StateTheme::Dark,
            false,
            WIDTH,
            HEIGHT,
        );
        assert_eq!(state.screen, Screen::Scanning);
    }

    #[test]
    fn tui_splash_falls_back_to_the_wordmark_on_a_small_area() {
        let mut buffer = Buffer::empty(Rect::new(0, 0, 24, 6));
        render_static(
            &mut buffer,
            Rect::new(0, 0, 24, 6),
            &theme(ThemeId::Dark),
            TEST_VERSION,
        );
        let text = buffer_text(&buffer);
        assert!(
            text.contains("{o}rion."),
            "small area must draw the wordmark:\n{text}"
        );
    }

    #[test]
    fn tui_splash_falls_back_to_the_wordmark_in_ascii_mode() {
        let mut buffer = Buffer::empty(area());
        render_static(&mut buffer, area(), &ascii_theme(), TEST_VERSION);
        let text = buffer_text(&buffer);
        assert!(
            text.contains("{o}rion."),
            "ASCII mode must draw the wordmark"
        );
    }

    #[test]
    fn tui_splash_motion_off_renders_the_static_locking() {
        let mut splash = Splash::new(false);
        let mut buffer = Buffer::empty(area());
        splash.frame(
            &mut buffer,
            area(),
            &theme(ThemeId::Dark),
            TEST_VERSION,
            Duration::ZERO,
        );
        let mut expected = Buffer::empty(area());
        render_static(&mut expected, area(), &theme(ThemeId::Dark), TEST_VERSION);
        assert_eq!(buffer, expected);
        assert!(splash.is_finished());
    }

    #[test]
    fn tui_splash_star_symbol_has_an_ascii_fallback() {
        assert_eq!(star_symbol(true), '\u{2605}');
        assert_eq!(star_symbol(false), '*');
    }

    #[test]
    fn tui_splash_fx_never_reads_the_wall_clock() {
        // Built from two fragments so this assertion cannot match itself.
        const CLOCK: &str = concat!("Instant", "::now");
        assert!(
            !include_str!("fx.rs").contains(CLOCK),
            "fx.rs must take dt from the caller"
        );
    }
}
