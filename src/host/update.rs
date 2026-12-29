//! Non-blocking update detection against GitHub releases.
use crate::host::{Config, Home};
use serde::{Deserialize, Serialize};
use serde_json::Value;
use std::time::{Duration, SystemTime, UNIX_EPOCH};

const RELEASES_URL: &str = "https://api.github.com/repos/Yuze0101/dot-code/releases/latest";
const CACHE_FILE: &str = "update-check.json";
const SUCCESS_TTL_MS: u64 = 24 * 60 * 60 * 1000;
const FAILURE_TTL_MS: u64 = 60 * 60 * 1000;

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct UpdateStatus {
    pub current: String,
    pub latest: String,
}

#[derive(Clone, Debug, Default, Serialize, Deserialize)]
struct UpdateCache {
    #[serde(default)]
    checked_at_ms: u64,
    #[serde(default)]
    latest: Option<String>,
}

fn now_ms() -> u64 {
    SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map(|duration| duration.as_millis() as u64)
        .unwrap_or(0)
}

fn cache_path(home: &Home) -> std::path::PathBuf {
    home.root().join(CACHE_FILE)
}

fn read_cache(path: &std::path::Path) -> Option<UpdateCache> {
    let text = std::fs::read_to_string(path).ok()?;
    serde_json::from_str(&text).ok()
}

fn write_cache(path: &std::path::Path, cache: &UpdateCache) {
    let Ok(mut bytes) = serde_json::to_vec_pretty(cache) else {
        return;
    };
    bytes.push(b'\n');
    let _ = crate::core::session::write_atomic(path, &bytes);
}

fn parse_version(value: &str) -> Option<(u64, u64, u64)> {
    let core = value
        .trim()
        .trim_start_matches(['v', 'V'])
        .split(['-', '+'])
        .next()
        .unwrap_or("");
    let mut parts = core.split('.');
    let major = parts.next()?.parse().ok()?;
    let minor = parts.next().and_then(|part| part.parse().ok()).unwrap_or(0);
    let patch = parts.next().and_then(|part| part.parse().ok()).unwrap_or(0);
    Some((major, minor, patch))
}

fn is_newer(latest: &str, current: &str) -> bool {
    match (parse_version(latest), parse_version(current)) {
        (Some(latest), Some(current)) => latest > current,
        _ => false,
    }
}

fn env_disabled() -> bool {
    match std::env::var("DOT_CODE_NO_UPDATE_CHECK") {
        Ok(value) => {
            let value = value.trim().to_ascii_lowercase();
            !(value.is_empty() || matches!(value.as_str(), "0" | "false" | "off" | "no"))
        }
        Err(_) => false,
    }
}

fn fetch_latest_version() -> Option<String> {
    let url = std::env::var("DOT_CODE_UPDATE_URL")
        .ok()
        .filter(|value| !value.trim().is_empty())
        .unwrap_or_else(|| RELEASES_URL.to_string());
    let tls = ureq::tls::TlsConfig::builder()
        .root_certs(ureq::tls::RootCerts::PlatformVerifier)
        .build();
    let agent: ureq::Agent = ureq::Agent::config_builder()
        .http_status_as_error(false)
        .tls_config(tls)
        .timeout_connect(Some(Duration::from_secs(2)))
        .timeout_per_write(Some(Duration::from_secs(2)))
        .timeout_per_read(Some(Duration::from_secs(3)))
        .timeout_global(Some(Duration::from_secs(4)))
        .build()
        .into();
    let mut response = agent
        .get(&url)
        .header("Accept", "application/vnd.github+json")
        .header(
            "User-Agent",
            format!("dot-code/{}", env!("CARGO_PKG_VERSION")),
        )
        .call()
        .ok()?;
    if !response.status().is_success() {
        return None;
    }
    let body = response.body_mut().read_to_string().ok()?;
    let value: Value = serde_json::from_str(&body).ok()?;
    value
        .get("tag_name")
        .and_then(Value::as_str)
        .map(str::trim)
        .filter(|tag| !tag.is_empty())
        .map(ToString::to_string)
}

