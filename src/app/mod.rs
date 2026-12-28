//! UI-agnostic application services shared by every frontend.
//!
//! This layer owns session/config/context/history/jobs/peers/stats use cases
//! and filesystem access. Frontends (TUI, desktop, CLI, ACP) call into `app`
//! and the engine modules; core, host, peering and app must never depend on
//! `crate::tui` or terminal libraries.
pub mod bus;
pub mod cell;
pub mod context;
pub mod controller;
pub mod history;
pub mod host;
pub mod jobs;
pub mod models;
pub mod peers;
pub mod protocol;
pub mod session;
pub mod stats;
pub mod transport;
