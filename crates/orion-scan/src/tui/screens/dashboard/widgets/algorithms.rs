//! The Algorithms tab: one row per algorithm found in this scan.
//!
//! Columns: `ALGORITHM`, `FAMILY`, `COUNT`, `WORST RISK`,
//! `QUANTUM-VULNERABLE` and `NIST TARGET`. Rows aggregate the whole active
//! findings slice (the risk filter belongs to the findings table and does
//! not apply here); `Enter` on a row jumps to Findings with that algorithm
//! applied as a [`view::ColumnFilter::Algorithm`] filter, which the state
//! machine performs — this widget only paints.

use ratatui::Frame;
use ratatui::layout::Rect;

use orion_scan_core::model::ScoredFinding;

use crate::tui::screens::dashboard::aggregate;
use crate::tui::screens::dashboard::view::View;
use crate::tui::screens::dashboard::widgets::summary::{
    self, Column, ColumnWidth, SumCell, SumRow, risk_column,
};
use crate::ui::sanitize::safe_display;
use crate::ui::theme::Theme;

/// Draw the algorithm summary into `area`.
pub fn render(
    frame: &mut Frame,
    area: Rect,
    findings: &[ScoredFinding],
    view: &View,
    selected: Option<usize>,
    theme: &Theme,
) {
    let rows = rows(findings.iter().filter(|scored| view.matches_text(scored)));
    let columns = columns(area.width, theme);
    summary::render(
        frame,
        area,
        &columns,
        &rows,
        selected,
        "nothing to summarise: the scan found no crypto usage",
        theme,
    );
}

/// Column layout for the current width. Both branches carry the six
/// designed columns; roomy bodies give `ALGORITHM` the flexible width and
/// tight bodies give it a fixed count while `NIST TARGET` stretches.
fn columns(width: u16, theme: &Theme) -> Vec<Column> {
    let risk = risk_column(theme.ascii);
    if width >= 90 {
        vec![
            Column {
                header: "ALGORITHM",
                width: ColumnWidth::Fill,
            },
            Column {
                header: "FAMILY",
                width: ColumnWidth::Fixed(12),
            },
            Column {
                header: "COUNT",
                width: ColumnWidth::Fixed(6),
            },
            Column {
                header: "WORST RISK",
                width: ColumnWidth::Fixed(risk),
            },
            Column {
                header: "QUANTUM-VULNERABLE",
                width: ColumnWidth::Fixed(18),
            },
            Column {
                header: "NIST TARGET",
                width: ColumnWidth::Fixed(18),
            },
        ]
    } else {
        vec![
            Column {
                header: "ALGORITHM",
                width: ColumnWidth::Fixed(12),
            },
            Column {
                header: "FAMILY",
                width: ColumnWidth::Fixed(10),
            },
            Column {
                header: "COUNT",
                width: ColumnWidth::Fixed(5),
            },
            Column {
                header: "WORST RISK",
                width: ColumnWidth::Fixed(risk),
            },
            Column {
                header: "QUANTUM-VULNERABLE",
                width: ColumnWidth::Fixed(12),
            },
            Column {
                header: "NIST TARGET",
                width: ColumnWidth::Fill,
            },
        ]
    }
}

/// Aggregate rows as summary cells.
fn rows<'a, I>(findings: I) -> Vec<SumRow>
where
    I: IntoIterator<Item = &'a ScoredFinding>,
{
    aggregate::algorithm_rows(findings)
        .into_iter()
        .map(|row| SumRow {
            cells: vec![
                SumCell::Text(safe_display(row.algorithm)),
                SumCell::Muted(safe_display(row.family)),
                SumCell::Text(row.count.to_string()),
                SumCell::Risk(row.worst),
                SumCell::Muted(if row.quantum_vulnerable {
                    "yes".to_owned()
                } else {
                    "no".to_owned()
                }),
                SumCell::Muted(safe_display(row.nist_target)),
            ],
        })
        .collect()
}

