//! The Files tab: one row per file that carries findings.
//!
//! Columns: `PATH` (middle-truncated), `WORST`, `COUNT`, `LANGUAGE` and a
//! heat bar scaled by the largest count in the table (eighth-block glyphs,
//! ASCII falls back to `#`/`-`, exactly like the risk panel). Rows aggregate
//! the whole active findings slice; `Enter` on a row jumps to Findings
//! filtered to that path through the state machine.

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
use crate::ui::{ellipsis, truncate_end};

/// Cells of the heat bar column.
const HEAT_CELLS: u16 = 12;

/// Draw the per-file summary into `area`.
pub fn render(
    frame: &mut Frame,
    area: Rect,
    findings: &[ScoredFinding],
    view: &View,
    selected: Option<usize>,
    theme: &Theme,
) {
    let rows_all = aggregate::file_rows(findings.iter().filter(|scored| view.matches_text(scored)));
    let max = rows_all.iter().map(|row| row.count).max().unwrap_or(0);
    let rows: Vec<SumRow> = rows_all
        .iter()
        .map(|row| SumRow {
            cells: vec![
                SumCell::Path(safe_display(row.path)),
                SumCell::Risk(row.worst),
                SumCell::Text(row.count.to_string()),
                SumCell::Muted(safe_display(row.language)),
                SumCell::Bar {
                    ratio: if max == 0 {
                        0.0
                    } else {
                        f64::from(u32::try_from(row.count).unwrap_or(u32::MAX))
                            / f64::from(u32::try_from(max).unwrap_or(1))
                    },
                    level: row.worst,
                },
            ],
        })
        .collect();
    let columns = columns(theme);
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

/// Column layout: PATH stretches, the rest are fixed so all four designed
/// columns plus the heat bar always fit (the dashboard floor is 60 columns).
fn columns(theme: &Theme) -> Vec<Column> {
    let risk = risk_column(theme.ascii);
    vec![
        Column {
            header: "PATH",
            width: ColumnWidth::Fill,
        },
        Column {
            header: "WORST",
            width: ColumnWidth::Fixed(risk),
        },
        Column {
            header: "COUNT",
            width: ColumnWidth::Fixed(6),
        },
        Column {
            header: "LANGUAGE",
            width: ColumnWidth::Fixed(10),
        },
        Column {
            header: "HEAT",
            width: ColumnWidth::Fixed(HEAT_CELLS),
        },
    ]
}

/// Draw the selected file's findings — algorithm, line and risk — into the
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
    let rows = aggregate::file_rows(matching);
    let path = selected.and_then(|row| rows.get(row)).map(|row| row.path);

    let block = pane_block(theme);
    let inner = block.inner(area);
    frame.render_widget(block, area);
    if inner.width == 0 || inner.height == 0 {
        return;
    }
    let Some(path) = path else {
        frame.render_widget(
            Paragraph::new("select a file")
                .style(theme.subtle())
                .alignment(Alignment::Center),
            inner,
        );
        return;
    };

    // The file's own findings, in scan order (path, line, rule id).
    let instances: Vec<&ScoredFinding> = findings
        .iter()
        .filter(|scored| view.matches_text(scored) && scored.finding.path == path)
        .collect();
    let count_note = format!(
        "{} \u{00b7} {} finding{}",
        safe_display(path),
        instances.len(),
        if instances.len() == 1 { "" } else { "s" },
    );
    let mut lines = vec![Line::from(Span::styled(
        truncate_end(&count_note, usize::from(inner.width), ellipsis(theme.ascii)),
        theme.muted(),
    ))];
    let risk_cells = usize::from(risk_column(theme.ascii));
    let algo_cells = usize::from(inner.width)
        .saturating_sub(risk_cells + 2)
        .saturating_sub(8) // room for ":line"
        .max(6);
    let fit = usize::from(inner.height).saturating_sub(1);
    // When the file outgrows the pane, the last row carries the overflow
    // marker, so one of the data rows makes room for it.
    let room = fit.saturating_sub(usize::from(instances.len() > fit));
    for scored in instances.iter().take(room) {
        let level = scored.risk.level;
        lines.push(Line::from(vec![
            Span::styled(
                format!(
                    "{:<risk_cells$}",
                    format!("{} {}", theme.glyph(level), risk_word(level))
                ),
                theme.risk(level),
            ),
            Span::styled(
                truncate_end(
                    &safe_display(&scored.finding.algorithm),
                    algo_cells,
                    ellipsis(theme.ascii),
                ),
                theme.text(),
            ),
            Span::raw(" "),
            Span::styled(format!(":{}", scored.finding.line), theme.muted()),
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
mod tui_tabs_files {
    use ratatui::Terminal;
    use ratatui::backend::TestBackend;

    use orion_scan_core::model::{RiskLevel, ScoredFinding};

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
            .expect("draw files");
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
    fn one_row_per_file_with_headers_and_heat_bar() {
        // Uneven counts so the heat bar has a scale to work with.
        let mut findings = test_support::sample_findings();
        findings.push(test_support::scored(
            "legacy/rsa.py",
            40,
            "RSA-2048",
            "asymmetric",
            RiskLevel::Low,
        ));
        findings.push(test_support::scored(
            "legacy/rsa.py",
            55,
            "RSA-2048",
            "asymmetric",
            RiskLevel::Medium,
        ));
        let text = buffer(90, 12, &findings, Some(0));
        for header in ["PATH", "WORST", "COUNT", "LANGUAGE", "HEAT"] {
            assert!(text.contains(header), "missing header {header}: {text}");
        }
        // Every distinct path appears exactly once as a row.
        for path in [
            "legacy/rsa.py",
            "payments/card.py",
            "tokens/signing.js",
            "auth/session.py",
            "quantum/pqc.py",
        ] {
            assert!(
                text.matches(path).count() == 1,
                "{path} not exactly one row: {text}"
            );
        }
        // The busiest file leads the table with a full bar; others are thirded.
        let first_row = text.lines().nth(1).unwrap_or_default();
        assert!(
            first_row.contains("legacy/rsa.py"),
            "count desc first: {first_row}"
        );
        assert!(first_row.contains('3'), "count 3 missing: {first_row}");
        assert!(
            first_row.contains('\u{2588}'),
            "heat fill missing: {first_row}"
        );
        let single = text
            .lines()
            .find(|line| line.contains("payments/card.py"))
            .expect("payments row");
        assert!(single.contains('\u{2591}'), "heat track missing: {single}");
    }

    #[test]
    fn hostile_paths_render_as_visible_text() {
        let findings = test_support::hostile_findings();
        let mut terminal = Terminal::new(TestBackend::new(90, 12)).expect("test terminal");
        let theme = theme();
        let view = view(&findings);
        terminal
            .draw(|frame| render(frame, frame.area(), &findings, &view, None, &theme))
            .expect("draw files");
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
        assert!(text.contains("esc^[[31m"), "esc not visible: {text}");
    }

    #[test]
    fn empty_scan_shows_a_friendly_message() {
        let text = buffer(90, 8, &[], None);
        assert!(text.contains("nothing to summarise"), "{text}");
    }

    #[test]
    fn pane_lists_the_selected_files_findings_and_prompts_without_one() {
        let findings = test_support::sample_findings();
        let mut terminal = Terminal::new(TestBackend::new(44, 10)).expect("test terminal");
        let theme = theme();
        let view = view(&findings);
        terminal
            .draw(|frame| {
                super::render_pane(frame, frame.area(), &findings, &view, Some(0), &theme);
            })
            .expect("draw files pane");
        let buffer = terminal.backend().buffer();
        let text: String = (0..10)
            .map(|y| (0..44).map(|x| buffer[(x, y)].symbol()).collect::<String>())
            .collect::<Vec<_>>()
            .join("\n");
        assert!(text.contains("legacy/rsa.py"), "path missing: {text}");
        assert!(text.contains("RSA-1024"), "algorithm missing: {text}");
        assert!(text.contains("CRITICAL"), "risk missing: {text}");
        assert!(text.contains(":12"), "line missing: {text}");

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
        assert!(prompt_text.contains("select a file"), "{prompt_text}");
    }
}
