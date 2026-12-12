//! The risk panel: five level rows with eighth-block bars over a smooth
//! surface-hi track, plus the top algorithm families.
//!
//! Bars are scaled relative to the largest visible count and use the
//! eighth-block characters (`▏▎▍▌▋▊▉█`) for sub-cell precision; ASCII mode
//! falls back to whole cells of `#`. The track is the selected-row lift
//! colour itself — no hatch glyphs — and counts right-align to the panel
//! edge. The screen module supplies the eased animation progress, so counts
//! tick up and bars grow without this widget owning a clock. Under
//! [`FULL_MODE_COLUMNS`] the rows collapse to glyph-and-count only.

use std::collections::BTreeMap;

use ratatui::Frame;
use ratatui::layout::Rect;
use ratatui::text::{Line, Span};
use ratatui::widgets::Paragraph;

use orion_scan_core::model::{RiskLevel, ScoredFinding};

use crate::ui::sanitize::safe_display;
use crate::ui::theme::Theme;
use crate::ui::{RISK_ORDER, ellipsis, truncate_end};

/// Panel columns under which rows collapse to glyph-and-count only. The
/// medium/wide risk panel is exactly `RISK_PANEL_COLUMNS` wide, so this sits
/// at that width minus a margin.
pub const FULL_MODE_COLUMNS: u16 = 24;
/// How many algorithm families the panel lists.
pub const FAMILY_LIMIT: usize = 6;
/// Columns reserved for the count column.
const COUNT_WIDTH: usize = 4;

/// Visible findings aggregated by risk level.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub struct RiskCounts {
    /// Counts in [`RISK_ORDER`] (critical first, quantum-safe last).
    pub levels: [usize; 5],
}

impl RiskCounts {
    /// Aggregate the visible findings by level.
    #[must_use]
    pub fn tally(findings: &[&ScoredFinding]) -> Self {
        let mut counts = Self::default();
        for scored in findings {
            for (index, level) in RISK_ORDER.iter().enumerate() {
                if scored.risk.level == *level {
                    counts.levels[index] += 1;
                    break;
                }
            }
        }
        counts
    }

    /// The count for one level.
    #[must_use]
    pub fn of(self, level: RiskLevel) -> usize {
        RISK_ORDER
            .iter()
            .position(|&candidate| candidate == level)
            .map_or(0, |index| self.levels[index])
    }
}

/// The most frequent algorithm families among the visible findings.
///
/// Sorted by count descending, ties by family name ascending, cut to
/// [`FAMILY_LIMIT`]. Family names are attacker-controlled; the rows sanitise
/// them before drawing.
#[must_use]
pub fn top_families<'a>(findings: &[&'a ScoredFinding]) -> Vec<(&'a str, usize)> {
    let mut counts: BTreeMap<&str, usize> = BTreeMap::new();
    for scored in findings {
        *counts.entry(scored.finding.family.as_str()).or_default() += 1;
    }
    let mut families: Vec<(&str, usize)> = counts.into_iter().collect();
    families.sort_by(|(left_name, left), (right_name, right)| {
        right.cmp(left).then_with(|| left_name.cmp(right_name))
    });
    families.truncate(FAMILY_LIMIT);
    families
}

/// A count mid-animation: `target × progress`, rounded.
#[must_use]
pub fn ticked_count(target: usize, progress: f64) -> usize {
    let target = f64::from(u32::try_from(target).unwrap_or(u32::MAX));
    (target * progress.clamp(0.0, 1.0)).round().max(0.0) as usize
}

/// Split `value/max` of `cells` columns into full cells plus the eighths of
/// one partial cell (`None` when the remainder is whole cells).
#[must_use]
pub fn bar_eighths(value: usize, max: usize, cells: u16) -> (u16, Option<usize>) {
    if max == 0 || value == 0 || cells == 0 {
        return (0, None);
    }
    let value = u64::from(u32::try_from(value.min(max)).unwrap_or(u32::MAX));
    let max = u64::try_from(max).unwrap_or(1).max(1);
    let eighths = value * u64::from(cells) * 8 / max;
    let full = u16::try_from((eighths / 8).min(u64::from(cells))).unwrap_or(cells);
    let part = usize::try_from(eighths % 8).unwrap_or(0);
    (full, (part > 0).then_some(part))
}

/// The partial eighth-block glyph for `eighths` of one cell: U+258F is one
/// eighth, U+2588 (the full block) is eight.
#[must_use]
pub const fn partial_glyph(eighths: usize) -> char {
    match eighths {
        0 => '\u{2588}',
        1 => '\u{258f}',
        2 => '\u{258e}',
        3 => '\u{258d}',
        4 => '\u{258c}',
        5 => '\u{258b}',
        6 => '\u{258a}',
        _ => '\u{2589}',
    }
}

