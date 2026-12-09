//! Dashboard widgets: header, tab bar, risk panel, findings table.
//!
//! Every widget takes its data already chosen by the screen module, styles
//! only from [`crate::ui::theme::Theme`] tokens, and sanitises every
//! attacker-controlled string through
//! [`crate::ui::sanitize::safe_display`] before it reaches the buffer.

pub mod findings_table;
pub mod header;
pub mod risk_panel;
pub mod tabs;
