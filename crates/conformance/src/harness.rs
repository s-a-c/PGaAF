#![forbid(unsafe_code)]

use crate::{gateway_password, operator_password, primary_dsn, worker_password};
use axum::routing::get;
use axum::{Json, Router};
use base64::Engine as _;
use base64::engine::general_purpose::URL_SAFE_NO_PAD;
use ed25519_dalek::{Signer, SigningKey};
use futures_util::StreamExt;
use pgaaf_bin_gateway::{GatewayConfig, GatewayHandle, GatewayServer};
use pgaaf_core_axioms::Sha256Digest;
use pgaaf_decision_atelier::generated::{
    FORMA_IR_SHA256 as ATELIER_IR_SHA256, FORMA_SCHEMA_NAME as ATELIER_SCHEMA_NAME,
};
use pgaaf_decision_b3zl::generated::{
    FORMA_IR_SHA256 as B3ZL_IR_SHA256, FORMA_SCHEMA_NAME as B3ZL_SCHEMA_NAME,
};
use pgaaf_decision_ledgerdesk::generated::{
    FORMA_IR_SHA256 as DESK_IR_SHA256, FORMA_SCHEMA_NAME as DESK_SCHEMA_NAME,
};
use pgaaf_strata::PgWire;
use serde_json::json;
use std::net::SocketAddr;
use std::path::PathBuf;
use std::time::{Duration, SystemTime, UNIX_EPOCH};
use tokio::net::TcpListener;
use tokio::sync::{mpsc, oneshot};
use tokio_postgres::{Client, NoTls};
use uuid::Uuid;

pub fn workspace_root() -> PathBuf {
    PathBuf::from(env!("CARGO_MANIFEST_DIR"))
        .parent()
        .and_then(|p| p.parent())
        .expect("workspace root")
        .to_path_buf()
}

pub fn sql_dir() -> PathBuf {
    workspace_root().join("sql").join("kernel")
}

pub fn dsn_for_db(base_dsn: &str, db: &str) -> String {
    let idx = base_dsn.rfind('/').expect("dsn must contain /db");
    format!("{}/{db}", &base_dsn[..idx])
}

pub fn dsn_for_role(base_dsn: &str, role: &str, password: &str, db: &str) -> String {
    let without_scheme = base_dsn
        .strip_prefix("postgres://")
        .or_else(|| base_dsn.strip_prefix("postgresql://"))
        .expect("postgres:// scheme");
    let at_idx = without_scheme.find('@').expect("user:pass@host");
    let host_and_db = &without_scheme[at_idx + 1..];
    let slash_idx = host_and_db.rfind('/').expect("host/db");
    let host_port = &host_and_db[..slash_idx];
    format!("postgres://{role}:{password}@{host_port}/{db}")
}

pub async fn connect(dsn: &str) -> Client {
    let (client, connection) = tokio_postgres::connect(dsn, NoTls)
        .await
        .unwrap_or_else(|e| panic!("connect to {dsn} failed: {e}"));
    tokio::spawn(async move {
        let _ = connection.await;
    });
    client
}

pub struct MockIdp {
    signing_key: SigningKey,
    kid: String,
    pub issuer: String,
    pub jwks_url: String,
    shutdown_tx: Option<oneshot::Sender<()>>,
}

impl MockIdp {
    pub async fn start() -> Self {
        Self::start_with_seed([0x44; 32], "pgaaf-conformance-ed25519-1").await
    }

    pub async fn start_with_seed(secret_bytes: [u8; 32], kid: impl Into<String>) -> Self {
        let signing_key = SigningKey::from_bytes(&secret_bytes);
        let verifying_key = signing_key.verifying_key();
        let x = URL_SAFE_NO_PAD.encode(verifying_key.as_bytes());
        let kid = kid.into();
        let jwks = json!({
            "keys": [{
                "kty": "OKP",
                "crv": "Ed25519",
                "kid": kid,
                "use": "sig",
                "x": x
            }]
        });

        let listener = TcpListener::bind(SocketAddr::from(([127, 0, 0, 1], 0)))
            .await
            .expect("bind mock idp");
        let addr = listener.local_addr().expect("mock idp addr");
        let issuer = format!("http://{addr}");
        let jwks_url = format!("{issuer}/.well-known/jwks.json");

        let app = Router::new().route(
            "/.well-known/jwks.json",
            get(move || {
                let doc = jwks.clone();
                async move { Json(doc) }
            }),
        );

        let (shutdown_tx, shutdown_rx) = oneshot::channel::<()>();
        tokio::spawn(async move {
            let _ = axum::serve(listener, app)
                .with_graceful_shutdown(async move {
                    let _ = shutdown_rx.await;
                })
                .await;
        });

        Self {
            signing_key,
            kid,
            issuer,
            jwks_url,
            shutdown_tx: Some(shutdown_tx),
        }
    }

