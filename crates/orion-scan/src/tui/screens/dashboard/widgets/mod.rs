//! Dashboard widgets: header, tab bar, risk panel, findings table, the
//! finding detail pane with its source window, the three summary tables,
//! the Mosca what-if screen and the per-tab hint footer.
//!
//! Every widget takes its data already chosen by the screen module, styles
//! only from [`crate::ui::theme::Theme`] tokens, and sanitises every
//! attacker-controlled string through
//! [`crate::ui::sanitize::safe_display`] before it reaches the buffer.

pub mod algorithms;
pub mod code_view;
pub mod detail;
pub mod files;
pub mod findings_table;
pub mod footer;
pub mod header;
pub mod risk_panel;
pub mod rules;
pub mod summary;
pub mod tabs;
pub mod whatif;
