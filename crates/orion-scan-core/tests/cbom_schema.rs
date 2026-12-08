//! CycloneDX 1.6 schema validation and contract tests for [`to_cbom`].
//!
//! Every fixture is scanned and exported with legacy compat on and off, then
//! validated against the vendored official CycloneDX 1.6 schema. The schema's
//! `jsf-0.82` and `spdx` references are resolved from the local vendored
//! copies; the retriever refuses every network fetch so validation is fully
//! offline.

use std::collections::{BTreeMap, BTreeSet};
use std::fs;
use std::path::{Path, PathBuf};
use std::process::Command;

use jsonschema::{Draft, Registry, Uri};
use orion_scan_core::cbom::{CbomOptions, to_cbom};
use orion_scan_core::model::{ScanReport, ScoredFinding};
use orion_scan_core::risk::{RiskOptions, score};
use orion_scan_core::rules::RuleSet;
use orion_scan_core::scan::{ScanRequest, scan};
use serde_json::Value;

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

fn repo_root() -> PathBuf {
    Path::new(env!("CARGO_MANIFEST_DIR")).join("../..")
}

fn fixture_root(name: &str) -> PathBuf {
    repo_root().join("tests/fixtures").join(name)
}

fn fixture_names() -> Vec<String> {
    let root = repo_root().join("tests/fixtures");
    let mut names: Vec<String> = fs::read_dir(&root)
        .unwrap_or_else(|error| panic!("cannot list {}: {error}", root.display()))
        .filter_map(|entry| {
            let entry = entry.ok()?;
            entry
                .file_type()
                .ok()?
                .is_dir()
                .then(|| entry.file_name().to_string_lossy().into_owned())
        })
        .collect();
    names.sort();
    names
}

fn report_for(name: &str) -> ScanReport {
    let mut request = ScanRequest::new(fixture_root(name)).unwrap_or_else(|error| {
        panic!("cannot build scan request for {name}: {error}");
    });
    request.ast = false;
    let findings = scan(&request).unwrap_or_else(|error| panic!("cannot scan {name}: {error}"));

    let rules = RuleSet::embedded().expect("embedded rules must load");
    let scored: Vec<ScoredFinding> = score(&findings.findings, &rules, &RiskOptions::default());

    let mut report = ScanReport::new(orion_scan_core::VERSION, name);
    report.files_scanned = findings.files_scanned;
    report.findings = scored;
    report
}

/// Build the official schema validator with both external references resolved
/// from the vendored files.
fn validator() -> jsonschema::Validator {
    let schema_dir = Path::new(env!("CARGO_MANIFEST_DIR")).join("schemas");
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

    assert_eq!(
        bom["$id"],
        "http://cyclonedx.org/schema/bom-1.6.schema.json"
    );
    assert_eq!(bom["$schema"], "http://json-schema.org/draft-07/schema#");

    let base = "http://cyclonedx.org/schema/";
    let registry = Registry::new()
        .retriever(NoNetwork)
        .add(format!("{base}jsf-0.82.schema.json"), jsf)
        .expect("jsf registry URI is valid")
        .add(format!("{base}spdx.schema.json"), spdx)
        .expect("spdx registry URI is valid")
        .prepare()
        .expect("vendored schema references must resolve offline");

    jsonschema::options()
        .with_draft(Draft::Draft7)
        .with_registry(&registry)
        .offline()
        .should_validate_formats(true)
        .build(&bom)
        .expect("official CycloneDX 1.6 schema must compile")
}

fn assert_schema_valid(cbom: &Value) {
    let validator = validator();
    let errors: Vec<String> = validator
        .iter_errors(cbom)
        .map(|error| format!("{}: {error}", error.instance_path()))
        .collect();
    assert!(
        errors.is_empty(),
        "CBOM failed official CycloneDX 1.6 schema validation ({} error(s)):\n{}",
        errors.len(),
        errors.join("\n")
    );
}

fn assert_no_null(value: &Value, path: &str) {
    match value {
        Value::Null => panic!("JSON null at {path}"),
        Value::Array(items) => {
            for (index, item) in items.iter().enumerate() {
                assert_no_null(item, &format!("{path}/{index}"));
            }
        }
        Value::Object(map) => {
            for (key, item) in map {
                assert_no_null(item, &format!("{path}/{key}"));
            }
        }
        _ => {}
    }
}

