#![forbid(unsafe_code)]

use pgaaf_bin_gateway::{GatewayConfig, GatewayServer};
use pgaaf_conformance::harness::{MockIdp, connect, dsn_for_db, workspace_root};
use pgaaf_conformance::{gateway_password, operator_password, primary_dsn, worker_password};
use pgaaf_core_axioms::Sha256Digest;
use pgaaf_forma::{FormaIR, FormaPackage};
use pgaaf_foundation::IDEMPOTENCY_KEY_HEADER;
use pgaaf_strata::PgWire;
use serde_json::{Value, json};
use std::collections::BTreeMap;
use std::fs;
use std::net::SocketAddr;
use std::path::{Path, PathBuf};
use std::process::Command;
use std::time::{Duration, SystemTime, UNIX_EPOCH};
use uuid::Uuid;

fn unique_tmp_dir(label: &str) -> PathBuf {
    let nanos = SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .unwrap()
        .as_nanos();
    let dir = std::env::temp_dir().join(format!("pgaaf-dx1-{label}-{nanos}"));
    fs::create_dir_all(&dir).expect("create temp dir");
    dir
}

fn bin_path(name: &str) -> PathBuf {
    workspace_root().join("target").join("debug").join(name)
}

fn run_bin(name: &str, args: &[&str]) -> std::process::Output {
    run_bin_with_env(name, args, &[], &[])
}

fn run_bin_with_env(
    name: &str,
    args: &[&str],
    envs: &[(&str, &str)],
    remove_envs: &[&str],
) -> std::process::Output {
    let exe = bin_path(name);
    let mut cmd = if exe.exists() {
        let mut c = Command::new(exe);
        c.args(args);
        c
    } else {
        let pkg = match name {
            "forma" => "pgaaf-forma",
            "pgaaf-bin-cli" => "pgaaf-bin-cli",
            "dba-ops" => "pgaaf-bin-dba-ops",
            other => panic!("unknown binary {other}"),
        };
        let mut c = Command::new(env!("CARGO"));
        c.args(["run", "-q", "-p", pkg, "--bin", name, "--"])
            .args(args);
        c
    };
    cmd.current_dir(workspace_root());
    for key in remove_envs {
        cmd.env_remove(key);
    }
    for (k, v) in envs {
        cmd.env(k, v);
    }
    cmd.output()
        .unwrap_or_else(|e| panic!("failed to run {name}: {e}"))
}

fn parse_env_file(path: &Path) -> BTreeMap<String, String> {
    let raw = fs::read_to_string(path).expect("read --env-out file");
    let mut map = BTreeMap::new();
    for line in raw.lines() {
        let trimmed = line.trim();
        if trimmed.is_empty() || trimmed.starts_with('#') {
            continue;
        }
        if let Some((k, v)) = trimmed.split_once('=') {
            let unquoted = v.trim().trim_matches('\'').trim_matches('"');
            map.insert(k.trim().to_string(), unquoted.to_string());
        }
    }
    map
}

fn assert_no_secrets_leaked(output: &std::process::Output, env_vars: &BTreeMap<String, String>, label: &str) {
    let combined = format!(
        "{}\n{}",
        String::from_utf8_lossy(&output.stdout),
        String::from_utf8_lossy(&output.stderr)
    );
    for key in [
        "PGAAF_GATEWAY_PASSWORD",
        "PGAAF_WORKER_PASSWORD",
        "PGAAF_OPERATOR_PASSWORD",
        "PGAAF_DEV_MIGRATOR_PASSWORD",
    ] {
        let secret = env_vars.get(key).expect("secret key in env file");
        assert!(!combined.contains(secret), "{label} leaked {key}");
    }
}

