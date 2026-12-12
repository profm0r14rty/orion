//! The live scan view: progress gauge, counts, elapsed time and rate.
//!
//! Progress events deliberately carry counts only, so this screen never shows
//! a file name. The shimmer is a single cell whose position follows the tick
//! counter; with motion off it is not drawn at all.

use std::time::Duration;

use ratatui::Frame;
use ratatui::layout::{Alignment, Constraint, Layout, Rect};
use ratatui::widgets::{Block, LineGauge, Paragraph};

use crate::ui::theme::Theme;

/// Everything the scanning view needs for one frame.
#[derive(Debug, Clone, Copy)]
pub struct ScanningView {
    /// Files processed so far.
    pub done: u64,
    /// Files the walk found, or zero while unknown.
    pub total: u64,
    /// Elapsed time derived from the state machine's tick counter.
    pub elapsed: Duration,
    /// Whether the shimmer cell may be drawn.
    pub motion: bool,
    /// Tick used to place the shimmer; ignored when motion is off.
    pub tick: u64,
}

/// Draw the scanning screen into the whole frame.
pub fn draw(frame: &mut Frame, view: &ScanningView, theme: &Theme) {
    let area = frame.area();
    frame.render_widget(Block::new().style(theme.panel()), area);

    if area.width < 24 || area.height < 7 {
        draw_compact(frame, view, theme, area);
        return;
    }

    let width = area.width.saturating_sub(4).min(64);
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

    let [title, gauge, stats, hint] = Layout::vertical([
        Constraint::Length(1),
        Constraint::Length(1),
        Constraint::Length(1),
        Constraint::Length(1),
    ])
    .spacing(1)
    .areas(card);

    frame.render_widget(
        Paragraph::new("Scanning")
            .style(theme.accent())
            .alignment(Alignment::Center),
        title,
    );

    let counts = format!("{} / {} files", view.done, view.total);
    let ratio = if view.total == 0 {
        0.0
    } else {
        (view.done as f64 / view.total as f64).clamp(0.0, 1.0)
    };
    frame.render_widget(
        LineGauge::default()
            .ratio(ratio)
            .label(counts.clone())
            .style(theme.muted())
            .filled_style(theme.accent())
            .unfilled_style(theme.border()),
        gauge,
    );
    if view.motion {
        draw_shimmer(frame, gauge, &counts, view.tick, theme);
    }

    let elapsed = format_elapsed(view.elapsed);
    let seconds = view.elapsed.as_secs_f64();
    let rate = if seconds > 0.0 {
        view.done as f64 / seconds
    } else {
        0.0
    };
    frame.render_widget(
        Paragraph::new(format!("{elapsed}   {rate:.0} files/s"))
            .style(theme.muted())
            .alignment(Alignment::Center),
        stats,
    );
    frame.render_widget(
        Paragraph::new("Esc or q to cancel")
            .style(theme.subtle())
            .alignment(Alignment::Center),
        hint,
    );
}

/// A deliberately tiny fallback for terminals too small for the card.
fn draw_compact(frame: &mut Frame, view: &ScanningView, theme: &Theme, area: Rect) {
    let counts = format!("{} / {} files", view.done, view.total);
    frame.render_widget(Paragraph::new(counts).style(theme.muted()), area);
}

/// Paint one accent cell on the gauge track at a position derived from `tick`.
fn draw_shimmer(frame: &mut Frame, gauge: Rect, label: &str, tick: u64, theme: &Theme) {
    let label_width = u16::try_from(label.chars().count()).unwrap_or(u16::MAX);
    let start = gauge.x.saturating_add(label_width).saturating_add(1);
    if start >= gauge.right() {
        return;
    }

    let span = gauge.right().saturating_sub(start);
    let offset = u16::try_from(tick % u64::from(span)).unwrap_or(0);
    let x = start.saturating_add(offset);
    let symbol = if theme.ascii { '+' } else { '\u{2726}' };

    if let Some(cell) = frame.buffer_mut().cell_mut((x, gauge.y)) {
        cell.set_char(symbol);
        cell.set_style(theme.accent());
    }
}

