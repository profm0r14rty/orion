//! `orion scan`: walk a target, score the findings and render one payload.
//!
//! This module owns the end-to-end scan command. It resolves a local path or
//! an `https://` Git URL, applies `.orion.toml` defaults, builds the
//! [`ScanRequest`], scores the findings with Mosca's inequality and writes
//! exactly one document to standard output or to `--output`.
//!
//! Progress goes to standard error only. Payload formats never write there,
//! and `--quiet` suppresses progress entirely while leaving errors visible.

use std::fs;
use std::io::IsTerminal;
use std::path::{Path, PathBuf};
use std::sync::Arc;
use std::sync::atomic::{AtomicBool, AtomicU64, Ordering};
use std::time::{Duration, Instant};

use orion_scan_core::cbom::{CbomOptions, to_cbom};
use orion_scan_core::export::{to_html, to_json, to_markdown, to_sarif, to_summary};
use orion_scan_core::model::{Finding, RiskLevel, ScanReport};
use orion_scan_core::risk::{RiskOptions, score};
use orion_scan_core::rules::RuleSet;
use orion_scan_core::scan::{Progress, ScanRequest, scan};
use orion_scan_core::walk::{DEFAULT_MAX_FILE_SIZE, WalkOptions};
use orion_scan_core::{
    CertScanner, FileContext, ManifestScanner, OrionError, RegexScanner, Scanner, clone_repository,
};

use crate::cli::{Compat, FailOn, Format, ScanArgs};
use crate::config;
use crate::exit::ExitStatus;
use crate::ui;
use crate::ui::RenderOptions;
use crate::ui::console::{self, ColourDepth, Out};
use crate::ui::env::UiEnv;
use crate::ui::sanitize::safe_display;

/// Default file-size ceiling in MiB, derived from the walker's byte default.
const DEFAULT_MAX_FILE_SIZE_MB: u64 = DEFAULT_MAX_FILE_SIZE / (1024 * 1024);

/// Run `orion scan` and return its exit status.
///
/// Errors are printed here as one sanitised stderr line; the payload never
/// shares standard output with diagnostics.
pub fn run(args: &ScanArgs, quiet: bool) -> ExitStatus {
    match execute(args, quiet) {
        Ok(status) => status,
        Err(failure) => {
            ui::report_error(&failure.message);
            failure.status
        }
    }
}

/// A scan failure plus the exit status it maps to.
#[derive(Debug)]
pub(crate) struct Failure {
    status: ExitStatus,
    message: String,
}

impl Failure {
    pub(crate) fn usage(message: impl Into<String>) -> Self {
        Self {
            status: ExitStatus::Usage,
            message: message.into(),
        }
    }

    pub(crate) fn runtime(message: impl Into<String>) -> Self {
        Self {
            status: ExitStatus::Runtime,
            message: message.into(),
        }
    }

    /// Classify a core error into the CLI exit-code contract.
    pub(crate) fn from_core(error: &OrionError) -> Self {
        let status = match &error {
            OrionError::InvalidInput(_) => ExitStatus::Usage,
            OrionError::Io { source, .. } if source.kind() == std::io::ErrorKind::NotFound => {
                ExitStatus::Usage
            }
            _ => ExitStatus::Runtime,
        };
        Self {
            status,
            message: error.to_string(),
        }
    }

    /// The one-line, already printable message. Used by the TUI worker.
    #[cfg(feature = "tui")]
    pub(crate) fn message(&self) -> &str {
        &self.message
    }
}

/// Inputs shared by `orion scan` and the TUI before `.orion.toml` is merged.
///
/// `exclude` is the command-line value: an empty list means "use the file's
/// default", matching the CLI precedence. The remaining optional fields follow
/// the same rule.
pub(crate) struct ScanInputs {
    pub(crate) root: PathBuf,
    pub(crate) label: String,
    pub(crate) exclude: Vec<String>,
    pub(crate) max_file_size_mb: Option<u64>,
    pub(crate) shelf_life: Option<f64>,
    pub(crate) migration_years: Option<f64>,
    pub(crate) no_ast: bool,
    pub(crate) fail_on: Option<FailOn>,
    pub(crate) compat: Option<Compat>,
}