#[test]
fn dx1_forma_new_roundtrip_minimal_and_temporal_compile_and_drift_free() {
    let tmp = unique_tmp_dir("forma-new");
    let apps_dir = tmp.join("apps");
    let dist_dir = tmp.join("dist");

    for (app, template) in [("catalog_min", "minimal"), ("inventory", "temporal")] {
        let out = run_bin(
            "forma",
            &[
                "new",
                app,
                "--template",
                template,
                "--out-dir",
                apps_dir.to_str().unwrap(),
                "--json",
            ],
        );
        assert!(
            out.status.success(),
            "forma new {app} ({template}) failed: {}",
            String::from_utf8_lossy(&out.stderr)
        );
        let parsed: Value = serde_json::from_slice(&out.stdout).expect("parse forma new json");
        let sha = parsed["package_sha256"].as_str().expect("package_sha256");
        assert_eq!(sha.len(), 64);

        let manifest = apps_dir.join(app).join("forma.toml");
        let model = apps_dir.join(app).join("models").join(format!("{app}.toml"));
        let glossary = apps_dir.join(app).join("GLOSSARY.md");
        assert!(manifest.exists());
        assert!(model.exists());
        assert!(glossary.exists());

        let rust_out = tmp.join(format!("{app}_gen")).join("mod.rs");
        let sql_out = tmp.join(format!("{app}_gen")).join(format!("{app}.sql"));
        let build_out = run_bin(
            "forma",
            &[
                "build",
                "--manifest",
                manifest.to_str().unwrap(),
                "--out",
                dist_dir.to_str().unwrap(),
                "--rust-out",
                rust_out.to_str().unwrap(),
                "--sql-bundle-out",
                sql_out.to_str().unwrap(),
            ],
        );
        assert!(
            build_out.status.success(),
            "forma build {app} failed: {}",
            String::from_utf8_lossy(&build_out.stderr)
        );

        let drift_out = run_bin(
            "forma",
            &[
                "check",
                "--drift",
                "--manifest",
                manifest.to_str().unwrap(),
                "--out",
                dist_dir.to_str().unwrap(),
                "--rust-out",
                rust_out.to_str().unwrap(),
                "--sql-bundle-out",
                sql_out.to_str().unwrap(),
            ],
        );
        assert!(
            drift_out.status.success(),
            "forma check --drift {app} failed: {}",
            String::from_utf8_lossy(&drift_out.stderr)
        );

        let query_sql = tmp.join(format!("{app}_gen")).join("query.sql");
        fs::write(
            &query_sql,
            format!("SELECT public_id, title FROM {app}.item ORDER BY created_at DESC;\n"),
        )
        .expect("write query.sql");
        let lint_out = run_bin("forma", &["lint-sql", query_sql.to_str().unwrap()]);
        assert!(
            lint_out.status.success(),
            "forma lint-sql {app} query failed: {}",
            String::from_utf8_lossy(&lint_out.stderr)
        );
        let bad_query_sql = tmp.join(format!("{app}_gen")).join("bad_query.sql");
        fs::write(
            &bad_query_sql,
            format!("SELECT public_id FROM {app}.item WHERE status NOT IN ('done');\n"),
        )
        .expect("write bad_query.sql");
        let bad_lint_out = run_bin("forma", &["lint-sql", bad_query_sql.to_str().unwrap()]);
        assert!(
            !bad_lint_out.status.success(),
            "forma lint-sql must reject NOT IN in query SQL"
        );

        let sql = fs::read_to_string(&sql_out).expect("read bundle sql");
        assert!(sql.contains("runtime.ensure_tenant_instance_rls("));
        assert!(sql.contains("NOT NULL"));
        assert!(sql.contains("uuidv7()"));
        if template == "temporal" {
            assert!(sql.contains("WITHOUT OVERLAPS"));
        }
    }

    // Negative controls: reserved schema rejected, overwrite without --force rejected
    let reserved = run_bin(
        "forma",
        &[
            "new",
            "bad_app",
            "--schema",
            "desk",
            "--out-dir",
            apps_dir.to_str().unwrap(),
        ],
    );
    assert!(!reserved.status.success(), "reserved schema must fail");

    let overwrite = run_bin(
        "forma",
        &["new", "inventory", "--out-dir", apps_dir.to_str().unwrap()],
    );
    assert!(
        !overwrite.status.success(),
        "overwrite without --force must fail closed"
    );

    let _ = fs::remove_dir_all(&tmp);
}

