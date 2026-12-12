//! Modal help, export picker, filter line and toast.
//!
//! Everything here is painted *over* a screen that has already drawn its base
//! frame. The help table reads the same [`KEYMAP`] the state machine routes,
//! so the documentation cannot drift from the bindings. Untrusted strings
//! (export paths, filter text) arrive through [`safe_display`] / the state
//! machine and are never interpreted as terminal control.

use std::path::Path;

use ratatui::Frame;
use ratatui::layout::Rect;
use ratatui::style::{Color, Modifier, Style};
use ratatui::text::{Line, Span};
use ratatui::widgets::{Block, Clear, Paragraph};

use crate::tui::keymap::{KEYMAP, Scope};
use crate::tui::logo::{Logo, LogoSize, LogoVariant};
use crate::tui::state::{ExportFormat, FilterEdit, Toast, ToastLevel};
use crate::ui::footer;
use crate::ui::sanitize::safe_display;
use crate::ui::theme::{self, Rgb, Theme};

/// Draw the `?` help overlay: small logo, version, free-tier hint and the
/// keymap table, all in as many columns as the width allows.
pub fn draw_help(frame: &mut Frame, area: Rect, theme: &Theme, hints: bool, version: &str) {
    if area.width == 0 || area.height == 0 {
        return;
    }
    frame.render_widget(Clear, area);
    frame.render_widget(Block::new().style(theme.panel()), area);

    let header_rows = help_header(frame, area, theme, hints, version);
    let table = Rect {
        x: area.x,
        y: area.y.saturating_add(header_rows),
        width: area.width,
        height: area.height.saturating_sub(header_rows),
    };
    draw_keymap(frame, table, theme);
}

/// Paint the logo/version/close/hint block and return its height in rows.
fn help_header(frame: &mut Frame, area: Rect, theme: &Theme, hints: bool, version: &str) -> u16 {
    let compact = area.width < 40;
    let variant = if theme.id == crate::ui::theme::ThemeId::Light {
        LogoVariant::Light
    } else {
        LogoVariant::Dark
    };
    let mut rows = 0u16;

    if compact {
        if let Some(logo) = Logo::get(variant, LogoSize::Small) {
            crate::tui::logo::render(
                frame.buffer_mut(),
                Rect::new(area.x, area.y, logo.width().min(area.width), 1),
                logo,
                theme,
            );
            rows = 1;
        }
    } else if let Some(logo) = Logo::get(variant, LogoSize::Small) {
        let logo_area = Rect::new(
            area.x.saturating_add(1),
            area.y,
            logo.width().min(area.width.saturating_sub(1)),
            logo.height().min(area.height),
        );
        crate::tui::logo::render(frame.buffer_mut(), logo_area, logo, theme);
        rows = logo.height().min(area.height);

        let text_x = area.x.saturating_add(logo.width()).saturating_add(2);
        let text_width = area.right().saturating_sub(text_x);
        if text_width > 8 {
            put_line(
                frame,
                Rect::new(text_x, area.y.saturating_add(1), text_width, 1),
                Line::from(Span::styled(format!("orion {version}"), theme.text())),
            );
            let close_hint = if theme.ascii {
                "KEYBOARD HELP  -  ? or Esc closes"
            } else {
                "KEYBOARD HELP  ·  ? or Esc closes"
            };
            put_line(
                frame,
                Rect::new(text_x, area.y.saturating_add(3), text_width, 1),
                Line::from(Span::styled(close_hint, theme.accent())),
            );
        }
    }

    let hint_row = if compact { rows } else { rows.max(5) };
    if hints && hint_row < area.height {
        put_line(
            frame,
            Rect::new(
                area.x.saturating_add(1),
                area.y.saturating_add(hint_row),
                area.width.saturating_sub(2),
                1,
            ),
            Line::from(Span::styled(
                footer::upsell_text().to_owned(),
                theme.subtle(),
            )),
        );
        hint_row.saturating_add(1)
    } else {
        hint_row
    }
}

