//! Process-level hostile-input tests for `orion scan`.
//!
//! The tree is created at test time because several of these names cannot be
//! committed: ESC is a terminal control byte, and Windows forbids `<`, `>` and
//! `|` in file names. The Unix-only names are compiled out on other platforms,
//! so the cross-platform checks still run there.
//!
//! Every test drives the real binary and inspects its bytes. A payload test
//! that parses the whole of standard output therefore also proves the
//! "payload only" contract: a banner, progress line or warning on stdout would
//! make the document unparsable.

use std::fs;
use std::path::Path;
use std::process::Output;

use assert_cmd::Command;
use serde_json::Value;

/// A source line that the embedded RSA rule matches.
const CRYPTO: &str = "from Crypto.PublicKey import RSA\n\nprivate_key = RSA.generate(1024)\n";

/// A file whose content includes terminal escape sequences.
const ESCAPED_CONTENT: &str =
    "# \u{1b}[31mred\u{1b}[0m\n# \u{1b}[2Jclear\nprivate_key = RSA.generate(1024)\n";

fn orion() -> Command {
    assert_cmd::cargo::cargo_bin_cmd!("orion")
}

fn write(path: &Path, contents: &str) {
    if let Some(parent) = path.parent() {
        fs::create_dir_all(parent).expect("create parent directory");
    }
    fs::write(path, contents).expect("write hostile fixture file");
}

/// A temp tree with attacker-controlled names and content.
fn hostile_tree() -> tempfile::TempDir {
    let directory = tempfile::tempdir().expect("temp dir");
    let root = directory.path();

    // The literal name contains a slash. It is therefore a parent directory
    // plus a file, and the rendered scan-root-relative path is exactly
    // `[bold red]x[/].py`.
    write(&root.join("[bold red]x[").join("].py"), CRYPTO);

    // File content is not subject to Windows naming rules, so the escape
    // sequence case runs everywhere.
    write(&root.join("content.py"), ESCAPED_CONTENT);

    #[cfg(unix)]
    {
        write(&root.join("esc\u{1b}[31m.py"), CRYPTO);
        // Likewise, the slash inside `</script>` makes this a directory plus
        // a file; the relative path is `<script>alert(1)</script>.py`.
        write(&root.join("<script>alert(1)<").join("script>.py"), CRYPTO);
        write(&root.join("a|b.py"), CRYPTO);
    }

    #[cfg(not(unix))]
    {
        // Windows cannot represent `<`, `>` or `|` in a file name. Keep the
        // same number of crypto-using files with platform-valid names.
        write(&root.join("script-alert(1).py"), CRYPTO);
        write(&root.join("a-b.py"), CRYPTO);
    }

    directory
}

fn scan_format(root: &Path, format: &str) -> Output {
    let mut command = orion();
    command
        .arg("scan")
        .arg(root)
        .arg("-f")
        .arg(format)
        .env("NO_COLOR", "1")
        .env("COLUMNS", "160");
    command.output().expect("run orion scan")
}

fn text(bytes: &[u8]) -> String {
    String::from_utf8(bytes.to_vec()).expect("CLI output is UTF-8")
}

/// Assert that no C0 control byte except newline and tab is present.
fn assert_no_terminal_controls(bytes: &[u8], what: &str) {
    let offenders: Vec<u8> = bytes
        .iter()
        .copied()
        .filter(|byte| *byte < 0x20 && *byte != b'\n' && *byte != b'\t')
        .collect();
    assert!(
        offenders.is_empty(),
        "{what} contains terminal control bytes {offenders:?}:\n{}",
        text(bytes)
    );
}

fn count_unescaped_pipes(line: &str) -> usize {
    let mut count = 0;
    let mut escaped = false;
    for character in line.chars() {
        if escaped {
            escaped = false;
        } else if character == '\\' {
            escaped = true;
        } else if character == '|' {
            count += 1;
        }
    }
    count
}

/// Every Markdown table must have a constant cell count per row.
fn assert_markdown_tables(markdown: &str) {
    let mut blocks: Vec<Vec<usize>> = Vec::new();
    let mut current = Vec::new();
    for line in markdown.lines() {
        if line.starts_with('|') {
            current.push(count_unescaped_pipes(line));
        } else if !current.is_empty() {
            blocks.push(std::mem::take(&mut current));
        }
    }
    if !current.is_empty() {
        blocks.push(current);
    }

    assert!(!blocks.is_empty(), "the report must contain tables");
    for block in blocks {
        let expected = block[0];
        assert!(expected >= 3);
        assert!(
            block.iter().all(|cells| *cells == expected),
            "every row in a Markdown table must have the same cell count"
        );
    }
}

