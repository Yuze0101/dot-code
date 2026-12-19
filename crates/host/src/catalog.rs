use dot_code_core::provider::ProviderKind;

#[derive(Clone, Copy, Debug)]
pub struct Preset {
    pub name: &'static str,
    pub label: &'static str,
    pub provider: ProviderKind,
    pub api_base: &'static str,
    pub api_key_env: &'static str,
    pub default_model: &'static str,
}

pub const PRESETS: &[Preset] = &[
    Preset {
        name: "openai",
        label: "OpenAI",
        provider: ProviderKind::Responses,
        api_base: "https://api.openai.com/v1",
        api_key_env: "OPENAI_API_KEY",
        default_model: "gpt-6.1-sol",
    },
    Preset {
        name: "anthropic",
        label: "Anthropic",
        provider: ProviderKind::Anthropic,
        api_base: "https://api.anthropic.com/v1",
        api_key_env: "ANTHROPIC_API_KEY",
        default_model: "claude-opus-5-5",
    },
    Preset {
        name: "openrouter",
        label: "OpenRouter",
        provider: ProviderKind::Chat,
        api_base: "https://openrouter.ai/api/v1",
        api_key_env: "OPENROUTER_API_KEY",
        default_model: "openrouter/auto",
    },
    Preset {
        name: "deepseek",
        label: "DeepSeek",
        provider: ProviderKind::Chat,
        api_base: "https://api.deepseek.com/v1",
        api_key_env: "DEEPSEEK_API_KEY",
        default_model: "deepseek-chat",
    },
    Preset {
        name: "gemini",
        label: "Google Gemini",
        provider: ProviderKind::Chat,
        api_base: "https://generativelanguage.googleapis.com/v1beta/openai",
        api_key_env: "GEMINI_API_KEY",
        default_model: "gemini-2.5-pro",
    },
    Preset {
        name: "xai",
        label: "xAI",
        provider: ProviderKind::Chat,
        api_base: "https://api.x.ai/v1",
        api_key_env: "XAI_API_KEY",
        default_model: "grok-4",
    },
    Preset {
        name: "groq",
        label: "Groq",
        provider: ProviderKind::Chat,
        api_base: "https://api.groq.com/openai/v1",
        api_key_env: "GROQ_API_KEY",
        default_model: "openai/gpt-oss-120b",
    },
    Preset {
        name: "zai",
        label: "Z.ai",
        provider: ProviderKind::Chat,
        api_base: "https://api.z.ai/api/paas/v4",
        api_key_env: "ZAI_API_KEY",
        default_model: "glm-4.6",
    },
    Preset {
        name: "minimax",
        label: "MiniMax",
        provider: ProviderKind::Chat,
        api_base: "https://api.minimax.io/v1",
        api_key_env: "MINIMAX_API_KEY",
        default_model: "MiniMax-M2",
    },
    Preset {
        name: "mistral",
        label: "Mistral",
        provider: ProviderKind::Chat,
        api_base: "https://api.mistral.ai/v1",
        api_key_env: "MISTRAL_API_KEY",
        default_model: "mistral-large-latest",
    },
];

pub fn preset(name: &str) -> Option<&'static Preset> {
    PRESETS.iter().find(|preset| preset.name == name)
}

pub fn presets() -> &'static [Preset] {
    PRESETS
}

pub fn context_window(model: &str) -> Option<u64> {
    let lower = model.to_ascii_lowercase();
    let slug = lower.rsplit('/').next().unwrap_or(lower.as_str());
    let table: &[(&str, u64)] = &[
        ("gpt-6.1", 1_000_000),
        ("gpt-6", 1_000_000),
        ("gpt-5", 400_000),
        ("gpt-4.1", 1_047_576),
        ("gpt-4o", 128_000),
        ("gpt-oss", 131_072),
        ("claude-", 200_000),
        ("gemini-", 1_048_576),
        ("deepseek-", 128_000),
        ("grok-4", 256_000),
        ("glm-", 202_752),
        ("minimax-", 204_800),
        ("mistral-large", 131_072),
        ("qwen", 262_144),
        ("kimi-", 262_144),
        ("openrouter/auto", 128_000),
    ];
    table
        .iter()
        .find(|(prefix, _)| slug.starts_with(prefix) || lower.starts_with(prefix))
        .map(|(_, window)| *window)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn catalog_knows_context_windows_for_builtin_models() {
        assert_eq!(context_window("gpt-4o-mini"), Some(128_000));
        assert_eq!(context_window("claude-opus-5-5"), Some(200_000));
        assert_eq!(context_window("unknown-model"), None);
    }
}