/// Draw the panel into `area`.
///
/// `progress` (0..=1) drives the count-up and bar growth; pass 1.0 for the
/// settled frame. `findings` are the visible rows for the current filter.
pub fn render(
    frame: &mut Frame,
    area: Rect,
    findings: &[&ScoredFinding],
    progress: f64,
    theme: &Theme,
) {
    if area.width == 0 || area.height == 0 {
        return;
    }
    let counts = RiskCounts::tally(findings);
    if area.width < FULL_MODE_COLUMNS {
        render_counts_only(frame, area, counts, progress, theme);
        return;
    }
    let families = top_families(findings);
    let max = counts.levels.iter().copied().max().unwrap_or(0);

    let rows = usize::from(area.height);
    let risk_rows = RISK_ORDER.len().min(rows);
    let shown_families = rows
        .saturating_sub(risk_rows + 1)
        .min(FAMILY_LIMIT)
        .min(families.len());

    let areas = vertical_rows(area, risk_rows + 1 + shown_families);
    for (index, level) in RISK_ORDER.iter().take(risk_rows).enumerate() {
        if let Some(&row) = areas.get(index) {
            frame.render_widget(
                risk_row(row, *level, counts.levels[index], max, progress, theme),
                row,
            );
        }
    }
    for (offset, (family, target)) in families.iter().take(shown_families).enumerate() {
        let Some(&row) = areas.get(risk_rows + 1 + offset) else {
            break;
        };
        frame.render_widget(family_row(row, family, *target, progress, theme), row);
    }
}

/// Layout helper: `rows` single-line areas top-aligned inside `area`.
fn vertical_rows(area: Rect, rows: usize) -> Vec<Rect> {
    let mut cursor = area.y;
    let mut out = Vec::with_capacity(rows);
    for _ in 0..rows {
        if cursor >= area.bottom() {
            break;
        }
        out.push(Rect::new(area.x, cursor, area.width, 1));
        cursor = cursor.saturating_add(1);
    }
    out
}

/// One risk row: glyph, full-word label, surface-hi bar track with a
/// risk-coloured fill, and the count right-aligned at the panel edge.
fn risk_row(
    row: Rect,
    level: RiskLevel,
    target: usize,
    max: usize,
    progress: f64,
    theme: &Theme,
) -> Paragraph<'static> {
    let style = theme.risk(level);
    let label = risk_word(level);
    let shown = ticked_count(target, progress);
    let name_cells = u16::try_from(label.len()).unwrap_or(8);
    // The count column is stable (and always carries its leading separator)
    // so every row's digits finish flush with the panel edge.
    let digits = u16::try_from(shown.to_string().len()).unwrap_or(2);
    let count_cells = digits
        .saturating_add(1)
        .max(u16::try_from(COUNT_WIDTH).unwrap_or(4));
    let bar_cells = row
        .width
        .saturating_sub(name_cells)
        .saturating_sub(count_cells)
        .saturating_sub(3); // glyph + two single-space separators
    let (full, part) = bar_eighths(shown, max, bar_cells);
    let rest = bar_cells.saturating_sub(full + u16::from(part.is_some()));

    let mut spans = vec![
        Span::styled(theme.glyph(level), style),
        Span::raw(" "),
        Span::styled(label.to_owned(), style),
        Span::raw(" "),
    ];
    let fill_cell = if theme.ascii {
        theme.glyphs().bar_filled
    } else {
        '\u{2588}'
    };
    spans.push(Span::styled(
        fill_cell.to_string().repeat(usize::from(full)),
        style,
    ));
    // The eighth-block partial sits over the track so its empty fraction
    // reads as groove; ASCII mode has no sub-cell glyph and rounds down.
    if !theme.ascii
        && let Some(eighths) = part
    {
        let partial = style.patch(theme.track());
        spans.push(Span::styled(partial_glyph(eighths).to_string(), partial));
    }
    let track_cells = rest + u16::from(theme.ascii && part.is_some());
    // No hatch pattern: the track is the surface-hi lift itself, and mono
    // themes simply leave the groove unfilled.
    spans.push(Span::styled(
        " ".repeat(usize::from(track_cells)),
        theme.track(),
    ));
    let count = shown.to_string();
    let pad = usize::from(count_cells)
        .saturating_sub(count.chars().count())
        .max(1);
    spans.push(Span::raw(" ".repeat(pad)));
    spans.push(Span::styled(count, style));
    Paragraph::new(Line::from(spans)).style(theme.text())
}

