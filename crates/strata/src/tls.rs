use crate::clean_manager_config;
use deadpool_postgres::{Manager, Pool};
use rustls::pki_types::pem::PemObject;
use rustls::pki_types::{CertificateDer, PrivateKeyDer};
use rustls::{ClientConfig, RootCertStore};
use std::net::IpAddr;
use std::str::FromStr;
use std::sync::Arc;
use tokio_postgres::config::Host;
use tokio_postgres::{Client, Config as PgConfig, NoTls};
use tokio_postgres_rustls::MakeRustlsConnect;

fn is_loopback_host(host: &str) -> bool {
    if matches!(host, "127.0.0.1" | "localhost" | "::1") {
        return true;
    }
    host.parse::<IpAddr>().is_ok_and(|ip| ip.is_loopback())
}

fn is_uri_dsn(dsn: &str) -> bool {
    dsn.starts_with("postgres://") || dsn.starts_with("postgresql://")
}

fn skip_ascii_ws(bytes: &[u8], mut i: usize) -> usize {
    while i < bytes.len() && bytes[i].is_ascii_whitespace() {
        i += 1;
    }
    i
}

fn read_escaped_char(dsn: &str, i: usize) -> Option<(char, usize)> {
    let ch = dsn[i..].chars().next()?;
    if ch != '\\' {
        return Some((ch, i + ch.len_utf8()));
    }
    let next = i + 1;
    let esc = dsn[next..].chars().next()?;
    Some((esc, next + esc.len_utf8()))
}

fn read_kv_quoted(dsn: &str, mut i: usize) -> Option<(String, usize)> {
    let mut value = String::new();
    while i < dsn.len() {
        if dsn.as_bytes()[i] == b'\'' {
            return Some((value, i + 1));
        }
        let (ch, next) = read_escaped_char(dsn, i)?;
        value.push(ch);
        i = next;
    }
    None
}

fn read_kv_unquoted(dsn: &str, mut i: usize) -> Option<(String, usize)> {
    let bytes = dsn.as_bytes();
    let mut value = String::new();
    while i < bytes.len() && !bytes[i].is_ascii_whitespace() {
        let (ch, next) = read_escaped_char(dsn, i)?;
        value.push(ch);
        i = next;
    }
    Some((value, i))
}

fn parse_kv_pair(dsn: &str, start: usize) -> Option<((String, String, String), usize)> {
    let bytes = dsn.as_bytes();
    let mut i = start;
    while i < bytes.len() && !bytes[i].is_ascii_whitespace() && bytes[i] != b'=' {
        i += 1;
    }
    if i == start {
        return None;
    }
    let key = dsn[start..i].to_string();
    i = skip_ascii_ws(bytes, i);
    if i >= bytes.len() || bytes[i] != b'=' {
        return None;
    }
    i = skip_ascii_ws(bytes, i + 1);
    let (value, end) = if i < bytes.len() && bytes[i] == b'\'' {
        read_kv_quoted(dsn, i + 1)?
    } else {
        read_kv_unquoted(dsn, i)?
    };
    Some(((key, value, dsn[start..end].to_string()), end))
}

/// Parses a libpq keyword=value DSN respecting single-quoted values and `\\` / `\'` escapes.
/// Returns `None` on malformed syntax (missing `=` or unterminated single quote).
fn parse_kv_dsn(dsn: &str) -> Option<Vec<(String, String, String)>> {
    let bytes = dsn.as_bytes();
    let mut i = 0usize;
    let mut out = Vec::new();
    while i < bytes.len() {
        i = skip_ascii_ws(bytes, i);
        if i >= bytes.len() {
            break;
        }
        let (pair, next) = parse_kv_pair(dsn, i)?;
        out.push(pair);
        i = next;
    }
    Some(out)
}

