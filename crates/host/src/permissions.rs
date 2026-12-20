use crate::config::Config;
use crate::error::HostError;
use crate::host::Host;
use dot_code_core::interaction::ApprovalPolicy;
use serde::{Deserialize, Serialize};
use std::str::FromStr;

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum PermissionEffect {
    #[default]
    Allow,
    Ask,
    Deny,
}

impl PermissionEffect {
    pub fn as_str(self) -> &'static str {
        match self {
            PermissionEffect::Allow => "allow",
            PermissionEffect::Ask => "ask",
            PermissionEffect::Deny => "deny",
        }
    }
}

impl FromStr for PermissionEffect {
    type Err = String;

    fn from_str(value: &str) -> Result<Self, Self::Err> {
        match value.trim() {
            "allow" => Ok(PermissionEffect::Allow),
            "ask" => Ok(PermissionEffect::Ask),
            "deny" => Ok(PermissionEffect::Deny),
            other => Err(format!(
                "unknown permission effect {other:?}; expected allow, ask, or deny"
            )),
        }
    }
}

#[derive(Clone, Debug, Default, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct ToolPermission {
    pub tool: String,
    pub label: String,
    pub dangerous: bool,
    pub effect: PermissionEffect,
    pub locked: bool,
    pub locked_reason: Option<String>,
}

#[derive(Clone, Debug, Default, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct ToolPermissionMatrix {
    pub available: bool,
    pub reason: Option<String>,
    pub rows: Vec<ToolPermission>,
}

pub fn effective_bash_permission(config: &Config) -> PermissionEffect {
    if let Some(effect) = config.tool_permissions.get("bash") {
        return *effect;
    }
    match config.approval_policy {
        ApprovalPolicy::AllowAll => PermissionEffect::Allow,
        ApprovalPolicy::Dangerous | ApprovalPolicy::Ask => PermissionEffect::Ask,
    }
}

pub fn bash_denied(config: &Config) -> bool {
    config.tool_permissions.get("bash") == Some(&PermissionEffect::Deny)
}

impl Host {
    pub fn tool_permissions(&self) -> ToolPermissionMatrix {
        let config = match Config::load(&self.home) {
            Ok(config) => config,
            Err(error) => {
                return ToolPermissionMatrix {
                    available: false,
                    reason: Some(format!("Tool permissions are unavailable: {error}")),
                    rows: Vec::new(),
                };
            }
        };
        let effect = effective_bash_permission(&config);
        ToolPermissionMatrix {
            available: true,
            reason: None,
            rows: vec![
                ToolPermission {
                    tool: "bash".to_string(),
                    label: "Bash".to_string(),
                    dangerous: true,
                    effect,
                    locked: false,
                    locked_reason: None,
                },
                ToolPermission {
                    tool: "read".to_string(),
                    label: "Read files".to_string(),
                    dangerous: false,
                    effect,
                    locked: true,
                    locked_reason: Some(
                        "Reads run inside Bash and follow the Bash permission.".to_string(),
                    ),
                },
                ToolPermission {
                    tool: "write".to_string(),
                    label: "Edit files".to_string(),
                    dangerous: true,
                    effect,
                    locked: true,
                    locked_reason: Some(
                        "Writes run inside Bash and follow the Bash permission.".to_string(),
                    ),
                },
                ToolPermission {
                    tool: "network".to_string(),
                    label: "Network access".to_string(),
                    dangerous: true,
                    effect,
                    locked: true,
                    locked_reason: Some(
                        "Network commands run inside Bash and follow the Bash permission."
                            .to_string(),
                    ),
                },
                ToolPermission {
                    tool: "mcp".to_string(),
                    label: "MCP tools".to_string(),
                    dangerous: false,
                    effect: PermissionEffect::Deny,
                    locked: true,
                    locked_reason: Some("MCP tools are not supported by this host.".to_string()),
                },
            ],
        }
    }

    pub fn set_tool_permission(
        &self,
        tool: &str,
        effect: PermissionEffect,
    ) -> Result<(), HostError> {
        let tool = tool.trim();
        if tool != "bash" {
            let matrix = self.tool_permissions();
            let reason = matrix
                .rows
                .iter()
                .find(|row| row.tool == tool)
                .and_then(|row| row.locked_reason.clone())
                .unwrap_or_else(|| format!("unknown tool domain: {tool}"));
            return Err(HostError::message(reason));
        }
        let mut config = Config::load(&self.home)?;
        match effect {
            PermissionEffect::Allow => {
                config.approval_policy = ApprovalPolicy::AllowAll;
                config.tool_permissions.remove("bash");
            }
            PermissionEffect::Ask => {
                config.approval_policy = ApprovalPolicy::Ask;
                config.tool_permissions.remove("bash");
            }
            PermissionEffect::Deny => {
                config.approval_policy = ApprovalPolicy::Ask;
                config
                    .tool_permissions
                    .insert("bash".to_string(), PermissionEffect::Deny);
            }
        }
        config.save(&self.home)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn bash_permissions_round_trip_and_locked_domains_do_not_write() {
        let home = tempfile::tempdir().unwrap();
        let host = Host::at(home.path().to_path_buf()).unwrap();
        let matrix = host.tool_permissions();
        assert!(matrix.available);
        assert_eq!(
            matrix
                .rows
                .iter()
                .find(|row| row.tool == "bash")
                .unwrap()
                .effect,
            PermissionEffect::Allow
        );
        host.set_tool_permission("bash", PermissionEffect::Ask)
            .unwrap();
        assert_eq!(
            host.tool_permissions()
                .rows
                .iter()
                .find(|row| row.tool == "bash")
                .unwrap()
                .effect,
            PermissionEffect::Ask
        );
        host.set_tool_permission("bash", PermissionEffect::Deny)
            .unwrap();
        let config = Config::load(&host.home).unwrap();
        assert!(bash_denied(&config));
        let error = host
            .set_tool_permission("read", PermissionEffect::Allow)
            .unwrap_err()
            .to_string();
        assert!(error.contains("Bash"));
    }
}