fn property_map(component: &Value) -> BTreeMap<String, String> {
    component["properties"]
        .as_array()
        .expect("component properties must be an array")
        .iter()
        .map(|property| {
            (
                property["name"]
                    .as_str()
                    .expect("property name must be a string")
                    .to_owned(),
                property["value"]
                    .as_str()
                    .expect("property value must be a string")
                    .to_owned(),
            )
        })
        .collect()
}

fn assert_compat_mirrors(cbom: &Value, compat_ecdat: bool) {
    let components = cbom["components"]
        .as_array()
        .expect("components must be an array");

    for component in components {
        let properties = property_map(component);
        if compat_ecdat {
            assert_eq!(properties.len(), 12);
            for suffix in [
                "riskLevel",
                "quantumVulnerable",
                "classicallyBroken",
                "confidence",
                "recommendedAlgorithm",
                "fipsReference",
            ] {
                let orion = properties
                    .get(&format!("orion:{suffix}"))
                    .unwrap_or_else(|| panic!("missing orion:{suffix}"));
                let ecdat = properties
                    .get(&format!("ecdat:{suffix}"))
                    .unwrap_or_else(|| panic!("missing ecdat:{suffix}"));
                assert_eq!(orion, ecdat, "ecdat:{suffix} must mirror orion:{suffix}");
            }
        } else {
            assert_eq!(properties.len(), 6);
            assert!(
                properties.keys().all(|name| name.starts_with("orion:")),
                "compat off must emit only orion: properties"
            );
        }
        for name in ["quantumVulnerable", "classicallyBroken"] {
            let value = &properties[&format!("orion:{name}")];
            assert!(
                value == "true" || value == "false",
                "lowercase booleans only"
            );
        }
    }
}

#[test]
fn cbom_schema_every_fixture_validates_with_compat_on_and_off() {
    for name in fixture_names() {
        let report = report_for(&name);
        for compat_ecdat in [true, false] {
            let options = CbomOptions {
                compat_ecdat,
                timestamp: Some("2024-01-01T00:00:00Z".to_owned()),
            };
            let rendered = to_cbom(&report, &options)
                .unwrap_or_else(|error| panic!("cannot export {name}: {error}"));
            let cbom: Value = serde_json::from_str(&rendered)
                .unwrap_or_else(|error| panic!("{name} output is not JSON: {error}"));

            assert_eq!(cbom["bomFormat"], "CycloneDX");
            assert_eq!(cbom["specVersion"], "1.6");
            let tool = &cbom["metadata"]["tools"]["components"][0];
            assert_eq!(tool["type"], "application");
            assert_eq!(tool["name"], "orion");
            assert_eq!(tool["version"], orion_scan_core::VERSION);
            let tool_fields: BTreeSet<&str> = tool
                .as_object()
                .expect("tool component object")
                .keys()
                .map(String::as_str)
                .collect();
            assert_eq!(
                tool_fields,
                BTreeSet::from(["type", "name", "version"]),
                "the tool component makes no company or legal-entity claim"
            );
            assert_schema_valid(&cbom);
            assert_no_null(&cbom, "");
            assert_compat_mirrors(&cbom, compat_ecdat);
        }
    }
}

#[test]
fn cbom_schema_components_are_sorted_and_parameter_set_identifier_is_omitted_when_unknown() {
    let report = report_for("demo_repo");
    let options = CbomOptions {
        compat_ecdat: false,
        timestamp: Some("2024-01-01T00:00:00Z".to_owned()),
    };
    let cbom: Value = serde_json::from_str(&to_cbom(&report, &options).expect("demo_repo exports"))
        .expect("demo_repo output is JSON");
    let components = cbom["components"].as_array().expect("components array");

    let mut previous: Option<(String, u64)> = None;
    for component in components {
        let occurrence = &component["evidence"]["occurrences"][0];
        let key = (
            occurrence["location"]
                .as_str()
                .expect("location string")
                .to_owned(),
            occurrence["line"].as_u64().expect("line number"),
        );
        if let Some(previous) = &previous {
            assert!(
                &key >= previous,
                "components must be sorted by path and line"
            );
        }
        previous = Some(key);

        let algorithm_properties = &component["cryptoProperties"]["algorithmProperties"];
        if algorithm_properties.is_object() {
            assert!(
                algorithm_properties["primitive"].is_string(),
                "primitive is always a string"
            );
            if let Some(identifier) = algorithm_properties.get("parameterSetIdentifier") {
                assert!(identifier.is_string(), "parameterSetIdentifier is a string");
            }
        }
    }
}

