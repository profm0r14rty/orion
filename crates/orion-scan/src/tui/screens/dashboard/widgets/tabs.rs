//! The tab bar: five populated tabs since E9, gliding underline.
//!
//! The underline glides over 120 ms (motion only). Layout is computed by the
//! pure [`tab_slots`] so the screen and the glide animation agree on every
//! label's columns.

use ratatui::Frame;
use ratatui::layout::{Constraint, Layout, Rect};
use ratatui::text::{Line, Span};
use ratatui::widgets::Paragraph;

use crate::tui::screens::dashboard::view::Tab;
use crate::ui::theme::Theme;

/// Columns between the tab labels.
const GAP: &str = "   ";

/// One tab's label area in the bar.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct TabSlot {
    /// The tab this slot belongs to.
    pub tab: Tab,
    /// First display column of the label.
    pub x: u16,
    /// Display width of the label.
    pub width: u16,
}

/// The label slots for the bar, starting one column in.
///
/// Labels beyond the available width keep their computed positions; the
/// renderer clips them. Positions depend only on the labels, so the underline
/// can glide between two stable slots.
#[must_use]
pub fn tab_slots() -> Vec<TabSlot> {
    let mut slots = Vec::with_capacity(Tab::ALL.len());
    let mut x = 1u16;
    for tab in Tab::ALL {
        let slot_width = u16::try_from(tab.label().chars().count()).unwrap_or(u16::MAX);
        slots.push(TabSlot {
            tab,
            x,
            width: slot_width,
        });
        x = x
            .saturating_add(slot_width)
            .saturating_add(u16::try_from(GAP.chars().count()).unwrap_or(3));
    }
    slots
}

/// The underline start column at glide progress `progress` (0..=1).
#[must_use]
pub fn glide_x(from: u16, to: u16, progress: f64) -> u16 {
    let progress = progress.clamp(0.0, 1.0);
    let position = f64::from(from) + (f64::from(to) - f64::from(from)) * progress;
    position
        .round()
        .clamp(f64::from(u16::MIN), f64::from(u16::MAX)) as u16
}

/// Draw the tab bar into `area` (two rows: labels, then the underline).
///
/// `active` is the selected tab index, `from` the tab the underline is
/// gliding away from, and `progress` its 0..=1 glide position (always 1 when
/// motion is off or no change is in flight).
pub fn render(
    frame: &mut Frame,
    area: Rect,
    active: usize,
    from: usize,
    progress: f64,
    theme: &Theme,
) {
    if area.width == 0 || area.height == 0 {
        return;
    }
    let slots = tab_slots();
    let Some(active_slot) = slots.get(active.min(slots.len().saturating_sub(1))) else {
        return;
    };

    let [labels, rule] =
        Layout::vertical([Constraint::Length(1), Constraint::Length(1)]).areas(area);

    frame.render_widget(Paragraph::new(label_line(&slots, active, theme)), labels);

    if rule.height == 0 || rule.width == 0 {
        return;
    }
    let from_slot = slots
        .get(from.min(slots.len().saturating_sub(1)))
        .copied()
        .unwrap_or(*active_slot);
    let start = glide_x(from_slot.x, active_slot.x, progress);
    let x = rule.x.saturating_add(start);
    if x >= rule.right() {
        return;
    }
    let glyph = if theme.ascii { "_" } else { "\u{2501}" };
    let line = Line::from(Span::styled(
        glyph.repeat(usize::from(active_slot.width.max(1))),
        theme.accent(),
    ));
    let clipped = Rect {
        x,
        width: rule.right().saturating_sub(x),
        ..rule
    };
    frame.render_widget(Paragraph::new(line).style(theme.canvas()), clipped);
}

/// The label line: active is bold text, every other tab muted.
fn label_line<'a>(slots: &[TabSlot], active: usize, theme: &'a Theme) -> Line<'a> {
    let mut spans = vec![Span::raw(" ")];
    for (index, slot) in slots.iter().enumerate() {
        if index > 0 {
            spans.push(Span::raw(GAP));
        }
        let style = if index == active {
            theme.text().bold()
        } else {
            theme.muted()
        };
        spans.push(Span::styled(slot.tab.label().to_owned(), style));
    }
    Line::from(spans)
}

#[cfg(test)]
mod tui_dashboard_tabs {
    use super::{TabSlot, glide_x, tab_slots};
    use crate::tui::screens::dashboard::view::Tab;

    #[test]
    fn slots_are_ordered_and_contiguous() {
        let slots = tab_slots();
        assert_eq!(slots.len(), Tab::ALL.len());
        assert_eq!(
            slots[0],
            TabSlot {
                tab: Tab::Findings,
                x: 1,
                width: 8
            }
        );
        // Every slot is exactly its label: no `soon` suffix since E9.
        for (index, tab) in Tab::ALL.iter().enumerate() {
            assert_eq!(
                u16::try_from(tab.label().chars().count()).unwrap_or(0),
                slots[index].width,
                "{tab:?} slot width"
            );
        }
        for pair in slots.windows(2) {
            assert!(pair[1].x > pair[0].x + pair[0].width, "overlapping slots");
        }
    }

    #[test]
    fn glide_interpolates_and_clamps() {
        assert_eq!(glide_x(1, 31, 0.0), 1);
        assert_eq!(glide_x(1, 31, 1.0), 31);
        assert_eq!(glide_x(1, 31, 0.5), 16);
        assert_eq!(glide_x(1, 31, 2.0), 31, "progress is clamped");
        assert_eq!(glide_x(31, 1, -1.0), 31, "reverse glide starts at `from`");
        assert_eq!(glide_x(31, 1, 1.0), 1);
    }

    #[test]
    fn tui_tabs_render_paints_all_five_labels_no_soon() {
        use ratatui::Terminal;
        use ratatui::backend::TestBackend;

        use crate::ui::console::ColourDepth;
        use crate::ui::theme::{Theme, ThemeId};

        let theme = Theme::resolve(ThemeId::Dark, None, ColourDepth::TrueColor, false, false);
        let mut terminal = Terminal::new(TestBackend::new(90, 2)).expect("test terminal");
        terminal
            .draw(|frame| super::render(frame, frame.area(), 4, 0, 1.0, &theme))
            .expect("draw tabs");
        let text: String = (0..1)
            .map(|y| {
                (0..90)
                    .map(|x| terminal.backend().buffer()[(x, y)].symbol())
                    .collect::<String>()
                    + "\n"
            })
            .collect();
        for label in ["Findings", "Algorithms", "Files", "Mosca", "Rules"] {
            assert!(text.contains(label), "missing {label}: {text:?}");
        }
        assert!(!text.contains("soon"), "`soon` leaked: {text:?}");
    }
}
