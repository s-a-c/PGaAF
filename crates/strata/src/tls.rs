use crate::clean_manager_config;
use deadpool_postgres::{Manager, Pool};
use rustls::pki_types::pem::PemObject;
use rustls::pki_types::{CertificateDer, PrivateKeyDer};
use rustls::{ClientConfig, RootCertStore};
use std::str::FromStr;
use std::sync::Arc;
use tokio_postgres::{Client, Config as PgConfig, NoTls};
use tokio_postgres_rustls::MakeRustlsConnect;

fn is_loopback_host(host: &str) -> bool {
    matches!(host, "127.0.0.1" | "localhost" | "::1")
}

fn parse_uri_host_entry(entry: &str) -> Option<&str> {
    let trimmed = entry.trim();
    if trimmed.is_empty() {
        return None;
    }
    if let Some(rest) = trimmed.strip_prefix('[') {
        let (host, after) = rest.split_once(']')?;
        if after.is_empty() || after.starts_with(':') {
            return Some(host);
        }
        return None;
    }
    Some(trimmed.split(':').next().unwrap_or(""))
}

fn all_hosts_loopback<'a>(mut hosts: impl Iterator<Item = Option<&'a str>>) -> bool {
    let mut saw_any = false;
    for host in &mut hosts {
        saw_any = true;
        let Some(h) = host else {
            return false;
        };
        if !is_loopback_host(h) {
            return false;
        }
    }
    saw_any
}

/// Returns `true` only when every host in a URI or key-value libpq DSN is a loopback address
/// (`127.0.0.1`, `localhost`, or `::1`). Multi-host DSNs (`host1,host2`) require every host
/// to be loopback.
pub fn is_loopback_dsn(dsn: &str) -> bool {
    if let Some(rest) = dsn
        .strip_prefix("postgres://")
        .or_else(|| dsn.strip_prefix("postgresql://"))
    {
        let authority = rest.split(['/', '?']).next().unwrap_or("");
        let hosts_part = authority
            .rsplit_once('@')
            .map(|(_, hp)| hp)
            .unwrap_or(authority);
        let query_host = dsn_query_param(dsn, "host");

        if hosts_part.is_empty() {
            return query_host.is_some_and(|raw| {
                all_hosts_loopback(raw.split(',').map(parse_uri_host_entry))
            });
        }
        if !all_hosts_loopback(hosts_part.split(',').map(parse_uri_host_entry)) {
            return false;
        }
        if let Some(raw) = query_host
            && !all_hosts_loopback(raw.split(',').map(parse_uri_host_entry))
        {
            return false;
        }
        return true;
    }

    // Keyword/value libpq-style DSN fallback (`host=127.0.0.1,localhost ...`).
    for token in dsn.split_whitespace() {
        if let Some(host) = token.strip_prefix("host=") {
            let trimmed = host.trim_matches('\'').trim_matches('"');
            return all_hosts_loopback(trimmed.split(',').map(|entry| {
                let h = entry.trim().trim_start_matches('[').trim_end_matches(']');
                (!h.is_empty()).then_some(h)
            }));
        }
    }
    false
}

/// Returns `true` when the DSN requires TLS (any non-loopback host or explicit `sslmode=verify-full`/`require`).
pub fn dsn_requires_tls(dsn: &str) -> bool {
    !is_loopback_dsn(dsn)
        || dsn.contains("sslmode=verify-full")
        || dsn.contains("sslmode=require")
        || dsn.contains("sslmode=verify-ca")
}

fn dsn_query_param<'a>(dsn: &'a str, key: &str) -> Option<&'a str> {
    let query = dsn.split_once('?')?.1;
    for pair in query.split('&') {
        if let Some((k, v)) = pair.split_once('=')
            && k == key
            && !v.is_empty()
        {
            return Some(v);
        }
    }
    None
}

pub(crate) fn normalize_pg_dsn_for_rustls(dsn: &str) -> String {
    let Some((base, query)) = dsn.split_once('?') else {
        return dsn.to_string();
    };
    let params: Vec<String> = query
        .split('&')
        .filter_map(|pair| {
            let (k, v) = pair.split_once('=')?;
            match k {
                "sslrootcert" | "sslcert" | "sslkey" => None,
                "sslmode" if v == "verify-full" || v == "verify-ca" => {
                    Some("sslmode=require".to_string())
                }
                _ => Some(pair.to_string()),
            }
        })
        .collect();
    if params.is_empty() {
        base.to_string()
    } else {
        format!("{base}?{}", params.join("&"))
    }
}

