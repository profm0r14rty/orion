//! The single reader of the `ORION_*` user-interface environment variables.
//!
//! Every behaviour the README claims for `ORION_NO_HINTS`, `ORION_ASCII`,
//! `ORION_ANIM` and `ORION_REDUCED_MOTION` is parsed here, once, into a
//! [`UiEnv`] value that the commands consume. Colour variables (`NO_COLOR`,
//! `CLICOLOR_FORCE`, `COLORTERM`, `TERM`) deliberately stay in
//! [`super::console`]: they affect colour only, never hints, glyphs or
//! motion.
//!
//! A flag value is truthy when it is set and is not empty, `0` or `false`.
//! Tests build a [`UiEnv`] through [`UiEnv::from_lookup`] with a table so
//! they never touch the real process environment.

use crate::cli::Format;

/// Variable that silences the stderr Argus hint when truthy.
pub const ENV_NO_HINTS: &str = "ORION_NO_HINTS";

/// Variable that forces the ASCII glyph path when truthy.
pub const ENV_ASCII: &str = "ORION_ASCII";

/// Variable that disables animation when set to a non-truthy value.
pub const ENV_ANIM: &str = "ORION_ANIM";

/// Variable that disables animation when truthy.
pub const ENV_REDUCED_MOTION: &str = "ORION_REDUCED_MOTION";

/// Locale variables in precedence order; the first one that is set wins.
/// An empty value counts as unset, matching the usual libc behaviour that
/// [`super::console::utf8_locale`] implements.
const LOCALE_VARIABLES: [&str; 3] = ["LC_ALL", "LC_CTYPE", "LANG"];

/// The user-interface preferences gathered from the environment.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct UiEnv {
    /// `ORION_NO_HINTS` truthy: never print the Argus hint.
    pub no_hints: bool,
    /// `ORION_ASCII` truthy, or the first set locale variable not advertising
    /// UTF-8: render with ASCII glyphs only.
    pub ascii: bool,
    /// `ORION_ANIM` unset or truthy: animation is permitted.
    pub anim: bool,
    /// `ORION_REDUCED_MOTION` truthy: the user asked for reduced motion.
    pub reduced_motion: bool,
}

impl UiEnv {
    /// Gather the flags from an injectable variable lookup.
    ///
    /// Tests pass a table-backed closure so they never read the real process
    /// environment; [`UiEnv::from_process`] is the production wrapper.
    #[must_use]
    pub fn from_lookup(lookup: impl Fn(&str) -> Option<String>) -> Self {
        Self {
            no_hints: truthy(lookup(ENV_NO_HINTS)),
            ascii: truthy(lookup(ENV_ASCII)) || locale_forces_ascii(&lookup),
            anim: lookup(ENV_ANIM).is_none_or(|value| truthy_value(&value)),
            reduced_motion: truthy(lookup(ENV_REDUCED_MOTION)),
        }
    }

    /// Gather the flags from the real process environment.
    ///
    /// Values that are not valid UTF-8 survive as their lossy rendering, so a
    /// hostile value can still be truthy but can never smuggle escapes.
    #[must_use]
    pub fn from_process() -> Self {
        Self::from_lookup(|name| {
            std::env::var_os(name).map(|value| value.to_string_lossy().into_owned())
        })
    }
}

/// Whether the Argus hint may print after a report: the pretty format, an
/// interactive standard error, no `--quiet`, and no `ORION_NO_HINTS`.
///
/// The rule lives here next to the flag it reads; [`super::footer`] re-exports
/// it as the gate for the upsell line.
#[must_use]
pub fn should_print_hint(format: Format, stderr_is_tty: bool, quiet: bool, env: &UiEnv) -> bool {
    format == Format::Pretty && stderr_is_tty && !quiet && !env.no_hints
}

/// A flag value is truthy when it is set and is not empty, `0` or `false`.
fn truthy(value: Option<String>) -> bool {
    value.is_some_and(|value| truthy_value(&value))
}

fn truthy_value(value: &str) -> bool {
    let value = value.trim();
    !value.is_empty() && value != "0" && !value.eq_ignore_ascii_case("false")
}

/// The first locale variable that is set (non-empty) wins; when it does not
/// advertise UTF-8, the ASCII glyph path is forced. No locale set at all does
/// not force ASCII by itself.
fn locale_forces_ascii(lookup: &impl Fn(&str) -> Option<String>) -> bool {
    LOCALE_VARIABLES
        .iter()
        .filter_map(|name| lookup(name))
        .find(|value| !value.trim().is_empty())
        .is_some_and(|value| !advertises_utf8(&value))
}

fn advertises_utf8(value: &str) -> bool {
    let lower = value.to_ascii_lowercase();
    lower.contains("utf-8") || lower.contains("utf8")
}
