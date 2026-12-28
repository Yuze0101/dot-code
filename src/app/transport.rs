//! Transport abstraction injected into the session controller so frontends can
//! drive a hosted session (e.g. through a local daemon client) without the app
//! layer depending on any concrete transport implementation.
use crate::app::host::{HostRequest, HostResponse};

/// Blocking request/response channel to a session host. Implementations are
/// thread-safe: frontends may share one connection across session tabs and a
/// background event reader.
pub trait HostTransport: Send + Sync {
    fn request(&self, request: HostRequest) -> Result<HostResponse, String>;
}
