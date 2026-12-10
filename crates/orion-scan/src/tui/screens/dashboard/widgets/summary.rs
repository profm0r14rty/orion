//! The shared summary table: headers, one selected row, scrollbar, slice.
//!
//! The Algorithms, Files and Rules tabs all render a table with the same
//! chrome as the findings table: the visible window comes from
//! [`view::visible_window`], only the slice builds rows, the selection lifts
//! the row onto `surface_hi` with bold text plus a two-cell flame bar at its
//! left edge (the row's own colours — risk hues included — stay visible), and
//! a vertical scrollbar appears when rows overflow. Cells are pre-typed by
//! the tab's row builder; this widget sanitises nothing itself but expects
//! every attacker-controlled string to have passed through
//! [`crate::ui::sanitize::safe_display`] when the cell was built.

use ratatui::Frame;
use ratatui::layout::{Alignment, Constraint, Direction, Layout, Rect};
use ratatui::text::{Line, Span};
use ratatui::widgets::{
    Block, Cell, HighlightSpacing, Paragraph, Row, Scrollbar, ScrollbarOrientation, ScrollbarState,
    Table, TableState,
};

use orion_scan_core::model::RiskLevel;

use crate::tui::screens::dashboard::view::visible_window;
use crate::tui::screens::dashboard::widgets::findings_table;
use crate::tui::screens::dashboard::widgets::risk_panel::risk_word;
use crate::ui::theme::Theme;
use crate::ui::{ellipsis, truncate_end, truncate_middle};

/// One column of a summary table.
#[derive(Debug, Clone, Copy)]
pub struct Column {
    /// Header caption, upper case like every dashboard table.
    pub header: &'static str,
    /// Width rule.
    pub width: ColumnWidth,
}

/// How a column claims its width: a fixed count or the remainder.
#[derive(Debug, Clone, Copy)]
pub enum ColumnWidth {
    /// Exactly this many cells.
    Fixed(u16),
    /// Whatever is left after the fixed columns, at least four cells.
    Fill,
}

/// A fixed-width risk column: glyph + word, wider in ASCII mode.
#[must_use]
pub const fn risk_column(ascii: bool) -> u16 {
    if ascii { 12 } else { 10 }
}

/// One table cell. The tab's row builder sanitises every string it puts in.
#[derive(Debug, Clone)]
pub enum SumCell {
    /// Body text.
    Text(String),
    /// Secondary text.
    Muted(String),
    /// A path, always middle-truncated so the tail stays readable.
    Path(String),
    /// Risk glyph + word in the level's colour.
    Risk(RiskLevel),
    /// Heat bar: `ratio` of the column filled, tinted by `level`.
    Bar {
        /// Filled fraction, clamped by the renderer.
        ratio: f64,
        /// Risk level that tints the filled cells.
        level: RiskLevel,
    },
}

/// One table row.
#[derive(Debug, Clone)]
pub struct SumRow {
    /// Exactly one cell per column, same order as the columns.
    pub cells: Vec<SumCell>,
}

/// Paints the two-cell flame bar marking a selected row's left edge. The
/// caller draws the table into `body` with a two-cell reserved highlight
/// gutter (see [`findings_table::SELECTION_BAR_CELLS`]), so the bar lands
/// at the row's true left edge and replaces nothing.
pub(crate) fn draw_selection_bar(frame: &mut Frame, body: Rect, local_row: usize, theme: &Theme) {
    let y = body
        .y
        .saturating_add(1)
        .saturating_add(u16::try_from(local_row).unwrap_or(u16::MAX));
    if y >= body.bottom() {
        return;
    }
    frame.render_widget(
        Paragraph::new(Line::from(Span::styled(
            theme.selection_bar().to_owned(),
            theme.accent(),
        ))),
        Rect::new(body.x, y, findings_table::SELECTION_BAR_CELLS, 1),
    );
}

