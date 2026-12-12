//! The scan-failure screen.
//!
//! The message is already rendered through [`crate::ui::sanitize::safe_display`]
//! by the state machine; this module only lays it out and never re-interprets
//! terminal control characters.

use ratatui::Frame;
use ratatui::layout::{Alignment, Constraint, Layout};
use ratatui::widgets::{Block, Paragraph, Wrap};

use crate::ui::theme::Theme;

/// Draw the error panel into the whole frame.
pub fn draw(frame: &mut Frame, message: &str, theme: &Theme) {
    let area = frame.area();
    frame.render_widget(Block::new().style(theme.canvas()), area);

    if area.width < 16 || area.height < 6 {
        frame.render_widget(Paragraph::new(message).style(theme.text()), area);
        return;
    }

    let width = area.width.saturating_sub(4).min(72);
    let [_, card, _] = Layout::vertical([
        Constraint::Fill(1),
        Constraint::Length(7),
        Constraint::Fill(1),
    ])
    .areas(area);
    let [_, card, _] = Layout::horizontal([
        Constraint::Fill(1),
        Constraint::Length(width),
        Constraint::Fill(1),
    ])
    .areas(card);

    let [title, message_area, hint] = Layout::vertical([
        Constraint::Length(1),
        Constraint::Length(3),
        Constraint::Length(1),
    ])
    .spacing(1)
    .areas(card);

    frame.render_widget(
        Paragraph::new("Scan failed")
            .style(theme.critical())
            .alignment(Alignment::Center),
        title,
    );
    frame.render_widget(
        Paragraph::new(message)
            .style(theme.text())
            .wrap(Wrap { trim: false }),
        message_area,
    );
    frame.render_widget(
        Paragraph::new("q to quit")
            .style(theme.subtle())
            .alignment(Alignment::Center),
        hint,
    );
}
