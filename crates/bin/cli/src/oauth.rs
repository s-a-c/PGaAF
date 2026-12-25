#![forbid(unsafe_code)]

use pgaaf_surface_cli::{PkceChallenge, ProfileConfig, StoredCredentials, TokenStore};
use serde::Deserialize;
use std::time::{Duration, SystemTime, UNIX_EPOCH};
use tokio::io::{AsyncReadExt, AsyncWriteExt};
use tokio::net::TcpListener;
use url::Url;
use uuid::Uuid;

const KEYRING_SERVICE: &str = "pgaaf";

/// OS keychain `TokenStore` backed by the `keyring` crate (`0511` §6.1, `0544` q1).
/// Stores zero plaintext token files on disk.
#[derive(Debug, Default)]
pub struct KeyringTokenStore;

impl KeyringTokenStore {
    pub fn new() -> Self {
        Self
    }
}

impl TokenStore for KeyringTokenStore {
    fn get(&self, profile: &str) -> Result<Option<String>, String> {
        let entry = keyring::Entry::new(KEYRING_SERVICE, profile)
            .map_err(|e| format!("keyring entry init failed: {e}"))?;
        match entry.get_password() {
            Ok(secret) => Ok(Some(secret)),
            Err(keyring::Error::NoEntry) => Ok(None),
            Err(e) => Err(format!("keyring get failed: {e}")),
        }
    }

    fn set(&self, profile: &str, token: &str) -> Result<(), String> {
        let entry = keyring::Entry::new(KEYRING_SERVICE, profile)
            .map_err(|e| format!("keyring entry init failed: {e}"))?;
        entry
            .set_password(token)
            .map_err(|e| format!("keyring set failed: {e}"))
    }

    fn delete(&self, profile: &str) -> Result<(), String> {
        let entry = keyring::Entry::new(KEYRING_SERVICE, profile)
            .map_err(|e| format!("keyring entry init failed: {e}"))?;
        match entry.delete_credential() {
            Ok(()) | Err(keyring::Error::NoEntry) => Ok(()),
            Err(e) => Err(format!("keyring delete failed: {e}")),
        }
    }
}

#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct OAuthEndpoints {
    pub issuer: Option<String>,
    pub authorization_endpoint: Option<String>,
    pub token_endpoint: Option<String>,
    pub device_authorization_endpoint: Option<String>,
}

#[derive(Debug, Deserialize)]
struct ProtectedResourceMetadata {
    #[serde(default)]
    authorization_servers: Vec<String>,
}

#[derive(Debug, Deserialize)]
struct AuthServerMetadata {
    authorization_endpoint: Option<String>,
    token_endpoint: Option<String>,
    device_authorization_endpoint: Option<String>,
}

#[derive(Debug, Deserialize)]
struct TokenEndpointResponse {
    access_token: String,
    #[serde(default)]
    refresh_token: Option<String>,
    #[serde(default)]
    token_type: Option<String>,
    #[serde(default)]
    expires_in: Option<u64>,
}

#[derive(Debug, Deserialize)]
struct DeviceAuthResponse {
    device_code: String,
    user_code: String,
    verification_uri: String,
    #[serde(default)]
    verification_uri_complete: Option<String>,
    #[serde(default = "default_device_expires")]
    expires_in: u64,
    #[serde(default = "default_device_interval")]
    interval: u64,
}

fn default_device_expires() -> u64 {
    600
}

fn default_device_interval() -> u64 {
    5
}

#[derive(Debug, Deserialize)]
struct OAuthErrorResponse {
    error: String,
    #[serde(default)]
    error_description: Option<String>,
}