#[test]
fn cbom_schema_golden_component_count_and_tuples_match_legacy() {
    let report = report_for("demo_repo");
    let options = CbomOptions {
        compat_ecdat: true,
        timestamp: Some("2024-01-01T00:00:00Z".to_owned()),
    };
    let actual: Value =
        serde_json::from_str(&to_cbom(&report, &options).expect("demo_repo exports"))
            .expect("demo_repo output is JSON");
    let golden: Value = serde_json::from_slice(
        &fs::read(repo_root().join("tests/golden/demo_repo.legacy-cbom.json"))
            .expect("legacy golden must exist"),
    )
    .expect("legacy golden is valid JSON");

    let actual_components = actual["components"].as_array().expect("components array");
    let golden_components = golden["components"].as_array().expect("golden components");
    assert_eq!(actual_components.len(), golden_components.len());

    let tuples = |components: &[Value],
                  prefix: &str|
     -> BTreeSet<(String, String, Option<String>, String)> {
        components
            .iter()
            .map(|component| {
                let crypto = &component["cryptoProperties"];
                let primitive = crypto["algorithmProperties"]["primitive"]
                    .as_str()
                    .map(str::to_owned);
                let properties = property_map(component);
                let risk = properties
                    .get(&format!("{prefix}:riskLevel"))
                    .unwrap_or_else(|| panic!("missing {prefix}:riskLevel"))
                    .clone();
                (
                    component["name"].as_str().expect("name string").to_owned(),
                    crypto["assetType"]
                        .as_str()
                        .expect("assetType string")
                        .to_owned(),
                    primitive,
                    risk,
                )
            })
            .collect()
    };

    assert_eq!(
        tuples(actual_components, "orion"),
        tuples(golden_components, "ecdat"),
        "component (name, assetType, primitive, riskLevel) tuples must match legacy"
    );
}

#[test]
fn cbom_schema_serial_number_is_a_uuid_v5_over_sorted_finding_ids() {
    let report = report_for("demo_repo");
    assert!(
        report.findings.len() > 1,
        "fixture must have several findings"
    );
    let options = CbomOptions {
        compat_ecdat: false,
        timestamp: Some("2024-01-01T00:00:00Z".to_owned()),
    };

    let first = to_cbom(&report, &options).expect("first export succeeds");
    let first_json: Value = serde_json::from_str(&first).expect("output is JSON");
    let serial = first_json["serialNumber"]
        .as_str()
        .expect("serialNumber string");
    assert!(serial.starts_with("urn:uuid:"));
    assert!(uuid::Uuid::parse_str(&serial["urn:uuid:".len()..]).is_ok());

    let mut reordered = report.clone();
    reordered.findings.reverse();
    let second = to_cbom(&reordered, &options).expect("reordered export succeeds");
    let second_json: Value = serde_json::from_str(&second).expect("output is JSON");
    assert_eq!(first_json["serialNumber"], second_json["serialNumber"]);
    assert_eq!(first, second, "input order must not affect the payload");

    let mut changed = report;
    changed.findings.pop();
    let third = to_cbom(&changed, &options).expect("changed export succeeds");
    let third_json: Value = serde_json::from_str(&third).expect("output is JSON");
    assert_ne!(first_json["serialNumber"], third_json["serialNumber"]);
}

#[test]
fn cbom_schema_source_date_epoch_makes_repeated_runs_byte_identical() {
    if std::env::var_os("ORION_CBOM_ENV_CHILD").is_some() {
        return;
    }

    let executable = std::env::current_exe().expect("test executable path");
    let status = Command::new(executable)
        .args([
            "--exact",
            "cbom_schema_source_date_epoch_child",
            "--nocapture",
        ])
        .env("SOURCE_DATE_EPOCH", "1700000000")
        .env("ORION_CBOM_ENV_CHILD", "1")
        .status()
        .expect("child test process starts");
    assert!(status.success(), "child SOURCE_DATE_EPOCH test failed");
}

#[test]
fn cbom_schema_source_date_epoch_child() {
    if std::env::var_os("ORION_CBOM_ENV_CHILD").is_none() {
        return;
    }

    let report = report_for("demo_project");
    let options = CbomOptions {
        compat_ecdat: true,
        timestamp: None,
    };
    let first = to_cbom(&report, &options).expect("first export succeeds");
    let second = to_cbom(&report, &options).expect("second export succeeds");
    assert_eq!(first.as_bytes(), second.as_bytes());

    let cbom: Value = serde_json::from_str(&first).expect("output is JSON");
    assert_eq!(cbom["metadata"]["timestamp"], "2023-11-14T22:13:20Z");
}
