use crate::auth::{AuthStore, OAuthAccount};
use crate::error::HostError;
use crate::home::Home;
use base64::Engine;
use chrono::Utc;
use rand::RngCore;
use serde_json::Value;
use sha2::{Digest, Sha256};
use std::collections::HashMap;
use std::io::{Read, Write};
use std::net::TcpListener;
use std::process::{Command, Stdio};
use std::thread;
use std::time::{Duration, Instant};
use url::Url;

const DYNAMIC_CLIENT_ID: &str = "dynamic_agent_client";
const RESOURCE: &str = "https://api.openai.com/v1";
const SCOPE: &str = "openid profile email offline_access resource.invoke chatgpt.tokens.use.direct";

fn auth_base(override_base: Option<&str>) -> String {
    override_base
        .map(str::trim)
        .filter(|value| !value.is_empty())
        .map(ToString::to_string)
        .or_else(|| {
            std::env::var("DOT_CODE_AUTH_BASE")
                .ok()
                .filter(|value| !value.trim().is_empty())
        })
        .unwrap_or_else(|| "https://auth.openai.com".to_string())
        .trim_end_matches('/')
        .to_string()
}

pub fn login(
    home: &Home,
    auth: &mut AuthStore,
    no_browser: bool,
    override_base: Option<&str>,
    notify: &mut dyn FnMut(&str),
) -> Result<OAuthAccount, HostError> {
    let base = auth_base(override_base);
    let host_id = auth.host_id();
    let verifier = random_urlsafe(32);
    let challenge = base64_url(&Sha256::digest(verifier.as_bytes()));
    let state = random_urlsafe(32);
    let nonce = random_urlsafe(32);
    let listener = TcpListener::bind("127.0.0.1:0")?;
    listener.set_nonblocking(true)?;
    let port = listener.local_addr()?.port();
    let redirect_uri = format!("http://127.0.0.1:{port}/auth/callback");
    let query = url::form_urlencoded::Serializer::new(String::new())
        .extend_pairs([
            ("client_id", DYNAMIC_CLIENT_ID),
            ("response_type", "code"),
            ("redirect_uri", redirect_uri.as_str()),
            ("scope", SCOPE),
            ("resource", RESOURCE),
            ("state", state.as_str()),
            ("nonce", nonce.as_str()),
            ("code_challenge", challenge.as_str()),
            ("code_challenge_method", "S256"),
            ("ext_agent_host_id", host_id.as_str()),
            ("agent_name_hint", "DotCode"),
        ])
        .finish();
    let url = format!("{}/api/accounts/authorize?{query}", base);
    notify(&format!("Open this URL to sign in with ChatGPT:\n{url}"));
    if !no_browser {
        let _ = open_browser(&url);
    }
    let callback = wait_for_callback(listener, &state, Duration::from_secs(600))?;
    if let Some(error) = callback.get("error") {
        return Err(HostError::message(format!(
            "ChatGPT sign-in was not completed: {error}"
        )));
    }
    let code = callback
        .get("code")
        .filter(|code| !code.is_empty())
        .ok_or_else(|| HostError::message("callback did not contain an authorization code"))?;
    let issued_client_id = callback
        .get("client_id")
        .filter(|client_id| !client_id.is_empty() && client_id.as_str() != DYNAMIC_CLIENT_ID)
        .cloned()
        .ok_or_else(|| HostError::message("OAuth registration did not return a client ID"))?;
    let token = exchange_code(&issued_client_id, code, &verifier, &redirect_uri, &base)?;
    let account = account_from_token(&token, &issued_client_id, Some(&nonce), None)?;
    auth.set_oauth("chatgpt", account.clone());
    auth.save(home)?;
    Ok(account)
}