/// Resolves OAuth 2.1 endpoints via explicit overrides, profile config, and RFC 9728 / OIDC discovery.
pub async fn discover_oauth_endpoints(
    client: &reqwest::Client,
    gateway_base: &str,
    profile: &ProfileConfig,
    overrides: OAuthEndpoints,
) -> Result<OAuthEndpoints, String> {
    let mut resolved = OAuthEndpoints {
        issuer: overrides.issuer.or_else(|| profile.issuer_url.clone()),
        authorization_endpoint: overrides
            .authorization_endpoint
            .or_else(|| profile.authorization_endpoint.clone()),
        token_endpoint: overrides
            .token_endpoint
            .or_else(|| profile.token_endpoint.clone()),
        device_authorization_endpoint: overrides
            .device_authorization_endpoint
            .or_else(|| profile.device_authorization_endpoint.clone()),
    };

    if resolved.token_endpoint.is_some()
        && resolved.authorization_endpoint.is_some()
        && resolved.device_authorization_endpoint.is_some()
    {
        return Ok(resolved);
    }

    if resolved.issuer.is_none() {
        let prm_url = format!(
            "{}/.well-known/oauth-protected-resource",
            gateway_base.trim_end_matches('/')
        );
        if let Ok(resp) = client.get(&prm_url).send().await
            && resp.status().is_success()
            && let Ok(meta) = resp.json::<ProtectedResourceMetadata>().await
            && let Some(first) = meta.authorization_servers.into_iter().next()
        {
            resolved.issuer = Some(first);
        }
    }

    if let Some(issuer) = &resolved.issuer {
        let base = issuer.trim_end_matches('/');
        for suffix in [
            "/.well-known/openid-configuration",
            "/.well-known/oauth-authorization-server",
        ] {
            let meta_url = format!("{base}{suffix}");
            if let Ok(resp) = client.get(&meta_url).send().await
                && resp.status().is_success()
                && let Ok(meta) = resp.json::<AuthServerMetadata>().await
            {
                if resolved.authorization_endpoint.is_none() {
                    resolved.authorization_endpoint = meta.authorization_endpoint;
                }
                if resolved.token_endpoint.is_none() {
                    resolved.token_endpoint = meta.token_endpoint;
                }
                if resolved.device_authorization_endpoint.is_none() {
                    resolved.device_authorization_endpoint = meta.device_authorization_endpoint;
                }
                break;
            }
        }
    }

    Ok(resolved)
}