fn check_for_update_at<F>(home: &Home, config: &Config, now: u64, fetch: F) -> Option<UpdateStatus>
where
    F: FnOnce() -> Option<String>,
{
    if !config.update_check_enabled() {
        return None;
    }
    let path = cache_path(home);
    let cached = read_cache(&path);
    let latest = match cached {
        Some(cache) => {
            let ttl = if cache.latest.is_some() {
                SUCCESS_TTL_MS
            } else {
                FAILURE_TTL_MS
            };
            if now.saturating_sub(cache.checked_at_ms) < ttl {
                cache.latest
            } else {
                let fetched = fetch();
                write_cache(
                    &path,
                    &UpdateCache {
                        checked_at_ms: now,
                        latest: fetched.clone(),
                    },
                );
                fetched
            }
        }
        None => {
            let fetched = fetch();
            write_cache(
                &path,
                &UpdateCache {
                    checked_at_ms: now,
                    latest: fetched.clone(),
                },
            );
            fetched
        }
    }?;
    let current = env!("CARGO_PKG_VERSION").to_string();
    if is_newer(&latest, &current) {
        Some(UpdateStatus { current, latest })
    } else {
        None
    }
}

/// Check GitHub for a newer release. Returns None when disabled, up to date, or offline.
pub fn check_for_update(home: &Home, config: &Config) -> Option<UpdateStatus> {
    if env_disabled() {
        return None;
    }
    check_for_update_at(home, config, now_ms(), fetch_latest_version)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn compares_semver_tags() {
        assert!(is_newer("v0.2.0", "0.1.2"));
        assert!(is_newer("0.10.0", "0.9.9"));
        assert!(is_newer("v1.0.0", "0.99.99"));
        assert!(!is_newer("v0.1.2", "0.1.2"));
        assert!(!is_newer("v0.1.1", "0.1.2"));
        assert!(!is_newer("not-a-version", "0.1.2"));
    }

    #[test]
    fn fresh_cache_reports_update_without_fetching() {
        let temp = tempfile::tempdir().unwrap();
        let home = Home::at(temp.path());
        let now = now_ms();
        write_cache(
            &cache_path(&home),
            &UpdateCache {
                checked_at_ms: now,
                latest: Some("v99.0.0".into()),
            },
        );
        let status = check_for_update_at(&home, &Config::default(), now, || {
            panic!("fresh cache must not fetch")
        })
        .expect("update status");
        assert_eq!(status.latest, "v99.0.0");
    }

    #[test]
    fn stale_cache_fetches_and_updates_cache() {
        let temp = tempfile::tempdir().unwrap();
        let home = Home::at(temp.path());
        let now = now_ms();
        write_cache(
            &cache_path(&home),
            &UpdateCache {
                checked_at_ms: now.saturating_sub(SUCCESS_TTL_MS + 1),
                latest: Some("v0.1.2".into()),
            },
        );
        let status = check_for_update_at(&home, &Config::default(), now, || Some("v99.0.0".into()))
            .expect("update status");
        assert_eq!(status.latest, "v99.0.0");
        let cached = read_cache(&cache_path(&home)).unwrap();
        assert_eq!(cached.latest.as_deref(), Some("v99.0.0"));
    }

    #[test]
    fn updater_can_be_disabled_in_config() {
        let temp = tempfile::tempdir().unwrap();
        let home = Home::at(temp.path());
        let now = now_ms();
        write_cache(
            &cache_path(&home),
            &UpdateCache {
                checked_at_ms: now,
                latest: Some("v99.0.0".into()),
            },
        );
        let mut config = Config::default();
        config.check_updates = Some(false);
        assert!(check_for_update_at(&home, &config, now, || None).is_none());
    }
}
