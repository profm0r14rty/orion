//! A deterministic wrapper around [`tachyonfx`] effects.
//!
//! Every animated element is an [`Effect`] registered under a stable key. The
//! app renders the final frame first, then [`Motion::process`] applies the
//! effects to that same buffer. Time is always supplied by the caller as a
//! [`Duration`], never read from a clock in this module, so tests can advance
//! a timeline in exact steps and get the same bytes every run.
//!
//! With motion disabled no effect is retained: the caller's base frame is the
//! final frame and [`Motion::is_active`] stays false.

use std::time::Duration;

use ratatui::buffer::Buffer;
use ratatui::layout::Rect;
use tachyonfx::{Duration as FxDuration, Effect};

/// A named set of effects applied to one rendered buffer.
///
/// The key is kept so a later phase can cancel one animation without touching
/// the others; the splash itself only needs [`Motion::cancel_all`].
pub struct Motion {
    enabled: bool,
    effects: Vec<(&'static str, Effect)>,
}

impl Motion {
    /// Build a motion set; `enabled` is the `--no-motion`/environment gate.
    #[must_use]
    pub const fn new(enabled: bool) -> Self {
        Self {
            enabled,
            effects: Vec::new(),
        }
    }

    /// Whether animation is permitted at all.
    #[must_use]
    pub const fn enabled(&self) -> bool {
        self.enabled
    }

    /// Register an effect under `key`.
    ///
    /// A disabled set drops the effect immediately: there is nothing to
    /// process and the base frame stays untouched.
    pub fn add(&mut self, key: &'static str, effect: Effect) {
        if self.enabled {
            self.effects.push((key, effect));
        }
    }

    /// Advance every live effect by `dt` and paint it into `buf`.
    ///
    /// Effects that completed during this step are removed, so the next frame
    /// starts from the caller's freshly rendered base buffer. A disabled set
    /// clears its queue: every effect has completed immediately.
    pub fn process(&mut self, buf: &mut Buffer, area: Rect, dt: Duration) {
        if !self.enabled {
            self.effects.clear();
            return;
        }

        let step = FxDuration::from(dt);
        for (_, effect) in &mut self.effects {
            let _ = effect.process(step, buf, area);
        }
        self.effects.retain(|(_, effect)| !effect.done());
    }

    /// Whether at least one effect is still running.
    #[must_use]
    pub fn is_active(&self) -> bool {
        self.enabled && !self.effects.is_empty()
    }

    /// Drop every registered effect without painting anything further.
    pub fn cancel_all(&mut self) {
        self.effects.clear();
    }

    /// Number of live effects; used by tests to prove a cancelled set is empty.
    #[cfg(test)]
    fn len(&self) -> usize {
        self.effects.len()
    }
}

#[cfg(test)]
mod tests {
    use ratatui::buffer::Buffer;
    use ratatui::layout::Rect;
    use ratatui::style::Color;
    use tachyonfx::fx;

    use super::Motion;

    fn area() -> Rect {
        Rect::new(0, 0, 8, 2)
    }

    fn filled() -> Buffer {
        let mut buffer = Buffer::empty(area());
        buffer.set_string(
            0,
            0,
            "abcdefgh",
            ratatui::style::Style::new().fg(Color::White),
        );
        buffer.set_string(
            0,
            1,
            "ijklmnop",
            ratatui::style::Style::new().fg(Color::White),
        );
        buffer
    }

    #[test]
    fn motion_starts_and_finishes_an_effect_in_supplied_steps() {
        let mut motion = Motion::new(true);
        motion.add("fade", fx::fade_to_fg(Color::Red, 100));
        assert!(motion.is_active());

        let mut buffer = filled();
        motion.process(&mut buffer, area(), std::time::Duration::from_millis(0));
        assert!(motion.is_active(), "a zero step must not finish the effect");

        motion.process(&mut buffer, area(), std::time::Duration::from_millis(100));
        assert!(
            !motion.is_active(),
            "the effect completes after its duration"
        );
        assert_eq!(motion.len(), 0, "completed effects are collected");
    }

    #[test]
    fn disabled_motion_never_retains_or_paints_effects() {
        let mut motion = Motion::new(false);
        motion.add("fade", fx::fade_to_fg(Color::Red, 100));
        assert!(!motion.is_active());

        let mut buffer = filled();
        let before = buffer.clone();
        motion.process(&mut buffer, area(), std::time::Duration::from_millis(100));
        assert_eq!(
            buffer, before,
            "a disabled set must leave the base frame alone"
        );
        assert_eq!(motion.len(), 0);
    }

    #[test]
    fn cancel_all_empties_a_live_set() {
        let mut motion = Motion::new(true);
        motion.add("one", fx::fade_to_fg(Color::Red, 100));
        motion.add("two", fx::fade_to_fg(Color::Blue, 100));
        assert_eq!(motion.len(), 2);
        motion.cancel_all();
        assert!(!motion.is_active());
        assert_eq!(motion.len(), 0);
    }
}
