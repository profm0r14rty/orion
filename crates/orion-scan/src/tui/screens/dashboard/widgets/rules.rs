//! The Rules tab: the loaded rule pack and its activity in this scan.
//!
//! The upper table lists `ID`, `NAME`, `FAMILY`, `PATTERNS` (compiled
//! language patterns) and `HITS` (findings attributed to the rule by this
//! scan); the pane below shows the selected rule's post-quantum
//! recommendation and its embedded test-snippet count. Rule metadata is
//! trusted repository data, but every string still goes through
//! [`safe_display`] like the rest of the dashboard.

use ratatui::Frame;
use ratatui::layout::{Alignment, Constraint, Layout, Rect};
use ratatui::text::{Line, Span};
use ratatui::widgets::{Block, BorderType, Borders, Paragraph};

use orion_scan_core::model::ScoredFinding;
use orion_scan_core::rules::RuleSet;

use crate::tui::screens::dashboard::aggregate;
use crate::tui::screens::dashboard::view::View;
use crate::tui::screens::dashboard::widgets::summary::{
    self, Column, ColumnWidth, SumCell, SumRow,
};
use crate::ui::sanitize::safe_display;
use crate::ui::theme::Theme;
use crate::ui::{ellipsis, truncate_end, wrap_lines};

/// Rows reserved for the recommendation pane below the table.
const PANE_ROWS: u16 = 11;

/// Draw the rule table plus the selected rule's pane into `area`.
pub fn render(
    frame: &mut Frame,
    area: Rect,
    rules: Option<&RuleSet>,
    findings: &[ScoredFinding],
    view: &View,
    selected: Option<usize>,
    theme: &Theme,
) {
    if area.width == 0 || area.height == 0 {
        return;
    }
    let Some(ruleset) = rules else {
        frame.render_widget(
            Paragraph::new("no rule pack loaded").style(theme.subtle()),
            area,
        );
        return;
    };

    let rows = aggregate::rule_rows_matching(
        ruleset,
        findings.iter().filter(|scored| view.matches_text(scored)),
        &view.text,
    );
    let cells: Vec<SumRow> = rows
        .iter()
        .map(|rule| SumRow {
            cells: vec![
                SumCell::Text(safe_display(rule.id)),
                SumCell::Muted(safe_display(rule.name)),
                SumCell::Muted(safe_display(rule.family)),
                SumCell::Text(rule.patterns.to_string()),
                SumCell::Text(rule.hits.to_string()),
            ],
        })
        .collect();
    let selected_rule = selected
        .filter(|&row| row < rows.len())
        .and_then(|row| ruleset.get(rows[row].id));

    let columns = columns();
    // The pane only exists when there is vertical room for it: header plus
    // at least a data row above.
    if area.height <= 3 {
        summary::render(
            frame,
            area,
            &columns,
            &cells,
            selected,
            "no rules loaded",
            theme,
        );
        return;
    }
    let pane_height = PANE_ROWS.min(area.height.saturating_sub(3));
    let [table, pane] =
        Layout::vertical([Constraint::Fill(1), Constraint::Length(pane_height)]).areas(area);

    summary::render(
        frame,
        table,
        &columns,
        &cells,
        selected,
        "no rules loaded",
        theme,
    );
    render_pane(frame, pane, selected_rule, theme);
}

/// The rule-table rectangle above the recommendation pane, shared with pointer
/// hit-testing so clicks land on the rows the renderer actually paints.
#[must_use]
pub fn table_area(area: Rect) -> Rect {
    if area.height <= 3 {
        return area;
    }
    let pane_height = PANE_ROWS.min(area.height.saturating_sub(3));
    let [table, _pane] =
        Layout::vertical([Constraint::Fill(1), Constraint::Length(pane_height)]).areas(area);
    table
}

