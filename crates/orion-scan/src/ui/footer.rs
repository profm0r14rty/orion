//! Risk bars, the exit-code hint, the empty-report message and the stderr
//! upsell line.
//!
//! The gate for the upsell line, [`should_print_hint`], is defined once in
//! [`super::env`] and re-exported here because the hint is a footer concern.

use orion_scan_core::model::{RiskLevel, ScanReport};

use super::{RISK_ORDER, RenderOptions, pad_right, paint, risk_colour, risk_rank};
use crate::cli::FailOn;

pub use super::env::should_print_hint;

/// Width of the footer's level-name column.
const LABEL_WIDTH: usize = 12;
/// Maximum width of a single footer bar.
const MAX_BAR_WIDTH: usize = 20;

/// One stderr upsell line shown after the report on a TTY, unless disabled.
const UPSELL: &str = "orion is the free tier of Argus, Meridian Labs' commercial scanner — see https://github.com/profm0r14rty/orion";

/// Render the per-risk bar block and, when `--fail-on` is set, the exit hint.
pub fn render_footer(report: &ScanReport, opts: &RenderOptions) -> String {
    let mut sections: Vec<String> = Vec::new();

    let bars = render_bars(report, opts);
    if !bars.is_empty() {
        sections.push(bars);
    }
    if let Some(fail_on) = opts.fail_on {
        sections.push(render_exit_hint(report, fail_on));
    }

    sections.join("\n\n")
}

/// The friendly message shown when nothing vulnerable was found, reporting how
/// many quantum-safe items the scan still saw.
pub fn render_empty(report: &ScanReport) -> String {
    let safe_count = report
        .findings
        .iter()
        .filter(|scored| scored.risk.level == RiskLevel::QuantumSafe)
        .count();
    let plural = if safe_count == 1 { "" } else { "s" };
    format!(
        "No quantum-vulnerable cryptography found.\n{safe_count} quantum-safe item{plural} seen."
    )
}

/// The upsell line, or `None` when hints are disabled.
pub fn upsell_line(opts: &RenderOptions) -> Option<String> {
    opts.hints.then(|| UPSELL.to_owned())
}

/// The raw upsell text, for surfaces (the TUI help overlay) that decide the
/// hint gate themselves.
#[must_use]
pub fn upsell_text() -> &'static str {
    UPSELL
}

fn render_bars(report: &ScanReport, opts: &RenderOptions) -> String {
    let mut counts = [0usize; RISK_ORDER.len()];
    for scored in &report.findings {
        counts[level_index(scored.risk.level)] += 1;
    }
    let max = counts.iter().copied().max().unwrap_or(0);
    if max == 0 {
        return String::new();
    }

    let bar_width = opts.width.saturating_sub(17).clamp(1, MAX_BAR_WIDTH);
    let (full, empty) = if opts.ascii {
        ('#', '-')
    } else {
        ('█', '░')
    };

    let mut lines = Vec::new();
    for level in RISK_ORDER {
        let count = counts[level_index(level)];
        if count == 0 {
            continue;
        }
        let fill = bar_fill(count, max, bar_width);
        let bar = full.to_string().repeat(fill) + &empty.to_string().repeat(bar_width - fill);
        let label = paint(
            risk_colour(level),
            opts.colour,
            &pad_right(level_name(level), LABEL_WIDTH),
        );
        lines.push(format!("{label} {bar} {count:>3}"));
    }
    lines.join("\n")
}

fn render_exit_hint(report: &ScanReport, fail_on: FailOn) -> String {
    let threshold = fail_on_rank(fail_on);
    let count = report
        .findings
        .iter()
        .filter(|scored| {
            scored.risk.level != RiskLevel::QuantumSafe && risk_rank(scored.risk.level) >= threshold
        })
        .count();
    let name = fail_on_name(fail_on);
    if count > 0 {
        let plural = if count == 1 { "" } else { "s" };
        format!("exit 1: {count} finding{plural} at or above --fail-on {name}")
    } else {
        format!("exit 0: no findings at or above --fail-on {name}")
    }
}