/// A prepared scan: the request plus everything later stages need.
pub(crate) struct ScanSetup {
    pub(crate) request: ScanRequest,
    pub(crate) rules: Arc<RuleSet>,
    pub(crate) risk: RiskOptions,
    pub(crate) disable: Vec<String>,
    pub(crate) fail_on: Option<FailOn>,
    pub(crate) compat: Compat,
    pub(crate) label: String,
    pub(crate) rule_count: usize,
}

/// Merge CLI options with `.orion.toml` and build the scan request.
///
/// This is the single place both the `scan` command and the TUI turn options
/// into a [`ScanRequest`], so the two paths cannot drift. The progress callback
/// is attached by the caller after this returns.
pub(crate) fn build_scan(input: ScanInputs) -> Result<ScanSetup, Failure> {
    let config = config::load(&input.root).map_err(Failure::usage)?;
    let fail_on = input.fail_on.or(config.fail_on);
    let compat = input.compat.or(config.compat).unwrap_or(Compat::Ecdat);

    let exclude = if input.exclude.is_empty() {
        config.exclude
    } else {
        input.exclude
    };
    let disable = config.disable;

    let max_file_size_mb = input
        .max_file_size_mb
        .or(config.max_file_size_mb)
        .unwrap_or(DEFAULT_MAX_FILE_SIZE_MB);
    if max_file_size_mb == 0 {
        return Err(Failure::usage("--max-file-size must be greater than zero"));
    }
    let max_file_size = max_file_size_mb
        .checked_mul(1024 * 1024)
        .ok_or_else(|| Failure::usage("--max-file-size is too large"))?;

    let shelf_life = years("--shelf-life", input.shelf_life)?;
    let migration_time = years("--migration-years", input.migration_years)?;
    let risk = RiskOptions {
        shelf_life,
        migration_time,
    };

    let rules = Arc::new(RuleSet::embedded().map_err(|error| Failure::from_core(&error))?);
    let scanners: Vec<Arc<dyn Scanner>> = vec![
        interruptible(Arc::new(RegexScanner::new((*rules).clone()))),
        interruptible(Arc::new(
            ManifestScanner::embedded().map_err(|error| Failure::from_core(&error))?,
        )),
        interruptible(Arc::new(CertScanner::new())),
    ];
    let rule_count = rules
        .rules()
        .iter()
        .filter(|rule| !disable.iter().any(|id| id == &rule.id))
        .count();

    let request = ScanRequest {
        root: input.root,
        walk: WalkOptions::default().with_max_file_size(max_file_size),
        scanners,
        ast: !input.no_ast,
        exclude,
        progress: None,
    };

    Ok(ScanSetup {
        request,
        rules,
        risk,
        disable,
        fail_on,
        compat,
        label: input.label,
        rule_count,
    })
}

fn execute(args: &ScanArgs, quiet: bool) -> Result<ExitStatus, Failure> {
    let env = UiEnv::from_process();
    let is_url = args.git_url || args.target.starts_with("https://");

    // The clone must outlive the scan because its temporary directory is
    // removed on drop, after the payload has been rendered.
    let (root, label, _clone) = if is_url {
        if crate::exit::interrupted() {
            return Ok(ExitStatus::Interrupted);
        }
        let cloned = clone_repository(&args.target).map_err(|error| Failure::from_core(&error))?;
        (
            cloned.root().to_path_buf(),
            args.target.clone(),
            Some(cloned),
        )
    } else {
        let root = PathBuf::from(&args.target);
        check_local_target(&root)?;
        (root, args.target.clone(), None)
    };

    let mut setup = build_scan(ScanInputs {
        root,
        label,
        exclude: args.exclude.clone(),
        max_file_size_mb: args.max_file_size,
        shelf_life: args.shelf_life,
        migration_years: args.migration_years,
        no_ast: args.no_ast,
        fail_on: args.fail_on,
        compat: args.compat,
    })?;

    let progress = ProgressReporter::start(quiet, args.no_progress, &setup.label);
    setup.request.progress = Some(progress.callback());

    let started = Instant::now();
    let scanned = match scan(&setup.request) {
        Ok(scanned) => scanned,
        Err(error) => {
            progress.abort();
            return Err(Failure::from_core(&error));
        }
    };
    let duration = started.elapsed();
    progress.finish(scanned.files_scanned, duration);

    // An unreadable file means the report is incomplete. Say so on standard
    // error; the payload on standard output must stay exactly the report.
    if scanned.skipped_unreadable > 0 {
        let noun = if scanned.skipped_unreadable == 1 {
            "file"
        } else {
            "files"
        };
        Out::status(&format!(
            "warning: skipped {} unreadable {noun}",
            scanned.skipped_unreadable
        ));
    }

    if crate::exit::interrupted() {
        return Ok(ExitStatus::Interrupted);
    }

    let mut findings = scanned.findings;
    if !setup.disable.is_empty() {
        findings.retain(|finding| !setup.disable.iter().any(|id| id == &finding.rule_id));
    }
    let mut scored = score(&findings, &setup.rules, &setup.risk);

    let mut report = ScanReport::new(orion_scan_core::VERSION, &setup.label);
    report.files_scanned = scanned.files_scanned;
    report.findings = std::mem::take(&mut scored);
    sort_findings(&mut report);

    let options = report_options(&ReportOptions {
        env: &env,
        terminal: Terminal {
            width: console::width(),
            colour: console::colour_depth(),
        },
        detail: args.detail,
        limit: args.limit,
        fail_on: setup.fail_on,
        hints: ui::footer::should_print_hint(
            args.format,
            std::io::stderr().is_terminal(),
            quiet,
            &env,
        ),
        duration,
        rule_count: setup.rule_count,
    });

    let payload = render(args.format, &report, &options, setup.compat)?;
    if crate::exit::interrupted() {
        return Ok(ExitStatus::Interrupted);
    }

    emit(&payload, args.output.as_deref(), quiet)?;

    if let Some(line) = ui::footer::upsell_line(&options) {
        Out::status(&line);
    }

    Ok(exit_status(&report, setup.fail_on))
}

