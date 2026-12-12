//! Process-level tests for the helper commands: `demo`, `explain`, `rules`
//! and `mosca`.

mod commands_cli {
    use std::fs;

    use assert_cmd::Command;
    use serde_json::Value;

    fn orion() -> Command {
        assert_cmd::cargo::cargo_bin_cmd!("orion")
    }

    fn text(bytes: &[u8]) -> String {
        String::from_utf8(bytes.to_vec()).expect("CLI output is UTF-8")
    }

    #[test]
    fn demo_runs_with_no_arguments_and_finds_a_critical_finding() {
        let output = orion().arg("demo").output().expect("run orion demo");

        assert_eq!(output.status.code(), Some(0));
        let report = text(&output.stdout);
        assert!(report.contains("CRIT"), "no critical finding in:\n{report}");
        assert!(text(&output.stderr).contains("intentionally insecure"));
    }

    #[test]
    fn demo_json_and_summary_formats_are_payloads() {
        let json = orion()
            .args(["demo", "-f", "json"])
            .output()
            .expect("run orion demo -f json");
        assert_eq!(json.status.code(), Some(0));
        let report: Value =
            serde_json::from_slice(&json.stdout).expect("stdout must be only the JSON payload");
        let findings = report["findings"].as_array().expect("findings array");
        assert!(
            findings
                .iter()
                .any(|finding| finding["risk"]["level"] == "critical"),
            "the bundled demo must contain a critical finding"
        );

        let summary = orion()
            .args(["demo", "-f", "summary"])
            .output()
            .expect("run orion demo -f summary");
        assert_eq!(summary.status.code(), Some(0));
        let summary: Value = serde_json::from_slice(&summary.stdout)
            .expect("stdout must be only the summary payload");
        assert!(
            summary["total_detections"].as_u64().unwrap_or(0) > 0,
            "summary must count the demo findings"
        );
    }

    #[test]
    fn demo_extraction_is_removed_after_the_run() {
        let sandbox = tempfile::tempdir().expect("sandbox");

        // `std::env::temp_dir` (and therefore `tempfile`) honours TMPDIR on
        // unix but TMP/TEMP on Windows. Set all three so the child really
        // extracts into the sandbox everywhere and the leftover check below
        // proves removal instead of passing vacuously.
        let output = orion()
            .args(["demo", "-f", "json"])
            .env("TMPDIR", sandbox.path())
            .env("TMP", sandbox.path())
            .env("TEMP", sandbox.path())
            .output()
            .expect("run orion demo");

        assert_eq!(output.status.code(), Some(0));
        serde_json::from_slice::<Value>(&output.stdout).expect("JSON payload");

        let leftovers: Vec<_> = fs::read_dir(sandbox.path())
            .expect("read sandbox")
            .collect();
        assert!(
            leftovers.is_empty(),
            "the extracted demo directory survived the run: {leftovers:?}"
        );
    }

    #[test]
    fn explain_rsa_and_its_rule_id_agree() {
        let by_name = orion()
            .args(["explain", "RSA"])
            .output()
            .expect("run orion explain RSA");
        let by_id = orion()
            .args(["explain", "ORION-ASYM-001"])
            .output()
            .expect("run orion explain ORION-ASYM-001");

        assert_eq!(by_name.status.code(), Some(0));
        assert_eq!(by_id.status.code(), Some(0));
        assert_eq!(
            by_name.stdout, by_id.stdout,
            "the algorithm name and rule id must resolve to the same explanation"
        );

        let explanation = text(&by_name.stdout);
        assert!(explanation.contains("Family"));
        assert!(explanation.contains("Threat horizon"));
        assert!(explanation.contains("FIPS 203"));
        assert!(explanation.contains("Shor's algorithm"));
    }

    #[test]
    fn explain_typo_suggests_rsa_and_exits_two() {
        let output = orion()
            .args(["explain", "rsaa"])
            .output()
            .expect("run orion explain rsaa");

        assert_eq!(output.status.code(), Some(2));
        assert_eq!(text(&output.stdout), "");
        let stderr = text(&output.stderr);
        assert!(stderr.contains("Did you mean"), "{stderr}");
        assert!(stderr.contains("RSA"), "{stderr}");
    }

    #[test]
    fn rules_test_reports_each_rule_and_exits_zero() {
        let output = orion()
            .args(["rules", "test"])
            .output()
            .expect("run orion rules test");

        assert_eq!(output.status.code(), Some(0));
        let report = text(&output.stdout);
        assert!(report.contains("PASS"), "{report}");
        assert!(report.contains("ORION-ASYM-001"), "{report}");
        assert!(!report.contains("FAIL"), "{report}");
    }

    #[test]
    fn rules_list_json_is_the_only_payload_and_family_filters() {
        let all = orion()
            .args(["rules", "list", "--json"])
            .output()
            .expect("run orion rules list --json");
        assert_eq!(all.status.code(), Some(0));
        assert_eq!(text(&all.stderr), "");
        let rules: Value = serde_json::from_slice(&all.stdout).expect("JSON array");
        let rules = rules.as_array().expect("rules array");
        assert_eq!(rules.len(), 22);
        assert!(rules.iter().any(|rule| rule["id"] == "ORION-ASYM-001"));

        let asymmetric = orion()
            .args(["rules", "list", "--family", "asymmetric", "--json"])
            .output()
            .expect("run orion rules list --family asymmetric");
        assert_eq!(asymmetric.status.code(), Some(0));
        let rules: Value = serde_json::from_slice(&asymmetric.stdout).expect("JSON array");
        let rules = rules.as_array().expect("rules array");
        assert_eq!(rules.len(), 4);
        assert!(
            rules
                .iter()
                .all(|rule| rule["family"] == "asymmetric-encryption")
        );
    }

    #[test]
    fn rules_show_describes_one_rule() {
        let output = orion()
            .args(["rules", "show", "ORION-ASYM-001"])
            .output()
            .expect("run orion rules show");

        assert_eq!(output.status.code(), Some(0));
        let description = text(&output.stdout);
        assert!(description.contains("RSA"));
        assert!(description.contains("asymmetric-encryption"));
        assert!(description.contains("FIPS 203"));
        assert!(description.contains("Self-tests"));
    }

    #[test]
    fn mosca_reports_the_ratio_level_and_violation() {
        let violated = orion()
            .args([
                "mosca",
                "--shelf-life",
                "10",
                "--migration",
                "5",
                "--horizon",
                "10",
            ])
            .output()
            .expect("run orion mosca");
        assert_eq!(violated.status.code(), Some(0));
        let report = text(&violated.stdout);
        assert!(report.contains("urgency ratio: 1.50"), "{report}");
        assert!(report.contains("level: critical"), "{report}");
        assert!(report.contains("Mosca violated: yes"), "{report}");

        let safe = orion()
            .args([
                "mosca",
                "--shelf-life",
                "1",
                "--migration",
                "1",
                "--horizon",
                "10",
            ])
            .output()
            .expect("run orion mosca");
        assert_eq!(safe.status.code(), Some(0));
        let report = text(&safe.stdout);
        assert!(report.contains("Mosca violated: no"), "{report}");
    }

    #[test]
    fn mosca_requires_every_value() {
        let output = orion().arg("mosca").output().expect("run orion mosca");

        assert_eq!(output.status.code(), Some(2));
        assert_eq!(text(&output.stdout), "");
        assert!(text(&output.stderr).contains("required"));
    }
}
