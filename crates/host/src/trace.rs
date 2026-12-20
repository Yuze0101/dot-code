use crate::error::HostError;
use crate::home::{ensure_dir, write_atomic};
use dot_code_core::provider::TraceSink;
use serde::{Deserialize, Serialize};
use serde_json::Value;
use sha2::{Digest, Sha256};
use std::fs::{self, OpenOptions};
use std::io::Write;
use std::path::{Path, PathBuf};
use std::sync::Mutex;

#[derive(Clone, Debug, Serialize, Deserialize)]
pub struct TraceEntry {
    pub seq: u64,
    pub request_file: String,
    pub response_file: String,
    pub request_sha256: String,
    pub response_sha256: String,
    pub provider: Option<String>,
    pub model: Option<String>,
    pub status: Option<String>,
    pub usage: Option<Value>,
}

struct CurrentRequest {
    seq: u64,
    request_file: String,
    request_sha256: String,
    provider: Option<String>,
    model: Option<String>,
}

struct TraceState {
    next_seq: u64,
    current: Option<CurrentRequest>,
}

pub struct FileTraceSink {
    dir: PathBuf,
    state: Mutex<TraceState>,
}

impl FileTraceSink {
    pub fn new(dir: PathBuf) -> Result<Self, HostError> {
        ensure_dir(&dir, true)?;
        let last = read_index(&dir)?
            .into_iter()
            .map(|entry| entry.seq)
            .max()
            .unwrap_or(0);
        Ok(Self {
            dir,
            state: Mutex::new(TraceState {
                next_seq: last + 1,
                current: None,
            }),
        })
    }
}

impl TraceSink for FileTraceSink {
    fn request(&self, payload: &Value) {
        let Ok(mut state) = self.state.lock() else {
            return;
        };
        let seq = state.next_seq;
        state.next_seq += 1;
        let request_file = format!("{seq:06}-request.json");
        let Ok(bytes) = serde_json::to_vec_pretty(payload) else {
            return;
        };
        if write_atomic(&self.dir.join(&request_file), &bytes, true).is_err() {
            return;
        }
        let provider = payload
            .get("provider")
            .and_then(Value::as_str)
            .map(ToString::to_string);
        let model = payload
            .pointer("/body/model")
            .and_then(Value::as_str)
            .map(ToString::to_string);
        state.current = Some(CurrentRequest {
            seq,
            request_file,
            request_sha256: sha256_hex(&bytes),
            provider,
            model,
        });
    }

    fn response(&self, payload: &Value) {
        let Ok(mut state) = self.state.lock() else {
            return;
        };
        let Some(current) = state.current.take() else {
            return;
        };
        let response_file = format!("{:06}-response.json", current.seq);
        let Ok(bytes) = serde_json::to_vec_pretty(payload) else {
            return;
        };
        if write_atomic(&self.dir.join(&response_file), &bytes, true).is_err() {
            return;
        }
        let entry = TraceEntry {
            seq: current.seq,
            request_file: current.request_file,
            response_file,
            request_sha256: current.request_sha256,
            response_sha256: sha256_hex(&bytes),
            provider: current.provider,
            model: current.model,
            status: payload
                .get("status")
                .and_then(Value::as_str)
                .map(ToString::to_string),
            usage: payload.get("usage").cloned(),
        };
        let Ok(line) = serde_json::to_string(&entry) else {
            return;
        };
        append_index_line(&self.dir.join("index.jsonl"), &line);
    }
}

fn append_index_line(path: &Path, line: &str) {
    let existing = fs::read(path).unwrap_or_default();
    let valid_len = if existing.is_empty() || existing.ends_with(b"\n") {
        existing.len()
    } else {
        existing
            .iter()
            .rposition(|byte| *byte == b'\n')
            .map(|index| index + 1)
            .unwrap_or(0)
    };
    if valid_len < existing.len() {
        if let Ok(file) = OpenOptions::new().write(true).open(path) {
            let _ = file.set_len(valid_len as u64);
        }
    }
    let Ok(mut file) = OpenOptions::new().create(true).append(true).open(path) else {
        return;
    };
    let _ = file.write_all(line.as_bytes());
    let _ = file.write_all(b"\n");
}

pub fn read_index(dir: &Path) -> Result<Vec<TraceEntry>, HostError> {
    let path = dir.join("index.jsonl");
    let text = match fs::read_to_string(&path) {
        Ok(text) => text,
        Err(error) if error.kind() == std::io::ErrorKind::NotFound => return Ok(Vec::new()),
        Err(error) => return Err(error.into()),
    };
    let mut entries = Vec::new();
    for line in text.lines().filter(|line| !line.trim().is_empty()) {
        entries.push(serde_json::from_str::<TraceEntry>(line)?);
    }
    Ok(entries)
}

pub fn verify(dir: &Path) -> Result<Vec<String>, HostError> {
    let mut problems = Vec::new();
    for entry in read_index(dir)? {
        let request_path = dir.join(&entry.request_file);
        match fs::read(&request_path) {
            Ok(bytes) => {
                let actual = sha256_hex(&bytes);
                if actual != entry.request_sha256 {
                    problems.push(format!(
                        "call {}: request hash mismatch (expected {}, got {actual})",
                        entry.seq, entry.request_sha256
                    ));
                }
            }
            Err(error) => {
                problems.push(format!(
                    "call {}: cannot read request file: {error}",
                    entry.seq
                ));
            }
        }
        let response_path = dir.join(&entry.response_file);
        match fs::read(&response_path) {
            Ok(bytes) => {
                let actual = sha256_hex(&bytes);
                if actual != entry.response_sha256 {
                    problems.push(format!(
                        "call {}: response hash mismatch (expected {}, got {actual})",
                        entry.seq, entry.response_sha256
                    ));
                }
            }
            Err(error) => {
                problems.push(format!(
                    "call {}: cannot read response file: {error}",
                    entry.seq
                ));
            }
        }
    }
    Ok(problems)
}

pub fn read_request(dir: &Path, entry: &TraceEntry) -> Result<Value, HostError> {
    let text = fs::read_to_string(dir.join(&entry.request_file))?;
    Ok(serde_json::from_str(&text)?)
}

pub fn render_entry(entry: &TraceEntry) -> String {
    let usage = entry
        .usage
        .as_ref()
        .map(|usage| {
            let input = usage
                .get("input_tokens")
                .and_then(Value::as_u64)
                .unwrap_or(0);
            let output = usage
                .get("output_tokens")
                .and_then(Value::as_u64)
                .unwrap_or(0);
            format!("input={input} output={output}")
        })
        .unwrap_or_else(|| "usage=none".to_string());
    format!(
        "{:06}\t{}\t{}\t{}\t{}\n",
        entry.seq,
        entry.status.as_deref().unwrap_or("unknown"),
        entry.provider.as_deref().unwrap_or("unknown"),
        entry.model.as_deref().unwrap_or("unknown"),
        usage
    )
}

fn sha256_hex(bytes: &[u8]) -> String {
    let digest = Sha256::digest(bytes);
    let mut output = String::with_capacity(64);
    for byte in digest {
        output.push_str(&format!("{byte:02x}"));
    }
    output
}
