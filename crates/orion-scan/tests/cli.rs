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
fn doctor_exits_zero_and_reports_the_rule_count() {
    let output = orion().arg("doctor").output().expect("run orion");

    assert_eq!(output.status.code(), Some(0));
    assert_eq!(text(&output.stderr), "");
    let stdout = text(&output.stdout);
    assert!(stdout.contains("orion doctor"), "{stdout}");
    assert!(stdout.contains("selftest passed"), "{stdout}");

    let rules = orion_scan_core::RuleSet::embedded().expect("embedded rules");
    assert!(
        stdout.contains(&format!("{} loaded", rules.len())),
        "doctor did not mention the {} loaded rules: {stdout}",
        rules.len()
    );
}

#[test]
fn about_in_a_pipe_prints_static_art_without_escapes() {
    let output = orion().arg("about").output().expect("run orion");

    assert_eq!(output.status.code(), Some(0));
    assert_eq!(text(&output.stderr), "");
    let stdout = text(&output.stdout);
    assert!(!stdout.contains('\u{1b}'), "piped about contained escapes");
    for name in [
        "Betelgeuse",
        "Bellatrix",
        "Alnitak",
        "Alnilam",
        "Mintaka",
        "Rigel",
        "Saiph",
    ] {
        assert!(stdout.contains(name), "missing {name}: {stdout}");
    }
    assert!(stdout.contains("Pratyay Mukherjee"));
    assert!(stdout.contains("Meridian Labs"));
    assert!(stdout.contains("ECDAT"));
    assert!(stdout.contains("MIT OR Apache-2.0"));
    assert!(stdout.contains("https://github.com/profm0r14rty/orion"));
}

#[test]
fn about_no_anim_remains_static_on_a_pipe() {
    let output = orion()
        .args(["about", "--no-anim"])
        .output()
        .expect("run orion");

    assert_eq!(output.status.code(), Some(0));
    assert!(!text(&output.stdout).contains('\u{1b}'));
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