/// Builds a pure-Rust `MakeRustlsConnect` configured for `sslmode=verify-full` and optional mTLS
/// client certificates (`sslrootcert`/`PGSSLROOTCERT`, `sslcert`/`PGSSLCERT`, `sslkey`/`PGSSLKEY`).
#[allow(deprecated)]
pub fn build_rustls_connector(dsn: &str) -> Result<MakeRustlsConnect, String> {
    let mut roots = RootCertStore::empty();
    let root_cert_path = dsn_query_param(dsn, "sslrootcert")
        .map(str::to_string)
        .or_else(|| std::env::var("PGSSLROOTCERT").ok().filter(|s| !s.is_empty()));

    if let Some(path) = root_cert_path {
        let iter = CertificateDer::pem_file_iter(&path)
            .map_err(|e| format!("failed to read sslrootcert `{path}`: {e}"))?;
        let mut added = 0usize;
        for cert in iter {
            let cert = cert.map_err(|e| format!("invalid PEM cert in `{path}`: {e}"))?;
            roots
                .add(cert)
                .map_err(|e| format!("failed to add root cert from `{path}`: {e}"))?;
            added += 1;
        }
        if added == 0 {
            return Err(format!("sslrootcert `{path}` contained zero certificates"));
        }
    } else {
        let native = rustls_native_certs::load_native_certs();
        for cert in native.certs {
            let _ = roots.add(cert);
        }
        if roots.is_empty() {
            return Err(
                "no root CA certificates found; supply sslrootcert=<path> or PGSSLROOTCERT"
                    .to_string(),
            );
        }
    }

    let builder = ClientConfig::builder_with_provider(Arc::new(
        rustls::crypto::ring::default_provider(),
    ))
    .with_safe_default_protocol_versions()
    .map_err(|e| format!("failed to configure rustls protocol versions: {e}"))?
    .with_root_certificates(roots);

    let client_cert_path = dsn_query_param(dsn, "sslcert")
        .map(str::to_string)
        .or_else(|| std::env::var("PGSSLCERT").ok().filter(|s| !s.is_empty()));
    let client_key_path = dsn_query_param(dsn, "sslkey")
        .map(str::to_string)
        .or_else(|| std::env::var("PGSSLKEY").ok().filter(|s| !s.is_empty()));

    let config = match (client_cert_path, client_key_path) {
        (Some(cert_path), Some(key_path)) => {
            let certs: Vec<CertificateDer<'static>> = CertificateDer::pem_file_iter(&cert_path)
                .map_err(|e| format!("failed to read sslcert `{cert_path}`: {e}"))?
                .collect::<Result<Vec<_>, _>>()
                .map_err(|e| format!("invalid PEM client cert `{cert_path}`: {e}"))?;
            let key = PrivateKeyDer::from_pem_file(&key_path)
                .map_err(|e| format!("failed to read sslkey `{key_path}`: {e}"))?;
            builder
                .with_client_auth_cert(certs, key)
                .map_err(|e| format!("failed to configure mTLS client auth: {e}"))?
        }
        (Some(_), None) | (None, Some(_)) => {
            return Err(
                "mTLS requires both sslcert/PGSSLCERT and sslkey/PGSSLKEY to be set".to_string(),
            );
        }
        (None, None) => builder.with_no_client_auth(),
    };

    Ok(MakeRustlsConnect::new(config))
}

/// Enforces `sslmode=verify-full` on all non-loopback PostgreSQL DSNs (`0502` §4.2).
pub fn check_dsn_tls(dsn: &str) -> Result<(), String> {
    if !is_loopback_dsn(dsn) && !dsn.contains("sslmode=verify-full") {
        return Err(
            "non-loopback PostgreSQL DSN must enforce sslmode=verify-full (A2 / 0502 §4.2)"
                .to_string(),
        );
    }
    Ok(())
}

/// Connects to PostgreSQL 19 through `crates/strata`, using pure-Rust `rustls` (`sslmode=verify-full`
/// and optional mTLS) on non-loopback or TLS-enabled DSNs while permitting `NoTls` only on local
/// loopback (`127.0.0.1` / `localhost`) harnesses (`0502` §4.2, `0520` §4.1).
pub async fn connect_checked(dsn: &str) -> Result<Client, String> {
    check_dsn_tls(dsn)?;
    if dsn_requires_tls(dsn) {
        let tls = build_rustls_connector(dsn)?;
        let normalized = normalize_pg_dsn_for_rustls(dsn);
        let (client, connection) = tokio_postgres::connect(&normalized, tls)
            .await
            .map_err(|e| format!("TLS connect failed: {e}"))?;
        tokio::spawn(async move {
            let _ = connection.await;
        });
        Ok(client)
    } else {
        let (client, connection) = tokio_postgres::connect(dsn, NoTls)
            .await
            .map_err(|e| format!("connect failed: {e}"))?;
        tokio::spawn(async move {
            let _ = connection.await;
        });
        Ok(client)
    }
}

