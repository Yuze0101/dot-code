use crate::config::Config;
use crate::error::HostError;
use crate::host::Host;
use crate::session_store::{
    find_session, now_string, save_session, try_load_session, SessionLock, SessionMeta,
};
use dot_code_core::shellenv::ShellEnvironmentPolicy;
use serde::Serialize;
use serde_json::Value;

#[derive(Clone, Debug, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct SettingsSummary {
    pub approval_policy: String,
    pub progress_updates: bool,
    pub max_cost_usd: Option<f64>,
    pub data_dir: String,
    pub config_path: String,
    pub sessions_path: String,
    pub trash_path: String,
    pub home: String,
    pub default_connection: Option<String>,
    pub default_model: Option<String>,
    pub bash_timeout_s: Option<u64>,
    pub request_max_retries: Option<u32>,
    pub stream_max_retries: Option<u32>,
    pub stream_idle_timeout_ms: Option<u64>,
    pub retry_budget_s: Option<u64>,
    pub unbounded_connection_retries: Option<bool>,
    pub shell_environment_policy: Option<ShellEnvironmentPolicy>,
}

impl Host {
    pub fn settings(&self) -> Result<SettingsSummary, HostError> {
        let config = Config::load(&self.home)?;
        let default_model = config
            .select_default()
            .map(|(_, connection)| connection.model)
            .filter(|model| !model.is_empty());
        let root = self.home.root().display().to_string();
        Ok(SettingsSummary {
            approval_policy: config.approval_policy.as_str().to_string(),
            progress_updates: config.progress_updates.unwrap_or(true),
            max_cost_usd: config.max_cost_usd,
            data_dir: root.clone(),
            config_path: self.home.config_path().display().to_string(),
            sessions_path: self.home.sessions_dir().display().to_string(),
            trash_path: self.home.trash_dir().display().to_string(),
            home: root,
            default_connection: config.default_connection.clone(),
            default_model,
            bash_timeout_s: config.bash_timeout_s,
            request_max_retries: config.request_max_retries,
            stream_max_retries: config.stream_max_retries,
            stream_idle_timeout_ms: config.stream_idle_timeout_ms,
            retry_budget_s: config.retry_budget_s,
            unbounded_connection_retries: config.unbounded_connection_retries,
            shell_environment_policy: config.shell_environment_policy.clone(),
        })
    }

    pub fn set_progress_updates(&self, enabled: bool) -> Result<(), HostError> {
        let mut config = Config::load(&self.home)?;
        config.progress_updates = Some(enabled);
        config.save(&self.home)
    }

    pub fn set_max_cost_usd(&self, value: Option<f64>) -> Result<(), HostError> {
        if value.is_some_and(|limit| !limit.is_finite() || limit < 0.0) {
            return Err(HostError::message(
                "maximum cost must be a non-negative number",
            ));
        }
        let mut config = Config::load(&self.home)?;
        config.max_cost_usd = value;
        config.save(&self.home)
    }

    pub fn set_advanced(&self, values: &Value) -> Result<String, HostError> {
        let Some(object) = values.as_object() else {
            return Err(HostError::message(
                "advanced settings must be a JSON object",
            ));
        };
        let mut config = Config::load(&self.home)?;
        if let Some(value) = object.get("bashTimeoutS") {
            config.bash_timeout_s = optional_number(value, 1, 86_400, "bash timeout")?;
        }
        if let Some(value) = object.get("requestMaxRetries") {
            config.request_max_retries = optional_number(value, 0, 100, "request retries")?;
        }
        if let Some(value) = object.get("streamMaxRetries") {
            config.stream_max_retries = optional_number(value, 0, 100, "stream retries")?;
        }
        if let Some(value) = object.get("streamIdleTimeoutMs") {
            config.stream_idle_timeout_ms =
                optional_number(value, 1, 3_600_000, "stream idle timeout")?;
        }
        if let Some(value) = object.get("retryBudgetS") {
            config.retry_budget_s = optional_number(value, 0, 86_400, "retry budget")?;
        }
        if let Some(value) = object.get("unboundedConnectionRetries") {
            config.unbounded_connection_retries = if value.is_null() {
                None
            } else {
                Some(value.as_bool().ok_or_else(|| {
                    HostError::message("unbounded connection retries must be true or false")
                })?)
            };
        }
        if let Some(value) = object.get("shellEnvironmentPolicy") {
            config.shell_environment_policy = if value.is_null() {
                None
            } else {
                let parsed = match value {
                    Value::String(text) => {
                        if text.trim().is_empty() {
                            return Err(HostError::message(
                                "invalid shell environment policy: empty JSON string",
                            ));
                        }
                        serde_json::from_str::<Value>(text).map_err(|error| {
                            HostError::message(format!("invalid shell environment policy: {error}"))
                        })?
                    }
                    other => other.clone(),
                };
                let mut policy: ShellEnvironmentPolicy =
                    serde_json::from_value(parsed).map_err(|error| {
                        HostError::message(format!("invalid shell environment policy: {error}"))
                    })?;
                normalize_shell_policy(&mut policy)?;
                Some(policy)
            };
        }
        config.save(&self.home)?;
        Ok("Advanced settings saved.".to_string())
    }

