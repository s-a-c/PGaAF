use super::*;

#[test]
fn parse_days_ahead_defaults_and_bounds() {
    assert_eq!(parse_days_ahead(&[]).unwrap(), 14);
    assert_eq!(
        parse_days_ahead(&["--days-ahead".to_string(), "30".to_string()]).unwrap(),
        30
    );
    assert!(parse_days_ahead(&["--days-ahead".to_string(), "-1".to_string()]).is_err());
    assert!(parse_days_ahead(&["--days-ahead".to_string(), "366".to_string()]).is_err());
}

const B3ZL_IR_SHA256: &str =
    "8f961c6ebda0d8a6749e372ac2cbf2b63e11be764cada496965fbbc4afa9f86a";

fn b3zl_toml_pair() -> (String, String) {
    let root = std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("../../..");
    let manifest =
        fs::read_to_string(root.join("forma/b3zl/forma.toml")).expect("read b3zl forma.toml");
    let models = fs::read_to_string(root.join("forma/b3zl/models/b3zl.toml"))
        .expect("read b3zl models/b3zl.toml");
    (manifest, models)
}

#[test]
fn parse_apply_atelier_args_validates_dual_dsn_and_mutually_exclusive_selector() {
    let project_id = uuid::Uuid::parse_str("01900000-0000-7000-8000-000000000001").unwrap();
    let rev_id = uuid::Uuid::parse_str("01900000-0000-7000-8000-000000000002").unwrap();
    let s = |v: &str| v.to_string();

    let ok_rev = parse_apply_atelier_args(&[
        s("--dsn"),
        s("postgres://mig@127.0.0.1/db"),
        s("--atelier-dsn"),
        s("postgres://op@127.0.0.1/db"),
        s("--project"),
        project_id.to_string(),
        s("--revision"),
        rev_id.to_string(),
    ])
    .expect("valid --revision args");
    assert_eq!(ok_rev.dsn, "postgres://mig@127.0.0.1/db");
    assert_eq!(ok_rev.atelier_dsn, "postgres://op@127.0.0.1/db");
    assert_eq!(ok_rev.project, project_id);
    assert_eq!(ok_rev.selector, RevisionSelector::Revision(rev_id));

    let ok_ch = parse_apply_atelier_args(&[
        s("--dsn"),
        s("postgres://mig@127.0.0.1/db"),
        s("--atelier-dsn"),
        s("postgres://op@127.0.0.1/db"),
        s("--project"),
        project_id.to_string(),
        s("--channel"),
        s("prod"),
    ])
    .expect("valid --channel args");
    assert_eq!(ok_ch.selector, RevisionSelector::Channel("prod".to_string()));

    // Missing --dsn
    assert!(parse_apply_atelier_args(&[
        s("--atelier-dsn"),
        s("postgres://op@127.0.0.1/db"),
        s("--project"),
        project_id.to_string(),
        s("--channel"),
        s("prod"),
    ])
    .is_err());

    // Missing --atelier-dsn
    assert!(parse_apply_atelier_args(&[
        s("--dsn"),
        s("postgres://mig@127.0.0.1/db"),
        s("--project"),
        project_id.to_string(),
        s("--channel"),
        s("prod"),
    ])
    .is_err());

    // Missing --project
    assert!(parse_apply_atelier_args(&[
        s("--dsn"),
        s("postgres://mig@127.0.0.1/db"),
        s("--atelier-dsn"),
        s("postgres://op@127.0.0.1/db"),
        s("--channel"),
        s("prod"),
    ])
    .is_err());

    // Empty --channel
    assert!(parse_apply_atelier_args(&[
        s("--dsn"),
        s("postgres://mig@127.0.0.1/db"),
        s("--atelier-dsn"),
        s("postgres://op@127.0.0.1/db"),
        s("--project"),
        project_id.to_string(),
        s("--channel"),
        s(""),
    ])
    .is_err());

    // Both --revision and --channel
    assert!(parse_apply_atelier_args(&[
        s("--dsn"),
        s("postgres://mig@127.0.0.1/db"),
        s("--atelier-dsn"),
        s("postgres://op@127.0.0.1/db"),
        s("--project"),
        project_id.to_string(),
        s("--revision"),
        rev_id.to_string(),
        s("--channel"),
        s("prod"),
    ])
    .is_err());

    // Neither selector
    assert!(parse_apply_atelier_args(&[
        s("--dsn"),
        s("postgres://mig@127.0.0.1/db"),
        s("--atelier-dsn"),
        s("postgres://op@127.0.0.1/db"),
        s("--project"),
        project_id.to_string(),
    ])
    .is_err());

    // Invalid UUID
    assert!(parse_apply_atelier_args(&[
        s("--dsn"),
        s("postgres://mig@127.0.0.1/db"),
        s("--atelier-dsn"),
        s("postgres://op@127.0.0.1/db"),
        s("--project"),
        s("not-a-uuid"),
        s("--channel"),
        s("prod"),
    ])
    .is_err());
}

