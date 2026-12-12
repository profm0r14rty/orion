//! The dashboard hint line: the keys the *active tab* actually answers to.
//!
//! One row along the bottom, styled quietly: the key in body colour, its
//! meaning in subtle. A tab never advertises a key it ignores (`Enter` opens
//! the full-screen detail only in the narrow layout, `f` and `s` only
//! re-rank the findings table, the slider keys only exist on Mosca), so the
//! line changes with the tab. Pairs that no longer fit are dropped from the
//! tail and the line ends in the theme's ellipsis; the complete table stays
//! behind `?`.

use ratatui::Frame;
use ratatui::layout::Rect;
use ratatui::text::{Line, Span};
use ratatui::widgets::Paragraph;

use crate::tui::screens::dashboard::view::{LayoutMode, Tab};
use crate::ui::theme::Theme;
use crate::ui::{display_width, ellipsis};

/// One `(key, meaning)` pair advertised on the hint line.
pub type Hint = (&'static str, &'static str);

/// The keys one tab responds to, tab-specific pairs first.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct TabHints {
    tab: Option<Tab>,
    mode: LayoutMode,
}

/// Keys every dashboard tab answers to, appended after the tab-specific ones.
const COMMON: &[Hint] = &[
    ("Tab", "tabs"),
    ("e", "export"),
    ("t", "theme"),
    ("m", "motion"),
    ("q", "quit"),
];

/// Findings: rows, the `/` search, `f`/`s` (which only re-rank this table)
/// and `Enter` (kept only in the narrow layout, where it opens the detail).
const FINDINGS: &[Hint] = &[
    ("j/k", "move"),
    ("g/G", "top/bottom"),
    ("/", "search"),
    ("f", "risk filter"),
    ("s", "sort"),
    ("Enter", "detail"),
];

/// Algorithms: `Enter` jumps to Findings filtered to the selected algorithm.
const ALGORITHMS: &[Hint] = &[
    ("j/k", "move"),
    ("/", "search"),
    ("Enter", "filter findings"),
];

/// Files: `Enter` jumps to Findings filtered to the selected path.
const FILES: &[Hint] = &[
    ("j/k", "move"),
    ("g/G", "top/bottom"),
    ("/", "search"),
    ("Enter", "filter findings"),
];

/// Mosca: the slider keys; row keys do not exist on this tab.
const MOSCA: &[Hint] = &[("j/k", "slider"), ("Left/Right", "adjust"), ("0", "reset")];

/// Rules: rows and the `/` search; `Enter` is inert here.
const RULES: &[Hint] = &[("j/k", "move"), ("g/G", "top/bottom"), ("/", "search")];

impl TabHints {
    /// The hints for one tab at one layout size.
    #[must_use]
    pub const fn for_tab(tab: Option<Tab>, mode: LayoutMode) -> Self {
        Self { tab, mode }
    }

    /// Tab-specific pairs followed by the common tail, minus `Enter` where
    /// the current tab and layout ignore it.
    #[must_use]
    pub fn all(self) -> Vec<Hint> {
        let mut hints: Vec<Hint> = match self.tab {
            None | Some(Tab::Findings) => FINDINGS.to_vec(),
            Some(Tab::Algorithms) => ALGORITHMS.to_vec(),
            Some(Tab::Files) => FILES.to_vec(),
            Some(Tab::Mosca) => MOSCA.to_vec(),
            Some(Tab::Rules) => RULES.to_vec(),
        };
        if matches!(self.tab, None | Some(Tab::Findings)) && self.mode != LayoutMode::Narrow {
            hints.retain(|(key, _)| *key != "Enter");
        }
        hints.extend_from_slice(COMMON);
        hints
    }
}

/// Draw the hint line into `area` (one row), dropping pairs that overflow.
pub fn render(frame: &mut Frame, area: Rect, hints: TabHints, theme: &Theme) {
    if area.width == 0 || area.height == 0 {
        return;
    }
    frame.render_widget(
        Paragraph::new(hint_line(&hints.all(), area.width, theme)),
        area,
    );
}

/// Build the spans that fit in `width`; the tail collapses to an ellipsis.
#[must_use]
pub fn hint_line(pairs: &[Hint], width: u16, theme: &Theme) -> Line<'static> {
    let budget = usize::from(width);
    let gap = if theme.ascii { " - " } else { " \u{00b7} " };
    let gap_width = display_width(gap);
    let entry_width = |pair: &Hint| display_width(pair.0) + 1 + display_width(pair.1);
    let total: usize = pairs
        .iter()
        .map(entry_width)
        .sum::<usize>()
        .saturating_add(gap_width.saturating_mul(pairs.len().saturating_sub(1)));
    // Once anything has to be dropped, keep one cell free for the ellipsis.
    let limit = if total > budget {
        budget.saturating_sub(1)
    } else {
        budget
    };

    let mut spans: Vec<Span<'static>> = Vec::new();
    let mut placed = 0usize;
    let mut used = 0usize;
    for pair in pairs {
        let lead = if spans.is_empty() { 0 } else { gap_width };
        if used + lead + entry_width(pair) > limit {
            break;
        }
        if !spans.is_empty() {
            spans.push(Span::styled(gap.to_owned(), theme.subtle()));
        }
        spans.push(Span::styled(pair.0.to_owned(), theme.text()));
        spans.push(Span::raw(" "));
        spans.push(Span::styled(pair.1.to_owned(), theme.subtle()));
        used += lead + entry_width(pair);
        placed += 1;
    }
    if placed < pairs.len() && budget > 0 {
        if !spans.is_empty() {
            spans.push(Span::styled(gap.to_owned(), theme.subtle()));
        }
        spans.push(Span::styled(
            ellipsis(theme.ascii).to_owned(),
            theme.subtle(),
        ));
    }
    Line::from(spans)
}