    pub fn mint_jwt(
        &self,
        tenant: Uuid,
        instance: Uuid,
        principal: Uuid,
        roles: &[&str],
        policy_epoch: i64,
    ) -> String {
        let now = SystemTime::now()
            .duration_since(UNIX_EPOCH)
            .unwrap()
            .as_secs();
        let header = json!({ "alg": "EdDSA", "typ": "JWT", "kid": self.kid });
        let claims = json!({
            "iss": self.issuer,
            "aud": "pgaaf-gateway",
            "sub": principal.to_string(),
            "exp": now + 3600,
            "tenant_id": tenant.to_string(),
            "app_instance_id": instance.to_string(),
            "roles": roles,
            "policy_epoch": policy_epoch,
        });
        let h_b64 = URL_SAFE_NO_PAD.encode(header.to_string().as_bytes());
        let p_b64 = URL_SAFE_NO_PAD.encode(claims.to_string().as_bytes());
        let signing_input = format!("{h_b64}.{p_b64}");
        let sig = self.signing_key.sign(signing_input.as_bytes());
        let s_b64 = URL_SAFE_NO_PAD.encode(sig.to_bytes());
        format!("{signing_input}.{s_b64}")
    }

    pub fn shutdown(mut self) {
        if let Some(tx) = self.shutdown_tx.take() {
            let _ = tx.send(());
        }
    }
}

pub struct MultiAppEnv {
    pub db_name: String,
    pub idp: MockIdp,
    pub gw: GatewayHandle,
    pub admin: Client,
}

static CLUSTER_DDL_LOCK: tokio::sync::Mutex<()> = tokio::sync::Mutex::const_new(());

impl MultiAppEnv {
    pub async fn start(db_prefix: &str, idp_seed: [u8; 32], idp_kid: &str) -> Self {
        let simple = Uuid::now_v7().simple().to_string();
        let suffix = &simple[simple.len() - 12..];
        let db_name = format!("{db_prefix}_{suffix}");
        let admin = {
            let _guard = CLUSTER_DDL_LOCK.lock().await;
            let admin_root = connect(&primary_dsn()).await;
            admin_root
                .batch_execute(&format!("CREATE DATABASE {db_name};"))
                .await
                .unwrap_or_else(|e| panic!("create ephemeral {db_prefix} db failed: {e}"));

            let dir = sql_dir();
            let s1 = std::fs::read_to_string(dir.join("01_roles_and_extensions.sql")).expect("01");
            let s2 = std::fs::read_to_string(dir.join("02_runtime_schema.sql")).expect("02");
            let s3 =
                std::fs::read_to_string(dir.join("03_ledgerdesk_reference.sql")).expect("03");
            let s4 = std::fs::read_to_string(dir.join("04_atelier_app.sql")).expect("04");
            let s5 = std::fs::read_to_string(dir.join("05_b3zl_app.sql")).expect("05");

            let admin = connect(&dsn_for_db(&primary_dsn(), &db_name)).await;
            admin
                .execute(
                    "SELECT set_config('pgaaf.gateway_password', $1, false), \
                            set_config('pgaaf.worker_password', $2, false), \
                            set_config('pgaaf.operator_password', $3, false)",
                    &[&gateway_password(), &worker_password(), &operator_password()],
                )
                .await
                .expect("configure role passwords");
            admin.batch_execute(&s1).await.expect("apply 01_roles");
            admin.batch_execute(&s2).await.expect("apply 02_runtime");
            admin.batch_execute(&s3).await.expect("apply 03_ledgerdesk");
            admin.batch_execute(&s4).await.expect("apply 04_atelier");
            admin.batch_execute(&s5).await.expect("apply 05_b3zl");
            admin
        };

        let desk_sha = PgWire(Sha256Digest::from_hex(DESK_IR_SHA256).expect("desk sha"));
        let atelier_sha = PgWire(Sha256Digest::from_hex(ATELIER_IR_SHA256).expect("atelier sha"));
        let b3zl_sha = PgWire(Sha256Digest::from_hex(B3ZL_IR_SHA256).expect("b3zl sha"));
        admin
            .execute(
                "INSERT INTO runtime.schema_migrations (package_sha256, schema_name, forma_ir_ver) \
                 VALUES ($1, $2, '3.0'), ($3, $4, '3.0'), ($5, $6, '3.0')",
                &[
                    &desk_sha,
                    &DESK_SCHEMA_NAME,
                    &atelier_sha,
                    &ATELIER_SCHEMA_NAME,
                    &b3zl_sha,
                    &B3ZL_SCHEMA_NAME,
                ],
            )
            .await
            .expect("seed runtime.schema_migrations for desk, atelier, b3zl");

        let idp = MockIdp::start_with_seed(idp_seed, idp_kid).await;
        let gw_primary_dsn = dsn_for_role(
            &primary_dsn(),
            "pgaaf_gateway_role",
            &gateway_password(),
            &db_name,
        );

        let gw = GatewayServer::start_with_required_schemas(
            GatewayConfig {
                bind_addr: SocketAddr::from(([127, 0, 0, 1], 0)),
                primary_dsn: gw_primary_dsn,
                primary_dsns: Vec::new(),
                standby_dsn: None,
                standby_dsns: Vec::new(),
                jwks_url: idp.jwks_url.clone(),
                oauth_issuer: idp.issuer.clone(),
                oauth_audience: "pgaaf-gateway".to_string(),
                pool_size: 8,
                max_standby_waiters: 4,
                standby_timeout_ms: 3_000,
                pool_budget: None,
                metrics_bind: None,
                telemetry_sink: None,
                otlp_endpoint: None,
            },
            vec![
                DESK_SCHEMA_NAME.to_string(),
                ATELIER_SCHEMA_NAME.to_string(),
                B3ZL_SCHEMA_NAME.to_string(),
            ],
        )
        .await
        .expect("start GatewayServer with desk, atelier, b3zl");

        Self {
            db_name,
            idp,
            gw,
            admin,
        }
    }

