#![forbid(unsafe_code)]

use crate::inspect::{
    EXIT_OK, EXIT_OPERATIONAL_ERROR, InspectOutput, OperatorError, OutputFormat, is_loopback_dsn,
    validate_operator_dsn_mtls, verify_post_connect_mtls,
};
use crate::{flag_value, has_flag, is_safe_ident};
use pgaaf_core_axioms::Sha256Digest;
use pgaaf_forma::FORMA_IR_VERSION;
use pgaaf_strata::{PgWire, connect_checked, tokio_postgres};
use serde::Serialize;
use std::collections::{BTreeMap, BTreeSet};
use std::env;
use std::fs::{self, OpenOptions};
use std::io::{Read, Write};
use std::path::{Path, PathBuf};
use std::time::Duration;
use uuid::Uuid;

const CONNECT_TIMEOUT: Duration = Duration::from_secs(15);

const REQUIRED_CORE_EXTENSIONS: &[&str] = &[
    "btree_gist",
    "plpgsql_check",
    "pg_stat_statements",
    "pg_trgm",
    "pgstattuple",
    "amcheck",
];

const RESERVED_DATABASES: &[&str] = &["template0", "template1"];

const RESERVED_MIGRATOR_ROLES: &[&str] = &[
    "pgaaf_gateway_role",
    "pgaaf_outbox_worker",
    "pgaaf_direct_operator",
    "pgaaf_migration_owner",
    "pgaaf_kernel_exec",
    "postgres",
];

const DEV_TENANT_ID: &str = "01940000-0000-7000-8000-000000000001";
const DEV_APP_INSTANCE_ID: &str = "01940000-0000-7000-8000-000000000002";
const DEV_PRINCIPAL_ID: &str = "01940000-0000-7000-8000-000000000003";

