//! The `{o}rion.` wordmark and the report header block.

use std::time::Duration;

use orion_scan_core::model::ScanReport;

use super::console::ColourDepth;
use super::sanitize::safe_display;
use super::theme::{FLAME, TAUPE};
use super::{RenderOptions, ellipsis, paint, truncate_end};

/// Width of the `target / files / duration / rules` label column.
const LABEL_WIDTH: usize = 9;

/// Render the one-line wordmark: braces in flame, the `o` in taupe, the rest
/// in the terminal's default foreground.
pub fn render_banner(colour: ColourDepth) -> String {
    format!(
        "{}{}{}{}",
        paint(FLAME, colour, "{"),
        paint(TAUPE, colour, "o"),
        paint(FLAME, colour, "}"),
        "rion."
    )
}

/// Render the `target / files / duration / rules` block.
pub fn render_header(report: &ScanReport, opts: &RenderOptions) -> String {
    let target_width = opts.width.saturating_sub(LABEL_WIDTH);
    let target = truncate_end(
        &safe_display(&report.target),
        target_width,
        ellipsis(opts.ascii),
    );

    [
        header_line("target", &target),
        header_line("files", &report.files_scanned.to_string()),
        header_line("duration", &format_duration(opts.duration)),
        header_line("rules", &opts.rule_count.to_string()),
    ]
    .join("\n")
}

fn header_line(label: &str, value: &str) -> String {
    format!("{label:<LABEL_WIDTH$}{value}")
}

fn format_duration(duration: Duration) -> String {
    format!("{:.2}s", duration.as_secs_f64())
}