    pub async fn teardown(self) {
        self.gw.shutdown();
        self.idp.shutdown();
        drop(self.admin);
        tokio::time::sleep(Duration::from_millis(100)).await;
        let admin_root = connect(&primary_dsn()).await;
        let _ = admin_root
            .batch_execute(&format!(
                "SELECT pg_terminate_backend(pid) FROM pg_stat_activity \
                 WHERE datname = '{}' AND pid <> pg_backend_pid();",
                self.db_name
            ))
            .await;
        let _ = admin_root
            .batch_execute(&format!("DROP DATABASE IF EXISTS {};", self.db_name))
            .await;
    }
}

#[derive(Debug, Clone)]
pub struct SseFrame {
    pub event: String,
    pub data: String,
}

fn process_sse_line(
    line: &str,
    current_event: &mut String,
    data_lines: &mut Vec<String>,
    tx: &mpsc::UnboundedSender<SseFrame>,
) {
    if line.is_empty() {
        if !current_event.is_empty() || !data_lines.is_empty() {
            let ev = std::mem::take(current_event);
            let data = std::mem::take(data_lines).join("\n");
            let _ = tx.send(SseFrame { event: ev, data });
        }
        return;
    }
    if line.starts_with(':') {
        return;
    }
    if let Some(ev) = line.strip_prefix("event:") {
        *current_event = ev.trim().to_string();
    } else if let Some(d) = line.strip_prefix("data:") {
        data_lines.push(d.trim_start().to_string());
    }
}

pub fn spawn_sse_reader(
    resp: reqwest::Response,
) -> (mpsc::UnboundedReceiver<SseFrame>, tokio::task::JoinHandle<()>) {
    let (tx, rx) = mpsc::unbounded_channel();
    let handle = tokio::spawn(async move {
        let mut stream = resp.bytes_stream();
        let mut buf = String::new();
        let mut current_event = String::new();
        let mut data_lines: Vec<String> = Vec::new();

        while let Some(chunk_res) = stream.next().await {
            let Ok(bytes) = chunk_res else {
                break;
            };
            buf.push_str(&String::from_utf8_lossy(&bytes));
            while let Some(idx) = buf.find('\n') {
                let line = buf[..idx].trim_end_matches('\r').to_string();
                buf.drain(..=idx);
                process_sse_line(&line, &mut current_event, &mut data_lines, &tx);
            }
        }
        if !current_event.is_empty() || !data_lines.is_empty() {
            let _ = tx.send(SseFrame {
                event: current_event,
                data: data_lines.join("\n"),
            });
        }
    });
    (rx, handle)
}
