//! Width-aware findings table.
//!
//! Three layouts share the same columns — `RISK`, `ALGORITHM`, `WHERE`,
//! `KEY`, `NIST TARGET` — and adapt to the terminal width:
//!
//! * at least 100 columns: one row per finding,
//! * 60 to 99 columns: two lines per finding,
//! * under 60 columns: one labelled block per finding.

use orion_scan_core::model::{Finding, ScoredFinding};

use super::sanitize::safe_display;
use super::{RenderOptions, badge, ellipsis, labelled, pad_right, truncate_end, truncate_middle};

const RISK_WIDTH: usize = 4;
const ALGORITHM_WIDTH: usize = 20;
const KEY_WIDTH: usize = 4;
const NIST_WIDTH: usize = 24;
const GAP_WIDTH: usize = 2;
const GAP: &str = "  ";
/// Column where the second line of a two-line row starts.
const SECOND_LINE_INDENT: usize = RISK_WIDTH + GAP_WIDTH;

/// Render the table for the already-sorted vulnerable findings.
pub fn render_table(opts: &RenderOptions, findings: &[&ScoredFinding]) -> String {
    let total = findings.len();
    let shown: Vec<&ScoredFinding> = findings
        .iter()
        .copied()
        .take(opts.limit.min(total))
        .collect();

    let mut lines: Vec<String> = if opts.width >= 100 {
        full_table(opts, &shown)
    } else if opts.width >= 60 {
        two_line_table(opts, &shown)
    } else {
        list_table(opts, &shown)
    };

    if total > opts.limit {
        lines.push(more_note(total - opts.limit, opts));
    }

    lines.join("\n")
}

fn full_table(opts: &RenderOptions, shown: &[&ScoredFinding]) -> Vec<String> {
    let where_width = opts.width.saturating_sub(
        RISK_WIDTH
            + GAP_WIDTH
            + ALGORITHM_WIDTH
            + GAP_WIDTH
            + GAP_WIDTH
            + KEY_WIDTH
            + GAP_WIDTH
            + NIST_WIDTH,
    );

    let mut lines = vec![full_header(where_width)];
    for scored in shown {
        lines.push(full_row(scored, where_width, opts));
        if opts.detail {
            lines.extend(detail_lines(scored, opts));
        }
    }
    lines
}

fn full_header(where_width: usize) -> String {
    format!(
        "{}{}{}{}{}{}{}{}{}",
        pad_right("RISK", RISK_WIDTH),
        GAP,
        pad_right("ALGORITHM", ALGORITHM_WIDTH),
        GAP,
        pad_right("WHERE", where_width),
        GAP,
        pad_right("KEY", KEY_WIDTH),
        GAP,
        "NIST TARGET",
    )
}

fn full_row(scored: &ScoredFinding, where_width: usize, opts: &RenderOptions) -> String {
    let finding = &scored.finding;
    let ellipsis = ellipsis(opts.ascii);
    let risk = badge(scored.risk.level, opts.colour);
    let algorithm = pad_right(
        &truncate_end(&safe_display(&finding.algorithm), ALGORITHM_WIDTH, ellipsis),
        ALGORITHM_WIDTH,
    );
    let where_ = pad_right(
        &truncate_middle(&location(finding), where_width, ellipsis),
        where_width,
    );
    let key = pad_right(&key_text(finding.key_size_bits), KEY_WIDTH);
    let nist = truncate_end(
        &safe_display(&scored.recommendation.algorithm),
        NIST_WIDTH,
        ellipsis,
    );
    format!("{risk}{GAP}{algorithm}{GAP}{where_}{GAP}{key}{GAP}{nist}")
}