/// Executes OAuth 2.1 Authorization Code + PKCE (`S256`) on `127.0.0.1` loopback (`0511` §6.1).
pub async fn run_pkce_login<F>(
    client: &reqwest::Client,
    endpoints: &OAuthEndpoints,
    client_id: &str,
    scope: Option<&str>,
    on_authorize_url: F,
) -> Result<StoredCredentials, String>
where
    F: FnOnce(&str),
{
    let auth_endpoint = endpoints
        .authorization_endpoint
        .as_deref()
        .ok_or_else(|| "missing authorization_endpoint (pass --auth-url or configure issuer)".to_string())?;
    let token_endpoint = endpoints
        .token_endpoint
        .as_deref()
        .ok_or_else(|| "missing token_endpoint (pass --token-url or configure issuer)".to_string())?;

    let listener = TcpListener::bind("127.0.0.1:0")
        .await
        .map_err(|e| format!("failed to bind loopback callback listener: {e}"))?;
    let port = listener
        .local_addr()
        .map_err(|e| format!("failed to read loopback port: {e}"))?
        .port();
    let redirect_uri = format!("http://127.0.0.1:{port}/callback");

    let pkce = PkceChallenge::generate();
    let expected_state = Uuid::now_v7().to_string();

    let mut auth_url = Url::parse(auth_endpoint)
        .map_err(|e| format!("invalid authorization_endpoint '{auth_endpoint}': {e}"))?;
    {
        let mut qp = auth_url.query_pairs_mut();
        qp.append_pair("response_type", "code");
        qp.append_pair("client_id", client_id);
        qp.append_pair("redirect_uri", &redirect_uri);
        qp.append_pair("code_challenge", &pkce.challenge);
        qp.append_pair("code_challenge_method", pkce.method);
        qp.append_pair("state", &expected_state);
        if let Some(s) = scope
            && !s.trim().is_empty()
        {
            qp.append_pair("scope", s.trim());
        }
    }

    on_authorize_url(auth_url.as_str());

    let (mut stream, _) = tokio::time::timeout(Duration::from_secs(300), listener.accept())
        .await
        .map_err(|_| "timed out waiting for OAuth loopback callback".to_string())?
        .map_err(|e| format!("loopback accept failed: {e}"))?;

    let mut buf = vec![0u8; 8192];
    let n = stream
        .read(&mut buf)
        .await
        .map_err(|e| format!("loopback read failed: {e}"))?;
    let req_head = String::from_utf8_lossy(&buf[..n]);
    let request_line = req_head.lines().next().unwrap_or_default();
    let target = request_line.split_whitespace().nth(1).unwrap_or_default();
    let callback_url = Url::parse(&format!("http://127.0.0.1:{port}{target}"))
        .map_err(|e| format!("invalid callback request target: {e}"))?;

    let mut code: Option<String> = None;
    let mut state: Option<String> = None;
    let mut error: Option<String> = None;
    for (k, v) in callback_url.query_pairs() {
        match k.as_ref() {
            "code" => code = Some(v.into_owned()),
            "state" => state = Some(v.into_owned()),
            "error" => error = Some(v.into_owned()),
            _ => {}
        }
    }

    let html = if error.is_none() && code.is_some() {
        "HTTP/1.1 200 OK\r\nContent-Type: text/html; charset=utf-8\r\nConnection: close\r\n\r\n<html><body><h3>PGaAF CLI login received. You may close this tab.</h3></body></html>"
    } else {
        "HTTP/1.1 400 Bad Request\r\nContent-Type: text/html; charset=utf-8\r\nConnection: close\r\n\r\n<html><body><h3>PGaAF CLI login failed.</h3></body></html>"
    };
    let _ = stream.write_all(html.as_bytes()).await;
    let _ = stream.flush().await;

    if let Some(err) = error {
        return Err(format!("OAuth authorization error: {err}"));
    }
    if state.as_deref() != Some(expected_state.as_str()) {
        return Err("OAuth state mismatch on loopback callback".to_string());
    }
    let auth_code = code.ok_or_else(|| "OAuth callback missing authorization code".to_string())?;

    let form = [
        ("grant_type", "authorization_code"),
        ("client_id", client_id),
        ("code", auth_code.as_str()),
        ("redirect_uri", redirect_uri.as_str()),
        ("code_verifier", pkce.verifier.as_str()),
    ];
    exchange_token_form(client, token_endpoint, client_id, &form).await
}