/// Returns the effective value for `key` in a URI or libpq keyword-value DSN.
/// Respects ASCII whitespace around `=`, single-quoted values with escapes, and last-wins repeated keys.
pub fn dsn_param(dsn: &str, key: &str) -> Option<String> {
    let dsn = dsn.trim();
    if is_uri_dsn(dsn) {
        let query = dsn.split_once('?')?.1;
        let mut found = None;
        for pair in query.split('&') {
            if let Some((k, v)) = pair.split_once('=')
                && k == key
                && !v.is_empty()
            {
                found = Some(v.to_string());
            }
        }
        return found;
    }

    let pairs = parse_kv_dsn(dsn)?;
    let mut found = None;
    for (k, v, _) in pairs {
        if k == key && !v.is_empty() {
            found = Some(v);
        }
    }
    found
}

/// Returns `true` only when every host and hostaddr in a parsed URI or keyword-value libpq DSN
/// is a loopback address (`127.0.0.1`, `localhost`, `::1`, or any loopback IP). Empty,
/// unparseable, remote, or mixed DSNs return `false`.
pub fn is_loopback_dsn(dsn: &str) -> bool {
    let trimmed = dsn.trim();
    if trimmed.is_empty() {
        return false;
    }
    if is_uri_dsn(trimmed) {
        // Reject trailing/empty host slots in multi-host URI authority (e.g. `127.0.0.1:5432,`).
        let rest = trimmed
            .strip_prefix("postgres://")
            .or_else(|| trimmed.strip_prefix("postgresql://"))
            .unwrap_or("");
        let authority = rest.split(['/', '?']).next().unwrap_or("");
        let hosts_part = authority
            .rsplit_once('@')
            .map(|(_, hp)| hp)
            .unwrap_or(authority);
        if !hosts_part.is_empty() && hosts_part.split(',').any(|h| h.trim().is_empty()) {
            return false;
        }
    } else if parse_kv_dsn(trimmed).is_none() {
        return false;
    }

    let normalized = normalize_pg_dsn_for_rustls(trimmed);
    let Ok(cfg) = PgConfig::from_str(&normalized) else {
        return false;
    };

    let hosts = cfg.get_hosts();
    let hostaddrs = cfg.get_hostaddrs();
    if hosts.is_empty() && hostaddrs.is_empty() {
        return false;
    }

    for host in hosts {
        match host {
            Host::Tcp(name) => {
                if !is_loopback_host(name) {
                    return false;
                }
            }
            #[cfg(unix)]
            Host::Unix(_) => return false,
        }
    }

    for addr in hostaddrs {
        if !addr.is_loopback() {
            return false;
        }
    }

    true
}

/// Returns `true` when the DSN requires TLS (any non-loopback host or explicit `sslmode=verify-full`/`require`/`verify-ca`).
pub fn dsn_requires_tls(dsn: &str) -> bool {
    !is_loopback_dsn(dsn)
        || matches!(
            dsn_param(dsn, "sslmode").as_deref(),
            Some("verify-full" | "require" | "verify-ca")
        )
}

pub(crate) fn normalize_pg_dsn_for_rustls(dsn: &str) -> String {
    if is_uri_dsn(dsn) {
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
        return if params.is_empty() {
            base.to_string()
        } else {
            format!("{base}?{}", params.join("&"))
        };
    }

    let Some(pairs) = parse_kv_dsn(dsn) else {
        return dsn.to_string();
    };
    let normalized: Vec<String> = pairs
        .into_iter()
        .filter_map(|(k, v, raw)| match k.as_str() {
            "sslrootcert" | "sslcert" | "sslkey" => None,
            "sslmode" if v == "verify-full" || v == "verify-ca" => {
                Some("sslmode=require".to_string())
            }
            _ => Some(raw),
        })
        .collect();
    normalized.join(" ")
}