const HELP_DEV_BOOTSTRAP: &str = "\
dba-ops dev-bootstrap --admin-dsn DSN [OPTIONS]
  --target-db NAME          Target database name (default: pgaaf_dev).
  --sql-dir DIR             Path to sql/kernel directory (default: sql/kernel).
  --dev-migrator-role NAME  Non-superuser migrator login role (default: pgaaf_dev_migrator).
  --env-out FILE            Write generated dev DSNs and passwords with mode 0600 (never printed).
  --allow-remote-mtls       Allow non-loopback --admin-dsn only when sslmode=verify-full + client certs pass.
  --check-only              Verify PostgreSQL 19 version and Core extensions without modifying the database.
  --format json|table       Output format (default: json).";

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct DevBootstrapOptions {
    pub admin_dsn: String,
    pub target_db: String,
    pub sql_dir: PathBuf,
    pub dev_migrator_role: String,
    pub env_out: Option<PathBuf>,
    pub allow_remote_mtls: bool,
    pub check_only: bool,
    pub format: OutputFormat,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
struct DevBootstrapCheckReport {
    ok: bool,
    mode: &'static str,
    host: String,
    port: u16,
    is_loopback: bool,
    target_db: String,
    target_db_exists: bool,
    server_version: String,
    server_version_num: i32,
    pg_stat_statements_preloaded: bool,
    missing_extensions: Vec<String>,
    available_extensions: Vec<String>,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
struct DevBootstrapReport {
    ok: bool,
    mode: &'static str,
    host: String,
    port: u16,
    target_db: String,
    server_version: String,
    applied_bundles: Vec<String>,
    skipped_bundles: Vec<String>,
    roles_verified_non_superuser: Vec<String>,
    dev_migrator_role: String,
    operator_system_user_bound: bool,
    env_file_written: Option<String>,
    dev_tenant_id: &'static str,
    dev_app_instance_id: &'static str,
    next_steps: Vec<String>,
}

struct RolePasswords {
    gateway: String,
    worker: String,
    operator: String,
    dev_migrator: String,
}

struct ParsedDsn {
    host: String,
    port: u16,
    scheme: String,
    query: Option<String>,
}

fn parse_dsn_endpoint(dsn: &str) -> Result<ParsedDsn, OperatorError> {
    let (scheme, rest) = dsn
        .split_once("://")
        .ok_or_else(|| OperatorError::invalid_args("invalid --admin-dsn: missing scheme"))?;
    let (authority_and_path, query) = match rest.split_once('?') {
        Some((left, q)) => (left, Some(q.to_string())),
        None => (rest, None),
    };
    let authority = authority_and_path
        .split_once('/')
        .map(|(a, _)| a)
        .unwrap_or(authority_and_path);
    let host_port = authority
        .rsplit_once('@')
        .map(|(_, hp)| hp)
        .unwrap_or(authority);
    let (host, port) = parse_host_and_port(host_port)?;
    Ok(ParsedDsn {
        host,
        port,
        scheme: scheme.to_string(),
        query,
    })
}

fn parse_host_and_port(host_port: &str) -> Result<(String, u16), OperatorError> {
    if let Some(after_bracket) = host_port.strip_prefix('[') {
        let (addr, rest) = after_bracket
            .split_once(']')
            .ok_or_else(|| OperatorError::invalid_args("invalid IPv6 host in --admin-dsn"))?;
        let port = match rest.strip_prefix(':') {
            Some(p) => p
                .parse::<u16>()
                .map_err(|_| OperatorError::invalid_args("invalid port in --admin-dsn"))?,
            None => 5432,
        };
        return Ok((addr.to_string(), port));
    }
    match host_port.rsplit_once(':') {
        Some((h, p)) => {
            let port = p
                .parse::<u16>()
                .map_err(|_| OperatorError::invalid_args("invalid port in --admin-dsn"))?;
            Ok((h.to_string(), port))
        }
        None => Ok((host_port.to_string(), 5432)),
    }
}

fn validate_dsn_transport(dsn: &str, allow_remote_mtls: bool) -> Result<ParsedDsn, OperatorError> {
    let parsed = parse_dsn_endpoint(dsn)?;
    // Use pgaaf_strata::is_loopback_dsn (via inspect) so ?host= / ?hostaddr= cannot bypass loopback checks.
    if is_loopback_dsn(dsn) {
        return Ok(parsed);
    }
    if !allow_remote_mtls {
        return Err(OperatorError::invalid_args(format!(
            "refusing non-loopback host '{}' without --allow-remote-mtls (use Homebrew PG 19 on 127.0.0.1:5432 or Docker Compose on 127.0.0.1:55432)",
            parsed.host
        )));
    }
    validate_operator_dsn_mtls(dsn)?;
    Ok(parsed)
}

fn shell_single_quote(raw: &str) -> String {
    raw.replace('\'', "'\\''")
}

fn sanitize_query_params(query: Option<&str>, drop_keys: &[&str]) -> Option<String> {
    let raw = query?;
    let kept: Vec<&str> = raw
        .split('&')
        .filter(|pair| !pair.is_empty())
        .filter(|pair| {
            let key = pair
                .split_once('=')
                .map(|(k, _)| k)
                .unwrap_or(pair)
                .to_ascii_lowercase();
            !drop_keys.iter().any(|d| *d == key)
        })
        .collect();
    if kept.is_empty() {
        None
    } else {
        Some(kept.join("&"))
    }
}

fn format_dsn_for_role(ep: &ParsedDsn, role: &str, password: &str, db: &str) -> String {
    let host = if ep.host.contains(':') {
        format!("[{}]", ep.host)
    } else {
        ep.host.clone()
    };
    let encoded_pw = percent_encode_dsn_component(password);
    let q = sanitize_query_params(ep.query.as_deref(), &["dbname", "user", "password"])
        .map(|s| format!("?{s}"))
        .unwrap_or_default();
    format!(
        "{}://{role}:{encoded_pw}@{host}:{}/{db}{q}",
        ep.scheme, ep.port
    )
}

fn format_dsn_with_db(dsn: &str, db: &str) -> Result<String, OperatorError> {
    let (without_q, query) = match dsn.split_once('?') {
        Some((left, q)) => (left, Some(q)),
        None => (dsn, None),
    };
    let base = match without_q.find("://") {
        Some(sep) => {
            let authority_start = sep + 3;
            match without_q[authority_start..].find('/') {
                Some(rel_slash) => &without_q[..authority_start + rel_slash],
                None => without_q,
            }
        }
        None => {
            return Err(OperatorError::invalid_args(
                "invalid --admin-dsn: expected postgres:// or postgresql:// URI",
            ));
        }
    };
    let suffix = sanitize_query_params(query, &["dbname"])
        .map(|q| format!("?{q}"))
        .unwrap_or_default();
    Ok(format!("{base}/{db}{suffix}"))
}

fn percent_encode_dsn_component(raw: &str) -> String {
    let mut out = String::with_capacity(raw.len());
    for b in raw.bytes() {
        if b.is_ascii_alphanumeric() || matches!(b, b'-' | b'_' | b'.' | b'~') {
            out.push(b as char);
        } else {
            out.push_str(&format!("%{b:02X}"));
        }
    }
    out
}

pub fn parse_dev_bootstrap_args(args: &[String]) -> Result<Option<DevBootstrapOptions>, OperatorError> {
    if has_flag(args, "--help") || has_flag(args, "-h") {
        return Ok(None);
    }
    let admin_dsn = flag_value(args, "--admin-dsn")
        .filter(|s| !s.trim().is_empty())
        .ok_or_else(|| OperatorError::invalid_args("missing --admin-dsn"))?;
    let target_db = flag_value(args, "--target-db").unwrap_or_else(|| "pgaaf_dev".to_string());
    if !is_safe_ident(&target_db) || RESERVED_DATABASES.contains(&target_db.as_str()) {
        return Err(OperatorError::invalid_args(format!(
            "invalid --target-db '{target_db}'; use lowercase ASCII snake_case"
        )));
    }
    let dev_migrator_role =
        flag_value(args, "--dev-migrator-role").unwrap_or_else(|| "pgaaf_dev_migrator".to_string());
    if !is_safe_ident(&dev_migrator_role) {
        return Err(OperatorError::invalid_args(format!(
            "invalid --dev-migrator-role '{dev_migrator_role}'; use lowercase ASCII snake_case"
        )));
    }
    if RESERVED_MIGRATOR_ROLES.contains(&dev_migrator_role.as_str())
        || dev_migrator_role.starts_with("pg_")
    {
        return Err(OperatorError::invalid_args(format!(
            "refusing --dev-migrator-role '{dev_migrator_role}': collides with reserved runtime, kernel, or system role"
        )));
    }
    let sql_dir = PathBuf::from(flag_value(args, "--sql-dir").unwrap_or_else(|| "sql/kernel".to_string()));
    let format = crate::inspect::parse_format_with(args, OperatorError::invalid_args)?;
    Ok(Some(DevBootstrapOptions {
        admin_dsn,
        target_db,
        sql_dir,
        dev_migrator_role,
        env_out: flag_value(args, "--env-out").map(PathBuf::from),
        allow_remote_mtls: has_flag(args, "--allow-remote-mtls"),
        check_only: has_flag(args, "--check-only"),
        format,
    }))
}

fn read_os_entropy_hex(num_bytes: usize) -> Result<String, OperatorError> {
    let mut buf = vec![0u8; num_bytes];
    let mut fh = fs::File::open("/dev/urandom")
        .map_err(|e| OperatorError::query_failed(format!("open /dev/urandom failed: {e}")))?;
    fh.read_exact(&mut buf)
        .map_err(|e| OperatorError::query_failed(format!("read /dev/urandom failed: {e}")))?;
    let mut out = String::with_capacity(num_bytes * 2);
    for b in buf {
        out.push_str(&format!("{b:02x}"));
    }
    Ok(out)
}

fn load_existing_env_passwords(env_out: Option<&Path>) -> BTreeMap<String, String> {
    let mut map = BTreeMap::new();
    let Some(path) = env_out else {
        return map;
    };
    let Ok(raw) = fs::read_to_string(path) else {
        return map;
    };
    for line in raw.lines() {
        let trimmed = line.trim();
        if trimmed.is_empty() || trimmed.starts_with('#') {
            continue;
        }
        if let Some((k, v)) = trimmed.split_once('=') {
            let unquoted = v.trim().strip_prefix('\'').and_then(|s| s.strip_suffix('\'')).map(|s| s.replace("'\\''", "'")).unwrap_or_else(|| v.trim().trim_matches('"').to_string());
            if !unquoted.is_empty() {
                map.insert(k.trim().to_string(), unquoted);
            }
        }
    }
    map
}

fn resolve_password(
    env_key: &str,
    role_name: &str,
    role_exists: bool,
    existing: &BTreeMap<String, String>,
    allow_generate: bool,
) -> Result<String, OperatorError> {
    if let Ok(val) = env::var(env_key)
        && !val.is_empty()
    {
        return Ok(val);
    }
    if let Some(prev) = existing.get(env_key)
        && !prev.is_empty()
    {
        return Ok(prev.clone());
    }
    if role_exists {
        return Err(OperatorError::invalid_args(format!(
            "cluster role '{role_name}' already exists; refusing to generate a random password that would break existing logins. Set {env_key} or reuse the existing --env-out file"
        )));
    }
    if allow_generate {
        return read_os_entropy_hex(24);
    }
    Err(OperatorError::invalid_args(format!(
        "missing env var {env_key} (set it or pass --env-out FILE to generate dev passwords safely)"
    )))
}

fn resolve_role_passwords(
    env_out: Option<&Path>,
    existing_roles: &BTreeSet<String>,
    migrator_role: &str,
) -> Result<RolePasswords, OperatorError> {
    let allow_generate = env_out.is_some();
    let existing = load_existing_env_passwords(env_out);
    Ok(RolePasswords {
        gateway: resolve_password(
            "PGAAF_GATEWAY_PASSWORD",
            "pgaaf_gateway_role",
            existing_roles.contains("pgaaf_gateway_role"),
            &existing,
            allow_generate,
        )?,
        worker: resolve_password(
            "PGAAF_WORKER_PASSWORD",
            "pgaaf_outbox_worker",
            existing_roles.contains("pgaaf_outbox_worker"),
            &existing,
            allow_generate,
        )?,
        operator: resolve_password(
            "PGAAF_OPERATOR_PASSWORD",
            "pgaaf_direct_operator",
            existing_roles.contains("pgaaf_direct_operator"),
            &existing,
            allow_generate,
        )?,
        dev_migrator: resolve_password(
            "PGAAF_DEV_MIGRATOR_PASSWORD",
            migrator_role,
            existing_roles.contains(migrator_role),
            &existing,
            allow_generate,
        )?,
    })
}

fn write_env_file_secure(
    path: &Path,
    ep: &ParsedDsn,
    target_db: &str,
    migrator_role: &str,
    pw: &RolePasswords,
) -> Result<(), OperatorError> {
    if let Some(parent) = path.parent()
        && !parent.as_os_str().is_empty()
    {
        fs::create_dir_all(parent)
            .map_err(|e| OperatorError::query_failed(format!("create env dir failed: {e}")))?;
    }
    let primary_dsn = format_dsn_for_role(ep, "pgaaf_gateway_role", &pw.gateway, target_db);
    let worker_dsn = format_dsn_for_role(ep, "pgaaf_outbox_worker", &pw.worker, target_db);
    let operator_dsn = format_dsn_for_role(ep, "pgaaf_direct_operator", &pw.operator, target_db);
    let migration_dsn = format_dsn_for_role(ep, migrator_role, &pw.dev_migrator, target_db);
    let content = format!(
        "# Generated by dba-ops dev-bootstrap (mode 0600 — do not commit)\n\
         PGAAF_PRIMARY_DSN='{}'\n\
         PGAAF_WORKER_DSN='{}'\n\
         PGAAF_OPERATOR_DSN='{}'\n\
         PGAAF_MIGRATION_DSN='{}'\n\
         PGAAF_GATEWAY_PASSWORD='{}'\n\
         PGAAF_WORKER_PASSWORD='{}'\n\
         PGAAF_OPERATOR_PASSWORD='{}'\n\
         PGAAF_DEV_MIGRATOR_PASSWORD='{}'\n\
         PGAAF_DEV_TENANT_ID='{DEV_TENANT_ID}'\n\
         PGAAF_DEV_APP_INSTANCE_ID='{DEV_APP_INSTANCE_ID}'\n",
        shell_single_quote(&primary_dsn),
        shell_single_quote(&worker_dsn),
        shell_single_quote(&operator_dsn),
        shell_single_quote(&migration_dsn),
        shell_single_quote(&pw.gateway),
        shell_single_quote(&pw.worker),
        shell_single_quote(&pw.operator),
        shell_single_quote(&pw.dev_migrator),
    );
    let mut opts = OpenOptions::new();
    opts.write(true).create(true).truncate(true);
    #[cfg(unix)]
    {
        use std::os::unix::fs::OpenOptionsExt;
        opts.mode(0o600);
    }
    let mut file = opts
        .open(path)
        .map_err(|e| OperatorError::query_failed(format!("open {} failed: {e}", path.display())))?;
    #[cfg(unix)]
    {
        use std::os::unix::fs::PermissionsExt;
        file.set_permissions(fs::Permissions::from_mode(0o600))
            .map_err(|e| {
                OperatorError::query_failed(format!("chmod 0600 {} failed: {e}", path.display()))
            })?;
    }
    file.write_all(content.as_bytes())
        .map_err(|e| OperatorError::query_failed(format!("write {} failed: {e}", path.display())))?;
    file.sync_all()
        .map_err(|e| OperatorError::query_failed(format!("sync {} failed: {e}", path.display())))?;
    Ok(())
}

fn parse_bundle_metadata(sql: &str, file_name: &str) -> Result<(String, String), OperatorError> {
    let sha = sql
        .lines()
        .find_map(|l| l.strip_prefix("-- FORMA_IR_SHA256:"))
        .map(str::trim)
        .filter(|s| s.len() == 64 && s.bytes().all(|b| b.is_ascii_hexdigit()))
        .ok_or_else(|| {
            OperatorError::invalid_args(format!(
                "kernel SQL bundle {file_name} missing valid '-- FORMA_IR_SHA256:' header"
            ))
        })?
        .to_string();

    let schema = sql
        .lines()
        .find_map(|l| {
            let trimmed = l.trim();
            let rest = trimmed.strip_prefix("CREATE SCHEMA IF NOT EXISTS ")?;
            rest.split_whitespace().next().map(|s| s.trim_end_matches(';'))
        })
        .filter(|s| is_safe_ident(s))
        .ok_or_else(|| {
            OperatorError::invalid_args(format!(
                "kernel SQL bundle {file_name} missing CREATE SCHEMA IF NOT EXISTS <schema>"
            ))
        })?
        .to_string();

    Ok((schema, sha))
}

fn discover_app_bundles(sql_dir: &Path) -> Result<Vec<(String, PathBuf)>, OperatorError> {
    let mut entries = Vec::new();
    for entry in fs::read_dir(sql_dir).map_err(|e| {
        OperatorError::invalid_args(format!("read --sql-dir {}: {e}", sql_dir.display()))
    })? {
        let entry = entry.map_err(|e| OperatorError::query_failed(format!("dir entry: {e}")))?;
        let path = entry.path();
        if path.extension().and_then(|s| s.to_str()) != Some("sql") {
            continue;
        }
        let fname = entry.file_name().to_string_lossy().to_string();
        if fname == "01_roles_and_extensions.sql" || fname == "02_runtime_schema.sql" {
            continue;
        }
        entries.push((fname, path));
    }
    entries.sort_by(|a, b| a.0.cmp(&b.0));
    Ok(entries)
}

async fn inspect_pg19_preflight(
    admin: &tokio_postgres::Client,
    dsn: &str,
    ep: &ParsedDsn,
    target_db: &str,
) -> Result<DevBootstrapCheckReport, OperatorError> {
    let ver_row = admin
        .query_one(
            "SELECT current_setting('server_version'), current_setting('server_version_num')::int, current_setting('shared_preload_libraries')",
            &[],
        )
        .await
        .map_err(|e| OperatorError::query_failed(format!("query server_version failed: {e}")))?;
    let server_version: String = ver_row.get(0);
    let server_version_num: i32 = ver_row.get(1);
    let preload: String = ver_row.get(2);

    let ext_rows = admin
        .query("SELECT name FROM pg_catalog.pg_available_extensions", &[])
        .await
        .map_err(|e| OperatorError::query_failed(format!("query extensions failed: {e}")))?;
    let avail: BTreeSet<String> = ext_rows.into_iter().map(|r| r.get(0)).collect();
    let missing_extensions: Vec<String> = REQUIRED_CORE_EXTENSIONS
        .iter()
        .filter(|ext| !avail.contains(**ext))
        .map(|s| (*s).to_string())
        .collect();
    let available_extensions: Vec<String> = REQUIRED_CORE_EXTENSIONS
        .iter()
        .filter(|ext| avail.contains(**ext))
        .map(|s| (*s).to_string())
        .collect();

    let target_db_exists: bool = admin
        .query_one(
            "SELECT EXISTS (SELECT 1 FROM pg_catalog.pg_database WHERE datname = $1)",
            &[&target_db],
        )
        .await
        .map_err(|e| OperatorError::query_failed(format!("query pg_database failed: {e}")))?
        .get(0);

    let pg_stat_statements_preloaded = preload
        .split(',')
        .any(|p| p.trim() == "pg_stat_statements");

    Ok(DevBootstrapCheckReport {
        ok: server_version_num >= 190_000
            && missing_extensions.is_empty()
            && pg_stat_statements_preloaded,
        mode: "check-only",
        host: ep.host.clone(),
        port: ep.port,
        is_loopback: is_loopback_dsn(dsn),
        target_db: target_db.to_string(),
        target_db_exists,
        server_version,
        server_version_num,
        pg_stat_statements_preloaded,
        missing_extensions,
        available_extensions,
    })
}

fn require_pg19_preflight_ok(check: &DevBootstrapCheckReport) -> Result<(), OperatorError> {
    if check.server_version_num < 190_000 {
        return Err(OperatorError::invalid_args(format!(
            "PostgreSQL 19+ required (found {}). Install Homebrew postgresql@19 or run: docker compose -f infra/pg19-harness/docker-compose.yml up -d --wait",
            check.server_version
        )));
    }
    if !check.missing_extensions.is_empty() {
        return Err(OperatorError::invalid_args(format!(
            "missing required PostgreSQL 19 Core extensions: {}. Use infra/pg19-harness/docker-compose.yml or install postgresql-19-plpgsql-check",
            check.missing_extensions.join(", ")
        )));
    }
    if !check.pg_stat_statements_preloaded {
        return Err(OperatorError::invalid_args(
            "pg_stat_statements is not in shared_preload_libraries; add `shared_preload_libraries = 'pg_stat_statements'` to postgresql.conf and restart PostgreSQL 19",
        ));
    }
    Ok(())
}

async fn existing_cluster_roles(
    admin: &tokio_postgres::Client,
    migrator_role: &str,
) -> Result<BTreeSet<String>, OperatorError> {
    let names = vec![
        "pgaaf_gateway_role".to_string(),
        "pgaaf_outbox_worker".to_string(),
        "pgaaf_direct_operator".to_string(),
        migrator_role.to_string(),
    ];
    let rows = admin
        .query(
            "SELECT rolname FROM pg_catalog.pg_roles WHERE rolname = ANY($1)",
            &[&names],
        )
        .await
        .map_err(|e| OperatorError::query_failed(format!("query existing pg_roles failed: {e}")))?;
    Ok(rows.into_iter().map(|r| r.get(0)).collect())
}

async fn apply_kernel_and_bundles(
    target: &mut tokio_postgres::Client,
    sql_dir: &Path,
    pw: &RolePasswords,
) -> Result<(Vec<String>, Vec<String>), OperatorError> {
    target
        .execute(
            "SELECT pg_catalog.set_config('pgaaf.gateway_password', $1, false), \
                    pg_catalog.set_config('pgaaf.worker_password', $2, false), \
                    pg_catalog.set_config('pgaaf.operator_password', $3, false)",
            &[&pw.gateway, &pw.worker, &pw.operator],
        )
        .await
        .map_err(|e| OperatorError::query_failed(format!("set role password GUCs failed: {e}")))?;

    let s1 = fs::read_to_string(sql_dir.join("01_roles_and_extensions.sql"))
        .map_err(|e| OperatorError::invalid_args(format!("read 01_roles_and_extensions.sql: {e}")))?;
    target
        .batch_execute(&s1)
        .await
        .map_err(|e| OperatorError::query_failed(format!("apply 01_roles_and_extensions.sql: {e}")))?;

    let has_runtime: bool = target
        .query_one(
            "SELECT pg_catalog.to_regclass('runtime.schema_migrations') IS NOT NULL",
            &[],
        )
        .await
        .map_err(|e| OperatorError::query_failed(format!("check runtime.schema_migrations: {e}")))?
        .get(0);
    if !has_runtime {
        let s2 = fs::read_to_string(sql_dir.join("02_runtime_schema.sql"))
            .map_err(|e| OperatorError::invalid_args(format!("read 02_runtime_schema.sql: {e}")))?;
        target
            .batch_execute(&s2)
            .await
            .map_err(|e| OperatorError::query_failed(format!("apply 02_runtime_schema.sql: {e}")))?;
    }

    let mut applied = Vec::new();
    let mut skipped = Vec::new();
    for (fname, path) in discover_app_bundles(sql_dir)? {
        let sql = fs::read_to_string(&path)
            .map_err(|e| OperatorError::invalid_args(format!("read {fname}: {e}")))?;
        let (schema, sha_hex) = parse_bundle_metadata(&sql, &fname)?;
        let existing_sha_row = target
            .query_opt(
                "SELECT package_sha256 FROM runtime.schema_migrations WHERE schema_name = $1 ORDER BY migration_seq DESC LIMIT 1",
                &[&schema],
            )
            .await
            .map_err(|e| OperatorError::query_failed(format!("check migration {schema}: {e}")))?;
        if let Some(row) = existing_sha_row {
            let deployed_sha = row.get::<_, PgWire<Sha256Digest>>(0).0.to_hex();
            if deployed_sha != sha_hex {
                return Err(OperatorError::invalid_args(format!(
                    "bundle {fname} digest {sha_hex} differs from deployed schema '{schema}' digest {deployed_sha}; run dba-ops migrate upgrade instead"
                )));
            }
            skipped.push(fname);
            continue;
        }
        let sha_wire = PgWire(
            Sha256Digest::from_hex(&sha_hex)
                .map_err(|e| OperatorError::invalid_args(format!("invalid sha in {fname}: {e}")))?,
        );
        // Apply the bundle DDL and record its ledger row atomically so an interruption
        // cannot leave an installed schema without a matching runtime.schema_migrations row.
        let tx = target
            .transaction()
            .await
            .map_err(|e| OperatorError::query_failed(format!("begin tx for {fname}: {e}")))?;
        tx.batch_execute(&sql)
            .await
            .map_err(|e| OperatorError::query_failed(format!("apply {fname}: {e}")))?;
        tx.execute(
            "INSERT INTO runtime.schema_migrations (package_sha256, schema_name, forma_ir_ver, action) \
             VALUES ($1, $2, $3, 'apply'::runtime.migration_action)",
            &[&sha_wire, &schema, &FORMA_IR_VERSION],
        )
        .await
        .map_err(|e| OperatorError::query_failed(format!("record migration {schema}: {e}")))?;
        tx.commit()
            .await
            .map_err(|e| OperatorError::query_failed(format!("commit {fname}: {e}")))?;
        applied.push(fname);
    }
    Ok((applied, skipped))
}

async fn provision_dev_migrator_and_verify_roles(
    target: &tokio_postgres::Client,
    target_db: &str,
    migrator_role: &str,
    migrator_pw: &str,
) -> Result<Vec<String>, OperatorError> {
    let pw_esc = migrator_pw.replace('\'', "''");
    let role_exists: bool = target
        .query_one(
            "SELECT EXISTS (SELECT 1 FROM pg_catalog.pg_roles WHERE rolname = $1)",
            &[&migrator_role],
        )
        .await
        .map_err(|e| OperatorError::query_failed(format!("check migrator role: {e}")))?
        .get(0);
    let role_sql = if role_exists {
        format!(
            "ALTER ROLE {migrator_role} WITH LOGIN PASSWORD '{pw_esc}' NOSUPERUSER NOCREATEDB NOCREATEROLE INHERIT NOBYPASSRLS;"
        )
    } else {
        format!(
            "CREATE ROLE {migrator_role} LOGIN PASSWORD '{pw_esc}' NOSUPERUSER NOCREATEDB NOCREATEROLE INHERIT NOBYPASSRLS;"
        )
    };
    target
        .batch_execute(&format!(
            "{role_sql}\nGRANT pgaaf_migration_owner, pgaaf_kernel_exec TO {migrator_role};\nGRANT CREATE ON DATABASE {target_db} TO {migrator_role};"
        ))
        .await
        .map_err(|e| OperatorError::query_failed(format!("provision dev migrator failed: {e}")))?;

    let checked_roles = vec![
        "pgaaf_gateway_role".to_string(),
        "pgaaf_outbox_worker".to_string(),
        "pgaaf_direct_operator".to_string(),
        migrator_role.to_string(),
    ];
    let bad_rows = target
        .query(
            "SELECT rolname FROM pg_catalog.pg_roles WHERE rolname = ANY($1) AND (rolsuper OR rolbypassrls)",
            &[&checked_roles],
        )
        .await
        .map_err(|e| OperatorError::query_failed(format!("verify runtime roles failed: {e}")))?;
    if !bad_rows.is_empty() {
        let names: Vec<String> = bad_rows.into_iter().map(|r| r.get(0)).collect();
        return Err(OperatorError::query_failed(format!(
            "A2 violation: runtime roles carry superuser or bypassrls: {}",
            names.join(", ")
        )));
    }
    Ok(checked_roles)
}

async fn bind_operator_system_user(
    target: &tokio_postgres::Client,
    ep: &ParsedDsn,
    target_db: &str,
    operator_pw: &str,
) -> Result<bool, OperatorError> {
    let op_dsn = format_dsn_for_role(ep, "pgaaf_direct_operator", operator_pw, target_db);
    let op_client = connect_checked(&op_dsn)
        .await
        .map_err(OperatorError::connect_failed)?;
    let sys_user: Option<String> = op_client
        .query_one("SELECT SYSTEM_USER", &[])
        .await
        .map_err(|e| OperatorError::query_failed(format!("read SYSTEM_USER failed: {e}")))?
        .get(0);
    drop(op_client);

    let Some(sys_user_dn) = sys_user else {
        return Err(OperatorError::invalid_args(
            "pgaaf_direct_operator authenticated with SYSTEM_USER = NULL (likely `trust` auth in pg_hba.conf). Switch to `scram-sha-256` or mTLS `cert` auth so Atelier RLS bindings work.",
        ));
    };
    let tenant = Uuid::parse_str(DEV_TENANT_ID).expect("valid dev tenant uuid");
    let instance = Uuid::parse_str(DEV_APP_INSTANCE_ID).expect("valid dev instance uuid");
    let principal = Uuid::parse_str(DEV_PRINCIPAL_ID).expect("valid dev principal uuid");
    let grants = vec![
        "atelier_author".to_string(),
        "atelier_viewer".to_string(),
        "desk_operator".to_string(),
        "desk_viewer".to_string(),
    ];
    target
        .execute(
            "INSERT INTO runtime.principal_bindings (tenant_id, app_instance_id, principal_id, system_user_dn, role_grants) \
             VALUES ($1, $2, $3, $4, $5::text[]::runtime.no_null_ident_array) \
             ON CONFLICT (system_user_dn) DO UPDATE SET tenant_id = EXCLUDED.tenant_id, app_instance_id = EXCLUDED.app_instance_id, role_grants = EXCLUDED.role_grants",
            &[&tenant, &instance, &principal, &sys_user_dn, &grants],
        )
        .await
        .map_err(|e| OperatorError::query_failed(format!("seed principal_bindings failed: {e}")))?;
    Ok(true)
}

fn format_check_output(report: &DevBootstrapCheckReport, format: OutputFormat) -> InspectOutput {
    let exit_code = if report.ok {
        EXIT_OK
    } else {
        EXIT_OPERATIONAL_ERROR
    };
    let stdout = match format {
        OutputFormat::Json => serde_json::to_string_pretty(report).unwrap_or_default(),
        OutputFormat::Table => format!(
            "ok={} host={}:{} loopback={} pg={} target_db={} exists={} missing_extensions={}",
            report.ok,
            report.host,
            report.port,
            report.is_loopback,
            report.server_version,
            report.target_db,
            report.target_db_exists,
            if report.missing_extensions.is_empty() {
                "none".to_string()
            } else {
                report.missing_extensions.join(",")
            }
        ),
    };
    InspectOutput { stdout, exit_code }
}

fn format_apply_output(report: &DevBootstrapReport, format: OutputFormat) -> InspectOutput {
    let stdout = match format {
        OutputFormat::Json => serde_json::to_string_pretty(report).unwrap_or_default(),
        OutputFormat::Table => format!(
            "ok={} db={} pg={} applied={} skipped={} migrator={} env_out={}",
            report.ok,
            report.target_db,
            report.server_version,
            report.applied_bundles.len(),
            report.skipped_bundles.len(),
            report.dev_migrator_role,
            report.env_file_written.as_deref().unwrap_or("none")
        ),
    };
    InspectOutput {
        stdout,
        exit_code: EXIT_OK,
    }
}

pub async fn run_dev_bootstrap_command(args: &[String]) -> Result<InspectOutput, OperatorError> {
    let Some(opts) = parse_dev_bootstrap_args(args)? else {
        return Ok(InspectOutput {
            stdout: HELP_DEV_BOOTSTRAP.to_string(),
            exit_code: EXIT_OK,
        });
    };
    let ep = validate_dsn_transport(&opts.admin_dsn, opts.allow_remote_mtls)?;
    let admin = tokio::time::timeout(CONNECT_TIMEOUT, connect_checked(&opts.admin_dsn))
        .await
        .map_err(|_| OperatorError::connect_failed("timed out connecting to --admin-dsn after 15s"))?
        .map_err(|e| OperatorError::connect_failed(format!("{e}\nHint: start Homebrew postgresql@19 on 127.0.0.1:5432 or run `docker compose -f infra/pg19-harness/docker-compose.yml up -d --wait`.")))?;
    verify_post_connect_mtls(&opts.admin_dsn, &admin).await?;

    let preflight = tokio::time::timeout(
        CONNECT_TIMEOUT,
        inspect_pg19_preflight(&admin, &opts.admin_dsn, &ep, &opts.target_db),
    )
    .await
    .map_err(|_| OperatorError::query_failed("timed out running PG 19 preflight after 15s"))??;
    if opts.check_only {
        return Ok(format_check_output(&preflight, opts.format));
    }
    require_pg19_preflight_ok(&preflight)?;

    // Reject trust/identity-less admin sessions before creating databases or installing schemas.
    let admin_sys_user: Option<String> = admin
        .query_one("SELECT SYSTEM_USER", &[])
        .await
        .map_err(|e| OperatorError::query_failed(format!("read admin SYSTEM_USER failed: {e}")))?
        .get(0);
    if admin_sys_user.is_none() {
        return Err(OperatorError::invalid_args(
            "admin connection has SYSTEM_USER = NULL (likely `trust` auth in pg_hba.conf). Configure `scram-sha-256` or mTLS `cert` auth before running dev-bootstrap.",
        ));
    }

    let target_dsn = format_dsn_with_db(&opts.admin_dsn, &opts.target_db)?;
    let existing_roles = existing_cluster_roles(&admin, &opts.dev_migrator_role).await?;
    let pw = resolve_role_passwords(opts.env_out.as_deref(), &existing_roles, &opts.dev_migrator_role)?;
    // Persist generated credentials (mode 0600, fsync'd) before any DB/role mutations so
    // an unwritable --env-out fails cleanly and a later bootstrap failure remains recoverable.
    let env_file_written = if let Some(path) = &opts.env_out {
        write_env_file_secure(path, &ep, &opts.target_db, &opts.dev_migrator_role, &pw)?;
        Some(path.display().to_string())
    } else {
        None
    };

    if !preflight.target_db_exists {
        admin
            .batch_execute(&format!("CREATE DATABASE {};", opts.target_db))
            .await
            .map_err(|e| OperatorError::query_failed(format!("create database failed: {e}")))?;
    }
    drop(admin);

    let mut target = connect_checked(&target_dsn)
        .await
        .map_err(OperatorError::connect_failed)?;
    let (applied_bundles, skipped_bundles) =
        apply_kernel_and_bundles(&mut target, &opts.sql_dir, &pw).await?;
    let roles_verified_non_superuser = provision_dev_migrator_and_verify_roles(
        &target,
        &opts.target_db,
        &opts.dev_migrator_role,
        &pw.dev_migrator,
    )
    .await?;
    let operator_system_user_bound =
        bind_operator_system_user(&target, &ep, &opts.target_db, &pw.operator).await?;
    drop(target);

    let report = DevBootstrapReport {
        ok: true,
        mode: "bootstrap",
        host: ep.host,
        port: ep.port,
        target_db: opts.target_db,
        server_version: preflight.server_version,
        applied_bundles,
        skipped_bundles,
        roles_verified_non_superuser,
        dev_migrator_role: opts.dev_migrator_role,
        operator_system_user_bound,
        env_file_written,
        dev_tenant_id: DEV_TENANT_ID,
        dev_app_instance_id: DEV_APP_INSTANCE_ID,
        next_steps: vec![
            "pgaaf init my_app --template temporal --out-dir /tmp/pgaaf-apps".to_string(),
            "forma build --manifest /tmp/pgaaf-apps/my_app/forma.toml --out /tmp/pgaaf-dist --rust-out /tmp/pgaaf-gen/mod.rs".to_string(),
            "dba-ops migrate apply-atelier --dsn \"$PGAAF_MIGRATION_DSN\" --atelier-dsn \"$PGAAF_OPERATOR_DSN\" --project <UUID> --channel stable".to_string(),
        ],
    };
    Ok(format_apply_output(&report, opts.format))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn rejects_remote_dsn_without_mtls_and_accepts_loopback() {
        assert!(validate_dsn_transport("postgres://postgres@127.0.0.1:5432/postgres", false).is_ok());
        assert!(validate_dsn_transport("postgres://postgres@localhost:55432/postgres", false).is_ok());
        assert!(validate_dsn_transport("postgres://postgres@[::1]:5432/postgres", false).is_ok());
        assert!(
            validate_dsn_transport("postgres://postgres@db.example.com:5432/postgres", false).is_err()
        );
        assert!(
            validate_dsn_transport("postgres://postgres@db.example.com:5432/postgres", true).is_err()
        );
        // Query-param host/hostaddr override must NOT bypass loopback check.
        assert!(
            validate_dsn_transport(
                "postgres://postgres@127.0.0.1:5432/postgres?host=remote.example.com",
                false
            )
            .is_err()
        );
        assert!(
            validate_dsn_transport(
                "postgres://postgres@127.0.0.1:5432/postgres?hostaddr=203.0.113.10",
                false
            )
            .is_err()
        );
    }

    #[test]
    fn rejects_unsafe_db_and_role_names() {
        let bad_db = vec![
            "--admin-dsn".to_string(),
            "postgres://postgres@127.0.0.1:5432/postgres".to_string(),
            "--target-db".to_string(),
            "template1".to_string(),
        ];
        assert!(parse_dev_bootstrap_args(&bad_db).is_err());

        for bad in [
            "bad-role;drop",
            "pgaaf_gateway_role",
            "pgaaf_migration_owner",
            "pgaaf_kernel_exec",
            "pgaaf_direct_operator",
            "postgres",
            "pg_monitor",
        ] {
            let bad_role = vec![
                "--admin-dsn".to_string(),
                "postgres://postgres@127.0.0.1:5432/postgres".to_string(),
                "--dev-migrator-role".to_string(),
                bad.to_string(),
            ];
            assert!(
                parse_dev_bootstrap_args(&bad_role).is_err(),
                "expected --dev-migrator-role {bad} to fail"
            );
        }
    }

    #[test]
    fn strips_dbname_user_password_query_overrides() {
        let retargeted = format_dsn_with_db(
            "postgres://postgres@127.0.0.1:5432/postgres?dbname=postgres&sslmode=disable",
            "pgaaf_dev",
        )
        .expect("retarget");
        assert_eq!(
            retargeted,
            "postgres://postgres@127.0.0.1:5432/pgaaf_dev?sslmode=disable"
        );

        let ep = parse_dsn_endpoint(
            "postgres://postgres@127.0.0.1:5432/postgres?dbname=postgres&user=postgres&password=adminpw&sslmode=prefer",
        )
        .expect("ep");
        let role_dsn = format_dsn_for_role(&ep, "pgaaf_gateway_role", "gw_pw", "pgaaf_dev");
        assert_eq!(
            role_dsn,
            "postgres://pgaaf_gateway_role:gw_pw@127.0.0.1:5432/pgaaf_dev?sslmode=prefer"
        );
    }

    #[test]
    fn preserves_dsn_authority_when_db_path_is_absent_or_empty() {
        assert_eq!(
            format_dsn_with_db("postgres://postgres:password@127.0.0.1:5432", "pgaaf_dev")
                .expect("no path"),
            "postgres://postgres:password@127.0.0.1:5432/pgaaf_dev"
        );
        assert_eq!(
            format_dsn_with_db("postgres://postgres:password@127.0.0.1:5432/", "pgaaf_dev")
                .expect("trailing slash"),
            "postgres://postgres:password@127.0.0.1:5432/pgaaf_dev"
        );
        assert_eq!(
            format_dsn_with_db(
                "postgres://postgres:password@[::1]:5432?dbname=old&sslmode=disable",
                "pgaaf_dev"
            )
            .expect("ipv6 query without path"),
            "postgres://postgres:password@[::1]:5432/pgaaf_dev?sslmode=disable"
        );
        assert!(format_dsn_with_db("host=127.0.0.1 user=postgres", "pgaaf_dev").is_err());
    }

    #[test]
    fn refuses_random_password_for_existing_cluster_role() {
        let empty = BTreeMap::new();
        let err = resolve_password("PGAAF_DEV_NONEXISTENT_KEY", "pgaaf_gateway_role", true, &empty, true);
        assert!(err.is_err(), "existing role without password must fail closed");
    }

    #[test]
    fn parses_sql_bundle_header_metadata() {
        let sha = "a".repeat(64);
        let sql = format!(
            "-- @generated\n-- FORMA_IR_SHA256: {sha}\nCREATE SCHEMA IF NOT EXISTS sample_app AUTHORIZATION pgaaf_migration_owner;\n"
        );
        let (schema, parsed_sha) = parse_bundle_metadata(&sql, "03_sample.sql").expect("parse ok");
        assert_eq!(schema, "sample_app");
        assert_eq!(parsed_sha, sha);
    }

    #[test]
    fn writes_env_file_with_0600_mode() {
        let nanos = std::time::SystemTime::now()
            .duration_since(std::time::UNIX_EPOCH)
            .unwrap()
            .as_nanos();
        let path = std::env::temp_dir().join(format!("pgaaf-dev-bootstrap-env-{nanos}.env"));
        let ep = parse_dsn_endpoint("postgres://postgres@127.0.0.1:55432/postgres").expect("ep");
        let pw = RolePasswords {
            gateway: "gw_secret".to_string(),
            worker: "wk_secret".to_string(),
            operator: "op_secret".to_string(),
            dev_migrator: "mg_secret".to_string(),
        };
        write_env_file_secure(&path, &ep, "pgaaf_dev", "pgaaf_dev_migrator", &pw)
            .expect("write env");
        #[cfg(unix)]
        {
            use std::os::unix::fs::PermissionsExt;
            let mode = fs::metadata(&path).expect("stat").permissions().mode() & 0o777;
            assert_eq!(mode, 0o600);
        }
        let body = fs::read_to_string(&path).expect("read");
        assert!(body.contains("PGAAF_MIGRATION_DSN="));
        assert!(body.contains("PGAAF_OPERATOR_DSN="));
        let _ = fs::remove_file(&path);
    }
}