/// Builds a `deadpool-postgres` pool pinned to `RecyclingMethod::Clean` with pure-Rust TLS/mTLS
/// on non-loopback or TLS-enabled DSNs (`0520` §4.1).
pub fn build_pool(dsn: &str, max_size: usize) -> Result<Pool, String> {
    check_dsn_tls(dsn)?;
    if dsn_requires_tls(dsn) {
        let tls = build_rustls_connector(dsn)?;
        let normalized = normalize_pg_dsn_for_rustls(dsn);
        let pg_cfg =
            PgConfig::from_str(&normalized).map_err(|e| format!("invalid PostgreSQL DSN: {e}"))?;
        let mgr = Manager::from_config(pg_cfg, tls, clean_manager_config());
        Pool::builder(mgr)
            .max_size(max_size)
            .build()
            .map_err(|e| format!("failed to build TLS PostgreSQL pool: {e}"))
    } else {
        let pg_cfg = PgConfig::from_str(dsn).map_err(|e| format!("invalid PostgreSQL DSN: {e}"))?;
        let mgr = Manager::from_config(pg_cfg, NoTls, clean_manager_config());
        Pool::builder(mgr)
            .max_size(max_size)
            .build()
            .map_err(|e| format!("failed to build PostgreSQL pool: {e}"))
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn non_loopback_dsn_requires_verify_full_and_builds_rustls_connector() {
        assert!(
            check_dsn_tls("postgres://u:p@db.internal:5432/app").is_err(),
            "non-loopback DSN without sslmode=verify-full must fail closed"
        );
        assert!(
            check_dsn_tls("postgres://u:p@db.internal:5432/app?sslmode=verify-full").is_ok()
        );
        assert!(dsn_requires_tls(
            "postgres://u:p@db.internal:5432/app?sslmode=verify-full"
        ));
        assert!(!dsn_requires_tls("postgres://u:p@127.0.0.1:55432/postgres"));
        assert!(dsn_requires_tls(
            "postgres://u:p@127.0.0.1:55432/postgres?sslmode=verify-full"
        ));

        // Building a pool against a non-loopback verify-full DSN uses rustls without connecting.
        assert!(
            build_pool(
                "postgres://u:p@db.internal:5432/app?sslmode=verify-full",
                4
            )
            .is_ok()
        );
        // Missing sslrootcert path fails closed cleanly.
        assert!(
            build_rustls_connector(
                "postgres://u:p@db.internal:5432/app?sslmode=verify-full&sslrootcert=/nonexistent/ca.pem"
            )
            .is_err()
        );
        // Incomplete mTLS pair fails closed cleanly.
        assert!(
            build_rustls_connector(
                "postgres://u:p@db.internal:5432/app?sslmode=verify-full&sslcert=/tmp/client.pem"
            )
            .is_err()
        );
    }

    #[test]
    fn multi_host_dsn_requires_every_host_to_be_loopback() {
        assert!(is_loopback_dsn("postgres://u:p@127.0.0.1:5432/db"));
        assert!(is_loopback_dsn(
            "postgres://u:p@127.0.0.1:5432,localhost:5433,[::1]:5434/db"
        ));
        assert!(is_loopback_dsn("host=127.0.0.1,localhost dbname=app"));

        assert!(!is_loopback_dsn(
            "postgres://u:p@127.0.0.1:5432,db.prod.internal:5432/db"
        ));
        assert!(!is_loopback_dsn(
            "postgres://u:p@db.prod.internal:5432,127.0.0.1:5432/db"
        ));
        assert!(!is_loopback_dsn(
            "host=127.0.0.1,db.prod.internal dbname=app"
        ));
        assert!(!is_loopback_dsn(
            "postgres://u:p@127.0.0.1:5432,/db"
        ));

        assert!(
            check_dsn_tls("postgres://u:p@127.0.0.1:5432,db.prod.internal:5432/db").is_err(),
            "multi-host DSN containing a non-loopback host must require verify-full"
        );
        assert!(
            check_dsn_tls("host=127.0.0.1,db.prod.internal dbname=app").is_err(),
            "key-value multi-host DSN containing a non-loopback host must require verify-full"
        );
    }
}
