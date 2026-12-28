//! Local session daemon transport.
//!
//! `app::host` already speaks a transport-agnostic request/response/event
//! protocol. This module is the transport: newline-delimited JSON-RPC 2.0 over
//! a Unix domain socket under `$DOT_CODE_HOME/run/`, with a small client
//! library, single-instance lock, stale-socket cleanup, auto-spawn and
//! per-session writer leases.
pub mod rpc;

#[cfg(unix)]
pub mod client;
#[cfg(unix)]
pub mod daemon;

#[cfg(not(unix))]
pub mod client {
    use crate::app::host::{HostRequest, HostResponse};
    use crate::app::protocol::{AttachRequest, AttachResponse, EventEnvelope};
    use crate::host::Home;
    use std::time::Duration;

    pub struct Client;

    impl Client {
        pub fn connect(_home: &Home) -> Result<Self, String> {
            Err("local daemon transport is only implemented on Unix".to_string())
        }
        pub fn connect_or_spawn(_home: &Home) -> Result<Self, String> {
            Err("local daemon transport is only implemented on Unix".to_string())
        }
        pub fn request(&mut self, _request: HostRequest) -> Result<HostResponse, String> {
            Err("local daemon transport is only implemented on Unix".to_string())
        }
        pub fn attach(&mut self, _request: AttachRequest) -> Result<AttachResponse, String> {
            Err("local daemon transport is only implemented on Unix".to_string())
        }
        pub fn detach(&mut self, _session_id: &str) -> Result<(), String> {
            Err("local daemon transport is only implemented on Unix".to_string())
        }
        pub fn next_event(
            &mut self,
            _timeout: Option<Duration>,
        ) -> Result<Option<EventEnvelope>, String> {
            Err("local daemon transport is only implemented on Unix".to_string())
        }
        pub fn next_event_for(
            &mut self,
            _session_id: &str,
            _timeout: Option<Duration>,
        ) -> Result<Option<EventEnvelope>, String> {
            Err("local daemon transport is only implemented on Unix".to_string())
        }
        pub fn take_events(&mut self) -> Vec<EventEnvelope> {
            Vec::new()
        }
        pub fn take_events_for(&mut self, _session_id: &str) -> Vec<EventEnvelope> {
            Vec::new()
        }
        pub fn drain_available(&mut self) -> Vec<EventEnvelope> {
            Vec::new()
        }
        pub fn shutdown(&mut self) -> Result<(), String> {
            Err("local daemon transport is only implemented on Unix".to_string())
        }
    }

    pub fn stop_daemon(_home: &Home, _timeout: Duration) -> Result<bool, String> {
        Err("local daemon transport is only implemented on Unix".to_string())
    }

    pub fn restart_daemon(_home: &Home, _extra_dirs: &[std::path::PathBuf]) -> Result<(), String> {
        Err("local daemon transport is only implemented on Unix".to_string())
    }
}

#[cfg(not(unix))]
pub mod daemon {
    use crate::host::{Config, Home};
    use std::path::PathBuf;

    pub fn socket_path(home: &Home) -> PathBuf {
        home.root().join("run").join("dot-code.sock")
    }

    pub fn serve(_home: Home, _config: Config, _extra_dirs: Vec<PathBuf>) -> Result<(), String> {
        Err("local daemon transport is only implemented on Unix".to_string())
    }
}