#[test]
fn compile_and_verify_atelier_revision_fails_closed_on_digest_mismatch_empty_reserved_or_3vl() {
    let (manifest, models) = b3zl_toml_pair();

    // Valid b3zl TOML + matching SHA-256
    let pkg = compile_and_verify_atelier_revision(&manifest, &models, B3ZL_IR_SHA256)
        .expect("valid b3zl revision must compile and verify");
    assert!(pkg.sql_units.len() >= 3);

    // Empty expected_sha256 fails closed
    assert!(compile_and_verify_atelier_revision(&manifest, &models, "").is_err());

    // Tampered expected_sha256 fails closed with forma_ir_sha256 mismatch
    let err = compile_and_verify_atelier_revision(
        &manifest,
        &models,
        "0000000000000000000000000000000000000000000000000000000000000000",
    )
    .expect_err("tampered sha must fail");
    assert!(
        err.contains("forma_ir_sha256 mismatch"),
        "unexpected error: {err}"
    );

    // Reserved target schemas
    for reserved in [
        "runtime",
        "atelier",
        "desk",
        "public",
        "migration_staging",
        "information_schema",
        "pg_temp",
    ] {
        let mutated_manifest =
            manifest.replace("schema = \"b3zl\"", &format!("schema = \"{reserved}\""));
        let mutated_models = models.replace("b3zl.", &format!("{reserved}."));
        let err = compile_and_verify_atelier_revision(
            &mutated_manifest,
            &mutated_models,
            B3ZL_IR_SHA256,
        )
        .expect_err("reserved schema must fail");
        assert!(
            err.contains("reserved target schema"),
            "expected 'reserved target schema' for {reserved}, got: {err}"
        );
    }

    // 3VL LEFT JOIN query fails in memory
    let bad_models = models.replace(
        "WHERE b.public_id = p_bead_id",
        "LEFT JOIN b3zl.bead b2 ON b2.id = b.id WHERE b.public_id = p_bead_id",
    );
    assert!(
        compile_and_verify_atelier_revision(&manifest, &bad_models, B3ZL_IR_SHA256).is_err()
    );
}

#[test]
fn pick_release_revision_and_ensure_target_schema_fail_closed() {
    let id1 = uuid::Uuid::parse_str("01900000-0000-7000-8000-000000000010").unwrap();
    let id2 = uuid::Uuid::parse_str("01900000-0000-7000-8000-000000000011").unwrap();

    let err0 = pick_release_revision(&[], "prod").expect_err("zero rows must fail");
    assert!(
        err0.contains("no active release window"),
        "unexpected error: {err0}"
    );

    let err2 = pick_release_revision(&[id1, id2], "prod").expect_err("two rows must fail");
    assert!(err2.contains("ambiguous"), "unexpected error: {err2}");

    assert_eq!(pick_release_revision(&[id1], "prod").unwrap(), id1);

    let err_mismatch =
        ensure_target_schema(Some("b3zl"), "inventory").expect_err("mismatch must fail");
    assert!(
        err_mismatch.contains("does not match"),
        "unexpected error: {err_mismatch}"
    );

    let err_none = ensure_target_schema(None, "inventory").expect_err("None must fail");
    assert!(
        err_none.contains("no target_schema"),
        "unexpected error: {err_none}"
    );

    ensure_target_schema(Some("inventory"), "inventory").expect("matching schema passes");

    assert_eq!(
        occupancy_outcome(Ok(()), true, false).unwrap(),
        Occupancy::AlreadyApplied
    );
    assert_eq!(
        occupancy_outcome(Ok(()), false, false).unwrap(),
        Occupancy::AlreadyApplied
    );

    let err_hash = occupancy_outcome(
        Err(pgaaf_strata::SchemaHashError::HashMismatch {
            schema: "inventory".to_string(),
            expected: "aaa".to_string(),
            actual: "bbb".to_string(),
        }),
        true,
        false,
    )
    .expect_err("HashMismatch must fail");
    assert!(
        err_hash.contains("already deployed with package_sha256"),
        "unexpected error: {err_hash}"
    );

    assert_eq!(
        occupancy_outcome(
            Err(pgaaf_strata::SchemaHashError::MissingMigration {
                schema: "inventory".to_string(),
            }),
            false,
            false,
        )
        .unwrap(),
        Occupancy::Proceed
    );

    assert_eq!(
        occupancy_outcome(
            Err(pgaaf_strata::SchemaHashError::MissingMigration {
                schema: "inventory".to_string(),
            }),
            true,
            true,
        )
        .unwrap(),
        Occupancy::Proceed
    );

    let err_untracked = occupancy_outcome(
        Err(pgaaf_strata::SchemaHashError::MissingMigration {
            schema: "inventory".to_string(),
        }),
        true,
        false,
    )
    .expect_err("existing schema without migration row must fail");
    assert!(
        err_untracked.contains("exists without a runtime.schema_migrations row"),
        "unexpected error: {err_untracked}"
    );

    let err_query = occupancy_outcome(
        Err(pgaaf_strata::SchemaHashError::QueryFailed("boom".to_string())),
        false,
        false,
    )
    .expect_err("QueryFailed must propagate");
    assert_eq!(err_query, "boom");
}

