//! Remote app-server transport: newline-free JSON-RPC messages over WebSocket
//! (RFC 6455) with HTTP token authentication and a `/healthz` endpoint.
//!
//! The protocol payloads are identical to the local daemon (`initialize`,
//! `host.request`, `session/event` notifications and the Codex-style
//! `thread/*` / `turn/*` methods). The WebSocket framing and SHA-1 accept
//! computation are implemented locally so no async or WebSocket dependency is
//! required.
use crate::app::host::{HostRequest, HostResponse, SessionHost};
use crate::app::protocol::{
    AttachRequest, AttachResponse, EventEnvelope, JSONRPC_VERSION, JsonRpcError, JsonRpcRequest,
    JsonRpcResponse, RPC_INTERNAL_ERROR, RPC_METHOD_INITIALIZE, RPC_METHOD_INITIALIZED,
    RPC_METHOD_REQUEST, ServerInfo,
};
use crate::host::{Config, Home};
use crate::server::AppServerClient;
use crate::server::rpc::{self, ConnectionState, SubscriberChange};
use base64::Engine as _;
use std::collections::{HashMap, VecDeque};
use std::io::{BufReader, Read, Write};
use std::net::{SocketAddr, TcpListener, TcpStream};
use std::path::PathBuf;
use std::sync::Arc;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::mpsc::{self, Receiver, RecvTimeoutError, Sender, TryRecvError};
use std::thread::{self, JoinHandle};
use std::time::{Duration, Instant};

const WS_GUID: &str = "258EAFA5-E914-47DA-95CA-C5AB0DC85B11";
const HANDSHAKE_TIMEOUT: Duration = Duration::from_secs(5);
const SERVER_POLL: Duration = Duration::from_millis(20);
const TICK_INTERVAL: Duration = Duration::from_millis(200);

fn sha1(data: &[u8]) -> [u8; 20] {
    let mut h: [u32; 5] = [
        0x6745_2301,
        0xEFCD_AB89,
        0x98BA_DCFE,
        0x1032_5476,
        0xC3D2_E1F0,
    ];
    let bit_len = (data.len() as u64).wrapping_mul(8);
    let mut message = data.to_vec();
    message.push(0x80);
    while message.len() % 64 != 56 {
        message.push(0);
    }
    message.extend_from_slice(&bit_len.to_be_bytes());
    for chunk in message.chunks_exact(64) {
        let mut w = [0u32; 80];
        for (index, word) in w.iter_mut().take(16).enumerate() {
            *word = u32::from_be_bytes([
                chunk[4 * index],
                chunk[4 * index + 1],
                chunk[4 * index + 2],
                chunk[4 * index + 3],
            ]);
        }
        for index in 16..80 {
            w[index] = (w[index - 3] ^ w[index - 8] ^ w[index - 14] ^ w[index - 16]).rotate_left(1);
        }
        let (mut a, mut b, mut c, mut d, mut e) = (h[0], h[1], h[2], h[3], h[4]);
        for (index, word) in w.iter().enumerate() {
            let (f, k) = match index {
                0..=19 => ((b & c) | ((!b) & d), 0x5A82_7999),
                20..=39 => (b ^ c ^ d, 0x6ED9_EBA1),
                40..=59 => ((b & c) | (b & d) | (c & d), 0x8F1B_BCDC),
                _ => (b ^ c ^ d, 0xCA62_C1D6),
            };
            let temp = a
                .rotate_left(5)
                .wrapping_add(f)
                .wrapping_add(e)
                .wrapping_add(k)
                .wrapping_add(*word);
            e = d;
            d = c;
            c = b.rotate_left(30);
            b = a;
            a = temp;
        }
        h[0] = h[0].wrapping_add(a);
        h[1] = h[1].wrapping_add(b);
        h[2] = h[2].wrapping_add(c);
        h[3] = h[3].wrapping_add(d);
        h[4] = h[4].wrapping_add(e);
    }
    let mut out = [0u8; 20];
    for (index, word) in h.iter().enumerate() {
        out[4 * index..4 * index + 4].copy_from_slice(&word.to_be_bytes());
    }
    out
}

fn ws_accept(key: &str) -> String {
    let mut input = key.as_bytes().to_vec();
    input.extend_from_slice(WS_GUID.as_bytes());
    base64::engine::general_purpose::STANDARD.encode(sha1(&input))
}

