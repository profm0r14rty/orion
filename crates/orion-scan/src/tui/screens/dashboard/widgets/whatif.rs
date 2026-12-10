//! The Mosca what-if tab: sliders over the global [`RiskOptions`].
//!
//! Two sliders — shelf life (Y) and migration time (X) — map onto the risk
//! engine's override fields, so the what-if view scores findings through the
//! exact same [`orion_scan_core::risk::assess`] path as the CLI's year
//! flags, never a parallel implementation. The widget paints four sections:
//! the sliders (the focused one marked with the pointer glyph), the counts
//! per risk level before and after the overrides, the first ten findings
//! whose level changed, and an urgency meter for the selected finding with
//! ticks at 0.5, 0.8 and 1.0 (shared with the detail pane). Key handling
//! (`Left`/`Right` ±1, `Shift` ±5, `0` resets, `Up`/`Down` toggle focus)
//! lives in the state machine; nothing here re-scores.

use ratatui::Frame;
use ratatui::layout::Rect;
use ratatui::text::{Line, Span};
use ratatui::widgets::Paragraph;

use orion_scan_core::model::ScoredFinding;

use crate::tui::screens::dashboard::aggregate::{self, MAX_SLIDER_YEARS, Slider, WhatIf};
use crate::tui::screens::dashboard::widgets::detail::meter_rows;
use crate::tui::screens::dashboard::widgets::risk_panel::risk_word;
use crate::ui::RISK_ORDER;
use crate::ui::sanitize::safe_display;
use crate::ui::theme::Theme;

/// Findings listed in the "levels that moved" section.
pub const CHANGE_LIMIT: usize = 10;

/// Cells a slider bar paints.
const SLIDER_CELLS: usize = 12;

/// Everything the what-if tab paints for one frame. `baseline` and
/// `adjusted` are pairwise-aligned findings slices: the originals and the
/// rescored copy. With no override active they are the same slice.
#[derive(Debug)]
pub struct WhatIfView<'a> {
    /// The slider state (values and focus).
    pub sliders: WhatIf,
    /// Findings under the scan's original options.
    pub baseline: &'a [ScoredFinding],
    /// Findings under the what-if overrides.
    pub adjusted: &'a [ScoredFinding],
    /// The selected finding (from the adjusted slice) for the meter.
    pub selected: Option<&'a ScoredFinding>,
}

/// Draw the what-if screen into `area`. Rows beyond the height clip.
pub fn render(frame: &mut Frame, area: Rect, data: &WhatIfView<'_>, theme: &Theme) {
    if area.width == 0 || area.height == 0 {
        return;
    }
    let lines = build_lines(data, usize::from(area.width), theme);
    // The what-if lines carry risk-coloured words, so they keep the canvas
    // background where the warm ramp clears the text contrast floor.
    frame.render_widget(Paragraph::new(lines).style(theme.canvas()), area);
}