fn columns() -> Vec<Column> {
    vec![
        Column {
            header: "ID",
            width: ColumnWidth::Fixed(15),
        },
        Column {
            header: "NAME",
            width: ColumnWidth::Fill,
        },
        Column {
            header: "FAMILY",
            width: ColumnWidth::Fixed(12),
        },
        Column {
            header: "PATTERNS",
            width: ColumnWidth::Fixed(9),
        },
        Column {
            header: "HITS",
            width: ColumnWidth::Fixed(5),
        },
    ]
}

/// The pane under the table: one rule's recommendation and test count, or
/// the hint to select one.
fn render_pane(
    frame: &mut Frame,
    area: Rect,
    rule: Option<&orion_scan_core::rules::Rule>,
    theme: &Theme,
) {
    let block = Block::default()
        .borders(Borders::ALL)
        .border_type(if theme.ascii {
            BorderType::Plain
        } else {
            BorderType::Rounded
        })
        .border_style(theme.border())
        .style(theme.panel());
    let inner = block.inner(area);
    frame.render_widget(block, area);
    if inner.width == 0 || inner.height == 0 {
        return;
    }
    let Some(rule) = rule else {
        frame.render_widget(
            Paragraph::new("select a rule")
                .style(theme.subtle())
                .alignment(Alignment::Center),
            inner,
        );
        return;
    };

    let columns = usize::from(inner.width);
    let mut lines = Vec::new();
    let title = format!(
        "{} \u{00b7} {}",
        safe_display(&rule.id),
        safe_display(&rule.name)
    );
    lines.push(Line::from(Span::styled(
        truncate_end(&title, columns, ellipsis(theme.ascii)),
        theme.accent(),
    )));
    let meta = format!(
        "{} pattern{} \u{00b7} {} test snippet{}",
        rule.patterns.len(),
        if rule.patterns.len() == 1 { "" } else { "s" },
        rule.tests.len(),
        if rule.tests.len() == 1 { "" } else { "s" },
    );
    lines.push(Line::from(Span::styled(meta, theme.muted())));
    lines.push(Line::from(Span::styled(
        format!(
            "RECOMMENDATION \u{00b7} {}",
            safe_display(&rule.recommendation.algorithm)
        ),
        theme.subtle(),
    )));
    let target = format!(
        "{} \u{00b7} {}",
        safe_display(&rule.recommendation.fips_reference),
        safe_display(&rule.recommendation.rationale)
    );
    for line in wrap_lines(&target, columns) {
        lines.push(Line::from(Span::styled(line, theme.text())));
    }
    let advice = format!(
        "latency: {} \u{00b7} migration: {}",
        safe_display(&rule.recommendation.latency_note),
        safe_display(&rule.recommendation.migration_note)
    );
    for line in wrap_lines(&advice, columns) {
        lines.push(Line::from(Span::styled(line, theme.muted())));
    }
    frame.render_widget(Paragraph::new(lines).style(theme.panel()), inner);
}

#[cfg(test)]
mod tui_tabs_rules {
    use ratatui::Terminal;
    use ratatui::backend::TestBackend;

    use orion_scan_core::model::RiskLevel;
    use orion_scan_core::rules::RuleSet;

    use crate::tui::screens::dashboard::aggregate;
    use crate::tui::screens::dashboard::test_support;
    use crate::tui::screens::dashboard::view::View;

    use super::render;
    use crate::ui::console::ColourDepth;
    use crate::ui::theme::{Theme, ThemeId};

    fn theme() -> Theme {
        Theme::resolve(ThemeId::Dark, None, ColourDepth::TrueColor, false, false)
    }

    fn view(findings: &[orion_scan_core::model::ScoredFinding]) -> View {
        let mut view = View::new();
        view.rebuild(findings);
        view
    }