fn encode_frame(opcode: u8, payload: &[u8], mask: Option<[u8; 4]>) -> Vec<u8> {
    let mut out = Vec::with_capacity(payload.len() + 14);
    out.push(0x80 | (opcode & 0x0f));
    let mask_bit = if mask.is_some() { 0x80 } else { 0x00 };
    let len = payload.len();
    if len < 126 {
        out.push(mask_bit | len as u8);
    } else if len <= u16::MAX as usize {
        out.push(mask_bit | 126);
        out.extend_from_slice(&(len as u16).to_be_bytes());
    } else {
        out.push(mask_bit | 127);
        out.extend_from_slice(&(len as u64).to_be_bytes());
    }
    match mask {
        Some(key) => {
            out.extend_from_slice(&key);
            for (index, byte) in payload.iter().enumerate() {
                out.push(byte ^ key[index % 4]);
            }
        }
        None => out.extend_from_slice(payload),
    }
    out
}

fn read_exact_or_eof<R: Read>(reader: &mut R, buf: &mut [u8]) -> Result<bool, String> {
    let mut filled = 0;
    while filled < buf.len() {
        match reader.read(&mut buf[filled..]) {
            Ok(0) => {
                return if filled == 0 {
                    Ok(false)
                } else {
                    Err("unexpected EOF in WebSocket frame".to_string())
                };
            }
            Ok(count) => filled += count,
            Err(error) if error.kind() == std::io::ErrorKind::Interrupted => continue,
            Err(error) => return Err(format!("remote read failed: {error}")),
        }
    }
    Ok(true)
}

/// Read one WebSocket frame, returning `(fin, opcode, payload)`.
fn read_frame<R: Read>(reader: &mut R) -> Result<Option<(bool, u8, Vec<u8>)>, String> {
    let mut header = [0u8; 2];
    if !read_exact_or_eof(reader, &mut header)? {
        return Ok(None);
    }
    let fin = header[0] & 0x80 != 0;
    let opcode = header[0] & 0x0f;
    let masked = header[1] & 0x80 != 0;
    let mut len = (header[1] & 0x7f) as u64;
    if len == 126 {
        let mut ext = [0u8; 2];
        read_exact_or_eof(reader, &mut ext)?;
        len = u16::from_be_bytes(ext) as u64;
    } else if len == 127 {
        let mut ext = [0u8; 8];
        read_exact_or_eof(reader, &mut ext)?;
        len = u64::from_be_bytes(ext);
    }
    if len > 16 * 1024 * 1024 {
        return Err("WebSocket frame too large".to_string());
    }
    let mask = if masked {
        let mut key = [0u8; 4];
        read_exact_or_eof(reader, &mut key)?;
        Some(key)
    } else {
        None
    };
    let mut payload = vec![0u8; len as usize];
    if !payload.is_empty() {
        read_exact_or_eof(reader, &mut payload)?;
    }
    if let Some(key) = mask {
        for (index, byte) in payload.iter_mut().enumerate() {
            *byte ^= key[index % 4];
        }
    }
    Ok(Some((fin, opcode, payload)))
}

fn write_ws_text(stream: &mut TcpStream, text: &str) -> bool {
    let _ = stream.set_write_timeout(Some(Duration::from_millis(500)));
    let frame = encode_frame(0x1, text.as_bytes(), None);
    let ok = stream.write_all(&frame).is_ok();
    let _ = stream.set_write_timeout(None);
    ok
}

fn write_ws_control(stream: &mut TcpStream, opcode: u8, payload: &[u8]) -> bool {
    let _ = stream.set_write_timeout(Some(Duration::from_millis(500)));
    let frame = encode_frame(opcode, payload, None);
    let ok = stream.write_all(&frame).is_ok();
    let _ = stream.set_write_timeout(None);
    ok
}

fn http_response(stream: &mut TcpStream, status: &str, body: &str) -> bool {
    let response = format!(
        "HTTP/1.1 {status}\r\nContent-Type: application/json\r\nContent-Length: {}\r\nConnection: close\r\n\r\n{body}",
        body.len()
    );
    let _ = stream.set_write_timeout(Some(Duration::from_secs(2)));
    stream.write_all(response.as_bytes()).is_ok()
}

fn header_value<'a>(headers: &'a [(String, String)], name: &str) -> Option<&'a str> {
    headers
        .iter()
        .find(|(key, _)| key.eq_ignore_ascii_case(name))
        .map(|(_, value)| value.as_str())
}

