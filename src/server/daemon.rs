//! Local session daemon: owns `SessionHost`, serves JSON-RPC lines over a
//! Unix domain socket, forwards session events to subscribers, enforces a
//! single instance per home, and cleans up stale sockets.
use crate::app::host::SessionHost;
use crate::host::{Config, Home};
use crate::server::local::{self, LocalStream};
use crate::server::rpc;
use fs2::FileExt as _;
use serde::Serialize;
use std::fs::OpenOptions;
use std::io::{BufRead, BufReader, Write};
use std::path::{Path, PathBuf};
use std::sync::mpsc::{self, Receiver};
use std::time::{Duration, Instant};

const TICK_INTERVAL: Duration = Duration::from_millis(200);
const LOOP_POLL: Duration = Duration::from_millis(10);
/// Default idle shutdown: exit when no client is connected and no session has
/// a running turn. Override with `DOT_CODE_DAEMON_IDLE_SECS`; 0 disables.
const DEFAULT_IDLE_SHUTDOWN_SECS: u64 = 300;

fn idle_shutdown_timeout() -> Option<Duration> {
    let secs = std::env::var("DOT_CODE_DAEMON_IDLE_SECS")
        .ok()
        .and_then(|value| value.trim().parse::<u64>().ok())
        .unwrap_or(DEFAULT_IDLE_SHUTDOWN_SECS);
    if secs == 0 {
        None
    } else {
        Some(Duration::from_secs(secs))
    }
}

/// Default graceful-shutdown window (seconds) while turns are still running.
/// Override with `DOT_CODE_DAEMON_SHUTDOWN_GRACE_SECS` (clamped to 0..=300).
const DEFAULT_SHUTDOWN_GRACE_SECS: u64 = 10;

fn shutdown_grace() -> Duration {
    let secs = std::env::var("DOT_CODE_DAEMON_SHUTDOWN_GRACE_SECS")
        .ok()
        .and_then(|value| value.trim().parse::<u64>().ok())
        .unwrap_or(DEFAULT_SHUTDOWN_GRACE_SECS)
        .min(300);
    Duration::from_secs(secs)
}

pub fn pid_path(home: &Home) -> PathBuf {
    run_dir(home).join("daemon.pid")
}

/// Read the pid recorded for the daemon associated with `home`.
pub fn read_pid(home: &Home) -> Option<u32> {
    std::fs::read_to_string(pid_path(home))
        .ok()
        .and_then(|text| text.trim().parse().ok())
}

/// Single-line JSON-friendly daemon status used by lifecycle commands.
#[derive(Clone, Debug, Serialize)]
pub struct DaemonStatus {
    pub running: bool,
    pub pid: Option<u32>,
    pub socket: String,
    pub version: String,
}

pub fn status(home: &Home) -> DaemonStatus {
    DaemonStatus {
        running: local::is_listening(home),
        pid: read_pid(home),
        socket: local::endpoint_display(home),
        version: env!("CARGO_PKG_VERSION").to_string(),
    }
}

pub fn run_dir(home: &Home) -> PathBuf {
    home.root().join("run")
}

pub fn socket_path(home: &Home) -> PathBuf {
    run_dir(home).join("dot-code.sock")
}

pub fn lock_path(home: &Home) -> PathBuf {
    run_dir(home).join("daemon.lock")
}

/// Serializes lifecycle operations (start/stop/restart) across processes.
pub fn lifecycle_lock_path(home: &Home) -> PathBuf {
    run_dir(home).join("daemon.lifecycle.lock")
}

pub fn ensure_run_dir(home: &Home) -> Result<PathBuf, String> {
    let dir = run_dir(home);
    std::fs::create_dir_all(&dir)
        .map_err(|error| format!("cannot create {}: {error}", dir.display()))?;
    #[cfg(unix)]
    {
        use std::os::unix::fs::PermissionsExt as _;
        let _ = std::fs::set_permissions(&dir, std::fs::Permissions::from_mode(0o700));
    }
    Ok(dir)
}

struct Connection {
    id: String,
    stream: LocalStream,
    /// True once the connection authenticated (always true for the Unix
    /// socket; TCP loopback connections must present the daemon token in
    /// their `initialize` request).
    authenticated: bool,
    state: rpc::ConnectionState,
    /// Session event subscriptions on this connection, keyed by session id.
    /// A client may attach to multiple sessions over one socket.
    subscribers: std::collections::HashMap<String, Receiver<crate::app::protocol::EventEnvelope>>,
}

fn write_line(stream: &mut LocalStream, line: &str) -> bool {
    // A subscriber that stops reading (a busy frontend, a suspended process)
    // must never stall the daemon loop for everyone else: bound the write and
    // let the caller drop the connection when it times out. Build the framed
    // line once so each event costs one write syscall rather than two.
    let _ = stream.set_write_timeout(Some(Duration::from_millis(200)));
    let mut frame = Vec::with_capacity(line.len() + 1);
    frame.extend_from_slice(line.as_bytes());
    frame.push(b'\n');
    let ok = stream.write_all(&frame).is_ok();
    let _ = stream.set_write_timeout(None);
    ok
}

