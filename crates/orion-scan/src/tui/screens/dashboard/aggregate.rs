//! Pure aggregations for the summary tabs and the Mosca what-if model.
//!
//! Nothing here touches the terminal: the widgets turn these rows into styled
//! cells, the state machine uses the row builders for clamping and the
//! `Enter` jumps, and [`rescore`] is the what-if recompute. Every row is a
//! view of the same findings slice, so aggregation never changes what a
//! scan reported — it only groups it.
//!
//! Row ordering is deterministic everywhere: aggregate keys never reorder
//! findings in ways the output contract cares about (the contract pins the
//! FINDINGS table, not these summaries), and every tie falls through to a
//! plain string comparison.

use std::collections::BTreeMap;

use orion_scan_core::model::{RiskLevel, ScoredFinding};
use orion_scan_core::risk::{RiskOptions, RuleMeta, assess};
use orion_scan_core::rules::RuleSet;

use crate::ui::{RISK_ORDER, risk_rank};

use super::view::cmp_ci;

/// Highest year value either what-if slider reaches.
pub const MAX_SLIDER_YEARS: u8 = 20;
/// One `Left`/`Right` press on a what-if slider, in years.
pub const SLIDER_STEP: i8 = 1;
/// One `Shift-Left`/`Shift-Right` press on a what-if slider, in years.
pub const SLIDER_STEP_FAST: i8 = 5;

/// One slider position as an override: `0` years means "no override".
#[must_use]
const fn slider_years(value: u8) -> Option<f64> {
    if value == 0 {
        None
    } else {
        Some(value as f64) // exact: every u8 is representable in f64
    }
}

/// The what-if slider the `Left`/`Right` keys move on the Mosca tab.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum Slider {
    /// Shelf life (Y).
    #[default]
    ShelfLife,
    /// Migration time (X).
    MigrationTime,
}

impl Slider {
    /// The other slider: `Up`/`Down` toggle focus through these two.
    #[must_use]
    pub const fn toggled(self) -> Self {
        match self {
            Self::ShelfLife => Self::MigrationTime,
            Self::MigrationTime => Self::ShelfLife,
        }
    }

    /// The short label rendered before the slider bar.
    #[must_use]
    pub const fn label(self) -> &'static str {
        match self {
            Self::ShelfLife => "Y shelf life",
            Self::MigrationTime => "X migration",
        }
    }
}

/// The global Mosca what-if overrides: two integer sliders in years.
///
/// A value of `0` means "no override": the finding keeps its heuristic Y or
/// X from [`orion_scan_core::risk`], exactly like the CLI flags when they
/// are not given. The sliders map onto [`RiskOptions`], so the what-if view
/// is the same code path `orion scan --years` uses — never a parallel
/// implementation of Mosca's inequality.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub struct WhatIf {
    /// Shelf life (Y) override in years; `0` is the heuristic default.
    pub shelf_life_years: u8,
    /// Migration time (X) override in years; `0` is the heuristic default.
    pub migration_time_years: u8,
    /// The slider `Left`/`Right` move.
    pub focus: Slider,
}

impl WhatIf {
    /// The value of one slider.
    #[must_use]
    pub const fn value(self, slider: Slider) -> u8 {
        match slider {
            Slider::ShelfLife => self.shelf_life_years,
            Slider::MigrationTime => self.migration_time_years,
        }
    }

    /// Move one slider by `delta` years, clamped to `0..=MAX_SLIDER_YEARS`.
    pub fn adjust(&mut self, slider: Slider, delta: i8) {
        let next = i16::from(self.value(slider))
            .saturating_add(i16::from(delta))
            .clamp(0, i16::from(MAX_SLIDER_YEARS)) as u8;
        match slider {
            Slider::ShelfLife => self.shelf_life_years = next,
            Slider::MigrationTime => self.migration_time_years = next,
        }
    }

    /// Reset both sliders to the heuristic defaults; focus stays.
    pub fn reset(&mut self) {
        self.shelf_life_years = 0;
        self.migration_time_years = 0;
    }