/// Builds a pure-Rust `MakeRustlsConnect` configured for `sslmode=verify-full` and optional mTLS
/// client certificates (`sslrootcert`/`PGSSLROOTCERT`, `sslcert`/`PGSSLCERT`, `sslkey`/`PGSSLKEY`).
#[allow(deprecated)]
pub fn build_rustls_connector(dsn: &str) -> Result<MakeRustlsConnect, String> {
    let mut roots = RootCertStore::empty();
    let root_cert_path = dsn_param(dsn, "sslrootcert")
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

    let client_cert_path = dsn_param(dsn, "sslcert")
        .or_else(|| std::env::var("PGSSLCERT").ok().filter(|s| !s.is_empty()));
    let client_key_path = dsn_param(dsn, "sslkey")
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
    if !is_loopback_dsn(dsn) && dsn_param(dsn, "sslmode").as_deref() != Some("verify-full") {
        return Err(
            "non-loopback PostgreSQL DSN must enforce sslmode=verify-full (A2 / 0502 §4.2)"
                .to_string(),
        );
    }
    Ok(())
}

/// Connects to PostgreSQL 19 through `crates/strata`, using pure-Rust `rustls` (`sslmode=verify-full`
/// and optional mTLS) on non-loopback or TLS-enabled DSNs while permitting `NoTls` only on local
/// loopback (`127.0.0.1` / `localhost`) harnesses (`0502` §4.2, `0543` §4.1).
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
/// on non-loopback or TLS-enabled DSNs (`0543` §4.1).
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

    #[test]
    fn quote_aware_loopback_and_kv_mtls_normalization() {
        // hostaddr with remote IP must be rejected as non-loopback even if host=localhost is present.
        assert!(!is_loopback_dsn("hostaddr=10.0.0.5 dbname=app"));
        assert!(!is_loopback_dsn(
            "host=localhost hostaddr=10.0.0.5 dbname=app"
        ));
        assert!(is_loopback_dsn("hostaddr=127.0.0.1 dbname=app"));

        // Repeated host= keys: every host entry must be loopback.
        assert!(!is_loopback_dsn(
            "host=127.0.0.1 host=db.internal dbname=app"
        ));
        assert!(is_loopback_dsn("host=127.0.0.1 host=localhost dbname=app"));

        // Quoted password containing `host=localhost` or `sslmode=verify-full` must not spoof host/sslmode.
        assert!(!is_loopback_dsn(
            "host=db.internal password='x host=localhost y' dbname=app"
        ));
        assert!(
            check_dsn_tls(
                "host=db.internal password='x sslmode=verify-full y' dbname=app"
            )
            .is_err(),
            "quoted password containing sslmode=verify-full must not bypass TLS enforcement"
        );

        // Empty or unparseable DSNs fail closed as non-loopback.
        assert!(!is_loopback_dsn(""));
        assert!(!is_loopback_dsn("dbname=app"));
        assert!(!is_loopback_dsn("host='unterminated dbname=app"));

        // Keyword-value mTLS DSN normalization extracts and strips sslcert/sslkey/sslrootcert
        // and maps sslmode=verify-full -> sslmode=require while preserving quoted values.
        let kv_mtls = "host=db.internal dbname=app sslmode=verify-full sslrootcert='/path/with spaces/ca.pem' sslcert='/etc/certs/client.pem' sslkey='/etc/certs/client.key'";
        assert!(check_dsn_tls(kv_mtls).is_ok());
        assert!(dsn_requires_tls(kv_mtls));
        assert_eq!(
            dsn_param(kv_mtls, "sslrootcert").as_deref(),
            Some("/path/with spaces/ca.pem")
        );
        assert_eq!(
            dsn_param(kv_mtls, "sslcert").as_deref(),
            Some("/etc/certs/client.pem")
        );
        assert_eq!(
            dsn_param(kv_mtls, "sslkey").as_deref(),
            Some("/etc/certs/client.key")
        );
        let normalized = normalize_pg_dsn_for_rustls(kv_mtls);
        assert_eq!(normalized, "host=db.internal dbname=app sslmode=require");
        assert!(PgConfig::from_str(&normalized).is_ok());
        // Missing sslrootcert in kv DSN fails closed in build_rustls_connector.
        assert!(build_rustls_connector(kv_mtls).is_err());
    }
}