fn read_http_request(
    stream: &mut TcpStream,
) -> Result<(String, String, Vec<(String, String)>), String> {
    let _ = stream.set_read_timeout(Some(HANDSHAKE_TIMEOUT));
    let mut request = Vec::new();
    let mut byte = [0u8; 1];
    while request.len() < 16 * 1024 {
        match stream.read(&mut byte) {
            Ok(0) => break,
            Ok(_) => {
                request.push(byte[0]);
                if request.ends_with(b"\r\n\r\n") {
                    break;
                }
            }
            Err(error) => return Err(format!("handshake read failed: {error}")),
        }
    }
    let _ = stream.set_read_timeout(None);
    let text = String::from_utf8_lossy(&request);
    let mut lines = text.split("\r\n");
    let first = lines.next().unwrap_or("");
    let mut parts = first.split_whitespace();
    let method = parts.next().unwrap_or("").to_string();
    let path = parts.next().unwrap_or("/").to_string();
    let headers = lines
        .filter(|line| !line.is_empty())
        .filter_map(|line| {
            let (key, value) = line.split_once(':')?;
            Some((key.trim().to_string(), value.trim().to_string()))
        })
        .collect();
    Ok((method, path, headers))
}

/// Token lookup from `Authorization: Bearer` or the `token` query parameter.
fn request_token(path: &str, headers: &[(String, String)]) -> Option<String> {
    if let Some(auth) = header_value(headers, "authorization") {
        if let Some(token) = auth
            .strip_prefix("Bearer ")
            .or_else(|| auth.strip_prefix("bearer "))
        {
            return Some(token.trim().to_string());
        }
    }
    path.split_once('?').and_then(|(_, query)| {
        query.split('&').find_map(|pair| {
            let (key, value) = pair.split_once('=')?;
            (key == "token").then(|| value.to_string())
        })
    })
}

enum ConnEvent {
    Line(String),
    Ping(Vec<u8>),
    Closed,
}

struct RemoteConnection {
    id: String,
    stream: TcpStream,
    state: ConnectionState,
    subscribers: HashMap<String, Receiver<EventEnvelope>>,
}

fn reader_loop(stream: TcpStream, conn_id: String, tx: Sender<(String, ConnEvent)>) {
    let mut reader = BufReader::new(stream);
    let mut fragmented: Option<(u8, Vec<u8>)> = None;
    loop {
        match read_frame(&mut reader) {
            Ok(None) => {
                let _ = tx.send((conn_id, ConnEvent::Closed));
                break;
            }
            Ok(Some((fin, opcode, payload))) => match opcode {
                0x1 | 0x2 | 0x0 => {
                    let (message_opcode, buffer) = match (&mut fragmented, opcode) {
                        (Some((existing_opcode, buffer)), 0x0) => {
                            buffer.extend_from_slice(&payload);
                            (*existing_opcode, std::mem::take(buffer))
                        }
                        _ => (opcode, payload),
                    };
                    if !fin {
                        fragmented = Some((message_opcode, buffer));
                        continue;
                    }
                    fragmented = None;
                    if message_opcode == 0x1 {
                        let text = String::from_utf8_lossy(&buffer).into_owned();
                        if tx.send((conn_id.clone(), ConnEvent::Line(text))).is_err() {
                            break;
                        }
                    }
                }
                0x8 => {
                    let _ = tx.send((conn_id.clone(), ConnEvent::Closed));
                    break;
                }
                0x9 => {
                    if tx
                        .send((conn_id.clone(), ConnEvent::Ping(payload)))
                        .is_err()
                    {
                        break;
                    }
                }
                0xA => {}
                _ => {}
            },
            Err(_) => {
                let _ = tx.send((conn_id, ConnEvent::Closed));
                break;
            }
        }
    }
}

/// Running remote app-server. Drop stops the accept loop.
pub struct RemoteServer {
    addr: SocketAddr,
    stop: Arc<AtomicBool>,
    join: Option<JoinHandle<Result<(), String>>>,
}

impl RemoteServer {
    /// Start a remote app-server on `bind` (for example `127.0.0.1:0`).
    /// Every WebSocket connection must present `token`.
    pub fn start(
        bind: &str,
        token: String,
        home: Home,
        config: Config,
        extra_dirs: Vec<PathBuf>,
    ) -> Result<Self, String> {
        if token.is_empty() {
            return Err("remote server requires a non-empty token".to_string());
        }
        let listener = TcpListener::bind(bind)
            .map_err(|error| format!("cannot bind remote listener on {bind}: {error}"))?;
        let addr = listener
            .local_addr()
            .map_err(|error| format!("cannot read remote listener address: {error}"))?;
        listener
            .set_nonblocking(true)
            .map_err(|error| format!("cannot configure remote listener: {error}"))?;
        let stop = Arc::new(AtomicBool::new(false));
        let stop_flag = stop.clone();
        let join = thread::Builder::new()
            .name("dot-code-remote-server".to_string())
            .spawn(move || server_loop(listener, token, home, config, extra_dirs, stop_flag))
            .map_err(|error| format!("cannot spawn remote server: {error}"))?;
        Ok(Self {
            addr,
            stop,
            join: Some(join),
        })
    }

