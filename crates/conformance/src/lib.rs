#![forbid(unsafe_code)]

//! PGaAF Axiom Conformance & Falsification Harness.
//!
//! Suites live under `tests/`:
//! - `static_dag_and_purity.rs` (A4, A7, A8 static + negative controls)
//! - `tier1_axioms.rs` (Tier 1 live PG 19 template + SAVEPOINT A1-A5 falsification)
//! - `tier2_distributed.rs` (Tier 2 live two-node PG 19 primary + standby A4/A6/REPACK)

pub mod harness;

pub const PRIMARY_DSN_ENV: &str = "PGAAF_PRIMARY_DSN";
pub const STANDBY_DSN_ENV: &str = "PGAAF_STANDBY_DSN";
pub const GATEWAY_PASSWORD_ENV: &str = "PGAAF_GATEWAY_PASSWORD";
pub const WORKER_PASSWORD_ENV: &str = "PGAAF_WORKER_PASSWORD";
pub const OPERATOR_PASSWORD_ENV: &str = "PGAAF_OPERATOR_PASSWORD";

pub const DEFAULT_PRIMARY_DSN: &str =
    "postgres://postgres:pgaaf_test_pw@127.0.0.1:55432/postgres";
pub const DEFAULT_STANDBY_DSN: &str =
    "postgres://postgres:pgaaf_test_pw@127.0.0.1:55433/postgres";

pub fn primary_dsn() -> String {
    std::env::var(PRIMARY_DSN_ENV).unwrap_or_else(|_| DEFAULT_PRIMARY_DSN.to_string())
}

pub fn standby_dsn() -> String {
    std::env::var(STANDBY_DSN_ENV).unwrap_or_else(|_| DEFAULT_STANDBY_DSN.to_string())
}

pub fn gateway_password() -> String {
    std::env::var(GATEWAY_PASSWORD_ENV).unwrap_or_else(|_| "pgaaf_gateway_pw".to_string())
}

pub fn worker_password() -> String {
    std::env::var(WORKER_PASSWORD_ENV).unwrap_or_else(|_| "pgaaf_worker_pw".to_string())
}

pub fn operator_password() -> String {
    std::env::var(OPERATOR_PASSWORD_ENV).unwrap_or_else(|_| "pgaaf_operator_pw".to_string())
}
