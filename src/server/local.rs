//! Local IPC transport abstraction.
//!
//! On Unix the local daemon listens on a Unix domain socket under
//! `$DOT_CODE_HOME/run/dot-code.sock`. On other platforms (and when
//! `DOT_CODE_DAEMON_TRANSPORT=tcp` is set for testing) it falls back to a TCP
//! loopback listener on an ephemeral port recorded in
//! `run/daemon.endpoint`, protected by a per-start random token written to
//! `run/daemon.token`. Both transports carry the same newline-delimited
//! JSON-RPC protocol.
use crate::host::Home;
use std::io::{self, Read, Write};
use std::net::{TcpListener, TcpStream};
use std::path::{Path, PathBuf};
use std::time::{Duration, Instant};

/// Whether the local daemon should use the TCP loopback fallback.
pub fn use_tcp() -> bool {
    #[cfg(not(unix))]
    {
        true
    }
    #[cfg(unix)]
    {
        matches!(
            std::env::var("DOT_CODE_DAEMON_TRANSPORT").as_deref(),
            Ok("tcp") | Ok("TCP")
        )
    }
}

pub fn endpoint_file(home: &Home) -> PathBuf {
    home.root().join("run").join("daemon.endpoint")
}

pub fn token_file(home: &Home) -> PathBuf {
    home.root().join("run").join("daemon.token")
}

/// Human-readable local endpoint for `home` (socket path or TCP address file).
pub fn endpoint_display(home: &Home) -> String {
    if use_tcp() {
        endpoint_file(home).display().to_string()
    } else {
        crate::server::daemon::socket_path(home)
            .display()
            .to_string()
    }
}

fn write_private(path: &Path, contents: &str) -> Result<(), String> {
    std::fs::write(path, contents)
        .map_err(|error| format!("cannot write {}: {error}", path.display()))?;
    #[cfg(unix)]
    {
        use std::os::unix::fs::PermissionsExt as _;
        let _ = std::fs::set_permissions(path, std::fs::Permissions::from_mode(0o600));
    }
    Ok(())
}

/// Read the token written by the current TCP-mode daemon.
pub fn read_token(home: &Home) -> Option<String> {
    std::fs::read_to_string(token_file(home))
        .ok()
        .map(|text| text.trim().to_string())
        .filter(|text| !text.is_empty())
}

/// Read the TCP endpoint address written by the current daemon.
fn read_endpoint(home: &Home) -> Option<String> {
    std::fs::read_to_string(endpoint_file(home))
        .ok()
        .map(|text| text.trim().to_string())
        .filter(|text| !text.is_empty())
}

/// One client connection to the local daemon.
pub enum LocalStream {
    #[cfg(unix)]
    Unix(std::os::unix::net::UnixStream),
    Tcp(TcpStream),
}

impl LocalStream {
    pub fn try_clone(&self) -> io::Result<Self> {
        match self {
            #[cfg(unix)]
            Self::Unix(stream) => stream.try_clone().map(Self::Unix),
            Self::Tcp(stream) => stream.try_clone().map(Self::Tcp),
        }
    }

    pub fn set_nonblocking(&self, nonblocking: bool) -> io::Result<()> {
        match self {
            #[cfg(unix)]
            Self::Unix(stream) => stream.set_nonblocking(nonblocking),
            Self::Tcp(stream) => stream.set_nonblocking(nonblocking),
        }
    }

    pub fn set_read_timeout(&self, timeout: Option<Duration>) -> io::Result<()> {
        match self {
            #[cfg(unix)]
            Self::Unix(stream) => stream.set_read_timeout(timeout),
            Self::Tcp(stream) => stream.set_read_timeout(timeout),
        }
    }

    pub fn set_write_timeout(&self, timeout: Option<Duration>) -> io::Result<()> {
        match self {
            #[cfg(unix)]
            Self::Unix(stream) => stream.set_write_timeout(timeout),
            Self::Tcp(stream) => stream.set_write_timeout(timeout),
        }
    }

    pub fn shutdown(&self, how: std::net::Shutdown) {
        match self {
            #[cfg(unix)]
            Self::Unix(stream) => {
                let _ = stream.shutdown(how);
            }
            Self::Tcp(stream) => {
                let _ = stream.shutdown(how);
            }
        }
    }
}

impl Read for LocalStream {
    fn read(&mut self, buf: &mut [u8]) -> io::Result<usize> {
        match self {
            #[cfg(unix)]
            Self::Unix(stream) => stream.read(buf),
            Self::Tcp(stream) => stream.read(buf),
        }
    }
}

impl Write for LocalStream {
    fn write(&mut self, buf: &[u8]) -> io::Result<usize> {
        match self {
            #[cfg(unix)]
            Self::Unix(stream) => stream.write(buf),
            Self::Tcp(stream) => stream.write(buf),
        }
    }

    fn flush(&mut self) -> io::Result<()> {
        match self {
            #[cfg(unix)]
            Self::Unix(stream) => stream.flush(),
            Self::Tcp(stream) => stream.flush(),
        }
    }
}

