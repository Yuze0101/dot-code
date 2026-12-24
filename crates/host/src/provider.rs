use crate::Config;
use crate::SessionMeta;
use dot_code_core::config::Connection;
use dot_code_core::magpie::{self, Gateway};
use dot_code_core::provider::ModelInfo;

/// Discover the local magpie gateway, with an optional URL from config.
pub fn discover_gateway(config: &Config) -> Result<Gateway, String> {
    if let Some(url) = config
        .gateway
        .as_deref()
        .map(str::trim)
        .filter(|url| !url.is_empty())
    {
        let base = magpie::normalize_base(url);
        return magpie::probe(&base)
            .ok_or_else(|| format!("Cannot reach magpie gateway at {base}. Is `magpie` running?"));
    }
    magpie::discover().ok_or_else(|| {
        "Cannot reach the local magpie gateway (http://127.0.0.1:3425/v1). Start magpie or set MAGPIE_GATEWAY / config gateway.".to_string()
    })
}

pub fn list_models(config: &Config) -> Result<Vec<ModelInfo>, String> {
    Ok(discover_gateway(config)?.models)
}

pub fn resolve_model(
    config: &Config,
    meta: &SessionMeta,
    model_override: Option<&str>,
) -> Result<(Gateway, String), String> {
    let gateway = discover_gateway(config)?;
    let model = model_override
        .map(str::trim)
        .filter(|model| !model.is_empty())
        .map(ToString::to_string)
        .or_else(|| meta.model.clone())
        .or_else(|| config.default_model.clone())
        .or_else(|| gateway.first_model())
        .ok_or_else(|| "magpie returned no models".to_string())?;
    Ok((gateway, model))
}

pub fn resolve_connection(
    config: &Config,
    meta: &SessionMeta,
    model_override: Option<&str>,
) -> Result<Connection, String> {
    let (gateway, model) = resolve_model(config, meta, model_override)?;
    let mut connection = gateway.connection(model);
    connection.reasoning_effort = meta
        .reasoning_effort
        .clone()
        .or_else(|| config.reasoning_effort.clone());
    Ok(connection)
}
