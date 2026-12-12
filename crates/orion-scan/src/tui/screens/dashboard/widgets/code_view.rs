//! The source window: numbered lines with the finding highlighted.
//!
//! The window comes from [`crate::tui::source`] and is still untrusted: the
//! scanned file can contain ANSI escapes, bidi controls and very long lines.
//! Every line therefore goes through [`safe_display`] and is cut to the pane
//! width; control characters become visible text instead of reaching the
//! terminal.

use ratatui::Frame;
use ratatui::layout::Rect;
use ratatui::text::{Line, Span};
use ratatui::widgets::Paragraph;

use crate::tui::source::CodeLine;
use crate::ui::sanitize::safe_display;
use crate::ui::theme::Theme;
use crate::ui::{ellipsis, truncate_end};

/// Draw the source window into `area`, one terminal row per code line.
pub fn render(frame: &mut Frame, area: Rect, window: &[CodeLine], theme: &Theme) {
    if area.width == 0 || area.height == 0 {
        return;
    }
    let lines = view_lines(window, area.width, theme);
    frame.render_widget(Paragraph::new(lines).style(theme.panel()), area);
}

/// Build the styled lines for a window, already cut to `width` columns.
#[must_use]
pub fn view_lines(window: &[CodeLine], width: u16, theme: &Theme) -> Vec<Line<'static>> {
    let digits = window
        .iter()
        .map(|line| line.number)
        .max()
        .unwrap_or(1)
        .to_string()
        .len()
        .max(2);
    // One marker cell, one space, the number, one space, the separator and
    // one trailing space.
    let gutter = digits.saturating_add(5);
    let available = usize::from(width).saturating_sub(gutter);
    let separator = if theme.ascii { "|" } else { "\u{2502}" };

    window
        .iter()
        .map(|line| {
            let marker = if line.is_finding {
                theme.glyphs().pointer
            } else {
                " "
            };
            let number = format!("{:>digits$}", line.number, digits = digits);
            let text = truncate_end(&safe_display(&line.text), available, ellipsis(theme.ascii));

            let style = if line.is_finding {
                theme.accent()
            } else {
                theme.text()
            };
            let number_style = if line.is_finding {
                theme.accent()
            } else {
                theme.subtle()
            };

            Line::from(vec![
                Span::styled(marker.to_owned(), style),
                Span::raw(" "),
                Span::styled(number, number_style),
                Span::raw(" "),
                Span::styled(separator.to_owned(), theme.border()),
                Span::raw(" "),
                Span::styled(text, style),
            ])
        })
        .collect()
}

#[cfg(test)]
mod tui_detail_code_view {
    use std::fs;

    use ratatui::Terminal;
    use ratatui::backend::TestBackend;
    use ratatui::layout::Rect;

    use super::render;
    use crate::tui::source::{MAX_SOURCE_BYTES, read_context};
    use crate::ui::console::ColourDepth;
    use crate::ui::display_width;
    use crate::ui::theme::{Theme, ThemeId};

    fn theme() -> Theme {
        Theme::resolve(ThemeId::Dark, None, ColourDepth::TrueColor, false, false)
    }

    fn buffer_text(width: u16, height: u16, window: &[crate::tui::source::CodeLine]) -> String {
        let mut terminal = Terminal::new(TestBackend::new(width, height)).expect("test terminal");
        terminal
            .draw(|frame| {
                render(frame, Rect::new(0, 0, width, height), window, &theme());
            })
            .expect("draw code view");
        let buffer = terminal.backend().buffer();
        (0..height)
            .map(|y| {
                (0..width)
                    .map(|x| buffer[(x, y)].symbol())
                    .collect::<String>()
            })
            .collect::<Vec<_>>()
            .join("\n")
    }

    #[test]
    fn tui_detail_code_view_marks_and_colours_the_finding_line() {
        let directory = tempfile::tempdir().expect("temp dir");
        fs::write(
            directory.path().join("auth.py"),
            "before\nkey = RSA.generate(1024)\nafter\n",
        )
        .expect("write source");
        let window = read_context(directory.path(), "auth.py", 2, 3).expect("read context");

        let text = buffer_text(40, 5, &window);
        assert!(text.contains("   1 \u{2502} before"), "{text}");
        assert!(
            text.contains("\u{25b6}  2 \u{2502} key = RSA.generate(1024)"),
            "finding marker missing: {text}"
        );
        assert!(text.contains("   3 \u{2502} after"), "{text}");
    }

    #[test]
    fn tui_detail_code_view_renders_escapes_and_bidi_as_visible_text() {
        let directory = tempfile::tempdir().expect("temp dir");
        let hostile = "key = \"\u{1b}[31mred\u{202e}\"\n";
        fs::write(directory.path().join("hostile.py"), hostile).expect("write source");
        let window = read_context(directory.path(), "hostile.py", 1, 3).expect("read context");

        let text = buffer_text(48, 3, &window);
        assert!(text.contains("^[[31m"), "ESC not visible: {text}");
        assert!(text.contains("\\u{202e}"), "bidi not visible: {text}");
        assert!(!text.contains('\u{1b}'), "raw escape reached the buffer");
        assert!(!text.contains('\u{202e}'), "raw bidi reached the buffer");
    }

    #[test]
    fn tui_detail_code_view_truncates_a_one_mib_single_line() {
        let directory = tempfile::tempdir().expect("temp dir");
        let long = "A".repeat(MAX_SOURCE_BYTES as usize);
        fs::write(directory.path().join("big.py"), long).expect("write big file");
        let window = read_context(directory.path(), "big.py", 1, 3).expect("read big file");
        assert_eq!(window.len(), 1);

        let width = 40u16;
        let text = buffer_text(width, 2, &window);
        let first = text.lines().next().unwrap_or_default();
        assert!(
            display_width(first.trim_end()) <= usize::from(width),
            "line exceeded the pane: {first:?}"
        );
        assert!(
            first.contains('\u{2026}'),
            "long line was not truncated: {first:?}"
        );
    }

    #[test]
    fn tui_detail_code_view_binary_bytes_render_without_controls() {
        let directory = tempfile::tempdir().expect("temp dir");
        let bytes = [0xff, 0x00, 0x1b, 0x5b, 0x33, 0x31, 0x6d, 0x80, b'\n'];
        fs::write(directory.path().join("binary.bin"), bytes).expect("write binary");
        let window =
            read_context(directory.path(), "binary.bin", 1, 3).expect("lossy decoding never fails");

        let text = buffer_text(32, 2, &window);
        assert!(!text.contains('\u{1b}'), "raw escape reached the buffer");
        assert!(text.contains("^[["), "escape not visible: {text}");
        assert!(text.contains("^@"), "NUL not visible: {text}");
    }
}
