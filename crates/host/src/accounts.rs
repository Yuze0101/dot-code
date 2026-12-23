use crate::auth::{credential_status, service_env_name, AuthStore};
use crate::catalog::{context_window as catalog_context_window, preset, presets};
use crate::config::{preset_connection, Config, Connection, ModelMetadata};
use crate::error::HostError;
use crate::host::{
    ApiLogin, ConnectionDraft, ConnectionStatus, Host, LoginOutcome, OAuthOptions, OAuthStatus,
    ProfileInfo, StatusReport,
};
use crate::oauth;
use crate::session_store::{
    find_session, now_string, save_session, try_load_session, SessionLock, SessionMeta,
};
use dot_code_core::provider::{
    build_provider, normalize_reasoning_efforts, ModelInfo, ProviderConfig, ProviderKind,
};
use std::time::Duration;

impl Host {
    pub fn login_api(&self, request: ApiLogin) -> Result<LoginOutcome, HostError> {
        if request.service.trim().is_empty() {
            return Err(HostError::message("service name is required"));
        }
        if !request.service.chars().all(|character| {
            character.is_ascii_alphanumeric() || character == '-' || character == '_'
        }) {
            return Err(HostError::message(
                "service name may contain only letters, digits, '-' and '_'",
            ));
        }
        if request.api_key.trim().is_empty() {
            return Err(HostError::message("API key is empty"));
        }
        let mut config = Config::load(&self.home)?;
        let mut auth = AuthStore::load(&self.home)?;
        let preset = preset(&request.service);
        let provider = request
            .provider
            .or_else(|| preset.map(|preset| preset.provider))
            .ok_or_else(|| {
                HostError::message("custom connections require --provider, --api-base, and --model")
            })?;
        let api_base = request
            .api_base
            .or_else(|| preset.map(|preset| preset.api_base.to_string()))
            .ok_or_else(|| {
                HostError::message("custom connections require --provider, --api-base, and --model")
            })?;
        let model = request
            .model
            .or_else(|| preset.map(|preset| preset.default_model.to_string()))
            .ok_or_else(|| {
                HostError::message("custom connections require --provider, --api-base, and --model")
            })?;
        let api_key_env = request
            .api_key_env
            .or_else(|| preset.map(|preset| preset.api_key_env.to_string()))
            .unwrap_or_else(|| {
                format!(
                    "DOT_CODE_{}_API_KEY",
                    request
                        .service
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
            });
        auth.set_api_key(&api_key_env, request.api_key.trim());
        let mut connection = Connection::new(provider, api_base, model);
        connection.api_key_env = Some(api_key_env.clone());
        config
            .connections
            .insert(request.service.clone(), connection);
        let made_default = request.default || config.default_connection.is_none();
        if made_default {
            config.default_connection = Some(request.service.clone());
        }
        config.save(&self.home)?;
        auth.save(&self.home)?;
        let message = if made_default {
            format!(
                "Saved credentials for {}; new sessions use it.",
                request.service
            )
        } else {
            format!(
                "Saved connection {}; current default remains {}.",
                request.service,
                config.default_connection.as_deref().unwrap_or("none")
            )
        };
        Ok(LoginOutcome {
            service: request.service,
            message,
        })
    }

    pub fn login_chatgpt(
        &self,
        options: &OAuthOptions,
        notify: &mut dyn FnMut(&str),
    ) -> Result<LoginOutcome, HostError> {
        let mut auth = AuthStore::load(&self.home)?;
        let account = oauth::login(
            &self.home,
            &mut auth,
            options.no_browser,
            options.auth_base.as_deref(),
            notify,
        )?;
        let mut config = Config::load(&self.home)?;
        let mut connection = Connection::new(
            ProviderKind::Responses,
            "https://api.openai.com/v1",
            "gpt-6.1-sol",
        );
        connection.oauth = Some("chatgpt".to_string());
        config.connections.insert("chatgpt".to_string(), connection);
        let made_default = options.default || config.default_connection.is_none();
        if made_default {
            config.default_connection = Some("chatgpt".to_string());
        }
        config.save(&self.home)?;
        let who = account.email.unwrap_or(account.account_id);
        let message = if made_default {
            format!("Signed in as {who}; new sessions use ChatGPT.")
        } else {
            format!("Signed in as {who}; current default connection was unchanged.")
        };
        Ok(LoginOutcome {
            service: "chatgpt".to_string(),
            message,
        })
    }

    pub fn logout(&self, service: Option<&str>) -> Result<String, HostError> {
        let mut config = Config::load(&self.home)?;
        let mut auth = AuthStore::load(&self.home)?;
        let target = service
            .map(ToString::to_string)
            .or_else(|| config.default_connection.clone())
            .or_else(|| {
                if config.connections.len() == 1 {
                    config.connections.keys().next().cloned()
                } else {
                    None
                }
            })
            .or_else(|| auth.active_oauth.clone())
            .ok_or_else(|| HostError::message("specify a service to log out"))?;
        let mut changed = false;
        if let Some(connection) = config.connections.get(&target).cloned() {
            if let Some(env_name) = connection.api_key_env.as_deref() {
                auth.remove_api_key(env_name);
            }
            if let Some(oauth_service) = connection.oauth.as_deref() {
                auth.remove_oauth(oauth_service);
            }
            config.connections.remove(&target);
            if config.default_connection.as_deref() == Some(target.as_str()) {
                config.default_connection = None;
            }
            changed = true;
        } else if let Some(preset) = preset(&target) {
            changed |= auth.remove_api_key(preset.api_key_env);
        }
        if target == "chatgpt" {
            changed |= auth.remove_oauth("chatgpt");
        }
        if !changed {
            return Ok(format!("No saved credentials found for {target}."));
        }
        config.save(&self.home)?;
        auth.save(&self.home)?;
        Ok(format!("Removed saved credentials for {target}."))
    }

    pub fn sign_out(&self, service: &str) -> Result<String, HostError> {
        let config = Config::load(&self.home)?;
        let mut auth = AuthStore::load(&self.home)?;
        let mut changed = false;
        if let Some(connection) = config.connections.get(service) {
            if let Some(env_name) = connection.api_key_env.as_deref() {
                changed |= auth.remove_api_key(env_name);
            }
            if let Some(oauth_service) = connection.oauth.as_deref() {
                changed |= auth.remove_oauth(oauth_service);
            }
        } else if let Some(preset) = preset(service) {
            changed |= auth.remove_api_key(preset.api_key_env);
        }
        if service == "chatgpt" {
            changed |= auth.remove_oauth("chatgpt");
        }
        if !changed {
            return Ok(format!("No saved credentials found for {service}."));
        }
        auth.save(&self.home)?;
        Ok(format!("Removed saved credentials for {service}."))
    }

    pub fn status(&self) -> Result<StatusReport, HostError> {
        let config = Config::load(&self.home)?;
        let auth = AuthStore::load(&self.home)?;
        let mut connections = Vec::new();
        for (name, connection) in &config.connections {
            let credential = if let Some(service) = connection.oauth.as_deref() {
                match auth.oauth_account(service) {
                    Some(account) => format!(
                        "oauth ({})",
                        account.email.as_deref().unwrap_or(&account.account_id)
                    ),
                    None => format!("oauth ({service}, missing)"),
                }
            } else if let Some(env_name) = connection.api_key_env.as_deref() {
                if std::env::var(env_name)
                    .ok()
                    .is_some_and(|value| !value.is_empty())
                {
                    format!("environment {env_name}")
                } else if auth.api_key(env_name).is_some() {
                    format!("saved {env_name}")
                } else {
                    format!("missing {env_name}")
                }
            } else {
                "no key".to_string()
            };
            connections.push(ConnectionStatus {
                name: name.clone(),
                provider: connection.provider,
                api_base: connection.api_base.clone(),
                model: connection.model.clone(),
                api_key_env: connection.api_key_env.clone(),
                credential,
            });
        }
        let oauth = auth
            .oauth
            .iter()
            .map(|(service, account)| OAuthStatus {
                service: service.clone(),
                email: account.email.clone(),
                account_id: account.account_id.clone(),
                expires_at: account.expires_at,
            })
            .collect();
        Ok(StatusReport {
            root: self.home.root().display().to_string(),
            default_connection: config.default_connection.clone(),
            connections,
            api_keys: auth.api_keys.keys().cloned().collect(),
            oauth,
        })
    }

    pub fn models(&self, connection_name: Option<&str>) -> Result<Vec<ModelInfo>, HostError> {
        let config = Config::load(&self.home)?;
        let mut auth = AuthStore::load(&self.home)?;
        let (cache_name, connection) = if let Some(name) = connection_name {
            (
                Some(name.to_string()),
                self.resolve_named_connection(&config, name)?,
            )
        } else if let Some((name, connection)) = config.select_default() {
            (Some(name), connection)
        } else if let Some(gateway) = self.magpie_gateway() {
            (
                Some("magpie".to_string()),
                gateway.connection(gateway.first_model().unwrap_or_default()),
            )
        } else {
            return Err(HostError::message(
                "no default connection; run `dot-code login`",
            ));
        };
        let provider_config = self.provider_config(&connection, &mut auth)?;
        let provider = build_provider(&provider_config).map_err(|error| {
            HostError::message(format!("failed to configure provider: {}", error.message))
        })?;
        let models = provider.list_models().map_err(|error| {
            HostError::message(format!("failed to list models: {}", error.message))
        })?;
        Ok(self.normalize_provider_models(cache_name.as_deref(), models))
    }

    pub fn probe_models(&self, draft: &ConnectionDraft) -> Result<Vec<ModelInfo>, HostError> {
        let config = Config::load(&self.home)?;
        let mut auth = AuthStore::load(&self.home)?;
        let mut connection = if let Some(name) = draft.connection.as_deref() {
            self.resolve_named_connection(&config, name)?
        } else {
            Connection::new(draft.provider, draft.api_base.clone(), "")
        };
        let api_base = draft.api_base.trim();
        validate_probe_base(api_base)?;
        connection.provider = draft.provider;
        connection.api_base = api_base.to_string();
        connection.api_key_env = draft
            .api_key_env
            .as_deref()
            .map(str::trim)
            .filter(|value| !value.is_empty())
            .map(str::to_string);
        if let Some(env_name) = connection.api_key_env.as_deref() {
            validate_env_name(env_name)?;
        }
        if let Some(oauth_service) = draft
            .oauth
            .as_deref()
            .map(str::trim)
            .filter(|value| !value.is_empty())
        {
            connection.oauth = Some(oauth_service.to_string());
        }
        connection.max_output_tokens = draft.max_output_tokens.or(connection.max_output_tokens);
        connection.request_timeout_s = draft.request_timeout_s.or(connection.request_timeout_s);
        connection.stream_timeout_s = draft.stream_timeout_s.or(connection.stream_timeout_s);
        connection.stream_idle_timeout_ms = draft
            .stream_idle_timeout_ms
            .or(connection.stream_idle_timeout_ms);
        connection.headers = draft.headers.clone();
        for (header, value) in &connection.headers {
            validate_header(header, value)?;
        }
        connection.request_extra = draft.request_extra.clone();

        let mut secrets = Vec::new();
        for value in connection.headers.values() {
            if !value.is_empty() {
                secrets.push(value.clone());
            }
        }
        let temporary_key = draft
            .api_key
            .as_deref()
            .map(str::trim)
            .filter(|value| !value.is_empty())
            .map(str::to_string);
        let api_key = if let Some(key) = temporary_key {
            secrets.push(key.clone());
            connection.oauth = None;
            connection.api_key_env = None;
            Some(key)
        } else {
            let service = draft
                .connection
                .as_deref()
                .map(str::trim)
                .filter(|value| !value.is_empty())
                .unwrap_or("connection");
            let status = credential_status(service, &connection, &auth);
            if !status.ready {
                let message = status.guidance.unwrap_or_else(|| {
                    format!(
                        "No API key is configured for {service}. Run `dot-code login {service} --api-key ...` or add a key here."
                    )
                });
                return Err(HostError::message(message));
            }
            if let Some(oauth_service) = connection.oauth.as_deref() {
                let token = oauth::access_token(&self.home, &mut auth, oauth_service, false)?;
                if !token.is_empty() {
                    secrets.push(token.clone());
                }
                Some(token)
            } else if let Some(env_name) = connection.api_key_env.as_deref() {
                let key = std::env::var(env_name)
                    .ok()
                    .filter(|value| !value.is_empty())
                    .or_else(|| auth.api_key(env_name).map(ToString::to_string))
                    .ok_or_else(|| {
                        HostError::message(format!(
                            "no credential for {env_name}; run `dot-code login` or export {env_name}"
                        ))
                    })?;
                if !key.is_empty() {
                    secrets.push(key.clone());
                }
                Some(key)
            } else {
                None
            }
        };
        let stream_idle_timeout_ms = connection
            .stream_idle_timeout_ms
            .or(config.stream_idle_timeout_ms);
        let provider_config = ProviderConfig {
            kind: connection.provider,
            model: connection.model.clone(),
            api_base: connection.api_base.clone(),
            api_key,
            headers: connection.headers.clone(),
            max_output_tokens: connection.max_output_tokens,
            reasoning_effort: connection.reasoning_effort.clone(),
            request_timeout: Duration::from_secs(connection.request_timeout_s.unwrap_or(60)),
            stream_timeout: stream_idle_timeout_ms
                .map(Duration::from_millis)
                .unwrap_or_else(|| Duration::from_secs(connection.stream_timeout_s.unwrap_or(300))),
            extra: connection.request_extra.clone(),
        };
        let provider = build_provider(&provider_config).map_err(|error| {
            HostError::message(format!(
                "failed to configure provider: {}",
                redact_secrets(error.message, &secrets)
            ))
        })?;
        let models = provider.list_models().map_err(|error| {
            HostError::message(format!(
                "failed to list models: {}",
                redact_secrets(error.message, &secrets)
            ))
        })?;
        Ok(self.normalize_provider_models(draft.connection.as_deref(), models))
    }

    fn normalize_provider_models(
        &self,
        cache_name: Option<&str>,
        mut models: Vec<ModelInfo>,
    ) -> Vec<ModelInfo> {
        let mut updates = std::collections::BTreeMap::new();
        for model in &mut models {
            let reported_window = model.context_window.filter(|window| *window > 0);
            let reported_efforts = model
                .reasoning_efforts
                .take()
                .map(normalize_reasoning_efforts);
            if model.context_window.is_none() {
                model.context_window = catalog_context_window(&model.id);
            }
            let efforts = match reported_efforts.clone() {
                Some(levels) => levels,
                None => crate::catalog::reasoning_efforts_for(&model.id),
            };
            model.reasoning_efforts = Some(efforts.clone());
            self.remember_model_efforts(cache_name, &model.id, efforts);
            updates.insert(
                model.id.clone(),
                ModelMetadata {
                    context_window: reported_window,
                    reasoning_efforts: reported_efforts,
                },
            );
        }
        self.persist_model_metadata(cache_name, &updates);
        models
    }

    fn persist_model_metadata(
        &self,
        cache_name: Option<&str>,
        updates: &std::collections::BTreeMap<String, ModelMetadata>,
    ) {
        for (model, metadata) in updates {
            self.remember_model_metadata(cache_name, model, metadata.clone());
        }
        let Some(name) = cache_name.map(str::trim).filter(|name| !name.is_empty()) else {
            return;
        };
        let Ok(mut config) = Config::load(&self.home) else {
            return;
        };
        let models = config.model_metadata.entry(name.to_string()).or_default();
        for (model, metadata) in updates {
            if metadata.is_empty() {
                models.remove(model);
            } else {
                models.insert(model.clone(), metadata.clone());
            }
        }
        if models.is_empty() {
            config.model_metadata.remove(name);
        }
        if let Some(connection) = config.connections.get_mut(name) {
            for (model, metadata) in updates {
                if metadata.is_empty() {
                    connection.model_metadata.remove(model);
                } else {
                    connection
                        .model_metadata
                        .insert(model.clone(), metadata.clone());
                }
            }
        }
        let _ = config.save(&self.home);
    }

    pub fn profiles(&self) -> Result<Vec<ProfileInfo>, HostError> {
        let config = Config::load(&self.home)?;
        let auth = AuthStore::load(&self.home)?;
        let default_name = config.select_default().map(|(name, _)| name);
        let mut profiles = Vec::new();
        let magpie_gateway = self.magpie_gateway();
        if let Some(gateway) = &magpie_gateway {
            let saved = config.connections.get("magpie");
            let mut connection = saved.cloned().unwrap_or_else(|| gateway.connection(""));
            connection.provider = ProviderKind::Chat;
            connection.api_base = gateway.api_base.clone();
            connection.api_key_env = None;
            connection.oauth = None;
            gateway.apply_metadata(&mut connection);
            profiles.push(ProfileInfo {
                name: "magpie".to_string(),
                label: "Magpie".to_string(),
                built_in: false,
                saved: saved.is_some(),
                default: default_name.as_deref() == Some("magpie"),
                provider: ProviderKind::Chat,
                api_base: connection.api_base.clone(),
                model: connection.model.clone(),
                default_model: None,
                api_key_env: None,
                credential: "Magpie gateway".to_string(),
                credential_kind: "local".to_string(),
                credential_ready: true,
                oauth: false,
                oauth_account: None,
                oauth_expires_at: None,
                guidance: None,
                reasoning_effort: connection.reasoning_effort.clone(),
                context_window: connection.context_window,
                max_output_tokens: connection.max_output_tokens,
                request_timeout_s: connection.request_timeout_s,
                stream_timeout_s: connection.stream_timeout_s,
                stream_idle_timeout_ms: connection.stream_idle_timeout_ms,
                request_max_retries: connection.request_max_retries,
                stream_max_retries: connection.stream_max_retries,
                headers: connection.headers.clone(),
                request_extra: connection.request_extra.clone(),
                models: connection.models.clone(),
            });
        }
        for preset in presets() {
            let saved_connection = config.connections.get(preset.name);
            let connection = saved_connection
                .cloned()
                .unwrap_or_else(|| preset_connection(preset, None));
            let model = if connection.model.is_empty() {
                preset.default_model.to_string()
            } else {
                connection.model.clone()
            };
            let status = credential_status(preset.name, &connection, &auth);
            profiles.push(ProfileInfo {
                name: preset.name.to_string(),
                label: preset.label.to_string(),
                built_in: true,
                saved: saved_connection.is_some(),
                default: default_name.as_deref() == Some(preset.name),
                provider: connection.provider,
                api_base: connection.api_base.clone(),
                model,
                default_model: Some(preset.default_model.to_string()),
                api_key_env: connection.api_key_env.clone(),
                credential: status.credential,
                credential_kind: status.kind,
                credential_ready: status.ready,
                oauth: connection.oauth.is_some(),
                oauth_account: status.oauth_account,
                oauth_expires_at: status.oauth_expires_at,
                guidance: status.guidance,
                reasoning_effort: connection.reasoning_effort.clone(),
                context_window: connection.context_window,
                max_output_tokens: connection.max_output_tokens,
                request_timeout_s: connection.request_timeout_s,
                stream_timeout_s: connection.stream_timeout_s,
                stream_idle_timeout_ms: connection.stream_idle_timeout_ms,
                request_max_retries: connection.request_max_retries,
                stream_max_retries: connection.stream_max_retries,
                headers: connection.headers.clone(),
                request_extra: connection.request_extra.clone(),
                models: connection.models.clone(),
            });
        }
        for (name, connection) in &config.connections {
            if preset(name).is_some() {
                continue;
            }
            if name == "magpie" && magpie_gateway.is_some() {
                continue;
            }
            let mut status = credential_status(name, connection, &auth);
            if name == "magpie" {
                status.credential = "Magpie gateway not running".to_string();
                status.kind = "local".to_string();
                status.ready = false;
                status.guidance = Some("Magpie is not running on this computer.".to_string());
            }
            profiles.push(ProfileInfo {
                name: name.clone(),
                label: name.clone(),
                built_in: false,
                saved: true,
                default: default_name.as_deref() == Some(name.as_str()),
                provider: connection.provider,
                api_base: connection.api_base.clone(),
                model: connection.model.clone(),
                default_model: None,
                api_key_env: connection.api_key_env.clone(),
                credential: status.credential,
                credential_kind: status.kind,
                credential_ready: status.ready,
                oauth: connection.oauth.is_some(),
                oauth_account: status.oauth_account,
                oauth_expires_at: status.oauth_expires_at,
                guidance: status.guidance,
                reasoning_effort: connection.reasoning_effort.clone(),
                context_window: connection.context_window,
                max_output_tokens: connection.max_output_tokens,
                request_timeout_s: connection.request_timeout_s,
                stream_timeout_s: connection.stream_timeout_s,
                stream_idle_timeout_ms: connection.stream_idle_timeout_ms,
                request_max_retries: connection.request_max_retries,
                stream_max_retries: connection.stream_max_retries,
                headers: connection.headers.clone(),
                request_extra: connection.request_extra.clone(),
                models: connection.models.clone(),
            });
        }
        Ok(profiles)
    }

    pub fn save_api_key(&self, service: &str, api_key: &str) -> Result<String, HostError> {
        let api_key = api_key.trim();
        if api_key.is_empty() {
            return Err(HostError::message("API key is empty"));
        }
        let mut config = Config::load(&self.home)?;
        let mut auth = AuthStore::load(&self.home)?;
        let env_name = if let Some(connection) = config.connections.get_mut(service) {
            if connection.oauth.is_some() {
                return Err(HostError::message(format!(
                    "{service} uses OAuth; sign in instead of saving an API key"
                )));
            }
            if let Some(env_name) = connection
                .api_key_env
                .clone()
                .filter(|name| !name.is_empty())
            {
                env_name
            } else {
                let env_name = service_env_name(service);
                connection.api_key_env = Some(env_name.clone());
                config.save(&self.home)?;
                env_name
            }
        } else if let Some(preset) = preset(service) {
            preset.api_key_env.to_string()
        } else {
            return Err(HostError::message(format!(
                "unknown connection or profile: {service}"
            )));
        };
        auth.set_api_key(&env_name, api_key);
        auth.save(&self.home)?;
        Ok(format!("Saved API key for {service} ({env_name})."))
    }

    pub fn set_default_connection(&self, connection_name: &str) -> Result<String, HostError> {
        let connection_name = connection_name.trim();
        if connection_name.is_empty() {
            return Err(HostError::message("connection name is required"));
        }
        let mut config = Config::load(&self.home)?;
        let connection = self.resolve_named_connection(&config, connection_name)?;
        config
            .connections
            .insert(connection_name.to_string(), connection);
        config.default_connection = Some(connection_name.to_string());
        config.save(&self.home)?;
        Ok(format!("Default connection set to {connection_name}."))
    }

    pub fn save_custom_connection(
        &self,
        name: &str,
        api_base: &str,
        api_key_env: &str,
    ) -> Result<String, HostError> {
        let name = name.trim();
        if name.is_empty() {
            return Err(HostError::message("connection name is required"));
        }
        if !name.chars().all(|character| {
            character.is_ascii_alphanumeric() || character == '-' || character == '_'
        }) {
            return Err(HostError::message(
                "connection name may contain only letters, digits, '-' and '_'",
            ));
        }
        if preset(name).is_some() {
            return Err(HostError::message(format!(
                "{name} is reserved for a built-in profile"
            )));
        }
        let api_base = api_base.trim();
        if api_base.is_empty() {
            return Err(HostError::message("base URL is required"));
        }
        let parsed = url::Url::parse(api_base)
            .map_err(|_| HostError::message("base URL must be a valid http:// or https:// URL"))?;
        if !matches!(parsed.scheme(), "http" | "https") || parsed.host_str().is_none() {
            return Err(HostError::message(
                "base URL must be a valid http:// or https:// URL",
            ));
        }
        let api_key_env = api_key_env.trim();
        if api_key_env.is_empty() {
            return Err(HostError::message(
                "API key environment variable is required",
            ));
        }
        if api_key_env
            .chars()
            .next()
            .is_some_and(|character| character.is_ascii_digit())
            || !api_key_env
                .chars()
                .all(|character| character.is_ascii_alphanumeric() || character == '_')
        {
            return Err(HostError::message(
                "API key environment variable may contain only ASCII letters, digits, and '_' and cannot start with a digit",
            ));
        }
        let mut config = Config::load(&self.home)?;
        if config.connections.contains_key(name) {
            return Err(HostError::message(format!(
                "connection {name} already exists"
            )));
        }
        let mut connection = Connection::new(ProviderKind::Chat, api_base, "");
        connection.api_key_env = Some(api_key_env.to_string());
        config.connections.insert(name.to_string(), connection);
        config.save(&self.home)?;
        Ok(format!(
            "Added custom connection {name} (openai-chat, {api_key_env})."
        ))
    }

    pub fn select_model(
        &self,
        connection_name: &str,
        model: &str,
        make_default: bool,
    ) -> Result<(), HostError> {
        let model = model.trim();
        if model.is_empty() {
            return Err(HostError::message("model is empty"));
        }
        let mut config = Config::load(&self.home)?;
        let mut connection = self.resolve_named_connection(&config, connection_name)?;
        connection.model = model.to_string();
        connection.reasoning_effort = self.clamp_reasoning_effort(
            Some(connection_name),
            model,
            connection.reasoning_effort.as_deref(),
        );
        config
            .connections
            .insert(connection_name.to_string(), connection);
        if make_default {
            config.default_connection = Some(connection_name.to_string());
        }
        config.save(&self.home)?;
        Ok(())
    }

    pub fn set_default_model(
        &self,
        connection_name: &str,
        model: &str,
    ) -> Result<String, HostError> {
        let model = model.trim();
        if model.is_empty() {
            return Err(HostError::message("model is empty"));
        }
        let mut config = Config::load(&self.home)?;
        let mut connection = self.resolve_named_connection(&config, connection_name)?;
        connection.model = model.to_string();
        connection.reasoning_effort = self.clamp_reasoning_effort(
            Some(connection_name),
            model,
            connection.reasoning_effort.as_deref(),
        );
        config
            .connections
            .insert(connection_name.to_string(), connection);
        config.save(&self.home)?;
        Ok(format!(
            "Default model set to {model} for new sessions on {connection_name}."
        ))
    }

    pub fn set_default_model_effort(
        &self,
        connection_name: &str,
        model: &str,
        effort: Option<String>,
    ) -> Result<String, HostError> {
        let model = model.trim();
        if model.is_empty() {
            return Err(HostError::message("model is empty"));
        }
        let mut config = Config::load(&self.home)?;
        let mut connection = self.resolve_named_connection(&config, connection_name)?;
        let effort =
            self.validate_reasoning_effort(Some(connection_name), model, effort.as_deref())?;
        connection.model = model.to_string();
        connection.reasoning_effort = effort;
        config
            .connections
            .insert(connection_name.to_string(), connection);
        config.default_connection = Some(connection_name.to_string());
        config.save(&self.home)?;
        Ok(format!(
            "Default model set to {model} for new sessions on {connection_name}."
        ))
    }

    pub fn save_connection(
        &self,
        name: &str,
        connection: Connection,
        api_key: Option<&str>,
        remove_key: bool,
        make_default: bool,
    ) -> Result<String, HostError> {
        let name = name.trim();
        if name.is_empty() {
            return Err(HostError::message("connection name is required"));
        }
        if !name.chars().all(|character| {
            character.is_ascii_alphanumeric() || character == '-' || character == '_'
        }) {
            return Err(HostError::message(
                "connection name may contain only letters, digits, '-' and '_'",
            ));
        }
        let api_base = connection.api_base.trim().to_string();
        if api_base.is_empty() {
            return Err(HostError::message("base URL is required"));
        }
        let parsed = url::Url::parse(&api_base)
            .map_err(|_| HostError::message("base URL must be a valid http:// or https:// URL"))?;
        if !matches!(parsed.scheme(), "http" | "https") || parsed.host_str().is_none() {
            return Err(HostError::message(
                "base URL must be a valid http:// or https:// URL",
            ));
        }
        let model = connection.model.trim().to_string();
        if model.is_empty() {
            return Err(HostError::message("model is required"));
        }
        if model.chars().count() > 500 || model.chars().any(char::is_control) {
            return Err(HostError::message("model name is invalid"));
        }
        let api_key_env = connection
            .api_key_env
            .as_deref()
            .map(str::trim)
            .filter(|value| !value.is_empty())
            .map(str::to_string);
        if let Some(env_name) = api_key_env.as_deref() {
            validate_env_name(env_name)?;
        }
        for (header, value) in &connection.headers {
            let header = header.trim();
            if header.is_empty() || header.contains(['\r', '\n']) || value.contains(['\r', '\n']) {
                return Err(HostError::message("connection headers are invalid"));
            }
        }
        if remove_key
            && api_key
                .map(str::trim)
                .is_some_and(|value| !value.is_empty())
        {
            return Err(HostError::message(
                "cannot save and remove an API key at the same time",
            ));
        }
        let mut connection = connection;
        let models = normalize_models(std::mem::take(&mut connection.models))?;
        connection.api_base = api_base;
        connection.model = model;
        connection.api_key_env = api_key_env;
        connection.models = models;
        if let Some(limit) = connection.image_max_bytes {
            if !(1_024..=4_000_000).contains(&limit) {
                return Err(HostError::message(
                    "image_max_bytes must be between 1024 and 4000000",
                ));
            }
        }
        connection.reasoning_effort = self.validate_reasoning_effort(
            Some(name),
            &connection.model,
            connection.reasoning_effort.as_deref(),
        )?;
        let mut config = Config::load(&self.home)?;
        if connection.oauth.is_none() {
            if let Some(existing) = config.connections.get(name) {
                connection.oauth = existing.oauth.clone();
            }
        }
        let mut auth = AuthStore::load(&self.home)?;
        let mut auth_changed = false;
        if remove_key {
            if let Some(env_name) = connection.api_key_env.as_deref() {
                auth_changed |= auth.remove_api_key(env_name);
            }
        } else if let Some(key) = api_key {
            let key = key.trim();
            if key.is_empty() {
                return Err(HostError::message("API key is empty"));
            }
            let env_name = match connection.api_key_env.clone() {
                Some(env_name) => env_name,
                None => {
                    let env_name = service_env_name(name);
                    connection.api_key_env = Some(env_name.clone());
                    env_name
                }
            };
            auth.set_api_key(&env_name, key);
            auth_changed = true;
        }
        let made_default = make_default || config.default_connection.is_none();
        config.connections.insert(name.to_string(), connection);
        if made_default {
            config.default_connection = Some(name.to_string());
        }
        config.save(&self.home)?;
        if auth_changed {
            auth.save(&self.home)?;
        }
        let message = if made_default {
            format!("Saved connection {name} and made it the default.")
        } else {
            format!("Saved connection {name}.")
        };
        Ok(message)
    }

    pub fn delete_connection(&self, name: &str, confirm: bool) -> Result<String, HostError> {
        let name = name.trim();
        if name.is_empty() {
            return Err(HostError::message("connection name is required"));
        }
        if !confirm {
            return Err(HostError::message(
                "confirm deletion to remove a saved connection",
            ));
        }
        let mut config = Config::load(&self.home)?;
        if config.default_connection.as_deref() == Some(name) {
            return Err(HostError::message(format!(
                "cannot delete the default connection {name}; select another default first"
            )));
        }
        if !config.connections.contains_key(name) {
            if preset(name).is_some() {
                return Err(HostError::message(format!(
                    "{name} is a built-in profile that is not saved; there is nothing to delete"
                )));
            }
            return Err(HostError::message(format!("unknown connection {name}")));
        }
        config.connections.remove(name);
        config.model_metadata.remove(name);
        config.save(&self.home)?;
        Ok(format!("Deleted connection {name}."))
    }

    pub fn set_connection_models(
        &self,
        name: &str,
        models: Vec<String>,
    ) -> Result<String, HostError> {
        let name = name.trim();
        if name.is_empty() {
            return Err(HostError::message("connection name is required"));
        }
        let models = normalize_models(models)?;
        let mut config = Config::load(&self.home)?;
        let mut connection = self.resolve_named_connection(&config, name)?;
        connection.models = models;
        config.connections.insert(name.to_string(), connection);
        config.save(&self.home)?;
        Ok(format!("Updated models for {name}."))
    }

    pub fn set_session_model(
        &self,
        id: &str,
        connection_name: &str,
        model: &str,
    ) -> Result<SessionMeta, HostError> {
        let model = model.trim();
        if model.is_empty() {
            return Err(HostError::message("model is empty"));
        }
        let (meta, dir) = find_session(&self.home, id)?;
        let _lock = SessionLock::acquire(&dir, &meta.id)?;
        let config = Config::load(&self.home)?;
        let mut connection = self.resolve_named_connection(&config, connection_name)?;
        connection.model = model.to_string();
        let (context_window, context_window_source) =
            self.resolve_connection_window(Some(connection_name), &connection);
        let mut meta = try_load_session(&dir)?.unwrap_or(meta);
        meta.connection = Some(connection_name.to_string());
        meta.provider = connection.provider;
        meta.api_base = connection.api_base;
        meta.api_key_env = connection.api_key_env;
        meta.reasoning_effort = match meta.reasoning_effort.as_deref() {
            Some(effort) => self.clamp_reasoning_effort(Some(connection_name), model, Some(effort)),
            None => self.clamp_reasoning_effort(
                Some(connection_name),
                model,
                connection.reasoning_effort.as_deref(),
            ),
        };
        meta.model = model.to_string();
        meta.context_window = context_window;
        meta.context_window_source = context_window_source;
        meta.updated_at = now_string();
        save_session(&dir, &meta)?;
        Ok(meta)
    }

    pub fn set_session_model_effort(
        &self,
        id: &str,
        connection_name: &str,
        model: &str,
        effort: Option<String>,
    ) -> Result<SessionMeta, HostError> {
        let model = model.trim();
        if model.is_empty() {
            return Err(HostError::message("model is empty"));
        }
        let (meta, dir) = find_session(&self.home, id)?;
        let _lock = SessionLock::acquire(&dir, &meta.id)?;
        let config = Config::load(&self.home)?;
        let mut connection = self.resolve_named_connection(&config, connection_name)?;
        connection.model = model.to_string();
        let effort =
            self.validate_reasoning_effort(Some(connection_name), model, effort.as_deref())?;
        let (context_window, context_window_source) =
            self.resolve_connection_window(Some(connection_name), &connection);
        let mut meta = try_load_session(&dir)?.unwrap_or(meta);
        meta.connection = Some(connection_name.to_string());
        meta.provider = connection.provider;
        meta.api_base = connection.api_base;
        meta.api_key_env = connection.api_key_env;
        meta.model = model.to_string();
        meta.reasoning_effort = effort;
        meta.context_window = context_window;
        meta.context_window_source = context_window_source;
        meta.updated_at = now_string();
        save_session(&dir, &meta)?;
        Ok(meta)
    }
}

fn validate_env_name(env_name: &str) -> Result<(), HostError> {
    if env_name
        .chars()
        .next()
        .is_some_and(|character| character.is_ascii_digit())
        || !env_name
            .chars()
            .all(|character| character.is_ascii_alphanumeric() || character == '_')
    {
        return Err(HostError::message(
            "API key environment variable may contain only ASCII letters, digits, and '_' and cannot start with a digit",
        ));
    }
    Ok(())
}

fn validate_probe_base(api_base: &str) -> Result<(), HostError> {
    if api_base.trim().is_empty() {
        return Err(HostError::message("base URL is required"));
    }
    let parsed = url::Url::parse(api_base.trim())
        .map_err(|_| HostError::message("base URL must be a valid http:// or https:// URL"))?;
    if !matches!(parsed.scheme(), "http" | "https")
        || parsed.host_str().is_none()
        || !parsed.username().is_empty()
        || parsed.password().is_some()
    {
        return Err(HostError::message(
            "base URL must be a valid http:// or https:// URL",
        ));
    }
    Ok(())
}

fn validate_header(header: &str, value: &str) -> Result<(), HostError> {
    let header = header.trim();
    if header.is_empty() || header.contains(['\r', '\n']) || value.contains(['\r', '\n']) {
        return Err(HostError::message("connection headers are invalid"));
    }
    Ok(())
}

fn redact_secrets(mut message: String, secrets: &[String]) -> String {
    for secret in secrets {
        if !secret.is_empty() {
            message = message.replace(secret, "[redacted]");
        }
    }
    message
}

fn normalize_models(models: Vec<String>) -> Result<Vec<String>, HostError> {
    let mut normalized: Vec<String> = Vec::new();
    for raw in models {
        let model = raw.trim();
        if model.is_empty() {
            continue;
        }
        if model.chars().count() > 1000 {
            return Err(HostError::message(
                "model name is too long; limit 1000 characters",
            ));
        }
        if model.chars().any(char::is_control) {
            return Err(HostError::message("model name contains invalid characters"));
        }
        if !normalized.iter().any(|existing| existing == model) {
            normalized.push(model.to_string());
        }
    }
    if normalized.len() > 1000 {
        return Err(HostError::message("too many models; limit 1000"));
    }
    let bytes = serde_json::to_vec(&normalized)?;
    if bytes.len() > 100_000 {
        return Err(HostError::message(
            "models list is too large; limit 100000 bytes",
        ));
    }
    Ok(normalized)
}
