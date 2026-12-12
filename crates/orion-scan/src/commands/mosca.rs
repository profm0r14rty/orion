//! `orion mosca`: Mosca's-inequality calculator.
//!
//! Given a data lifetime (Y), a migration time (X) and a quantum threat horizon
//! (Z), this prints the urgency ratio `(X + Y) / Z`, the level from the risk
//! engine's own classifier, and whether Mosca's inequality `X + Y > Z` is
//! violated. It reuses [`orion_scan_core::risk::classify_urgency`] so the
//! thresholds never drift from the scanner.

use orion_scan_core::model::RiskLevel;
use orion_scan_core::risk::classify_urgency;

use crate::cli::MoscaArgs;
use crate::commands::Failure;
use crate::exit::ExitStatus;
use crate::ui::console::Out;

/// Run `orion mosca` and return its exit status.
pub fn run(args: &MoscaArgs) -> ExitStatus {
    match execute(args) {
        Ok(status) => status,
        Err(failure) => crate::commands::finish(failure),
    }
}

fn execute(args: &MoscaArgs) -> Result<ExitStatus, Failure> {
    let shelf_life = required(args.shelf_life, "data lifetime", "-x/--shelf-life")?;
    let migration = required(args.migration, "migration time", "-y/--migration")?;
    let horizon = required(args.horizon, "quantum horizon", "-z/--horizon")?;

    if !shelf_life.is_finite() || shelf_life < 0.0 {
        return Err(Failure::usage(
            "data lifetime (Y) must be a finite number of years greater than or equal to zero",
        ));
    }
    if !migration.is_finite() || migration < 0.0 {
        return Err(Failure::usage(
            "migration time (X) must be a finite number of years greater than or equal to zero",
        ));
    }
    if !horizon.is_finite() || horizon <= 0.0 {
        return Err(Failure::usage(
            "quantum horizon (Z) must be a finite number of years greater than zero",
        ));
    }

    let total = migration + shelf_life;
    let urgency = total / horizon;
    let level = classify_urgency(urgency);
    let violated = total > horizon;

    let mut out = String::new();
    out.push_str(&format!(
        "shelf life (Y):      {} years\n",
        fmt_years(shelf_life)
    ));
    out.push_str(&format!(
        "migration (X):       {} years\n",
        fmt_years(migration)
    ));
    out.push_str(&format!(
        "threat horizon (Z):  {} years\n",
        fmt_years(horizon)
    ));
    out.push('\n');
    out.push_str(&format!(
        "X + Y = {} vs Z = {}\n",
        fmt_years(total),
        fmt_years(horizon)
    ));
    out.push_str(&format!("urgency ratio: {urgency:.2}\n"));
    out.push_str(&format!("level: {}\n", level_name(level)));
    if violated {
        out.push_str(&format!(
            "Mosca violated: yes (exposed for {} years)\n",
            fmt_years(total - horizon)
        ));
    } else {
        out.push_str(&format!(
            "Mosca violated: no (safety margin {} years)\n",
            fmt_years(horizon - total)
        ));
    }

    Out::payload(&out);
    Ok(ExitStatus::Ok)
}

/// Resolve a required numeric flag, mirroring the legacy usage errors.
fn required(value: Option<f64>, label: &str, flag: &str) -> Result<f64, Failure> {
    value
        .ok_or_else(|| Failure::usage(format!("{label} ({flag}) is required and must be a number")))
}

/// Format a year value without a trailing `.0` for whole numbers.
fn fmt_years(value: f64) -> String {
    if value.fract() == 0.0 {
        format!("{value:.0}")
    } else {
        format!("{value}")
    }
}

/// Lowercase name for a risk level in the Mosca report.
fn level_name(level: RiskLevel) -> &'static str {
    match level {
        RiskLevel::Critical => "critical",
        RiskLevel::High => "high",
        RiskLevel::Medium => "medium",
        RiskLevel::Low => "low",
        RiskLevel::QuantumSafe => "quantum-safe",
    }
}
