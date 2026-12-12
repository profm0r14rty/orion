//! Library surface shared by the `orion` binary and repository automation.
//!
//! Only the command-line definition lives here. The binary still owns every
//! command body, renderer and exit code; exposing the parser lets `xtask`
//! generate the man page and shell completions from the same clap definition
//! the shipped binary uses, with no second copy to drift.

pub mod cli;