/// Every unbalanced or dangerous tag would indicate unescaped input.
fn tags(html: &str) -> Vec<&str> {
    let mut tags = Vec::new();
    let mut start = None;

    for (index, character) in html.char_indices() {
        match character {
            '<' => start = Some(index),
            '>' => {
                if let Some(open) = start.take() {
                    tags.push(&html[open..=index]);
                }
            }
            _ => {}
        }
    }

    tags
}

#[test]
fn hostile_cli_every_format_writes_only_a_clean_payload() {
    let directory = hostile_tree();

    for format in [
        "pretty", "json", "cbom", "sarif", "markdown", "html", "summary",
    ] {
        let output = scan_format(directory.path(), format);

        assert_eq!(
            output.status.code(),
            Some(0),
            "{format} failed: {}",
            text(&output.stderr)
        );
        assert_no_terminal_controls(&output.stdout, format);

        match format {
            "pretty" => {
                let report = text(&output.stdout);
                assert!(report.contains("{o}rion."));
                assert!(!report.contains('\u{1b}'));
            }
            "json" => {
                let report: Value =
                    serde_json::from_slice(&output.stdout).expect("stdout must be JSON");
                assert!(
                    report["findings"]
                        .as_array()
                        .is_some_and(|findings| !findings.is_empty()),
                    "the hostile tree must produce findings"
                );
            }
            "cbom" => {
                let cbom: Value =
                    serde_json::from_slice(&output.stdout).expect("stdout must be CBOM JSON");
                assert_eq!(cbom["bomFormat"], "CycloneDX");
                assert_eq!(cbom["specVersion"], "1.6");
                assert!(
                    cbom["components"]
                        .as_array()
                        .is_some_and(|components| !components.is_empty())
                );
            }
            "sarif" => {
                let sarif: Value =
                    serde_json::from_slice(&output.stdout).expect("stdout must be SARIF JSON");
                assert_eq!(sarif["version"], "2.1.0");
                assert!(
                    sarif["runs"][0]["results"]
                        .as_array()
                        .is_some_and(|results| !results.is_empty())
                );
            }
            "markdown" => {
                let markdown = text(&output.stdout);
                assert!(markdown.starts_with("# Orion scan report"));
                assert_markdown_tables(&markdown);
            }
            "html" => {
                let html = text(&output.stdout);
                assert!(html.starts_with("<!DOCTYPE html>"));
                assert!(html.contains("Content-Security-Policy"));
                assert!(!html.to_ascii_lowercase().contains("<script"));
            }
            "summary" => {
                let summary: Value =
                    serde_json::from_slice(&output.stdout).expect("stdout must be summary JSON");
                assert!(
                    summary["total_detections"]
                        .as_u64()
                        .is_some_and(|total| total > 0)
                );
            }
            other => panic!("unexpected format {other}"),
        }
    }
}

#[test]
fn hostile_cli_json_paths_are_relative_and_parse() {
    let directory = hostile_tree();
    let output = scan_format(directory.path(), "json");

    assert_eq!(output.status.code(), Some(0));
    let report: Value = serde_json::from_slice(&output.stdout).expect("stdout must be JSON");
    let findings = report["findings"]
        .as_array()
        .expect("findings must be an array");
    assert!(!findings.is_empty());

    for finding in findings {
        let path = finding["finding"]["path"]
            .as_str()
            .expect("finding path must be a string");
        assert!(!path.starts_with('/'), "path must be relative: {path}");
        assert!(
            !path.contains('\\'),
            "path must use forward slashes: {path}"
        );
    }

    assert!(!text(&output.stdout).contains("warning:"));
}

#[test]
fn hostile_cli_markdown_escapes_hostile_paths() {
    let directory = hostile_tree();
    let output = scan_format(directory.path(), "markdown");

    assert_eq!(output.status.code(), Some(0));
    let markdown = text(&output.stdout);
    assert_no_terminal_controls(&output.stdout, "markdown");
    assert_markdown_tables(&markdown);

    assert!(markdown.contains("\\[bold red\\]x\\[/\\].py"));
    assert!(!markdown.contains("[bold red]x[/].py"));

    #[cfg(unix)]
    {
        assert!(markdown.contains("esc \\[31m.py"));
        assert!(!markdown.contains('\u{1b}'));
        assert!(markdown.contains("\\<script\\>alert(1)\\</script\\>.py"));
        assert!(!markdown.contains("<script>alert(1)</script>.py"));
        assert!(markdown.contains("a\\|b.py"));
        assert!(!markdown.contains("a|b.py"));
    }
}

