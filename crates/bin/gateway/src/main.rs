#![forbid(unsafe_code)]

use std::process::ExitCode;

#[tokio::main]
async fn main() -> ExitCode {
    pgaaf_bin_gateway::cli::run_gateway_cli().await
}