/// Draw a summary table into `area`, showing only the visible window of
/// `rows`. `selected` indexes the FULL row list; an empty list renders
/// `empty_message` centred in a bordered box instead.
pub fn render(
    frame: &mut Frame,
    area: Rect,
    columns: &[Column],
    rows: &[SumRow],
    selected: Option<usize>,
    empty_message: &str,
    theme: &Theme,
) {
    if area.width == 0 || area.height == 0 {
        return;
    }
    if rows.is_empty() {
        frame.render_widget(
            Paragraph::new(Line::from(Span::styled(
                empty_message.to_owned(),
                theme.muted(),
            )))
            .block(
                Block::bordered()
                    .border_style(theme.border())
                    .style(theme.text()),
            )
            .alignment(Alignment::Center),
            area,
        );
        return;
    }

    let [body, _gutter] = Layout::new(
        Direction::Horizontal,
        [Constraint::Min(3), Constraint::Length(1)],
    )
    .areas(area);

    let widths = resolve_widths(
        columns,
        body.width
            .saturating_sub(findings_table::SELECTION_BAR_CELLS),
    );
    let constraints: Vec<Constraint> = widths
        .iter()
        .map(|&width| Constraint::Length(width))
        .collect();

    let visible = usize::from(body.height.saturating_sub(1)).max(1);
    let (start, end) = visible_window(rows.len(), selected, visible);
    let table = Table::new(
        (start..end).map(|row| styled_row(&rows[row], &widths, theme)),
        constraints,
    )
    .header(header_row(&widths, columns, theme))
    .column_spacing(1)
    .row_highlight_style(theme.selected_row())
    .highlight_symbol("  ")
    .highlight_spacing(HighlightSpacing::Always);

    let mut state = TableState::new();
    let mut selected_local = None;
    if let Some(global) = selected
        && (start..end).contains(&global)
    {
        let local = global - start;
        state.select(Some(local));
        selected_local = Some(local);
    }
    frame.render_stateful_widget(table, body, &mut state);
    if let Some(local) = selected_local {
        draw_selection_bar(frame, body, local, theme);
    }

    let shown = end - start;
    if rows.len() > shown {
        let position = selected.unwrap_or(start).min(rows.len() - 1);
        let mut scrollbar = ScrollbarState::new(rows.len())
            .viewport_content_length(shown)
            .position(position);
        frame.render_stateful_widget(
            Scrollbar::new(ScrollbarOrientation::VerticalRight)
                .begin_symbol(None)
                .end_symbol(None)
                .thumb_symbol(if theme.ascii { "#" } else { "\u{2503}" })
                .track_symbol(Some(if theme.ascii { "." } else { "\u{2502}" }))
                .thumb_style(theme.accent())
                .track_style(theme.border()),
            area,
            &mut scrollbar,
        );
    }
}

/// Concrete widths: fixed columns as given, `Fill` shares the remainder.
fn resolve_widths(columns: &[Column], available: u16) -> Vec<u16> {
    let gaps = u16::try_from(columns.len().saturating_sub(1)).unwrap_or(0);
    let fixed: u16 = columns
        .iter()
        .map(|column| match column.width {
            ColumnWidth::Fixed(width) => width,
            ColumnWidth::Fill => 0,
        })
        .sum();
    let fillers = columns
        .iter()
        .filter(|column| matches!(column.width, ColumnWidth::Fill))
        .count();
    let remainder = available.saturating_sub(fixed).saturating_sub(gaps);
    let fill = if fillers == 0 {
        0
    } else {
        remainder / u16::try_from(fillers).unwrap_or(1).max(1)
    };
    columns
        .iter()
        .map(|column| match column.width {
            ColumnWidth::Fixed(width) => width,
            ColumnWidth::Fill => fill.max(4),
        })
        .collect()
}

/// The styled header row, truncated like the cells.
fn header_row(widths: &[u16], columns: &[Column], theme: &Theme) -> Row<'static> {
    columns
        .iter()
        .zip(widths)
        .map(|(column, &width)| {
            let text = truncate_end(column.header, usize::from(width), ellipsis(theme.ascii));
            Cell::from(Line::from(Span::styled(text, theme.subtle())))
        })
        .collect()
}

/// One styled data row.
fn styled_row(row: &SumRow, widths: &[u16], theme: &Theme) -> Row<'static> {
    let cells = row
        .cells
        .iter()
        .zip(widths)
        .map(|(cell, &width)| Cell::from(cell_line(cell, usize::from(width), theme)));
    Row::new(cells)
}

/// A cell as one line, truncated to `width` columns.
fn cell_line(cell: &SumCell, width: usize, theme: &Theme) -> Line<'static> {
    let dot = ellipsis(theme.ascii);
    match cell {
        SumCell::Text(value) => {
            Line::from(Span::styled(truncate_end(value, width, dot), theme.text()))
        }
        SumCell::Muted(value) => {
            Line::from(Span::styled(truncate_end(value, width, dot), theme.muted()))
        }
        SumCell::Path(value) => Line::from(Span::styled(
            truncate_middle(value, width, dot),
            theme.muted(),
        )),
        SumCell::Risk(level) => Line::from(vec![
            Span::styled(theme.glyph(*level).to_owned(), theme.risk(*level)),
            Span::raw(" "),
            Span::styled(
                truncate_end(risk_word(*level), width.saturating_sub(2), dot),
                theme.risk(*level),
            ),
        ]),
        SumCell::Bar { ratio, level } => {
            let cells = width.max(1);
            let fraction = ratio.clamp(0.0, 1.0);
            let filled = (fraction * f64::from(u32::try_from(cells).unwrap_or(1))).round() as usize;
            let filled = filled.min(cells);
            Line::from(vec![
                Span::styled(
                    theme.glyphs().bar_filled.to_string().repeat(filled),
                    theme.risk(*level),
                ),
                Span::styled(
                    theme.glyphs().bar_empty.to_string().repeat(cells - filled),
                    theme.border(),
                ),
            ])
        }
    }
}