pub fn access_token(
    home: &Home,
    auth: &mut AuthStore,
    service: &str,
    force: bool,
) -> Result<String, HostError> {
    let account = auth
        .oauth_account(service)
        .cloned()
        .ok_or_else(|| HostError::message("not signed in; run `dot-code login chatgpt`"))?;
    let now = Utc::now().timestamp();
    if !force && account.expires_at > now + 60 && !account.access_token.is_empty() {
        return Ok(account.access_token);
    }
    let body = url::form_urlencoded::Serializer::new(String::new())
        .extend_pairs([
            ("grant_type", "refresh_token"),
            ("client_id", account.client_id.as_str()),
            ("refresh_token", account.refresh_token.as_str()),
            ("resource", RESOURCE),
        ])
        .finish();
    let token = post_form(
        &format!("{}/api/accounts/oauth/token", auth_base(None)),
        &body,
    )?;
    let updated = account_from_token(&token, &account.client_id, None, Some(&account))?;
    auth.set_oauth(service, updated.clone());
    auth.save(home)?;
    Ok(updated.access_token)
}

fn exchange_code(
    client_id: &str,
    code: &str,
    verifier: &str,
    redirect_uri: &str,
    base: &str,
) -> Result<Value, HostError> {
    let body = url::form_urlencoded::Serializer::new(String::new())
        .extend_pairs([
            ("grant_type", "authorization_code"),
            ("client_id", client_id),
            ("code", code),
            ("code_verifier", verifier),
            ("redirect_uri", redirect_uri),
            ("resource", RESOURCE),
        ])
        .finish();
    post_form(&format!("{base}/api/accounts/oauth/token"), &body)
}

fn post_form(url: &str, body: &str) -> Result<Value, HostError> {
    let response = ureq::post(url)
        .set("Content-Type", "application/x-www-form-urlencoded")
        .set("Accept", "application/json")
        .send_string(body)
        .map_err(|error| HostError::message(format!("OAuth token request failed: {error}")))?;
    let text = response
        .into_string()
        .map_err(|error| HostError::message(format!("OAuth token response failed: {error}")))?;
    serde_json::from_str(&text)
        .map_err(|error| HostError::message(format!("invalid OAuth token response: {error}")))
}

fn account_from_token(
    token: &Value,
    client_id: &str,
    expected_nonce: Option<&str>,
    previous: Option<&OAuthAccount>,
) -> Result<OAuthAccount, HostError> {
    let access_token = token
        .get("access_token")
        .and_then(Value::as_str)
        .filter(|value| !value.is_empty())
        .ok_or_else(|| HostError::message("OAuth response is missing access_token"))?
        .to_string();
    let refresh_token = token
        .get("refresh_token")
        .and_then(Value::as_str)
        .filter(|value| !value.is_empty())
        .map(ToString::to_string)
        .or_else(|| previous.map(|account| account.refresh_token.clone()))
        .ok_or_else(|| HostError::message("OAuth response is missing refresh_token"))?;
    let id_token = token
        .get("id_token")
        .and_then(Value::as_str)
        .filter(|value| !value.is_empty())
        .map(ToString::to_string)
        .or_else(|| previous.and_then(|account| account.id_token.clone()));
    let claims = id_token.as_deref().and_then(jwt_payload);
    if let Some(expected) = expected_nonce {
        if let Some(actual) = claims
            .as_ref()
            .and_then(|claims| claims.get("nonce"))
            .and_then(Value::as_str)
        {
            if actual != expected {
                return Err(HostError::message("OAuth ID token nonce mismatch"));
            }
        }
    }
    let expires_in = token
        .get("expires_in")
        .and_then(|value| {
            value
                .as_u64()
                .or_else(|| value.as_str().and_then(|text| text.parse().ok()))
        })
        .unwrap_or(3600);
    let account_id = claims
        .as_ref()
        .and_then(|claims| claims.get("sub"))
        .and_then(Value::as_str)
        .map(ToString::to_string)
        .or_else(|| previous.map(|account| account.account_id.clone()))
        .unwrap_or_else(|| "default".to_string());
    let email = claims
        .as_ref()
        .and_then(|claims| claims.get("email"))
        .and_then(Value::as_str)
        .map(ToString::to_string)
        .or_else(|| previous.and_then(|account| account.email.clone()));
    Ok(OAuthAccount {
        access_token,
        refresh_token,
        id_token,
        expires_at: Utc::now().timestamp() + expires_in as i64 - 60,
        client_id: client_id.to_string(),
        account_id,
        email,
    })
}

