//! Terminal presentation for the Orion CLI.

pub mod banner;
pub mod console;
pub mod env;
pub mod footer;
pub mod motion;
pub mod sanitize;
pub mod table;
pub mod theme;

pub use console::emergency_line;

use std::time::Duration;

use orion_scan_core::model::{RiskLevel, ScanReport, ScoredFinding};
use unicode_width::{UnicodeWidthChar, UnicodeWidthStr};

use self::console::ColourDepth;
use self::theme::Rgb;
use crate::cli::FailOn;

/// Every risk level in descending severity, used by the footer bars.
pub(crate) const RISK_ORDER: [RiskLevel; 5] = [
    RiskLevel::Critical,
    RiskLevel::High,
    RiskLevel::Medium,
    RiskLevel::Low,
    RiskLevel::QuantumSafe,
];

/// Options that shape the pretty terminal report.
#[derive(Debug, Clone, Copy)]
pub struct RenderOptions {
    /// Terminal width in columns.
    pub width: usize,
    /// Colour capability after `--no-color` / `NO_COLOR`.
    pub colour: ColourDepth,
    /// Force ASCII glyphs (bars and ellipsis) instead of Unicode.
    pub ascii: bool,
    /// Include the rationale and migration note per finding.
    pub detail: bool,
    /// Maximum vulnerable findings shown in the table.
    pub limit: usize,
    /// `--fail-on` threshold, rendered as the exit-code hint.
    pub fail_on: Option<FailOn>,
    /// Whether the stderr upsell line may be shown.
    pub hints: bool,
    /// Wall-clock scan duration, shown in the header.
    pub duration: Duration,
    /// Number of rules the scanner ran with.
    pub rule_count: usize,
}

/// Render the human-readable terminal report.
pub fn render_pretty(report: &ScanReport, opts: &RenderOptions) -> String {
    let vulnerable = vulnerable_findings(report);

    let mut sections = vec![
        banner::render_banner(opts.colour),
        banner::render_header(report, opts),
    ];
    if vulnerable.is_empty() {
        sections.push(footer::render_empty(report));
    } else {
        sections.push(table::render_table(opts, &vulnerable));
        sections.push(footer::render_footer(report, opts));
    }

    let mut out = sections.join("\n\n");
    out.push('\n');
    out
}

/// Print one `error: <message>` line to standard error, with no backtrace.
pub fn report_error(message: &str) {
    let message = sanitize::safe_display(message);
    console::Out::error(&format!("error: {message}"));
}

/// Findings that need attention, sorted by risk severity then `(path, line,
/// rule id, finding id)` for determinism.
pub(crate) fn vulnerable_findings(report: &ScanReport) -> Vec<&ScoredFinding> {
    let mut findings: Vec<&ScoredFinding> = report
        .findings
        .iter()
        .filter(|scored| scored.risk.level != RiskLevel::QuantumSafe)
        .collect();
    findings.sort_by(|left, right| {
        risk_rank(right.risk.level)
            .cmp(&risk_rank(left.risk.level))
            .then_with(|| left.finding.path.cmp(&right.finding.path))
            .then_with(|| left.finding.line.cmp(&right.finding.line))
            .then_with(|| left.finding.rule_id.cmp(&right.finding.rule_id))
            .then_with(|| left.finding.id.cmp(&right.finding.id))
    });
    findings
}

/// Severity rank used for ordering and `--fail-on` comparisons.
pub(crate) fn risk_rank(level: RiskLevel) -> u8 {
    match level {
        RiskLevel::Critical => 4,
        RiskLevel::High => 3,
        RiskLevel::Medium => 2,
        RiskLevel::Low => 1,
        RiskLevel::QuantumSafe => 0,
    }
}

pub(crate) fn risk_colour(level: RiskLevel) -> Rgb {
    match level {
        RiskLevel::Critical => theme::CRITICAL,
        RiskLevel::High => theme::HIGH,
        RiskLevel::Medium => theme::MEDIUM,
        RiskLevel::Low => theme::LOW,
        RiskLevel::QuantumSafe => theme::SAFE,
    }
}

/// Four-character badge label for a risk level.
pub(crate) fn risk_label(level: RiskLevel) -> &'static str {
    match level {
        RiskLevel::Critical => "CRIT",
        RiskLevel::High => "HIGH",
        RiskLevel::Medium => "MED",
        RiskLevel::Low => "LOW",
        RiskLevel::QuantumSafe => "SAFE",
    }
}

