//! The background scan worker for `orion tui`.
//!
//! [`start_scan`] spawns one thread that resolves the target (including the
//! embedded demo project and `https://` clones), builds the same request the
//! CLI uses, scans, scores and reports through the event channel. Progress is
//! throttled to one event per [`PROGRESS_INTERVAL`] and always ends with one
//! event carrying the final counts.
//!
//! Cancellation deliberately reuses [`crate::exit::request_interrupt`], the
//! same cooperative flag the Ctrl-C handler sets. The interruptible scanners
//! installed by [`crate::commands::scan::build_scan`] then stop reading new
//! files, exactly like `orion scan`.

use std::path::PathBuf;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::mpsc::SyncSender;
use std::sync::{Arc, Mutex};
use std::thread::{self, JoinHandle};
use std::time::{Duration, Instant};

use include_dir::{Dir, include_dir};
use orion_scan_core::model::ScanReport;
use orion_scan_core::risk::score;
use orion_scan_core::rules::RuleSet;
use orion_scan_core::scan::{Progress, scan};
use orion_scan_core::{OrionError, clone_repository};

use crate::commands::scan::{ScanInputs, build_scan, check_local_target};
use crate::tui::event::AppEvent;

/// The bundled sample project, embedded from the binary crate's assets.
static DEMO_PROJECT: Dir<'static> = include_dir!("$CARGO_MANIFEST_DIR/assets/demo_project");

/// Label shown for the bundled demo project.
const DEMO_LABEL: &str = "demo project (bundled sample)";

/// Minimum spacing between intermediate progress events.
const PROGRESS_INTERVAL: Duration = Duration::from_millis(50);

/// What the TUI asks the worker to scan.
#[derive(Debug, Clone)]
pub struct ScanOptions {
    /// Directory to scan, or an `https://` Git repository URL.
    pub target: String,
    /// Scan the bundled demo project instead of `target`.
    pub demo: bool,
}

/// Per-scan counters that the dashboard will show in a later phase.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub struct SkipCounts {
    /// Files the walk skipped because they looked binary.
    pub binary: u64,
    /// Files the walk skipped because they exceeded the size limit.
    pub large: u64,
    /// Files the walk or scan could not read.
    pub unreadable: u64,
    /// Scanner invocations skipped because they failed or panicked.
    pub failed: u64,
}

/// A completed scan: everything the dashboard needs.
#[derive(Debug)]
pub struct Outcome {
    /// Scored findings, sorted deterministically.
    pub report: ScanReport,
    /// The rules that produced the scan, for the Rules tab.
    pub rules: Arc<RuleSet>,
    /// The merged `.orion.toml`/CLI CBOM compatibility setting.
    pub compat: crate::cli::Compat,
    /// The directory that was scanned.
    pub root: PathBuf,
    /// Wall-clock scan duration.
    pub duration: Duration,
    /// Files skipped for each reason.
    pub skipped: SkipCounts,
    /// Human-readable target label.
    pub label: String,
    // The demo extraction and any clone live here so the worker can hand a
    // self-contained outcome to the UI; dropping it removes the temp tree.
    _demo: Option<tempfile::TempDir>,
    _clone: Option<orion_scan_core::ClonedRepo>,
}

impl Outcome {
    /// Number of findings in the scored report.
    #[must_use]
    pub fn finding_count(&self) -> usize {
        self.report.findings.len()
    }
}

/// Owns the scan thread and its cooperative-cancel state.
pub struct RunnerHandle {
    thread: Option<JoinHandle<()>>,
    finished: Arc<AtomicBool>,
}

impl RunnerHandle {
    /// Ask the worker to stop, using the process-wide Ctrl-C flag.
    pub fn cancel(&self) {
        crate::exit::request_interrupt();
    }

    /// Whether the worker has already reported its terminal event.
    #[must_use]
    pub fn is_finished(&self) -> bool {
        self.finished.load(Ordering::SeqCst)
    }

    /// Wait for the worker thread to exit.
    pub fn join(mut self) {
        self.join_inner();
    }

    fn join_inner(&mut self) {
        if let Some(handle) = self.thread.take() {
            let _ = handle.join();
        }
    }
}

impl Drop for RunnerHandle {
    fn drop(&mut self) {
        // Cancelling an already-finished scan would set the process-wide
        // interrupt flag and make a successful TUI session exit 130.
        if !self.is_finished() {
            self.cancel();
        }
        self.join_inner();
    }
}

