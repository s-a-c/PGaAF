#![forbid(unsafe_code)]

use crate::inspect::{
    EXIT_OK, EXIT_OPERATIONAL_ERROR, InspectOutput, OperatorError, OutputFormat, SessionTimeouts,
    apply_operator_session_timeouts, parse_format_with, parse_timeouts_with, render_ascii_table,
    validate_operator_dsn_mtls, verify_post_connect_mtls,
};
use crate::partition::{MIGRATION_OWNER_ROLE, err_migration_role_required};
use crate::rotate_kek::{
    HELP_TENANT_ROTATE_KEK, TenantRotateKekOptions, execute_rotate_kek, parse_rotate_kek_args,
};
use crate::{flag_value, has_flag};
use pgaaf_core_axioms::Uuid;
use pgaaf_forma::sha256_hex;
use pgaaf_strata::connect_checked;
use serde::Serialize;

const EMPTY_SHA256_HEX: &str = "e3b0c44298fc1c149afbf4c8996fb92427ae41e4649b934ca495991b7852b855";

pub const ERR_TENANT_OFFBOARD_CONFIRM_REQUIRED: &str = "ERR_TENANT_OFFBOARD_CONFIRM_REQUIRED";
pub const ERR_TENANT_ALREADY_OFFBOARDED: &str = "ERR_TENANT_ALREADY_OFFBOARDED";
pub const ERR_TENANT_PLAINTEXT_FACTS_PRESENT: &str = "ERR_TENANT_PLAINTEXT_FACTS_PRESENT";
pub const ERR_TENANT_INVALID_ARGS: &str = "ERR_TENANT_INVALID_ARGS";
pub const ERR_TENANT_OFFBOARD_FAILED: &str = "ERR_TENANT_OFFBOARD_FAILED";

pub const HELP_TENANT_OVERVIEW: &str = "\
dba-ops tenant <offboard|rotate-kek> --dsn DSN [OPTIONS]
  offboard    Revoke tenant principals, destroy wrapped DEKs, scrub mutable heads, and emit an OffboardingCertificate.
  rotate-kek  Re-wrap active tenant DEKs in runtime.tenant_keys from V_OLD to V_NEW as pgaaf_direct_operator over verified mTLS without modifying A3 Fact Ledgers.";

pub const HELP_TENANT_OFFBOARD: &str = "\
dba-ops tenant offboard --dsn DSN --tenant-id UUID --confirm-shred [--lock-timeout MS] [--statement-timeout MS] [--format json|table]
Revoke tenant principals, destroy wrapped DEKs, scrub mutable heads, and emit an OffboardingCertificate.";

pub fn err_tenant_offboard_confirm_required() -> OperatorError {
    OperatorError {
        code: ERR_TENANT_OFFBOARD_CONFIRM_REQUIRED,
        message: "Tenant offboarding destroys encryption keys permanently. Pass --confirm-shred to proceed."
            .to_string(),
        exit_code: EXIT_OPERATIONAL_ERROR,
    }
}

pub fn err_tenant_already_offboarded(tenant_id: Uuid) -> OperatorError {
    OperatorError {
        code: ERR_TENANT_ALREADY_OFFBOARDED,
        message: format!(
            "Tenant '{tenant_id}' is already offboarded. Inspect runtime.tenant_offboarding_receipt for proof."
        ),
        exit_code: EXIT_OPERATIONAL_ERROR,
    }
}

pub fn err_tenant_plaintext_facts_present(tenant_id: Uuid, count: i64) -> OperatorError {
    OperatorError {
        code: ERR_TENANT_PLAINTEXT_FACTS_PRESENT,
        message: format!(
            "Cannot certify cryptographic shredding for tenant '{tenant_id}': {count} historical fact row(s) contain unencrypted PII or lack a tenant encryption key."
        ),
        exit_code: EXIT_OPERATIONAL_ERROR,
    }
}

fn err_invalid_args(message: impl Into<String>) -> OperatorError {
    OperatorError {
        code: ERR_TENANT_INVALID_ARGS,
        message: message.into(),
        exit_code: EXIT_OPERATIONAL_ERROR,
    }
}

