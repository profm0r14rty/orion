//! Process-level tests for the command surface, exit codes and rendering.

use assert_cmd::Command;

fn orion() -> Command {
    assert_cmd::cargo::cargo_bin_cmd!("orion")
}

fn text(bytes: &[u8]) -> String {
    String::from_utf8(bytes.to_vec()).expect("CLI output is UTF-8")
}

#[test]
fn version_flag_prints_the_version_and_nothing_else() {
    let output = orion().arg("--version").output().expect("run orion");

    assert_eq!(output.status.code(), Some(0));
    assert_eq!(text(&output.stderr), "");
    assert!(text(&output.stdout).starts_with("orion "));
}

#[test]
fn version_subcommand_matches_the_version_flag() {
    let flag = orion().arg("--version").output().expect("run orion");
    let command = orion().arg("version").output().expect("run orion");

    assert_eq!(command.status.code(), Some(0));
    assert_eq!(command.stdout, flag.stdout);
}

#[test]
fn payload_output_writes_nothing_to_stderr() {
    // `version` is a payload command: it must reach stdout byte-for-byte and
    // leave stderr empty even though it runs through `Out::payload`.
    let output = orion().arg("version").output().expect("run orion");

    assert_eq!(output.status.code(), Some(0));
    assert_eq!(text(&output.stderr), "");
    assert_eq!(text(&output.stdout), format!("orion {}\n", orion_version()));
}

fn orion_version() -> String {
    // The binary and this test crate share the workspace version.
    env!("CARGO_PKG_VERSION").to_owned()
}

#[test]
fn unknown_command_exits_two() {
    let output = orion().arg("bogus").output().expect("run orion");

    assert_eq!(output.status.code(), Some(2));
    assert_eq!(text(&output.stdout), "");
    assert!(!output.stderr.is_empty());
}

#[test]
fn help_succeeds_on_stdout() {
    let output = orion().arg("help").output().expect("run orion");

    assert_eq!(output.status.code(), Some(0));
    assert!(!output.stdout.is_empty());
    assert_eq!(text(&output.stderr), "");
}

#[test]
fn completions_write_a_script_to_stdout_only() {
    let output = orion()
        .args(["completions", "bash"])
        .output()
        .expect("run orion");

    assert_eq!(output.status.code(), Some(0));
    assert_eq!(text(&output.stderr), "");
    let script = text(&output.stdout);
    assert!(script.contains("orion"));
    assert!(script.contains("complete"));
}

#[test]
fn stub_commands_exit_three_without_payload() {
    for command in [
        vec!["scan"],
        vec!["demo"],
        vec!["doctor"],
        vec!["about"],
        vec!["explain", "rsa"],
        vec!["rules", "list"],
        vec!["mosca"],
    ] {
        let output = orion().args(&command).output().expect("run orion");

        assert_eq!(
            output.status.code(),
            Some(3),
            "command {command:?} should exit 3"
        );
        assert_eq!(
            text(&output.stdout),
            "",
            "command {command:?} wrote a payload"
        );
        assert!(
            text(&output.stderr).contains("not implemented yet"),
            "command {command:?} did not report the stub"
        );
    }
}

#[test]
fn invalid_value_exits_two() {
    let output = orion()
        .args(["scan", "--format", "bogus"])
        .output()
        .expect("run orion");

    assert_eq!(output.status.code(), Some(2));
    assert_eq!(text(&output.stdout), "");
    assert!(!output.stderr.is_empty());
}