#[cfg(test)]
mod tui_dashboard_footer {
    use ratatui::Terminal;
    use ratatui::backend::TestBackend;
    use ratatui::layout::Rect;

    use super::{COMMON, Hint, TabHints, hint_line, render};
    use crate::tui::screens::dashboard::view::{LayoutMode, Tab};
    use crate::ui::console::ColourDepth;
    use crate::ui::theme::{Theme, ThemeId};

    fn theme() -> Theme {
        Theme::resolve(ThemeId::Dark, None, ColourDepth::TrueColor, false, false)
    }

    fn line(pairs: &[Hint], width: u16) -> String {
        hint_line(pairs, width, &theme())
            .spans
            .iter()
            .map(|span| span.content.as_ref())
            .collect()
    }

    #[test]
    fn each_tab_gets_its_own_keys() {
        let findings = TabHints::for_tab(Some(Tab::Findings), LayoutMode::Wide).all();
        assert!(findings.iter().any(|(key, _)| *key == "f"));
        assert!(findings.iter().any(|(key, _)| *key == "s"));
        assert!(!findings.iter().any(|(key, _)| *key == "Left/Right"));
        // `Enter` only opens a detail pane in the narrow layout.
        assert!(!findings.iter().any(|(key, _)| *key == "Enter"));
        let narrow = TabHints::for_tab(Some(Tab::Findings), LayoutMode::Narrow).all();
        assert!(narrow.iter().any(|(key, _)| *key == "Enter"));
        let mosca = TabHints::for_tab(Some(Tab::Mosca), LayoutMode::Wide).all();
        assert!(mosca.iter().any(|(key, _)| *key == "Left/Right"));
        assert!(!mosca.iter().any(|(key, _)| *key == "f"));
        let rules = TabHints::for_tab(Some(Tab::Rules), LayoutMode::Wide).all();
        assert!(!rules.iter().any(|(key, _)| *key == "Enter"));
        let algorithms = TabHints::for_tab(Some(Tab::Algorithms), LayoutMode::Wide).all();
        assert!(algorithms.iter().any(|(key, _)| *key == "Enter"));
        // Every tab keeps the common tail so quit never disappears.
        for hints in [findings, narrow, mosca, rules, algorithms] {
            for (key, _) in COMMON {
                assert!(
                    hints.iter().any(|(candidate, _)| candidate == key),
                    "{key} lost"
                );
            }
        }
    }

    #[test]
    fn narrow_widths_drop_the_tail_with_an_ellipsis() {
        let findings = TabHints::for_tab(Some(Tab::Findings), LayoutMode::Narrow).all();
        let full = line(&findings, 200);
        assert!(
            !full.contains('\u{2026}'),
            "truncated at full width: {full}"
        );
        let short = line(&findings, 40);
        assert!(short.contains('\u{2026}'), "no ellipsis: {short}");
        assert!(short.starts_with("j/k move"), "{short}");
        assert!(short.chars().count() <= 40, "overflowed: {short}");
        // Even a one-column row paints at most the ellipsis, never a panic.
        assert!(line(&findings, 1).chars().count() <= 1);
    }

    #[test]
    fn ascii_mode_uses_ascii_separators_and_dots() {
        let ascii = Theme::resolve(ThemeId::Dark, None, ColourDepth::TrueColor, true, false);
        let line: String = super::hint_line(&[("j/k", "move"), ("q", "quit")], 6, &ascii)
            .spans
            .iter()
            .map(|span| span.content.as_ref())
            .collect();
        assert!(line.contains("...") || line.chars().count() <= 6, "{line}");
        let wide: String = super::hint_line(&[("j/k", "move"), ("q", "quit")], 40, &ascii)
            .spans
            .iter()
            .map(|span| span.content.as_ref())
            .collect();
        assert!(wide.contains(" - "), "{wide}");
        assert!(!wide.contains('\u{00b7}'), "{wide}");
    }

    #[test]
    fn render_paints_into_the_row_and_clips() {
        let mut terminal = Terminal::new(TestBackend::new(60, 1)).expect("test terminal");
        let theme = theme();
        terminal
            .draw(|frame| {
                render(
                    frame,
                    Rect::new(0, 0, 60, 1),
                    TabHints::for_tab(Some(Tab::Files), LayoutMode::Wide),
                    &theme,
                );
            })
            .expect("draw footer");
        let buffer = terminal.backend().buffer();
        let text: String = (0..60).map(|x| buffer[(x, 0)].symbol()).collect();
        assert!(text.starts_with("j/k move"), "{text}");
        assert!(!text.contains('\u{1b}'), "raw escape in the footer");
    }
}