/// Four-column risk badge: the label coloured with its risk colour, padded to
/// a fixed width so every row aligns.
pub(crate) fn badge(level: RiskLevel, depth: ColourDepth) -> String {
    let label = risk_label(level);
    let mut out = paint(risk_colour(level), depth, label);
    out.push_str(&" ".repeat(4usize.saturating_sub(label.len())));
    out
}

/// Colour `text` with `rgb`, or leave it plain when colour is unavailable.
pub(crate) fn paint(rgb: Rgb, depth: ColourDepth, text: &str) -> String {
    match theme::downgrade(rgb, depth) {
        Some(colour) => format!("{}{}\u{1b}[0m", colour.foreground(), text),
        None => text.to_owned(),
    }
}

pub(crate) fn ellipsis(ascii: bool) -> &'static str {
    if ascii { "..." } else { "…" }
}

pub(crate) fn display_width(text: &str) -> usize {
    UnicodeWidthStr::width(text)
}

pub(crate) fn pad_right(text: &str, width: usize) -> String {
    let current = display_width(text);
    if current >= width {
        return text.to_owned();
    }
    let mut out = String::with_capacity(text.len() + width - current);
    out.push_str(text);
    out.push_str(&" ".repeat(width - current));
    out
}

pub(crate) fn truncate_end(text: &str, width: usize, ellipsis: &str) -> String {
    if display_width(text) <= width {
        return text.to_owned();
    }
    let ellipsis_width = display_width(ellipsis);
    if width <= ellipsis_width {
        return take_columns(ellipsis, width);
    }
    let mut out = take_columns(text, width - ellipsis_width);
    out.push_str(ellipsis);
    out
}

pub(crate) fn truncate_middle(text: &str, width: usize, ellipsis: &str) -> String {
    if display_width(text) <= width {
        return text.to_owned();
    }
    let ellipsis_width = display_width(ellipsis);
    if width <= ellipsis_width {
        return take_columns(ellipsis, width);
    }
    let budget = width - ellipsis_width;
    let prefix_width = budget * 2 / 5;
    let suffix_width = budget - prefix_width;
    let mut out = String::with_capacity(budget + ellipsis_width);
    out.push_str(&take_columns(text, prefix_width));
    out.push_str(ellipsis);
    out.push_str(&take_columns_end(text, suffix_width));
    out
}

/// A labelled field: `label` padded to eight columns, a space, then `value`
/// wrapped to `width` columns under a two-column indent.
pub(crate) fn labelled(label: &str, value: &str, width: usize) -> String {
    let label_text = format!("{label:<8} ");
    let label_width = display_width(&label_text);
    let value_width = width.saturating_sub(2 + label_width);
    let wrapped = wrap_lines(value, value_width);
    if wrapped.is_empty() {
        return format!("  {}", label_text.trim_end());
    }

    let mut out = String::new();
    for (index, line) in wrapped.iter().enumerate() {
        if index > 0 {
            out.push('\n');
        }
        out.push_str("  ");
        if index == 0 {
            out.push_str(&label_text);
        } else {
            out.push_str(&" ".repeat(label_width));
        }
        out.push_str(line);
    }
    out
}

/// Split `text` into lines of at most `width` columns, wrapping on whitespace
/// and hard-breaking words that are wider than the available width.
pub(crate) fn wrap_lines(text: &str, width: usize) -> Vec<String> {
    if width == 0 || text.is_empty() {
        return Vec::new();
    }

    let mut lines: Vec<String> = Vec::new();
    let mut current = String::new();
    let mut current_width = 0usize;

    for word in text.split_whitespace() {
        let word_width = display_width(word);
        if word_width > width {
            if !current.is_empty() {
                lines.push(std::mem::take(&mut current));
                current_width = 0;
            }
            let mut rest = word;
            while !rest.is_empty() {
                let piece = take_columns(rest, width);
                if piece.is_empty() {
                    break;
                }
                let piece_len = piece.chars().count();
                lines.push(piece);
                rest = &rest[char_to_byte(rest, piece_len)..];
            }
            continue;
        }

        let needed = if current_width == 0 {
            word_width
        } else {
            word_width + 1
        };
        if current_width + needed <= width {
            if current_width != 0 {
                current.push(' ');
            }
            current.push_str(word);
            current_width += needed;
        } else {
            lines.push(std::mem::take(&mut current));
            current.push_str(word);
            current_width = word_width;
        }
    }

    if !current.is_empty() {
        lines.push(current);
    }
    lines
}