    fn buffer(
        rules: Option<&RuleSet>,
        findings: &[orion_scan_core::model::ScoredFinding],
        selected: Option<usize>,
    ) -> String {
        let mut terminal = Terminal::new(TestBackend::new(90, 24)).expect("test terminal");
        let theme = theme();
        let view = view(findings);
        terminal
            .draw(|frame| {
                render(
                    frame,
                    frame.area(),
                    rules,
                    findings,
                    &view,
                    selected,
                    &theme,
                );
            })
            .expect("draw rules");
        let buffer = terminal.backend().buffer();
        (0..24)
            .map(|y| (0..90).map(|x| buffer[(x, y)].symbol()).collect::<String>())
            .collect::<Vec<_>>()
            .join("\n")
    }

    #[test]
    fn table_lists_rules_and_the_pane_shows_the_recommendation() {
        let rules = RuleSet::embedded().expect("embedded rules");
        let findings = test_support::sample_findings();
        let text = buffer(Some(&rules), &findings, Some(0));
        for header in ["ID", "NAME", "FAMILY", "PATTERNS", "HITS"] {
            assert!(text.contains(header), "missing header {header}: {text}");
        }
        let rows = aggregate::rule_rows(&rules, &findings);
        assert!(text.contains(rows[0].id), "first rule id missing: {text}");
        // The pane shows the recommendation and the test count.
        assert!(text.contains("RECOMMENDATION"), "pane missing: {text}");
        assert!(text.contains("test snippet"), "tests missing: {text}");
        let first = rules.get(rows[0].id).expect("rule");
        assert!(
            text.contains(&safe_word(&first.recommendation.algorithm)),
            "recommendation missing: {text}"
        );
    }

    #[test]
    fn hits_count_the_findings_of_this_scan() {
        let rules = RuleSet::embedded().expect("embedded rules");
        // Family `asym` maps to the real embedded id ORION-ASYM-001.
        let findings = vec![
            test_support::scored("a.py", 1, "RSA-1024", "asym", RiskLevel::Critical),
            test_support::scored("b.py", 2, "RSA-1024", "asym", RiskLevel::High),
            test_support::scored("c.py", 3, "MD5", "hash", RiskLevel::Critical),
        ];
        let rows = aggregate::rule_rows(&rules, &findings);
        let asym = rows
            .iter()
            .find(|row| row.id == "ORION-ASYM-001")
            .expect("asymmetric rule present");
        assert_eq!(asym.hits, 2, "scan hits wrong: {asym:?}");
        let hash = rows
            .iter()
            .find(|row| row.id == "ORION-HASH-001")
            .expect("hash rule present");
        assert_eq!(hash.hits, 1, "hash hits wrong: {hash:?}");
        assert!(
            rows.iter().any(|row| row.hits == 0),
            "unused rules must still list at 0 hits"
        );
        assert!(
            rows.windows(2).all(|pair| pair[0].id <= pair[1].id),
            "sorted by id"
        );
        assert!(
            rows.iter().all(|row| row.patterns >= 1),
            "every rule carries at least one pattern"
        );
        assert!(
            rows.iter().all(|row| row.tests >= 2),
            "every rule carries positive and negative tests"
        );
    }

    #[test]
    fn pane_follows_the_selection() {
        let rules = RuleSet::embedded().expect("embedded rules");
        let findings: Vec<orion_scan_core::model::ScoredFinding> = Vec::new();
        let rows = aggregate::rule_rows(&rules, &findings);
        let top = buffer(Some(&rules), &findings, Some(0));
        let bottom = buffer(Some(&rules), &findings, Some(rows.len() - 1));
        assert!(top.contains(rows[0].id), "first id missing from pane");
        assert!(bottom.contains(rows[rows.len() - 1].id), "last id missing");
        assert_ne!(top, bottom, "pane did not follow the selection");
    }

    #[test]
    fn without_a_rule_pack_the_tab_stays_quiet() {
        let findings = test_support::sample_findings();
        let text = buffer(None, &findings, None);
        assert!(text.contains("no rule pack loaded"), "{text}");
    }

    /// First word of a recommendation algorithm: the cell may truncate.
    fn safe_word(text: &str) -> String {
        text.split([' ', '(']).next().unwrap_or(text).to_owned()
    }
}
