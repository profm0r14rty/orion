//! Public scan entry point: walk a root, scan every file in parallel and
//! return deterministic findings.
//!
//! Risk assessment and migration recommendations are deliberately not applied
//! here. This stage produces raw [`Finding`] values only; later stages score
//! and export them.
//!
//! Progress events are delivered only through the optional callback. This
//! module never prints.

use std::fs;
use std::panic::{AssertUnwindSafe, catch_unwind};
use std::path::PathBuf;
use std::sync::Arc;
use std::sync::atomic::{AtomicU64, Ordering};

use globset::{GlobBuilder, GlobSet, GlobSetBuilder};
use rayon::prelude::*;

#[cfg(feature = "ast")]
use crate::ast::PythonClassifier;
use crate::certs::CertScanner;
use crate::error::{OrionError, Result};
#[cfg(feature = "ast")]
use crate::lang::Language;
use crate::manifest::ManifestScanner;
use crate::model::Finding;
use crate::scanner::{FileContext, RegexScanner, Scanner};
use crate::walk::{FileEntry, WalkOptions, walk};

/// A progress event emitted while files are scanned.
///
/// `total` is the number of files produced by the walk and `done` is the
/// number processed so far. Events may be emitted from worker threads, so
/// callbacks must be thread-safe; they must not print either.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Progress {
    /// Files processed so far, in the inclusive range `0..=total`.
    pub done: u64,
    /// Total number of files produced by the walk.
    pub total: u64,
}

/// A file that a scanner could not scan.
#[derive(Debug, Clone, PartialEq, Eq, PartialOrd, Ord)]
pub struct SkippedFile {
    /// Scan-root-relative path using forward slashes. Treat it as untrusted.
    pub rel_path: String,
    /// Why the file was skipped.
    pub reason: SkipReason,
}

/// Reason a file was skipped during the scan stage.
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord)]
pub enum SkipReason {
    /// The file could not be read after the walk.
    ReadFailed,
    /// A scanner returned an error for this file.
    ScannerFailed {
        /// Identifier returned by [`Scanner::id`].
        scanner: &'static str,
    },
    /// A scanner panicked while scanning this file. The panic was caught.
    ScannerPanicked {
        /// Identifier returned by [`Scanner::id`].
        scanner: &'static str,
    },
}

/// Inputs for [`scan`].
pub struct ScanRequest {
    /// Directory or single file to scan.
    pub root: PathBuf,
    /// Walk limits and ignore handling.
    pub walk: WalkOptions,
    /// Scanners to run on every file. Use [`builtin_scanners`] for the
    /// default set.
    pub scanners: Vec<Arc<dyn Scanner>>,
    /// Refine regex findings with source context and contextual confidence.
    ///
    /// When enabled, Python files with at least one finding are parsed with
    /// tree-sitter. The set of findings never changes; only
    /// [`Finding::context`] and [`Finding::confidence`] are adjusted.
    ///
    /// This is a no-op when the crate is built without the `ast` feature.
    pub ast: bool,
    /// Glob patterns for paths that must not be scanned.
    ///
    /// A walked file is dropped when its scan-root-relative path, or any one
    /// of its parent directory names, matches a pattern. The semantics follow
    /// the legacy ECDAT `--exclude` option: `*` also matches `/`, so `*.py`
    /// excludes Python files at any depth. An invalid pattern is reported by
    /// [`scan`] as [`crate::OrionError::InvalidInput`].
    pub exclude: Vec<String>,
    /// Optional progress callback. It is invoked once before scanning with
    /// `done == 0` and then once per walked file.
    pub progress: Option<Arc<dyn Fn(Progress) + Send + Sync>>,
}

impl ScanRequest {
    /// Build a request for `root` using the default walk options and the
    /// built-in scanners.
    ///
    /// # Errors
    ///
    /// Returns [`crate::OrionError::Rule`] when the embedded rule set fails to
    /// load.
    pub fn new(root: impl Into<PathBuf>) -> Result<Self> {
        Ok(Self {
            root: root.into(),
            walk: WalkOptions::default(),
            scanners: builtin_scanners()?,
            ast: cfg!(feature = "ast"),
            exclude: Vec::new(),
            progress: None,
        })
    }
}

