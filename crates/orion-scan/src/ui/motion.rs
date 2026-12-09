//! The single decision point for terminal animation.
//!
//! Motion runs only when the [`UiEnv`] flags permit it (read once in
//! [`super::env`]), standard output is a terminal, and colour is available.
//! Commands borrow [`motion_enabled`] instead of inspecting `ORION_*`
//! variables themselves; the behaviour table is tested in `tests/env_flags.rs`.

use super::env::UiEnv;

/// Whether an animated renderer may animate right now.
#[must_use]
pub fn motion_enabled(env: &UiEnv, stdout_is_tty: bool, colour: bool) -> bool {
    env.anim && !env.reduced_motion && stdout_is_tty && colour
}