/// One family row: bullet, sanitised name padded to a stable column, and
/// the count right-aligned like the risk rows above it.
fn family_row<'a>(
    row: Rect,
    family: &str,
    target: usize,
    progress: f64,
    theme: &'a Theme,
) -> Paragraph<'a> {
    let count = ticked_count(target, progress).to_string();
    let name_width = usize::from(row.width).saturating_sub(2 + COUNT_WIDTH + 1);
    let name = format!(
        "{:<name_width$}",
        truncate_end(&safe_display(family), name_width, ellipsis(theme.ascii))
    );
    Paragraph::new(Line::from(vec![
        Span::styled(theme.glyphs().bullet.to_string(), theme.accent()),
        Span::raw(" "),
        Span::styled(name, theme.text()),
        Span::raw(" "),
        Span::styled(format!("{count:>COUNT_WIDTH$}"), theme.muted()),
    ]))
    .style(theme.text())
}

/// Glyph-and-count rows for panels under the design width.
fn render_counts_only(
    frame: &mut Frame,
    area: Rect,
    counts: RiskCounts,
    progress: f64,
    theme: &Theme,
) {
    let rows = RISK_ORDER.len().min(usize::from(area.height));
    for (index, level) in RISK_ORDER.iter().take(rows).enumerate() {
        let y = area
            .y
            .saturating_add(u16::try_from(index).unwrap_or(u16::MAX));
        if y >= area.bottom() {
            break;
        }
        let shown = ticked_count(counts.levels[index], progress);
        let line = Line::from(vec![
            Span::styled(theme.glyph(*level), theme.risk(*level)),
            Span::raw(" "),
            Span::styled(shown.to_string(), theme.text()),
        ]);
        frame.render_widget(Paragraph::new(line), Rect::new(area.x, y, area.width, 1));
    }
}

/// The narrow layout's single-line summary: `✖ 3  ▲ 12  ● 5  ◆ 2  ✔ 9`.
pub fn render_strip(
    frame: &mut Frame,
    area: Rect,
    findings: &[&ScoredFinding],
    progress: f64,
    theme: &Theme,
) {
    if area.width == 0 || area.height == 0 {
        return;
    }
    let counts = RiskCounts::tally(findings);
    let mut spans = Vec::with_capacity(RISK_ORDER.len() * 4);
    for (index, level) in RISK_ORDER.iter().enumerate() {
        if index > 0 {
            spans.push(Span::raw("  "));
        }
        let shown = ticked_count(counts.levels[index], progress);
        spans.push(Span::styled(theme.glyph(*level), theme.risk(*level)));
        spans.push(Span::raw(" "));
        spans.push(Span::styled(shown.to_string(), theme.text()));
    }
    frame.render_widget(Paragraph::new(Line::from(spans)), area);
}

/// The full risk word drawn next to the glyph (the CLI's four-column badge
/// labels would cut `CRITICAL` short here).
#[must_use]
pub const fn risk_word(level: RiskLevel) -> &'static str {
    match level {
        RiskLevel::Critical => "CRITICAL",
        RiskLevel::High => "HIGH",
        RiskLevel::Medium => "MEDIUM",
        RiskLevel::Low => "LOW",
        RiskLevel::QuantumSafe => "SAFE",
    }
}

#[cfg(test)]
mod tui_dashboard_risk_panel {
    use ratatui::Terminal;
    use ratatui::backend::TestBackend;
    use ratatui::layout::Rect;

    use orion_scan_core::model::{RiskLevel, ScoredFinding};

    use super::{FAMILY_LIMIT, bar_eighths, partial_glyph, render, ticked_count, top_families};
    use crate::tui::screens::dashboard::test_support::scored;
    use crate::ui::console::ColourDepth;
    use crate::ui::theme::{Theme, ThemeId};

    fn theme() -> Theme {
        Theme::resolve(ThemeId::Dark, None, ColourDepth::TrueColor, false, false)
    }

    fn buffer_at(width: u16, findings: &[ScoredFinding]) -> String {
        let refs: Vec<&ScoredFinding> = findings.iter().collect();
        let mut terminal = Terminal::new(TestBackend::new(width, 12)).expect("test terminal");
        terminal
            .draw(|frame| {
                render(frame, Rect::new(0, 0, width, 12), &refs, 1.0, &theme());
            })
            .expect("draw panel");
        let buffer = terminal.backend().buffer();
        (0..12)
            .map(|y| {
                (0..width)
                    .map(|x| buffer[(x, y)].symbol())
                    .collect::<String>()
            })
            .collect::<Vec<_>>()
            .join("\n")
    }

