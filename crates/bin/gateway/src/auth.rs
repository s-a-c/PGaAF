use async_trait::async_trait;
use axum::http::{HeaderMap, header};
use base64::Engine as _;
use base64::engine::general_purpose::URL_SAFE_NO_PAD;
use ed25519_dalek::{Signature, Verifier, VerifyingKey};
use pgaaf_core_axioms::{AppInstanceId, PrincipalId, TenantId, Uuid};
use pgaaf_foundation::{AuthContext, BearerTokenVerifier, SurfaceError};
use pgaaf_strata::PolicyEpochCoordinator;
use serde::Deserialize;
use std::collections::HashMap;
use std::future::Future;
use std::pin::Pin;
use std::time::{Duration, Instant, SystemTime, UNIX_EPOCH};
use tokio::sync::RwLock;

const JWKS_TTL: Duration = Duration::from_secs(300);
const JWKS_REFRESH_COOLDOWN: Duration = Duration::from_secs(5);

#[derive(Debug, Deserialize)]
struct JwksDocument {
    keys: Vec<JwkEntry>,
}

#[derive(Debug, Deserialize)]
struct JwkEntry {
    kty: String,
    crv: String,
    kid: String,
    x: String,
}

#[derive(Debug, Deserialize)]
struct JwtHeader {
    alg: String,
    kid: String,
}

#[derive(Debug, Deserialize)]
struct JwtClaims {
    iss: String,
    aud: String,
    sub: String,
    exp: u64,
    tenant_id: String,
    app_instance_id: String,
    roles: Vec<String>,
    policy_epoch: i64,
}

struct JwksCache {
    keys: HashMap<String, VerifyingKey>,
    fetched_at: Option<Instant>,
}

/// Verifies OAuth 2.1 Ed25519 JWT Bearer tokens against an HTTP JWKS endpoint (`0517` q2).
pub struct Ed25519JwksAuthenticator {
    jwks_url: String,
    expected_issuer: String,
    expected_audience: String,
    http: reqwest::Client,
    cache: RwLock<JwksCache>,
    coordinator: PolicyEpochCoordinator,
}

impl Ed25519JwksAuthenticator {
    pub fn new(
        jwks_url: impl Into<String>,
        expected_issuer: impl Into<String>,
        expected_audience: impl Into<String>,
        coordinator: PolicyEpochCoordinator,
    ) -> Self {
        let http = reqwest::Client::builder()
            .timeout(Duration::from_secs(5))
            .build()
            .unwrap_or_else(|_| reqwest::Client::new());
        Self {
            jwks_url: jwks_url.into(),
            expected_issuer: expected_issuer.into(),
            expected_audience: expected_audience.into(),
            http,
            cache: RwLock::new(JwksCache {
                keys: HashMap::new(),
                fetched_at: None,
            }),
            coordinator,
        }
    }

    async fn get_key(&self, kid: &str) -> Result<VerifyingKey, Box<SurfaceError>> {
        {
            let guard = self.cache.read().await;
            let fresh = guard
                .fetched_at
                .is_some_and(|t| t.elapsed() < JWKS_TTL);
            if fresh
                && let Some(key) = guard.keys.get(kid).copied()
            {
                return Ok(key);
            }
            if guard
                .fetched_at
                .is_some_and(|t| t.elapsed() < JWKS_REFRESH_COOLDOWN)
            {
                return guard
                    .keys
                    .get(kid)
                    .copied()
                    .ok_or_else(|| {
                        Box::new(SurfaceError::unauthorized(
                            "Unknown JWT signing key",
                            "auth-jwks",
                        ))
                    });
            }
        }
        self.refresh_jwks().await?;
        self.cache
            .read()
            .await
            .keys
            .get(kid)
            .copied()
            .ok_or_else(|| {
                Box::new(SurfaceError::unauthorized(
                    "Unknown JWT signing key",
                    "auth-jwks",
                ))
            })
    }