/// Paint the keymap table in one, two or three columns.
fn draw_keymap(frame: &mut Frame, area: Rect, theme: &Theme) {
    if area.width == 0 || area.height == 0 {
        return;
    }
    let lines = keymap_lines(theme);
    if lines.is_empty() {
        return;
    }
    let columns = if area.width >= 150 {
        3
    } else if area.width >= 92 {
        2
    } else {
        1
    };
    let per_column = lines.len().div_ceil(columns);
    let column_width = area.width.div_ceil(u16::try_from(columns).unwrap_or(1));

    for column in 0..columns {
        let start = column.saturating_mul(per_column);
        let end = (start + per_column).min(lines.len());
        if start >= end {
            break;
        }
        let x = area.x.saturating_add(
            u16::try_from(column)
                .unwrap_or(0)
                .saturating_mul(column_width),
        );
        let width = column_width.min(area.right().saturating_sub(x));
        let rect = Rect {
            x,
            y: area.y,
            width,
            height: area
                .height
                .min(u16::try_from(per_column).unwrap_or(area.height)),
        };
        put_line(frame, rect, Paragraph::new(lines[start..end].to_vec()));
    }
}

/// The table rows: one heading per non-empty scope, then key + label.
fn keymap_lines(theme: &Theme) -> Vec<Line<'static>> {
    let mut lines = Vec::new();
    for scope in [
        Scope::Global,
        Scope::Splash,
        Scope::Scanning,
        Scope::Dashboard,
        Scope::Error,
    ] {
        let bindings: Vec<_> = KEYMAP
            .iter()
            .filter(|binding| binding.scope == scope)
            .collect();
        if bindings.is_empty() {
            continue;
        }
        lines.push(Line::from(Span::styled(
            scope.title().to_owned(),
            theme.accent(),
        )));
        for binding in bindings {
            lines.push(Line::from(vec![
                Span::raw("  "),
                Span::styled(binding.key.label(), theme.text()),
                Span::raw("  "),
                Span::styled(binding.label.to_owned(), theme.muted()),
            ]));
        }
    }
    lines
}

/// Draw the `e` export format picker.
pub fn draw_export(frame: &mut Frame, area: Rect, theme: &Theme, selected: usize) {
    let width = area.width.saturating_sub(4).min(58);
    let height = u16::try_from(ExportFormat::ALL.len()).unwrap_or(6) + 5;
    let rect = centered(area, width, height);
    if rect.width == 0 || rect.height == 0 {
        return;
    }
    frame.render_widget(Clear, rect);
    frame.render_widget(Block::new().style(theme.panel()), rect);

    let mut lines = vec![Line::from(Span::styled("EXPORT RESULTS", theme.accent()))];
    for (index, format) in ExportFormat::ALL.iter().enumerate() {
        let marker = if index == selected {
            if theme.ascii { "> " } else { "▶ " }
        } else {
            "  "
        };
        let style = if index == selected {
            theme.selected_row()
        } else {
            theme.text()
        };
        lines.push(Line::from(vec![
            Span::styled(marker.to_owned(), theme.accent()),
            Span::styled(format!("{:<9}", format.label()), style),
            Span::styled(format.filename().to_owned(), theme.muted()),
        ]));
    }
    let footer = if theme.ascii {
        "Enter writes to the current directory - Esc cancels"
    } else {
        "Enter writes to the current directory · Esc cancels"
    };
    lines.push(Line::from(Span::styled(footer, theme.subtle())));
    put_line(
        frame,
        Rect {
            x: rect.x.saturating_add(1),
            y: rect.y.saturating_add(1),
            width: rect.width.saturating_sub(2),
            height: rect.height.saturating_sub(2),
        },
        Paragraph::new(lines),
    );
}

