//! `orion demo`: scan the bundled, deliberately insecure sample project.
//!
//! The sample tree is embedded at build time, extracted into a temporary
//! directory that is removed on drop, scanned through the same core engine as
//! `orion scan`, and rendered with one of the legacy demo formats. The note
//! warning that the sample is insecure goes to standard error; the report is
//! the only thing written to standard output.

use std::sync::Arc;
use std::time::Instant;

use include_dir::{Dir, include_dir};
use orion_scan_core::export::{to_json, to_summary};
use orion_scan_core::model::ScanReport;
use orion_scan_core::risk::{RiskOptions, score};
use orion_scan_core::rules::RuleSet;
use orion_scan_core::scan::{ScanRequest, scan};
use orion_scan_core::walk::WalkOptions;
use orion_scan_core::{CertScanner, ManifestScanner, OrionError, RegexScanner, Scanner};

use crate::cli::{DemoArgs, DemoFormat};
use crate::commands::Failure;
use crate::exit::ExitStatus;
use crate::ui;
use crate::ui::RenderOptions;
use crate::ui::console::{self, Out};
use crate::ui::env::UiEnv;
use crate::ui::sanitize::safe_display;

/// The bundled sample project, embedded from the binary crate's assets.
static DEMO_PROJECT: Dir<'static> = include_dir!("$CARGO_MANIFEST_DIR/assets/demo_project");

/// Label shown in the report header.
const DEMO_LABEL: &str = "demo project (bundled sample)";

/// Warning written to standard error after the report.
const DEMO_NOTE: &str = "Bundled sample code — intentionally insecure, never run it.";

/// Run `orion demo` and return its exit status.
pub fn run(args: &DemoArgs, quiet: bool) -> ExitStatus {
    match execute(args, quiet) {
        Ok(status) => status,
        Err(failure) => crate::commands::finish(failure),
    }
}

fn execute(args: &DemoArgs, quiet: bool) -> Result<ExitStatus, Failure> {
    if crate::exit::interrupted() {
        return Ok(ExitStatus::Interrupted);
    }

    let temporary = tempfile::Builder::new()
        .prefix("orion-demo-")
        .tempdir()
        .map_err(|error| {
            Failure::runtime(format!("could not create a temporary directory: {error}"))
        })?;
    DEMO_PROJECT.extract(temporary.path()).map_err(|error| {
        Failure::runtime(format!("could not extract the demo project: {error}"))
    })?;

    let rules = RuleSet::embedded().map_err(|error| core_failure(&error))?;
    let scanners: Vec<Arc<dyn Scanner>> = vec![
        Arc::new(RegexScanner::new(rules.clone())),
        Arc::new(ManifestScanner::embedded().map_err(|error| core_failure(&error))?),
        Arc::new(CertScanner::new()),
    ];

    let request = ScanRequest {
        root: temporary.path().to_path_buf(),
        walk: WalkOptions::default(),
        scanners,
        ast: true,
        exclude: Vec::new(),
        progress: None,
    };

    let started = Instant::now();
    let scanned = scan(&request).map_err(|error| core_failure(&error))?;
    let duration = started.elapsed();

    let mut report = ScanReport::new(orion_scan_core::VERSION, DEMO_LABEL);
    report.files_scanned = scanned.files_scanned;
    report.findings = score(&scanned.findings, &rules, &RiskOptions::default());
    report.sort_findings();

    let env = UiEnv::from_process();
    let options = RenderOptions {
        width: console::width(),
        colour: console::colour_depth(),
        ascii: env.ascii || !cfg!(unix),
        detail: false,
        limit: args.limit,
        fail_on: None,
        hints: false,
        duration,
        rule_count: rules.len(),
    };

    let payload = render(args.format, &report, &options)?;
    if crate::exit::interrupted() {
        return Ok(ExitStatus::Interrupted);
    }

    Out::payload(&payload);
    if !quiet {
        Out::status(&safe_display(DEMO_NOTE));
    }

    Ok(ExitStatus::Ok)
}

/// Render the chosen demo payload format.
fn render(
    format: DemoFormat,
    report: &ScanReport,
    options: &RenderOptions,
) -> Result<String, Failure> {
    match format {
        DemoFormat::Pretty => Ok(ui::render_pretty(report, options)),
        DemoFormat::Json => to_json(report).map_err(|error| core_failure(&error)),
        DemoFormat::Summary => to_summary(report).map_err(|error| core_failure(&error)),
    }
}

/// Classify a core error as a runtime failure.
fn core_failure(error: &OrionError) -> Failure {
    Failure::runtime(error.to_string())
}