/// The scanners enabled by default: the embedded regex engine, the
/// dependency-manifest library scanner and the certificate scanner.
///
/// # Errors
///
/// Returns [`crate::OrionError::Rule`] when the embedded rules or library map
/// fail to load.
pub fn builtin_scanners() -> Result<Vec<Arc<dyn Scanner>>> {
    Ok(vec![
        Arc::new(RegexScanner::embedded()?),
        Arc::new(ManifestScanner::embedded()?),
        Arc::new(CertScanner::new()),
    ])
}

/// Deterministic result of one scan.
#[derive(Debug, Clone, PartialEq)]
pub struct ScanFindings {
    /// Files that were read and handed to the scanners.
    pub files_scanned: u64,
    /// Files the walk skipped because they looked binary.
    pub skipped_binary: u64,
    /// Files the walk skipped because they exceeded the size limit.
    pub skipped_large: u64,
    /// Files the walk or scan could not read.
    pub skipped_unreadable: u64,
    /// Scanner invocations skipped because they failed or panicked.
    pub skipped_failed: u64,
    /// Per-file failures that occurred after the walk, sorted by path and
    /// reason. Walk-level skips are represented only by the counters above.
    pub skipped_files: Vec<SkippedFile>,
    /// Findings sorted by `(path, line, rule_id)`, with the stable finding id
    /// as a final deterministic tie-breaker.
    pub findings: Vec<Finding>,
}

/// Walk `request.root`, scan every file in parallel and return sorted findings.
///
/// Files are scanned with rayon's current thread pool; callers that need a
/// specific pool can run this function inside `rayon::ThreadPool::install`.
/// Paths matching [`ScanRequest::exclude`] are removed after the walk and are
/// never read or scanned. A scanner panic is caught and recorded as a
/// [`SkipReason::ScannerPanicked`] entry, never propagated to the caller.
///
/// # Errors
///
/// Returns an error only when the walk itself fails, for example when `root`
/// does not exist or is neither a file nor a directory, or when an exclude
/// pattern is not a valid glob.
pub fn scan(request: &ScanRequest) -> Result<ScanFindings> {
    let exclude = build_exclude(&request.exclude)?;
    let mut walk_report = walk(&request.root, &request.walk)?;
    if !request.exclude.is_empty() {
        walk_report
            .files
            .retain(|entry| !is_excluded(&entry.rel_path, &exclude));
    }
    let total = u64::try_from(walk_report.files.len()).unwrap_or(u64::MAX);
    let progress = request.progress.as_ref();

    if let Some(callback) = progress {
        callback(Progress { done: 0, total });
    }

    let done = AtomicU64::new(0);
    let outcomes: Vec<FileOutcome> = walk_report
        .files
        .par_iter()
        .map(|entry| {
            let outcome = scan_one_file(entry, request.scanners.as_slice(), request.ast);
            if let Some(callback) = progress {
                let done = done.fetch_add(1, Ordering::Relaxed).saturating_add(1);
                callback(Progress {
                    done: done.min(total),
                    total,
                });
            }
            outcome
        })
        .collect();

    let mut files_scanned = 0_u64;
    let mut skipped_unreadable = u64::try_from(walk_report.skipped_unreadable).unwrap_or(u64::MAX);
    let mut skipped_failed = 0_u64;
    let mut findings = Vec::new();
    let mut skipped_files = Vec::new();

    for outcome in outcomes {
        if outcome.scanned {
            files_scanned = files_scanned.saturating_add(1);
        }
        findings.extend(outcome.findings);
        for reason in outcome.skips {
            match reason {
                SkipReason::ReadFailed => {
                    skipped_unreadable = skipped_unreadable.saturating_add(1);
                }
                SkipReason::ScannerFailed { .. } | SkipReason::ScannerPanicked { .. } => {
                    skipped_failed = skipped_failed.saturating_add(1);
                }
            }
            skipped_files.push(SkippedFile {
                rel_path: outcome.rel_path.clone(),
                reason,
            });
        }
    }

    findings.sort_by(|left, right| {
        left.path
            .cmp(&right.path)
            .then_with(|| left.line.cmp(&right.line))
            .then_with(|| left.rule_id.cmp(&right.rule_id))
            .then_with(|| left.id.cmp(&right.id))
    });
    skipped_files.sort_by(|left, right| {
        left.rel_path
            .cmp(&right.rel_path)
            .then_with(|| left.reason.cmp(&right.reason))
    });

    Ok(ScanFindings {
        files_scanned,
        skipped_binary: u64::try_from(walk_report.skipped_binary).unwrap_or(u64::MAX),
        skipped_large: u64::try_from(walk_report.skipped_large).unwrap_or(u64::MAX),
        skipped_unreadable,
        skipped_failed,
        skipped_files,
        findings,
    })
}