fn level_index(level: RiskLevel) -> usize {
    match level {
        RiskLevel::Critical => 0,
        RiskLevel::High => 1,
        RiskLevel::Medium => 2,
        RiskLevel::Low => 3,
        RiskLevel::QuantumSafe => 4,
    }
}

fn level_name(level: RiskLevel) -> &'static str {
    match level {
        RiskLevel::Critical => "critical",
        RiskLevel::High => "high",
        RiskLevel::Medium => "medium",
        RiskLevel::Low => "low",
        RiskLevel::QuantumSafe => "quantum-safe",
    }
}

fn fail_on_rank(fail_on: FailOn) -> u8 {
    match fail_on {
        FailOn::Critical => 4,
        FailOn::High => 3,
        FailOn::Medium => 2,
        FailOn::Low => 1,
    }
}

fn fail_on_name(fail_on: FailOn) -> &'static str {
    match fail_on {
        FailOn::Critical => "critical",
        FailOn::High => "high",
        FailOn::Medium => "medium",
        FailOn::Low => "low",
    }
}

fn bar_fill(count: usize, max: usize, width: usize) -> usize {
    if max == 0 {
        return 0;
    }
    let count = u128::try_from(count).unwrap_or(u128::MAX);
    let max = u128::try_from(max).unwrap_or(u128::MAX);
    let width = u128::try_from(width).unwrap_or(u128::MAX);
    ((count * width + max / 2) / max) as usize
}

#[cfg(test)]
mod tests {
    use std::time::Duration;

    use super::super::RenderOptions;
    use super::super::console::ColourDepth;
    use super::super::env::{ENV_NO_HINTS, UiEnv};
    use super::{render_empty, should_print_hint, upsell_line};
    use crate::cli::Format;
    use orion_scan_core::model::ScanReport;

    fn opts(hints: bool) -> RenderOptions {
        RenderOptions {
            width: 80,
            colour: ColourDepth::None,
            ascii: false,
            detail: false,
            limit: 15,
            fail_on: None,
            hints,
            duration: Duration::from_millis(1230),
            rule_count: 22,
        }
    }

    /// A `UiEnv` whose only decided input is `ORION_NO_HINTS`, read from a
    /// table so the test never touches the real environment.
    fn env_with_no_hints(no_hints: bool) -> UiEnv {
        UiEnv::from_lookup(|name| {
            (name == ENV_NO_HINTS).then(|| {
                if no_hints {
                    "1".to_owned()
                } else {
                    "0".to_owned()
                }
            })
        })
    }

    #[test]
    fn hint_gate_covers_every_combination() {
        for format in [Format::Pretty, Format::Json, Format::Cbom] {
            for stderr_is_tty in [true, false] {
                for quiet in [true, false] {
                    for no_hints in [true, false] {
                        let env = env_with_no_hints(no_hints);
                        let expected =
                            format == Format::Pretty && stderr_is_tty && !quiet && !no_hints;
                        assert_eq!(
                            should_print_hint(format, stderr_is_tty, quiet, &env),
                            expected,
                            "format={format:?} stderr_is_tty={stderr_is_tty} \
                             quiet={quiet} no_hints={no_hints}"
                        );
                    }
                }
            }
        }
    }

    #[test]
    fn upsell_is_suppressed_without_hints() {
        assert_eq!(upsell_line(&opts(false)), None);
    }

    #[test]
    fn upsell_shows_when_hints_enabled() {
        assert!(upsell_line(&opts(true)).is_some_and(|line| line.contains("Argus")));
    }

    #[test]
    fn empty_report_reports_the_quantum_safe_count() {
        let report = ScanReport::new("0.1.0-test", "clean_repo");
        assert_eq!(
            render_empty(&report),
            "No quantum-vulnerable cryptography found.\n0 quantum-safe items seen."
        );
    }
}