/// Run the daemon until a client requests shutdown or the socket fails.
pub fn serve(home: Home, config: Config, extra_dirs: Vec<PathBuf>) -> Result<(), String> {
    let _dir = ensure_run_dir(&home)?;
    let lock = OpenOptions::new()
        .create(true)
        .read(true)
        .write(true)
        .open(lock_path(&home))
        .map_err(|error| format!("cannot open daemon lock: {error}"))?;
    lock.try_lock_exclusive()
        .map_err(|_| "daemon already running for this home".to_string())?;
    let (listener, auth_token) = local::bind_listener(&home)?;
    let _ = std::fs::write(pid_path(&home), std::process::id().to_string());
    listener
        .set_nonblocking(true)
        .map_err(|error| format!("cannot configure listener: {error}"))?;

    let mut host = SessionHost::new(home.clone(), config, extra_dirs);
    let (line_tx, line_rx) = mpsc::channel::<(String, Option<String>)>();
    let mut connections: Vec<Connection> = Vec::new();
    let mut next_conn = 1u64;
    let mut last_tick = Instant::now();
    let mut last_activity = Instant::now();
    let idle_timeout = idle_shutdown_timeout();
    let grace = shutdown_grace();
    let mut shutdown_deadline: Option<Instant> = None;

    let result = loop {
        // Accept new connections (non-blocking listener). Once shutdown has
        // begun, stop accepting so in-flight turns can drain to the grace.
        match if shutdown_deadline.is_some() {
            Err(std::io::Error::new(
                std::io::ErrorKind::WouldBlock,
                "draining",
            ))
        } else {
            listener.accept()
        } {
            Ok(stream) => {
                // On macOS/BSD, `accept()` inherits O_NONBLOCK from the
                // non-blocking listener, which would make the per-connection
                // reader thread treat "no data yet" as a disconnect. The
                // connection reader/writer use blocking I/O, so clear it.
                if let Err(error) = stream.set_nonblocking(false) {
                    eprintln!("dot-code: cannot configure client socket: {error}");
                    continue;
                }
                last_activity = Instant::now();
                let id = format!("c{next_conn}");
                next_conn += 1;
                let Ok(reader_stream) = stream.try_clone() else {
                    continue;
                };
                let tx = line_tx.clone();
                let conn_id = id.clone();
                std::thread::spawn(move || {
                    let mut reader = BufReader::new(reader_stream);
                    loop {
                        let mut line = String::new();
                        match reader.read_line(&mut line) {
                            Ok(0) | Err(_) => {
                                let _ = tx.send((conn_id.clone(), None));
                                break;
                            }
                            Ok(_) => {
                                let line = line.trim_end_matches(['\n', '\r']).to_string();
                                if tx.send((conn_id.clone(), Some(line))).is_err() {
                                    break;
                                }
                            }
                        }
                    }
                });
                connections.push(Connection {
                    id,
                    stream,
                    authenticated: auth_token.is_none(),
                    state: rpc::ConnectionState::default(),
                    subscribers: std::collections::HashMap::new(),
                });
            }
            Err(error) if error.kind() == std::io::ErrorKind::WouldBlock => {}
            Err(error) => {
                break Err(format!("accept failed: {error}"));
            }
        }

        // Handle incoming request lines / disconnects.
        while let Ok((id, line)) = line_rx.try_recv() {
            let Some(index) = connections.iter().position(|conn| conn.id == id) else {
                continue;
            };
            match line {
                Some(line) => {
                    if !connections[index].authenticated {
                        let token_ok = auth_token.as_deref().is_some_and(|expected| {
                            serde_json::from_str::<serde_json::Value>(&line)
                                .ok()
                                .is_some_and(|value| {
                                    value.get("method").and_then(|v| v.as_str())
                                        == Some(crate::app::protocol::RPC_METHOD_INITIALIZE)
                                        && value
                                            .get("params")
                                            .and_then(|params| params.get("token"))
                                            .and_then(|token| token.as_str())
                                            == Some(expected)
                                })
                        });
                        if !token_ok {
                            let id_value = serde_json::from_str::<serde_json::Value>(&line)
                                .ok()
                                .and_then(|value| value.get("id").cloned())
                                .unwrap_or(serde_json::Value::Null);
                            let response =
                                rpc::encode_response(crate::app::protocol::JsonRpcResponse::error(
                                    id_value,
                                    crate::app::protocol::RPC_SESSION_ERROR,
                                    "unauthorized: invalid daemon token",
                                ));
                            let _ = write_line(&mut connections[index].stream, &response);
                            let conn = connections.remove(index);
                            host.release_client(&conn.id);
                            for session_id in conn.subscribers.keys() {
                                host.detach_session(session_id);
                            }
                            conn.stream.shutdown(std::net::Shutdown::Both);
                            continue;
                        }
                        connections[index].authenticated = true;
                    }
                    let reply = rpc::handle_line_with_state(
                        &mut host,
                        Some(&id),
                        &mut connections[index].state,
                        &line,
                    );
                    match reply.change {
                        Some(rpc::SubscriberChange::Attach { session_id, rx }) => {
                            connections[index].subscribers.insert(session_id, rx);
                        }
                        Some(rpc::SubscriberChange::Detach { session_id }) => {
                            connections[index].subscribers.remove(&session_id);
                        }
                        None => {}
                    }
                    if let Some(response) = reply.response
                        && !write_line(&mut connections[index].stream, &response)
                    {
                        let conn = connections.remove(index);
                        host.release_client(&conn.id);
                        for session_id in conn.subscribers.keys() {
                            host.detach_session(session_id);
                        }
                        conn.stream.shutdown(std::net::Shutdown::Both);
                    }
                }
                None => {
                    let conn = connections.remove(index);
                    host.release_client(&conn.id);
                    for session_id in conn.subscribers.keys() {
                        host.detach_session(session_id);
                    }
                    conn.stream.shutdown(std::net::Shutdown::Both);
                }
            }
        }

        // Pump finished/pending worker events quickly so streaming stays snappy.
        host.drain_worker_events();

        // Periodically run the jobs/peers refresh tick.
        if last_tick.elapsed() >= TICK_INTERVAL {
            host.tick();
            last_tick = Instant::now();
        }

        // Forward queued events to every subscriber (one receiver per attached
        // session on each connection).
        let mut failed: Vec<usize> = Vec::new();
        for (index, conn) in connections.iter_mut().enumerate() {
            let mut dead = Vec::new();
            for (session_id, rx) in conn.subscribers.iter() {
                loop {
                    match rx.try_recv() {
                        Ok(envelope) => {
                            let mut ok = true;
                            for line in rpc::encode_events(&envelope) {
                                if !write_line(&mut conn.stream, &line) {
                                    ok = false;
                                    break;
                                }
                            }
                            if !ok {
                                failed.push(index);
                                break;
                            }
                        }
                        Err(std::sync::mpsc::TryRecvError::Empty) => break,
                        Err(std::sync::mpsc::TryRecvError::Disconnected) => {
                            dead.push(session_id.clone());
                            break;
                        }
                    }
                }
            }
            for session_id in dead {
                conn.subscribers.remove(&session_id);
            }
        }
        for index in failed.into_iter().rev() {
            let conn = connections.remove(index);
            host.release_client(&conn.id);
            for session_id in conn.subscribers.keys() {
                host.detach_session(session_id);
            }
            conn.stream.shutdown(std::net::Shutdown::Both);
        }

        if host.take_shutdown() && shutdown_deadline.is_none() {
            shutdown_deadline = Some(Instant::now() + grace);
        }
        if let Some(deadline) = shutdown_deadline {
            if !host.any_session_running() || Instant::now() >= deadline {
                break Ok(());
            }
        } else if let Some(timeout) = idle_timeout
            && connections.is_empty()
            && !host.any_session_running()
            && last_activity.elapsed() >= timeout
        {
            break Ok(());
        }

        std::thread::sleep(LOOP_POLL);
    };

    local::cleanup(&home);
    let _ = std::fs::remove_file(pid_path(&home));
    for conn in connections {
        conn.stream.shutdown(std::net::Shutdown::Both);
    }
    result
}

/// Wait until the daemon for `home` accepts connections.
pub fn wait_ready(home: &Home, timeout: Duration) -> Result<(), String> {
    local::wait_ready(home, timeout)
}

/// Wait until no daemon holds the single-instance lock for `home`.
pub fn wait_stopped(home: &Home, timeout: Duration) -> Result<(), String> {
    ensure_run_dir(home)?;
    let path = lock_path(home);
    let deadline = Instant::now() + timeout;
    loop {
        let lock = OpenOptions::new()
            .create(true)
            .read(true)
            .write(true)
            .open(&path)
            .map_err(|error| format!("cannot open daemon lock: {error}"))?;
        match lock.try_lock_exclusive() {
            Ok(()) => {
                let _ = fs2::FileExt::unlock(&lock);
                return Ok(());
            }
            Err(_) => {
                if Instant::now() >= deadline {
                    return Err(format!("daemon did not stop within {timeout:?}"));
                }
                std::thread::sleep(Duration::from_millis(25));
            }
        }
    }
}

#[allow(dead_code)]
pub fn socket_exists(home: &Home) -> bool {
    if local::use_tcp() {
        local::endpoint_file(home).exists()
    } else {
        Path::new(&socket_path(home)).exists()
    }
}
