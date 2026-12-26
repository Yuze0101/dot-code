//! Small configuration types shared by the provider layer and host.
use crate::core::provider::{ProviderConfig, ProviderKind, clamp_reasoning_effort};
use serde::{Deserialize, Serialize};
use serde_json::Value;
use std::collections::BTreeMap;
use std::time::Duration;

#[derive(Clone, Debug, Default, Serialize, Deserialize, PartialEq, Eq)]
pub struct ModelMetadata {
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub context_window: Option<u64>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub reasoning_efforts: Option<Vec<String>>,
}

impl ModelMetadata {
    pub fn is_empty(&self) -> bool {
        self.context_window.is_none() && self.reasoning_efforts.is_none()
    }

    pub fn merge_from(&mut self, other: &ModelMetadata) {
        if self.context_window.is_none() {
            self.context_window = other.context_window;
        }
        if self.reasoning_efforts.is_none() {
            self.reasoning_efforts = other.reasoning_efforts.clone();
        }
    }
}

#[derive(Clone, Debug, Serialize, Deserialize, PartialEq, Eq)]
pub struct Connection {
    pub provider: ProviderKind,
    pub api_base: String,
    pub model: String,
    #[serde(default)]
    pub api_key_env: Option<String>,
    #[serde(default)]
    pub reasoning_effort: Option<String>,
    #[serde(default)]
    pub max_output_tokens: Option<u32>,
    #[serde(default)]
    pub request_timeout_s: Option<u64>,
    #[serde(default)]
    pub stream_timeout_s: Option<u64>,
    #[serde(default)]
    pub stream_idle_timeout_ms: Option<u64>,
    #[serde(default)]
    pub context_window: Option<u64>,
    #[serde(default)]
    pub request_max_retries: Option<u32>,
    #[serde(default)]
    pub stream_max_retries: Option<u32>,
    #[serde(default)]
    pub headers: BTreeMap<String, String>,
    #[serde(default)]
    pub request_extra: Option<Value>,
    #[serde(default)]
    pub models: Vec<String>,
    #[serde(default, skip_serializing_if = "BTreeMap::is_empty")]
    pub model_metadata: BTreeMap<String, ModelMetadata>,
    #[serde(default)]
    pub image_max_bytes: Option<u32>,
}

impl Connection {
    pub fn new(
        provider: ProviderKind,
        api_base: impl Into<String>,
        model: impl Into<String>,
    ) -> Self {
        Self {
            provider,
            api_base: api_base.into(),
            model: model.into(),
            api_key_env: None,
            reasoning_effort: None,
            max_output_tokens: None,
            request_timeout_s: None,
            stream_timeout_s: None,
            stream_idle_timeout_ms: None,
            context_window: None,
            request_max_retries: None,
            stream_max_retries: None,
            headers: BTreeMap::new(),
            request_extra: None,
            models: Vec::new(),
            model_metadata: BTreeMap::new(),
            image_max_bytes: None,
        }
    }

    pub fn api_key(&self) -> Option<String> {
        let name = self.api_key_env.as_deref()?;
        std::env::var(name).ok().filter(|value| !value.is_empty())
    }

    pub fn effective_reasoning_effort(&self) -> Option<String> {
        let requested = self.reasoning_effort.as_deref()?;
        match self
            .model_metadata
            .get(&self.model)
            .and_then(|metadata| metadata.reasoning_efforts.as_deref())
        {
            Some(supported) if !supported.is_empty() => {
                clamp_reasoning_effort(requested, supported)
            }
            _ => crate::core::provider::normalize_reasoning_effort(requested),
        }
    }

    pub fn provider_config(&self) -> ProviderConfig {
        ProviderConfig {
            kind: self.provider,
            model: self.model.clone(),
            api_base: self.api_base.clone(),
            api_key: self.api_key(),
            headers: self.headers.clone(),
            max_output_tokens: self.max_output_tokens,
            reasoning_effort: self.effective_reasoning_effort(),
            request_timeout: Duration::from_secs(self.request_timeout_s.unwrap_or(30).max(1)),
            stream_timeout: Duration::from_millis(
                self.stream_idle_timeout_ms
                    .or(self
                        .stream_timeout_s
                        .map(|seconds| seconds.saturating_mul(1000)))
                    .unwrap_or(60_000)
                    .max(1),
            ),
            extra: self.request_extra.clone(),
        }
    }
}