    async fn refresh_jwks(&self) -> Result<(), Box<SurfaceError>> {
        let resp = self.http.get(&self.jwks_url).send().await.map_err(|_| {
            Box::new(SurfaceError::unauthorized(
                "JWKS endpoint unreachable",
                "auth-jwks",
            ))
        })?;
        if !resp.status().is_success() {
            return Err(Box::new(SurfaceError::unauthorized(
                "JWKS endpoint returned error",
                "auth-jwks",
            )));
        }
        let doc: JwksDocument = resp.json().await.map_err(|_| {
            Box::new(SurfaceError::unauthorized(
                "Malformed JWKS document",
                "auth-jwks",
            ))
        })?;

        let mut map = HashMap::new();
        for entry in doc.keys {
            if entry.kty != "OKP" || entry.crv != "Ed25519" {
                continue;
            }
            if let Ok(bytes) = URL_SAFE_NO_PAD.decode(&entry.x)
                && let Ok(arr) = <[u8; 32]>::try_from(bytes.as_slice())
                && let Ok(vk) = VerifyingKey::from_bytes(&arr)
            {
                map.insert(entry.kid, vk);
            }
        }
        let mut guard = self.cache.write().await;
        guard.keys = map;
        guard.fetched_at = Some(Instant::now());
        Ok(())
    }
    async fn verify_token(
        &self,
        token: &str,
        traceparent: Option<String>,
    ) -> Result<AuthContext, Box<SurfaceError>> {
        let parts: Vec<&str> = token.split('.').collect();
        if parts.len() != 3 {
            return Err(Box::new(SurfaceError::unauthorized(
                "Malformed JWT compact serialization",
                "auth-jwt",
            )));
        }

        let header_bytes = URL_SAFE_NO_PAD.decode(parts[0]).map_err(|_| {
            Box::new(SurfaceError::unauthorized(
                "Invalid JWT header encoding",
                "auth-jwt",
            ))
        })?;
        let jwt_header: JwtHeader = serde_json::from_slice(&header_bytes).map_err(|_| {
            Box::new(SurfaceError::unauthorized(
                "Invalid JWT header JSON",
                "auth-jwt",
            ))
        })?;
        if jwt_header.alg != "EdDSA" {
            return Err(Box::new(SurfaceError::unauthorized(
                "Unsupported JWT algorithm; EdDSA required",
                "auth-alg",
            )));
        }

        let key = self.get_key(&jwt_header.kid).await?;
        let sig_bytes = URL_SAFE_NO_PAD.decode(parts[2]).map_err(|_| {
            Box::new(SurfaceError::unauthorized(
                "Invalid JWT signature encoding",
                "auth-sig",
            ))
        })?;
        let sig = Signature::from_slice(&sig_bytes).map_err(|_| {
            Box::new(SurfaceError::unauthorized(
                "Invalid Ed25519 signature bytes",
                "auth-sig",
            ))
        })?;

        let signing_input = format!("{}.{}", parts[0], parts[1]);
        key.verify(signing_input.as_bytes(), &sig).map_err(|_| {
            Box::new(SurfaceError::unauthorized(
                "Invalid JWT signature",
                "auth-sig",
            ))
        })?;

        let payload_bytes = URL_SAFE_NO_PAD.decode(parts[1]).map_err(|_| {
            Box::new(SurfaceError::unauthorized(
                "Invalid JWT payload encoding",
                "auth-jwt",
            ))
        })?;
        let claims: JwtClaims = serde_json::from_slice(&payload_bytes).map_err(|_| {
            Box::new(SurfaceError::unauthorized(
                "Invalid JWT claims JSON",
                "auth-jwt",
            ))
        })?;

        let now = SystemTime::now()
            .duration_since(UNIX_EPOCH)
            .map(|d| d.as_secs())
            .unwrap_or(0);
        if claims.exp <= now {
            return Err(Box::new(SurfaceError::unauthorized(
                "JWT expired",
                "auth-exp",
            )));
        }
        if claims.iss != self.expected_issuer || claims.aud != self.expected_audience {
            return Err(Box::new(SurfaceError::unauthorized(
                "JWT issuer or audience mismatch",
                "auth-aud",
            )));
        }

        let principal_id = Uuid::parse_str(&claims.sub).map_err(|_| {
            Box::new(SurfaceError::unauthorized("Invalid sub UUID", "auth-claims"))
        })?;
        let tenant_id = Uuid::parse_str(&claims.tenant_id).map_err(|_| {
            Box::new(SurfaceError::unauthorized(
                "Invalid tenant_id UUID",
                "auth-claims",
            ))
        })?;
        let app_instance_id = Uuid::parse_str(&claims.app_instance_id).map_err(|_| {
            Box::new(SurfaceError::unauthorized(
                "Invalid app_instance_id UUID",
                "auth-claims",
            ))
        })?;

        // Fail closed with P0004 (409 Conflict) if a policy_epoch bump was observed via LISTEN pgaaf_policy_epoch.
        if let Some(latest_epoch) = self.coordinator.latest_epoch(principal_id).await
            && latest_epoch > claims.policy_epoch
        {
            return Err(Box::new(SurfaceError::policy_epoch_stale(
                "Token policy_epoch stale; re-authenticate",
                "auth-epoch",
            )));
        }

        Ok(AuthContext {
            tenant_id: TenantId(tenant_id),
            app_instance_id: AppInstanceId(app_instance_id),
            principal_id: PrincipalId(principal_id),
            roles: claims.roles,
            policy_epoch: claims.policy_epoch,
            traceparent,
        })
    }
}

impl BearerTokenVerifier for Ed25519JwksAuthenticator {
    fn verify_bearer_token<'a>(
        &'a self,
        token: &'a str,
    ) -> Pin<Box<dyn Future<Output = Result<AuthContext, SurfaceError>> + Send + 'a>> {
        Box::pin(async move { self.verify_token(token, None).await.map_err(|e| *e) })
    }
}

#[async_trait]
impl pgaaf_surface_http::RequestAuthenticator for Ed25519JwksAuthenticator {
    async fn authenticate(&self, headers: &HeaderMap) -> Result<AuthContext, SurfaceError> {
        let auth_hdr = headers
            .get(header::AUTHORIZATION)
            .and_then(|v| v.to_str().ok())
            .ok_or_else(|| {
                SurfaceError::unauthorized("Missing Authorization Bearer token", "auth-missing")
            })?;
        let token = auth_hdr.strip_prefix("Bearer ").ok_or_else(|| {
            SurfaceError::unauthorized("Authorization header must use Bearer scheme", "auth-scheme")
        })?;

        let traceparent = headers
            .get("traceparent")
            .and_then(|v| v.to_str().ok())
            .map(str::to_string);

        self.verify_token(token, traceparent).await.map_err(|e| *e)
    }
}
