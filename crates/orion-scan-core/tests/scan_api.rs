//! Integration tests for the public scan entry point.
//!
//! These cover determinism, parallel-pool independence, the custom-scanner
//! extension point, panic isolation and progress accounting.

use std::path::{Path, PathBuf};
use std::sync::{Arc, Mutex};

use orion_scan_core::{
    AssetType, Context, FileContext, Finding, FindingSpec, Method, Progress, RegexScanner, Result,
    ScanRequest, Scanner, SkipReason, scan,
};

fn showcase_root() -> PathBuf {
    Path::new(env!("CARGO_MANIFEST_DIR"))
        .join("../../tests/fixtures/showcase_repo")
        .canonicalize()
        .expect("showcase_repo fixture must exist")
}

fn write(path: &Path, contents: &[u8]) {
    if let Some(parent) = path.parent() {
        std::fs::create_dir_all(parent).expect("create parent directory");
    }
    std::fs::write(path, contents).expect("write fixture file");
}

fn default_request(root: &Path) -> ScanRequest {
    ScanRequest::new(root).expect("embedded rules must load")
}

fn custom_finding(ctx: &FileContext<'_>, rule_id: &str) -> Finding {
    Finding::new(FindingSpec {
        rule_id: rule_id.to_owned(),
        path: ctx.rel_path.to_owned(),
        line: 1,
        column: 1,
        matched_text: "custom-marker".to_owned(),
        asset_type: AssetType::Algorithm,
        algorithm: "CUSTOM".to_owned(),
        family: "CUSTOM".to_owned(),
        key_size_bits: None,
        quantum_vulnerable: true,
        classically_broken: false,
        confidence: 1.0,
        language: ctx.language.map_or_else(
            || "unknown".to_owned(),
            |language| language.family_key().to_owned(),
        ),
        method: Method::Regex,
        context: Context::Code,
    })
    .expect("custom finding must be valid")
}

struct MarkerScanner;

impl Scanner for MarkerScanner {
    fn id(&self) -> &'static str {
        "marker"
    }

    fn scan_file(&self, ctx: &FileContext<'_>, sink: &mut Vec<Finding>) -> Result<()> {
        sink.push(custom_finding(ctx, "ORION-TEST-901"));
        Ok(())
    }
}

struct PanickingScanner;

impl Scanner for PanickingScanner {
    fn id(&self) -> &'static str {
        "panics"
    }

    fn scan_file(&self, _ctx: &FileContext<'_>, _sink: &mut Vec<Finding>) -> Result<()> {
        panic!("intentional scanner panic");
    }
}

#[test]
fn scan_api_showcase_repo_scan_produces_findings() {
    let findings = scan(&default_request(&showcase_root())).expect("scan succeeds");

    assert!(
        findings.files_scanned > 0,
        "the fixture contains source files"
    );
    assert!(
        !findings.findings.is_empty(),
        "showcase_repo must produce findings"
    );
}

#[test]
fn scan_api_repeated_scans_are_identical() {
    let request = default_request(&showcase_root());

    let first = scan(&request).expect("first scan succeeds");
    let second = scan(&request).expect("second scan succeeds");

    assert_eq!(first, second);
}

#[test]
fn scan_api_one_thread_and_eight_threads_are_identical() {
    let request = default_request(&showcase_root());

    let one_thread = rayon::ThreadPoolBuilder::new()
        .num_threads(1)
        .build()
        .expect("1-thread pool")
        .install(|| scan(&request))
        .expect("1-thread scan succeeds");
    let eight_threads = rayon::ThreadPoolBuilder::new()
        .num_threads(8)
        .build()
        .expect("8-thread pool")
        .install(|| scan(&request))
        .expect("8-thread scan succeeds");

    assert_eq!(one_thread, eight_threads);
}

#[test]
fn scan_api_custom_scanner_contributes_a_finding() {
    let directory = tempfile::tempdir().expect("temp dir");
    write(&directory.path().join("sample.py"), b"# marker\n");

    let mut request = default_request(directory.path());
    request.scanners = vec![Arc::new(MarkerScanner)];

    let result = scan(&request).expect("scan succeeds");

    assert_eq!(result.files_scanned, 1);
    assert!(result.findings.iter().any(|finding| {
        finding.rule_id == "ORION-TEST-901" && finding.path == "sample.py" && finding.line == 1
    }));
}

#[test]
fn scan_api_panicking_scanner_is_isolated() {
    let directory = tempfile::tempdir().expect("temp dir");
    write(
        &directory.path().join("auth.py"),
        b"key = RSA.generate(1024)\n",
    );
    write(
        &directory.path().join("hasher.py"),
        b"digest = hashlib.md5(data)\n",
    );

    let mut request = default_request(directory.path());
    request.scanners = vec![
        Arc::new(RegexScanner::embedded().expect("embedded rules must load")),
        Arc::new(PanickingScanner),
    ];

    let result = scan(&request).expect("a scanner panic must not abort the scan");

    assert_eq!(result.files_scanned, 2);
    assert!(
        result
            .findings
            .iter()
            .any(|finding| finding.path == "auth.py"),
        "the healthy scanner still contributes findings for the first file"
    );
    assert!(
        result
            .findings
            .iter()
            .any(|finding| finding.path == "hasher.py"),
        "a panic on one file must not stop later files"
    );
    assert_eq!(result.skipped_failed, 2);
    assert_eq!(result.skipped_files.len(), 2);
    assert!(
        result
            .skipped_files
            .iter()
            .all(|file| file.reason == SkipReason::ScannerPanicked { scanner: "panics" }),
        "every panic is recorded with its scanner id"
    );
}

#[test]
fn scan_api_progress_total_equals_the_file_count() {
    let directory = tempfile::tempdir().expect("temp dir");
    for name in ["a.py", "b.py", "c.py"] {
        write(&directory.path().join(name), b"print('fixture')\n");
    }

    let events = Arc::new(Mutex::new(Vec::new()));
    let sink = Arc::clone(&events);

    let mut request = default_request(directory.path());
    request.progress = Some(Arc::new(move |progress: Progress| {
        sink.lock().expect("progress lock").push(progress);
    }));

    let result = scan(&request).expect("scan succeeds");

    assert_eq!(result.files_scanned, 3);
    let events = events.lock().expect("progress lock").clone();
    assert!(!events.is_empty(), "progress must be reported");
    assert!(
        events.iter().all(|event| event.total == 3),
        "every event must carry the walked file count"
    );

    let mut done: Vec<u64> = events.iter().map(|event| event.done).collect();
    done.sort_unstable();
    done.dedup();
    assert_eq!(done, vec![0, 1, 2, 3]);
}
