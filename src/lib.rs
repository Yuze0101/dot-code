//! Dot Code: a token-efficient coding agent harness with a TUI, an ACP v1
//! server and pluggable Bash / JavaScript / SQL code modes.
//!
//! The crate ships the `dot-code` command and its three worker executables
//! (`dot-code-bash`, `dot-code-javascript`, `dot-code-sql`) from one package.

pub mod acp;
pub mod app;
pub mod cli;
pub mod core;
pub mod host;
pub mod model;
pub mod peering;
pub mod present;
pub mod protocol;
pub mod runtime;
pub mod server;
#[cfg(feature = "tui")]
pub mod tui;
pub mod workers;