/// The overwrite confirmation prompt.
pub fn draw_export_confirm(
    frame: &mut Frame,
    area: Rect,
    theme: &Theme,
    path: &Path,
    format: ExportFormat,
) {
    let width = area.width.saturating_sub(4).min(64);
    let rect = centered(area, width, 7);
    if rect.width == 0 || rect.height == 0 {
        return;
    }
    frame.render_widget(Clear, rect);
    frame.render_widget(Block::new().style(theme.panel()), rect);
    let shown = safe_display(&path.display().to_string());
    let lines = vec![
        Line::from(Span::styled("OVERWRITE REPORT?", theme.accent())),
        Line::from(Span::styled(shown, theme.text())),
        Line::from(Span::styled(
            format!(
                "{} already exists. y overwrites{}n or Esc cancels",
                format.label(),
                if theme.ascii { " - " } else { " · " }
            ),
            theme.muted(),
        )),
    ];
    put_line(
        frame,
        Rect {
            x: rect.x.saturating_add(1),
            y: rect.y.saturating_add(1),
            width: rect.width.saturating_sub(2),
            height: rect.height.saturating_sub(2),
        },
        Paragraph::new(lines),
    );
}

/// Draw the one-line filter editor, or the applied-filter reminder.
pub fn draw_filter(frame: &mut Frame, area: Rect, theme: &Theme, edit: &FilterEdit) {
    if area.width < 4 || area.height == 0 {
        return;
    }
    let before = &edit.text[..edit.cursor.min(edit.text.len())];
    let after = &edit.text[edit.cursor.min(edit.text.len())..];
    let cursor = if theme.ascii { "|" } else { "▏" };
    let mut spans = vec![
        Span::styled("filter: ", theme.accent()),
        Span::styled(safe_display(before), theme.text()),
        Span::styled(cursor.to_owned(), theme.accent()),
        Span::styled(safe_display(after), theme.text()),
    ];
    spans.push(Span::styled(
        "  Enter applies · Esc cancels",
        theme.subtle(),
    ));
    let rect = Rect {
        x: area.x,
        y: area.bottom().saturating_sub(1),
        width: area.width,
        height: 1,
    };
    frame.render_widget(Block::new().style(theme.panel()), rect);
    put_line(frame, rect, Line::from(spans));
}

/// Draw the applied filter as a reminder when the editor is closed.
pub fn draw_applied_filter(frame: &mut Frame, area: Rect, theme: &Theme, text: &str) {
    if text.is_empty() || area.width < 8 || area.height == 0 {
        return;
    }
    let rect = Rect {
        x: area.x,
        y: area.bottom().saturating_sub(1),
        width: area.width,
        height: 1,
    };
    frame.render_widget(Block::new().style(theme.panel()), rect);
    put_line(
        frame,
        rect,
        Line::from(vec![
            Span::styled("filter: ", theme.accent()),
            Span::styled(safe_display(text), theme.text()),
            Span::styled("  Esc clears", theme.subtle()),
        ]),
    );
}

/// Draw the transient export toast near the bottom-right corner.
pub fn draw_toast(
    frame: &mut Frame,
    area: Rect,
    theme: &Theme,
    toast: &Toast,
    motion: bool,
    reserve: bool,
) {
    if area.width < 8 || area.height == 0 {
        return;
    }
    let alpha = toast.alpha(motion);
    if alpha <= 0.0 {
        return;
    }
    let text = format!(" {} ", toast.message);
    let width = u16::try_from(text.chars().count())
        .unwrap_or(u16::MAX)
        .min(area.width.saturating_sub(2));
    if width == 0 {
        return;
    }
    let bottom = if reserve {
        area.bottom().saturating_sub(2)
    } else {
        area.bottom().saturating_sub(1)
    };
    let rect = Rect {
        x: area.right().saturating_sub(width.saturating_add(1)),
        y: bottom,
        width,
        height: 1,
    };
    frame.render_widget(
        Block::new().style(toast_style(theme, toast.level, alpha)),
        rect,
    );
    put_line(
        frame,
        rect,
        Line::from(Span::styled(text, toast_style(theme, toast.level, alpha))),
    );
}