/// Start a scan on a worker thread.
#[must_use]
pub fn start_scan(options: ScanOptions, tx: SyncSender<AppEvent>) -> RunnerHandle {
    let finished = Arc::new(AtomicBool::new(false));
    let thread_finished = Arc::clone(&finished);

    let thread = thread::Builder::new()
        .name("orion-tui-scan".to_string())
        .spawn(move || run(&options, &tx, &thread_finished))
        .ok();

    RunnerHandle { thread, finished }
}

/// Worker body: report exactly one terminal event unless cancelled.
fn run(options: &ScanOptions, tx: &SyncSender<AppEvent>, finished: &AtomicBool) {
    let outcome = execute(options, tx);
    finished.store(true, Ordering::SeqCst);

    match outcome {
        Ok(Some(outcome)) => {
            let _ = tx.send(AppEvent::ScanDone(Box::new(outcome)));
        }
        // A cancelled scan never reports completion.
        Ok(None) => {}
        Err(message) => {
            let _ = tx.send(AppEvent::ScanFailed(message));
        }
    }
}

fn execute(options: &ScanOptions, tx: &SyncSender<AppEvent>) -> Result<Option<Outcome>, String> {
    if crate::exit::interrupted() {
        return Ok(None);
    }

    let (root, label, demo_dir, cloned) = resolve_target(options)?;
    let mut setup = build_scan(ScanInputs {
        root,
        label: label.clone(),
        exclude: Vec::new(),
        max_file_size_mb: None,
        shelf_life: None,
        migration_years: None,
        no_ast: false,
        fail_on: None,
        compat: None,
    })
    .map_err(|failure| failure.message().to_owned())?;
    setup.request.progress = Some(progress_callback(tx.clone()));

    let started = Instant::now();
    let scanned = match scan(&setup.request) {
        Ok(scanned) => scanned,
        Err(_) if crate::exit::interrupted() => return Ok(None),
        Err(error) => return Err(error.to_string()),
    };
    let duration = started.elapsed();

    if crate::exit::interrupted() {
        return Ok(None);
    }

    let skipped = SkipCounts {
        binary: scanned.skipped_binary,
        large: scanned.skipped_large,
        unreadable: scanned.skipped_unreadable,
        failed: scanned.skipped_failed,
    };

    let mut findings = scanned.findings;
    if !setup.disable.is_empty() {
        findings.retain(|finding| !setup.disable.iter().any(|id| id == &finding.rule_id));
    }

    let mut report = ScanReport::new(orion_scan_core::VERSION, &label);
    report.files_scanned = scanned.files_scanned;
    report.findings = score(&findings, &setup.rules, &setup.risk);
    report.sort_findings();

    Ok(Some(Outcome {
        report,
        rules: setup.rules,
        compat: setup.compat,
        root: setup.request.root.clone(),
        duration,
        skipped,
        label,
        _demo: demo_dir,
        _clone: cloned,
    }))
}

/// Resolve the scan root and label, keeping any temporary owner alive.
fn resolve_target(
    options: &ScanOptions,
) -> Result<
    (
        PathBuf,
        String,
        Option<tempfile::TempDir>,
        Option<orion_scan_core::ClonedRepo>,
    ),
    String,
> {
    if options.demo {
        let temporary = tempfile::Builder::new()
            .prefix("orion-tui-demo-")
            .tempdir()
            .map_err(|error| format!("could not create a temporary directory: {error}"))?;
        DEMO_PROJECT
            .extract(temporary.path())
            .map_err(|error| format!("could not extract the demo project: {error}"))?;
        return Ok((
            temporary.path().to_path_buf(),
            DEMO_LABEL.to_owned(),
            Some(temporary),
            None,
        ));
    }

    if options.target.starts_with("https://") {
        let cloned = clone_repository(&options.target).map_err(|error| core_message(&error))?;
        return Ok((
            cloned.root().to_path_buf(),
            options.target.clone(),
            None,
            Some(cloned),
        ));
    }

    let root = PathBuf::from(&options.target);
    check_local_target(&root).map_err(|failure| failure.message().to_owned())?;
    Ok((root, options.target.clone(), None, None))
}

fn core_message(error: &OrionError) -> String {
    error.to_string()
}

