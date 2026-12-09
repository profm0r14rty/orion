//! `orion about`: credits and a small Orion constellation.
//!
//! The constellation twinkles for about three seconds only when standard
//! output is a terminal, colour is enabled and [`crate::ui::motion`] permits
//! it (`ORION_ANIM`, `ORION_REDUCED_MOTION`; read once in [`crate::ui::env`]).
//! Every other path prints the same credits and a single static frame with no
//! escape sequences, so `orion about | cat` is safe to pipe.

use std::fmt::Write as _;
use std::thread;
use std::time::{Duration, Instant};

use crate::cli::AboutArgs;
use crate::exit::{self, ExitStatus};
use crate::ui::console::{self, ColourDepth, Out};
use crate::ui::env::UiEnv;
use crate::ui::motion::motion_enabled;

/// Sentinel telling the art renderer to use the steady, fully bright frame.
const STATIC_FRAME: usize = usize::MAX;

/// Milliseconds between twinkle frames.
const FRAME_DELAY: Duration = Duration::from_millis(110);

/// Width of the constellation canvas in columns.
const ART_WIDTH: usize = 50;

/// Height of the constellation canvas in rows.
const ART_HEIGHT: usize = 15;

/// One labelled star in the constellation.
struct Star {
    /// Column of the point.
    col: usize,
    /// Row of the point.
    row: usize,
    /// Column where the label starts.
    label_col: usize,
    /// Row where the label sits.
    label_row: usize,
    /// Display name.
    name: &'static str,
}

/// Betelgeuse, Bellatrix, the three belt stars, Rigel and Saiph.
const STARS: [Star; 7] = [
    Star {
        col: 8,
        row: 2,
        label_col: 11,
        label_row: 2,
        name: "Betelgeuse",
    },
    Star {
        col: 33,
        row: 1,
        label_col: 35,
        label_row: 1,
        name: "Bellatrix",
    },
    Star {
        col: 15,
        row: 7,
        label_col: 4,
        label_row: 8,
        name: "Alnitak",
    },
    Star {
        col: 22,
        row: 7,
        label_col: 19,
        label_row: 9,
        name: "Alnilam",
    },
    Star {
        col: 29,
        row: 7,
        label_col: 31,
        label_row: 8,
        name: "Mintaka",
    },
    Star {
        col: 12,
        row: 12,
        label_col: 6,
        label_row: 13,
        name: "Saiph",
    },
    Star {
        col: 38,
        row: 11,
        label_col: 40,
        label_row: 11,
        name: "Rigel",
    },
];

/// Faint connector dots that sketch the figure between the stars.
const CONNECTORS: &[(usize, usize)] = &[
    // Betelgeuse to Alnitak.
    (9, 3),
    (10, 4),
    (11, 4),
    (12, 5),
    (13, 5),
    (14, 6),
    // Bellatrix to Mintaka.
    (33, 2),
    (32, 3),
    (32, 4),
    (31, 5),
    (30, 6),
    // Alnitak - Alnilam - Mintaka on the belt.
    (16, 7),
    (17, 7),
    (18, 7),
    (19, 7),
    (20, 7),
    (21, 7),
    (23, 7),
    (24, 7),
    (25, 7),
    (26, 7),
    (27, 7),
    (28, 7),
    // Alnitak to Saiph.
    (14, 8),
    (14, 9),
    (13, 10),
    (13, 11),
    // Mintaka to Rigel.
    (30, 8),
    (31, 9),
    (32, 10),
    (33, 10),
    (34, 10),
    (35, 10),
    (36, 10),
    (37, 10),
];

/// Run `orion about` and return its exit status.
pub fn run(args: &AboutArgs) -> ExitStatus {
    let env = UiEnv::from_process();
    // `ORION_ASCII` forces the plain-glyph constellation even on a UTF-8
    // terminal; the locale probe stays the Unicode default.
    let utf8 = console::utf8_locale() && !env.ascii;

    if wants_animation(args, &env) {
        match console::hide_cursor() {
            Ok(_guard) => animate(args, utf8),
            Err(_) => Out::payload(&static_about(utf8)),
        }
    } else {
        Out::payload(&static_about(utf8));
    }

    ExitStatus::Ok
}

/// Whether the constellation may animate right now.
fn wants_animation(args: &AboutArgs, env: &UiEnv) -> bool {
    if args.no_anim || args.spin.is_nan() || args.spin <= 0.0 {
        return false;
    }
    motion_enabled(
        env,
        console::is_tty(),
        console::colour_depth() != ColourDepth::None,
    )
}

/// Print the credits once, then redraw only the constellation in place.
fn animate(args: &AboutArgs, utf8: bool) {
    Out::payload(&render_credits());

    let total = Duration::from_secs_f64(args.spin);
    let mut art = render_art(0, utf8);
    Out::payload(&art);
    let height = art.lines().count();

    let start = Instant::now();
    let mut frame = 0usize;
    loop {
        if exit::interrupted() {
            break;
        }
        let elapsed = start.elapsed();
        if elapsed >= total {
            break;
        }
        thread::sleep(FRAME_DELAY.min(total - elapsed));
        if exit::interrupted() {
            break;
        }

        frame = frame.wrapping_add(1);
        art = render_art(frame, utf8);
        redraw(height, &art);
    }

    // Leave the steady frame on screen, including after Ctrl-C.
    redraw(height, &render_art(STATIC_FRAME, utf8));
}

/// Move up over the previous frame, clear each line and write the new one.
fn redraw(height: usize, art: &str) {
    let mut buffer = String::new();
    let _ = write!(buffer, "\u{1b}[{height}A");
    for line in art.lines() {
        buffer.push_str("\u{1b}[2K");
        buffer.push_str(line);
        buffer.push('\n');
    }
    Out::payload(&buffer);
}