/// A one-row rectangle centred in `area`, clamped to it.
fn centered(area: Rect, width: u16, height: u16) -> Rect {
    let width = width.min(area.width);
    let height = height.min(area.height);
    Rect {
        x: area.x.saturating_add(area.width.saturating_sub(width) / 2),
        y: area
            .y
            .saturating_add(area.height.saturating_sub(height) / 2),
        width,
        height,
    }
}

/// Paint a widget into `area` without wrapping.
fn put_line<W>(frame: &mut Frame, area: Rect, widget: W)
where
    W: ratatui::widgets::Widget,
{
    frame.render_widget(widget, area);
}

/// Blend the toast colour into the panel as `alpha` exposes it.
fn toast_style(theme: &Theme, level: ToastLevel, alpha: f64) -> Style {
    if theme.mono {
        return if alpha >= 0.5 {
            Style::new().add_modifier(Modifier::REVERSED | Modifier::BOLD)
        } else {
            Style::new().add_modifier(Modifier::DIM)
        };
    }
    let (background, foreground) = match level {
        ToastLevel::Success => (theme.palette.accent, theme.palette.accent_text),
        ToastLevel::Error => (theme.palette.critical, theme.palette.accent_text),
    };
    let background = theme.palette.panel.mix(background, alpha);
    let foreground = theme.palette.text.mix(foreground, alpha);
    let mut style = Style::new();
    if let Some(colour) = ratatui_colour(foreground, theme) {
        style = style.fg(colour);
    }
    if let Some(colour) = ratatui_colour(background, theme) {
        style = style.bg(colour);
    }
    style
}

/// Map an RGB token through the theme's colour depth.
fn ratatui_colour(rgb: Rgb, theme: &Theme) -> Option<Color> {
    match theme::downgrade(rgb, theme.depth)? {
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
mod tui_actions_overlay {
    use ratatui::Terminal;
    use ratatui::backend::TestBackend;
    use ratatui::buffer::Buffer;

    use super::draw_help;
    use crate::tui::keymap::KEYMAP;
    use crate::ui::console::ColourDepth;
    use crate::ui::theme::{Theme, ThemeId};

    /// Fixed version so the help snapshot never depends on the crate version.
    const TEST_VERSION: &str = "0.0.0-test";

    fn theme(id: ThemeId) -> Theme {
        Theme::resolve(id, None, ColourDepth::TrueColor, false, false)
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

    fn help(id: ThemeId, hints: bool) -> String {
        let mut terminal = Terminal::new(TestBackend::new(120, 36)).expect("test terminal");
        let theme = theme(id);
        terminal
            .draw(|frame| draw_help(frame, frame.area(), &theme, hints, TEST_VERSION))
            .expect("draw help");
        buffer_text(terminal.backend().buffer())
    }

    #[test]
    fn tui_actions_overlay_help_dark() {
        insta::assert_snapshot!("tui_actions_overlay_help_dark", help(ThemeId::Dark, true));
    }

    #[test]
    fn tui_actions_overlay_help_light() {
        insta::assert_snapshot!("tui_actions_overlay_help_light", help(ThemeId::Light, true));
    }

    #[test]
    fn tui_actions_overlay_help_is_built_from_the_keymap_and_hint_gate() {
        let text = help(ThemeId::Dark, true);
        assert!(
            text.contains("{o}rion.") || text.contains('▀'),
            "small logo missing: {text}"
        );
        assert!(
            text.contains(&format!("orion {TEST_VERSION}")),
            "version missing: {text}"
        );
        assert!(text.contains("KEYBOARD HELP"), "help title missing: {text}");
        assert!(text.contains("Argus"), "free-tier hint missing: {text}");
        for binding in KEYMAP {
            assert!(
                text.contains(binding.label),
                "keymap label {:?} missing from the overlay",
                binding.label
            );
            assert!(
                text.contains(&binding.key.label()),
                "key {:?} missing from the overlay",
                binding.key
            );
        }

        let without = help(ThemeId::Dark, false);
        assert!(
            !without.contains("Argus"),
            "ORION_NO_HINTS must hide the hint line"
        );
    }
}