fn err_offboard_failed(message: impl Into<String>) -> OperatorError {
    OperatorError {
        code: ERR_TENANT_OFFBOARD_FAILED,
        message: message.into(),
        exit_code: EXIT_OPERATIONAL_ERROR,
    }
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct TenantOffboardOptions {
    pub dsn: String,
    pub tenant_id: Uuid,
    pub confirm_shred: bool,
    pub timeouts: SessionTimeouts,
    pub format: OutputFormat,
}

#[derive(Debug, Clone)]
pub enum TenantCommand {
    Help(&'static str),
    Offboard(TenantOffboardOptions),
    RotateKek(TenantRotateKekOptions),
}

/// Machine-readable JSON proof emitted by `dba-ops tenant offboard` (`ADR-067`).
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
pub struct OffboardingCertificate {
    pub command: String,
    pub ok: bool,
    pub receipt_id: Uuid,
    pub tenant_id: Uuid,
    pub shredded_kid: Uuid,
    pub key_digest_before: String,
    pub fact_rows_retained: i64,
    pub heads_scrubbed: i64,
    pub outbox_rows_scrubbed: i64,
    pub shred_proof_sha256: String,
    pub operator_principal: String,
    pub shredded_at: String,
}

pub fn compute_shred_proof_sha256(
    tenant_id: Uuid,
    shredded_kid: Uuid,
    key_digest_before: &str,
    fact_rows_retained: i64,
    heads_scrubbed: i64,
) -> String {
    let input = format!(
        "{tenant_id}:{shredded_kid}:{key_digest_before}:{fact_rows_retained}:{heads_scrubbed}"
    );
    sha256_hex(input.as_bytes())
}

pub fn parse_tenant_args(args: &[String]) -> Result<TenantCommand, OperatorError> {
    if args.is_empty() || matches!(args[0].as_str(), "--help" | "-h" | "help") {
        return Ok(TenantCommand::Help(HELP_TENANT_OVERVIEW));
    }

    let sub = args[0].as_str();
    let rest = &args[1..];
    if rest.iter().any(|a| a == "--help" || a == "-h") {
        return match sub {
            "offboard" => Ok(TenantCommand::Help(HELP_TENANT_OFFBOARD)),
            "rotate-kek" => Ok(TenantCommand::Help(HELP_TENANT_ROTATE_KEK)),
            _ => Ok(TenantCommand::Help(HELP_TENANT_OVERVIEW)),
        };
    }

    if sub == "rotate-kek" {
        return parse_rotate_kek_args(rest).map(TenantCommand::RotateKek);
    }

    if sub != "offboard" {
        return Err(err_invalid_args(format!(
            "Unknown tenant subcommand '{sub}'. Expected offboard or rotate-kek."
        )));
    }

    let dsn = flag_value(rest, "--dsn")
        .filter(|s| !s.trim().is_empty())
        .ok_or_else(|| err_invalid_args("Missing required --dsn argument."))?;
    let tenant_raw = flag_value(rest, "--tenant-id")
        .filter(|s| !s.trim().is_empty())
        .ok_or_else(|| err_invalid_args("Missing required --tenant-id UUID argument."))?;
    let tenant_id = Uuid::parse_str(&tenant_raw).map_err(|e| {
        err_invalid_args(format!("Invalid --tenant-id UUID '{tenant_raw}': {e}"))
    })?;
    let confirm_shred = has_flag(rest, "--confirm-shred");
    if !confirm_shred {
        return Err(err_tenant_offboard_confirm_required());
    }

    let timeouts = parse_timeouts_with(rest, err_invalid_args)?;
    let format = parse_format_with(rest, err_invalid_args)?;

    Ok(TenantCommand::Offboard(TenantOffboardOptions {
        dsn,
        tenant_id,
        confirm_shred,
        timeouts,
        format,
    }))
}

async fn table_exists(
    tx: &pgaaf_strata::tokio_postgres::Transaction<'_>,
    qualified: &str,
) -> Result<bool, OperatorError> {
    let row = tx
        .query_one("SELECT pg_catalog.to_regclass($1) IS NOT NULL", &[&qualified])
        .await
        .map_err(|e| err_offboard_failed(format!("check table '{qualified}' failed: {e}")))?;
    Ok(row.get::<_, bool>(0))
}

async fn execute_offboard(opts: &TenantOffboardOptions) -> Result<InspectOutput, OperatorError> {
    if !opts.confirm_shred {
        return Err(err_tenant_offboard_confirm_required());
    }
    validate_operator_dsn_mtls(&opts.dsn)?;
    let mut client = connect_checked(&opts.dsn)
        .await
        .map_err(err_offboard_failed)?;
    verify_post_connect_mtls(&opts.dsn, &client).await?;
    apply_operator_session_timeouts(&client, opts.timeouts).await?;

    let operator_principal: String = client
        .query_one("SELECT COALESCE(NULLIF(SYSTEM_USER, ''), current_user)", &[])
        .await
        .map_err(|e| err_offboard_failed(format!("query operator principal failed: {e}")))?
        .get(0);

    let tx = client
        .transaction()
        .await
        .map_err(|e| err_offboard_failed(format!("begin offboard transaction failed: {e}")))?;

    if let Err(e) = tx
        .batch_execute(&format!("SET LOCAL ROLE {MIGRATION_OWNER_ROLE};"))
        .await
    {
        if e.code().map(|c| c.code()) == Some("42501") {
            return Err(err_migration_role_required());
        }
        return Err(err_offboard_failed(format!(
            "SET LOCAL ROLE {MIGRATION_OWNER_ROLE} failed: {e}"
        )));
    }

    // Serialize offboarding against in-flight tenant writes and key creation (shared lock on
    // write paths, exclusive lock here) so no uncommitted write can land after head scrubbing.
    tx.execute(
        "SELECT pg_catalog.pg_advisory_xact_lock( \
             pg_catalog.hashtextextended('pgaaf:tenant_lifecycle:' || $1::uuid::text, 0) \
         )",
        &[&opts.tenant_id],
    )
    .await
    .map_err(|e| err_offboard_failed(format!("acquire tenant lifecycle lock failed: {e}")))?;

    // Fail closed if tenant is already offboarded
    let already_receipt: bool = tx
        .query_one(
            "SELECT EXISTS (SELECT 1 FROM runtime.tenant_offboarding_receipt WHERE tenant_id = $1)",
            &[&opts.tenant_id],
        )
        .await
        .map_err(|e| err_offboard_failed(format!("check offboarding receipt failed: {e}")))?
        .get(0);
    if already_receipt {
        return Err(err_tenant_already_offboarded(opts.tenant_id));
    }

    let already_state: Option<String> = tx
        .query_opt(
            "SELECT lifecycle_state FROM runtime.tenant_entitlements WHERE tenant_id = $1 FOR UPDATE",
            &[&opts.tenant_id],
        )
        .await
        .map_err(|e| err_offboard_failed(format!("lock tenant_entitlements failed: {e}")))?
        .map(|r| r.get(0));
    if already_state.as_deref() == Some("offboarded") {
        return Err(err_tenant_already_offboarded(opts.tenant_id));
    }

    // Verify historical A3 Fact Ledger rows before certifying cryptographic shredding:
    // fail closed if any retained fact row contains plaintext PII without v1 AEAD envelopes.
    // Note: `atelier.register_revision` stores TOML in `atelier.model_revision` (scrubbed above),
    // not in `atelier.model_project_fact`. Checking `manifest_toml`/`models_toml` here guards against
    // future schema changes that append revision payloads into the ledger.
    let fact_pii_checks: &[(&str, &[&str])] = &[
        ("desk.work_item_fact", &["title", "assignee"]),
        (
            "atelier.model_project_fact",
            &["slug", "title", "manifest_toml", "models_toml"],
        ),
        ("b3zl.bead_fact", &["label", "owner"]),
    ];

    let mut fact_rows_retained: i64 = 0;
    let mut plaintext_fact_rows: i64 = 0;
    for (fact_tbl, pii_keys) in fact_pii_checks {
        if table_exists(&tx, fact_tbl).await? {
            let cnt: i64 = tx
                .query_one(
                    &format!("SELECT pg_catalog.count(*) FROM {fact_tbl} WHERE tenant_id = $1"),
                    &[&opts.tenant_id],
                )
                .await
                .map_err(|e| {
                    err_offboard_failed(format!("count retained facts in '{fact_tbl}' failed: {e}"))
                })?
                .get(0);
            fact_rows_retained += cnt;

            let keys_vec: Vec<&str> = pii_keys.to_vec();
            let plain_cnt: i64 = tx
                .query_one(
                    &format!(
                        "SELECT pg_catalog.count(*) \
                           FROM {fact_tbl} \
                          WHERE tenant_id = $1 \
                            AND EXISTS ( \
                                  SELECT 1 \
                                    FROM pg_catalog.unnest($2::text[]) AS k(key_name) \
                                   WHERE (payload::jsonb) ? k.key_name \
                                     AND NOT ( \
                                         pg_catalog.jsonb_typeof((payload::jsonb) -> k.key_name) = 'object' \
                                         AND ((payload::jsonb) -> k.key_name) ->> '_enc' = 'v1' \
                                         AND ((payload::jsonb) -> k.key_name) ? 'kid' \
                                         AND ((payload::jsonb) -> k.key_name) ? 'nonce' \
                                         AND ((payload::jsonb) -> k.key_name) ? 'ct' \
                                     ) \
                                )"
                    ),
                    &[&opts.tenant_id, &keys_vec],
                )
                .await
                .map_err(|e| {
                    err_offboard_failed(format!(
                        "verify encrypted fact envelopes in '{fact_tbl}' failed: {e}"
                    ))
                })?
                .get(0);
            plaintext_fact_rows += plain_cnt;
        }
    }
    if plaintext_fact_rows > 0 {
        return Err(err_tenant_plaintext_facts_present(
            opts.tenant_id,
            plaintext_fact_rows,
        ));
    }

    // Step 1: Revoke principals (bumping policy_epoch to fire LISTEN pgaaf_policy_epoch) and
    // mark tenant + app_instances offboarded (enforcing P0016 / 410 Gone).
    tx.execute(
        "UPDATE runtime.principal_bindings \
            SET role_grants = '{}'::text[], \
                policy_epoch = policy_epoch + 1, \
                updated_at = pg_catalog.clock_timestamp() \
          WHERE tenant_id = $1",
        &[&opts.tenant_id],
    )
    .await
    .map_err(|e| err_offboard_failed(format!("revoke principal_bindings failed: {e}")))?;

    tx.execute(
        "INSERT INTO runtime.tenant_entitlements ( \
            tenant_id, subscription_tier, max_app_instances, max_entities_per_instance, \
            lifecycle_state, updated_at \
         ) VALUES ( \
            $1, 'starter'::runtime.subscription_tier, 1, 1, 'offboarded', pg_catalog.clock_timestamp() \
         ) \
         ON CONFLICT (tenant_id) DO UPDATE \
            SET lifecycle_state = 'offboarded', \
                updated_at = pg_catalog.clock_timestamp()",
        &[&opts.tenant_id],
    )
    .await
    .map_err(|e| err_offboard_failed(format!("mark tenant_entitlements offboarded failed: {e}")))?;

    tx.execute(
        "UPDATE runtime.app_instances \
            SET status = 'offboarded'::runtime.instance_status \
          WHERE tenant_id = $1",
        &[&opts.tenant_id],
    )
    .await
    .map_err(|e| err_offboard_failed(format!("mark app_instances offboarded failed: {e}")))?;

    // Step 2: Zero wrapped DEK bytes in runtime.tenant_keys and mark key_state = 'shredded'.
    let key_row = tx
        .query_opt(
            "SELECT kid, key_digest_sha256 \
               FROM runtime.tenant_keys \
              WHERE tenant_id = $1 \
              ORDER BY (key_state = 'active') DESC, updated_at DESC \
              LIMIT 1 \
              FOR UPDATE",
            &[&opts.tenant_id],
        )
        .await
        .map_err(|e| err_offboard_failed(format!("lock runtime.tenant_keys failed: {e}")))?;

    let (shredded_kid, key_digest_before) = match key_row {
        Some(row) => {
            let kid: Uuid = row.get(0);
            let digest: String = row.get(1);
            tx.execute(
                "UPDATE runtime.tenant_keys \
                    SET wrapped_dek = ''::bytea, \
                        key_state = 'shredded', \
                        updated_at = pg_catalog.clock_timestamp() \
                  WHERE tenant_id = $1",
                &[&opts.tenant_id],
            )
            .await
            .map_err(|e| err_offboard_failed(format!("shred runtime.tenant_keys failed: {e}")))?;
            (kid, digest)
        }
        None => {
            if fact_rows_retained > 0 {
                return Err(err_tenant_plaintext_facts_present(
                    opts.tenant_id,
                    fact_rows_retained,
                ));
            }
            let kid = Uuid::now_v7();
            let digest = EMPTY_SHA256_HEX.to_string();
            tx.execute(
                "INSERT INTO runtime.tenant_keys ( \
                    tenant_id, kid, kek_version, wrapped_dek, key_digest_sha256, key_state, updated_at \
                 ) VALUES ( \
                    $1, $2, 1, ''::bytea, $3, 'shredded', pg_catalog.clock_timestamp() \
                 )",
                &[&opts.tenant_id, &kid, &digest],
            )
            .await
            .map_err(|e| {
                err_offboard_failed(format!("insert shredded tombstone tenant_key failed: {e}"))
            })?;
            (kid, digest)
        }
    };

    // Step 3: Scrub mutable PII head columns in place across desk, atelier, and b3zl while
    // leaving 100% of immutable A3 Fact Ledger rows untouched.
    let mut heads_scrubbed: i64 = 0;

    let head_scrubs: &[(&str, &str)] = &[
        (
            "desk.work_item",
            "UPDATE desk.work_item SET title = '[SHREDDED]' WHERE tenant_id = $1",
        ),
        (
            "desk.work_item_assignment",
            "UPDATE desk.work_item_assignment SET assignee = '[SHREDDED]' WHERE tenant_id = $1",
        ),
        (
            "desk.resource_reservation",
            "UPDATE desk.resource_reservation SET holder = '[SHREDDED]' WHERE tenant_id = $1",
        ),
        (
            "atelier.model_project",
            "UPDATE atelier.model_project \
                SET title = '[SHREDDED]', \
                    slug = 'shredded_' || pg_catalog.left(pg_catalog.replace(public_id::text, '-', ''), 12) \
              WHERE tenant_id = $1",
        ),
        (
            "atelier.model_revision",
            "UPDATE atelier.model_revision \
                SET manifest_toml = '[SHREDDED]', models_toml = '[SHREDDED]' \
              WHERE tenant_id = $1",
        ),
        (
            "b3zl.bead",
            "UPDATE b3zl.bead SET label = '[SHREDDED]' WHERE tenant_id = $1",
        ),
        (
            "b3zl.bead_ownership",
            "UPDATE b3zl.bead_ownership SET owner = '[SHREDDED]' WHERE tenant_id = $1",
        ),
        (
            "seam_spatial.geo_asset",
            "DELETE FROM seam_spatial.geo_asset WHERE tenant_id = $1",
        ),
    ];

    for (tbl, sql) in head_scrubs {
        if table_exists(&tx, tbl).await? {
            let count = tx
                .execute(*sql, &[&opts.tenant_id])
                .await
                .map_err(|e| err_offboard_failed(format!("scrub mutable head '{tbl}' failed: {e}")))?;
            heads_scrubbed += count as i64;
        }
    }

    let outbox_rows_scrubbed = tx
        .execute(
            "UPDATE runtime.outbox \
                SET payload_json = '{\"shredded\":true}'::jsonb::runtime.no_null_jsonb_object, \
                    last_error = '[SHREDDED]', \
                    status = CASE \
                        WHEN status IN ('pending', 'in_flight') THEN 'dead_letter'::runtime.outbox_status \
                        ELSE status \
                    END \
              WHERE tenant_id = $1",
            &[&opts.tenant_id],
        )
        .await
        .map_err(|e| err_offboard_failed(format!("scrub runtime.outbox failed: {e}")))?
        as i64;

    // Step 4: Append immutable A3 receipt and emit OffboardingCertificate.
    let shred_proof_sha256 = compute_shred_proof_sha256(
        opts.tenant_id,
        shredded_kid,
        &key_digest_before,
        fact_rows_retained,
        heads_scrubbed,
    );

    let receipt_row = tx
        .query_one(
            "INSERT INTO runtime.tenant_offboarding_receipt ( \
                tenant_id, shredded_kid, key_digest_before, fact_rows_retained, \
                shred_proof_sha256, operator_principal \
             ) VALUES ($1, $2, $3, $4, $5, $6) \
             RETURNING receipt_id, shredded_at::text",
            &[
                &opts.tenant_id,
                &shredded_kid,
                &key_digest_before,
                &fact_rows_retained,
                &shred_proof_sha256,
                &operator_principal,
            ],
        )
        .await
        .map_err(|e| {
            err_offboard_failed(format!(
                "insert runtime.tenant_offboarding_receipt failed: {e}"
            ))
        })?;

    let receipt_id: Uuid = receipt_row.get(0);
    let shredded_at: String = receipt_row.get(1);

    tx.commit()
        .await
        .map_err(|e| err_offboard_failed(format!("commit offboard transaction failed: {e}")))?;

    let cert = OffboardingCertificate {
        command: "tenant offboard".to_string(),
        ok: true,
        receipt_id,
        tenant_id: opts.tenant_id,
        shredded_kid,
        key_digest_before,
        fact_rows_retained,
        heads_scrubbed,
        outbox_rows_scrubbed,
        shred_proof_sha256,
        operator_principal,
        shredded_at,
    };

    let stdout = match opts.format {
        OutputFormat::Json => serde_json::to_string_pretty(&cert)
            .map_err(|e| err_offboard_failed(format!("serialize OffboardingCertificate failed: {e}")))?,
        OutputFormat::Table => render_ascii_table(
            &[
                "tenant_id",
                "shredded_kid",
                "fact_rows_retained",
                "heads_scrubbed",
                "shred_proof_sha256",
            ],
            &[vec![
                cert.tenant_id.to_string(),
                cert.shredded_kid.to_string(),
                cert.fact_rows_retained.to_string(),
                cert.heads_scrubbed.to_string(),
                cert.shred_proof_sha256.clone(),
            ]],
        ),
    };

    Ok(InspectOutput {
        stdout,
        exit_code: EXIT_OK,
    })
}

pub async fn run_tenant_command(args: &[String]) -> Result<InspectOutput, OperatorError> {
    match parse_tenant_args(args)? {
        TenantCommand::Help(text) => Ok(InspectOutput {
            stdout: text.to_string(),
            exit_code: EXIT_OK,
        }),
        TenantCommand::Offboard(opts) => execute_offboard(&opts).await,
        TenantCommand::RotateKek(opts) => execute_rotate_kek(&opts).await,
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn s(items: &[&str]) -> Vec<String> {
        items.iter().map(|v| (*v).to_string()).collect()
    }

    #[test]
    fn offboard_requires_confirm_shred_flag() {
        let tid = Uuid::now_v7().to_string();
        let err = parse_tenant_args(&s(&[
            "offboard",
            "--dsn",
            "postgres://postgres:pw@127.0.0.1:55432/db",
            "--tenant-id",
            &tid,
        ]))
        .expect_err("missing --confirm-shred must fail closed");
        assert_eq!(err.code, ERR_TENANT_OFFBOARD_CONFIRM_REQUIRED);
        assert_eq!(
            err.message,
            "Tenant offboarding destroys encryption keys permanently. Pass --confirm-shred to proceed."
        );
    }

    #[test]
    fn offboard_parses_valid_args_and_deterministic_proof() {
        let tid = Uuid::now_v7();
        let tid_str = tid.to_string();
        let cmd = parse_tenant_args(&s(&[
            "offboard",
            "--dsn",
            "postgres://postgres:pw@127.0.0.1:55432/db",
            "--tenant-id",
            &tid_str,
            "--confirm-shred",
        ]))
        .expect("valid offboard args");
        assert!(matches!(cmd, TenantCommand::Offboard(o) if o.tenant_id == tid && o.confirm_shred));

        let kid = Uuid::now_v7();
        let p1 = compute_shred_proof_sha256(tid, kid, EMPTY_SHA256_HEX, 5, 3);
        let p2 = compute_shred_proof_sha256(tid, kid, EMPTY_SHA256_HEX, 5, 3);
        assert_eq!(p1, p2);
        assert_eq!(p1.len(), 64);
    }
}
