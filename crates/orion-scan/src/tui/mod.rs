//! The interactive dashboard runtime for `orion tui`.
//!
//! This module tree is compiled only with the `tui` feature. It is the second
//! sanctioned writer to the terminal while the dashboard owns the screen:
//! [`terminal`] enters and restores the alternate screen, [`event`] pumps input
//! and ticks, [`keymap`] holds the binding table, [`logo`] renders the embedded
//! lockup, [`fx`] wraps the animation effects, [`splash`] plays the launch
//! timeline, [`runner`] scans on a worker thread, [`source`] reads the bounded
//! source window behind a finding, [`screens`] draws the non-splash views, and
//! [`state`] is the pure behaviour everything flows through. Everything that
//! is not the rendered screen still goes through [`crate::ui`].

pub mod event;
pub mod fx;
pub mod keymap;
pub mod logo;
pub mod runner;
pub mod screens;
pub mod source;
pub mod splash;
pub mod state;
pub mod terminal;