#[test]
fn dx1_pgaaf_init_creates_config_scaffolds_and_fails_closed_on_malformed_config() {
    let tmp = unique_tmp_dir("pgaaf-init");
    let state_dir = tmp.join("state");
    let out_dir = tmp.join("apps");

    let init_out = run_bin(
        "pgaaf-bin-cli",
        &[
            "--state-dir",
            state_dir.to_str().unwrap(),
            "--no-keyring",
            "init",
            "orders",
            "--template",
            "temporal",
            "--out-dir",
            out_dir.to_str().unwrap(),
            "--gateway-url",
            "http://127.0.0.1:8080",
        ],
    );
    assert!(
        init_out.status.success(),
        "pgaaf init failed: {}",
        String::from_utf8_lossy(&init_out.stderr)
    );
    let parsed: Value = serde_json::from_slice(&init_out.stdout).expect("parse init json");
    assert_eq!(parsed["ok"], true);
    assert_eq!(parsed["scaffolded"]["schema"], "orders");

    let cfg_path = state_dir.join("config.json");
    assert!(cfg_path.exists());
    let pkg = FormaPackage::compile_from_manifest(&out_dir.join("orders").join("forma.toml"))
        .expect("scaffolded orders app must compile");
    assert_eq!(
        pkg.manifest.package_sha256,
        parsed["scaffolded"]["package_sha256"].as_str().unwrap()
    );

    // Negative control: malformed config.json fails closed with exit code 65
    let bad_state = tmp.join("bad-state");
    fs::create_dir_all(&bad_state).expect("mkdir bad state");
    let bad_cfg = bad_state.join("config.json");
    fs::write(&bad_cfg, "{broken").expect("write malformed config");
    let bad_out = run_bin(
        "pgaaf-bin-cli",
        &["--state-dir", bad_state.to_str().unwrap(), "init"],
    );
    assert_eq!(
        bad_out.status.code(),
        Some(65),
        "malformed config.json must exit 65"
    );
    assert_eq!(
        fs::read_to_string(&bad_cfg).unwrap(),
        "{broken",
        "malformed config.json must not be clobbered"
    );

    let _ = fs::remove_dir_all(&tmp);
}

#[test]
fn dx1_tutorial_docs_commands_stay_in_sync_with_binaries() {
    let root = workspace_root();
    let guide_0602 = fs::read_to_string(
        root.join("docs/06-guides/0602-build-your-first-consumer-app-in-atelier.md"),
    )
    .expect("read 0602");
    let guide_0604 = fs::read_to_string(
        root.join("docs/06-guides/0604-local-dev-bootstrap-and-cli-reference.md"),
    )
    .expect("read 0604");
    let combined = format!("{guide_0602}\n{guide_0604}");

    for required in [
        "dba-ops dev-bootstrap",
        "--check-only",
        "--env-out",
        "pgaaf init",
        "forma new",
        "forma build",
        "forma check --drift",
        "forma lint-sql",
        "forma compat",
        "dba-ops migrate apply-atelier",
        "pgaaf surface",
    ] {
        assert!(
            combined.contains(required),
            "docs/06-guides must document `{required}`"
        );
    }

    let help_boot = run_bin("dba-ops", &["dev-bootstrap", "--help"]);
    assert!(help_boot.status.success());
    let boot_text = String::from_utf8_lossy(&help_boot.stdout);
    for flag in ["--admin-dsn", "--target-db", "--env-out", "--check-only", "--allow-remote-mtls"] {
        assert!(
            boot_text.contains(flag),
            "dba-ops dev-bootstrap --help missing `{flag}`"
        );
    }

    let help_init = run_bin("pgaaf-bin-cli", &["init", "--help"]);
    assert!(help_init.status.success());
    let init_text = String::from_utf8_lossy(&help_init.stdout);
    for flag in ["--template", "--out-dir", "--gateway-url", "--probe-gateway", "--dry-run"] {
        assert!(
            init_text.contains(flag),
            "pgaaf init --help missing `{flag}`"
        );
    }

    let help_forma = run_bin("forma", &[]);
    let forma_usage = String::from_utf8_lossy(&help_forma.stderr);
    for sub in ["new", "build", "check", "compat", "lint-sql"] {
        assert!(
            forma_usage.contains(sub),
            "forma usage missing subcommand `{sub}`"
        );
    }
}