/// The terminal facts the report options depend on, probed once by the caller.
#[derive(Debug, Clone, Copy)]
struct Terminal {
    /// Terminal width in columns.
    width: usize,
    /// Terminal colour capability.
    colour: ColourDepth,
}

/// Everything the render options are derived from.
struct ReportOptions<'a> {
    env: &'a UiEnv,
    terminal: Terminal,
    detail: bool,
    limit: usize,
    fail_on: Option<FailOn>,
    hints: bool,
    duration: Duration,
    rule_count: usize,
}

/// Build the pretty report options.
///
/// Pure: the terminal width and colour are supplied by the caller, so the glyph
/// mode is testable on every platform. `ascii` is exactly [`UiEnv::ascii`], the
/// `ORION_ASCII` flag or a non-UTF-8 locale; the host platform never downgrades
/// the glyphs on its own.
fn report_options(input: &ReportOptions<'_>) -> RenderOptions {
    RenderOptions {
        width: input.terminal.width,
        colour: input.terminal.colour,
        ascii: input.env.ascii,
        detail: input.detail,
        limit: input.limit,
        fail_on: input.fail_on,
        hints: input.hints,
        duration: input.duration,
        rule_count: input.rule_count,
    }
}

/// Confirm a local target exists, mapping a missing path to a usage error.
pub(crate) fn check_local_target(root: &Path) -> Result<(), Failure> {
    match fs::metadata(root) {
        Ok(_) => Ok(()),
        Err(error) if error.kind() == std::io::ErrorKind::NotFound => Err(Failure::usage(format!(
            "path does not exist: {}",
            root.display()
        ))),
        Err(error) => Err(Failure::runtime(format!(
            "cannot access {}: {error}",
            root.display()
        ))),
    }
}

/// Validate a years value supplied on the command line.
fn years(flag: &str, value: Option<f64>) -> Result<Option<f64>, Failure> {
    match value {
        Some(value) if !value.is_finite() || value < 0.0 => Err(Failure::usage(format!(
            "{flag} must be a finite number of years greater than or equal to zero"
        ))),
        other => Ok(other),
    }
}

/// Render the chosen payload format.
fn render(
    format: Format,
    report: &ScanReport,
    options: &RenderOptions,
    compat: Compat,
) -> Result<String, Failure> {
    match format {
        Format::Pretty => Ok(ui::render_pretty(report, options)),
        Format::Json => to_json(report).map_err(|error| Failure::from_core(&error)),
        Format::Cbom => to_cbom(
            report,
            &CbomOptions {
                compat_ecdat: compat == Compat::Ecdat,
                timestamp: None,
            },
        )
        .map_err(|error| Failure::from_core(&error)),
        Format::Sarif => to_sarif(report).map_err(|error| Failure::from_core(&error)),
        Format::Markdown => Ok(to_markdown(report)),
        Format::Html => Ok(to_html(report)),
        Format::Summary => to_summary(report).map_err(|error| Failure::from_core(&error)),
    }
}

