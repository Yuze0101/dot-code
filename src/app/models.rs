//! Model catalog queries.
use crate::core::provider::ModelInfo;
use crate::host::Config;

pub fn list_models(config: &Config) -> Result<Vec<ModelInfo>, String> {
    crate::host::provider::list_models(config).map_err(|error| error.to_string())
}
