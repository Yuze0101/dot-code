//! Local session daemon transport.
//!
//! `app::host` already speaks a transport-agnostic request/response/event
//! protocol. This module is the transport: newline-delimited JSON-RPC 2.0 over
//! a Unix domain socket under `$DOT_CODE_HOME/run/`, with a small client
//! library, single-instance lock, stale-socket cleanup, auto-spawn and
//! per-session writer leases.
pub mod embedded;
pub mod rpc;

use crate::app::host::{HostRequest, HostResponse};
use crate::app::protocol::{AttachRequest, AttachResponse, EventEnvelope, JsonRpcError};
use std::time::Duration;

/// Uniform client surface shared by the external daemon socket client and the
/// in-process embedded server client. Frontends program against this so the
/// embedded fallback and the daemon speak the same operations.
pub trait AppServerClient: Send {
    fn request(&mut self, request: HostRequest) -> Result<HostResponse, JsonRpcError>;
    fn attach(&mut self, request: AttachRequest) -> Result<AttachResponse, JsonRpcError>;
    fn detach(&mut self, session_id: &str) -> Result<(), JsonRpcError>;
    fn next_event(&mut self, timeout: Option<Duration>) -> Result<Option<EventEnvelope>, String>;
    fn next_event_for(
        &mut self,
        session_id: &str,
        timeout: Option<Duration>,
    ) -> Result<Option<EventEnvelope>, String>;
    fn take_events(&mut self) -> Vec<EventEnvelope>;
    fn take_events_for(&mut self, session_id: &str) -> Vec<EventEnvelope>;
    fn drain_available(&mut self) -> Vec<EventEnvelope>;
    fn shutdown(&mut self) -> Result<(), String>;
}

pub mod client;
pub mod daemon;
pub mod local;
pub mod remote;