/// Write the payload to `--output` or to standard output.
fn emit(payload: &str, output: Option<&Path>, quiet: bool) -> Result<(), Failure> {
    if let Some(path) = output {
        fs::write(path, payload).map_err(|error| {
            Failure::runtime(format!("could not write {}: {error}", path.display()))
        })?;
        if !quiet {
            Out::status(&format!(
                "wrote {}",
                safe_display(&path.display().to_string())
            ));
        }
    } else {
        Out::payload(payload);
    }
    Ok(())
}

/// Sorted deterministically by `(path, line, rule id, finding id)`.
fn sort_findings(report: &mut ScanReport) {
    report.findings.sort_by(|left, right| {
        left.finding
            .path
            .cmp(&right.finding.path)
            .then_with(|| left.finding.line.cmp(&right.finding.line))
            .then_with(|| left.finding.rule_id.cmp(&right.finding.rule_id))
            .then_with(|| left.finding.id.cmp(&right.finding.id))
    });
}

/// Apply the `--fail-on` threshold. Quantum-safe findings never count.
fn exit_status(report: &ScanReport, fail_on: Option<FailOn>) -> ExitStatus {
    let Some(fail_on) = fail_on else {
        return ExitStatus::Ok;
    };
    let threshold = fail_on_rank(fail_on);
    let failed = report.findings.iter().any(|scored| {
        scored.risk.level != RiskLevel::QuantumSafe && ui::risk_rank(scored.risk.level) >= threshold
    });

    if failed {
        ExitStatus::Findings
    } else {
        ExitStatus::Ok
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

/// Wrap every built-in scanner so Ctrl-C stops new files promptly.
///
/// The core scan driver has no cancellation channel; it calls each scanner for
/// every walked file. This wrapper checks the cooperative Ctrl-C flag before
/// doing any per-file work, so an interrupted scan finishes the files already
/// in flight and skips the rest instead of running the whole tree. The command
/// then returns [`ExitStatus::Interrupted`] without writing a payload.
fn interruptible(scanner: Arc<dyn Scanner>) -> Arc<dyn Scanner> {
    Arc::new(InterruptibleScanner { inner: scanner })
}

struct InterruptibleScanner {
    inner: Arc<dyn Scanner>,
}

impl Scanner for InterruptibleScanner {
    fn id(&self) -> &'static str {
        self.inner.id()
    }

    fn scan_file(
        &self,
        context: &FileContext<'_>,
        sink: &mut Vec<Finding>,
    ) -> orion_scan_core::Result<()> {
        if crate::exit::interrupted() {
            return Ok(());
        }
        self.inner.scan_file(context, sink)
    }
}

/// Standard-error progress reporting.
///
/// A non-interactive stderr receives one start line and one summary line. On a
/// terminal the summary replaces a transient spinner. Nothing is written when
/// progress is disabled (`--quiet` or `--no-progress`).
struct ProgressReporter {
    done: Arc<AtomicU64>,
    total: Arc<AtomicU64>,
    stop: Option<Arc<AtomicBool>>,
    handle: Option<std::thread::JoinHandle<()>>,
    show: bool,
    tty: bool,
}

impl ProgressReporter {
    fn start(quiet: bool, no_progress: bool, label: &str) -> Self {
        let show = !quiet && !no_progress;
        let tty = std::io::stderr().is_terminal();
        let done = Arc::new(AtomicU64::new(0));
        let total = Arc::new(AtomicU64::new(0));

        let mut reporter = Self {
            done,
            total,
            stop: None,
            handle: None,
            show,
            tty,
        };

        if !show {
            return reporter;
        }

        if tty {
            reporter.start_spinner();
        } else {
            Out::status(&format!("scanning {}", safe_display(label)));
        }

        reporter
    }

    fn start_spinner(&mut self) {
        let stop = Arc::new(AtomicBool::new(false));
        let stop_thread = Arc::clone(&stop);
        let done = Arc::clone(&self.done);
        let total = Arc::clone(&self.total);

        self.handle = Some(std::thread::spawn(move || {
            const FRAMES: [char; 4] = ['|', '/', '-', '\\'];
            let mut frame = 0usize;
            while !stop_thread.load(Ordering::Relaxed) {
                let done = done.load(Ordering::Relaxed);
                let total = total.load(Ordering::Relaxed);
                let text = if total == 0 {
                    format!("\r{} scanning", FRAMES[frame % FRAMES.len()])
                } else {
                    format!("\r{} {done}/{total} files", FRAMES[frame % FRAMES.len()])
                };
                Out::progress(&text);
                frame += 1;
                std::thread::sleep(Duration::from_millis(100));
            }
            Out::progress("\r");
        }));
        self.stop = Some(stop);
    }

    /// A callback for [`ScanRequest::progress`].
    fn callback(&self) -> Arc<dyn Fn(Progress) + Send + Sync> {
        let done = Arc::clone(&self.done);
        let total = Arc::clone(&self.total);
        Arc::new(move |progress: Progress| {
            total.store(progress.total, Ordering::Relaxed);
            done.store(progress.done, Ordering::Relaxed);
        })
    }

    /// Stop the spinner and print the final progress line.
    fn finish(mut self, files: u64, elapsed: Duration) {
        self.stop_thread();
        if self.show {
            if self.tty {
                Out::progress(&format!("\r{}\r", " ".repeat(60)));
            }
            Out::status(&format!(
                "scanned {files} files in {:.2}s",
                elapsed.as_secs_f64()
            ));
        }
    }

    /// Stop the spinner without claiming the scan completed.
    fn abort(mut self) {
        self.stop_thread();
        if self.tty {
            Out::progress(&format!("\r{}\r", " ".repeat(60)));
        }
    }

    fn stop_thread(&mut self) {
        if let Some(stop) = self.stop.take() {
            stop.store(true, Ordering::Relaxed);
        }
        if let Some(handle) = self.handle.take() {
            let _ = handle.join();
        }
    }
}

#[cfg(test)]
mod tests {
    use super::{ReportOptions, Terminal, fail_on_rank, report_options, years};
    use crate::cli::FailOn;
    use crate::ui::RenderOptions;
    use crate::ui::console::ColourDepth;
    use crate::ui::env::{ENV_ASCII, UiEnv};
    use std::time::Duration;

    /// A `UiEnv` read from a fixed table, never the real process environment.
    fn env_from(flags: &[(&str, &str)]) -> UiEnv {
        UiEnv::from_lookup(|name| {
            flags
                .iter()
                .find(|(key, _)| *key == name)
                .map(|(_, value)| (*value).to_owned())
        })
    }

    fn options_for(env: &UiEnv) -> RenderOptions {
        report_options(&ReportOptions {
            env,
            terminal: Terminal {
                width: 100,
                colour: ColourDepth::None,
            },
            detail: false,
            limit: 15,
            fail_on: None,
            hints: false,
            duration: Duration::ZERO,
            rule_count: 10,
        })
    }

    /// The report glyph mode follows the environment and nothing else: the
    /// same assertions hold on Unix and Windows.
    #[test]
    fn env_flags_drive_the_report_glyph_mode() {
        let cases = [
            ("flag off", vec![("LC_ALL", "en_US.UTF-8")], false),
            (
                "flag on",
                vec![(ENV_ASCII, "1"), ("LC_ALL", "en_US.UTF-8")],
                true,
            ),
            (
                "non-UTF-8 locale",
                vec![("LC_ALL", "en_US.ISO-8859-1")],
                true,
            ),
        ];
        for (name, flags, expected) in cases {
            let env = env_from(&flags);
            assert_eq!(env.ascii, expected, "{name}: environment parsing");
            assert_eq!(
                options_for(&env).ascii,
                env.ascii,
                "{name}: the report must mirror the environment glyph mode"
            );
        }
    }

    #[test]
    fn fail_on_ranks_order_the_thresholds() {
        assert_eq!(fail_on_rank(FailOn::Critical), 4);
        assert_eq!(fail_on_rank(FailOn::High), 3);
        assert_eq!(fail_on_rank(FailOn::Medium), 2);
        assert_eq!(fail_on_rank(FailOn::Low), 1);
    }

    #[test]
    fn invalid_years_are_rejected() {
        for value in [-1.0, f64::NAN, f64::INFINITY] {
            assert!(years("--shelf-life", Some(value)).is_err(), "{value}");
        }
        assert_eq!(years("--shelf-life", Some(0.0)).ok(), Some(Some(0.0)));
        assert_eq!(years("--shelf-life", None).ok(), Some(None));
    }
}
