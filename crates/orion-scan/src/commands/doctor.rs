//! `orion doctor`: a local, offline environment self-check.
//!
//! Every line carries a check or warning marker. The command never contacts
//! the network and exits 3 only when the embedded rule self-test (or loading
//! those rules) fails; missing optional tools such as `git` are warnings, not
//! failures.

use std::env;
use std::fmt::Write as _;
use std::process::Command;

use orion_scan_core::rules::RuleSet;

use crate::exit::ExitStatus;
use crate::ui::console::{self, Out};
use crate::ui::env::UiEnv;
use crate::ui::sanitize::safe_display;

/// Run `orion doctor` and return its exit status.
pub fn run() -> ExitStatus {
    // `ORION_ASCII` downgrades the doctor report itself; the locale check
    // stays the single Unicode probe, consistent with the other commands.
    let env = UiEnv::from_process();
    let utf8 = console::utf8_locale() && !env.ascii;
    let mut report = String::new();
    report.push_str("orion doctor\n\n");

    push_line(
        &mut report,
        true,
        utf8,
        "version",
        &format!("orion {}", orion_scan_core::VERSION),
    );
    push_line(&mut report, true, utf8, "target", env!("ORION_TARGET"));
    push_line(
        &mut report,
        true,
        utf8,
        "os",
        &format!("{} ({})", env::consts::OS, env::consts::ARCH),
    );

    let git_ok = check_git(&mut report, utf8);
    let rules_ok = check_rules(&mut report, utf8);

    let colour = console::colour_label(console::colour_depth());
    push_line(
        &mut report,
        true,
        utf8,
        "terminal",
        &format!(
            "TTY: {}; colour: {colour}; width: {}; UTF-8: {}",
            yes_no(console::is_tty()),
            console::width(),
            yes_no(utf8),
        ),
    );

    check_orion_env(&mut report, utf8);
    check_temp_dir(&mut report, utf8);

    push_line(
        &mut report,
        git_ok,
        utf8,
        "note",
        "git is only required for --git-url scans; local scans never use it",
    );

    Out::payload(&report);

    if rules_ok {
        ExitStatus::Ok
    } else {
        ExitStatus::Runtime
    }
}

/// Append one marked line to the report.
fn push_line(report: &mut String, ok: bool, utf8: bool, label: &str, value: &str) {
    let marker = marker(ok, utf8);
    let _ = writeln!(report, "{marker} {label:<10} {}", safe_display(value));
}

/// A check marker with an ASCII fallback for non-UTF-8 terminals.
fn marker(ok: bool, utf8: bool) -> &'static str {
    match (ok, utf8) {
        (true, true) => "\u{2713}",
        (false, true) => "!",
        (true, false) => "[ok]",
        (false, false) => "[warn]",
    }
}

/// Report the `git` version, or warn when it is not on `PATH`.
fn check_git(report: &mut String, utf8: bool) -> bool {
    match Command::new("git").arg("--version").output() {
        Ok(output) if output.status.success() => {
            let stdout = String::from_utf8_lossy(&output.stdout);
            let version = stdout.lines().next().unwrap_or("git").trim();
            push_line(
                report,
                true,
                utf8,
                "git",
                &format!("{version} (only needed for URL scans)"),
            );
            true
        }
        Ok(output) => {
            let stderr = String::from_utf8_lossy(&output.stderr);
            let detail = stderr
                .lines()
                .next()
                .unwrap_or("git --version failed")
                .trim();
            push_line(
                report,
                false,
                utf8,
                "git",
                &format!("found but not usable: {detail} (only needed for URL scans)"),
            );
            false
        }
        Err(_) => {
            push_line(
                report,
                false,
                utf8,
                "git",
                "not found on PATH (only needed for URL scans)",
            );
            false
        }
    }
}

/// Load the embedded rules and run their self-tests.
fn check_rules(report: &mut String, utf8: bool) -> bool {
    match RuleSet::embedded() {
        Ok(rules) => {
            let count = rules.len();
            match rules.selftest() {
                Ok(()) => {
                    push_line(
                        report,
                        true,
                        utf8,
                        "rules",
                        &format!("{count} loaded; selftest passed"),
                    );
                    true
                }
                Err(error) => {
                    push_line(
                        report,
                        false,
                        utf8,
                        "rules",
                        &format!("{count} loaded; selftest FAILED: {error}"),
                    );
                    false
                }
            }
        }
        Err(error) => {
            push_line(
                report,
                false,
                utf8,
                "rules",
                &format!("could not load the embedded rules: {error}"),
            );
            false
        }
    }
}

/// List every `ORION_*` environment variable that is set.
fn check_orion_env(report: &mut String, utf8: bool) {
    let mut variables: Vec<String> = env::vars_os()
        .filter_map(|(name, value)| {
            let name = name.to_string_lossy();
            name.starts_with("ORION_")
                .then(|| format!("{name}={}", value.to_string_lossy()))
        })
        .collect();
    variables.sort();

    let value = if variables.is_empty() {
        "none set".to_owned()
    } else {
        variables.join(", ")
    };
    push_line(report, true, utf8, "env", &value);
}

/// Create and delete a file in the platform temporary directory.
fn check_temp_dir(report: &mut String, utf8: bool) {
    let dir = env::temp_dir();
    let shown = dir.display().to_string();
    match tempfile::NamedTempFile::new_in(&dir) {
        Ok(_file) => push_line(report, true, utf8, "temp", &format!("{shown} (writable)")),
        Err(error) => push_line(
            report,
            false,
            utf8,
            "temp",
            &format!("{shown} (not writable: {error})"),
        ),
    }
}

fn yes_no(value: bool) -> &'static str {
    if value { "yes" } else { "no" }
}

#[cfg(test)]
mod tests {
    use super::{marker, push_line};

    #[test]
    fn markers_have_ascii_fallbacks() {
        assert_eq!(marker(true, true), "\u{2713}");
        assert_eq!(marker(false, true), "!");
        assert_eq!(marker(true, false), "[ok]");
        assert_eq!(marker(false, false), "[warn]");
    }

    #[test]
    fn lines_escape_untrusted_values() {
        let mut report = String::new();
        push_line(&mut report, false, false, "temp", "/tmp/\u{1b}[31m");
        assert!(report.contains("[warn]"));
        assert!(!report.contains('\u{1b}'));
        assert!(report.contains("^[[31m"));
    }
}
