#![forbid(unsafe_code)]

use std::process::ExitCode;

#[tokio::main]
async fn main() -> ExitCode {
    pgaaf_bin_dba_ops::run_cli().await
}
