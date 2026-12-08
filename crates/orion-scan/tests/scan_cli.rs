//! Process-level tests for `orion scan`.
//!
//! Every test drives the real binary against the demo fixture. Payload tests
//! parse the whole of standard output, which is what makes them prove the
//! "payload only" contract: a progress line or banner on stdout would make the
//! document unparsable.

use std::fs;
use std::path::{Path, PathBuf};
use std::process::Output;

use assert_cmd::Command;
use jsonschema::{Draft, Registry, Uri};
use serde_json::Value;

fn orion() -> Command {
    assert_cmd::cargo::cargo_bin_cmd!("orion")
}

fn repo_root() -> PathBuf {
    Path::new(env!("CARGO_MANIFEST_DIR")).join("../..")
}

fn demo_repo() -> PathBuf {
    repo_root().join("tests/fixtures/demo_repo")
}

fn demo_modern() -> PathBuf {
    demo_repo().join("modern")
}

fn scan_output(target: &Path, extra: &[&str]) -> Output {
    let mut command = orion();
    command.arg("scan").arg(target).arg("-f").arg("json");
    command.args(extra);
    command.output().expect("run orion scan")
}

fn scan_json(target: &Path) -> Value {
    let output = scan_output(target, &[]);
    assert_eq!(
        output.status.code(),
        Some(0),
        "scan failed: {}",
        text(&output.stderr)
    );
    serde_json::from_slice(&output.stdout).expect("stdout must be exactly the JSON payload")
}

fn text(bytes: &[u8]) -> String {
    String::from_utf8(bytes.to_vec()).expect("CLI output is UTF-8")
}

fn has_ansi(bytes: &[u8]) -> bool {
    bytes.contains(&0x1b)
}

/// Retriever that refuses every external fetch, keeping schema validation
/// offline even if a reference were accidentally missing from the registry.
struct NoNetwork;

impl jsonschema::Retrieve for NoNetwork {
    fn retrieve(
        &self,
        uri: &Uri<String>,
    ) -> std::result::Result<Value, Box<dyn std::error::Error + Send + Sync>> {
        Err(format!("offline validation refused to fetch {uri}").into())
    }
}

fn assert_cbom_schema_valid(cbom: &Value) {
    let schema_dir = repo_root().join("crates/orion-scan-core/schemas");
    let bom: Value = serde_json::from_slice(
        &fs::read(schema_dir.join("bom-1.6.schema.json")).expect("bom schema"),
    )
    .expect("bom schema is valid JSON");
    let jsf: Value = serde_json::from_slice(
        &fs::read(schema_dir.join("jsf-0.82.schema.json")).expect("jsf schema"),
    )
    .expect("jsf schema is valid JSON");
    let spdx: Value = serde_json::from_slice(
        &fs::read(schema_dir.join("spdx.schema.json")).expect("spdx schema"),
    )
    .expect("spdx schema is valid JSON");

    let base = "http://cyclonedx.org/schema/";
    let registry = Registry::new()
        .retriever(NoNetwork)
        .add(format!("{base}jsf-0.82.schema.json"), jsf)
        .expect("jsf registry URI is valid")
        .add(format!("{base}spdx.schema.json"), spdx)
        .expect("spdx registry URI is valid")
        .prepare()
        .expect("vendored schema references must resolve offline");

    let validator = jsonschema::options()
        .with_draft(Draft::Draft7)
        .with_registry(&registry)
        .offline()
        .should_validate_formats(true)
        .build(&bom)
        .expect("official CycloneDX 1.6 schema must compile");

    let errors: Vec<String> = validator
        .iter_errors(cbom)
        .map(|error| format!("{}: {error}", error.instance_path()))
        .collect();
    assert!(
        errors.is_empty(),
        "CBOM failed official CycloneDX 1.6 schema validation:\n{}",
        errors.join("\n")
    );
}

#[test]
fn scan_cli_json_format_writes_only_the_payload() {
    let output = scan_output(&demo_repo(), &[]);

    assert_eq!(output.status.code(), Some(0));
    let report: Value =
        serde_json::from_slice(&output.stdout).expect("stdout must be only the JSON payload");
    assert!(report["orion_version"].is_string());
    assert_eq!(report["findings"].as_array().map(Vec::len), Some(13));
    assert!(!output.stderr.is_empty(), "stderr must carry progress");
}

#[test]
fn scan_cli_cbom_format_is_valid_cyclonedx_16() {
    let output = orion()
        .args(["scan"])
        .arg(demo_repo())
        .args(["-f", "cbom"])
        .output()
        .expect("run orion scan");

    assert_eq!(output.status.code(), Some(0));
    let cbom: Value =
        serde_json::from_slice(&output.stdout).expect("stdout must be only the CBOM payload");
    assert_eq!(cbom["bomFormat"], "CycloneDX");
    assert_eq!(cbom["specVersion"], "1.6");
    assert_eq!(cbom["components"].as_array().map(Vec::len), Some(13));
    assert_cbom_schema_valid(&cbom);
}