/// Executes OAuth 2.1 Device Authorization Grant (`RFC 8628`) for headless SSH sessions.
pub async fn run_device_login<F>(
    client: &reqwest::Client,
    endpoints: &OAuthEndpoints,
    client_id: &str,
    scope: Option<&str>,
    poll_interval_override: Option<Duration>,
    on_user_prompt: F,
) -> Result<StoredCredentials, String>
where
    F: FnOnce(&str, &str),
{
    let device_endpoint = endpoints
        .device_authorization_endpoint
        .as_deref()
        .ok_or_else(|| {
            "missing device_authorization_endpoint (pass --device-auth-url or configure issuer)"
                .to_string()
        })?;
    let token_endpoint = endpoints
        .token_endpoint
        .as_deref()
        .ok_or_else(|| "missing token_endpoint (pass --token-url or configure issuer)".to_string())?;

    let mut init_form = vec![("client_id", client_id.to_string())];
    if let Some(s) = scope
        && !s.trim().is_empty()
    {
        init_form.push(("scope", s.trim().to_string()));
    }

    let resp = client
        .post(device_endpoint)
        .form(&init_form)
        .send()
        .await
        .map_err(|e| format!("device authorization request failed: {e}"))?;
    if !resp.status().is_success() {
        let status = resp.status();
        let body = resp.text().await.unwrap_or_default();
        return Err(format!("device authorization failed ({status}): {body}"));
    }
    let device: DeviceAuthResponse = resp
        .json()
        .await
        .map_err(|e| format!("invalid device authorization response: {e}"))?;

    let prompt_uri = device
        .verification_uri_complete
        .as_deref()
        .unwrap_or(device.verification_uri.as_str());
    on_user_prompt(prompt_uri, &device.user_code);

    let mut interval = poll_interval_override
        .unwrap_or_else(|| Duration::from_secs(device.interval.max(1)));
    let deadline = tokio::time::Instant::now() + Duration::from_secs(device.expires_in.max(10));

    loop {
        if tokio::time::Instant::now() >= deadline {
            return Err("device authorization timed out before approval".to_string());
        }
        tokio::time::sleep(interval).await;

        let poll_form = [
            (
                "grant_type",
                "urn:ietf:params:oauth:grant-type:device_code",
            ),
            ("device_code", device.device_code.as_str()),
            ("client_id", client_id),
        ];
        let resp = client
            .post(token_endpoint)
            .form(&poll_form)
            .send()
            .await
            .map_err(|e| format!("device token poll failed: {e}"))?;

        if resp.status().is_success() {
            let tok: TokenEndpointResponse = resp
                .json()
                .await
                .map_err(|e| format!("invalid token response: {e}"))?;
            return Ok(to_stored_credentials(tok, client_id, token_endpoint));
        }

        let body = resp.text().await.unwrap_or_default();
        if let Ok(err) = serde_json::from_str::<OAuthErrorResponse>(&body) {
            match err.error.as_str() {
                "authorization_pending" => continue,
                "slow_down" => {
                    interval += Duration::from_secs(5);
                    continue;
                }
                other => {
                    let detail = err.error_description.unwrap_or_default();
                    return Err(format!("device token error '{other}': {detail}"));
                }
            }
        }
        return Err(format!("device token poll error: {body}"));
    }
}

/// Executes OAuth 2.1 Client Credentials Grant for M2M service accounts.
pub async fn run_client_credentials_login(
    client: &reqwest::Client,
    endpoints: &OAuthEndpoints,
    client_id: &str,
    client_secret: &str,
    scope: Option<&str>,
) -> Result<StoredCredentials, String> {
    let token_endpoint = endpoints
        .token_endpoint
        .as_deref()
        .ok_or_else(|| "missing token_endpoint (pass --token-url or configure issuer)".to_string())?;
    let mut form = vec![
        ("grant_type", "client_credentials"),
        ("client_id", client_id),
        ("client_secret", client_secret),
    ];
    if let Some(s) = scope
        && !s.trim().is_empty()
    {
        form.push(("scope", s.trim()));
    }
    exchange_token_form(client, token_endpoint, client_id, &form).await
}

/// Exchanges a stored `refresh_token` for a fresh access token (`0511` §6.1).
pub async fn run_refresh_token_grant(
    client: &reqwest::Client,
    endpoints: &OAuthEndpoints,
    client_id: &str,
    refresh_token: &str,
) -> Result<StoredCredentials, String> {
    let token_endpoint = endpoints
        .token_endpoint
        .as_deref()
        .ok_or_else(|| "missing token_endpoint for refresh_token grant".to_string())?;
    let form = [
        ("grant_type", "refresh_token"),
        ("client_id", client_id),
        ("refresh_token", refresh_token),
    ];
    let mut refreshed = exchange_token_form(client, token_endpoint, client_id, &form).await?;
    if refreshed.refresh_token.is_none() {
        refreshed.refresh_token = Some(refresh_token.to_string());
    }
    Ok(refreshed)
}

async fn exchange_token_form(
    client: &reqwest::Client,
    token_endpoint: &str,
    client_id: &str,
    form: &[(&str, &str)],
) -> Result<StoredCredentials, String> {
    let resp = client
        .post(token_endpoint)
        .form(form)
        .send()
        .await
        .map_err(|e| format!("token endpoint request failed: {e}"))?;
    if !resp.status().is_success() {
        let status = resp.status();
        let body = resp.text().await.unwrap_or_default();
        return Err(format!("token exchange failed ({status}): {body}"));
    }
    let tok: TokenEndpointResponse = resp
        .json()
        .await
        .map_err(|e| format!("invalid token response JSON: {e}"))?;
    Ok(to_stored_credentials(tok, client_id, token_endpoint))
}