#[test]
fn atelier_core_units_fails_closed_on_sidecar_units() {
    let (manifest, models) = b3zl_toml_pair();
    let pkg = compile_and_verify_atelier_revision(&manifest, &models, B3ZL_IR_SHA256)
        .expect("valid b3zl package");
    let core = atelier_core_units(&pkg).expect("b3zl has no sidecar units");
    assert_eq!(core.len(), pkg.sql_units.len());
    assert_eq!(core[0].0, "01_types.sql");
    assert!(core[0].2, "01_types.sql must be marked pre_commit_tx = true");
    assert!(
        core[1..].iter().all(|u| !u.2),
        "Tx 2 units must have pre_commit_tx = false"
    );

    let mut with_sidecar = pkg.clone();
    with_sidecar
        .sql_units
        .push(pgaaf_forma::codegen_sql::GeneratedSqlUnit {
            order: 40,
            path: "04_migrations/item__note_01_expand.sql".to_string(),
            content: "-- expand".to_string(),
            pre_commit_tx: false,
        });
    let err = atelier_core_units(&with_sidecar).expect_err("sidecar unit must fail");
    assert!(
        err.contains("does not deploy sidecar units"),
        "unexpected error: {err}"
    );
}

#[test]
fn self_upgrade_guard_and_upgrade_flags_work_as_specified() {
    let project_id = uuid::Uuid::parse_str("01900000-0000-7000-8000-000000000001").unwrap();
    let rev_id = uuid::Uuid::parse_str("01900000-0000-7000-8000-000000000002").unwrap();
    let s = |v: &str| v.to_string();

    let parsed = parse_apply_atelier_args(&[
        s("--dsn"),
        s("postgres://mig@127.0.0.1/db"),
        s("--atelier-dsn"),
        s("postgres://op@127.0.0.1/db"),
        s("--project"),
        project_id.to_string(),
        s("--revision"),
        rev_id.to_string(),
        s("--allow-upgrade"),
        s("--allow-self-upgrade"),
        s("--contract"),
        s("--from-manifest"),
        s("forma/atelier/forma.toml"),
    ])
    .expect("parse upgrade flags");
    assert!(parsed.allow_upgrade);
    assert!(parsed.allow_self_upgrade);
    assert!(parsed.contract);
    assert_eq!(
        parsed.from_manifest,
        Some(PathBuf::from("forma/atelier/forma.toml"))
    );

    // Self-upgrade guard allows atelier only with --allow-self-upgrade, never runtime/desk/pg_*
    assert!(check_target_schema_allowed("atelier", false).is_err());
    assert!(check_target_schema_allowed("atelier", true).is_ok());
    assert!(check_target_schema_allowed("runtime", true).is_err());
    assert!(check_target_schema_allowed("desk", true).is_err());
    assert!(check_target_schema_allowed("pg_temp", true).is_err());

    // Occupancy upgrade transition
    assert_eq!(
        occupancy_outcome_with_upgrade(
            Err(pgaaf_strata::SchemaHashError::HashMismatch {
                schema: "atelier".to_string(),
                expected: "aaa".to_string(),
                actual: "bbb".to_string(),
            }),
            true,
            false,
            true,
        )
        .unwrap(),
        Occupancy::Upgrade {
            from_sha256: "bbb".to_string()
        }
    );
}