fn format_elapsed(elapsed: Duration) -> String {
    let seconds = elapsed.as_secs_f64();
    if seconds < 60.0 {
        return format!("{seconds:.1}s");
    }
    let whole = elapsed.as_secs();
    format!("{}m {:02}s", whole / 60, whole % 60)
}

#[cfg(test)]
mod tui_scanning {
    use std::collections::BTreeMap;
    use std::time::Duration;

    use ratatui::Terminal;
    use ratatui::backend::TestBackend;
    use ratatui::buffer::Buffer;
    use ratatui::style::Color;

    use super::{ScanningView, draw};
    use crate::ui::console::ColourDepth;
    use crate::ui::theme::{Theme, ThemeId};

    const WIDTH: u16 = 80;
    const HEIGHT: u16 = 20;

    fn theme(id: ThemeId) -> Theme {
        Theme::resolve(id, None, ColourDepth::TrueColor, false, false)
    }

    fn view() -> ScanningView {
        ScanningView {
            done: 12,
            total: 40,
            elapsed: Duration::from_millis(1200),
            motion: true,
            tick: 7,
        }
    }

    fn render(id: ThemeId) -> Buffer {
        let mut terminal = Terminal::new(TestBackend::new(WIDTH, HEIGHT)).expect("test terminal");
        let view = view();
        terminal
            .draw(|frame| draw(frame, &view, &theme(id)))
            .expect("draw the scanning view");
        terminal.backend().buffer().clone()
    }

    fn buffer_text(buffer: &Buffer) -> String {
        let area = *buffer.area();
        let mut out =
            String::with_capacity((usize::from(area.width) + 1) * usize::from(area.height));
        for y in 0..area.height {
            for x in 0..area.width {
                out.push_str(buffer[(x, y)].symbol());
            }
            out.push('\n');
        }
        out
    }

    fn colour_name(colour: Color) -> String {
        match colour {
            Color::Rgb(r, g, b) => format!("#{r:02X}{g:02X}{b:02X}"),
            Color::Indexed(index) => format!("indexed({index})"),
            Color::Reset => "-".to_owned(),
            other => format!("{other:?}"),
        }
    }

    fn snapshot(buffer: &Buffer) -> String {
        let mut out = buffer_text(buffer);
        let mut counts: BTreeMap<String, usize> = BTreeMap::new();
        for cell in buffer.content() {
            let key = format!("fg={} bg={}", colour_name(cell.fg), colour_name(cell.bg));
            *counts.entry(key).or_default() += 1;
        }
        out.push_str("\nstyles:\n");
        for (key, count) in counts {
            out.push_str(&format!("{count:>5} {key}\n"));
        }
        out
    }

    #[test]
    fn tui_scanning_dark() {
        insta::assert_snapshot!("tui_scanning_dark", snapshot(&render(ThemeId::Dark)));
    }

    #[test]
    fn tui_scanning_light() {
        insta::assert_snapshot!("tui_scanning_light", snapshot(&render(ThemeId::Light)));
    }

    #[test]
    fn tui_scanning_shows_counts_elapsed_and_rate() {
        let text = buffer_text(&render(ThemeId::Dark));
        assert!(text.contains("12 / 40 files"), "{text}");
        assert!(text.contains("1.2s"), "{text}");
        assert!(text.contains("10 files/s"), "{text}");
    }

    #[test]
    fn tui_scanning_motion_off_has_no_shimmer() {
        let mut view = view();
        view.motion = false;
        let mut terminal = Terminal::new(TestBackend::new(WIDTH, HEIGHT)).expect("test terminal");
        terminal
            .draw(|frame| draw(frame, &view, &theme(ThemeId::Dark)))
            .expect("draw");
        let text = buffer_text(terminal.backend().buffer());
        assert!(!text.contains('\u{2726}'), "shimmer drawn with motion off");
    }
}
