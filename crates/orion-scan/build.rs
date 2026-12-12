//! Expose the exact target triple to `orion doctor`.
//!
//! Cargo supplies `TARGET` to build scripts but not to the crate itself, so
//! bake it into the binary instead of guessing a triple from `ARCH` and `OS`
//! at run time.

use std::io::Write as _;

fn main() {
    let Ok(target) = std::env::var("TARGET") else {
        return;
    };
    let mut stdout = std::io::stdout().lock();
    let _ = writeln!(stdout, "cargo:rustc-env=ORION_TARGET={target}");
}
