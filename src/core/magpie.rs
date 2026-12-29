use crate::core::config::{Connection, ModelMetadata};
use crate::core::provider::{ModelInfo, ProviderKind, model_info_from_json};
use serde_json::Value;
use std::collections::BTreeMap;
use std::env;
use std::fs;
use std::path::{Path, PathBuf};
use std::time::Duration;

const DEFAULT_BASE: &str = "http://127.0.0.1:3425/v1";

#[derive(Clone, Debug)]
pub struct Gateway {
    pub api_base: String,
    pub models: Vec<ModelInfo>,
}

fn metadata_from_info(model: &ModelInfo) -> ModelMetadata {
    ModelMetadata {
        context_window: model.context_window,
        reasoning_efforts: model.reasoning_efforts.clone(),
    }
}

impl Gateway {
    pub fn model_metadata(&self) -> BTreeMap<String, ModelMetadata> {
        self.models
            .iter()
            .map(|model| (model.id.clone(), metadata_from_info(model)))
            .collect()
    }

    pub fn metadata_for(&self, model: &str) -> Option<ModelMetadata> {
        self.models
            .iter()
            .find(|entry| entry.id == model.trim())
            .map(metadata_from_info)
    }

    pub fn apply_metadata(&self, connection: &mut Connection) {
        for (model, metadata) in self.model_metadata() {
            connection.model_metadata.insert(model, metadata);
        }
    }

    pub fn connection(&self, model: impl Into<String>) -> Connection {
        let mut connection = Connection::new(ProviderKind::Responses, self.api_base.clone(), model);
        connection.model_metadata = self.model_metadata();
        connection
    }

    pub fn first_model(&self) -> Option<String> {
        self.models.first().map(|model| model.id.clone())
    }
}

pub fn discover() -> Option<Gateway> {
    for base in candidate_bases() {
        if let Some(gateway) = probe(&base) {
            return Some(gateway);
        }
    }
    None
}

pub fn probe(api_base: &str) -> Option<Gateway> {
    let api_base = api_base.trim().trim_end_matches('/');
    if api_base.is_empty() {
        return None;
    }
    let url = format!("{api_base}/models");
    let tls = ureq::tls::TlsConfig::builder()
        .root_certs(ureq::tls::RootCerts::PlatformVerifier)
        .build();
    let agent: ureq::Agent = ureq::Agent::config_builder()
        .http_status_as_error(false)
        .tls_config(tls)
        .timeout_connect(Some(Duration::from_millis(150)))
        .timeout_per_read(Some(Duration::from_millis(600)))
        .timeout_per_write(Some(Duration::from_millis(300)))
        .build()
        .into();
    let mut response = agent.get(&url).call().ok()?;
    if !response.status().is_success() {
        return None;
    }
    let text = response.body_mut().read_to_string().ok()?;
    let value: Value = serde_json::from_str(&text).ok()?;
    let items = value.get("data")?.as_array()?;
    let models = items.iter().filter_map(model_info_from_json).collect();
    Some(Gateway {
        api_base: api_base.to_string(),
        models,
    })
}

fn candidate_bases() -> Vec<String> {
    let mut bases = Vec::new();
    if let Some(value) = env::var("MAGPIE_GATEWAY")
        .ok()
        .filter(|value| !value.trim().is_empty())
    {
        bases.push(normalize_base(&value));
    }
    if let Some(value) = env::var("MAGPIE_ADDR")
        .ok()
        .filter(|value| !value.trim().is_empty())
    {
        bases.push(normalize_base(&value));
    }
    for dir in config_dirs() {
        if let Some(addr) = gateway_addr(&dir.join("gateway.json")) {
            bases.push(normalize_base(&addr));
        }
    }
    bases.push(DEFAULT_BASE.to_string());
    let mut unique = Vec::new();
    for base in bases {
        if !unique.contains(&base) {
            unique.push(base);
        }
    }
    unique
}

