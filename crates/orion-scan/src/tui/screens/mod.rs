//! Full-screen views for the interactive dashboard.
//!
//! Each screen is a pure renderer: it receives the data the state machine has
//! already gathered and never reads the clock, the filesystem or the terminal
//! mode. [`scanning`] owns the progress gauge; [`error`] owns scan failures.

pub mod error;
pub mod scanning;