    /// Whether any override is in effect.
    #[must_use]
    pub const fn is_active(self) -> bool {
        self.shelf_life_years != 0 || self.migration_time_years != 0
    }

    /// The [`RiskOptions`] these sliders map onto: `0` years means no
    /// override, exactly like the CLI flags when they are not given.
    #[must_use]
    pub const fn to_options(self) -> RiskOptions {
        RiskOptions {
            shelf_life: slider_years(self.shelf_life_years),
            migration_time: slider_years(self.migration_time_years),
        }
    }
}

/// Re-score baseline findings under `options` without a second scan.
///
/// Same length and order as the input: every finding keeps its identity and
/// recommendation, only [`ScoredFinding::risk`] changes. A finding whose
/// rule id is absent from `rules` keeps its original risk (such findings
/// cannot come from the scan worker, which scored them with this same set).
/// This is the what-if recompute and stays linear: one [`assess`] per
/// finding, no sorting, no regex, designed to run inline on every key press
/// for ten thousand findings.
#[must_use]
pub fn rescore(
    findings: &[ScoredFinding],
    rules: &RuleSet,
    options: &RiskOptions,
) -> Vec<ScoredFinding> {
    let mut rescored = findings.to_vec();
    for scored in &mut rescored {
        if let Some(rule) = rules.get(&scored.finding.rule_id) {
            scored.risk = assess(&scored.finding, &RuleMeta::from(rule), options);
        }
    }
    rescored
}

/// One line of the what-if "levels that moved" list.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct LevelChange {
    /// The finding's algorithm name (sanitised by the renderer).
    pub algorithm: String,
    /// The finding's scan-root-relative path.
    pub path: String,
    /// The finding's one-based line.
    pub line: u32,
    /// Level under the scan's original options.
    pub from: RiskLevel,
    /// Level under the what-if overrides.
    pub to: RiskLevel,
}

/// The first `limit` findings whose risk level differs between the two
/// slices, compared pairwise in scan order. Short slices simply zip short.
#[must_use]
pub fn level_changes(
    baseline: &[ScoredFinding],
    adjusted: &[ScoredFinding],
    limit: usize,
) -> Vec<LevelChange> {
    baseline
        .iter()
        .zip(adjusted)
        .filter(|(before, after)| before.risk.level != after.risk.level)
        .take(limit)
        .map(|(before, after)| LevelChange {
            algorithm: before.finding.algorithm.clone(),
            path: before.finding.path.clone(),
            line: before.finding.line,
            from: before.risk.level,
            to: after.risk.level,
        })
        .collect()
}

/// Counts per risk level in [`crate::ui::RISK_ORDER`] order.
#[must_use]
pub fn level_counts(findings: &[ScoredFinding]) -> [usize; 5] {
    let mut counts = [0usize; 5];
    for scored in findings {
        for (index, level) in RISK_ORDER.iter().enumerate() {
            if scored.risk.level == *level {
                counts[index] += 1;
                break;
            }
        }
    }
    counts
}

/// One row of the Algorithms tab: everything the scan says about one
/// algorithm name.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct AlgorithmRow<'a> {
    /// Display name (the first finding of the group in scan order).
    pub algorithm: &'a str,
    /// Family of the group's worst finding.
    pub family: &'a str,
    /// Number of findings.
    pub count: usize,
    /// The most severe level among the group.
    pub worst: RiskLevel,
    /// Whether any finding of the group is quantum-vulnerable.
    pub quantum_vulnerable: bool,
    /// NIST target recommended for the group's worst finding.
    pub nist_target: &'a str,
}

