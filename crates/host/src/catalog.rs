use dot_code_core::provider::{normalize_reasoning_efforts, ProviderKind};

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
        name: "aimlapi",
        label: "AI/ML API",
        provider: ProviderKind::Chat,
        api_base: "https://api.aimlapi.com/v1",
        api_key_env: "AIMLAPI_API_KEY",
        default_model: "anthropic/claude-opus-5.5",
    },
    Preset {
        name: "kimi",
        label: "Moonshot Kimi",
        provider: ProviderKind::Chat,
        api_base: "https://api.moonshot.ai/v1",
        api_key_env: "MOONSHOT_API_KEY",
        default_model: "kimi-k3.1-pro",
    },
    Preset {
        name: "kimi-cn",
        label: "Moonshot Kimi (CN)",
        provider: ProviderKind::Chat,
        api_base: "https://api.moonshot.cn/v1",
        api_key_env: "MOONSHOT_API_KEY",
        default_model: "kimi-k3.1-pro",
    },
    Preset {
        name: "qwen",
        label: "Alibaba Qwen",
        provider: ProviderKind::Chat,
        api_base: "https://dashscope-intl.aliyuncs.com/compatible-mode/v1",
        api_key_env: "DASHSCOPE_API_KEY",
        default_model: "qwen3.8-max",
    },
    Preset {
        name: "qwen-cn",
        label: "Alibaba Qwen (CN)",
        provider: ProviderKind::Chat,
        api_base: "https://dashscope.aliyuncs.com/compatible-mode/v1",
        api_key_env: "DASHSCOPE_API_KEY",
        default_model: "qwen3.8-max",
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
        name: "zhipu",
        label: "Zhipu GLM (CN)",
        provider: ProviderKind::Chat,
        api_base: "https://open.bigmodel.cn/api/paas/v4",
        api_key_env: "ZHIPU_API_KEY",
        default_model: "glm-5.3",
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
        name: "minimax-cn",
        label: "MiniMax (CN)",
        provider: ProviderKind::Chat,
        api_base: "https://api.minimax.cn/v1",
        api_key_env: "MINIMAX_API_KEY",
        default_model: "MiniMax-M3",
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

const EFFORTS_BASIC: &[&str] = &["low", "medium", "high"];
const EFFORTS_XHIGH: &[&str] = &["low", "medium", "high", "xhigh"];
const EFFORTS_MAX: &[&str] = &["low", "medium", "high", "xhigh", "max"];
const EFFORTS_PRO: &[&str] = &["medium", "high", "xhigh"];

fn family_reasoning_efforts(slug: &str) -> Option<&'static [&'static str]> {
    if slug.contains("gpt-oss") {
        return Some(EFFORTS_BASIC);
    }
    if slug.starts_with("gpt-6") {
        return Some(EFFORTS_MAX);
    }
    if slug.starts_with("gpt-5") {
        if slug.ends_with("-pro") {
            return Some(EFFORTS_PRO);
        }
        return Some(EFFORTS_XHIGH);
    }
    if slug.contains("codex") {
        return Some(EFFORTS_XHIGH);
    }
    if slug.starts_with("o1") || slug.starts_with("o3") || slug.starts_with("o4") {
        return Some(EFFORTS_BASIC);
    }
    if slug.starts_with("gpt-4") || slug.starts_with("gpt-3") || slug.starts_with("chatgpt") {
        return Some(&[]);
    }
    if slug.starts_with("claude-") {
        if slug.starts_with("claude-opus-5") || slug.starts_with("claude-fable-5") {
            return Some(EFFORTS_MAX);
        }
        if slug.starts_with("claude-opus-4-5")
            || slug.starts_with("claude-opus-4-6")
            || slug.starts_with("claude-sonnet-4-6")
            || slug.starts_with("claude-sonnet-5")
            || slug.starts_with("claude-haiku-5")
        {
            return Some(EFFORTS_BASIC);
        }
        return Some(&[]);
    }
    if slug.starts_with("gemini-") {
        if slug.starts_with("gemini-1") {
            return Some(&[]);
        }
        return Some(EFFORTS_BASIC);
    }
    if slug.starts_with("grok-4") {
        return Some(EFFORTS_BASIC);
    }
    if slug.starts_with("deepseek-")
        || slug.starts_with("mistral")
        || slug.starts_with("mixtral")
        || slug.starts_with("llama")
        || slug.starts_with("minimax")
        || slug.starts_with("glm-")
        || slug.starts_with("kimi-")
        || slug.starts_with("qwen")
    {
        return Some(&[]);
    }
    None
}

pub fn reasoning_efforts_for(model: &str) -> Vec<String> {
    let lower = model.trim().to_ascii_lowercase();
    let slug = lower.rsplit('/').next().unwrap_or(lower.as_str());
    match family_reasoning_efforts(slug) {
        Some(levels) => normalize_reasoning_efforts(levels.iter().copied()),
        None => normalize_reasoning_efforts(EFFORTS_BASIC.iter().copied()),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn presets_cover_openai_compatible_services_without_cloud_sdks() {
        for (name, base, env) in [
            ("aimlapi", "https://api.aimlapi.com/v1", "AIMLAPI_API_KEY"),
            ("kimi", "https://api.moonshot.ai/v1", "MOONSHOT_API_KEY"),
            ("kimi-cn", "https://api.moonshot.cn/v1", "MOONSHOT_API_KEY"),
            (
                "qwen",
                "https://dashscope-intl.aliyuncs.com/compatible-mode/v1",
                "DASHSCOPE_API_KEY",
            ),
            (
                "qwen-cn",
                "https://dashscope.aliyuncs.com/compatible-mode/v1",
                "DASHSCOPE_API_KEY",
            ),
            (
                "zhipu",
                "https://open.bigmodel.cn/api/paas/v4",
                "ZHIPU_API_KEY",
            ),
            ("minimax-cn", "https://api.minimax.cn/v1", "MINIMAX_API_KEY"),
        ] {
            let preset = preset(name).unwrap_or_else(|| panic!("missing preset {name}"));
            assert_eq!(preset.provider, ProviderKind::Chat);
            assert_eq!(preset.api_base, base);
            assert_eq!(preset.api_key_env, env);
            assert!(!preset.default_model.is_empty());
        }
    }

    #[test]
    fn catalog_knows_context_windows_for_builtin_models() {
        assert_eq!(context_window("gpt-4o-mini"), Some(128_000));
        assert_eq!(context_window("claude-opus-5-5"), Some(200_000));
        assert_eq!(context_window("unknown-model"), None);
    }

    #[test]
    fn reasoning_efforts_vary_by_model_family() {
        assert_eq!(
            reasoning_efforts_for("gpt-6.1-sol"),
            vec!["low", "medium", "high", "xhigh", "max"]
        );
        assert_eq!(
            reasoning_efforts_for("claude-opus-5-5"),
            vec!["low", "medium", "high", "xhigh", "max"]
        );
        assert_eq!(
            reasoning_efforts_for("claude-sonnet-4-6"),
            vec!["low", "medium", "high"]
        );
        assert!(reasoning_efforts_for("gpt-4o-mini").is_empty());
        assert_eq!(
            reasoning_efforts_for("vendor/custom-model"),
            vec!["low", "medium", "high"]
        );
    }
}