/// Credits plus the steady constellation, with no escape sequences.
fn static_about(utf8: bool) -> String {
    let mut out = render_credits();
    out.push_str(&render_art(STATIC_FRAME, utf8));
    out
}

/// The credit block, ending just before the constellation.
fn render_credits() -> String {
    let mut out = String::new();
    out.push_str("Orion - offline post-quantum cryptography scanner\n\n");
    out.push_str("Credits\n");
    out.push_str("  Author      Pratyay Mukherjee\n");
    out.push_str("  Project     Meridian Labs\n");
    out.push_str("  Origin      ECDAT (Enterprise Cryptographic Discovery & Analysis Tool)\n");
    out.push_str("  License     MIT OR Apache-2.0\n");
    out.push_str("  Repository  https://github.com/profm0r14rty/orion\n");
    let _ = writeln!(out, "  Version     {}", orion_scan_core::VERSION);
    out.push_str("\nThe Orion constellation\n\n");
    out
}

/// Render one frame; `STATIC_FRAME` makes every star fully bright.
fn render_art(frame: usize, utf8: bool) -> String {
    let mut brightness = [3u8; STARS.len()];
    if frame != STATIC_FRAME {
        for (index, value) in brightness.iter_mut().enumerate() {
            *value = [3, 2, 1, 2][(frame + index * 2) % 4];
        }
    }
    render_canvas(&brightness, utf8)
}

fn render_canvas(brightness: &[u8; STARS.len()], utf8: bool) -> String {
    let mut canvas = vec![vec![' '; ART_WIDTH]; ART_HEIGHT];

    let connector = if utf8 { '\u{00b7}' } else { '.' };
    for &(col, row) in CONNECTORS {
        set_cell(&mut canvas, row, col, connector);
    }
    for (star, level) in STARS.iter().zip(brightness) {
        set_cell(&mut canvas, star.row, star.col, star_symbol(*level, utf8));
    }
    for star in &STARS {
        place_text(&mut canvas, star.label_row, star.label_col, star.name);
    }

    let mut out = String::with_capacity(ART_HEIGHT * (ART_WIDTH + 1));
    for row in canvas {
        let line: String = row.into_iter().collect();
        out.push_str(line.trim_end());
        out.push('\n');
    }
    out
}

fn set_cell(canvas: &mut [Vec<char>], row: usize, col: usize, value: char) {
    if let Some(line) = canvas.get_mut(row)
        && let Some(cell) = line.get_mut(col)
    {
        *cell = value;
    }
}

fn place_text(canvas: &mut [Vec<char>], row: usize, col: usize, text: &str) {
    for (offset, character) in text.chars().enumerate() {
        set_cell(canvas, row, col + offset, character);
    }
}

/// A twinkle level from dim to bright, with an ASCII fallback.
fn star_symbol(level: u8, utf8: bool) -> char {
    if !utf8 {
        return if level >= 2 { '*' } else { '.' };
    }
    match level {
        0 => '\u{00b7}',
        1 => '\u{2727}',
        2 => '\u{2726}',
        _ => '\u{2605}',
    }
}

#[cfg(test)]
mod tests {
    use super::{STATIC_FRAME, render_art, static_about, wants_animation};
    use crate::cli::AboutArgs;
    use crate::ui::env::UiEnv;

    fn args(no_anim: bool, spin: f64) -> AboutArgs {
        AboutArgs { spin, no_anim }
    }

    /// An environment with no `ORION_*` flags set, read from a table so the
    /// test never touches the real process environment.
    fn default_env() -> UiEnv {
        UiEnv::from_lookup(|_| None)
    }

    #[test]
    fn static_art_names_every_star_and_has_no_escapes() {
        let about = static_about(true);
        for name in [
            "Betelgeuse",
            "Bellatrix",
            "Alnitak",
            "Alnilam",
            "Mintaka",
            "Rigel",
            "Saiph",
        ] {
            assert!(about.contains(name), "missing {name}");
        }
        assert!(
            !about.contains('\u{1b}'),
            "static art contains ANSI escapes"
        );
        assert!(about.contains("Pratyay Mukherjee"));
        assert!(about.contains("Meridian Labs"));
        assert!(about.contains("ECDAT"));
        assert!(about.contains("MIT OR Apache-2.0"));
        assert!(about.contains("https://github.com/profm0r14rty/orion"));
    }

    #[test]
    fn ascii_fallback_replaces_unicode_stars() {
        let about = static_about(false);
        assert!(about.contains("Betelgeuse"));
        assert!(about.contains('*'));
        assert!(!about.contains('\u{2605}'));
    }

    #[test]
    fn frames_change_some_star_glyphs() {
        let first = render_art(0, true);
        let second = render_art(1, true);
        let steady = render_art(STATIC_FRAME, true);
        assert_ne!(first, second);
        assert_ne!(first, steady);
    }

    #[test]
    fn no_anim_and_zero_duration_disable_animation() {
        assert!(!wants_animation(&args(true, 3.0), &default_env()));
        assert!(!wants_animation(&args(false, 0.0), &default_env()));
        assert!(!wants_animation(&args(false, -1.0), &default_env()));
    }

    #[test]
    fn environment_motion_flags_disable_animation() {
        for (name, value) in [("ORION_ANIM", "0"), ("ORION_REDUCED_MOTION", "1")] {
            let env = UiEnv::from_lookup(|key| (key == name).then(|| value.to_owned()));
            assert!(
                !wants_animation(&args(false, 3.0), &env),
                "{name}={value} must stop animation"
            );
        }
    }
}
