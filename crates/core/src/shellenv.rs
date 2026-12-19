use serde::{Deserialize, Serialize};
use std::collections::BTreeMap;

const CORE_ENV: [&str; 13] = [
    "HOME",
    "LANG",
    "LC_ALL",
    "LC_CTYPE",
    "LOGNAME",
    "PATH",
    "SHELL",
    "TERM",
    "TMPDIR",
    "USER",
    "TZ",
    "DOT_CODE_HOME",
    "DOT_CODE_SESSION",
];

const DEFAULT_EXCLUDES: [&str; 3] = ["*KEY*", "*SECRET*", "*TOKEN*"];

#[derive(Clone, Debug, Default, Serialize, Deserialize)]
pub struct ShellEnvironmentPolicy {
    #[serde(default)]
    pub inherit: Option<String>,
    #[serde(default)]
    pub ignore_default_excludes: Option<bool>,
    #[serde(default)]
    pub exclude: Vec<String>,
    #[serde(default, alias = "include")]
    pub include_only: Vec<String>,
    #[serde(default)]
    pub set: BTreeMap<String, Option<String>>,
}

pub fn filter_env(
    env: impl IntoIterator<Item = (String, String)>,
    policy: Option<&ShellEnvironmentPolicy>,
) -> BTreeMap<String, String> {
    let default = ShellEnvironmentPolicy::default();
    let policy = policy.unwrap_or(&default);
    let inherit = policy
        .inherit
        .as_deref()
        .unwrap_or("all")
        .to_ascii_lowercase();
    let mut output: BTreeMap<String, String> = match inherit.as_str() {
        "none" => BTreeMap::new(),
        "core" => env
            .into_iter()
            .filter(|(key, _)| CORE_ENV.contains(&key.as_str()))
            .collect(),
        _ => env.into_iter().collect(),
    };
    let mut excludes: Vec<String> = Vec::new();
    if !policy.ignore_default_excludes.unwrap_or(false) {
        excludes.extend(DEFAULT_EXCLUDES.iter().map(|pattern| pattern.to_string()));
    }
    excludes.extend(policy.exclude.iter().cloned());
    if !excludes.is_empty() {
        output.retain(|key, _| !excludes.iter().any(|pattern| glob_matches(pattern, key)));
    }
    if !policy.include_only.is_empty() {
        output.retain(|key, _| {
            policy
                .include_only
                .iter()
                .any(|pattern| glob_matches(pattern, key))
        });
    }
    for (key, value) in &policy.set {
        if let Some(value) = value {
            output.insert(key.clone(), value.clone());
        }
    }
    output
}

fn glob_matches(pattern: &str, text: &str) -> bool {
    let pattern: Vec<char> = pattern.to_ascii_uppercase().chars().collect();
    let text: Vec<char> = text.to_ascii_uppercase().chars().collect();
    glob_chars(&pattern, &text)
}

fn glob_chars(pattern: &[char], text: &[char]) -> bool {
    match pattern {
        [] => text.is_empty(),
        ['*', rest @ ..] => {
            glob_chars(rest, text) || (!text.is_empty() && glob_chars(pattern, &text[1..]))
        }
        ['?', rest @ ..] => !text.is_empty() && glob_chars(rest, &text[1..]),
        [character, rest @ ..] => text.first() == Some(character) && glob_chars(rest, &text[1..]),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn sample_env() -> Vec<(String, String)> {
        [
            ("PATH", "/usr/bin"),
            ("HOME", "/home/user"),
            ("OPENAI_API_KEY", "key"),
            ("MY_SECRET", "secret"),
            ("GITHUB_TOKEN", "token"),
            ("DOT_CODE_HOME", "/tmp/home"),
            ("LANG", "C.UTF-8"),
        ]
        .into_iter()
        .map(|(key, value)| (key.to_string(), value.to_string()))
        .collect()
    }

    #[test]
    fn default_policy_drops_sensitive_variables_and_keeps_ordinary_ones() {
        let filtered = filter_env(sample_env(), None);
        assert_eq!(filtered.get("PATH").map(String::as_str), Some("/usr/bin"));
        assert_eq!(filtered.get("HOME").map(String::as_str), Some("/home/user"));
        assert_eq!(
            filtered.get("DOT_CODE_HOME").map(String::as_str),
            Some("/tmp/home")
        );
        assert!(!filtered.contains_key("OPENAI_API_KEY"));
        assert!(!filtered.contains_key("MY_SECRET"));
        assert!(!filtered.contains_key("GITHUB_TOKEN"));
    }

    #[test]
    fn default_excludes_can_be_disabled() {
        let policy = ShellEnvironmentPolicy {
            ignore_default_excludes: Some(true),
            ..ShellEnvironmentPolicy::default()
        };
        let filtered = filter_env(sample_env(), Some(&policy));
        assert!(filtered.contains_key("OPENAI_API_KEY"));
    }

    #[test]
    fn custom_excludes_and_includes_filter_case_insensitively() {
        let policy = ShellEnvironmentPolicy {
            exclude: vec!["openai_*".to_string()],
            include_only: vec!["PATH".to_string(), "dot_code_*".to_string()],
            ..ShellEnvironmentPolicy::default()
        };
        let filtered = filter_env(sample_env(), Some(&policy));
        assert!(filtered.contains_key("PATH"));
        assert!(filtered.contains_key("DOT_CODE_HOME"));
        assert!(!filtered.contains_key("HOME"));
        assert!(!filtered.contains_key("OPENAI_API_KEY"));

        let alias: ShellEnvironmentPolicy =
            serde_json::from_str(r#"{"include": ["PATH", "DOT_CODE_*"]}"#).unwrap();
        let filtered = filter_env(sample_env(), Some(&alias));
        assert!(filtered.contains_key("PATH"));
        assert!(filtered.contains_key("DOT_CODE_HOME"));
        assert!(!filtered.contains_key("HOME"));
        assert!(!filtered.contains_key("GITHUB_TOKEN"));
    }

    #[test]
    fn inherit_modes_and_set_values_apply_in_order() {
        let core = ShellEnvironmentPolicy {
            inherit: Some("core".to_string()),
            set: BTreeMap::from([("CUSTOM".to_string(), Some("value".to_string()))]),
            ..ShellEnvironmentPolicy::default()
        };
        let filtered = filter_env(sample_env(), Some(&core));
        assert!(filtered.contains_key("PATH"));
        assert!(filtered.contains_key("HOME"));
        assert!(!filtered.contains_key("OPENAI_API_KEY"));
        assert_eq!(filtered.get("CUSTOM").map(String::as_str), Some("value"));

        let none = ShellEnvironmentPolicy {
            inherit: Some("none".to_string()),
            set: BTreeMap::from([
                ("CUSTOM".to_string(), Some("value".to_string())),
                ("SKIPPED".to_string(), None),
            ]),
            ..ShellEnvironmentPolicy::default()
        };
        let filtered = filter_env(sample_env(), Some(&none));
        assert_eq!(filtered.len(), 1);
        assert_eq!(filtered.get("CUSTOM").map(String::as_str), Some("value"));
    }

    #[test]
    fn globs_match_wildcards_case_insensitively() {
        assert!(glob_matches("*key*", "openai_API_KEY"));
        assert!(glob_matches("AWS_?", "aws_1"));
        assert!(!glob_matches("AWS_?", "aws_12"));
        assert!(glob_matches("EXACT", "exact"));
        assert!(!glob_matches("EXACT", "exactly"));
    }
}