    /// Actual bound address (useful when binding port 0).
    pub fn local_addr(&self) -> SocketAddr {
        self.addr
    }

    /// Wait until the server exits (shutdown request or `stop()`).
    pub fn wait(mut self) -> Result<(), String> {
        let join = self.join.take();
        match join {
            Some(join) => join
                .join()
                .map_err(|_| "remote server thread panicked".to_string())?,
            None => Ok(()),
        }
    }

    /// Ask the accept loop to stop and wait for it to finish.
    pub fn shutdown(&mut self) {
        self.stop.store(true, Ordering::SeqCst);
        if let Some(join) = self.join.take() {
            let _ = join.join();
        }
    }
}

impl Drop for RemoteServer {
    fn drop(&mut self) {
        self.shutdown();
    }
}

/// Blocking remote server helper (used by `dot-code daemon --listen`).
pub fn serve_remote(
    bind: &str,
    token: String,
    home: Home,
    config: Config,
    extra_dirs: Vec<PathBuf>,
) -> Result<(), String> {
    let server = RemoteServer::start(bind, token, home, config, extra_dirs)?;
    server.wait()
}

fn server_loop(
    listener: TcpListener,
    token: String,
    home: Home,
    config: Config,
    extra_dirs: Vec<PathBuf>,
    stop: Arc<AtomicBool>,
) -> Result<(), String> {
    let mut host = SessionHost::new(home, config, extra_dirs);
    let (event_tx, event_rx) = mpsc::channel::<(String, ConnEvent)>();
    let mut connections: Vec<RemoteConnection> = Vec::new();
    let mut next_conn = 1u64;
    let mut last_tick = Instant::now();
    let health_info = {
        let (info, _) = host.server_info();
        info
    };

    let result = loop {
        if stop.load(Ordering::SeqCst) {
            break Ok(());
        }
        match listener.accept() {
            Ok((mut stream, _)) => {
                let _ = stream.set_nonblocking(false);
                let Ok((method, path, headers)) = read_http_request(&mut stream) else {
                    let _ =
                        http_response(&mut stream, "400 Bad Request", r#"{"error":"bad request"}"#);
                    continue;
                };
                let path_only = path.split('?').next().unwrap_or("/");
                if method == "GET" && path_only == "/healthz" {
                    let body = serde_json::json!({
                        "status": "ok",
                        "name": health_info.name,
                        "version": health_info.version,
                        "protocolVersion": health_info.protocol_version,
                    })
                    .to_string();
                    let _ = http_response(&mut stream, "200 OK", &body);
                    let _ = stream.shutdown(std::net::Shutdown::Both);
                    continue;
                }
                let upgrade = header_value(&headers, "upgrade")
                    .is_some_and(|value| value.eq_ignore_ascii_case("websocket"));
                let key = header_value(&headers, "sec-websocket-key").map(ToString::to_string);
                if method != "GET" || !upgrade || key.is_none() {
                    let _ = http_response(
                        &mut stream,
                        "426 Upgrade Required",
                        r#"{"error":"websocket upgrade required"}"#,
                    );
                    continue;
                }
                if request_token(&path, &headers).as_deref() != Some(token.as_str()) {
                    let _ = http_response(
                        &mut stream,
                        "401 Unauthorized",
                        r#"{"error":"unauthorized"}"#,
                    );
                    continue;
                }
                let key = key.unwrap_or_default();
                let accept = ws_accept(&key);
                let response = format!(
                    "HTTP/1.1 101 Switching Protocols\r\nUpgrade: websocket\r\nConnection: Upgrade\r\nSec-WebSocket-Accept: {accept}\r\n\r\n"
                );
                if stream.write_all(response.as_bytes()).is_err() {
                    continue;
                }
                let id = format!("r{next_conn}");
                next_conn += 1;
                let Ok(reader_stream) = stream.try_clone() else {
                    continue;
                };
                let tx = event_tx.clone();
                let conn_id = id.clone();
                thread::spawn(move || reader_loop(reader_stream, conn_id, tx));
                connections.push(RemoteConnection {
                    id,
                    stream,
                    state: ConnectionState::default(),
                    subscribers: HashMap::new(),
                });
            }
            Err(error) if error.kind() == std::io::ErrorKind::WouldBlock => {}
            Err(error) => break Err(format!("remote accept failed: {error}")),
        }

        while let Ok((id, event)) = event_rx.try_recv() {
            let Some(index) = connections.iter().position(|conn| conn.id == id) else {
                continue;
            };
            match event {
                ConnEvent::Ping(payload) => {
                    write_ws_control(&mut connections[index].stream, 0xA, &payload);
                }
                ConnEvent::Closed => {
                    let conn = connections.remove(index);
                    host.release_client(&conn.id);
                    for session_id in conn.subscribers.keys() {
                        host.detach_session(session_id);
                    }
                    let _ = conn.stream.shutdown(std::net::Shutdown::Both);
                }
                ConnEvent::Line(line) => {
                    let reply = rpc::handle_line_with_state(
                        &mut host,
                        Some(&id),
                        &mut connections[index].state,
                        &line,
                    );
                    match reply.change {
                        Some(SubscriberChange::Attach { session_id, rx }) => {
                            connections[index].subscribers.insert(session_id, rx);
                        }
                        Some(SubscriberChange::Detach { session_id }) => {
                            connections[index].subscribers.remove(&session_id);
                        }
                        None => {}
                    }
                    if let Some(response) = reply.response
                        && !write_ws_text(&mut connections[index].stream, &response)
                    {
                        let conn = connections.remove(index);
                        host.release_client(&conn.id);
                        for session_id in conn.subscribers.keys() {
                            host.detach_session(session_id);
                        }
                        let _ = conn.stream.shutdown(std::net::Shutdown::Both);
                    }
                }
            }
        }

        host.drain_worker_events();
        if last_tick.elapsed() >= TICK_INTERVAL {
            host.tick();
            last_tick = Instant::now();
        }

        let mut failed: Vec<usize> = Vec::new();
        for (index, conn) in connections.iter_mut().enumerate() {
            let mut dead = Vec::new();
            for (session_id, rx) in conn.subscribers.iter() {
                loop {
                    match rx.try_recv() {
                        Ok(envelope) => {
                            let mut ok = true;
                            for line in rpc::encode_events(&envelope) {
                                if !write_ws_text(&mut conn.stream, &line) {
                                    ok = false;
                                    break;
                                }
                            }
                            if !ok {
                                failed.push(index);
                                break;
                            }
                        }
                        Err(TryRecvError::Empty) => break,
                        Err(TryRecvError::Disconnected) => {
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
        thread::sleep(SERVER_POLL);
    };
    for conn in connections {
        let _ = conn.stream.shutdown(std::net::Shutdown::Both);
    }
    result
}

/// Client connection to a remote WebSocket app-server. Mirrors the local
/// daemon `Client` API (request/attach/detach/next_event*/take_events/...).
pub struct RemoteClient {
    writer: TcpStream,
    rx: Receiver<Result<String, String>>,
    next_id: u64,
    incoming: VecDeque<EventEnvelope>,
    pending_responses: VecDeque<JsonRpcResponse>,
    closed: bool,
}

fn parse_ws_url(url: &str) -> Result<(String, String), String> {
    if let Some(rest) = url.strip_prefix("wss://") {
        return Err(format!(
            "secure WebSocket (wss://) is not supported by the built-in client: {rest}"
        ));
    }
    let rest = url
        .strip_prefix("ws://")
        .or_else(|| url.strip_prefix("http://"))
        .unwrap_or(url);
    let (host_port, path) = match rest.split_once('/') {
        Some((host, path)) => (host, format!("/{path}")),
        None => (rest, "/ws".to_string()),
    };
    let host_port = if host_port.contains(':') {
        host_port.to_string()
    } else {
        format!("{host_port}:80")
    };
    Ok((host_port, path))
}

impl RemoteClient {
    /// Connect to a remote app-server at `ws://host:port/ws` (or a bare
    /// `host:port`), authenticating with `token`.
    pub fn connect(url: &str, token: Option<&str>) -> Result<Self, String> {
        let (host_port, path) = parse_ws_url(url)?;
        let mut stream = TcpStream::connect(&host_port)
            .map_err(|error| format!("cannot connect to remote server {url}: {error}"))?;
        let random = uuid::Uuid::new_v4();
        let key = base64::engine::general_purpose::STANDARD.encode(&random.as_bytes()[..16]);
        let mut request = format!(
            "GET {path} HTTP/1.1\r\nHost: {host_port}\r\nUpgrade: websocket\r\nConnection: Upgrade\r\nSec-WebSocket-Key: {key}\r\nSec-WebSocket-Version: 13\r\n"
        );
        if let Some(token) = token.filter(|token| !token.is_empty()) {
            request.push_str(&format!("Authorization: Bearer {token}\r\n"));
        }
        request.push_str("\r\n");
        stream
            .write_all(request.as_bytes())
            .map_err(|error| format!("cannot send remote handshake: {error}"))?;

        // Read the HTTP upgrade response.
        let _ = stream.set_read_timeout(Some(HANDSHAKE_TIMEOUT));
        let mut response = Vec::new();
        let mut byte = [0u8; 1];
        while response.len() < 16 * 1024 {
            match stream.read(&mut byte) {
                Ok(0) => break,
                Ok(_) => {
                    response.push(byte[0]);
                    if response.ends_with(b"\r\n\r\n") {
                        break;
                    }
                }
                Err(error) => {
                    return Err(format!("remote handshake read failed: {error}"));
                }
            }
        }
        let _ = stream.set_read_timeout(None);
        let text = String::from_utf8_lossy(&response);
        let mut lines = text.split("\r\n");
        let status_line = lines.next().unwrap_or("");
        if !status_line.contains(" 101 ") {
            let status = status_line.trim().to_string();
            return Err(format!(
                "remote server rejected connection ({}): {}",
                status,
                lines.next().unwrap_or("").trim()
            ));
        }
        let headers: Vec<(String, String)> = lines
            .filter(|line| !line.is_empty())
            .filter_map(|line| {
                let (key, value) = line.split_once(':')?;
                Some((key.trim().to_string(), value.trim().to_string()))
            })
            .collect();
        let expected = ws_accept(&key);
        if let Some(actual) = header_value(&headers, "sec-websocket-accept")
            && actual != expected
        {
            return Err("remote server returned an invalid Sec-WebSocket-Accept".to_string());
        }

        let reader_stream = stream
            .try_clone()
            .map_err(|error| format!("cannot clone remote stream: {error}"))?;
        let (tx, rx) = mpsc::channel::<Result<String, String>>();
        thread::spawn(move || {
            let mut reader = BufReader::new(reader_stream);
            let mut fragmented: Option<(u8, Vec<u8>)> = None;
            loop {
                match read_frame(&mut reader) {
                    Ok(None) => {
                        let _ = tx.send(Err("remote server closed the connection".to_string()));
                        break;
                    }
                    Ok(Some((fin, opcode, payload))) => match opcode {
                        0x1 | 0x2 | 0x0 => {
                            let (message_opcode, buffer) = match (&mut fragmented, opcode) {
                                (Some((existing_opcode, buffer)), 0x0) => {
                                    buffer.extend_from_slice(&payload);
                                    (*existing_opcode, std::mem::take(buffer))
                                }
                                _ => (opcode, payload),
                            };
                            if !fin {
                                fragmented = Some((message_opcode, buffer));
                                continue;
                            }
                            fragmented = None;
                            if message_opcode == 0x1 {
                                let text = String::from_utf8_lossy(&buffer).into_owned();
                                if tx.send(Ok(text)).is_err() {
                                    break;
                                }
                            }
                        }
                        0x8 => {
                            let _ = tx.send(Err("remote server closed the connection".to_string()));
                            break;
                        }
                        0x9 => {
                            // Best-effort pong; a request may be waiting, so
                            // ignore ping failures here.
                        }
                        _ => {}
                    },
                    Err(error) => {
                        let _ = tx.send(Err(error));
                        break;
                    }
                }
            }
        });

        let mut client = Self {
            writer: stream,
            rx,
            next_id: 1,
            incoming: VecDeque::new(),
            pending_responses: VecDeque::new(),
            closed: false,
        };
        client.handshake()?;
        Ok(client)
    }

    fn write_text(&mut self, text: &str) -> Result<(), String> {
        let mask = uuid::Uuid::new_v4();
        let bytes = mask.as_bytes();
        let frame = encode_frame(
            0x1,
            text.as_bytes(),
            Some([bytes[0], bytes[1], bytes[2], bytes[3]]),
        );
        self.writer
            .write_all(&frame)
            .and_then(|()| self.writer.flush())
            .map_err(|error| format!("remote write failed: {error}"))
    }

    fn handshake(&mut self) -> Result<(), String> {
        let line = serde_json::json!({
            "jsonrpc": JSONRPC_VERSION,
            "id": 0,
            "method": RPC_METHOD_INITIALIZE,
            "params": {
                "clientInfo": {
                    "name": "dot-code-remote-client",
                    "version": env!("CARGO_PKG_VERSION"),
                },
                "capabilities": { "experimentalApi": true }
            }
        })
        .to_string();
        self.write_text(&line)?;
        loop {
            let line = self
                .recv_line(None)?
                .ok_or_else(|| "remote server returned no initialize response".to_string())?;
            let value: serde_json::Value = serde_json::from_str(line.trim())
                .map_err(|error| format!("invalid initialize response: {error}"))?;
            if value.get("method").is_some() {
                if let Ok(Some(envelope)) = rpc::parse_event(line.trim()) {
                    self.incoming.push_back(envelope);
                }
                continue;
            }
            if let Some(error) = value.get("error") {
                return Err(format!("remote server rejected initialize: {error}"));
            }
            break;
        }
        let initialized = serde_json::json!({
            "jsonrpc": JSONRPC_VERSION,
            "method": RPC_METHOD_INITIALIZED,
        })
        .to_string();
        self.write_text(&initialized)?;
        Ok(())
    }

    fn recv_line(&mut self, timeout: Option<Duration>) -> Result<Option<String>, String> {
        let outcome = match timeout {
            Some(timeout) => self.rx.recv_timeout(timeout),
            None => self.rx.recv().map_err(|_| RecvTimeoutError::Disconnected),
        };
        match outcome {
            Ok(Ok(line)) => Ok(Some(line)),
            Ok(Err(error)) => Err(error),
            Err(RecvTimeoutError::Timeout) => Ok(None),
            Err(RecvTimeoutError::Disconnected) => {
                Err("remote server closed the connection".to_string())
            }
        }
    }

    /// Buffer a server message: events go to `incoming`, responses to
    /// `pending_responses`. Returns false for ignored notifications.
    fn absorb(&mut self, line: &str) -> bool {
        let trimmed = line.trim();
        if let Ok(value) = serde_json::from_str::<serde_json::Value>(trimmed) {
            if value.get("method").is_some() {
                if let Ok(Some(envelope)) = rpc::parse_event(trimmed) {
                    self.incoming.push_back(envelope);
                }
                return false;
            }
            if let Ok(response) = serde_json::from_str::<JsonRpcResponse>(trimmed) {
                self.pending_responses.push_back(response);
                return false;
            }
        }
        false
    }

    pub fn request(&mut self, request: HostRequest) -> Result<HostResponse, JsonRpcError> {
        let id = self.next_id;
        self.next_id += 1;
        let line = JsonRpcRequest::new(id, RPC_METHOD_REQUEST, request)
            .ok()
            .and_then(|request| serde_json::to_string(&request).ok())
            .unwrap_or_default();
        self.write_text(&line).map_err(internal_error)?;
        let id_value = serde_json::Value::from(id);
        loop {
            if let Some(position) = self
                .pending_responses
                .iter()
                .position(|response| response.id == id_value)
            {
                let response = self.pending_responses.remove(position).unwrap();
                return match (response.result, response.error) {
                    (_, Some(error)) => Err(error),
                    (Some(result), None) => serde_json::from_value::<HostResponse>(result)
                        .map_err(|error| internal_error(format!("invalid response: {error}"))),
                    (None, None) => Ok(HostResponse::Done),
                };
            }
            let line = self
                .recv_line(None)
                .map_err(internal_error)?
                .unwrap_or_default();
            let trimmed = line.trim();
            if let Ok(value) = serde_json::from_str::<serde_json::Value>(trimmed)
                && value.get("method").is_some()
            {
                if let Ok(Some(envelope)) = rpc::parse_event(trimmed) {
                    self.incoming.push_back(envelope);
                }
                continue;
            }
            if let Ok(response) = serde_json::from_str::<JsonRpcResponse>(trimmed) {
                if response.id == id_value {
                    return match (response.result, response.error) {
                        (_, Some(error)) => Err(error),
                        (Some(result), None) => serde_json::from_value::<HostResponse>(result)
                            .map_err(|error| internal_error(format!("invalid response: {error}"))),
                        (None, None) => Ok(HostResponse::Done),
                    };
                }
                self.pending_responses.push_back(response);
            }
        }
    }

    pub fn attach(&mut self, request: AttachRequest) -> Result<AttachResponse, JsonRpcError> {
        match self.request(HostRequest::Attach(request))? {
            HostResponse::Attached { attach } => Ok(attach),
            other => Err(internal_error(format!(
                "unexpected attach response: {other:?}"
            ))),
        }
    }

    pub fn detach(&mut self, session_id: &str) -> Result<(), JsonRpcError> {
        self.request(HostRequest::Detach {
            session_id: session_id.to_string(),
        })
        .map(|_| ())
    }

    pub fn next_event(
        &mut self,
        timeout: Option<Duration>,
    ) -> Result<Option<EventEnvelope>, String> {
        self.wait_for_event(None, timeout)
    }

    pub fn next_event_for(
        &mut self,
        session_id: &str,
        timeout: Option<Duration>,
    ) -> Result<Option<EventEnvelope>, String> {
        self.wait_for_event(Some(session_id), timeout)
    }

    pub fn buffered_cursor(&self, session_id: &str) -> Option<u64> {
        self.incoming
            .iter()
            .filter(|envelope| envelope.session_id == session_id)
            .map(|envelope| envelope.seq)
            .max()
    }

    pub fn take_events(&mut self) -> Vec<EventEnvelope> {
        self.incoming.drain(..).collect()
    }

    pub fn take_events_for(&mut self, session_id: &str) -> Vec<EventEnvelope> {
        let mut kept = VecDeque::new();
        let mut taken = Vec::new();
        while let Some(envelope) = self.incoming.pop_front() {
            if envelope.session_id == session_id {
                taken.push(envelope);
            } else {
                kept.push_back(envelope);
            }
        }
        self.incoming = kept;
        taken
    }

    pub fn drain_available(&mut self) -> Vec<EventEnvelope> {
        while let Ok(message) = self.rx.try_recv() {
            match message {
                Ok(line) => {
                    self.absorb(&line);
                }
                Err(_) => {
                    self.closed = true;
                    break;
                }
            }
        }
        self.take_events()
    }

    pub fn shutdown(&mut self) -> Result<(), String> {
        match self.request(HostRequest::Shutdown) {
            Ok(_) => Ok(()),
            Err(error) => Err(error.message),
        }
    }

    fn wait_for_event(
        &mut self,
        session_filter: Option<&str>,
        timeout: Option<Duration>,
    ) -> Result<Option<EventEnvelope>, String> {
        let matches = |envelope: &EventEnvelope| {
            session_filter.is_none_or(|session_id| envelope.session_id == session_id)
        };
        let deadline = timeout.map(|timeout| Instant::now() + timeout);
        loop {
            if let Some(position) = self.incoming.iter().position(&matches) {
                return Ok(self.incoming.remove(position));
            }
            if self.closed {
                return Err("remote server closed the connection".to_string());
            }
            let remaining = match deadline {
                Some(deadline) => {
                    let remaining = deadline.saturating_duration_since(Instant::now());
                    if remaining.is_zero() {
                        return Ok(None);
                    }
                    Some(remaining)
                }
                None => None,
            };
            let Some(line) = self.recv_line(remaining)? else {
                return Ok(None);
            };
            self.absorb(&line);
        }
    }
}

impl Drop for RemoteClient {
    fn drop(&mut self) {
        let _ = self.writer.shutdown(std::net::Shutdown::Both);
    }
}

impl AppServerClient for RemoteClient {
    fn request(&mut self, request: HostRequest) -> Result<HostResponse, JsonRpcError> {
        RemoteClient::request(self, request)
    }

    fn attach(&mut self, request: AttachRequest) -> Result<AttachResponse, JsonRpcError> {
        RemoteClient::attach(self, request)
    }

    fn detach(&mut self, session_id: &str) -> Result<(), JsonRpcError> {
        RemoteClient::detach(self, session_id)
    }

    fn next_event(&mut self, timeout: Option<Duration>) -> Result<Option<EventEnvelope>, String> {
        RemoteClient::next_event(self, timeout)
    }

    fn next_event_for(
        &mut self,
        session_id: &str,
        timeout: Option<Duration>,
    ) -> Result<Option<EventEnvelope>, String> {
        RemoteClient::next_event_for(self, session_id, timeout)
    }

    fn take_events(&mut self) -> Vec<EventEnvelope> {
        RemoteClient::take_events(self)
    }

    fn take_events_for(&mut self, session_id: &str) -> Vec<EventEnvelope> {
        RemoteClient::take_events_for(self, session_id)
    }

    fn drain_available(&mut self) -> Vec<EventEnvelope> {
        RemoteClient::drain_available(self)
    }

    fn shutdown(&mut self) -> Result<(), String> {
        RemoteClient::shutdown(self)
    }
}

/// Server identity + capabilities as reported by `initialize`.
pub fn server_identity(
    home: Home,
    config: Config,
    extra_dirs: Vec<PathBuf>,
) -> (ServerInfo, crate::app::protocol::ServerCapabilities) {
    SessionHost::new(home, config, extra_dirs).server_info()
}

fn internal_error(message: String) -> JsonRpcError {
    JsonRpcError {
        code: RPC_INTERNAL_ERROR,
        message,
        data: None,
    }
}