#[test]
fn scan_cli_sarif_format_is_a_sarif_21_log() {
    let output = orion()
        .args(["scan"])
        .arg(demo_repo())
        .args(["-f", "sarif"])
        .output()
        .expect("run orion scan");

    assert_eq!(output.status.code(), Some(0));
    let sarif: Value =
        serde_json::from_slice(&output.stdout).expect("stdout must be only the SARIF payload");
    assert_eq!(sarif["version"], "2.1.0");
    assert!(sarif["runs"].is_array());
}

#[test]
fn scan_cli_markdown_format_has_no_ansi_or_progress() {
    let output = orion()
        .args(["scan"])
        .arg(demo_repo())
        .args(["-f", "markdown"])
        .output()
        .expect("run orion scan");

    assert_eq!(output.status.code(), Some(0));
    let markdown = text(&output.stdout);
    assert!(markdown.starts_with("# Orion scan report"));
    assert!(!markdown.contains('\u{1b}'), "markdown must not carry ANSI");
}

#[test]
fn scan_cli_html_and_summary_formats_are_payloads() {
    let html = orion()
        .args(["scan"])
        .arg(demo_repo())
        .args(["-f", "html"])
        .output()
        .expect("run orion scan");
    assert_eq!(html.status.code(), Some(0));
    assert!(text(&html.stdout).starts_with("<!DOCTYPE html>"));
    assert!(!has_ansi(&html.stdout));

    let summary = orion()
        .args(["scan"])
        .arg(demo_repo())
        .args(["-f", "summary"])
        .output()
        .expect("run orion scan");
    assert_eq!(summary.status.code(), Some(0));
    let summary: Value =
        serde_json::from_slice(&summary.stdout).expect("stdout must be only the summary payload");
    assert_eq!(summary["total_detections"], 13);
}

#[test]
fn scan_cli_pretty_format_renders_the_report() {
    let output = orion()
        .args(["scan"])
        .arg(demo_repo())
        .output()
        .expect("run orion scan");

    assert_eq!(output.status.code(), Some(0));
    let report = text(&output.stdout);
    assert!(report.contains("{o}rion."));
    assert!(report.contains("CRIT"));
    assert!(!has_ansi(&output.stdout), "piped output must be colourless");
}

#[test]
fn scan_cli_quiet_suppresses_progress_but_not_the_payload() {
    let output = orion()
        .args(["-q", "scan"])
        .arg(demo_repo())
        .args(["-f", "json"])
        .output()
        .expect("run orion scan");

    assert_eq!(output.status.code(), Some(0));
    assert!(serde_json::from_slice::<Value>(&output.stdout).is_ok());
    assert_eq!(text(&output.stderr), "");
}

#[test]
fn scan_cli_fail_on_high_exits_one() {
    let output = scan_output(&demo_repo(), &["--fail-on", "high"]);

    assert_eq!(output.status.code(), Some(1));
    assert!(serde_json::from_slice::<Value>(&output.stdout).is_ok());
}

#[test]
fn scan_cli_fail_on_critical_on_a_quantum_safe_target_exits_zero() {
    let output = scan_output(&demo_modern(), &["--fail-on", "critical"]);

    assert_eq!(output.status.code(), Some(0));
    let report: Value = serde_json::from_slice(&output.stdout).expect("JSON payload");
    assert!(
        report["findings"]
            .as_array()
            .expect("findings array")
            .iter()
            .all(|finding| finding["risk"]["level"] == "quantum-safe"),
        "the modern fixture must only contain quantum-safe findings"
    );
}

#[test]
fn scan_cli_missing_path_exits_two() {
    let directory = tempfile::tempdir().expect("temp dir");
    let missing = directory.path().join("does-not-exist");

    let output = scan_output(&missing, &[]);

    assert_eq!(output.status.code(), Some(2));
    assert_eq!(text(&output.stdout), "");
    assert!(text(&output.stderr).contains("path does not exist"));
}

#[test]
fn scan_cli_output_file_receives_the_payload_and_stdout_stays_empty() {
    let directory = tempfile::tempdir().expect("temp dir");
    let path = directory.path().join("report.cbom");

    let output = orion()
        .args(["scan"])
        .arg(demo_repo())
        .args(["-f", "cbom", "-o"])
        .arg(&path)
        .output()
        .expect("run orion scan");

    assert_eq!(output.status.code(), Some(0));
    assert_eq!(text(&output.stdout), "");
    assert!(text(&output.stderr).contains("wrote"));

    let cbom: Value =
        serde_json::from_slice(&fs::read(&path).expect("output file")).expect("valid CBOM JSON");
    assert_eq!(cbom["bomFormat"], "CycloneDX");
    assert_cbom_schema_valid(&cbom);
}