/// Build the throttled progress callback for one scan.
fn progress_callback(tx: SyncSender<AppEvent>) -> Arc<dyn Fn(Progress) + Send + Sync> {
    let last = Arc::new(Mutex::new(None::<Instant>));

    Arc::new(move |progress: Progress| {
        let final_event = progress.done >= progress.total;
        let due = final_event || {
            let mut sent = last
                .lock()
                .unwrap_or_else(std::sync::PoisonError::into_inner);
            let now = Instant::now();
            let due = match *sent {
                Some(previous) => now.duration_since(previous) >= PROGRESS_INTERVAL,
                None => true,
            };
            if due {
                *sent = Some(now);
            }
            due
        };

        if !due {
            return;
        }

        let event = AppEvent::ScanProgress {
            done: progress.done,
            total: progress.total,
        };
        if final_event {
            // The final event is the one the UI uses to settle the gauge, so
            // it must not be dropped by a momentarily full queue.
            let _ = tx.send(event);
        } else {
            let _ = tx.try_send(event);
        }
    })
}

#[cfg(test)]
pub(crate) fn outcome_for_test(report: ScanReport) -> Outcome {
    Outcome {
        report,
        rules: Arc::new(RuleSet::embedded().expect("embedded rules must load in tests")),
        compat: crate::cli::Compat::Ecdat,
        root: PathBuf::from("."),
        duration: Duration::ZERO,
        skipped: SkipCounts::default(),
        label: "test".to_owned(),
        _demo: None,
        _clone: None,
    }
}

#[cfg(test)]
mod tui_runner {
    use std::fs;
    use std::sync::Mutex;
    use std::sync::mpsc::{self, Receiver, TryRecvError};
    use std::time::Duration;

    use super::{AppEvent, ScanOptions, start_scan};

    /// Cancellation is process-wide, so the two runner tests must not overlap
    /// when the `cargo test` fallback runs them in one process.
    static TEST_LOCK: Mutex<()> = Mutex::new(());

    fn repo_root() -> std::path::PathBuf {
        std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("../..")
    }

    fn demo_repo() -> String {
        repo_root()
            .join("tests/fixtures/demo_repo")
            .display()
            .to_string()
    }

    fn lock() -> std::sync::MutexGuard<'static, ()> {
        TEST_LOCK
            .lock()
            .unwrap_or_else(std::sync::PoisonError::into_inner)
    }

    fn drain(rx: &Receiver<AppEvent>) -> (bool, bool, Option<Box<super::Outcome>>) {
        let mut progress = false;
        let mut failed = false;
        let mut done = None;
        loop {
            match rx.try_recv() {
                Ok(AppEvent::ScanProgress { .. }) => progress = true,
                Ok(AppEvent::ScanDone(outcome)) => done = Some(outcome),
                Ok(AppEvent::ScanFailed(_)) => failed = true,
                Ok(_) => {}
                Err(TryRecvError::Empty | TryRecvError::Disconnected) => {
                    return (progress, failed, done);
                }
            }
        }
    }

    #[test]
    fn tui_runner_reports_progress_then_done_with_findings() {
        let _guard = lock();
        crate::exit::reset_interrupt();

        let (tx, rx) = mpsc::sync_channel(1024);
        let handle = start_scan(
            ScanOptions {
                target: demo_repo(),
                demo: false,
            },
            tx,
        );

        let mut saw_progress = false;
        let outcome = loop {
            match rx.recv_timeout(Duration::from_secs(30)) {
                Ok(AppEvent::ScanProgress { .. }) => saw_progress = true,
                Ok(AppEvent::ScanDone(outcome)) => break outcome,
                Ok(AppEvent::ScanFailed(message)) => panic!("scan failed: {message}"),
                Ok(_) => {}
                Err(error) => panic!("runner stopped before ScanDone: {error}"),
            }
        };
        drop(handle);

        assert!(
            saw_progress,
            "the runner must emit at least one progress event"
        );
        assert!(
            outcome.finding_count() > 0,
            "the demo fixture must produce findings"
        );
        crate::exit::reset_interrupt();
    }

    #[test]
    fn tui_runner_cancel_before_completion_joins_without_done() {
        let _guard = lock();
        crate::exit::reset_interrupt();

        let directory = tempfile::tempdir().expect("temp dir");
        let payload = "RSA.generate(1024)\n".repeat(200);
        for index in 0..500 {
            fs::write(directory.path().join(format!("f{index:04}.py")), &payload)
                .expect("write generated source");
        }

        let (tx, rx) = mpsc::sync_channel(1024);
        let handle = start_scan(
            ScanOptions {
                target: directory.path().display().to_string(),
                demo: false,
            },
            tx,
        );
        handle.cancel();
        drop(handle);

        let (_, failed, done) = drain(&rx);
        assert!(!failed, "cancellation must not report a failure");
        assert!(done.is_none(), "a cancelled scan must not report ScanDone");
        crate::exit::reset_interrupt();
    }
}