/// Group findings by algorithm name, case-insensitively.
///
/// Sorted by worst risk (descending), then count (descending), then name
/// (case-insensitive ascending): the actionable groups come first and every
/// tie falls back to the name, so the order is stable across identical
/// findings in the same input order.
#[must_use]
pub fn algorithm_rows<'a, I>(findings: I) -> Vec<AlgorithmRow<'a>>
where
    I: IntoIterator<Item = &'a ScoredFinding>,
{
    struct Group<'a> {
        first: &'a ScoredFinding,
        worst: &'a ScoredFinding,
        count: usize,
        vulnerable: bool,
    }

    let mut groups: BTreeMap<String, Group<'a>> = BTreeMap::new();
    for scored in findings {
        let group = groups
            .entry(scored.finding.algorithm.to_lowercase())
            .or_insert(Group {
                first: scored,
                worst: scored,
                count: 0,
                vulnerable: false,
            });
        group.count += 1;
        group.vulnerable |= scored.finding.quantum_vulnerable;
        if risk_rank(scored.risk.level) > risk_rank(group.worst.risk.level) {
            group.worst = scored;
        }
    }

    let mut rows: Vec<AlgorithmRow<'_>> = groups
        .values()
        .map(|group| AlgorithmRow {
            algorithm: &group.first.finding.algorithm,
            family: &group.worst.finding.family,
            count: group.count,
            worst: group.worst.risk.level,
            quantum_vulnerable: group.vulnerable,
            nist_target: &group.worst.recommendation.algorithm,
        })
        .collect();
    rows.sort_by(|left, right| {
        risk_rank(right.worst)
            .cmp(&risk_rank(left.worst))
            .then_with(|| right.count.cmp(&left.count))
            .then_with(|| cmp_ci(left.algorithm, right.algorithm))
    });
    rows
}

/// One row of the Files tab.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct FileRow<'a> {
    /// Scan-root-relative path.
    pub path: &'a str,
    /// The most severe level in the file.
    pub worst: RiskLevel,
    /// Findings in the file.
    pub count: usize,
    /// Language of the first finding of the file in scan order.
    pub language: &'a str,
}

/// Group findings by path. Sorted by count (descending) so the heat reads
/// top-down, then worst risk, then path.
#[must_use]
pub fn file_rows<'a, I>(findings: I) -> Vec<FileRow<'a>>
where
    I: IntoIterator<Item = &'a ScoredFinding>,
{
    struct Group<'a> {
        first: &'a ScoredFinding,
        worst: RiskLevel,
        count: usize,
    }

    let mut groups: BTreeMap<&'a str, Group<'a>> = BTreeMap::new();
    for scored in findings {
        let group = groups
            .entry(scored.finding.path.as_str())
            .or_insert_with(|| Group {
                first: scored,
                worst: scored.risk.level,
                count: 0,
            });
        group.count += 1;
        if risk_rank(scored.risk.level) > risk_rank(group.worst) {
            group.worst = scored.risk.level;
        }
    }

    let mut rows: Vec<FileRow<'_>> = groups
        .values()
        .map(|group| FileRow {
            path: &group.first.finding.path,
            worst: group.worst,
            count: group.count,
            language: &group.first.finding.language,
        })
        .collect();
    rows.sort_by(|left, right| {
        right
            .count
            .cmp(&left.count)
            .then_with(|| risk_rank(right.worst).cmp(&risk_rank(left.worst)))
            .then_with(|| left.path.cmp(right.path))
    });
    rows
}

/// One row of the Rules tab: loaded rule plus its activity in this scan.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct RuleRow<'a> {
    /// Stable rule id.
    pub id: &'a str,
    /// Human-readable rule name.
    pub name: &'a str,
    /// Broad algorithm family.
    pub family: &'a str,
    /// Compiled language patterns carried by the rule.
    pub patterns: usize,
    /// Embedded self-test snippets carried by the rule.
    pub tests: usize,
    /// Findings this scan attributed to the rule.
    pub hits: usize,
}