fn take_columns(text: &str, width: usize) -> String {
    let mut out = String::new();
    let mut used = 0usize;
    for character in text.chars() {
        let character_width = character.width().unwrap_or(0);
        if used + character_width > width {
            break;
        }
        out.push(character);
        used += character_width;
    }
    out
}

fn take_columns_end(text: &str, width: usize) -> String {
    let columns: Vec<(char, usize)> = text
        .chars()
        .map(|character| (character, character.width().unwrap_or(0)))
        .collect();
    let mut used = 0usize;
    let mut start = columns.len();
    while start > 0 {
        let character_width = columns[start - 1].1;
        if used + character_width > width {
            break;
        }
        used += character_width;
        start -= 1;
    }
    columns[start..]
        .iter()
        .map(|(character, _)| *character)
        .collect()
}

fn char_to_byte(text: &str, char_count: usize) -> usize {
    text.char_indices()
        .nth(char_count)
        .map_or(text.len(), |(index, _)| index)
}

#[cfg(test)]
mod layout_tests {
    use super::{display_width, ellipsis, truncate_end, truncate_middle, wrap_lines};

    #[test]
    fn truncate_end_keeps_short_text() {
        assert_eq!(truncate_end("abc", 5, "…"), "abc");
    }

    #[test]
    fn truncate_end_elides_long_text() {
        assert_eq!(truncate_end("abcdef", 4, "…"), "abc…");
    }

    #[test]
    fn truncate_middle_keeps_both_ends() {
        let cut = truncate_middle("very/long/path/to/file.py:123", 20, "…");
        assert!(cut.contains('…'));
        assert!(cut.ends_with("file.py:123"));
        assert_eq!(display_width(&cut), 20);
    }

    #[test]
    fn truncate_middle_respects_width() {
        let text = "aaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaa";
        assert_eq!(display_width(&truncate_middle(text, 10, "…")), 10);
    }

    #[test]
    fn ellipsis_follows_ascii_mode() {
        assert_eq!(ellipsis(true), "...");
        assert_eq!(ellipsis(false), "…");
    }

    #[test]
    fn wrap_breaks_on_words() {
        let lines = wrap_lines("one two three four five", 10);
        assert!(lines.iter().all(|line| display_width(line) <= 10));
        assert_eq!(lines, vec!["one two", "three four", "five"]);
    }

    #[test]
    fn wrap_hard_breaks_long_words() {
        assert_eq!(wrap_lines("abcdefghijkl", 4), vec!["abcd", "efgh", "ijkl"]);
    }
}

#[cfg(test)]
mod ui_snapshots {
    use std::time::Duration;

    use orion_scan_core::model::{
        AssetType, Context, Finding, FindingSpec, Method, Recommendation, Risk, RiskLevel,
        ScanReport, ScoredFinding,
    };
    use unicode_width::UnicodeWidthStr;

    use super::console::ColourDepth;
    use super::{RenderOptions, render_pretty};
    use crate::cli::FailOn;

    fn options(width: usize) -> RenderOptions {
        RenderOptions {
            width,
            colour: ColourDepth::None,
            ascii: false,
            detail: false,
            limit: 15,
            fail_on: Some(FailOn::High),
            hints: false,
            duration: Duration::from_millis(1230),
            rule_count: 22,
        }
    }

    fn finding(
        rule_id: &str,
        path: &str,
        line: u32,
        algorithm: &str,
        key_size_bits: Option<u32>,
        quantum_vulnerable: bool,
    ) -> Finding {
        Finding::new(FindingSpec {
            rule_id: rule_id.to_owned(),
            path: path.to_owned(),
            line,
            column: 1,
            matched_text: format!("{algorithm} at {path}:{line}"),
            asset_type: AssetType::Algorithm,
            algorithm: algorithm.to_owned(),
            family: "test".to_owned(),
            key_size_bits,
            quantum_vulnerable,
            classically_broken: false,
            confidence: 1.0,
            language: "python".to_owned(),
            method: Method::Regex,
            context: Context::Code,
        })
        .expect("test finding must be valid")
    }

    fn scored(
        finding: Finding,
        level: RiskLevel,
        nist: &str,
        rationale: &str,
        migration: &str,
    ) -> ScoredFinding {
        let (urgency, violation) = match level {
            RiskLevel::Critical => (2.0, true),
            RiskLevel::High => (0.9, false),
            RiskLevel::Medium => (0.6, false),
            RiskLevel::Low => (0.2, false),
            RiskLevel::QuantumSafe => (0.0, false),
        };
        ScoredFinding {
            finding,
            risk: Risk::new(0.5, 5.0, 2.0, urgency, level, violation)
                .expect("test risk must be valid"),
            recommendation: Recommendation {
                algorithm: nist.to_owned(),
                fips_reference: "FIPS 203".to_owned(),
                rationale: rationale.to_owned(),
                latency_note: "Comparable to RSA.".to_owned(),
                migration_note: migration.to_owned(),
            },
        }
    }

