use crate::config::Connection;
use crate::error::HostError;
use crate::home::{write_atomic, Home};
use base64::Engine;
use chrono::Utc;
use rand::RngCore;
use serde::{Deserialize, Serialize};
use std::collections::BTreeMap;
use std::fs;

pub const AUTH_VERSION: u32 = 1;

pub struct CredentialStatus {
    pub credential: String,
    pub kind: String,
    pub ready: bool,
    pub guidance: Option<String>,
    pub oauth_account: Option<String>,
    pub oauth_expires_at: Option<i64>,
}

pub fn credential_status(
    service: &str,
    connection: &Connection,
    auth: &AuthStore,
) -> CredentialStatus {
    if let Some(oauth_service) = connection.oauth.as_deref() {
        if let Some(account) = auth.oauth_account(oauth_service) {
            let who = account
                .email
                .clone()
                .unwrap_or_else(|| account.account_id.clone());
            let expired = account.expires_at > 0 && account.expires_at <= Utc::now().timestamp();
            return CredentialStatus {
                credential: format!("oauth ({who})"),
                kind: "oauth".to_string(),
                ready: true,
                guidance: expired.then(|| {
                    format!(
                        "OAuth session for {oauth_service} expired; sign in again or the next request will refresh it."
                    )
                }),
                oauth_account: Some(who),
                oauth_expires_at: Some(account.expires_at),
            };
        }
        return CredentialStatus {
            credential: format!("oauth ({oauth_service}, missing)"),
            kind: "missing".to_string(),
            ready: false,
            guidance: Some(format!("Sign in with ChatGPT to connect {service}.")),
            oauth_account: None,
            oauth_expires_at: None,
        };
    }
    if let Some(env_name) = connection
        .api_key_env
        .as_deref()
        .filter(|name| !name.is_empty())
    {
        if std::env::var(env_name)
            .ok()
            .is_some_and(|value| !value.is_empty())
        {
            return CredentialStatus {
                credential: format!("environment {env_name}"),
                kind: "environment".to_string(),
                ready: true,
                guidance: None,
                oauth_account: None,
                oauth_expires_at: None,
            };
        }
        if auth.api_key(env_name).is_some() {
            return CredentialStatus {
                credential: format!("saved {env_name}"),
                kind: "saved".to_string(),
                ready: true,
                guidance: None,
                oauth_account: None,
                oauth_expires_at: None,
            };
        }
        return CredentialStatus {
            credential: format!("missing {env_name}"),
            kind: "missing".to_string(),
            ready: false,
            guidance: Some(format!(
                "Missing {env_name}. Export {env_name} in your shell or save an API key for {service}."
            )),
            oauth_account: None,
            oauth_expires_at: None,
        };
    }
    if connection
        .api_key_env
        .as_deref()
        .map_or(true, |name| name.trim().is_empty())
        && local_endpoint(&connection.api_base)
    {
        return CredentialStatus {
            credential: "local endpoint".to_string(),
            kind: "local".to_string(),
            ready: true,
            guidance: None,
            oauth_account: None,
            oauth_expires_at: None,
        };
    }
    CredentialStatus {
        credential: "no key".to_string(),
        kind: "none".to_string(),
        ready: false,
        guidance: Some(format!(
            "No API key is configured for {service}. Run `dot-code login {service} --api-key ...` or add a key here."
        )),
        oauth_account: None,
        oauth_expires_at: None,
    }
}

fn local_endpoint(api_base: &str) -> bool {
    let Ok(url) = url::Url::parse(api_base) else {
        return false;
    };
    let Some(host) = url.host_str() else {
        return false;
    };
    if host.eq_ignore_ascii_case("localhost") {
        return true;
    }
    host.trim_matches(['[', ']'])
        .parse::<std::net::IpAddr>()
        .is_ok_and(|address| address.is_loopback())
}

pub fn service_env_name(service: &str) -> String {
    format!(
        "DOT_CODE_{}_API_KEY",
        service
            .chars()
            .map(|character| {
                if character.is_ascii_alphanumeric() {
                    character.to_ascii_uppercase()
                } else {
                    '_'
                }
            })
            .collect::<String>()
    )
}

#[derive(Clone, Debug, Default, Serialize, Deserialize)]
pub struct AuthStore {
    #[serde(default = "default_version")]
    pub version: u32,
    #[serde(default)]
    pub host_id: Option<String>,
    #[serde(default)]
    pub api_keys: BTreeMap<String, String>,
    #[serde(default)]
    pub oauth: BTreeMap<String, OAuthAccount>,
    #[serde(default)]
    pub active_oauth: Option<String>,
}

fn default_version() -> u32 {
    AUTH_VERSION
}

#[derive(Clone, Debug, Serialize, Deserialize)]
pub struct OAuthAccount {
    pub access_token: String,
    pub refresh_token: String,
    #[serde(default)]
    pub id_token: Option<String>,
    #[serde(default)]
    pub expires_at: i64,
    #[serde(default)]
    pub client_id: String,
    #[serde(default)]
    pub account_id: String,
    #[serde(default)]
    pub email: Option<String>,
}

impl AuthStore {
    pub fn load(home: &Home) -> Result<Self, HostError> {
        let path = home.auth_path();
        match fs::read_to_string(&path) {
            Ok(text) => {
                let mut store: Self = serde_json::from_str(&text)?;
                if store.version == 0 {
                    store.version = AUTH_VERSION;
                }
                Ok(store)
            }
            Err(error) if error.kind() == std::io::ErrorKind::NotFound => Ok(Self::default()),
            Err(error) => Err(error.into()),
        }
    }

    pub fn save(&self, home: &Home) -> Result<(), HostError> {
        let mut bytes = serde_json::to_vec_pretty(self)?;
        bytes.push(b'\n');
        write_atomic(&home.auth_path(), &bytes, true)?;
        Ok(())
    }

    pub fn api_key(&self, name: &str) -> Option<&str> {
        self.api_keys
            .get(name)
            .map(String::as_str)
            .filter(|value| !value.is_empty())
    }

    pub fn set_api_key(&mut self, name: &str, key: &str) {
        self.version = AUTH_VERSION;
        self.api_keys.insert(name.to_string(), key.to_string());
    }

    pub fn remove_api_key(&mut self, name: &str) -> bool {
        self.api_keys.remove(name).is_some()
    }

    pub fn host_id(&mut self) -> String {
        if let Some(id) = &self.host_id {
            return id.clone();
        }
        let mut bytes = [0u8; 16];
        rand::thread_rng().fill_bytes(&mut bytes);
        let id = base64::engine::general_purpose::URL_SAFE_NO_PAD.encode(bytes);
        self.host_id = Some(id.clone());
        id
    }

    pub fn oauth_account(&self, service: &str) -> Option<&OAuthAccount> {
        self.oauth.get(service)
    }

    pub fn set_oauth(&mut self, service: &str, account: OAuthAccount) {
        self.version = AUTH_VERSION;
        self.oauth.insert(service.to_string(), account);
        self.active_oauth = Some(service.to_string());
    }

    pub fn remove_oauth(&mut self, service: &str) -> bool {
        let removed = self.oauth.remove(service).is_some();
        if self.active_oauth.as_deref() == Some(service) {
            self.active_oauth = self.oauth.keys().next().cloned();
        }
        removed
    }
}