fn two_line_table(opts: &RenderOptions, shown: &[&ScoredFinding]) -> Vec<String> {
    let where_width = opts
        .width
        .saturating_sub(RISK_WIDTH + GAP_WIDTH + ALGORITHM_WIDTH + GAP_WIDTH);
    let nist_width = opts
        .width
        .saturating_sub(SECOND_LINE_INDENT + KEY_WIDTH + GAP_WIDTH);

    let mut lines = vec![
        format!(
            "{}{}{}{}{}",
            pad_right("RISK", RISK_WIDTH),
            GAP,
            pad_right("ALGORITHM", ALGORITHM_WIDTH),
            GAP,
            "WHERE",
        ),
        format!(
            "{}{}{}{}",
            " ".repeat(SECOND_LINE_INDENT),
            pad_right("KEY", KEY_WIDTH),
            GAP,
            "NIST TARGET",
        ),
    ];
    for scored in shown {
        lines.extend(two_line_rows(scored, where_width, nist_width, opts));
        if opts.detail {
            lines.extend(detail_lines(scored, opts));
        }
    }
    lines
}

fn two_line_rows(
    scored: &ScoredFinding,
    where_width: usize,
    nist_width: usize,
    opts: &RenderOptions,
) -> Vec<String> {
    let finding = &scored.finding;
    let ellipsis = ellipsis(opts.ascii);
    let risk = badge(scored.risk.level, opts.colour);
    let algorithm = pad_right(
        &truncate_end(&safe_display(&finding.algorithm), ALGORITHM_WIDTH, ellipsis),
        ALGORITHM_WIDTH,
    );
    let where_ = truncate_middle(&location(finding), where_width, ellipsis);
    let key = pad_right(&key_text(finding.key_size_bits), KEY_WIDTH);
    let nist = truncate_end(
        &safe_display(&scored.recommendation.algorithm),
        nist_width,
        ellipsis,
    );
    vec![
        format!("{risk}{GAP}{algorithm}{GAP}{where_}"),
        format!("{}{}{}{}", " ".repeat(SECOND_LINE_INDENT), key, GAP, nist),
    ]
}

fn list_table(opts: &RenderOptions, shown: &[&ScoredFinding]) -> Vec<String> {
    let mut lines = Vec::new();
    for (index, scored) in shown.iter().enumerate() {
        if index > 0 {
            lines.push(String::new());
        }
        lines.extend(list_block(scored, opts));
    }
    lines
}

fn list_block(scored: &ScoredFinding, opts: &RenderOptions) -> Vec<String> {
    let finding = &scored.finding;
    let ellipsis = ellipsis(opts.ascii);
    let risk = badge(scored.risk.level, opts.colour);
    let algorithm_width = opts.width.saturating_sub(2 + RISK_WIDTH + GAP_WIDTH);
    let algorithm = truncate_end(&safe_display(&finding.algorithm), algorithm_width, ellipsis);
    let where_width = opts.width.saturating_sub(11);

    let mut lines = vec![format!("  {risk}{GAP}{algorithm}")];
    lines.push(labelled(
        "where:",
        &truncate_middle(&location(finding), where_width, ellipsis),
        opts.width,
    ));
    lines.push(labelled(
        "key:",
        &key_text(finding.key_size_bits),
        opts.width,
    ));
    lines.push(labelled(
        "nist:",
        &safe_display(&scored.recommendation.algorithm),
        opts.width,
    ));
    if opts.detail {
        lines.extend(detail_lines(scored, opts));
    }
    lines
}

fn detail_lines(scored: &ScoredFinding, opts: &RenderOptions) -> Vec<String> {
    vec![
        labelled(
            "reason:",
            &safe_display(&scored.recommendation.rationale),
            opts.width,
        ),
        labelled(
            "migrate:",
            &safe_display(&scored.recommendation.migration_note),
            opts.width,
        ),
    ]
}

fn more_note(hidden: usize, opts: &RenderOptions) -> String {
    format!(
        "{} {hidden} more finding{} (raise --limit to see them)",
        ellipsis(opts.ascii),
        if hidden == 1 { "" } else { "s" },
    )
}

fn location(finding: &Finding) -> String {
    format!("{}:{}", safe_display(&finding.path), finding.line)
}

fn key_text(key_size_bits: Option<u32>) -> String {
    key_size_bits.map_or_else(|| "-".to_owned(), |bits| bits.to_string())
}
