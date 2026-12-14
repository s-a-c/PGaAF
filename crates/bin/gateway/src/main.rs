#![forbid(unsafe_code)]

use pgaaf_decision_ledgerdesk::CreateWorkItem;
use pgaaf_decision_ledgerdesk::generated::{FORMA_IR_SHA256, FORMA_SCHEMA_NAME};
use std::env;
use std::process::ExitCode;

#[tokio::main]
async fn main() -> ExitCode {
    let args: Vec<String> = env::args().skip(1).collect();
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
