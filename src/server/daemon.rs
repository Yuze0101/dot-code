//! Local session daemon: owns `SessionHost`, serves JSON-RPC lines over a
//! Unix domain socket, forwards session events to subscribers, enforces a
//! single instance per home, and cleans up stale sockets.
use crate::app::host::SessionHost;
use crate::host::{Config, Home};
use crate::server::rpc;
use fs2::FileExt as _;
use std::fs::OpenOptions;
use std::io::{BufRead, BufReader, Write};
use std::os::unix::fs::PermissionsExt;
use std::os::unix::net::{UnixListener, UnixStream};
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

pub fn run_dir(home: &Home) -> PathBuf {
    home.root().join("run")
}

pub fn socket_path(home: &Home) -> PathBuf {
    run_dir(home).join("dot-code.sock")
}

pub fn lock_path(home: &Home) -> PathBuf {
    run_dir(home).join("daemon.lock")
}

pub fn ensure_run_dir(home: &Home) -> Result<PathBuf, String> {
    let dir = run_dir(home);
    std::fs::create_dir_all(&dir)
        .map_err(|error| format!("cannot create {}: {error}", dir.display()))?;
    let _ = std::fs::set_permissions(&dir, std::fs::Permissions::from_mode(0o700));
    Ok(dir)
}

struct Connection {
    id: String,
    stream: UnixStream,
    /// Session event subscriptions on this connection, keyed by session id.
    /// A client may attach to multiple sessions over one socket.
    subscribers: std::collections::HashMap<String, Receiver<crate::app::protocol::EventEnvelope>>,
}

fn write_line(stream: &mut UnixStream, line: &str) -> bool {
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
    let socket = socket_path(&home);
    // We hold the single-instance lock, so any existing socket is stale.
    if socket.exists() {
        let _ = std::fs::remove_file(&socket);
    }
    let listener = UnixListener::bind(&socket)
        .map_err(|error| format!("cannot bind {}: {error}", socket.display()))?;
    let _ = std::fs::set_permissions(&socket, std::fs::Permissions::from_mode(0o600));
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

    let result = loop {
        // Accept new connections (non-blocking listener).
        match listener.accept() {
            Ok((stream, _)) => {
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
                    let (response, change) = rpc::handle_line_dispatch(&mut host, Some(&id), &line);
                    match change {
                        Some(rpc::SubscriberChange::Attach { session_id, rx }) => {
                            connections[index].subscribers.insert(session_id, rx);
                        }
                        Some(rpc::SubscriberChange::Detach { session_id }) => {
                            connections[index].subscribers.remove(&session_id);
                        }
                        None => {}
                    }
                    if !write_line(&mut connections[index].stream, &response) {
                        let conn = connections.remove(index);
                        host.release_client(&conn.id);
                    }
                }
                None => {
                    let conn = connections.remove(index);
                    host.release_client(&conn.id);
                    for session_id in conn.subscribers.keys() {
                        host.detach_session(session_id);
                    }
                    let _ = conn.stream.shutdown(std::net::Shutdown::Both);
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
                            if !write_line(&mut conn.stream, &rpc::encode_event(&envelope)) {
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
            let _ = conn.stream.shutdown(std::net::Shutdown::Both);
        }

        if host.take_shutdown() {
            break Ok(());
        }
        if let Some(timeout) = idle_timeout
            && connections.is_empty()
            && !host.any_session_running()
            && last_activity.elapsed() >= timeout
        {
            break Ok(());
        }

        std::thread::sleep(LOOP_POLL);
    };

    let _ = std::fs::remove_file(&socket);
    for conn in connections {
        let _ = conn.stream.shutdown(std::net::Shutdown::Both);
    }
    result
}

/// Wait until the daemon for `home` accepts connections.
pub fn wait_ready(home: &Home, timeout: Duration) -> Result<(), String> {
    let deadline = Instant::now() + timeout;
    while Instant::now() < deadline {
        if UnixStream::connect(socket_path(home)).is_ok() {
            return Ok(());
        }
        std::thread::sleep(Duration::from_millis(25));
    }
    Err(format!(
        "daemon socket {} not ready within {timeout:?}",
        socket_path(home).display()
    ))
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
    Path::new(&socket_path(home)).exists()
}
