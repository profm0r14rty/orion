//! Integration tests for the configuration-file rules.
//!
//! The fixtures under `tests/fixtures/config` are small, realistic nginx,
//! OpenSSH and OpenSSL configuration files. Scanning the fixture root exercises
//! language detection, the walker and the ordinary rule engine end to end.

use std::path::{Path, PathBuf};

use orion_scan_core::{ScanRequest, scan};

fn config_root() -> PathBuf {
    Path::new(env!("CARGO_MANIFEST_DIR"))
        .join("../../tests/fixtures/config")
        .canonicalize()
        .expect("config fixture must exist")
}

fn scan_findings() -> Vec<(String, u32, String)> {
    let request = ScanRequest::new(config_root()).expect("embedded rules must load");
    let result = scan(&request).expect("config fixture scan must succeed");

    result
        .findings
        .iter()
        .map(|finding| (finding.path.clone(), finding.line, finding.rule_id.clone()))
        .collect()
}

#[test]
fn config_fixtures_report_the_expected_rule_ids_and_lines() {
    let expected = vec![
        (
            "nginx/conf.d/legacy.conf".to_owned(),
            2,
            "ORION-CFG-001".to_owned(),
        ),
        (
            "nginx/conf.d/legacy.conf".to_owned(),
            3,
            "ORION-CFG-002".to_owned(),
        ),
        ("openssl.cnf".to_owned(), 11, "ORION-CFG-002".to_owned()),
        ("ssh/ssh_config".to_owned(), 2, "ORION-CFG-005".to_owned()),
        ("ssh/ssh_config".to_owned(), 2, "ORION-CFG-006".to_owned()),
        ("ssh/ssh_config".to_owned(), 3, "ORION-CFG-003".to_owned()),
        ("ssh/sshd_config".to_owned(), 3, "ORION-CFG-003".to_owned()),
        ("ssh/sshd_config".to_owned(), 4, "ORION-CFG-004".to_owned()),
        ("ssh/sshd_config".to_owned(), 4, "ORION-CFG-005".to_owned()),
    ];

    assert_eq!(scan_findings(), expected);
}

#[test]
fn conf_files_outside_known_directories_are_not_configuration() {
    let findings = scan_findings();

    assert!(
        !findings
            .iter()
            .any(|(path, _, _)| path == "notes/random.conf"),
        "a plain .conf file outside nginx/conf.d/sites-enabled/ssh must not be scanned"
    );
    assert!(
        !findings
            .iter()
            .any(|(path, _, _)| path == "nginx/nginx.conf"),
        "current TLS settings in nginx.conf must not be reported"
    );
}

#[test]
fn ssh_rules_do_not_flag_current_algorithms() {
    let findings = scan_findings();

    assert!(
        !findings.iter().any(|(path, line, rule_id)| {
            path == "ssh/sshd_config" && *line == 2 && rule_id.starts_with("ORION-CFG-")
        }),
        "rsa-sha2 host key algorithms must not be reported as legacy ssh-rsa"
    );
    assert!(
        !findings.iter().any(|(path, line, rule_id)| {
            path == "ssh/sshd_config" && *line == 5 && rule_id.starts_with("ORION-CFG-")
        }),
        "commented-out KexAlgorithms must not be reported"
    );
}