/// Compile the exclude patterns once per scan.
fn build_exclude(patterns: &[String]) -> Result<GlobSet> {
    let mut builder = GlobSetBuilder::new();
    for pattern in patterns {
        let glob = GlobBuilder::new(pattern)
            .literal_separator(false)
            .backslash_escape(false)
            .build()
            .map_err(|error| {
                OrionError::InvalidInput(format!("invalid exclude pattern {pattern:?}: {error}"))
            })?;
        builder.add(glob);
    }
    builder
        .build()
        .map_err(|error| OrionError::InvalidInput(format!("invalid exclude patterns: {error}")))
}

/// Whether `rel_path` or any of its parent directory names matches a pattern.
fn is_excluded(rel_path: &str, exclude: &GlobSet) -> bool {
    exclude.is_match(rel_path) || rel_path.split('/').any(|part| exclude.is_match(part))
}

/// Result of processing one walked file.
struct FileOutcome {
    rel_path: String,
    /// Whether the file was read and handed to the scanners.
    scanned: bool,
    findings: Vec<Finding>,
    skips: Vec<SkipReason>,
}

fn scan_one_file(entry: &FileEntry, scanners: &[Arc<dyn Scanner>], ast: bool) -> FileOutcome {
    let Ok(bytes) = fs::read(&entry.abs_path) else {
        return FileOutcome {
            rel_path: entry.rel_path.clone(),
            scanned: false,
            findings: Vec::new(),
            skips: vec![SkipReason::ReadFailed],
        };
    };

    // Validate UTF-8 once. The walk's binary heuristic lets a text file with a
    // stray non-UTF-8 byte through; decode it lossily so it can still be
    // scanned instead of being dropped.
    let text = String::from_utf8_lossy(&bytes);
    let context = FileContext {
        rel_path: &entry.rel_path,
        abs_path: &entry.abs_path,
        language: entry.language,
        text: &text,
    };

    let mut findings = Vec::new();
    let mut skips = Vec::new();

    for scanner in scanners {
        let mut sink = Vec::new();
        let outcome = catch_unwind(AssertUnwindSafe(|| scanner.scan_file(&context, &mut sink)));
        match outcome {
            Ok(Ok(())) => findings.extend(sink),
            Ok(Err(_)) => skips.push(SkipReason::ScannerFailed {
                scanner: scanner.id(),
            }),
            Err(_) => skips.push(SkipReason::ScannerPanicked {
                scanner: scanner.id(),
            }),
        }
    }

    #[cfg(feature = "ast")]
    if ast {
        apply_ast_context(entry.language, &text, &mut findings);
    }
    #[cfg(not(feature = "ast"))]
    let _ = ast;

    FileOutcome {
        rel_path: entry.rel_path.clone(),
        scanned: true,
        findings,
        skips,
    }
}

/// Refine the context and confidence of Python findings after regex matching.
///
/// The findings themselves are never filtered, reordered or regenerated: this
/// only rewrites the two fields the AST stage owns. The file is parsed once
/// and every finding is classified against that tree.
#[cfg(feature = "ast")]
fn apply_ast_context(language: Option<Language>, source: &str, findings: &mut [Finding]) {
    if language != Some(Language::Python) || findings.is_empty() {
        return;
    }

    PythonClassifier.classify_findings(source, findings);
}