#[tokio::test(flavor = "multi_thread", worker_threads = 4)]
async fn dx1_dba_ops_dev_bootstrap_and_atelier_tutorial_end_to_end_live_pg19() {
    let tmp = unique_tmp_dir("live-e2e");
    let env_file = tmp.join("dev.env");
    let apps_dir = tmp.join("apps");
    let simple = Uuid::now_v7().simple().to_string();
    let suffix = &simple[simple.len() - 10..];
    let target_db = format!("pgaaf_dx1_{suffix}");
    let migrator_role = format!("pgaaf_dx1_mig_{suffix}");
    let admin_dsn = primary_dsn();

    // 1. Negative control: non-loopback host without --allow-remote-mtls fails closed
    let remote_fail = run_bin(
        "dba-ops",
        &[
            "dev-bootstrap",
            "--admin-dsn",
            "postgres://postgres@remote.example.com:5432/postgres",
            "--check-only",
        ],
    );
    assert!(
        !remote_fail.status.success(),
        "non-loopback dev-bootstrap must fail closed"
    );

    // 2. Preflight --check-only passes against live PG 19
    let check_out = run_bin(
        "dba-ops",
        &[
            "dev-bootstrap",
            "--admin-dsn",
            &admin_dsn,
            "--target-db",
            &target_db,
            "--check-only",
        ],
    );
    assert!(
        check_out.status.success(),
        "dev-bootstrap --check-only failed: {}",
        String::from_utf8_lossy(&check_out.stderr)
    );
    let check_json: Value = serde_json::from_slice(&check_out.stdout).expect("parse check json");
    assert_eq!(check_json["ok"], true);

    // 3. Full bootstrap + mode 0600 --env-out + idempotent rerun
    let gw_pw = gateway_password();
    let wk_pw = worker_password();
    let op_pw = operator_password();
    let boot_envs = [
        ("PGAAF_GATEWAY_PASSWORD", gw_pw.as_str()),
        ("PGAAF_WORKER_PASSWORD", wk_pw.as_str()),
        ("PGAAF_OPERATOR_PASSWORD", op_pw.as_str()),
    ];
    let boot_args = [
        "dev-bootstrap",
        "--admin-dsn",
        &admin_dsn,
        "--target-db",
        &target_db,
        "--dev-migrator-role",
        &migrator_role,
        "--env-out",
        env_file.to_str().unwrap(),
    ];
    let boot_out = run_bin_with_env(
        "dba-ops",
        &boot_args,
        &boot_envs,
        &["PGAAF_DEV_MIGRATOR_PASSWORD"],
    );
    assert!(
        boot_out.status.success(),
        "dev-bootstrap failed: {}",
        String::from_utf8_lossy(&boot_out.stderr)
    );
    let env_vars = parse_env_file(&env_file);
    #[cfg(unix)]
    {
        use std::os::unix::fs::PermissionsExt;
        let mode = fs::metadata(&env_file).expect("stat env").permissions().mode() & 0o777;
        assert_eq!(mode, 0o600, "--env-out must be mode 0600");
    }

    // Assert zero password leakage in stdout/stderr and stable passwords across idempotent rerun
    let first_migrator_pw = env_vars
        .get("PGAAF_DEV_MIGRATOR_PASSWORD")
        .expect("generated migrator password")
        .clone();
    assert_no_secrets_leaked(&boot_out, &env_vars, "dev-bootstrap");

    // Idempotent second run skips already-applied bundles and preserves existing --env-out passwords
    let rerun_out = run_bin_with_env(
        "dba-ops",
        &boot_args,
        &boot_envs,
        &["PGAAF_DEV_MIGRATOR_PASSWORD"],
    );
    assert!(
        rerun_out.status.success(),
        "idempotent dev-bootstrap rerun failed: {}",
        String::from_utf8_lossy(&rerun_out.stderr)
    );
    let rerun_json: Value = serde_json::from_slice(&rerun_out.stdout).expect("parse rerun json");
    assert_eq!(rerun_json["applied_bundles"].as_array().unwrap().len(), 0);
    assert!(rerun_json["skipped_bundles"].as_array().unwrap().len() >= 3);

    let env_vars = parse_env_file(&env_file);
    assert_eq!(
        env_vars.get("PGAAF_DEV_MIGRATOR_PASSWORD").map(String::as_str),
        Some(first_migrator_pw.as_str()),
        "idempotent dev-bootstrap rerun must preserve existing --env-out migrator password"
    );
    assert_no_secrets_leaked(&rerun_out, &env_vars, "dev-bootstrap rerun");

    // 4. Scaffold temporal app `inventory`, register in Atelier, deploy via apply-atelier
    let scaff = run_bin(
        "forma",
        &[
            "new",
            "inventory",
            "--template",
            "temporal",
            "--out-dir",
            apps_dir.to_str().unwrap(),
        ],
    );
    assert!(scaff.status.success(), "forma new inventory failed");
    let manifest_toml = fs::read_to_string(apps_dir.join("inventory/forma.toml")).unwrap();
    let models_toml = fs::read_to_string(apps_dir.join("inventory/models/inventory.toml")).unwrap();
    let ir = FormaIR::load_from_toml_strings(&manifest_toml, &[("inventory.toml", &models_toml)])
        .expect("load scaffolded IR");
    let pkg = FormaPackage::compile_ir(&ir).expect("compile scaffolded IR");

    let tenant = Uuid::parse_str(env_vars.get("PGAAF_DEV_TENANT_ID").unwrap()).unwrap();
    let instance = Uuid::parse_str(env_vars.get("PGAAF_DEV_APP_INSTANCE_ID").unwrap()).unwrap();
    let author = Uuid::parse_str("01940000-0000-7000-8000-000000000003").unwrap();

    let idp = MockIdp::start_with_seed([0xD1; 32], "pgaaf-dx1-ed25519-1").await;
    let gw = GatewayServer::start_with_required_schemas(
        GatewayConfig {
            bind_addr: SocketAddr::from(([127, 0, 0, 1], 0)),
            primary_dsn: env_vars.get("PGAAF_PRIMARY_DSN").unwrap().clone(),
            primary_dsns: Vec::new(),
            standby_dsn: None,
            standby_dsns: Vec::new(),
            jwks_url: idp.jwks_url.clone(),
            oauth_issuer: idp.issuer.clone(),
            oauth_audience: "pgaaf-gateway".to_string(),
            pool_size: 4,
            max_standby_waiters: 2,
            standby_timeout_ms: 3_000,
            pool_budget: None,
            metrics_bind: None,
            telemetry_sink: None,
            otlp_endpoint: None,
        },
        vec!["desk".to_string(), "atelier".to_string()],
    )
    .await
    .expect("start gateway against dev-bootstrapped db");

    let http = reqwest::Client::new();
    let jwt = idp.mint_jwt(
        tenant,
        instance,
        author,
        &["atelier_author", "atelier_viewer", "desk_viewer"],
        1,
    );

    let proj_resp = http
        .post(format!("{}/v3/commands/atelier.create_project", gw.public_base_url))
        .bearer_auth(&jwt)
        .header(IDEMPOTENCY_KEY_HEADER, format!("dx1-proj-{suffix}"))
        .json(&json!({
            "slug": "inventory",
            "title": "Inventory Tutorial App",
            "target_schema": "inventory",
        }))
        .send()
        .await
        .expect("create_project");
    assert_eq!(proj_resp.status().as_u16(), 202, "create_project status");
    let proj_body: Value = proj_resp.json().await.unwrap();
    let project_id = proj_body["public_id"].as_str().expect("project public_id");

    let rev_resp = http
        .post(format!("{}/v3/commands/atelier.register_revision", gw.public_base_url))
        .bearer_auth(&jwt)
        .header(IDEMPOTENCY_KEY_HEADER, format!("dx1-rev-{suffix}"))
        .json(&json!({
            "project_id": project_id,
            "version_label": "0.1.0",
            "manifest_toml": manifest_toml,
            "models_toml": models_toml,
        }))
        .send()
        .await
        .expect("register_revision");
    assert_eq!(rev_resp.status().as_u16(), 202, "register_revision status");
    let rev_body: Value = rev_resp.json().await.unwrap();
    assert_eq!(
        rev_body["forma_ir_sha256"].as_str(),
        Some(pkg.manifest.package_sha256.as_str()),
        "register_revision must return canonical inventory forma_ir_sha256"
    );
    let revision_id = rev_body["public_id"].as_str().expect("revision public_id");

    let rel_resp = http
        .post(format!("{}/v3/commands/atelier.publish_release", gw.public_base_url))
        .bearer_auth(&jwt)
        .header(IDEMPOTENCY_KEY_HEADER, format!("dx1-rel-{suffix}"))
        .json(&json!({
            "project_id": project_id,
            "revision_id": revision_id,
            "active_during": "[2020-01-01 00:00:00+00, 9999-01-01 00:00:00+00)",
            "channel": "stable",
        }))
        .send()
        .await
        .expect("publish_release");
    assert_eq!(rel_resp.status().as_u16(), 202, "publish_release status");

    let deploy_out = run_bin(
        "dba-ops",
        &[
            "migrate",
            "apply-atelier",
            "--dsn",
            env_vars.get("PGAAF_MIGRATION_DSN").unwrap(),
            "--atelier-dsn",
            env_vars.get("PGAAF_OPERATOR_DSN").unwrap(),
            "--project",
            project_id,
            "--channel",
            "stable",
        ],
    );
    assert!(
        deploy_out.status.success(),
        "migrate apply-atelier failed: {}\n{}",
        String::from_utf8_lossy(&deploy_out.stdout),
        String::from_utf8_lossy(&deploy_out.stderr)
    );

    // 5. Verify schema_migrations + discover_surface() exposes inventory contracts
    let db_admin = connect(&dsn_for_db(&admin_dsn, &target_db)).await;
    let inv_sha = PgWire(Sha256Digest::from_hex(&pkg.manifest.package_sha256).unwrap());
    let mig_exists: bool = db_admin
        .query_one(
            "SELECT EXISTS (SELECT 1 FROM runtime.schema_migrations WHERE schema_name = 'inventory' AND package_sha256 = $1)",
            &[&inv_sha],
        )
        .await
        .unwrap()
        .get(0);
    assert!(mig_exists, "inventory package_sha256 must appear in runtime.schema_migrations");

    let compat_out = run_bin(
        "forma",
        &[
            "compat",
            "--from",
            apps_dir.join("inventory/forma.toml").to_str().unwrap(),
            "--to",
            apps_dir.join("inventory/forma.toml").to_str().unwrap(),
            "--json",
            "--fail-on-breaking",
        ],
    );
    assert!(
        compat_out.status.success(),
        "forma compat failed: {}",
        String::from_utf8_lossy(&compat_out.stderr)
    );
    let compat_json: Value = serde_json::from_slice(&compat_out.stdout).expect("compat json");
    assert_eq!(compat_json["verdict"], "compatible");

    let inv_jwt = idp.mint_jwt(
        tenant,
        instance,
        author,
        &["inventory_viewer", "inventory_operator"],
        1,
    );
    let cli_state_dir = tmp.join("cli-state");
    let surf_refresh = run_bin_with_env(
        "pgaaf-bin-cli",
        &[
            "--state-dir",
            cli_state_dir.to_str().unwrap(),
            "--no-keyring",
            "--gateway",
            &gw.public_base_url,
            "surface",
            "refresh",
        ],
        &[("PGAAF_OAUTH_BEARER", inv_jwt.as_str())],
        &[],
    );
    assert!(
        surf_refresh.status.success(),
        "pgaaf surface refresh failed: {}",
        String::from_utf8_lossy(&surf_refresh.stderr)
    );
    let surf_inspect = run_bin_with_env(
        "pgaaf-bin-cli",
        &[
            "--state-dir",
            cli_state_dir.to_str().unwrap(),
            "--no-keyring",
            "--gateway",
            &gw.public_base_url,
            "surface",
            "inspect",
            "--tier",
            "core",
        ],
        &[("PGAAF_OAUTH_BEARER", inv_jwt.as_str())],
        &[],
    );
    assert!(
        surf_inspect.status.success(),
        "pgaaf surface inspect failed: {}",
        String::from_utf8_lossy(&surf_inspect.stderr)
    );
    let inspect_text = String::from_utf8_lossy(&surf_inspect.stdout);
    assert!(
        inspect_text.contains("inventory.list_items")
            && inspect_text.contains("inventory.create_item"),
        "pgaaf surface inspect must include deployed inventory core contracts"
    );

    let surface_resp = http
        .get(format!("{}/v3/surface?surface=cli&tier=all", gw.public_base_url))
        .bearer_auth(&inv_jwt)
        .send()
        .await
        .expect("GET /v3/surface");
    assert_eq!(surface_resp.status(), 200);
    let surface_text = surface_resp.text().await.unwrap();
    assert!(
        surface_text.contains("inventory.list_items")
            && surface_text.contains("inventory.create_item")
            && surface_text.contains("inventory.schedule_item_window"),
        "discover_surface() must expose deployed temporal inventory contracts"
    );

    // 6. Verify unauthenticated /healthz, /readyz, and `pgaaf init --probe-gateway --dry-run` (S-1116)
    let health_resp = http
        .get(format!("{}/healthz", gw.public_base_url))
        .send()
        .await
        .expect("GET /healthz");
    assert_eq!(health_resp.status(), 200);
    assert_eq!(
        health_resp
            .headers()
            .get("cache-control")
            .and_then(|v| v.to_str().ok()),
        Some("no-store")
    );
    let health_json: Value = health_resp.json().await.expect("healthz json");
    assert_eq!(health_json["status"], "ok");
    assert_eq!(health_json["service"], "pgaaf-gateway");

    let ready_resp = http
        .get(format!("{}/readyz", gw.public_base_url))
        .send()
        .await
        .expect("GET /readyz");
    assert_eq!(ready_resp.status(), 200);
    assert_eq!(
        ready_resp
            .headers()
            .get("cache-control")
            .and_then(|v| v.to_str().ok()),
        Some("no-store")
    );
    let ready_json: Value = ready_resp.json().await.expect("readyz json");
    assert_eq!(ready_json["status"], "ready");
    assert_eq!(ready_json["service"], "pgaaf-gateway");

    let probe_state_dir = tmp.join("probe-state");
    let init_probe_out = run_bin(
        "pgaaf-bin-cli",
        &[
            "--state-dir",
            probe_state_dir.to_str().unwrap(),
            "--no-keyring",
            "--output",
            "json",
            "init",
            "--gateway-url",
            &gw.public_base_url,
            "--probe-gateway",
            "--dry-run",
        ],
    );
    assert!(
        init_probe_out.status.success(),
        "pgaaf init --probe-gateway --dry-run failed: {}",
        String::from_utf8_lossy(&init_probe_out.stderr)
    );
    let init_probe_json: Value =
        serde_json::from_slice(&init_probe_out.stdout).expect("parse init probe json");
    let gp = &init_probe_json["gateway_probe"];
    assert_eq!(gp["checked"], true);
    assert_eq!(gp["healthy"], true);
    assert_eq!(gp["ready"], true);
    assert_eq!(gp["reachable"], true);
    assert_eq!(gp["health"]["http_status"], 200);
    assert_eq!(gp["readiness"]["http_status"], 200);
    assert_eq!(gp["surface"]["http_status"], 401);

    // Teardown ephemeral DB and role
    gw.shutdown();
    idp.shutdown();
    drop(db_admin);
    tokio::time::sleep(Duration::from_millis(100)).await;
    let root_admin = connect(&admin_dsn).await;
    let _ = root_admin
        .batch_execute(&format!(
            "SELECT pg_terminate_backend(pid) FROM pg_stat_activity WHERE datname = '{target_db}' AND pid <> pg_backend_pid();"
        ))
        .await;
    let _ = root_admin
        .batch_execute(&format!("DROP DATABASE IF EXISTS {target_db};"))
        .await;
    let _ = root_admin
        .batch_execute(&format!("DROP ROLE IF EXISTS {migrator_role};"))
        .await;
    let _ = fs::remove_dir_all(&tmp);
}
