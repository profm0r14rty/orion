//! Behaviour of the `ORION_*` user-interface environment flags.
//!
//! The flag parsing, the hint gate and the motion decision are compiled
//! straight from the binary's real sources with `#[path]`, so these tests
//! exercise exactly the code the shipped `orion` runs, and every flag keeps
//! one definition. The two snapshot tests drive the real binary with a
//! controlled environment (UTF-8 locale, fixed width, no colour) so only the
//! flag under test can change the output. No test reads the real process
//! flags or writes to a real terminal.

use std::path::{Path, PathBuf};

use assert_cmd::Command;

mod common;

use common::redact_version;

// The real sources, never a second copy. `#[allow(dead_code)]` because this
// harness compiles only the parts it tests; the binary uses the rest.
#[allow(dead_code)]
#[path = "../src/cli.rs"]
mod cli;
#[allow(dead_code)]
#[path = "../src/ui/env.rs"]
mod env;
#[path = "../src/ui/motion.rs"]
mod motion;

use cli::Format;
use env::{ENV_ANIM, ENV_ASCII, ENV_NO_HINTS, ENV_REDUCED_MOTION, UiEnv, should_print_hint};
use motion::motion_enabled;

/// A lookup over a fixed table; names outside the table read as unset.
fn table_lookup<'a>(present: &'a [(&'a str, &'a str)]) -> impl Fn(&str) -> Option<String> + 'a {
    move |name: &str| {
        present
            .iter()
            .find(|(key, _)| *key == name)
            .map(|(_, value)| (*value).to_owned())
    }
}

/// A `UiEnv` with the given `ORION_*` values set; everything else unset.
fn env(flags: &[(&str, &str)]) -> UiEnv {
    UiEnv::from_lookup(table_lookup(flags))
}

fn orion() -> Command {
    assert_cmd::cargo::cargo_bin_cmd!("orion")
}

fn repo_root() -> PathBuf {
    Path::new(env!("CARGO_MANIFEST_DIR")).join("../..")
}

fn demo_repo() -> PathBuf {
    repo_root().join("tests/fixtures/demo_repo")
}

/// Run the binary with a hermetic environment: a UTF-8 locale, a fixed width,
/// no colour forcing, and no `ORION_*` flag unless the caller sets one.
fn run(args: &[&str], flags: &[(&str, &str)]) -> String {
    let mut command = orion();
    command
        .env("LC_ALL", "en_US.UTF-8")
        .env("LC_CTYPE", "")
        .env("LANG", "")
        .env("COLUMNS", "100")
        .env("NO_COLOR", "1")
        .env_remove("CLICOLOR_FORCE")
        .env_remove(ENV_NO_HINTS)
        .env_remove(ENV_ASCII)
        .env_remove(ENV_ANIM)
        .env_remove(ENV_REDUCED_MOTION)
        .args(args);
    for (name, value) in flags {
        command.env(name, value);
    }
    let output = command.output().expect("run orion");
    assert!(
        output.status.success(),
        "exit {:?}: {}",
        output.status.code(),
        String::from_utf8_lossy(&output.stderr)
    );
    String::from_utf8(output.stdout).expect("payload is UTF-8")
}

/// Freeze the machine-specific target path and the wall-clock duration so the
/// report snapshot is stable across runs and machines.
fn stable_report(stdout: &str) -> String {
    let lines: Vec<&str> = stdout
        .lines()
        .map(|line| {
            if line.starts_with("target") {
                "target   <repo>"
            } else if line.starts_with("duration") {
                "duration 0.00s"
            } else {
                line
            }
        })
        .collect();
    let mut out = lines.join("\n");
    out.push('\n');
    out
}

/// Everything below carries `env_flags` in its nextest name so
/// `cargo nextest run -p orion-scan env_flags` runs exactly this behaviour.
mod env_flags {
    use super::{
        ENV_ANIM, ENV_ASCII, ENV_NO_HINTS, ENV_REDUCED_MOTION, Format, UiEnv, demo_repo, env,
        motion_enabled, redact_version, run, should_print_hint, stable_report,
    };

    #[test]
    fn truthy_flags_are_set_and_not_empty_zero_or_false() {
        for (value, expected) in [
            ("1", true),
            ("true", true),
            ("yes", true),
            (" 1 ", true),
            ("0", false),
            ("false", false),
            ("FALSE", false),
            ("", false),
            (" ", false),
        ] {
            let parsed = env(&[
                (ENV_NO_HINTS, value),
                (ENV_ASCII, value),
                (ENV_REDUCED_MOTION, value),
            ]);
            assert_eq!(parsed.no_hints, expected, "ORION_NO_HINTS={value:?}");
            assert_eq!(parsed.ascii, expected, "ORION_ASCII={value:?}");
            assert_eq!(
                parsed.reduced_motion, expected,
                "ORION_REDUCED_MOTION={value:?}"
            );
        }
    }

    #[test]
    fn unset_flags_keep_the_hints_glyphs_and_motion() {
        let parsed = env(&[]);
        assert!(!parsed.no_hints);
        assert!(!parsed.ascii);
        assert!(parsed.anim);
        assert!(!parsed.reduced_motion);
    }

