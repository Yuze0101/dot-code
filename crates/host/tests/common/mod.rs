use dot_code_host::{ApiLogin, Host, ProviderKind};
use serde_json::Value;
use std::collections::BTreeMap;
use std::io::{Read, Write};
use std::net::{TcpListener, TcpStream};
use std::sync::{Arc, Mutex};
use std::thread;
use std::time::{Duration, Instant};

#[derive(Clone, Debug)]
pub struct Request {
    pub method: String,
    pub path: String,
    pub headers: BTreeMap<String, String>,
    pub body: String,
    pub at: Instant,
}

#[derive(Clone, Debug)]
pub struct Reply {
    pub status: u16,
    pub headers: Vec<(String, String)>,
    pub body: String,
    pub chunks: Option<Vec<(Duration, String)>>,
}

impl Reply {
    pub fn json(body: Value) -> Self {
        Self {
            status: 200,
            headers: vec![("Content-Type".to_string(), "application/json".to_string())],
            body: body.to_string(),
            chunks: None,
        }
    }

    pub fn sse(body: String) -> Self {
        Self {
            status: 200,
            headers: vec![("Content-Type".to_string(), "text/event-stream".to_string())],
            body,
            chunks: None,
        }
    }

    pub fn sse_chunks(chunks: Vec<(Duration, String)>) -> Self {
        let body = chunks.iter().map(|(_, chunk)| chunk.as_str()).collect();
        Self {
            status: 200,
            headers: vec![("Content-Type".to_string(), "text/event-stream".to_string())],
            body,
            chunks: Some(chunks),
        }
    }
}

pub struct FakeServer {
    pub base: String,
    requests: Arc<Mutex<Vec<Request>>>,
}

impl FakeServer {
    pub fn start(replies: Vec<Reply>) -> Self {
        let listener = TcpListener::bind("127.0.0.1:0").unwrap();
        let address = listener.local_addr().unwrap();
        let requests = Arc::new(Mutex::new(Vec::new()));
        let recorded = Arc::clone(&requests);
        thread::spawn(move || {
            for reply in replies {
                let Ok((mut stream, _)) = listener.accept() else {
                    return;
                };
                let _ = stream.set_read_timeout(Some(Duration::from_secs(5)));
                if let Ok(Some(request)) = read_request(&mut stream) {
                    recorded.lock().unwrap().push(request);
                }
                let reason = match reply.status {
                    200 => "OK",
                    400 => "Bad Request",
                    401 => "Unauthorized",
                    429 => "Too Many Requests",
                    500 => "Internal Server Error",
                    _ => "Error",
                };
                let chunks = reply
                    .chunks
                    .unwrap_or_else(|| vec![(Duration::ZERO, reply.body.clone())]);
                let length: usize = chunks.iter().map(|(_, chunk)| chunk.len()).sum();
                let mut response = format!("HTTP/1.1 {} {reason}\r\n", reply.status);
                for (name, value) in &reply.headers {
                    response.push_str(&format!("{name}: {value}\r\n"));
                }
                response.push_str(&format!(
                    "Content-Length: {length}\r\nConnection: close\r\n\r\n"
                ));
                let _ = stream.write_all(response.as_bytes());
                let _ = stream.flush();
                for (delay, chunk) in chunks {
                    if !delay.is_zero() {
                        thread::sleep(delay);
                    }
                    if stream.write_all(chunk.as_bytes()).is_err() {
                        break;
                    }
                    let _ = stream.flush();
                }
            }
        });
        Self {
            base: format!("http://{address}"),
            requests,
        }
    }

    pub fn v1(&self) -> String {
        format!("{}/v1", self.base)
    }

    pub fn requests(&self) -> Vec<Request> {
        self.requests.lock().unwrap().clone()
    }
}

fn read_request(stream: &mut TcpStream) -> std::io::Result<Option<Request>> {
    let mut data = Vec::new();
    let mut buffer = [0u8; 4096];
    let header_end = loop {
        let read = stream.read(&mut buffer)?;
        if read == 0 {
            return Ok(None);
        }
        data.extend_from_slice(&buffer[..read]);
        if let Some(position) = find_bytes(&data, b"\r\n\r\n") {
            break position;
        }
    };
    let header_text = String::from_utf8_lossy(&data[..header_end]).into_owned();
    let mut lines = header_text.split("\r\n");
    let mut request_line = lines.next().unwrap_or("").split_whitespace();
    let method = request_line.next().unwrap_or("").to_string();
    let path = request_line.next().unwrap_or("").to_string();
    let mut headers = BTreeMap::new();
    for line in lines {
        if let Some((name, value)) = line.split_once(':') {
            headers.insert(name.trim().to_ascii_lowercase(), value.trim().to_string());
        }
    }
    let content_length = headers
        .get("content-length")
        .and_then(|value| value.parse::<usize>().ok())
        .unwrap_or(0);
    let mut body = data[header_end + 4..].to_vec();
    while body.len() < content_length {
        let read = stream.read(&mut buffer)?;
        if read == 0 {
            break;
        }
        body.extend_from_slice(&buffer[..read]);
    }
    body.truncate(content_length);
    Ok(Some(Request {
        method,
        path,
        headers,
        body: String::from_utf8_lossy(&body).into_owned(),
        at: Instant::now(),
    }))
}

fn find_bytes(haystack: &[u8], needle: &[u8]) -> Option<usize> {
    haystack
        .windows(needle.len())
        .position(|window| window == needle)
}

pub fn sse_events(events: &[(&str, Value)]) -> String {
    let mut body = String::new();
    for (name, value) in events {
        body.push_str(&format!("event: {name}\ndata: {value}\n\n"));
    }
    body
}

pub fn sse_data(events: &[Value]) -> String {
    let mut body = String::new();
    for value in events {
        body.push_str(&format!("data: {value}\n\n"));
    }
    body.push_str("data: [DONE]\n\n");
    body
}

pub fn login_local(
    host: &Host,
    service: &str,
    provider: ProviderKind,
    api_base: &str,
    model: &str,
) {
    host.login_api(ApiLogin {
        service: service.to_string(),
        api_key: "offline-test-secret".to_string(),
        default: true,
        provider: Some(provider),
        api_base: Some(api_base.to_string()),
        model: Some(model.to_string()),
        api_key_env: Some("DOT_CODE_OFFLINE_TEST_KEY".to_string()),
    })
    .unwrap();
}