/// The section stack, built to `width` columns.
fn build_lines(data: &WhatIfView<'_>, width: usize, theme: &Theme) -> Vec<Line<'static>> {
    let mut lines = Vec::new();

    // 1. Sliders.
    lines.push(Line::from(vec![
        Span::styled("MOSCA WHAT-IF", theme.subtle()),
        Span::raw("  \u{00b7}  "),
        Span::styled(
            "left/right \u{00b1}1 \u{00b7} shift \u{00b1}5 \u{00b7} 0 resets \u{00b7} up/down focus",
            theme.subtle(),
        ),
    ]));
    for slider in [Slider::ShelfLife, Slider::MigrationTime] {
        lines.push(slider_line(data.sliders, slider, theme));
    }
    lines.push(Line::from(""));

    // 2. Counts per level, before and after.
    let before = aggregate::level_counts(data.baseline);
    let after = aggregate::level_counts(data.adjusted);
    lines.push(Line::from(vec![
        Span::styled("RISK LEVELS", theme.subtle()),
        Span::raw("        BEFORE  AFTER"),
    ]));
    for (index, level) in RISK_ORDER.iter().enumerate() {
        let mut spans = vec![
            Span::styled(theme.glyph(*level).to_owned(), theme.risk(*level)),
            Span::raw(" "),
            Span::styled(format!("{:<8}", risk_word(*level)), theme.risk(*level)),
            Span::raw(format!(" {:>6} {:>6}", before[index], after[index])),
        ];
        if before[index] != after[index] {
            let delta = i64::try_from(after[index]).unwrap_or(i64::MAX)
                - i64::try_from(before[index]).unwrap_or(i64::MAX);
            spans.push(Span::raw("  "));
            spans.push(Span::styled(format!("{delta:+}"), theme.accent()));
        }
        lines.push(Line::from(spans));
    }
    lines.push(Line::from(""));

    // 3. The first ten level changes, in scan order.
    lines.push(Line::from(Span::styled(
        format!("LEVEL CHANGES (first {CHANGE_LIMIT})"),
        theme.subtle(),
    )));
    let changes = aggregate::level_changes(data.baseline, data.adjusted, CHANGE_LIMIT);
    if changes.is_empty() {
        lines.push(Line::from(Span::styled(
            if data.sliders.is_active() {
                "no finding changes level with these sliders"
            } else {
                "sliders at default: the scan's own numbers apply"
            },
            theme.muted(),
        )));
    }
    for change in &changes {
        let location = format!("{}:{}", safe_display(&change.path), change.line);
        lines.push(Line::from(vec![
            Span::styled(theme.glyph(change.from).to_owned(), theme.risk(change.from)),
            Span::styled(arrow(theme), theme.subtle()),
            Span::styled(theme.glyph(change.to).to_owned(), theme.risk(change.to)),
            Span::raw("  "),
            Span::styled(safe_display(&change.algorithm), theme.text()),
            Span::raw("  "),
            Span::styled(location, theme.muted()),
        ]));
    }
    lines.push(Line::from(""));

    // 4. Urgency meter with threshold ticks for the selected finding.
    match data.selected {
        Some(scored) => {
            let risk = &scored.risk;
            let value = format!(
                "URGENCY {} \u{00b7} X {:.1} Y {:.1} Z {:.1}",
                format_ratio(risk.urgency_ratio),
                risk.migration_time_years,
                risk.shelf_life_years,
                risk.threat_horizon_years,
            );
            lines.push(Line::from(Span::styled(value, theme.risk(risk.level))));
            lines.extend(meter_rows(risk.urgency_ratio, risk.level, width, theme));
        }
        None => lines.push(Line::from(Span::styled(
            "no finding selected (j/k on Findings)",
            theme.subtle(),
        ))),
    }

    lines
}

/// One slider row: pointer, label, bar, value.
fn slider_line(sliders: WhatIf, slider: Slider, theme: &Theme) -> Line<'static> {
    let focused = sliders.focus == slider;
    let pointer = if focused { theme.glyphs().pointer } else { " " };
    let value = sliders.value(slider);
    let override_on = value != 0;
    let label_style = match (focused, override_on) {
        (true, _) => theme.accent(),
        (false, true) => theme.text(),
        (false, false) => theme.muted(),
    };
    let value_text = if override_on {
        format!("{value} yr")
    } else {
        "auto".to_owned()
    };
    let filled = ((u16::from(value) * u16::try_from(SLIDER_CELLS).unwrap_or(12))
        / u16::from(MAX_SLIDER_YEARS)) as usize;
    let filled = filled.min(SLIDER_CELLS);
    Line::from(vec![
        Span::styled(
            format!("{pointer} "),
            if focused {
                theme.accent()
            } else {
                theme.subtle()
            },
        ),
        Span::styled(format!("{:<15}", slider.label()), label_style),
        Span::raw("["),
        Span::styled(
            theme.glyphs().bar_filled.to_string().repeat(filled),
            if focused {
                theme.accent()
            } else {
                theme.text()
            },
        ),
        Span::styled(
            theme
                .glyphs()
                .bar_empty
                .to_string()
                .repeat(SLIDER_CELLS - filled),
            theme.border(),
        ),
        Span::raw(format!("] {value_text:>6}")),
    ])
}

/// The between-levels arrow, ASCII in ASCII mode.
fn arrow(theme: &Theme) -> &'static str {
    if theme.ascii { "->" } else { "\u{2192}" }
}

/// Ratio text shared in spirit with the detail pane: `0.83` or `inf`.
fn format_ratio(value: f64) -> String {
    if value.is_finite() {
        format!("{value:.2}")
    } else {
        "inf".to_owned()
    }
}

#[cfg(test)]
mod tui_tabs_whatif {
    use ratatui::Terminal;
    use ratatui::backend::TestBackend;

    use orion_scan_core::model::{RiskLevel, ScoredFinding};

    use crate::tui::screens::dashboard::aggregate::WhatIf;
    use crate::tui::screens::dashboard::test_support;

    use super::{WhatIfView, render};
    use crate::ui::console::ColourDepth;
    use crate::ui::theme::{Theme, ThemeId};

    fn theme() -> Theme {
        Theme::resolve(ThemeId::Dark, None, ColourDepth::TrueColor, false, false)
    }

