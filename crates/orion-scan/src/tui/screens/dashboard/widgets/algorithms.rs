//! The Algorithms tab: one row per algorithm found in this scan.
//!
//! Columns: `ALGORITHM`, `FAMILY`, `COUNT`, `WORST RISK`,
//! `QUANTUM-VULNERABLE` and `NIST TARGET`. Rows aggregate the whole active
//! findings slice (the risk filter belongs to the findings table and does
//! not apply here); `Enter` on a row jumps to Findings with that algorithm
//! applied as a [`view::ColumnFilter::Algorithm`] filter, which the state
//! machine performs — this widget only paints.

use ratatui::Frame;
use ratatui::layout::{Alignment, Rect};
use ratatui::text::{Line, Span};
use ratatui::widgets::Paragraph;

use orion_scan_core::model::ScoredFinding;

use crate::tui::screens::dashboard::aggregate;
use crate::tui::screens::dashboard::view::View;
use crate::tui::screens::dashboard::widgets::detail::pane_block;
use crate::tui::screens::dashboard::widgets::risk_panel::risk_word;
use crate::tui::screens::dashboard::widgets::summary::{
    self, Column, ColumnWidth, SumCell, SumRow, risk_column,
};
use crate::ui::sanitize::safe_display;
use crate::ui::theme::Theme;
use crate::ui::{ellipsis, truncate_end, truncate_middle};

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

/// Draw the selected algorithm's instances — `path:line` and risk — into the
/// right-hand pane. With no row selected the pane invites one instead of
/// sitting empty.
pub fn render_pane(
    frame: &mut Frame,
    area: Rect,
    findings: &[ScoredFinding],
    view: &View,
    selected: Option<usize>,
    theme: &Theme,
) {
    if area.width < 3 || area.height < 3 {
        return;
    }
    let matching = findings.iter().filter(|scored| view.matches_text(scored));
    let rows = aggregate::algorithm_rows(matching);
    let algorithm = selected
        .and_then(|row| rows.get(row))
        .map(|row| row.algorithm);

    let block = pane_block(theme);
    let inner = block.inner(area);
    frame.render_widget(block, area);
    if inner.width == 0 || inner.height == 0 {
        return;
    }
    let Some(algorithm) = algorithm else {
        frame.render_widget(
            Paragraph::new("select an algorithm")
                .style(theme.subtle())
                .alignment(Alignment::Center),
            inner,
        );
        return;
    };

    let instances: Vec<&ScoredFinding> = findings
        .iter()
        .filter(|scored| {
            view.matches_text(scored) && scored.finding.algorithm.eq_ignore_ascii_case(algorithm)
        })
        .collect();
    let title = format!(
        "{} \u{00b7} {} instance{}",
        safe_display(algorithm),
        instances.len(),
        if instances.len() == 1 { "" } else { "s" },
    );
    let mut lines = vec![Line::from(Span::styled(
        truncate_end(&title, usize::from(inner.width), ellipsis(theme.ascii)),
        theme.muted(),
    ))];
    let risk_cells = usize::from(risk_column(theme.ascii));
    let path_cells = usize::from(inner.width)
        .saturating_sub(risk_cells + 1)
        .max(8);
    let fit = usize::from(inner.height).saturating_sub(1);
    // The overflow marker takes a row when instances do not all fit.
    let room = fit.saturating_sub(usize::from(instances.len() > fit));
    for scored in instances.iter().take(room) {
        let level = scored.risk.level;
        let location = format!(
            "{}:{}",
            safe_display(&scored.finding.path),
            scored.finding.line
        );
        lines.push(Line::from(vec![
            Span::styled(
                truncate_middle(&location, path_cells, ellipsis(theme.ascii)),
                theme.text(),
            ),
            Span::raw(" "),
            Span::styled(
                format!("{} {}", theme.glyph(level), risk_word(level)),
                theme.risk(level),
            ),
        ]));
    }
    if instances.len() > room {
        let more = instances.len() - room;
        lines.push(Line::from(Span::styled(
            format!("+{more} more"),
            theme.subtle(),
        )));
    }
    frame.render_widget(Paragraph::new(lines).style(theme.canvas()), inner);
}

#[cfg(test)]
mod tui_tabs_algorithms {
    use ratatui::Terminal;
    use ratatui::backend::TestBackend;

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
    fn selection_paints_the_lift_and_flame_bar_across_the_row() {
        let findings = test_support::sample_findings();
        let mut terminal = Terminal::new(TestBackend::new(90, 12)).expect("test terminal");
        let theme = theme();
        let view = view(&findings);
        terminal
            .draw(|frame| render(frame, frame.area(), &findings, &view, Some(0), &theme))
            .expect("draw");
        let buffer = terminal.backend().buffer();
        let lift = ratatui::style::Color::Rgb(0x26, 0x24, 0x22);
        let flame = ratatui::style::Color::Rgb(0xEB, 0x5E, 0x28);
        // Row 1 (under the header) is the selected critical group: the lift
        // spans the row and the two gutter cells carry the flame bar.
        assert!(
            (2..90).any(|x| buffer[(x, 1)].bg == lift),
            "selection lift missing"
        );
        assert!(
            buffer[(0, 1)].fg == flame && buffer[(1, 1)].fg == flame,
            "flame selection bar missing"
        );
        // The risk hue survives the selection: the row's own critical glyph
        // (not just the gutter bar) still paints in flame.
        let risk_glyph_kept = (2..90).any(|x| {
            let cell = &buffer[(x, 1)];
            cell.symbol() == "\u{2716}" && cell.fg == flame
        });
        assert!(risk_glyph_kept, "risk colour was painted over");
    }

    #[test]
    fn pane_lists_the_selected_algorithms_instances_and_prompts_without_one() {
        let findings = test_support::sample_findings();
        let mut terminal = Terminal::new(TestBackend::new(44, 10)).expect("test terminal");
        let theme = theme();
        let view = view(&findings);
        terminal
            .draw(|frame| {
                super::render_pane(frame, frame.area(), &findings, &view, Some(0), &theme);
            })
            .expect("draw algorithms pane");
        let buffer = terminal.backend().buffer();
        let text: String = (0..10)
            .map(|y| (0..44).map(|x| buffer[(x, y)].symbol()).collect::<String>())
            .collect::<Vec<_>>()
            .join("\n");
        // Row 0 is the RSA-1024 group; its two instances name their files.
        assert!(text.contains("RSA-1024"), "title missing: {text}");
        assert!(text.contains("legacy/rsa.py"), "instance path: {text}");
        assert!(text.contains("payments/card.py"), "instance path: {text}");
        assert!(text.contains("CRITICAL"), "risk missing: {text}");

        let mut prompt = Terminal::new(TestBackend::new(44, 10)).expect("test terminal");
        prompt
            .draw(|frame| {
                super::render_pane(frame, frame.area(), &findings, &view, None, &theme);
            })
            .expect("draw empty pane");
        let prompt_text: String = (0..10)
            .map(|y| {
                (0..44)
                    .map(|x| prompt.backend().buffer()[(x, y)].symbol())
                    .collect::<String>()
            })
            .collect::<Vec<_>>()
            .join("\n");
        assert!(prompt_text.contains("select an algorithm"), "{prompt_text}");
    }
}