fn to_stored_credentials(
    tok: TokenEndpointResponse,
    client_id: &str,
    token_endpoint: &str,
) -> StoredCredentials {
    let now = SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map(|d| d.as_secs())
        .unwrap_or(0);
    StoredCredentials {
        access_token: tok.access_token,
        refresh_token: tok.refresh_token,
        token_type: tok.token_type.unwrap_or_else(|| "Bearer".to_string()),
        expires_at_epoch_secs: tok.expires_in.map(|ttl| now.saturating_add(ttl)),
        client_id: Some(client_id.to_string()),
        token_endpoint: Some(token_endpoint.to_string()),
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use pgaaf_surface_cli::MemoryTokenStore;
    use std::sync::Arc;
    use std::sync::atomic::{AtomicUsize, Ordering};

    async fn spawn_mock_idp() -> (String, Arc<AtomicUsize>) {
        let listener = TcpListener::bind("127.0.0.1:0").await.unwrap();
        let addr = listener.local_addr().unwrap();
        let base = format!("http://{addr}");
        let base_clone = base.clone();
        let poll_count = Arc::new(AtomicUsize::new(0));
        let poll_clone = Arc::clone(&poll_count);

        tokio::spawn(async move {
            while let Ok((mut stream, _)) = listener.accept().await {
                let base = base_clone.clone();
                let polls = Arc::clone(&poll_clone);
                tokio::spawn(async move {
                    let mut buf = vec![0u8; 8192];
                    let n = stream.read(&mut buf).await.unwrap_or(0);
                    let raw = String::from_utf8_lossy(&buf[..n]);
                    let first_line = raw.lines().next().unwrap_or_default();
                    let path = first_line.split_whitespace().nth(1).unwrap_or_default();
                    let body = raw.split("\r\n\r\n").nth(1).unwrap_or_default();

                    let (status, json_body) = if path == "/.well-known/oauth-protected-resource" {
                        (
                            "200 OK",
                            format!(r#"{{"authorization_servers":["{base}"]}}"#),
                        )
                    } else if path == "/.well-known/openid-configuration" {
                        (
                            "200 OK",
                            format!(
                                r#"{{"issuer":"{base}","authorization_endpoint":"{base}/authorize","token_endpoint":"{base}/token","device_authorization_endpoint":"{base}/device"}}"#
                            ),
                        )
                    } else if path == "/device" {
                        (
                            "200 OK",
                            format!(
                                r#"{{"device_code":"dev-123","user_code":"ABCD-1234","verification_uri":"{base}/verify","expires_in":60,"interval":1}}"#
                            ),
                        )
                    } else if path == "/token" && body.contains("grant_type=client_credentials") {
                        (
                            "200 OK",
                            r#"{"access_token":"m2m-jwt-tok","token_type":"Bearer","expires_in":300}"#
                                .to_string(),
                        )
                    } else if path == "/token" && body.contains("grant_type=refresh_token") {
                        (
                            "200 OK",
                            r#"{"access_token":"refreshed-jwt-tok","token_type":"Bearer","expires_in":300}"#
                                .to_string(),
                        )
                    } else if path == "/token" && body.contains("grant_type=authorization_code") {
                        (
                            "200 OK",
                            r#"{"access_token":"pkce-jwt-tok","refresh_token":"pkce-refresh","token_type":"Bearer","expires_in":300}"#
                                .to_string(),
                        )
                    } else if path == "/token" && body.contains("device_code=dev-123") {
                        let attempt = polls.fetch_add(1, Ordering::SeqCst);
                        if attempt == 0 {
                            ("400 Bad Request", r#"{"error":"authorization_pending"}"#.to_string())
                        } else {
                            (
                                "200 OK",
                                r#"{"access_token":"device-jwt-tok","refresh_token":"device-refresh","token_type":"Bearer","expires_in":300}"#
                                    .to_string(),
                            )
                        }
                    } else {
                        ("404 Not Found", r#"{"error":"not_found"}"#.to_string())
                    };

                    let resp = format!(
                        "HTTP/1.1 {status}\r\nContent-Type: application/json\r\nContent-Length: {}\r\nConnection: close\r\n\r\n{json_body}",
                        json_body.len()
                    );
                    let _ = stream.write_all(resp.as_bytes()).await;
                    let _ = stream.flush().await;
                });
            }
        });

        (base, poll_count)
    }

    #[tokio::test]
    async fn oauth_or_config_or_keyring_all_three_flows_and_discovery_work() {
        let (base, _polls) = spawn_mock_idp().await;
        let client = reqwest::Client::new();

        // 1. RFC 9728 + OIDC discovery
        let endpoints = discover_oauth_endpoints(
            &client,
            &base,
            &ProfileConfig::default(),
            OAuthEndpoints::default(),
        )
        .await
        .expect("discover endpoints");
        assert_eq!(endpoints.token_endpoint.as_deref(), Some(format!("{base}/token").as_str()));

        // 2. Client Credentials (M2M)
        let m2m = run_client_credentials_login(&client, &endpoints, "svc-1", "sec-1", Some("desk"))
            .await
            .expect("m2m login");
        assert_eq!(m2m.access_token, "m2m-jwt-tok");

        // 3. Device Authorization Grant (RFC 8628) with authorization_pending retry
        let dev = run_device_login(
            &client,
            &endpoints,
            "cli-1",
            Some("desk"),
            Some(Duration::from_millis(10)),
            |uri, code| {
                assert!(uri.contains("/verify"));
                assert_eq!(code, "ABCD-1234");
            },
        )
        .await
        .expect("device login");
        assert_eq!(dev.access_token, "device-jwt-tok");
        assert_eq!(dev.refresh_token.as_deref(), Some("device-refresh"));

        // 4. Authorization Code + PKCE S256 loopback callback
        let pkce_client = client.clone();
        let pkce = run_pkce_login(&client, &endpoints, "cli-1", Some("desk"), |auth_url| {
            let parsed = Url::parse(auth_url).expect("valid auth url");
            let mut redirect_uri = String::new();
            let mut state = String::new();
            let mut challenge_method = String::new();
            for (k, v) in parsed.query_pairs() {
                match k.as_ref() {
                    "redirect_uri" => redirect_uri = v.into_owned(),
                    "state" => state = v.into_owned(),
                    "code_challenge_method" => challenge_method = v.into_owned(),
                    _ => {}
                }
            }
            assert_eq!(challenge_method, "S256");
            let cb = format!("{redirect_uri}?code=test-code-42&state={state}");
            tokio::spawn(async move {
                let _ = pkce_client.get(cb).send().await;
            });
        })
        .await
        .expect("pkce login");
        assert_eq!(pkce.access_token, "pkce-jwt-tok");
        assert_eq!(pkce.refresh_token.as_deref(), Some("pkce-refresh"));

        // 5. Refresh token grant exchanges stored refresh_token for a new access_token
        let refreshed = run_refresh_token_grant(
            &client,
            &endpoints,
            "cli-1",
            pkce.refresh_token.as_deref().unwrap(),
        )
        .await
        .expect("refresh token grant");
        assert_eq!(refreshed.access_token, "refreshed-jwt-tok");
        assert_eq!(refreshed.refresh_token.as_deref(), Some("pkce-refresh"));

        // 6. Store and delete via TokenStore seam
        let store = MemoryTokenStore::new();
        store.set("default", &pkce.encode().unwrap()).unwrap();
        assert_eq!(
            StoredCredentials::decode(&store.get("default").unwrap().unwrap()).access_token,
            "pkce-jwt-tok"
        );
        store.delete("default").unwrap();
        assert_eq!(store.get("default").unwrap(), None);
    }
}