/// Listener for the local daemon.
pub enum LocalListener {
    #[cfg(unix)]
    Unix(std::os::unix::net::UnixListener),
    Tcp(TcpListener),
}

/// Bind the local listener for `home`. Returns the listener plus the token
/// expected from clients when the TCP loopback fallback is in use.
pub fn bind_listener(home: &Home) -> Result<(LocalListener, Option<String>), String> {
    let dir = crate::server::daemon::ensure_run_dir(home)?;
    if use_tcp() {
        // Clear stale endpoint/token files from a crashed daemon.
        let endpoint = endpoint_file(home);
        let token_path = token_file(home);
        let _ = std::fs::remove_file(&endpoint);
        let _ = std::fs::remove_file(&token_path);
        let listener = TcpListener::bind(("127.0.0.1", 0))
            .map_err(|error| format!("cannot bind TCP loopback listener: {error}"))?;
        let addr = listener
            .local_addr()
            .map_err(|error| format!("cannot read listener address: {error}"))?;
        let token = uuid::Uuid::new_v4().to_string();
        write_private(&token_path, &token)?;
        write_private(&endpoint, &addr.to_string())?;
        Ok((LocalListener::Tcp(listener), Some(token)))
    } else {
        #[cfg(unix)]
        {
            use std::os::unix::fs::PermissionsExt as _;
            let _ = dir;
            let socket = crate::server::daemon::socket_path(home);
            if socket.exists() {
                let _ = std::fs::remove_file(&socket);
            }
            let listener = std::os::unix::net::UnixListener::bind(&socket)
                .map_err(|error| format!("cannot bind {}: {error}", socket.display()))?;
            let _ = std::fs::set_permissions(&socket, std::fs::Permissions::from_mode(0o600));
            Ok((LocalListener::Unix(listener), None))
        }
        #[cfg(not(unix))]
        {
            unreachable!("non-Unix always uses the TCP loopback transport")
        }
    }
}

impl LocalListener {
    pub fn set_nonblocking(&self, nonblocking: bool) -> io::Result<()> {
        match self {
            #[cfg(unix)]
            Self::Unix(listener) => listener.set_nonblocking(nonblocking),
            Self::Tcp(listener) => listener.set_nonblocking(nonblocking),
        }
    }

    pub fn accept(&self) -> io::Result<LocalStream> {
        match self {
            #[cfg(unix)]
            Self::Unix(listener) => listener
                .accept()
                .map(|(stream, _)| LocalStream::Unix(stream)),
            Self::Tcp(listener) => listener
                .accept()
                .map(|(stream, _)| LocalStream::Tcp(stream)),
        }
    }
}

/// Connect to the local daemon for `home`, returning the stream and any
/// authentication token required by the TCP loopback transport.
pub fn connect_stream(home: &Home) -> Result<(LocalStream, Option<String>), String> {
    if use_tcp() {
        let endpoint = endpoint_file(home);
        let address = read_endpoint(home).ok_or_else(|| {
            format!(
                "cannot connect to {}: daemon endpoint not published",
                endpoint.display()
            )
        })?;
        let stream = TcpStream::connect(&address)
            .map_err(|error| format!("cannot connect to {address}: {error}"))?;
        let token = read_token(home).ok_or_else(|| {
            format!(
                "cannot connect to {address}: daemon token file {} is missing",
                token_file(home).display()
            )
        })?;
        Ok((LocalStream::Tcp(stream), Some(token)))
    } else {
        #[cfg(unix)]
        {
            let socket = crate::server::daemon::socket_path(home);
            let stream = std::os::unix::net::UnixStream::connect(&socket)
                .map_err(|error| format!("cannot connect to {}: {error}", socket.display()))?;
            Ok((LocalStream::Unix(stream), None))
        }
        #[cfg(not(unix))]
        {
            unreachable!("non-Unix always uses the TCP loopback transport")
        }
    }
}

/// Remove endpoint artifacts for `home` on daemon shutdown.
pub fn cleanup(home: &Home) {
    if use_tcp() {
        let _ = std::fs::remove_file(endpoint_file(home));
        let _ = std::fs::remove_file(token_file(home));
    }
    #[cfg(unix)]
    {
        let _ = std::fs::remove_file(crate::server::daemon::socket_path(home));
    }
}

/// Wait until the daemon for `home` accepts connections.
pub fn wait_ready(home: &Home, timeout: Duration) -> Result<(), String> {
    let deadline = Instant::now() + timeout;
    while Instant::now() < deadline {
        if connect_stream(home).is_ok() {
            return Ok(());
        }
        std::thread::sleep(Duration::from_millis(25));
    }
    if use_tcp() {
        Err(format!(
            "daemon endpoint {} not ready within {timeout:?}",
            endpoint_file(home).display()
        ))
    } else {
        Err(format!(
            "daemon socket {} not ready within {timeout:?}",
            crate::server::daemon::socket_path(home).display()
        ))
    }
}

/// Whether some process is listening at the local endpoint for `home`.
pub fn is_listening(home: &Home) -> bool {
    connect_stream(home).is_ok()
}