fn config_dirs() -> Vec<PathBuf> {
    let mut dirs = Vec::new();
    if let Some(value) = env::var_os("XDG_CONFIG_HOME").filter(|value| !value.is_empty()) {
        dirs.push(PathBuf::from(value).join("magpie"));
    }
    if let Some(value) = env::var_os("HOME").filter(|value| !value.is_empty()) {
        let home = PathBuf::from(value);
        let xdg = home.join(".config").join("magpie");
        if !dirs.contains(&xdg) {
            dirs.push(xdg);
        }
        let macos = home
            .join("Library")
            .join("Application Support")
            .join("magpie");
        if !dirs.contains(&macos) {
            dirs.push(macos);
        }
    }
    dirs
}

fn gateway_addr(path: &Path) -> Option<String> {
    let text = fs::read_to_string(path).ok()?;
    let value: Value = serde_json::from_str(&text).ok()?;
    let addr = value.get("addr")?.as_str()?.trim();
    (!addr.is_empty()).then(|| addr.to_string())
}

pub fn normalize_base(raw: &str) -> String {
    let trimmed = raw.trim().trim_end_matches('/');
    let with_scheme = if trimmed.starts_with("http://") || trimmed.starts_with("https://") {
        trimmed.to_string()
    } else {
        format!("http://{trimmed}")
    };
    if with_scheme.ends_with("/v1") {
        with_scheme
    } else {
        format!("{with_scheme}/v1")
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::io::{Read, Write};
    use std::net::TcpListener;

    #[test]
    fn normalize_base_adds_scheme_and_v1() {
        assert_eq!(normalize_base("127.0.0.1:3425"), "http://127.0.0.1:3425/v1");
        assert_eq!(
            normalize_base("http://127.0.0.1:3425/v1/"),
            "http://127.0.0.1:3425/v1"
        );
        assert_eq!(
            normalize_base("https://magpie.example"),
            "https://magpie.example/v1"
        );
    }

    #[test]
    fn probe_reads_models_from_gateway() {
        let listener = TcpListener::bind("127.0.0.1:0").unwrap();
        let addr = listener.local_addr().unwrap();
        let server = std::thread::spawn(move || {
            let (mut stream, _) = listener.accept().unwrap();
            let mut buffer = [0u8; 2048];
            let _ = stream.read(&mut buffer);
            let body = r#"{"data":[{"id":"opencode-go/model-a","display_name":"Model A","owned_by":"opencode-go","context_window":1048576,"reasoning_efforts":["high","low"]}]}"#;
            let response = format!(
                "HTTP/1.1 200 OK\r\nContent-Type: application/json\r\nContent-Length: {}\r\nConnection: close\r\n\r\n{}",
                body.len(),
                body
            );
            let _ = stream.write_all(response.as_bytes());
        });
        let gateway = probe(&format!("http://{addr}/v1")).unwrap();
        assert_eq!(gateway.api_base, format!("http://{addr}/v1"));
        assert_eq!(gateway.models.len(), 1);
        assert_eq!(gateway.models[0].id, "opencode-go/model-a");
        assert_eq!(gateway.models[0].display_name.as_deref(), Some("Model A"));
        assert_eq!(gateway.models[0].provider.as_deref(), Some("opencode-go"));
        assert_eq!(gateway.models[0].context_window, Some(1_048_576));
        assert_eq!(
            gateway.models[0].reasoning_efforts,
            Some(vec!["low".to_string(), "high".to_string()])
        );
        let connection = gateway.connection("opencode-go/model-a");
        let metadata = connection
            .model_metadata
            .get("opencode-go/model-a")
            .expect("gateway model metadata is attached to the connection");
        assert_eq!(metadata.context_window, Some(1_048_576));
        assert_eq!(
            metadata.reasoning_efforts,
            Some(vec!["low".to_string(), "high".to_string()])
        );
        server.join().unwrap();
    }
}
