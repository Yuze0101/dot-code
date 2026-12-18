use crate::error::HostError;
use crate::home::{write_atomic, Home};
use base64::Engine;
use rand::RngCore;
use serde::{Deserialize, Serialize};
use std::collections::BTreeMap;
use std::fs;

pub const AUTH_VERSION: u32 = 1;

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
