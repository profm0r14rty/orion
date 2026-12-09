//! Process-level tests for the `orion tui` foundation: the TTY gate and the
//! exit-code contract.
//!
//! assert_cmd spawns `orion tui` with piped stdin and stdout, which are by
//! construction never TTYs, so the command must reject the session with the
//! exact single-line diagnostic and exit 2 before any terminal mode is
//! touched. The payload channel (stdout) must stay byte-empty.

use assert_cmd::Command;

fn orion() -> Command {
    assert_cmd::cargo::cargo_bin_cmd!("orion")
}

fn text(bytes: &[u8]) -> String {
    String::from_utf8(bytes.to_vec()).expect("CLI output is UTF-8")
}

#[test]
fn tui_foundation_piped_stdio_exits_two_with_the_exact_message() {
    let output = orion().arg("tui").output().expect("run orion tui");

    assert_eq!(output.status.code(), Some(2));
    assert_eq!(text(&output.stdout), "");
    assert_eq!(
        text(&output.stderr),
        "error: orion tui needs an interactive terminal\n"
    );
}

#[test]
fn tui_foundation_checks_the_tty_before_the_target_path() {
    // A piped session must not reach target validation: the path is never
    // looked at, so even a nonexistent one still yields the TTY message.
    let output = orion()
        .args([
            "tui",
            "/does/not/exist",
            "--demo",
            "--theme",
            "light",
            "--no-motion",
        ])
        .output()
        .expect("run orion tui");

    assert_eq!(output.status.code(), Some(2));
    assert_eq!(text(&output.stdout), "");
    assert_eq!(
        text(&output.stderr),
        "error: orion tui needs an interactive terminal\n"
    );
}

#[test]
fn tui_foundation_rejects_a_bad_theme_with_usage_two() {
    let output = orion()
        .args(["tui", "--theme", "neon"])
        .output()
        .expect("run orion tui");

    assert_eq!(output.status.code(), Some(2));
    assert_eq!(text(&output.stdout), "");
    // clap's usage error, not the TTY line: the parser runs first.
    assert!(
        text(&output.stderr).contains("invalid value 'neon'"),
        "unexpected clap error: {}",
        text(&output.stderr)
    );
}

#[cfg(debug_assertions)]
#[test]
fn tui_foundation_debug_panic_is_gated_behind_the_tty_check() {
    // The hidden debug flag must not bypass the TTY gate: piped runs still
    // exit 2 and never panic, so no crash log and no panic text on stderr.
    let output = orion()
        .args(["tui", "--debug-panic"])
        .output()
        .expect("run orion tui");

    assert_eq!(output.status.code(), Some(2));
    assert_eq!(text(&output.stdout), "");
    assert_eq!(
        text(&output.stderr),
        "error: orion tui needs an interactive terminal\n"
    );
    assert!(!text(&output.stderr).contains("panic"));
}

#[test]
fn tui_foundation_help_documents_the_command() {
    let output = orion()
        .args(["tui", "--help"])
        .output()
        .expect("run orion tui");

    assert_eq!(output.status.code(), Some(0));
    let help = text(&output.stdout);
    assert!(help.contains("--demo"), "{help}");
    assert!(help.contains("--theme"), "{help}");
    assert!(help.contains("--no-motion"), "{help}");
    // The debug flag stays hidden from help.
    assert!(
        !help.contains("--debug-panic"),
        "debug flag leaked into help"
    );
}