    #[test]
    fn anim_stops_only_on_non_truthy_values() {
        for value in ["1", "true", "keep"] {
            assert!(
                env(&[(ENV_ANIM, value)]).anim,
                "ORION_ANIM={value:?} must keep animation"
            );
        }
        for value in ["0", "false", ""] {
            assert!(
                !env(&[(ENV_ANIM, value)]).anim,
                "ORION_ANIM={value:?} must disable animation"
            );
        }
    }

    #[test]
    fn locale_chain_decides_ascii_with_the_first_set_winning() {
        // No locale at all does not force ASCII through this path.
        assert!(!env(&[]).ascii);

        for value in ["C", "POSIX", "en_US.ISO-8859-1"] {
            assert!(
                env(&[("LANG", value)]).ascii,
                "LANG={value:?} must force ASCII"
            );
        }
        for value in ["en_US.UTF-8", "C.utf8", "C.UTF-8@euro"] {
            assert!(
                !env(&[("LANG", value)]).ascii,
                "LANG={value:?} must keep Unicode"
            );
        }

        // LC_ALL wins over LC_CTYPE, which wins over LANG. Empty values count
        // as unset, matching the libc precedence used by the Unicode probe.
        assert!(
            env(&[
                ("LC_ALL", "C"),
                ("LC_CTYPE", "en_US.UTF-8"),
                ("LANG", "en_US.UTF-8"),
            ])
            .ascii
        );
        assert!(env(&[("LC_CTYPE", "POSIX"), ("LANG", "en_US.UTF-8")]).ascii);
        assert!(!env(&[("LC_ALL", "en_US.UTF-8"), ("LANG", "C")]).ascii);
        assert!(!env(&[("LC_ALL", ""), ("LANG", "en_US.UTF-8")]).ascii);
    }

    #[test]
    fn ascii_flag_overrides_a_utf8_locale_but_0_does_not() {
        assert!(
            env(&[(ENV_ASCII, "1"), ("LC_ALL", "en_US.UTF-8")]).ascii,
            "ORION_ASCII=1 must win over a UTF-8 locale"
        );
        assert!(
            !env(&[(ENV_ASCII, "0"), ("LC_ALL", "en_US.UTF-8")]).ascii,
            "ORION_ASCII=0 must not flip the glyph mode"
        );
    }

    #[test]
    fn hint_gate_table_covers_every_combination() {
        for format in [Format::Pretty, Format::Json, Format::Cbom] {
            for stderr_is_tty in [true, false] {
                for quiet in [true, false] {
                    for no_hints in [true, false] {
                        let parsed = env(if no_hints {
                            &[(ENV_NO_HINTS, "1")][..]
                        } else {
                            &[][..]
                        });
                        let expected =
                            format == Format::Pretty && stderr_is_tty && !quiet && !no_hints;
                        assert_eq!(
                            should_print_hint(format, stderr_is_tty, quiet, &parsed),
                            expected,
                            "format={format:?} stderr_is_tty={stderr_is_tty} \
                             quiet={quiet} no_hints={no_hints}"
                        );
                    }
                }
            }
        }
    }

    #[test]
    fn motion_gate_table_covers_every_combination() {
        for anim in [true, false] {
            for reduced_motion in [true, false] {
                for stdout_is_tty in [true, false] {
                    for colour in [true, false] {
                        let parsed = UiEnv {
                            no_hints: false,
                            ascii: false,
                            anim,
                            reduced_motion,
                        };
                        assert_eq!(
                            motion_enabled(&parsed, stdout_is_tty, colour),
                            anim && !reduced_motion && stdout_is_tty && colour,
                            "anim={anim} reduced_motion={reduced_motion} \
                             stdout_is_tty={stdout_is_tty} colour={colour}"
                        );
                    }
                }
            }
        }
    }

    #[test]
    fn report_snapshot_with_orion_ascii() {
        let ascii = run(
            &["scan", &demo_repo().display().to_string(), "--quiet"],
            &[(ENV_ASCII, "1")],
        );
        assert!(ascii.is_ascii(), "ORION_ASCII=1 leaked non-ASCII output");
        assert!(ascii.contains('#'), "ASCII bars should use '#'");
        insta::assert_snapshot!(stable_report(&ascii));
    }

    #[test]
    fn report_keeps_unicode_glyphs_without_the_flag() {
        // Same hermetic environment as the ASCII snapshot: without the flag
        // the Unicode bars are back, proving the flag is the only difference.
        let unicode = run(
            &["scan", &demo_repo().display().to_string(), "--quiet"],
            &[],
        );
        assert!(
            unicode.contains('\u{2588}'),
            "expected Unicode block bars without the flag"
        );
        assert!(
            unicode.contains('\u{2591}'),
            "expected Unicode shade bar fill without the flag"
        );
    }

    #[test]
    fn about_snapshot_with_orion_ascii() {
        let ascii = run(&["about"], &[(ENV_ASCII, "1")]);
        assert!(ascii.is_ascii(), "ORION_ASCII=1 leaked non-ASCII art");
        assert!(ascii.contains('*'), "ASCII art should use '*'");
        assert!(!ascii.contains('\u{1b}'), "piped about contained escapes");
        let ascii = redact_version(&ascii);
        insta::assert_snapshot!(ascii);
    }

    #[test]
    fn about_keeps_unicode_stars_without_the_flag() {
        let unicode = run(&["about"], &[]);
        assert!(
            unicode.contains('\u{2605}'),
            "expected Unicode stars without the flag"
        );
    }
}