#[test]
fn hostile_cli_html_escapes_hostile_paths_and_stays_self_contained() {
    let directory = hostile_tree();
    let output = scan_format(directory.path(), "html");

    assert_eq!(output.status.code(), Some(0));
    let html = text(&output.stdout);
    assert_no_terminal_controls(&output.stdout, "html");
    assert!(html.starts_with("<!DOCTYPE html>"));
    assert!(html.contains("Content-Security-Policy"));
    assert!(html.contains("default-src 'none'"));
    assert!(html.contains("style-src 'unsafe-inline'"));
    assert!(!html.to_ascii_lowercase().contains("<script"));

    for forbidden in ["<link", "<img", "src=", "href=", "http://", "https://"] {
        assert!(
            !html.contains(forbidden),
            "HTML must not reference external resources: {forbidden}"
        );
    }

    assert!(!html.contains('\u{1b}'));

    #[cfg(unix)]
    {
        assert!(html.contains("&lt;script&gt;alert(1)&lt;/script&gt;.py"));
        assert!(!html.contains("<script>alert(1)</script>.py"));
        assert!(html.contains("a|b.py"));
    }

    for tag in tags(&html) {
        assert_eq!(
            tag.matches('"').count() % 2,
            0,
            "unbalanced quotes in tag {tag}"
        );
        assert!(!tag.contains('\u{1b}'));
        assert!(!tag.contains("alert(1)"));
    }
}

#[test]
fn hostile_cli_sarif_percent_encodes_relative_uris() {
    let directory = hostile_tree();
    let output = scan_format(directory.path(), "sarif");

    assert_eq!(output.status.code(), Some(0));
    assert_no_terminal_controls(&output.stdout, "sarif");

    let sarif: Value = serde_json::from_slice(&output.stdout).expect("stdout must be SARIF JSON");
    assert_eq!(sarif["version"], "2.1.0");
    let results = sarif["runs"][0]["results"]
        .as_array()
        .expect("results must be an array");
    assert!(!results.is_empty());

    let mut uris = std::collections::BTreeSet::new();
    for result in results {
        let uri = result["physicalLocation"]["artifactLocation"]["uri"]
            .as_str()
            .expect("artifact URI must be a string");
        assert!(!uri.starts_with('/'), "URI must be relative: {uri}");
        assert!(!uri.contains("://"), "URI must not be absolute: {uri}");
        assert!(
            uri.chars()
                .all(|character| character.is_ascii_alphanumeric()
                    || matches!(character, '-' | '.' | '_' | '~' | '/' | '%')),
            "URI must be percent-encoded: {uri}"
        );
        assert!(
            result["physicalLocation"]["region"]["startLine"]
                .as_u64()
                .is_some_and(|line| line >= 1)
        );
        uris.insert(uri.to_owned());
    }

    #[cfg(unix)]
    {
        assert!(uris.contains("%5Bbold%20red%5Dx%5B/%5D.py"));
        assert!(uris.contains("esc%1B%5B31m.py"));
        assert!(uris.contains("%3Cscript%3Ealert%281%29%3C/script%3E.py"));
        assert!(uris.contains("a%7Cb.py"));
    }
}

#[cfg(unix)]
#[test]
fn hostile_cli_an_unreadable_file_warns_on_stderr_only() {
    use std::os::unix::fs::PermissionsExt;

    let directory = hostile_tree();
    let unreadable = directory.path().join("unreadable.py");
    write(&unreadable, CRYPTO);

    let mut permissions = fs::metadata(&unreadable)
        .expect("unreadable fixture metadata")
        .permissions();
    permissions.set_mode(0o000);
    fs::set_permissions(&unreadable, permissions).expect("remove read permission");

    // A privileged test runner (for example root) ignores the mode bits. There
    // is then no unreadable file to prove, so do not turn this into a failure.
    if fs::read(&unreadable).is_ok() {
        return;
    }

    let output = scan_format(directory.path(), "json");

    assert_eq!(output.status.code(), Some(0));
    let stderr = text(&output.stderr);
    assert!(stderr.contains("warning:"), "{stderr}");
    assert!(stderr.contains("unreadable"), "{stderr}");

    let stdout = text(&output.stdout);
    assert!(!stdout.contains("warning:"), "{stdout}");
    assert!(!stdout.contains("unreadable"), "{stdout}");
    assert!(!stdout.contains("unreadable.py"), "{stdout}");
    serde_json::from_slice::<Value>(&output.stdout).expect("stdout must remain the JSON payload");
}
