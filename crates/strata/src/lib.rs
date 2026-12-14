#![forbid(unsafe_code)]

use deadpool_postgres::{ManagerConfig, PoolConfig, RecyclingMethod};
use pgaaf_core_axioms::PgLsn;

/// Returns a `deadpool-postgres` recycling policy that always resets session state (`RESET ALL`).
pub fn clean_recycling_method() -> RecyclingMethod {
    RecyclingMethod::Clean
}

/// Returns a `deadpool-postgres` manager configuration pinned to `RecyclingMethod::Clean`.
pub fn clean_manager_config() -> ManagerConfig {
    ManagerConfig {
        recycling_method: clean_recycling_method(),
    }
}

/// Returns a `deadpool-postgres` pool sizing configuration with the requested `max_size`.
pub fn clean_pool_config(max_size: usize) -> PoolConfig {
    PoolConfig::new(max_size)
}

/// Formats a PG 19 top-level `WAIT FOR LSN` statement from a validated `PgLsn`.
/// Uses `NO_THROW` so callers inspect the returned status row rather than catching a timeout error.
pub fn format_wait_for_lsn(lsn: PgLsn, timeout_ms: u32) -> String {
    format!(
        "WAIT FOR LSN '{}' WITH (TIMEOUT '{}ms', NO_THROW)",
        lsn.as_pg_literal(),
        timeout_ms
    )
}

/// Formats a W3C `traceparent` into a PG `application_name` capped at 61 bytes (`NAMEDATALEN - 3`).
pub fn format_application_name(traceparent: &str) -> String {
    let prefix = "pgaaf:";
    let max_total = 61usize;
    let available = max_total.saturating_sub(prefix.len());
    let sanitized: String = traceparent
        .bytes()
        .filter(|b| b.is_ascii_graphic() && *b != b'\'' && *b != b'\\')
        .take(available)
        .map(char::from)
        .collect();
    format!("{prefix}{sanitized}")
}