    fn sample_report() -> ScanReport {
        let mut report = ScanReport::new("0.1.0-test", "demo_repo");
        report.files_scanned = 42;
        report.findings = vec![
            scored(
                finding(
                    "ORION-ASYM-001",
                    "src/legacy/rsa.py",
                    12,
                    "RSA-1024",
                    Some(1024),
                    true,
                ),
                RiskLevel::Critical,
                "ML-KEM (FIPS 203)",
                "Quantum-resistant key encapsulation.",
                "Replace RSA with ML-KEM.",
            ),
            scored(
                finding(
                    "ORION-SIG-001",
                    "src/keys/sign.py",
                    7,
                    "ECDSA-256",
                    Some(256),
                    true,
                ),
                RiskLevel::High,
                "ML-DSA (FIPS 204)",
                "Quantum-resistant signatures.",
                "Replace ECDSA with ML-DSA.",
            ),
            scored(
                finding(
                    "ORION-ASYM-001",
                    "src/auth/token.py",
                    44,
                    "RSA-2048",
                    Some(2048),
                    true,
                ),
                RiskLevel::Medium,
                "ML-KEM (FIPS 203)",
                "Quantum-resistant key encapsulation.",
                "Migrate RSA-2048 soon.",
            ),
            scored(
                finding(
                    "ORION-ASYM-001",
                    "src/vault/wrap.py",
                    90,
                    "RSA-4096",
                    Some(4096),
                    true,
                ),
                RiskLevel::Low,
                "ML-KEM (FIPS 203)",
                "Quantum-resistant key encapsulation.",
                "Monitor RSA-4096 for now.",
            ),
            scored(
                finding(
                    "ORION-PQC-001",
                    "src/new/pqc.py",
                    2,
                    "ML-KEM-768",
                    Some(768),
                    false,
                ),
                RiskLevel::QuantumSafe,
                "ML-KEM",
                "Already quantum-safe.",
                "No migration needed.",
            ),
            scored(
                finding(
                    "ORION-SYM-004",
                    "src/tls/symmetric.py",
                    18,
                    "AES-256",
                    Some(256),
                    false,
                ),
                RiskLevel::QuantumSafe,
                "AES-256",
                "Grover-safe at 256 bits.",
                "Keep AES-256.",
            ),
        ];
        report
    }

    fn hostile_report() -> ScanReport {
        let mut report = ScanReport::new("0.1.0-test", "hostile\u{1b}[31mrepo");
        report.files_scanned = 3;
        report.findings = vec![
            scored(
                finding(
                    "ORION-ASYM-001",
                    "[bold red]x[/].py",
                    12,
                    "RSA-1024",
                    Some(1024),
                    true,
                ),
                RiskLevel::Critical,
                "ML-KEM (FIPS 203)",
                "Quantum-resistant key encapsulation.",
                "Replace RSA with ML-KEM.",
            ),
            scored(
                finding(
                    "ORION-ASYM-001",
                    "esc\u{1b}[31m.py",
                    5,
                    "RSA\u{1b}[0m-2048",
                    Some(2048),
                    true,
                ),
                RiskLevel::High,
                "ML-KEM <script>",
                "Replaces <script> markers.",
                "migrate a|b`c.",
            ),
            scored(
                finding(
                    "ORION-SIG-001",
                    "bidi\u{202e}.py",
                    1,
                    "ECDSA-256",
                    Some(256),
                    true,
                ),
                RiskLevel::Medium,
                "ML-DSA (FIPS 204)",
                "Safe.",
                "Fine.",
            ),
        ];
        report
    }

    fn assert_width_ok(output: &str, width: usize) {
        for line in output.lines() {
            let visible = strip_ansi(line);
            assert!(
                UnicodeWidthStr::width(visible.as_str()) <= width,
                "line exceeds {width} columns: {line:?}"
            );
        }
    }

    fn strip_ansi(text: &str) -> String {
        let mut out = String::with_capacity(text.len());
        let mut chars = text.chars();
        while let Some(character) = chars.next() {
            if character != '\u{1b}' {
                out.push(character);
                continue;
            }
            if chars.next() != Some('[') {
                continue;
            }
            for parameter in chars.by_ref() {
                if ('\u{40}'..='\u{7e}').contains(&parameter) {
                    break;
                }
            }
        }
        out
    }