fn jwt_payload(token: &str) -> Option<Value> {
    let payload = token.split('.').nth(1)?;
    let bytes = base64::engine::general_purpose::URL_SAFE_NO_PAD
        .decode(payload)
        .or_else(|_| base64::engine::general_purpose::URL_SAFE.decode(payload))
        .ok()?;
    serde_json::from_slice(&bytes).ok()
}

fn random_urlsafe(length: usize) -> String {
    let mut bytes = vec![0u8; length];
    rand::thread_rng().fill_bytes(&mut bytes);
    base64_url(&bytes)
}

fn base64_url(bytes: &[u8]) -> String {
    base64::engine::general_purpose::URL_SAFE_NO_PAD.encode(bytes)
}

fn wait_for_callback(
    listener: TcpListener,
    expected_state: &str,
    timeout: Duration,
) -> Result<HashMap<String, String>, HostError> {
    let started = Instant::now();
    loop {
        if started.elapsed() >= timeout {
            return Err(HostError::message(
                "timed out waiting for the OAuth callback",
            ));
        }
        match listener.accept() {
            Ok((mut stream, _)) => {
                stream.set_read_timeout(Some(Duration::from_secs(2)))?;
                let mut buffer = [0u8; 8192];
                let read = stream.read(&mut buffer)?;
                let request = String::from_utf8_lossy(&buffer[..read]);
                let target = request
                    .lines()
                    .next()
                    .and_then(|line| line.split_whitespace().nth(1))
                    .unwrap_or("/");
                let parsed = if target.starts_with('/') {
                    Url::parse(&format!("http://127.0.0.1{target}"))
                } else {
                    Url::parse(target)
                }
                .map_err(|error| {
                    HostError::message(format!("invalid OAuth callback URL: {error}"))
                })?;
                if parsed.path() != "/auth/callback" {
                    respond(&mut stream, "404 Not Found", "Not found");
                    continue;
                }
                let params: HashMap<String, String> = parsed.query_pairs().into_owned().collect();
                if params.get("state").map(String::as_str) != Some(expected_state) {
                    respond(&mut stream, "400 Bad Request", "Invalid OAuth state");
                    return Err(HostError::message("OAuth callback state did not match"));
                }
                respond(
                    &mut stream,
                    "200 OK",
                    "Dot Code sign-in complete. You can close this window.",
                );
                return Ok(params);
            }
            Err(error) if error.kind() == std::io::ErrorKind::WouldBlock => {
                thread::sleep(Duration::from_millis(25));
            }
            Err(error) => return Err(error.into()),
        }
    }
}

fn respond(stream: &mut std::net::TcpStream, status: &str, body: &str) {
    let response = format!(
        "HTTP/1.1 {status}\r\nContent-Type: text/plain; charset=utf-8\r\nContent-Length: {}\r\nConnection: close\r\n\r\n{body}",
        body.len()
    );
    let _ = stream.write_all(response.as_bytes());
    let _ = stream.flush();
}

fn open_browser(url: &str) -> std::io::Result<()> {
    #[cfg(target_os = "macos")]
    {
        Command::new("open")
            .arg(url)
            .stdin(Stdio::null())
            .stdout(Stdio::null())
            .stderr(Stdio::null())
            .spawn()?;
    }
    #[cfg(target_os = "windows")]
    {
        Command::new("cmd")
            .args(["/C", "start", "", url])
            .stdin(Stdio::null())
            .stdout(Stdio::null())
            .stderr(Stdio::null())
            .spawn()?;
    }
    #[cfg(all(unix, not(target_os = "macos")))]
    {
        Command::new("xdg-open")
            .arg(url)
            .stdin(Stdio::null())
            .stdout(Stdio::null())
            .stderr(Stdio::null())
            .spawn()?;
    }
    Ok(())
}
