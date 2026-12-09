//! Full-screen views for the interactive dashboard.
//!
//! Each screen is a pure renderer: it receives the data the state machine has
//! already gathered and never reads the clock, the filesystem or the terminal
//! mode. [`scanning`] owns the progress gauge; [`error`] owns scan failures;
//! [`dashboard`] owns the results main screen with its tabs, risk panel and
//! findings table.

pub mod dashboard;
pub mod error;
pub mod overlay;
pub mod scanning;
