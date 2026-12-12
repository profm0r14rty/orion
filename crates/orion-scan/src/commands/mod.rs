//! Command implementations for the `orion` binary.

pub mod about;
pub mod demo;
pub mod doctor;
pub mod explain;
pub mod mosca;
pub mod rules;
pub mod scan;
pub mod tui;

use crate::exit::ExitStatus;
use crate::ui;

/// Maximum edit distance accepted by the "did you mean" suggestions.
pub(crate) const MAX_SUGGESTION_DISTANCE: usize = 2;

/// A command failure plus the exit status it maps to.
#[derive(Debug)]
pub(crate) struct Failure {
    /// Process exit status for this failure.
    pub(crate) status: ExitStatus,
    /// One-line, already printable diagnostic.
    pub(crate) message: String,
}

impl Failure {
    /// A usage or validation error, which exits 2.
    pub(crate) fn usage(message: impl Into<String>) -> Self {
        Self {
            status: ExitStatus::Usage,
            message: message.into(),
        }
    }

    /// A runtime or internal error, which exits 3.
    pub(crate) fn runtime(message: impl Into<String>) -> Self {
        Self {
            status: ExitStatus::Runtime,
            message: message.into(),
        }
    }
}

/// Report a [`Failure`] to standard error and return its exit status.
pub(crate) fn finish(failure: Failure) -> ExitStatus {
    let Failure { status, message } = failure;
    ui::report_error(&message);
    status
}

/// Return up to three candidate spellings within `max_distance` of `input`.
///
/// Matching is case-insensitive and ordered by ascending edit distance, then
/// by the candidate's own ordering so the suggestion list is deterministic.
pub(crate) fn suggestions(input: &str, candidates: &[String], max_distance: usize) -> Vec<String> {
    let needle = input.trim().to_lowercase();
    let mut scored: Vec<(usize, String)> = candidates
        .iter()
        .map(|candidate| {
            let distance = strsim::levenshtein(&needle, &candidate.to_lowercase());
            (distance, candidate.clone())
        })
        .filter(|(distance, _)| *distance <= max_distance)
        .collect();

    scored.sort_by(|left, right| {
        left.0
            .cmp(&right.0)
            .then_with(|| left.1.to_lowercase().cmp(&right.1.to_lowercase()))
            .then_with(|| left.1.cmp(&right.1))
    });
    scored.dedup_by(|left, right| left.1 == right.1);
    scored.truncate(3);
    scored.into_iter().map(|(_, candidate)| candidate).collect()
}