    fn assert_printable(output: &str) {
        for byte in output.bytes() {
            assert!(
                byte >= 0x20 || byte == b'\n',
                "non-printable byte 0x{byte:02x} in output"
            );
        }
    }

    #[test]
    fn width_120_no_colour() {
        let report = sample_report();
        let opts = options(120);
        let rendered = render_pretty(&report, &opts);
        assert_width_ok(&rendered, 120);
        assert_printable(&rendered);
        insta::assert_snapshot!(rendered);
    }

    #[test]
    fn width_80_no_colour() {
        let report = sample_report();
        let opts = options(80);
        let rendered = render_pretty(&report, &opts);
        assert_width_ok(&rendered, 80);
        assert_printable(&rendered);
        insta::assert_snapshot!(rendered);
    }

    #[test]
    fn width_50_no_colour() {
        let report = sample_report();
        let opts = options(50);
        let rendered = render_pretty(&report, &opts);
        assert_width_ok(&rendered, 50);
        assert_printable(&rendered);
        insta::assert_snapshot!(rendered);
    }

    #[test]
    fn detail_at_width_120() {
        let report = sample_report();
        let opts = RenderOptions {
            detail: true,
            ..options(120)
        };
        let rendered = render_pretty(&report, &opts);
        assert_width_ok(&rendered, 120);
        assert_printable(&rendered);
        insta::assert_snapshot!(rendered);
    }

    #[test]
    fn colour_forced() {
        let report = sample_report();
        let opts = RenderOptions {
            colour: ColourDepth::TrueColor,
            ..options(120)
        };
        let rendered = render_pretty(&report, &opts);
        assert!(rendered.contains('\u{1b}'), "expected raw ANSI output");
        assert_width_ok(&rendered, 120);
        insta::assert_snapshot!(rendered);
    }

    #[test]
    fn ascii_mode() {
        let report = sample_report();
        let opts = RenderOptions {
            ascii: true,
            ..options(80)
        };
        let rendered = render_pretty(&report, &opts);
        assert_width_ok(&rendered, 80);
        assert_printable(&rendered);
        insta::assert_snapshot!(rendered);
    }

    #[test]
    fn hostile_names() {
        let report = hostile_report();
        let opts = options(80);
        let rendered = render_pretty(&report, &opts);
        assert_width_ok(&rendered, 80);
        assert_printable(&rendered);
        assert!(!rendered.contains('\u{1b}'), "raw escape survived");
        assert!(!rendered.contains('\u{202e}'), "raw bidi override survived");
        insta::assert_snapshot!(rendered);
    }

    #[test]
    fn zero_findings() {
        let mut report = ScanReport::new("0.1.0-test", "clean_repo");
        report.files_scanned = 9;
        report.findings = vec![
            scored(
                finding(
                    "ORION-PQC-001",
                    "src/new/pqc.py",
                    2,
                    "ML-KEM-768",
                    Some(768),
                    false,
                ),
                RiskLevel::QuantumSafe,
                "ML-KEM",
                "Already quantum-safe.",
                "No migration needed.",
            ),
            scored(
                finding(
                    "ORION-SYM-004",
                    "src/tls/aes.py",
                    4,
                    "AES-256",
                    Some(256),
                    false,
                ),
                RiskLevel::QuantumSafe,
                "AES-256",
                "Grover-safe at 256 bits.",
                "Keep AES-256.",
            ),
        ];
        let opts = options(80);
        let rendered = render_pretty(&report, &opts);
        assert_width_ok(&rendered, 80);
        assert_printable(&rendered);
        insta::assert_snapshot!(rendered);
    }

    #[test]
    fn limit_note_appears_when_truncated() {
        let report = sample_report();
        let opts = RenderOptions {
            limit: 2,
            ..options(80)
        };
        let rendered = render_pretty(&report, &opts);
        assert!(rendered.contains("2 more findings"), "missing limit note");
        assert_width_ok(&rendered, 80);
    }

    #[test]
    fn empty_report_reports_zero_safe_items() {
        let report = ScanReport::new("0.1.0-test", "empty_repo");
        let opts = options(80);
        let rendered = render_pretty(&report, &opts);
        assert!(rendered.contains("No quantum-vulnerable cryptography found."));
        assert!(rendered.contains("0 quantum-safe items seen."));
        assert_width_ok(&rendered, 80);
    }
}