#[test]
fn scan_cli_disable_in_orion_toml_removes_the_rule() {
    let directory = tempfile::tempdir().expect("temp dir");
    let source = directory.path().join("app.py");
    fs::write(&source, "import hashlib\n\nhashlib.md5(b\"secret\")\n").expect("write source");

    let before = scan_json(directory.path());
    assert!(
        before["findings"]
            .as_array()
            .expect("findings array")
            .iter()
            .any(|finding| finding["finding"]["rule_id"] == "ORION-HASH-001"),
        "the fixture must trigger ORION-HASH-001 before it is disabled"
    );

    fs::write(
        directory.path().join(".orion.toml"),
        "disable = [\"ORION-HASH-001\"]\n",
    )
    .expect("write config");

    let after = scan_json(directory.path());
    assert!(
        !after["findings"]
            .as_array()
            .expect("findings array")
            .iter()
            .any(|finding| finding["finding"]["rule_id"] == "ORION-HASH-001"),
        "disabled rule must not produce findings"
    );
}

#[test]
fn scan_cli_exclude_globs_remove_paths_from_the_scan() {
    let output = orion()
        .args(["scan"])
        .arg(demo_repo())
        .args(["-f", "json", "--exclude", "modern"])
        .output()
        .expect("run orion scan");

    assert_eq!(output.status.code(), Some(0));
    let report: Value = serde_json::from_slice(&output.stdout).expect("JSON payload");
    let paths: Vec<&str> = report["findings"]
        .as_array()
        .expect("findings array")
        .iter()
        .map(|finding| finding["finding"]["path"].as_str().expect("path"))
        .collect();
    assert!(
        paths.iter().all(|path| !path.starts_with("modern/")),
        "excluded directory produced findings: {paths:?}"
    );
}

#[test]
fn scan_cli_an_unknown_config_key_exits_two_naming_the_key() {
    let directory = tempfile::tempdir().expect("temp dir");
    fs::write(directory.path().join("app.py"), "print('hello')\n").expect("write source");
    fs::write(directory.path().join(".orion.toml"), "bogus = true\n").expect("write config");

    let output = scan_output(directory.path(), &[]);

    assert_eq!(output.status.code(), Some(2));
    assert_eq!(text(&output.stdout), "");
    let stderr = text(&output.stderr);
    assert!(stderr.contains("unknown key"), "{stderr}");
    assert!(stderr.contains("bogus"), "{stderr}");
}

#[test]
fn scan_cli_no_color_is_honoured() {
    let forced = orion()
        .args(["scan"])
        .arg(demo_repo())
        .env("CLICOLOR_FORCE", "1")
        .env("TERM", "xterm")
        .env_remove("NO_COLOR")
        .output()
        .expect("run orion scan");
    assert_eq!(forced.status.code(), Some(0));
    assert!(
        has_ansi(&forced.stdout),
        "CLICOLOR_FORCE must prove the pretty renderer can colour"
    );

    let honoured = orion()
        .args(["scan"])
        .arg(demo_repo())
        .env("CLICOLOR_FORCE", "1")
        .env("NO_COLOR", "1")
        .env("TERM", "xterm")
        .output()
        .expect("run orion scan");
    assert_eq!(honoured.status.code(), Some(0));
    assert!(
        !has_ansi(&honoured.stdout),
        "NO_COLOR must disable colour even when CLICOLOR_FORCE is set"
    );
}

#[test]
fn scan_cli_source_date_epoch_makes_payloads_byte_identical() {
    let formats = ["json", "cbom", "sarif", "markdown", "html", "summary"];
    for format in formats {
        let first = orion()
            .args(["scan"])
            .arg(demo_repo())
            .args(["-f", format])
            .env("SOURCE_DATE_EPOCH", "1700000000")
            .output()
            .expect("run orion scan");
        let second = orion()
            .args(["scan"])
            .arg(demo_repo())
            .args(["-f", format])
            .env("SOURCE_DATE_EPOCH", "1700000000")
            .output()
            .expect("run orion scan");

        assert_eq!(first.status.code(), Some(0), "{format}");
        assert_eq!(second.status.code(), Some(0), "{format}");
        assert_eq!(
            first.stdout, second.stdout,
            "{format} payload must be byte-identical across runs"
        );
    }

    let cbom = orion()
        .args(["scan"])
        .arg(demo_repo())
        .args(["-f", "cbom"])
        .env("SOURCE_DATE_EPOCH", "1700000000")
        .output()
        .expect("run orion scan");
    let cbom: Value = serde_json::from_slice(&cbom.stdout).expect("CBOM payload");
    assert_eq!(cbom["metadata"]["timestamp"], "2023-11-14T22:13:20Z");
}