/// The loaded rules with their hit counts, sorted by rule id ascending —
/// the ids are stable, so this is the natural, deterministic order.
#[must_use]
pub fn rule_rows<'a, 'b, I>(rules: &'a RuleSet, findings: I) -> Vec<RuleRow<'a>>
where
    I: IntoIterator<Item = &'b ScoredFinding>,
{
    rule_rows_matching(rules, findings, "")
}

/// Like [`rule_rows`], but only rules whose id, name or family contains
/// `text` case-insensitively. The `/` filter uses this on the Rules tab.
#[must_use]
pub fn rule_rows_matching<'a, 'b, I>(
    rules: &'a RuleSet,
    findings: I,
    text: &str,
) -> Vec<RuleRow<'a>>
where
    I: IntoIterator<Item = &'b ScoredFinding>,
{
    let mut hits: BTreeMap<&str, usize> = BTreeMap::new();
    for scored in findings {
        *hits.entry(scored.finding.rule_id.as_str()).or_default() += 1;
    }
    let mut rows: Vec<RuleRow<'a>> = rules
        .rules()
        .iter()
        .filter(|rule| {
            text.is_empty()
                || super::view::contains_ci(&rule.id, text)
                || super::view::contains_ci(&rule.name, text)
                || super::view::contains_ci(&rule.family, text)
                || hits.get(rule.id.as_str()).copied().unwrap_or(0) > 0
        })
        .map(|rule| RuleRow {
            id: &rule.id,
            name: &rule.name,
            family: &rule.family,
            patterns: rule.patterns.len(),
            tests: rule.tests.len(),
            hits: hits.get(rule.id.as_str()).copied().unwrap_or(0),
        })
        .collect();
    rows.sort_by(|left, right| left.id.cmp(right.id));
    rows
}

#[cfg(test)]
mod tui_tabs_aggregate {
    use std::time::Instant;

    use orion_scan_core::model::{
        AssetType, Context, Finding, FindingSpec, Method, RiskLevel, ScoredFinding,
    };
    use orion_scan_core::risk::{RiskOptions, score};
    use orion_scan_core::rules::RuleSet;

    use super::{
        MAX_SLIDER_YEARS, Slider, WhatIf, algorithm_rows, file_rows, level_changes, level_counts,
        rescore, rule_rows,
    };
    use crate::tui::screens::dashboard::test_support;

    fn finding(rule_id: &str, path: &str, line: u32, algorithm: &str) -> Finding {
        Finding::new(FindingSpec {
            rule_id: rule_id.to_owned(),
            path: path.to_owned(),
            line,
            column: 1,
            matched_text: format!("{algorithm}("),
            asset_type: AssetType::Algorithm,
            algorithm: algorithm.to_owned(),
            family: "asymmetric-encryption".to_owned(),
            key_size_bits: Some(2048),
            quantum_vulnerable: true,
            classically_broken: false,
            confidence: 1.0,
            language: "python".to_owned(),
            method: Method::Regex,
            context: Context::Code,
        })
        .expect("test finding must be valid")
    }

    fn scored_set(findings: &[Finding], rules: &RuleSet) -> Vec<ScoredFinding> {
        score(findings, rules, &RiskOptions::default())
    }

    #[test]
    fn algorithm_rows_group_case_insensitively_and_sort_worst_first() {
        let findings = vec![
            test_support::scored("a.py", 1, "rsa-1024", "asym", RiskLevel::Low),
            test_support::scored("b.py", 2, "RSA-1024", "asym", RiskLevel::Critical),
            test_support::scored("c.py", 3, "RSA-1024", "asym", RiskLevel::High),
            test_support::scored("d.py", 4, "MD5", "hash", RiskLevel::Critical),
        ];
        let rows = algorithm_rows(&findings);
        assert_eq!(rows.len(), 2);
        // Both groups are critical-topped; within that the bigger count leads.
        assert_eq!(rows[0].algorithm, "rsa-1024", "display name = first seen");
        assert_eq!(rows[0].count, 3);
        assert_eq!(rows[0].worst, RiskLevel::Critical);
        assert!(rows[0].quantum_vulnerable);
        assert_eq!(rows[1].algorithm, "MD5");
        assert_eq!(rows[1].count, 1);
        assert_eq!(
            rows[1].nist_target, "ML-KEM (FIPS 203)",
            "worst finding's target"
        );

        // All-safe group: quantum_vulnerable flag follows the findings.
        let safe = vec![test_support::scored(
            "s.py",
            1,
            "ML-KEM-768",
            "pqc-kem",
            RiskLevel::QuantumSafe,
        )];
        let rows = algorithm_rows(&safe);
        assert_eq!(rows.len(), 1);
        assert!(!rows[0].quantum_vulnerable);
        assert_eq!(rows[0].worst, RiskLevel::QuantumSafe);
    }

    #[test]
    fn file_rows_sort_by_count_then_risk_then_path() {
        let findings = vec![
            test_support::scored("b/one.py", 1, "RSA-2048", "asym", RiskLevel::High),
            test_support::scored("a/two.py", 1, "RSA-2048", "asym", RiskLevel::Low),
            test_support::scored("a/two.py", 2, "RSA-2048", "asym", RiskLevel::Medium),
            test_support::scored("c/three.py", 1, "RSA-2048", "asym", RiskLevel::Critical),
        ];
        let rows = file_rows(&findings);
        let paths: Vec<&str> = rows.iter().map(|row| row.path).collect();
        assert_eq!(paths, vec!["a/two.py", "c/three.py", "b/one.py"]);
        assert_eq!(rows[0].count, 2);
        assert_eq!(rows[0].worst, RiskLevel::Medium);
        assert_eq!(rows[1].worst, RiskLevel::Critical);
    }

    #[test]
    fn rule_rows_list_the_pack_sorted_with_hits_patterns_and_tests() {
        let rules = RuleSet::embedded().expect("embedded rules");
        let findings = vec![
            test_support::scored("x.py", 1, "RSA-2048", "asym", RiskLevel::Critical),
            test_support::scored("y.py", 2, "RSA-2048", "asym", RiskLevel::Low),
        ];
        let rows = rule_rows(&rules, &findings);
        assert_eq!(rows.len(), rules.len());
        assert!(rows.windows(2).all(|pair| pair[0].id <= pair[1].id));
        let asym = rows
            .iter()
            .find(|row| row.id == "ORION-ASYM-001")
            .expect("rule");
        assert_eq!(asym.hits, 2);
        assert!(asym.patterns >= 1);
        assert!(asym.tests >= 2);
        assert_eq!(rows.iter().map(|row| row.hits).sum::<usize>(), 2);
    }

    #[test]
    fn sliders_clamp_reset_and_map_onto_risk_options() {
        let mut sliders = WhatIf::default();
        assert!(!sliders.is_active());
        assert_eq!(sliders.to_options(), RiskOptions::default());

        sliders.adjust(Slider::ShelfLife, 3);
        assert_eq!(sliders.shelf_life_years, 3);
        assert!(sliders.is_active());
        assert_eq!(
            sliders.to_options().shelf_life,
            Some(3.0),
            "0 means no override, 3 maps to Some(3.0)"
        );
        assert_eq!(sliders.to_options().migration_time, None);

        for _ in 0..50 {
            sliders.adjust(Slider::ShelfLife, 5);
        }
        assert_eq!(sliders.shelf_life_years, MAX_SLIDER_YEARS, "clamps at top");
        for _ in 0..50 {
            sliders.adjust(Slider::ShelfLife, -5);
        }
        assert_eq!(sliders.shelf_life_years, 0, "clamps at auto");

        sliders.migration_time_years = 7;
        sliders.reset();
        assert_eq!(sliders, WhatIf::default());
        assert_eq!(Slider::ShelfLife.toggled(), Slider::MigrationTime);
        assert_eq!(Slider::MigrationTime.toggled(), Slider::ShelfLife);
    }

    #[test]
    fn rescore_equals_a_direct_score_with_the_same_options() {
        let rules = RuleSet::embedded().expect("embedded rules");
        let raw: Vec<Finding> = (0..40u32)
            .map(|n| finding("ORION-ASYM-001", &format!("src/f{n}.py"), n + 1, "RSA"))
            .collect();
        let baseline = scored_set(&raw, &rules);
        let cases = [
            (
                RiskOptions {
                    shelf_life: Some(1.0),
                    migration_time: None,
                },
                "Y only",
            ),
            (
                RiskOptions {
                    shelf_life: Some(4.0),
                    migration_time: Some(9.0),
                },
                "Y and X",
            ),
            (
                RiskOptions {
                    shelf_life: None,
                    migration_time: Some(20.0),
                },
                "X only",
            ),
        ];
        for (options, label) in cases {
            let adjusted = rescore(&baseline, &rules, &options);
            let direct = score(&raw, &rules, &options);
            assert_eq!(adjusted.len(), direct.len());
            assert_eq!(adjusted, direct, "rescore diverged from score() ({label})");
        }
    }

    #[test]
    fn rescore_keeps_findings_without_rule_metadata_at_their_original_risk() {
        let rules = RuleSet::embedded().expect("embedded rules");
        let mut item = finding("ORION-ASYM-001", "ghost.py", 1, "RSA");
        item.rule_id = "ORION-NOPE-999".to_owned();
        let baseline = scored_set(std::slice::from_ref(&item), &rules);
        assert!(
            baseline.is_empty(),
            "score skips unknown rules; seed from the raw finding instead"
        );
        let seeded: Vec<ScoredFinding> = vec![test_support::scored(
            "ghost.py",
            1,
            "RSA-2048",
            "ghost",
            RiskLevel::Critical,
        )];
        let options = RiskOptions {
            shelf_life: Some(25.0),
            migration_time: None,
        };
        let adjusted = rescore(&seeded, &rules, &options);
        assert_eq!(adjusted[0].risk, seeded[0].risk);
    }

    #[test]
    fn level_counts_and_changes_describe_the_pairwise_difference() {
        let rules = RuleSet::embedded().expect("embedded rules");
        let raw = vec![
            finding("ORION-ASYM-001", "plain.py", 1, "RSA"),
            finding("ORION-ASYM-001", "auth/session.py", 2, "RSA"),
            finding("ORION-ASYM-001", "payments/card.py", 3, "RSA"),
        ];
        let baseline = scored_set(&raw, &rules);
        let options = RiskOptions {
            shelf_life: Some(25.0),
            migration_time: Some(25.0),
        };
        let adjusted = rescore(&baseline, &rules, &options);
        let before = level_counts(&baseline);
        let after = level_counts(&adjusted);
        assert_eq!(before.iter().sum::<usize>(), baseline.len());
        assert_eq!(after.iter().sum::<usize>(), adjusted.len());
        // A huge X+Y pushes every vulnerable finding over the Mosca line.
        assert!(
            adjusted
                .iter()
                .all(|scored| scored.risk.level == RiskLevel::Critical)
        );
        let changes = level_changes(&baseline, &adjusted, 10);
        assert!(
            !changes.is_empty() && changes.len() <= 3,
            "some level must have moved"
        );
        assert!(
            changes
                .iter()
                .all(|change| change.to == RiskLevel::Critical)
        );
        // A slice with nothing changed lists nothing.
        assert!(level_changes(&baseline, &baseline, 10).is_empty());
        // The limit truncates.
        assert!(level_changes(&baseline, &adjusted, 1).len() <= 1);
    }

    #[test]
    fn rescore_ten_thousand_findings_stays_fast() {
        let rules = RuleSet::embedded().expect("embedded rules");
        let raw: Vec<Finding> = (0..10_000u32)
            .map(|n| finding("ORION-ASYM-001", &format!("src/f{n}.py"), n + 1, "RSA"))
            .collect();
        let baseline = scored_set(&raw, &rules);
        let options = RiskOptions {
            shelf_life: Some(7.0),
            migration_time: None,
        };
        let start = Instant::now();
        let adjusted = rescore(&baseline, &rules, &options);
        let elapsed = start.elapsed();
        assert_eq!(adjusted.len(), 10_000);
        // Generous bound (release builds are far quicker; this pins the
        // linear-time promise on debug test runs).
        assert!(
            elapsed < std::time::Duration::from_millis(500),
            "took {elapsed:?}"
        );
    }
}