    pub fn set_session_progress_updates(
        &self,
        id: &str,
        enabled: Option<bool>,
    ) -> Result<SessionMeta, HostError> {
        let (meta, dir) = find_session(&self.home, id)?;
        let _lock = SessionLock::acquire(&dir, &meta.id)?;
        let mut meta = try_load_session(&dir)?.unwrap_or(meta);
        meta.progress_updates = enabled;
        meta.updated_at = now_string();
        save_session(&dir, &meta)?;
        Ok(meta)
    }

    pub fn set_session_effort(
        &self,
        id: &str,
        effort: Option<String>,
    ) -> Result<SessionMeta, HostError> {
        let (meta, dir) = find_session(&self.home, id)?;
        let _lock = SessionLock::acquire(&dir, &meta.id)?;
        let mut meta = try_load_session(&dir)?.unwrap_or(meta);
        meta.reasoning_effort = self.validate_reasoning_effort(
            meta.connection.as_deref(),
            &meta.model,
            effort.as_deref(),
        )?;
        meta.updated_at = now_string();
        save_session(&dir, &meta)?;
        Ok(meta)
    }

    pub fn set_default_effort(&self, effort: Option<String>) -> Result<String, HostError> {
        let mut config = Config::load(&self.home)?;
        let name = config
            .select_default()
            .map(|(name, _)| name)
            .or_else(|| config.default_connection.clone())
            .ok_or_else(|| HostError::message("no default connection configured"))?;
        let mut connection = self.resolve_named_connection(&config, &name)?;
        connection.reasoning_effort =
            self.validate_reasoning_effort(Some(&name), &connection.model, effort.as_deref())?;
        let effort = connection.reasoning_effort.clone();
        config.connections.insert(name.clone(), connection);
        config.save(&self.home)?;
        Ok(match effort {
            Some(value) => format!("Reasoning effort set to {value} for new sessions on {name}."),
            None => format!("Reasoning effort cleared for new sessions on {name}."),
        })
    }
}

fn optional_number<T>(
    value: &Value,
    min: u64,
    max: u64,
    label: &str,
) -> Result<Option<T>, HostError>
where
    T: TryFrom<u64>,
{
    if value.is_null() {
        return Ok(None);
    }
    let number = value
        .as_u64()
        .ok_or_else(|| HostError::message(format!("{label} must be a whole number")))?;
    if number < min || number > max {
        return Err(HostError::message(format!(
            "{label} must be between {min} and {max}"
        )));
    }
    let converted =
        T::try_from(number).map_err(|_| HostError::message(format!("{label} is out of range")))?;
    Ok(Some(converted))
}