#[cfg(test)]
mod tui_tabs_algorithms {
    use ratatui::Terminal;
    use ratatui::backend::TestBackend;
    use ratatui::style::Color;

    use orion_scan_core::model::ScoredFinding;

    use super::render;
    use crate::tui::screens::dashboard::test_support;
    use crate::tui::screens::dashboard::view::View;
    use crate::ui::console::ColourDepth;
    use crate::ui::theme::{Theme, ThemeId};

    fn theme() -> Theme {
        Theme::resolve(ThemeId::Dark, None, ColourDepth::TrueColor, false, false)
    }

    fn view(findings: &[ScoredFinding]) -> View {
        let mut view = View::new();
        view.rebuild(findings);
        view
    }

    fn buffer(
        width: u16,
        height: u16,
        findings: &[ScoredFinding],
        selected: Option<usize>,
    ) -> String {
        let mut terminal = Terminal::new(TestBackend::new(width, height)).expect("test terminal");
        let theme = theme();
        let view = view(findings);
        terminal
            .draw(|frame| render(frame, frame.area(), findings, &view, selected, &theme))
            .expect("draw algorithms");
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
    fn shows_headers_and_one_row_per_algorithm() {
        let findings = test_support::sample_findings();
        let text = buffer(90, 12, &findings, Some(0));
        for header in [
            "ALGORITHM",
            "FAMILY",
            "COUNT",
            "WORST RISK",
            "QUANTUM-VULNERABLE",
            "NIST TARGET",
        ] {
            assert!(text.contains(header), "missing header {header}: {text}");
        }
        // RSA-1024 groups its two critical findings; the ML-KEM row is safe.
        assert!(text.contains("RSA-1024"), "rsa row missing: {text}");
        assert!(text.contains("ML-KEM-768"), "pqc row missing: {text}");
        // Worst risk first, and the grouped count is 2.
        let first = text.lines().nth(1).unwrap_or_default();
        assert!(first.contains("RSA-1024"), "worst row first: {first:?}");
        assert!(first.contains('2'), "group count missing: {first:?}");
        assert!(first.contains("CRITICAL"), "worst risk missing: {first:?}");
    }

    #[test]
    fn empty_scan_shows_a_friendly_message() {
        let text = buffer(90, 8, &[], None);
        assert!(text.contains("nothing to summarise"), "{text}");
    }

    #[test]
    fn hostile_names_render_as_visible_text() {
        let findings = test_support::hostile_findings();
        let mut terminal = Terminal::new(TestBackend::new(90, 12)).expect("test terminal");
        let theme = theme();
        let view = view(&findings);
        terminal
            .draw(|frame| render(frame, frame.area(), &findings, &view, None, &theme))
            .expect("draw algorithms");
        let buffer = terminal.backend().buffer();
        for cell in buffer.content() {
            for character in cell.symbol().chars() {
                assert!(
                    !character.is_control(),
                    "raw control character {:?} reached the buffer",
                    character as u32
                );
            }
        }
        let text = (0..12)
            .map(|y| (0..90).map(|x| buffer[(x, y)].symbol()).collect::<String>())
            .collect::<Vec<_>>()
            .join("\n");
        assert!(text.contains("RSA^[[0m"), "esc not visible: {text}");
        assert!(text.contains("ECDSA-256\\n"), "newline not visible: {text}");
    }

    #[test]
    fn selection_paints_the_accent_background_across_the_row() {
        let findings = test_support::sample_findings();
        let mut terminal = Terminal::new(TestBackend::new(90, 12)).expect("test terminal");
        let theme = theme();
        let view = view(&findings);
        terminal
            .draw(|frame| render(frame, frame.area(), &findings, &view, Some(0), &theme))
            .expect("draw");
        let buffer = terminal.backend().buffer();
        // Row 1 (under the header) is the selected critical group.
        let accent = Color::Rgb(0xEB, 0x5E, 0x28);
        assert!(
            (0..90).any(|x| buffer[(x, 1)].bg == accent),
            "selection background missing"
        );
    }
}