    fn buffer(width: u16, height: u16, data: &WhatIfView<'_>) -> String {
        let mut terminal = Terminal::new(TestBackend::new(width, height)).expect("test terminal");
        let theme = theme();
        terminal
            .draw(|frame| render(frame, frame.area(), data, &theme))
            .expect("draw whatif");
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

    fn findings() -> Vec<ScoredFinding> {
        test_support::sample_findings()
    }

    #[test]
    fn sliders_labels_and_defaults_are_drawn() {
        let findings = findings();
        let data = WhatIfView {
            sliders: WhatIf::default(),
            baseline: &findings,
            adjusted: &findings,
            selected: findings.first(),
        };
        let text = buffer(90, 24, &data);
        assert!(text.contains("MOSCA WHAT-IF"), "{text}");
        assert!(
            text.contains("Y shelf life"),
            "shelf-life slider missing: {text}"
        );
        assert!(
            text.contains("X migration"),
            "migration slider missing: {text}"
        );
        assert!(text.contains("auto"), "auto value missing: {text}");
        assert!(text.contains("0 resets"), "reset hint missing: {text}");
        assert!(
            text.contains("sliders at default"),
            "idle changes note missing: {text}"
        );
    }

    #[test]
    fn focused_and_overridden_sliders_are_marked() {
        let findings = findings();
        let sliders = WhatIf {
            shelf_life_years: 7,
            migration_time_years: 0,
            focus: crate::tui::screens::dashboard::aggregate::Slider::ShelfLife,
        };
        let data = WhatIfView {
            sliders,
            baseline: &findings,
            adjusted: &findings,
            selected: None,
        };
        let text = buffer(90, 24, &data);
        assert!(text.contains("7 yr"), "override value missing: {text}");
        assert!(
            text.contains(theme().glyphs().pointer),
            "focus pointer missing: {text}"
        );
        assert!(text.contains("auto"), "second slider still auto: {text}");
    }

    #[test]
    fn before_and_after_counts_and_deltas() {
        let baseline = findings();
        // Fake an adjusted slice: everything becomes critical.
        let mut adjusted = baseline.clone();
        for scored in &mut adjusted {
            scored.risk.level = RiskLevel::Critical;
        }
        let data = WhatIfView {
            sliders: WhatIf::default(),
            baseline: &baseline,
            adjusted: &adjusted,
            selected: adjusted.first(),
        };
        let text = buffer(90, 24, &data);
        assert!(text.contains("BEFORE"), "{text}");
        assert!(text.contains("AFTER"), "{text}");
        // Two of the six sample findings were critical; all six are now.
        assert!(text.contains("+4"), "critical delta missing: {text}");
        assert!(text.contains("LEVEL CHANGES (first 10)"), "{text}");
        assert!(text.contains('\u{2192}'), "change arrow missing: {text}");
    }

    #[test]
    fn meter_shows_threshold_ticks_for_the_selected_finding() {
        let findings = findings();
        let data = WhatIfView {
            sliders: WhatIf::default(),
            baseline: &findings,
            adjusted: &findings,
            selected: findings.first(),
        };
        let text = buffer(90, 24, &data);
        assert!(text.contains("URGENCY"), "meter missing: {text}");
        assert!(text.contains("0.5"), "tick 0.5 missing: {text}");
        assert!(text.contains("0.8"), "tick 0.8 missing: {text}");
        assert!(text.contains("1.0"), "tick 1.0 missing: {text}");
    }

    #[test]
    fn no_selection_says_so() {
        let findings = findings();
        let data = WhatIfView {
            sliders: WhatIf::default(),
            baseline: &findings,
            adjusted: &findings,
            selected: None,
        };
        let text = buffer(90, 24, &data);
        assert!(text.contains("no finding selected"), "{text}");
    }

    #[test]
    fn hostile_algorithm_and_path_stay_visible_text() {
        let findings = test_support::hostile_findings();
        // Everything lands at LOW so every finding appears in the changes
        // list, hostile strings included.
        let mut adjusted = findings.clone();
        for scored in &mut adjusted {
            scored.risk.level = RiskLevel::Low;
        }
        let data = WhatIfView {
            sliders: WhatIf::default(),
            baseline: &findings,
            adjusted: &adjusted,
            selected: None,
        };
        let mut terminal = Terminal::new(TestBackend::new(90, 24)).expect("test terminal");
        let theme = theme();
        terminal
            .draw(|frame| render(frame, frame.area(), &data, &theme))
            .expect("draw whatif");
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
        let text = (0..24)
            .map(|y| (0..90).map(|x| buffer[(x, y)].symbol()).collect::<String>())
            .collect::<Vec<_>>()
            .join("\n");
        assert!(!text.contains('\u{1b}'), "raw escape present");
        assert!(text.contains("RSA^[[0m"), "esc not visible: {text}");
    }
}