fn normalize_shell_policy(policy: &mut ShellEnvironmentPolicy) -> Result<(), HostError> {
    if let Some(inherit) = policy.inherit.as_mut() {
        *inherit = inherit.trim().to_ascii_lowercase();
        if !matches!(inherit.as_str(), "all" | "core" | "none") {
            return Err(HostError::message(
                "shell environment inherit must be all, core, or none",
            ));
        }
    }
    if policy
        .exclude
        .iter()
        .any(|pattern| pattern.trim().is_empty())
    {
        return Err(HostError::message(
            "shell environment exclude patterns cannot be empty",
        ));
    }
    if policy
        .include_only
        .iter()
        .any(|pattern| pattern.trim().is_empty())
    {
        return Err(HostError::message(
            "shell environment include patterns cannot be empty",
        ));
    }
    for key in policy.set.keys() {
        if key.is_empty()
            || key
                .chars()
                .next()
                .is_some_and(|character| character.is_ascii_digit())
            || !key
                .chars()
                .all(|character| character.is_ascii_alphanumeric() || character == '_')
        {
            return Err(HostError::message(format!(
                "invalid shell environment variable name: {key}"
            )));
        }
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::host::ApiLogin;
    use crate::Connection;
    use dot_code_core::provider::ProviderKind;

    fn login(host: &Host) {
        host.login_api(ApiLogin {
            service: "local".to_string(),
            api_key: "offline-key".to_string(),
            default: true,
            provider: Some(ProviderKind::Responses),
            api_base: Some("http://127.0.0.1:1/v1".to_string()),
            model: Some("test-model".to_string()),
            api_key_env: Some("DOT_CODE_SETTINGS_TEST_KEY".to_string()),
        })
        .unwrap();
    }

    #[test]
    fn settings_persist_progress_updates_and_max_cost() {
        let root = tempfile::tempdir().unwrap();
        let host = Host::at(root.path().to_path_buf()).unwrap();
        let initial = host.settings().unwrap();
        assert!(initial.progress_updates);
        assert_eq!(initial.max_cost_usd, None);
        assert_eq!(
            initial.config_path,
            root.path().join("config.json").display().to_string()
        );
        host.set_progress_updates(false).unwrap();
        host.set_max_cost_usd(Some(2.5)).unwrap();
        let reloaded = Host::at(root.path().to_path_buf()).unwrap();
        let updated = reloaded.settings().unwrap();
        assert!(!updated.progress_updates);
        assert_eq!(updated.max_cost_usd, Some(2.5));
        reloaded.set_max_cost_usd(None).unwrap();
        assert_eq!(
            Host::at(root.path().to_path_buf())
                .unwrap()
                .settings()
                .unwrap()
                .max_cost_usd,
            None
        );
        assert!(reloaded.set_max_cost_usd(Some(-1.0)).is_err());
        assert!(reloaded.set_max_cost_usd(Some(f64::NAN)).is_err());
    }

    #[test]
    fn connection_image_max_bytes_is_validated_and_persisted() {
        let root = tempfile::tempdir().unwrap();
        let host = Host::at(root.path().to_path_buf()).unwrap();
        login(&host);
        let mut connection = Connection::new(
            ProviderKind::Chat,
            "https://api.example.test/v1",
            "vision-model",
        );
        connection.image_max_bytes = Some(512);
        assert!(host
            .save_connection("image-too-small", connection.clone(), None, false, false)
            .is_err());
        connection.image_max_bytes = Some(4_000_001);
        assert!(host
            .save_connection("image-too-large", connection.clone(), None, false, false)
            .is_err());
        connection.image_max_bytes = Some(1_500_000);
        host.save_connection("image-bounded", connection, None, false, false)
            .unwrap();
        let config = Config::load(&host.home).unwrap();
        assert_eq!(
            config.connections["image-bounded"].image_max_bytes,
            Some(1_500_000)
        );
    }

    #[test]
    fn session_effort_updates_meta_and_default_effort_applies_to_new_sessions() {
        let root = tempfile::tempdir().unwrap();
        let work = tempfile::tempdir().unwrap();
        let host = Host::at(root.path().to_path_buf()).unwrap();
        login(&host);
        let created = host.create_session(work.path()).unwrap();
        assert_eq!(created.reasoning_effort, None);
        let updated = host
            .set_session_effort(&created.id, Some("high".to_string()))
            .unwrap();
        assert_eq!(updated.reasoning_effort.as_deref(), Some("high"));
        let reloaded = Host::at(root.path().to_path_buf())
            .unwrap()
            .sessions()
            .unwrap()
            .into_iter()
            .find(|meta| meta.id == created.id)
            .unwrap();
        assert_eq!(reloaded.reasoning_effort.as_deref(), Some("high"));
        host.set_default_effort(Some("medium".to_string())).unwrap();
        let next = host.create_session(work.path()).unwrap();
        assert_eq!(next.reasoning_effort.as_deref(), Some("medium"));
        let cleared = host.set_session_effort(&created.id, None).unwrap();
        assert_eq!(cleared.reasoning_effort, None);
    }
}
