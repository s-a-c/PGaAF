#![forbid(unsafe_code)]

use pgaaf_bin_gateway::{GatewayConfig, GatewayServer};
use pgaaf_decision_ledgerdesk::CreateWorkItem;
use pgaaf_decision_ledgerdesk::generated::{FORMA_IR_SHA256, FORMA_SCHEMA_NAME};
use pgaaf_strata::OutboxFifoWorker;
use std::env;
use std::net::SocketAddr;
use std::process::ExitCode;
use std::time::Duration;

#[tokio::main]
async fn main() -> ExitCode {
    let args: Vec<String> = env::args().skip(1).collect();

    if args.first().map(String::as_str) == Some("worker") {
        let dsn = env::var("PGAAF_WORKER_DSN")
            .or_else(|_| env::var("PGAAF_PRIMARY_DSN"))
            .unwrap_or_default();
        if dsn.is_empty() {
            eprintln!("pgaaf-bin-gateway worker requires PGAAF_WORKER_DSN");
            return ExitCode::FAILURE;
        }
        let client = match pgaaf_strata::connect_checked(&dsn).await {
            Ok(c) => c,
            Err(err) => {
                eprintln!("worker connect failed: {err}");
                return ExitCode::FAILURE;
            }
        };
        let once = args.iter().any(|a| a == "--once");
        loop {
            match OutboxFifoWorker::run_once(&client, 32, 30_000).await {
                Ok(items) => {
                    if !items.is_empty() {
                        println!("pgaaf-outbox-worker dispatched {} intent(s)", items.len());
                    }
                    if once {
                        return ExitCode::SUCCESS;
                    }
                }
                Err(err) => {
                    eprintln!("worker cycle error: {err}");
                    if once {
                        return ExitCode::FAILURE;
                    }
                }
            }
            tokio::time::sleep(Duration::from_millis(250)).await;
        }
    }

    if args.first().map(String::as_str) == Some("serve") {
        let bind_addr: SocketAddr = env::var("PGAAF_BIND_ADDR")
            .unwrap_or_else(|_| "127.0.0.1:8080".to_string())
            .parse()
            .unwrap_or_else(|_| SocketAddr::from(([127, 0, 0, 1], 8080)));
        let primary_dsn = match env::var("PGAAF_PRIMARY_DSN") {
            Ok(v) if !v.is_empty() => v,
            _ => {
                eprintln!("pgaaf-bin-gateway serve requires PGAAF_PRIMARY_DSN");
                return ExitCode::FAILURE;
            }
        };
        let cfg = GatewayConfig {
            bind_addr,
            primary_dsn,
            standby_dsn: env::var("PGAAF_STANDBY_DSN").ok().filter(|s| !s.is_empty()),
            jwks_url: env::var("PGAAF_JWKS_URL").unwrap_or_default(),
            oauth_issuer: env::var("PGAAF_OAUTH_ISSUER").unwrap_or_default(),
            oauth_audience: env::var("PGAAF_OAUTH_AUDIENCE")
                .unwrap_or_else(|_| "pgaaf-gateway".to_string()),
            pool_size: 16,
            max_standby_waiters: 8,
            standby_timeout_ms: 2_000,
        };
        match GatewayServer::start(cfg).await {
            Ok(handle) => {
                println!(
                    "pgaaf-bin-gateway listening on {} (schema={FORMA_SCHEMA_NAME} ir_sha256={FORMA_IR_SHA256})",
                    handle.addr
                );
                std::future::pending::<()>().await;
                return ExitCode::SUCCESS;
            }
            Err(err) => {
                eprintln!("pgaaf-bin-gateway serve failed: {err}");
                return ExitCode::FAILURE;
            }
        }
    }

    let verify_dsn = args
        .windows(2)
        .find(|w| w[0] == "--verify-schema")
        .map(|w| w[1].clone())
        .or_else(|| env::var("PGAAF_VERIFY_SCHEMA_DSN").ok());

    if let Some(dsn) = verify_dsn {
        match verify_startup_schema(&dsn).await {
            Ok(()) => {
                println!(
                    "pgaaf-bin-gateway schema handshake ok: schema={FORMA_SCHEMA_NAME} ir_sha256={FORMA_IR_SHA256}"
                );
            }
            Err(err) => {
                eprintln!("pgaaf-bin-gateway startup failed (fail-closed): {err}");
                return ExitCode::FAILURE;
            }
        }
    }

    let surfaces = [
        pgaaf_surface_http::surface_id(),
        pgaaf_surface_mcp::surface_id(),
        pgaaf_surface_web::surface_id(),
        pgaaf_surface_a2ui::surface_id(),
        pgaaf_surface_rex::surface_id(),
    ];
    let _pool_cfg = pgaaf_strata::clean_pool_config(16);
    let _handler = std::any::type_name::<CreateWorkItem>();
    println!(
        "pgaaf-bin-gateway ready: schema={FORMA_SCHEMA_NAME} ir_sha256={FORMA_IR_SHA256} surfaces={surfaces:?}"
    );
    ExitCode::SUCCESS
}

async fn verify_startup_schema(dsn: &str) -> Result<(), String> {
    let client = pgaaf_strata::connect_checked(dsn).await?;
    pgaaf_strata::verify_schema_hash(&client, FORMA_SCHEMA_NAME, FORMA_IR_SHA256)
        .await
        .map_err(|e| e.to_string())
}