    #[test]
    fn bar_eighths_is_proportional_and_sub_cell() {
        // Half of a 10-cell bar = five full cells.
        assert_eq!(bar_eighths(5, 10, 10), (5, None));
        // 1/3 of 8 cells = 2.67 cells = 2 full + 5/8 (▋).
        assert_eq!(bar_eighths(1, 3, 8), (2, Some(5)));
        assert_eq!(bar_eighths(0, 10, 8), (0, None));
        assert_eq!(bar_eighths(20, 10, 8), (8, None), "clamps at the max");
        assert_eq!(bar_eighths(3, 0, 8), (0, None), "no max, no bar");
        assert_eq!(bar_eighths(3, 9, 0), (0, None), "no cells, no bar");
    }

    #[test]
    fn partial_glyph_maps_one_to_seven_eighths() {
        assert_eq!(partial_glyph(1), '\u{258f}');
        assert_eq!(partial_glyph(4), '\u{258c}');
        assert_eq!(partial_glyph(7), '\u{2589}');
    }

    #[test]
    fn ticked_counts_follow_the_progress() {
        assert_eq!(ticked_count(10, 0.0), 0);
        assert_eq!(ticked_count(10, 0.5), 5);
        assert_eq!(ticked_count(10, 1.0), 10);
    }

    #[test]
    fn families_sort_by_count_then_name_and_cut_to_six() {
        let owned: Vec<ScoredFinding> = (0..30)
            .map(|n| {
                scored(
                    &format!("f{n}.py"),
                    n + 1,
                    "RSA-1024",
                    &format!("family{}", n % 9),
                    RiskLevel::Critical,
                )
            })
            .collect();
        let refs: Vec<&ScoredFinding> = owned.iter().collect();
        let families = top_families(&refs);
        assert_eq!(families.len(), FAMILY_LIMIT);
        assert_eq!(families[0].1, 4, "largest bucket first");
        // Equal buckets (all 3 or 4) come back in name order.
        for pair in families.windows(2) {
            if pair[0].1 == pair[1].1 {
                assert!(pair[0].0 <= pair[1].0, "ties must be name-ordered");
            }
        }
    }

    #[test]
    fn full_panel_has_labels_and_smooth_tracks() {
        let owned = [
            scored("a.py", 1, "RSA-1024", "asymmetric", RiskLevel::Critical),
            scored("b.py", 2, "RSA-2048", "asymmetric", RiskLevel::Low),
        ];
        let refs: Vec<&ScoredFinding> = owned.iter().collect();
        let mut terminal = Terminal::new(TestBackend::new(28, 12)).expect("test terminal");
        let theme = theme();
        terminal
            .draw(|frame| {
                render(frame, Rect::new(0, 0, 28, 12), &refs, 1.0, &theme);
            })
            .expect("draw panel");
        let buffer = terminal.backend().buffer();
        let first: String = (0..28).map(|x| buffer[(x, 0)].symbol()).collect();
        let text: String = (0..12)
            .map(|y| (0..28).map(|x| buffer[(x, y)].symbol()).collect::<String>())
            .collect::<Vec<_>>()
            .join("\n");
        // Label left, count flush right, bar between, no hatch glyphs.
        assert!(first.contains("CRITICAL"), "label missing: {first:?}");
        assert!(
            first.trim_end().ends_with('1'),
            "count not right-aligned: {first:?}"
        );
        assert!(text.contains('\u{2588}'), "bar missing: {text}");
        assert!(!text.contains('\u{2591}'), "hatched track survived: {text}");
        // The track cells carry the surface-hi lift as their background
        // (the top row fills completely, so the groove shows on its peers).
        let track_bg = ratatui::style::Color::Rgb(0x26, 0x24, 0x22);
        let track_hit = (0..5).any(|y| {
            (0..28).any(|x| {
                let cell = &buffer[(x, y)];
                cell.symbol() == " " && cell.bg == track_bg
            })
        });
        assert!(track_hit, "surface-hi track missing on the risk rows");
        assert!(text.contains("• asymmetric"), "families missing: {text}");
    }

    #[test]
    fn narrow_panel_collapses_to_counts_only() {
        let owned = [scored(
            "a.py",
            1,
            "RSA-1024",
            "asymmetric",
            RiskLevel::Critical,
        )];
        let text = buffer_at(20, &owned);
        let first = text.lines().next().unwrap_or_default();
        assert!(first.trim_start().starts_with('\u{2716}'), "{first:?}");
        assert!(first.contains('1'), "count missing: {first:?}");
        assert!(!text.contains("CRITICAL"), "label must collapse: {text}");
        assert!(!text.contains('\u{2588}'), "bars must collapse: {text}");
    }
}
